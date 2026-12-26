// SPDX-License-Identifier: MIT OR Apache-2.0

mod feel;
mod verify;

pub use verify::{
    DECISION_VERIFY_SCHEMA_VERSION, DecisionTableVerification, DecisionTestResult,
    DecisionVerificationReport, verify_decision_tables,
};
use verify::{
    findings_tree_section, render_findings_table, render_test_cases_table, test_cases_tree_section,
    verify_parsed_table,
};

use std::fmt::Write as _;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::analysis::spec_extract::ExtractedFinding;
use crate::disclosure::{Cell, Entry, Layout, Section};
use crate::fence::{attribute, nonempty_attr, parse_xml};
use crate::metadata::parse_yaml;

use super::{MAX_SPEC_ROWS, Rendered, SpecLayout, detect_source_lang, repr};

#[derive(Deserialize)]
struct Decisions {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    hit_policy: String,
    #[serde(default)]
    description: String,
    inputs: Vec<String>,
    outputs: Vec<String>,
    rules: Vec<DecisionRule>,
    #[serde(default, alias = "tests", alias = "cases")]
    test_cases: Vec<DecisionTestCase>,
}

#[derive(Deserialize)]
struct DecisionRule {
    #[serde(default)]
    id: Option<String>,
    when: Vec<Value>,
    then: Vec<Value>,
    #[serde(default, alias = "note", alias = "description")]
    annotation: String,
}

#[derive(Deserialize)]
struct DecisionTestCase {
    #[serde(default, alias = "name", alias = "title")]
    id: Option<String>,
    #[serde(default, alias = "input")]
    inputs: Option<Value>,
    #[serde(default, alias = "expect", alias = "outputs", alias = "output")]
    expected: Option<Value>,
    #[serde(default, alias = "note")]
    description: Option<String>,
}

#[derive(Clone)]
pub(super) struct ParsedDecisionTestCase {
    pub(super) id: String,
    pub(super) source: String,
    pub(super) description: Option<String>,
    pub(super) raw_inputs: Option<Value>,
    pub(super) expected: Option<Value>,
}

#[derive(Clone)]
pub(super) struct ParsedDecisionRule {
    pub(super) id: Option<String>,
    pub(super) when: Vec<String>,
    pub(super) then: Vec<String>,
    pub(super) annotation: String,
}

#[derive(Clone)]
pub(super) struct ParsedDecisionTable {
    pub(super) id: Option<String>,
    pub(super) title: String,
    pub(super) hit_policy: String,
    pub(super) description: String,
    pub(super) inputs: Vec<String>,
    pub(super) outputs: Vec<String>,
    pub(super) rules: Vec<ParsedDecisionRule>,
    pub(super) test_cases: Vec<ParsedDecisionTestCase>,
}

impl ParsedDecisionTable {
    fn headers(&self, include_annotations: bool) -> Vec<&str> {
        let mut headers = self
            .inputs
            .iter()
            .chain(&self.outputs)
            .map(String::as_str)
            .collect::<Vec<_>>();
        if include_annotations {
            headers.push("Annotation");
        }
        headers
    }

    fn rows(&self, include_annotations: bool) -> Vec<Vec<String>> {
        self.rules
            .iter()
            .map(|rule| {
                let mut row = Vec::with_capacity(
                    rule.when.len() + rule.then.len() + usize::from(include_annotations),
                );
                row.extend(rule.when.iter().cloned());
                row.extend(rule.then.iter().cloned());
                if include_annotations {
                    row.push(rule.annotation.clone());
                }
                row
            })
            .collect()
    }
}

pub(super) fn parse_decision_table(
    source: &str,
    title_override: Option<&str>,
) -> Result<ParsedDecisionTable, String> {
    let decision: Decisions = parse_yaml(source).map_err(|error| error.to_string())?;
    let col_count = decision.inputs.len()
        + decision.outputs.len()
        + usize::from(
            decision
                .rules
                .iter()
                .any(|rule| !rule.annotation.trim().is_empty()),
        );
    if decision.rules.len() > MAX_SPEC_ROWS
        || col_count.saturating_mul(decision.rules.len()) > 4_096
        || decision.test_cases.len() > MAX_SPEC_ROWS
    {
        return Err("decision table exceeds size limits".into());
    }
    let rules = decision
        .rules
        .into_iter()
        .map(|rule| {
            if rule.when.len() != decision.inputs.len() || rule.then.len() != decision.outputs.len()
            {
                return Err("a rule width does not match its input and output columns");
            }
            Ok(ParsedDecisionRule {
                id: rule
                    .id
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty()),
                when: rule.when.iter().map(repr).collect(),
                then: rule.then.iter().map(repr).collect(),
                annotation: rule.annotation,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if decision.inputs.is_empty() || decision.outputs.is_empty() || rules.is_empty() {
        return Err("expected inputs, outputs and at least one rule".into());
    }
    let test_cases = decision
        .test_cases
        .into_iter()
        .enumerate()
        .map(|(idx, tc)| ParsedDecisionTestCase {
            id: tc
                .id
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("TC-{}", idx + 1)),
            source: "inline".to_owned(),
            description: tc
                .description
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty()),
            raw_inputs: tc.inputs,
            expected: tc.expected,
        })
        .collect();
    let base_title = title_override.unwrap_or_else(|| {
        if decision.title.is_empty() {
            "Decision table"
        } else {
            &decision.title
        }
    });
    Ok(ParsedDecisionTable {
        id: decision
            .id
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        title: base_title.to_owned(),
        hit_policy: decision.hit_policy,
        description: decision.description,
        inputs: decision.inputs,
        outputs: decision.outputs,
        rules,
        test_cases,
    })
}

pub(super) fn decision_table(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let title_attr = nonempty_attr(attrs, "title");
    let decision = parse_decision_table(source, title_attr.as_deref())?;
    let has_annotations = decision
        .rules
        .iter()
        .any(|rule| !rule.annotation.trim().is_empty());
    let headers = decision.headers(has_annotations);
    let rows = decision.rows(has_annotations);
    let full_title = caption(&decision.title, &decision.hit_policy);
    let src_lang = detect_source_lang(source);
    let view = spec_layout.view(&full_title, source, src_lang, src_lang);
    let decision_id_attr = decision
        .id
        .as_deref()
        .map(|id| crate::analysis::spec_extract::entity_anchor_id("decision", id));
    let rule_ids: Vec<Option<String>> = decision
        .rules
        .iter()
        .enumerate()
        .map(|(idx, r)| {
            let rid =
                r.id.as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("rule-{}", idx + 1));
            Some(crate::analysis::spec_extract::entity_anchor_id(
                "rule", &rid,
            ))
        })
        .collect();
    let verification = verify_parsed_table(&decision, &[]);
    view.render_with_table(
        |html| {
            *html = super::table_with_ids(
                &full_title,
                &headers,
                rows.iter().cloned(),
                decision_id_attr.as_deref(),
                &rule_ids,
            );
            if !verification.test_results.is_empty() {
                html.push_str(&render_test_cases_table(&verification.test_results));
            }
            if !verification.findings.is_empty() {
                html.push_str(&render_findings_table(&verification.findings));
            }
            Ok(())
        },
        || {
            let inputs_joined = decision.inputs.join(", ");
            let outputs_joined = decision.outputs.join(", ");
            let rule_count = rows.len().to_string();
            let overview = [
                ("Hit policy", decision.hit_policy.as_str()),
                ("Description", decision.description.trim()),
                ("Inputs", inputs_joined.as_str()),
                ("Outputs", outputs_joined.as_str()),
                ("Rules", rule_count.as_str()),
            ];
            let mut columns = Vec::with_capacity(headers.len() + 1);
            columns.push("Rule");
            columns.extend(headers.iter().copied());
            let entries = rows
                .iter()
                .enumerate()
                .map(|(index, row)| Entry {
                    name: format!("Rule {}", index + 1),
                    cells: row.iter().cloned().map(Cell::Text).collect(),
                })
                .collect();
            let mut sec = Section::new("Rules", &columns, entries).with_entry_ids(rule_ids.clone());
            if let Some(ref did) = decision_id_attr {
                sec = sec.with_id(did.clone());
            }
            let mut sections = vec![sec];
            if let Some(test_sec) = test_cases_tree_section(&verification.test_results) {
                sections.push(test_sec);
            }
            if let Some(find_sec) = findings_tree_section(&verification.findings) {
                sections.push(find_sec);
            }
            Ok(view.render_tree(&overview, &sections))
        },
    )
}

fn caption(title: &str, policy: &str) -> String {
    if policy.is_empty() {
        title.into()
    } else {
        format!("{title} · {policy}")
    }
}

pub(super) fn parse_dmn_tables(
    source: &str,
    selected: Option<&str>,
) -> Result<Vec<ParsedDecisionTable>, String> {
    let xml = parse_xml(source, 8_192).map_err(|error| error.to_string())?;
    let root = xml.root_element();
    let ns = root
        .tag_name()
        .namespace()
        .ok_or("expected a DMN namespace")?;
    if root.tag_name().name() != "definitions" || !ns.contains("/DMN/") {
        return Err("expected DMN definitions".into());
    }
    let mut decisions = Vec::new();
    let mut total_rows = 0usize;
    for decision in root
        .children()
        .filter(|node| node.has_tag_name((ns, "decision")))
    {
        let decision_id = decision.attribute("id").map(str::to_owned);
        if selected.is_some_and(|id| decision_id.as_deref() != Some(id)) {
            continue;
        }
        let Some(body) = decision
            .children()
            .find(|node| node.has_tag_name((ns, "decisionTable")))
        else {
            continue;
        };
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        for column in body.children() {
            if column.tag_name().namespace() != Some(ns) {
                continue;
            }
            let name_opt = match column.tag_name().name() {
                "input" => Some(&mut inputs),
                "output" => Some(&mut outputs),
                _ => None,
            };
            if let Some(target_vec) = name_opt {
                let col_label = column
                    .attribute("label")
                    .or_else(|| column.attribute("name"))
                    .map(str::to_owned)
                    .or_else(|| {
                        column
                            .descendants()
                            .find(|node| node.has_tag_name((ns, "text")))
                            .map(element_text)
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or_else(|| column.tag_name().name().to_owned());
                target_vec.push(col_label);
            }
        }
        let col_count = inputs.len() + outputs.len();
        let mut rules = Vec::new();
        for rule in body
            .children()
            .filter(|node| node.has_tag_name((ns, "rule")))
        {
            let when = rule
                .children()
                .filter(|entry| entry.has_tag_name((ns, "inputEntry")))
                .map(|entry| {
                    entry
                        .children()
                        .find(|node| node.has_tag_name((ns, "text")))
                        .map(element_text)
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>();
            let then = rule
                .children()
                .filter(|entry| entry.has_tag_name((ns, "outputEntry")))
                .map(|entry| {
                    entry
                        .children()
                        .find(|node| node.has_tag_name((ns, "text")))
                        .map(element_text)
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>();
            if when.len() + then.len() != col_count {
                return Err("DMN rule width does not match the columns".into());
            }
            let annotation = rule
                .children()
                .find(|entry| entry.has_tag_name((ns, "description")))
                .map(element_text)
                .unwrap_or_default();
            rules.push(ParsedDecisionRule {
                id: rule.attribute("id").map(str::to_owned),
                when,
                then,
                annotation,
            });
        }
        total_rows += rules.len();
        if total_rows > MAX_SPEC_ROWS {
            return Err("DMN preview exceeds 1024 rules".into());
        }
        if col_count == 0 {
            return Err("DMN rule width does not match the columns".into());
        }
        let label = decision
            .attribute("name")
            .or(decision_id.as_deref())
            .unwrap_or("DMN")
            .to_owned();
        decisions.push(ParsedDecisionTable {
            id: decision_id,
            title: label,
            hit_policy: body.attribute("hitPolicy").unwrap_or("UNIQUE").to_owned(),
            description: String::new(),
            inputs,
            outputs,
            rules,
            test_cases: Vec::new(),
        });
    }
    if decisions.is_empty() {
        return Err("decision table was not found".into());
    }
    Ok(decisions)
}

pub(super) fn dmn(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let selected = attribute(attrs, "decision");
    let decisions = parse_dmn_tables(source, selected.as_deref())?;
    let total_rows: usize = decisions.iter().map(|d| d.rules.len()).sum();
    let dmn_findings: Vec<ExtractedFinding> = decisions
        .iter()
        .flat_map(|item| verify_parsed_table(item, &[]).findings)
        .collect();
    let title = if decisions.len() == 1 {
        caption(&decisions[0].title, &decisions[0].hit_policy)
    } else {
        "DMN".into()
    };
    let view = spec_layout.view(&title, source, "xml", "xml");
    view.render_with_table(
        |html| {
            for item in &decisions {
                let item_caption = caption(&item.title, &item.hit_policy);
                let headers = item.headers(false);
                let rows = item.rows(false);
                let did = item
                    .id
                    .as_deref()
                    .map(|id| crate::analysis::spec_extract::entity_anchor_id("decision", id));
                let rule_ids: Vec<Option<String>> = item
                    .rules
                    .iter()
                    .enumerate()
                    .map(|(idx, r)| {
                        let rid =
                            r.id.as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_owned)
                                .unwrap_or_else(|| format!("rule-{}", idx + 1));
                        Some(crate::analysis::spec_extract::entity_anchor_id(
                            "rule", &rid,
                        ))
                    })
                    .collect();
                html.push_str(&super::table_with_ids(
                    &item_caption,
                    &headers,
                    rows,
                    did.as_deref(),
                    &rule_ids,
                ));
            }
            if !dmn_findings.is_empty() {
                html.push_str(&render_findings_table(&dmn_findings));
            }
            Ok(())
        },
        || {
            let decision_count = decisions.len().to_string();
            let rule_count = total_rows.to_string();
            let overview = [
                ("Decisions", decision_count.as_str()),
                ("Rules", rule_count.as_str()),
            ];
            let mut sections = decisions
                .iter()
                .map(|item| {
                    let item_caption = caption(&item.title, &item.hit_policy);
                    let headers = item.headers(false);
                    let rows = item.rows(false);
                    let mut columns = Vec::with_capacity(headers.len() + 1);
                    columns.push("Rule");
                    columns.extend(headers);
                    let rule_ids: Vec<Option<String>> = item
                        .rules
                        .iter()
                        .enumerate()
                        .map(|(idx, r)| {
                            let rid =
                                r.id.as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| format!("rule-{}", idx + 1));
                            Some(crate::analysis::spec_extract::entity_anchor_id(
                                "rule", &rid,
                            ))
                        })
                        .collect();
                    let entries = rows
                        .into_iter()
                        .enumerate()
                        .map(|(index, row)| Entry {
                            name: format!("Rule {}", index + 1),
                            cells: row.into_iter().map(Cell::Text).collect(),
                        })
                        .collect();
                    let mut sec =
                        Section::new(item_caption, &columns, entries).with_entry_ids(rule_ids);
                    if let Some(ref did) = item.id {
                        sec = sec.with_id(crate::analysis::spec_extract::entity_anchor_id(
                            "decision", did,
                        ));
                    }
                    sec
                })
                .collect::<Vec<_>>();
            if let Some(find_sec) = findings_tree_section(&dmn_findings) {
                sections.push(find_sec);
            }
            Ok(view.render_tree(&overview, &sections))
        },
    )
}

fn summarize_table_plain_text(prefix: &str, tables: &[ParsedDecisionTable]) -> String {
    let first = &tables[0];
    let total_rules: usize = tables.iter().map(|t| t.rules.len()).sum();
    let mut out = if first.hit_policy.trim().is_empty() {
        format!("[{prefix}] {} ({total_rules} rules)", first.title)
    } else {
        format!(
            "[{prefix}] {} ({}, {total_rules} rules)",
            first.title, first.hit_policy
        )
    };
    let mut emitted = 0usize;
    for tbl in tables {
        let _ = write!(
            out,
            "\nInputs: {} | Outputs: {}",
            tbl.inputs.join(", "),
            tbl.outputs.join(", ")
        );
        for (idx, rule) in tbl.rules.iter().enumerate() {
            if emitted >= 40 {
                break;
            }
            let rid = rule
                .id
                .clone()
                .unwrap_or_else(|| format!("Rule {}", idx + 1));
            let line = format!(
                "{rid}: when [{}] => then [{}]",
                rule.when.join(", "),
                rule.then.join(", ")
            );
            let _ = write!(
                out,
                "\n・ {}",
                crate::util::truncate_single_line(&line, 180)
            );
            emitted += 1;
        }
    }
    out
}

pub(super) fn summarize_decision_table_plain_text(source: &str) -> Option<String> {
    let parsed = parse_decision_table(source, None).ok()?;
    Some(summarize_table_plain_text("Decision Table", &[parsed]))
}

pub(super) fn summarize_dmn_plain_text(source: &str) -> Option<String> {
    let parsed = parse_dmn_tables(source, None).ok()?;
    Some(summarize_table_plain_text("DMN", &parsed))
}

fn table_to_json_and_entities(
    tbl: &ParsedDecisionTable,
    entities: &mut Vec<crate::analysis::spec_extract::ExtractedEntity>,
) -> Value {
    if let Some(ref did) = tbl.id {
        entities.push(crate::analysis::spec_extract::ExtractedEntity {
            kind: "decision".into(),
            id: did.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "decision", did,
            )),
            label: Some(tbl.title.clone()),
            references: Vec::new(),
        });
    }
    let rules_json: Vec<Value> = tbl
        .rules
        .iter()
        .enumerate()
        .map(|(idx, rule)| {
            let rid = rule
                .id
                .clone()
                .unwrap_or_else(|| format!("rule-{}", idx + 1));
            entities.push(crate::analysis::spec_extract::ExtractedEntity {
                kind: "rule".into(),
                id: rid.clone(),
                anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                    "rule", &rid,
                )),
                label: (!rule.annotation.trim().is_empty()).then(|| rule.annotation.clone()),
                references: Vec::new(),
            });
            json!({
                "id": rule.id,
                "when": rule.when,
                "then": rule.then,
                "annotation": rule.annotation,
            })
        })
        .collect();
    json!({
        "id": tbl.id,
        "title": tbl.title,
        "hit_policy": tbl.hit_policy,
        "description": tbl.description,
        "inputs": tbl.inputs,
        "outputs": tbl.outputs,
        "rules": rules_json,
    })
}

pub(super) fn extract_decision_table(
    source: &str,
) -> crate::analysis::spec_extract::SpecBlockExtraction {
    match parse_decision_table(source, None) {
        Ok(tbl) => {
            let title = Some(tbl.title.clone());
            let mut entities = Vec::with_capacity(tbl.rules.len() + 1);
            let mut data = table_to_json_and_entities(&tbl, &mut entities);
            let verification = verify_parsed_table(&tbl, &[]);
            if (!verification.findings.is_empty() || !verification.test_results.is_empty())
                && let Some(obj) = data.as_object_mut()
                && let Ok(ver_json) = serde_json::to_value(&verification)
            {
                obj.insert("verification".to_owned(), ver_json);
            }
            crate::analysis::spec_extract::SpecBlockExtraction::ok(
                title,
                entities,
                verification.findings,
                data,
            )
        }
        Err(err) => crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    }
}

pub(super) fn extract_dmn(
    source: &str,
    attrs: &str,
) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let selected = attribute(attrs, "decision");
    match parse_dmn_tables(source, selected.as_deref()) {
        Ok(tables) => {
            let title = (tables.len() == 1)
                .then(|| tables[0].title.clone())
                .or_else(|| Some("DMN".into()));
            let mut entities = Vec::new();
            let mut findings = Vec::new();
            let list: Vec<Value> = tables
                .iter()
                .map(|tbl| {
                    let mut val = table_to_json_and_entities(tbl, &mut entities);
                    let ver = verify_parsed_table(tbl, &[]);
                    if !ver.findings.is_empty() {
                        findings.extend(ver.findings.iter().cloned());
                        if let Some(obj) = val.as_object_mut()
                            && let Ok(ver_json) = serde_json::to_value(&ver)
                        {
                            obj.insert("verification".to_owned(), ver_json);
                        }
                    }
                    val
                })
                .collect();
            crate::analysis::spec_extract::SpecBlockExtraction::ok(
                title,
                entities,
                findings,
                json!({ "decisions": list }),
            )
        }
        Err(err) => crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    }
}

fn element_text(node: roxmltree::Node<'_, '_>) -> String {
    node.children()
        .filter(roxmltree::Node::is_text)
        .filter_map(|child| child.text())
        .collect()
}

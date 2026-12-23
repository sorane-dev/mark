// SPDX-License-Identifier: MIT OR Apache-2.0

mod feel;

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::MetadataError;
use crate::analysis::spec_extract::ExtractedFinding;
use crate::disclosure::{Cell, Entry, Layout, Section};
use crate::fence::{attribute, nonempty_attr, parse_xml};
use crate::metadata::parse_yaml;

use feel::{
    Domain, FeelValue, NumSet, UnaryTest, eval_unary_test, feel_values_equal, json_to_feel_value,
    parse_feel_value, parse_unary_test,
};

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

/// Schema identifier emitted by [`verify_decision_tables`].
pub const DECISION_VERIFY_SCHEMA_VERSION: &str = "sorane-mark/decision-verify/v1";

/// Execution result of a single inline or linked decision-table test case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionTestResult {
    pub case_id: String,
    pub source: String,
    pub passed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub matched_rules: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<Vec<String>>,
    pub expected: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Verification report for one decision table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionTableVerification {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    pub hit_policy: String,
    pub rule_count: usize,
    pub findings: Vec<ExtractedFinding>,
    pub test_results: Vec<DecisionTestResult>,
    pub tests_passed: usize,
    pub tests_failed: usize,
    pub ok: bool,
}

/// Aggregate decision-table verification report for a Markdown document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionVerificationReport {
    pub schema_version: &'static str,
    pub tables: Vec<DecisionTableVerification>,
    pub total_tables: usize,
    pub total_tests: usize,
    pub tests_passed: usize,
    pub tests_failed: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub ok: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CollectAgg {
    List,
    Sum,
    Min,
    Max,
    Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HitPolicy {
    Unique,
    First,
    Any,
    Priority,
    RuleOrder,
    Collect(CollectAgg),
}

fn parse_hit_policy(raw: &str) -> HitPolicy {
    let norm = raw
        .trim()
        .to_ascii_uppercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match norm.as_str() {
        "" | "UNIQUE" | "U" => HitPolicy::Unique,
        "FIRST" | "F" => HitPolicy::First,
        "ANY" | "A" => HitPolicy::Any,
        "PRIORITY" | "P" | "OUTPUT ORDER" | "O" => HitPolicy::Priority,
        "RULE ORDER" | "R" => HitPolicy::RuleOrder,
        "COLLECT" | "C" => HitPolicy::Collect(CollectAgg::List),
        "C+" | "COLLECT+" | "COLLECT +" => HitPolicy::Collect(CollectAgg::Sum),
        "C<" | "COLLECT<" | "COLLECT <" => HitPolicy::Collect(CollectAgg::Min),
        "C>" | "COLLECT>" | "COLLECT >" => HitPolicy::Collect(CollectAgg::Max),
        "C#" | "COLLECT#" | "COLLECT #" => HitPolicy::Collect(CollectAgg::Count),
        _ => HitPolicy::Unique,
    }
}

fn rule_label(tbl: &ParsedDecisionTable, idx: usize) -> String {
    tbl.rules[idx]
        .id
        .clone()
        .unwrap_or_else(|| format!("Rule {}", idx + 1))
}

fn rule_outputs_equal(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| feel_values_equal(&parse_feel_value(x), &parse_feel_value(y)))
}

fn verify_parsed_table(
    tbl: &ParsedDecisionTable,
    external_cases: &[ParsedDecisionTestCase],
) -> DecisionTableVerification {
    let hp = parse_hit_policy(&tbl.hit_policy);
    let col_count = tbl.inputs.len();
    let parsed_rules: Vec<Vec<(UnaryTest, Domain)>> = tbl
        .rules
        .iter()
        .map(|rule| {
            rule.when
                .iter()
                .map(|cell| {
                    let test = parse_unary_test(cell);
                    let dom = Domain::from_test(&test);
                    (test, dom)
                })
                .collect()
        })
        .collect();

    let mut findings = Vec::new();
    let n = tbl.rules.len();

    for i in 0..n {
        for j in (i + 1)..n {
            let same_conds =
                (0..col_count).all(|c| parsed_rules[i][c].1.equivalent(&parsed_rules[j][c].1));
            let i_subsumes_j =
                (0..col_count).all(|c| parsed_rules[i][c].1.subsumes(&parsed_rules[j][c].1));
            let overlaps =
                (0..col_count).all(|c| parsed_rules[i][c].1.overlaps(&parsed_rules[j][c].1));
            let same_outputs = rule_outputs_equal(&tbl.rules[i].then, &tbl.rules[j].then);
            let li = rule_label(tbl, i);
            let lj = rule_label(tbl, j);

            if same_conds {
                if !same_outputs
                    && matches!(
                        hp,
                        HitPolicy::Unique | HitPolicy::Any | HitPolicy::First | HitPolicy::Priority
                    )
                {
                    findings.push(ExtractedFinding {
                        severity: "error".into(),
                        title: "Duplicate rule with conflicting outputs".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!(
                            "{li} and {lj} have identical conditions but different outputs ([{}] vs [{}])",
                            tbl.rules[i].then.join(", "),
                            tbl.rules[j].then.join(", ")
                        ),
                    });
                } else {
                    findings.push(ExtractedFinding {
                        severity: "warning".into(),
                        title: "Duplicate rule".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!("{lj} duplicates the conditions of {li}"),
                    });
                }
            } else if matches!(hp, HitPolicy::Unique | HitPolicy::First) && i_subsumes_j {
                if matches!(hp, HitPolicy::Unique) {
                    findings.push(ExtractedFinding {
                        severity: "error".into(),
                        title: "Overlapping rule subsumed by earlier rule".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!("{li} subsumes {lj}, violating UNIQUE hit policy"),
                    });
                } else {
                    findings.push(ExtractedFinding {
                        severity: "warning".into(),
                        title: "Unreachable rule shadowed by earlier rule".into(),
                        subject: lj.clone(),
                        detail: format!(
                            "{lj} is subsumed by earlier rule {li} under FIRST hit policy and can never match"
                        ),
                    });
                }
            } else if overlaps {
                if matches!(hp, HitPolicy::Unique) {
                    findings.push(ExtractedFinding {
                        severity: "error".into(),
                        title: "Overlapping rules in UNIQUE table".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!(
                            "{li} ([{}]) and {lj} ([{}]) overlap under UNIQUE hit policy",
                            tbl.rules[i].when.join(", "),
                            tbl.rules[j].when.join(", ")
                        ),
                    });
                } else if matches!(hp, HitPolicy::Any) && !same_outputs {
                    findings.push(ExtractedFinding {
                        severity: "error".into(),
                        title: "Overlapping rules with conflicting outputs in ANY table".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!(
                            "{li} and {lj} overlap with conflicting outputs ([{}] vs [{}])",
                            tbl.rules[i].then.join(", "),
                            tbl.rules[j].then.join(", ")
                        ),
                    });
                }
            }
        }
    }

    if col_count == 1 && n >= 2 && (0..n).all(|i| parsed_rules[i][0].1.is_purely_numeric()) {
        let mut covered = NumSet::empty();
        for row in &parsed_rules {
            covered = covered.union(&row[0].1.nums);
        }
        for gap in covered.interior_gaps() {
            findings.push(ExtractedFinding {
                severity: "warning".into(),
                title: "Uncovered numeric range gap".into(),
                subject: tbl.inputs[0].clone(),
                detail: format!("Values in {gap} do not match any rule"),
            });
        }
    }

    let mut test_results = Vec::with_capacity(tbl.test_cases.len() + external_cases.len());
    for tc in tbl.test_cases.iter().chain(external_cases.iter()) {
        test_results.push(run_decision_test_case(tbl, &parsed_rules, hp, tc));
    }
    let tests_passed = test_results.iter().filter(|r| r.passed).count();
    let tests_failed = test_results.len() - tests_passed;
    let has_error = findings.iter().any(|f| f.severity == "error");

    DecisionTableVerification {
        id: tbl.id.clone(),
        title: tbl.title.clone(),
        hit_policy: tbl.hit_policy.clone(),
        rule_count: n,
        findings,
        test_results,
        tests_passed,
        tests_failed,
        ok: !has_error && tests_failed == 0,
    }
}

fn normalize_test_inputs(raw: Option<&Value>, cols: &[String]) -> Result<Vec<FeelValue>, String> {
    let Some(val) = raw else {
        return Err("missing test case inputs".to_owned());
    };
    match val {
        Value::Array(arr) => {
            if arr.len() != cols.len() {
                return Err(format!("expected {} inputs, got {}", cols.len(), arr.len()));
            }
            Ok(arr.iter().map(json_to_feel_value).collect())
        }
        Value::Object(map) => {
            let mut out = Vec::with_capacity(cols.len());
            for col in cols {
                let Some(v) = map.get(col) else {
                    return Err(format!("missing input column `{col}`"));
                };
                out.push(json_to_feel_value(v));
            }
            Ok(out)
        }
        scalar if cols.len() == 1 => Ok(vec![json_to_feel_value(scalar)]),
        _ => Err(format!("expected {} inputs", cols.len())),
    }
}

fn expected_display(raw: Option<&Value>, cols: &[String]) -> Vec<String> {
    let Some(val) = raw else {
        return Vec::new();
    };
    match val {
        Value::Array(arr) => arr.iter().map(repr).collect(),
        Value::Object(map) => cols
            .iter()
            .map(|c| map.get(c).map(repr).unwrap_or_default())
            .collect(),
        other => vec![repr(other)],
    }
}

fn parse_expected_single_row(
    raw: Option<&Value>,
    cols: &[String],
) -> Result<Vec<FeelValue>, String> {
    let Some(val) = raw else {
        return Err("missing expected output".to_owned());
    };
    match val {
        Value::Array(arr) => {
            if arr.len() != cols.len() {
                return Err(format!(
                    "expected {} outputs, got {}",
                    cols.len(),
                    arr.len()
                ));
            }
            Ok(arr.iter().map(json_to_feel_value).collect())
        }
        Value::Object(map) => {
            let mut out = Vec::with_capacity(cols.len());
            for col in cols {
                let Some(v) = map.get(col) else {
                    return Err(format!("missing expected output column `{col}`"));
                };
                out.push(json_to_feel_value(v));
            }
            Ok(out)
        }
        scalar if cols.len() == 1 => Ok(vec![json_to_feel_value(scalar)]),
        _ => Err(format!("expected {} outputs", cols.len())),
    }
}

fn rows_match_expected(actual_row: &[String], expected: &[FeelValue]) -> bool {
    actual_row.len() == expected.len()
        && actual_row
            .iter()
            .zip(expected)
            .all(|(a, e)| feel_values_equal(&parse_feel_value(a), e))
}

fn run_decision_test_case(
    tbl: &ParsedDecisionTable,
    parsed_rules: &[Vec<(UnaryTest, Domain)>],
    hp: HitPolicy,
    tc: &ParsedDecisionTestCase,
) -> DecisionTestResult {
    let expected_disp = expected_display(tc.expected.as_ref(), &tbl.outputs);
    let inputs = match normalize_test_inputs(tc.raw_inputs.as_ref(), &tbl.inputs) {
        Ok(v) => v,
        Err(msg) => {
            return DecisionTestResult {
                case_id: tc.id.clone(),
                source: tc.source.clone(),
                passed: false,
                description: tc.description.clone(),
                matched_rules: Vec::new(),
                actual: None,
                expected: expected_disp,
                message: Some(msg),
            };
        }
    };

    let matched_indices: Vec<usize> = parsed_rules
        .iter()
        .enumerate()
        .filter_map(|(idx, conds)| {
            conds
                .iter()
                .zip(&inputs)
                .all(|((test, _), val)| eval_unary_test(test, val))
                .then_some(idx)
        })
        .collect();
    let matched_rules: Vec<String> = matched_indices
        .iter()
        .map(|&idx| rule_label(tbl, idx))
        .collect();

    match hp {
        HitPolicy::Unique => {
            if matched_indices.is_empty() {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched".to_owned()),
                };
            }
            if matched_indices.len() > 1 {
                let first_out = tbl.rules[matched_indices[0]].then.clone();
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(first_out),
                    expected: expected_disp,
                    message: Some(format!(
                        "UNIQUE hit policy violated: {} rules matched",
                        matched_indices.len()
                    )),
                };
            }
            let actual = tbl.rules[matched_indices[0]].then.clone();
            match parse_expected_single_row(tc.expected.as_ref(), &tbl.outputs) {
                Ok(exp_vals) => {
                    let passed = rows_match_expected(&actual, &exp_vals);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed)
                            .then(|| "actual output does not match expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::First | HitPolicy::Priority => {
            let Some(&first_idx) = matched_indices.first() else {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched".to_owned()),
                };
            };
            let actual = tbl.rules[first_idx].then.clone();
            match parse_expected_single_row(tc.expected.as_ref(), &tbl.outputs) {
                Ok(exp_vals) => {
                    let passed = rows_match_expected(&actual, &exp_vals);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed)
                            .then(|| "actual output does not match expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::Any => {
            let Some(&first_idx) = matched_indices.first() else {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched".to_owned()),
                };
            };
            let actual = tbl.rules[first_idx].then.clone();
            if matched_indices[1..]
                .iter()
                .any(|&idx| !rule_outputs_equal(&actual, &tbl.rules[idx].then))
            {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(
                        "ANY hit policy violated: matching rules have conflicting outputs"
                            .to_owned(),
                    ),
                };
            }
            match parse_expected_single_row(tc.expected.as_ref(), &tbl.outputs) {
                Ok(exp_vals) => {
                    let passed = rows_match_expected(&actual, &exp_vals);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed)
                            .then(|| "actual output does not match expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::Collect(CollectAgg::Count) => {
            let actual_num = FeelValue::Number(matched_indices.len() as f64);
            let actual = vec![matched_indices.len().to_string()];
            let exp_val = match tc.expected.as_ref() {
                Some(Value::Array(arr)) if arr.len() == 1 => Ok(json_to_feel_value(&arr[0])),
                Some(v) if !matches!(v, Value::Array(_) | Value::Object(_)) => {
                    Ok(json_to_feel_value(v))
                }
                _ => Err("expected numeric count for COLLECT#".to_owned()),
            };
            match exp_val {
                Ok(ev) => {
                    let passed = feel_values_equal(&actual_num, &ev);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed).then(|| "match count did not equal expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::Collect(agg @ (CollectAgg::Sum | CollectAgg::Min | CollectAgg::Max)) => {
            if matched_indices.is_empty() {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched for aggregation".to_owned()),
                };
            }
            let nums: Result<Vec<f64>, String> = matched_indices
                .iter()
                .map(|&idx| match parse_feel_value(&tbl.rules[idx].then[0]) {
                    FeelValue::Number(x) => Ok(x),
                    _ => Err("aggregation requires numeric outputs".to_owned()),
                })
                .collect();
            let val = match nums {
                Ok(vs) => match agg {
                    CollectAgg::Sum => vs.into_iter().sum::<f64>(),
                    CollectAgg::Min => vs.into_iter().fold(f64::INFINITY, f64::min),
                    CollectAgg::Max => vs.into_iter().fold(f64::NEG_INFINITY, f64::max),
                    _ => unreachable!(),
                },
                Err(msg) => {
                    return DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed: false,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: None,
                        expected: expected_disp,
                        message: Some(msg),
                    };
                }
            };
            let val_str = if val.fract() == 0.0 && val.abs() < 1e15 {
                format!("{}", val as i64)
            } else {
                format!("{val}")
            };
            let actual = vec![val_str];
            let exp_val = match tc.expected.as_ref() {
                Some(Value::Array(arr)) if arr.len() == 1 => Ok(json_to_feel_value(&arr[0])),
                Some(v) if !matches!(v, Value::Array(_) | Value::Object(_)) => {
                    Ok(json_to_feel_value(v))
                }
                _ => Err("expected numeric value for COLLECT aggregation".to_owned()),
            };
            match exp_val {
                Ok(ev) => {
                    let passed = feel_values_equal(&FeelValue::Number(val), &ev);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed)
                            .then(|| "aggregated output did not match expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::Collect(CollectAgg::List) | HitPolicy::RuleOrder => {
            if matched_indices.is_empty()
                && !matches!(tc.expected.as_ref(), Some(Value::Array(a)) if a.is_empty())
            {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched".to_owned()),
                };
            }
            let flat_actual: Vec<String> = matched_indices
                .iter()
                .flat_map(|&idx| tbl.rules[idx].then.iter().cloned())
                .collect();
            let passed = match tc.expected.as_ref() {
                Some(Value::Array(items)) => {
                    if items.iter().all(Value::is_array) {
                        items.len() == matched_indices.len()
                            && items.iter().zip(&matched_indices).all(|(row_val, &idx)| {
                                parse_expected_single_row(Some(row_val), &tbl.outputs)
                                    .is_ok_and(|ev| rows_match_expected(&tbl.rules[idx].then, &ev))
                            })
                    } else if tbl.outputs.len() == 1 {
                        items.len() == matched_indices.len()
                            && items.iter().zip(&matched_indices).all(|(v, &idx)| {
                                feel_values_equal(
                                    &parse_feel_value(&tbl.rules[idx].then[0]),
                                    &json_to_feel_value(v),
                                )
                            })
                    } else if matched_indices.len() == 1 {
                        parse_expected_single_row(tc.expected.as_ref(), &tbl.outputs).is_ok_and(
                            |ev| rows_match_expected(&tbl.rules[matched_indices[0]].then, &ev),
                        )
                    } else {
                        false
                    }
                }
                Some(other) => {
                    matched_indices.len() == 1
                        && parse_expected_single_row(Some(other), &tbl.outputs).is_ok_and(|ev| {
                            rows_match_expected(&tbl.rules[matched_indices[0]].then, &ev)
                        })
                }
                None => false,
            };
            DecisionTestResult {
                case_id: tc.id.clone(),
                source: tc.source.clone(),
                passed,
                description: tc.description.clone(),
                matched_rules,
                actual: Some(flat_actual),
                expected: expected_disp,
                message: (!passed).then(|| "collected outputs did not match expected".to_owned()),
            }
        }
    }
}

fn target_matches_table(raw_ref: &str, tbl: &ParsedDecisionTable) -> bool {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return false;
    }
    let stripped = trimmed
        .strip_prefix("decision:")
        .or_else(|| trimmed.strip_prefix("rule:"))
        .unwrap_or(trimmed)
        .trim();
    let fragment = stripped.split('#').next_back().unwrap_or(stripped).trim();
    if let Some(ref did) = tbl.id {
        let did_anchor = crate::analysis::spec_extract::entity_anchor_id("decision", did);
        if stripped == did || fragment == did || fragment == did_anchor {
            return true;
        }
    }
    stripped == tbl.title
}

fn extract_external_test_cases(
    source: &str,
    attrs: &str,
    tables: &[ParsedDecisionTable],
) -> Vec<(usize, ParsedDecisionTestCase)> {
    let Ok(val) = parse_yaml::<Value>(source) else {
        return Vec::new();
    };
    let fence_target = attribute(attrs, "decision")
        .or_else(|| attribute(attrs, "target"))
        .or_else(|| attribute(attrs, "verifies"));
    let container_target = val
        .as_object()
        .and_then(|o| {
            o.get("decision")
                .or_else(|| o.get("target"))
                .or_else(|| o.get("verifies"))
        })
        .and_then(Value::as_str);

    let items: Vec<&Value> = match &val {
        Value::Array(arr) => arr.iter().collect(),
        Value::Object(map) => {
            if let Some(arr) = ["vectors", "test_cases", "tests", "cases", "items"]
                .iter()
                .find_map(|k| map.get(*k).and_then(Value::as_array))
            {
                arr.iter().collect()
            } else if map.contains_key("inputs") || map.contains_key("input") {
                vec![&val]
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };

    let mut out = Vec::new();
    for (idx, item) in items.into_iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let raw_inputs = obj.get("inputs").or_else(|| obj.get("input")).cloned();
        let expected = obj
            .get("expected")
            .or_else(|| obj.get("expect"))
            .or_else(|| obj.get("outputs"))
            .or_else(|| obj.get("output"))
            .cloned();
        if raw_inputs.is_none() || expected.is_none() {
            continue;
        }
        let link = obj
            .get("decision")
            .or_else(|| obj.get("target"))
            .or_else(|| obj.get("verifies"))
            .and_then(Value::as_str)
            .or(container_target)
            .or(fence_target.as_deref());
        let Some(target) = link else {
            continue;
        };
        let Some((table_idx, _)) = tables
            .iter()
            .enumerate()
            .find(|(_, tbl)| target_matches_table(target, tbl))
        else {
            continue;
        };
        let id = obj
            .get("id")
            .or_else(|| obj.get("name"))
            .or_else(|| obj.get("title"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("TV-{}", idx + 1));
        let description = obj
            .get("description")
            .or_else(|| obj.get("note"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        out.push((
            table_idx,
            ParsedDecisionTestCase {
                id,
                source: "test-vectors".to_owned(),
                description,
                raw_inputs,
                expected,
            },
        ));
    }
    out
}

/// Verify all `decision-table` and `dmn` blocks (plus linked `test-vectors`) in Markdown.
///
/// Evaluates FEEL unary tests for inline `test_cases:` and external `test-vectors` blocks
/// linked via `decision` / `target` / `verifies`, alongside static overlap/duplicate/unreachable/gap checks.
pub fn verify_decision_tables(
    source: &str,
    options: &crate::RenderOptions,
) -> Result<DecisionVerificationReport, MetadataError> {
    let analyzed = crate::analyze(source, options)?;
    enum TableSlot {
        Parsed,
        Failed(DecisionTableVerification),
    }

    let mut slots = Vec::new();
    let mut parsed_tables = Vec::new();
    let mut parsed_to_slot = Vec::new();

    for fence in &analyzed.fences {
        let Some((resolved, attrs)) = crate::fence::resolve_spec_fence(&fence.info) else {
            continue;
        };
        match resolved.canonical {
            "decision-table" => {
                let title_attr = nonempty_attr(attrs, "title");
                match parse_decision_table(&fence.source, title_attr.as_deref()) {
                    Ok(tbl) => {
                        let slot_idx = slots.len();
                        parsed_to_slot.push(slot_idx);
                        parsed_tables.push(tbl);
                        slots.push(TableSlot::Parsed);
                    }
                    Err(err) => {
                        slots.push(TableSlot::Failed(DecisionTableVerification {
                            id: None,
                            title: title_attr.unwrap_or_else(|| "Decision table".to_owned()),
                            hit_policy: String::new(),
                            rule_count: 0,
                            findings: vec![ExtractedFinding {
                                severity: "error".into(),
                                title: "Decision table parse error".into(),
                                subject: "decision-table".into(),
                                detail: err,
                            }],
                            test_results: Vec::new(),
                            tests_passed: 0,
                            tests_failed: 0,
                            ok: false,
                        }));
                    }
                }
            }
            "dmn" => {
                let selected = attribute(attrs, "decision");
                match parse_dmn_tables(&fence.source, selected.as_deref()) {
                    Ok(dmn_tables) => {
                        for tbl in dmn_tables {
                            let slot_idx = slots.len();
                            parsed_to_slot.push(slot_idx);
                            parsed_tables.push(tbl);
                            slots.push(TableSlot::Parsed);
                        }
                    }
                    Err(err) => {
                        slots.push(TableSlot::Failed(DecisionTableVerification {
                            id: selected,
                            title: "DMN".into(),
                            hit_policy: String::new(),
                            rule_count: 0,
                            findings: vec![ExtractedFinding {
                                severity: "error".into(),
                                title: "DMN parse error".into(),
                                subject: "dmn".into(),
                                detail: err,
                            }],
                            test_results: Vec::new(),
                            tests_passed: 0,
                            tests_failed: 0,
                            ok: false,
                        }));
                    }
                }
            }
            _ => {}
        }
    }

    let mut attached: Vec<Vec<ParsedDecisionTestCase>> = vec![Vec::new(); parsed_tables.len()];
    for fence in &analyzed.fences {
        let Some((resolved, attrs)) = crate::fence::resolve_spec_fence(&fence.info) else {
            continue;
        };
        if resolved.canonical == "test-vectors" {
            for (tbl_idx, tc) in extract_external_test_cases(&fence.source, attrs, &parsed_tables) {
                attached[tbl_idx].push(tc);
            }
        }
    }

    let mut parsed_iter = parsed_tables
        .iter()
        .zip(attached.iter())
        .enumerate()
        .peekable();
    let mut verifications = Vec::with_capacity(slots.len());
    for (slot_idx, slot) in slots.into_iter().enumerate() {
        match slot {
            TableSlot::Failed(v) => verifications.push(v),
            TableSlot::Parsed => {
                if let Some((p_idx, (tbl, ext))) = parsed_iter.next() {
                    debug_assert_eq!(parsed_to_slot[p_idx], slot_idx);
                    verifications.push(verify_parsed_table(tbl, ext));
                }
            }
        }
    }

    let total_tables = verifications.len();
    let total_tests: usize = verifications.iter().map(|t| t.test_results.len()).sum();
    let tests_passed: usize = verifications.iter().map(|t| t.tests_passed).sum();
    let tests_failed: usize = verifications.iter().map(|t| t.tests_failed).sum();
    let error_count: usize = verifications
        .iter()
        .flat_map(|t| &t.findings)
        .filter(|f| f.severity == "error")
        .count();
    let warning_count: usize = verifications
        .iter()
        .flat_map(|t| &t.findings)
        .filter(|f| f.severity == "warning")
        .count();
    let ok = verifications.iter().all(|t| t.ok);

    Ok(DecisionVerificationReport {
        schema_version: DECISION_VERIFY_SCHEMA_VERSION,
        tables: verifications,
        total_tables,
        total_tests,
        tests_passed,
        tests_failed,
        error_count,
        warning_count,
        ok,
    })
}

fn render_test_cases_table(results: &[DecisionTestResult]) -> String {
    let rows = results.iter().map(|r| {
        vec![
            r.case_id.clone(),
            r.expected.join(", "),
            r.actual
                .as_ref()
                .map(|a| a.join(", "))
                .unwrap_or_else(|| "-".into()),
            if r.passed {
                "PASS".into()
            } else {
                "FAIL".into()
            },
            r.message
                .clone()
                .unwrap_or_else(|| r.matched_rules.join(", ")),
        ]
    });
    super::table(
        "Test Cases",
        &["Case", "Expected", "Actual", "Result", "Details"],
        rows,
    )
}

fn render_findings_table(findings: &[ExtractedFinding]) -> String {
    let rows = findings.iter().map(|f| {
        vec![
            f.severity.to_ascii_uppercase(),
            f.title.clone(),
            f.subject.clone(),
            f.detail.clone(),
        ]
    });
    super::table(
        "Verification Findings",
        &["Severity", "Finding", "Subject", "Detail"],
        rows,
    )
}

fn test_cases_tree_section(results: &[DecisionTestResult]) -> Option<Section> {
    (!results.is_empty()).then(|| {
        let entries = results
            .iter()
            .map(|r| Entry {
                name: r.case_id.clone(),
                cells: vec![
                    Cell::Text(r.expected.join(", ")),
                    Cell::Text(
                        r.actual
                            .as_ref()
                            .map(|a| a.join(", "))
                            .unwrap_or_else(|| "-".into()),
                    ),
                    Cell::Text(if r.passed {
                        "PASS".into()
                    } else {
                        "FAIL".into()
                    }),
                    Cell::Text(
                        r.message
                            .clone()
                            .unwrap_or_else(|| r.matched_rules.join(", ")),
                    ),
                ],
            })
            .collect();
        Section::new(
            "Test Cases",
            &["Case", "Expected", "Actual", "Result", "Details"],
            entries,
        )
    })
}

fn findings_tree_section(findings: &[ExtractedFinding]) -> Option<Section> {
    (!findings.is_empty()).then(|| {
        let entries = findings
            .iter()
            .map(|f| Entry {
                name: f.title.clone(),
                cells: vec![
                    Cell::Text(f.severity.to_ascii_uppercase()),
                    Cell::Text(f.subject.clone()),
                    Cell::Text(f.detail.clone()),
                ],
            })
            .collect();
        Section::new(
            "Verification Findings",
            &["Finding", "Severity", "Subject", "Detail"],
            entries,
        )
    })
}

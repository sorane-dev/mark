// SPDX-License-Identifier: MIT OR Apache-2.0

use serde::Deserialize;
use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::{attribute, nonempty_attr, parse_xml, table};
use crate::metadata::parse_yaml;

use super::{MAX_SPEC_ROWS, Rendered, detect_source_lang, repr};

#[derive(Deserialize)]
struct Decisions {
    #[serde(default)]
    title: String,
    #[serde(default)]
    hit_policy: String,
    #[serde(default)]
    description: String,
    inputs: Vec<String>,
    outputs: Vec<String>,
    rules: Vec<DecisionRule>,
}

#[derive(Deserialize)]
struct DecisionRule {
    when: Vec<Value>,
    then: Vec<Value>,
    #[serde(default, alias = "note", alias = "description")]
    annotation: String,
}

pub(super) fn decision_table(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let title_attr = nonempty_attr(attrs, "title");
    let decision: Decisions = parse_yaml(source).map_err(|error| error.to_string())?;
    let has_annotations = decision
        .rules
        .iter()
        .any(|rule| !rule.annotation.trim().is_empty());
    let mut headers = decision
        .inputs
        .iter()
        .chain(&decision.outputs)
        .map(String::as_str)
        .collect::<Vec<_>>();
    if has_annotations {
        headers.push("Annotation");
    }
    if decision.rules.len() > MAX_SPEC_ROWS
        || headers.len().saturating_mul(decision.rules.len()) > 4_096
    {
        return Err("decision table exceeds size limits".into());
    }
    let rows = decision
        .rules
        .iter()
        .map(|rule| {
            if rule.when.len() != decision.inputs.len() || rule.then.len() != decision.outputs.len()
            {
                return Err("a rule width does not match its input and output columns");
            }
            let mut row: Vec<String> = rule.when.iter().chain(&rule.then).map(repr).collect();
            if has_annotations {
                row.push(rule.annotation.clone());
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if decision.inputs.is_empty() || decision.outputs.is_empty() || rows.is_empty() {
        return Err("expected inputs, outputs and at least one rule".into());
    }
    let base_title = title_attr.as_deref().unwrap_or_else(|| {
        if decision.title.is_empty() {
            "Decision table"
        } else {
            &decision.title
        }
    });
    let full_title = caption(base_title, &decision.hit_policy);
    let src_lang = detect_source_lang(source);
    let config = RenderConfig {
        prefix: "spec",
        title: &full_title,
        source,
        source_lang: src_lang,
        source_label: source_label_for_lang(src_lang),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut html = table(&full_title, &headers, rows);
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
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
            columns.push("Rule".into());
            columns.extend(headers.into_iter().map(str::to_owned));
            let entries = rows
                .into_iter()
                .enumerate()
                .map(|(index, row)| Entry {
                    name: format!("Rule {}", index + 1),
                    cells: row.into_iter().map(Cell::Text).collect(),
                })
                .collect();
            let sections = [Section {
                title: "Rules".into(),
                columns,
                entries,
            }];
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn caption(title: &str, policy: &str) -> String {
    if policy.is_empty() {
        title.into()
    } else {
        format!("{title} · {policy}")
    }
}

pub(super) fn dmn(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let selected = attribute(attrs, "decision");
    let xml = parse_xml(source, 8_192).map_err(|error| error.to_string())?;
    let root = xml.root_element();
    let ns = root
        .tag_name()
        .namespace()
        .ok_or("expected a DMN namespace")?;
    if root.tag_name().name() != "definitions" || !ns.contains("/DMN/") {
        return Err("expected DMN definitions".into());
    }
    struct DecisionData {
        caption: String,
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    }
    let mut decisions = Vec::new();
    let mut total_rows = 0usize;
    for decision in root
        .children()
        .filter(|node| node.has_tag_name((ns, "decision")))
    {
        if selected
            .as_deref()
            .is_some_and(|id| decision.attribute("id") != Some(id))
        {
            continue;
        }
        let Some(body) = decision
            .children()
            .find(|node| node.has_tag_name((ns, "decisionTable")))
        else {
            continue;
        };
        let headers = body
            .children()
            .filter_map(|column| match column.tag_name().name() {
                "input" | "output" if column.tag_name().namespace() == Some(ns) => Some(
                    column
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
                        .unwrap_or_else(|| column.tag_name().name().to_owned()),
                ),
                _ => None,
            })
            .collect::<Vec<_>>();
        let rows = body
            .children()
            .filter(|node| node.has_tag_name((ns, "rule")))
            .map(|rule| {
                rule.children()
                    .filter(|entry| {
                        entry.has_tag_name((ns, "inputEntry"))
                            || entry.has_tag_name((ns, "outputEntry"))
                    })
                    .map(|entry| {
                        entry
                            .children()
                            .find(|node| node.has_tag_name((ns, "text")))
                            .map(element_text)
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        total_rows += rows.len();
        if total_rows > MAX_SPEC_ROWS {
            return Err("DMN preview exceeds 1024 rules".into());
        }
        if headers.is_empty() || rows.iter().any(|row| row.len() != headers.len()) {
            return Err("DMN rule width does not match the columns".into());
        }
        let label = decision
            .attribute("name")
            .or_else(|| decision.attribute("id"))
            .unwrap_or("DMN");
        decisions.push(DecisionData {
            caption: caption(label, body.attribute("hitPolicy").unwrap_or("UNIQUE")),
            headers,
            rows,
        });
    }
    if decisions.is_empty() {
        return Err("decision table was not found".into());
    }
    let title = if decisions.len() == 1 {
        decisions[0].caption.clone()
    } else {
        "DMN".into()
    };
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "xml",
        source_label: source_label_for_lang("xml"),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut html = String::new();
            for item in &decisions {
                let header_refs = item.headers.iter().map(String::as_str).collect::<Vec<_>>();
                html.push_str(&table(&item.caption, &header_refs, item.rows.clone()));
            }
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let decision_count = decisions.len().to_string();
            let rule_count = total_rows.to_string();
            let overview = [
                ("Decisions", decision_count.as_str()),
                ("Rules", rule_count.as_str()),
            ];
            let sections = decisions
                .into_iter()
                .map(|item| {
                    let mut columns = Vec::with_capacity(item.headers.len() + 1);
                    columns.push("Rule".into());
                    columns.extend(item.headers);
                    let entries = item
                        .rows
                        .into_iter()
                        .enumerate()
                        .map(|(index, row)| Entry {
                            name: format!("Rule {}", index + 1),
                            cells: row.into_iter().map(Cell::Text).collect(),
                        })
                        .collect();
                    Section {
                        title: item.caption,
                        columns,
                        entries,
                    }
                })
                .collect::<Vec<_>>();
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn element_text(node: roxmltree::Node<'_, '_>) -> String {
    node.children()
        .filter(roxmltree::Node::is_text)
        .filter_map(|child| child.text())
        .collect()
}

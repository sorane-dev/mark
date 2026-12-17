// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::{
    MAX_SPEC_ROWS, Rendered, attribute, items, join_nonempty, nonempty_attr,
    render_disclosure_view, text,
};

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let root: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
    let version = text(&root["version"]);
    let runs = root["runs"]
        .as_array()
        .filter(|runs| !runs.is_empty())
        .ok_or("expected a SARIF 2.1.0 JSON document with runs")?;
    if version != "2.1.0" {
        return Err("expected SARIF version 2.1.0".into());
    }

    let view = attribute(attrs, "view").unwrap_or_else(|| "findings".into());
    if !matches!(view.as_str(), "findings" | "rules" | "all") {
        return Err("expected view=findings, rules, or all".into());
    }
    let level_filter = attribute(attrs, "level");
    if let Some(ref level) = level_filter
        && !matches!(level.as_str(), "error" | "warning" | "note" | "none")
    {
        return Err("expected level=error, warning, note, or none".into());
    }
    let rule_filter = attribute(attrs, "rule");
    let layout = parse_layout(attrs, Layout::Tree, true)?;
    let include_source = parse_include_source(attrs)?;

    let mut tool_names = Vec::new();
    let mut findings = Vec::new();
    let mut total_results = 0usize;
    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    let mut note_count = 0usize;
    let mut rules_catalog: BTreeMap<String, (&str, &str, String, &str)> = BTreeMap::new();

    for run in runs {
        let driver = &run["tool"]["driver"];
        let driver_label = join_nonempty(&[text(&driver["name"]), text(&driver["version"])], " ");
        if !driver_label.is_empty() && !tool_names.contains(&driver_label) {
            tool_names.push(driver_label.clone());
        }

        let driver_rules: Vec<&Value> = items(&driver["rules"]).collect();
        let mut rules_by_id: HashMap<&str, &Value> = HashMap::new();
        for rule in driver_rules
            .iter()
            .copied()
            .chain(items(&run["tool"]["extensions"]).flat_map(|ext| items(&ext["rules"])))
        {
            let id = text(&rule["id"]);
            if !id.is_empty() {
                rules_by_id.entry(id).or_insert(rule);
                let name = text(&rule["name"]);
                let default_level = text(&rule["defaultConfiguration"]["level"]);
                let desc = join_nonempty(
                    &[
                        text(&rule["shortDescription"]["text"]),
                        text(&rule["fullDescription"]["text"]),
                    ],
                    " — ",
                );
                let help = text(&rule["helpUri"]);
                rules_catalog
                    .entry(id.to_owned())
                    .or_insert((name, default_level, desc, help));
                if rules_catalog.len() > MAX_SPEC_ROWS {
                    return Err("SARIF preview exceeds 1024 rules".into());
                }
            }
        }

        for result in items(&run["results"]) {
            total_results += 1;
            if total_results > MAX_SPEC_ROWS {
                return Err("SARIF preview exceeds 1024 results".into());
            }

            fn nonempty_str(v: &Value) -> Option<&str> {
                v.as_str().filter(|s| !s.trim().is_empty())
            }

            let rule_index = result["rule"]["toolComponent"]["index"]
                .as_u64()
                .and_then(|ext_idx| usize::try_from(ext_idx).ok())
                .and_then(|ext_idx| {
                    let r_idx = result["rule"]["index"]
                        .as_u64()
                        .or_else(|| result["ruleIndex"].as_u64())
                        .and_then(|idx| usize::try_from(idx).ok())?;
                    items(&run["tool"]["extensions"])
                        .nth(ext_idx)
                        .and_then(|ext| items(&ext["rules"]).nth(r_idx))
                })
                .or_else(|| {
                    result["ruleIndex"]
                        .as_u64()
                        .or_else(|| result["rule"]["index"].as_u64())
                        .and_then(|idx| usize::try_from(idx).ok())
                        .and_then(|idx| driver_rules.get(idx).copied())
                });

            let rule_id = nonempty_str(&result["ruleId"])
                .or_else(|| nonempty_str(&result["rule"]["id"]))
                .or_else(|| rule_index.and_then(|rule| nonempty_str(&rule["id"])))
                .unwrap_or("(unspecified)");

            let rule_meta = rule_index.or_else(|| rules_by_id.get(rule_id).copied());
            let kind = nonempty_str(&result["kind"]).unwrap_or("fail");
            let level = nonempty_str(&result["level"])
                .or_else(|| {
                    (kind == "fail")
                        .then(|| {
                            rule_meta.and_then(|rule| {
                                nonempty_str(&rule["defaultConfiguration"]["level"])
                            })
                        })
                        .flatten()
                })
                .unwrap_or(if kind == "fail" { "warning" } else { "none" });

            match level {
                "error" => error_count += 1,
                "warning" => warning_count += 1,
                "note" => note_count += 1,
                _ => {}
            }

            if level_filter
                .as_deref()
                .is_some_and(|wanted| wanted != level)
            {
                continue;
            }
            if rule_filter
                .as_deref()
                .is_some_and(|wanted| wanted != rule_id)
            {
                continue;
            }

            let suppressed = result["suppressions"].as_array().is_some_and(|list| {
                list.iter()
                    .any(|s| s["status"].as_str().is_none_or(|st| st == "accepted"))
            });
            let level_display = if suppressed {
                format!("{level} [suppressed]")
            } else {
                level.to_owned()
            };

            let message = first_nonempty(
                text(&result["message"]["text"]),
                text(&result["message"]["markdown"]),
            )
            .to_owned();
            let physical = &result["locations"][0]["physicalLocation"];
            let location = format_location(physical);
            let snippet = crate::util::truncate_single_line(
                first_nonempty(
                    text(&physical["region"]["snippet"]["text"]),
                    text(&physical["contextRegion"]["snippet"]["text"]),
                ),
                240,
            );

            findings.push(Entry {
                name: rule_id.to_owned(),
                cells: [
                    level_display,
                    location,
                    message,
                    snippet,
                    driver_label.clone(),
                ]
                .into_iter()
                .map(Cell::Text)
                .collect(),
            });
        }
    }

    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| match tool_names.first() {
        Some(tool) => format!("SARIF 2.1.0 ({tool})"),
        None => "SARIF 2.1.0".into(),
    });
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "json",
        source_label: source_label_for_lang("json"),
        include_source,
    };

    let cols = |list: &[&str]| list.iter().map(|&s| s.to_owned()).collect();
    let mut sections = Vec::new();
    if matches!(view.as_str(), "findings" | "all") && !findings.is_empty() {
        sections.push(Section {
            title: "Findings".into(),
            columns: cols(&["Rule", "Level", "Location", "Message", "Snippet", "Tool"]),
            entries: findings,
        });
    }
    if matches!(view.as_str(), "rules" | "all") {
        let rule_entries: Vec<Entry> = rules_catalog
            .into_iter()
            .filter(|(id, _)| rule_filter.as_deref().is_none_or(|wanted| wanted == id))
            .map(|(id, (name, default_level, desc, help))| Entry {
                name: id,
                cells: [name.into(), default_level.into(), desc, help.into()]
                    .into_iter()
                    .map(Cell::Text)
                    .collect(),
            })
            .collect();
        if !rule_entries.is_empty() {
            sections.push(Section {
                title: "Rules".into(),
                columns: cols(&["Rule", "Name", "Default level", "Description", "Help URL"]),
                entries: rule_entries,
            });
        }
    }

    let tools_summary = tool_names.join(", ");
    let runs_str = runs.len().to_string();
    let findings_str = total_results.to_string();
    let errors_str = error_count.to_string();
    let warnings_str = warning_count.to_string();
    let notes_str = note_count.to_string();

    let overview = [
        ("Tool", tools_summary.as_str()),
        ("SARIF version", version),
        ("Runs", runs_str.as_str()),
        ("Findings", findings_str.as_str()),
        ("Errors", errors_str.as_str()),
        ("Warnings", warnings_str.as_str()),
        ("Notes", notes_str.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

fn format_location(physical: &Value) -> String {
    let uri = text(&physical["artifactLocation"]["uri"]);
    if uri.is_empty() {
        return String::new();
    }
    let line = physical["region"]["startLine"].as_u64();
    let col = physical["region"]["startColumn"].as_u64();
    match (line, col) {
        (Some(line), Some(col)) => format!("{uri}:{line}:{col}"),
        (Some(line), None) => format!("{uri}:{line}"),
        _ => uri.to_owned(),
    }
}

fn first_nonempty<'a>(first: &'a str, second: &'a str) -> &'a str {
    if !first.trim().is_empty() {
        first
    } else {
        second
    }
}

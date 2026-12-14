// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};

use super::{MAX_SPEC_ROWS, Rendered, attribute, items, join_nonempty, nonempty_attr, table, text};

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
            }
        }

        for result in items(&run["results"]) {
            total_results += 1;
            if total_results > MAX_SPEC_ROWS {
                return Err("SARIF preview exceeds 1024 results".into());
            }

            let rule_index = result["ruleIndex"]
                .as_u64()
                .or_else(|| result["rule"]["index"].as_u64())
                .and_then(|idx| usize::try_from(idx).ok())
                .and_then(|idx| driver_rules.get(idx).copied());

            let rule_id = result["ruleId"]
                .as_str()
                .or_else(|| result["rule"]["id"].as_str())
                .or_else(|| rule_index.and_then(|rule| rule["id"].as_str()))
                .filter(|id| !id.trim().is_empty())
                .unwrap_or("(unspecified)");

            let rule_meta = rule_index.or_else(|| rules_by_id.get(rule_id).copied());
            let level = result["level"]
                .as_str()
                .or_else(|| {
                    rule_meta.and_then(|rule| rule["defaultConfiguration"]["level"].as_str())
                })
                .filter(|lvl| !lvl.trim().is_empty())
                .unwrap_or("warning");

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

            let suppressed = result["suppressions"]
                .as_array()
                .is_some_and(|list| !list.is_empty());
            let level_display = if suppressed {
                format!("{level} [suppressed]")
            } else {
                level.to_owned()
            };

            let message = join_nonempty(
                &[
                    text(&result["message"]["text"]),
                    text(&result["message"]["markdown"]),
                ],
                " ",
            );
            let physical = &result["locations"][0]["physicalLocation"];
            let location = format_location(physical);
            let snippet = truncate_single_line(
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
    if layout == Layout::Source {
        return Ok(render_source_only(&config));
    }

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

    if layout == Layout::Table {
        let mut html = table(
            &title,
            &["Tool", "Runs", "Findings", "Errors", "Warnings", "Notes"],
            [vec![
                tools_summary,
                runs_str,
                findings_str,
                errors_str,
                warnings_str,
                notes_str,
            ]],
        );
        for section in &sections {
            let columns: Vec<&str> = section.columns.iter().map(String::as_str).collect();
            let rows = section.entries.iter().map(|entry| {
                std::iter::once(entry.name.clone())
                    .chain(entry.cells.iter().map(Cell::table_text))
                    .collect()
            });
            html.push_str(&table(&section.title, &columns, rows));
        }
        if include_source {
            append_source_disclosure(&mut html, &config);
        }
        return Ok(html);
    }

    Ok(render_tree(
        &config,
        &[
            ("Tool", &tools_summary),
            ("SARIF version", version),
            ("Runs", &runs_str),
            ("Findings", &findings_str),
            ("Errors", &errors_str),
            ("Warnings", &warnings_str),
            ("Notes", &notes_str),
        ],
        &sections,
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

fn truncate_single_line(raw: &str, max_chars: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (idx, ch) in collapsed.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

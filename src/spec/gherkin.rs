// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::{attribute, nonempty_attr, table};

use super::{MAX_SPEC_ROWS, Rendered};

pub(super) fn gherkin(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let tag = attribute(attrs, "tag");
    let title_attr = nonempty_attr(attrs, "title");
    let feature =
        gherkin::Feature::parse(source, Default::default()).map_err(|error| error.to_string())?;
    let tag_filter = tag.as_deref().map(|tag| tag.trim_start_matches('@'));
    let select = |tags: &[String]| tag_filter.is_none_or(|t| tags.iter().any(|value| value == t));

    let mut rows = Vec::new();
    let mut row_count = 0usize;
    let mut section_groups: Vec<(Option<&gherkin::Rule>, Vec<Entry>)> = Vec::new();
    let mut total_scenarios = 0usize;
    let feature_matched = select(&feature.tags);

    for (rule, scenarios) in std::iter::once((None, &feature.scenarios)).chain(
        feature
            .rules
            .iter()
            .map(|rule| (Some(rule), &rule.scenarios)),
    ) {
        let inherited_match = feature_matched || rule.is_some_and(|rule| select(&rule.tags));
        let mut group_entries = Vec::new();
        for scenario in scenarios {
            let scenario_matched = inherited_match || select(&scenario.tags);
            let matched_examples: Vec<&gherkin::Examples> = scenario
                .examples
                .iter()
                .filter(|examples| scenario_matched || select(&examples.tags))
                .collect();
            if !scenario_matched && matched_examples.is_empty() {
                continue;
            }
            let label = rule.map_or("", |rule| rule.name.as_str());
            let backgrounds = feature
                .background
                .iter()
                .chain(rule.and_then(|rule| rule.background.as_ref()));
            let steps = backgrounds
                .flat_map(|body| body.steps.iter())
                .chain(&scenario.steps);
            let mut step_fields = Vec::new();
            for (index, step) in steps.enumerate() {
                if row_count >= MAX_SPEC_ROWS {
                    return Err("Gherkin preview exceeds 1024 rows".into());
                }
                row_count += 1;
                if layout == Layout::Table {
                    let mut content = step.to_string();
                    if let Some(docstring) = &step.docstring {
                        content.push_str(" · ");
                        content.push_str(docstring);
                    }
                    if let Some(data) = &step.table {
                        append_gherkin_table(&mut content, data);
                    }
                    rows.push(vec![label.into(), scenario.name.clone(), content]);
                } else if layout == Layout::Tree {
                    let mut detail = step.value.clone();
                    if let Some(docstring) = &step.docstring {
                        detail.push_str(" · ");
                        detail.push_str(docstring);
                    }
                    if let Some(data) = &step.table {
                        append_gherkin_table(&mut detail, data);
                    }
                    step_fields.push((format!("{}. {}", index + 1, step.keyword.trim()), detail));
                }
            }
            let mut example_fields = Vec::new();
            for example in matched_examples {
                if let Some(example_table) = &example.table {
                    if row_count >= MAX_SPEC_ROWS {
                        return Err("Gherkin preview exceeds 1024 rows".into());
                    }
                    row_count += 1;
                    if layout == Layout::Table {
                        let mut content = example
                            .name
                            .as_deref()
                            .unwrap_or(&example.keyword)
                            .to_owned();
                        append_gherkin_table(&mut content, example_table);
                        rows.push(vec![label.into(), scenario.name.clone(), content]);
                    } else if layout == Layout::Tree {
                        let example_label = example
                            .name
                            .as_deref()
                            .map(str::trim)
                            .filter(|name| !name.is_empty())
                            .unwrap_or(example.keyword.trim());
                        let mut example_rows = String::new();
                        for (r_idx, row) in example_table.rows.iter().enumerate() {
                            if r_idx > 0 {
                                example_rows.push_str(" · ");
                            }
                            for (c_idx, cell) in row.iter().enumerate() {
                                if c_idx > 0 {
                                    example_rows.push_str(" | ");
                                }
                                example_rows.push_str(cell);
                            }
                        }
                        example_fields.push((example_label.to_owned(), example_rows));
                    }
                }
            }
            total_scenarios += 1;
            if layout == Layout::Tree {
                let scenario_tags = join_tags(&scenario.tags);
                let scenario_desc = scenario
                    .description
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                let name = if scenario.name.trim().is_empty() {
                    "Scenario".into()
                } else {
                    scenario.name.clone()
                };
                group_entries.push(Entry {
                    name,
                    cells: vec![
                        Cell::Text(scenario_tags),
                        Cell::Text(scenario_desc),
                        Cell::Fields {
                            values: step_fields,
                            table_labels: false,
                        },
                        Cell::Fields {
                            values: example_fields,
                            table_labels: false,
                        },
                    ],
                });
            }
        }
        if layout == Layout::Tree && !group_entries.is_empty() {
            section_groups.push((rule, group_entries));
        }
    }
    if row_count == 0 {
        return Err("no scenarios matched".into());
    }
    let title = title_attr.as_deref().unwrap_or_else(|| {
        if feature.name.trim().is_empty() {
            "Gherkin"
        } else {
            &feature.name
        }
    });
    let config = RenderConfig {
        prefix: "spec",
        title,
        source,
        source_lang: "gherkin",
        source_label: source_label_for_lang("gherkin"),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut html = table(title, &["Rule", "Scenario", "Step or example"], rows);
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let feature_desc = feature.description.as_deref().unwrap_or("").trim();
            let feature_tags = join_tags(&feature.tags);
            let scenarios_count = total_scenarios.to_string();
            let filter_str = tag_filter.map(|tag| format!("@{tag}")).unwrap_or_default();
            let overview = [
                ("Feature", feature.name.as_str()),
                ("Description", feature_desc),
                ("Tags", feature_tags.as_str()),
                ("Scenarios", scenarios_count.as_str()),
                ("Filter", filter_str.as_str()),
            ];
            let sections = section_groups
                .into_iter()
                .map(|(rule, entries)| {
                    let section_title = match rule {
                        Some(rule) if !rule.name.trim().is_empty() => rule.name.clone(),
                        Some(_) => "Rule".into(),
                        None => "Scenarios".into(),
                    };
                    Section {
                        title: section_title,
                        columns: vec![
                            "Scenario".into(),
                            "Tags".into(),
                            "Description".into(),
                            "Steps".into(),
                            "Examples".into(),
                        ],
                        entries,
                    }
                })
                .collect::<Vec<_>>();
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn join_tags(tags: &[String]) -> String {
    let mut out = String::new();
    for (idx, tag) in tags.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push('@');
        out.push_str(tag);
    }
    out
}

fn append_gherkin_table(output: &mut String, table: &gherkin::Table) {
    for row in &table.rows {
        output.push_str(" · ");
        for (idx, cell) in row.iter().enumerate() {
            if idx > 0 {
                output.push_str(" | ");
            }
            output.push_str(cell);
        }
    }
}

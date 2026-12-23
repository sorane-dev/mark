// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::disclosure::{Cell, Entry, Layout, Section};
use crate::fence::{attribute, nonempty_attr};

use super::{MAX_SPEC_ROWS, Rendered, SpecLayout};

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    if let Err(err) = gherkin(source, "") {
        return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err);
    }
    let feature = match gherkin::Feature::parse(source, Default::default()) {
        Ok(f) => f,
        Err(err) => {
            return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err.to_string());
        }
    };
    let mut entities = Vec::new();
    let mut scenarios_json = Vec::new();
    for (rule, scenarios) in std::iter::once((None, &feature.scenarios)).chain(
        feature
            .rules
            .iter()
            .map(|rule| (Some(rule), &rule.scenarios)),
    ) {
        for scenario in scenarios {
            let tag_refs: Vec<String> = feature
                .tags
                .iter()
                .chain(rule.iter().flat_map(|r| r.tags.iter()))
                .chain(scenario.tags.iter())
                .cloned()
                .collect();
            let id = scenario.name.clone();
            entities.push(crate::analysis::spec_extract::ExtractedEntity {
                kind: "scenario".into(),
                anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                    "scenario", &id,
                )),
                id,
                label: rule.map(|r| r.name.clone()),
                references: tag_refs.clone(),
            });
            scenarios_json.push(serde_json::json!({
                "name": scenario.name,
                "rule": rule.map(|r| r.name.as_str()),
                "tags": tag_refs,
                "steps_count": scenario.steps.len(),
            }));
        }
    }
    let title = (!feature.name.trim().is_empty()).then(|| feature.name.clone());
    let data = serde_json::json!({
        "feature": feature.name,
        "tags": feature.tags,
        "scenarios": scenarios_json,
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(title, entities, Vec::new(), data)
}

pub(super) fn gherkin(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let tag = attribute(attrs, "tag");
    let title_attr = nonempty_attr(attrs, "title");
    let feature =
        gherkin::Feature::parse(source, Default::default()).map_err(|error| error.to_string())?;
    let tag_filter = tag.as_deref().map(|tag| tag.trim_start_matches('@'));
    let select = |tags: &[String]| tag_filter.is_none_or(|t| tags.iter().any(|value| value == t));

    let mut rows = Vec::new();
    let mut row_ids: Vec<Option<String>> = Vec::new();
    let mut row_count = 0usize;
    type ScenarioGroup<'a> = (Option<&'a gherkin::Rule>, Vec<Entry>, Vec<Option<String>>);
    let mut section_groups: Vec<ScenarioGroup<'_>> = Vec::new();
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
        let mut group_entry_ids = Vec::new();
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
            let scenario_id = if scenario.name.trim().is_empty() {
                format!("scenario-{}", total_scenarios + 1)
            } else {
                scenario.name.trim().to_owned()
            };
            let scenario_anchor =
                crate::analysis::spec_extract::entity_anchor_id("scenario", &scenario_id);
            let mut first_row_for_scenario = true;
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
                if spec_layout.layout == Layout::Table {
                    let mut content = step.to_string();
                    if let Some(docstring) = &step.docstring {
                        content.push_str(" · ");
                        content.push_str(docstring);
                    }
                    if let Some(data) = &step.table {
                        append_gherkin_table(&mut content, data);
                    }
                    rows.push(vec![label.into(), scenario.name.clone(), content]);
                    row_ids.push(first_row_for_scenario.then(|| scenario_anchor.clone()));
                    first_row_for_scenario = false;
                } else if spec_layout.layout == Layout::Tree {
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
                    if spec_layout.layout == Layout::Table {
                        let mut content = example
                            .name
                            .as_deref()
                            .unwrap_or(&example.keyword)
                            .to_owned();
                        append_gherkin_table(&mut content, example_table);
                        rows.push(vec![label.into(), scenario.name.clone(), content]);
                        row_ids.push(first_row_for_scenario.then(|| scenario_anchor.clone()));
                        first_row_for_scenario = false;
                    } else if spec_layout.layout == Layout::Tree {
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
            if spec_layout.layout == Layout::Tree {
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
                group_entry_ids.push(Some(scenario_anchor));
            }
        }
        if spec_layout.layout == Layout::Tree && !group_entries.is_empty() {
            section_groups.push((rule, group_entries, group_entry_ids));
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
    let view = spec_layout.view(title, source, "gherkin", "gherkin");
    view.render_with_table(
        |html| {
            *html = super::table_with_ids(
                title,
                &["Rule", "Scenario", "Step or example"],
                rows,
                None,
                &row_ids,
            );
            Ok(())
        },
        || {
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
                .map(|(rule, entries, entry_ids)| {
                    let section_title = match rule {
                        Some(rule) if !rule.name.trim().is_empty() => rule.name.clone(),
                        Some(_) => "Rule".into(),
                        None => "Scenarios".into(),
                    };
                    Section::new(
                        section_title,
                        &["Scenario", "Tags", "Description", "Steps", "Examples"],
                        entries,
                    )
                    .with_entry_ids(entry_ids)
                })
                .collect::<Vec<_>>();
            Ok(view.render_tree(&overview, &sections))
        },
    )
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

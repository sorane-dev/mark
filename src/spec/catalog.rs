// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, fmt::Write as _};

use serde_json::Value;

use crate::disclosure::{Cell, Entry, Layout, Section};
use crate::fence::{catalog_title, nonempty_attr};

use super::{MAX_SPEC_ROWS, Rendered, SpecLayout, value_with_lang};

pub(super) fn catalog(source: &str, language: &str, attrs: &str) -> Rendered {
    let caption = catalog_title(language).expect("supported specification");
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let title_attr = nonempty_attr(attrs, "title");
    let (mut data, source_lang) = value_with_lang(source)?;
    if matches!(language, "finding" | "vuln") {
        crate::analysis::security::enrich_finding_value(&mut data);
    }
    // A top-level list is one table. Keep the original source for disclosure
    // and pass the rows through the same column discovery and cell limits.
    let (data, list) = if let Some(rows) = data.as_array()
        && matches!(
            language,
            "terms" | "glossary" | "references" | "normative-refs"
        ) {
        if rows.is_empty()
            || !rows
                .iter()
                .all(|r| r.as_object().is_some_and(|m| !m.is_empty()))
        {
            return Err("expected a nonempty list of records".into());
        }
        (
            Value::Object([("Entries".into(), data)].into_iter().collect()),
            true,
        )
    } else {
        (data, false)
    };
    let object = data.as_object().ok_or("expected a specification mapping")?;
    if object.is_empty() {
        return Err("expected at least one specification field".into());
    }
    let header_title = data["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let skip_title_key = header_title.is_some();
    let title = title_attr.as_deref().or(header_title).unwrap_or(caption);
    let view = spec_layout.view(title, source, source_lang, source_lang);

    let entity_kind = catalog_entity_kind(language);
    let doc_entity_anchor = entity_kind.and_then(|kind| {
        object
            .get("id")
            .map(catalog_cell)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(|id| crate::analysis::spec_extract::entity_anchor_id(kind, &id))
    });
    let mut summaries = Vec::new();
    let mut tables = String::new();
    let mut scalars = Vec::new();
    let mut sections = Vec::new();
    let mut summary_count = 0usize;
    let mut total_cells = 0usize;

    for (name, field) in object {
        if name == "title" && skip_title_key {
            continue;
        }
        if let Some(rows) = field
            .as_array()
            .filter(|rows| !rows.is_empty() && rows.iter().all(Value::is_object))
        {
            let mut headers = Vec::new();
            let mut header_set = HashSet::new();
            for row in rows {
                for key in row.as_object().expect("object row").keys() {
                    if header_set.insert(key.as_str()) {
                        headers.push(key.as_str());
                        if headers.len().saturating_mul(rows.len()) > 1_000 {
                            return Err(format!("too many table cells in {name}"));
                        }
                    }
                }
            }
            if headers.is_empty() {
                continue;
            }
            let cell_count = headers.len().saturating_mul(rows.len());
            total_cells = total_cells.saturating_add(cell_count);
            if total_cells > 4_096 {
                return Err("catalog tables exceed 4096 cells".into());
            }
            let row_ids: Vec<Option<String>> = entity_kind
                .map(|kind| {
                    rows.iter()
                        .map(|row| {
                            row.as_object().and_then(|obj| {
                                [
                                    "id", "term", "name", "key", "endpoint", "path", "control",
                                    "rule", "state", "title",
                                ]
                                .iter()
                                .find_map(|k| {
                                    obj.get(*k)
                                        .map(catalog_cell)
                                        .map(|s| s.trim().to_owned())
                                        .filter(|s| !s.is_empty())
                                })
                                .map(|id| {
                                    crate::analysis::spec_extract::entity_anchor_id(kind, &id)
                                })
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            match view.layout {
                Layout::Source => {}
                Layout::Table => {
                    let table_caption = if list {
                        title.to_owned()
                    } else {
                        format!("{title} · {name}")
                    };
                    tables.push_str(&super::table_with_ids(
                        &table_caption,
                        &headers,
                        rows.iter()
                            .map(|row| headers.iter().map(|key| catalog_cell(&row[key])).collect()),
                        None,
                        &row_ids,
                    ));
                }
                Layout::Tree => {
                    let summary_idx = headers
                        .iter()
                        .position(|header| is_summary_header(header))
                        .unwrap_or(0);
                    let summary_col = headers[summary_idx];
                    let other_cols: Vec<&str> = headers
                        .iter()
                        .enumerate()
                        .filter_map(|(index, header)| (index != summary_idx).then_some(*header))
                        .collect();
                    let mut columns = Vec::with_capacity(headers.len());
                    columns.push(summary_col);
                    columns.extend(other_cols.iter().copied());
                    let entries = rows
                        .iter()
                        .enumerate()
                        .map(|(index, row)| {
                            let label = catalog_cell(&row[summary_col]);
                            let entry_name = if label.trim().is_empty() {
                                format!("Item {}", index + 1)
                            } else {
                                label
                            };
                            let cells = other_cols
                                .iter()
                                .map(|header| Cell::Text(catalog_cell(&row[*header])))
                                .collect();
                            Entry {
                                name: entry_name,
                                cells,
                            }
                        })
                        .collect();
                    sections.push(
                        Section::new(name.clone(), &columns, entries).with_entry_ids(row_ids),
                    );
                }
            }
        } else if view.layout == Layout::Tree
            && let Some(map) = field.as_object().filter(|map| !map.is_empty())
        {
            total_cells = total_cells.saturating_add(map.len());
            if total_cells > 4_096 {
                return Err("catalog tables exceed 4096 cells".into());
            }
            let values = map
                .iter()
                .map(|(key, value)| (key.clone(), catalog_cell(value)))
                .collect();
            sections.push(Section::new(
                name.clone(),
                &["Section", "Fields"],
                vec![Entry {
                    name: name.clone(),
                    cells: vec![Cell::Fields {
                        values,
                        table_labels: false,
                    }],
                }],
            ));
        } else {
            summary_count += 1;
            if summary_count > MAX_SPEC_ROWS {
                return Err("catalog exceeds 1024 summary fields".into());
            }
            match view.layout {
                Layout::Source => {}
                Layout::Table => summaries.push(vec![name.clone(), catalog_cell(field)]),
                Layout::Tree => scalars.push((name.clone(), catalog_cell(field))),
            }
        }
    }

    view.render_with_table(
        |html| {
            *html = if summaries.is_empty() && !tables.is_empty() {
                String::new()
            } else {
                super::table_with_ids(
                    title,
                    &["Field", "Value"],
                    summaries,
                    doc_entity_anchor.as_deref(),
                    &[],
                )
            };
            html.push_str(&tables);
            Ok(())
        },
        || {
            if sections.is_empty() && !scalars.is_empty() {
                let count = scalars.len().to_string();
                let overview = [("Fields", count.as_str())];
                let entries = vec![Entry {
                    name: title.to_owned(),
                    cells: vec![Cell::Fields {
                        values: scalars,
                        table_labels: false,
                    }],
                }];
                let mut sec = Section::new("Fields", &["Section", "Fields"], entries);
                if let Some(ref anchor) = doc_entity_anchor {
                    sec = sec.with_id(anchor.clone());
                }
                let sections = [sec];
                Ok(view.render_tree(&overview, &sections))
            } else {
                let overview: Vec<(&str, &str)> = scalars
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.as_str()))
                    .collect();
                Ok(view.render_tree(&overview, &sections))
            }
        },
    )
}

fn is_summary_header(header: &str) -> bool {
    const SUMMARY_HEADERS: &[&str] = &[
        "id",
        "name",
        "title",
        "term",
        "task",
        "rule",
        "endpoint",
        "path",
        "state",
        "role",
        "field",
        "action",
        "metric",
        "component",
        "service",
        "item",
    ];
    SUMMARY_HEADERS
        .iter()
        .any(|cand| header.eq_ignore_ascii_case(cand))
}

fn catalog_cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(num) => num.to_string(),
        Value::Array(items) if items.iter().all(is_primitive) => {
            let mut out = String::new();
            for item in items {
                let rendered = catalog_cell(item);
                if rendered.trim().is_empty() {
                    continue;
                }
                if !out.is_empty() {
                    out.push_str(", ");
                }
                out.push_str(&rendered);
            }
            out
        }
        Value::Object(map) if !map.is_empty() && map.values().all(is_primitive) => {
            let mut out = String::new();
            for (key, val) in map {
                let rendered = catalog_cell(val);
                if rendered.trim().is_empty() {
                    continue;
                }
                if !out.is_empty() {
                    out.push_str(" · ");
                }
                let _ = write!(out, "{key}: {rendered}");
            }
            if out.is_empty() {
                value.to_string()
            } else {
                out
            }
        }
        _ => value.to_string(),
    }
}

fn is_primitive(value: &Value) -> bool {
    matches!(
        value,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)
    )
}

fn catalog_entity_kind(language: &str) -> Option<&'static str> {
    match language {
        "terms" | "glossary" => Some("term"),
        "references" | "normative-refs" => Some("reference"),
        "conformance" | "ics" | "pics" => Some("conformance"),
        "test-vectors" => Some("test-vector"),
        "adr" => Some("adr"),
        "ui-spec" | "screen-spec" => Some("screen"),
        "stride" | "threat-model" => Some("threat"),
        "iam-matrix" => Some("access-rule"),
        "finding" | "vuln" => Some("finding"),
        "slo" | "sla" => Some("slo"),
        "api" | "http" => Some("endpoint"),
        "arch" => Some("component"),
        "roadmap" | "gantt" => Some("milestone"),
        "state-table" => Some("state"),
        _ => None,
    }
}

pub(super) fn extract(
    source: &str,
    language: &str,
) -> crate::analysis::spec_extract::SpecBlockExtraction {
    if catalog_title(language).is_none() {
        return crate::analysis::spec_extract::SpecBlockExtraction::from_error(format!(
            "unsupported catalog specification language: {language}"
        ));
    }
    if let Err(err) = catalog(source, language, "") {
        return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err);
    }
    let Ok((data, _)) = value_with_lang(source) else {
        return crate::analysis::spec_extract::SpecBlockExtraction::from_error(
            "invalid specification",
        );
    };
    let title = data
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| catalog_title(language).map(str::to_owned));

    let entity_kind = catalog_entity_kind(language);

    let mut entities = Vec::new();
    if let Some(kind) = entity_kind {
        let mut collect_row = |obj: &serde_json::Map<String, Value>| {
            let id = [
                "id", "term", "name", "key", "endpoint", "path", "control", "rule", "state",
                "title",
            ]
            .iter()
            .find_map(|k| {
                obj.get(*k)
                    .map(catalog_cell)
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
            });
            if let Some(id) = id {
                let label = ["title", "name", "summary", "description", "definition"]
                    .iter()
                    .find_map(|k| {
                        obj.get(*k)
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                    });
                let mut references = Vec::new();
                for ref_key in [
                    "target",
                    "basis",
                    "refs",
                    "references",
                    "req",
                    "requirement",
                ] {
                    if let Some(val) = obj.get(ref_key) {
                        match val {
                            Value::String(s) if !s.trim().is_empty() => {
                                references.push(s.trim().to_owned());
                            }
                            Value::Array(arr) => {
                                for item in arr {
                                    if let Some(s) =
                                        item.as_str().map(str::trim).filter(|s| !s.is_empty())
                                    {
                                        references.push(s.to_owned());
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                entities.push(crate::analysis::spec_extract::ExtractedEntity {
                    kind: kind.into(),
                    anchor: Some(crate::analysis::spec_extract::entity_anchor_id(kind, &id)),
                    id,
                    label,
                    references,
                });
            }
        };

        match &data {
            Value::Array(rows) => {
                for row in rows {
                    if let Some(obj) = row.as_object() {
                        collect_row(obj);
                    }
                }
            }
            Value::Object(map) => {
                if kind == "adr" {
                    collect_row(map);
                }
                for val in map.values() {
                    if let Some(rows) = val.as_array() {
                        for row in rows {
                            if let Some(obj) = row.as_object() {
                                collect_row(obj);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    crate::analysis::spec_extract::SpecBlockExtraction::ok(title, entities, Vec::new(), data)
}

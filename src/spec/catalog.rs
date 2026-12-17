// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, fmt::Write as _};

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::{catalog_title, nonempty_attr, table};

use super::{MAX_SPEC_ROWS, Rendered, value_with_lang};

pub(super) fn catalog(source: &str, language: &str, attrs: &str) -> Rendered {
    let caption = catalog_title(language).expect("supported specification");
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let title_attr = nonempty_attr(attrs, "title");
    let (data, source_lang) = value_with_lang(source)?;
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
    let config = RenderConfig {
        prefix: "spec",
        title,
        source,
        source_lang,
        source_label: source_label_for_lang(source_lang),
        include_source,
    };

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
            match layout {
                Layout::Source => {}
                Layout::Table => {
                    let table_caption = if list {
                        title.to_owned()
                    } else {
                        format!("{title} · {name}")
                    };
                    tables.push_str(&table(
                        &table_caption,
                        &headers,
                        rows.iter()
                            .map(|row| headers.iter().map(|key| catalog_cell(&row[key])).collect()),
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
                    columns.push(summary_col.to_owned());
                    columns.extend(other_cols.iter().map(|header| (*header).to_owned()));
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
                    sections.push(Section {
                        title: name.clone(),
                        columns,
                        entries,
                    });
                }
            }
        } else if layout == Layout::Tree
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
            sections.push(Section {
                title: name.clone(),
                columns: vec!["Section".into(), "Fields".into()],
                entries: vec![Entry {
                    name: name.clone(),
                    cells: vec![Cell::Fields {
                        values,
                        table_labels: false,
                    }],
                }],
            });
        } else {
            summary_count += 1;
            if summary_count > MAX_SPEC_ROWS {
                return Err("catalog exceeds 1024 summary fields".into());
            }
            match layout {
                Layout::Source => {}
                Layout::Table => summaries.push(vec![name.clone(), catalog_cell(field)]),
                Layout::Tree => scalars.push((name.clone(), catalog_cell(field))),
            }
        }
    }

    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut html = if summaries.is_empty() && !tables.is_empty() {
                String::new()
            } else {
                table(title, &["Field", "Value"], summaries)
            };
            html.push_str(&tables);
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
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
                let sections = [Section {
                    title: "Fields".into(),
                    columns: vec!["Section".into(), "Fields".into()],
                    entries,
                }];
                Ok(render_tree(&config, &overview, &sections))
            } else {
                let overview: Vec<(&str, &str)> = scalars
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.as_str()))
                    .collect();
                Ok(render_tree(&config, &overview, &sections))
            }
        }
    }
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

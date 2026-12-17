// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};

use super::{
    MAX_SPEC_ROWS, Rendered, entries, items, nonempty_attr, repr, table, text, value_with_lang,
};

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let (schema, source_lang) = value_with_lang(source)?;
    let fields = schema["fields"]
        .as_array()
        .ok_or("expected a Table Schema fields array")?;
    if fields.is_empty() || fields.len() > 256 {
        return Err("expected 1–256 Table Schema fields".into());
    }
    let mut rows = Vec::new();
    let mut tree_entries = Vec::new();
    for field in fields {
        let name = text(&field["name"]);
        if name.trim().is_empty() {
            return Err("expected a nonempty Table Schema field name".into());
        }
        let constraints = &field["constraints"];
        if !constraints.is_null() && !constraints.is_object() {
            return Err(format!("expected a constraints mapping for {name}"));
        }
        let required = match constraints.get("required") {
            Some(Value::Bool(true)) => "yes",
            Some(Value::Bool(false)) | None => "no",
            Some(_) => return Err(format!("expected a boolean required constraint for {name}")),
        };
        let format = text(&field["format"]);
        let title_val = repr(&field["title"]);
        let type_val: String = field["type"].as_str().unwrap_or("any").into();
        let format_val: String = format.strip_prefix("fmt:").unwrap_or(format).into();
        let missing_val = field
            .get("missingValues")
            .filter(|v| !v.is_null())
            .or_else(|| schema.get("missingValues").filter(|v| !v.is_null()))
            .map_or_else(|| "[\"\"]".into(), repr);
        let constraint_pairs: Vec<(String, String)> = entries(constraints)
            .filter(|(key, value)| *key != "required" && !value.is_null())
            .map(|(key, value)| (key.to_owned(), repr(value)))
            .collect();
        let constraints_str = entries(constraints)
            .filter(|(key, value)| *key != "required" && !value.is_null())
            .map(|(key, value)| format!("{key}: {}", repr(value)))
            .collect::<Vec<_>>()
            .join(" · ");
        let categories_val = repr(&field["categories"]);
        let description_val = repr(&field["description"]);

        if layout == Layout::Tree {
            tree_entries.push(Entry {
                name: name.into(),
                cells: vec![
                    Cell::Text(title_val.clone()),
                    Cell::Text(type_val.clone()),
                    Cell::Text(format_val.clone()),
                    Cell::Text(required.into()),
                    Cell::Text(missing_val.clone()),
                    Cell::Fields {
                        values: constraint_pairs,
                        table_labels: false,
                    },
                    Cell::Text(categories_val.clone()),
                    Cell::Text(description_val.clone()),
                ],
            });
        }

        rows.push(vec![
            name.into(),
            title_val,
            type_val,
            format_val,
            required.into(),
            missing_val,
            constraints_str,
            categories_val,
            description_val,
        ]);
    }
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| {
        schema["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Table Schema")
            .to_owned()
    });
    let mut keys = Vec::new();
    if let Some(key) = schema.get("primaryKey") {
        keys.push(vec![
            "Primary key".into(),
            names_list(key)?,
            String::new(),
            String::new(),
        ]);
    }
    for key in items(&schema["uniqueKeys"]) {
        if keys.len() >= MAX_SPEC_ROWS {
            return Err("table schema exceeds 1024 key entries".into());
        }
        keys.push(vec![
            "Unique key".into(),
            names_list(key)?,
            String::new(),
            String::new(),
        ]);
    }
    for foreign in items(&schema["foreignKeys"]) {
        if keys.len() >= MAX_SPEC_ROWS {
            return Err("table schema exceeds 1024 key entries".into());
        }
        let reference = &foreign["reference"];
        let resource = reference.get("resource").map_or(Ok(""), |resource| {
            resource
                .as_str()
                .ok_or("expected a foreign key resource name")
        })?;
        let resource = if resource.is_empty() {
            "(this resource)"
        } else {
            resource
        };
        keys.push(vec![
            "Foreign key".into(),
            names_list(&foreign["fields"])?,
            resource.into(),
            names_list(&reference["fields"])?,
        ]);
    }

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang,
        source_label: source_label_for_lang(source_lang),
        include_source,
    };

    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut html = table(
                &title,
                &[
                    "Field",
                    "Title",
                    "Type",
                    "Format",
                    "Required",
                    "Missing values",
                    "Constraints",
                    "Categories",
                    "Description",
                ],
                rows,
            );
            if !keys.is_empty() {
                html.push_str(&table(
                    "Keys",
                    &["Kind", "Fields", "Resource", "Referenced fields"],
                    keys,
                ));
            }
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let fields_count = tree_entries.len().to_string();
            let keys_count = keys.len().to_string();
            let table_missing = schema.get("missingValues").map(repr).unwrap_or_default();
            let overview = [
                ("Fields", fields_count.as_str()),
                ("Keys", keys_count.as_str()),
                ("Missing values", table_missing.as_str()),
            ];
            let mut sections = vec![Section {
                title: "Fields".into(),
                columns: vec![
                    "Field".into(),
                    "Title".into(),
                    "Type".into(),
                    "Format".into(),
                    "Required".into(),
                    "Missing values".into(),
                    "Constraints".into(),
                    "Categories".into(),
                    "Description".into(),
                ],
                entries: tree_entries,
            }];
            if !keys.is_empty() {
                let key_entries = keys
                    .into_iter()
                    .map(|mut row| {
                        let name = row.remove(0);
                        Entry {
                            name,
                            cells: row.into_iter().map(Cell::Text).collect(),
                        }
                    })
                    .collect();
                sections.push(Section {
                    title: "Keys".into(),
                    columns: vec![
                        "Kind".into(),
                        "Fields".into(),
                        "Resource".into(),
                        "Referenced fields".into(),
                    ],
                    entries: key_entries,
                });
            }
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn names_list(value: &Value) -> Result<String, String> {
    let names = match value {
        Value::String(name) => vec![name.as_str()],
        Value::Array(names) => names
            .iter()
            .map(Value::as_str)
            .collect::<Option<Vec<_>>>()
            .ok_or("expected a Table Schema key with field names")?,
        _ => return Err("expected a Table Schema key with field names".into()),
    };
    if names.is_empty() || names.iter().any(|name| name.trim().is_empty()) {
        return Err("expected a Table Schema key with field names".into());
    }
    Ok(names.join(", "))
}

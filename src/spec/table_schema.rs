// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;

use crate::disclosure::{self, Cell, Entry, Layout, Section};

use super::{
    MAX_SPEC_ROWS, Rendered, SpecLayout, entries, items, nonempty_attr, repr, text, value_with_lang,
};

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let (schema, source_lang) = value_with_lang(source)?;
    let fields = schema["fields"]
        .as_array()
        .ok_or("expected a Table Schema fields array")?;
    if fields.is_empty() || fields.len() > 256 {
        return Err("expected 1–256 Table Schema fields".into());
    }
    let mut field_entries = Vec::with_capacity(fields.len());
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
        let categories_val = repr(&field["categories"]);
        let description_val = repr(&field["description"]);

        field_entries.push(Entry {
            name: name.into(),
            cells: vec![
                Cell::Text(title_val),
                Cell::Text(type_val),
                Cell::Text(format_val),
                Cell::Text(required.into()),
                Cell::Text(missing_val),
                Cell::Fields {
                    values: constraint_pairs,
                    table_labels: true,
                },
                Cell::Text(categories_val),
                Cell::Text(description_val),
            ],
        });
    }
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| {
        schema["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Table Schema")
            .to_owned()
    });
    let mut key_entries = Vec::new();
    if let Some(key) = schema.get("primaryKey") {
        key_entries.push(Entry {
            name: "Primary key".into(),
            cells: vec![
                Cell::Text(names_list(key)?),
                Cell::Text(String::new()),
                Cell::Text(String::new()),
            ],
        });
    }
    for key in items(&schema["uniqueKeys"]) {
        if key_entries.len() >= MAX_SPEC_ROWS {
            return Err("table schema exceeds 1024 key entries".into());
        }
        key_entries.push(Entry {
            name: "Unique key".into(),
            cells: vec![
                Cell::Text(names_list(key)?),
                Cell::Text(String::new()),
                Cell::Text(String::new()),
            ],
        });
    }
    for foreign in items(&schema["foreignKeys"]) {
        if key_entries.len() >= MAX_SPEC_ROWS {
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
        key_entries.push(Entry {
            name: "Foreign key".into(),
            cells: vec![
                Cell::Text(names_list(&foreign["fields"])?),
                Cell::Text(resource.into()),
                Cell::Text(names_list(&reference["fields"])?),
            ],
        });
    }

    let mut sections = vec![Section::new(
        "Fields",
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
        field_entries,
    )];
    let fields_count = sections[0].entries.len().to_string();
    let keys_count = key_entries.len().to_string();
    if !key_entries.is_empty() {
        sections.push(Section::new(
            "Keys",
            &["Kind", "Fields", "Resource", "Referenced fields"],
            key_entries,
        ));
    }

    let view = spec_layout.view(&title, source, source_lang, source_lang);
    view.render_with_table(
        |html| {
            *html = disclosure::render_section_table(&title, &sections[0]);
            if let Some(keys_section) = sections.get(1) {
                html.push_str(&disclosure::render_section_table("Keys", keys_section));
            }
            Ok(())
        },
        || {
            let table_missing = schema.get("missingValues").map(repr).unwrap_or_default();
            let overview = [
                ("Fields", fields_count.as_str()),
                ("Keys", keys_count.as_str()),
                ("Missing values", table_missing.as_str()),
            ];
            Ok(view.render_tree(&overview, &sections))
        },
    )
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

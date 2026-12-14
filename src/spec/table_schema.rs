// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;

use super::{Rendered, entries, items, nonempty_attr, repr, table, text, value};

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let schema = value(source)?;
    let fields = schema["fields"]
        .as_array()
        .ok_or("expected a Table Schema fields array")?;
    if fields.is_empty() || fields.len() > 256 {
        return Err("expected 1–256 Table Schema fields".into());
    }
    let mut rows = Vec::new();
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
        rows.push(vec![
            name.into(),
            repr(&field["title"]),
            field["type"].as_str().unwrap_or("any").into(),
            format.strip_prefix("fmt:").unwrap_or(format).into(),
            required.into(),
            field
                .get("missingValues")
                .or_else(|| schema.get("missingValues"))
                .map_or_else(|| "[\"\"]".into(), repr),
            entries(constraints)
                .filter(|(key, _)| *key != "required")
                .map(|(key, value)| format!("{key}: {value}"))
                .collect::<Vec<_>>()
                .join(" · "),
            repr(&field["categories"]),
            repr(&field["description"]),
        ]);
    }
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| {
        schema["title"]
            .as_str()
            .unwrap_or("Table Schema")
            .to_owned()
    });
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
        keys.push(vec![
            "Unique key".into(),
            names_list(key)?,
            String::new(),
            String::new(),
        ]);
    }
    for foreign in items(&schema["foreignKeys"]) {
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
    if !keys.is_empty() {
        html.push_str(&table(
            "Keys",
            &["Kind", "Fields", "Resource", "Referenced fields"],
            keys,
        ));
    }
    Ok(html)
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

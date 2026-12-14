// SPDX-License-Identifier: MIT OR Apache-2.0

use std::borrow::Cow;

use serde::Deserialize;
use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::{attribute, catalog_title, nonempty_attr, parse_xml, table};
use crate::metadata::parse_yaml;

mod asyncapi;
mod cyclonedx;
mod har;
mod sarif;
mod spdx;
mod table_schema;
mod vex;

type Rendered = Result<String, String>;

const MAX_SPEC_ROWS: usize = 1_024;

pub(crate) fn render(language: &str, source: &str, attrs: &str) -> Rendered {
    match language {
        "openapi" => openapi(source, attrs),
        "json-schema" => json_schema(source, attrs),
        "gherkin" => gherkin(source, attrs),
        "decision-table" => decision_table(source, attrs),
        "dmn" => dmn(source, attrs),
        "traceability" => traceability(source, attrs),
        "sql-ddl" => sql_ddl(source, attrs),
        "asyncapi" if attrs.split_whitespace().next() == Some("preview") => {
            asyncapi::render(source, attrs)
        }
        "cyclonedx" => cyclonedx::render(source, attrs),
        "table-schema" => table_schema::render(source, attrs),
        "sarif" => sarif::render(source, attrs),
        "spdx" => spdx::render(source, attrs),
        "vex" => vex::render(source, attrs),
        "har" => har::render(source, attrs, false),
        "http-exchange" => har::render(source, attrs, true),
        _ => catalog(
            source,
            catalog_title(language).expect("supported specification"),
            attrs,
        ),
    }
}

pub(crate) fn value_with_lang(source: &str) -> Result<(Value, &'static str), String> {
    if source.trim_start().starts_with('{')
        && let Ok(parsed) = serde_json::from_str(source)
    {
        return Ok((parsed, "json"));
    }
    parse_yaml(source)
        .map(|parsed| (parsed, "yaml"))
        .map_err(|error| error.to_string())
}

fn detect_source_lang(source: &str) -> &'static str {
    if source.trim_start().starts_with('{') && serde_json::from_str::<Value>(source).is_ok() {
        "json"
    } else {
        "yaml"
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn repr(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        _ => value.to_string(),
    }
}

fn entries(value: &Value) -> impl Iterator<Item = (&str, &Value)> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.as_str(), value))
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn openapi(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let selected = attribute(attrs, "operation");
    let (root, source_lang) = value_with_lang(source)?;
    if !text(&root["openapi"]).starts_with("3.") || !root["paths"].is_object() {
        return Err("expected an OpenAPI 3 document with paths".into());
    }
    let mut rows = Vec::new();
    let mut op_entries = Vec::new();
    let mut details = String::new();
    for (path, methods) in entries(&root["paths"]) {
        let methods = local_target(methods, &root).unwrap_or(methods);
        for (method, operation) in entries(methods) {
            if !matches!(
                method,
                "get" | "put" | "post" | "delete" | "options" | "head" | "patch" | "trace"
            ) {
                continue;
            }
            let id = text(&operation["operationId"]);
            if selected.as_deref().is_some_and(|wanted| wanted != id) {
                continue;
            }
            if rows.len() >= MAX_SPEC_ROWS {
                return Err("OpenAPI preview exceeds 1024 operations".into());
            }
            let deprecated = operation["deprecated"].as_bool() == Some(true);
            let summary = repr(&operation["summary"]);
            let table_summary = match (summary.is_empty(), deprecated) {
                (false, true) => format!("{summary} [deprecated]"),
                (true, true) => "[deprecated]".into(),
                (_, false) => summary.clone(),
            };
            let upper_method = method.to_ascii_uppercase();
            rows.push(vec![
                upper_method.clone(),
                path.into(),
                id.into(),
                table_summary,
            ]);

            if selected.is_some() || layout == Layout::Tree {
                let params = parameters(methods, operation, &root)?;
                let mut response_rows = Vec::new();
                for (status, response) in entries(&operation["responses"]) {
                    let target = local_target(response, &root).unwrap_or(response);
                    for (media, schema) in media_types(target, &root) {
                        if response_rows.len() >= MAX_SPEC_ROWS {
                            return Err("OpenAPI preview exceeds 1024 responses".into());
                        }
                        response_rows.push(vec![
                            status.into(),
                            repr(&target["description"]),
                            media,
                            schema,
                            repr(&response["$ref"]),
                        ]);
                    }
                }
                let mut request_rows = Vec::new();
                let body = &operation["requestBody"];
                if !body.is_null() {
                    let target = local_target(body, &root).unwrap_or(body);
                    let security = operation.get("security").unwrap_or(&root["security"]);
                    for (media, schema) in media_types(target, &root) {
                        if request_rows.len() >= MAX_SPEC_ROWS {
                            return Err("OpenAPI preview exceeds 1024 request entries".into());
                        }
                        request_rows.push(vec![
                            repr(&target["description"]),
                            repr(&target["required"]),
                            media,
                            schema,
                            repr(&body["$ref"]),
                            repr(security),
                        ]);
                    }
                }

                if selected.is_some() && layout == Layout::Table {
                    if !params.is_empty() {
                        details.push_str(&table(
                            "Parameters",
                            &["Name", "In", "Required", "Type", "Reference"],
                            params.clone(),
                        ));
                    }
                    if !response_rows.is_empty() {
                        details.push_str(&table(
                            "Responses",
                            &["Status", "Description", "Media type", "Schema", "Reference"],
                            response_rows.clone(),
                        ));
                    }
                    if !request_rows.is_empty() {
                        details.push_str(&table(
                            "Request",
                            &[
                                "Description",
                                "Required",
                                "Media type",
                                "Schema",
                                "Reference",
                                "Security",
                            ],
                            request_rows.clone(),
                        ));
                    }
                }

                if layout == Layout::Tree {
                    let param_fields = params
                        .into_iter()
                        .map(|row| {
                            let name = if row[0].is_empty() {
                                row[4].clone()
                            } else {
                                row[0].clone()
                            };
                            let key = match (row[1].is_empty(), row[2] == "true") {
                                (false, true) => format!("{name} ({}, required)", row[1]),
                                (false, false) => format!("{name} ({})", row[1]),
                                (true, true) => format!("{name} (required)"),
                                (true, false) => name,
                            };
                            let val = join_nonempty(&[row[3].as_str(), row[4].as_str()], " · ");
                            (key, val)
                        })
                        .collect();
                    let request_fields = request_rows
                        .into_iter()
                        .filter_map(|row| {
                            let label = if row[2].is_empty() {
                                "Request".to_owned()
                            } else {
                                row[2].clone()
                            };
                            let key = if row[1] == "true" {
                                format!("{label} (required)")
                            } else {
                                label
                            };
                            let val = join_nonempty(
                                &[
                                    row[3].as_str(),
                                    row[0].as_str(),
                                    row[4].as_str(),
                                    row[5].as_str(),
                                ],
                                " · ",
                            );
                            (!val.is_empty()).then_some((key, val))
                        })
                        .collect();
                    let response_fields = response_rows
                        .into_iter()
                        .filter_map(|row| {
                            let key = if row[2].is_empty() {
                                format!("{} response", row[0])
                            } else {
                                format!("{} ({})", row[0], row[2])
                            };
                            let val = join_nonempty(
                                &[row[3].as_str(), row[1].as_str(), row[4].as_str()],
                                " · ",
                            );
                            (!val.is_empty()).then_some((key, val))
                        })
                        .collect();
                    let entry_name = if deprecated {
                        format!("{upper_method} {path} [deprecated]")
                    } else {
                        format!("{upper_method} {path}")
                    };
                    op_entries.push(Entry {
                        name: entry_name,
                        cells: vec![
                            Cell::Text(id.into()),
                            Cell::Text(summary),
                            Cell::Text(if deprecated {
                                "deprecated".into()
                            } else {
                                String::new()
                            }),
                            Cell::Fields {
                                values: param_fields,
                                table_labels: false,
                            },
                            Cell::Fields {
                                values: request_fields,
                                table_labels: false,
                            },
                            Cell::Fields {
                                values: response_fields,
                                table_labels: false,
                            },
                        ],
                    });
                }
            }
        }
    }
    if rows.is_empty() {
        return Err(if selected.is_some() {
            "operation was not found"
        } else {
            "no HTTP operations"
        }
        .into());
    }
    let caption = text(&root["info"]["title"]);
    let title = if caption.is_empty() {
        "OpenAPI"
    } else {
        caption
    };
    let config = RenderConfig {
        prefix: "spec",
        title,
        source,
        source_lang,
        source_label: source_label_for_lang(source_lang),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut out = table(title, &["Method", "Path", "Operation", "Summary"], rows);
            out.push_str(&details);
            if include_source {
                append_source_disclosure(&mut out, &config);
            }
            Ok(out)
        }
        Layout::Tree => {
            let op_count = op_entries.len().to_string();
            let selected_op = selected.as_deref().unwrap_or_default();
            let overview = [
                ("OpenAPI", text(&root["openapi"])),
                ("Version", text(&root["info"]["version"])),
                ("Operations", op_count.as_str()),
                ("Operation", selected_op),
            ];
            let mut sections = vec![Section {
                title: "Operations".into(),
                columns: vec![
                    "Operation".into(),
                    "Operation ID".into(),
                    "Summary".into(),
                    "Status".into(),
                    "Parameters".into(),
                    "Request".into(),
                    "Responses".into(),
                ],
                entries: op_entries,
            }];
            if selected.is_none()
                && let Some(schemas) = root["components"]["schemas"].as_object()
                && !schemas.is_empty()
            {
                let mut schema_entries = Vec::new();
                for (name, schema_val) in schemas {
                    if schema_entries.len() >= MAX_SPEC_ROWS {
                        break;
                    }
                    let target = local_target(schema_val, &root).unwrap_or(schema_val);
                    let kind = schema_type(schema_val, &root);
                    let entry_name = if kind.is_empty() {
                        name.clone()
                    } else {
                        format!("{name} ({kind})")
                    };
                    let props = collect_schema_properties(target, &root, MAX_SPEC_ROWS)?;
                    let prop_fields = if props.is_empty() {
                        let constraints = schema_constraints(schema_val, target);
                        if constraints.is_empty() {
                            Vec::new()
                        } else {
                            vec![("Constraints".into(), constraints)]
                        }
                    } else {
                        props
                            .into_iter()
                            .map(|prop| {
                                let req = if prop.required { "required" } else { "" };
                                let detail = join_nonempty(
                                    &[
                                        prop.schema_type.as_str(),
                                        req,
                                        prop.constraints.as_str(),
                                        prop.description.as_str(),
                                    ],
                                    " · ",
                                );
                                (prop.name, detail)
                            })
                            .collect()
                    };
                    schema_entries.push(Entry {
                        name: entry_name,
                        cells: vec![
                            Cell::Text(repr(
                                schema_val
                                    .get("description")
                                    .unwrap_or(&target["description"]),
                            )),
                            Cell::Fields {
                                values: prop_fields,
                                table_labels: false,
                            },
                        ],
                    });
                }
                if !schema_entries.is_empty() {
                    sections.push(Section {
                        title: "Schemas".into(),
                        columns: vec!["Schema".into(), "Description".into(), "Properties".into()],
                        entries: schema_entries,
                    });
                }
            }
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn parameters(
    methods: &Value,
    operation: &Value,
    root: &Value,
) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::<Vec<String>>::new();
    for param in items(&methods["parameters"]).chain(items(&operation["parameters"])) {
        let target = local_target(param, root).unwrap_or(param);
        let row = vec![
            repr(&target["name"]),
            repr(&target["in"]),
            repr(&target["required"]),
            schema_type(&target["schema"], root),
            repr(&param["$ref"]),
        ];
        if !row[0].is_empty()
            && !row[1].is_empty()
            && let Some(previous) = rows.iter_mut().find(|previous| previous[..2] == row[..2])
        {
            *previous = row;
        } else {
            if rows.len() >= MAX_SPEC_ROWS {
                return Err("OpenAPI preview exceeds 1024 parameters".into());
            }
            rows.push(row);
        }
    }
    Ok(rows)
}

fn media_types<'a>(
    object: &'a Value,
    root: &'a Value,
) -> impl Iterator<Item = (String, String)> + 'a {
    let content = &object["content"];
    let placeholder = content.as_object().is_none_or(|object| object.is_empty());
    entries(content)
        .map(|(media, value)| (media.into(), schema_type(&value["schema"], root)))
        .chain(placeholder.then(|| (String::new(), String::new())))
}

fn local_target<'a>(mut current: &'a Value, root: &'a Value) -> Option<&'a Value> {
    let mut visited = Vec::new();
    while let Some(reference) = current.get("$ref") {
        let reference = reference.as_str()?;
        if visited.len() == 16 || visited.contains(&reference) {
            return None;
        }
        visited.push(reference);
        let pointer = decode_fragment(reference.strip_prefix('#')?)?;
        current = root.pointer(&pointer)?;
    }
    Some(current)
}

fn decode_fragment(fragment: &str) -> Option<Cow<'_, str>> {
    if !fragment.contains('%') {
        return Some(Cow::Borrowed(fragment));
    }
    let mut output = Vec::with_capacity(fragment.len());
    let mut input = fragment.bytes();
    while let Some(byte) = input.next() {
        let byte = if byte == b'%' {
            let high = char::from(input.next()?).to_digit(16)?;
            let low = char::from(input.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        };
        output.push(byte);
    }
    String::from_utf8(output).ok().map(Cow::Owned)
}

pub(crate) struct SchemaProperty {
    pub(crate) name: String,
    pub(crate) schema_type: String,
    pub(crate) required: bool,
    pub(crate) constraints: String,
    pub(crate) description: String,
}

pub(crate) fn join_nonempty(parts: &[&str], sep: &str) -> String {
    let mut out = String::new();
    for part in parts {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(sep);
        }
        out.push_str(trimmed);
    }
    out
}

pub(crate) fn schema_type(schema: &Value, root: &Value) -> String {
    schema_type_depth(schema, root, 0, &mut Vec::new())
}

fn schema_type_depth(
    schema: &Value,
    root: &Value,
    depth: usize,
    visited: &mut Vec<String>,
) -> String {
    if depth >= 8 {
        return repr(&schema["type"]);
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        if visited.iter().any(|seen| seen == reference) {
            return reference.to_owned();
        }
        if let Some(target) = local_target(schema, root) {
            visited.push(reference.to_owned());
            let direct = direct_schema_type(schema, root, depth, visited);
            let mut kind = if !direct.is_empty() {
                direct
            } else {
                schema_type_depth(target, root, depth + 1, visited)
            };
            visited.pop();
            if schema["nullable"].as_bool() == Some(true)
                && !kind.is_empty()
                && !kind.split(" | ").any(|part| part == "null")
            {
                kind.push_str(" | null");
            }
            if !kind.is_empty() {
                return format!("{kind} ({reference})");
            }
        }
        return reference.to_owned();
    }
    direct_schema_type(schema, root, depth, visited)
}

fn direct_schema_type(
    schema: &Value,
    root: &Value,
    depth: usize,
    visited: &mut Vec<String>,
) -> String {
    let mut base = match schema.get("type") {
        Some(Value::String(kind)) if kind == "array" => {
            format_array_type(schema, root, depth, visited)
        }
        Some(Value::String(kind)) => {
            let fmt = text(&schema["format"]);
            if fmt.is_empty() {
                kind.clone()
            } else {
                format!("{kind} ({fmt})")
            }
        }
        Some(Value::Array(kinds)) => {
            let fmt = text(&schema["format"]);
            let non_null_count = kinds
                .iter()
                .filter_map(Value::as_str)
                .filter(|kind| *kind != "null")
                .count();
            kinds
                .iter()
                .filter_map(Value::as_str)
                .map(|kind| {
                    if kind == "array" {
                        format_array_type(schema, root, depth, visited)
                    } else if kind != "null" && !fmt.is_empty() && non_null_count == 1 {
                        format!("{kind} ({fmt})")
                    } else {
                        kind.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join(" | ")
        }
        _ => {
            let mut combined = combinator_type(&schema["oneOf"], " | ", root, depth, visited);
            if combined.is_empty() {
                combined = combinator_type(&schema["anyOf"], " | ", root, depth, visited);
            }
            if combined.is_empty() {
                combined = combinator_type(&schema["allOf"], " & ", root, depth, visited);
            }
            if !combined.is_empty() {
                combined
            } else if schema["items"].is_object() || schema["items"].is_array() {
                format_array_type(schema, root, depth, visited)
            } else if schema["properties"].is_object()
                || schema
                    .get("additionalProperties")
                    .is_some_and(|value| !value.is_null() && *value != Value::Bool(false))
            {
                "object".into()
            } else if let Some(constant) = schema.get("const") {
                format!("const {}", repr(constant))
            } else {
                String::new()
            }
        }
    };
    if schema["nullable"].as_bool() == Some(true)
        && !base.is_empty()
        && !base.split(" | ").any(|part| part == "null")
    {
        base.push_str(" | null");
    }
    base
}

fn format_array_type(
    schema: &Value,
    root: &Value,
    depth: usize,
    visited: &mut Vec<String>,
) -> String {
    if schema["items"].is_object() {
        let item = schema_type_depth(&schema["items"], root, depth + 1, visited);
        if !item.is_empty() {
            return format!("array<{item}>");
        }
    } else if let Some(tuple_items) = schema["items"].as_array() {
        let parts = tuple_items
            .iter()
            .map(|item| schema_type_depth(item, root, depth + 1, visited))
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        if !parts.is_empty() {
            return format!("array<[{}]>", parts.join(", "));
        }
    }
    "array".into()
}

fn combinator_type(
    variants: &Value,
    sep: &str,
    root: &Value,
    depth: usize,
    visited: &mut Vec<String>,
) -> String {
    items(variants)
        .map(|variant| schema_type_depth(variant, root, depth + 1, visited))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(sep)
}

pub(crate) fn schema_constraints(schema: &Value, target: &Value) -> String {
    let attr = |key: &str| {
        schema
            .get(key)
            .filter(|value| !value.is_null())
            .or_else(|| target.get(key).filter(|value| !value.is_null()))
    };
    let mut parts = Vec::new();
    if let Some(variants) = attr("enum").and_then(Value::as_array)
        && !variants.is_empty()
    {
        let joined = variants.iter().map(repr).collect::<Vec<_>>().join(", ");
        parts.push(format!("enum: {joined}"));
    }
    if let Some(constant) = attr("const") {
        parts.push(format!("const: {}", repr(constant)));
    }
    if let Some(default_val) = attr("default") {
        parts.push(format!("default: {}", repr(default_val)));
    }
    if let Some(pattern) = attr("pattern").and_then(Value::as_str) {
        parts.push(format!("pattern: {pattern}"));
    }
    match (attr("minimum"), attr("exclusiveMinimum")) {
        (Some(min), Some(Value::Bool(true))) => parts.push(format!("> {}", repr(min))),
        (_, Some(emin)) if !emin.is_boolean() => parts.push(format!("> {}", repr(emin))),
        (Some(min), _) => parts.push(format!(">= {}", repr(min))),
        _ => {}
    }
    match (attr("maximum"), attr("exclusiveMaximum")) {
        (Some(max), Some(Value::Bool(true))) => parts.push(format!("< {}", repr(max))),
        (_, Some(emax)) if !emax.is_boolean() => parts.push(format!("< {}", repr(emax))),
        (Some(max), _) => parts.push(format!("<= {}", repr(max))),
        _ => {}
    }
    if let Some(multiple) = attr("multipleOf") {
        parts.push(format!("multipleOf: {}", repr(multiple)));
    }
    match (attr("minLength"), attr("maxLength")) {
        (Some(min), Some(max)) => parts.push(format!("len: {}..{}", repr(min), repr(max))),
        (Some(min), None) => parts.push(format!("minLength: {}", repr(min))),
        (None, Some(max)) => parts.push(format!("maxLength: {}", repr(max))),
        (None, None) => {}
    }
    match (attr("minItems"), attr("maxItems")) {
        (Some(min), Some(max)) => parts.push(format!("items: {}..{}", repr(min), repr(max))),
        (Some(min), None) => parts.push(format!("minItems: {}", repr(min))),
        (None, Some(max)) => parts.push(format!("maxItems: {}", repr(max))),
        (None, None) => {}
    }
    if attr("uniqueItems").and_then(Value::as_bool) == Some(true) {
        parts.push("uniqueItems".into());
    }
    if attr("readOnly").and_then(Value::as_bool) == Some(true) {
        parts.push("readOnly".into());
    }
    if attr("writeOnly").and_then(Value::as_bool) == Some(true) {
        parts.push("writeOnly".into());
    }
    if attr("deprecated").and_then(Value::as_bool) == Some(true) {
        parts.push("deprecated".into());
    }
    parts.join("; ")
}

pub(crate) fn collect_schema_properties(
    schema: &Value,
    root: &Value,
    limit: usize,
) -> Result<Vec<SchemaProperty>, String> {
    let mut visited = Vec::new();
    let mut out = Vec::new();
    collect_object_properties(schema, "", 0, root, &mut visited, &mut out, limit)?;
    Ok(out)
}

fn collect_object_properties<'a>(
    schema: &'a Value,
    prefix: &str,
    depth: usize,
    root: &'a Value,
    visited: &mut Vec<&'a str>,
    out: &mut Vec<SchemaProperty>,
    limit: usize,
) -> Result<(), String> {
    let saved_visited_len = visited.len();
    let mut layers = Vec::new();
    let mut required = Vec::new();
    collect_level_layers(schema, root, visited, &mut layers, &mut required);
    let result = (|| {
        let mut seen = Vec::new();
        for layer in layers {
            for (name, property) in entries(&layer["properties"]) {
                if seen.contains(&name) {
                    continue;
                }
                seen.push(name);
                if out.len() >= limit {
                    return Err(format!("schema exceeds {limit} properties"));
                }
                let full_name = if prefix.is_empty() {
                    name.to_owned()
                } else {
                    format!("{prefix}.{name}")
                };
                let target = local_target(property, root).unwrap_or(property);
                out.push(SchemaProperty {
                    name: full_name.clone(),
                    schema_type: schema_type(property, root),
                    required: required.contains(&name),
                    constraints: schema_constraints(property, target),
                    description: repr(
                        property
                            .get("description")
                            .filter(|value| !value.is_null())
                            .unwrap_or(&target["description"]),
                    ),
                });
                if depth + 1 < 6 {
                    descend_property(
                        property,
                        target,
                        &full_name,
                        depth + 1,
                        root,
                        visited,
                        out,
                        limit,
                    )?;
                }
            }
        }
        Ok(())
    })();
    visited.truncate(saved_visited_len);
    result
}

fn collect_level_layers<'a>(
    schema: &'a Value,
    root: &'a Value,
    visited: &mut Vec<&'a str>,
    layers: &mut Vec<&'a Value>,
    required: &mut Vec<&'a str>,
) {
    layers.push(schema);
    required.extend(items(&schema["required"]).filter_map(Value::as_str));
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str)
        && !visited.contains(&reference)
        && visited.len() < 32
        && let Some(fragment) = reference.strip_prefix('#')
        && let Some(pointer) = decode_fragment(fragment)
        && let Some(target) = root.pointer(&pointer)
    {
        visited.push(reference);
        collect_level_layers(target, root, visited, layers, required);
    }
    for branch in items(&schema["allOf"]) {
        collect_level_layers(branch, root, visited, layers, required);
    }
}

#[allow(clippy::too_many_arguments)]
fn descend_property<'a>(
    property: &'a Value,
    target: &'a Value,
    prefix: &str,
    depth: usize,
    root: &'a Value,
    visited: &mut Vec<&'a str>,
    out: &mut Vec<SchemaProperty>,
    limit: usize,
) -> Result<(), String> {
    collect_object_properties(property, prefix, depth, root, visited, out, limit)?;
    if let Some(items_schema) = property
        .get("items")
        .filter(|value| value.is_object())
        .or_else(|| target.get("items").filter(|value| value.is_object()))
    {
        let prop_ref = property.get("$ref").and_then(Value::as_str);
        if prop_ref.is_some_and(|reference| visited.contains(&reference)) {
            return Ok(());
        }
        let saved_visited_len = visited.len();
        if let Some(reference) = prop_ref {
            visited.push(reference);
        }
        let items_prefix = format!("{prefix}[]");
        let result = collect_object_properties(
            items_schema,
            &items_prefix,
            depth,
            root,
            visited,
            out,
            limit,
        );
        visited.truncate(saved_visited_len);
        return result;
    }
    Ok(())
}

fn json_schema(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let (root, source_lang) = value_with_lang(source)?;
    let schema = local_target(&root, &root).unwrap_or(&root);
    let mut props = collect_schema_properties(&root, &root, MAX_SPEC_ROWS)
        .map_err(|_| "JSON Schema exceeds 1024 properties".to_owned())?;
    if props.is_empty() {
        let mut visited = Vec::new();
        for (index, variant) in items(&schema["oneOf"])
            .chain(items(&schema["anyOf"]))
            .enumerate()
        {
            if props.len() >= MAX_SPEC_ROWS {
                return Err("JSON Schema exceeds 1024 properties".into());
            }
            let target = local_target(variant, &root).unwrap_or(variant);
            let variant_title = text(
                variant
                    .get("title")
                    .filter(|value| !value.is_null())
                    .unwrap_or(&target["title"]),
            );
            let variant_name = if !variant_title.is_empty() {
                variant_title.to_owned()
            } else if let Some(reference) = variant.get("$ref").and_then(Value::as_str) {
                reference.to_owned()
            } else {
                format!("Variant {}", index + 1)
            };
            props.push(SchemaProperty {
                name: variant_name.clone(),
                schema_type: schema_type(variant, &root),
                required: false,
                constraints: schema_constraints(variant, target),
                description: repr(
                    variant
                        .get("description")
                        .filter(|value| !value.is_null())
                        .unwrap_or(&target["description"]),
                ),
            });
            collect_object_properties(
                variant,
                &variant_name,
                1,
                &root,
                &mut visited,
                &mut props,
                MAX_SPEC_ROWS,
            )
            .map_err(|_| "JSON Schema exceeds 1024 properties".to_owned())?;
        }
    }
    if props.is_empty() {
        return Err("expected a schema with properties".into());
    }
    let caption = text(root.get("title").unwrap_or(&schema["title"]));
    let title = if caption.is_empty() {
        "JSON Schema"
    } else {
        caption
    };
    let config = RenderConfig {
        prefix: "spec",
        title,
        source,
        source_lang,
        source_label: source_label_for_lang(source_lang),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let rows = props.into_iter().map(|prop| {
                vec![
                    prop.name,
                    prop.schema_type,
                    if prop.required { "yes" } else { "" }.into(),
                    prop.constraints,
                    prop.description,
                ]
            });
            let mut html = table(
                title,
                &["Property", "Type", "Required", "Constraints", "Description"],
                rows,
            );
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let prop_count = props.len().to_string();
            let root_type = schema_type(schema, &root);
            let overview = [
                ("Dialect", text(&root["$schema"])),
                ("Type", root_type.as_str()),
                ("Properties", prop_count.as_str()),
            ];
            let entries = props
                .into_iter()
                .map(|prop| Entry {
                    name: prop.name,
                    cells: vec![
                        Cell::Text(prop.schema_type),
                        Cell::Text(if prop.required { "yes" } else { "" }.into()),
                        Cell::Text(prop.constraints),
                        Cell::Text(prop.description),
                    ],
                })
                .collect();
            let sections = [Section {
                title: "Properties".into(),
                columns: vec![
                    "Property".into(),
                    "Type".into(),
                    "Required".into(),
                    "Constraints".into(),
                    "Description".into(),
                ],
                entries,
            }];
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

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

fn decision_table(source: &str, attrs: &str) -> Rendered {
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

fn dmn(source: &str, attrs: &str) -> Rendered {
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
                        .or_else(|| {
                            column
                                .descendants()
                                .find(|node| node.has_tag_name((ns, "text")))
                                .and_then(|node| node.text())
                        })
                        .unwrap_or(column.tag_name().name())
                        .to_owned(),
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
                            .and_then(|node| node.text())
                            .unwrap_or_default()
                            .to_owned()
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

#[derive(Deserialize)]
struct Traceability {
    #[serde(default)]
    title: String,
    requirements: Vec<Requirement>,
}

#[derive(Deserialize)]
struct Requirement {
    id: String,
    title: String,
    #[serde(default)]
    decisions: Vec<String>,
    #[serde(default)]
    tests: Vec<String>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    owner: String,
    #[serde(default)]
    notes: String,
}

fn traceability(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let title_attr = nonempty_attr(attrs, "title");
    let status_filter = nonempty_attr(attrs, "status");
    let trace: Traceability = parse_yaml(source).map_err(|error| error.to_string())?;
    if trace.requirements.is_empty() {
        return Err("expected at least one requirement".into());
    }
    if trace.requirements.len() > MAX_SPEC_ROWS {
        return Err("traceability matrix exceeds 1024 requirements".into());
    }
    let filtered: Vec<Requirement> = trace
        .requirements
        .into_iter()
        .filter(|req| {
            status_filter
                .as_deref()
                .is_none_or(|wanted| req.status.trim().eq_ignore_ascii_case(wanted.trim()))
        })
        .collect();
    if filtered.is_empty() {
        return Err("no matching requirements".into());
    }
    let title = title_attr.as_deref().unwrap_or_else(|| {
        if trace.title.is_empty() {
            "Traceability"
        } else {
            &trace.title
        }
    });
    let src_lang = detect_source_lang(source);
    let config = RenderConfig {
        prefix: "spec",
        title,
        source,
        source_lang: src_lang,
        source_label: source_label_for_lang(src_lang),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let has_status = filtered.iter().any(|req| !req.status.trim().is_empty());
            let has_owner = filtered.iter().any(|req| !req.owner.trim().is_empty());
            let has_notes = filtered.iter().any(|req| !req.notes.trim().is_empty());
            let mut headers = vec!["ID", "Requirement", "Decisions", "Tests"];
            if has_status {
                headers.push("Status");
            }
            if has_owner {
                headers.push("Owner");
            }
            if has_notes {
                headers.push("Notes");
            }
            let rows = filtered.into_iter().map(|requirement| {
                let mut row = vec![
                    requirement.id,
                    requirement.title,
                    requirement.decisions.join(", "),
                    requirement.tests.join(", "),
                ];
                if has_status {
                    row.push(requirement.status);
                }
                if has_owner {
                    row.push(requirement.owner);
                }
                if has_notes {
                    row.push(requirement.notes);
                }
                row
            });
            let mut html = table(title, &headers, rows);
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let total = filtered.len();
            let with_decisions = filtered
                .iter()
                .filter(|req| !req.decisions.is_empty())
                .count();
            let with_tests = filtered.iter().filter(|req| !req.tests.is_empty()).count();
            let total_str = total.to_string();
            let dec_cov = format!("{with_decisions}/{total}");
            let test_cov = format!("{with_tests}/{total}");
            let filter_str = status_filter.unwrap_or_default();
            let overview = [
                ("Requirements", total_str.as_str()),
                ("With decisions", dec_cov.as_str()),
                ("With tests", test_cov.as_str()),
                ("Filter", filter_str.as_str()),
            ];
            let entries = filtered
                .into_iter()
                .map(|req| {
                    let name = if req.title.trim().is_empty() {
                        req.id.clone()
                    } else {
                        format!("{} — {}", req.id, req.title)
                    };
                    Entry {
                        name,
                        cells: vec![
                            Cell::Text(req.title),
                            Cell::Text(req.status),
                            Cell::Text(req.owner),
                            Cell::Text(req.decisions.join(", ")),
                            Cell::Text(req.tests.join(", ")),
                            Cell::Text(req.notes),
                        ],
                    }
                })
                .collect();
            let sections = [Section {
                title: "Requirements".into(),
                columns: vec![
                    "Requirement".into(),
                    "Title".into(),
                    "Status".into(),
                    "Owner".into(),
                    "Decisions".into(),
                    "Tests".into(),
                    "Notes".into(),
                ],
                entries,
            }];
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn gherkin(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let tag = attribute(attrs, "tag");
    let title_attr = nonempty_attr(attrs, "title");
    let feature =
        gherkin::Feature::parse(source, Default::default()).map_err(|error| error.to_string())?;
    let tag_filter = tag.as_deref().map(|tag| tag.trim_start_matches('@'));
    let select = |tags: &[String]| tag_filter.is_none_or(|t| tags.iter().any(|value| value == t));

    let mut rows = Vec::new();
    let mut section_groups: Vec<(Option<&gherkin::Rule>, Vec<Entry>)> = Vec::new();
    let mut total_scenarios = 0usize;

    for (rule, scenarios) in std::iter::once((None, &feature.scenarios)).chain(
        feature
            .rules
            .iter()
            .map(|rule| (Some(rule), &rule.scenarios)),
    ) {
        let inherited_match = select(&feature.tags) || rule.is_some_and(|rule| select(&rule.tags));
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
                if rows.len() >= MAX_SPEC_ROWS {
                    return Err("Gherkin preview exceeds 1024 rows".into());
                }
                let mut content = step.to_string();
                if let Some(docstring) = &step.docstring {
                    content.push_str(&format!(" · {docstring}"));
                }
                if let Some(data) = &step.table {
                    append_gherkin_table(&mut content, data);
                }
                rows.push(vec![label.into(), scenario.name.clone(), content]);

                if layout == Layout::Tree {
                    let mut detail = step.value.clone();
                    if let Some(docstring) = &step.docstring {
                        detail.push_str(&format!(" · {docstring}"));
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
                    if rows.len() >= MAX_SPEC_ROWS {
                        return Err("Gherkin preview exceeds 1024 rows".into());
                    }
                    let example_label = example
                        .name
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .unwrap_or(example.keyword.trim());
                    let mut content = example
                        .name
                        .as_deref()
                        .unwrap_or(&example.keyword)
                        .to_owned();
                    append_gherkin_table(&mut content, example_table);
                    rows.push(vec![label.into(), scenario.name.clone(), content]);

                    if layout == Layout::Tree {
                        let example_rows = example_table
                            .rows
                            .iter()
                            .map(|row| row.join(" | "))
                            .collect::<Vec<_>>()
                            .join(" · ");
                        example_fields.push((example_label.to_owned(), example_rows));
                    }
                }
            }
            total_scenarios += 1;
            if layout == Layout::Tree {
                let scenario_tags = scenario
                    .tags
                    .iter()
                    .map(|tag| format!("@{tag}"))
                    .collect::<Vec<_>>()
                    .join(", ");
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
    if rows.is_empty() {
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
            let mut html = table(
                title_attr.as_deref().unwrap_or(&feature.name),
                &["Rule", "Scenario", "Step or example"],
                rows,
            );
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let feature_desc = feature.description.as_deref().unwrap_or("").trim();
            let feature_tags = feature
                .tags
                .iter()
                .map(|tag| format!("@{tag}"))
                .collect::<Vec<_>>()
                .join(", ");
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

fn append_gherkin_table(output: &mut String, table: &gherkin::Table) {
    for row in &table.rows {
        output.push_str(" · ");
        output.push_str(&row.join(" | "));
    }
}

fn sql_ddl(source: &str, attrs: &str) -> Rendered {
    use sqlparser::{
        ast::Statement,
        dialect::{Dialect, PostgreSqlDialect, SQLiteDialect},
        parser::Parser,
    };
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let (dialect, dialect_label): (&dyn Dialect, &str) =
        match attribute(attrs, "dialect").as_deref() {
            None | Some("postgres" | "postgresql") => (&PostgreSqlDialect {}, "PostgreSQL"),
            Some("sqlite") => (&SQLiteDialect {}, "SQLite"),
            Some(_) => return Err("choose PostgreSQL or SQLite".into()),
        };
    let statements = Parser::new(dialect)
        .with_recursion_limit(32)
        .try_with_sql(source)
        .and_then(|mut parser| parser.parse_statements())
        .map_err(|error| error.to_string())?;
    let selected = attribute(attrs, "table");
    let matches = |name: &str| selected.as_ref().is_none_or(|selected| selected == name);
    let mut output = String::new();
    let mut table_entries = Vec::new();
    let mut index_entries = Vec::new();
    let mut first_table_name = String::new();
    let mut table_count = 0usize;
    let mut index_count = 0usize;
    let mut total_rows = 0usize;
    for statement in statements {
        match statement {
            Statement::CreateTable(def) if matches(&def.name.to_string()) => {
                total_rows += def.columns.len() + def.constraints.len();
                if total_rows > MAX_SPEC_ROWS {
                    return Err("SQL DDL preview exceeds 1024 entries".into());
                }
                let table_name = def.name.to_string();
                if table_count == 0 {
                    first_table_name = table_name.clone();
                }
                table_count += 1;
                let col_rows = def
                    .columns
                    .iter()
                    .map(|column| {
                        let options = column
                            .options
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(" ");
                        vec![
                            column.name.to_string(),
                            column.data_type.to_string(),
                            options,
                        ]
                    })
                    .collect::<Vec<_>>();
                let constraint_strings = def
                    .constraints
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>();
                output.push_str(&table(
                    &table_name,
                    &["Column", "Type", "Options"],
                    col_rows.clone(),
                ));
                if !constraint_strings.is_empty() {
                    output.push_str(&table(
                        "Table constraints",
                        &["Constraint"],
                        constraint_strings.iter().cloned().map(|c| vec![c]),
                    ));
                }
                if layout == Layout::Tree {
                    let col_fields = col_rows
                        .into_iter()
                        .map(|row| {
                            let detail = join_nonempty(&[row[1].as_str(), row[2].as_str()], " ");
                            (row[0].clone(), detail)
                        })
                        .collect();
                    let constraint_fields = constraint_strings
                        .into_iter()
                        .enumerate()
                        .map(|(index, constraint)| {
                            (format!("Constraint {}", index + 1), constraint)
                        })
                        .collect();
                    table_entries.push(Entry {
                        name: table_name,
                        cells: vec![
                            Cell::Fields {
                                values: col_fields,
                                table_labels: false,
                            },
                            Cell::Fields {
                                values: constraint_fields,
                                table_labels: false,
                            },
                        ],
                    });
                }
            }
            Statement::CreateIndex(index) if matches(&index.table_name.to_string()) => {
                total_rows += 1;
                index_count += 1;
                if total_rows > MAX_SPEC_ROWS {
                    return Err("SQL DDL preview exceeds 1024 entries".into());
                }
                let table_name = index.table_name.to_string();
                let definition = index.to_string();
                output.push_str(&table(
                    "Index",
                    &["Table", "Definition"],
                    [vec![table_name.clone(), definition.clone()]],
                ));
                if layout == Layout::Tree {
                    let index_name =
                        index
                            .name
                            .as_ref()
                            .map(ToString::to_string)
                            .unwrap_or_else(|| {
                                format!("{table_name} index {}", index_entries.len() + 1)
                            });
                    index_entries.push(Entry {
                        name: index_name,
                        cells: vec![Cell::Text(table_name), Cell::Text(definition)],
                    });
                }
            }
            Statement::CreateTable(_) | Statement::CreateIndex(_) => continue,
            _ => return Err("only CREATE TABLE and CREATE INDEX are displayed".into()),
        }
    }
    if output.is_empty() {
        return Err("no matching table or index".into());
    }
    let title = if table_count == 1 && index_count == 0 && selected.is_some() {
        first_table_name.as_str()
    } else {
        "SQL DDL"
    };
    let config = RenderConfig {
        prefix: "spec",
        title,
        source,
        source_lang: "sql",
        source_label: source_label_for_lang("sql"),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            if include_source {
                append_source_disclosure(&mut output, &config);
            }
            Ok(output)
        }
        Layout::Tree => {
            let tables_count = table_entries.len().to_string();
            let indexes_count = index_entries.len().to_string();
            let overview = [
                ("Dialect", dialect_label),
                ("Tables", tables_count.as_str()),
                ("Indexes", indexes_count.as_str()),
            ];
            let mut sections = Vec::new();
            if !table_entries.is_empty() {
                sections.push(Section {
                    title: "Tables".into(),
                    columns: vec!["Table".into(), "Columns".into(), "Constraints".into()],
                    entries: table_entries,
                });
            }
            if !index_entries.is_empty() {
                sections.push(Section {
                    title: "Indexes".into(),
                    columns: vec!["Index".into(), "Table".into(), "Definition".into()],
                    entries: index_entries,
                });
            }
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn catalog(source: &str, caption: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let title_attr = nonempty_attr(attrs, "title");
    let (data, source_lang) = value_with_lang(source)?;
    let object = data.as_object().ok_or("expected a specification mapping")?;
    if object.is_empty() {
        return Err("expected at least one specification field".into());
    }
    let title = title_attr
        .as_deref()
        .or_else(|| {
            data["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(caption);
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
        if name == "title" {
            continue;
        }
        if let Some(rows) = field
            .as_array()
            .filter(|rows| !rows.is_empty() && rows.iter().all(Value::is_object))
        {
            let mut headers = Vec::new();
            for row in rows {
                for key in row.as_object().expect("object row").keys() {
                    if !headers.contains(&key.as_str()) {
                        headers.push(key.as_str());
                    }
                }
            }
            if headers.is_empty() {
                continue;
            }
            let cell_count = headers.len().saturating_mul(rows.len());
            if cell_count > 1_000 {
                return Err(format!("too many table cells in {name}"));
            }
            total_cells = total_cells.saturating_add(cell_count);
            if total_cells > 4_096 {
                return Err("catalog tables exceed 4096 cells".into());
            }
            match layout {
                Layout::Source => {}
                Layout::Table => {
                    let table_caption = format!("{title} · {name}");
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
                        .position(|header| {
                            matches!(
                                header.to_ascii_lowercase().as_str(),
                                "id" | "name"
                                    | "title"
                                    | "term"
                                    | "task"
                                    | "rule"
                                    | "endpoint"
                                    | "path"
                                    | "state"
                                    | "role"
                                    | "field"
                                    | "action"
                                    | "metric"
                                    | "component"
                                    | "service"
                                    | "item"
                            )
                        })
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
            let rendered = catalog_cell(field);
            match layout {
                Layout::Source => {}
                Layout::Table => summaries.push(vec![name.clone(), rendered]),
                Layout::Tree => scalars.push((name.clone(), rendered)),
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

fn catalog_cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(num) => num.to_string(),
        Value::Array(items) if items.iter().all(is_primitive) => items
            .iter()
            .map(catalog_cell)
            .filter(|part| !part.trim().is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(map) if !map.is_empty() && map.values().all(is_primitive) => {
            let parts: Vec<String> = map
                .iter()
                .filter_map(|(key, val)| {
                    let rendered = catalog_cell(val);
                    (!rendered.trim().is_empty()).then(|| format!("{key}: {rendered}"))
                })
                .collect();
            if parts.is_empty() {
                value.to_string()
            } else {
                parts.join(" · ")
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

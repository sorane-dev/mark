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
mod table_schema;

type Rendered = Result<String, String>;

const MAX_SPEC_ROWS: usize = 1_024;

pub(crate) fn render(language: &str, source: &str, attrs: &str) -> Rendered {
    match language {
        "openapi" => openapi(source, attrs),
        "json-schema" => json_schema(source, attrs),
        "gherkin" => gherkin(source, attribute(attrs, "tag").as_deref()),
        "decision-table" => decision_table(source),
        "dmn" => dmn(source, attrs),
        "traceability" => traceability(source),
        "sql-ddl" => sql_ddl(source, attrs),
        "asyncapi" if attrs.split_whitespace().next() == Some("preview") => {
            asyncapi::render(source, attrs)
        }
        "cyclonedx" => cyclonedx::render(source, attrs),
        "table-schema" => table_schema::render(source, attrs),
        _ => catalog(
            source,
            catalog_title(language).expect("supported specification"),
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

fn value(source: &str) -> Result<Value, String> {
    value_with_lang(source).map(|(parsed, _)| parsed)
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
    inputs: Vec<String>,
    outputs: Vec<String>,
    rules: Vec<DecisionRule>,
}

#[derive(Deserialize)]
struct DecisionRule {
    when: Vec<Value>,
    then: Vec<Value>,
}

fn decision_table(source: &str) -> Rendered {
    let decision: Decisions = parse_yaml(source).map_err(|error| error.to_string())?;
    let headers = decision
        .inputs
        .iter()
        .chain(&decision.outputs)
        .map(String::as_str)
        .collect::<Vec<_>>();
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
            Ok(rule.when.iter().chain(&rule.then).map(repr).collect())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if decision.inputs.is_empty() || decision.outputs.is_empty() || rows.is_empty() {
        return Err("expected inputs, outputs and at least one rule".into());
    }
    let title = if decision.title.is_empty() {
        "Decision table"
    } else {
        &decision.title
    };
    let title = caption(title, &decision.hit_policy);
    Ok(table(&title, &headers, rows))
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
}

fn traceability(source: &str) -> Rendered {
    let trace: Traceability = parse_yaml(source).map_err(|error| error.to_string())?;
    if trace.requirements.is_empty() {
        return Err("expected at least one requirement".into());
    }
    if trace.requirements.len() > MAX_SPEC_ROWS {
        return Err("traceability matrix exceeds 1024 requirements".into());
    }
    let rows = trace.requirements.into_iter().map(|requirement| {
        vec![
            requirement.id,
            requirement.title,
            requirement.decisions.join(", "),
            requirement.tests.join(", "),
        ]
    });
    let title = if trace.title.is_empty() {
        "Traceability"
    } else {
        &trace.title
    };
    Ok(table(
        title,
        &["ID", "Requirement", "Decisions", "Tests"],
        rows,
    ))
}

fn gherkin(source: &str, tag: Option<&str>) -> Rendered {
    let feature =
        gherkin::Feature::parse(source, Default::default()).map_err(|error| error.to_string())?;
    let tag = tag.map(|tag| tag.trim_start_matches('@'));
    let select = |tags: &[String]| tag.is_none_or(|tag| tags.iter().any(|value| value == tag));
    let mut rows = Vec::new();
    for (rule, scenarios) in std::iter::once((None, &feature.scenarios)).chain(
        feature
            .rules
            .iter()
            .map(|rule| (Some(rule), &rule.scenarios)),
    ) {
        for scenario in scenarios {
            if !select(&feature.tags)
                && !rule.is_some_and(|rule| select(&rule.tags))
                && !select(&scenario.tags)
                && !scenario
                    .examples
                    .iter()
                    .any(|examples| select(&examples.tags))
            {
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
            for step in steps {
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
            }
            for example in &scenario.examples {
                if let Some(table) = &example.table {
                    if rows.len() >= MAX_SPEC_ROWS {
                        return Err("Gherkin preview exceeds 1024 rows".into());
                    }
                    let mut content = example
                        .name
                        .as_deref()
                        .unwrap_or(&example.keyword)
                        .to_owned();
                    append_gherkin_table(&mut content, table);
                    rows.push(vec![label.into(), scenario.name.clone(), content]);
                }
            }
        }
    }
    if rows.is_empty() {
        return Err("no scenarios matched".into());
    }
    Ok(table(
        &feature.name,
        &["Rule", "Scenario", "Step or example"],
        rows,
    ))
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

fn catalog(source: &str, caption: &str) -> Rendered {
    let data = value(source)?;
    let object = data.as_object().ok_or("expected a specification mapping")?;
    if object.is_empty() {
        return Err("expected at least one specification field".into());
    }
    let caption = data["title"].as_str().unwrap_or(caption);
    let mut summaries = Vec::new();
    let mut tables = String::new();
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
            if headers.len().saturating_mul(rows.len()) > 1_000 {
                return Err(format!("too many table cells in {name}"));
            }
            let caption = format!("{caption} · {name}");
            tables.push_str(&table(
                &caption,
                &headers,
                rows.iter()
                    .map(|row| headers.iter().map(|key| repr(&row[key])).collect()),
            ));
        } else {
            summaries.push(vec![name.clone(), repr(field)]);
        }
    }
    let mut html = if summaries.is_empty() && !tables.is_empty() {
        String::new()
    } else {
        table(caption, &["Field", "Value"], summaries)
    };
    html.push_str(&tables);
    Ok(html)
}

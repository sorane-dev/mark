// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, fmt::Write as _};

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::{attribute, table};

use super::{
    MAX_SPEC_ROWS, Rendered, collect_object_properties, collect_schema_properties, entries, items,
    join_nonempty, local_target, repr, schema_constraints, schema_type, text, value_with_lang,
};

pub(super) fn openapi(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let selected = attribute(attrs, "operation");
    let (root, source_lang) = value_with_lang(source)?;
    if !text(&root["openapi"]).starts_with("3.") || !root["paths"].is_object() {
        return Err("expected an OpenAPI 3 document with paths".into());
    }
    type ParamCache = (Vec<Vec<String>>, HashMap<(String, String), usize>);
    let mut op_count = 0usize;
    let mut rows = Vec::new();
    let mut op_entries = Vec::new();
    let mut details = String::new();
    let mut total_detail_rows = 0usize;
    for (path, methods) in entries(&root["paths"]) {
        let methods = local_target(methods, &root).unwrap_or(methods);
        let mut path_params: Option<ParamCache> = None;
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
            if op_count >= MAX_SPEC_ROWS {
                return Err("OpenAPI preview exceeds 1024 operations".into());
            }
            op_count += 1;
            let deprecated = operation["deprecated"].as_bool() == Some(true);
            let summary = repr(&operation["summary"]);
            let upper_method = if layout == Layout::Table || layout == Layout::Tree {
                method.to_ascii_uppercase()
            } else {
                String::new()
            };
            if layout == Layout::Table {
                let table_summary = match (summary.is_empty(), deprecated) {
                    (false, true) => format!("{summary} [deprecated]"),
                    (true, true) => "[deprecated]".into(),
                    (_, false) => summary.clone(),
                };
                rows.push(vec![
                    upper_method.clone(),
                    path.into(),
                    id.into(),
                    table_summary,
                ]);
            }

            if selected.is_some() || layout == Layout::Tree {
                let (mut params, mut index_by_key) = match &path_params {
                    Some(cached) => cached.clone(),
                    None => {
                        let mut p_rows = Vec::new();
                        let mut p_idx = HashMap::new();
                        append_parameters(&methods["parameters"], &root, &mut p_rows, &mut p_idx)?;
                        let cached = (p_rows, p_idx);
                        path_params = Some(cached.clone());
                        cached
                    }
                };
                append_parameters(
                    &operation["parameters"],
                    &root,
                    &mut params,
                    &mut index_by_key,
                )?;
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
                total_detail_rows += params.len() + response_rows.len() + request_rows.len();
                if total_detail_rows > MAX_SPEC_ROWS * 4 {
                    return Err("OpenAPI preview exceeds 4096 operation detail entries".into());
                }

                if selected.is_some() && layout == Layout::Table {
                    if !params.is_empty() {
                        details.push_str(&table(
                            "Parameters",
                            &["Name", "In", "Required", "Type", "Reference"],
                            params,
                        ));
                    }
                    if !response_rows.is_empty() {
                        details.push_str(&table(
                            "Responses",
                            &["Status", "Description", "Media type", "Schema", "Reference"],
                            response_rows,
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
                            request_rows,
                        ));
                    }
                } else if layout == Layout::Tree {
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
                            let val = if val.is_empty() { "any".into() } else { val };
                            (key, val)
                        })
                        .collect();
                    let request_fields = request_rows
                        .into_iter()
                        .map(|row| {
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
                            let val = if val.is_empty() { "—".into() } else { val };
                            (key, val)
                        })
                        .collect();
                    let response_fields = response_rows
                        .into_iter()
                        .map(|row| {
                            let key = if row[2].is_empty() {
                                format!("{} response", row[0])
                            } else {
                                format!("{} ({})", row[0], row[2])
                            };
                            let val = join_nonempty(
                                &[row[3].as_str(), row[1].as_str(), row[4].as_str()],
                                " · ",
                            );
                            let val = if val.is_empty() { "—".into() } else { val };
                            (key, val)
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
    if op_count == 0 {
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
                let mut total_schema_props = 0usize;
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
                    let props = collect_schema_properties(schema_val, &root, MAX_SPEC_ROWS)?;
                    total_schema_props += props.len().max(1);
                    if total_schema_props > MAX_SPEC_ROWS * 4 {
                        return Err("OpenAPI preview exceeds 4096 schema properties".into());
                    }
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
                                let detail = if detail.is_empty() {
                                    "any".into()
                                } else {
                                    detail
                                };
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
                                    .filter(|v| !v.is_null())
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

pub(super) fn json_schema(source: &str, attrs: &str) -> Rendered {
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
            props.push(super::SchemaProperty {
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
    let caption = text(
        root.get("title")
            .filter(|v| !v.is_null())
            .unwrap_or(&schema["title"]),
    );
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

fn append_parameters(
    source: &Value,
    root: &Value,
    rows: &mut Vec<Vec<String>>,
    index_by_key: &mut HashMap<(String, String), usize>,
) -> Result<(), String> {
    for param in items(source) {
        let target = local_target(param, root).unwrap_or(param);
        let schema_ty = schema_type(&target["schema"], root);
        let param_type = if schema_ty.is_empty() && target["content"].is_object() {
            let mut joined = String::new();
            for (media, schema) in media_types(target, root) {
                if media.is_empty() && schema.is_empty() {
                    continue;
                }
                if !joined.is_empty() {
                    joined.push_str(", ");
                }
                if schema.is_empty() {
                    joined.push_str(&media);
                } else if media.is_empty() {
                    joined.push_str(&schema);
                } else {
                    let _ = write!(joined, "{media}: {schema}");
                }
            }
            joined
        } else {
            schema_ty
        };
        let row = vec![
            repr(&target["name"]),
            repr(&target["in"]),
            repr(&target["required"]),
            param_type,
            repr(&param["$ref"]),
        ];
        if !row[0].is_empty()
            && !row[1].is_empty()
            && let Some(&existing_idx) = index_by_key.get(&(row[0].clone(), row[1].clone()))
        {
            rows[existing_idx] = row;
        } else {
            if rows.len() >= MAX_SPEC_ROWS {
                return Err("OpenAPI preview exceeds 1024 parameters".into());
            }
            let idx = rows.len();
            if !row[0].is_empty() && !row[1].is_empty() {
                index_by_key.insert((row[0].clone(), row[1].clone()), idx);
            }
            rows.push(row);
        }
    }
    Ok(())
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

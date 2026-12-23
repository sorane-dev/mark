// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, fmt::Write as _};

use serde_json::Value;

use crate::disclosure::{Cell, Entry, Layout, Section};
use crate::fence::{attribute, table};

use super::{
    MAX_SPEC_ROWS, Rendered, SpecLayout, collect_object_properties, collect_schema_properties,
    entries, items, join_nonempty, local_target, push_section, repr, schema_constraints,
    schema_type, text, value_with_lang,
};

#[derive(serde::Serialize)]
pub(super) struct OpenApiOperation {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) operation_id: Option<String>,
    pub(super) method: String,
    pub(super) path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) tags: Vec<String>,
}

#[derive(serde::Serialize)]
pub(super) struct ExtractedOpenApi {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) version: Option<String>,
    pub(super) openapi: String,
    pub(super) operations: Vec<OpenApiOperation>,
    pub(super) schemas: Vec<String>,
}

pub(super) fn extract_openapi(source: &str) -> Result<ExtractedOpenApi, String> {
    let (root, _) = value_with_lang(source)?;
    let spec_version = text(&root["openapi"]).trim().to_owned();
    if !spec_version.starts_with("3.") || !root["paths"].is_object() {
        return Err("expected an OpenAPI 3 document with paths".into());
    }
    let title = text(&root["info"]["title"]).trim();
    let title = (!title.is_empty()).then(|| title.to_owned());
    let version = text(&root["info"]["version"]).trim();
    let version = (!version.is_empty()).then(|| version.to_owned());
    let mut operations = Vec::new();
    for (path, methods) in entries(&root["paths"]) {
        let methods = local_target(methods, &root).unwrap_or(methods);
        for (method, operation) in entries(methods) {
            if !matches!(
                method,
                "get" | "put" | "post" | "delete" | "options" | "head" | "patch" | "trace"
            ) {
                continue;
            }
            if operations.len() >= MAX_SPEC_ROWS {
                return Err("OpenAPI preview exceeds 1024 operations".into());
            }
            let op_id = text(&operation["operationId"]).trim();
            let op_summary = repr(&operation["summary"]);
            let tags = items(&operation["tags"])
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect();
            operations.push(OpenApiOperation {
                operation_id: (!op_id.is_empty()).then(|| op_id.to_owned()),
                method: method.to_ascii_uppercase(),
                path: path.to_owned(),
                summary: (!op_summary.trim().is_empty()).then_some(op_summary),
                tags,
            });
        }
    }
    let schemas = root["components"]["schemas"]
        .as_object()
        .map(|map| map.keys().take(MAX_SPEC_ROWS).cloned().collect())
        .unwrap_or_default();
    Ok(ExtractedOpenApi {
        title,
        version,
        openapi: spec_version,
        operations,
        schemas,
    })
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let parsed = extract_openapi(source).ok()?;
    let title = parsed.title.as_deref().unwrap_or("OpenAPI");
    let ver = parsed
        .version
        .as_deref()
        .map(|v| format!(" v{v}"))
        .unwrap_or_default();
    let mut out = format!(
        "[OpenAPI {}] {title}{ver} (operations: {}, schemas: {})",
        parsed.openapi,
        parsed.operations.len(),
        parsed.schemas.len()
    );
    for op in parsed.operations.iter().take(40) {
        let id_part = op
            .operation_id
            .as_deref()
            .map(|id| format!(" ({id})"))
            .unwrap_or_default();
        let sum_part = op
            .summary
            .as_deref()
            .map(|s| format!(": {}", crate::util::truncate_single_line(s, 90)))
            .unwrap_or_default();
        let _ = write!(out, "\n・ {} {}{id_part}{sum_part}", op.method, op.path);
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    match extract_openapi(source) {
        Ok(parsed) => {
            let title = parsed.title.clone().or_else(|| Some("OpenAPI".into()));
            let mut entities = Vec::with_capacity(parsed.operations.len() + parsed.schemas.len());
            for op in &parsed.operations {
                let id = op
                    .operation_id
                    .clone()
                    .unwrap_or_else(|| format!("{}-{}", op.method, op.path));
                entities.push(crate::analysis::spec_extract::ExtractedEntity {
                    kind: "operation".into(),
                    id: id.clone(),
                    anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                        "operation",
                        &id,
                    )),
                    label: op
                        .summary
                        .clone()
                        .or_else(|| Some(format!("{} {}", op.method, op.path))),
                    references: Vec::new(),
                });
            }
            for schema_name in &parsed.schemas {
                entities.push(crate::analysis::spec_extract::ExtractedEntity {
                    kind: "schema".into(),
                    id: schema_name.clone(),
                    anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                        "schema",
                        schema_name,
                    )),
                    label: Some(schema_name.clone()),
                    references: Vec::new(),
                });
            }
            let data = serde_json::to_value(&parsed).unwrap_or(Value::Null);
            crate::analysis::spec_extract::SpecBlockExtraction::ok(
                title,
                entities,
                Vec::new(),
                data,
            )
        }
        Err(err) => crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    }
}

pub(super) fn extract_json_schema(
    source: &str,
) -> crate::analysis::spec_extract::SpecBlockExtraction {
    if let Err(err) = json_schema(source, "") {
        return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err);
    }
    let Ok((root, _)) = value_with_lang(source) else {
        return crate::analysis::spec_extract::SpecBlockExtraction::from_error(
            "invalid JSON Schema",
        );
    };
    let schema = local_target(&root, &root).unwrap_or(&root);
    let title_str = text(
        root.get("title")
            .filter(|v| !v.is_null())
            .unwrap_or(&schema["title"]),
    )
    .trim();
    let title = (!title_str.is_empty()).then(|| title_str.to_owned());
    let props = collect_schema_properties(&root, &root, MAX_SPEC_ROWS).unwrap_or_default();
    let entities = props
        .iter()
        .map(|prop| crate::analysis::spec_extract::ExtractedEntity {
            kind: "schema-property".into(),
            id: prop.name.clone(),
            anchor: None,
            label: Some(prop.schema_type.clone()),
            references: Vec::new(),
        })
        .collect();
    crate::analysis::spec_extract::SpecBlockExtraction::ok(title, entities, Vec::new(), root)
}

pub(super) fn openapi(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let selected = attribute(attrs, "operation");
    let selected_tag = attribute(attrs, "tag").map(|t| t.to_ascii_lowercase());
    let (root, source_lang) = value_with_lang(source)?;
    if !text(&root["openapi"]).starts_with("3.") || !root["paths"].is_object() {
        return Err("expected an OpenAPI 3 document with paths".into());
    }
    type ParamCache = (Vec<Vec<String>>, HashMap<(String, String), usize>);
    let mut op_count = 0usize;
    let mut rows = Vec::new();
    let mut op_row_ids: Vec<Option<String>> = Vec::new();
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
            if let Some(ref wanted_tag) = selected_tag {
                let has_tag = items(&operation["tags"]).any(|t| {
                    t.as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(wanted_tag))
                });
                if !has_tag {
                    continue;
                }
            }
            if op_count >= MAX_SPEC_ROWS {
                return Err("OpenAPI preview exceeds 1024 operations".into());
            }
            op_count += 1;
            let op_key = if id.trim().is_empty() {
                format!("{} {path}", method.to_ascii_uppercase())
            } else {
                id.to_owned()
            };
            op_row_ids.push(Some(crate::analysis::spec_extract::entity_anchor_id(
                "operation",
                &op_key,
            )));
            let deprecated = operation["deprecated"].as_bool() == Some(true);
            let summary = repr(&operation["summary"]);
            let upper_method = if matches!(spec_layout.layout, Layout::Table | Layout::Tree) {
                method.to_ascii_uppercase()
            } else {
                String::new()
            };
            if spec_layout.layout == Layout::Table {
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

            if selected.is_some() || spec_layout.layout == Layout::Tree {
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

                if selected.is_some() && spec_layout.layout == Layout::Table {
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
                } else if spec_layout.layout == Layout::Tree {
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
    let view = spec_layout.view(title, source, source_lang, source_lang);
    view.render_with_table(
        |html| {
            *html = super::table_with_ids(
                title,
                &["Method", "Path", "Operation", "Summary"],
                rows,
                None,
                &op_row_ids,
            );
            html.push_str(&details);
            Ok(())
        },
        || {
            let op_count = op_entries.len().to_string();
            let selected_op = selected.as_deref().unwrap_or_default();
            let overview = [
                ("OpenAPI", text(&root["openapi"])),
                ("Version", text(&root["info"]["version"])),
                ("Operations", op_count.as_str()),
                ("Operation", selected_op),
            ];
            let mut sections = vec![
                Section::new(
                    "Operations",
                    &[
                        "Operation",
                        "Operation ID",
                        "Summary",
                        "Status",
                        "Parameters",
                        "Request",
                        "Responses",
                    ],
                    op_entries,
                )
                .with_entry_ids(op_row_ids.clone()),
            ];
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
                push_section(
                    &mut sections,
                    "Schemas",
                    &["Schema", "Description", "Properties"],
                    schema_entries,
                );
            }
            Ok(view.render_tree(&overview, &sections))
        },
    )
}

pub(super) fn json_schema(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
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
    let view = spec_layout.view(title, source, source_lang, source_lang);
    view.render_with_table(
        |html| {
            let rows = props.iter().map(|prop| {
                vec![
                    prop.name.clone(),
                    prop.schema_type.clone(),
                    if prop.required { "yes" } else { "" }.into(),
                    prop.constraints.clone(),
                    prop.description.clone(),
                ]
            });
            *html = table(
                title,
                &["Property", "Type", "Required", "Constraints", "Description"],
                rows,
            );
            Ok(())
        },
        || {
            let prop_count = props.len().to_string();
            let root_type = schema_type(schema, &root);
            let overview = [
                ("Dialect", text(&root["$schema"])),
                ("Type", root_type.as_str()),
                ("Properties", prop_count.as_str()),
            ];
            let entries = props
                .iter()
                .map(|prop| Entry {
                    name: prop.name.clone(),
                    cells: vec![
                        Cell::Text(prop.schema_type.clone()),
                        Cell::Text(if prop.required { "yes" } else { "" }.into()),
                        Cell::Text(prop.constraints.clone()),
                        Cell::Text(prop.description.clone()),
                    ],
                })
                .collect();
            let sections = [Section::new(
                "Properties",
                &["Property", "Type", "Required", "Constraints", "Description"],
                entries,
            )];
            Ok(view.render_tree(&overview, &sections))
        },
    )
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

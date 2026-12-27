// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::Value;

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
    util::truncate_chars,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, findings_to_extract, is_unsafe_uri_scheme, nonempty_attr, push_finding,
    push_section, repr, value_with_lang,
};

// ============================================================================
// 1. OpenAPI Overlay 1.0 (`openapi-overlay preview`)
// ============================================================================

struct ParsedOverlay {
    version: String,
    info_title: String,
    extends: String,
    action_entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render_openapi_overlay(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let title_override = nonempty_attr(attrs, "title");

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_openapi_overlay(&data)?;
    let title = title_override.unwrap_or_else(|| {
        if parsed.info_title.is_empty() {
            "OpenAPI Overlay".into()
        } else {
            format!("OpenAPI Overlay · {}", parsed.info_title)
        }
    });
    let view = spec_layout.view(&title, source, source_lang, "openapi-overlay");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Overlay actions",
        &[
            "#",
            "Target (JSONPath)",
            "Operation",
            "Description",
            "Payload",
        ],
        parsed.action_entries,
    );
    if let Some(sec) = findings_section("Static Overlay audits", "Action", &parsed.findings) {
        sections.push(sec);
    }

    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = Vec::new();
    if !parsed.version.is_empty() {
        overview.push(("Overlay", parsed.version.as_str()));
    }
    if !parsed.extends.is_empty() {
        overview.push(("Extends", parsed.extends.as_str()));
    }
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract_openapi_overlay(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_openapi_overlay(&data) else {
        return SpecBlockExtraction::default();
    };
    SpecBlockExtraction {
        title: (!parsed.info_title.is_empty()).then_some(parsed.info_title.clone()),
        entities: vec![ExtractedEntity {
            kind: "openapi-overlay".into(),
            id: if parsed.info_title.is_empty() {
                "openapi-overlay".into()
            } else {
                parsed.info_title
            },
            anchor: None,
            label: Some(format!("{} action(s)", parsed.action_entries.len())),
            references: if parsed.extends.is_empty() {
                Vec::new()
            } else {
                vec![parsed.extends]
            },
        }],
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_openapi_overlay(data: &Value) -> Result<ParsedOverlay, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected an OpenAPI Overlay YAML/JSON mapping".to_owned())?;
    let mut findings = Vec::new();

    let version = obj
        .get("overlay")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if version.is_empty() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing overlay version",
            "overlay",
            "OpenAPI Overlay 1.0 requires top-level 'overlay' version string (e.g. '1.0.0')",
        );
    }

    let info_title = obj
        .get("info")
        .and_then(|i| i.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if obj.get("info").is_none() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing info object",
            "info",
            "OpenAPI Overlay requires an 'info' metadata object",
        );
    }

    let extends = obj
        .get("extends")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if !extends.is_empty() && is_unsafe_uri_scheme(&extends) {
        push_finding(
            &mut findings,
            Severity::High,
            "Unsafe extends URI scheme",
            "extends",
            format!("'extends' URI '{extends}' uses an unsafe scheme"),
        );
    }

    let actions = obj
        .get("actions")
        .and_then(Value::as_array)
        .ok_or_else(|| "expected an 'actions' array in OpenAPI Overlay".to_owned())?;
    if actions.is_empty() {
        return Err("OpenAPI Overlay 'actions' array is empty".into());
    }
    if actions.len() > MAX_SPEC_ROWS {
        return Err("OpenAPI Overlay exceeds 1024 actions".into());
    }

    let mut action_entries = Vec::with_capacity(actions.len());
    for (idx, act) in actions.iter().enumerate() {
        let label = format!("#{}", idx + 1);
        let Some(a_obj) = act.as_object() else {
            push_finding(
                &mut findings,
                Severity::High,
                "Malformed action entry",
                &label,
                "Each Overlay action must be an object",
            );
            continue;
        };
        let target = a_obj
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        if target.is_empty() {
            push_finding(
                &mut findings,
                Severity::High,
                "Missing action target",
                &label,
                "Overlay action requires a JSONPath 'target'",
            );
        } else if !target.starts_with('$') {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Non-standard JSONPath target",
                &label,
                format!("Action target '{target}' does not begin with '$'"),
            );
        }
        let has_update = a_obj.contains_key("update");
        let is_remove = a_obj.get("remove").and_then(Value::as_bool) == Some(true);
        let op = match (has_update, is_remove) {
            (true, true) => {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Ambiguous action (both update and remove)",
                    &label,
                    "Action sets both 'update' and 'remove: true'; Overlay spec applies remove only",
                );
                "remove + update"
            }
            (true, false) => "update",
            (false, true) => "remove",
            (false, false) => {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "No-op action",
                    &label,
                    "Action specifies neither 'update' nor 'remove: true'",
                );
                "no-op"
            }
        };
        let desc = a_obj
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("—")
            .to_owned();
        let payload = a_obj
            .get("update")
            .map(|u| truncate_chars(&repr(u), 100))
            .unwrap_or_else(|| "—".into());

        action_entries.push(Entry {
            name: label,
            cells: vec![
                Cell::Text(if target.is_empty() {
                    "—".into()
                } else {
                    target
                }),
                Cell::Text(op.into()),
                Cell::Text(desc),
                Cell::Text(payload),
            ],
        });
    }

    Ok(ParsedOverlay {
        version,
        info_title,
        extends,
        action_entries,
        findings,
    })
}

// ============================================================================
// 2. OpenRPC 1.x (`openrpc preview`)
// ============================================================================

struct ParsedOpenRpc {
    version: String,
    info_title: String,
    info_version: String,
    method_entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render_openrpc(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let method_filter = attribute(attrs, "method");
    let title_override = nonempty_attr(attrs, "title");

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_openrpc(&data, method_filter.as_deref())?;
    let title = title_override.unwrap_or_else(|| {
        if parsed.info_title.is_empty() {
            "OpenRPC specification".into()
        } else {
            format!("OpenRPC · {}", parsed.info_title)
        }
    });
    let view = spec_layout.view(&title, source, source_lang, "openrpc");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Methods",
        &["Method", "Params", "Result", "Errors", "Summary"],
        parsed.method_entries,
    );
    if let Some(sec) = findings_section("Static OpenRPC audits", "Method", &parsed.findings) {
        sections.push(sec);
    }

    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = Vec::new();
    if !parsed.version.is_empty() {
        overview.push(("OpenRPC", parsed.version.as_str()));
    }
    if !parsed.info_version.is_empty() {
        overview.push(("API version", parsed.info_version.as_str()));
    }
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract_openrpc(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_openrpc(&data, None) else {
        return SpecBlockExtraction::default();
    };
    let entities = parsed
        .method_entries
        .iter()
        .map(|m| ExtractedEntity {
            kind: "rpc-method".into(),
            id: m.name.clone(),
            anchor: None,
            label: Some(m.name.clone()),
            references: Vec::new(),
        })
        .collect();
    SpecBlockExtraction {
        title: (!parsed.info_title.is_empty()).then_some(parsed.info_title),
        entities,
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_openrpc(data: &Value, method_filter: Option<&str>) -> Result<ParsedOpenRpc, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected an OpenRPC JSON/YAML object".to_owned())?;
    let mut findings = Vec::new();

    let version = obj
        .get("openrpc")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if version.is_empty() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing openrpc version",
            "openrpc",
            "OpenRPC document requires top-level 'openrpc' version string",
        );
    }
    let info_title = obj
        .get("info")
        .and_then(|i| i.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let info_version = obj
        .get("info")
        .and_then(|i| i.get("version"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    let methods = obj
        .get("methods")
        .and_then(Value::as_array)
        .ok_or_else(|| "expected a 'methods' array in OpenRPC specification".to_owned())?;
    if methods.is_empty() {
        return Err("OpenRPC 'methods' array is empty".into());
    }
    if methods.len() > MAX_SPEC_ROWS {
        return Err("OpenRPC exceeds 1024 methods".into());
    }

    let mut seen_names = HashSet::new();
    let mut method_entries = Vec::new();

    for m in methods {
        let Some(m_obj) = m.as_object() else {
            continue;
        };
        let name = m_obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("(unnamed)")
            .to_owned();
        if !seen_names.insert(name.clone()) {
            push_finding(
                &mut findings,
                Severity::High,
                "Duplicate RPC method name",
                &name,
                format!("Method '{name}' is defined multiple times"),
            );
        }
        if name.starts_with("rpc.") {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Reserved 'rpc.' method prefix",
                &name,
                format!("JSON-RPC 2.0 reserves 'rpc.' prefix for system extensions ('{name}')"),
            );
        }

        let params: Vec<String> = m_obj
            .get("params")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|p| {
                        let pn = p.get("name").and_then(Value::as_str).unwrap_or("?");
                        let req = if p.get("required").and_then(Value::as_bool) == Some(true) {
                            "*"
                        } else {
                            ""
                        };
                        if p.get("schema").is_none() && p.get("$ref").is_none() {
                            push_finding(
                                &mut findings,
                                Severity::Medium,
                                "Parameter missing schema",
                                &name,
                                format!("Parameter '{pn}' on '{name}' has no 'schema'"),
                            );
                        }
                        format!("{pn}{req}")
                    })
                    .collect()
            })
            .unwrap_or_default();

        let result_desc = if let Some(res) = m_obj.get("result") {
            let rn = res.get("name").and_then(Value::as_str).unwrap_or("result");
            let rtype = res
                .get("schema")
                .and_then(|s| s.get("type"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if rtype.is_empty() {
                rn.to_owned()
            } else {
                format!("{rn}: {rtype}")
            }
        } else {
            "— (notification)".into()
        };

        let errors: Vec<String> = m_obj
            .get("errors")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|e| {
                        let code = e.get("code").map(repr).unwrap_or_else(|| "?".into());
                        let msg = e.get("message").and_then(Value::as_str).unwrap_or("");
                        if msg.is_empty() {
                            code
                        } else {
                            format!("{code} ({msg})")
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        let summary = m_obj
            .get("summary")
            .or_else(|| m_obj.get("description"))
            .and_then(Value::as_str)
            .unwrap_or("—")
            .to_owned();

        if let Some(mf) = method_filter
            && !name.to_ascii_lowercase().contains(&mf.to_ascii_lowercase())
        {
            continue;
        }

        method_entries.push(Entry {
            name,
            cells: vec![
                Cell::Text(if params.is_empty() {
                    "—".into()
                } else {
                    params.join(", ")
                }),
                Cell::Text(result_desc),
                Cell::Text(if errors.is_empty() {
                    "—".into()
                } else {
                    errors.join(", ")
                }),
                Cell::Text(summary),
            ],
        });
    }

    Ok(ParsedOpenRpc {
        version,
        info_title,
        info_version,
        method_entries,
        findings,
    })
}

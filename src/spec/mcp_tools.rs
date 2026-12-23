// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, fmt::Write as _};

use serde_json::Value;

use crate::{disclosure::Layout, util::truncate_single_line};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, array_at, attribute,
    collect_schema_properties, findings_section, findings_summary_count, first_nonempty,
    is_unsafe_uri_scheme, items, nonempty_attr, push_finding, push_section, str_at, text_entry,
    value_with_lang,
};

struct McpToolRow {
    name: String,
    title: String,
    description: String,
    params: String,
    annotations: String,
    output: String,
}

struct McpResourceRow {
    name: String,
    uri: String,
    mime_type: String,
    description: String,
}

struct McpPromptRow {
    name: String,
    args: String,
    description: String,
}

struct ParsedMcp {
    title: String,
    server: String,
    protocol_version: String,
    tools: Vec<McpToolRow>,
    resources: Vec<McpResourceRow>,
    prompts: Vec<McpPromptRow>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (root, src_lang) = value_with_lang(source)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let tool_filter = attribute(attrs, "tool").map(|s| s.trim().to_ascii_lowercase());

    let parsed = parse_mcp(
        &root,
        tool_filter.as_deref().filter(|s| !s.is_empty()),
        nonempty_attr(attrs, "title").as_deref(),
    )?;

    let view = spec_layout.view(&parsed.title, source, src_lang, "mcp-tools");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let tools_str = parsed.tools.len().to_string();
    let res_str = parsed.resources.len().to_string();
    let prompts_str = parsed.prompts.len().to_string();
    let findings_str = findings_summary_count(parsed.findings.len());

    let overview = [
        ("Server", parsed.server.as_str()),
        ("Protocol Version", parsed.protocol_version.as_str()),
        ("Tools", tools_str.as_str()),
        ("Resources", res_str.as_str()),
        ("Prompts", prompts_str.as_str()),
        ("Audit Findings", findings_str.as_str()),
    ];

    let mut sections = Vec::new();
    let tool_entries: Vec<_> = parsed
        .tools
        .iter()
        .map(|t| {
            let display = if t.title.is_empty() || t.title == t.name {
                t.name.clone()
            } else {
                format!("{} ({})", t.name, t.title)
            };
            text_entry(
                display,
                [
                    t.description.clone(),
                    t.params.clone(),
                    t.annotations.clone(),
                    t.output.clone(),
                ],
            )
        })
        .collect();
    push_section(
        &mut sections,
        "Tools",
        &["Tool", "Description", "Parameters", "Annotations", "Output"],
        tool_entries,
    );

    let res_entries: Vec<_> = parsed
        .resources
        .iter()
        .map(|r| {
            text_entry(
                &r.name,
                [r.uri.clone(), r.mime_type.clone(), r.description.clone()],
            )
        })
        .collect();
    push_section(
        &mut sections,
        "Resources",
        &["Name", "URI / Template", "MIME Type", "Description"],
        res_entries,
    );

    let prompt_entries: Vec<_> = parsed
        .prompts
        .iter()
        .map(|p| text_entry(&p.name, [p.args.clone(), p.description.clone()]))
        .collect();
    push_section(
        &mut sections,
        "Prompts",
        &["Prompt", "Arguments", "Description"],
        prompt_entries,
    );

    for sec in &mut sections {
        if sec.title == "Tools" {
            super::attach_entry_ids(sec, "tool");
        }
    }

    if let Some(sec) = findings_section("Audit Findings", "Target", &parsed.findings) {
        sections.push(sec);
    }

    Ok(view.render(&overview, &sections))
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let parsed = parse_mcp(&root, None, None).ok()?;
    let mut out = format!(
        "[MCP] {} (tools: {}, resources: {}, prompts: {})",
        parsed.title,
        parsed.tools.len(),
        parsed.resources.len(),
        parsed.prompts.len()
    );
    for t in parsed.tools.iter().take(40) {
        let params = if t.params.is_empty() {
            String::new()
        } else {
            format!(" [{}]", truncate_single_line(&t.params, 80))
        };
        let _ = write!(
            out,
            "\n・ {}{params}: {}",
            t.name,
            truncate_single_line(&t.description, 100)
        );
    }
    if !parsed.findings.is_empty() {
        let _ = write!(out, "\nFindings: {}", parsed.findings.len());
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let (root, _) = match value_with_lang(source) {
        Ok(v) => v,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let parsed = match parse_mcp(&root, None, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let entities = parsed
        .tools
        .iter()
        .map(|t| crate::analysis::spec_extract::ExtractedEntity {
            kind: "tool".into(),
            id: t.name.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "tool", &t.name,
            )),
            label: if t.title.trim().is_empty() {
                (!t.description.trim().is_empty()).then(|| t.description.clone())
            } else {
                Some(t.title.clone())
            },
            references: Vec::new(),
        })
        .collect();
    let findings = super::findings_to_extract(&parsed.findings);
    let data = serde_json::json!({
        "title": parsed.title,
        "server": parsed.server,
        "protocol_version": parsed.protocol_version,
        "tools": parsed.tools.iter().map(|t| serde_json::json!({
            "name": t.name,
            "title": t.title,
            "description": t.description,
            "params": t.params,
            "annotations": t.annotations,
            "output": t.output,
        })).collect::<Vec<_>>(),
        "resources": parsed.resources.iter().map(|r| serde_json::json!({
            "name": r.name,
            "uri": r.uri,
            "mime_type": r.mime_type,
            "description": r.description,
        })).collect::<Vec<_>>(),
        "prompts": parsed.prompts.iter().map(|p| serde_json::json!({
            "name": p.name,
            "args": p.args,
            "description": p.description,
        })).collect::<Vec<_>>(),
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_mcp(
    root: &Value,
    tool_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedMcp, String> {
    let (raw_tools, raw_resources, raw_templates, raw_prompts, server, protocol_version) =
        match root {
            Value::Array(arr) if !arr.is_empty() => {
                let valid = arr.iter().all(|t| {
                    t.get("name").and_then(Value::as_str).is_some()
                        && t.get("inputSchema").is_some()
                });
                if !valid {
                    return Err(
                        "expected an array of MCP tool definitions with 'name' and 'inputSchema'"
                            .into(),
                    );
                }
                (
                    arr.as_slice(),
                    &[][..],
                    &[][..],
                    &[][..],
                    String::new(),
                    String::new(),
                )
            }
            Value::Object(obj) => {
                let has_mcp_key = ["tools", "resources", "resourceTemplates", "prompts"]
                    .iter()
                    .any(|k| obj.get(*k).is_some_and(Value::is_array));
                if !has_mcp_key {
                    return Err(
                        "expected an MCP manifest with 'tools', 'resources', 'resourceTemplates', or 'prompts'"
                            .into(),
                    );
                }
                let srv_name = first_nonempty(&[
                    str_at(root, &["serverInfo", "name"]),
                    str_at(root, &["server", "name"]),
                    str_at(root, &["name"]),
                ])
                .to_owned();
                let srv_ver = first_nonempty(&[
                    str_at(root, &["serverInfo", "version"]),
                    str_at(root, &["server", "version"]),
                    str_at(root, &["version"]),
                ]);
                let server = if srv_name.is_empty() {
                    String::new()
                } else if srv_ver.is_empty() {
                    srv_name
                } else {
                    format!("{srv_name} ({srv_ver})")
                };
                let protocol = str_at(root, &["protocolVersion"]).to_owned();
                (
                    array_at(root, &["tools"]),
                    array_at(root, &["resources"]),
                    array_at(root, &["resourceTemplates"]),
                    array_at(root, &["prompts"]),
                    server,
                    protocol,
                )
            }
            _ => {
                return Err("expected an MCP JSON/YAML manifest object or tools array".into());
            }
        };

    let total = raw_tools.len() + raw_resources.len() + raw_templates.len() + raw_prompts.len();
    if total > MAX_SPEC_ROWS {
        return Err(format!("MCP manifest exceeds {MAX_SPEC_ROWS} entries"));
    }

    let mut findings = Vec::new();
    let mut seen_tools = HashSet::new();
    let mut tools = Vec::new();

    for (idx, tool) in raw_tools.iter().enumerate() {
        let name = str_at(tool, &["name"]);
        let display_name = if name.is_empty() {
            format!("tool-{}", idx + 1)
        } else {
            name.to_owned()
        };
        if !name.is_empty() && !seen_tools.insert(name.to_owned()) {
            push_finding(
                &mut findings,
                Severity::High,
                "Duplicate tool name",
                &display_name,
                format!("MCP tool '{display_name}' appears multiple times"),
            );
        }

        let title = first_nonempty(&[
            str_at(tool, &["title"]),
            str_at(tool, &["annotations", "title"]),
        ])
        .to_owned();
        let desc = str_at(tool, &["description"]);
        if desc.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Missing tool description",
                &display_name,
                format!("MCP tool '{display_name}' omits description"),
            );
        }

        let params = match tool.get("inputSchema") {
            Some(schema) if schema.is_object() => {
                let props = collect_schema_properties(schema, schema, 64).unwrap_or_default();
                props
                    .into_iter()
                    .map(|p| {
                        let req = if p.required { "*" } else { "" };
                        if p.schema_type.is_empty() {
                            format!("{}{req}", p.name)
                        } else {
                            format!("{}{req}: {}", p.name, p.schema_type)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            }
            _ => {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Invalid tool inputSchema",
                    &display_name,
                    format!(
                        "MCP tool '{display_name}' omits a valid JSON Schema object inputSchema"
                    ),
                );
                String::new()
            }
        };

        let output = match tool.get("outputSchema") {
            Some(schema) if schema.is_object() => {
                let props = collect_schema_properties(schema, schema, 32).unwrap_or_default();
                if props.is_empty() {
                    str_at(schema, &["type"]).to_owned()
                } else {
                    props
                        .into_iter()
                        .map(|p| format!("{}: {}", p.name, p.schema_type))
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            }
            _ => String::new(),
        };

        let ann = &tool["annotations"];
        let read_only = ann.get("readOnlyHint").and_then(Value::as_bool);
        let destructive = ann.get("destructiveHint").and_then(Value::as_bool);
        let idempotent = ann.get("idempotentHint").and_then(Value::as_bool);
        let open_world = ann.get("openWorldHint").and_then(Value::as_bool);
        if read_only == Some(true) && destructive == Some(true) {
            push_finding(
                &mut findings,
                Severity::High,
                "Contradictory tool annotations",
                &display_name,
                "Tool sets both readOnlyHint=true and destructiveHint=true",
            );
        }
        let mut hints = Vec::new();
        for (opt, label) in [
            (read_only, "readOnly"),
            (destructive, "destructive"),
            (idempotent, "idempotent"),
            (open_world, "openWorld"),
        ] {
            if let Some(val) = opt {
                hints.push(format!("{label}={val}"));
            }
        }

        if let Some(want) = tool_filter {
            let matched = display_name.to_ascii_lowercase().contains(want)
                || title.to_ascii_lowercase().contains(want);
            if !matched {
                continue;
            }
        }

        tools.push(McpToolRow {
            name: display_name,
            title,
            description: truncate_single_line(desc, 140),
            params,
            annotations: hints.join(", "),
            output,
        });
    }

    let mut resources = Vec::new();
    for res in raw_resources.iter().chain(raw_templates.iter()) {
        let name = first_nonempty(&[
            str_at(res, &["name"]),
            str_at(res, &["title"]),
            str_at(res, &["uri"]),
            str_at(res, &["uriTemplate"]),
        ])
        .to_owned();
        let uri =
            first_nonempty(&[str_at(res, &["uri"]), str_at(res, &["uriTemplate"])]).to_owned();
        if !uri.is_empty() && is_unsafe_uri_scheme(&uri) {
            push_finding(
                &mut findings,
                Severity::High,
                "Unsafe resource URI",
                &name,
                format!("Disallowed URI scheme in MCP resource '{uri}'"),
            );
        }
        resources.push(McpResourceRow {
            name,
            uri,
            mime_type: str_at(res, &["mimeType"]).to_owned(),
            description: truncate_single_line(str_at(res, &["description"]), 120),
        });
    }

    let mut prompts = Vec::new();
    for p in raw_prompts {
        let name = str_at(p, &["name"]).to_owned();
        let args = items(&p["arguments"])
            .filter_map(|a| {
                let aname = str_at(a, &["name"]);
                if aname.is_empty() {
                    return None;
                }
                let req = a.get("required").and_then(Value::as_bool) == Some(true);
                Some(if req {
                    format!("{aname}*")
                } else {
                    aname.to_owned()
                })
            })
            .collect::<Vec<_>>()
            .join(", ");
        prompts.push(McpPromptRow {
            name,
            args,
            description: truncate_single_line(str_at(p, &["description"]), 120),
        });
    }

    let auto_title = if server.is_empty() {
        format!("MCP Tools ({})", tools.len())
    } else {
        format!("MCP Server: {server}")
    };
    let title = title_override
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .unwrap_or(auto_title);

    Ok(ParsedMcp {
        title,
        server,
        protocol_version,
        tools,
        resources,
        prompts,
        findings,
    })
}

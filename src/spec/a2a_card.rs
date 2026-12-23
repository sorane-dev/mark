// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, fmt::Write as _};

use serde_json::Value;

use crate::{disclosure::Layout, util::truncate_single_line};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, array_at, attribute, entries,
    findings_section, findings_summary_count, first_nonempty, is_unsafe_uri_scheme, items,
    nonempty_attr, push_finding, push_section, str_at, text_entry, value_with_lang,
};

struct AgentSkillRow {
    id: String,
    name: String,
    description: String,
    tags: String,
    modes: String,
    examples: String,
}

struct SecuritySchemeRow {
    name: String,
    scheme_type: String,
    detail: String,
}

struct InterfaceRow {
    target: String,
    kind: String,
    detail: String,
}

struct ParsedAgentCard {
    title: String,
    name: String,
    version: String,
    protocol: String,
    url: String,
    provider: String,
    capabilities: String,
    modes: String,
    skills: Vec<AgentSkillRow>,
    security: Vec<SecuritySchemeRow>,
    interfaces: Vec<InterfaceRow>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (root, src_lang) = value_with_lang(source)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let skill_filter = attribute(attrs, "skill").map(|s| s.trim().to_ascii_lowercase());

    let parsed = parse_agent_card(
        &root,
        skill_filter.as_deref().filter(|s| !s.is_empty()),
        nonempty_attr(attrs, "title").as_deref(),
    )?;

    let view = spec_layout.view(&parsed.title, source, src_lang, "a2a-card");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let skills_str = parsed.skills.len().to_string();
    let findings_str = findings_summary_count(parsed.findings.len());

    let overview = [
        ("Agent", parsed.name.as_str()),
        ("Version", parsed.version.as_str()),
        ("Protocol", parsed.protocol.as_str()),
        ("URL", parsed.url.as_str()),
        ("Provider", parsed.provider.as_str()),
        ("Capabilities", parsed.capabilities.as_str()),
        ("Modes", parsed.modes.as_str()),
        ("Skills", skills_str.as_str()),
        ("Audit Findings", findings_str.as_str()),
    ];

    let mut sections = Vec::new();
    let skill_entries: Vec<_> = parsed
        .skills
        .iter()
        .map(|s| {
            text_entry(
                &s.id,
                [
                    s.name.clone(),
                    s.description.clone(),
                    s.tags.clone(),
                    s.modes.clone(),
                    s.examples.clone(),
                ],
            )
        })
        .collect();
    push_section(
        &mut sections,
        "Skills",
        &["ID", "Name", "Description", "Tags", "Modes", "Examples"],
        skill_entries,
    );

    let sec_entries: Vec<_> = parsed
        .security
        .iter()
        .map(|s| text_entry(&s.name, [s.scheme_type.clone(), s.detail.clone()]))
        .collect();
    push_section(
        &mut sections,
        "Security & Authentication",
        &["Scheme", "Type", "Details"],
        sec_entries,
    );

    let iface_entries: Vec<_> = parsed
        .interfaces
        .iter()
        .map(|i| text_entry(&i.target, [i.kind.clone(), i.detail.clone()]))
        .collect();
    push_section(
        &mut sections,
        "Interfaces & Extensions",
        &["Target / URI", "Kind / Transport", "Details"],
        iface_entries,
    );

    for sec in &mut sections {
        if sec.title == "Skills" {
            super::attach_entry_ids(sec, "skill");
        }
    }

    if let Some(sec) = findings_section("Audit Findings", "Field", &parsed.findings) {
        sections.push(sec);
    }

    Ok(view.render(&overview, &sections))
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let parsed = parse_agent_card(&root, None, None).ok()?;
    let mut out = format!("[A2A Agent Card] {}", parsed.name);
    if !parsed.version.is_empty() {
        let _ = write!(out, " v{}", parsed.version);
    }
    if !parsed.url.is_empty() {
        let _ = write!(out, "\nURL: {}", parsed.url);
    }
    if !parsed.capabilities.is_empty() {
        let _ = write!(out, "\nCapabilities: {}", parsed.capabilities);
    }
    for skill in parsed.skills.iter().take(40) {
        let _ = write!(
            out,
            "\n・ {} ({}): {}",
            skill.name,
            skill.id,
            truncate_single_line(&skill.description, 120)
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
    let parsed = match parse_agent_card(&root, None, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let entities = parsed
        .skills
        .iter()
        .map(|s| crate::analysis::spec_extract::ExtractedEntity {
            kind: "skill".into(),
            id: s.id.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "skill", &s.id,
            )),
            label: (!s.name.trim().is_empty()).then(|| s.name.clone()),
            references: Vec::new(),
        })
        .collect();
    let findings = super::findings_to_extract(&parsed.findings);
    let data = serde_json::json!({
        "title": parsed.title,
        "name": parsed.name,
        "version": parsed.version,
        "protocol": parsed.protocol,
        "url": parsed.url,
        "provider": parsed.provider,
        "capabilities": parsed.capabilities,
        "skills": parsed.skills.iter().map(|s| serde_json::json!({
            "id": s.id,
            "name": s.name,
            "description": s.description,
            "tags": s.tags,
            "modes": s.modes,
        })).collect::<Vec<_>>(),
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_agent_card(
    root: &Value,
    skill_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedAgentCard, String> {
    let obj = root
        .as_object()
        .ok_or("expected an A2A Agent Card JSON/YAML object")?;
    let name = str_at(root, &["name"]);
    let url = str_at(root, &["url"]);
    let version = str_at(root, &["version"]);
    let has_card_shape = !name.is_empty()
        && (obj.get("skills").is_some_and(Value::is_array)
            || obj.get("capabilities").is_some_and(Value::is_object)
            || !str_at(root, &["protocolVersion"]).is_empty()
            || (!url.is_empty() && !version.is_empty()));
    if !has_card_shape {
        return Err(
            "expected an A2A Agent Card with 'name' and skills, capabilities, protocolVersion, or url/version"
                .into(),
        );
    }

    let description = str_at(root, &["description"]);
    let protocol = str_at(root, &["protocolVersion"]).to_owned();
    let doc_url = str_at(root, &["documentationUrl"]);
    let icon_url = str_at(root, &["iconUrl"]);
    let provider_org = str_at(root, &["provider", "organization"]);
    let provider_url = str_at(root, &["provider", "url"]);
    let provider = match (provider_org.is_empty(), provider_url.is_empty()) {
        (false, false) => format!("{provider_org} ({provider_url})"),
        (false, true) => provider_org.to_owned(),
        (true, false) => provider_url.to_owned(),
        (true, true) => String::new(),
    };

    let mut findings = Vec::new();
    for (field, val) in [
        ("url", url),
        ("version", version),
        ("description", description),
    ] {
        if val.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Missing required Agent Card field",
                field,
                format!("Agent Card omits recommended/required '{field}'"),
            );
        }
    }

    for (field, uri) in [
        ("url", url),
        ("documentationUrl", doc_url),
        ("provider.url", provider_url),
        ("iconUrl", icon_url),
    ] {
        if !uri.is_empty() {
            if is_unsafe_uri_scheme(uri) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Unsafe URI",
                    field,
                    format!("Disallowed URI scheme in '{field}'"),
                );
            } else if field == "url" && is_insecure_remote_http(uri) {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Insecure HTTP endpoint",
                    "url",
                    format!("Remote A2A endpoint '{uri}' should use https://"),
                );
            }
        }
    }

    // Capabilities
    let caps = &root["capabilities"];
    let mut cap_flags = Vec::new();
    for (key, label) in [
        ("streaming", "streaming"),
        ("pushNotifications", "pushNotifications"),
        ("stateTransitionHistory", "stateTransitionHistory"),
    ] {
        if caps.get(key).and_then(Value::as_bool) == Some(true) {
            cap_flags.push(label);
        }
    }
    let in_modes = string_list(&root["defaultInputModes"]);
    let out_modes = string_list(&root["defaultOutputModes"]);
    let modes = match (in_modes.is_empty(), out_modes.is_empty()) {
        (false, false) => format!(
            "in=[{}], out=[{}]",
            in_modes.join(", "),
            out_modes.join(", ")
        ),
        (false, true) => format!("in=[{}]", in_modes.join(", ")),
        (true, false) => format!("out=[{}]", out_modes.join(", ")),
        (true, true) => String::new(),
    };

    // Skills
    let raw_skills = array_at(root, &["skills"]);
    if raw_skills.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "No agent skills declared",
            "skills",
            "Agent Card contains zero skills",
        );
    }
    if raw_skills.len() > MAX_SPEC_ROWS {
        return Err(format!("Agent Card exceeds {MAX_SPEC_ROWS} skills"));
    }

    let mut seen_skill_ids = HashSet::new();
    let mut skills = Vec::new();
    for (idx, skill) in raw_skills.iter().enumerate() {
        let sid = str_at(skill, &["id"]);
        let sname = str_at(skill, &["name"]);
        let id = first_nonempty(&[sid, sname, &format!("skill-{}", idx + 1)]).to_owned();
        if !sid.is_empty() && !seen_skill_ids.insert(sid.to_owned()) {
            push_finding(
                &mut findings,
                Severity::High,
                "Duplicate skill ID",
                sid,
                format!("Skill ID '{sid}' appears multiple times"),
            );
        }
        let sdesc = truncate_single_line(str_at(skill, &["description"]), 140);
        let tags = string_list(&skill["tags"]).join(", ");
        let s_in = string_list(&skill["inputModes"]);
        let s_out = string_list(&skill["outputModes"]);
        let s_modes = match (s_in.is_empty(), s_out.is_empty()) {
            (false, false) => format!("in=[{}], out=[{}]", s_in.join(", "), s_out.join(", ")),
            (false, true) => format!("in=[{}]", s_in.join(", ")),
            (true, false) => format!("out=[{}]", s_out.join(", ")),
            (true, true) => String::new(),
        };
        let examples = items(&skill["examples"])
            .filter_map(Value::as_str)
            .map(|e| truncate_single_line(e, 60))
            .take(3)
            .collect::<Vec<_>>()
            .join("; ");

        if let Some(want) = skill_filter {
            let matched = id.to_ascii_lowercase().contains(want)
                || sname.to_ascii_lowercase().contains(want)
                || tags.to_ascii_lowercase().contains(want);
            if !matched {
                continue;
            }
        }

        skills.push(AgentSkillRow {
            id,
            name: sname.to_owned(),
            description: sdesc,
            tags,
            modes: s_modes,
            examples,
        });
    }

    // Security & Authentication
    let mut security = Vec::new();
    for (scheme_name, def) in entries(&root["securitySchemes"]) {
        if security.len() >= MAX_SPEC_ROWS {
            return Err(format!(
                "Agent Card exceeds {MAX_SPEC_ROWS} security schemes"
            ));
        }
        let stype = str_at(def, &["type"]).to_owned();
        let detail = [
            ("scheme", str_at(def, &["scheme"])),
            ("in", str_at(def, &["in"])),
            ("name", str_at(def, &["name"])),
            ("bearerFormat", str_at(def, &["bearerFormat"])),
            ("openIdConnectUrl", str_at(def, &["openIdConnectUrl"])),
        ]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(", ");
        security.push(SecuritySchemeRow {
            name: scheme_name.to_owned(),
            scheme_type: stype,
            detail,
        });
    }
    if let Some(auth) = root.get("authentication").filter(|v| v.is_object()) {
        for s in items(&auth["schemes"]).filter_map(Value::as_str) {
            let s = s.trim();
            if !s.is_empty() {
                security.push(SecuritySchemeRow {
                    name: s.to_owned(),
                    scheme_type: "legacy".into(),
                    detail: "authentication.schemes".into(),
                });
            }
        }
        if !str_at(auth, &["credentials"]).is_empty() {
            push_finding(
                &mut findings,
                Severity::High,
                "Embedded credentials in Agent Card",
                "authentication.credentials",
                "Agent Card should not embed raw credential strings",
            );
        }
    }
    if security.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing authentication scheme",
            "securitySchemes",
            "Neither securitySchemes nor authentication.schemes is declared",
        );
    }

    // Additional interfaces & capabilities extensions
    let mut interfaces = Vec::new();
    for iface in array_at(root, &["additionalInterfaces"]) {
        if interfaces.len() >= MAX_SPEC_ROWS {
            break;
        }
        let iurl = str_at(iface, &["url"]);
        if !iurl.is_empty() && is_unsafe_uri_scheme(iurl) {
            push_finding(
                &mut findings,
                Severity::High,
                "Unsafe URI",
                "additionalInterfaces[].url",
                format!("Disallowed URI scheme in interface URL '{iurl}'"),
            );
        }
        interfaces.push(InterfaceRow {
            target: iurl.to_owned(),
            kind: first_nonempty(&[str_at(iface, &["transport"]), "interface"]).to_owned(),
            detail: String::new(),
        });
    }
    for ext in array_at(caps, &["extensions"]) {
        if interfaces.len() >= MAX_SPEC_ROWS {
            break;
        }
        let uri = str_at(ext, &["uri"]);
        let required = ext.get("required").and_then(Value::as_bool) == Some(true);
        interfaces.push(InterfaceRow {
            target: uri.to_owned(),
            kind: if required {
                "extension (required)".into()
            } else {
                "extension".into()
            },
            detail: truncate_single_line(str_at(ext, &["description"]), 100),
        });
    }

    let title = title_override
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| name.to_owned());

    Ok(ParsedAgentCard {
        title,
        name: name.to_owned(),
        version: version.to_owned(),
        protocol,
        url: url.to_owned(),
        provider,
        capabilities: cap_flags.join(", "),
        modes,
        skills,
        security,
        interfaces,
        findings,
    })
}

fn string_list(val: &Value) -> Vec<String> {
    items(val)
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn is_insecure_remote_http(uri: &str) -> bool {
    let lower = uri.trim().to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://") else {
        return false;
    };
    !rest.starts_with("localhost") && !rest.starts_with("127.0.0.1") && !rest.starts_with("[::1]")
}

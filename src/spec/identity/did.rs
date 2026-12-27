// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::Value;

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
};

use super::super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, findings_to_extract, is_unsafe_uri_scheme, nonempty_attr, push_finding,
    push_section, repr, value_str_list as string_or_array, value_with_lang,
};

const PRIVATE_JWK_KEYS: &[&str] = &["d", "p", "q", "dp", "dq", "qi", "oth", "k", "priv"];

// ============================================================================
// 2. W3C DID Core 1.0 Document (`did preview` / `did-doc preview`)
// ============================================================================

struct ParsedDidDoc {
    id: String,
    controllers: Vec<String>,
    also_known_as: Vec<String>,
    vm_entries: Vec<Entry>,
    rel_entries: Vec<Entry>,
    service_entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(in crate::spec) fn render_did(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let method_filter = attribute(attrs, "method");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "DID Document".into());

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_did_doc(&data, method_filter.as_deref())?;
    let view = spec_layout.view(&title, source, source_lang, "did");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Verification methods",
        &["ID", "Type", "Controller", "Key material"],
        parsed.vm_entries,
    );
    push_section(
        &mut sections,
        "Verification relationships",
        &["Relationship", "Targets"],
        parsed.rel_entries,
    );
    push_section(
        &mut sections,
        "Services",
        &["ID", "Type", "Endpoint"],
        parsed.service_entries,
    );
    if let Some(sec) = findings_section("Static audits", "Subject", &parsed.findings) {
        sections.push(sec);
    }

    let controllers = parsed.controllers.join(", ");
    let aka = parsed.also_known_as.join(", ");
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = vec![("DID", parsed.id.as_str())];
    if !controllers.is_empty() {
        overview.push(("Controller", controllers.as_str()));
    }
    if !aka.is_empty() {
        overview.push(("alsoKnownAs", aka.as_str()));
    }
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(in crate::spec) fn extract_did(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_did_doc(&data, None) else {
        return SpecBlockExtraction::default();
    };
    let refs = parsed.vm_entries.iter().map(|e| e.name.clone()).collect();
    SpecBlockExtraction {
        title: Some(parsed.id.clone()),
        entities: vec![ExtractedEntity {
            kind: "did".into(),
            id: parsed.id.clone(),
            anchor: None,
            label: Some(parsed.id),
            references: refs,
        }],
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_did_doc(data: &Value, method_filter: Option<&str>) -> Result<ParsedDidDoc, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected a DID Document JSON/YAML object".to_owned())?;
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    let mut findings = Vec::new();
    if id.is_empty() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing DID subject id",
            "id",
            "W3C DID Core 1.0 requires a top-level 'id' property",
        );
    } else if !is_valid_did(&id) {
        push_finding(
            &mut findings,
            Severity::High,
            "Malformed DID syntax",
            &id,
            "DID 'id' must follow 'did:<method>:<method-specific-id>'",
        );
    }

    if obj.contains_key("publicKey") {
        push_finding(
            &mut findings,
            Severity::Info,
            "Deprecated 'publicKey' property",
            "publicKey",
            "Use 'verificationMethod' per W3C DID Core 1.0",
        );
    }

    let controllers = string_or_array(obj.get("controller"));
    let also_known_as = string_or_array(obj.get("alsoKnownAs"));

    let mut defined_vm_ids = HashSet::new();
    let mut vm_entries = Vec::new();
    if let Some(vms) = obj.get("verificationMethod").and_then(Value::as_array) {
        if vms.len() > MAX_SPEC_ROWS {
            return Err("DID verificationMethod exceeds 1024 entries".into());
        }
        for vm in vms {
            let Some(vm_obj) = vm.as_object() else {
                continue;
            };
            let vm_id = vm_obj
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("(unnamed)")
                .to_owned();
            let vm_type = vm_obj
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("—")
                .to_owned();
            let vm_ctrl = vm_obj
                .get("controller")
                .and_then(Value::as_str)
                .unwrap_or("—")
                .to_owned();
            defined_vm_ids.insert(vm_id.clone());
            if let Some(frag) = vm_id.split_once('#').map(|(_, f)| format!("#{f}")) {
                defined_vm_ids.insert(frag);
            }

            let key_desc = if let Some(jwk) = vm_obj.get("publicKeyJwk").and_then(Value::as_object)
            {
                if let Some(priv_key) = PRIVATE_JWK_KEYS.iter().find(|k| jwk.contains_key(**k)) {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Private key material in publicKeyJwk",
                        &vm_id,
                        format!("Verification method contains private JWK parameter '{priv_key}'"),
                    );
                }
                let kty = jwk.get("kty").and_then(Value::as_str).unwrap_or("?");
                let crv_or_alg = jwk
                    .get("crv")
                    .or_else(|| jwk.get("alg"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if crv_or_alg.is_empty() {
                    format!("JWK ({kty})")
                } else {
                    format!("JWK ({kty}/{crv_or_alg})")
                }
            } else if let Some(mb) = vm_obj.get("publicKeyMultibase").and_then(Value::as_str) {
                format!("multibase ({} chars)", mb.len())
            } else if let Some(b58) = vm_obj.get("publicKeyBase58").and_then(Value::as_str) {
                format!("base58 ({} chars)", b58.len())
            } else {
                "—".to_owned()
            };

            if let Some(filter) = method_filter {
                let fl = filter.to_ascii_lowercase();
                if !vm_id.to_ascii_lowercase().contains(&fl)
                    && !vm_type.to_ascii_lowercase().contains(&fl)
                {
                    continue;
                }
            }
            vm_entries.push(Entry {
                name: vm_id,
                cells: vec![
                    Cell::Text(vm_type),
                    Cell::Text(vm_ctrl),
                    Cell::Text(key_desc),
                ],
            });
        }
    }

    let mut rel_entries = Vec::new();
    for rel in [
        "authentication",
        "assertionMethod",
        "keyAgreement",
        "capabilityInvocation",
        "capabilityDelegation",
    ] {
        let Some(items) = obj.get(rel).and_then(Value::as_array) else {
            continue;
        };
        let mut targets = Vec::new();
        for item in items {
            if let Some(s) = item.as_str() {
                targets.push(s.to_owned());
                if (s.starts_with('#') || (!id.is_empty() && s.starts_with(&format!("{id}#"))))
                    && !defined_vm_ids.contains(s)
                {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Unresolved verificationMethod reference",
                        rel,
                        format!("Relationship '{rel}' references unknown local key '{s}'"),
                    );
                }
            } else if let Some(inline_id) = item.get("id").and_then(Value::as_str) {
                targets.push(format!("{inline_id} (inline)"));
            }
        }
        if !targets.is_empty() {
            rel_entries.push(Entry {
                name: rel.to_owned(),
                cells: vec![Cell::Text(targets.join(", "))],
            });
        }
    }

    let mut service_entries = Vec::new();
    if let Some(services) = obj.get("service").and_then(Value::as_array) {
        for svc in services {
            let Some(s_obj) = svc.as_object() else {
                continue;
            };
            let s_id = s_obj
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("(unnamed)")
                .to_owned();
            let s_type = string_or_array(s_obj.get("type")).join(", ");
            let endpoint = s_obj
                .get("serviceEndpoint")
                .map(repr)
                .unwrap_or_else(|| "—".into());
            if let Some(ep_str) = s_obj.get("serviceEndpoint").and_then(Value::as_str) {
                if is_unsafe_uri_scheme(ep_str) {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Unsafe serviceEndpoint URI scheme",
                        &s_id,
                        format!("Service endpoint '{ep_str}' uses a dangerous URI scheme"),
                    );
                } else if ep_str.to_ascii_lowercase().starts_with("http://") {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Plaintext HTTP serviceEndpoint",
                        &s_id,
                        format!("Service endpoint '{ep_str}' uses plaintext HTTP instead of HTTPS"),
                    );
                }
            }
            service_entries.push(Entry {
                name: s_id,
                cells: vec![Cell::Text(s_type), Cell::Text(endpoint)],
            });
        }
    }

    Ok(ParsedDidDoc {
        id,
        controllers,
        also_known_as,
        vm_entries,
        rel_entries,
        service_entries,
        findings,
    })
}

fn is_valid_did(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("did:") else {
        return false;
    };
    let Some((method, specific)) = rest.split_once(':') else {
        return false;
    };
    !method.is_empty()
        && method
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && !specific.is_empty()
        && !specific.chars().any(char::is_whitespace)
}

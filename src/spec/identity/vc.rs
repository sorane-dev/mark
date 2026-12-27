// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
};

use super::super::{
    AuditFinding, Rendered, Severity, SpecLayout, findings_section, findings_summary_count,
    findings_to_extract, nonempty_attr, push_finding, push_section, repr,
    value_str_list as string_or_array, value_with_lang,
};

// ============================================================================
// 3. W3C Verifiable Credentials (`vc preview` / `verifiable-credential preview`)
// ============================================================================

struct ParsedVc {
    id: String,
    types: Vec<String>,
    issuer: String,
    valid_from: String,
    valid_until: String,
    subject_entries: Vec<Entry>,
    meta_entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(in crate::spec) fn render_vc(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Verifiable Credential".into());

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_vc(&data)?;
    let view = spec_layout.view(&title, source, source_lang, "vc");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Credential subject",
        &["Attribute", "Value"],
        parsed.subject_entries,
    );
    push_section(
        &mut sections,
        "Status, schema & proof",
        &["Property", "Value"],
        parsed.meta_entries,
    );
    if let Some(sec) = findings_section("Static audits", "Subject", &parsed.findings) {
        sections.push(sec);
    }

    let types_joined = parsed.types.join(", ");
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = Vec::new();
    if !parsed.id.is_empty() {
        overview.push(("ID", parsed.id.as_str()));
    }
    if !types_joined.is_empty() {
        overview.push(("Type", types_joined.as_str()));
    }
    if !parsed.issuer.is_empty() {
        overview.push(("Issuer", parsed.issuer.as_str()));
    }
    if !parsed.valid_from.is_empty() {
        overview.push(("Valid from", parsed.valid_from.as_str()));
    }
    if !parsed.valid_until.is_empty() {
        overview.push(("Valid until", parsed.valid_until.as_str()));
    }
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(in crate::spec) fn extract_vc(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_vc(&data) else {
        return SpecBlockExtraction::default();
    };
    let mut refs = Vec::new();
    if !parsed.issuer.is_empty() {
        refs.push(parsed.issuer);
    }
    SpecBlockExtraction {
        title: Some(parsed.types.join(", ")),
        entities: vec![ExtractedEntity {
            kind: "verifiable-credential".into(),
            id: if parsed.id.is_empty() {
                "vc".into()
            } else {
                parsed.id.clone()
            },
            anchor: None,
            label: Some(parsed.types.join(", ")),
            references: refs,
        }],
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_vc(data: &Value) -> Result<ParsedVc, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected a Verifiable Credential JSON/YAML object".to_owned())?;
    let mut findings = Vec::new();

    if obj.get("@context").is_none() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing @context",
            "@context",
            "W3C Verifiable Credentials require a JSON-LD '@context' property",
        );
    }

    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let types = string_or_array(obj.get("type"));
    if !types.iter().any(|t| t == "VerifiableCredential") {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing VerifiableCredential type",
            "type",
            "'type' must include 'VerifiableCredential'",
        );
    }

    let issuer = match obj.get("issuer") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Object(m)) => m
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("(object)")
            .to_owned(),
        _ => {
            push_finding(
                &mut findings,
                Severity::High,
                "Missing issuer",
                "issuer",
                "Verifiable Credential must specify an 'issuer'",
            );
            String::new()
        }
    };

    let valid_from = obj
        .get("validFrom")
        .or_else(|| obj.get("issuanceDate"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let valid_until = obj
        .get("validUntil")
        .or_else(|| obj.get("expirationDate"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if valid_until.is_empty() {
        push_finding(
            &mut findings,
            Severity::Info,
            "No expiration (validUntil / expirationDate)",
            "validUntil",
            "Credential does not declare an expiration timestamp",
        );
    } else if !valid_from.is_empty() && valid_until <= valid_from {
        push_finding(
            &mut findings,
            Severity::High,
            "Invalid validity window",
            "validUntil",
            format!("validUntil ({valid_until}) is not after validFrom ({valid_from})"),
        );
    }

    let mut subject_entries = Vec::new();
    match obj.get("credentialSubject") {
        Some(Value::Object(map)) => {
            for (k, v) in map {
                subject_entries.push(Entry {
                    name: k.clone(),
                    cells: vec![Cell::Text(repr(v))],
                });
            }
        }
        Some(Value::Array(arr)) => {
            for (i, item) in arr.iter().enumerate() {
                subject_entries.push(Entry {
                    name: format!("Subject #{}", i + 1),
                    cells: vec![Cell::Text(repr(item))],
                });
            }
        }
        _ => push_finding(
            &mut findings,
            Severity::High,
            "Missing credentialSubject",
            "credentialSubject",
            "Verifiable Credential must contain a 'credentialSubject'",
        ),
    }

    let mut meta_entries = Vec::new();
    if let Some(status) = obj.get("credentialStatus") {
        meta_entries.push(Entry {
            name: "credentialStatus".into(),
            cells: vec![Cell::Text(repr(status))],
        });
    } else {
        push_finding(
            &mut findings,
            Severity::Info,
            "No credentialStatus (revocation)",
            "credentialStatus",
            "Credential lacks a revocation/status list reference",
        );
    }
    if let Some(schema) = obj.get("credentialSchema") {
        meta_entries.push(Entry {
            name: "credentialSchema".into(),
            cells: vec![Cell::Text(repr(schema))],
        });
    }
    if let Some(proof) = obj.get("proof") {
        let proof_summary = if let Some(p_obj) = proof.as_object() {
            let p_type = p_obj.get("type").and_then(Value::as_str).unwrap_or("?");
            let cs = p_obj
                .get("cryptosuite")
                .and_then(Value::as_str)
                .unwrap_or("");
            let vm = p_obj
                .get("verificationMethod")
                .and_then(Value::as_str)
                .unwrap_or("");
            if cs.is_empty() {
                format!("{p_type} ({vm})")
            } else {
                format!("{p_type} / {cs} ({vm})")
            }
        } else {
            repr(proof)
        };
        meta_entries.push(Entry {
            name: "proof".into(),
            cells: vec![Cell::Text(proof_summary)],
        });
    } else {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Unsigned Verifiable Credential",
            "proof",
            "Credential has no embedded Data Integrity 'proof' (ensure it is externally enveloped, e.g., SD-JWT/COSE)",
        );
    }

    Ok(ParsedVc {
        id,
        types,
        issuer,
        valid_from,
        valid_until,
        subject_entries,
        meta_entries,
        findings,
    })
}

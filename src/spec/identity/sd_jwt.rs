// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Map, Value};

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
};

use super::super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, findings_to_extract, format_utc_epoch, nonempty_attr, push_finding,
    push_section, repr, x509::sha256,
};

const TIMESTAMP_CLAIMS: &[&str] = &["exp", "nbf", "iat", "auth_time"];

// ============================================================================
// 1. SD-JWT (RFC 9901 / Selective Disclosure JWT)
// ============================================================================

struct ParsedDisclosure {
    digest: String,
    claim_name: String,
    claim_value: String,
    kind: &'static str,
    matched: bool,
}

struct ParsedSdJwt {
    header: Map<String, Value>,
    payload: Map<String, Value>,
    sd_alg: String,
    disclosures: Vec<ParsedDisclosure>,
    kb_header: Option<Map<String, Value>>,
    kb_payload: Option<Map<String, Value>>,
    findings: Vec<AuditFinding>,
}

pub(in crate::spec) fn render_sd_jwt(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "SD-JWT inspection".into());
    let redact_raw = attribute(attrs, "redact").unwrap_or_default();
    let redacted: Vec<&str> = redact_raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let parsed = parse_sd_jwt(source)?;
    let display_source = if redacted.is_empty() {
        source
    } else {
        "<redacted: sensitive claims masked (omit redact=... to inspect raw SD-JWT)>"
    };
    let view = spec_layout.view(&title, display_source, "text", "sd-jwt");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    let header_entries: Vec<Entry> = parsed
        .header
        .iter()
        .map(|(k, v)| Entry {
            name: k.clone(),
            cells: vec![Cell::Text(format_claim_value(k, v, &redacted))],
        })
        .collect();
    push_section(
        &mut sections,
        "Issuer JWT header",
        &["Parameter", "Value"],
        header_entries,
    );

    let payload_entries: Vec<Entry> = parsed
        .payload
        .iter()
        .map(|(k, v)| Entry {
            name: k.clone(),
            cells: vec![Cell::Text(format_claim_value(k, v, &redacted))],
        })
        .collect();
    push_section(
        &mut sections,
        "Issuer JWT payload",
        &["Claim", "Value"],
        payload_entries,
    );

    let disc_entries: Vec<Entry> = parsed
        .disclosures
        .iter()
        .map(|d| {
            let shown_val = if redacted.iter().any(|r| *r == d.claim_name) {
                "<redacted>".to_owned()
            } else {
                d.claim_value.clone()
            };
            let status = if d.matched {
                "Verified in _sd"
            } else {
                "Unmatched (orphan)"
            };
            Entry {
                name: d.claim_name.clone(),
                cells: vec![
                    Cell::Text(d.kind.to_owned()),
                    Cell::Text(shown_val),
                    Cell::Text(status.to_owned()),
                    Cell::Text(d.digest.clone()),
                ],
            }
        })
        .collect();
    push_section(
        &mut sections,
        "Selective disclosures",
        &[
            "Claim",
            "Kind",
            "Disclosed value",
            "Digest status",
            "Digest",
        ],
        disc_entries,
    );

    if let Some(ref kb_payload) = parsed.kb_payload {
        let mut kb_entries = Vec::new();
        if let Some(ref kb_header) = parsed.kb_header
            && let Some(alg) = kb_header.get("alg").and_then(Value::as_str)
        {
            kb_entries.push(Entry {
                name: "header.alg".into(),
                cells: vec![Cell::Text(alg.to_owned())],
            });
        }
        for (k, v) in kb_payload {
            kb_entries.push(Entry {
                name: k.clone(),
                cells: vec![Cell::Text(format_claim_value(k, v, &redacted))],
            });
        }
        push_section(
            &mut sections,
            "Key Binding JWT (KB-JWT)",
            &["Claim", "Value"],
            kb_entries,
        );
    }

    if let Some(sec) = findings_section("Static security audits", "Subject", &parsed.findings) {
        sections.push(sec);
    }

    let alg_str = parsed
        .header
        .get("alg")
        .and_then(Value::as_str)
        .unwrap_or("(missing)");
    let disc_count = parsed.disclosures.len().to_string();
    let kb_status = if parsed.kb_payload.is_some() {
        "Present"
    } else {
        "None"
    };
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = vec![
        ("alg", alg_str),
        ("_sd_alg", parsed.sd_alg.as_str()),
        ("Disclosures", disc_count.as_str()),
        ("Key binding", kb_status),
    ];
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }

    Ok(view.render(&overview, &sections))
}

pub(in crate::spec) fn extract_sd_jwt(source: &str) -> SpecBlockExtraction {
    let Ok(parsed) = parse_sd_jwt(source) else {
        return SpecBlockExtraction::default();
    };
    let id = parsed
        .payload
        .get("vct")
        .or_else(|| parsed.payload.get("iss"))
        .and_then(Value::as_str)
        .unwrap_or("sd-jwt")
        .to_owned();
    let refs = parsed
        .disclosures
        .iter()
        .map(|d| d.claim_name.clone())
        .collect();
    SpecBlockExtraction {
        title: Some("SD-JWT".into()),
        entities: vec![ExtractedEntity {
            kind: "sd-jwt".into(),
            id,
            anchor: None,
            label: parsed
                .payload
                .get("sub")
                .and_then(Value::as_str)
                .map(str::to_owned),
            references: refs,
        }],
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_sd_jwt(source: &str) -> Result<ParsedSdJwt, String> {
    let compact: String = source.chars().filter(|c| !c.is_whitespace()).collect();
    if !compact.contains('~') {
        return Err("expected '~'-delimited compact SD-JWT (issuer-jwt~disclosure~...)".into());
    }
    let parts: Vec<&str> = compact.split('~').collect();
    if parts.len() < 2 || parts[0].is_empty() {
        return Err("SD-JWT must begin with an Issuer-signed JWT followed by '~'".into());
    }
    if parts.len() > MAX_SPEC_ROWS {
        return Err("SD-JWT exceeds 1024 segments".into());
    }

    let (header, payload, sig_present) = decode_compact_jwt(parts[0], "Issuer JWT")?;
    let mut findings = Vec::new();

    match header.get("alg").and_then(Value::as_str) {
        None => push_finding(
            &mut findings,
            Severity::High,
            "Missing JWT algorithm",
            "header.alg",
            "Issuer JWT header is missing 'alg'",
        ),
        Some(a) if a.eq_ignore_ascii_case("none") => push_finding(
            &mut findings,
            Severity::High,
            "Unsigned Issuer JWT (alg=none)",
            "header.alg",
            "Issuer JWT uses insecure 'alg: none'",
        ),
        Some(_) if !sig_present => push_finding(
            &mut findings,
            Severity::High,
            "Empty Issuer JWT signature",
            "signature",
            "Issuer JWT signature segment is empty",
        ),
        _ => {}
    }

    if payload.get("exp").is_none() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing expiration (exp)",
            "payload.exp",
            "Issuer JWT payload has no 'exp' claim",
        );
    }

    let sd_alg = payload
        .get("_sd_alg")
        .and_then(Value::as_str)
        .unwrap_or("sha-256")
        .to_owned();
    let supports_digest_verify = sd_alg.eq_ignore_ascii_case("sha-256");
    if !supports_digest_verify {
        push_finding(
            &mut findings,
            Severity::Info,
            "Non-SHA-256 _sd_alg",
            "_sd_alg",
            format!("Digest matching supports sha-256; declared _sd_alg is '{sd_alg}'"),
        );
    }

    let mut known_digests = HashSet::new();
    collect_sd_digests(&Value::Object(payload.clone()), &mut known_digests);

    let last_idx = parts.len() - 1;
    let has_kb = !parts[last_idx].is_empty() && parts[last_idx].matches('.').count() == 2;
    let disclosure_slice = if has_kb {
        &parts[1..last_idx]
    } else {
        &parts[1..]
    };

    let mut disclosures = Vec::new();
    let mut seen_digests = HashSet::new();
    for &seg in disclosure_slice {
        if seg.is_empty() {
            continue;
        }
        let decoded_bytes = URL_SAFE_NO_PAD
            .decode(seg.as_bytes())
            .map_err(|e| format!("invalid base64url in SD-JWT disclosure: {e}"))?;
        let val: Value = serde_json::from_slice(&decoded_bytes)
            .map_err(|e| format!("invalid JSON in SD-JWT disclosure: {e}"))?;
        let arr = val
            .as_array()
            .ok_or_else(|| "SD-JWT disclosure must be a JSON array".to_owned())?;
        let (kind, claim_name, claim_value) = match arr.len() {
            3 => {
                let name = arr[1].as_str().ok_or_else(|| {
                    "SD-JWT object disclosure claim name must be a string".to_owned()
                })?;
                ("Object claim", name.to_owned(), repr(&arr[2]))
            }
            2 => ("Array element", "[element]".to_owned(), repr(&arr[1])),
            n => {
                return Err(format!(
                    "SD-JWT disclosure array must have 2 or 3 elements, found {n}"
                ));
            }
        };
        let digest = URL_SAFE_NO_PAD.encode(sha256(seg.as_bytes()));
        if !seen_digests.insert(digest.clone()) {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Duplicate disclosure",
                &claim_name,
                format!("Disclosure digest '{digest}' appears more than once"),
            );
        }
        let matched = if supports_digest_verify {
            known_digests.contains(&digest)
        } else {
            false
        };
        if supports_digest_verify && !matched {
            push_finding(
                &mut findings,
                Severity::High,
                "Unmatched disclosure digest",
                &claim_name,
                format!(
                    "SHA-256 digest '{digest}' for disclosure '{claim_name}' was not found in any '_sd' array"
                ),
            );
        }
        disclosures.push(ParsedDisclosure {
            digest,
            claim_name,
            claim_value,
            kind,
            matched,
        });
    }

    let (kb_header, kb_payload) = if has_kb {
        let (kh, kp, kb_sig) = decode_compact_jwt(parts[last_idx], "Key Binding JWT")?;
        if !kb_sig {
            push_finding(
                &mut findings,
                Severity::High,
                "Unsigned Key Binding JWT",
                "kb-jwt",
                "Key Binding JWT has an empty signature segment",
            );
        }
        if supports_digest_verify
            && let Some(declared_sd_hash) = kp.get("sd_hash").and_then(Value::as_str)
        {
            let prefix_len = compact.len() - parts[last_idx].len();
            let expected_hash = URL_SAFE_NO_PAD.encode(sha256(&compact.as_bytes()[..prefix_len]));
            if declared_sd_hash != expected_hash {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Key Binding sd_hash mismatch",
                    "kb-jwt.sd_hash",
                    format!(
                        "Declared sd_hash '{declared_sd_hash}' does not match computed '{expected_hash}'"
                    ),
                );
            }
        }
        (Some(kh), Some(kp))
    } else {
        (None, None)
    };

    Ok(ParsedSdJwt {
        header,
        payload,
        sd_alg,
        disclosures,
        kb_header,
        kb_payload,
        findings,
    })
}

type DecodedCompactJwt = (Map<String, Value>, Map<String, Value>, bool);

fn decode_compact_jwt(token: &str, label: &str) -> Result<DecodedCompactJwt, String> {
    let mut segs = token.split('.');
    let h_raw = segs
        .next()
        .ok_or_else(|| format!("{label} missing header segment"))?;
    let p_raw = segs
        .next()
        .ok_or_else(|| format!("{label} missing payload segment"))?;
    let sig_raw = segs
        .next()
        .ok_or_else(|| format!("{label} missing signature segment"))?;
    if segs.next().is_some() {
        return Err(format!(
            "{label} must have exactly 3 dot-separated segments"
        ));
    }
    let h_bytes = URL_SAFE_NO_PAD
        .decode(h_raw.as_bytes())
        .map_err(|e| format!("invalid base64url in {label} header: {e}"))?;
    let p_bytes = URL_SAFE_NO_PAD
        .decode(p_raw.as_bytes())
        .map_err(|e| format!("invalid base64url in {label} payload: {e}"))?;
    let h_val: Value = serde_json::from_slice(&h_bytes)
        .map_err(|e| format!("invalid JSON in {label} header: {e}"))?;
    let p_val: Value = serde_json::from_slice(&p_bytes)
        .map_err(|e| format!("invalid JSON in {label} payload: {e}"))?;
    let h_obj = h_val
        .as_object()
        .cloned()
        .ok_or_else(|| format!("{label} header must be a JSON object"))?;
    let p_obj = p_val
        .as_object()
        .cloned()
        .ok_or_else(|| format!("{label} payload must be a JSON object"))?;
    Ok((h_obj, p_obj, !sig_raw.is_empty()))
}

fn collect_sd_digests(val: &Value, out: &mut HashSet<String>) {
    match val {
        Value::Object(map) => {
            if let Some(arr) = map.get("_sd").and_then(Value::as_array) {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        out.insert(s.to_owned());
                    }
                }
            }
            if let Some(s) = map.get("...").and_then(Value::as_str)
                && map.len() == 1
            {
                out.insert(s.to_owned());
            }
            for v in map.values() {
                collect_sd_digests(v, out);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                collect_sd_digests(v, out);
            }
        }
        _ => {}
    }
}

fn format_claim_value(key: &str, value: &Value, redacted: &[&str]) -> String {
    if redacted.contains(&key) {
        return "<redacted>".to_owned();
    }
    if TIMESTAMP_CLAIMS.contains(&key)
        && let Some(secs) = value.as_i64()
    {
        return format!("{secs} ({})", format_utc_epoch(secs));
    }
    repr(value)
}

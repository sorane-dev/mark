// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Map, Value};

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, findings_to_extract, format_utc_epoch, is_unsafe_uri_scheme,
    nonempty_attr, push_finding, push_section, repr, value_with_lang, x509::sha256,
};

const PRIVATE_JWK_KEYS: &[&str] = &["d", "p", "q", "dp", "dq", "qi", "oth", "k", "priv"];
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

pub(super) fn render_sd_jwt(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "SD-JWT inspection".into());
    let redact_raw = attribute(attrs, "redact").unwrap_or_default();
    let redacted: Vec<&str> = redact_raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    let parsed = parse_sd_jwt(source)?;
    let view = spec_layout.view(&title, source, "text", "sd-jwt");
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

pub(super) fn extract_sd_jwt(source: &str) -> SpecBlockExtraction {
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

pub(super) fn render_did(source: &str, attrs: &str) -> Rendered {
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

pub(super) fn extract_did(source: &str) -> SpecBlockExtraction {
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

pub(super) fn render_vc(source: &str, attrs: &str) -> Rendered {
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

pub(super) fn extract_vc(source: &str) -> SpecBlockExtraction {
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

fn string_or_array(val: Option<&Value>) -> Vec<String> {
    match val {
        Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_owned()],
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

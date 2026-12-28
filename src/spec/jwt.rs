// SPDX-License-Identifier: MIT OR Apache-2.0

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Map, Value};

use crate::disclosure::{Cell, Entry, Layout};

use super::{
    MAX_SPEC_ROWS, Rendered, SpecLayout, attribute, entries, format_utc_epoch, items,
    join_nonempty, nonempty_attr, push_section, repr, value_with_lang,
};

const REDACTED_JWK_FIELDS: &[&str] = &["d", "p", "q", "dp", "dq", "qi", "oth", "k", "priv"];
const TIMESTAMP_CLAIMS: &[&str] = &["exp", "nbf", "iat", "auth_time"];

fn pqc_jwt_algorithm_note(alg: &str) -> Option<&'static str> {
    match alg {
        "ML-DSA-44" => Some("Post-quantum ML-DSA-44 (FIPS 204 / RFC 9964, NIST Level 2)"),
        "ML-DSA-65" => Some("Post-quantum ML-DSA-65 (FIPS 204 / RFC 9964, NIST Level 3)"),
        "ML-DSA-87" => Some("Post-quantum ML-DSA-87 (FIPS 204 / RFC 9964, NIST Level 5)"),
        _ if alg.starts_with("SLH-DSA-") => Some("Post-quantum SLH-DSA (FIPS 205, experimental)"),
        _ if alg.starts_with("MLDSA") && alg.contains('-') => {
            Some("Post-quantum composite ML-DSA (draft)")
        }
        _ => None,
    }
}

pub(super) fn render_jwt(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Tree, false)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "JWT inspection".into());
    let redact_raw = attribute(attrs, "redact").unwrap_or_default();
    let redacted_claims: Vec<&str> = redact_raw
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .collect();

    let ParsedJwtInput {
        header: header_map,
        payload: payload_map,
        signature_present,
        alg,
    } = parse_jwt_input(source)?;
    if header_map.len() + payload_map.len() > MAX_SPEC_ROWS {
        return Err("JWT claim count exceeds 1024 entries".into());
    }

    let mut warnings = Vec::new();
    match alg.as_deref() {
        None => warnings.push("Header is missing 'alg' claim".to_owned()),
        Some(a) if a.eq_ignore_ascii_case("none") => {
            warnings.push("Algorithm is 'none' (unsigned token)".to_owned());
        }
        Some(_) if !signature_present => {
            warnings.push("Signature segment is empty for non-'none' algorithm".to_owned());
        }
        _ => {}
    }
    for dangerous in ["jwk", "jku", "x5u"] {
        if header_map.contains_key(dangerous) {
            warnings.push(format!("Embedded key header '{dangerous}' present"));
        }
    }

    let exp = claim_i64(payload_map.get("exp"));
    let iat = claim_i64(payload_map.get("iat"));
    let nbf = claim_i64(payload_map.get("nbf"));
    if exp.is_none() {
        warnings.push("Payload is missing expiration ('exp') claim".to_owned());
    } else if let Some(exp_val) = exp
        && ((iat.is_some_and(|start| exp_val <= start))
            || (nbf.is_some_and(|start| exp_val <= start)))
    {
        warnings.push("Expiration ('exp') is not after 'iat'/'nbf'".to_owned());
    }

    let mut sections = Vec::new();
    let mut header_entries = Vec::with_capacity(header_map.len());
    for (key, value) in &header_map {
        let shown = if redacted_claims.iter().any(|r| r == key) {
            "<redacted>".to_owned()
        } else if key == "jwk" && value.is_object() {
            let mut sanitized = value.clone();
            redact_jwk_object(&mut sanitized);
            repr(&sanitized)
        } else {
            repr(value)
        };
        header_entries.push(Entry {
            name: key.clone(),
            cells: vec![Cell::Text(shown)],
        });
    }
    push_section(
        &mut sections,
        "Header",
        &["Parameter", "Value"],
        header_entries,
    );

    let mut payload_entries = Vec::with_capacity(payload_map.len());
    for (key, value) in &payload_map {
        let shown = if redacted_claims.iter().any(|r| r == key) {
            "<redacted>".to_owned()
        } else if TIMESTAMP_CLAIMS.contains(&key.as_str())
            && let Some(secs) = claim_i64(Some(value))
        {
            format!("{secs} ({})", format_utc_epoch(secs))
        } else {
            repr(value)
        };
        payload_entries.push(Entry {
            name: key.clone(),
            cells: vec![Cell::Text(shown)],
        });
    }
    push_section(
        &mut sections,
        "Payload claims",
        &["Claim", "Value"],
        payload_entries,
    );

    if !warnings.is_empty() {
        push_section(
            &mut sections,
            "Security notices",
            &["Check", "Detail"],
            warnings
                .iter()
                .enumerate()
                .map(|(idx, msg)| Entry {
                    name: format!("Notice {}", idx + 1),
                    cells: vec![Cell::Text(msg.clone())],
                })
                .collect(),
        );
    }

    let is_redacted = |claim: &str| redacted_claims.contains(&claim);
    let start_claim = if nbf.is_some() { "nbf" } else { "iat" };
    let lifetime = if is_redacted("exp") || is_redacted(start_claim) {
        String::new()
    } else {
        match (nbf.or(iat), exp) {
            (Some(start), Some(end)) if end > start => {
                format_duration(i128::from(end) - i128::from(start))
            }
            _ => String::new(),
        }
    };
    let pqc_note = if is_redacted("alg") {
        ""
    } else {
        alg.as_deref()
            .and_then(pqc_jwt_algorithm_note)
            .unwrap_or("")
    };
    let alg_label = if is_redacted("alg") {
        "<redacted>".into()
    } else {
        alg.unwrap_or_else(|| "missing".into())
    };
    let typ_label = if is_redacted("typ") {
        "<redacted>".into()
    } else {
        header_map
            .get("typ")
            .and_then(Value::as_str)
            .unwrap_or("JWT")
            .to_owned()
    };
    let sub_label = if is_redacted("sub") {
        if payload_map.contains_key("sub") {
            "<redacted>".into()
        } else {
            String::new()
        }
    } else {
        payload_map.get("sub").map(repr).unwrap_or_default()
    };
    let sig_label = if signature_present {
        "Present (unverified)"
    } else {
        "Empty"
    };

    let overview = [
        ("Verification", "Unverified (static inspection only)"),
        ("Algorithm", alg_label.as_str()),
        ("PQC", pqc_note),
        ("Type", typ_label.as_str()),
        ("Signature", sig_label),
        ("Subject", sub_label.as_str()),
        ("Lifetime", lifetime.as_str()),
    ];

    let display_source = if !redacted_claims.is_empty() || header_map.contains_key("jwk") {
        "<redacted: sensitive JWT claims or key material masked>"
    } else {
        source
    };
    Ok(spec_layout
        .view(&title, display_source, "jwt", "jwt")
        .render(&overview, &sections))
}

pub(super) fn render_jwks(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Tree, true)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "JSON Web Key Set".into());
    let filter_kid = attribute(attrs, "kid");
    let filter_kty = attribute(attrs, "kty");
    let filter_use = attribute(attrs, "use");

    let (root, src_lang) = value_with_lang(source)?;
    let keys: Vec<&Value> = if let Some(arr) = root.get("keys") {
        arr.as_array()
            .ok_or("expected JWKS 'keys' to be an array")?
            .iter()
            .collect()
    } else if root.get("kty").and_then(Value::as_str).is_some() {
        vec![&root]
    } else {
        return Err("expected a JWKS document with 'keys' or a single JWK with 'kty'".into());
    };

    if keys.is_empty() || keys.len() > 256 {
        return Err("JWKS previews require 1–256 keys".into());
    }

    let mut redacted_any = false;
    let mut key_entries = Vec::new();
    let mut sensitive_notes = Vec::new();

    for (idx, key) in keys.iter().enumerate() {
        let obj = key.as_object().ok_or("each JWK entry must be an object")?;
        let kty = obj
            .get("kty")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or("each JWK entry requires a non-empty 'kty'")?;
        let kid = obj.get("kid").and_then(Value::as_str).unwrap_or("");
        let key_use = obj.get("use").and_then(Value::as_str).unwrap_or("");
        let alg = obj.get("alg").and_then(Value::as_str).unwrap_or("");
        let crv = obj.get("crv").and_then(Value::as_str).unwrap_or("");
        let key_ops = items(&Value::Array(
            obj.get("key_ops")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        ))
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ");

        let key_label = if kid.is_empty() {
            format!("Key #{}", idx + 1)
        } else {
            kid.to_owned()
        };

        let has_private = REDACTED_JWK_FIELDS
            .iter()
            .any(|field| obj.get(*field).is_some_and(|v| !v.is_null()));
        if has_private {
            redacted_any = true;
            let fields_present: Vec<&str> = REDACTED_JWK_FIELDS
                .iter()
                .copied()
                .filter(|field| obj.get(*field).is_some_and(|v| !v.is_null()))
                .collect();
            sensitive_notes.push(Entry {
                name: key_label.clone(),
                cells: vec![Cell::Text(format!(
                    "Private/symmetric parameters redacted ({})",
                    fields_present.join(", ")
                ))],
            });
        }
        if kty == "AKP" && alg.trim().is_empty() {
            sensitive_notes.push(Entry {
                name: key_label.clone(),
                cells: vec![Cell::Text(
                    "AKP key is missing required 'alg' parameter (RFC 9964)".into(),
                )],
            });
        }

        if let Some(ref want_kid) = filter_kid
            && kid != want_kid
        {
            continue;
        }
        if let Some(ref want_kty) = filter_kty
            && !kty.eq_ignore_ascii_case(want_kty)
        {
            continue;
        }
        if let Some(ref want_use) = filter_use
            && !key_use.eq_ignore_ascii_case(want_use)
        {
            continue;
        }

        let details = if kty == "RSA" {
            obj.get("n")
                .and_then(Value::as_str)
                .and_then(rsa_bit_length)
                .map(|bits| format!("{bits}-bit RSA"))
                .unwrap_or_else(|| "RSA".into())
        } else if kty == "AKP" {
            let pub_bytes = obj
                .get("pub")
                .and_then(Value::as_str)
                .and_then(|s| decode_base64url(s).ok())
                .map(|bytes| format!("{}-byte public key", bytes.len()));
            let pqc = pqc_jwt_algorithm_note(alg);
            join_nonempty(
                &[
                    pqc.unwrap_or("AKP (RFC 9964)"),
                    pub_bytes.as_deref().unwrap_or(""),
                ],
                " · ",
            )
        } else if !crv.is_empty() {
            format!("Curve {crv}")
        } else {
            String::new()
        };

        let secret_state = if has_private {
            "Present (redacted)"
        } else {
            "Public only"
        };

        let name = if kid.is_empty() {
            format!("Key #{}", idx + 1)
        } else {
            kid.to_owned()
        };
        let usage = join_nonempty(&[key_use, &key_ops], " · ");

        key_entries.push(Entry {
            name,
            cells: vec![
                Cell::Text(kty.to_owned()),
                Cell::Text(alg.to_owned()),
                Cell::Text(usage),
                Cell::Text(details),
                Cell::Text(secret_state.to_owned()),
            ],
        });
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Keys",
        &[
            "Key ID",
            "Type",
            "Algorithm",
            "Use / Ops",
            "Parameters",
            "Secret material",
        ],
        key_entries,
    );
    push_section(
        &mut sections,
        "Security notices",
        &["Key", "Notice"],
        sensitive_notes,
    );

    let total_str = keys.len().to_string();
    let redaction_status = if redacted_any {
        "Redacted private/symmetric parameters"
    } else {
        "Public parameters only"
    };

    let redacted_source;
    let (disclosed_source, effective_lang) = if redacted_any {
        let mut sanitized = root.clone();
        redact_jwks_value(&mut sanitized);
        redacted_source = serde_json::to_string_pretty(&sanitized).unwrap_or_else(|_| "{}".into());
        (redacted_source.as_str(), "json")
    } else {
        (source, src_lang)
    };

    let overview = [
        ("Key count", total_str.as_str()),
        ("Secret handling", redaction_status),
    ];

    Ok(spec_layout
        .view(&title, disclosed_source, effective_lang, "jwks")
        .render(&overview, &sections))
}

fn redact_jwk_object(value: &mut Value) {
    if let Some(map) = value.as_object_mut() {
        for &field in REDACTED_JWK_FIELDS {
            if let Some(slot) = map.get_mut(field)
                && !slot.is_null()
            {
                *slot = Value::String("<redacted>".into());
            }
        }
    }
}

fn redact_jwks_value(root: &mut Value) {
    if let Some(keys) = root.get_mut("keys").and_then(Value::as_array_mut) {
        for key in keys {
            redact_jwk_object(key);
        }
    } else {
        redact_jwk_object(root);
    }
}

struct ParsedJwtInput {
    header: Map<String, Value>,
    payload: Map<String, Value>,
    signature_present: bool,
    alg: Option<String>,
}

fn parse_jwt_input(source: &str) -> Result<ParsedJwtInput, String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("expected a compact JWT or structured header/payload mapping".into());
    }

    let unbearer = if trimmed
        .as_bytes()
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"bearer "))
    {
        trimmed[7..].trim()
    } else {
        trimmed
    };

    let segments: Vec<&str> = unbearer.split('.').collect();
    if !unbearer.starts_with('{') && segments.len() == 3 && !unbearer.contains(char::is_whitespace)
    {
        if segments[0].is_empty() || segments[1].is_empty() {
            return Err("compact JWT requires non-empty header and payload segments".into());
        }
        let header_bytes = decode_base64url(segments[0])
            .map_err(|err| format!("invalid JWT header encoding: {err}"))?;
        let payload_bytes = decode_base64url(segments[1])
            .map_err(|err| format!("invalid JWT payload encoding: {err}"))?;
        let header_val: Value = serde_json::from_slice(&header_bytes)
            .map_err(|err| format!("invalid JWT header JSON: {err}"))?;
        let payload_val: Value = serde_json::from_slice(&payload_bytes)
            .map_err(|err| format!("invalid JWT payload JSON: {err}"))?;
        let header = header_val
            .as_object()
            .cloned()
            .ok_or("JWT header must be a JSON object")?;
        let payload = payload_val
            .as_object()
            .cloned()
            .ok_or("JWT payload must be a JSON object")?;
        let signature_present = !segments[2].trim().is_empty();
        if signature_present {
            let _ = decode_base64url(segments[2])
                .map_err(|err| format!("invalid JWT signature encoding: {err}"))?;
        }
        let alg = header
            .get("alg")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        return Ok(ParsedJwtInput {
            header,
            payload,
            signature_present,
            alg,
        });
    }

    let (value, _) = value_with_lang(source)?;
    let obj = value
        .as_object()
        .ok_or("expected compact JWT (<header>.<payload>.<sig>) or header/payload object")?;
    let header = obj
        .get("header")
        .and_then(Value::as_object)
        .cloned()
        .ok_or("JWT object requires a 'header' object")?;
    let payload = obj
        .get("payload")
        .and_then(Value::as_object)
        .cloned()
        .ok_or("JWT object requires a 'payload' object")?;
    let signature_present = obj
        .get("signature")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    let alg = entries(obj.get("header").unwrap_or(&Value::Null))
        .find(|(k, _)| *k == "alg")
        .and_then(|(_, v)| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok(ParsedJwtInput {
        header,
        payload,
        signature_present,
        alg,
    })
}

fn decode_base64url(segment: &str) -> Result<Vec<u8>, String> {
    let unpadded = segment.trim().trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(unpadded.as_bytes())
        .map_err(|error| error.to_string())
}

fn rsa_bit_length(n_b64: &str) -> Option<usize> {
    let bytes = decode_base64url(n_b64).ok()?;
    let trimmed = bytes.iter().skip_while(|&&b| b == 0).count();
    (trimmed > 0).then_some(trimmed * 8)
}

fn claim_i64(value: Option<&Value>) -> Option<i64> {
    let val = value?;
    val.as_i64()
        .or_else(|| val.as_u64().and_then(|u| i64::try_from(u).ok()))
        .or_else(|| {
            val.as_f64()
                .filter(|f| f.is_finite() && *f >= i64::MIN as f64 && *f < i64::MAX as f64)
                .map(|f| f.trunc() as i64)
        })
}

fn format_duration(mut secs: i128) -> String {
    let days = secs / 86_400;
    secs %= 86_400;
    let hours = secs / 3_600;
    secs %= 3_600;
    let mins = secs / 60;
    let rem = secs % 60;
    let mut parts = Vec::new();
    if days > 0 {
        parts.push(format!("{days}d"));
    }
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if mins > 0 {
        parts.push(format!("{mins}m"));
    }
    if rem > 0 || parts.is_empty() {
        parts.push(format!("{rem}s"));
    }
    parts.join(" ")
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
    util::truncate_chars,
};

use super::{
    AuditFinding, Rendered, Severity, SpecLayout, findings_section, findings_summary_count,
    findings_to_extract, format_utc_epoch, nonempty_attr, push_finding, push_section,
};

const MAX_CBOR_DEPTH: usize = 32;
const MAX_CBOR_ITEMS: usize = 1_024;

#[derive(Debug, Clone)]
enum CborValue {
    Uint(u64),
    NegInt(i128),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<CborValue>),
    Map(Vec<(CborValue, CborValue)>),
    Tag(u64, Box<CborValue>),
    Bool(bool),
    Null,
    Simple(u8),
}

struct ParsedCose {
    kind: String,
    alg_name: String,
    protected_entries: Vec<Entry>,
    unprotected_entries: Vec<Entry>,
    payload_entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, language: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let default_title = if language == "cwt" {
        "CWT / COSE inspection"
    } else {
        "COSE / CWT inspection"
    };
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| default_title.into());

    let parsed = parse_cose(source)?;
    let view = spec_layout.view(&title, source, "text", language);
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Protected header",
        &["Parameter", "Value"],
        parsed.protected_entries,
    );
    push_section(
        &mut sections,
        "Unprotected header",
        &["Parameter", "Value"],
        parsed.unprotected_entries,
    );
    push_section(
        &mut sections,
        "Payload / CWT claims",
        &["Claim / Field", "Value"],
        parsed.payload_entries,
    );
    if let Some(sec) = findings_section("Static COSE/CWT audits", "Subject", &parsed.findings) {
        sections.push(sec);
    }

    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = vec![("Structure", parsed.kind.as_str())];
    if !parsed.alg_name.is_empty() {
        overview.push(("Algorithm", parsed.alg_name.as_str()));
    }
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract(source: &str) -> SpecBlockExtraction {
    let Ok(parsed) = parse_cose(source) else {
        return SpecBlockExtraction::default();
    };
    SpecBlockExtraction {
        title: Some(parsed.kind.clone()),
        entities: vec![ExtractedEntity {
            kind: "cose".into(),
            id: parsed.kind.clone(),
            anchor: None,
            label: (!parsed.alg_name.is_empty()).then_some(parsed.alg_name),
            references: Vec::new(),
        }],
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_cose(source: &str) -> Result<ParsedCose, String> {
    let bytes = decode_cbor_input(source)?;
    let mut budget = MAX_CBOR_ITEMS;
    let (mut val, _) = decode_cbor(&bytes, 0, &mut budget)?;

    let mut is_cwt = false;
    let mut tag_kind: Option<&'static str> = None;
    loop {
        match val {
            CborValue::Tag(61, inner) => {
                is_cwt = true;
                val = *inner;
            }
            CborValue::Tag(18, inner) => {
                tag_kind = Some("COSE_Sign1");
                val = *inner;
            }
            CborValue::Tag(98, inner) => {
                tag_kind = Some("COSE_Sign");
                val = *inner;
            }
            CborValue::Tag(16, inner) => {
                tag_kind = Some("COSE_Encrypt0");
                val = *inner;
            }
            CborValue::Tag(17, inner) => {
                tag_kind = Some("COSE_Mac0");
                val = *inner;
            }
            other => {
                val = other;
                break;
            }
        }
    }

    let mut findings = Vec::new();
    let CborValue::Array(items) = val else {
        return Err("expected a CBOR array for COSE structure (e.g. COSE_Sign1 / CWT)".into());
    };
    if items.len() < 3 {
        return Err(format!(
            "COSE array must have at least 3 elements, found {}",
            items.len()
        ));
    }

    let structure_name = tag_kind.unwrap_or(match items.len() {
        4 => "COSE_Sign1 (untagged)",
        3 => "COSE_Encrypt0 (untagged)",
        _ => "COSE message",
    });
    let kind = if is_cwt {
        format!("CWT ({structure_name})")
    } else {
        structure_name.to_owned()
    };

    // Element 0: protected header (bstr containing CBOR map)
    let mut alg_id: Option<i128> = None;
    let mut protected_entries = Vec::new();
    if let CborValue::Bytes(prot_bytes) = &items[0]
        && !prot_bytes.is_empty()
    {
        let mut p_budget = MAX_CBOR_ITEMS;
        let (prot_val, _) = decode_cbor(prot_bytes, 0, &mut p_budget)?;
        if let CborValue::Map(pairs) = prot_val {
            for (k, v) in pairs {
                if let Some(label_num) = cbor_as_i128(&k)
                    && label_num == 1
                {
                    alg_id = cbor_as_i128(&v);
                }
                protected_entries.push(Entry {
                    name: cose_header_label(&k),
                    cells: vec![Cell::Text(format_cose_header_val(&k, &v))],
                });
            }
        }
    }

    // Element 1: unprotected header map
    let mut unprotected_entries = Vec::new();
    if let CborValue::Map(pairs) = &items[1] {
        for (k, v) in pairs {
            if alg_id.is_none()
                && let Some(label_num) = cbor_as_i128(k)
                && label_num == 1
            {
                alg_id = cbor_as_i128(v);
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Algorithm declared in unprotected header",
                    "unprotected.alg",
                    "COSE 'alg' should be integrity-protected inside the protected header",
                );
            }
            unprotected_entries.push(Entry {
                name: cose_header_label(k),
                cells: vec![Cell::Text(format_cose_header_val(k, v))],
            });
        }
    }

    let alg_name = match alg_id {
        Some(id) => {
            if matches!(id, -50..=-48) {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "Post-quantum COSE algorithm",
                    "alg",
                    format!(
                        "Uses post-quantum signature algorithm {}",
                        cose_alg_name(id)
                    ),
                );
            }
            cose_alg_name(id)
        }
        None => {
            push_finding(
                &mut findings,
                Severity::High,
                "Missing COSE algorithm (alg)",
                "header.alg",
                "COSE message does not declare an algorithm (label 1)",
            );
            String::new()
        }
    };

    // Element 3 (for Sign1/Mac0): signature/tag
    if items.len() == 4
        && let CborValue::Bytes(sig) = &items[3]
        && sig.is_empty()
    {
        push_finding(
            &mut findings,
            Severity::High,
            "Empty COSE signature / MAC",
            "signature",
            "COSE signature/tag byte string is empty",
        );
    }

    // Element 2: payload
    let mut payload_entries = Vec::new();
    match &items[2] {
        CborValue::Null => {
            payload_entries.push(Entry {
                name: "payload".into(),
                cells: vec![Cell::Text("(detached / nil)".into())],
            });
        }
        CborValue::Bytes(pay_bytes) => {
            let mut pay_budget = MAX_CBOR_ITEMS;
            if let Ok((CborValue::Map(claims), _)) = decode_cbor(pay_bytes, 0, &mut pay_budget) {
                let mut has_exp = false;
                for (k, v) in claims {
                    if let Some(num) = cbor_as_i128(&k) {
                        if num == 4 {
                            has_exp = true;
                        }
                        let val_str = if matches!(num, 4..=6)
                            && let Some(secs) = cbor_as_i128(&v)
                            && let Ok(s64) = i64::try_from(secs)
                        {
                            format!("{s64} ({})", format_utc_epoch(s64))
                        } else {
                            format_cbor(&v)
                        };
                        payload_entries.push(Entry {
                            name: cwt_claim_label(num),
                            cells: vec![Cell::Text(val_str)],
                        });
                    } else {
                        payload_entries.push(Entry {
                            name: format_cbor(&k),
                            cells: vec![Cell::Text(format_cbor(&v))],
                        });
                    }
                }
                if is_cwt && !has_exp {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "CWT missing expiration (exp)",
                        "payload.exp",
                        "CWT claims map has no 'exp' (label 4) claim",
                    );
                }
            } else if let Ok(text) = std::str::from_utf8(pay_bytes) {
                payload_entries.push(Entry {
                    name: "payload (UTF-8)".into(),
                    cells: vec![Cell::Text(truncate_chars(text, 200))],
                });
            } else {
                payload_entries.push(Entry {
                    name: "payload (raw bytes)".into(),
                    cells: vec![Cell::Text(format!(
                        "{} bytes ({})",
                        pay_bytes.len(),
                        hex_preview(pay_bytes)
                    ))],
                });
            }
        }
        other => {
            payload_entries.push(Entry {
                name: "payload".into(),
                cells: vec![Cell::Text(format_cbor(other))],
            });
        }
    }

    Ok(ParsedCose {
        kind,
        alg_name,
        protected_entries,
        unprotected_entries,
        payload_entries,
        findings,
    })
}

fn decode_cbor_input(source: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = source
        .lines()
        .map(|l| l.split('#').next().unwrap_or(l))
        .flat_map(|l| l.chars().filter(|c| !c.is_whitespace()))
        .collect();
    if cleaned.is_empty() {
        return Err("expected hex or Base64/Base64URL encoded CBOR/COSE input".into());
    }
    let hex_body = cleaned
        .strip_prefix("0x")
        .or_else(|| cleaned.strip_prefix("0X"))
        .unwrap_or(&cleaned);
    if hex_body.len().is_multiple_of(2) && hex_body.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut out = Vec::with_capacity(hex_body.len() / 2);
        for pair in hex_body.as_bytes().as_chunks::<2>().0 {
            let s = std::str::from_utf8(pair).unwrap_or("00");
            let b = u8::from_str_radix(s, 16).map_err(|_| "invalid hex byte".to_owned())?;
            out.push(b);
        }
        return Ok(out);
    }
    if let Ok(b) = URL_SAFE_NO_PAD.decode(cleaned.trim_end_matches('=').as_bytes()) {
        return Ok(b);
    }
    STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|_| "expected hex or Base64/Base64URL encoded CBOR/COSE input".to_owned())
}

fn decode_cbor<'a>(
    input: &'a [u8],
    depth: usize,
    budget: &mut usize,
) -> Result<(CborValue, &'a [u8]), String> {
    if depth > MAX_CBOR_DEPTH {
        return Err("CBOR nesting exceeds 32 levels".into());
    }
    *budget = budget
        .checked_sub(1)
        .ok_or("CBOR structure exceeds 1024 items")?;
    let (&initial, rest) = input
        .split_first()
        .ok_or_else(|| "unexpected end of CBOR input".to_owned())?;
    let major = initial >> 5;
    let ai = initial & 0x1F;
    let (arg, mut rest) = read_cbor_arg(ai, rest)?;

    match major {
        0 => Ok((CborValue::Uint(arg), rest)),
        1 => Ok((CborValue::NegInt(-1i128 - i128::from(arg)), rest)),
        2 => {
            let len = usize::try_from(arg).map_err(|_| "CBOR bstr length overflow".to_owned())?;
            if len > rest.len() {
                return Err("truncated CBOR byte string".into());
            }
            Ok((CborValue::Bytes(rest[..len].to_vec()), &rest[len..]))
        }
        3 => {
            let len = usize::try_from(arg).map_err(|_| "CBOR tstr length overflow".to_owned())?;
            if len > rest.len() {
                return Err("truncated CBOR text string".into());
            }
            let s = std::str::from_utf8(&rest[..len])
                .map_err(|_| "invalid UTF-8 in CBOR text string".to_owned())?;
            Ok((CborValue::Text(s.to_owned()), &rest[len..]))
        }
        4 => {
            let len = usize::try_from(arg).map_err(|_| "CBOR array length overflow".to_owned())?;
            if len > MAX_CBOR_ITEMS {
                return Err("CBOR array exceeds 1024 items".into());
            }
            let mut items = Vec::with_capacity(len);
            for _ in 0..len {
                let (v, next) = decode_cbor(rest, depth + 1, budget)?;
                items.push(v);
                rest = next;
            }
            Ok((CborValue::Array(items), rest))
        }
        5 => {
            let len = usize::try_from(arg).map_err(|_| "CBOR map length overflow".to_owned())?;
            if len > MAX_CBOR_ITEMS {
                return Err("CBOR map exceeds 1024 entries".into());
            }
            let mut pairs = Vec::with_capacity(len);
            for _ in 0..len {
                let (k, next1) = decode_cbor(rest, depth + 1, budget)?;
                let (v, next2) = decode_cbor(next1, depth + 1, budget)?;
                pairs.push((k, v));
                rest = next2;
            }
            Ok((CborValue::Map(pairs), rest))
        }
        6 => {
            let (inner, next) = decode_cbor(rest, depth + 1, budget)?;
            Ok((CborValue::Tag(arg, Box::new(inner)), next))
        }
        7 => match ai {
            20 => Ok((CborValue::Bool(false), rest)),
            21 => Ok((CborValue::Bool(true), rest)),
            22 | 23 => Ok((CborValue::Null, rest)),
            _ => Ok((CborValue::Simple(arg as u8), rest)),
        },
        _ => Err("unsupported CBOR major type".into()),
    }
}

fn read_cbor_arg(ai: u8, input: &[u8]) -> Result<(u64, &[u8]), String> {
    match ai {
        0..=23 => Ok((u64::from(ai), input)),
        24 => {
            let (&b, rest) = input
                .split_first()
                .ok_or_else(|| "truncated 1-byte CBOR integer".to_owned())?;
            Ok((u64::from(b), rest))
        }
        25 => {
            if input.len() < 2 {
                return Err("truncated 2-byte CBOR integer".into());
            }
            Ok((
                u64::from(u16::from_be_bytes([input[0], input[1]])),
                &input[2..],
            ))
        }
        26 => {
            if input.len() < 4 {
                return Err("truncated 4-byte CBOR integer".into());
            }
            Ok((
                u64::from(u32::from_be_bytes([input[0], input[1], input[2], input[3]])),
                &input[4..],
            ))
        }
        27 => {
            if input.len() < 8 {
                return Err("truncated 8-byte CBOR integer".into());
            }
            Ok((
                u64::from_be_bytes([
                    input[0], input[1], input[2], input[3], input[4], input[5], input[6], input[7],
                ]),
                &input[8..],
            ))
        }
        _ => Err(format!(
            "unsupported CBOR additional info {ai} (indefinite length not supported)"
        )),
    }
}

fn cbor_as_i128(v: &CborValue) -> Option<i128> {
    match v {
        CborValue::Uint(u) => Some(i128::from(*u)),
        CborValue::NegInt(n) => Some(*n),
        _ => None,
    }
}

fn format_cbor(v: &CborValue) -> String {
    match v {
        CborValue::Uint(u) => u.to_string(),
        CborValue::NegInt(n) => n.to_string(),
        CborValue::Bytes(b) => format!("h'{}'", hex_preview(b)),
        CborValue::Text(s) => s.clone(),
        CborValue::Bool(b) => b.to_string(),
        CborValue::Null => "null".into(),
        CborValue::Simple(s) => format!("simple({s})"),
        CborValue::Tag(t, inner) => format!("{t}({})", format_cbor(inner)),
        CborValue::Array(items) => {
            let parts: Vec<String> = items.iter().map(format_cbor).collect();
            format!("[{}]", parts.join(", "))
        }
        CborValue::Map(pairs) => {
            let parts: Vec<String> = pairs
                .iter()
                .map(|(k, v)| format!("{}: {}", format_cbor(k), format_cbor(v)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
    }
}

fn hex_preview(bytes: &[u8]) -> String {
    let take = bytes.len().min(16);
    let mut s = String::with_capacity(take * 2 + 4);
    for &b in &bytes[..take] {
        let _ = write!(s, "{b:02x}");
    }
    if bytes.len() > take {
        s.push_str("...");
    }
    s
}

fn cose_header_label(k: &CborValue) -> String {
    match cbor_as_i128(k) {
        Some(1) => "alg (1)".into(),
        Some(2) => "crit (2)".into(),
        Some(3) => "content type (3)".into(),
        Some(4) => "kid (4)".into(),
        Some(5) => "IV (5)".into(),
        Some(6) => "Partial IV (6)".into(),
        Some(33) => "x5chain (33)".into(),
        Some(34) => "x5t (34)".into(),
        _ => format_cbor(k),
    }
}

fn format_cose_header_val(k: &CborValue, v: &CborValue) -> String {
    if cbor_as_i128(k) == Some(1)
        && let Some(id) = cbor_as_i128(v)
    {
        return format!("{} ({id})", cose_alg_name(id));
    }
    format_cbor(v)
}

fn cose_alg_name(id: i128) -> String {
    match id {
        -7 => "ES256".into(),
        -8 => "EdDSA".into(),
        -35 => "ES384".into(),
        -36 => "ES512".into(),
        -37 => "PS256".into(),
        -38 => "PS384".into(),
        -39 => "PS512".into(),
        -257 => "RS256".into(),
        -258 => "RS384".into(),
        -259 => "RS512".into(),
        -48 => "ML-DSA-44".into(),
        -49 => "ML-DSA-65".into(),
        -50 => "ML-DSA-87".into(),
        5 => "HMAC 256/256".into(),
        6 => "HMAC 384/384".into(),
        7 => "HMAC 512/512".into(),
        other => format!("COSE alg {other}"),
    }
}

fn cwt_claim_label(num: i128) -> String {
    match num {
        1 => "iss (1)".into(),
        2 => "sub (2)".into(),
        3 => "aud (3)".into(),
        4 => "exp (4)".into(),
        5 => "nbf (5)".into(),
        6 => "iat (6)".into(),
        7 => "cti (7)".into(),
        8 => "cnf (8)".into(),
        other => format!("claim {other}"),
    }
}

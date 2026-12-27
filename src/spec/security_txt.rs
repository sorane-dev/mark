// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, findings_section,
    findings_summary_count, findings_to_extract, is_unsafe_uri_scheme, nonempty_attr, push_finding,
    push_section,
};

struct FieldRow {
    field: String,
    value: String,
    notes: String,
}

struct ParsedSecurityTxt {
    fields: Vec<FieldRow>,
    pgp_signed: bool,
    expires: Option<String>,
    contacts: Vec<String>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "security.txt (RFC 9116)".into());
    let parsed = parse_security_txt(source)?;
    let view = spec_layout.view(&title, source, "text", "security-txt");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    let entries: Vec<Entry> = parsed
        .fields
        .iter()
        .map(|f| Entry {
            name: f.field.clone(),
            cells: vec![Cell::Text(f.value.clone()), Cell::Text(f.notes.clone())],
        })
        .collect();
    push_section(
        &mut sections,
        "Fields",
        &["Field", "Value", "Notes"],
        entries,
    );

    if let Some(sec) = findings_section("RFC 9116 audits", "Field", &parsed.findings) {
        sections.push(sec);
    }

    let contact_count = parsed.contacts.len().to_string();
    let pgp = if parsed.pgp_signed {
        "OpenPGP clearsigned"
    } else {
        "Unsigned"
    };
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = vec![("Contacts", contact_count.as_str()), ("Signature", pgp)];
    if let Some(ref exp) = parsed.expires {
        overview.push(("Expires", exp.as_str()));
    }
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract(source: &str) -> SpecBlockExtraction {
    let Ok(parsed) = parse_security_txt(source) else {
        return SpecBlockExtraction::default();
    };
    SpecBlockExtraction {
        title: Some("RFC 9116 security.txt".into()),
        entities: vec![ExtractedEntity {
            kind: "security-txt".into(),
            id: "security.txt".into(),
            anchor: None,
            label: parsed.expires.clone(),
            references: parsed.contacts,
        }],
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_security_txt(source: &str) -> Result<ParsedSecurityTxt, String> {
    let mut pgp_signed = false;
    let mut in_pgp_headers = false;
    let mut in_pgp_sig = false;

    let mut fields = Vec::new();
    let mut findings = Vec::new();
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut contacts = Vec::new();
    let mut expires: Option<String> = None;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line == "-----BEGIN PGP SIGNED MESSAGE-----" {
            pgp_signed = true;
            in_pgp_headers = true;
            continue;
        }
        if in_pgp_headers {
            if line.is_empty() {
                in_pgp_headers = false;
            }
            continue;
        }
        if line == "-----BEGIN PGP SIGNATURE-----" {
            in_pgp_sig = true;
            continue;
        }
        if line == "-----END PGP SIGNATURE-----" {
            in_pgp_sig = false;
            continue;
        }
        if in_pgp_sig || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if fields.len() >= MAX_SPEC_ROWS {
            return Err("security.txt exceeds 1024 fields".into());
        }
        let Some((raw_name, raw_val)) = line.split_once(':') else {
            return Err(format!(
                "line {line_no}: expected 'Field: Value' in security.txt, found '{line}'"
            ));
        };
        let name = raw_name.trim();
        let val = raw_val.trim();
        if name.is_empty() || val.is_empty() {
            return Err(format!(
                "line {line_no}: empty field name or value in security.txt"
            ));
        }
        let lower = name.to_ascii_lowercase();
        *counts.entry(lower.clone()).or_insert(0) += 1;

        let mut notes: Vec<String> = Vec::new();
        match lower.as_str() {
            "contact" => {
                contacts.push(val.to_owned());
                let vl = val.to_ascii_lowercase();
                if is_unsafe_uri_scheme(val) {
                    notes.push("unsafe URI".into());
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Unsafe Contact URI scheme",
                        "Contact",
                        format!("Line {line_no}: unsafe Contact URI '{val}'"),
                    );
                } else if vl.starts_with("http://") {
                    notes.push("plaintext HTTP".into());
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Plaintext HTTP Contact URL",
                        "Contact",
                        format!(
                            "Line {line_no}: RFC 9116 requires HTTPS for web Contact URLs ('{val}')"
                        ),
                    );
                } else if !vl.starts_with("mailto:")
                    && !vl.starts_with("https://")
                    && !vl.starts_with("tel:")
                {
                    notes.push("missing URI scheme".into());
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Contact missing URI scheme",
                        "Contact",
                        format!(
                            "Line {line_no}: Contact '{val}' should start with mailto:, https://, or tel:"
                        ),
                    );
                }
            }
            "expires" => {
                if expires.is_none() {
                    expires = Some(val.to_owned());
                }
                if !looks_like_rfc3339(val) {
                    notes.push("invalid RFC 3339 timestamp".into());
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Malformed Expires timestamp",
                        "Expires",
                        format!(
                            "Line {line_no}: Expires '{val}' is not a valid ISO 8601 / RFC 3339 timestamp"
                        ),
                    );
                }
            }
            "canonical" | "encryption" | "policy" | "acknowledgments" | "hiring" => {
                let vl = val.to_ascii_lowercase();
                if is_unsafe_uri_scheme(val) {
                    notes.push("unsafe URI".into());
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Unsafe URI scheme",
                        name,
                        format!("Line {line_no}: {name} uses unsafe URI '{val}'"),
                    );
                } else if vl.starts_with("http://") {
                    let sev = if matches!(lower.as_str(), "canonical" | "encryption") {
                        Severity::High
                    } else {
                        Severity::Medium
                    };
                    notes.push("plaintext HTTP".into());
                    push_finding(
                        &mut findings,
                        sev,
                        "Plaintext HTTP URL",
                        name,
                        format!("Line {line_no}: {name} URL '{val}' should use HTTPS"),
                    );
                }
            }
            "preferred-languages" => {}
            _ => {
                notes.push("extension field".into());
            }
        }
        fields.push(FieldRow {
            field: name.to_owned(),
            value: val.to_owned(),
            notes: if notes.is_empty() {
                "—".into()
            } else {
                notes.join("; ")
            },
        });
    }

    if fields.is_empty() {
        return Err("expected at least one RFC 9116 security.txt field".into());
    }
    if contacts.is_empty() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing mandatory Contact field",
            "Contact",
            "RFC 9116 §2.5.3 requires at least one Contact field",
        );
    }
    if expires.is_none() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing mandatory Expires field",
            "Expires",
            "RFC 9116 §2.5.5 requires an Expires field",
        );
    }
    for single in ["expires", "preferred-languages"] {
        if counts.get(single).copied().unwrap_or(0) > 1 {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Duplicate single-valued field",
                single,
                format!("RFC 9116 forbids multiple '{single}' fields"),
            );
        }
    }

    Ok(ParsedSecurityTxt {
        fields,
        pgp_signed,
        expires,
        contacts,
        findings,
    })
}

fn looks_like_rfc3339(s: &str) -> bool {
    // Expect YYYY-MM-DDTHH:MM:SS(Z|±HH:MM) (case-insensitive T/Z)
    let b = s.as_bytes();
    if b.len() < 20 {
        return false;
    }
    let digits = |idxs: &[usize]| {
        idxs.iter()
            .all(|&i| b.get(i).is_some_and(u8::is_ascii_digit))
    };
    digits(&[0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18])
        && b[4] == b'-'
        && b[7] == b'-'
        && matches!(b[10], b'T' | b't')
        && b[13] == b':'
        && b[16] == b':'
        && (s.ends_with('Z')
            || s.ends_with('z')
            || (b.len() >= 25 && matches!(b[b.len() - 6], b'+' | b'-') && b[b.len() - 3] == b':'))
}

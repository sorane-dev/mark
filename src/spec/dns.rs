// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr};

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::{MAX_SPEC_ROWS, Rendered, attribute, nonempty_attr, render_disclosure_view};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Severity {
    Info,
    High,
}

impl Severity {
    fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::High => "High",
        }
    }
}

#[derive(Clone)]
struct Token {
    text: String,
    quoted: bool,
}

struct ZoneRecord {
    raw_owner: String,
    owner: String,
    owner_key: String,
    ttl: String,
    class: String,
    rr_type: String,
    data: String,
    notes: Vec<String>,
}

struct AuditFinding {
    title: String,
    severity: Severity,
    owner: String,
    rr_type: String,
    detail: String,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let type_filter = attribute(attrs, "type");
    let name_filter = attribute(attrs, "name");
    let custom_title = nonempty_attr(attrs, "title");

    let logical_lines = tokenize_zone(source)?;
    let mut origin: Option<String> = None;
    let mut initial_origin: Option<String> = None;
    let mut default_ttl: Option<String> = None;
    let mut last_owner: Option<String> = None;
    let mut soa_summary = String::new();
    let mut soa_owner_key: Option<String> = None;

    let mut records = Vec::new();
    let mut type_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut owner_types: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut owner_spf_count: BTreeMap<String, usize> = BTreeMap::new();
    let mut findings = Vec::new();

    for line in logical_lines {
        if line.tokens.is_empty() {
            continue;
        }
        let first = &line.tokens[0];
        if !first.quoted && first.text.starts_with('$') {
            let directive = first.text.to_ascii_uppercase();
            match directive.as_str() {
                "$ORIGIN" => {
                    let arg = line.tokens.get(1).ok_or_else(|| {
                        format!("line {}: $ORIGIN requires a domain name", line.line_no)
                    })?;
                    let resolved_origin = if arg.text.ends_with('.') {
                        arg.text.clone()
                    } else {
                        resolve_owner(&arg.text, origin.as_deref())
                    };
                    if records.is_empty() && initial_origin.is_none() {
                        initial_origin = Some(resolved_origin.clone());
                    }
                    origin = Some(resolved_origin);
                }
                "$TTL" => {
                    let arg = line.tokens.get(1).ok_or_else(|| {
                        format!("line {}: $TTL requires a duration", line.line_no)
                    })?;
                    if parse_bind_duration(&arg.text).is_none() {
                        return Err(format!(
                            "line {}: invalid $TTL value '{}'",
                            line.line_no, arg.text
                        ));
                    }
                    default_ttl = Some(arg.text.clone());
                }
                "$INCLUDE" => {
                    return Err("$INCLUDE directive is not supported in static previews".into());
                }
                "$GENERATE" => {
                    return Err(format!(
                        "line {}: $GENERATE directive is not supported in static previews",
                        line.line_no
                    ));
                }
                _ => {
                    return Err(format!(
                        "line {}: unsupported zone directive '{}'",
                        line.line_no, first.text
                    ));
                }
            }
            continue;
        }

        if records.len() >= MAX_SPEC_ROWS {
            return Err("DNS zone exceeds 1024 records".into());
        }

        let (raw_owner, mut idx) = if line.starts_with_space {
            let inherited = last_owner.clone().ok_or_else(|| {
                format!(
                    "line {}: indented record has no previous owner name",
                    line.line_no
                )
            })?;
            (inherited, 0usize)
        } else {
            (first.text.clone(), 1usize)
        };

        let mut ttl = default_ttl.clone().unwrap_or_default();
        let mut class = String::new();
        let mut saw_ttl = false;
        let mut saw_class = false;

        while idx < line.tokens.len() && (!saw_ttl || !saw_class) {
            let tok = &line.tokens[idx];
            if tok.quoted {
                break;
            }
            if !saw_ttl && parse_bind_duration(&tok.text).is_some() {
                ttl = tok.text.clone();
                saw_ttl = true;
                idx += 1;
            } else if !saw_class && is_dns_class(&tok.text) {
                class = tok.text.to_ascii_uppercase();
                saw_class = true;
                idx += 1;
            } else {
                break;
            }
        }

        if class.is_empty() {
            class = "IN".into();
        }

        let type_tok = line.tokens.get(idx).ok_or_else(|| {
            format!(
                "line {}: expected resource record type after owner '{}'",
                line.line_no, raw_owner
            )
        })?;
        if type_tok.quoted
            || type_tok.text.is_empty()
            || !type_tok
                .text
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
        {
            return Err(format!(
                "line {}: invalid record type '{}'",
                line.line_no, type_tok.text
            ));
        }
        let rr_type = type_tok.text.to_ascii_uppercase();
        idx += 1;

        let rdata = &line.tokens[idx..];
        if rdata.is_empty() {
            return Err(format!(
                "line {}: {} record for '{}' requires RDATA",
                line.line_no, rr_type, raw_owner
            ));
        }

        let resolved_owner = resolve_owner(&raw_owner, origin.as_deref());
        last_owner = Some(resolved_owner.clone());
        let key = owner_key(&resolved_owner);
        if rr_type == "SOA" && soa_owner_key.is_none() {
            soa_owner_key = Some(key.clone());
        }
        *type_counts.entry(rr_type.clone()).or_insert(0) += 1;
        owner_types
            .entry(key.clone())
            .or_default()
            .push(rr_type.clone());

        let (data_display, notes) = analyze_record(
            &resolved_owner,
            &key,
            &rr_type,
            rdata,
            &mut soa_summary,
            &mut owner_spf_count,
            &mut findings,
        );

        records.push(ZoneRecord {
            raw_owner,
            owner: resolved_owner,
            owner_key: key,
            ttl,
            class,
            rr_type,
            data: data_display,
            notes,
        });
    }

    if records.is_empty() {
        return Err("expected at least one DNS resource record".into());
    }

    // Zone-wide SPF and CNAME checks.
    for (o_key, spf_count) in &owner_spf_count {
        if *spf_count > 1 {
            let display_owner = records
                .iter()
                .find(|r| &r.owner_key == o_key)
                .map_or(o_key.as_str(), |r| r.owner.as_str());
            findings.push(AuditFinding {
                title: "Multiple SPF records".into(),
                severity: Severity::High,
                owner: display_owner.to_owned(),
                rr_type: "TXT".into(),
                detail: format!(
                    "Found {spf_count} v=spf1 TXT records at '{display_owner}'; RFC 7208 permits at most one"
                ),
            });
        }
    }

    let zone_apex_key = soa_owner_key.or_else(|| initial_origin.as_deref().map(owner_key));
    for (o_key, types) in &owner_types {
        let cname_count = types.iter().filter(|t| t.as_str() == "CNAME").count();
        if cname_count == 0 {
            continue;
        }
        let sample = records.iter().find(|r| &r.owner_key == o_key);
        let display_owner = sample.map_or(o_key.as_str(), |r| r.owner.as_str());
        let is_apex = zone_apex_key.as_ref().is_some_and(|ak| ak == o_key)
            || (zone_apex_key.is_none() && sample.is_some_and(|r| r.raw_owner == "@"));
        if is_apex {
            findings.push(AuditFinding {
                title: "CNAME at zone apex".into(),
                severity: Severity::High,
                owner: display_owner.to_owned(),
                rr_type: "CNAME".into(),
                detail: "CNAME at zone apex violates RFC 1034".into(),
            });
        }
        if cname_count > 1 {
            findings.push(AuditFinding {
                title: "Multiple CNAME records".into(),
                severity: Severity::High,
                owner: display_owner.to_owned(),
                rr_type: "CNAME".into(),
                detail: format!(
                    "Found {cname_count} CNAME records at '{display_owner}'; RFC 1034 permits at most one"
                ),
            });
        }
        let has_other_non_dnssec = types
            .iter()
            .any(|t| !matches!(t.as_str(), "CNAME" | "RRSIG" | "NSEC" | "NSEC3"));
        if has_other_non_dnssec {
            findings.push(AuditFinding {
                title: "CNAME coexistence conflict".into(),
                severity: Severity::High,
                owner: display_owner.to_owned(),
                rr_type: "CNAME".into(),
                detail: "CNAME cannot coexist with other records at the same owner (RFC 1034)"
                    .into(),
            });
        }
    }

    let record_entries: Vec<Entry> = records
        .iter()
        .filter(|rec| {
            type_filter
                .as_deref()
                .is_none_or(|want| rec.rr_type.eq_ignore_ascii_case(want))
        })
        .filter(|rec| {
            name_filter.as_deref().is_none_or(|want| {
                let needle = want.to_ascii_lowercase();
                rec.owner.to_ascii_lowercase().contains(&needle)
            })
        })
        .map(|rec| Entry {
            name: rec.owner.clone(),
            cells: vec![
                Cell::Text(rec.ttl.clone()),
                Cell::Text(rec.class.clone()),
                Cell::Text(rec.rr_type.clone()),
                Cell::Text(rec.data.clone()),
                Cell::Text(rec.notes.join("; ")),
            ],
        })
        .collect();

    let finding_entries: Vec<Entry> = findings
        .iter()
        .filter(|f| {
            type_filter
                .as_deref()
                .is_none_or(|want| f.rr_type.eq_ignore_ascii_case(want))
        })
        .filter(|f| {
            name_filter.as_deref().is_none_or(|want| {
                let needle = want.to_ascii_lowercase();
                f.owner.to_ascii_lowercase().contains(&needle)
            })
        })
        .map(|f| Entry {
            name: f.title.clone(),
            cells: vec![
                Cell::Text(f.severity.label().into()),
                Cell::Text(f.owner.clone()),
                Cell::Text(f.detail.clone()),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    if !record_entries.is_empty() {
        sections.push(Section {
            title: "Records".into(),
            columns: vec![
                "Owner".into(),
                "TTL".into(),
                "Class".into(),
                "Type".into(),
                "Data".into(),
                "Notes".into(),
            ],
            entries: record_entries,
        });
    }
    if !finding_entries.is_empty() {
        sections.push(Section {
            title: "Audit findings".into(),
            columns: vec![
                "Finding".into(),
                "Severity".into(),
                "Owner".into(),
                "Detail".into(),
            ],
            entries: finding_entries,
        });
    }

    let origin_display = origin.as_deref().unwrap_or("");
    let ttl_display = default_ttl.as_deref().unwrap_or("");
    let total_records = records.len().to_string();
    let types_summary = type_counts
        .iter()
        .map(|(t, n)| format!("{n} {t}"))
        .collect::<Vec<_>>()
        .join(", ");
    let findings_summary = if findings.is_empty() {
        String::new()
    } else {
        format!("{} issues", findings.len())
    };

    let title = custom_title.unwrap_or_else(|| {
        if origin_display.is_empty() {
            "DNS zone".into()
        } else {
            format!("DNS zone ({origin_display})")
        }
    });

    let overview = [
        ("Origin", origin_display),
        ("Default TTL", ttl_display),
        ("SOA", soa_summary.as_str()),
        ("Records", total_records.as_str()),
        ("Types", types_summary.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    Ok(render_disclosure_view(
        layout,
        &RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang: "dns",
            source_label: source_label_for_lang("dns"),
            include_source,
        },
        &overview,
        &sections,
    ))
}

struct LogicalLine {
    line_no: usize,
    starts_with_space: bool,
    tokens: Vec<Token>,
}

fn tokenize_zone(source: &str) -> Result<Vec<LogicalLine>, String> {
    let mut lines_out = Vec::new();
    let mut paren_depth = 0usize;
    let mut current: Option<LogicalLine> = None;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let starts_with_space = line.starts_with([' ', '\t']);

        let mut chars = line.chars().peekable();
        let mut line_tokens = Vec::new();

        while let Some(&ch) = chars.peek() {
            if ch.is_whitespace() {
                chars.next();
                continue;
            }
            if ch == ';' {
                break;
            }
            if ch == '(' {
                paren_depth += 1;
                chars.next();
                continue;
            }
            if ch == ')' {
                if paren_depth == 0 {
                    return Err(format!("line {line_no}: unexpected closing ')'"));
                }
                paren_depth -= 1;
                chars.next();
                continue;
            }
            if ch == '"' {
                chars.next();
                let mut buf = String::new();
                let mut closed = false;
                while let Some(c) = chars.next() {
                    if c == '\\' {
                        if let Some(escaped) = chars.next() {
                            buf.push(escaped);
                        } else {
                            return Err(format!("line {line_no}: trailing escape in string"));
                        }
                    } else if c == '"' {
                        closed = true;
                        break;
                    } else {
                        buf.push(c);
                    }
                }
                if !closed {
                    return Err(format!("line {line_no}: unclosed quoted string"));
                }
                line_tokens.push(Token {
                    text: buf,
                    quoted: true,
                });
                continue;
            }

            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || matches!(c, ';' | '(' | ')' | '"') {
                    break;
                }
                if c == '\\' {
                    chars.next();
                    match chars.next() {
                        Some(escaped) => word.push(escaped),
                        None => {
                            return Err(format!(
                                "line {line_no}: trailing '\\' escape in DNS zone"
                            ));
                        }
                    }
                    continue;
                }
                word.push(c);
                chars.next();
            }
            line_tokens.push(Token {
                text: word,
                quoted: false,
            });
        }

        if let Some(mut cur) = current.take() {
            cur.tokens.extend(line_tokens);
            if paren_depth == 0 {
                lines_out.push(cur);
            } else {
                current = Some(cur);
            }
        } else if !line_tokens.is_empty() {
            let entry = LogicalLine {
                line_no,
                starts_with_space,
                tokens: line_tokens,
            };
            if paren_depth > 0 {
                current = Some(entry);
            } else {
                lines_out.push(entry);
            }
        } else if paren_depth > 0 {
            return Err(format!(
                "line {line_no}: '(' cannot open on an empty record line"
            ));
        }
    }

    if paren_depth > 0 {
        return Err("unclosed '(' in DNS zone".into());
    }
    if let Some(cur) = current {
        lines_out.push(cur);
    }
    Ok(lines_out)
}

fn is_dns_class(tok: &str) -> bool {
    matches!(tok.to_ascii_uppercase().as_str(), "IN" | "CH" | "HS" | "CS")
}

fn parse_bind_duration(tok: &str) -> Option<u64> {
    if tok.is_empty() {
        return None;
    }
    if tok.chars().all(|ch| ch.is_ascii_digit()) {
        return tok.parse::<u64>().ok();
    }
    let mut total = 0u64;
    let mut num_buf = String::new();
    let mut saw_unit = false;
    for ch in tok.chars() {
        if ch.is_ascii_digit() {
            num_buf.push(ch);
        } else {
            if num_buf.is_empty() {
                return None;
            }
            let n = num_buf.parse::<u64>().ok()?;
            num_buf.clear();
            let mult = match ch.to_ascii_lowercase() {
                's' => 1,
                'm' => 60,
                'h' => 3_600,
                'd' => 86_400,
                'w' => 604_800,
                _ => return None,
            };
            total = total.checked_add(n.checked_mul(mult)?)?;
            saw_unit = true;
        }
    }
    if !saw_unit {
        return None;
    }
    if !num_buf.is_empty() {
        let trailing = num_buf.parse::<u64>().ok()?;
        total = total.checked_add(trailing)?;
    }
    Some(total)
}

fn resolve_owner(raw: &str, origin: Option<&str>) -> String {
    if raw == "@" {
        return origin.unwrap_or("@").to_owned();
    }
    if raw.ends_with('.') {
        return raw.to_owned();
    }
    match origin {
        Some(".") => format!("{raw}."),
        Some(orig) if !orig.is_empty() => format!("{raw}.{orig}"),
        _ => raw.to_owned(),
    }
}

fn owner_key(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower == "." {
        lower
    } else {
        lower.strip_suffix('.').unwrap_or(&lower).to_owned()
    }
}

fn join_txt_tokens(rdata: &[Token]) -> String {
    let all_quoted = rdata.iter().all(|t| t.quoted);
    if all_quoted {
        rdata.iter().map(|t| t.text.as_str()).collect::<String>()
    } else {
        rdata
            .iter()
            .map(|t| t.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn format_rdata_raw(rdata: &[Token]) -> String {
    rdata
        .iter()
        .map(|t| {
            if t.quoted {
                format!("\"{}\"", t.text)
            } else {
                t.text.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn analyze_record(
    owner: &str,
    owner_key_str: &str,
    rr_type: &str,
    rdata: &[Token],
    soa_summary: &mut String,
    owner_spf_count: &mut BTreeMap<String, usize>,
    findings: &mut Vec<AuditFinding>,
) -> (String, Vec<String>) {
    let raw_display = format_rdata_raw(rdata);
    let mut notes = Vec::new();

    match rr_type {
        "SOA" => {
            if rdata.len() != 7 {
                notes.push("Invalid SOA field count".into());
                findings.push(AuditFinding {
                    title: "Invalid SOA record".into(),
                    severity: Severity::High,
                    owner: owner.to_owned(),
                    rr_type: rr_type.into(),
                    detail: format!("SOA expects 7 fields, found {}", rdata.len()),
                });
            } else {
                let mname = &rdata[0].text;
                let rname = &rdata[1].text;
                let serial = &rdata[2].text;
                let refresh = &rdata[3].text;
                let retry = &rdata[4].text;
                let expire = &rdata[5].text;
                let minimum = &rdata[6].text;
                let valid_timers = parse_bind_duration(serial).is_some()
                    && parse_bind_duration(refresh).is_some()
                    && parse_bind_duration(retry).is_some()
                    && parse_bind_duration(expire).is_some()
                    && parse_bind_duration(minimum).is_some();
                if !valid_timers {
                    notes.push("Invalid SOA numeric timer".into());
                    findings.push(AuditFinding {
                        title: "Invalid SOA timer".into(),
                        severity: Severity::High,
                        owner: owner.to_owned(),
                        rr_type: rr_type.into(),
                        detail: "SOA serial and timer fields must be numeric or BIND durations"
                            .into(),
                    });
                } else {
                    if soa_summary.is_empty() {
                        *soa_summary = format!("{mname} (serial {serial})");
                    }
                    notes.push(format!(
                        "hostmaster: {rname}, serial: {serial}, refresh: {refresh}, retry: {retry}, expire: {expire}, min: {minimum}"
                    ));
                }
            }
        }
        "A" => {
            if rdata.len() != 1 || rdata[0].text.parse::<Ipv4Addr>().is_err() {
                notes.push("Invalid IPv4 address".into());
                findings.push(AuditFinding {
                    title: "Invalid A record".into(),
                    severity: Severity::High,
                    owner: owner.to_owned(),
                    rr_type: rr_type.into(),
                    detail: format!("'{}' is not a valid IPv4 address", raw_display),
                });
            }
        }
        "AAAA" => {
            if rdata.len() != 1 || rdata[0].text.parse::<Ipv6Addr>().is_err() {
                notes.push("Invalid IPv6 address".into());
                findings.push(AuditFinding {
                    title: "Invalid AAAA record".into(),
                    severity: Severity::High,
                    owner: owner.to_owned(),
                    rr_type: rr_type.into(),
                    detail: format!("'{}' is not a valid IPv6 address", raw_display),
                });
            }
        }
        "MX" => {
            if rdata.len() != 2 || rdata[0].text.parse::<u16>().is_err() {
                notes.push("Invalid MX record".into());
                findings.push(AuditFinding {
                    title: "Invalid MX record".into(),
                    severity: Severity::High,
                    owner: owner.to_owned(),
                    rr_type: rr_type.into(),
                    detail: format!("MX expects '<priority> <exchange>', found '{raw_display}'"),
                });
            } else {
                notes.push(format!("priority {}", rdata[0].text));
            }
        }
        "SRV" => {
            let valid = rdata.len() == 4
                && rdata[0].text.parse::<u16>().is_ok()
                && rdata[1].text.parse::<u16>().is_ok()
                && rdata[2].text.parse::<u16>().is_ok();
            if !valid {
                notes.push("Invalid SRV record".into());
                findings.push(AuditFinding {
                    title: "Invalid SRV record".into(),
                    severity: Severity::High,
                    owner: owner.to_owned(),
                    rr_type: rr_type.into(),
                    detail: format!(
                        "SRV expects '<priority> <weight> <port> <target>', found '{raw_display}'"
                    ),
                });
            } else {
                notes.push(format!(
                    "prio {}, weight {}, port {}",
                    rdata[0].text, rdata[1].text, rdata[2].text
                ));
            }
        }
        "CAA" => {
            if rdata.len() < 3 || rdata[0].text.parse::<u8>().is_err() {
                notes.push("Invalid CAA record".into());
                findings.push(AuditFinding {
                    title: "Invalid CAA record".into(),
                    severity: Severity::High,
                    owner: owner.to_owned(),
                    rr_type: rr_type.into(),
                    detail: format!("CAA expects '<flags> <tag> <value>', found '{raw_display}'"),
                });
            } else {
                let flags = &rdata[0].text;
                let tag = &rdata[1].text;
                let val = &rdata[2].text;
                notes.push(format!("flags {flags}, tag {tag}: {val}"));
            }
        }
        "TXT" => {
            let joined = join_txt_tokens(rdata);
            inspect_txt(
                owner,
                owner_key_str,
                &joined,
                &mut notes,
                owner_spf_count,
                findings,
            );
            return (crate::util::truncate_within(&joined, 120), notes);
        }
        _ => {}
    }

    (crate::util::truncate_within(&raw_display, 120), notes)
}

fn inspect_txt(
    owner: &str,
    owner_key_str: &str,
    txt: &str,
    notes: &mut Vec<String>,
    owner_spf_count: &mut BTreeMap<String, usize>,
    findings: &mut Vec<AuditFinding>,
) {
    let trimmed = txt.trim();
    let lower = trimmed.to_ascii_lowercase();

    if lower == "v=spf1" || lower.starts_with("v=spf1 ") {
        *owner_spf_count.entry(owner_key_str.to_owned()).or_insert(0) += 1;
        let mut lookups = 0usize;
        let mut all_policy = None;
        for term in trimmed.split_whitespace().skip(1) {
            let (qual, clean) = match term.chars().next() {
                Some(q @ ('+' | '-' | '~' | '?')) => (q, &term[1..]),
                _ => ('+', term),
            };
            let term_lower = term.to_ascii_lowercase();
            let clean_lower = clean.to_ascii_lowercase();
            if clean_lower == "all" {
                all_policy = Some(qual);
            } else if clean_lower.starts_with("include:")
                || clean_lower == "a"
                || clean_lower.starts_with("a:")
                || clean_lower.starts_with("a/")
                || clean_lower == "mx"
                || clean_lower.starts_with("mx:")
                || clean_lower.starts_with("mx/")
                || clean_lower == "ptr"
                || clean_lower.starts_with("ptr:")
                || clean_lower.starts_with("exists:")
                || term_lower.starts_with("redirect=")
            {
                lookups += 1;
            }
        }
        notes.push(format!("SPF ({lookups} DNS lookups)"));
        if lookups > 10 {
            findings.push(AuditFinding {
                title: "SPF lookup limit exceeded".into(),
                severity: Severity::High,
                owner: owner.to_owned(),
                rr_type: "TXT".into(),
                detail: format!("Exceeds 10 DNS lookup limit ({lookups} lookups, RFC 7208)"),
            });
        }
        match all_policy {
            Some('+') => {
                notes.push("+all (Pass all)".into());
                findings.push(AuditFinding {
                    title: "Permissive SPF +all".into(),
                    severity: Severity::High,
                    owner: owner.to_owned(),
                    rr_type: "TXT".into(),
                    detail: "SPF '+all' permits any sender".into(),
                });
            }
            Some('~') => notes.push("~all (SoftFail)".into()),
            Some('-') => notes.push("-all (Fail)".into()),
            Some('?') => notes.push("?all (Neutral)".into()),
            _ => {}
        }
    } else if lower.starts_with("v=dmarc1") {
        let mut policy = None;
        for part in trimmed.split(';') {
            let p = part.trim();
            if let Some((k, v)) = p.split_once('=')
                && k.trim().eq_ignore_ascii_case("p")
            {
                policy = Some(v.trim().to_ascii_lowercase());
            }
        }
        if let Some(pol) = policy {
            notes.push(format!("DMARC p={pol}"));
            if pol == "none" {
                findings.push(AuditFinding {
                    title: "DMARC monitoring only".into(),
                    severity: Severity::Info,
                    owner: owner.to_owned(),
                    rr_type: "TXT".into(),
                    detail: "DMARC policy is p=none (no enforcement)".into(),
                });
            }
        } else {
            notes.push("DMARC".into());
        }
    } else if lower.starts_with("v=dkim1") {
        let mut revoked = false;
        for part in trimmed.split(';') {
            if let Some((k, v)) = part.trim().split_once('=')
                && k.trim().eq_ignore_ascii_case("p")
                && v.trim().is_empty()
            {
                revoked = true;
            }
        }
        if revoked {
            notes.push("DKIM key revoked (empty p=)".into());
        } else {
            notes.push("DKIM public key".into());
        }
    }
}

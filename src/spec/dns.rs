// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr};

use crate::disclosure::{Cell, Entry, Layout};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, nonempty_attr, push_section,
};

#[derive(Clone)]
struct Token {
    text: String,
    quoted: bool,
}

struct ZoneRecord {
    raw_owner: String,
    owner: String,
    ttl: String,
    class: String,
    rr_type: String,
    data: String,
    notes: Vec<String>,
}

struct OwnerStats {
    first_record_idx: usize,
    spf_count: usize,
    cname_count: usize,
    has_other_non_dnssec: bool,
}

struct DnsAuditFinding {
    rr_type: String,
    finding: AuditFinding,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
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
    let mut owner_stats: BTreeMap<String, OwnerStats> = BTreeMap::new();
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

        let record_idx = records.len();
        let resolved_owner = resolve_owner(&raw_owner, origin.as_deref());
        last_owner = Some(resolved_owner.clone());
        let key = owner_key(&resolved_owner);
        if rr_type == "SOA" && soa_owner_key.is_none() {
            soa_owner_key = Some(key.clone());
        }
        *type_counts.entry(rr_type.clone()).or_insert(0) += 1;
        let stats = owner_stats.entry(key).or_insert(OwnerStats {
            first_record_idx: record_idx,
            spf_count: 0,
            cname_count: 0,
            has_other_non_dnssec: false,
        });
        if rr_type == "CNAME" {
            stats.cname_count += 1;
        } else if !matches!(rr_type.as_str(), "RRSIG" | "NSEC" | "NSEC3") {
            stats.has_other_non_dnssec = true;
        }

        let (data_display, notes) = analyze_record(
            &resolved_owner,
            &rr_type,
            rdata,
            &mut soa_summary,
            &mut stats.spf_count,
            &mut findings,
        );

        records.push(ZoneRecord {
            raw_owner,
            owner: resolved_owner,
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
    for stats in owner_stats.values() {
        if stats.spf_count > 1 {
            let display_owner = &records[stats.first_record_idx].owner;
            findings.push(DnsAuditFinding {
                rr_type: "TXT".into(),
                finding: AuditFinding {
                    title: "Multiple SPF records".into(),
                    severity: Severity::High,
                    subject: display_owner.clone(),
                    detail: format!(
                        "Found {} v=spf1 TXT records at '{display_owner}'; RFC 7208 permits at most one",
                        stats.spf_count
                    ),
                },
            });
        }
    }

    let zone_apex_key = soa_owner_key.or_else(|| initial_origin.as_deref().map(owner_key));
    for (o_key, stats) in &owner_stats {
        if stats.cname_count == 0 {
            continue;
        }
        let sample = &records[stats.first_record_idx];
        let display_owner = &sample.owner;
        let is_apex = zone_apex_key.as_ref().is_some_and(|ak| ak == o_key)
            || (zone_apex_key.is_none() && sample.raw_owner == "@");
        if is_apex {
            findings.push(DnsAuditFinding {
                rr_type: "CNAME".into(),
                finding: AuditFinding {
                    title: "CNAME at zone apex".into(),
                    severity: Severity::High,
                    subject: display_owner.clone(),
                    detail: "CNAME at zone apex violates RFC 1034".into(),
                },
            });
        }
        if stats.cname_count > 1 {
            findings.push(DnsAuditFinding {
                rr_type: "CNAME".into(),
                finding: AuditFinding {
                    title: "Multiple CNAME records".into(),
                    severity: Severity::High,
                    subject: display_owner.clone(),
                    detail: format!(
                        "Found {} CNAME records at '{display_owner}'; RFC 1034 permits at most one",
                        stats.cname_count
                    ),
                },
            });
        }
        if stats.has_other_non_dnssec {
            findings.push(DnsAuditFinding {
                rr_type: "CNAME".into(),
                finding: AuditFinding {
                    title: "CNAME coexistence conflict".into(),
                    severity: Severity::High,
                    subject: display_owner.clone(),
                    detail: "CNAME cannot coexist with other records at the same owner (RFC 1034)"
                        .into(),
                },
            });
        }
    }

    let total_records = records.len().to_string();
    let findings_summary = findings_summary_count(findings.len());
    let name_filter_lower = name_filter.as_deref().map(str::to_ascii_lowercase);

    let record_entries: Vec<Entry> = records
        .into_iter()
        .filter(|rec| {
            type_filter
                .as_deref()
                .is_none_or(|want| rec.rr_type.eq_ignore_ascii_case(want))
        })
        .filter(|rec| {
            name_filter_lower
                .as_deref()
                .is_none_or(|needle| rec.owner.to_ascii_lowercase().contains(needle))
        })
        .map(|rec| Entry {
            name: rec.owner,
            cells: vec![
                Cell::Text(rec.ttl),
                Cell::Text(rec.class),
                Cell::Text(rec.rr_type),
                Cell::Text(rec.data),
                Cell::Text(rec.notes.join("; ")),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Records",
        &["Owner", "TTL", "Class", "Type", "Data", "Notes"],
        record_entries,
    );
    let want_type = type_filter.as_deref();
    let want_name = name_filter_lower.as_deref();
    if let Some(section) = findings_section(
        "Audit findings",
        "Owner",
        findings
            .iter()
            .filter(|f| want_type.is_none_or(|want| f.rr_type.eq_ignore_ascii_case(want)))
            .filter(|f| {
                want_name
                    .is_none_or(|needle| f.finding.subject.to_ascii_lowercase().contains(needle))
            })
            .map(|f| &f.finding),
    ) {
        sections.push(section);
    }

    let origin_display = origin.as_deref().unwrap_or("");
    let ttl_display = default_ttl.as_deref().unwrap_or("");
    let types_summary = type_counts
        .iter()
        .map(|(t, n)| format!("{n} {t}"))
        .collect::<Vec<_>>()
        .join(", ");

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

    Ok(spec_layout
        .view(&title, source, "dns", "dns")
        .render(&overview, &sections))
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
    tok.eq_ignore_ascii_case("IN")
        || tok.eq_ignore_ascii_case("CH")
        || tok.eq_ignore_ascii_case("HS")
        || tok.eq_ignore_ascii_case("CS")
}

fn parse_bind_duration(tok: &str) -> Option<u64> {
    if tok.is_empty() {
        return None;
    }
    if tok.bytes().all(|b| b.is_ascii_digit()) {
        return tok.parse::<u64>().ok();
    }
    let mut total = 0u64;
    let mut acc: u64 = 0;
    let mut has_digits = false;
    let mut saw_unit = false;
    for b in tok.bytes() {
        if b.is_ascii_digit() {
            acc = acc.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
            has_digits = true;
        } else {
            if !has_digits {
                return None;
            }
            let mult = match b.to_ascii_lowercase() {
                b's' => 1,
                b'm' => 60,
                b'h' => 3_600,
                b'd' => 86_400,
                b'w' => 604_800,
                _ => return None,
            };
            total = total.checked_add(acc.checked_mul(mult)?)?;
            acc = 0;
            has_digits = false;
            saw_unit = true;
        }
    }
    if !saw_unit {
        return None;
    }
    if has_digits {
        total = total.checked_add(acc)?;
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
    if name == "." {
        return ".".into();
    }
    name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase()
}

fn join_txt_tokens(rdata: &[Token]) -> String {
    let all_quoted = rdata.iter().all(|t| t.quoted);
    let mut out = String::new();
    for (idx, t) in rdata.iter().enumerate() {
        if !all_quoted && idx > 0 {
            out.push(' ');
        }
        out.push_str(&t.text);
    }
    out
}

fn format_rdata_raw(rdata: &[Token]) -> String {
    let mut out = String::new();
    for (idx, t) in rdata.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        if t.quoted {
            out.push('"');
            out.push_str(&t.text);
            out.push('"');
        } else {
            out.push_str(&t.text);
        }
    }
    out
}

fn analyze_record(
    owner: &str,
    rr_type: &str,
    rdata: &[Token],
    soa_summary: &mut String,
    spf_count: &mut usize,
    findings: &mut Vec<DnsAuditFinding>,
) -> (String, Vec<String>) {
    let mut notes = Vec::new();
    if rr_type == "TXT" {
        let joined = join_txt_tokens(rdata);
        inspect_txt(owner, &joined, &mut notes, spf_count, findings);
        return (crate::util::truncate_within(&joined, 120), notes);
    }
    let raw_display = format_rdata_raw(rdata);

    match rr_type {
        "SOA" => {
            if rdata.len() != 7 {
                notes.push("Invalid SOA field count".into());
                findings.push(DnsAuditFinding {
                    rr_type: rr_type.into(),
                    finding: AuditFinding {
                        title: "Invalid SOA record".into(),
                        severity: Severity::High,
                        subject: owner.to_owned(),
                        detail: format!("SOA expects 7 fields, found {}", rdata.len()),
                    },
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
                    findings.push(DnsAuditFinding {
                        rr_type: rr_type.into(),
                        finding: AuditFinding {
                            title: "Invalid SOA timer".into(),
                            severity: Severity::High,
                            subject: owner.to_owned(),
                            detail: "SOA serial and timer fields must be numeric or BIND durations"
                                .into(),
                        },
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
                findings.push(DnsAuditFinding {
                    rr_type: rr_type.into(),
                    finding: AuditFinding {
                        title: "Invalid A record".into(),
                        severity: Severity::High,
                        subject: owner.to_owned(),
                        detail: format!("'{}' is not a valid IPv4 address", raw_display),
                    },
                });
            }
        }
        "AAAA" => {
            if rdata.len() != 1 || rdata[0].text.parse::<Ipv6Addr>().is_err() {
                notes.push("Invalid IPv6 address".into());
                findings.push(DnsAuditFinding {
                    rr_type: rr_type.into(),
                    finding: AuditFinding {
                        title: "Invalid AAAA record".into(),
                        severity: Severity::High,
                        subject: owner.to_owned(),
                        detail: format!("'{}' is not a valid IPv6 address", raw_display),
                    },
                });
            }
        }
        "MX" => {
            if rdata.len() != 2 || rdata[0].text.parse::<u16>().is_err() {
                notes.push("Invalid MX record".into());
                findings.push(DnsAuditFinding {
                    rr_type: rr_type.into(),
                    finding: AuditFinding {
                        title: "Invalid MX record".into(),
                        severity: Severity::High,
                        subject: owner.to_owned(),
                        detail: format!(
                            "MX expects '<priority> <exchange>', found '{raw_display}'"
                        ),
                    },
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
                findings.push(DnsAuditFinding {
                    rr_type: rr_type.into(),
                    finding: AuditFinding {
                        title: "Invalid SRV record".into(),
                        severity: Severity::High,
                        subject: owner.to_owned(),
                        detail: format!(
                            "SRV expects '<priority> <weight> <port> <target>', found '{raw_display}'"
                        ),
                    },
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
                findings.push(DnsAuditFinding {
                    rr_type: rr_type.into(),
                    finding: AuditFinding {
                        title: "Invalid CAA record".into(),
                        severity: Severity::High,
                        subject: owner.to_owned(),
                        detail: format!(
                            "CAA expects '<flags> <tag> <value>', found '{raw_display}'"
                        ),
                    },
                });
            } else {
                let flags = &rdata[0].text;
                let tag = &rdata[1].text;
                let val = &rdata[2].text;
                notes.push(format!("flags {flags}, tag {tag}: {val}"));
            }
        }
        _ => {}
    }

    (crate::util::truncate_within(&raw_display, 120), notes)
}

fn starts_with_ignore_ascii_case(haystack: &str, prefix: &str) -> bool {
    haystack
        .as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn inspect_txt(
    owner: &str,
    txt: &str,
    notes: &mut Vec<String>,
    spf_count: &mut usize,
    findings: &mut Vec<DnsAuditFinding>,
) {
    let trimmed = txt.trim();

    if trimmed.eq_ignore_ascii_case("v=spf1") || starts_with_ignore_ascii_case(trimmed, "v=spf1 ") {
        *spf_count += 1;
        let mut lookups = 0usize;
        let mut all_policy = None;
        for term in trimmed.split_whitespace().skip(1) {
            let (qual, clean) = match term.chars().next() {
                Some(q @ ('+' | '-' | '~' | '?')) => (q, &term[1..]),
                _ => ('+', term),
            };
            if clean.eq_ignore_ascii_case("all") {
                all_policy = Some(qual);
            } else if starts_with_ignore_ascii_case(clean, "include:")
                || clean.eq_ignore_ascii_case("a")
                || starts_with_ignore_ascii_case(clean, "a:")
                || starts_with_ignore_ascii_case(clean, "a/")
                || clean.eq_ignore_ascii_case("mx")
                || starts_with_ignore_ascii_case(clean, "mx:")
                || starts_with_ignore_ascii_case(clean, "mx/")
                || clean.eq_ignore_ascii_case("ptr")
                || starts_with_ignore_ascii_case(clean, "ptr:")
                || starts_with_ignore_ascii_case(clean, "exists:")
                || starts_with_ignore_ascii_case(term, "redirect=")
            {
                lookups += 1;
            }
        }
        notes.push(format!("SPF ({lookups} DNS lookups)"));
        if lookups > 10 {
            findings.push(DnsAuditFinding {
                rr_type: "TXT".into(),
                finding: AuditFinding {
                    title: "SPF lookup limit exceeded".into(),
                    severity: Severity::High,
                    subject: owner.to_owned(),
                    detail: format!("Exceeds 10 DNS lookup limit ({lookups} lookups, RFC 7208)"),
                },
            });
        }
        match all_policy {
            Some('+') => {
                notes.push("+all (Pass all)".into());
                findings.push(DnsAuditFinding {
                    rr_type: "TXT".into(),
                    finding: AuditFinding {
                        title: "Permissive SPF +all".into(),
                        severity: Severity::High,
                        subject: owner.to_owned(),
                        detail: "SPF '+all' permits any sender".into(),
                    },
                });
            }
            Some('~') => notes.push("~all (SoftFail)".into()),
            Some('-') => notes.push("-all (Fail)".into()),
            Some('?') => notes.push("?all (Neutral)".into()),
            _ => {}
        }
    } else if starts_with_ignore_ascii_case(trimmed, "v=dmarc1") {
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
                findings.push(DnsAuditFinding {
                    rr_type: "TXT".into(),
                    finding: AuditFinding {
                        title: "DMARC monitoring only".into(),
                        severity: Severity::Info,
                        subject: owner.to_owned(),
                        detail: "DMARC policy is p=none (no enforcement)".into(),
                    },
                });
            }
        } else {
            notes.push("DMARC".into());
        }
    } else if starts_with_ignore_ascii_case(trimmed, "v=dkim1") {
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

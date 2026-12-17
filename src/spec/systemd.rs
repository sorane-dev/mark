// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::config::{mask_secret_if_sensitive, parse_mask_attr};
use super::{MAX_SPEC_ROWS, Rendered, attribute, nonempty_attr, render_disclosure_view};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Severity {
    Info,
    Medium,
    High,
}

impl Severity {
    fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

struct Directive {
    section: String,
    key: String,
    value: String,
    notes: Vec<String>,
}

struct Finding {
    title: String,
    severity: Severity,
    section: String,
    detail: String,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let mask = parse_mask_attr(attrs)?;
    let section_filter = attribute(attrs, "section");
    let custom_title = nonempty_attr(attrs, "title");

    let logical = parse_unit_lines(source);
    let mut directives = Vec::new();
    let mut sections_seen = BTreeSet::new();
    let mut current_section: Option<String> = None;
    let mut description = String::new();
    let mut masked_count = 0usize;
    let mut findings = Vec::new();

    // Service hardening state across all [Service] directives.
    let mut has_service = false;
    let mut service_type = String::new();
    let mut service_user = String::new();
    let mut dynamic_user = false;
    let mut no_new_privileges = false;
    let mut protect_system = String::new();
    let mut private_tmp = false;
    let mut restart_policy = String::new();

    for (line_no, line) in logical {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let name = trimmed[1..trimmed.len() - 1].trim();
            if name.is_empty() || name.contains(['[', ']']) {
                return Err(format!(
                    "line {line_no}: invalid systemd section header '{trimmed}'"
                ));
            }
            sections_seen.insert(name.to_owned());
            if name == "Service" {
                has_service = true;
            }
            current_section = Some(name.to_owned());
            continue;
        }

        let sec = current_section.as_deref().ok_or_else(|| {
            format!("line {line_no}: directive '{trimmed}' appears before any [Section]")
        })?;

        let (raw_key, raw_val) = trimmed.split_once('=').ok_or_else(|| {
            format!("line {line_no}: expected 'Key=Value' directive, found '{trimmed}'")
        })?;
        let key = raw_key.trim();
        if key.is_empty()
            || !key
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
        {
            return Err(format!("line {line_no}: invalid systemd key '{key}'"));
        }
        if directives.len() >= MAX_SPEC_ROWS {
            return Err("systemd unit exceeds 1024 directives".into());
        }

        let val_trimmed = raw_val.trim();
        let mut shown_val = val_trimmed.to_owned();
        let mut notes = Vec::new();

        if sec == "Unit" && key == "Description" && description.is_empty() {
            description = val_trimmed.to_owned();
        }

        if key == "Environment" {
            let (masked_env, any_secret) =
                mask_environment_assignments(val_trimmed, mask, &mut masked_count);
            shown_val = masked_env;
            if any_secret {
                notes.push("sensitive value".into());
                findings.push(Finding {
                    title: "Inline secret in Environment=".into(),
                    severity: Severity::Medium,
                    section: sec.to_owned(),
                    detail:
                        "Inline secret in Environment=; consider LoadCredential or EnvironmentFile"
                            .into(),
                });
            }
        } else {
            let (masked_scalar, was_masked) = mask_secret_if_sensitive(key, val_trimmed, mask);
            if was_masked {
                masked_count += 1;
                shown_val = masked_scalar;
                notes.push("sensitive key".into());
            }
        }

        if sec == "Service" {
            match key {
                "Type" => service_type = val_trimmed.to_owned(),
                "User" => service_user = val_trimmed.to_owned(),
                "DynamicUser" => dynamic_user = is_systemd_truthy(val_trimmed),
                "NoNewPrivileges" => no_new_privileges = is_systemd_truthy(val_trimmed),
                "ProtectSystem" => protect_system = val_trimmed.to_ascii_lowercase(),
                "PrivateTmp" => private_tmp = is_systemd_truthy(val_trimmed),
                "Restart" => restart_policy = val_trimmed.to_ascii_lowercase(),
                "ExecStart" => {
                    let stripped = val_trimmed.trim_start_matches(['-', '@', '+', '!', ':']);
                    if let Some(first_tok) = split_quoted_tokens(stripped).into_iter().next() {
                        let cmd = first_tok
                            .unquoted
                            .trim_start_matches(['-', '@', '+', '!', ':']);
                        if !cmd.is_empty() && !cmd.starts_with('/') {
                            notes.push("relative ExecStart".into());
                            findings.push(Finding {
                                title: "Non-absolute ExecStart".into(),
                                severity: Severity::High,
                                section: "Service".into(),
                                detail: format!(
                                    "ExecStart must use an absolute executable path, found '{cmd}'"
                                ),
                            });
                        }
                    }
                }
                _ => {}
            }
        }

        directives.push(Directive {
            section: sec.to_owned(),
            key: key.to_owned(),
            value: crate::util::truncate_within(&shown_val, 140),
            notes,
        });
    }

    if sections_seen.is_empty() || directives.is_empty() {
        return Err("expected a systemd unit with at least one section and directive".into());
    }

    if has_service {
        if !dynamic_user
            && (service_user.is_empty()
                || service_user.eq_ignore_ascii_case("root")
                || service_user == "0")
        {
            findings.push(Finding {
                title: "Service runs as root".into(),
                severity: Severity::High,
                section: "Service".into(),
                detail: "Set a dedicated User= or DynamicUser=yes instead of running as root"
                    .into(),
            });
        }
        if !no_new_privileges {
            findings.push(Finding {
                title: "Missing NoNewPrivileges=true".into(),
                severity: Severity::Medium,
                section: "Service".into(),
                detail:
                    "Missing NoNewPrivileges=true allows privilege escalation via setuid/file caps"
                        .into(),
            });
        }
        if !matches!(protect_system.as_str(), "strict" | "full") {
            findings.push(Finding {
                title: "ProtectSystem not hardened".into(),
                severity: Severity::Medium,
                section: "Service".into(),
                detail: "ProtectSystem is not set to strict or full".into(),
            });
        }
        if !private_tmp {
            findings.push(Finding {
                title: "Missing PrivateTmp=true".into(),
                severity: Severity::Info,
                section: "Service".into(),
                detail: "Missing PrivateTmp=true shares /tmp and /var/tmp with the host".into(),
            });
        }
        if (restart_policy.is_empty() || restart_policy == "no")
            && !service_type.eq_ignore_ascii_case("oneshot")
        {
            findings.push(Finding {
                title: "No automatic Restart policy".into(),
                severity: Severity::Info,
                section: "Service".into(),
                detail: "No automatic Restart policy configured".into(),
            });
        }
    }

    let unit_type = infer_unit_type(&sections_seen);
    let directive_entries: Vec<Entry> = directives
        .iter()
        .filter(|d| {
            section_filter
                .as_deref()
                .is_none_or(|want| d.section.eq_ignore_ascii_case(want))
        })
        .map(|d| Entry {
            name: d.key.clone(),
            cells: vec![
                Cell::Text(d.section.clone()),
                Cell::Text(d.value.clone()),
                Cell::Text(d.notes.join("; ")),
            ],
        })
        .collect();

    let finding_entries: Vec<Entry> = findings
        .iter()
        .filter(|f| {
            section_filter
                .as_deref()
                .is_none_or(|want| f.section.eq_ignore_ascii_case(want))
        })
        .map(|f| Entry {
            name: f.title.clone(),
            cells: vec![
                Cell::Text(f.severity.label().into()),
                Cell::Text(f.section.clone()),
                Cell::Text(f.detail.clone()),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    if !directive_entries.is_empty() {
        sections.push(Section {
            title: "Directives".into(),
            columns: vec![
                "Key".into(),
                "Section".into(),
                "Value".into(),
                "Notes".into(),
            ],
            entries: directive_entries,
        });
    }
    if !finding_entries.is_empty() {
        sections.push(Section {
            title: "Hardening findings".into(),
            columns: vec![
                "Finding".into(),
                "Severity".into(),
                "Section".into(),
                "Detail".into(),
            ],
            entries: finding_entries,
        });
    }

    let title = custom_title.unwrap_or_else(|| {
        if description.is_empty() {
            "systemd unit".into()
        } else {
            description.clone()
        }
    });
    let user_display = if dynamic_user {
        "DynamicUser"
    } else if !service_user.is_empty() {
        service_user.as_str()
    } else if has_service {
        "(root)"
    } else {
        ""
    };
    let sections_list = sections_seen.into_iter().collect::<Vec<_>>().join(", ");
    let directives_count = directives.len().to_string();
    let findings_summary = if findings.is_empty() {
        String::new()
    } else {
        format!("{} issues", findings.len())
    };
    let masked_summary = if masked_count > 0 {
        format!("{masked_count} secret values")
    } else {
        String::new()
    };

    let overview = [
        ("Type", unit_type),
        ("Description", description.as_str()),
        ("User", user_display),
        ("Sections", sections_list.as_str()),
        ("Directives", directives_count.as_str()),
        ("Findings", findings_summary.as_str()),
        ("Masked", masked_summary.as_str()),
    ];

    Ok(render_disclosure_view(
        layout,
        &RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang: "systemd",
            source_label: source_label_for_lang("systemd"),
            include_source,
        },
        &overview,
        &sections,
    ))
}

fn parse_unit_lines(source: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut cur_line = 0usize;
    let mut buf = String::new();

    for (idx, raw) in source.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = line.trim();
        if trimmed.starts_with(['#', ';']) {
            continue;
        }
        if buf.is_empty() {
            if trimmed.is_empty() {
                continue;
            }
            cur_line = line_no;
        }
        let without_cr = line.trim_end();
        if let Some(before_slash) = without_cr.strip_suffix('\\') {
            buf.push_str(before_slash);
            buf.push(' ');
        } else {
            buf.push_str(without_cr);
            out.push((cur_line, std::mem::take(&mut buf)));
        }
    }
    if !buf.is_empty() {
        out.push((cur_line, buf));
    }
    out
}

fn infer_unit_type(sections: &BTreeSet<String>) -> &'static str {
    for (sec, kind) in [
        ("Service", "service"),
        ("Timer", "timer"),
        ("Socket", "socket"),
        ("Mount", "mount"),
        ("Path", "path"),
        ("Target", "target"),
    ] {
        if sections.contains(sec) {
            return kind;
        }
    }
    "unit"
}

fn is_systemd_truthy(val: &str) -> bool {
    matches!(
        val.trim().to_ascii_lowercase().as_str(),
        "yes" | "true" | "1" | "on"
    )
}

struct EnvToken {
    raw: String,
    unquoted: String,
    outer_quote: Option<char>,
}

fn mask_environment_assignments(raw: &str, mask: bool, masked_count: &mut usize) -> (String, bool) {
    let tokens = split_quoted_tokens(raw);
    if tokens.is_empty() {
        return (raw.to_owned(), false);
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut any_secret = false;
    for tok in tokens {
        if let Some((k, v)) = tok.unquoted.split_once('=') {
            let (masked_v, sensitive) = mask_secret_if_sensitive(k.trim(), v.trim(), true);
            if sensitive {
                any_secret = true;
                if mask {
                    *masked_count += 1;
                    match tok.outer_quote {
                        Some(q) => out.push(format!("{q}{k}={masked_v}{q}")),
                        None => out.push(format!("{k}={masked_v}")),
                    }
                } else {
                    out.push(tok.raw);
                }
            } else {
                out.push(tok.raw);
            }
        } else {
            out.push(tok.raw);
        }
    }
    (out.join(" "), any_secret)
}

fn split_quoted_tokens(input: &str) -> Vec<EnvToken> {
    let mut out = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        let mut raw = String::new();
        let mut unquoted = String::new();
        let mut quote: Option<char> = None;
        let outer_quote = if (ch == '"' || ch == '\'') && chars.clone().nth(1).is_some() {
            Some(ch)
        } else {
            None
        };
        let mut first = true;
        let mut ended_with_outer_quote = false;
        while let Some(&c) = chars.peek() {
            if quote.is_none() && c.is_whitespace() {
                break;
            }
            chars.next();
            raw.push(c);
            match quote {
                Some(q) if c == q => {
                    quote = None;
                    if !first && chars.peek().is_none_or(|n| n.is_whitespace()) {
                        ended_with_outer_quote = true;
                    }
                }
                Some('"') if c == '\\' => {
                    if let Some(esc) = chars.next() {
                        raw.push(esc);
                        unquoted.push(esc);
                    }
                }
                Some(_) => unquoted.push(c),
                None if c == '"' || c == '\'' => {
                    quote = Some(c);
                }
                None if c == '\\' => {
                    if let Some(esc) = chars.next() {
                        raw.push(esc);
                        unquoted.push(esc);
                    }
                }
                None => unquoted.push(c),
            }
            first = false;
        }
        out.push(EnvToken {
            raw,
            unquoted,
            outer_quote: if ended_with_outer_quote {
                outer_quote
            } else {
                None
            },
        });
    }
    out
}

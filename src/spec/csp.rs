// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::{MAX_SPEC_ROWS, Rendered, attribute, nonempty_attr, render_disclosure_view};

const MAX_CSP_TOKENS: usize = 4_096;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Risk {
    Ok,
    Info,
    Medium,
    High,
}

impl Risk {
    fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Info => "Info",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    fn raise(&mut self, other: Self) {
        if other > *self {
            *self = other;
        }
    }
}

struct ParsedDirective {
    name: String,
    values: Vec<String>,
    duplicate: bool,
}

struct Finding {
    title: String,
    severity: Risk,
    directive: String,
    detail: String,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let directive_filter = attribute(attrs, "directive");
    let custom_title = nonempty_attr(attrs, "title");

    for ch in source.chars() {
        if ch.is_control() && !matches!(ch, '\r' | '\n' | '\t') {
            return Err("CSP input contains unsupported control characters".into());
        }
    }

    let cleaned_lines: Vec<&str> = source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    let combined = cleaned_lines.join(" ");
    let trimmed = combined.trim();
    if trimmed.is_empty() {
        return Err("expected a Content-Security-Policy header or directive list".into());
    }

    let (report_only, policy_body) = strip_header_prefix(trimmed);
    let mut parsed_directives = Vec::new();
    let mut total_tokens = 0usize;

    for raw_policy in policy_body.split(',') {
        let policy = raw_policy.trim();
        if policy.is_empty() {
            continue;
        }
        let mut seen_names = BTreeSet::new();
        for raw_seg in policy.split(';') {
            let seg = raw_seg.trim();
            if seg.is_empty() {
                continue;
            }
            if parsed_directives.len() >= MAX_SPEC_ROWS {
                return Err("CSP policy exceeds 1024 directives".into());
            }
            let mut tokens = seg.split_whitespace();
            let raw_name = tokens.next().unwrap_or_default();
            if raw_name.is_empty()
                || !raw_name
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
            {
                return Err(format!("invalid CSP directive name '{raw_name}'"));
            }
            let name = raw_name.to_ascii_lowercase();
            let values: Vec<String> = tokens.map(str::to_owned).collect();
            total_tokens += 1 + values.len();
            if total_tokens > MAX_CSP_TOKENS {
                return Err("CSP policy exceeds 4096 tokens".into());
            }
            let duplicate = !seen_names.insert(name.clone());
            parsed_directives.push(ParsedDirective {
                name,
                values,
                duplicate,
            });
        }
    }

    if parsed_directives.is_empty() {
        return Err("CSP policy contains no directives".into());
    }

    let mut findings = Vec::new();
    let mut directive_entries = Vec::new();

    // Precompute policy-level facts from effective (first) directives.
    let mut effective_values: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for dir in &parsed_directives {
        effective_values
            .entry(dir.name.clone())
            .or_insert_with(|| dir.values.clone());
    }

    for dir in &parsed_directives {
        let category = directive_category(&dir.name);
        let (risk, notes) = analyze_directive(dir, report_only, category, &mut findings);
        if let Some(ref want) = directive_filter
            && !dir.name.eq_ignore_ascii_case(want)
        {
            continue;
        }
        let sources_text = if dir.values.is_empty() {
            "(none)".to_owned()
        } else {
            dir.values.join(" ")
        };
        directive_entries.push(Entry {
            name: dir.name.clone(),
            cells: vec![
                Cell::Text(category.into()),
                Cell::Text(sources_text),
                Cell::Text(risk.label().into()),
                Cell::Text(notes.join("; ")),
            ],
        });
    }

    // Policy-level missing directives.
    if !effective_values.contains_key("default-src") {
        findings.push(Finding {
            title: "Missing default-src".into(),
            severity: Risk::Medium,
            directive: "default-src".into(),
            detail: "Uncovered fetch directives have no fallback restriction".into(),
        });
    }
    let default_is_none = effective_values
        .get("default-src")
        .is_some_and(|vals| vals.len() == 1 && vals[0].eq_ignore_ascii_case("'none'"));
    if !effective_values.contains_key("object-src") && !default_is_none {
        findings.push(Finding {
            title: "Missing object-src".into(),
            severity: Risk::Medium,
            directive: "object-src".into(),
            detail: "Consider setting object-src 'none' to block legacy plugin embeds".into(),
        });
    }
    if !effective_values.contains_key("base-uri") {
        findings.push(Finding {
            title: "Missing base-uri".into(),
            severity: Risk::Medium,
            directive: "base-uri".into(),
            detail: "Consider setting base-uri 'self' or 'none' to block base tag injection".into(),
        });
    }
    if !effective_values.contains_key("frame-ancestors") {
        findings.push(Finding {
            title: "Missing frame-ancestors".into(),
            severity: Risk::Info,
            directive: "frame-ancestors".into(),
            detail: "No CSP clickjacking protection via frame-ancestors".into(),
        });
    }

    let finding_entries: Vec<Entry> = findings
        .iter()
        .filter(|f| {
            directive_filter
                .as_deref()
                .is_none_or(|want| f.directive.eq_ignore_ascii_case(want))
        })
        .map(|f| Entry {
            name: f.title.clone(),
            cells: vec![
                Cell::Text(f.severity.label().into()),
                Cell::Text(f.directive.clone()),
                Cell::Text(f.detail.clone()),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    if !directive_entries.is_empty() {
        sections.push(Section {
            title: "Directives".into(),
            columns: vec![
                "Directive".into(),
                "Category".into(),
                "Sources".into(),
                "Risk".into(),
                "Notes".into(),
            ],
            entries: directive_entries,
        });
    }
    if !finding_entries.is_empty() {
        sections.push(Section {
            title: "Findings".into(),
            columns: vec![
                "Finding".into(),
                "Severity".into(),
                "Directive".into(),
                "Detail".into(),
            ],
            entries: finding_entries,
        });
    }

    let high_count = findings.iter().filter(|f| f.severity == Risk::High).count();
    let med_count = findings
        .iter()
        .filter(|f| f.severity == Risk::Medium)
        .count();
    let info_count = findings.iter().filter(|f| f.severity == Risk::Info).count();
    let findings_summary = if high_count + med_count + info_count == 0 {
        "No high-risk issues".into()
    } else {
        let mut parts = Vec::new();
        if high_count > 0 {
            parts.push(format!("{high_count} high"));
        }
        if med_count > 0 {
            parts.push(format!("{med_count} medium"));
        }
        if info_count > 0 {
            parts.push(format!("{info_count} info"));
        }
        parts.join(", ")
    };

    let title = custom_title.unwrap_or_else(|| {
        if report_only {
            "Content Security Policy (Report-Only)".into()
        } else {
            "Content Security Policy".into()
        }
    });
    let mode_str = if report_only {
        "Report-Only"
    } else {
        "Enforce"
    };
    let dir_count_str = parsed_directives.len().to_string();

    let overview = [
        ("Mode", mode_str),
        ("Directives", dir_count_str.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    Ok(render_disclosure_view(
        layout,
        &RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang: "csp",
            source_label: source_label_for_lang("csp"),
            include_source,
        },
        &overview,
        &sections,
    ))
}

fn strip_header_prefix(input: &str) -> (bool, &str) {
    let lower = input.to_ascii_lowercase();
    for (prefix, report_only) in [
        ("content-security-policy-report-only:", true),
        ("content-security-policy:", false),
    ] {
        if lower.starts_with(prefix) {
            return (report_only, input[prefix.len()..].trim());
        }
    }
    (false, input)
}

fn directive_category(name: &str) -> &'static str {
    match name {
        "default-src" | "script-src" | "script-src-elem" | "script-src-attr" | "style-src"
        | "style-src-elem" | "style-src-attr" | "img-src" | "connect-src" | "font-src"
        | "object-src" | "media-src" | "frame-src" | "child-src" | "worker-src"
        | "manifest-src" | "prefetch-src" | "fenced-frame-src" => "Fetch",
        "base-uri" | "sandbox" => "Document",
        "form-action" | "frame-ancestors" | "navigate-to" => "Navigation",
        "report-uri" | "report-to" => "Reporting",
        "upgrade-insecure-requests"
        | "block-all-mixed-content"
        | "require-trusted-types-for"
        | "trusted-types" => "Other",
        _ => "Unknown",
    }
}

fn is_unquoted_keyword(token: &str) -> bool {
    matches!(
        token.to_ascii_lowercase().as_str(),
        "self"
            | "none"
            | "unsafe-inline"
            | "unsafe-eval"
            | "strict-dynamic"
            | "unsafe-hashes"
            | "report-sample"
            | "wasm-unsafe-eval"
    )
}

fn has_nonce_hash_or_strict_dynamic(values: &[String]) -> bool {
    values.iter().any(|v| {
        let lower = v.to_ascii_lowercase();
        lower == "'strict-dynamic'"
            || ["'nonce-", "'sha256-", "'sha384-", "'sha512-"]
                .iter()
                .any(|prefix| {
                    lower
                        .strip_prefix(prefix)
                        .and_then(|rest| rest.strip_suffix('\''))
                        .is_some_and(|payload| !payload.is_empty())
                })
    })
}

fn analyze_directive(
    dir: &ParsedDirective,
    report_only: bool,
    category: &str,
    findings: &mut Vec<Finding>,
) -> (Risk, Vec<String>) {
    let mut risk = Risk::Ok;
    let mut notes = Vec::new();
    let mut push = |sev: Risk, title: &str, detail: String, findings: &mut Vec<Finding>| {
        risk.raise(sev);
        notes.push(detail.clone());
        findings.push(Finding {
            title: title.into(),
            severity: sev,
            directive: dir.name.clone(),
            detail,
        });
    };

    if dir.duplicate {
        push(
            Risk::Medium,
            "Duplicate directive",
            "Duplicate directive is ignored by browsers (W3C CSP3)".into(),
            findings,
        );
    }
    if category == "Unknown" {
        push(
            Risk::Medium,
            "Unknown directive",
            format!("Unrecognized directive '{}'", dir.name),
            findings,
        );
    }

    if dir.name == "report-uri" {
        push(
            Risk::Info,
            "Deprecated report-uri",
            "Deprecated; prefer report-to".into(),
            findings,
        );
    }
    if dir.name == "block-all-mixed-content" {
        push(
            Risk::Info,
            "Deprecated directive",
            "Deprecated; superseded by upgrade-insecure-requests".into(),
            findings,
        );
    }
    if dir.name == "frame-ancestors" && report_only {
        push(
            Risk::Medium,
            "Ignored in Report-Only",
            "frame-ancestors is ignored in Report-Only headers".into(),
            findings,
        );
    }

    let is_high_impact_fetch = matches!(
        dir.name.as_str(),
        "script-src" | "script-src-elem" | "object-src" | "base-uri" | "default-src"
    );
    let is_style = matches!(
        dir.name.as_str(),
        "style-src" | "style-src-elem" | "style-src-attr"
    );
    let nonce_or_hash = has_nonce_hash_or_strict_dynamic(&dir.values);

    for tok in &dir.values {
        let lower = tok.to_ascii_lowercase();
        if is_unquoted_keyword(tok) {
            push(
                Risk::High,
                "Unquoted keyword",
                format!("Unquoted keyword '{tok}' is treated as a hostname"),
                findings,
            );
            continue;
        }

        if lower == "'unsafe-inline'" {
            if matches!(
                dir.name.as_str(),
                "script-src" | "script-src-elem" | "default-src"
            ) {
                if nonce_or_hash {
                    push(
                        Risk::Info,
                        "'unsafe-inline' ignored",
                        "'unsafe-inline' ignored due to nonce/hash/strict-dynamic".into(),
                        findings,
                    );
                } else {
                    push(
                        Risk::High,
                        "Unsafe inline scripts",
                        "'unsafe-inline' allows inline script execution".into(),
                        findings,
                    );
                }
            } else if dir.name == "script-src-attr" {
                push(
                    Risk::High,
                    "Unsafe inline scripts",
                    "'unsafe-inline' allows inline script event handlers".into(),
                    findings,
                );
            } else if is_style {
                push(
                    Risk::Medium,
                    "Unsafe inline styles",
                    "'unsafe-inline' permits inline CSS".into(),
                    findings,
                );
            }
        } else if lower == "'unsafe-eval'"
            && matches!(dir.name.as_str(), "script-src" | "default-src")
        {
            push(
                Risk::High,
                "Unsafe eval",
                "'unsafe-eval' permits dynamic code evaluation (eval/Function)".into(),
                findings,
            );
        } else if tok == "*"
            || lower == "http:"
            || (is_high_impact_fetch && matches!(lower.as_str(), "data:" | "blob:" | "filesystem:"))
        {
            if is_high_impact_fetch {
                push(
                    Risk::High,
                    "Overbroad source expression",
                    format!("Permissive source '{tok}' weakens execution boundaries"),
                    findings,
                );
            } else if matches!(category, "Fetch" | "Navigation") && (tok == "*" || lower == "http:")
            {
                push(
                    Risk::Medium,
                    "Broad fetch source",
                    format!("Permissive source '{tok}' allows wildcard or plaintext HTTP"),
                    findings,
                );
            }
        } else if lower.starts_with("http://") {
            let sev = if is_high_impact_fetch {
                Risk::High
            } else {
                Risk::Medium
            };
            push(
                sev,
                "Plaintext HTTP source",
                format!("Unencrypted HTTP origin '{tok}'"),
                findings,
            );
        }
    }

    (risk, notes)
}

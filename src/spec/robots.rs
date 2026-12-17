// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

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

struct RuleRow {
    agent: String,
    directive: String,
    value: String,
    notes: Vec<String>,
}

struct SitemapRow {
    url: String,
    scheme: String,
    notes: Vec<String>,
}

struct Finding {
    title: String,
    severity: Severity,
    scope: String,
    detail: String,
}

struct AgentGroup {
    agents: Vec<String>,
    has_disallow_root: bool,
    has_allow: bool,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let agent_filter = attribute(attrs, "agent");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "robots.txt".into());

    let mut rules = Vec::new();
    let mut sitemaps = Vec::new();
    let mut findings = Vec::new();
    let mut seen_agents_prev = BTreeSet::new();
    let mut all_agents = BTreeSet::new();
    let mut current_group: Option<AgentGroup> = None;
    let mut in_agent_header = false;
    let mut directive_count = 0usize;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let line_no_comment = strip_robots_comment(raw_line).trim();
        if line_no_comment.is_empty() {
            // RFC 9309 §2.2.1 permits blank/comment lines between consecutive User-agent lines.
            continue;
        }
        if directive_count >= MAX_SPEC_ROWS {
            return Err("robots.txt exceeds 1024 directives".into());
        }
        directive_count += 1;

        let (raw_field, raw_val) = line_no_comment.split_once(':').ok_or_else(|| {
            format!(
                "line {line_no}: expected 'Field: Value' in robots.txt, found '{line_no_comment}'"
            )
        })?;
        let field = raw_field.trim();
        let val = raw_val.trim();
        if field.is_empty() {
            return Err(format!("line {line_no}: empty directive field name"));
        }

        let field_lower = field.to_ascii_lowercase();
        match field_lower.as_str() {
            "user-agent" => {
                if val.is_empty() {
                    return Err(format!("line {line_no}: User-agent value cannot be empty"));
                }
                let lower_agent = val.to_ascii_lowercase();
                if !in_agent_header {
                    if let Some(prev) = current_group.take() {
                        finalize_group(&prev, &mut findings);
                        for ag in prev.agents {
                            seen_agents_prev.insert(ag.to_ascii_lowercase());
                        }
                    }
                    current_group = Some(AgentGroup {
                        agents: Vec::new(),
                        has_disallow_root: false,
                        has_allow: false,
                    });
                    in_agent_header = true;
                }
                if seen_agents_prev.contains(&lower_agent) {
                    findings.push(Finding {
                        title: "Duplicate User-agent group".into(),
                        severity: Severity::Medium,
                        scope: val.to_owned(),
                        detail: format!("Duplicate User-agent group for '{val}'"),
                    });
                }
                all_agents.insert(lower_agent);
                if let Some(ref mut grp) = current_group
                    && !grp.agents.iter().any(|a| a.eq_ignore_ascii_case(val))
                {
                    grp.agents.push(val.to_owned());
                }
            }
            "sitemap" => {
                in_agent_header = false;
                let mut notes = Vec::new();
                let lower_url = val.to_ascii_lowercase();
                let scheme = if lower_url.starts_with("https://") {
                    "https"
                } else if lower_url.starts_with("http://") {
                    notes.push("plaintext HTTP".into());
                    findings.push(Finding {
                        title: "Plaintext Sitemap URL".into(),
                        severity: Severity::Info,
                        scope: "Sitemap".into(),
                        detail: format!("Sitemap URL '{val}' uses plaintext HTTP"),
                    });
                    "http"
                } else {
                    notes.push("relative/invalid URL".into());
                    findings.push(Finding {
                        title: "Non-absolute Sitemap URL".into(),
                        severity: Severity::High,
                        scope: "Sitemap".into(),
                        detail: format!(
                            "Sitemap URL '{val}' must be absolute (https:// or http://)"
                        ),
                    });
                    "invalid"
                };
                sitemaps.push(SitemapRow {
                    url: val.to_owned(),
                    scheme: scheme.into(),
                    notes,
                });
            }
            "disallow" | "allow" => {
                in_agent_header = false;
                let is_allow = field_lower == "allow";
                let mut notes = Vec::new();
                if !val.is_empty() && !val.starts_with(['/', '*']) {
                    notes.push("missing leading '/'".into());
                    let scope = current_group
                        .as_ref()
                        .map_or_else(|| "(none)".into(), |g| g.agents.join(", "));
                    findings.push(Finding {
                        title: "Malformed robots path".into(),
                        severity: Severity::Medium,
                        scope,
                        detail: format!("Path '{val}' in {field} should start with '/'"),
                    });
                }

                if let Some(ref mut grp) = current_group {
                    if is_allow && !val.is_empty() {
                        grp.has_allow = true;
                    }
                    if !is_allow && val == "/" {
                        grp.has_disallow_root = true;
                        notes.push("blocks entire site".into());
                    }
                    let agents_joined = grp.agents.join(", ");
                    rules.push(RuleRow {
                        agent: agents_joined,
                        directive: if is_allow { "Allow" } else { "Disallow" }.into(),
                        value: if val.is_empty() {
                            if is_allow {
                                "(empty — no effect)"
                            } else {
                                "(empty — allow all)"
                            }
                            .into()
                        } else {
                            val.to_owned()
                        },
                        notes,
                    });
                } else {
                    notes.push("no User-agent".into());
                    findings.push(Finding {
                        title: "Orphan rule".into(),
                        severity: Severity::High,
                        scope: "(before User-agent)".into(),
                        detail: format!(
                            "Rule '{field}: {val}' appears before any User-agent directive"
                        ),
                    });
                    rules.push(RuleRow {
                        agent: "(none)".into(),
                        directive: if is_allow { "Allow" } else { "Disallow" }.into(),
                        value: val.to_owned(),
                        notes,
                    });
                }
            }
            "crawl-delay" => {
                in_agent_header = false;
                let mut notes = Vec::new();
                let valid_delay = val.parse::<f64>().is_ok_and(|n| n.is_finite() && n >= 0.0);
                let agent_scope = current_group
                    .as_ref()
                    .map_or_else(|| "(none)".into(), |g| g.agents.join(", "));
                if current_group.is_none() {
                    findings.push(Finding {
                        title: "Orphan Crawl-delay".into(),
                        severity: Severity::High,
                        scope: "(before User-agent)".into(),
                        detail: format!(
                            "Rule 'Crawl-delay: {val}' appears before any User-agent directive"
                        ),
                    });
                } else if !valid_delay {
                    notes.push("invalid numeric delay".into());
                    findings.push(Finding {
                        title: "Invalid Crawl-delay".into(),
                        severity: Severity::High,
                        scope: agent_scope.clone(),
                        detail: format!("Crawl-delay '{val}' must be a non-negative number"),
                    });
                } else {
                    notes.push("non-standard (ignored by Googlebot)".into());
                    findings.push(Finding {
                        title: "Crawl-delay is non-standard".into(),
                        severity: Severity::Info,
                        scope: agent_scope.clone(),
                        detail: "Crawl-delay is non-standard (ignored by Googlebot)".into(),
                    });
                }
                rules.push(RuleRow {
                    agent: agent_scope,
                    directive: "Crawl-delay".into(),
                    value: val.to_owned(),
                    notes,
                });
            }
            _ => {
                in_agent_header = false;
                let agent_scope = current_group
                    .as_ref()
                    .map_or_else(|| "(global)".into(), |g| g.agents.join(", "));
                rules.push(RuleRow {
                    agent: agent_scope,
                    directive: field.to_owned(),
                    value: val.to_owned(),
                    notes: vec!["non-standard directive".into()],
                });
            }
        }
    }

    if let Some(prev) = current_group {
        finalize_group(&prev, &mut findings);
    }

    if directive_count == 0 {
        return Err("expected at least one robots.txt directive".into());
    }

    let rule_entries: Vec<Entry> = rules
        .iter()
        .filter(|r| {
            agent_filter.as_deref().is_none_or(|want| {
                let needle = want.to_ascii_lowercase();
                r.agent
                    .split(',')
                    .any(|part| part.trim().to_ascii_lowercase() == needle)
            })
        })
        .map(|r| Entry {
            name: r.agent.clone(),
            cells: vec![
                Cell::Text(r.directive.clone()),
                Cell::Text(r.value.clone()),
                Cell::Text(r.notes.join("; ")),
            ],
        })
        .collect();

    let sitemap_entries: Vec<Entry> = sitemaps
        .iter()
        .map(|s| Entry {
            name: s.url.clone(),
            cells: vec![Cell::Text(s.scheme.clone()), Cell::Text(s.notes.join("; "))],
        })
        .collect();

    let finding_entries: Vec<Entry> = findings
        .iter()
        .map(|f| Entry {
            name: f.title.clone(),
            cells: vec![
                Cell::Text(f.severity.label().into()),
                Cell::Text(f.scope.clone()),
                Cell::Text(f.detail.clone()),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    if !rule_entries.is_empty() {
        sections.push(Section {
            title: "Rules".into(),
            columns: vec![
                "User-agent".into(),
                "Directive".into(),
                "Value".into(),
                "Notes".into(),
            ],
            entries: rule_entries,
        });
    }
    if !sitemap_entries.is_empty() {
        sections.push(Section {
            title: "Sitemaps".into(),
            columns: vec!["Sitemap".into(), "Scheme".into(), "Notes".into()],
            entries: sitemap_entries,
        });
    }
    if !finding_entries.is_empty() {
        sections.push(Section {
            title: "Audit findings".into(),
            columns: vec![
                "Finding".into(),
                "Severity".into(),
                "Scope".into(),
                "Detail".into(),
            ],
            entries: finding_entries,
        });
    }

    let agents_cnt = all_agents.len().to_string();
    let rules_cnt = rules.len().to_string();
    let sitemaps_cnt = sitemaps.len().to_string();
    let findings_summary = if findings.is_empty() {
        String::new()
    } else {
        format!("{} issues", findings.len())
    };

    let overview = [
        ("Agents", agents_cnt.as_str()),
        ("Rules", rules_cnt.as_str()),
        ("Sitemaps", sitemaps_cnt.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    Ok(render_disclosure_view(
        layout,
        &RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang: "robots",
            source_label: source_label_for_lang("robots"),
            include_source,
        },
        &overview,
        &sections,
    ))
}

fn strip_robots_comment(line: &str) -> &str {
    match line.find('#') {
        Some(idx) => &line[..idx],
        None => line,
    }
}

fn finalize_group(grp: &AgentGroup, findings: &mut Vec<Finding>) {
    if grp.has_disallow_root && !grp.has_allow && grp.agents.iter().any(|a| a.trim() == "*") {
        findings.push(Finding {
            title: "Blocks all crawlers".into(),
            severity: Severity::Medium,
            scope: "*".into(),
            detail: "Blocks all crawlers from the entire site (Disallow: /)".into(),
        });
    }
}

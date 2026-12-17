// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;

use roxmltree::Node;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};
use crate::fence::parse_xml;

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

struct Finding {
    title: String,
    severity: Severity,
    location: String,
    detail: String,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let host_filter = attribute(attrs, "host");
    let custom_title = nonempty_attr(attrs, "title");
    let limit = match attribute(attrs, "limit") {
        Some(raw) => {
            let n: usize = raw
                .trim()
                .parse()
                .map_err(|_| format!("invalid sitemap limit '{raw}'"))?;
            if !(1..=500).contains(&n) {
                return Err("expected sitemap limit between 1 and 500".into());
            }
            n
        }
        None => 100,
    };

    let doc = parse_xml(source, 65_536).map_err(|error| format!("invalid XML sitemap: {error}"))?;
    let root = doc.root_element();
    let root_name = root.tag_name().name();
    let (is_index, child_tag) = match root_name {
        "urlset" => (false, "url"),
        "sitemapindex" => (true, "sitemap"),
        other => {
            return Err(format!(
                "expected <urlset> or <sitemapindex> root element, found <{other}>"
            ));
        }
    };

    let mut total_entries = 0usize;
    let mut total_findings = 0usize;
    let mut hosts = BTreeSet::new();
    let mut seen_locs = BTreeSet::new();
    let mut findings = Vec::new();
    let mut row_entries = Vec::new();
    let push_finding = |findings: &mut Vec<Finding>, total: &mut usize, finding: Finding| {
        *total += 1;
        if findings.len() < MAX_SPEC_ROWS {
            findings.push(finding);
        }
    };

    for node in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == child_tag)
    {
        if total_entries >= MAX_SPEC_ROWS {
            return Err("XML sitemap exceeds 1024 entries".into());
        }
        total_entries += 1;

        let loc = child_text(node, "loc").unwrap_or_default();
        let lastmod = child_text(node, "lastmod").unwrap_or_default();
        let changefreq = if is_index {
            String::new()
        } else {
            child_text(node, "changefreq").unwrap_or_default()
        };
        let priority = if is_index {
            String::new()
        } else {
            child_text(node, "priority").unwrap_or_default()
        };

        let mut notes: Vec<String> = Vec::new();
        let display_loc = if loc.is_empty() {
            format!("#{}", total_entries)
        } else {
            loc.clone()
        };

        let host = if loc.is_empty() {
            notes.push("missing <loc>".into());
            push_finding(
                &mut findings,
                &mut total_findings,
                Finding {
                    title: "Missing <loc>".into(),
                    severity: Severity::High,
                    location: display_loc.clone(),
                    detail: format!("<{child_tag}> #{total_entries} is missing <loc>"),
                },
            );
            None
        } else {
            let lower_loc = loc.to_ascii_lowercase();
            let parsed_host = extract_host(&loc);
            if lower_loc.starts_with("http://") {
                notes.push("plaintext HTTP".into());
                push_finding(
                    &mut findings,
                    &mut total_findings,
                    Finding {
                        title: "Plaintext HTTP URL".into(),
                        severity: Severity::Medium,
                        location: display_loc.clone(),
                        detail: "Non-HTTPS URL in sitemap".into(),
                    },
                );
            } else if !lower_loc.starts_with("https://") {
                notes.push("non-absolute URL".into());
                push_finding(
                    &mut findings,
                    &mut total_findings,
                    Finding {
                        title: "Non-absolute <loc> URL".into(),
                        severity: Severity::High,
                        location: display_loc.clone(),
                        detail: format!(
                            "Sitemap <loc> URL '{loc}' must start with https:// or http://"
                        ),
                    },
                );
            }
            if (lower_loc.starts_with("https://") || lower_loc.starts_with("http://"))
                && parsed_host.is_none()
            {
                notes.push("invalid URL host".into());
                push_finding(
                    &mut findings,
                    &mut total_findings,
                    Finding {
                        title: "Invalid <loc> URL".into(),
                        severity: Severity::High,
                        location: display_loc.clone(),
                        detail: format!("Sitemap <loc> URL '{loc}' has an invalid or missing host"),
                    },
                );
            }
            if !seen_locs.insert(loc.clone()) {
                notes.push("duplicate <loc>".into());
                push_finding(
                    &mut findings,
                    &mut total_findings,
                    Finding {
                        title: "Duplicate <loc>".into(),
                        severity: Severity::Medium,
                        location: display_loc.clone(),
                        detail: "Duplicate <loc> entry".into(),
                    },
                );
            }
            parsed_host.inspect(|h| {
                hosts.insert(h.clone());
            })
        };

        if !is_index && !changefreq.is_empty() && !is_valid_changefreq(&changefreq) {
            notes.push("invalid <changefreq>".into());
            push_finding(
                &mut findings,
                &mut total_findings,
                Finding {
                    title: "Invalid <changefreq>".into(),
                    severity: Severity::Medium,
                    location: display_loc.clone(),
                    detail: format!("Unexpected <changefreq> value '{changefreq}'"),
                },
            );
        }
        if !is_index && !priority.is_empty() {
            let valid_prio = priority
                .parse::<f64>()
                .is_ok_and(|p| p.is_finite() && (0.0..=1.0).contains(&p));
            if !valid_prio {
                notes.push("invalid <priority>".into());
                push_finding(
                    &mut findings,
                    &mut total_findings,
                    Finding {
                        title: "Invalid <priority>".into(),
                        severity: Severity::Medium,
                        location: display_loc.clone(),
                        detail: format!(
                            "Sitemap <priority> '{priority}' must be between 0.0 and 1.0"
                        ),
                    },
                );
            }
        }

        if let Some(ref want_host) = host_filter {
            let matches_host = host.as_deref().is_some_and(|h| {
                h.to_ascii_lowercase()
                    .contains(&want_host.to_ascii_lowercase())
            });
            if !matches_host {
                continue;
            }
        }

        if row_entries.len() < limit {
            let cells = if is_index {
                vec![Cell::Text(lastmod), Cell::Text(notes.join("; "))]
            } else {
                vec![
                    Cell::Text(lastmod),
                    Cell::Text(changefreq),
                    Cell::Text(priority),
                    Cell::Text(notes.join("; ")),
                ]
            };
            row_entries.push(Entry {
                name: display_loc,
                cells,
            });
        }
    }

    if total_entries == 0 {
        return Err(format!(
            "XML sitemap <{root_name}> contains no <{child_tag}> entries"
        ));
    }

    if hosts.len() > 1 {
        push_finding(
            &mut findings,
            &mut total_findings,
            Finding {
                title: "Multiple hosts in sitemap".into(),
                severity: Severity::Info,
                location: hosts.iter().cloned().collect::<Vec<_>>().join(", "),
                detail: "Multiple hosts in single sitemap".into(),
            },
        );
    }

    let finding_entries: Vec<Entry> = findings
        .iter()
        .map(|f| Entry {
            name: f.title.clone(),
            cells: vec![
                Cell::Text(f.severity.label().into()),
                Cell::Text(f.location.clone()),
                Cell::Text(f.detail.clone()),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    if !row_entries.is_empty() {
        sections.push(if is_index {
            Section {
                title: "Sitemaps".into(),
                columns: vec!["Sitemap".into(), "Last modified".into(), "Notes".into()],
                entries: row_entries,
            }
        } else {
            Section {
                title: "URLs".into(),
                columns: vec![
                    "URL".into(),
                    "Last modified".into(),
                    "Changefreq".into(),
                    "Priority".into(),
                    "Notes".into(),
                ],
                entries: row_entries,
            }
        });
    }
    if !finding_entries.is_empty() {
        sections.push(Section {
            title: "Audit findings".into(),
            columns: vec![
                "Finding".into(),
                "Severity".into(),
                "Location".into(),
                "Detail".into(),
            ],
            entries: finding_entries,
        });
    }

    let kind_str = if is_index { "Sitemap index" } else { "URL set" };
    let entries_str = total_entries.to_string();
    let hosts_str = hosts.into_iter().collect::<Vec<_>>().join(", ");
    let findings_str = if total_findings == 0 {
        String::new()
    } else {
        format!("{total_findings} issues")
    };
    let title = custom_title.unwrap_or_else(|| {
        if is_index {
            "XML Sitemap Index".into()
        } else {
            "XML Sitemap".into()
        }
    });

    let overview = [
        ("Kind", kind_str),
        ("Entries", entries_str.as_str()),
        ("Hosts", hosts_str.as_str()),
        ("Findings", findings_str.as_str()),
    ];

    Ok(render_disclosure_view(
        layout,
        &RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang: "xml",
            source_label: source_label_for_lang("sitemap"),
            include_source,
        },
        &overview,
        &sections,
    ))
}

fn child_text(parent: Node<'_, '_>, tag: &str) -> Option<String> {
    let elem = parent
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == tag)?;
    let combined: String = elem
        .children()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect();
    Some(combined.trim().to_owned())
}

fn extract_host(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = if let Some(after_open) = hostport.strip_prefix('[') {
        let (addr, after_close) = after_open.split_once(']')?;
        if !after_close.is_empty() && !after_close.starts_with(':') {
            return None;
        }
        addr
    } else {
        hostport.split(':').next()?
    };
    (!host.is_empty()).then(|| host.to_owned())
}

fn is_valid_changefreq(val: &str) -> bool {
    matches!(
        val.to_ascii_lowercase().as_str(),
        "always" | "hourly" | "daily" | "weekly" | "monthly" | "yearly" | "never"
    )
}

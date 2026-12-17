// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;

use roxmltree::Node;

use crate::disclosure::{Cell, Entry, Layout};
use crate::fence::parse_xml;

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, nonempty_attr, push_section, usize_attr,
};

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let host_filter = attribute(attrs, "host");
    let custom_title = nonempty_attr(attrs, "title");
    let limit = usize_attr(attrs, "limit", 100, 1, 500, "sitemap limit")?;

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
    let push_finding =
        |findings: &mut Vec<AuditFinding>, total: &mut usize, finding: AuditFinding| {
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
                AuditFinding {
                    title: "Missing <loc>".into(),
                    severity: Severity::High,
                    subject: display_loc.clone(),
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
                    AuditFinding {
                        title: "Plaintext HTTP URL".into(),
                        severity: Severity::Medium,
                        subject: display_loc.clone(),
                        detail: "Non-HTTPS URL in sitemap".into(),
                    },
                );
            } else if !lower_loc.starts_with("https://") {
                notes.push("non-absolute URL".into());
                push_finding(
                    &mut findings,
                    &mut total_findings,
                    AuditFinding {
                        title: "Non-absolute <loc> URL".into(),
                        severity: Severity::High,
                        subject: display_loc.clone(),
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
                    AuditFinding {
                        title: "Invalid <loc> URL".into(),
                        severity: Severity::High,
                        subject: display_loc.clone(),
                        detail: format!("Sitemap <loc> URL '{loc}' has an invalid or missing host"),
                    },
                );
            }
            if !seen_locs.insert(loc.clone()) {
                notes.push("duplicate <loc>".into());
                push_finding(
                    &mut findings,
                    &mut total_findings,
                    AuditFinding {
                        title: "Duplicate <loc>".into(),
                        severity: Severity::Medium,
                        subject: display_loc.clone(),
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
                AuditFinding {
                    title: "Invalid <changefreq>".into(),
                    severity: Severity::Medium,
                    subject: display_loc.clone(),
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
                    AuditFinding {
                        title: "Invalid <priority>".into(),
                        severity: Severity::Medium,
                        subject: display_loc.clone(),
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
            AuditFinding {
                title: "Multiple hosts in sitemap".into(),
                severity: Severity::Info,
                subject: hosts.iter().cloned().collect::<Vec<_>>().join(", "),
                detail: "Multiple hosts in single sitemap".into(),
            },
        );
    }

    let mut sections = Vec::new();
    if is_index {
        push_section(
            &mut sections,
            "Sitemaps",
            &["Sitemap", "Last modified", "Notes"],
            row_entries,
        );
    } else {
        push_section(
            &mut sections,
            "URLs",
            &["URL", "Last modified", "Changefreq", "Priority", "Notes"],
            row_entries,
        );
    }
    if let Some(section) = findings_section("Audit findings", "Location", &findings) {
        sections.push(section);
    }

    let kind_str = if is_index { "Sitemap index" } else { "URL set" };
    let entries_str = total_entries.to_string();
    let hosts_str = hosts.into_iter().collect::<Vec<_>>().join(", ");
    let findings_str = findings_summary_count(total_findings);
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

    Ok(spec_layout
        .view(&title, source, "xml", "sitemap")
        .render(&overview, &sections))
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

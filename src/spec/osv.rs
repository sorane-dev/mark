// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;

use crate::{
    analysis::{
        security::calculate_cvss,
        spec_extract::{ExtractedEntity, SpecBlockExtraction},
    },
    disclosure::{Cell, Entry, Layout},
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, findings_to_extract, is_unsafe_uri_scheme, nonempty_attr, push_finding,
    push_section, value_with_lang,
};

struct ParsedOsv {
    id: String,
    schema_version: String,
    summary: String,
    published: String,
    modified: String,
    withdrawn: String,
    aliases: Vec<String>,
    severity_entries: Vec<Entry>,
    affected_entries: Vec<Entry>,
    ref_entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let eco_filter = attribute(attrs, "ecosystem");
    let pkg_filter = attribute(attrs, "package");
    let title_override = nonempty_attr(attrs, "title");

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_osv(&data, eco_filter.as_deref(), pkg_filter.as_deref())?;
    let title = title_override.unwrap_or_else(|| {
        if parsed.id.is_empty() {
            "OSV advisory".into()
        } else {
            format!("OSV · {}", parsed.id)
        }
    });
    let view = spec_layout.view(&title, source, source_lang, "osv");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Severity",
        &["Type", "Vector / Score", "Base score", "Rating"],
        parsed.severity_entries,
    );
    push_section(
        &mut sections,
        "Affected packages",
        &["Package", "Ecosystem", "PURL", "Ranges / Versions", "Fixed"],
        parsed.affected_entries,
    );
    push_section(
        &mut sections,
        "References",
        &["Type", "URL"],
        parsed.ref_entries,
    );
    if let Some(sec) = findings_section("Static audits", "Subject", &parsed.findings) {
        sections.push(sec);
    }

    let aliases = parsed.aliases.join(", ");
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = Vec::new();
    if !parsed.id.is_empty() {
        overview.push(("ID", parsed.id.as_str()));
    }
    if !parsed.schema_version.is_empty() {
        overview.push(("Schema", parsed.schema_version.as_str()));
    }
    if !parsed.summary.is_empty() {
        overview.push(("Summary", parsed.summary.as_str()));
    }
    if !aliases.is_empty() {
        overview.push(("Aliases", aliases.as_str()));
    }
    if !parsed.published.is_empty() {
        overview.push(("Published", parsed.published.as_str()));
    }
    if !parsed.modified.is_empty() {
        overview.push(("Modified", parsed.modified.as_str()));
    }
    if !parsed.withdrawn.is_empty() {
        overview.push(("Withdrawn", parsed.withdrawn.as_str()));
    }
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_osv(&data, None, None) else {
        return SpecBlockExtraction::default();
    };
    SpecBlockExtraction {
        title: (!parsed.summary.is_empty()).then_some(parsed.summary.clone()),
        entities: vec![ExtractedEntity {
            kind: "vulnerability".into(),
            id: if parsed.id.is_empty() {
                "osv".into()
            } else {
                parsed.id.clone()
            },
            anchor: None,
            label: (!parsed.summary.is_empty()).then_some(parsed.summary),
            references: parsed.aliases,
        }],
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_osv(
    data: &Value,
    eco_filter: Option<&str>,
    pkg_filter: Option<&str>,
) -> Result<ParsedOsv, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected an OSV JSON/YAML object".to_owned())?;
    let mut findings = Vec::new();

    let id = str_field(obj, "id");
    let modified = str_field(obj, "modified");
    let published = str_field(obj, "published");
    let withdrawn = str_field(obj, "withdrawn");
    let schema_version = str_field(obj, "schema_version");
    let summary = str_field(obj, "summary");

    if id.is_empty() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing OSV id",
            "id",
            "OSV Schema requires a non-empty 'id' field",
        );
    }
    if modified.is_empty() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing modified timestamp",
            "modified",
            "OSV Schema requires a 'modified' RFC 3339 timestamp",
        );
    }
    if !withdrawn.is_empty() {
        push_finding(
            &mut findings,
            Severity::Info,
            "Withdrawn advisory",
            &id,
            format!("Advisory was withdrawn at {withdrawn}"),
        );
    }

    let aliases: Vec<String> = obj
        .get("aliases")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let mut severity_entries = Vec::new();
    if let Some(sevs) = obj.get("severity").and_then(Value::as_array) {
        for sev in sevs {
            let Some(s_obj) = sev.as_object() else {
                continue;
            };
            let s_type = str_field(s_obj, "type");
            let vector = str_field(s_obj, "score");
            let (score_text, rating_text) = if let Ok(cvss) = calculate_cvss(&vector) {
                let ver = match cvss.version {
                    crate::analysis::security::CvssVersion::V3_0 => "CVSS 3.0",
                    crate::analysis::security::CvssVersion::V3_1 => "CVSS 3.1",
                    crate::analysis::security::CvssVersion::V4_0 => "CVSS 4.0",
                };
                if cvss.base_score >= 7.0 {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "High/Critical CVSS severity",
                        if id.is_empty() { "severity" } else { &id },
                        format!(
                            "{} {:.1} ({})",
                            ver,
                            cvss.base_score,
                            cvss.severity.as_str()
                        ),
                    );
                }
                (
                    format!("{:.1}", cvss.base_score),
                    cvss.severity.as_str().to_owned(),
                )
            } else {
                ("—".into(), "—".into())
            };
            severity_entries.push(Entry {
                name: if s_type.is_empty() {
                    "CVSS".into()
                } else {
                    s_type
                },
                cells: vec![
                    Cell::Text(vector),
                    Cell::Text(score_text),
                    Cell::Text(rating_text),
                ],
            });
        }
    }

    let mut affected_entries = Vec::new();
    if let Some(affected) = obj.get("affected").and_then(Value::as_array) {
        if affected.len() > MAX_SPEC_ROWS {
            return Err("OSV affected list exceeds 1024 entries".into());
        }
        for aff in affected {
            let Some(a_obj) = aff.as_object() else {
                continue;
            };
            let pkg = a_obj.get("package").and_then(Value::as_object);
            let eco = pkg.map(|p| str_field(p, "ecosystem")).unwrap_or_default();
            let name = pkg
                .map(|p| str_field(p, "name"))
                .unwrap_or_else(|| "(unknown)".into());
            let purl = pkg
                .map(|p| str_field(p, "purl"))
                .unwrap_or_else(|| "—".into());

            if let Some(ef) = eco_filter
                && !eco.eq_ignore_ascii_case(ef)
            {
                continue;
            }
            if let Some(pf) = pkg_filter
                && !name.to_ascii_lowercase().contains(&pf.to_ascii_lowercase())
            {
                continue;
            }

            let mut range_parts = Vec::new();
            let mut fixed_versions = Vec::new();
            let mut saw_introduced = false;
            if let Some(ranges) = a_obj.get("ranges").and_then(Value::as_array) {
                for r in ranges {
                    let Some(r_obj) = r.as_object() else {
                        continue;
                    };
                    let r_type = str_field(r_obj, "type");
                    let mut ev_parts = Vec::new();
                    if let Some(events) = r_obj.get("events").and_then(Value::as_array) {
                        for ev in events {
                            if let Some(m) = ev.as_object() {
                                for (k, v) in m {
                                    if let Some(vs) = v.as_str() {
                                        if k == "introduced" {
                                            saw_introduced = true;
                                            ev_parts.push(format!(">={vs}"));
                                        } else if k == "fixed" {
                                            fixed_versions.push(vs.to_owned());
                                            ev_parts.push(format!("<{vs}"));
                                        } else if k == "last_affected" {
                                            ev_parts.push(format!("<={vs}"));
                                        } else {
                                            ev_parts.push(format!("{k}:{vs}"));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !ev_parts.is_empty() {
                        let prefix = if r_type.is_empty() {
                            String::new()
                        } else {
                            format!("{r_type}: ")
                        };
                        range_parts.push(format!("{prefix}{}", ev_parts.join(", ")));
                    }
                }
            }
            let explicit_versions: Vec<&str> = a_obj
                .get("versions")
                .and_then(Value::as_array)
                .map(|v| v.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            if range_parts.is_empty() && explicit_versions.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Affected entry lacks version ranges",
                    &name,
                    format!("Package '{name}' has neither 'ranges' nor 'versions'"),
                );
            } else if saw_introduced && fixed_versions.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "No fixed version declared",
                    &name,
                    format!(
                        "Package '{name}' declares an introduced range without a fixed version"
                    ),
                );
            }
            if !explicit_versions.is_empty() {
                let sample = if explicit_versions.len() > 6 {
                    format!(
                        "{} (+{} more)",
                        explicit_versions[..6].join(", "),
                        explicit_versions.len() - 6
                    )
                } else {
                    explicit_versions.join(", ")
                };
                range_parts.push(format!("versions: {sample}"));
            }

            affected_entries.push(Entry {
                name,
                cells: vec![
                    Cell::Text(if eco.is_empty() { "—".into() } else { eco }),
                    Cell::Text(if purl.is_empty() { "—".into() } else { purl }),
                    Cell::Text(if range_parts.is_empty() {
                        "—".into()
                    } else {
                        range_parts.join("; ")
                    }),
                    Cell::Text(if fixed_versions.is_empty() {
                        "—".into()
                    } else {
                        fixed_versions.join(", ")
                    }),
                ],
            });
        }
    }

    let mut ref_entries = Vec::new();
    if let Some(refs) = obj.get("references").and_then(Value::as_array) {
        for r in refs.iter().take(MAX_SPEC_ROWS) {
            let Some(r_obj) = r.as_object() else {
                continue;
            };
            let r_type = str_field(r_obj, "type");
            let url = str_field(r_obj, "url");
            if is_unsafe_uri_scheme(&url) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Unsafe reference URL scheme",
                    "references",
                    format!("Reference URL '{url}' uses a dangerous scheme"),
                );
            } else if url.to_ascii_lowercase().starts_with("http://") {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "Plaintext HTTP reference URL",
                    "references",
                    format!("Reference URL '{url}' uses HTTP instead of HTTPS"),
                );
            }
            ref_entries.push(Entry {
                name: if r_type.is_empty() {
                    "WEB".into()
                } else {
                    r_type
                },
                cells: vec![Cell::Text(url)],
            });
        }
    }

    Ok(ParsedOsv {
        id,
        schema_version,
        summary,
        published,
        modified,
        withdrawn,
        aliases,
        severity_entries,
        affected_entries,
        ref_entries,
        findings,
    })
}

fn str_field(map: &serde_json::Map<String, Value>, key: &str) -> String {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

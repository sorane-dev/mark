// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::Value;

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, findings_to_extract, nonempty_attr, push_finding, push_section,
    value_with_lang,
};

struct ParsedVpat {
    product: String,
    version: String,
    standard: String,
    report_date: String,
    supports: usize,
    partial: usize,
    does_not_support: usize,
    not_applicable: usize,
    entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let level_filter = attribute(attrs, "level");
    let status_filter = attribute(attrs, "status");
    let title_override = nonempty_attr(attrs, "title");

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_vpat(&data, level_filter.as_deref(), status_filter.as_deref())?;
    let title = title_override.unwrap_or_else(|| {
        if parsed.product.is_empty() {
            "Accessibility Conformance Report (VPAT/ACR)".into()
        } else {
            format!("ACR · {}", parsed.product)
        }
    });
    let view = spec_layout.view(&title, source, source_lang, "vpat");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Success criteria",
        &[
            "Criterion",
            "Name",
            "Level",
            "Conformance",
            "Remarks & explanations",
        ],
        parsed.entries,
    );
    if let Some(sec) = findings_section("Conformance audits", "Criterion", &parsed.findings) {
        sections.push(sec);
    }

    let applicable = parsed.supports + parsed.partial + parsed.does_not_support;
    let rate = if applicable > 0 {
        format!(
            "{}/{} Supports ({:.0}%)",
            parsed.supports,
            applicable,
            (parsed.supports as f64 / applicable as f64) * 100.0
        )
    } else {
        "0 applicable".into()
    };
    let breakdown = format!(
        "Supports {}, Partial {}, Does Not Support {}, N/A {}",
        parsed.supports, parsed.partial, parsed.does_not_support, parsed.not_applicable
    );
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = Vec::new();
    if !parsed.product.is_empty() {
        overview.push(("Product", parsed.product.as_str()));
    }
    if !parsed.version.is_empty() {
        overview.push(("Version", parsed.version.as_str()));
    }
    if !parsed.standard.is_empty() {
        overview.push(("Standard", parsed.standard.as_str()));
    }
    if !parsed.report_date.is_empty() {
        overview.push(("Report date", parsed.report_date.as_str()));
    }
    overview.push(("Compliance", rate.as_str()));
    overview.push(("Summary", breakdown.as_str()));
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_vpat(&data, None, None) else {
        return SpecBlockExtraction::default();
    };
    let entities = parsed
        .entries
        .iter()
        .map(|e| ExtractedEntity {
            kind: "a11y-criterion".into(),
            id: e.name.clone(),
            anchor: None,
            label: Some(e.name.clone()),
            references: Vec::new(),
        })
        .collect();
    SpecBlockExtraction {
        title: (!parsed.product.is_empty()).then_some(parsed.product),
        entities,
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_vpat(
    data: &Value,
    level_filter: Option<&str>,
    status_filter: Option<&str>,
) -> Result<ParsedVpat, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected a VPAT/ACR YAML/JSON mapping".to_owned())?;
    let mut findings = Vec::new();

    let product = str_at(obj, "product");
    let version = str_at(obj, "version");
    let standard = str_at(obj, "standard");
    let report_date = str_at(obj, "report_date");

    if product.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing product name",
            "product",
            "ACR should declare the evaluated 'product' name",
        );
    }
    if standard.is_empty() {
        push_finding(
            &mut findings,
            Severity::Info,
            "Missing target standard",
            "standard",
            "ACR should specify the target standard (e.g. WCAG 2.2 AA or JIS X 8341-3:2016)",
        );
    }

    let criteria = obj
        .get("criteria")
        .and_then(Value::as_array)
        .ok_or_else(|| "expected a 'criteria' array in VPAT/ACR block".to_owned())?;
    if criteria.is_empty() {
        return Err("VPAT/ACR 'criteria' array is empty".into());
    }
    if criteria.len() > MAX_SPEC_ROWS {
        return Err("VPAT/ACR exceeds 1024 criteria".into());
    }

    let mut seen_ids = HashSet::new();
    let mut entries = Vec::new();
    let mut supports = 0usize;
    let mut partial = 0usize;
    let mut does_not_support = 0usize;
    let mut not_applicable = 0usize;

    for crit in criteria {
        let Some(c_obj) = crit.as_object() else {
            continue;
        };
        let id = str_at(c_obj, "id");
        let name = str_at(c_obj, "name");
        let level = str_at(c_obj, "level");
        let conformance = str_at(c_obj, "conformance");
        let remarks = str_at(c_obj, "remarks");

        let label = if id.is_empty() {
            name.clone()
        } else {
            id.clone()
        };
        if !id.is_empty() && !seen_ids.insert(id.clone()) {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Duplicate success criterion ID",
                &id,
                format!("Criterion '{id}' appears multiple times"),
            );
        }

        let norm = conformance.to_ascii_lowercase();
        if norm == "supports" || norm == "適合" {
            supports += 1;
        } else if norm.contains("partial") || norm.contains("一部") {
            partial += 1;
            if remarks.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Missing remarks for Partially Supports",
                    &label,
                    format!("Criterion '{label}' is '{conformance}' but omits explanatory remarks"),
                );
            }
        } else if norm.contains("does not") || norm.contains("不適合") {
            does_not_support += 1;
            if matches!(level.to_ascii_uppercase().as_str(), "A" | "AA") {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Level A/AA non-conformance",
                    &label,
                    format!("Criterion '{label}' (Level {level}) is '{conformance}'"),
                );
            }
            if remarks.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Missing remarks for Does Not Support",
                    &label,
                    format!(
                        "Criterion '{label}' is '{conformance}' but omits remediation/explanation remarks"
                    ),
                );
            }
        } else if norm.contains("not applicable") || norm == "n/a" || norm.contains("対象外") {
            not_applicable += 1;
        } else {
            push_finding(
                &mut findings,
                Severity::Info,
                "Non-standard conformance term",
                &label,
                format!(
                    "Unrecognized conformance value '{conformance}' (expected Supports, Partially Supports, Does Not Support, or Not Applicable)"
                ),
            );
        }

        if let Some(lf) = level_filter
            && !level.eq_ignore_ascii_case(lf)
        {
            continue;
        }
        if let Some(sf) = status_filter
            && !norm.contains(&sf.to_ascii_lowercase())
        {
            continue;
        }

        entries.push(Entry {
            name: if label.is_empty() {
                "—".into()
            } else {
                label
            },
            cells: vec![
                Cell::Text(if name.is_empty() { "—".into() } else { name }),
                Cell::Text(if level.is_empty() {
                    "—".into()
                } else {
                    level
                }),
                Cell::Text(if conformance.is_empty() {
                    "—".into()
                } else {
                    conformance
                }),
                Cell::Text(if remarks.is_empty() {
                    "—".into()
                } else {
                    remarks
                }),
            ],
        });
    }

    Ok(ParsedVpat {
        product,
        version,
        standard,
        report_date,
        supports,
        partial,
        does_not_support,
        not_applicable,
        entries,
        findings,
    })
}

fn str_at(map: &serde_json::Map<String, Value>, key: &str) -> String {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

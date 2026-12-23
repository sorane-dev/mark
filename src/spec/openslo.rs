// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, fmt::Write as _};

use serde_json::Value;

use crate::{disclosure::Layout, util::truncate_single_line};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, array_at, attribute,
    findings_section, findings_summary_count, first_nonempty, items, nonempty_attr,
    parse_yaml_or_json_docs, push_finding, push_section, repr, str_at, text_entry,
};

const VALID_KINDS: &[&str] = &[
    "SLO",
    "SLI",
    "Service",
    "AlertPolicy",
    "AlertCondition",
    "AlertNotificationTarget",
    "DataSource",
];

struct SloRow {
    name: String,
    service: String,
    budgeting_method: String,
    time_window: String,
    objectives: String,
    indicator: String,
    alert_policies: String,
}

struct ResourceRow {
    kind: String,
    name: String,
    display_name: String,
    detail: String,
}

struct ParsedOpenSlo {
    title: String,
    total_resources: usize,
    services_count: usize,
    slos: Vec<SloRow>,
    resources: Vec<ResourceRow>,
    slis_count: usize,
    policies_count: usize,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (docs, src_lang) = parse_yaml_or_json_docs(source, 256)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let kind_filter = attribute(attrs, "kind").map(|s| s.trim().to_ascii_lowercase());
    let service_filter = attribute(attrs, "service").map(|s| s.trim().to_ascii_lowercase());

    let parsed = parse_openslo(
        &docs,
        kind_filter.as_deref().filter(|s| !s.is_empty()),
        service_filter.as_deref().filter(|s| !s.is_empty()),
        nonempty_attr(attrs, "title").as_deref(),
    )?;

    let view = spec_layout.view(&parsed.title, source, src_lang, "openslo");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let res_str = parsed.total_resources.to_string();
    let svc_str = parsed.services_count.to_string();
    let slo_str = parsed.slos.len().to_string();
    let sli_str = parsed.slis_count.to_string();
    let pol_str = parsed.policies_count.to_string();
    let findings_str = findings_summary_count(parsed.findings.len());

    let overview = [
        ("Resources", res_str.as_str()),
        ("Services", svc_str.as_str()),
        ("SLOs", slo_str.as_str()),
        ("SLIs", sli_str.as_str()),
        ("Alert Policies", pol_str.as_str()),
        ("Audit Findings", findings_str.as_str()),
    ];

    let mut sections = Vec::new();
    let slo_entries: Vec<_> = parsed
        .slos
        .iter()
        .map(|s| {
            text_entry(
                &s.name,
                [
                    s.service.clone(),
                    s.budgeting_method.clone(),
                    s.time_window.clone(),
                    s.objectives.clone(),
                    s.indicator.clone(),
                    s.alert_policies.clone(),
                ],
            )
        })
        .collect();
    push_section(
        &mut sections,
        "SLOs",
        &[
            "Name",
            "Service",
            "Budgeting Method",
            "Time Window",
            "Objectives",
            "Indicator",
            "Alert Policies",
        ],
        slo_entries,
    );

    let res_entries: Vec<_> = parsed
        .resources
        .iter()
        .map(|r| {
            text_entry(
                &r.kind,
                [r.name.clone(), r.display_name.clone(), r.detail.clone()],
            )
        })
        .collect();
    push_section(
        &mut sections,
        "Resources",
        &["Kind", "Name", "Display Name", "Details"],
        res_entries,
    );

    for sec in &mut sections {
        if sec.title == "SLOs" {
            super::attach_entry_ids(sec, "slo");
        }
    }

    if let Some(sec) = findings_section("Audit Findings", "Resource", &parsed.findings) {
        sections.push(sec);
    }

    Ok(view.render(&overview, &sections))
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (docs, _) = parse_yaml_or_json_docs(source, 256).ok()?;
    let parsed = parse_openslo(&docs, None, None, None).ok()?;
    let mut out = format!(
        "[OpenSLO] {} (SLOs: {}, Services: {}, SLIs: {})",
        parsed.title,
        parsed.slos.len(),
        parsed.services_count,
        parsed.slis_count
    );
    for slo in parsed.slos.iter().take(40) {
        let _ = write!(
            out,
            "\n・ SLO {} [service={}]: {}",
            slo.name, slo.service, slo.objectives
        );
    }
    if !parsed.findings.is_empty() {
        let _ = write!(out, "\nFindings: {}", parsed.findings.len());
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let (docs, _) = match parse_yaml_or_json_docs(source, 256) {
        Ok(v) => v,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let parsed = match parse_openslo(&docs, None, None, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let entities = parsed
        .slos
        .iter()
        .map(|s| crate::analysis::spec_extract::ExtractedEntity {
            kind: "slo".into(),
            id: s.name.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "slo", &s.name,
            )),
            label: Some(format!("{} ({})", s.name, s.service)),
            references: if s.service.trim().is_empty() {
                Vec::new()
            } else {
                vec![s.service.clone()]
            },
        })
        .collect();
    let findings = super::findings_to_extract(&parsed.findings);
    let data = serde_json::json!({
        "title": parsed.title,
        "total_resources": parsed.total_resources,
        "services_count": parsed.services_count,
        "slos": parsed.slos.iter().map(|s| serde_json::json!({
            "name": s.name,
            "service": s.service,
            "budgeting_method": s.budgeting_method,
            "time_window": s.time_window,
            "objectives": s.objectives,
            "indicator": s.indicator,
            "alert_policies": s.alert_policies,
        })).collect::<Vec<_>>(),
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_openslo(
    raw_docs: &[Value],
    kind_filter: Option<&str>,
    service_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedOpenSlo, String> {
    let docs: Vec<&Value> = raw_docs.iter().filter(|d| !d.is_null()).collect();
    if docs.is_empty() {
        return Err("expected at least one OpenSLO manifest object".into());
    }
    if docs.len() > MAX_SPEC_ROWS {
        return Err(format!("OpenSLO bundle exceeds {MAX_SPEC_ROWS} resources"));
    }

    let mut seen_resources: HashSet<(String, String)> = HashSet::new();
    let mut known_services: HashSet<String> = HashSet::new();
    let mut known_slis: HashSet<String> = HashSet::new();
    let mut known_policies: HashSet<String> = HashSet::new();
    let mut findings = Vec::new();

    for (idx, doc) in docs.iter().enumerate() {
        let obj = doc
            .as_object()
            .ok_or_else(|| format!("OpenSLO document #{} must be an object", idx + 1))?;
        let api_version = obj.get("apiVersion").and_then(Value::as_str).unwrap_or("");
        let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("");
        if !api_version.starts_with("openslo/") || !VALID_KINDS.contains(&kind) {
            return Err(format!(
                "expected an OpenSLO v1 resource (apiVersion: openslo/...) in document #{}",
                idx + 1
            ));
        }
        let name = str_at(doc, &["metadata", "name"]);
        if !name.is_empty() && !seen_resources.insert((kind.to_owned(), name.to_owned())) {
            push_finding(
                &mut findings,
                Severity::High,
                "Duplicate OpenSLO resource",
                format!("{kind}/{name}"),
                format!("OpenSLO resource '{kind}/{name}' appears multiple times"),
            );
        }
        if !name.is_empty() {
            match kind {
                "Service" => {
                    known_services.insert(name.to_owned());
                }
                "SLI" => {
                    known_slis.insert(name.to_owned());
                }
                "AlertPolicy" => {
                    known_policies.insert(name.to_owned());
                }
                _ => {}
            }
        }
    }

    let mut slos = Vec::new();
    let mut resources = Vec::new();
    let mut services_count = 0usize;
    let mut slis_count = 0usize;
    let mut policies_count = 0usize;

    for (idx, doc) in docs.iter().enumerate() {
        let kind = str_at(doc, &["kind"]);
        let raw_name = str_at(doc, &["metadata", "name"]);
        let name = if raw_name.is_empty() {
            format!("{}-{}", kind.to_ascii_lowercase(), idx + 1)
        } else {
            raw_name.to_owned()
        };
        let display_name = str_at(doc, &["metadata", "displayName"]).to_owned();
        let spec = &doc["spec"];

        // Audit SLO invariants on unfiltered bundle
        if kind == "SLO" {
            let svc = str_at(spec, &["service"]);
            if svc.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Missing SLO service",
                    format!("SLO/{name}"),
                    "SLO omits required spec.service",
                );
            } else if !known_services.is_empty() && !known_services.contains(svc) {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Unresolved OpenSLO reference",
                    format!("SLO/{name}"),
                    format!("spec.service references unknown Service '{svc}'"),
                );
            }

            let raw_objectives = array_at(spec, &["objectives"]);
            if raw_objectives.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Missing SLO objectives",
                    format!("SLO/{name}"),
                    "SLO omits required spec.objectives",
                );
            }
            for obj_item in raw_objectives {
                if let Some(t) = obj_item.get("target").and_then(Value::as_f64)
                    && (!(0.0..=1.0).contains(&t) || t == 0.0)
                {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Invalid SLO target",
                        format!("SLO/{name}"),
                        format!("Objective target {t} must be in (0.0, 1.0]"),
                    );
                }
                if let Some(tp) = obj_item.get("targetPercent").and_then(Value::as_f64)
                    && (!(0.0..=100.0).contains(&tp) || tp == 0.0)
                {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Invalid SLO target",
                        format!("SLO/{name}"),
                        format!("Objective targetPercent {tp}% must be in (0.0, 100.0]"),
                    );
                }
            }

            if array_at(spec, &["timeWindow"]).is_empty() {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Missing time window",
                    format!("SLO/{name}"),
                    "SLO omits spec.timeWindow",
                );
            }

            let indicator_ref = str_at(spec, &["indicatorRef"]);
            if !indicator_ref.is_empty()
                && !known_slis.is_empty()
                && !known_slis.contains(indicator_ref)
            {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Unresolved OpenSLO reference",
                    format!("SLO/{name}"),
                    format!("spec.indicatorRef references unknown SLI '{indicator_ref}'"),
                );
            }

            for pol in items(&spec["alertPolicies"]) {
                if let Some(pol_name) = pol.as_str().map(str::trim).filter(|s| !s.is_empty())
                    && !known_policies.is_empty()
                    && !known_policies.contains(pol_name)
                {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Unresolved OpenSLO reference",
                        format!("SLO/{name}"),
                        format!("spec.alertPolicies references unknown AlertPolicy '{pol_name}'"),
                    );
                }
            }
        }

        if let Some(want_kind) = kind_filter
            && !kind.eq_ignore_ascii_case(want_kind)
        {
            continue;
        }
        let doc_svc = if kind == "Service" {
            raw_name
        } else {
            str_at(spec, &["service"])
        };
        if let Some(want_svc) = service_filter
            && !doc_svc.to_ascii_lowercase().contains(want_svc)
        {
            continue;
        }

        match kind {
            "Service" => services_count += 1,
            "SLI" => slis_count += 1,
            "AlertPolicy" => policies_count += 1,
            _ => {}
        }

        if kind == "SLO" {
            let budgeting = str_at(spec, &["budgetingMethod"]).to_owned();
            let window = format_time_windows(array_at(spec, &["timeWindow"]));
            let objectives = format_objectives(array_at(spec, &["objectives"]));
            let indicator_ref = str_at(spec, &["indicatorRef"]);
            let indicator = if !indicator_ref.is_empty() {
                format!("ref:{indicator_ref}")
            } else if spec.get("indicator").is_some_and(Value::is_object) {
                let metric_src = str_at(
                    spec,
                    &[
                        "indicator",
                        "spec",
                        "ratioMetric",
                        "good",
                        "metricSource",
                        "type",
                    ],
                );
                let metric_alt = str_at(
                    spec,
                    &[
                        "indicator",
                        "spec",
                        "thresholdMetric",
                        "metricSource",
                        "type",
                    ],
                );
                let src = first_nonempty(&[metric_src, metric_alt, "inline"]);
                format!("inline ({src})")
            } else {
                String::new()
            };
            let alert_policies = items(&spec["alertPolicies"])
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");

            slos.push(SloRow {
                name,
                service: doc_svc.to_owned(),
                budgeting_method: budgeting,
                time_window: window,
                objectives,
                indicator,
                alert_policies,
            });
        } else {
            let desc = str_at(spec, &["description"]);
            let detail = match kind {
                "SLI" => {
                    let kind_tag = if spec.get("ratioMetric").is_some() {
                        "ratioMetric"
                    } else if spec.get("thresholdMetric").is_some() {
                        "thresholdMetric"
                    } else {
                        "indicator"
                    };
                    if desc.is_empty() {
                        kind_tag.to_owned()
                    } else {
                        format!("{kind_tag}: {}", truncate_single_line(desc, 100))
                    }
                }
                "AlertPolicy" => {
                    let conds = array_at(spec, &["conditions"]).len();
                    let targets = array_at(spec, &["notificationTargets"]).len();
                    format!("{conds} conditions, {targets} targets")
                }
                "AlertCondition" => {
                    let op = str_at(spec, &["condition", "op"]);
                    let th = repr(&spec["condition"]["threshold"]);
                    format!(
                        "kind={}, threshold={} {}",
                        str_at(spec, &["condition", "kind"]),
                        op,
                        th
                    )
                }
                _ => truncate_single_line(desc, 120),
            };
            resources.push(ResourceRow {
                kind: kind.to_owned(),
                name,
                display_name,
                detail,
            });
        }
    }

    let auto_title = slos
        .first()
        .map(|s| format!("OpenSLO: {}", s.name))
        .unwrap_or_else(|| "OpenSLO Specification".into());
    let title = title_override
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .unwrap_or(auto_title);

    Ok(ParsedOpenSlo {
        title,
        total_resources: slos.len() + resources.len(),
        services_count,
        slos,
        resources,
        slis_count,
        policies_count,
        findings,
    })
}

fn format_time_windows(windows: &[Value]) -> String {
    windows
        .iter()
        .map(|w| {
            let dur = str_at(w, &["duration"]);
            let rolling = w.get("isRolling").and_then(Value::as_bool) == Some(true);
            if rolling {
                format!("{dur} (rolling)")
            } else {
                format!("{dur} (calendar)")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_objectives(objectives: &[Value]) -> String {
    objectives
        .iter()
        .map(|o| {
            let target = o
                .get("targetPercent")
                .filter(|v| !v.is_null())
                .map(|v| format!("{}%", repr(v)))
                .or_else(|| {
                    o.get("target")
                        .filter(|v| !v.is_null())
                        .map(|v| format!("{:.2}%", v.as_f64().unwrap_or(0.0) * 100.0))
                })
                .unwrap_or_default();
            let op = str_at(o, &["op"]);
            let val = o
                .get("value")
                .filter(|v| !v.is_null())
                .map(repr)
                .unwrap_or_default();
            let name = str_at(o, &["displayName"]);
            match (target.is_empty(), op.is_empty()) {
                (false, false) if !name.is_empty() => format!("{name}: {target} ({op} {val})"),
                (false, false) => format!("{target} ({op} {val})"),
                (false, true) if !name.is_empty() => format!("{name}: {target}"),
                (false, true) => target,
                _ => truncate_single_line(name, 60),
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

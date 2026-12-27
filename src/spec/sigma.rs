// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::Value;

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
};

use super::{
    AuditFinding, Rendered, Severity, SpecLayout, findings_section, findings_summary_count,
    findings_to_extract, nonempty_attr, push_finding, push_section, repr, value_with_lang,
};

const SIGMA_CONDITION_KEYWORDS: &[&str] = &[
    "and", "or", "not", "1", "all", "of", "them", "by", "near", "count", "min", "max", "avg", "sum",
];

struct ParsedSigma {
    title: String,
    id: String,
    status: String,
    level: String,
    author: String,
    date: String,
    condition: String,
    mitre_tags: Vec<String>,
    logsource_entries: Vec<Entry>,
    detection_entries: Vec<Entry>,
    fp_entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let title_override = nonempty_attr(attrs, "title");

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_sigma(&data)?;
    let title = title_override.unwrap_or_else(|| {
        if parsed.title.is_empty() {
            "Sigma detection rule".into()
        } else {
            format!("Sigma · {}", parsed.title)
        }
    });
    let view = spec_layout.view(&title, source, source_lang, "sigma");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Logsource",
        &["Property", "Value"],
        parsed.logsource_entries,
    );
    push_section(
        &mut sections,
        "Detection logic",
        &["Selection / Clause", "Matchers"],
        parsed.detection_entries,
    );
    push_section(
        &mut sections,
        "False positives",
        &["#", "Note"],
        parsed.fp_entries,
    );
    if let Some(sec) = findings_section("Static rule audits", "Subject", &parsed.findings) {
        sections.push(sec);
    }

    let mitre = parsed.mitre_tags.join(", ");
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = Vec::new();
    if !parsed.id.is_empty() {
        overview.push(("ID", parsed.id.as_str()));
    }
    if !parsed.level.is_empty() {
        overview.push(("Level", parsed.level.as_str()));
    }
    if !parsed.status.is_empty() {
        overview.push(("Status", parsed.status.as_str()));
    }
    if !parsed.author.is_empty() {
        overview.push(("Author", parsed.author.as_str()));
    }
    if !parsed.date.is_empty() {
        overview.push(("Date", parsed.date.as_str()));
    }
    if !mitre.is_empty() {
        overview.push(("MITRE ATT&CK", mitre.as_str()));
    }
    if !parsed.condition.is_empty() {
        overview.push(("Condition", parsed.condition.as_str()));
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
    let Ok(parsed) = parse_sigma(&data) else {
        return SpecBlockExtraction::default();
    };
    SpecBlockExtraction {
        title: (!parsed.title.is_empty()).then_some(parsed.title.clone()),
        entities: vec![ExtractedEntity {
            kind: "detection-rule".into(),
            id: if parsed.id.is_empty() {
                parsed.title.clone()
            } else {
                parsed.id.clone()
            },
            anchor: None,
            label: (!parsed.title.is_empty()).then_some(parsed.title),
            references: parsed.mitre_tags,
        }],
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_sigma(data: &Value) -> Result<ParsedSigma, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected a Sigma rule YAML/JSON mapping".to_owned())?;
    let mut findings = Vec::new();

    let title = get_str(obj, "title");
    let id = get_str(obj, "id");
    let status = get_str(obj, "status");
    let level = get_str(obj, "level");
    let author = get_str(obj, "author");
    let date = get_str(obj, "date");

    if title.is_empty() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing rule title",
            "title",
            "Sigma rules must define a descriptive 'title'",
        );
    }
    if id.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing rule UUID (id)",
            "id",
            "Sigma rules should define a stable UUID in 'id'",
        );
    }
    if level.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing severity level",
            "level",
            "Sigma rules should declare 'level' (informational, low, medium, high, critical)",
        );
    }
    if matches!(status.as_str(), "deprecated" | "unsupported") {
        push_finding(
            &mut findings,
            Severity::Info,
            "Deprecated or unsupported rule status",
            "status",
            format!("Rule status is '{status}'"),
        );
    }

    let mut mitre_tags = Vec::new();
    if let Some(tags) = obj.get("tags").and_then(Value::as_array) {
        for t in tags.iter().filter_map(Value::as_str) {
            if let Some(rest) = t.strip_prefix("attack.") {
                if rest.starts_with('t')
                    && rest[1..].chars().next().is_some_and(|c| c.is_ascii_digit())
                {
                    mitre_tags.push(rest.to_ascii_uppercase());
                } else {
                    mitre_tags.push(rest.to_owned());
                }
            }
        }
    }

    let mut logsource_entries = Vec::new();
    if let Some(ls) = obj.get("logsource").and_then(Value::as_object) {
        for (k, v) in ls {
            logsource_entries.push(Entry {
                name: k.clone(),
                cells: vec![Cell::Text(repr(v))],
            });
        }
    } else {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing logsource",
            "logsource",
            "Sigma rules require a 'logsource' mapping",
        );
    }

    let mut detection_entries = Vec::new();
    let mut condition = String::new();
    let mut defined_selections = HashSet::new();
    if let Some(det) = obj.get("detection").and_then(Value::as_object) {
        if let Some(cond_val) = det.get("condition") {
            condition = match cond_val {
                Value::String(s) => s.trim().to_owned(),
                Value::Array(arr) => arr
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" | "),
                other => repr(other),
            };
        }
        if condition.is_empty() {
            push_finding(
                &mut findings,
                Severity::High,
                "Missing detection condition",
                "detection.condition",
                "Sigma detection block must define 'condition'",
            );
        }
        for (k, v) in det {
            if k == "condition" || k == "timeframe" {
                continue;
            }
            defined_selections.insert(k.clone());
            if contains_unbounded_wildcard(v) {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Unbounded wildcard matcher",
                    k,
                    format!("Selection '{k}' contains a catch-all wildcard ('*' or '.*')"),
                );
            }
            detection_entries.push(Entry {
                name: k.clone(),
                cells: vec![Cell::Text(repr(v))],
            });
        }
        if !condition.is_empty() {
            detection_entries.push(Entry {
                name: "condition".into(),
                cells: vec![Cell::Text(condition.clone())],
            });
            audit_condition(&condition, &defined_selections, &mut findings);
        }
    } else {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing detection block",
            "detection",
            "Sigma rules require a 'detection' mapping",
        );
    }

    let mut fp_entries = Vec::new();
    if let Some(fps) = obj.get("falsepositives").and_then(Value::as_array) {
        for (i, fp) in fps.iter().enumerate() {
            fp_entries.push(Entry {
                name: format!("#{}", i + 1),
                cells: vec![Cell::Text(repr(fp))],
            });
        }
    }

    Ok(ParsedSigma {
        title,
        id,
        status,
        level,
        author,
        date,
        condition,
        mitre_tags,
        logsource_entries,
        detection_entries,
        fp_entries,
        findings,
    })
}

fn audit_condition(condition: &str, defined: &HashSet<String>, findings: &mut Vec<AuditFinding>) {
    // Only inspect the selector portion before any pipe aggregation (`| count(...)`)
    let selector_part = condition.split('|').next().unwrap_or(condition);
    let mut used = HashSet::new();
    let mut uses_them = false;
    let mut glob_prefixes: Vec<String> = Vec::new();

    for raw_tok in selector_part.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')')) {
        let tok = raw_tok.trim();
        if tok.is_empty() || tok.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let lower = tok.to_ascii_lowercase();
        if lower == "them" {
            uses_them = true;
            continue;
        }
        if SIGMA_CONDITION_KEYWORDS.contains(&lower.as_str()) {
            continue;
        }
        if let Some(prefix) = tok.strip_suffix('*') {
            glob_prefixes.push(prefix.to_owned());
            continue;
        }
        if defined.contains(tok) {
            used.insert(tok.to_owned());
        } else {
            push_finding(
                findings,
                Severity::High,
                "Undefined selection in condition",
                tok,
                format!(
                    "Condition references selection '{tok}' which is not defined under 'detection'"
                ),
            );
        }
    }

    if !uses_them {
        for sel in defined {
            let matched_glob = glob_prefixes.iter().any(|p| sel.starts_with(p));
            if !used.contains(sel) && !matched_glob {
                push_finding(
                    findings,
                    Severity::Medium,
                    "Unused detection selection",
                    sel,
                    format!(
                        "Selection '{sel}' is defined under 'detection' but not referenced by 'condition'"
                    ),
                );
            }
        }
    }
}

fn contains_unbounded_wildcard(v: &Value) -> bool {
    match v {
        Value::String(s) => matches!(s.trim(), "*" | ".*" | "^.*$"),
        Value::Array(arr) => arr.iter().any(contains_unbounded_wildcard),
        Value::Object(map) => map.values().any(contains_unbounded_wildcard),
        _ => false,
    }
}

fn get_str(map: &serde_json::Map<String, Value>, key: &str) -> String {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

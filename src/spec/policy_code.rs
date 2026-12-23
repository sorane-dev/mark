// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::json;

use crate::analysis::spec_extract::policy_core::{
    ParsedCedarDoc, ParsedRegoDoc, parse_cedar_core, parse_rego_core,
};
use crate::analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction, entity_anchor_id};
use crate::disclosure::{Cell, Entry, Layout};

use super::{
    AuditFinding, Rendered, Severity, SpecLayout, findings_section, findings_summary_count,
    findings_to_extract, nonempty_attr, push_section,
};

fn analyze_rego(doc: &ParsedRegoDoc) -> (Vec<AuditFinding>, Vec<ExtractedEntity>) {
    let mut findings = Vec::new();
    if doc.package.is_none() && !doc.rules.is_empty() {
        findings.push(AuditFinding {
            title: "Missing package declaration".into(),
            severity: Severity::Medium,
            subject: "policy".into(),
            detail: "Rego policy declares rules without a package namespace.".into(),
        });
    }
    let has_allow_rule = doc.rules.iter().any(|r| r.name == "allow");
    let has_default_allow_false = doc
        .defaults
        .iter()
        .any(|(name, val)| name == "allow" && val.trim() == "false");
    let has_default_allow_true = doc
        .defaults
        .iter()
        .any(|(name, val)| name == "allow" && val.trim() == "true");
    if has_default_allow_true {
        findings.push(AuditFinding {
            title: "Default allow is true".into(),
            severity: Severity::High,
            subject: "default allow".into(),
            detail: "Setting default allow := true fails open when no deny condition triggers."
                .into(),
        });
    } else if has_allow_rule && !has_default_allow_false {
        findings.push(AuditFinding {
            title: "Missing default deny rule".into(),
            severity: Severity::Medium,
            subject: "allow".into(),
            detail: "Declare `default allow := false` so unlisted inputs fail closed.".into(),
        });
    }
    for rule in &doc.rules {
        if rule.unconditional_true {
            findings.push(AuditFinding {
                title: "Unconditional allow rule".into(),
                severity: Severity::High,
                subject: rule.entity_id.clone(),
                detail: format!(
                    "Rule `{}` unconditionally evaluates allow to true.",
                    rule.head
                ),
            });
        }
    }

    let mut by_id: BTreeMap<String, ExtractedEntity> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for rule in &doc.rules {
        if let Some(existing) = by_id.get_mut(&rule.entity_id) {
            for r in &rule.references {
                if !existing.references.contains(r) {
                    existing.references.push(r.clone());
                }
            }
        } else {
            order.push(rule.entity_id.clone());
            by_id.insert(
                rule.entity_id.clone(),
                ExtractedEntity {
                    kind: "rule".into(),
                    id: rule.entity_id.clone(),
                    anchor: Some(entity_anchor_id("rule", &rule.entity_id)),
                    label: Some(rule.head.clone()),
                    references: rule.references.clone(),
                },
            );
        }
    }
    let entities = order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect();
    (findings, entities)
}

pub(super) fn render_rego(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let doc = parse_rego_core(source)?;
    let (findings, _) = analyze_rego(&doc);
    let default_title = match doc.package.as_deref() {
        Some(pkg) => format!("Rego: {pkg}"),
        None => "Rego Policy".to_owned(),
    };
    let title = nonempty_attr(attrs, "title").unwrap_or(default_title);

    let mut seen_rule_ids = BTreeSet::new();
    let mut rule_entries = Vec::with_capacity(doc.rules.len());
    let mut rule_entry_ids = Vec::with_capacity(doc.rules.len());
    for rule in &doc.rules {
        let row_id = seen_rule_ids
            .insert(rule.entity_id.clone())
            .then(|| entity_anchor_id("rule", &rule.entity_id));
        rule_entry_ids.push(row_id);
        rule_entries.push(Entry {
            name: rule.entity_id.clone(),
            cells: vec![
                Cell::Text(rule.kind.to_owned()),
                Cell::Text(rule.head.clone()),
                Cell::Text(rule.condition_summary.clone()),
                Cell::Text(rule.references.join(", ")),
            ],
        });
    }

    let default_entries: Vec<Entry> = doc
        .defaults
        .iter()
        .map(|(name, val)| Entry {
            name: name.clone(),
            cells: vec![Cell::Text(val.clone())],
        })
        .collect();

    let import_entries: Vec<Entry> = doc
        .imports
        .iter()
        .map(|imp| Entry {
            name: imp.clone(),
            cells: Vec::new(),
        })
        .collect();

    let mut sections = Vec::new();
    if !rule_entries.is_empty() {
        sections.push(
            crate::disclosure::Section::new(
                "Rules",
                &["Rule", "Kind", "Header", "Conditions", "References"],
                rule_entries,
            )
            .with_entry_ids(rule_entry_ids),
        );
    }
    push_section(
        &mut sections,
        "Defaults",
        &["Name", "Value"],
        default_entries,
    );
    push_section(&mut sections, "Imports", &["Import"], import_entries);
    if let Some(sec) = findings_section("Audit Findings", "Rule", &findings) {
        sections.push(sec);
    }

    let pkg_str = doc.package.as_deref().unwrap_or("(none)");
    let rule_count = doc.rules.len().to_string();
    let import_count = doc.imports.len().to_string();
    let findings_summary = findings_summary_count(findings.len());
    let overview = [
        ("Package", pkg_str),
        ("Rules", rule_count.as_str()),
        ("Imports", import_count.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    Ok(spec_layout
        .view(&title, source, "rego", "rego")
        .render(&overview, &sections))
}

pub(super) fn summarize_rego_plain_text(source: &str) -> Option<String> {
    let doc = parse_rego_core(source).ok()?;
    let (findings, _) = analyze_rego(&doc);
    let pkg = doc.package.as_deref().unwrap_or("(no package)");
    let mut out = format!("[Rego Policy] package {pkg} ({} rules)", doc.rules.len());
    for (name, val) in &doc.defaults {
        let _ = write!(out, "\nDefault: {name} := {val}");
    }
    for rule in doc.rules.iter().take(40) {
        let _ = write!(
            out,
            "\nRule {}: {} => {}",
            rule.entity_id, rule.head, rule.condition_summary
        );
    }
    for finding in findings.iter().take(12) {
        let _ = write!(
            out,
            "\nFinding [{}]: {} ({})",
            finding.severity.label(),
            finding.title,
            finding.subject
        );
    }
    Some(out)
}

pub(super) fn extract_rego(source: &str) -> SpecBlockExtraction {
    match parse_rego_core(source) {
        Ok(doc) => {
            let (findings, entities) = analyze_rego(&doc);
            let title = doc
                .package
                .as_ref()
                .map(|p| format!("Rego: {p}"))
                .or_else(|| Some("Rego Policy".to_owned()));
            let rules_json: Vec<_> = doc
                .rules
                .iter()
                .map(|r| {
                    json!({
                        "name": r.name,
                        "id": r.entity_id,
                        "kind": r.kind,
                        "head": r.head,
                        "conditions": r.condition_summary,
                        "unconditional_true": r.unconditional_true,
                        "references": r.references,
                    })
                })
                .collect();
            let defaults_json: Vec<_> = doc
                .defaults
                .iter()
                .map(|(k, v)| json!({ "name": k, "value": v }))
                .collect();
            SpecBlockExtraction::ok(
                title,
                entities,
                findings_to_extract(&findings),
                json!({
                    "package": doc.package,
                    "imports": doc.imports,
                    "defaults": defaults_json,
                    "rules": rules_json,
                }),
            )
        }
        Err(err) => SpecBlockExtraction::from_error(err),
    }
}

fn analyze_cedar(doc: &ParsedCedarDoc) -> (Vec<AuditFinding>, Vec<ExtractedEntity>) {
    let mut findings = Vec::new();
    let mut id_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for pol in &doc.policies {
        if let Some(ref eid) = pol.explicit_id {
            *id_counts.entry(eid.as_str()).or_insert(0) += 1;
        }
    }
    for (eid, count) in id_counts {
        if count > 1 {
            findings.push(AuditFinding {
                title: "Duplicate Cedar @id annotation".into(),
                severity: Severity::Medium,
                subject: eid.to_owned(),
                detail: format!("Cedar policy ID `{eid}` appears {count} times."),
            });
        }
    }

    for pol in &doc.policies {
        if pol.effect == "permit" {
            if pol.principal_unbounded
                && pol.resource_unbounded
                && pol.when_clause.is_none()
                && pol.unless_clause.is_none()
            {
                findings.push(AuditFinding {
                    title: "Unrestricted permit policy".into(),
                    severity: Severity::High,
                    subject: pol.id.clone(),
                    detail: "permit(principal, action, resource) without scope bounds or conditions allows unrestricted access.".into(),
                });
            } else if (pol.principal_unbounded || pol.resource_unbounded)
                && pol.when_clause.is_none()
            {
                findings.push(AuditFinding {
                    title: "Broad permit scope without when guard".into(),
                    severity: Severity::Medium,
                    subject: pol.id.clone(),
                    detail: "Permit policy leaves principal or resource unbounded without a `when` guard.".into(),
                });
            }
        }
    }

    let mut by_id: BTreeMap<String, ExtractedEntity> = BTreeMap::new();
    let mut order = Vec::new();
    for pol in &doc.policies {
        let summary_label = format!(
            "{}({}, {}, {})",
            pol.effect, pol.principal, pol.action, pol.resource
        );
        if let Some(existing) = by_id.get_mut(&pol.id) {
            for r in &pol.references {
                if !existing.references.contains(r) {
                    existing.references.push(r.clone());
                }
            }
        } else {
            order.push(pol.id.clone());
            by_id.insert(
                pol.id.clone(),
                ExtractedEntity {
                    kind: "rule".into(),
                    id: pol.id.clone(),
                    anchor: Some(entity_anchor_id("rule", &pol.id)),
                    label: Some(summary_label),
                    references: pol.references.clone(),
                },
            );
        }
    }
    let entities = order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect();
    (findings, entities)
}

pub(super) fn render_cedar(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let doc = parse_cedar_core(source)?;
    let (findings, _) = analyze_cedar(&doc);
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Cedar Policies".to_owned());

    let mut seen_ids = BTreeSet::new();
    let mut entries = Vec::with_capacity(doc.policies.len());
    let mut entry_ids = Vec::with_capacity(doc.policies.len());
    let mut permits = 0usize;
    let mut forbids = 0usize;
    for pol in &doc.policies {
        if pol.effect == "permit" {
            permits += 1;
        } else {
            forbids += 1;
        }
        let row_id = seen_ids
            .insert(pol.id.clone())
            .then(|| entity_anchor_id("rule", &pol.id));
        entry_ids.push(row_id);
        let mut cond_parts = Vec::new();
        if let Some(ref w) = pol.when_clause {
            cond_parts.push(format!("when {{ {w} }}"));
        }
        if let Some(ref u) = pol.unless_clause {
            cond_parts.push(format!("unless {{ {u} }}"));
        }
        let cond_text = if cond_parts.is_empty() {
            "-".to_owned()
        } else {
            cond_parts.join(" ")
        };
        entries.push(Entry {
            name: pol.id.clone(),
            cells: vec![
                Cell::Text(pol.effect.to_owned()),
                Cell::Text(pol.principal.clone()),
                Cell::Text(pol.action.clone()),
                Cell::Text(pol.resource.clone()),
                Cell::Text(cond_text),
            ],
        });
    }

    let mut sections = Vec::new();
    sections.push(
        crate::disclosure::Section::new(
            "Policies",
            &[
                "Policy",
                "Effect",
                "Principal",
                "Action",
                "Resource",
                "Conditions",
            ],
            entries,
        )
        .with_entry_ids(entry_ids),
    );
    if let Some(sec) = findings_section("Audit Findings", "Policy", &findings) {
        sections.push(sec);
    }

    let total_str = doc.policies.len().to_string();
    let permit_str = permits.to_string();
    let forbid_str = forbids.to_string();
    let findings_summary = findings_summary_count(findings.len());
    let overview = [
        ("Policies", total_str.as_str()),
        ("Permits", permit_str.as_str()),
        ("Forbids", forbid_str.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    Ok(spec_layout
        .view(&title, source, "cedar", "cedar")
        .render(&overview, &sections))
}

pub(super) fn summarize_cedar_plain_text(source: &str) -> Option<String> {
    let doc = parse_cedar_core(source).ok()?;
    let (findings, _) = analyze_cedar(&doc);
    let mut out = format!("[Cedar Policies] ({} statements)", doc.policies.len());
    for pol in doc.policies.iter().take(40) {
        let _ = write!(
            out,
            "\nPolicy {}: {}({}, {}, {})",
            pol.id, pol.effect, pol.principal, pol.action, pol.resource
        );
        if let Some(ref w) = pol.when_clause {
            let _ = write!(out, " when {{{w}}}");
        }
        if let Some(ref u) = pol.unless_clause {
            let _ = write!(out, " unless {{{u}}}");
        }
    }
    for finding in findings.iter().take(12) {
        let _ = write!(
            out,
            "\nFinding [{}]: {} ({})",
            finding.severity.label(),
            finding.title,
            finding.subject
        );
    }
    Some(out)
}

pub(super) fn extract_cedar(source: &str) -> SpecBlockExtraction {
    match parse_cedar_core(source) {
        Ok(doc) => {
            let (findings, entities) = analyze_cedar(&doc);
            let title = (doc.policies.len() == 1)
                .then(|| format!("Cedar: {}", doc.policies[0].id))
                .or_else(|| Some("Cedar Policies".to_owned()));
            let list: Vec<_> = doc
                .policies
                .iter()
                .map(|p| {
                    json!({
                        "id": p.id,
                        "effect": p.effect,
                        "principal": p.principal,
                        "action": p.action,
                        "resource": p.resource,
                        "when": p.when_clause,
                        "unless": p.unless_clause,
                        "annotations": p.annotations.iter().map(|(k, v)| json!({"name": k, "value": v})).collect::<Vec<_>>(),
                        "references": p.references,
                    })
                })
                .collect();
            SpecBlockExtraction::ok(
                title,
                entities,
                findings_to_extract(&findings),
                json!({ "policies": list }),
            )
        }
        Err(err) => SpecBlockExtraction::from_error(err),
    }
}

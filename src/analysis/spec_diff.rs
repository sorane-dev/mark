// SPDX-License-Identifier: MIT OR Apache-2.0

//! Semantic specification diff (`sorane-mark/spec-diff/v1`).
//!
//! Compares two Markdown documents via [`crate::extract_specs`] without
//! maintaining separate parsers, classifying entity and block changes into
//! `breaking`, `behavioral`, and `non-breaking`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    MetadataError, RenderOptions,
    analysis::spec_extract::{ExtractedEntity, ExtractedSpec, extract_specs},
};

/// Schema identifier emitted by [`diff_specs`].
pub const SPEC_DIFF_SCHEMA_VERSION: &str = "sorane-mark/spec-diff/v1";

/// Impact classification for a specification change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiffSeverity {
    /// Removing contracts/requirements/entities or tightening normative constraints.
    Breaking,
    /// Modifying normative, policy, decision, or API behavior without outright removal.
    Behavioral,
    /// Additions or purely informational changes.
    NonBreaking,
}

impl DiffSeverity {
    fn label(self) -> &'static str {
        match self {
            Self::Breaking => "breaking",
            Self::Behavioral => "behavioral",
            Self::NonBreaking => "non-breaking",
        }
    }
}

/// Kind of structural change between before and after documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
}

impl ChangeKind {
    fn label(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Modified => "modified",
        }
    }
}

/// Semantic diff record for a single declared entity.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpecEntityDiff {
    pub spec_kind: String,
    pub entity_kind: String,
    pub id: String,
    pub change: ChangeKind,
    pub severity: DiffSeverity,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<Value>,
}

/// Semantic diff record for a specification fence block.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpecBlockDiff {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub change: ChangeKind,
    pub severity: DiffSeverity,
    pub summary: String,
}

/// Aggregate change counts across entity and block diffs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SpecDiffSummary {
    pub total_changes: usize,
    pub breaking: usize,
    pub behavioral: usize,
    pub non_breaking: usize,
    pub added: usize,
    pub removed: usize,
    pub modified: usize,
}

/// Complete semantic diff output comparing two soraneMark documents.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpecDiffReport {
    pub schema_version: &'static str,
    pub has_breaking_changes: bool,
    pub summary: SpecDiffSummary,
    pub entity_changes: Vec<SpecEntityDiff>,
    pub block_changes: Vec<SpecBlockDiff>,
}

fn is_breaking_on_removal_entity(entity_kind: &str) -> bool {
    matches!(
        entity_kind,
        "endpoint"
            | "operation"
            | "schema"
            | "requirement"
            | "article"
            | "rule"
            | "control"
            | "access-rule"
            | "field"
            | "dataset"
            | "dataset-table"
            | "slo"
            | "policy"
            | "policy-ref"
            | "tool"
            | "skill"
            | "event"
            | "model"
            | "decision"
            | "adr"
            | "form"
            | "screen"
            | "workflow"
            | "segment"
            | "reference"
            | "error_code"
            | "limit"
            | "algorithm"
            | "glyph"
    )
}

fn is_normative_or_contract_spec(spec_kind: &str) -> bool {
    matches!(
        spec_kind,
        "requirement"
            | "algorithm"
            | "error-codes"
            | "limits"
            | "compat-matrix"
            | "glyph-table"
            | "law"
            | "egov-law"
            | "law-provision"
            | "akoma-ntoso"
            | "akn"
            | "openapi"
            | "asyncapi"
            | "graphql"
            | "decision"
            | "rego"
            | "opa"
            | "cedar"
            | "oscal"
            | "table-schema"
            | "csvw"
            | "form-spec"
            | "application-form"
            | "dcat"
            | "dcat-ap"
            | "dpia"
            | "pia"
            | "ocds"
            | "open-contracting"
            | "policy"
            | "policy-list"
            | "openslo"
            | "mcp-tools"
            | "mcp"
            | "a2a-card"
            | "agent-card"
            | "cloudevents"
            | "cloudevent"
            | "bilingual"
            | "parallel-text"
    )
}

fn find_entity_record<'a>(data: Option<&'a Value>, id: &str) -> Option<&'a Value> {
    let root = data?;
    fn search<'a>(val: &'a Value, id: &str, depth: usize) -> Option<&'a Value> {
        if depth > 6 {
            return None;
        }
        match val {
            Value::Array(arr) => {
                for item in arr {
                    if let Some(obj) = item.as_object() {
                        for key in ["id", "eId", "eid", "name", "ocid", "operationId"] {
                            if obj.get(key).and_then(Value::as_str) == Some(id) {
                                return Some(item);
                            }
                        }
                    }
                    if let Some(found) = search(item, id, depth + 1) {
                        return Some(found);
                    }
                }
                None
            }
            Value::Object(map) => {
                for (_, v) in map {
                    if let Some(found) = search(v, id, depth + 1) {
                        return Some(found);
                    }
                }
                None
            }
            _ => None,
        }
    }
    search(root, id, 0)
}

fn strip_spans(val: &Value) -> Value {
    match val {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                if k == "span" {
                    continue;
                }
                out.insert(k.clone(), strip_spans(v));
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(strip_spans).collect()),
        other => other.clone(),
    }
}

fn entity_snapshot(entity: &ExtractedEntity, spec: &ExtractedSpec) -> Value {
    let record = find_entity_record(spec.data.as_ref(), &entity.id).map(strip_spans);
    let mut map = serde_json::Map::new();
    if let Some(ref label) = entity.label {
        map.insert("label".into(), Value::String(label.clone()));
    }
    if !entity.references.is_empty() {
        map.insert("references".into(), json!(entity.references));
    }
    if let Some(rec) = record {
        map.insert("record".into(), rec);
    }
    Value::Object(map)
}

fn normative_level(val: &Value) -> Option<&str> {
    val.get("record")
        .and_then(|r| r.get("level"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn is_required_flag(val: &Value) -> Option<bool> {
    val.get("record")
        .and_then(|r| r.get("required"))
        .and_then(Value::as_bool)
}

fn record_type(val: &Value) -> Option<&str> {
    val.get("record")
        .and_then(|r| r.get("type"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn classify_modified_entity(spec_kind: &str, before: &Value, after: &Value) -> DiffSeverity {
    if let (Some(b_lvl), Some(a_lvl)) = (normative_level(before), normative_level(after))
        && !b_lvl.eq_ignore_ascii_case(a_lvl)
    {
        return DiffSeverity::Breaking;
    }
    if is_required_flag(before) != is_required_flag(after) {
        return DiffSeverity::Breaking;
    }
    if let (Some(b_ty), Some(a_ty)) = (record_type(before), record_type(after))
        && b_ty != a_ty
    {
        return DiffSeverity::Breaking;
    }
    if is_normative_or_contract_spec(spec_kind) {
        DiffSeverity::Behavioral
    } else {
        DiffSeverity::NonBreaking
    }
}

fn record_summary(summary: &mut SpecDiffSummary, change: ChangeKind, severity: DiffSeverity) {
    summary.total_changes += 1;
    match change {
        ChangeKind::Added => summary.added += 1,
        ChangeKind::Removed => summary.removed += 1,
        ChangeKind::Modified => summary.modified += 1,
    }
    match severity {
        DiffSeverity::Breaking => summary.breaking += 1,
        DiffSeverity::Behavioral => summary.behavioral += 1,
        DiffSeverity::NonBreaking => summary.non_breaking += 1,
    }
}

fn collect_entities(specs: &[ExtractedSpec]) -> BTreeMap<(String, String, String), Value> {
    let mut map = BTreeMap::new();
    for spec in specs {
        for entity in &spec.entities {
            let key = (spec.kind.clone(), entity.kind.clone(), entity.id.clone());
            map.entry(key)
                .or_insert_with(|| entity_snapshot(entity, spec));
        }
    }
    map
}

fn collect_blocks(specs: &[ExtractedSpec]) -> BTreeMap<(String, String), (Option<String>, Value)> {
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut map = BTreeMap::new();
    for spec in specs {
        let base = spec.title.clone().unwrap_or_default();
        let entry_idx = counts.entry((spec.kind.clone(), base.clone())).or_insert(0);
        let key_label = if *entry_idx == 0 {
            base.clone()
        } else {
            format!("{base}#{}", *entry_idx + 1)
        };
        *entry_idx += 1;
        let normalized = spec.data.as_ref().map(strip_spans).unwrap_or(Value::Null);
        map.insert(
            (spec.kind.clone(), key_label),
            (spec.title.clone(), normalized),
        );
    }
    map
}

/// Compare two soraneMark documents semantically using [`extract_specs`].
pub fn diff_specs(
    before_source: &str,
    after_source: &str,
    options: &RenderOptions,
) -> Result<SpecDiffReport, MetadataError> {
    let before_doc = extract_specs(before_source, options)?;
    let after_doc = extract_specs(after_source, options)?;

    let before_entities = collect_entities(&before_doc.specs);
    let after_entities = collect_entities(&after_doc.specs);

    let mut entity_changes = Vec::new();
    let mut summary = SpecDiffSummary::default();

    for (key, b_val) in &before_entities {
        let (spec_kind, entity_kind, id) = key;
        match after_entities.get(key) {
            None => {
                let severity = if is_breaking_on_removal_entity(entity_kind) {
                    DiffSeverity::Breaking
                } else {
                    DiffSeverity::Behavioral
                };
                record_summary(&mut summary, ChangeKind::Removed, severity);
                entity_changes.push(SpecEntityDiff {
                    spec_kind: spec_kind.clone(),
                    entity_kind: entity_kind.clone(),
                    id: id.clone(),
                    change: ChangeKind::Removed,
                    severity,
                    summary: format!("Removed {entity_kind} `{id}` from `{spec_kind}`"),
                    before: Some(b_val.clone()),
                    after: None,
                });
            }
            Some(a_val) if a_val != b_val => {
                let severity = classify_modified_entity(spec_kind, b_val, a_val);
                let mut reason = format!("Modified {entity_kind} `{id}` in `{spec_kind}`");
                if let (Some(bl), Some(al)) = (normative_level(b_val), normative_level(a_val))
                    && !bl.eq_ignore_ascii_case(al)
                {
                    let _ = write!(reason, " (level: {bl} -> {al})");
                }
                record_summary(&mut summary, ChangeKind::Modified, severity);
                entity_changes.push(SpecEntityDiff {
                    spec_kind: spec_kind.clone(),
                    entity_kind: entity_kind.clone(),
                    id: id.clone(),
                    change: ChangeKind::Modified,
                    severity,
                    summary: reason,
                    before: Some(b_val.clone()),
                    after: Some(a_val.clone()),
                });
            }
            Some(_) => {}
        }
    }

    for (key, a_val) in &after_entities {
        if before_entities.contains_key(key) {
            continue;
        }
        let (spec_kind, entity_kind, id) = key;
        let severity = DiffSeverity::NonBreaking;
        record_summary(&mut summary, ChangeKind::Added, severity);
        entity_changes.push(SpecEntityDiff {
            spec_kind: spec_kind.clone(),
            entity_kind: entity_kind.clone(),
            id: id.clone(),
            change: ChangeKind::Added,
            severity,
            summary: format!("Added {entity_kind} `{id}` in `{spec_kind}`"),
            before: None,
            after: Some(a_val.clone()),
        });
    }

    let before_blocks = collect_blocks(&before_doc.specs);
    let after_blocks = collect_blocks(&after_doc.specs);
    let mut block_changes = Vec::new();

    for (key, (title, b_data)) in &before_blocks {
        let (kind, label) = key;
        let disp = if label.is_empty() {
            kind.as_str()
        } else {
            label.as_str()
        };
        match after_blocks.get(key) {
            None => {
                let severity = DiffSeverity::Breaking;
                record_summary(&mut summary, ChangeKind::Removed, severity);
                block_changes.push(SpecBlockDiff {
                    kind: kind.clone(),
                    title: title.clone(),
                    change: ChangeKind::Removed,
                    severity,
                    summary: format!("Removed `{kind}` specification block ({disp})"),
                });
            }
            Some((_, a_data)) if a_data != b_data => {
                let severity = if is_normative_or_contract_spec(kind) {
                    DiffSeverity::Behavioral
                } else {
                    DiffSeverity::NonBreaking
                };
                record_summary(&mut summary, ChangeKind::Modified, severity);
                block_changes.push(SpecBlockDiff {
                    kind: kind.clone(),
                    title: title.clone(),
                    change: ChangeKind::Modified,
                    severity,
                    summary: format!("Modified `{kind}` specification block ({disp})"),
                });
            }
            Some(_) => {}
        }
    }

    for (key, (title, _)) in &after_blocks {
        if before_blocks.contains_key(key) {
            continue;
        }
        let (kind, label) = key;
        let disp = if label.is_empty() {
            kind.as_str()
        } else {
            label.as_str()
        };
        let severity = DiffSeverity::NonBreaking;
        record_summary(&mut summary, ChangeKind::Added, severity);
        block_changes.push(SpecBlockDiff {
            kind: kind.clone(),
            title: title.clone(),
            change: ChangeKind::Added,
            severity,
            summary: format!("Added `{kind}` specification block ({disp})"),
        });
    }

    Ok(SpecDiffReport {
        schema_version: SPEC_DIFF_SCHEMA_VERSION,
        has_breaking_changes: summary.breaking > 0,
        summary,
        entity_changes,
        block_changes,
    })
}

/// Format a [`SpecDiffReport`] as a concise Markdown changelog suitable for PR descriptions.
pub fn diff_specs_to_markdown(report: &SpecDiffReport) -> String {
    let mut out = String::from("## Semantic Specification Diff\n\n");
    let _ = writeln!(
        out,
        "- **Total changes**: {} (breaking: {}, behavioral: {}, non-breaking: {})",
        report.summary.total_changes,
        report.summary.breaking,
        report.summary.behavioral,
        report.summary.non_breaking,
    );
    let _ = writeln!(
        out,
        "- **Breakdown**: +{} added, -{} removed, ~{} modified\n",
        report.summary.added, report.summary.removed, report.summary.modified,
    );
    if report.entity_changes.is_empty() && report.block_changes.is_empty() {
        out.push_str("No semantic specification changes detected.\n");
        return out;
    }
    if !report.entity_changes.is_empty() {
        out.push_str("### Entity Changes\n\n");
        out.push_str("| Severity | Change | Spec | Entity | ID | Summary |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- |\n");
        for item in &report.entity_changes {
            let _ = writeln!(
                out,
                "| {} | {} | `{}` | `{}` | `{}` | {} |",
                item.severity.label(),
                item.change.label(),
                item.spec_kind,
                item.entity_kind,
                item.id,
                item.summary.replace('|', "\\|"),
            );
        }
        out.push('\n');
    }
    if !report.block_changes.is_empty() {
        out.push_str("### Block Changes\n\n");
        out.push_str("| Severity | Change | Kind | Title | Summary |\n");
        out.push_str("| --- | --- | --- | --- | --- |\n");
        for item in &report.block_changes {
            let title = item.title.as_deref().unwrap_or("");
            let _ = writeln!(
                out,
                "| {} | {} | `{}` | {} | {} |",
                item.severity.label(),
                item.change.label(),
                item.kind,
                title.replace('|', "\\|"),
                item.summary.replace('|', "\\|"),
            );
        }
    }
    out
}

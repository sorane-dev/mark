// SPDX-License-Identifier: MIT OR Apache-2.0

//! Typed structured specification extraction (`sorane-mark/specs/v1`).
//!
//! Reuses the same edition selection, variable expansion, include resolution,
//! and parser models as [`crate::analyze()`] and [`crate::render()`] without
//! maintaining duplicate parsers.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    Metadata, MetadataError, RenderOptions,
    analysis::analyze::{AnalyzedFence, TextSpan, analyze_internal},
    analysis::policy::{parse_policy_fence, parse_policy_refs_fence},
    fence::{parse_xml, resolve_spec_fence},
    metadata::parse_json_or_yaml_value,
    sheet::parse_sheet_fence,
    util::has_japanese,
    visuals::{parse_annotated_image_fence, parse_era_timeline_fence},
};

pub(crate) mod policy_core;

/// Schema identifier emitted by [`extract_specs`].
pub const SPECS_SCHEMA_VERSION: &str = "sorane-mark/specs/v1";

/// Structured specification extraction output for a single Markdown document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExtractedSpecsDocument {
    pub schema_version: &'static str,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Metadata>,
    pub specs: Vec<ExtractedSpec>,
    pub summary: ExtractedSpecsSummary,
}

/// Summary counts across all recognized specification fences in a document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ExtractedSpecsSummary {
    pub total_specs: usize,
    pub parsed_specs: usize,
    pub error_specs: usize,
    pub by_kind: BTreeMap<String, usize>,
    pub entity_count: usize,
}

/// Extracted structured payload for a single specification fence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExtractedSpec {
    pub kind: String,
    pub language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub span: TextSpan,
    pub entities: Vec<ExtractedEntity>,
    pub findings: Vec<ExtractedFinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A named domain entity declared inside a specification block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExtractedEntity {
    pub kind: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
}

/// An audit finding emitted while validating a specification block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExtractedFinding {
    pub severity: String,
    pub title: String,
    pub subject: String,
    pub detail: String,
}

#[derive(Default)]
pub(crate) struct SpecBlockExtraction {
    pub(crate) title: Option<String>,
    pub(crate) entities: Vec<ExtractedEntity>,
    pub(crate) findings: Vec<ExtractedFinding>,
    pub(crate) data: Option<Value>,
    pub(crate) error: Option<String>,
}

impl SpecBlockExtraction {
    pub(crate) fn ok(
        title: Option<String>,
        entities: Vec<ExtractedEntity>,
        findings: Vec<ExtractedFinding>,
        data: Value,
    ) -> Self {
        Self {
            title,
            entities,
            findings,
            data: Some(data),
            error: None,
        }
    }

    pub(crate) fn from_error(message: impl Into<String>) -> Self {
        Self {
            title: None,
            entities: Vec::new(),
            findings: Vec::new(),
            data: None,
            error: Some(message.into()),
        }
    }
}

/// Normalize an identifier into a deterministic HTML anchor suffix safe for `Anchors::valid_id`.
pub(crate) fn sanitize_anchor_token(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.') {
            out.push(ch);
            prev_dash = false;
        } else if matches!(ch, '-' | '/' | '#' | ':') || ch.is_whitespace() {
            if !out.is_empty() && !prev_dash {
                out.push('-');
                prev_dash = true;
            }
        } else if !ch.is_ascii() && ch.is_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() { "item".into() } else { out }
}

/// Valid typed entity reference prefixes accepted inside `[[prefix:id]]`.
pub const ENTITY_REF_PREFIXES: &[&str] = &[
    "law", "req", "policy", "ctrl", "op", "wf", "rule", "decision", "adr", "test", "screen",
    "threat", "model", "dataset", "tool", "skill", "slo", "event", "ref", "err", "algo", "issue",
    "glyph",
];

/// Map any extracted entity kind (or short prefix) to its canonical `[[prefix:id]]` prefix.
pub fn entity_prefix_for_kind(kind: &str) -> &'static str {
    match kind {
        "article" | "law" => "law",
        "requirement" | "req" | "conformance" => "req",
        "policy" | "policy-ref" => "policy",
        "control" | "ctrl" | "component" | "access-rule" => "ctrl",
        "operation" | "endpoint" | "op" => "op",
        "workflow" | "wf" => "wf",
        "rule" => "rule",
        "decision" => "decision",
        "adr" => "adr",
        "test-vector" | "test" | "scenario" => "test",
        "screen" | "form" => "screen",
        "threat" | "vulnerability" | "finding" => "threat",
        "model" => "model",
        "dataset" | "dataset-table" => "dataset",
        "tool" => "tool",
        "skill" => "skill",
        "slo" => "slo",
        "event" => "event",
        "error_code" | "error-code" | "err" => "err",
        "algorithm" | "algo" => "algo",
        "issue" => "issue",
        "glyph" => "glyph",
        "reference" | "ref" | "limit" => "ref",
        "term" => "term",
        _ => "ref",
    }
}

/// Compute the canonical HTML anchor ID for a typed specification entity or reference prefix.
pub(crate) fn entity_anchor_id(kind: &str, id: &str) -> String {
    let prefix = entity_prefix_for_kind(kind);
    let raw = if prefix == "algo" {
        id.strip_prefix("algo:").unwrap_or(id)
    } else {
        id
    };
    let tok = sanitize_anchor_token(raw);
    match prefix {
        "policy" => crate::analysis::policy::policy_anchor_id(id),
        "test" => format!("tv-{tok}"),
        "algo" => format!("algo:{tok}"),
        _ => format!("{prefix}-{tok}"),
    }
}

/// Core-only lightweight scan of declared spec entities across document fences.
///
/// Operates identically whether `feature = "spec-core"` is enabled or not,
/// allowing `PreparedDocument`, `core.wasm`, and `sorane-lsp` to share one target table.
pub fn scan_document_entities(fences: &[AnalyzedFence]) -> Vec<(ExtractedEntity, TextSpan)> {
    let mut out = Vec::new();
    for fence in fences {
        let Some((resolved, attrs)) = resolve_spec_fence(&fence.info) else {
            continue;
        };
        for entity in scan_fence_entities_core(resolved.canonical, &fence.source, attrs) {
            out.push((entity, fence.span.clone()));
        }
    }
    out
}

/// Core-only entity scan across document fences and spec directives (`:::requirement`, `:::issue`, `:::algorithm`).
pub fn scan_source_entities(
    source: &str,
    fences: &[AnalyzedFence],
) -> Vec<(ExtractedEntity, TextSpan)> {
    let mut out = scan_document_entities(fences);
    let line_index = crate::analysis::analyze::LineIndex::new(source);
    for req in crate::myst::scan_requirement_directives(source) {
        let anchor = entity_anchor_id("requirement", &req.id);
        let span = line_index.span_of(req.start, req.end);
        out.push((
            ExtractedEntity {
                kind: "requirement".into(),
                id: req.id,
                anchor: Some(anchor),
                label: req.title,
                references: req.basis,
            },
            span,
        ));
    }
    let (issues, algorithms) = crate::myst::scan_issue_and_algorithm_directives(source);
    for issue in issues {
        let anchor = entity_anchor_id("issue", &issue.id);
        let span = line_index.span_of(issue.start, issue.end);
        out.push((
            ExtractedEntity {
                kind: "issue".into(),
                id: issue.id,
                anchor: Some(anchor),
                label: issue.title,
                references: Vec::new(),
            },
            span,
        ));
    }
    for algo in algorithms {
        let anchor = entity_anchor_id("algorithm", &algo.id);
        let span = line_index.span_of(algo.start, algo.end);
        out.push((
            ExtractedEntity {
                kind: "algorithm".into(),
                id: algo.id,
                anchor: Some(anchor),
                label: algo.title,
                references: Vec::new(),
            },
            span,
        ));
    }
    out
}

pub(crate) fn scan_fence_entities_core(
    canonical: &str,
    source: &str,
    attrs: &str,
) -> Vec<ExtractedEntity> {
    let mut entities = Vec::new();
    match canonical {
        "policy" | "policy-list" => {
            if let Ok(items) = parse_policy_fence(source) {
                for item in items {
                    entities.push(ExtractedEntity {
                        kind: "policy".into(),
                        anchor: Some(entity_anchor_id("policy", &item.id)),
                        id: item.id,
                        label: Some(item.title),
                        references: item.refs,
                    });
                }
            }
        }
        "egov-law" | "law-provision" | "akoma-ntoso" => {
            scan_law_entities_core(source, &mut entities);
        }
        "traceability" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(reqs) = val.get("requirements").and_then(Value::as_array)
            {
                for req in reqs {
                    if let Some(id) = str_field(req, &["id"]) {
                        let label = str_field(req, &["title"]);
                        let mut references = str_list_field(req, &["decisions"]);
                        references.extend(str_list_field(req, &["tests"]));
                        entities.push(ExtractedEntity {
                            kind: "requirement".into(),
                            anchor: Some(entity_anchor_id("requirement", &id)),
                            id,
                            label,
                            references,
                        });
                    }
                }
            }
        }
        "decision-table" | "dmn" => {
            scan_decision_entities_core(source, &mut entities);
        }
        "openapi" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(paths) = val.get("paths").and_then(Value::as_object)
            {
                for (path, path_item) in paths {
                    let Some(methods) = path_item.as_object() else {
                        continue;
                    };
                    for (method, op_val) in methods {
                        let upper = method.to_ascii_uppercase();
                        if !matches!(
                            upper.as_str(),
                            "GET"
                                | "POST"
                                | "PUT"
                                | "PATCH"
                                | "DELETE"
                                | "HEAD"
                                | "OPTIONS"
                                | "TRACE"
                        ) {
                            continue;
                        }
                        let id = str_field(op_val, &["operationId"])
                            .unwrap_or_else(|| format!("{upper} {path}"));
                        let label = str_field(op_val, &["summary"])
                            .or_else(|| Some(format!("{upper} {path}")));
                        entities.push(ExtractedEntity {
                            kind: "operation".into(),
                            anchor: Some(entity_anchor_id("operation", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "arazzo" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(wfs) = val.get("workflows").and_then(Value::as_array)
            {
                for (idx, wf) in wfs.iter().enumerate() {
                    let id = str_field(wf, &["workflowId"])
                        .unwrap_or_else(|| format!("workflow-{}", idx + 1));
                    let label = str_field(wf, &["summary", "description"]);
                    entities.push(ExtractedEntity {
                        kind: "workflow".into(),
                        anchor: Some(entity_anchor_id("workflow", &id)),
                        id,
                        label,
                        references: Vec::new(),
                    });
                }
            }
        }
        "oscal" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                scan_oscal_entities_core(&val, &mut entities);
            }
        }
        "csaf" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                if let Some(vulns) = val.get("vulnerabilities").and_then(Value::as_array) {
                    for v in vulns {
                        if let Some(id) = str_field(v, &["cve", "id", "title"]) {
                            let label = str_field(v, &["title", "notes"]);
                            entities.push(ExtractedEntity {
                                kind: "vulnerability".into(),
                                anchor: Some(entity_anchor_id("vulnerability", &id)),
                                id,
                                label,
                                references: Vec::new(),
                            });
                        }
                    }
                }
                if let Some(tree) = val.get("product_tree") {
                    scan_csaf_products_core(tree, &mut entities);
                }
            }
        }
        "slsa" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let target = val.get("predicate").unwrap_or(&val);
                if let Some(subjects) = val
                    .get("subject")
                    .or_else(|| target.get("subject"))
                    .and_then(Value::as_array)
                {
                    for subj in subjects {
                        if let Some(id) = str_field(subj, &["name"]) {
                            entities.push(ExtractedEntity {
                                kind: "artifact".into(),
                                anchor: Some(entity_anchor_id("artifact", &id)),
                                id,
                                label: None,
                                references: Vec::new(),
                            });
                        }
                    }
                }
            }
        }
        "csvw" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                if let Some(tables) = val.get("tables").and_then(Value::as_array) {
                    for t in tables {
                        if let Some(id) = str_field(t, &["url", "id"]) {
                            let label = str_field(t, &["dc:title", "title"]);
                            entities.push(ExtractedEntity {
                                kind: "dataset-table".into(),
                                anchor: Some(entity_anchor_id("dataset-table", &id)),
                                id,
                                label,
                                references: Vec::new(),
                            });
                        }
                    }
                } else if let Some(id) = str_field(&val, &["url", "id"]) {
                    let label = str_field(&val, &["dc:title", "title"]);
                    entities.push(ExtractedEntity {
                        kind: "dataset-table".into(),
                        anchor: Some(entity_anchor_id("dataset-table", &id)),
                        id,
                        label,
                        references: Vec::new(),
                    });
                }
            }
        }
        "json-ld" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                scan_json_ld_nodes_core(&val, 0, &mut entities);
            }
        }
        "openslo" => {
            for doc in
                crate::metadata::parse_yaml_documents::<Value>(source, 64).unwrap_or_default()
            {
                let is_slo = doc
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|k| k.eq_ignore_ascii_case("slo"));
                if !is_slo {
                    continue;
                }
                if let Some(name) = doc
                    .get("metadata")
                    .and_then(|m| str_field(m, &["name"]))
                    .or_else(|| str_field(&doc, &["name"]))
                {
                    let service = doc
                        .get("spec")
                        .and_then(|s| str_field(s, &["service"]))
                        .unwrap_or_default();
                    let label = if service.is_empty() {
                        Some(name.clone())
                    } else {
                        Some(format!("{name} ({service})"))
                    };
                    entities.push(ExtractedEntity {
                        kind: "slo".into(),
                        anchor: Some(entity_anchor_id("slo", &name)),
                        id: name,
                        label,
                        references: if service.is_empty() {
                            Vec::new()
                        } else {
                            vec![service]
                        },
                    });
                }
            }
        }
        "incident" if crate::analysis::incident::uses_events(attrs) => {
            if let Ok((report, _)) = crate::analysis::incident::parse(source, attrs) {
                entities = crate::analysis::incident::entities(&report, attrs);
            }
        }
        "cloudevents" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let items: Vec<&Value> = if let Some(arr) = val.as_array() {
                    arr.iter().collect()
                } else if let Some(arr) = val.get("events").and_then(Value::as_array) {
                    arr.iter().collect()
                } else {
                    vec![&val]
                };
                for ev in items {
                    if let Some(id) = str_field(ev, &["id"]) {
                        let label = str_field(ev, &["type"]);
                        entities.push(ExtractedEntity {
                            kind: "event".into(),
                            anchor: Some(entity_anchor_id("event", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "a2a-card" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(skills) = val.get("skills").and_then(Value::as_array)
            {
                for s in skills {
                    if let Some(id) = str_field(s, &["id", "name"]) {
                        let label = str_field(s, &["name", "description"]);
                        entities.push(ExtractedEntity {
                            kind: "skill".into(),
                            anchor: Some(entity_anchor_id("skill", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "mcp-tools" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(tools) = val.get("tools").and_then(Value::as_array)
            {
                for t in tools {
                    if let Some(id) = str_field(t, &["name", "id"]) {
                        let label = str_field(t, &["title", "description"]);
                        entities.push(ExtractedEntity {
                            kind: "tool".into(),
                            anchor: Some(entity_anchor_id("tool", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "aibom" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(components) = val.get("components").and_then(Value::as_array)
            {
                for c in components {
                    let ctype = str_field(c, &["type"]).unwrap_or_default();
                    let name = str_field(c, &["name"]);
                    if ctype == "data" {
                        if let Some(data_arr) = c
                            .get("data")
                            .and_then(Value::as_array)
                            .filter(|arr| !arr.is_empty())
                        {
                            for d in data_arr {
                                if let Some(id) = str_field(d, &["name"]) {
                                    entities.push(ExtractedEntity {
                                        kind: "dataset".into(),
                                        anchor: Some(entity_anchor_id("dataset", &id)),
                                        id,
                                        label: None,
                                        references: Vec::new(),
                                    });
                                }
                            }
                        } else if let Some(id) = name {
                            entities.push(ExtractedEntity {
                                kind: "dataset".into(),
                                anchor: Some(entity_anchor_id("dataset", &id)),
                                id,
                                label: None,
                                references: Vec::new(),
                            });
                        }
                    } else if let Some(id) = name
                        && (ctype == "machine-learning-model"
                            || c.get("modelCard").is_some_and(Value::is_object))
                    {
                        entities.push(ExtractedEntity {
                            kind: "model".into(),
                            anchor: Some(entity_anchor_id("model", &id)),
                            id,
                            label: None,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "gherkin" => {
            let mut count = 0usize;
            for line in source.lines() {
                let trimmed = line.trim();
                let lower = trimmed.to_ascii_lowercase();
                if let Some(rest) = lower
                    .strip_prefix("scenario outline:")
                    .or_else(|| lower.strip_prefix("scenario template:"))
                    .or_else(|| lower.strip_prefix("scenario:"))
                {
                    let name = &trimmed[trimmed.len() - rest.len()..];
                    let id = name.trim();
                    let id = if id.is_empty() {
                        format!("scenario-{}", count + 1)
                    } else {
                        id.to_owned()
                    };
                    count += 1;
                    entities.push(ExtractedEntity {
                        kind: "scenario".into(),
                        anchor: Some(entity_anchor_id("scenario", &id)),
                        id,
                        label: None,
                        references: Vec::new(),
                    });
                }
            }
        }
        "conformance" | "test-vectors" | "adr" | "ui-spec" | "stride" | "references" | "terms"
        | "slo" | "api" => {
            let entity_kind = match canonical {
                "terms" => "term",
                "references" => "reference",
                "conformance" => "conformance",
                "test-vectors" => "test-vector",
                "adr" => "adr",
                "ui-spec" => "screen",
                "stride" => "threat",
                "slo" => "slo",
                "api" => "endpoint",
                _ => return entities,
            };
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                scan_catalog_entities_core(&val, entity_kind, &mut entities);
            }
        }
        "rego" | "opa" => {
            if let Ok(doc) = policy_core::parse_rego_core(source) {
                let mut seen: BTreeMap<String, usize> = BTreeMap::new();
                for rule in doc.rules {
                    if let Some(&idx) = seen.get(&rule.entity_id) {
                        for r in rule.references {
                            if !entities[idx].references.contains(&r) {
                                entities[idx].references.push(r);
                            }
                        }
                    } else {
                        seen.insert(rule.entity_id.clone(), entities.len());
                        entities.push(ExtractedEntity {
                            kind: "rule".into(),
                            anchor: Some(entity_anchor_id("rule", &rule.entity_id)),
                            id: rule.entity_id,
                            label: Some(rule.head),
                            references: rule.references,
                        });
                    }
                }
            }
        }
        "cedar" => {
            if let Ok(doc) = policy_core::parse_cedar_core(source) {
                let mut seen: BTreeMap<String, usize> = BTreeMap::new();
                for pol in doc.policies {
                    if let Some(&idx) = seen.get(&pol.id) {
                        for r in pol.references {
                            if !entities[idx].references.contains(&r) {
                                entities[idx].references.push(r);
                            }
                        }
                    } else {
                        seen.insert(pol.id.clone(), entities.len());
                        entities.push(ExtractedEntity {
                            kind: "rule".into(),
                            anchor: Some(entity_anchor_id("rule", &pol.id)),
                            id: pol.id,
                            label: Some(format!(
                                "{}({}, {}, {})",
                                pol.effect, pol.principal, pol.action, pol.resource
                            )),
                            references: pol.references,
                        });
                    }
                }
            }
        }
        "form-spec" | "application-form" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(id) = str_field(&val, &["id"])
            {
                let label = str_field(&val, &["title", "name"]).or_else(|| Some(id.clone()));
                let references = str_list_field(&val, &["basis", "legal_basis", "refs"]);
                entities.push(ExtractedEntity {
                    kind: "form".into(),
                    anchor: Some(entity_anchor_id("form", &id)),
                    id,
                    label,
                    references,
                });
            }
        }
        "dcat" | "dcat-ap" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && val.is_object()
            {
                let datasets: Vec<&Value> = val
                    .get("datasets")
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .or_else(|| {
                        val.get("dcat:dataset")
                            .and_then(Value::as_array)
                            .filter(|a| !a.is_empty())
                    })
                    .map(|arr| arr.iter().collect())
                    .unwrap_or_else(|| vec![&val]);
                for (idx, ds) in datasets.iter().enumerate() {
                    let id = str_field(ds, &["id", "@id", "identifier", "dct:identifier"])
                        .unwrap_or_else(|| format!("dataset-{}", idx + 1));
                    let label =
                        str_field(ds, &["title", "dct:title", "name"]).or_else(|| Some(id.clone()));
                    let references =
                        str_list_field(ds, &["conformsTo", "dct:conformsTo", "basis", "refs"]);
                    entities.push(ExtractedEntity {
                        kind: "dataset".into(),
                        anchor: Some(entity_anchor_id("dataset", &id)),
                        id,
                        label,
                        references,
                    });
                }
            }
        }
        "dpia" | "pia" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                if let Some(risks) = val.get("risks").and_then(Value::as_array) {
                    for (idx, risk) in risks.iter().enumerate() {
                        let id =
                            str_field(risk, &["id"]).unwrap_or_else(|| format!("risk-{}", idx + 1));
                        let label = str_field(risk, &["title", "description", "name"]);
                        let references = str_list_field(risk, &["refs", "basis"]);
                        entities.push(ExtractedEntity {
                            kind: "threat".into(),
                            anchor: Some(entity_anchor_id("threat", &id)),
                            id,
                            label,
                            references,
                        });
                    }
                }
                let ctrls = val
                    .get("controls")
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .or_else(|| val.get("mitigations").and_then(Value::as_array));
                if let Some(ctrls) = ctrls {
                    for (idx, ctrl) in ctrls.iter().enumerate() {
                        let id =
                            str_field(ctrl, &["id"]).unwrap_or_else(|| format!("ctrl-{}", idx + 1));
                        let label = str_field(ctrl, &["title", "name", "description"]);
                        let references = str_list_field(ctrl, &["refs", "basis"]);
                        entities.push(ExtractedEntity {
                            kind: "control".into(),
                            anchor: Some(entity_anchor_id("control", &id)),
                            id,
                            label,
                            references,
                        });
                    }
                }
            }
        }
        "ocds" | "open-contracting" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && val.is_object()
            {
                let releases: Vec<&Value> = val
                    .get("releases")
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .map(|arr| arr.iter().collect())
                    .unwrap_or_else(|| {
                        if val.get("ocid").is_some()
                            || val.get("tender").is_some()
                            || val.get("awards").is_some()
                            || val.get("contracts").is_some()
                        {
                            vec![&val]
                        } else {
                            Vec::new()
                        }
                    });
                let mut seen = std::collections::BTreeSet::new();
                for rel in releases {
                    if let Some(ocid) = str_field(rel, &["ocid"])
                        && seen.insert(ocid.clone())
                    {
                        let label = rel
                            .get("tender")
                            .and_then(|t| str_field(t, &["title", "id"]));
                        entities.push(ExtractedEntity {
                            kind: "reference".into(),
                            anchor: Some(entity_anchor_id("reference", &ocid)),
                            id: ocid,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "bilingual" | "parallel-text" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let rows: &[Value] = match &val {
                    Value::Array(arr) => arr.as_slice(),
                    Value::Object(_) => ["segments", "clauses", "rows", "items", "pairs"]
                        .into_iter()
                        .find_map(|k| val.get(k).and_then(Value::as_array).map(Vec::as_slice))
                        .unwrap_or(&[]),
                    _ => &[],
                };
                let mut seen = std::collections::BTreeSet::new();
                for seg in rows {
                    if let Some(id) = str_field(seg, &["id"])
                        && seen.insert(id.clone())
                    {
                        let label = str_field(seg, &["heading", "label", "article", "section"]);
                        entities.push(ExtractedEntity {
                            kind: "segment".into(),
                            anchor: Some(entity_anchor_id("segment", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "algorithm" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && val.is_object()
            {
                let id = str_field(&val, &["id", "title", "name"]);
                if let Some(id) = id {
                    let label = str_field(&val, &["title", "name"]).or_else(|| Some(id.clone()));
                    let references = str_list_field(&val, &["errors", "refs", "references"]);
                    entities.push(ExtractedEntity {
                        kind: "algorithm".into(),
                        anchor: Some(entity_anchor_id("algorithm", &id)),
                        id,
                        label,
                        references,
                    });
                }
            }
        }
        "error-codes" | "diagnostics" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let rows: &[Value] = match &val {
                    Value::Array(arr) => arr.as_slice(),
                    Value::Object(_) => ["codes", "errors", "diagnostics", "items"]
                        .into_iter()
                        .find_map(|k| val.get(k).and_then(Value::as_array).map(Vec::as_slice))
                        .unwrap_or(&[]),
                    _ => &[],
                };
                for row in rows {
                    if let Some(code) = str_field(row, &["code", "id"]) {
                        let label = str_field(row, &["message", "summary", "title", "description"]);
                        let references = str_list_field(row, &["refs", "references", "req"]);
                        entities.push(ExtractedEntity {
                            kind: "error_code".into(),
                            anchor: Some(entity_anchor_id("error_code", &code)),
                            id: code,
                            label,
                            references,
                        });
                    }
                }
            }
        }
        "limits" | "security-budgets" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let rows: &[Value] = match &val {
                    Value::Array(arr) => arr.as_slice(),
                    Value::Object(_) => ["limits", "budgets", "items", "entries"]
                        .into_iter()
                        .find_map(|k| val.get(k).and_then(Value::as_array).map(Vec::as_slice))
                        .unwrap_or(&[]),
                    _ => &[],
                };
                for row in rows {
                    if let Some(name) = str_field(row, &["name", "id", "limit"]) {
                        let label = str_field(row, &["default", "value", "max", "description"]);
                        let references = str_list_field(row, &["error_code", "error", "refs"]);
                        entities.push(ExtractedEntity {
                            kind: "limit".into(),
                            anchor: Some(entity_anchor_id("limit", &name)),
                            id: name,
                            label,
                            references,
                        });
                    }
                }
            }
        }
        "glyph-table" | "ivs-map" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let rows: &[Value] = match &val {
                    Value::Array(arr) => arr.as_slice(),
                    Value::Object(_) => ["entries", "glyphs", "rows", "items"]
                        .into_iter()
                        .find_map(|k| val.get(k).and_then(Value::as_array).map(Vec::as_slice))
                        .unwrap_or(&[]),
                    _ => &[],
                };
                for row in rows {
                    if let Some(id) = str_field(row, &["id", "mj", "gj", "glyph_id", "codepoint"]) {
                        let label = str_field(row, &["char", "glyph", "codepoint", "notes"]);
                        entities.push(ExtractedEntity {
                            kind: "glyph".into(),
                            anchor: Some(entity_anchor_id("glyph", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        _ => {}
    }
    entities
}

fn str_field(val: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        val.get(*k).and_then(|v| match v {
            Value::String(s) => {
                let trimmed = s.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            }
            Value::Number(_) => Some(v.to_string()),
            _ => None,
        })
    })
}

fn str_list_field(val: &Value, keys: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for k in keys {
        match val.get(*k) {
            Some(Value::String(s)) => {
                let t = s.trim();
                if !t.is_empty() {
                    out.push(t.to_owned());
                }
            }
            Some(Value::Array(arr)) => {
                for item in arr {
                    if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        out.push(s.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn scan_csaf_products_core(tree: &Value, out: &mut Vec<ExtractedEntity>) {
    fn push_product(obj: &Value, out: &mut Vec<ExtractedEntity>) {
        if let Some(id) = str_field(obj, &["product_id"]) {
            let label = str_field(obj, &["name"]);
            out.push(ExtractedEntity {
                kind: "product".into(),
                anchor: Some(entity_anchor_id("product", &id)),
                id,
                label,
                references: Vec::new(),
            });
        }
    }
    fn walk_branches(val: &Value, depth: usize, out: &mut Vec<ExtractedEntity>) {
        if depth >= 16 {
            return;
        }
        if let Some(arr) = val.as_array() {
            for b in arr {
                if let Some(prod) = b.get("product") {
                    push_product(prod, out);
                }
                if let Some(sub) = b.get("branches") {
                    walk_branches(sub, depth + 1, out);
                }
            }
        }
    }
    if let Some(arr) = tree.get("full_product_names").and_then(Value::as_array) {
        for item in arr {
            push_product(item, out);
        }
    }
    if let Some(branches) = tree.get("branches") {
        walk_branches(branches, 0, out);
    }
}

fn scan_json_ld_nodes_core(val: &Value, depth: usize, out: &mut Vec<ExtractedEntity>) {
    if depth >= 16 {
        return;
    }
    match val {
        Value::Array(arr) => {
            for item in arr {
                scan_json_ld_nodes_core(item, depth + 1, out);
            }
        }
        Value::Object(map) => {
            if let Some(id) = str_field(val, &["@id", "id"]) {
                let label = str_field(val, &["name", "title", "dc:title"]);
                out.push(ExtractedEntity {
                    kind: "json-ld-node".into(),
                    anchor: Some(entity_anchor_id("json-ld-node", &id)),
                    id,
                    label,
                    references: Vec::new(),
                });
            }
            for (k, v) in map {
                if k != "@context" {
                    scan_json_ld_nodes_core(v, depth + 1, out);
                }
            }
        }
        _ => {}
    }
}

fn scan_law_entities_core(source: &str, out: &mut Vec<ExtractedEntity>) {
    let trimmed = source.trim_start();
    if trimmed.starts_with('<') {
        if let Ok(xml) = parse_xml(source, 8_192) {
            let mut idx = 0usize;
            for node in xml.root_element().descendants().filter(|n| n.is_element()) {
                if matches!(node.tag_name().name(), "Article" | "article") {
                    let eid = node
                        .attribute("eId")
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let num = node
                        .attribute("Num")
                        .or_else(|| node.attribute("num"))
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let id = if let Some(eid) = eid {
                        eid.to_owned()
                    } else if let Some(num) = num {
                        format!("art-{}", sanitize_anchor_token(num))
                    } else {
                        format!("art-{}", idx + 1)
                    };
                    let title = node
                        .children()
                        .find(|c| {
                            c.is_element()
                                && matches!(
                                    c.tag_name().name(),
                                    "ArticleTitle" | "ArticleCaption" | "heading" | "num"
                                )
                        })
                        .map(|c| c.descendants().filter_map(|d| d.text()).collect::<String>())
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty());
                    out.push(ExtractedEntity {
                        kind: "article".into(),
                        anchor: Some(entity_anchor_id("article", &id)),
                        id,
                        label: title,
                        references: Vec::new(),
                    });
                    idx += 1;
                }
            }
        }
    } else if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
        && let Some(arr) = val
            .get("articles")
            .or_else(|| val.get("provisions"))
            .and_then(Value::as_array)
    {
        for (idx, item) in arr.iter().enumerate() {
            let eid = str_field(item, &["eid", "eId", "id"]);
            let num = str_field(item, &["num", "article", "number"]);
            let id = if let Some(eid) = eid {
                eid
            } else if let Some(num) = num {
                format!("art-{}", sanitize_anchor_token(&num))
            } else {
                format!("art-{}", idx + 1)
            };
            let title = str_field(item, &["title", "caption"]);
            out.push(ExtractedEntity {
                kind: "article".into(),
                anchor: Some(entity_anchor_id("article", &id)),
                id,
                label: title,
                references: Vec::new(),
            });
        }
    }
}

fn scan_decision_entities_core(source: &str, out: &mut Vec<ExtractedEntity>) {
    let trimmed = source.trim_start();
    if trimmed.starts_with('<') {
        if let Ok(xml) = parse_xml(source, 8_192) {
            for (d_idx, dec) in xml
                .root_element()
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "decision")
                .enumerate()
            {
                let did = dec
                    .attribute("id")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("decision-{}", d_idx + 1));
                let title = dec
                    .attribute("name")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                out.push(ExtractedEntity {
                    kind: "decision".into(),
                    anchor: Some(entity_anchor_id("decision", &did)),
                    id: did,
                    label: title,
                    references: Vec::new(),
                });
                for (r_idx, rule) in dec
                    .descendants()
                    .filter(|n| n.is_element() && n.tag_name().name() == "rule")
                    .enumerate()
                {
                    let rid = rule
                        .attribute("id")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("rule-{}", r_idx + 1));
                    out.push(ExtractedEntity {
                        kind: "rule".into(),
                        anchor: Some(entity_anchor_id("rule", &rid)),
                        id: rid,
                        label: None,
                        references: Vec::new(),
                    });
                }
            }
        }
    } else if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
        if let Some(did) = str_field(&val, &["id"]) {
            let label = str_field(&val, &["title", "name"]);
            out.push(ExtractedEntity {
                kind: "decision".into(),
                anchor: Some(entity_anchor_id("decision", &did)),
                id: did,
                label,
                references: Vec::new(),
            });
        }
        if let Some(rules) = val.get("rules").and_then(Value::as_array) {
            for (idx, rule) in rules.iter().enumerate() {
                let rid = str_field(rule, &["id"]).unwrap_or_else(|| format!("rule-{}", idx + 1));
                let label = str_field(rule, &["annotation"]);
                out.push(ExtractedEntity {
                    kind: "rule".into(),
                    anchor: Some(entity_anchor_id("rule", &rid)),
                    id: rid,
                    label,
                    references: Vec::new(),
                });
            }
        }
    }
}

fn scan_oscal_entities_core(root: &Value, out: &mut Vec<ExtractedEntity>) {
    fn walk_controls(controls: &[Value], out: &mut Vec<ExtractedEntity>) {
        for c in controls {
            if let Some(id) = str_field(c, &["id"]) {
                let label = str_field(c, &["title", "name"]);
                out.push(ExtractedEntity {
                    kind: "control".into(),
                    anchor: Some(entity_anchor_id("control", &id)),
                    id,
                    label,
                    references: Vec::new(),
                });
            }
            if let Some(sub) = c.get("controls").and_then(Value::as_array) {
                walk_controls(sub, out);
            }
        }
    }
    if let Some(cat) = root.get("catalog") {
        if let Some(ctrls) = cat.get("controls").and_then(Value::as_array) {
            walk_controls(ctrls, out);
        }
        if let Some(groups) = cat.get("groups").and_then(Value::as_array) {
            for g in groups {
                if let Some(ctrls) = g.get("controls").and_then(Value::as_array) {
                    walk_controls(ctrls, out);
                }
            }
        }
    }
    if let Some(ssp) = root.get("system-security-plan")
        && let Some(reqs) = ssp
            .get("control-implementation")
            .and_then(|ci| ci.get("implemented-requirements"))
            .and_then(Value::as_array)
    {
        for req in reqs {
            if let Some(id) = str_field(req, &["control-id"]) {
                out.push(ExtractedEntity {
                    kind: "control".into(),
                    anchor: Some(entity_anchor_id("control", &id)),
                    id,
                    label: None,
                    references: Vec::new(),
                });
            }
        }
    }
}

fn scan_catalog_entities_core(data: &Value, entity_kind: &str, out: &mut Vec<ExtractedEntity>) {
    let mut collect_row = |obj: &serde_json::Map<String, Value>| {
        let val = Value::Object(obj.clone());
        let id = str_field(
            &val,
            &[
                "id", "term", "name", "key", "endpoint", "path", "control", "rule", "state",
                "title",
            ],
        );
        if let Some(id) = id {
            let label = str_field(
                &val,
                &["title", "name", "summary", "description", "definition"],
            );
            let references = str_list_field(
                &val,
                &[
                    "target",
                    "basis",
                    "refs",
                    "references",
                    "req",
                    "requirement",
                ],
            );
            out.push(ExtractedEntity {
                kind: entity_kind.into(),
                anchor: Some(entity_anchor_id(entity_kind, &id)),
                id,
                label,
                references,
            });
        }
    };
    match data {
        Value::Array(rows) => {
            for row in rows {
                if let Some(obj) = row.as_object() {
                    collect_row(obj);
                }
            }
        }
        Value::Object(map) => {
            if entity_kind == "adr" {
                collect_row(map);
            }
            for val in map.values() {
                if let Some(rows) = val.as_array() {
                    for row in rows {
                        if let Some(obj) = row.as_object() {
                            collect_row(obj);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

/// Extract typed structured specifications from a Markdown document for the active edition.
pub fn extract_specs(
    source: &str,
    options: &RenderOptions,
) -> Result<ExtractedSpecsDocument, MetadataError> {
    let ctx = analyze_internal(source, options)?;
    let title = ctx
        .analysis
        .metadata
        .as_ref()
        .and_then(|m| m.values.get("title"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            ctx.analysis
                .headings
                .first()
                .map(|h| h.text.trim().to_owned())
                .filter(|s| !s.is_empty())
        });
    let lang = ctx
        .analysis
        .metadata
        .as_ref()
        .and_then(|m| m.values.get("lang"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            let text_sample = title.as_deref().unwrap_or("");
            if has_japanese(text_sample) || has_japanese(&ctx.body.text) {
                Some("ja".to_owned())
            } else {
                Some("en".to_owned())
            }
        });

    let mut specs = Vec::new();
    let mut summary = ExtractedSpecsSummary::default();

    for fence in ctx.analysis.fences {
        let Some((resolved, attrs)) = resolve_spec_fence(&fence.info) else {
            continue;
        };
        let canonical = resolved.canonical;

        let extracted = if resolved.is_core {
            match canonical {
                "policy" | "policy-list" | "policy-refs" | "sheet" | "era-timeline"
                | "annotated-image" => Some(extract_core_spec(canonical, &fence.source)),
                _ => None,
            }
        } else if resolved.is_specifications
            || matches!(canonical, "openapi" | "json-schema" | "sql-ddl")
        {
            #[cfg(feature = "spec-core")]
            {
                Some(crate::spec::extract_spec_block(
                    canonical,
                    attrs,
                    &fence.source,
                ))
            }
            #[cfg(not(feature = "spec-core"))]
            {
                let _ = attrs;
                None
            }
        } else {
            None
        };

        let Some(extracted) = extracted else {
            continue;
        };

        summary.total_specs += 1;
        *summary.by_kind.entry(canonical.to_owned()).or_insert(0) += 1;
        if extracted.error.is_some() {
            summary.error_specs += 1;
        } else {
            summary.parsed_specs += 1;
        }
        summary.entity_count += extracted.entities.len();

        specs.push(ExtractedSpec {
            kind: canonical.to_owned(),
            language: fence.language,
            title: extracted.title,
            span: fence.span,
            entities: extracted.entities,
            findings: extracted.findings,
            data: extracted.data,
            error: extracted.error,
        });
    }

    for req in crate::myst::scan_requirement_directives(&ctx.body.text) {
        let start = ctx.body.original(req.start);
        let end = ctx.body.original_end(req.start, req.end);
        let span = ctx.line_index.span_of(start, end);
        let anchor = entity_anchor_id("requirement", &req.id);
        summary.total_specs += 1;
        *summary.by_kind.entry("requirement".into()).or_insert(0) += 1;
        summary.parsed_specs += 1;
        summary.entity_count += 1;
        specs.push(ExtractedSpec {
            kind: "requirement".into(),
            language: "requirement".into(),
            title: req.title.clone(),
            span,
            entities: vec![ExtractedEntity {
                kind: "requirement".into(),
                id: req.id.clone(),
                anchor: Some(anchor),
                label: req.title.clone(),
                references: req.basis.clone(),
            }],
            findings: Vec::new(),
            data: Some(json!({
                "id": req.id,
                "level": req.level,
                "basis": req.basis,
                "owner": req.owner,
                "status": req.status,
                "since": req.since,
                "deprecated": req.deprecated,
                "removed": req.removed,
                "component": req.component,
                "profile": req.profile,
                "verify": req.verify,
                "title": req.title,
                "body": req.body,
            })),
            error: None,
        });
    }
    let (scanned_issues, scanned_algos) =
        crate::myst::scan_issue_and_algorithm_directives(&ctx.body.text);
    for issue in scanned_issues {
        let start = ctx.body.original(issue.start);
        let end = ctx.body.original_end(issue.start, issue.end);
        let span = ctx.line_index.span_of(start, end);
        let anchor = entity_anchor_id("issue", &issue.id);
        summary.total_specs += 1;
        *summary.by_kind.entry("issue".into()).or_insert(0) += 1;
        summary.parsed_specs += 1;
        summary.entity_count += 1;
        specs.push(ExtractedSpec {
            kind: "issue".into(),
            language: "issue".into(),
            title: issue.title.clone(),
            span,
            entities: vec![ExtractedEntity {
                kind: "issue".into(),
                id: issue.id.clone(),
                anchor: Some(anchor),
                label: issue.title.clone(),
                references: Vec::new(),
            }],
            findings: Vec::new(),
            data: Some(json!({
                "id": issue.id,
                "status": issue.status,
                "owner": issue.owner,
                "title": issue.title,
                "body": issue.body,
            })),
            error: None,
        });
    }
    for algo in scanned_algos {
        let start = ctx.body.original(algo.start);
        let end = ctx.body.original_end(algo.start, algo.end);
        let span = ctx.line_index.span_of(start, end);
        let anchor = entity_anchor_id("algorithm", &algo.id);
        summary.total_specs += 1;
        *summary.by_kind.entry("algorithm".into()).or_insert(0) += 1;
        summary.parsed_specs += 1;
        summary.entity_count += 1;
        specs.push(ExtractedSpec {
            kind: "algorithm".into(),
            language: "algorithm".into(),
            title: algo.title.clone(),
            span,
            entities: vec![ExtractedEntity {
                kind: "algorithm".into(),
                id: algo.id.clone(),
                anchor: Some(anchor),
                label: algo.title.clone(),
                references: Vec::new(),
            }],
            findings: Vec::new(),
            data: Some(json!({
                "id": algo.id,
                "title": algo.title,
                "inputs": algo.inputs,
                "outputs": algo.outputs,
                "invariants": algo.invariants,
                "body": algo.body,
            })),
            error: None,
        });
    }
    specs.sort_by_key(|spec| (spec.span.start, spec.span.end));

    Ok(ExtractedSpecsDocument {
        schema_version: SPECS_SCHEMA_VERSION,
        title,
        lang,
        metadata: ctx.analysis.metadata,
        specs,
        summary,
    })
}

fn extract_core_spec(canonical: &str, source: &str) -> SpecBlockExtraction {
    match canonical {
        "policy" | "policy-list" => match parse_policy_fence(source) {
            Ok(items) => {
                let entities = items
                    .iter()
                    .map(|item| ExtractedEntity {
                        kind: "policy".into(),
                        id: item.id.clone(),
                        anchor: Some(entity_anchor_id("policy", &item.id)),
                        label: Some(item.title.clone()),
                        references: item.refs.clone(),
                    })
                    .collect();
                let title = (items.len() == 1).then(|| items[0].title.clone());
                let data = serde_json::to_value(&items).unwrap_or(Value::Null);
                SpecBlockExtraction::ok(title, entities, Vec::new(), json!({ "policies": data }))
            }
            Err(err) => SpecBlockExtraction::from_error(err),
        },
        "policy-refs" => match parse_policy_refs_fence(source) {
            Ok(refs) => {
                let entities = refs
                    .iter()
                    .map(|id| ExtractedEntity {
                        kind: "policy-ref".into(),
                        id: id.clone(),
                        anchor: Some(entity_anchor_id("policy", id)),
                        label: None,
                        references: vec![id.clone()],
                    })
                    .collect();
                SpecBlockExtraction::ok(None, entities, Vec::new(), json!({ "refs": refs }))
            }
            Err(err) => SpecBlockExtraction::from_error(err),
        },
        "sheet" => match parse_sheet_fence(source) {
            Ok(spec) => {
                let title = spec.title.clone();
                let data = serde_json::to_value(&spec).unwrap_or(Value::Null);
                SpecBlockExtraction::ok(title, Vec::new(), Vec::new(), data)
            }
            Err(err) => SpecBlockExtraction::from_error(err),
        },
        "era-timeline" => match parse_era_timeline_fence(source) {
            Ok(spec) => {
                let title = spec.title.clone();
                let data = serde_json::to_value(&spec).unwrap_or(Value::Null);
                SpecBlockExtraction::ok(title, Vec::new(), Vec::new(), data)
            }
            Err(err) => SpecBlockExtraction::from_error(err),
        },
        "annotated-image" => match parse_annotated_image_fence(source) {
            Ok(spec) => {
                let title = spec.caption.clone().or_else(|| spec.alt.clone());
                let data = serde_json::to_value(&spec).unwrap_or(Value::Null);
                SpecBlockExtraction::ok(title, Vec::new(), Vec::new(), data)
            }
            Err(err) => SpecBlockExtraction::from_error(err),
        },
        _ => SpecBlockExtraction::from_error(format!("unsupported core spec block: {canonical}")),
    }
}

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
    analyze::{TextSpan, analyze_internal},
    fence::resolve_spec_fence,
    policy::{parse_policy_fence, parse_policy_refs_fence},
    sheet::parse_sheet_fence,
    util::has_japanese,
    visuals::{parse_annotated_image_fence, parse_era_timeline_fence},
};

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

/// Compute the canonical HTML anchor ID for a typed specification entity.
pub(crate) fn entity_anchor_id(kind: &str, id: &str) -> String {
    match kind {
        "policy" => crate::policy::policy_anchor_id(id),
        "article" | "law" => format!("law-{}", sanitize_anchor_token(id)),
        "requirement" => format!("req-{}", sanitize_anchor_token(id)),
        "control" => format!("ctrl-{}", sanitize_anchor_token(id)),
        "operation" => format!("op-{}", sanitize_anchor_token(id)),
        "workflow" => format!("wf-{}", sanitize_anchor_token(id)),
        "term" => format!("term-{}", sanitize_anchor_token(id)),
        "rule" => format!("rule-{}", sanitize_anchor_token(id)),
        "adr" => format!("adr-{}", sanitize_anchor_token(id)),
        "test-vector" | "test" => format!("tv-{}", sanitize_anchor_token(id)),
        _ => format!(
            "{}-{}",
            sanitize_anchor_token(kind),
            sanitize_anchor_token(id)
        ),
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
            #[cfg(feature = "specifications")]
            {
                Some(crate::spec::extract_spec_block(
                    canonical,
                    attrs,
                    &fence.source,
                ))
            }
            #[cfg(not(feature = "specifications"))]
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

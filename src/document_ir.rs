// SPDX-License-Identifier: MIT OR Apache-2.0

//! Public document-wide intermediate representation (`DocumentIr`) built directly on
//! [`PreparedSource`], [`NormalizedSource`], and [`PreparedDocument`].
//!
//! Exposes front matter (with unknown keys preserved), expanded variables, resolved
//! headings and cross-references, merged-cell tables, callouts, MyST/fenced containers,
//! footnotes, citations, policies, CriticMarkup review annotations, code fence
//! capabilities/blocks, and exact original UTF-8 byte ranges for host converters such as
//! `soraneDocs` (DOCX/PPTX), LSP servers, and round-trip editors.

mod builder;
mod helpers;
mod types;

use std::collections::BTreeMap;

use crate::{
    Audience, Diagnostic, DiagnosticKind, ManualProfile, MetadataError, PolicyItem,
    RenderExtensions, RenderOptions,
    ir::{PreparedDocument, PreparedOutcome, PreparedSource},
};

use builder::BuildCtx;
use helpers::{compute_expanded_vars, to_byte_range};
pub use types::*;

/// Parse a Markdown document into a full resolved [`DocumentIr`] using built-in fence rules.
pub fn parse_document(source: &str, options: &RenderOptions) -> Result<DocumentIr, MetadataError> {
    parse_document_inner(source, options, None)
}

/// Parse a Markdown document into a full resolved [`DocumentIr`] with host [`RenderExtensions`].
///
/// Recognized non-`SourceCode` fences also populate `rendered_blocks` via
/// [`RenderExtensions::render_fence_blocks`].
pub fn parse_document_with_extensions(
    source: &str,
    options: &RenderOptions,
    extensions: &mut RenderExtensions<'_>,
) -> Result<DocumentIr, MetadataError> {
    parse_document_inner(source, options, Some(extensions))
}

fn parse_document_inner(
    source: &str,
    options: &RenderOptions,
    mut extensions: Option<&mut RenderExtensions<'_>>,
) -> Result<DocumentIr, MetadataError> {
    let prepared_source = PreparedSource::prepare(source, options)?;
    let normalized_source = prepared_source.normalize();
    let expanded_vars = compute_expanded_vars(&options.vars, prepared_source.metadata.as_ref());
    let critic_changes = crate::extract_critic_markup(source, options).unwrap_or_default();
    let audience = options.audience.or_else(|| {
        prepared_source
            .metadata
            .as_ref()
            .and_then(|m| m.values.get("audience"))
            .and_then(|v| v.as_str())
            .and_then(|s| match s.trim().to_ascii_lowercase().as_str() {
                "external" | "public" | "client" | "customer" | "社外" | "公開" => {
                    Some(Audience::External)
                }
                "internal" | "private" | "staff" | "社内" => Some(Audience::Internal),
                _ => None,
            })
    });
    let manual_profile = options.manual_profile.or_else(|| {
        prepared_source
            .metadata
            .as_ref()
            .and_then(|m| m.values.get("manual_profile"))
            .and_then(|v| v.as_str())
            .and_then(|s| match s.trim().to_ascii_lowercase().as_str() {
                "student" | "trainee" | "受講生" => Some(ManualProfile::Student),
                "instructor" | "trainer" | "講師" => Some(ManualProfile::Instructor),
                _ => None,
            })
    });

    let theme = prepared_source
        .metadata
        .as_ref()
        .and_then(|m| m.values.get("theme"))
        .and_then(|v| v.as_str())
        .and_then(crate::Theme::builtin_yaml)
        .and_then(|yaml| crate::Theme::from_yaml(yaml).ok());

    let prepared = match PreparedDocument::build(
        &normalized_source,
        prepared_source.metadata.as_ref(),
        &prepared_source.review,
        options,
        true,
        |input| match extensions.as_deref_mut() {
            Some(ext) => ext.resolve(input.offset, &input.source, &input.info, theme.as_ref()),
            None => crate::render_fence(&input.source, &input.info),
        },
    ) {
        PreparedOutcome::Ready(doc) => *doc,
        PreparedOutcome::ReviewSourceFallback { offset } => {
            return Ok(DocumentIr {
                metadata: prepared_source.metadata,
                expanded_vars,
                audience,
                manual_profile,
                headings: Vec::new(),
                blocks: Vec::new(),
                footnotes: Vec::new(),
                crossrefs: BTreeMap::new(),
                citations: Vec::new(),
                policies: Vec::new(),
                critic_changes,
                diagnostics: vec![Diagnostic {
                    kind: DiagnosticKind::ReviewSource,
                    offset,
                    message: Some(
                        "CriticMarkup change in structural position forced source review".into(),
                    ),
                }],
                review_source_fallback: true,
            });
        }
    };

    let mut headings: Vec<DocumentHeadingSummary> = prepared
        .headings
        .iter()
        .map(|h| DocumentHeadingSummary {
            level: h.level,
            id: h.id.clone(),
            explicit_id: h.explicit_id.clone(),
            crossref_prefix: h.crossref_prefix.clone(),
            text: h.text.clone(),
            span: to_byte_range(&normalized_source, &h.norm_range),
        })
        .collect();
    if let Some(ref auto_ref) = prepared.auto_references_heading {
        headings.push(DocumentHeadingSummary {
            level: 2,
            id: auto_ref.id.clone(),
            explicit_id: None,
            crossref_prefix: None,
            text: auto_ref.title.to_owned(),
            span: ByteRange {
                start: source.len(),
                end: source.len(),
            },
        });
    }

    let mut crossrefs_map = BTreeMap::new();
    for (id, label) in prepared.crossrefs.entries() {
        let kind = id.split_once(':').map_or("other", |(k, _)| k).to_owned();
        let text = prepared
            .headings
            .iter()
            .find(|h| h.id == *id || h.explicit_id.as_deref() == Some(id.as_str()))
            .map(|h| h.text.clone());
        crossrefs_map.insert(
            id.clone(),
            DocumentCrossRefTarget {
                id: id.clone(),
                kind,
                label: label.clone(),
                text,
            },
        );
    }

    let citations: Vec<DocumentCitationEntry> = prepared
        .citations
        .entries
        .iter()
        .map(|(id, html)| DocumentCitationEntry {
            id: id.clone(),
            html: html.clone(),
        })
        .collect();

    let policies: Vec<PolicyItem> = prepared
        .policies
        .iter()
        .map(|(item, _)| item.clone())
        .collect();

    let callout_defs = prepared_source
        .metadata
        .as_ref()
        .and_then(|m| m.values.get("callouts"));

    let mut ctx = BuildCtx {
        normalized: &normalized_source,
        source: normalized_source.text(),
        options,
        review: &prepared_source.review,
        prepared: &prepared,
        crossrefs: &prepared.crossrefs,
        citations: &prepared.citations,
        policy_titles: &prepared.policy_titles,
        spec_entities: &prepared.spec_entities,
        footnotes_index: &prepared.footnotes,
        callout_defs,
        extensions,
        theme: theme.as_ref(),
        footnotes: Vec::new(),
    };

    let blocks = ctx.parse_blocks(&prepared.events, true);
    let footnotes = ctx.footnotes;

    Ok(DocumentIr {
        metadata: prepared_source.metadata.clone(),
        expanded_vars,
        audience,
        manual_profile,
        headings,
        blocks,
        footnotes,
        crossrefs: crossrefs_map,
        citations,
        policies,
        critic_changes,
        diagnostics: prepared.diagnostics,
        review_source_fallback: false,
    })
}

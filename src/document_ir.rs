// SPDX-License-Identifier: MIT OR Apache-2.0

//! Public document-wide intermediate representation (`DocumentIr`) built directly on
//! [`PreparedSource`], [`NormalizedSource`], and [`PreparedDocument`].
//!
//! Exposes front matter (with unknown keys preserved), expanded variables, resolved
//! headings and cross-references, merged-cell tables, callouts, MyST/fenced containers,
//! footnotes, citations, policies, CriticMarkup review annotations, code fence
//! capabilities/blocks, and exact original UTF-8 byte ranges for host converters such as
//! `soraneDocs` (DOCX/PPTX), LSP servers, and round-trip editors.

use std::{collections::BTreeMap, ops::Range};

use pulldown_cmark::{Alignment, CodeBlockKind, Event, Tag, TagEnd};
use serde::Serialize;

use crate::{
    Audience, CriticChange, Diagnostic, DiagnosticKind, FenceBlockDocument, FenceCapabilities,
    FenceDocumentMode, FenceTableAlign, ManualProfile, Metadata, MetadataError, PolicyItem,
    RenderExtensions, RenderOptions,
    citations::Citations,
    crossrefs::CrossRefs,
    fence_capabilities,
    inline::{Span, SpannedEvent, TextRun},
    ir::{NormalizedSource, PreparedDocument, PreparedOutcome, PreparedSource, SpecEntityTarget},
    local_links,
    myst::{self, LayoutMarkerKind, LayoutStructure},
    notes::Footnotes,
    publication::Review,
    render::{Callout, callout_title, parse_toc_directive},
    table_spans,
};

/// UTF-8 byte range in the original (unnormalized) input document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ByteRange {
    pub start: usize,
    pub end: usize,
}

/// Summary entry for a resolved heading in [`DocumentIr::headings`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentHeadingSummary {
    pub level: u8,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explicit_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crossref_prefix: Option<String>,
    pub text: String,
    pub span: ByteRange,
}

/// Resolved cross-reference target (`@fig:...`, `@tbl:...`, `@eq:...`, `@sec:...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentCrossRefTarget {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Rendered bibliography entry resolved from BibTeX / CSL-JSON fences or host bibliographies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentCitationEntry {
    pub id: String,
    pub html: String,
}

/// Footnote definition extracted from the document body.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentFootnote {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<usize>,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor_id: Option<String>,
    pub blocks: Vec<DocumentBlock>,
    pub span: ByteRange,
}

/// A single cell inside a [`DocumentBlock::Table`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentTableCell {
    pub inlines: Vec<DocumentInline>,
    pub text: String,
    pub colspan: usize,
    pub rowspan: usize,
    pub is_header: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<FenceTableAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nested_table: Option<Box<DocumentBlock>>,
}

/// A header or body row inside [`DocumentBlock::Table`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentTableRow {
    pub cells: Vec<DocumentTableCell>,
    pub span: ByteRange,
}

/// A list item inside [`DocumentBlock::List`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentListItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    pub blocks: Vec<DocumentBlock>,
    pub span: ByteRange,
}

/// A term/definition group inside [`DocumentBlock::DefinitionList`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentDefinitionItem {
    pub term: Vec<DocumentInline>,
    pub definitions: Vec<Vec<DocumentBlock>>,
    pub span: ByteRange,
}

/// Inline element inside a [`DocumentBlock`] or [`DocumentTableCell`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum DocumentInline {
    Text {
        text: String,
    },
    Strong {
        children: Vec<DocumentInline>,
    },
    Emphasis {
        children: Vec<DocumentInline>,
    },
    Strikethrough {
        children: Vec<DocumentInline>,
    },
    Underline {
        children: Vec<DocumentInline>,
    },
    Highlight {
        children: Vec<DocumentInline>,
    },
    Superscript {
        children: Vec<DocumentInline>,
    },
    Subscript {
        children: Vec<DocumentInline>,
    },
    Code {
        text: String,
    },
    Math {
        tex: String,
        display: bool,
    },
    Ruby {
        base: String,
        ruby: String,
    },
    JapaneseStyle {
        style: String,
        text: String,
    },
    Link {
        href: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        children: Vec<DocumentInline>,
    },
    Image {
        src: String,
        alt: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    CrossRef {
        raw: String,
        target_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        resolved: bool,
    },
    Citation {
        raw: String,
        keys: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        formatted: Option<String>,
    },
    FootnoteRef {
        label: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        number: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_id: Option<String>,
    },
    TermRef {
        id: String,
        display: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        definition: Option<String>,
    },
    EntityRef {
        kind: String,
        id: String,
        display: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_id: Option<String>,
    },
    WikiLink {
        target: String,
        display: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        resolved_href: Option<String>,
        is_embed: bool,
    },
    CriticIns {
        children: Vec<DocumentInline>,
    },
    CriticDel {
        children: Vec<DocumentInline>,
    },
    CriticComment {
        text: String,
    },
    CriticHighlight {
        children: Vec<DocumentInline>,
    },
    /// Inline index term (`[term]{.index sub="..." sort="..."}`).
    IndexTerm {
        text: String,
        term: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        sub: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        sort: Option<String>,
    },
    /// Inline sidenote (`[note]{.sidenote}`).
    Sidenote {
        text: String,
    },
    SoftBreak,
    HardBreak,
    RawHtml {
        html: String,
    },
}

/// Top-level or nested block element inside [`DocumentIr::blocks`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum DocumentBlock {
    Heading {
        level: u8,
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        explicit_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        crossref_prefix: Option<String>,
        text: String,
        inlines: Vec<DocumentInline>,
        span: ByteRange,
    },
    Paragraph {
        inlines: Vec<DocumentInline>,
        text: String,
        span: ByteRange,
    },
    Table {
        #[serde(skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        alignments: Vec<Option<FenceTableAlign>>,
        headers: Vec<DocumentTableRow>,
        rows: Vec<DocumentTableRow>,
        span: ByteRange,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<DocumentListItem>,
        span: ByteRange,
    },
    BlockQuote {
        blocks: Vec<DocumentBlock>,
        span: ByteRange,
    },
    Callout {
        kind: String,
        tone: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        fold: Option<bool>,
        blocks: Vec<DocumentBlock>,
        span: ByteRange,
    },
    Container {
        kind: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "BTreeMap::is_empty")]
        attrs: BTreeMap<String, String>,
        blocks: Vec<DocumentBlock>,
        span: ByteRange,
    },
    CodeFence {
        language: String,
        info: String,
        source: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        capabilities: Option<FenceCapabilities>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rendered_blocks: Option<FenceBlockDocument>,
        span: ByteRange,
    },
    MathBlock {
        tex: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        span: ByteRange,
    },
    Figure {
        src: String,
        alt: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        align: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        width: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        height: Option<String>,
        caption: Vec<DocumentInline>,
        span: ByteRange,
    },
    DefinitionList {
        items: Vec<DocumentDefinitionItem>,
        span: ByteRange,
    },
    ThematicBreak {
        span: ByteRange,
    },
    Toc {
        span: ByteRange,
    },
    Bibliography {
        span: ByteRange,
    },
    /// Generated list or index directive (`:::index`, `:::list-of-figures`,
    /// `:::list-of-tables`, `:::list-of-requirements`, `:::list-of-issues`).
    AutoList {
        kind: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        span: ByteRange,
    },
    RawHtml {
        html: String,
        span: ByteRange,
    },
}

/// Complete resolved intermediate representation of a Markdown document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentIr {
    pub metadata: Option<Metadata>,
    pub expanded_vars: BTreeMap<String, serde_json::Value>,
    pub audience: Option<Audience>,
    pub manual_profile: Option<ManualProfile>,
    pub headings: Vec<DocumentHeadingSummary>,
    pub blocks: Vec<DocumentBlock>,
    pub footnotes: Vec<DocumentFootnote>,
    pub crossrefs: BTreeMap<String, DocumentCrossRefTarget>,
    pub citations: Vec<DocumentCitationEntry>,
    pub policies: Vec<PolicyItem>,
    pub critic_changes: Vec<CriticChange>,
    pub diagnostics: Vec<Diagnostic>,
    pub review_source_fallback: bool,
}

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

fn compute_expanded_vars(
    host_vars: &BTreeMap<String, serde_json::Value>,
    metadata: Option<&Metadata>,
) -> BTreeMap<String, serde_json::Value> {
    let fm_vars = metadata
        .and_then(|m| m.values.get("vars"))
        .filter(|v| v.is_object());
    match crate::publication::merge_vars(host_vars, fm_vars) {
        Some(serde_json::Value::Object(map)) => map.into_iter().collect(),
        _ => BTreeMap::new(),
    }
}

fn to_byte_range(normalized: &NormalizedSource<'_, '_>, range: &Range<usize>) -> ByteRange {
    let (start, end) = normalized.original_range(range);
    ByteRange { start, end }
}

fn map_alignment(align: Alignment) -> Option<FenceTableAlign> {
    match align {
        Alignment::Left => Some(FenceTableAlign::Left),
        Alignment::Center => Some(FenceTableAlign::Center),
        Alignment::Right => Some(FenceTableAlign::Right),
        Alignment::None => None,
    }
}

struct BuildCtx<'a, 'n, 'src, 'e> {
    normalized: &'n NormalizedSource<'n, 'src>,
    source: &'a str,
    options: &'a RenderOptions,
    review: &'a Review,
    prepared: &'a PreparedDocument<'a>,
    crossrefs: &'a CrossRefs,
    citations: &'a Citations,
    policy_titles: &'a BTreeMap<String, String>,
    spec_entities: &'a BTreeMap<(String, String), SpecEntityTarget>,
    footnotes_index: &'a Footnotes,
    callout_defs: Option<&'a serde_json::Value>,
    extensions: Option<&'a mut RenderExtensions<'e>>,
    theme: Option<&'a crate::Theme>,
    footnotes: Vec<DocumentFootnote>,
}

enum OpenLayout {
    Container {
        kind: String,
        title: Option<String>,
        attrs: BTreeMap<String, String>,
        start: usize,
        blocks: Vec<DocumentBlock>,
    },
    DefinitionList {
        start: usize,
        items: Vec<DocumentDefinitionItem>,
        expect_term: bool,
    },
    DefinitionEntry {
        start: usize,
        blocks: Vec<DocumentBlock>,
    },
}

impl BuildCtx<'_, '_, '_, '_> {
    fn parse_blocks(
        &mut self,
        events: &[SpannedEvent<'_>],
        collect_footnotes: bool,
    ) -> Vec<DocumentBlock> {
        let mut root_blocks: Vec<DocumentBlock> = Vec::new();
        let mut layout_stack: Vec<OpenLayout> = Vec::new();
        let mut index = 0usize;

        let push_block = |block: DocumentBlock,
                          stack: &mut Vec<OpenLayout>,
                          out: &mut Vec<DocumentBlock>| {
            if let Some(top) = stack.last_mut() {
                match top {
                    OpenLayout::Container { blocks, .. } => blocks.push(block),
                    OpenLayout::DefinitionEntry { blocks, .. } => blocks.push(block),
                    OpenLayout::DefinitionList {
                        items, expect_term, ..
                    } => {
                        if *expect_term {
                            let (term, span) = match block {
                                DocumentBlock::Paragraph { inlines, span, .. } => (inlines, span),
                                other => {
                                    let s = block_span(&other);
                                    (Vec::new(), s)
                                }
                            };
                            items.push(DocumentDefinitionItem {
                                term,
                                definitions: Vec::new(),
                                span,
                            });
                            *expect_term = false;
                        } else if let Some(last) = items.last_mut() {
                            last.definitions.push(vec![block]);
                        } else {
                            out.push(block);
                        }
                    }
                }
            } else {
                out.push(block);
            }
        };

        while index < events.len() {
            let (event, range) = &events[index];
            match event {
                Event::Html(raw) if raw.as_ref() == "<!--sorane-layout-->\n" => {
                    if let Some(marker) = self.normalized.normalized.layout_marker(range.start) {
                        match &marker.kind {
                            LayoutMarkerKind::DtNextParagraph => {
                                if let Some(OpenLayout::DefinitionList { expect_term, .. }) =
                                    layout_stack.last_mut()
                                {
                                    *expect_term = true;
                                }
                            }
                            LayoutMarkerKind::Html { html, structure } => {
                                self.handle_layout_marker(
                                    html,
                                    structure,
                                    marker.plain_label.clone(),
                                    range.start,
                                    range.end,
                                    &mut layout_stack,
                                    &mut root_blocks,
                                );
                            }
                        }
                    }
                    index += 1;
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    let end_idx = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::Heading(_)))
                    });
                    let norm_range = range.start..events[end_idx].1.end;
                    let resolved = self.prepared.heading_at(range.start);
                    let inlines = self.parse_inlines(&events[index + 1..end_idx]);
                    let text = resolved
                        .map(|h| h.text.clone())
                        .unwrap_or_else(|| inlines_plain_text(&inlines));
                    let id = resolved.map_or_else(String::new, |h| h.id.clone());
                    let explicit_id = resolved.and_then(|h| h.explicit_id.clone());
                    let crossref_prefix = resolved.and_then(|h| h.crossref_prefix.clone());
                    let level = resolved.map_or(*level as u8, |h| h.level);
                    let span = to_byte_range(self.normalized, &norm_range);
                    push_block(
                        DocumentBlock::Heading {
                            level,
                            id,
                            explicit_id,
                            crossref_prefix,
                            text,
                            inlines,
                            span,
                        },
                        &mut layout_stack,
                        &mut root_blocks,
                    );
                    index = end_idx + 1;
                }
                Event::Start(Tag::Paragraph) => {
                    // Skip MyST `(label)=` anchor paragraphs matching render.rs.
                    if local_links::heading_label(&events[index..], self.source).is_some() {
                        index += 3;
                        continue;
                    }
                    let end_idx = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::Paragraph))
                    });
                    let norm_range = range.start..events[end_idx].1.end;
                    let span = to_byte_range(self.normalized, &norm_range);
                    let raw_slice = self.source.get(norm_range.clone()).unwrap_or("").trim();
                    if parse_toc_directive(raw_slice).is_some() {
                        push_block(
                            DocumentBlock::Toc { span },
                            &mut layout_stack,
                            &mut root_blocks,
                        );
                        index = end_idx + 1;
                        continue;
                    }
                    if raw_slice == "[[bibliography]]" || raw_slice == "{{bibliography}}" {
                        push_block(
                            DocumentBlock::Bibliography { span },
                            &mut layout_stack,
                            &mut root_blocks,
                        );
                        index = end_idx + 1;
                        continue;
                    }
                    let mut inlines = self.parse_inlines(&events[index + 1..end_idx]);
                    if matches!(
                        inlines.as_slice(),
                        [DocumentInline::Math { display: true, .. }]
                    ) {
                        let Some(DocumentInline::Math { tex, .. }) = inlines.pop() else {
                            unreachable!()
                        };
                        push_block(
                            DocumentBlock::MathBlock {
                                tex,
                                id: None,
                                label: None,
                                span,
                            },
                            &mut layout_stack,
                            &mut root_blocks,
                        );
                    } else {
                        let text = inlines_plain_text(&inlines);
                        push_block(
                            DocumentBlock::Paragraph {
                                inlines,
                                text,
                                span,
                            },
                            &mut layout_stack,
                            &mut root_blocks,
                        );
                    }
                    index = end_idx + 1;
                }
                Event::Start(Tag::Table(aligns)) => {
                    let end_idx = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::Table))
                    });
                    let norm_range = range.start..events[end_idx].1.end;
                    let span = to_byte_range(self.normalized, &norm_range);
                    let tbl = self.parse_table(&events[index..=end_idx], aligns, span);
                    push_block(tbl, &mut layout_stack, &mut root_blocks);
                    index = end_idx + 1;
                }
                Event::Start(Tag::List(start_num)) => {
                    let end_idx = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::List(_)))
                    });
                    let norm_range = range.start..events[end_idx].1.end;
                    let span = to_byte_range(self.normalized, &norm_range);
                    let items = self.parse_list_items(&events[index + 1..end_idx]);
                    push_block(
                        DocumentBlock::List {
                            ordered: start_num.is_some(),
                            start: start_num.unwrap_or(1),
                            items,
                            span,
                        },
                        &mut layout_stack,
                        &mut root_blocks,
                    );
                    index = end_idx + 1;
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    let end_idx = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::BlockQuote(_)))
                    });
                    let norm_range = range.start..events[end_idx].1.end;
                    let span = to_byte_range(self.normalized, &norm_range);
                    let first_line = self
                        .source
                        .get(range.start..)
                        .and_then(|s| s.split('\n').next())
                        .unwrap_or("");
                    if let Some(callout) = Callout::parse(first_line, self.callout_defs) {
                        let line_end = range.start + first_line.len();
                        let inner_events = &events[index + 1..end_idx];
                        let skip = callout_title(inner_events, line_end).map_or(0, |(n, _)| n);
                        let body_events = if skip > 0 && skip <= inner_events.len() {
                            &inner_events[skip..]
                        } else {
                            inner_events
                        };
                        let blocks = self.parse_blocks(body_events, false);
                        let title =
                            (!callout.title.trim().is_empty()).then(|| callout.title.to_owned());
                        push_block(
                            DocumentBlock::Callout {
                                kind: callout.kind,
                                tone: callout.tone.to_owned(),
                                title,
                                fold: callout.fold,
                                blocks,
                                span,
                            },
                            &mut layout_stack,
                            &mut root_blocks,
                        );
                    } else {
                        let blocks = self.parse_blocks(&events[index + 1..end_idx], false);
                        push_block(
                            DocumentBlock::BlockQuote { blocks, span },
                            &mut layout_stack,
                            &mut root_blocks,
                        );
                    }
                    index = end_idx + 1;
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    let end_idx = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::CodeBlock))
                    });
                    let norm_range = range.start..events[end_idx].1.end;
                    let span = to_byte_range(self.normalized, &norm_range);
                    let mut content = String::new();
                    for (inner, _) in &events[index + 1..end_idx] {
                        if let Event::Text(text) = inner {
                            content.push_str(text);
                        }
                    }
                    let info = match kind {
                        CodeBlockKind::Fenced(info) => info.as_ref(),
                        CodeBlockKind::Indented => "",
                    };
                    let language = info
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_owned();
                    if self.normalized.normalized.is_generated_fence(range.start)
                        && matches!(language.as_str(), myst::FIGURE | myst::MATH)
                    {
                        let opts = myst::Options::read(&content);
                        let id = self
                            .prepared
                            .directive_at(range.start)
                            .map(|d| d.id.clone());
                        if language == myst::MATH {
                            push_block(
                                DocumentBlock::MathBlock {
                                    tex: opts.body.to_owned(),
                                    id,
                                    label: opts.label.map(str::to_owned),
                                    span,
                                },
                                &mut layout_stack,
                                &mut root_blocks,
                            );
                        } else {
                            let caption_events = crate::render::document_events(opts.body);
                            let caption = self.parse_inlines(&caption_events);
                            push_block(
                                DocumentBlock::Figure {
                                    src: opts.src.unwrap_or("").to_owned(),
                                    alt: opts.alt.to_owned(),
                                    id,
                                    label: opts.label.map(str::to_owned),
                                    align: opts.align.map(str::to_owned),
                                    width: opts.width.map(|v| v.to_string()),
                                    height: opts.height.map(|v| v.to_string()),
                                    caption,
                                    span,
                                },
                                &mut layout_stack,
                                &mut root_blocks,
                            );
                        }
                    } else {
                        let capabilities = if info.is_empty() {
                            None
                        } else if let Some(ext) = self.extensions.as_deref() {
                            ext.fence_capabilities(info)
                        } else {
                            fence_capabilities(info)
                        };
                        let rendered_blocks = if let Some(ext) = self.extensions.as_deref_mut()
                            && capabilities.as_ref().is_some_and(|c| {
                                c.preferred_document_mode != FenceDocumentMode::SourceCode
                            }) {
                            ext.render_fence_blocks(&content, info, self.theme)
                                .and_then(Result::ok)
                        } else {
                            None
                        };
                        push_block(
                            DocumentBlock::CodeFence {
                                language,
                                info: info.to_owned(),
                                source: content,
                                capabilities,
                                rendered_blocks,
                                span,
                            },
                            &mut layout_stack,
                            &mut root_blocks,
                        );
                    }
                    index = end_idx + 1;
                }
                Event::Start(Tag::FootnoteDefinition(label)) => {
                    let end_idx = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::FootnoteDefinition))
                    });
                    if collect_footnotes {
                        let norm_range = range.start..events[end_idx].1.end;
                        let span = to_byte_range(self.normalized, &norm_range);
                        let blocks = self.parse_blocks(&events[index + 1..end_idx], false);
                        let info = self.footnotes_index.lookup_info(label);
                        self.footnotes.push(DocumentFootnote {
                            number: info.as_ref().map(|(n, _)| *n),
                            label: label.as_ref().to_owned(),
                            anchor_id: info.map(|(_, id)| id),
                            blocks,
                            span,
                        });
                    }
                    index = end_idx + 1;
                }
                Event::Rule => {
                    let span = to_byte_range(self.normalized, range);
                    push_block(
                        DocumentBlock::ThematicBreak { span },
                        &mut layout_stack,
                        &mut root_blocks,
                    );
                    index += 1;
                }
                Event::Html(raw) | Event::InlineHtml(raw) => {
                    let span = to_byte_range(self.normalized, range);
                    let trimmed = raw.trim();
                    if !trimmed.is_empty() {
                        push_block(
                            DocumentBlock::RawHtml {
                                html: raw.as_ref().to_owned(),
                                span,
                            },
                            &mut layout_stack,
                            &mut root_blocks,
                        );
                    }
                    index += 1;
                }
                Event::DisplayMath(tex) => {
                    let span = to_byte_range(self.normalized, range);
                    push_block(
                        DocumentBlock::MathBlock {
                            tex: tex.as_ref().to_owned(),
                            id: None,
                            label: None,
                            span,
                        },
                        &mut layout_stack,
                        &mut root_blocks,
                    );
                    index += 1;
                }
                _ => {
                    index += 1;
                }
            }
        }

        // Flush any unclosed layout containers defensively.
        while let Some(open) = layout_stack.pop() {
            let block = finalize_layout(open, self.normalized, self.source.len());
            push_block(block, &mut layout_stack, &mut root_blocks);
        }

        root_blocks
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_layout_marker(
        &self,
        html: &str,
        structure: &LayoutStructure,
        plain_label: Option<String>,
        start: usize,
        end: usize,
        stack: &mut Vec<OpenLayout>,
        out: &mut Vec<DocumentBlock>,
    ) {
        match structure {
            LayoutStructure::OpenDefList => {
                stack.push(OpenLayout::DefinitionList {
                    start,
                    items: Vec::new(),
                    expect_term: false,
                });
            }
            LayoutStructure::CloseDefList => {
                if let Some(open) = stack.pop() {
                    let block = finalize_layout(open, self.normalized, end);
                    if let Some(OpenLayout::Container { blocks, .. }) = stack.last_mut() {
                        blocks.push(block);
                    } else {
                        out.push(block);
                    }
                }
            }
            LayoutStructure::OpenDefEntry => {
                stack.push(OpenLayout::DefinitionEntry {
                    start,
                    blocks: Vec::new(),
                });
            }
            LayoutStructure::CloseDefEntry => {
                if let Some(OpenLayout::DefinitionEntry { blocks, .. }) = stack.pop()
                    && let Some(OpenLayout::DefinitionList { items, .. }) = stack.last_mut()
                    && let Some(last) = items.last_mut()
                {
                    last.definitions.push(blocks);
                }
            }
            LayoutStructure::CloseContainer => {
                if let Some(open) = stack.pop() {
                    let block = finalize_layout(open, self.normalized, end);
                    if let Some(parent) = stack.last_mut() {
                        match parent {
                            OpenLayout::Container { blocks, .. }
                            | OpenLayout::DefinitionEntry { blocks, .. } => blocks.push(block),
                            OpenLayout::DefinitionList { .. } => out.push(block),
                        }
                    } else {
                        out.push(block);
                    }
                }
            }
            LayoutStructure::OpenContainer { kind, attrs } => {
                stack.push(OpenLayout::Container {
                    kind: (*kind).to_owned(),
                    title: plain_label,
                    attrs: attrs.clone(),
                    start,
                    blocks: Vec::new(),
                });
            }
            LayoutStructure::LeafHtml => {
                let span = to_byte_range(self.normalized, &(start..end));
                let trimmed = html.trim();
                let block = if let Some(inner) = trimmed
                    .strip_prefix("<!--sorane-auto-list:")
                    .and_then(|s| s.strip_suffix("-->"))
                {
                    let (kind, raw_title) = inner.split_once(':').unwrap_or((inner, ""));
                    let title = {
                        let t = unescape_html_basic(raw_title.trim());
                        (!t.is_empty()).then_some(t)
                    };
                    DocumentBlock::AutoList {
                        kind: kind.to_owned(),
                        title,
                        span,
                    }
                } else {
                    DocumentBlock::RawHtml {
                        html: html.to_owned(),
                        span,
                    }
                };
                if let Some(parent) = stack.last_mut() {
                    match parent {
                        OpenLayout::Container { blocks, .. }
                        | OpenLayout::DefinitionEntry { blocks, .. } => blocks.push(block),
                        OpenLayout::DefinitionList { .. } => out.push(block),
                    }
                } else {
                    out.push(block);
                }
            }
        }
    }

    fn parse_table(
        &mut self,
        events: &[SpannedEvent<'_>],
        aligns: &[Alignment],
        span: ByteRange,
    ) -> DocumentBlock {
        let plain_events: Vec<Event<'_>> = events.iter().map(|(e, _)| e.clone()).collect();
        let layout_rows = table_spans::compute_table_layout(&plain_events);
        let alignments: Vec<Option<FenceTableAlign>> =
            aligns.iter().copied().map(map_alignment).collect();
        let mut headers = Vec::new();
        let mut rows = Vec::new();

        for row in layout_rows {
            let mut row_start: Option<usize> = None;
            let mut row_end = 0usize;
            let mut cells = Vec::new();
            for (col_idx, cell) in row.cells.into_iter().enumerate() {
                if row_start.is_none() {
                    row_start = Some(events[cell.start].1.start);
                }
                row_end = events[cell.end].1.end;
                if cell.omitted {
                    continue;
                }
                let mut nested_table = None;
                let filtered: Vec<SpannedEvent<'_>> = events[cell.start + 1..cell.end]
                    .iter()
                    .enumerate()
                    .filter(|(rel, (ev, _))| {
                        let abs = cell.start + 1 + rel;
                        if cell.marker_indices.contains(&abs) {
                            return false;
                        }
                        if let Event::InlineHtml(raw) = ev
                            && let Some(nested_md) = table_spans::nested_source(raw)
                        {
                            let nested_events = crate::render::document_events(&nested_md);
                            let nested_blocks = self.parse_blocks(&nested_events, false);
                            if let Some(first) = nested_blocks.into_iter().next() {
                                nested_table = Some(Box::new(first));
                            }
                            return false;
                        }
                        true
                    })
                    .map(|(_, pair)| pair.clone())
                    .collect();
                let inlines = self.parse_inlines(&filtered);
                let text = inlines_plain_text(&inlines);
                cells.push(DocumentTableCell {
                    inlines,
                    text,
                    colspan: cell.width,
                    rowspan: cell.height,
                    is_header: row.head,
                    align: alignments.get(col_idx).copied().flatten(),
                    nested_table,
                });
            }
            let row_range = row_start.unwrap_or(0)..row_end;
            let row_span = to_byte_range(self.normalized, &row_range);
            let doc_row = DocumentTableRow {
                cells,
                span: row_span,
            };
            if row.head {
                headers.push(doc_row);
            } else {
                rows.push(doc_row);
            }
        }

        DocumentBlock::Table {
            caption: None,
            label: None,
            alignments,
            headers,
            rows,
            span,
        }
    }

    fn parse_list_items(&mut self, events: &[SpannedEvent<'_>]) -> Vec<DocumentListItem> {
        let mut items = Vec::new();
        let mut index = 0usize;
        while index < events.len() {
            if let (Event::Start(Tag::Item), range) = &events[index] {
                let end_idx =
                    find_matching_end(events, index + 1, |e| matches!(e, Event::End(TagEnd::Item)));
                let norm_range = range.start..events[end_idx].1.end;
                let span = to_byte_range(self.normalized, &norm_range);
                let inner = &events[index + 1..end_idx];
                let (checked, body_slice) = match inner.first() {
                    Some((Event::TaskListMarker(c), _)) => (Some(*c), &inner[1..]),
                    _ => (None, inner),
                };
                // Tight lists omit Paragraph tags around inline items; wrap them cleanly.
                let blocks = if body_slice.iter().any(|(e, _)| {
                    matches!(
                        e,
                        Event::Start(
                            Tag::Paragraph
                                | Tag::List(_)
                                | Tag::BlockQuote(_)
                                | Tag::CodeBlock(_)
                                | Tag::Table(_)
                                | Tag::Heading { .. }
                        )
                    )
                }) {
                    self.parse_blocks(body_slice, false)
                } else {
                    let inlines = self.parse_inlines(body_slice);
                    let text = inlines_plain_text(&inlines);
                    if inlines.is_empty() {
                        Vec::new()
                    } else {
                        vec![DocumentBlock::Paragraph {
                            inlines,
                            text,
                            span,
                        }]
                    }
                };
                items.push(DocumentListItem {
                    checked,
                    blocks,
                    span,
                });
                index = end_idx + 1;
            } else {
                index += 1;
            }
        }
        items
    }

    fn parse_inlines(&self, events: &[SpannedEvent<'_>]) -> Vec<DocumentInline> {
        let mut out = Vec::new();
        let mut index = 0usize;
        while index < events.len() {
            let (event, range) = &events[index];
            match event {
                Event::Text(_) => {
                    let (run, consumed) = TextRun::read(&events[index..], self.source);
                    for span in run.spans() {
                        out.push(self.convert_inline_span(span));
                    }
                    index += consumed;
                }
                Event::Code(text) => {
                    if let Some(critic_html) = self
                        .review
                        .html(self.normalized.normalized.original(range.start))
                    {
                        out.extend(parse_critic_inlines(critic_html, text.as_ref()));
                    } else {
                        out.push(DocumentInline::Code {
                            text: text.as_ref().to_owned(),
                        });
                    }
                    index += 1;
                }
                Event::InlineMath(tex) => {
                    out.push(DocumentInline::Math {
                        tex: tex.as_ref().to_owned(),
                        display: false,
                    });
                    index += 1;
                }
                Event::DisplayMath(tex) => {
                    out.push(DocumentInline::Math {
                        tex: tex.as_ref().to_owned(),
                        display: true,
                    });
                    index += 1;
                }
                Event::FootnoteReference(label) => {
                    let info = self.footnotes_index.lookup_info(label);
                    out.push(DocumentInline::FootnoteRef {
                        label: label.as_ref().to_owned(),
                        number: info.as_ref().map(|(n, _)| *n),
                        anchor_id: info.map(|(_, id)| id),
                    });
                    index += 1;
                }
                Event::Start(Tag::Strong) => {
                    let end = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::Strong))
                    });
                    out.push(DocumentInline::Strong {
                        children: self.parse_inlines(&events[index + 1..end]),
                    });
                    index = end + 1;
                }
                Event::Start(Tag::Emphasis) => {
                    let end = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::Emphasis))
                    });
                    out.push(DocumentInline::Emphasis {
                        children: self.parse_inlines(&events[index + 1..end]),
                    });
                    index = end + 1;
                }
                Event::Start(Tag::Strikethrough) => {
                    let end = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::Strikethrough))
                    });
                    out.push(DocumentInline::Strikethrough {
                        children: self.parse_inlines(&events[index + 1..end]),
                    });
                    index = end + 1;
                }
                Event::Start(Tag::Link {
                    dest_url, title, ..
                }) => {
                    let end = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::Link))
                    });
                    let title = (!title.is_empty()).then(|| title.as_ref().to_owned());
                    out.push(DocumentInline::Link {
                        href: dest_url.as_ref().to_owned(),
                        title,
                        children: self.parse_inlines(&events[index + 1..end]),
                    });
                    index = end + 1;
                }
                Event::Start(Tag::Image {
                    dest_url, title, ..
                }) => {
                    let end = find_matching_end(events, index + 1, |e| {
                        matches!(e, Event::End(TagEnd::Image))
                    });
                    let alt_inlines = self.parse_inlines(&events[index + 1..end]);
                    let alt = inlines_plain_text(&alt_inlines);
                    let title = (!title.is_empty()).then(|| title.as_ref().to_owned());
                    out.push(DocumentInline::Image {
                        src: dest_url.as_ref().to_owned(),
                        alt,
                        title,
                    });
                    index = end + 1;
                }
                Event::SoftBreak => {
                    out.push(DocumentInline::SoftBreak);
                    index += 1;
                }
                Event::HardBreak => {
                    out.push(DocumentInline::HardBreak);
                    index += 1;
                }
                Event::InlineHtml(raw) | Event::Html(raw) => {
                    out.push(DocumentInline::RawHtml {
                        html: raw.as_ref().to_owned(),
                    });
                    index += 1;
                }
                _ => {
                    index += 1;
                }
            }
        }
        out
    }

    fn convert_inline_span(&self, span: Span<'_>) -> DocumentInline {
        match span {
            Span::Text(text) => DocumentInline::Text {
                text: text.to_owned(),
            },
            Span::Ruby(base, ruby) => DocumentInline::Ruby {
                base: base.to_owned(),
                ruby: ruby.to_owned(),
            },
            Span::Japanese(style, text) => DocumentInline::JapaneseStyle {
                style: style.to_owned(),
                text: text.to_owned(),
            },
            Span::Styled("u", text) => DocumentInline::Underline {
                children: vec![DocumentInline::Text {
                    text: text.to_owned(),
                }],
            },
            Span::Styled("mark", text) => DocumentInline::Highlight {
                children: vec![DocumentInline::Text {
                    text: text.to_owned(),
                }],
            },
            Span::Styled("sup", text) => DocumentInline::Superscript {
                children: vec![DocumentInline::Text {
                    text: text.to_owned(),
                }],
            },
            Span::Styled(_, text) => DocumentInline::Subscript {
                children: vec![DocumentInline::Text {
                    text: text.to_owned(),
                }],
            },
            Span::CrossRef(raw, _) => {
                let target_id = raw.strip_prefix('@').unwrap_or(raw).to_owned();
                let label = if let Some(policy_id) = target_id.strip_prefix("policy:") {
                    self.policy_titles.get(policy_id).cloned()
                } else {
                    self.crossrefs.label(&target_id).map(str::to_owned)
                };
                let resolved = label.is_some();
                DocumentInline::CrossRef {
                    raw: raw.to_owned(),
                    target_id,
                    label,
                    resolved,
                }
            }
            Span::Citation(raw, _) => {
                let keys = crate::citations::citation_keys(raw);
                let (formatted, unresolved) = self.citations.format(raw, false);
                DocumentInline::Citation {
                    raw: raw.to_owned(),
                    keys,
                    formatted: (!unresolved).then_some(formatted),
                }
            }
            Span::Term(raw, _) => {
                let inner = raw
                    .strip_prefix("[[term:")
                    .and_then(|s| s.strip_suffix("]]"))
                    .unwrap_or(raw);
                let (id, display) = match inner.split_once('|') {
                    Some((k, d)) => (k.trim(), d.trim()),
                    None => (inner.trim(), inner.trim()),
                };
                let term = self.options.glossary.get(id);
                let display = if display == id {
                    term.map_or_else(|| display.to_owned(), |t| t.title.clone())
                } else {
                    display.to_owned()
                };
                DocumentInline::TermRef {
                    id: id.to_owned(),
                    display,
                    definition: term.and_then(|t| t.description.clone()),
                }
            }
            Span::EntityRef(raw, _) => {
                let inner = raw
                    .strip_prefix("[[")
                    .and_then(|s| s.strip_suffix("]]"))
                    .unwrap_or(raw);
                let (kind, rest) = inner.split_once(':').unwrap_or(("ref", inner));
                let (id, display) = match rest.split_once('|') {
                    Some((k, d)) => (k.trim(), d.trim()),
                    None => (rest.trim(), rest.trim()),
                };
                let target = self.spec_entities.get(&(kind.to_owned(), id.to_owned()));
                let display = if display == id {
                    target
                        .and_then(|t| t.label.clone())
                        .unwrap_or_else(|| id.to_owned())
                } else {
                    display.to_owned()
                };
                DocumentInline::EntityRef {
                    kind: kind.to_owned(),
                    id: id.to_owned(),
                    display,
                    anchor_id: target.map(|t| t.anchor.clone()),
                }
            }
            Span::Wiki(raw, _) => {
                let is_embed = raw.starts_with('!');
                let inner = raw
                    .trim_start_matches('!')
                    .strip_prefix("[[")
                    .and_then(|s| s.strip_suffix("]]"))
                    .unwrap_or(raw);
                let (target, display) = match inner.split_once('|') {
                    Some((t, d)) => (t.trim(), d.trim()),
                    None => (inner.trim(), inner.trim()),
                };
                let resolved_href = if is_embed {
                    self.options.image_links.get(target).cloned()
                } else if let Some(heading) = target.strip_prefix('#') {
                    Some(format!("#{heading}"))
                } else if let Some((note, heading)) = target.split_once('#') {
                    self.options.note_links.get(note).map(|link| {
                        link.headings
                            .get(heading)
                            .cloned()
                            .unwrap_or_else(|| format!("{}#{heading}", link.href))
                    })
                } else {
                    self.options
                        .note_links
                        .get(target)
                        .map(|link| link.href.clone())
                };
                DocumentInline::WikiLink {
                    target: target.to_owned(),
                    display: display.to_owned(),
                    resolved_href,
                    is_embed,
                }
            }
            Span::IndexTerm(text, attrs) => {
                let (term, sub, sort) = crate::inline::parse_index_term_attrs(text, attrs);
                DocumentInline::IndexTerm {
                    text: text.to_owned(),
                    term,
                    sub,
                    sort,
                }
            }
            Span::Sidenote(text) => DocumentInline::Sidenote {
                text: text.to_owned(),
            },
        }
    }
}

fn finalize_layout(
    open: OpenLayout,
    normalized: &NormalizedSource<'_, '_>,
    end: usize,
) -> DocumentBlock {
    match open {
        OpenLayout::Container {
            kind,
            title,
            attrs,
            start,
            blocks,
        } => DocumentBlock::Container {
            kind,
            title,
            attrs,
            blocks,
            span: to_byte_range(normalized, &(start..end)),
        },
        OpenLayout::DefinitionList { start, items, .. } => DocumentBlock::DefinitionList {
            items,
            span: to_byte_range(normalized, &(start..end)),
        },
        OpenLayout::DefinitionEntry { start, blocks, .. } => DocumentBlock::Container {
            kind: "dd".to_owned(),
            title: None,
            attrs: BTreeMap::new(),
            blocks,
            span: to_byte_range(normalized, &(start..end)),
        },
    }
}

fn parse_critic_inlines(critic_html: &str, fallback_label: &str) -> Vec<DocumentInline> {
    let mut out = Vec::new();
    let mut rest = critic_html;
    while !rest.is_empty() {
        let next_del = rest.strip_prefix("<del class=\"critic\"");
        let next_ins = rest.strip_prefix("<ins class=\"critic\"");
        let next_comment = rest.strip_prefix("<span class=\"critic-comment\"");
        let next_mark = rest.strip_prefix("<mark>");

        if let Some(after_prefix) = next_del
            && let Some((inner, tail)) = take_tag_inner(after_prefix, "</del>")
        {
            out.push(DocumentInline::CriticDel {
                children: vec![DocumentInline::Text {
                    text: unescape_html_basic(inner),
                }],
            });
            rest = tail;
            continue;
        }
        if let Some(after_prefix) = next_ins
            && let Some((inner, tail)) = take_tag_inner(after_prefix, "</ins>")
        {
            out.push(DocumentInline::CriticIns {
                children: vec![DocumentInline::Text {
                    text: unescape_html_basic(inner),
                }],
            });
            rest = tail;
            continue;
        }
        if let Some(after_prefix) = next_comment
            && let Some((inner, tail)) = take_tag_inner(after_prefix, "</span>")
        {
            out.push(DocumentInline::CriticComment {
                text: unescape_html_basic(inner),
            });
            rest = tail;
            continue;
        }
        if let Some(after_open) = next_mark
            && let Some((inner, tail)) = after_open.split_once("</mark>")
        {
            out.push(DocumentInline::CriticHighlight {
                children: vec![DocumentInline::Text {
                    text: unescape_html_basic(inner),
                }],
            });
            rest = tail;
            continue;
        }
        break;
    }
    if out.is_empty() {
        out.push(DocumentInline::Text {
            text: fallback_label.to_owned(),
        });
    }
    out
}

fn take_tag_inner<'a>(after_tag_prefix: &'a str, close_tag: &str) -> Option<(&'a str, &'a str)> {
    let (_, body) = after_tag_prefix.split_once('>')?;
    body.split_once(close_tag)
}

fn unescape_html_basic(raw: &str) -> String {
    raw.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn find_matching_end(
    events: &[SpannedEvent<'_>],
    start: usize,
    is_end: impl Fn(&Event<'_>) -> bool,
) -> usize {
    let mut depth = 1usize;
    let is_start = match start.checked_sub(1).map(|i| &events[i].0) {
        Some(Event::Start(Tag::List(_))) => |e: &Event<'_>| matches!(e, Event::Start(Tag::List(_))),
        Some(Event::Start(Tag::Item)) => |e: &Event<'_>| matches!(e, Event::Start(Tag::Item)),
        Some(Event::Start(Tag::BlockQuote(_))) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::BlockQuote(_)))
        }
        Some(Event::Start(Tag::Strong)) => |e: &Event<'_>| matches!(e, Event::Start(Tag::Strong)),
        Some(Event::Start(Tag::Emphasis)) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::Emphasis))
        }
        Some(Event::Start(Tag::Strikethrough)) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::Strikethrough))
        }
        Some(Event::Start(Tag::Link { .. })) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::Link { .. }))
        }
        Some(Event::Start(Tag::Image { .. })) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::Image { .. }))
        }
        _ => |_: &Event<'_>| false,
    };
    for (idx, (ev, _)) in events.iter().enumerate().skip(start) {
        if is_start(ev) {
            depth += 1;
        } else if is_end(ev) {
            depth -= 1;
            if depth == 0 {
                return idx;
            }
        }
    }
    events.len().saturating_sub(1)
}

fn block_span(block: &DocumentBlock) -> ByteRange {
    match block {
        DocumentBlock::Heading { span, .. }
        | DocumentBlock::Paragraph { span, .. }
        | DocumentBlock::Table { span, .. }
        | DocumentBlock::List { span, .. }
        | DocumentBlock::BlockQuote { span, .. }
        | DocumentBlock::Callout { span, .. }
        | DocumentBlock::Container { span, .. }
        | DocumentBlock::CodeFence { span, .. }
        | DocumentBlock::MathBlock { span, .. }
        | DocumentBlock::Figure { span, .. }
        | DocumentBlock::DefinitionList { span, .. }
        | DocumentBlock::ThematicBreak { span }
        | DocumentBlock::Toc { span }
        | DocumentBlock::Bibliography { span }
        | DocumentBlock::AutoList { span, .. }
        | DocumentBlock::RawHtml { span, .. } => *span,
    }
}

fn inlines_plain_text(inlines: &[DocumentInline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            DocumentInline::Text { text }
            | DocumentInline::Code { text }
            | DocumentInline::JapaneseStyle { text, .. }
            | DocumentInline::CriticComment { text }
            | DocumentInline::IndexTerm { text, .. }
            | DocumentInline::Sidenote { text } => out.push_str(text),
            DocumentInline::Math { tex, .. } => out.push_str(tex),
            DocumentInline::Ruby { base, .. } => out.push_str(base),
            DocumentInline::CrossRef { label, raw, .. } => {
                out.push_str(label.as_deref().unwrap_or(raw));
            }
            DocumentInline::Citation { formatted, raw, .. } => {
                out.push_str(formatted.as_deref().unwrap_or(raw));
            }
            DocumentInline::TermRef { display, .. }
            | DocumentInline::EntityRef { display, .. }
            | DocumentInline::WikiLink { display, .. } => out.push_str(display),
            DocumentInline::Image { alt, .. } => out.push_str(alt),
            DocumentInline::FootnoteRef { label, .. } => out.push_str(label),
            DocumentInline::Strong { children }
            | DocumentInline::Emphasis { children }
            | DocumentInline::Strikethrough { children }
            | DocumentInline::Underline { children }
            | DocumentInline::Highlight { children }
            | DocumentInline::Superscript { children }
            | DocumentInline::Subscript { children }
            | DocumentInline::Link { children, .. }
            | DocumentInline::CriticIns { children }
            | DocumentInline::CriticDel { children }
            | DocumentInline::CriticHighlight { children } => {
                out.push_str(&inlines_plain_text(children));
            }
            DocumentInline::SoftBreak | DocumentInline::HardBreak => out.push('\n'),
            DocumentInline::RawHtml { .. } => {}
        }
    }
    out
}

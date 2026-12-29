// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure, read-only document structure extraction for linting, tooling, and indexing.

use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
};

use pulldown_cmark::{CodeBlockKind, Event, LinkType, Tag, TagEnd};
use serde::Serialize;

use crate::{
    Audience, ManualProfile, Metadata, MetadataError, RenderOptions,
    crossrefs::CrossRefs,
    fence,
    inline::{Span, SpannedEvent, TextRun},
    ir::{NormalizedSource, PreparedDocument, PreparedOutcome, PreparedSource},
    local_links::{self, Target},
    myst,
    publication::{self, SelectedBody},
    table_spans::{self, Marker},
};

/// A UTF-8 byte range and 1-based line/column positions in the input document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TextSpan {
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

/// A heading extracted from the selected document edition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalyzedHeading {
    pub level: u8,
    pub id: String,
    pub explicit_id: Option<String>,
    pub text: String,
    pub span: TextSpan,
    pub section_end: usize,
}

/// Kind of explicit anchor label declared in a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum LabelKind {
    Heading,
    Figure,
    Table,
    Equation,
    Section,
    Directive,
}

/// An explicit label declared on a heading, caption, or MyST directive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalyzedLabel {
    pub id: String,
    pub kind: LabelKind,
    pub span: TextSpan,
}

/// Kind of link or reference found in the selected document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum LinkKind {
    Markdown,
    Autolink,
    WikiHeading,
    WikiNote,
    CrossRef,
    MystRef,
    Term,
    EntityRef,
    Citation,
}

/// A link, cross-reference, glossary term, or citation in the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalyzedLink {
    pub kind: LinkKind,
    pub target: String,
    pub text: String,
    pub span: TextSpan,
}

/// An image or MyST `{figure}` in the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalyzedImage {
    pub dest: String,
    pub alt: String,
    pub is_myst_figure: bool,
    pub span: TextSpan,
}

/// A fenced code block or diagram/specification fence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalyzedFence {
    pub language: String,
    pub info: String,
    pub alt: Option<String>,
    pub is_visual: bool,
    pub source: String,
    pub span: TextSpan,
}

/// Footnote definition and reference occurrences grouped by lowercased label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalyzedFootnote {
    pub label: String,
    pub defined: Vec<TextSpan>,
    pub references: Vec<TextSpan>,
}

/// A header cell inside a GFM table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalyzedTableHeaderCell {
    pub text: String,
    pub covered_by_span: bool,
    pub span: TextSpan,
}

/// Structural summary of a Markdown table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalyzedTable {
    pub header_cells: Vec<AnalyzedTableHeaderCell>,
    pub span: TextSpan,
}

/// Read-only structural analysis of the selected document edition.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentAnalysis {
    pub metadata: Option<Metadata>,
    pub audience: Option<Audience>,
    pub manual_profile: Option<ManualProfile>,
    pub headings: Vec<AnalyzedHeading>,
    pub labels: Vec<AnalyzedLabel>,
    pub links: Vec<AnalyzedLink>,
    pub images: Vec<AnalyzedImage>,
    pub fences: Vec<AnalyzedFence>,
    pub footnotes: Vec<AnalyzedFootnote>,
    pub tables: Vec<AnalyzedTable>,
}

pub(crate) struct LineIndex<'a> {
    source: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineIndex<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        let mut starts = vec![0];
        for (index, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                starts.push(index + 1);
            }
        }
        Self { source, starts }
    }

    pub(crate) fn line_col(&self, offset: usize) -> (usize, usize) {
        let offset = self.source.floor_char_boundary(offset);
        let idx = self
            .starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let line_start = self.starts[idx];
        let column = self.source[line_start..offset].chars().count() + 1;
        (idx + 1, column)
    }

    pub(crate) fn source(&self) -> &'a str {
        self.source
    }

    pub(crate) fn span_of(&self, start: usize, end: usize) -> TextSpan {
        let start = self.source.floor_char_boundary(start);
        let end = self.source.floor_char_boundary(end.max(start));
        let (line, column) = self.line_col(start);
        let (end_line, end_column) = self.line_col(end);
        TextSpan {
            start,
            end,
            line,
            column,
            end_line,
            end_column,
        }
    }
}

pub(crate) struct ProseSegment {
    pub(crate) orig_start: usize,
    pub(crate) orig_end: usize,
    pub(crate) verbatim_in_source: bool,
    pub(crate) text: String,
}

pub(crate) struct AnalysisContext<'a> {
    pub(crate) analysis: DocumentAnalysis,
    pub(crate) line_index: LineIndex<'a>,
    pub(crate) body: SelectedBody<'a>,
    pub(crate) heading_body_starts: Vec<usize>,
    pub(crate) prose_segments: Vec<ProseSegment>,
    pub(crate) extra_anchors: HashSet<String>,
    pub(crate) policies: Vec<(crate::analysis::policy::PolicyItem, TextSpan)>,
    pub(crate) policy_titles: BTreeMap<String, String>,
}

/// Analyze a Markdown document without rendering fence payloads.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{RenderOptions, analyze};
///
/// let analysis = analyze("## 手続 {#apply}\n\n[Top](#apply)", &RenderOptions::default())?;
/// assert_eq!(analysis.headings[0].id, "apply");
/// assert_eq!(analysis.links.len(), 1);
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn analyze(source: &str, options: &RenderOptions) -> Result<DocumentAnalysis, MetadataError> {
    analyze_internal(source, options).map(|ctx| ctx.analysis)
}

/// Classification of a top-level Markdown block in [`DocumentSourceMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SourceBlockKind {
    Heading,
    Paragraph,
    List,
    Table,
    BlockQuote,
    CodeBlock,
    Fence,
    Rule,
    FootnoteDefinition,
    Html,
    PageBreak,
}

/// One top-level block mapped back to its original UTF-8 byte/line/column span.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceBlock {
    pub index: usize,
    pub kind: SourceBlockKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub span: TextSpan,
}

/// Block-level source map linking top-level parsed blocks to original source positions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentSourceMap {
    pub blocks: Vec<SourceBlock>,
    pub body_spans: Vec<crate::SourceSpan>,
}

/// Build a block-level source map for the selected edition of `source`.
pub fn source_map(
    source: &str,
    options: &RenderOptions,
) -> Result<DocumentSourceMap, MetadataError> {
    let line_index = LineIndex::new(source);
    let prepared_source = PreparedSource::prepare(source, options)?;
    let normalized_source = prepared_source.normalize();
    let doc = match PreparedDocument::build(
        &normalized_source,
        prepared_source.metadata.as_ref(),
        &prepared_source.review,
        options,
        true,
        |_| None,
    ) {
        PreparedOutcome::Ready(doc) => doc,
        PreparedOutcome::ReviewSourceFallback { .. } => {
            drop(normalized_source);
            let PreparedSource { body, .. } = prepared_source;
            return Ok(DocumentSourceMap {
                blocks: Vec::new(),
                body_spans: body.spans,
            });
        }
    };

    let events = &doc.events;
    let mut blocks = Vec::new();
    let mut depth = 0usize;
    let mut open_block: Option<(SourceBlockKind, Option<String>, usize)> = None;
    let mut idx = 0usize;

    while idx < events.len() {
        let (event, range) = &events[idx];
        if depth == 0 {
            match event {
                Event::Start(Tag::CodeBlock(kind)) => {
                    let end_idx = find_matching_code_block(events, idx + 1);
                    let block_end = events[end_idx].1.end;
                    let (block_kind, label) = match kind {
                        CodeBlockKind::Fenced(info) => {
                            let lang = fence::fence_info(info)
                                .map(|(l, _)| l)
                                .or_else(|| info.split_whitespace().next())
                                .filter(|l| !l.is_empty())
                                .map(str::to_owned);
                            if fence::fence_capabilities(info).is_some() {
                                (SourceBlockKind::Fence, lang)
                            } else {
                                (SourceBlockKind::CodeBlock, lang)
                            }
                        }
                        CodeBlockKind::Indented => (SourceBlockKind::CodeBlock, None),
                    };
                    let span =
                        map_range(&normalized_source, &(range.start..block_end), &line_index);
                    blocks.push(SourceBlock {
                        index: blocks.len(),
                        kind: block_kind,
                        label,
                        span,
                    });
                    idx = end_idx + 1;
                    continue;
                }
                Event::Start(Tag::HtmlBlock) => {
                    let end_idx = find_matching_end(
                        events,
                        idx + 1,
                        |e| matches!(e, Event::Start(Tag::HtmlBlock)),
                        |e| matches!(e, Event::End(TagEnd::HtmlBlock)),
                    );
                    let block_end = events[end_idx].1.end;
                    let mut raw = String::new();
                    for (inner, _) in &events[idx + 1..end_idx] {
                        if let Event::Html(h) = inner {
                            raw.push_str(h);
                        }
                    }
                    let kind = if raw.contains("sorane-pagebreak") {
                        Some(SourceBlockKind::PageBreak)
                    } else if raw.contains("<!--sorane-layout-->") {
                        normalized_source
                            .normalized
                            .layout_marker(range.start)
                            .and_then(|marker| match &marker.kind {
                                myst::LayoutMarkerKind::Html { html: tag, .. }
                                    if tag.contains("sorane-pagebreak") =>
                                {
                                    Some(SourceBlockKind::PageBreak)
                                }
                                _ => None,
                            })
                    } else if raw.trim_start().starts_with("<!--sorane-layout") {
                        None
                    } else {
                        Some(SourceBlockKind::Html)
                    };
                    if let Some(kind) = kind {
                        let span =
                            map_range(&normalized_source, &(range.start..block_end), &line_index);
                        blocks.push(SourceBlock {
                            index: blocks.len(),
                            kind,
                            label: None,
                            span,
                        });
                    }
                    idx = end_idx + 1;
                    continue;
                }
                Event::Rule => {
                    blocks.push(SourceBlock {
                        index: blocks.len(),
                        kind: SourceBlockKind::Rule,
                        label: None,
                        span: map_range(&normalized_source, range, &line_index),
                    });
                    idx += 1;
                    continue;
                }
                Event::Html(raw) => {
                    let kind = if raw.contains("sorane-pagebreak") {
                        Some(SourceBlockKind::PageBreak)
                    } else if raw.contains("<!--sorane-layout-->") {
                        normalized_source
                            .normalized
                            .layout_marker(range.start)
                            .and_then(|marker| match &marker.kind {
                                myst::LayoutMarkerKind::Html { html: tag, .. }
                                    if tag.contains("sorane-pagebreak") =>
                                {
                                    Some(SourceBlockKind::PageBreak)
                                }
                                _ => None,
                            })
                    } else if raw.trim_start().starts_with("<!--sorane-layout") {
                        None
                    } else {
                        Some(SourceBlockKind::Html)
                    };
                    if let Some(kind) = kind {
                        blocks.push(SourceBlock {
                            index: blocks.len(),
                            kind,
                            label: None,
                            span: map_range(&normalized_source, range, &line_index),
                        });
                    }
                    idx += 1;
                    continue;
                }
                Event::Start(tag) => {
                    let (kind, label) = match tag {
                        Tag::Heading { .. } => {
                            let label = doc.heading_at(range.start).map(|h| h.text.clone());
                            (SourceBlockKind::Heading, label)
                        }
                        Tag::Paragraph => (SourceBlockKind::Paragraph, None),
                        Tag::List(_) => (SourceBlockKind::List, None),
                        Tag::Table(_) => (SourceBlockKind::Table, None),
                        Tag::BlockQuote(_) => (SourceBlockKind::BlockQuote, None),
                        Tag::FootnoteDefinition(label) => {
                            (SourceBlockKind::FootnoteDefinition, Some(label.to_string()))
                        }
                        _ => (SourceBlockKind::Paragraph, None),
                    };
                    open_block = Some((kind, label, range.start));
                    depth = 1;
                    idx += 1;
                    continue;
                }
                _ => {
                    idx += 1;
                    continue;
                }
            }
        }

        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth -= 1;
                if depth == 0
                    && let Some((kind, label, start_off)) = open_block.take()
                {
                    let span = map_range(&normalized_source, &(start_off..range.end), &line_index);
                    blocks.push(SourceBlock {
                        index: blocks.len(),
                        kind,
                        label,
                        span,
                    });
                }
            }
            _ => {}
        }
        idx += 1;
    }

    if let Some((kind, label, start_off)) = open_block.take() {
        let eof_end = events.last().map_or(start_off, |(_, r)| r.end);
        let span = map_range(&normalized_source, &(start_off..eof_end), &line_index);
        blocks.push(SourceBlock {
            index: blocks.len(),
            kind,
            label,
            span,
        });
    }

    drop(normalized_source);
    let PreparedSource { body, .. } = prepared_source;
    Ok(DocumentSourceMap {
        blocks,
        body_spans: body.spans,
    })
}

pub(crate) fn analyze_internal<'a>(
    source: &'a str,
    options: &RenderOptions,
) -> Result<AnalysisContext<'a>, MetadataError> {
    let line_index = LineIndex::new(source);
    let prepared_source = PreparedSource::prepare(source, options)?;
    let (audience, manual_profile) =
        publication::effective_edition(prepared_source.metadata.as_ref(), options);
    let normalized_source = prepared_source.normalize();
    let doc = match PreparedDocument::build(
        &normalized_source,
        prepared_source.metadata.as_ref(),
        &prepared_source.review,
        options,
        true,
        |input| fence::render_fence(&input.source, &input.info),
    ) {
        PreparedOutcome::Ready(doc) => doc,
        PreparedOutcome::ReviewSourceFallback { .. } => {
            drop(normalized_source);
            let PreparedSource { metadata, body, .. } = prepared_source;
            return Ok(AnalysisContext {
                analysis: DocumentAnalysis {
                    metadata,
                    audience,
                    manual_profile,
                    headings: Vec::new(),
                    labels: Vec::new(),
                    links: Vec::new(),
                    images: Vec::new(),
                    fences: Vec::new(),
                    footnotes: Vec::new(),
                    tables: Vec::new(),
                },
                line_index,
                body,
                heading_body_starts: Vec::new(),
                prose_segments: Vec::new(),
                extra_anchors: HashSet::new(),
                policies: Vec::new(),
                policy_titles: BTreeMap::new(),
            });
        }
    };

    let norm_source = normalized_source.text();
    let body_len = prepared_source.body.text.len();
    let events = &doc.events;
    let crossrefs = &doc.crossrefs;

    let mut headings = Vec::new();
    let mut heading_body_starts = Vec::new();
    let mut labels = Vec::new();
    let mut links = Vec::new();
    let mut images = Vec::new();
    let mut fences = Vec::new();
    let mut tables = Vec::new();
    let mut prose_segments = Vec::new();
    let mut footnotes: BTreeMap<String, AnalyzedFootnote> = BTreeMap::new();

    let mut image_depth = 0usize;
    let mut link_depth = 0usize;
    let mut code_depth = 0usize;
    let mut open_footnotes: Vec<(String, usize, usize)> = Vec::new();
    let mut open_tables: Vec<(usize, usize)> = Vec::new();

    let mut index = 0usize;
    while index < events.len() {
        let (event, range) = &events[index];
        match event {
            Event::Start(Tag::Paragraph) => {
                if let Some(id) = caption_id(crossrefs, range.start) {
                    labels.push(AnalyzedLabel {
                        id: id.to_owned(),
                        kind: crossref_label_kind(id),
                        span: map_range(&normalized_source, range, &line_index),
                    });
                } else if let Some(label) =
                    local_links::heading_label(&events[index..], norm_source)
                {
                    labels.push(AnalyzedLabel {
                        id: label.to_owned(),
                        kind: LabelKind::Heading,
                        span: map_range(&normalized_source, range, &line_index),
                    });
                    index += 3;
                    continue;
                }
                index += 1;
            }
            Event::Start(Tag::Heading { .. }) => {
                let resolved = doc.heading_at(range.start).expect("resolved heading in IR");
                let span = map_range(&normalized_source, &resolved.norm_range, &line_index);
                if resolved.has_heading_attr_id
                    && let Some(ref explicit_id) = resolved.explicit_id
                {
                    labels.push(AnalyzedLabel {
                        id: explicit_id.clone(),
                        kind: crossref_label_kind(explicit_id),
                        span: span.clone(),
                    });
                }
                heading_body_starts.push(
                    normalized_source
                        .normalized
                        .original(range.start)
                        .min(body_len),
                );
                headings.push(AnalyzedHeading {
                    level: resolved.level,
                    id: resolved.id.clone(),
                    explicit_id: resolved.explicit_id.clone(),
                    text: resolved.text.clone(),
                    span,
                    section_end: source.len(),
                });
                index += 1;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                code_depth += 1;
                let end_idx = find_matching_code_block(events, index + 1);
                let block_end = events[end_idx].1.end;
                if let CodeBlockKind::Fenced(info) = kind {
                    let mut content = String::new();
                    for (inner, _) in &events[index + 1..end_idx] {
                        if let Event::Text(text) = inner {
                            content.push_str(text);
                        }
                    }
                    let generated_myst =
                        normalized_source.normalized.is_generated_fence(range.start);
                    let language = info.split_whitespace().next().unwrap_or_default();
                    let span =
                        map_range(&normalized_source, &(range.start..block_end), &line_index);
                    if generated_myst && language == myst::FIGURE {
                        let opts = myst::Options::read(&content);
                        if let Some(directive) = doc.directive_at(range.start) {
                            labels.push(AnalyzedLabel {
                                id: directive.id.clone(),
                                kind: LabelKind::Directive,
                                span: span.clone(),
                            });
                        }
                        if let Some(src) = opts.src {
                            images.push(AnalyzedImage {
                                dest: src.to_owned(),
                                alt: opts.alt.to_owned(),
                                is_myst_figure: true,
                                span: span.clone(),
                            });
                        }
                        fences.push(AnalyzedFence {
                            language: "{figure}".into(),
                            info: opts
                                .src
                                .map_or_else(|| "{figure}".into(), |s| format!("{{figure}} {s}")),
                            alt: (!opts.alt.trim().is_empty()).then(|| opts.alt.to_owned()),
                            is_visual: false,
                            source: opts.body.to_owned(),
                            span,
                        });
                    } else if generated_myst && language == myst::MATH {
                        if let Some(directive) = doc.directive_at(range.start) {
                            labels.push(AnalyzedLabel {
                                id: directive.id.clone(),
                                kind: LabelKind::Directive,
                                span: span.clone(),
                            });
                        }
                        fences.push(AnalyzedFence {
                            language: "{math}".into(),
                            info: "{math}".into(),
                            alt: None,
                            is_visual: false,
                            source: content,
                            span,
                        });
                    } else {
                        let attrs = fence::fence_info(info).map_or("", |(_, attrs)| attrs);
                        let alt = fence::explicit_alt_text(&content, language, attrs);
                        let is_visual = fence::is_visual_fence(info);
                        fences.push(AnalyzedFence {
                            language: language.to_owned(),
                            info: info.to_string(),
                            alt,
                            is_visual,
                            source: content,
                            span,
                        });
                    }
                }
                code_depth -= 1;
                index = end_idx + 1;
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            }) => {
                link_depth += 1;
                let end_idx = find_matching_end(
                    events,
                    index + 1,
                    |e| matches!(e, Event::Start(Tag::Link { .. })),
                    |e| matches!(e, Event::End(TagEnd::Link)),
                );
                let text = collect_inline_text(&events[index + 1..end_idx]);
                let span = map_range(
                    &normalized_source,
                    &(range.start..events[end_idx].1.end),
                    &line_index,
                );
                let kind = match link_type {
                    LinkType::Autolink | LinkType::Email => LinkKind::Autolink,
                    _ => LinkKind::Markdown,
                };
                links.push(AnalyzedLink {
                    kind,
                    target: dest_url.to_string(),
                    text,
                    span,
                });
                index += 1;
            }
            Event::End(TagEnd::Link) => {
                link_depth = link_depth.saturating_sub(1);
                index += 1;
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                image_depth += 1;
                let end_idx = find_matching_end(
                    events,
                    index + 1,
                    |e| matches!(e, Event::Start(Tag::Image { .. })),
                    |e| matches!(e, Event::End(TagEnd::Image)),
                );
                let alt = collect_inline_text(&events[index + 1..end_idx]);
                let span = map_range(
                    &normalized_source,
                    &(range.start..events[end_idx].1.end),
                    &line_index,
                );
                images.push(AnalyzedImage {
                    dest: dest_url.to_string(),
                    alt,
                    is_myst_figure: false,
                    span,
                });
                index += 1;
            }
            Event::End(TagEnd::Image) => {
                image_depth = image_depth.saturating_sub(1);
                index += 1;
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let key = label.to_lowercase();
                let entry = footnotes
                    .entry(key.clone())
                    .or_insert_with(|| AnalyzedFootnote {
                        label: key.clone(),
                        defined: Vec::new(),
                        references: Vec::new(),
                    });
                let def_idx = entry.defined.len();
                entry
                    .defined
                    .push(map_range(&normalized_source, range, &line_index));
                open_footnotes.push((key, def_idx, range.start));
                index += 1;
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                if let Some((key, def_idx, start_off)) = open_footnotes.pop()
                    && let Some(entry) = footnotes.get_mut(&key)
                {
                    entry.defined[def_idx] =
                        map_range(&normalized_source, &(start_off..range.end), &line_index);
                }
                index += 1;
            }
            Event::FootnoteReference(label) if image_depth == 0 => {
                let key = label.to_lowercase();
                let span = map_range(&normalized_source, range, &line_index);
                footnotes
                    .entry(key.clone())
                    .or_insert_with(|| AnalyzedFootnote {
                        label: key,
                        defined: Vec::new(),
                        references: Vec::new(),
                    })
                    .references
                    .push(span);
                index += 1;
            }
            Event::Start(Tag::Table(_)) => {
                let header_cells =
                    extract_table_header(&events[index + 1..], &normalized_source, &line_index);
                let table_idx = tables.len();
                tables.push(AnalyzedTable {
                    header_cells,
                    span: map_range(&normalized_source, range, &line_index),
                });
                open_tables.push((table_idx, range.start));
                index += 1;
            }
            Event::End(TagEnd::Table) => {
                if let Some((table_idx, start_off)) = open_tables.pop() {
                    tables[table_idx].span =
                        map_range(&normalized_source, &(start_off..range.end), &line_index);
                }
                index += 1;
            }

            Event::Code(code) if image_depth == 0 && link_depth == 0 => {
                if local_links::role_prefix(&norm_source[..range.start])
                    && let Some(target) = Target::role(code)
                    && let Some((Event::Text(prev_text), prev_range)) =
                        index.checked_sub(1).and_then(|prev| events.get(prev))
                    && prev_text.ends_with("{ref}")
                {
                    let role_start = prev_range.end.saturating_sub(5);
                    let span = map_range(&normalized_source, &(role_start..range.end), &line_index);
                    links.push(AnalyzedLink {
                        kind: LinkKind::MystRef,
                        target: target.target.to_owned(),
                        text: target.label.to_owned(),
                        span,
                    });
                }
                index += 1;
            }
            Event::Text(_) if image_depth == 0 => {
                let (run, count) = TextRun::read(&events[index..], norm_source);
                if code_depth == 0 {
                    for (ev, ev_range) in &events[index..index + count] {
                        if let Event::Text(text) = ev {
                            let (orig_start, orig_end) = normalized_source.original_range(ev_range);
                            let verbatim_in_source =
                                source.get(orig_start..orig_end) == Some(text.as_ref());
                            prose_segments.push(ProseSegment {
                                orig_start,
                                orig_end,
                                verbatim_in_source,
                                text: text.to_string(),
                            });
                        }
                    }
                }
                if link_depth == 0 {
                    for span in run.spans() {
                        match span {
                            Span::Citation(raw, offset) => {
                                let span_range = offset..offset + raw.len();
                                links.push(AnalyzedLink {
                                    kind: LinkKind::Citation,
                                    target: raw.to_owned(),
                                    text: raw.to_owned(),
                                    span: map_range(&normalized_source, &span_range, &line_index),
                                });
                            }
                            Span::CrossRef(raw, offset) => {
                                let id = &raw[1..];
                                let text = crossrefs.label(id).unwrap_or(raw).to_owned();
                                let span_range = offset..offset + raw.len();
                                links.push(AnalyzedLink {
                                    kind: LinkKind::CrossRef,
                                    target: id.to_owned(),
                                    text,
                                    span: map_range(&normalized_source, &span_range, &line_index),
                                });
                            }
                            Span::Term(raw, offset) => {
                                if let Some(term) = crate::render::Term::read(raw, options) {
                                    let span_range = offset..offset + raw.len();
                                    links.push(AnalyzedLink {
                                        kind: LinkKind::Term,
                                        target: term.id.to_owned(),
                                        text: term.label.to_owned(),
                                        span: map_range(
                                            &normalized_source,
                                            &span_range,
                                            &line_index,
                                        ),
                                    });
                                }
                            }
                            Span::EntityRef(raw, offset) => {
                                if let Some(er) = crate::inline::EntityRef::parse(raw) {
                                    let target_label = doc
                                        .spec_entities
                                        .get(&(er.prefix.to_owned(), er.id.to_owned()))
                                        .and_then(|t| t.label.as_deref());
                                    let text =
                                        er.label.or(target_label).unwrap_or(er.id).to_owned();
                                    let span_range = offset..offset + raw.len();
                                    links.push(AnalyzedLink {
                                        kind: LinkKind::EntityRef,
                                        target: format!("{}:{}", er.prefix, er.id),
                                        text,
                                        span: map_range(
                                            &normalized_source,
                                            &span_range,
                                            &line_index,
                                        ),
                                    });
                                }
                            }
                            Span::Wiki(raw, offset) => {
                                let span_range = offset..offset + raw.len();
                                let span = map_range(&normalized_source, &span_range, &line_index);
                                if let Some(inner) =
                                    raw.strip_prefix("![[").and_then(|s| s.strip_suffix("]]"))
                                {
                                    let path = inner
                                        .split_once('|')
                                        .map_or(inner, |(path, _)| path)
                                        .trim();
                                    let dest = options
                                        .image_links
                                        .get(path)
                                        .cloned()
                                        .unwrap_or_else(|| path.to_owned());
                                    let alt = path.rsplit('/').next().unwrap_or(path).to_owned();
                                    images.push(AnalyzedImage {
                                        dest,
                                        alt,
                                        is_myst_figure: false,
                                        span,
                                    });
                                } else if let Some(target) = Target::wiki(raw) {
                                    let kind = if target.is_heading() {
                                        LinkKind::WikiHeading
                                    } else {
                                        LinkKind::WikiNote
                                    };
                                    links.push(AnalyzedLink {
                                        kind,
                                        target: target.target.to_owned(),
                                        text: target.label.to_owned(),
                                        span,
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
                index += count;
            }
            _ => {
                index += 1;
            }
        }
    }

    let eof_end = events.last().map_or(0, |(_, r)| r.end);
    for (key, def_idx, start_off) in open_footnotes.drain(..) {
        if let Some(entry) = footnotes.get_mut(&key) {
            entry.defined[def_idx] =
                map_range(&normalized_source, &(start_off..eof_end), &line_index);
        }
    }
    for (table_idx, start_off) in open_tables.drain(..) {
        tables[table_idx].span = map_range(&normalized_source, &(start_off..eof_end), &line_index);
    }

    let mut open_headings: Vec<usize> = Vec::with_capacity(6);
    for i in 0..headings.len() {
        let level = headings[i].level;
        let start = headings[i].span.start;
        while let Some(&prev) = open_headings.last() {
            if headings[prev].level >= level {
                headings[prev].section_end = start;
                open_headings.pop();
            } else {
                break;
            }
        }
        open_headings.push(i);
    }

    let numbered_labels = doc.collect_numbered_labels();
    let extra_anchors = doc.extra_anchors(&numbered_labels);
    for (id, range) in numbered_labels {
        labels.push(AnalyzedLabel {
            id,
            kind: LabelKind::Directive,
            span: map_range(&normalized_source, &range, &line_index),
        });
    }
    for algo in &normalized_source.normalized.algorithms {
        let id = if algo.id.starts_with("algo:") {
            algo.id.clone()
        } else {
            format!("algo:{}", algo.id)
        };
        if !labels.iter().any(|l| l.id == id) {
            let start = normalized_source.body.original(algo.start);
            let end = normalized_source.body.original_end(algo.start, algo.end);
            labels.push(AnalyzedLabel {
                id,
                kind: LabelKind::Directive,
                span: line_index.span_of(start, end),
            });
        }
    }
    for ex in &normalized_source.normalized.examples {
        let id = if ex.id.starts_with("ex:") {
            ex.id.clone()
        } else {
            format!("ex:{}", ex.id)
        };
        if !labels.iter().any(|l| l.id == id) {
            let start = normalized_source.body.original(ex.start);
            let end = normalized_source.body.original_end(ex.start, ex.end);
            labels.push(AnalyzedLabel {
                id,
                kind: LabelKind::Directive,
                span: line_index.span_of(start, end),
            });
        }
    }

    if !doc.policy_titles.is_empty() {
        for link in &mut links {
            if link.kind == LinkKind::CrossRef
                && let Some(policy_id) = link.target.strip_prefix("policy:")
                && let Some(title) = doc.policy_titles.get(policy_id)
            {
                link.text = if title.is_empty() {
                    policy_id.to_owned()
                } else {
                    format!("{policy_id} {title}")
                };
            }
        }
    }

    let (policies, policy_titles) = {
        let PreparedDocument {
            policies,
            policy_titles,
            ..
        } = *doc;
        let policies = policies
            .into_iter()
            .map(|(item, range)| (item, map_range(&normalized_source, &range, &line_index)))
            .collect();
        (policies, policy_titles)
    };
    drop(normalized_source);
    let PreparedSource { metadata, body, .. } = prepared_source;

    Ok(AnalysisContext {
        analysis: DocumentAnalysis {
            metadata,
            audience,
            manual_profile,
            headings,
            labels,
            links,
            images,
            fences,
            footnotes: footnotes.into_values().collect(),
            tables,
        },
        line_index,
        body,
        heading_body_starts,
        prose_segments,
        extra_anchors,
        policies,
        policy_titles,
    })
}

fn map_range(
    normalized_source: &crate::ir::NormalizedSource<'_, '_>,
    range: &Range<usize>,
    line_index: &LineIndex<'_>,
) -> TextSpan {
    let (start, end) = normalized_source.original_range(range);
    line_index.span_of(start, end)
}

fn caption_id(crossrefs: &CrossRefs, paragraph_start: usize) -> Option<&str> {
    let open = crossrefs.captions.get(&paragraph_start)?;
    let rest = open.strip_prefix("<p id=\"")?;
    let (id, _) = rest.split_once('"')?;
    Some(id)
}

fn crossref_label_kind(id: &str) -> LabelKind {
    match id.split_once(':').map(|(prefix, _)| prefix) {
        Some("fig") => LabelKind::Figure,
        Some("tbl") => LabelKind::Table,
        Some("eq") => LabelKind::Equation,
        Some("sec") => LabelKind::Section,
        _ => LabelKind::Heading,
    }
}

fn find_matching_code_block(events: &[SpannedEvent<'_>], start: usize) -> usize {
    for (offset, (event, _)) in events[start..].iter().enumerate() {
        if matches!(event, Event::End(TagEnd::CodeBlock)) {
            return start + offset;
        }
    }
    events.len().saturating_sub(1)
}

fn find_matching_end(
    events: &[SpannedEvent<'_>],
    start: usize,
    is_start: impl Fn(&Event<'_>) -> bool,
    is_end: impl Fn(&Event<'_>) -> bool,
) -> usize {
    let mut depth = 1usize;
    for (offset, (event, _)) in events[start..].iter().enumerate() {
        if is_start(event) {
            depth += 1;
        } else if is_end(event) {
            depth -= 1;
            if depth == 0 {
                return start + offset;
            }
        }
    }
    events.len().saturating_sub(1)
}

fn collect_inline_text(events: &[SpannedEvent<'_>]) -> String {
    let mut text = String::new();
    for (event, _) in events {
        match event {
            Event::Text(value)
            | Event::Code(value)
            | Event::InlineMath(value)
            | Event::DisplayMath(value) => text.push_str(value),
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            _ => {}
        }
    }
    text
}

struct HeaderCellRaw {
    text: String,
    empty: bool,
    colspan: Option<usize>,
    has_markers: bool,
    span: TextSpan,
}

fn extract_table_header(
    table_events: &[SpannedEvent<'_>],
    normalized_source: &NormalizedSource<'_, '_>,
    line_index: &LineIndex<'_>,
) -> Vec<AnalyzedTableHeaderCell> {
    let mut head_start = None;
    let mut head_end = None;
    for (i, (event, _)) in table_events.iter().enumerate() {
        match event {
            Event::Start(Tag::TableHead) => head_start = Some(i),
            Event::End(TagEnd::TableHead) => {
                head_end = Some(i);
                break;
            }
            Event::End(TagEnd::Table) => break,
            _ => {}
        }
    }
    let (Some(head_start), Some(head_end)) = (head_start, head_end) else {
        return Vec::new();
    };
    let head_events = &table_events[head_start + 1..head_end];
    let mut raw_cells = Vec::new();
    let mut idx = 0usize;
    while idx < head_events.len() {
        if matches!(head_events[idx].0, Event::Start(Tag::TableCell)) {
            let cell_start = idx;
            let end_idx = find_matching_end(
                head_events,
                idx + 1,
                |e| matches!(e, Event::Start(Tag::TableCell)),
                |e| matches!(e, Event::End(TagEnd::TableCell)),
            );
            let mut text = String::new();
            let mut empty = true;
            let mut colspan = None;
            let mut colspan_count = 0usize;
            let mut has_markers = false;
            for (inner, _) in &head_events[cell_start + 1..end_idx] {
                match inner {
                    Event::InlineHtml(raw) => {
                        if let Some(marker) = table_spans::marker(raw) {
                            has_markers = true;
                            if let Marker::Columns(width) = marker {
                                colspan = Some(width);
                                colspan_count += 1;
                            }
                        } else {
                            empty = false;
                        }
                    }
                    Event::Text(value) => {
                        if !value.trim().is_empty() {
                            empty = false;
                        }
                        text.push_str(value);
                    }
                    Event::Code(value) | Event::InlineMath(value) | Event::DisplayMath(value) => {
                        empty = false;
                        text.push_str(value);
                    }
                    Event::SoftBreak | Event::HardBreak => {
                        empty = false;
                        text.push(' ');
                    }
                    _ => empty = false,
                }
            }
            let span = map_range(
                normalized_source,
                &(head_events[cell_start].1.start..head_events[end_idx].1.end),
                line_index,
            );
            raw_cells.push(HeaderCellRaw {
                text: text.trim().to_owned(),
                empty,
                colspan: if colspan_count == 1 { colspan } else { None },
                has_markers,
                span,
            });
            idx = end_idx + 1;
        } else {
            idx += 1;
        }
    }

    let mut covered = vec![false; raw_cells.len()];
    let mut col = 0usize;
    while col < raw_cells.len() {
        if let Some(width) = raw_cells[col].colspan {
            let end = col + width;
            if width > 1
                && end <= raw_cells.len()
                && raw_cells[col + 1..end]
                    .iter()
                    .all(|cell| cell.empty && !cell.has_markers)
            {
                for item in &mut covered[col + 1..end] {
                    *item = true;
                }
                col = end;
                continue;
            }
        }
        col += 1;
    }

    raw_cells
        .into_iter()
        .zip(covered)
        .map(|(cell, covered_by_span)| AnalyzedTableHeaderCell {
            text: cell.text,
            covered_by_span,
            span: cell.span,
        })
        .collect()
}

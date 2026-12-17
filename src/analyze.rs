// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure, read-only document structure extraction for linting, tooling, and indexing.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
};

use pulldown_cmark::{CodeBlockKind, Event, LinkType, Tag, TagEnd};
use serde::Serialize;

use crate::{
    Audience, ManualProfile, Metadata, MetadataError, RenderOptions,
    citations::Plan,
    crossrefs::CrossRefs,
    fence,
    inline::{Span, SpannedEvent, TextRun},
    local_links::{self, Target},
    myst,
    publication::{self, SelectedBody},
    render::{Anchors, document_events, heading_text, valid_id},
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
pub enum LinkKind {
    Markdown,
    Autolink,
    WikiHeading,
    WikiNote,
    CrossRef,
    MystRef,
    Term,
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
        let offset = clamp_char_boundary(self.source, offset);
        let idx = self
            .starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let line_start = self.starts[idx];
        let column = self.source[line_start..offset].chars().count() + 1;
        (idx + 1, column)
    }

    pub(crate) fn span_of(&self, start: usize, end: usize) -> TextSpan {
        let start = clamp_char_boundary(self.source, start);
        let end = clamp_char_boundary(self.source, end.max(start));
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

fn clamp_char_boundary(source: &str, mut offset: usize) -> usize {
    if offset > source.len() {
        offset = source.len();
    }
    while offset > 0 && !source.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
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
    pub(crate) policies: Vec<(crate::policy::PolicyItem, TextSpan)>,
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

pub(crate) fn analyze_internal<'a>(
    source: &'a str,
    options: &RenderOptions,
) -> Result<AnalysisContext<'a>, MetadataError> {
    let line_index = LineIndex::new(source);
    let (metadata, body, review) = publication::prepare(source, options, true)?;
    let (audience, manual_profile) = publication::effective_edition(metadata.as_ref(), options);
    let normalized = myst::normalize(&body.text);
    let mut events = document_events(normalized.text.as_ref());

    if review.mark_events(&mut events, &normalized).is_err() {
        drop(events);
        drop(normalized);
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

    let norm_source = normalized.text.as_ref();
    let mut diagnostics = Vec::new();
    let plan = Plan::new(&events, norm_source, metadata.as_ref(), options, |offset| {
        body.original(normalized.original(offset))
    });
    let cited_keys = plan.cited.clone();
    let citations = plan.load(
        |input| fence::render_fence(&input.source, &input.info),
        &mut diagnostics,
    );
    let crossrefs = CrossRefs::collect(&mut events, norm_source, metadata.as_ref());
    let (policies, policy_titles) =
        collect_policies_from_events(&events, &body, &normalized, &line_index);
    let mut anchors = Anchors::new(&events, norm_source, &normalized, options.heading_ids);
    anchors.explicit.extend(crossrefs.ids().cloned());

    let mut headings = Vec::new();
    let mut heading_body_starts = Vec::new();
    let mut labels = Vec::new();
    let mut links = Vec::new();
    let mut images = Vec::new();
    let mut fences = Vec::new();
    let mut tables = Vec::new();
    let mut prose_segments = Vec::new();
    let mut footnotes: BTreeMap<String, AnalyzedFootnote> = BTreeMap::new();
    let mut extra_anchors = HashSet::new();

    for id in policy_titles.keys() {
        let anchor = crate::policy::policy_anchor_id(id);
        anchors.used.insert(anchor.clone());
        extra_anchors.insert(anchor);
    }
    for (id, _) in &citations.entries {
        let anchor = format!("sorane-bib-{id}");
        anchors.used.insert(anchor.clone());
        extra_anchors.insert(anchor);
    }
    for key in &cited_keys {
        extra_anchors.insert(format!("sorane-bib-{key}"));
    }

    let mut heading_label: Option<(&str, Range<usize>)> = None;
    let mut image_depth = 0usize;
    let mut link_depth = 0usize;
    let mut code_depth = 0usize;
    let mut footnote_ref_order: Vec<String> = Vec::new();
    let mut footnote_def_order: Vec<String> = Vec::new();
    let mut footnote_ref_counts: HashMap<String, usize> = HashMap::new();
    let mut open_footnotes: Vec<(String, usize, usize)> = Vec::new();
    let mut open_tables: Vec<(usize, usize)> = Vec::new();

    let mut index = 0usize;
    while index < events.len() {
        let (event, range) = &events[index];
        match event {
            Event::Start(Tag::Paragraph) => {
                if let Some(id) = caption_id(&crossrefs, range.start) {
                    labels.push(AnalyzedLabel {
                        id: id.to_owned(),
                        kind: crossref_label_kind(id),
                        span: map_range(&body, &normalized, range, &line_index),
                    });
                } else if let Some(label) =
                    local_links::heading_label(&events[index..], norm_source)
                {
                    let span = range.clone();
                    labels.push(AnalyzedLabel {
                        id: label.to_owned(),
                        kind: LabelKind::Heading,
                        span: map_range(&body, &normalized, &span, &line_index),
                    });
                    heading_label = Some((label, span));
                    index += 3;
                    continue;
                }
                index += 1;
            }
            Event::Start(Tag::Heading { level, id, .. }) => {
                let end_idx = find_matching_heading(&events, index + 1);
                let heading_end = events[end_idx].1.end;
                let span = map_range(&body, &normalized, &(range.start..heading_end), &line_index);
                let mut text = heading_text(
                    &events[index + 1..],
                    norm_source,
                    options,
                    &crossrefs,
                    &citations,
                );
                let myst_label = heading_label.take().map(|(label, _)| label);
                let explicit = id.as_deref().filter(|id| valid_id(id));
                if let Some(explicit_id) = explicit {
                    labels.push(AnalyzedLabel {
                        id: explicit_id.to_owned(),
                        kind: crossref_label_kind(explicit_id),
                        span: span.clone(),
                    });
                }
                let requested = explicit.or(myst_label);
                let prefix = requested
                    .filter(|id| !id.starts_with("sec:"))
                    .and_then(|id| crossrefs.label(id));
                if let Some(label) = prefix {
                    text = format!("{label}: {text}");
                }
                let resolved_id = anchors.next(requested, &text);
                heading_body_starts.push(normalized.original(range.start).min(body.text.len()));
                headings.push(AnalyzedHeading {
                    level: *level as u8,
                    id: resolved_id,
                    explicit_id: requested.map(str::to_owned),
                    text,
                    span,
                    section_end: source.len(),
                });
                index += 1;
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                code_depth += 1;
                let end_idx = find_matching_code_block(&events, index + 1);
                let block_end = events[end_idx].1.end;
                if let CodeBlockKind::Fenced(info) = kind {
                    let mut content = String::new();
                    for (inner, _) in &events[index + 1..end_idx] {
                        if let Event::Text(text) = inner {
                            content.push_str(text);
                        }
                    }
                    let generated_myst = normalized.is_generated_fence(range.start);
                    let language = info.split_whitespace().next().unwrap_or_default();
                    let span =
                        map_range(&body, &normalized, &(range.start..block_end), &line_index);
                    if generated_myst && language == myst::FIGURE {
                        let opts = myst::Options::read(&content);
                        if let Some(label) = opts.label {
                            let resolved_id = anchors.next(Some(label), label);
                            labels.push(AnalyzedLabel {
                                id: resolved_id,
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
                        let opts = myst::Options::read(&content);
                        if let Some(label) = opts.label {
                            let resolved_id = anchors.next(Some(label), label);
                            labels.push(AnalyzedLabel {
                                id: resolved_id,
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
                    &events,
                    index + 1,
                    |e| matches!(e, Event::Start(Tag::Link { .. })),
                    |e| matches!(e, Event::End(TagEnd::Link)),
                );
                let text = collect_inline_text(&events[index + 1..end_idx]);
                let span = map_range(
                    &body,
                    &normalized,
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
                    &events,
                    index + 1,
                    |e| matches!(e, Event::Start(Tag::Image { .. })),
                    |e| matches!(e, Event::End(TagEnd::Image)),
                );
                let alt = collect_inline_text(&events[index + 1..end_idx]);
                let span = map_range(
                    &body,
                    &normalized,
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
                if entry.defined.is_empty() {
                    footnote_def_order.push(key.clone());
                }
                let def_idx = entry.defined.len();
                entry
                    .defined
                    .push(map_range(&body, &normalized, range, &line_index));
                open_footnotes.push((key, def_idx, range.start));
                index += 1;
            }
            Event::End(TagEnd::FootnoteDefinition) => {
                if let Some((key, def_idx, start_off)) = open_footnotes.pop()
                    && let Some(entry) = footnotes.get_mut(&key)
                {
                    entry.defined[def_idx] =
                        map_range(&body, &normalized, &(start_off..range.end), &line_index);
                }
                index += 1;
            }
            Event::FootnoteReference(label) if image_depth == 0 => {
                let key = label.to_lowercase();
                let count = footnote_ref_counts.entry(key.clone()).or_insert(0);
                if *count == 0 {
                    footnote_ref_order.push(key.clone());
                }
                *count += 1;
                let span = map_range(&body, &normalized, range, &line_index);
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
                    extract_table_header(&events[index + 1..], &body, &normalized, &line_index);
                let table_idx = tables.len();
                tables.push(AnalyzedTable {
                    header_cells,
                    span: map_range(&body, &normalized, range, &line_index),
                });
                open_tables.push((table_idx, range.start));
                index += 1;
            }
            Event::End(TagEnd::Table) => {
                if let Some((table_idx, start_off)) = open_tables.pop() {
                    tables[table_idx].span =
                        map_range(&body, &normalized, &(start_off..range.end), &line_index);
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
                    let span = map_range(&body, &normalized, &(role_start..range.end), &line_index);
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
                            let body_start = normalized.original(ev_range.start);
                            let body_end = normalized.original_end(ev_range.start, ev_range.end);
                            let orig_start = body.original(body_start);
                            let orig_end = body.original_end(body_start, body_end);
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
                                    span: map_range(&body, &normalized, &span_range, &line_index),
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
                                    span: map_range(&body, &normalized, &span_range, &line_index),
                                });
                            }
                            Span::Term(raw, offset) => {
                                if let Some((id, label)) = parse_term(raw, options) {
                                    let span_range = offset..offset + raw.len();
                                    links.push(AnalyzedLink {
                                        kind: LinkKind::Term,
                                        target: id.to_owned(),
                                        text: label.to_owned(),
                                        span: map_range(
                                            &body,
                                            &normalized,
                                            &span_range,
                                            &line_index,
                                        ),
                                    });
                                }
                            }
                            Span::Wiki(raw, offset) => {
                                let span_range = offset..offset + raw.len();
                                let span = map_range(&body, &normalized, &span_range, &line_index);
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
                map_range(&body, &normalized, &(start_off..eof_end), &line_index);
        }
    }
    for (table_idx, start_off) in open_tables.drain(..) {
        tables[table_idx].span = map_range(&body, &normalized, &(start_off..eof_end), &line_index);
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

    let mut footnote_order = footnote_ref_order;
    for key in footnote_def_order {
        if !footnote_ref_counts.contains_key(&key) {
            footnote_order.push(key);
        }
    }
    for (idx, key) in footnote_order.iter().enumerate() {
        let number = idx + 1;
        extra_anchors.insert(format!("sorane-fn-{number}"));
        let refs = footnote_ref_counts.get(key).copied().unwrap_or(0);
        for r in 1..=refs {
            extra_anchors.insert(format!("sorane-fnref-{number}-{r}"));
        }
    }

    if citations.auto_heading && !citations.entries.is_empty() {
        let has_bib_marker = events.windows(3).any(|w| {
            matches!(
                w,
                [
                    (Event::Start(Tag::Paragraph), _),
                    (Event::Text(text), _),
                    (Event::End(TagEnd::Paragraph), _)
                ] if crate::bibliography::is_marker(text)
            )
        });
        if !has_bib_marker {
            let title = if crossrefs.japanese {
                "参考文献"
            } else {
                "References"
            };
            let id = anchors.next(None, title);
            extra_anchors.insert(id);
        }
    }

    for (id, range) in crate::references::collect_numbered_labels(&events, &anchors.used) {
        extra_anchors.insert(id.clone());
        labels.push(AnalyzedLabel {
            id,
            kind: LabelKind::Directive,
            span: map_range(&body, &normalized, &range, &line_index),
        });
    }

    if !policy_titles.is_empty() {
        for link in &mut links {
            if link.kind == LinkKind::CrossRef
                && let Some(policy_id) = link.target.strip_prefix("policy:")
                && let Some(title) = policy_titles.get(policy_id)
            {
                link.text = if title.is_empty() {
                    policy_id.to_owned()
                } else {
                    format!("{policy_id} {title}")
                };
            }
        }
    }

    drop(events);
    drop(normalized);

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

fn collect_policies_from_events(
    events: &[SpannedEvent<'_>],
    body: &SelectedBody<'_>,
    normalized: &myst::Normalized<'_>,
    line_index: &LineIndex<'_>,
) -> (
    Vec<(crate::policy::PolicyItem, TextSpan)>,
    BTreeMap<String, String>,
) {
    let mut policies = Vec::new();
    let mut policy_titles = BTreeMap::new();
    let mut index = 0usize;
    while index < events.len() {
        if let (Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))), range) = &events[index] {
            let lang = info.split_whitespace().next().unwrap_or_default();
            if matches!(lang, "policy" | "policy-list") {
                let mut content = String::new();
                let mut end = index + 1;
                while end < events.len() {
                    match &events[end].0 {
                        Event::Text(text) => content.push_str(text),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                    end += 1;
                }
                if let Ok(items) = crate::policy::parse_policy_fence(&content) {
                    let end_idx = end.min(events.len().saturating_sub(1));
                    let block_end = events[end_idx].1.end;
                    let span = map_range(body, normalized, &(range.start..block_end), line_index);
                    for item in items {
                        policy_titles
                            .entry(item.id.clone())
                            .or_insert_with(|| item.title.clone());
                        policies.push((item, span.clone()));
                    }
                }
                index = end + 1;
                continue;
            }
        }
        index += 1;
    }
    (policies, policy_titles)
}

fn map_range(
    body: &SelectedBody<'_>,
    normalized: &myst::Normalized<'_>,
    range: &Range<usize>,
    line_index: &LineIndex<'_>,
) -> TextSpan {
    let body_start = normalized.original(range.start);
    let body_end = normalized.original_end(range.start, range.end);
    let start = body.original(body_start);
    let end = body.original_end(body_start, body_end);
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

fn parse_term<'a>(raw: &'a str, options: &'a RenderOptions) -> Option<(&'a str, &'a str)> {
    let inner = raw.strip_prefix("[[term:")?.strip_suffix("]]")?;
    let (id, label) = inner
        .split_once('|')
        .map_or((inner, None), |(id, label)| (id, Some(label)));
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    let label = label
        .filter(|l| !l.is_empty())
        .or_else(|| options.glossary.get(id).map(|entry| entry.title.as_str()))
        .unwrap_or(id);
    Some((id, label))
}

fn find_matching_heading(events: &[SpannedEvent<'_>], start: usize) -> usize {
    for (offset, (event, _)) in events[start..].iter().enumerate() {
        if matches!(event, Event::End(TagEnd::Heading(_))) {
            return start + offset;
        }
    }
    events.len().saturating_sub(1)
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
    body: &SelectedBody<'_>,
    normalized: &myst::Normalized<'_>,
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
                body,
                normalized,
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

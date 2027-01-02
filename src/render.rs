// SPDX-License-Identifier: MIT OR Apache-2.0

mod anchors;
mod blocks;
mod callout;
mod fences;
pub(crate) mod safe_html;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::LazyLock,
};

use math_core::{LatexToMathML, MathDisplay};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd, html::push_html};
use regex::Regex;

use crate::citations::Citations;
use crate::inline::{EntityRef, Span, SpannedEvent, TextRun, escape, html, safe_url, web_url};
use crate::ir::{
    PreparedDocument, PreparedOutcome, PreparedSource, ResolvedDirective, ResolvedHeading,
    SpecEntityTarget,
};
use crate::local_links::{self, Pending, Target, WikiImage};
use crate::notes::Footnotes;
use crate::publication::Review;
use crate::{
    Diagnostic, DiagnosticKind, Document, Fence, FenceError, Heading, MetadataError, RenderOptions,
};
use crate::{SelectedBody, crossrefs::CrossRefs};

pub(crate) use anchors::{Anchors, Term, heading_text, valid_id};
pub(crate) use blocks::parse_toc_directive;
pub(crate) use callout::{Callout, callout_title};
pub(crate) use fences::fence_key;
#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub(crate) use fences::{all_fence_requests, fence_requests};
pub(crate) use safe_html::is_valid_css_class;

fn is_structural_heading_class(c: &str) -> bool {
    matches!(c, "no-number" | "no-toc" | "cover" | "appendix")
}

// Only generated table cells can match this pattern because source HTML is escaped.
// The align attribute works under the Sites CSP, which disallows inline CSS.
static TABLE_ALIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<(th|td) style="text-align: (left|center|right)">"#)
        .expect("fixed table attribute")
});

pub(crate) fn parser(source: &str) -> Parser<'_> {
    let syntax = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_MATH;
    Parser::new_ext(source, syntax)
}

pub(crate) fn document_events(source: &str) -> Vec<SpannedEvent<'_>> {
    let events = parser(source).into_offset_iter();
    let events = if source
        .as_bytes()
        .windows(5)
        .any(|w| w.eq_ignore_ascii_case(b"<kbd>"))
    {
        crate::inline::keycaps(events)
    } else {
        events.collect()
    };
    crate::cjk_emphasis::cjk_emphasis(events, source)
}

type FenceRenderer<'a> = dyn FnMut(usize, &str, &str) -> Option<Result<String, FenceError>> + 'a;
pub(crate) type KeyedFenceRenderer<'a> =
    dyn FnMut(&str, usize, &str, &str) -> Option<Result<String, FenceError>> + 'a;

pub(crate) fn document<'f>(
    source: &str,
    options: &RenderOptions,
    fences: &mut FenceRenderer<'f>,
) -> Result<Document, MetadataError> {
    document_with_keys(source, options, &mut |_, offset, src, info| {
        fences(offset, src, info)
    })
}

pub(crate) fn document_with_keys(
    source: &str,
    options: &RenderOptions,
    fences: &mut KeyedFenceRenderer<'_>,
) -> Result<Document, MetadataError> {
    let prepared_source = PreparedSource::prepare(source, options)?;
    Ok(document_at_depth(&prepared_source, options, fences, 0))
}

pub(crate) fn document_at_depth<'r, 'f>(
    prepared_source: &PreparedSource<'_>,
    options: &RenderOptions,
    fences: &'r mut KeyedFenceRenderer<'f>,
    table_depth: usize,
) -> Document {
    let normalized_source = prepared_source.normalize();
    let prepared = match PreparedDocument::build(
        &normalized_source,
        prepared_source.metadata.as_ref(),
        &prepared_source.review,
        options,
        false,
        |input| {
            fences(
                &fence_key(table_depth, input.event_start),
                input.offset,
                &input.source,
                &input.info,
            )
        },
    ) {
        PreparedOutcome::Ready(doc) => *doc,
        PreparedOutcome::ReviewSourceFallback { offset } => {
            return Document {
                html: prepared_source
                    .review
                    .source_html(&prepared_source.body.text),
                metadata: prepared_source.metadata.clone(),
                headings: Vec::new(),
                fences: Vec::new(),
                diagnostics: vec![Diagnostic {
                    kind: DiagnosticKind::ReviewSource,
                    offset,
                    message: Some(
                        "CriticMarkup change in structural position forced source review".into(),
                    ),
                }],
            };
        }
    };
    let PreparedDocument {
        events,
        diagnostics,
        citations,
        crossrefs,
        policy_titles,
        spec_entities,
        anchors,
        footnotes,
        headings,
        directives,
        auto_references_heading,
        ..
    } = prepared;
    let mut notes = footnotes;
    notes.set_paged_inline(options.footnotes == crate::FootnoteMode::InlinePaged);
    let source_line_starts = if options.emit_source_lines && table_depth == 0 {
        compute_line_starts(prepared_source.raw_source)
    } else {
        Vec::new()
    };
    let mut renderer = Renderer {
        source: normalized_source.text(),
        body: &prepared_source.body,
        normalized: &normalized_source.normalized,
        options,
        output: Vec::new(),
        document: Document {
            html: String::new(),
            metadata: prepared_source.metadata.clone(),
            headings: Vec::new(),
            fences: Vec::new(),
            diagnostics,
        },
        anchor_used: anchors.used,
        traceability_anchors: anchors::TraceabilityAnchors::new(&normalized_source.normalized),
        headings_ir: headings,
        directives_ir: directives,
        review: &prepared_source.review,
        crossrefs,
        policy_titles,
        spec_entities,
        labels: HashMap::new(),
        directive_labels: HashMap::new(),
        local_links: Vec::new(),
        toc_positions: Vec::new(),
        index_entries: Vec::new(),
        toc_excluded_ids: std::collections::HashSet::new(),
        in_table: false,
        table_depth,
        math: None,
        notes,
        links: Vec::new(),
        images: Vec::new(),
        quotes: Vec::new(),
        bibliography: None,
        citations,
        pending_dt: false,
        in_dt_paragraph: false,
        pending_table_caption: None,
        consumed_caption_starts: HashSet::new(),
        hard_line_breaks: options.hard_line_breaks
            || prepared_source
                .metadata
                .as_ref()
                .and_then(|m| m.values.get("hard_line_breaks"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        source_line_starts,
        fences,
    };
    for offset in std::mem::take(&mut renderer.crossrefs.duplicates) {
        renderer.diagnostic_with_message(
            DiagnosticKind::DuplicateLabel,
            offset,
            "duplicate cross-reference label",
        );
    }
    renderer.emit(&events);
    if let Some(auto) = auto_references_heading
        && !crate::bibliography::has_marker(&renderer.output)
    {
        renderer.output.push(html(format!(
            "<h2 id=\"{}\">{}</h2>\n",
            escape(&auto.id),
            auto.title
        )));
        renderer.document.headings.push(Heading {
            level: 2,
            id: auto.id,
            text: auto.title.into(),
        });
    }
    let unsafe_links = local_links::resolve(
        &mut renderer.output,
        &renderer.document.headings,
        &renderer.labels,
        &renderer.directive_labels,
        renderer.local_links,
        options,
    );
    for offset in unsafe_links {
        renderer.document.diagnostics.push(Diagnostic {
            kind: DiagnosticKind::UnsafeUrl,
            offset,
            message: Some("unsafe URL scheme stripped".into()),
        });
    }
    renderer.document.diagnostics.sort_by_key(|d| d.offset);
    if !renderer.toc_positions.is_empty() {
        let toc_role = if options.sectionize {
            " role=\"doc-toc\""
        } else {
            ""
        };
        for (pos, max_depth) in renderer.toc_positions {
            let mut toc = format!(
                "<nav class=\"table-of-contents\"{toc_role} aria-label=\"Table of contents\"><ul>"
            );
            for heading in renderer
                .document
                .headings
                .iter()
                .filter(|h| h.level <= max_depth && !renderer.toc_excluded_ids.contains(&h.id))
            {
                toc.push_str(&format!(
                    "<li class=\"toc-level-{}\"><a href=\"#{}\">{}</a></li>",
                    heading.level,
                    escape(&heading.id),
                    escape(&heading.text)
                ));
            }
            toc.push_str("</ul></nav>\n");
            renderer.output[pos] = html(toc);
        }
    }
    expand_auto_lists(
        &mut renderer.output,
        &renderer.crossrefs,
        renderer.normalized,
        &renderer.index_entries,
    );
    if renderer.notes.is_paged_inline() {
        renderer.notes.apply_inline_paged(&mut renderer.output);
    } else {
        renderer.notes.link_back(&mut renderer.output);
    }
    crate::table_spans::apply(&mut renderer.output);
    crate::references::resolve(&mut renderer.output, &renderer.anchor_used);
    if let Some(entries) = renderer.bibliography {
        crate::bibliography::resolve(&mut renderer.output, &entries, false);
    } else if !renderer.citations.entries.is_empty() {
        crate::bibliography::resolve(&mut renderer.output, &renderer.citations.entries, true);
    }
    if options.sectionize && table_depth == 0 {
        wrap_bibliography_dpub(&mut renderer.output);
        sectionize_events(&mut renderer.output);
    }
    let has_table = renderer
        .output
        .iter()
        .any(|event| matches!(event, Event::Start(Tag::Table(_))));
    push_html(&mut renderer.document.html, renderer.output.into_iter());
    if has_table
        && renderer.document.html.contains("style=\"text-align:")
        && let std::borrow::Cow::Owned(html) =
            TABLE_ALIGNMENT.replace_all(&renderer.document.html, r#"<$1 align="$2">"#)
    {
        renderer.document.html = html;
    }
    if options.emit_source_lines && table_depth == 0 {
        apply_source_line_markers(&mut renderer.document.html);
    }
    renderer.document
}

struct IndexEntry {
    id: String,
    term: String,
    sub: Option<String>,
    sort: Option<String>,
}

struct Renderer<'a, 'r, 'f> {
    source: &'a str,
    body: &'a SelectedBody<'a>,
    normalized: &'a crate::myst::Normalized<'a>,
    options: &'a RenderOptions,
    output: Vec<Event<'a>>,
    document: Document,
    anchor_used: HashSet<String>,
    traceability_anchors: anchors::TraceabilityAnchors,
    headings_ir: Vec<ResolvedHeading>,
    directives_ir: Vec<ResolvedDirective>,
    review: &'a Review,
    crossrefs: CrossRefs,
    policy_titles: BTreeMap<String, String>,
    spec_entities: BTreeMap<(String, String), SpecEntityTarget>,
    labels: HashMap<String, usize>,
    directive_labels: HashMap<String, Option<String>>,
    local_links: Vec<Pending>,
    toc_positions: Vec<(usize, u8)>,
    index_entries: Vec<IndexEntry>,
    toc_excluded_ids: std::collections::HashSet<String>,
    in_table: bool,
    table_depth: usize,
    math: Option<LatexToMathML>,
    notes: Footnotes,
    links: Vec<bool>,
    images: Vec<bool>,
    quotes: Vec<&'static str>,
    bibliography: Option<Vec<(String, String)>>,
    citations: Citations,
    pending_dt: bool,
    in_dt_paragraph: bool,
    pending_table_caption: Option<String>,
    consumed_caption_starts: HashSet<usize>,
    hard_line_breaks: bool,
    source_line_starts: Vec<usize>,
    fences: &'r mut KeyedFenceRenderer<'f>,
}

impl<'a> Renderer<'a, '_, '_> {
    fn original(&self, offset: usize) -> usize {
        self.body.original(self.normalized.original(offset))
    }

    fn source_line_for(&self, norm_offset: usize) -> Option<usize> {
        if self.source_line_starts.is_empty() {
            return None;
        }
        let orig = self.original(norm_offset);
        Some(self.source_line_starts.partition_point(|&s| s <= orig))
    }

    fn push_source_line_marker(&mut self, norm_offset: usize) {
        if let Some(line) = self.source_line_for(norm_offset) {
            self.output.push(html(format!("<!--sorane-sl:{line}-->")));
        }
    }

    fn render_inline_caption_html(
        &mut self,
        inner: &[SpannedEvent<'a>],
        strip_table_prefix: bool,
    ) -> String {
        let mut out = String::new();
        let mut prefix_pending = strip_table_prefix;
        let mut idx = 0usize;
        while idx < inner.len() {
            let (ev, sp) = &inner[idx];
            match ev {
                Event::Text(text) => {
                    let mut slice = text.as_ref();
                    if prefix_pending {
                        let trimmed = slice.trim_start();
                        for prefix in ["Table:", "表:", "表："] {
                            if let Some(rest) = trimmed.strip_prefix(prefix) {
                                slice = rest.trim_start();
                                break;
                            }
                        }
                        prefix_pending = false;
                    }
                    crate::inline::escape_into(&mut out, slice);
                }
                Event::Code(text) => {
                    prefix_pending = false;
                    out.push_str("<code>");
                    crate::inline::escape_into(&mut out, text);
                    out.push_str("</code>");
                }
                Event::InlineMath(tex) => {
                    prefix_pending = false;
                    out.push_str(&self.math(tex, MathDisplay::Inline, sp.start));
                }
                Event::Start(Tag::Emphasis) => {
                    prefix_pending = false;
                    out.push_str("<em>");
                }
                Event::End(TagEnd::Emphasis) => out.push_str("</em>"),
                Event::Start(Tag::Strong) => {
                    prefix_pending = false;
                    out.push_str("<strong>");
                }
                Event::End(TagEnd::Strong) => out.push_str("</strong>"),
                Event::Start(Tag::Strikethrough) => {
                    prefix_pending = false;
                    out.push_str("<del>");
                }
                Event::End(TagEnd::Strikethrough) => out.push_str("</del>"),
                Event::SoftBreak | Event::HardBreak => {
                    prefix_pending = false;
                    out.push(' ');
                }
                _ => {}
            }
            idx += 1;
        }
        out
    }

    fn try_table_caption_html(
        &mut self,
        para_start: usize,
        inner: &[SpannedEvent<'a>],
    ) -> Option<String> {
        let has_tbl_open = self
            .crossrefs
            .captions
            .get(&para_start)
            .is_some_and(|open| open.starts_with("<p id=\"tbl:"));
        let first_text = inner.iter().find_map(|(ev, _)| match ev {
            Event::Text(t) => Some(t.as_ref().trim_start()),
            _ => None,
        });
        let has_prefix = first_text.is_some_and(|t| {
            t.starts_with("Table:") || t.starts_with("表:") || t.starts_with("表：")
        });
        if !has_tbl_open && !has_prefix {
            return None;
        }
        let open = self.crossrefs.captions.remove(&para_start);
        let (id_attr, label_prefix) = match open.as_deref() {
            Some(raw) => {
                let id_attr = raw
                    .strip_prefix("<p id=\"")
                    .and_then(|s| s.split_once('"'))
                    .map(|(id, _)| format!(" id=\"{}\"", escape(id)))
                    .unwrap_or_default();
                let label_prefix = raw
                    .find("<strong>")
                    .and_then(|start| {
                        let rest = &raw[start..];
                        let end = rest.find("</strong>")? + "</strong>".len();
                        Some(format!("{}: ", &rest[..end]))
                    })
                    .unwrap_or_default();
                (id_attr, label_prefix)
            }
            None => (String::new(), String::new()),
        };
        let body = self.render_inline_caption_html(inner, has_prefix);
        Some(format!(
            "<caption{id_attr}>{label_prefix}{}</caption>",
            body.trim()
        ))
    }

    fn try_standalone_image_figure(
        &mut self,
        tail: &[SpannedEvent<'a>],
    ) -> Option<(usize, String, bool)> {
        let (
            Event::Start(Tag::Image {
                dest_url, title, ..
            }),
            _,
        ) = tail.first()?
        else {
            return None;
        };
        let img_end = tail[1..]
            .iter()
            .position(|(ev, _)| *ev == Event::End(TagEnd::Image))
            .map(|rel| rel + 1)?;
        let para_end = tail[img_end + 1..]
            .iter()
            .position(|(ev, _)| *ev == Event::End(TagEnd::Paragraph))
            .map(|rel| img_end + 1 + rel)?;

        let mut trailing = String::new();
        for (ev, _) in &tail[img_end + 1..para_end] {
            match ev {
                Event::Text(text) => trailing.push_str(text),
                _ => return None,
            }
        }
        let attrs = safe_html::parse_brace_attrs(&trailing)?;

        let mut alt = String::new();
        for (ev, _) in &tail[1..img_end] {
            match ev {
                Event::Text(text) | Event::Code(text) => alt.push_str(text),
                Event::SoftBreak | Event::HardBreak => alt.push(' '),
                _ => {}
            }
        }
        if !safe_url(dest_url, true) {
            return Some((para_end, format!("<span>{}</span>", escape(&alt)), true));
        }
        let rich_caption = self.render_inline_caption_html(&tail[1..img_end], false);
        let label_prefix = attrs
            .id
            .as_deref()
            .and_then(|id| self.crossrefs.label(id))
            .map(|label| format!("<strong>{}</strong>: ", escape(label)));
        let caption_html = match (label_prefix, rich_caption.trim()) {
            (Some(prefix), body) if !body.is_empty() => Some(format!("{prefix}{body}")),
            (Some(prefix), _) => Some(prefix.trim_end_matches(": ").to_owned()),
            (None, body) if !body.is_empty() => Some(body.to_owned()),
            (None, _) => None,
        };
        let markup = safe_html::format_figure_html_with_caption(
            dest_url,
            &alt,
            title,
            &attrs,
            caption_html.as_deref(),
        );
        Some((para_end, markup, false))
    }

    fn emit(&mut self, mut events: &[SpannedEvent<'a>]) {
        while let Some(((event, range), tail)) = events.split_first() {
            let current = events;
            events = tail;
            let raw = &self.source[range.clone()];
            if self.pending_dt
                && !matches!(
                    event,
                    Event::Start(Tag::Paragraph | Tag::HtmlBlock)
                        | Event::End(TagEnd::HtmlBlock)
                        | Event::Html(_)
                )
            {
                self.pending_dt = false;
            }
            let output = match event {
                Event::Start(Tag::Paragraph)
                    if self.consumed_caption_starts.remove(&range.start) =>
                {
                    if let Some(end) = tail
                        .iter()
                        .position(|(ev, _)| *ev == Event::End(TagEnd::Paragraph))
                    {
                        events = &tail[end + 1..];
                        continue;
                    }
                    event.clone()
                }
                Event::Start(Tag::Paragraph) if self.pending_dt => {
                    self.pending_dt = false;
                    self.in_dt_paragraph = true;
                    self.push_source_line_marker(range.start);
                    html("<dt>".to_owned())
                }
                Event::End(TagEnd::Paragraph) if self.in_dt_paragraph => {
                    self.in_dt_paragraph = false;
                    html("</dt>\n".to_owned())
                }
                Event::Start(Tag::Paragraph)
                    if let Some(end) = tail
                        .iter()
                        .position(|(ev, _)| *ev == Event::End(TagEnd::Paragraph))
                        && matches!(
                            tail.get(end + 1).map(|(ev, _)| ev),
                            Some(Event::Start(Tag::Table(_)))
                        )
                        && let Some(caption_html) =
                            self.try_table_caption_html(range.start, &tail[..end]) =>
                {
                    self.pending_table_caption = Some(caption_html);
                    events = &tail[end + 1..];
                    continue;
                }
                Event::Start(Tag::Paragraph)
                    if self.options.sectionize
                        && let Some((eq_id, eq_num)) =
                            self.crossrefs.eq_numbers.remove(&range.start) =>
                {
                    let end = tail
                        .iter()
                        .position(|(ev, _)| *ev == Event::End(TagEnd::Paragraph))
                        .expect("balanced paragraph");
                    let math_ev = tail[..end].iter().find_map(|(ev, sp)| match ev {
                        Event::DisplayMath(tex) => Some((tex.as_ref(), sp.start)),
                        _ => None,
                    });
                    if let Some((tex, math_start)) = math_ev {
                        self.push_source_line_marker(range.start);
                        let math_html = self.math(tex, MathDisplay::Block, math_start);
                        let _ = self.crossrefs.captions.remove(&range.start);
                        self.output.push(html(format!(
                            "<div class=\"sorane-equation\" id=\"{eq_id}\"><div class=\"sorane-equation-body\">{math_html}</div><span class=\"sorane-equation-number\">({eq_num})</span></div>\n"
                        )));
                        events = &tail[end + 1..];
                        continue;
                    }
                    let open = self
                        .crossrefs
                        .captions
                        .remove(&range.start)
                        .unwrap_or_else(|| "<p>".to_owned());
                    self.push_source_line_marker(range.start);
                    html(open)
                }
                Event::Start(Tag::Paragraph)
                    if let Some(open) = self.crossrefs.captions.remove(&range.start) =>
                {
                    self.push_source_line_marker(range.start);
                    html(open)
                }
                Event::Start(Tag::Paragraph)
                    if local_links::heading_label(current, self.source).is_some() =>
                {
                    events = &tail[2..];
                    continue;
                }
                Event::Start(Tag::Paragraph)
                    if let Some(max_depth) = parse_toc_directive(raw.trim()) =>
                {
                    let Some(end) = tail
                        .iter()
                        .position(|(event, _)| *event == Event::End(TagEnd::Paragraph))
                    else {
                        self.push_source_line_marker(range.start);
                        self.output.push(event.clone());
                        continue;
                    };
                    self.push_source_line_marker(range.start);
                    self.toc_positions.push((self.output.len(), max_depth));
                    self.output.push(html(String::new()));
                    events = &tail[end + 1..];
                    continue;
                }
                Event::Start(Tag::Paragraph)
                    if let Some((end_para, fig_html, unsafe_img)) =
                        self.try_standalone_image_figure(tail) =>
                {
                    self.push_source_line_marker(range.start);
                    if unsafe_img {
                        self.diagnostic_with_message(
                            DiagnosticKind::UnsafeUrl,
                            range.start,
                            "unsafe URL scheme stripped",
                        );
                    }
                    self.output.push(html(fig_html));
                    events = &tail[end_para + 1..];
                    continue;
                }
                Event::SoftBreak if self.hard_line_breaks && self.images.is_empty() => {
                    Event::HardBreak
                }
                Event::Start(Tag::Paragraph) => {
                    self.push_source_line_marker(range.start);
                    event.clone()
                }
                Event::Start(Tag::List(_)) | Event::Start(Tag::Item) | Event::Rule => {
                    self.push_source_line_marker(range.start);
                    event.clone()
                }
                Event::Text(_) if self.images.is_empty() => {
                    let (run, count) = TextRun::read(current, self.source);
                    for span in run.spans() {
                        let event = match span {
                            Span::Citation(raw, offset)
                                if self.links.is_empty() && self.citations.declared =>
                            {
                                let (markup, unresolved) = self.citations.format(raw, true);
                                if unresolved {
                                    self.diagnostic_with_message(
                                        DiagnosticKind::UnresolvedCitation,
                                        offset,
                                        format!("unresolved citation {raw}"),
                                    );
                                }
                                html(markup)
                            }
                            Span::NarrativeCitation(raw)
                                if self.links.is_empty()
                                    && self.citations.declared
                                    && self.citations.contains_key(&raw[1..]) =>
                            {
                                html(self.citations.format_narrative(&raw[1..], true))
                            }
                            Span::CrossRef(raw, offset) if self.links.is_empty() => {
                                let id = &raw[1..];
                                if let Some(policy_id) = id.strip_prefix("policy:") {
                                    if let Some(title) = self.policy_titles.get(policy_id) {
                                        let anchor =
                                            crate::analysis::policy::policy_anchor_id(policy_id);
                                        let label = if title.is_empty() {
                                            escape(policy_id)
                                        } else {
                                            format!("{} {}", escape(policy_id), escape(title))
                                        };
                                        html(format!(
                                            "<a href=\"#{}\" class=\"sorane-policy-ref\">{label}</a>",
                                            escape(&anchor)
                                        ))
                                    } else {
                                        self.diagnostic_with_message(
                                            DiagnosticKind::UnresolvedReference,
                                            offset,
                                            format!("unresolved cross-reference {raw}"),
                                        );
                                        span.event()
                                    }
                                } else if let Some(label) = self.crossrefs.label(id) {
                                    if self.options.sectionize {
                                        html(format!(
                                            "<a href=\"#{id}\" class=\"sorane-xref\">{label}</a>"
                                        ))
                                    } else {
                                        html(format!("<a href=\"#{id}\">{label}</a>"))
                                    }
                                } else {
                                    self.diagnostic_with_message(
                                        DiagnosticKind::UnresolvedReference,
                                        offset,
                                        format!("unresolved cross-reference {raw}"),
                                    );
                                    span.event()
                                }
                            }
                            Span::Term(raw, offset) if self.links.is_empty() => {
                                match Term::read(raw, self.options) {
                                    Some(term) => self.term(term, offset),
                                    None => span.event(),
                                }
                            }
                            Span::EntityRef(raw, offset) if self.links.is_empty() => {
                                if let Some(er) = EntityRef::parse(raw) {
                                    let prefix_escaped = escape(er.prefix);
                                    let id_escaped = escape(er.id);
                                    let key = (er.prefix.to_owned(), er.id.to_owned());
                                    if let Some(target) = self.spec_entities.get(&key) {
                                        let display =
                                            er.label.or(target.label.as_deref()).unwrap_or(er.id);
                                        html(format!(
                                            "<a class=\"sorane-entity-ref sorane-entity-ref-{prefix_escaped}\" data-sorane-entity=\"{prefix_escaped}:{id_escaped}\" href=\"#{}\">{}</a>",
                                            escape(&target.anchor),
                                            escape(display)
                                        ))
                                    } else {
                                        self.diagnostic_with_message(
                                            DiagnosticKind::UnresolvedReference,
                                            offset,
                                            format!(
                                                "unresolved entity reference [[{}:{}]]",
                                                er.prefix, er.id
                                            ),
                                        );
                                        let display = er.label.unwrap_or(er.id);
                                        html(format!(
                                            "<span class=\"sorane-entity-ref sorane-entity-ref-unresolved\" data-sorane-entity=\"{prefix_escaped}:{id_escaped}\">{}</span>",
                                            escape(display)
                                        ))
                                    }
                                } else {
                                    span.event()
                                }
                            }
                            Span::Wiki(raw, offset) if self.links.is_empty() => {
                                match local_links::wiki_image(raw, self.options) {
                                    WikiImage::Resolved(image) => image,
                                    WikiImage::UnsafeUrl => {
                                        self.diagnostic_with_message(
                                            DiagnosticKind::UnsafeUrl,
                                            offset,
                                            "unsafe URL scheme stripped",
                                        );
                                        span.event()
                                    }
                                    WikiImage::Unresolved => {
                                        if let Some(target) = Target::wiki(raw) {
                                            let source_offset = self.original(offset);
                                            self.local_links.push(Pending::new(
                                                self.output.len(),
                                                target,
                                                source_offset,
                                            ));
                                        }
                                        span.event()
                                    }
                                }
                            }
                            Span::IndexTerm(text, attrs) => {
                                let (term, sub, sort) =
                                    crate::inline::parse_index_term_attrs(text, attrs);
                                let idx = self.index_entries.len() + 1;
                                let id = format!("sorane-idx-{idx}");
                                self.index_entries.push(IndexEntry {
                                    id: id.clone(),
                                    term: term.clone(),
                                    sub: sub.clone(),
                                    sort: sort.clone(),
                                });
                                html(crate::inline::render_index_term_html_with_id(
                                    text,
                                    &term,
                                    sub.as_deref(),
                                    sort.as_deref(),
                                    Some(&id),
                                ))
                            }
                            _ => span.event(),
                        };
                        self.output.push(event);
                    }
                    events = &tail[count - 1..];
                    continue;
                }
                Event::Start(Tag::Table(_)) => {
                    self.in_table = true;
                    self.push_source_line_marker(range.start);
                    let caption = self.pending_table_caption.take().or_else(|| {
                        let table_end = tail
                            .iter()
                            .position(|(ev, _)| *ev == Event::End(TagEnd::Table))?;
                        let (Event::Start(Tag::Paragraph), para_range) = tail.get(table_end + 1)?
                        else {
                            return None;
                        };
                        let para_start = para_range.start;
                        let para_end_rel = tail[table_end + 2..]
                            .iter()
                            .position(|(ev, _)| *ev == Event::End(TagEnd::Paragraph))?;
                        let inner = &tail[table_end + 2..table_end + 2 + para_end_rel];
                        let caption_html = self.try_table_caption_html(para_start, inner)?;
                        self.consumed_caption_starts.insert(para_start);
                        Some(caption_html)
                    });
                    if let Some(caption_html) = caption {
                        self.output.push(event.clone());
                        self.output.push(html(caption_html));
                        continue;
                    }
                    event.clone()
                }
                Event::End(TagEnd::Table) => {
                    self.in_table = false;
                    event.clone()
                }
                Event::InlineHtml(raw)
                    if self.in_table && matches!(raw.trim(), "<br>" | "<br/>" | "<br />") =>
                {
                    html("<br>".into())
                }
                Event::InlineHtml(raw)
                    if self.in_table
                        && self.table_depth < 8
                        && let Some(source) = crate::table_spans::nested_source(raw)
                        && let Some(table) = self.nested_table(&source, range.start) =>
                {
                    html(table)
                }
                Event::InlineHtml(raw)
                    if self.in_table && crate::table_spans::marker(raw).is_some() =>
                {
                    event.clone()
                }
                Event::Html(_) if let Some(marker) = self.normalized.layout_marker(range.start) => {
                    match &marker.kind {
                        crate::myst::LayoutMarkerKind::Html { html: markup, .. } => {
                            self.pending_dt = false;
                            let trimmed_markup = markup.trim_start();
                            if trimmed_markup.starts_with('<') && !trimmed_markup.starts_with("</")
                            {
                                self.push_source_line_marker(range.start);
                            }
                            html(markup.clone())
                        }
                        crate::myst::LayoutMarkerKind::DtNextParagraph => {
                            self.pending_dt = true;
                            continue;
                        }
                    }
                }
                Event::Html(raw) | Event::InlineHtml(raw)
                    if self.options.allow_safe_html && self.images.is_empty() =>
                {
                    html(safe_html::sanitize_raw_html(raw))
                }
                Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw.clone()),
                Event::Start(Tag::Heading { level, .. }) => {
                    let resolved = crate::ir::lookup_heading(&self.headings_ir, range.start)
                        .expect("resolved heading in IR");
                    if let Some(ref label) = resolved.explicit_id {
                        *self.labels.entry(label.clone()).or_default() += 1;
                    }
                    let id = resolved.id.clone();
                    self.document.headings.push(Heading {
                        level: *level as u8,
                        id: id.clone(),
                        text: resolved.text.clone(),
                    });
                    let mut attrs = self
                        .source_line_for(range.start)
                        .map(|line| {
                            vec![("data-source-line".into(), Some(line.to_string().into()))]
                        })
                        .unwrap_or_default();
                    if resolved.hidden {
                        attrs.push(("hidden".into(), None));
                    }
                    if resolved.hidden
                        || resolved
                            .classes
                            .iter()
                            .any(|c| matches!(c.as_str(), "no-toc" | "cover"))
                    {
                        self.toc_excluded_ids.insert(id.clone());
                    }
                    let classes = if self.options.allow_safe_html {
                        resolved.classes.iter().map(|c| c.clone().into()).collect()
                    } else {
                        resolved
                            .classes
                            .iter()
                            .filter(|c| is_structural_heading_class(c))
                            .map(|c| c.clone().into())
                            .collect()
                    };
                    let open = Event::Start(Tag::Heading {
                        level: *level,
                        id: Some(id.into()),
                        classes,
                        attrs,
                    });
                    if let Some(ref label) = resolved.crossref_prefix {
                        self.output.push(open);
                        html(format!("<strong>{label}</strong>: "))
                    } else {
                        open
                    }
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    self.push_source_line_marker(range.start);
                    let first_line = raw.lines().next().unwrap_or_default();
                    let definitions = self
                        .document
                        .metadata
                        .as_ref()
                        .and_then(|metadata| metadata.values.get("x-ibis-blocks"));
                    let Some(alert) = Callout::parse(first_line, definitions) else {
                        self.quotes.push("");
                        self.output.push(event.clone());
                        continue;
                    };
                    let Some((skip, paragraph)) =
                        callout_title(tail, range.start + first_line.len())
                    else {
                        self.quotes.push("");
                        self.output.push(event.clone());
                        continue;
                    };
                    let (open, close) = alert.html();
                    self.quotes.push(close);
                    self.output.push(html(open));
                    if paragraph {
                        self.output.push(Event::Start(Tag::Paragraph));
                    }
                    events = &tail[skip..];
                    continue;
                }
                Event::End(TagEnd::BlockQuote(_)) => {
                    match self.quotes.pop().expect("balanced quotes") {
                        "" => event.clone(),
                        close => html(close.to_owned()),
                    }
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    let end = tail
                        .iter()
                        .position(|(event, _)| *event == Event::End(TagEnd::CodeBlock))
                        .expect("balanced fence");
                    let mut rendered = None;
                    let mut fence_failed = false;
                    if let CodeBlockKind::Fenced(info) = kind {
                        let content: String = tail[..end]
                            .iter()
                            .filter_map(|(event, _)| match event {
                                Event::Text(text) => Some(text.as_ref()),
                                _ => None,
                            })
                            .collect();
                        let trimmed_info = info.trim_start();
                        let (raw_language, raw_attrs) = match trimmed_info.find(char::is_whitespace)
                        {
                            Some(pos) => (&trimmed_info[..pos], trimmed_info[pos..].trim_start()),
                            None => (trimmed_info, ""),
                        };
                        let language = crate::highlight::code_fence_language(raw_language);
                        let academic = crate::bibliography::is_academic_fence(language);
                        let original = self.original(range.start);
                        let generated_myst = self.normalized.is_generated_fence(range.start);
                        if academic && self.citations.consumed.contains(&range.start) {
                            rendered = Some(String::new());
                        } else if language == crate::bibliography::LEGACY
                            && self.source[..range.start].trim().is_empty()
                        {
                            // This leading block carries metadata. Never publish it
                            // as a code example if the importer is absent or fails.
                            self.bibliography = crate::bibliography::read_legacy(&content);
                            if self.bibliography.is_none() {
                                self.diagnostic_with_message(
                                    DiagnosticKind::InvalidBibliography,
                                    range.start,
                                    "legacy word-bibliography block could not be parsed",
                                );
                            }
                            rendered = Some(String::new());
                        } else if generated_myst
                            && matches!(language, crate::myst::FIGURE | crate::myst::MATH)
                        {
                            rendered = self.myst(language, &content, range.start);
                        } else if matches!(language, "math" | "latex" | "tex") {
                            let markup = self.math(&content, MathDisplay::Block, range.start);
                            rendered = Some(format!("{markup}\n"));
                        } else if language != crate::bibliography::LEGACY
                            && !academic
                            && let Some(result) = (self.fences)(
                                &fence_key(self.table_depth, Some(range.start)),
                                original,
                                &content,
                                info,
                            )
                        {
                            match result {
                                Ok(markup) => {
                                    if language == "policy-refs"
                                        && !self.policy_titles.is_empty()
                                        && markup
                                            .starts_with("<aside class=\"sorane-policy-refs\">")
                                    {
                                        let attrs = crate::fence::fence_info(info)
                                            .map_or("", |(_, attrs)| attrs);
                                        rendered =
                                            crate::analysis::policy::render_policy_refs_html(
                                                &content,
                                                attrs,
                                                &self.policy_titles,
                                            )
                                            .ok()
                                            .or(Some(markup));
                                    } else if crate::fence::resolve_spec_fence(info)
                                        .is_some_and(|(fence, _)| fence.canonical == "traceability")
                                    {
                                        rendered = Some(
                                            self.traceability_anchors
                                                .assign(markup, &mut self.anchor_used),
                                        );
                                    } else {
                                        rendered = Some(markup);
                                    }
                                }
                                Err(err) => {
                                    fence_failed = true;
                                    let kind = if crate::fence::structured_preview_format(info)
                                        .is_some()
                                    {
                                        DiagnosticKind::InvalidStructuredPreview
                                    } else {
                                        DiagnosticKind::InvalidFence
                                    };
                                    self.diagnostic_with_message(
                                        kind,
                                        range.start,
                                        err.to_string(),
                                    );
                                }
                            }
                        }
                        if rendered.is_none()
                            && !fence_failed
                            && language != crate::bibliography::LEGACY
                            && !academic
                            && !generated_myst
                            && let Some(markup) = crate::highlight::render_code_block(
                                raw_language,
                                raw_attrs,
                                &content,
                                self.options.highlight_code,
                            )
                        {
                            rendered = Some(markup);
                        }
                        self.document.fences.push(match language {
                            crate::myst::FIGURE
                                if generated_myst
                                    && let Some((path, body)) = content
                                        .strip_prefix(":src: ")
                                        .and_then(|value| value.split_once('\n')) =>
                            {
                                Fence {
                                    language: "{figure}".into(),
                                    info: format!("{{figure}} {path}"),
                                    source: body.into(),
                                }
                            }
                            crate::myst::MATH if generated_myst => Fence {
                                language: "{math}".into(),
                                info: "{math}".into(),
                                source: content,
                            },
                            _ => Fence {
                                language: language.to_owned(),
                                info: info.to_string(),
                                source: content,
                            },
                        });
                    }
                    if let Some(markup) = rendered {
                        if !markup.is_empty() {
                            self.push_source_line_marker(range.start);
                        }
                        self.output.push(html(markup));
                    } else {
                        self.push_source_line_marker(range.start);
                        self.output.push(event.clone());
                        self.output
                            .extend(tail[..=end].iter().map(|(event, _)| event.clone()));
                    }
                    events = &tail[end + 1..];
                    continue;
                }
                Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }) => {
                    let safe = safe_url(dest_url, false);
                    self.links.push(safe);
                    if safe {
                        Event::Start(Tag::Link {
                            link_type: *link_type,
                            dest_url: web_url(dest_url.clone()),
                            title: title.clone(),
                            id: id.clone(),
                        })
                    } else {
                        self.diagnostic_with_message(
                            DiagnosticKind::UnsafeUrl,
                            range.start,
                            "unsafe URL scheme stripped",
                        );
                        html("<span>".into())
                    }
                }
                Event::End(TagEnd::Link) => {
                    if self.links.pop().expect("balanced links") {
                        event.clone()
                    } else {
                        html("</span>".into())
                    }
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    let safe = safe_url(dest_url, true);
                    self.images.push(safe);
                    if safe {
                        event.clone()
                    } else {
                        self.diagnostic_with_message(
                            DiagnosticKind::UnsafeUrl,
                            range.start,
                            "unsafe URL scheme stripped",
                        );
                        html("<span>".into())
                    }
                }
                Event::End(TagEnd::Image) => {
                    if self.images.pop().expect("balanced images") {
                        event.clone()
                    } else {
                        html("</span>".into())
                    }
                }
                Event::Start(Tag::Strikethrough) if !raw.starts_with("~~") => html("<sub>".into()),
                Event::End(TagEnd::Strikethrough) if !raw.starts_with("~~") => {
                    html("</sub>".into())
                }
                Event::Code(_)
                    if self.images.is_empty()
                        && let Some(markup) =
                            self.review.html(self.normalized.original(range.start)) =>
                {
                    html(markup.to_owned())
                }
                Event::Code(key) if self.images.is_empty() && raw.starts_with("<kbd>") => {
                    html(format!("<kbd>{}</kbd>", escape(key)))
                }
                Event::Code(code)
                    if self.images.is_empty()
                        && self.links.is_empty()
                        && local_links::role_prefix(&self.source[..range.start])
                        && let Some(target) = Target::role(code)
                        && let Some(Event::Text(text)) = self.output.last_mut()
                        && let Some(prefix) = text.strip_suffix("{ref}") =>
                {
                    *text = prefix.to_owned().into();
                    let source_offset = self.original(range.start);
                    self.local_links
                        .push(Pending::new(self.output.len(), target, source_offset));
                    Event::Text(format!("{{ref}}{raw}").into())
                }
                Event::InlineMath(math) if self.images.is_empty() => {
                    html(self.math(math, MathDisplay::Inline, range.start))
                }
                Event::DisplayMath(math) if self.images.is_empty() => {
                    html(self.math(math, MathDisplay::Block, range.start))
                }
                Event::FootnoteReference(label) if self.images.is_empty() => {
                    self.notes.reference(label)
                }
                Event::Start(Tag::FootnoteDefinition(label)) => {
                    self.push_source_line_marker(range.start);
                    let (event, duplicate) = self.notes.start_definition(label);
                    if duplicate {
                        self.diagnostic_with_message(
                            DiagnosticKind::DuplicateFootnote,
                            range.start,
                            format!("duplicate footnote definition [^{label}]"),
                        );
                    }
                    event
                }
                Event::End(TagEnd::FootnoteDefinition) => {
                    self.notes.end_definition(self.output.len())
                }
                _ => event.clone(),
            };
            self.output.push(output);
        }
    }
}

fn compute_line_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (idx, b) in source.bytes().enumerate() {
        if b == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

/// Replace internal `<!--sorane-sl:N-->` markers with `data-source-line="N"` on the
/// immediately following opening HTML tag. User-authored HTML comments are escaped to
/// `&lt;!--...--&gt;` before this step, so only renderer-emitted markers match.
fn apply_source_line_markers(html: &mut String) {
    const PREFIX: &str = "<!--sorane-sl:";
    const SUFFIX: &str = "-->";
    if !html.contains(PREFIX) {
        return;
    }
    let src = std::mem::take(html);
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut cursor = 0;

    while let Some(rel) = src[cursor..].find(PREFIX) {
        let marker_start = cursor + rel;
        out.push_str(&src[cursor..marker_start]);
        let num_start = marker_start + PREFIX.len();
        let Some(end_rel) = src[num_start..].find(SUFFIX) else {
            out.push_str(&src[marker_start..]);
            cursor = src.len();
            break;
        };
        let num_str = &src[num_start..num_start + end_rel];
        let marker_end = num_start + end_rel + SUFFIX.len();
        if num_str.is_empty() || !num_str.bytes().all(|b| b.is_ascii_digit()) {
            out.push_str(&src[marker_start..marker_end]);
            cursor = marker_end;
            continue;
        }
        // Skip ASCII whitespace between marker and the following element start tag.
        let mut ws_end = marker_end;
        while ws_end < bytes.len() && bytes[ws_end].is_ascii_whitespace() {
            ws_end += 1;
        }
        out.push_str(&src[marker_end..ws_end]);
        if ws_end + 1 < bytes.len()
            && bytes[ws_end] == b'<'
            && bytes[ws_end + 1].is_ascii_alphabetic()
            && let Some(tag_close) = crate::util::find_html_tag_end(bytes, ws_end)
            && !src[ws_end..=tag_close].contains("data-source-line=")
        {
            let tag_slice = &src[ws_end..=tag_close];
            let insert_at = if tag_slice.ends_with("/>") {
                tag_close - 1
            } else {
                tag_close
            };
            out.push_str(src[ws_end..insert_at].trim_end_matches(' '));
            out.push_str(" data-source-line=\"");
            out.push_str(num_str);
            out.push('"');
            out.push_str(&src[insert_at..=tag_close]);
            cursor = tag_close + 1;
            continue;
        }
        cursor = ws_end;
    }
    out.push_str(&src[cursor..]);
    *html = out;
}

fn wrap_bibliography_dpub(output: &mut [Event<'_>]) {
    for ev in output.iter_mut() {
        if let Event::Html(raw) | Event::InlineHtml(raw) = ev
            && raw.starts_with("<ol class=\"bibliography")
            && !raw.contains("role=\"doc-bibliography\"")
        {
            *ev = html(format!(
                "<section class=\"sorane-bibliography\" role=\"doc-bibliography\">\n{raw}</section>\n"
            ));
        }
    }
}

fn sectionize_events<'a>(output: &mut Vec<Event<'a>>) {
    let mut out: Vec<Event<'a>> = Vec::with_capacity(output.len() + 8);
    let mut open_sections: Vec<u8> = Vec::new();
    let mut container_depth: usize = 0;

    for ev in std::mem::take(output) {
        match &ev {
            Event::Start(
                Tag::BlockQuote(_)
                | Tag::List(_)
                | Tag::Item
                | Tag::Table(_)
                | Tag::FootnoteDefinition(_),
            ) => {
                container_depth += 1;
                out.push(ev);
                continue;
            }
            Event::End(
                TagEnd::BlockQuote(_)
                | TagEnd::List(_)
                | TagEnd::Item
                | TagEnd::Table
                | TagEnd::FootnoteDefinition,
            ) => {
                container_depth = container_depth.saturating_sub(1);
                out.push(ev);
                continue;
            }
            Event::Html(raw) | Event::InlineHtml(raw) => {
                if container_depth == 0 && raw.starts_with("<section class=\"sorane-matter ") {
                    while open_sections.pop().is_some() {
                        out.push(html("</section>\n".to_owned()));
                    }
                }
                let delta = html_container_delta(raw);
                if delta >= 0 {
                    container_depth += delta as usize;
                } else {
                    container_depth = container_depth.saturating_sub((-delta) as usize);
                }
                out.push(ev);
                continue;
            }
            Event::Start(Tag::Heading { level, .. }) if container_depth == 0 => {
                let lvl = *level as u8;
                // Keep any immediately preceding source-line marker attached to the heading itself.
                let pending_sl = match out.last() {
                    Some(Event::Html(raw) | Event::InlineHtml(raw))
                        if raw.starts_with("<!--sorane-sl:") =>
                    {
                        out.pop()
                    }
                    _ => None,
                };
                while let Some(&top) = open_sections.last() {
                    if top >= lvl {
                        open_sections.pop();
                        out.push(html("</section>\n".to_owned()));
                    } else {
                        break;
                    }
                }
                open_sections.push(lvl);
                out.push(html(format!("<section class=\"level{lvl}\">\n")));
                if let Some(sl) = pending_sl {
                    out.push(sl);
                }
                out.push(ev);
                continue;
            }
            _ => {}
        }
        out.push(ev);
    }

    while open_sections.pop().is_some() {
        out.push(html("</section>\n".to_owned()));
    }
    *output = out;
}

fn html_container_delta(raw: &str) -> isize {
    const TAGS: &[&str] = &[
        "div", "aside", "details", "section", "dl", "figure", "nav", "article", "header", "footer",
        "main",
    ];
    let mut delta: isize = 0;
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if bytes[i..].starts_with(b"<!--") {
            if let Some(rel) = raw[i + 4..].find("-->") {
                i += 4 + rel + 3;
                continue;
            }
            break;
        }
        let closing = i + 1 < bytes.len() && bytes[i + 1] == b'/';
        let name_start = if closing { i + 2 } else { i + 1 };
        let mut name_end = name_start;
        while name_end < bytes.len() && bytes[name_end].is_ascii_alphabetic() {
            name_end += 1;
        }
        let name = raw[name_start..name_end].to_ascii_lowercase();
        let next_b = bytes.get(name_end).copied();
        let boundary = next_b.is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/');
        if boundary && TAGS.contains(&name.as_str()) {
            let tag_close = crate::util::find_html_tag_end(bytes, i).unwrap_or(bytes.len() - 1);
            let self_closing = !closing && tag_close > i && bytes[tag_close - 1] == b'/';
            if !self_closing {
                delta += if closing { -1 } else { 1 };
            }
            i = tag_close + 1;
            continue;
        }
        i += 1;
    }
    delta
}

fn expand_auto_lists(
    events: &mut [Event<'_>],
    crossrefs: &CrossRefs,
    normalized: &crate::myst::Normalized<'_>,
    index_entries: &[IndexEntry],
) {
    use std::fmt::Write as _;

    for event in events.iter_mut() {
        let (Event::Html(raw) | Event::InlineHtml(raw)) = event else {
            continue;
        };
        let trimmed = raw.trim();
        let Some(inner) = trimmed
            .strip_prefix("<!--sorane-auto-list:")
            .and_then(|s| s.strip_suffix("-->"))
        else {
            continue;
        };
        let (kind, custom_title) = inner.split_once(':').unwrap_or((inner, ""));
        let custom_title = custom_title.trim();
        let ja = crossrefs.japanese;

        let replacement = match kind {
            "figures" | "tables" => {
                let (prefix, class, role, default_title) = if kind == "figures" {
                    (
                        "fig",
                        "sorane-lof",
                        "doc-lof",
                        if ja { "図一覧" } else { "List of Figures" },
                    )
                } else {
                    (
                        "tbl",
                        "sorane-lot",
                        "doc-lot",
                        if ja { "表一覧" } else { "List of Tables" },
                    )
                };
                let heading = if custom_title.is_empty() {
                    default_title
                } else {
                    custom_title
                };
                let mut out = format!(
                    "<nav class=\"{class}\" role=\"{role}\" aria-label=\"{heading}\">\n<h2 class=\"{class}-title\">{heading}</h2>\n"
                );
                let items: Vec<_> = crossrefs.ordered_by_kind(prefix).collect();
                if items.is_empty() {
                    let empty = if ja {
                        "該当項目はありません。"
                    } else {
                        "No entries."
                    };
                    let _ = writeln!(out, "<p class=\"sorane-auto-list-empty\">{empty}</p>");
                } else {
                    out.push_str("<ul>\n");
                    for (id, label, caption) in items {
                        let _ = write!(
                            out,
                            "<li><a href=\"#{}\"><span class=\"sorane-list-label\">{}</span>",
                            escape(id),
                            escape(label)
                        );
                        if !caption.is_empty() {
                            let _ = write!(out, ": {}", escape(caption));
                        }
                        out.push_str("</a></li>\n");
                    }
                    out.push_str("</ul>\n");
                }
                out.push_str("</nav>\n");
                out
            }
            "requirements" => {
                let heading = if custom_title.is_empty() {
                    if ja {
                        "要件一覧"
                    } else {
                        "List of Requirements"
                    }
                } else {
                    custom_title
                };
                let mut out = format!(
                    "<section class=\"sorane-lor\" data-sorane-block=\"list-of-requirements\">\n<h2 class=\"sorane-lor-title\">{heading}</h2>\n"
                );
                if normalized.requirements.is_empty() {
                    let empty = if ja {
                        "要件は定義されていません。"
                    } else {
                        "No requirements defined."
                    };
                    let _ = writeln!(out, "<p class=\"sorane-auto-list-empty\">{empty}</p>");
                } else {
                    out.push_str("<table><thead><tr><th>ID</th><th>Level</th><th>Title</th><th>Status</th><th>Profile</th><th>Since</th></tr></thead><tbody>\n");
                    for req in &normalized.requirements {
                        let anchor =
                            crate::analysis::spec_extract::entity_anchor_id("requirement", &req.id);
                        let _ = writeln!(
                            out,
                            "<tr><td><a href=\"#{}\"><code>{}</code></a></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                            escape(&anchor),
                            escape(&req.id),
                            escape(&req.level),
                            escape(req.title.as_deref().unwrap_or("")),
                            escape(req.status.as_deref().unwrap_or("")),
                            escape(req.profile.as_deref().unwrap_or("")),
                            escape(req.since.as_deref().unwrap_or("")),
                        );
                    }
                    out.push_str("</tbody></table>\n");
                }
                out.push_str("</section>\n");
                out
            }
            "issues" => {
                let heading = if custom_title.is_empty() {
                    if ja {
                        "未解決課題一覧"
                    } else {
                        "List of Issues"
                    }
                } else {
                    custom_title
                };
                let mut out = format!(
                    "<section class=\"sorane-loi\" data-sorane-block=\"list-of-issues\">\n<h2 class=\"sorane-loi-title\">{heading}</h2>\n"
                );
                if normalized.issues.is_empty() {
                    let empty = if ja {
                        "課題はありません。"
                    } else {
                        "No issues recorded."
                    };
                    let _ = writeln!(out, "<p class=\"sorane-auto-list-empty\">{empty}</p>");
                } else {
                    out.push_str("<table><thead><tr><th>ID</th><th>Status</th><th>Owner</th><th>Title</th></tr></thead><tbody>\n");
                    for issue in &normalized.issues {
                        let anchor =
                            crate::analysis::spec_extract::entity_anchor_id("issue", &issue.id);
                        let _ = writeln!(
                            out,
                            "<tr><td><a href=\"#{}\"><code>{}</code></a></td><td>{}</td><td>{}</td><td>{}</td></tr>",
                            escape(&anchor),
                            escape(&issue.id),
                            escape(&issue.status),
                            escape(issue.owner.as_deref().unwrap_or("")),
                            escape(issue.title.as_deref().unwrap_or("")),
                        );
                    }
                    out.push_str("</tbody></table>\n");
                }
                out.push_str("</section>\n");
                out
            }
            "index" => {
                let heading = if custom_title.is_empty() {
                    if ja { "索引" } else { "Index" }
                } else {
                    custom_title
                };
                let mut out = format!(
                    "<section class=\"sorane-index\" role=\"doc-index\" data-sorane-block=\"index\">\n<h2 class=\"sorane-index-title\">{heading}</h2>\n"
                );
                if index_entries.is_empty() {
                    let empty = if ja {
                        "索引語はありません。"
                    } else {
                        "No index entries."
                    };
                    let _ = writeln!(out, "<p class=\"sorane-auto-list-empty\">{empty}</p>");
                } else {
                    // Group by (sort_key_lower, display_term) -> (direct_ids, subentries)
                    type IndexBucket = (Vec<String>, BTreeMap<String, Vec<String>>);
                    let mut grouped: BTreeMap<(String, String), IndexBucket> = BTreeMap::new();
                    for entry in index_entries {
                        let sort_key = entry.sort.as_deref().unwrap_or(&entry.term).to_lowercase();
                        let bucket = grouped
                            .entry((sort_key, entry.term.clone()))
                            .or_insert_with(|| (Vec::new(), BTreeMap::new()));
                        if let Some(ref sub) = entry.sub {
                            bucket
                                .1
                                .entry(sub.clone())
                                .or_default()
                                .push(entry.id.clone());
                        } else {
                            bucket.0.push(entry.id.clone());
                        }
                    }
                    out.push_str("<ul class=\"sorane-index-list\">\n");
                    for ((_, term), (direct_ids, subs)) in grouped {
                        let _ = write!(
                            out,
                            "<li class=\"sorane-index-entry\"><span class=\"sorane-index-term-label\">{}</span>",
                            escape(&term)
                        );
                        for (i, id) in direct_ids.iter().enumerate() {
                            if i > 0 {
                                out.push(',');
                            }
                            let _ = write!(
                                out,
                                "<a class=\"sorane-index-ref\" href=\"#{}\">[{}]</a>",
                                escape(id),
                                i + 1
                            );
                        }
                        if !subs.is_empty() {
                            out.push_str("\n<ul class=\"sorane-index-sublist\">\n");
                            for (sub_label, ids) in subs {
                                let _ = write!(
                                    out,
                                    "<li><span class=\"sorane-index-sub-label\">{}</span>",
                                    escape(&sub_label)
                                );
                                for (i, id) in ids.iter().enumerate() {
                                    if i > 0 {
                                        out.push(',');
                                    }
                                    let _ = write!(
                                        out,
                                        "<a class=\"sorane-index-ref\" href=\"#{}\">[{}]</a>",
                                        escape(id),
                                        i + 1
                                    );
                                }
                                out.push_str("</li>\n");
                            }
                            out.push_str("</ul>\n");
                        }
                        out.push_str("</li>\n");
                    }
                    out.push_str("</ul>\n");
                }
                out.push_str("</section>\n");
                out
            }
            _ => continue,
        };
        *event = html(replacement);
    }
}

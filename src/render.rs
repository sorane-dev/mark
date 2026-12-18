// SPDX-License-Identifier: MIT OR Apache-2.0

mod anchors;
mod blocks;
mod callout;
mod fences;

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
use blocks::parse_toc_directive;
use callout::{Callout, callout_title};
pub(crate) use fences::fence_key;
#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub(crate) use fences::{AllFenceRequest, FenceRequest, all_fence_requests, fence_requests};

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
    if source
        .as_bytes()
        .windows(5)
        .any(|w| w.eq_ignore_ascii_case(b"<kbd>"))
    {
        crate::inline::keycaps(events)
    } else {
        events.collect()
    }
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
        in_table: false,
        table_depth,
        math: None,
        notes: footnotes,
        links: Vec::new(),
        images: Vec::new(),
        quotes: Vec::new(),
        bibliography: None,
        citations,
        pending_dt: false,
        in_dt_paragraph: false,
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
        for (pos, max_depth) in renderer.toc_positions {
            let mut toc = String::from(
                "<nav class=\"table-of-contents\" aria-label=\"Table of contents\"><ul>",
            );
            for heading in renderer
                .document
                .headings
                .iter()
                .filter(|h| h.level <= max_depth)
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
    renderer.notes.link_back(&mut renderer.output);
    crate::table_spans::apply(&mut renderer.output);
    crate::references::resolve(&mut renderer.output, &renderer.anchor_used);
    if let Some(entries) = renderer.bibliography {
        crate::bibliography::resolve(&mut renderer.output, &entries, false);
    } else if !renderer.citations.entries.is_empty() {
        crate::bibliography::resolve(&mut renderer.output, &renderer.citations.entries, true);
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
    renderer.document
}

struct Renderer<'a, 'r, 'f> {
    source: &'a str,
    body: &'a SelectedBody<'a>,
    normalized: &'a crate::myst::Normalized<'a>,
    options: &'a RenderOptions,
    output: Vec<Event<'a>>,
    document: Document,
    anchor_used: HashSet<String>,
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
    fences: &'r mut KeyedFenceRenderer<'f>,
}

impl<'a> Renderer<'a, '_, '_> {
    fn original(&self, offset: usize) -> usize {
        self.body.original(self.normalized.original(offset))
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
                Event::Start(Tag::Paragraph) if self.pending_dt => {
                    self.pending_dt = false;
                    self.in_dt_paragraph = true;
                    html("<dt>".to_owned())
                }
                Event::End(TagEnd::Paragraph) if self.in_dt_paragraph => {
                    self.in_dt_paragraph = false;
                    html("</dt>\n".to_owned())
                }
                Event::Start(Tag::Paragraph)
                    if let Some(open) = self.crossrefs.captions.remove(&range.start) =>
                {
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
                        self.output.push(event.clone());
                        continue;
                    };
                    self.toc_positions.push((self.output.len(), max_depth));
                    self.output.push(html(String::new()));
                    events = &tail[end + 1..];
                    continue;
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
                            Span::CrossRef(raw, offset) if self.links.is_empty() => {
                                let id = &raw[1..];
                                if let Some(policy_id) = id.strip_prefix("policy:") {
                                    if let Some(title) = self.policy_titles.get(policy_id) {
                                        let anchor = crate::policy::policy_anchor_id(policy_id);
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
                                    html(format!("<a href=\"#{id}\">{label}</a>"))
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
                            _ => span.event(),
                        };
                        self.output.push(event);
                    }
                    events = &tail[count - 1..];
                    continue;
                }
                Event::Start(Tag::Table(_)) => {
                    self.in_table = true;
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
                        crate::myst::LayoutMarkerKind::Html(markup) => {
                            self.pending_dt = false;
                            html(markup.clone())
                        }
                        crate::myst::LayoutMarkerKind::DtNextParagraph => {
                            self.pending_dt = true;
                            continue;
                        }
                    }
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
                    let open = Event::Start(Tag::Heading {
                        level: *level,
                        id: Some(id.into()),
                        classes: Vec::new(),
                        attrs: Vec::new(),
                    });
                    if let Some(ref label) = resolved.crossref_prefix {
                        self.output.push(open);
                        html(format!("<strong>{label}</strong>: "))
                    } else {
                        open
                    }
                }
                Event::Start(Tag::BlockQuote(_)) => {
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
                                        rendered = crate::policy::render_policy_refs_html(
                                            &content,
                                            attrs,
                                            &self.policy_titles,
                                        )
                                        .ok()
                                        .or(Some(markup));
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
                        self.output.push(html(markup));
                    } else {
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

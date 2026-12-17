// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::LazyLock,
};

use math_core::{LatexToMathML, MathCoreConfig, MathDisplay};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd, html::push_html};
use regex::Regex;

use crate::citations::{Citations, Plan};
use crate::inline::{Span, SpannedEvent, TextRun, escape, html, safe_url, web_url};
use crate::local_links::{self, Pending, Target, WikiImage};
use crate::notes::{Footnotes, NOTE_PREFIX, REFERENCE_PREFIX};
use crate::publication::Review;
use crate::{
    Diagnostic, DiagnosticKind, Document, Fence, FenceError, Heading, HeadingIds, Metadata,
    MetadataError, RenderOptions,
};
use crate::{SelectedBody, crossrefs::CrossRefs};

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

pub(crate) fn fence_key(table_depth: usize, event_start: Option<usize>) -> String {
    match (table_depth, event_start) {
        (0, None) => "ext:0".to_owned(),
        (0, Some(pos)) => format!("pos:{pos}"),
        (depth, None) => format!("nested:{depth}:ext:0"),
        (depth, Some(pos)) => format!("nested:{depth}:{pos}"),
    }
}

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
    let (metadata, body, review) = crate::publication::prepare(source, options, true)?;
    Ok(document_at_depth(
        &body, metadata, options, fences, 0, review,
    ))
}

fn document_at_depth<'r, 'f>(
    body: &SelectedBody<'_>,
    metadata: Option<Metadata>,
    options: &RenderOptions,
    fences: &'r mut KeyedFenceRenderer<'f>,
    table_depth: usize,
    review: Review,
) -> Document {
    let normalized = crate::myst::normalize(&body.text);
    let source = normalized.text.as_ref();
    let mut events = document_events(source);
    if let Err(offset) = review.mark_events(&mut events, &normalized) {
        return Document {
            html: review.source_html(&body.text),
            metadata,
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
    let mut diagnostics = Vec::new();
    let citations = Plan::new(&events, source, metadata.as_ref(), options, |offset| {
        body.original(normalized.original(offset))
    })
    .load(
        |input| {
            fences(
                &fence_key(table_depth, input.event_start),
                input.offset,
                &input.source,
                &input.info,
            )
        },
        &mut diagnostics,
    );
    let crossrefs = CrossRefs::collect(&mut events, source, metadata.as_ref());
    let policy_titles = collect_policy_titles(&events);
    let mut anchors = Anchors::new(&events, source, &normalized, options.heading_ids);
    anchors.explicit.extend(crossrefs.ids().cloned());
    for id in policy_titles.keys() {
        anchors.used.insert(crate::policy::policy_anchor_id(id));
    }
    anchors.used.extend(
        citations
            .entries
            .iter()
            .map(|(id, _)| format!("sorane-bib-{id}")),
    );
    let mut renderer = Renderer {
        source,
        body,
        normalized: &normalized,
        options,
        output: Vec::new(),
        document: Document {
            html: String::new(),
            metadata,
            headings: Vec::new(),
            fences: Vec::new(),
            diagnostics,
        },
        anchors,
        review,
        crossrefs,
        policy_titles,
        heading_label: None,
        labels: HashMap::new(),
        directive_labels: HashMap::new(),
        local_links: Vec::new(),
        toc_positions: Vec::new(),
        in_table: false,
        table_depth,
        math: None,
        notes: Footnotes::new(&events),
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
    if renderer.citations.auto_heading
        && !renderer.citations.entries.is_empty()
        && !crate::bibliography::has_marker(&renderer.output)
    {
        let title = if renderer.crossrefs.japanese {
            "参考文献"
        } else {
            "References"
        };
        let id = renderer.anchors.next(None, title);
        renderer
            .output
            .push(html(format!("<h2 id=\"{}\">{title}</h2>\n", escape(&id))));
        renderer.document.headings.push(Heading {
            level: 2,
            id,
            text: title.into(),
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
    crate::references::resolve(&mut renderer.output, &renderer.anchors.used);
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

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
#[derive(serde::Serialize)]
pub(crate) struct FenceRequest {
    key: String,
    offset: usize,
    module: &'static str,
    info: String,
    source: String,
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub(crate) fn fence_requests(
    source: &str,
    options: &RenderOptions,
) -> Result<Vec<FenceRequest>, MetadataError> {
    let (metadata, body, review) = crate::publication::prepare(source, options, true)?;
    let normalized = crate::myst::normalize(&body.text);
    let mut events = document_events(&normalized.text);
    if review.mark_events(&mut events, &normalized).is_err() {
        return Ok(Vec::new());
    }
    let plan = Plan::new(
        &events,
        &normalized.text,
        metadata.as_ref(),
        options,
        |offset| body.original(normalized.original(offset)),
    );
    let mut requests: Vec<_> = plan
        .inputs
        .into_iter()
        .map(|input| FenceRequest {
            key: fence_key(0, input.event_start),
            offset: input.offset,
            module: crate::fence::FenceModule::References.name(),
            info: input.info,
            source: input.source,
        })
        .collect();
    let mut events = events.into_iter();
    while let Some((event, range)) = events.next() {
        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event else {
            continue;
        };
        let Some(module) = crate::fence::FenceModule::for_info(&info) else {
            continue;
        };
        if module == crate::fence::FenceModule::References {
            continue;
        }
        let mut source = String::new();
        for (event, _) in events.by_ref() {
            match event {
                Event::Text(text) => source.push_str(&text),
                Event::End(TagEnd::CodeBlock) => break,
                _ => {}
            }
        }
        requests.push(FenceRequest {
            key: fence_key(0, Some(range.start)),
            offset: body.original(normalized.original(range.start)),
            module: module.name(),
            info: info.into_string(),
            source,
        });
    }
    requests.sort_by_key(|request| request.offset);
    Ok(requests)
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
#[derive(serde::Serialize)]
pub(crate) struct AllFenceRequest {
    key: String,
    offset: usize,
    module: Option<&'static str>,
    language: String,
    info: String,
    source: String,
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub(crate) fn all_fence_requests(
    source: &str,
    options: &RenderOptions,
) -> Result<Vec<AllFenceRequest>, MetadataError> {
    let (metadata, body, review) = crate::publication::prepare(source, options, true)?;
    let normalized = crate::myst::normalize(&body.text);
    let mut events = document_events(&normalized.text);
    if review.mark_events(&mut events, &normalized).is_err() {
        return Ok(Vec::new());
    }
    let plan = Plan::new(
        &events,
        &normalized.text,
        metadata.as_ref(),
        options,
        |offset| body.original(normalized.original(offset)),
    );
    let mut requests: Vec<_> = plan
        .inputs
        .into_iter()
        .map(|input| {
            let language = input
                .info
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned();
            AllFenceRequest {
                key: fence_key(0, input.event_start),
                offset: input.offset,
                module: Some(crate::fence::FenceModule::References.name()),
                language,
                info: input.info,
                source: input.source,
            }
        })
        .collect();
    let norm_source = normalized.text.as_ref();
    let mut events = events.into_iter();
    while let Some((event, range)) = events.next() {
        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event else {
            continue;
        };
        let mut content = String::new();
        for (event, _) in events.by_ref() {
            match event {
                Event::Text(text) => content.push_str(&text),
                Event::End(TagEnd::CodeBlock) => break,
                _ => {}
            }
        }
        let language = info.split_whitespace().next().unwrap_or_default();
        let generated_myst = normalized.is_generated_fence(range.start);
        if (generated_myst && matches!(language, crate::myst::FIGURE | crate::myst::MATH))
            || matches!(language, "math" | "latex" | "tex")
            || crate::bibliography::is_academic_fence(language)
            || (language == crate::bibliography::LEGACY
                && norm_source[..range.start].trim().is_empty())
        {
            continue;
        }
        requests.push(AllFenceRequest {
            key: fence_key(0, Some(range.start)),
            offset: body.original(normalized.original(range.start)),
            module: crate::fence::FenceModule::for_info(&info).map(crate::fence::FenceModule::name),
            language: language.to_owned(),
            info: info.into_string(),
            source: content,
        });
    }
    requests.sort_by_key(|request| request.offset);
    Ok(requests)
}

struct Renderer<'a, 'r, 'f> {
    source: &'a str,
    body: &'a SelectedBody<'a>,
    normalized: &'a crate::myst::Normalized<'a>,
    options: &'a RenderOptions,
    output: Vec<Event<'a>>,
    document: Document,
    anchors: Anchors,
    review: Review,
    crossrefs: CrossRefs,
    policy_titles: BTreeMap<String, String>,
    heading_label: Option<&'a str>,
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
                    if let Some(label) = local_links::heading_label(current, self.source) =>
                {
                    self.heading_label = Some(label);
                    events = &tail[2..];
                    continue;
                }
                Event::Start(Tag::Paragraph) if parse_toc_directive(raw.trim()).is_some() => {
                    let max_depth = parse_toc_directive(raw.trim()).unwrap_or(6);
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
                Event::Start(Tag::Heading { level, id, .. }) => {
                    let mut text = heading_text(
                        tail,
                        self.source,
                        self.options,
                        &self.crossrefs,
                        &self.citations,
                    );
                    let myst_label = self.heading_label.take();
                    let requested = id.as_deref().filter(|id| valid_id(id)).or(myst_label);
                    if let Some(label) = requested {
                        *self.labels.entry(label.to_owned()).or_default() += 1;
                    }
                    let prefix = requested
                        .filter(|id| !id.starts_with("sec:"))
                        .and_then(|id| self.crossrefs.label(id));
                    if let Some(label) = prefix {
                        text = format!("{label}: {text}");
                    }
                    let id = self.anchors.next(requested, &text);
                    self.document.headings.push(Heading {
                        level: *level as u8,
                        id: id.clone(),
                        text,
                    });
                    let open = Event::Start(Tag::Heading {
                        level: *level,
                        id: Some(id.into()),
                        classes: Vec::new(),
                        attrs: Vec::new(),
                    });
                    if let Some(label) = prefix {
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

    fn nested_table(&mut self, source: &str, offset: usize) -> Option<String> {
        let events: Vec<_> = parser(source).collect();
        if !matches!(
            events.as_slice(),
            [Event::Start(Tag::Table(_)), .., Event::End(TagEnd::Table)]
        ) || events
            .iter()
            .filter(|event| **event == Event::End(TagEnd::Table))
            .count()
            != 1
        {
            return None;
        }
        let document = document_at_depth(
            &SelectedBody::literal(source, 0),
            None,
            self.options,
            self.fences,
            self.table_depth + 1,
            Review::default(),
        );
        for diagnostic in document.diagnostics {
            self.diagnostic_propagated(diagnostic.kind, offset, diagnostic.message);
        }
        Some(document.html)
    }

    fn myst(&mut self, language: &str, content: &str, offset: usize) -> Option<String> {
        let options = crate::myst::Options::read(content);
        let id = if let Some(label) = options.label {
            let id = self.anchors.next(Some(label), label);
            self.directive_labels
                .entry(label.into())
                .and_modify(|entry| *entry = None)
                .or_insert(Some(id.clone()));
            format!(" id=\"{}\"", escape(&id))
        } else {
            String::new()
        };
        if language == crate::myst::MATH {
            let math = self.math(options.body, MathDisplay::Block, offset);
            return Some(format!("<div class=\"myst-math\"{id}>{math}</div>\n"));
        }
        let src = options.src?;
        let src = match self.options.image_links.get(src) {
            Some(url) if crate::inline::safe_url(url, true) => url.as_str(),
            Some(_) => {
                self.diagnostic_with_message(
                    DiagnosticKind::UnsafeUrl,
                    offset,
                    "unsafe URL scheme stripped",
                );
                src
            }
            None => src,
        };
        let class = options.align.map_or_else(String::new, |align| {
            format!(" class=\"myst-align-{align}\"")
        });
        let width = options
            .width
            .map_or_else(String::new, |value| format!(" width=\"{value}\""));
        let height = options
            .height
            .map_or_else(String::new, |value| format!(" height=\"{value}\""));
        let caption = if options.body.is_empty() {
            String::new()
        } else {
            // A caption is a paragraph with inline Markdown.
            let events: Vec<_> = parser(options.body).collect();
            let paragraph = matches!(
                events.as_slice(),
                [
                    Event::Start(Tag::Paragraph),
                    ..,
                    Event::End(TagEnd::Paragraph)
                ]
            ) && events
                .iter()
                .filter(|event| **event == Event::End(TagEnd::Paragraph))
                .count()
                == 1;
            let rendered = if paragraph {
                let document = document_at_depth(
                    &SelectedBody::literal(options.body, 0),
                    None,
                    self.options,
                    self.fences,
                    self.table_depth,
                    Review::default(),
                );
                for diagnostic in document.diagnostics {
                    self.diagnostic_propagated(diagnostic.kind, offset, diagnostic.message);
                }
                document.html
            } else {
                escape(options.body)
            };
            format!("<figcaption>{rendered}</figcaption>")
        };
        Some(format!(
            "<figure{id}{class}><img src=\"{}\" alt=\"{}\"{width}{height}>{caption}</figure>\n",
            escape(src),
            escape(options.alt)
        ))
    }

    fn math(&mut self, source: &str, display: MathDisplay, offset: usize) -> String {
        let converter = self.math.get_or_insert_with(|| {
            LatexToMathML::new(MathCoreConfig::default(), Vec::new())
                .expect("default math configuration")
        });
        match converter.convert_with_local_state(source.trim(), display) {
            Ok(converted) => converted.mathml,
            Err(err) => {
                self.diagnostic_with_message(DiagnosticKind::InvalidMath, offset, err.to_string());
                let delimiter = if display == MathDisplay::Inline {
                    "$"
                } else {
                    "$$"
                };
                format!(
                    "<code class=\"math-source\">{delimiter}{}{delimiter}</code>",
                    escape(source.trim())
                )
            }
        }
    }

    fn term(&mut self, term: Term<'_>, offset: usize) -> Event<'static> {
        let label = escape(term.label);
        let term_id = escape(term.id);
        match term.entry {
            Some(entry) if safe_url(&entry.href, false) => html(format!(
                "<a class=\"glossary-term-link\" data-sorane-term=\"{term_id}\" href=\"{}\" title=\"{}\">{label}</a>",
                escape(&entry.href),
                escape(entry.description.as_deref().unwrap_or(&entry.title)),
            )),
            entry => {
                if entry.is_some() {
                    self.diagnostic_with_message(
                        DiagnosticKind::UnsafeUrl,
                        offset,
                        "unsafe URL scheme stripped",
                    );
                } else {
                    self.diagnostic_with_message(
                        DiagnosticKind::UnknownTerm,
                        offset,
                        format!("unknown glossary term {:?}", term.id),
                    );
                }
                html(format!(
                    "<span class=\"glossary-term-unresolved\" data-sorane-term=\"{term_id}\">{label}</span>"
                ))
            }
        }
    }

    fn diagnostic_with_message(
        &mut self,
        kind: DiagnosticKind,
        offset: usize,
        message: impl Into<String>,
    ) {
        self.diagnostic_propagated(kind, offset, Some(message.into()));
    }

    fn diagnostic_propagated(
        &mut self,
        kind: DiagnosticKind,
        offset: usize,
        message: Option<String>,
    ) {
        self.document.diagnostics.push(Diagnostic {
            kind,
            offset: self.original(offset),
            message,
        });
    }
}

fn parse_toc_directive(trimmed: &str) -> Option<u8> {
    if trimmed.contains(['\n', '\r']) {
        return None;
    }
    if matches!(trimmed, "[TOC]" | "::: toc") {
        return Some(6);
    }
    let rest = if let Some(rest) = trimmed.strip_prefix("::: toc") {
        rest
    } else {
        let rest = trimmed
            .strip_prefix("[TOC")
            .and_then(|s| s.strip_suffix(']'))?;
        if rest.contains(['[', ']']) {
            return None;
        }
        rest
    };
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let mut depth = None;
    for tok in rest.split_whitespace() {
        let val = tok.strip_prefix("depth=")?;
        let d = val.parse::<u8>().ok()?;
        if !(1..=6).contains(&d) || depth.is_some() {
            return None;
        }
        depth = Some(d);
    }
    Some(depth.unwrap_or(6))
}

pub(crate) fn collect_policy_titles(events: &[SpannedEvent<'_>]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut index = 0usize;
    while index < events.len() {
        if let (Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))), _) = &events[index] {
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
                    for item in items {
                        map.entry(item.id).or_insert(item.title);
                    }
                }
                index = end + 1;
                continue;
            }
        }
        index += 1;
    }
    map
}

struct Term<'a> {
    id: &'a str,
    label: &'a str,
    entry: Option<&'a crate::GlossaryTerm>,
}

impl<'a> Term<'a> {
    fn read(raw: &'a str, options: &'a RenderOptions) -> Option<Self> {
        let term = raw.strip_prefix("[[term:")?.strip_suffix("]]")?;
        let (id, label) = term
            .split_once('|')
            .map_or((term, None), |(id, label)| (id, Some(label)));
        let id = id.trim();
        if id.is_empty() {
            return None;
        }
        let entry = options.glossary.get(id);
        let label = label
            .filter(|label| !label.is_empty())
            .or(entry.map(|entry| entry.title.as_str()))
            .unwrap_or(id);
        Some(Self { id, label, entry })
    }
}

pub(crate) fn heading_text(
    mut events: &[SpannedEvent<'_>],
    source: &str,
    options: &RenderOptions,
    crossrefs: &CrossRefs,
    citations: &Citations,
) -> String {
    let mut text = String::new();
    let mut literal = 0usize;
    while let Some(((event, _), tail)) = events.split_first() {
        match event {
            Event::End(TagEnd::Heading(_)) => break,
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => literal += 1,
            Event::End(TagEnd::Link | TagEnd::Image) => literal -= 1,
            Event::Text(_) => {
                let (run, count) = TextRun::read(events, source);
                for span in run.spans() {
                    let label = match span {
                        Span::Citation(raw, _) if literal == 0 && citations.declared => {
                            text.push_str(&citations.format(raw, false).0);
                            continue;
                        }
                        Span::CrossRef(raw, _) if literal == 0 => {
                            crossrefs.label(&raw[1..]).unwrap_or(raw)
                        }
                        Span::Term(raw, _) => {
                            Term::read(raw, options).map_or(raw, |term| term.label)
                        }
                        _ => span.text(),
                    };
                    text.push_str(label);
                }
                events = &events[count..];
                continue;
            }
            Event::Code(code) | Event::InlineMath(code) | Event::DisplayMath(code) => {
                text.push_str(code)
            }
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            _ => {}
        }
        events = tail;
    }
    text.trim().to_owned()
}

pub(crate) struct Anchors {
    policy: HeadingIds,
    pub(crate) used: HashSet<String>,
    pub(crate) explicit: HashSet<String>,
    suffix: HashMap<String, usize>,
}

impl Anchors {
    pub(crate) fn new(
        events: &[SpannedEvent<'_>],
        source: &str,
        normalized: &crate::myst::Normalized<'_>,
        policy: HeadingIds,
    ) -> Self {
        let explicit = events
            .iter()
            .filter_map(|(event, _)| match event {
                Event::Start(Tag::Heading { id: Some(id), .. }) if valid_id(id) => {
                    Some(id.to_string())
                }
                _ => None,
            })
            .chain((0..events.len()).filter_map(|index| {
                local_links::heading_label(&events[index..], source).map(str::to_owned)
            }))
            .chain(
                events
                    .iter()
                    .enumerate()
                    .filter_map(|(index, (event, range))| {
                        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event
                        else {
                            return None;
                        };
                        if !normalized.is_generated_fence(range.start)
                            || !matches!(info.as_ref(), crate::myst::FIGURE | crate::myst::MATH)
                        {
                            return None;
                        }
                        let mut source = String::new();
                        for (event, _) in &events[index + 1..] {
                            match event {
                                Event::Text(text) => source.push_str(text),
                                Event::End(TagEnd::CodeBlock) => break,
                                _ => {}
                            }
                        }
                        crate::myst::Options::read(&source).label.map(str::to_owned)
                    }),
            )
            .collect();
        Self {
            policy,
            used: HashSet::new(),
            explicit,
            suffix: HashMap::new(),
        }
    }

    pub(crate) fn next(&mut self, id: Option<&str>, text: &str) -> String {
        if let Some(id) = id.filter(|id| valid_id(id))
            && self.used.insert(id.to_owned())
        {
            return id.to_owned();
        }
        let base = id
            .filter(|id| valid_id(id))
            .map_or_else(|| slug(text, self.policy), str::to_owned);
        if !self.explicit.contains(&base) && self.used.insert(base.clone()) {
            return base;
        }
        let count = self
            .suffix
            .entry(base.clone())
            .or_insert(match self.policy {
                HeadingIds::Sites => 1,
                HeadingIds::Docs => 0,
            });
        loop {
            *count += 1;
            let candidate = format!("{base}-{count}");
            if !self.explicit.contains(&candidate) && self.used.insert(candidate.clone()) {
                return candidate;
            }
        }
    }
}

fn reserved_id(id: &str) -> bool {
    id.starts_with(NOTE_PREFIX) || id.starts_with(REFERENCE_PREFIX)
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !reserved_id(id)
        && id
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | ':' | '.'))
}

fn slug(text: &str, policy: HeadingIds) -> String {
    let mut id = match policy {
        HeadingIds::Sites => sites_slug(text),
        HeadingIds::Docs => docs_slug(text),
    };
    // Mark always publishes a usable target, even for punctuation-only headings.
    if id.is_empty() {
        id.push_str("section");
    }
    if reserved_id(&id) {
        id.insert_str(0, "section-");
    }
    id
}

fn docs_slug(text: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;

    let mut id = String::new();
    for cluster in text.to_lowercase().graphemes(true) {
        match cluster.chars().next() {
            Some(' ' | '-') => id.push('-'),
            Some(c) if c.is_alphanumeric() || c == '_' => id.push_str(cluster),
            _ => {}
        }
    }
    id
}

fn sites_slug(text: &str) -> String {
    let mut slug = String::new();
    for ch in text.chars().flat_map(char::to_lowercase) {
        if ch == '-' || ch.is_whitespace() {
            if !slug.is_empty() && !slug.ends_with('-') {
                slug.push('-');
            }
        } else if matches!(ch, 'a'..='z' | '0'..='9' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff66}'..='\u{ff9f}')
        {
            slug.push(ch);
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

struct Callout<'a> {
    kind: String,
    tone: &'static str,
    title: &'a str,
    fold: Option<bool>,
}

impl<'a> Callout<'a> {
    fn parse(line: &'a str, definitions: Option<&'a serde_json::Value>) -> Option<Self> {
        let data = line
            .trim_start()
            .strip_prefix('>')?
            .trim_start()
            .strip_prefix("[!")?;
        let (kind, rest) = data.split_once(']')?;
        if !kind.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || !kind
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
        {
            return None;
        }
        let (fold, rest) = if let Some(title) = rest.strip_prefix('+') {
            (Some(true), title)
        } else if let Some(title) = rest.strip_prefix('-') {
            (Some(false), title)
        } else {
            (None, rest)
        };
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let kind_lower = kind.to_ascii_lowercase();
        let rule = definitions.and_then(|rules| rules.get(&kind_lower));
        let tone_override = rule
            .and_then(|rule| rule.get("tone"))
            .and_then(serde_json::Value::as_str);
        let tone = match tone_override
            .unwrap_or(&kind_lower)
            .to_ascii_lowercase()
            .as_str()
        {
            "tip" | "hint" => "tip",
            "important" => "important",
            "warning" | "attention" => "warning",
            "caution" => "caution",
            _ => "note",
        };
        let title = if rest.trim().is_empty() {
            rule.and_then(|rule| rule.get("title"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or(kind)
        } else {
            rest.trim()
        };
        Some(Self {
            kind: kind_lower,
            tone,
            title,
            fold,
        })
    }

    fn html(&self) -> (String, &'static str) {
        let attrs = format!(
            "class=\"callout callout-{}\" data-callout=\"{}\"",
            self.tone, self.kind
        );
        let title = escape(self.title);
        if let Some(open) = self.fold {
            let open = if open { " open" } else { "" };
            (
                format!("<details {attrs}{open}>\n<summary>{title}</summary>\n"),
                "</details>\n",
            )
        } else {
            (
                format!("<aside {attrs}>\n<p class=\"callout-title\">{title}</p>\n"),
                "</aside>\n",
            )
        }
    }
}

fn callout_title(events: &[SpannedEvent<'_>], line_end: usize) -> Option<(usize, bool)> {
    let (Event::Start(Tag::Paragraph), paragraph) = events.first()? else {
        return None;
    };
    if paragraph.start >= line_end {
        return None;
    }
    for (index, (event, span)) in events.iter().enumerate().skip(1) {
        match event {
            Event::SoftBreak | Event::HardBreak if span.start <= line_end => {
                return Some((index + 1, true));
            }
            Event::End(TagEnd::Paragraph) if span.end <= line_end + 2 => {
                return Some((index + 1, false));
            }
            _ if span.end > line_end => return None,
            _ => {}
        }
    }
    None
}

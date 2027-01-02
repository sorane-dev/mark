// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure-Rust Typst (`.typ`) document export reusing the unified soraneMark IR.

use std::collections::{BTreeMap, HashSet};

use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};
use serde::{Deserialize, Serialize};

use crate::{
    FenceBlock, FenceInline, FenceTableCell, Metadata, MetadataError, RenderOptions,
    inline::{Span, SpannedEvent, TextRun},
    ir::{PreparedDocument, PreparedOutcome, PreparedSource},
    myst::{FIGURE, LayoutMarkerKind, LayoutStructure, MATH},
    util::has_japanese,
};

use crate::util::default_true;

mod helpers;

use helpers::*;

/// Options controlling [`export_typst`].
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct TypstExportOptions {
    /// Emit `#set document`, `#set page`, `#set text`, and helper `#let` macros.
    #[serde(default = "default_true")]
    pub include_preamble: bool,
    /// Typst paper size identifier (e.g. `"a4"`, `"jis-b5"`, `"us-letter"`).
    pub paper: Option<String>,
    /// Typst page margin expression (e.g. `"20mm"`, `"(x: 16mm, y: 18mm)"`).
    pub margin: Option<String>,
    /// Optional primary font family passed to `#set text(font: ...)`.
    pub font: Option<String>,
    /// Optional heading numbering pattern (e.g. `"1.1"`).
    pub heading_numbering: Option<String>,
    /// Emit a centered title block from front matter metadata when present.
    #[serde(default = "default_true")]
    pub include_title_block: bool,
}

impl Default for TypstExportOptions {
    fn default() -> Self {
        Self {
            include_preamble: true,
            paper: None,
            margin: None,
            font: None,
            heading_numbering: None,
            include_title_block: true,
        }
    }
}

/// Export a soraneMark source document to a pure-Rust Typst (`.typ`) source string.
///
/// This exporter requires no optional features and invokes no external Typst compiler.
pub fn export_typst(
    source: &str,
    options: &RenderOptions,
    typst_options: &TypstExportOptions,
) -> Result<String, MetadataError> {
    let prepared = PreparedSource::prepare(source, options)?;
    let normalized = prepared.normalize();
    let doc = match PreparedDocument::build(
        &normalized,
        prepared.metadata.as_ref(),
        &prepared.review,
        options,
        false,
        |_| None,
    ) {
        PreparedOutcome::Ready(doc) => doc,
        PreparedOutcome::ReviewSourceFallback { .. } => {
            let mut out = String::new();
            if typst_options.include_preamble {
                write_preamble(&mut out, prepared.metadata.as_ref(), source, typst_options);
            }
            out.push_str(&escape_typst_text(prepared.body.text.as_ref()));
            if !out.ends_with('\n') {
                out.push('\n');
            }
            return Ok(out);
        }
    };

    let mut out = String::new();
    if typst_options.include_preamble {
        write_preamble(&mut out, prepared.metadata.as_ref(), source, typst_options);
    }

    if typst_options.include_title_block
        && let Some(meta) = prepared.metadata.as_ref()
        && let Some(title) = meta_str(meta, "title")
    {
        write_title_block(&mut out, title, meta);
    }

    let (body_events, footnotes) = partition_footnotes(&doc.events);
    let heading_ids = collect_heading_ids(&doc);
    let index_entries = collect_index_entries(&body_events, normalized.text());
    let japanese = doc.crossrefs.japanese;

    let mut emitter = TypstEmitter {
        source: normalized.text(),
        normalized: &normalized,
        footnotes,
        heading_ids,
        heading_cursor: 0,
        active_footnotes: HashSet::new(),
        index_entries,
        japanese,
        list_stack: Vec::new(),
        out,
    };
    emitter.emit_slice(&body_events, false);
    if !emitter.out.is_empty() && !emitter.out.ends_with('\n') {
        emitter.out.push('\n');
    }
    Ok(emitter.out)
}

#[derive(Clone, Copy)]
enum ListKind {
    Unordered,
    Ordered,
}

struct TypstEmitter<'a, 'n, 'src> {
    source: &'a str,
    normalized: &'n crate::ir::NormalizedSource<'n, 'src>,
    footnotes: BTreeMap<String, Vec<SpannedEvent<'a>>>,
    heading_ids: Vec<String>,
    heading_cursor: usize,
    active_footnotes: HashSet<String>,
    index_entries: Vec<TypstIndexEntry>,
    japanese: bool,
    list_stack: Vec<ListKind>,
    out: String,
}

impl<'a> TypstEmitter<'a, '_, '_> {
    fn ensure_blank_line(&mut self) {
        if self.out.is_empty() {
            return;
        }
        if self.out.ends_with("\n\n") {
            return;
        }
        if self.out.ends_with('\n') {
            self.out.push('\n');
        } else {
            self.out.push_str("\n\n");
        }
    }

    fn emit_slice(&mut self, events: &[SpannedEvent<'a>], inline_only: bool) {
        let mut i = 0;
        while i < events.len() {
            let (event, range) = &events[i];
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    let end = find_matching_end(events, i);
                    let lvl = (*level as usize).clamp(1, 6);
                    let id = self.heading_ids.get(self.heading_cursor).cloned();
                    self.heading_cursor += 1;
                    self.ensure_blank_line();
                    for _ in 0..lvl {
                        self.out.push('=');
                    }
                    self.out.push(' ');
                    self.emit_slice(&events[i + 1..end], true);
                    if let Some(id) = id
                        && let Some(label) = sanitize_typst_label(&id)
                    {
                        self.out.push_str(&format!(" <{label}>"));
                    }
                    self.out.push_str("\n\n");
                    i = end + 1;
                }
                Event::Start(Tag::Paragraph) => {
                    let end = find_matching_end(events, i);
                    if is_toc_paragraph(&events[i + 1..end]) {
                        self.ensure_blank_line();
                        self.out.push_str("#outline()\n\n");
                        i = end + 1;
                        continue;
                    }
                    if !inline_only && self.list_stack.is_empty() {
                        self.ensure_blank_line();
                    }
                    self.emit_slice(&events[i + 1..end], true);
                    if !inline_only {
                        if self.list_stack.is_empty() {
                            self.out.push_str("\n\n");
                        } else {
                            self.out.push('\n');
                        }
                    }
                    i = end + 1;
                }
                Event::Start(Tag::BlockQuote(kind)) => {
                    let end = find_matching_end(events, i);
                    self.ensure_blank_line();
                    let detected_kind = kind.map(|k| format!("{k:?}").to_ascii_uppercase());
                    let inner_slice = &events[i + 1..end];
                    let inner_raw = self.emit_slice_to_string(inner_slice, false);
                    let inner = inner_raw.trim();
                    if let Some(kind_name) = detected_kind {
                        self.out.push_str(&format!(
                            "#sorane-callout(\"{}\")[\n{}\n]\n\n",
                            escape_typst_string(&kind_name),
                            inner
                        ));
                    } else {
                        self.out
                            .push_str(&format!("#quote(block: true)[\n{}\n]\n\n", inner));
                    }
                    i = end + 1;
                }
                Event::Start(Tag::List(first)) => {
                    let end = find_matching_end(events, i);
                    if self.list_stack.is_empty() {
                        self.ensure_blank_line();
                    } else if !self.out.ends_with('\n') {
                        self.out.push('\n');
                    }
                    let kind = if first.is_some() {
                        ListKind::Ordered
                    } else {
                        ListKind::Unordered
                    };
                    self.list_stack.push(kind);
                    self.emit_slice(&events[i + 1..end], false);
                    self.list_stack.pop();
                    if self.list_stack.is_empty() {
                        self.out.push('\n');
                    }
                    i = end + 1;
                }
                Event::Start(Tag::Item) => {
                    let end = find_matching_end(events, i);
                    let indent = "  ".repeat(self.list_stack.len().saturating_sub(1));
                    let marker = match self.list_stack.last().copied() {
                        Some(ListKind::Ordered) => "+ ",
                        _ => "- ",
                    };
                    self.out.push_str(&indent);
                    self.out.push_str(marker);
                    self.emit_slice(&events[i + 1..end], false);
                    if !self.out.ends_with('\n') {
                        self.out.push('\n');
                    }
                    i = end + 1;
                }
                Event::TaskListMarker(checked) => {
                    self.out.push_str(if *checked { "[x] " } else { "[ ] " });
                    i += 1;
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    let end = find_matching_end(events, i);
                    let info = match kind {
                        CodeBlockKind::Fenced(info) => info.as_ref(),
                        CodeBlockKind::Indented => "",
                    };
                    let lang = info.split_whitespace().next().unwrap_or("");
                    let mut body = String::new();
                    for (ev, _) in &events[i + 1..end] {
                        if let Event::Text(t) = ev {
                            body.push_str(t);
                        }
                    }
                    self.ensure_blank_line();
                    if lang == MATH {
                        self.out.push_str("$ ");
                        self.out.push_str(body.trim());
                        self.out.push_str(" $\n\n");
                    } else if lang == FIGURE
                        && self.normalized.normalized.is_generated_fence(range.start)
                    {
                        let opts = crate::myst::Options::read(&body);
                        let src = opts.src.unwrap_or("");
                        let caption = opts.body.trim();
                        if caption.is_empty() {
                            self.out.push_str(&format!(
                                "#figure(image(\"{}\"))",
                                escape_typst_string(src)
                            ));
                        } else {
                            self.out.push_str(&format!(
                                "#figure(image(\"{}\"), caption: [{}])",
                                escape_typst_string(src),
                                escape_typst_text(caption)
                            ));
                        }
                        if let Some(lbl) = opts.label.and_then(sanitize_typst_label) {
                            self.out.push_str(&format!(" <{lbl}>"));
                        }
                        self.out.push_str("\n\n");
                    } else if !info.is_empty()
                        && crate::fence_capabilities(info).is_some_and(|cap| {
                            matches!(
                                cap.canonical.as_ref(),
                                "algorithm"
                                    | "error-codes"
                                    | "limits"
                                    | "compat-matrix"
                                    | "glyph-table"
                            )
                        })
                        && let Some(Ok(doc)) = crate::render_fence_blocks(&body, info)
                        && !doc.blocks.is_empty()
                    {
                        self.emit_fence_blocks(&doc.blocks);
                    } else {
                        let fence = code_fence(&body);
                        self.out.push_str(&fence);
                        if !lang.is_empty() && !lang.starts_with("sorane-myst-") {
                            self.out.push_str(lang);
                        }
                        self.out.push('\n');
                        self.out.push_str(&body);
                        if !body.ends_with('\n') {
                            self.out.push('\n');
                        }
                        self.out.push_str(&fence);
                        self.out.push_str("\n\n");
                    }
                    i = end + 1;
                }
                Event::Start(Tag::Table(_)) => {
                    let end = find_matching_end(events, i);
                    self.ensure_blank_line();
                    self.emit_table(&events[i + 1..end]);
                    self.out.push_str("\n\n");
                    i = end + 1;
                }
                Event::Start(Tag::Strong) => {
                    let end = find_matching_end(events, i);
                    self.out.push('*');
                    self.emit_slice(&events[i + 1..end], true);
                    self.out.push('*');
                    i = end + 1;
                }
                Event::Start(Tag::Emphasis) => {
                    let end = find_matching_end(events, i);
                    self.out.push('_');
                    self.emit_slice(&events[i + 1..end], true);
                    self.out.push('_');
                    i = end + 1;
                }
                Event::Start(Tag::Strikethrough) => {
                    let end = find_matching_end(events, i);
                    self.out.push_str("#strike[");
                    self.emit_slice(&events[i + 1..end], true);
                    self.out.push(']');
                    i = end + 1;
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    let end = find_matching_end(events, i);
                    if let Some(frag) = dest_url.strip_prefix('#')
                        && let Some(label) = sanitize_typst_label(frag)
                    {
                        let link_raw = self.emit_slice_to_string(&events[i + 1..end], true);
                        let link_text = link_raw.trim();
                        if link_text.is_empty() {
                            self.out.push_str(&format!("@{label}"));
                        } else {
                            self.out.push_str(&format!("#link(<{label}>)[{link_text}]"));
                        }
                    } else {
                        self.out
                            .push_str(&format!("#link(\"{}\")[", escape_typst_string(dest_url)));
                        self.emit_slice(&events[i + 1..end], true);
                        self.out.push(']');
                    }
                    i = end + 1;
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    let end = find_matching_end(events, i);
                    let alt = plain_text(&events[i + 1..end]);
                    if alt.trim().is_empty() {
                        self.out
                            .push_str(&format!("#image(\"{}\")", escape_typst_string(dest_url)));
                    } else {
                        self.out.push_str(&format!(
                            "#image(\"{}\", alt: \"{}\")",
                            escape_typst_string(dest_url),
                            escape_typst_string(alt.trim())
                        ));
                    }
                    i = end + 1;
                }
                Event::Start(Tag::Superscript) => {
                    let end = find_matching_end(events, i);
                    self.out.push_str("#super[");
                    self.emit_slice(&events[i + 1..end], true);
                    self.out.push(']');
                    i = end + 1;
                }
                Event::Start(Tag::Subscript) => {
                    let end = find_matching_end(events, i);
                    self.out.push_str("#sub[");
                    self.emit_slice(&events[i + 1..end], true);
                    self.out.push(']');
                    i = end + 1;
                }
                Event::Code(code) => {
                    let ticks = inline_code_ticks(code);
                    self.out.push_str(&ticks);
                    self.out.push_str(code);
                    self.out.push_str(&ticks);
                    i += 1;
                }
                Event::InlineMath(math) => {
                    self.out.push('$');
                    self.out.push_str(math);
                    self.out.push('$');
                    i += 1;
                }
                Event::DisplayMath(math) => {
                    self.ensure_blank_line();
                    self.out.push_str("$ ");
                    self.out.push_str(math.trim());
                    self.out.push_str(" $\n\n");
                    i += 1;
                }
                Event::FootnoteReference(label) => {
                    let key = label.as_ref();
                    let body = if let Some(def) = self.footnotes.get(key).cloned()
                        && self.active_footnotes.insert(key.to_owned())
                    {
                        let rendered_raw = self.emit_slice_to_string(&def, true);
                        let rendered = rendered_raw.trim().to_owned();
                        self.active_footnotes.remove(key);
                        rendered
                    } else {
                        escape_typst_text(key)
                    };
                    if crate::notes::is_sidenote_label(key) {
                        self.out.push_str(&format!("#sorane-sidenote[{body}]"));
                    } else if let Some(stream) = crate::notes::footnote_stream_for_label(key) {
                        self.out.push_str(&format!(
                            "#sorane-footnote-stream(\"{}\")[{body}]",
                            escape_typst_string(&stream)
                        ));
                    } else {
                        self.out.push_str(&format!("#footnote[{body}]"));
                    }
                    i += 1;
                }
                Event::Rule => {
                    self.ensure_blank_line();
                    self.out.push_str("#line(length: 100%)\n\n");
                    i += 1;
                }
                Event::SoftBreak => {
                    self.out.push('\n');
                    i += 1;
                }
                Event::HardBreak => {
                    self.out.push_str(" \\\n");
                    i += 1;
                }
                Event::Html(html) | Event::InlineHtml(html) => {
                    if html.contains("<!--sorane-layout-->")
                        && let Some(marker) = self.normalized.normalized.layout_marker(range.start)
                        && let LayoutMarkerKind::Html {
                            html: tag,
                            structure,
                        } = &marker.kind
                    {
                        match structure {
                            LayoutStructure::OpenContainer { kind, attrs } => {
                                self.emit_break_from_tag(tag);
                                if let Some(close_idx) =
                                    self.find_matching_container_close(events, i + 1)
                                {
                                    self.emit_container(
                                        kind,
                                        attrs,
                                        marker.plain_label.as_deref(),
                                        &events[i + 1..close_idx],
                                    );
                                    i = close_idx + 1;
                                    continue;
                                }
                            }
                            LayoutStructure::CloseContainer => {}
                            LayoutStructure::LeafHtml => {
                                let trimmed = tag.trim();
                                if let Some(inner) = trimmed
                                    .strip_prefix("<!--sorane-auto-list:")
                                    .and_then(|s| s.strip_suffix("-->"))
                                {
                                    let (list_kind, custom_title) =
                                        inner.split_once(':').unwrap_or((inner, ""));
                                    self.emit_auto_list(list_kind, custom_title.trim());
                                } else {
                                    self.emit_break_from_tag(tag);
                                }
                            }
                            _ => {
                                self.emit_break_from_tag(tag);
                            }
                        }
                    }
                    i += 1;
                }
                Event::Text(_) => {
                    let (run, consumed) = TextRun::read(&events[i..], self.source);
                    for span in run.spans() {
                        match span {
                            Span::Text(t) => self.out.push_str(&escape_typst_text(t)),
                            Span::Ruby(base, rt, _) => {
                                self.out.push_str(&format!(
                                    "#sorane-ruby(\"{}\", \"{}\")",
                                    escape_typst_string(base),
                                    escape_typst_string(rt)
                                ));
                            }
                            Span::Japanese("sorane-emphasis", t) => {
                                self.out
                                    .push_str(&format!("#sorane-em[{}]", escape_typst_text(t)));
                            }
                            Span::Japanese(_, t) => {
                                self.out
                                    .push_str(&format!("#box[{}]", escape_typst_text(t)));
                            }
                            Span::Attrs(t, _) => {
                                self.out.push_str(&escape_typst_text(t));
                            }
                            Span::Styled("mark", t) => {
                                self.out
                                    .push_str(&format!("#highlight[{}]", escape_typst_text(t)));
                            }
                            Span::Styled("u", t) => {
                                self.out
                                    .push_str(&format!("#underline[{}]", escape_typst_text(t)));
                            }
                            Span::Styled("sup", t) => {
                                self.out
                                    .push_str(&format!("#super[{}]", escape_typst_text(t)));
                            }
                            Span::Styled("sub", t) => {
                                self.out
                                    .push_str(&format!("#sub[{}]", escape_typst_text(t)));
                            }
                            Span::Styled(_, t) => self.out.push_str(&escape_typst_text(t)),
                            Span::CrossRef(raw, _) => {
                                let label = raw.trim_start_matches('@').replace(':', "-");
                                if let Some(clean) = sanitize_typst_label(&label) {
                                    self.out.push_str(&format!("@{clean}"));
                                } else {
                                    self.out.push_str(&escape_typst_text(raw));
                                }
                            }
                            Span::Citation(raw, _) => {
                                let inner = raw.trim_start_matches('[').trim_end_matches(']');
                                let cites: Vec<String> = inner
                                    .split(';')
                                    .filter_map(|part| {
                                        let key = part
                                            .trim()
                                            .strip_prefix('@')?
                                            .split(',')
                                            .next()?
                                            .trim();
                                        sanitize_typst_label(key).map(|l| format!("@{l}"))
                                    })
                                    .collect();
                                if cites.is_empty() {
                                    self.out.push_str(&escape_typst_text(raw));
                                } else {
                                    self.out.push_str(&cites.join(" "));
                                }
                            }
                            Span::NarrativeCitation(raw)
                            | Span::Term(raw, _)
                            | Span::EntityRef(raw, _) => {
                                self.out.push_str(&escape_typst_text(raw));
                            }
                            Span::IndexTerm(text, attrs) => {
                                let (term, sub, sort) =
                                    crate::inline::parse_index_term_attrs(text, attrs);
                                let mut args = vec![format!("\"{}\"", escape_typst_string(&term))];
                                if let Some(sub) = sub {
                                    args.push(format!("sub: \"{}\"", escape_typst_string(&sub)));
                                }
                                if let Some(sort) = sort {
                                    args.push(format!("sort: \"{}\"", escape_typst_string(&sort)));
                                }
                                self.out.push_str(&format!(
                                    "#sorane-index({})[{}]",
                                    args.join(", "),
                                    escape_typst_text(text)
                                ));
                            }
                            Span::Sidenote(text) => {
                                self.out.push_str("#sorane-sidenote[");
                                self.out.push_str(&escape_typst_text(text));
                                self.out.push(']');
                            }
                        }
                    }
                    i += consumed.max(1);
                }
                Event::Start(_) | Event::End(_) => {
                    i += 1;
                }
            }
        }
    }

    fn emit_break_from_tag(&mut self, tag: &str) {
        if tag.contains("sorane-pagebreak-right") || tag.contains("sorane-section-break-odd-page") {
            self.ensure_blank_line();
            self.out.push_str("#pagebreak(to: \"odd\")\n\n");
        } else if tag.contains("sorane-pagebreak-left")
            || tag.contains("sorane-section-break-even-page")
        {
            self.ensure_blank_line();
            self.out.push_str("#pagebreak(to: \"even\")\n\n");
        } else if tag.contains("sorane-pagebreak") || tag.contains("sorane-section-break-next-page")
        {
            self.ensure_blank_line();
            self.out.push_str("#pagebreak()\n\n");
        } else if tag.contains("sorane-columnbreak")
            || tag.contains("sorane-section-break-next-column")
        {
            self.ensure_blank_line();
            self.out.push_str("#colbreak()\n\n");
        }
    }

    fn find_matching_container_close(
        &self,
        events: &[SpannedEvent<'a>],
        start: usize,
    ) -> Option<usize> {
        let mut depth = 1usize;
        for (idx, (ev, range)) in events.iter().enumerate().skip(start) {
            if let Event::Html(raw) | Event::InlineHtml(raw) = ev
                && raw.contains("<!--sorane-layout-->")
                && let Some(marker) = self.normalized.normalized.layout_marker(range.start)
                && let LayoutMarkerKind::Html { structure, .. } = &marker.kind
            {
                match structure {
                    LayoutStructure::OpenContainer { .. } => depth += 1,
                    LayoutStructure::CloseContainer => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(idx);
                        }
                    }
                    _ => {}
                }
            }
        }
        None
    }

    fn emit_container(
        &mut self,
        kind: &str,
        attrs: &BTreeMap<String, String>,
        _plain_label: Option<&str>,
        inner_events: &[SpannedEvent<'a>],
    ) {
        let inner_raw = self.emit_slice_to_string(inner_events, false);
        let inner = inner_raw.trim();

        match kind {
            "callout" => {
                self.ensure_blank_line();
                let kind_name = attrs
                    .get("kind")
                    .map(String::as_str)
                    .unwrap_or("note")
                    .to_ascii_uppercase();
                self.out.push_str(&format!(
                    "#sorane-callout(\"{}\")[\n{}\n]\n\n",
                    escape_typst_string(&kind_name),
                    inner
                ));
            }
            "normative" => {
                self.ensure_blank_line();
                self.write_sorane_box(
                    "Normative",
                    attrs.get("title").map(String::as_str),
                    None,
                    inner,
                );
            }
            "informative" => {
                self.ensure_blank_line();
                let title = attrs.get("title").map(String::as_str);
                let body = if title.is_none() {
                    if inner.is_empty() {
                        "_This section is non-normative._".to_owned()
                    } else {
                        format!("_This section is non-normative._\n\n{inner}")
                    }
                } else {
                    inner.to_owned()
                };
                self.write_sorane_box("Non-Normative", title, None, &body);
            }
            "requirement" => {
                self.ensure_blank_line();
                let id = attrs
                    .get("sorane-req-id")
                    .map(String::as_str)
                    .unwrap_or("REQ");
                let level = attrs
                    .get("sorane-req-level")
                    .map(String::as_str)
                    .unwrap_or("MUST");
                let badge = format!("Requirement {id} ({level})");
                let title = attrs.get("sorane-req-title").map(String::as_str);
                let anchor = attrs.get("sorane-req-anchor").map(String::as_str);
                let mut meta = Vec::new();
                for (key, label) in [
                    ("sorane-req-status", "status"),
                    ("sorane-req-component", "component"),
                    ("sorane-req-profile", "profile"),
                    ("sorane-req-since", "since"),
                    ("sorane-req-deprecated", "deprecated"),
                    ("sorane-req-removed", "removed"),
                    ("sorane-req-basis", "basis"),
                    ("sorane-req-verify", "verify"),
                ] {
                    if let Some(val) = attrs.get(key).filter(|v| !v.is_empty()) {
                        meta.push(format!("{label}: {}", escape_typst_text(val)));
                    }
                }
                let body = if meta.is_empty() {
                    inner.to_owned()
                } else if inner.is_empty() {
                    format!("_{}_", meta.join(" · "))
                } else {
                    format!("_{}_\n\n{inner}", meta.join(" · "))
                };
                self.write_sorane_box(&badge, title, anchor, &body);
            }
            "example" => {
                self.ensure_blank_line();
                let id = attrs.get("id").map(String::as_str).unwrap_or("example");
                let badge = format!("Example {id}");
                let title = attrs.get("title").map(String::as_str);
                let anchor = attrs.get("anchor").map(String::as_str);
                self.write_sorane_box(&badge, title, anchor, inner);
            }
            "issue" => {
                self.ensure_blank_line();
                let id = attrs.get("id").map(String::as_str).unwrap_or("ISSUE");
                let status = attrs.get("status").map(String::as_str).unwrap_or("open");
                let badge = format!("Issue {id} ({status})");
                let title = attrs.get("title").map(String::as_str);
                let anchor = attrs.get("anchor").map(String::as_str);
                let body = if let Some(owner) = attrs.get("owner").filter(|v| !v.is_empty()) {
                    let prefix = format!("_Owner: {}_", escape_typst_text(owner));
                    if inner.is_empty() {
                        prefix
                    } else {
                        format!("{prefix}\n\n{inner}")
                    }
                } else {
                    inner.to_owned()
                };
                self.write_sorane_box(&badge, title, anchor, &body);
            }
            "algorithm" => {
                self.ensure_blank_line();
                let id = attrs.get("id").map(String::as_str).unwrap_or("algorithm");
                let badge = format!("Algorithm {id}");
                let title = attrs.get("title").map(String::as_str);
                let anchor = attrs.get("anchor").map(String::as_str);
                let mut sig_lines = Vec::new();
                if let Some(inputs) = attrs.get("inputs").filter(|v| !v.is_empty()) {
                    sig_lines.push(format!("*Inputs*: {}", escape_typst_text(inputs)));
                }
                if let Some(outputs) = attrs.get("outputs").filter(|v| !v.is_empty()) {
                    sig_lines.push(format!("*Outputs*: {}", escape_typst_text(outputs)));
                }
                if let Some(inv) = attrs.get("invariants").filter(|v| !v.is_empty()) {
                    sig_lines.push(format!("*Invariants*: {}", escape_typst_text(inv)));
                }
                let body = if sig_lines.is_empty() {
                    inner.to_owned()
                } else if inner.is_empty() {
                    sig_lines.join(" \\\n")
                } else {
                    format!("{}\n\n{inner}", sig_lines.join(" \\\n"))
                };
                self.write_sorane_box(&badge, title, anchor, &body);
            }
            "sidenote" => {
                self.ensure_blank_line();
                let body = if let Some(title) = attrs.get("title").filter(|v| !v.is_empty()) {
                    if inner.is_empty() {
                        format!("*{}*", escape_typst_text(title))
                    } else {
                        format!("*{}*: {inner}", escape_typst_text(title))
                    }
                } else {
                    inner.to_owned()
                };
                self.out.push_str(&format!("#sorane-sidenote[{body}]\n\n"));
            }
            _ => {
                if !inner.is_empty() {
                    self.ensure_blank_line();
                    self.out.push_str(inner);
                    self.out.push_str("\n\n");
                }
            }
        }
    }

    fn write_sorane_box(
        &mut self,
        badge: &str,
        title: Option<&str>,
        anchor: Option<&str>,
        body: &str,
    ) {
        self.out
            .push_str(&format!("#sorane-box(\"{}\"", escape_typst_string(badge)));
        if let Some(title) = title.filter(|t| !t.trim().is_empty()) {
            self.out.push_str(&format!(
                ", title: \"{}\"",
                escape_typst_string(title.trim())
            ));
        }
        self.out.push_str(")[\n");
        self.out.push_str(body);
        self.out.push_str("\n]");
        if let Some(anchor) = anchor.and_then(sanitize_typst_label) {
            self.out.push_str(&format!(" <{anchor}>"));
        }
        self.out.push_str("\n\n");
    }

    fn emit_auto_list(&mut self, kind: &str, custom_title: &str) {
        self.ensure_blank_line();
        let ja = self.japanese;
        let heading = |default_en: &str, default_ja: &str| -> String {
            let trimmed = unescape_html_basic(custom_title);
            if trimmed.trim().is_empty() {
                if ja {
                    default_ja.to_owned()
                } else {
                    default_en.to_owned()
                }
            } else {
                trimmed.trim().to_owned()
            }
        };
        match kind {
            "figures" => {
                let title = heading("List of Figures", "図一覧");
                self.out.push_str(&format!(
                    "#outline(title: [{}], target: figure.where(kind: image))\n\n",
                    escape_typst_text(&title)
                ));
            }
            "tables" => {
                let title = heading("List of Tables", "表一覧");
                self.out.push_str(&format!(
                    "#outline(title: [{}], target: figure.where(kind: table))\n\n",
                    escape_typst_text(&title)
                ));
            }
            "requirements" => {
                let title = heading("List of Requirements", "要件一覧");
                self.out
                    .push_str(&format!("== {}\n\n", escape_typst_text(&title)));
                let reqs = &self.normalized.normalized.requirements;
                if reqs.is_empty() {
                    self.out.push_str(if ja {
                        "_要件は定義されていません。_\n\n"
                    } else {
                        "_No requirements defined._\n\n"
                    });
                } else {
                    self.out.push_str(
                        "#table(\n  columns: 6,\n  [*ID*], [*Level*], [*Title*], [*Status*], [*Profile*], [*Since*],\n",
                    );
                    for req in reqs {
                        let anchor =
                            crate::analysis::spec_extract::entity_anchor_id("requirement", &req.id);
                        let id_cell = if let Some(lbl) = sanitize_typst_label(&anchor) {
                            format!("#link(<{lbl}>)[`{}`]", req.id)
                        } else {
                            format!("`{}`", req.id)
                        };
                        self.out.push_str(&format!(
                            "  [{id_cell}], [{}], [{}], [{}], [{}], [{}],\n",
                            escape_typst_text(&req.level),
                            escape_typst_text(req.title.as_deref().unwrap_or("")),
                            escape_typst_text(req.status.as_deref().unwrap_or("")),
                            escape_typst_text(req.profile.as_deref().unwrap_or("")),
                            escape_typst_text(req.since.as_deref().unwrap_or("")),
                        ));
                    }
                    self.out.push_str(")\n\n");
                }
            }
            "issues" => {
                let title = heading("List of Issues", "未解決課題一覧");
                self.out
                    .push_str(&format!("== {}\n\n", escape_typst_text(&title)));
                let issues = &self.normalized.normalized.issues;
                if issues.is_empty() {
                    self.out.push_str(if ja {
                        "_課題はありません。_\n\n"
                    } else {
                        "_No issues recorded._\n\n"
                    });
                } else {
                    self.out.push_str(
                        "#table(\n  columns: 4,\n  [*ID*], [*Status*], [*Owner*], [*Title*],\n",
                    );
                    for issue in issues {
                        let anchor =
                            crate::analysis::spec_extract::entity_anchor_id("issue", &issue.id);
                        let id_cell = if let Some(lbl) = sanitize_typst_label(&anchor) {
                            format!("#link(<{lbl}>)[`{}`]", issue.id)
                        } else {
                            format!("`{}`", issue.id)
                        };
                        self.out.push_str(&format!(
                            "  [{id_cell}], [{}], [{}], [{}],\n",
                            escape_typst_text(&issue.status),
                            escape_typst_text(issue.owner.as_deref().unwrap_or("")),
                            escape_typst_text(issue.title.as_deref().unwrap_or("")),
                        ));
                    }
                    self.out.push_str(")\n\n");
                }
            }
            "index" => {
                let title = heading("Index", "索引");
                self.out
                    .push_str(&format!("== {}\n\n", escape_typst_text(&title)));
                if self.index_entries.is_empty() {
                    self.out.push_str(if ja {
                        "_索引語はありません。_\n\n"
                    } else {
                        "_No index entries._\n\n"
                    });
                } else {
                    let mut grouped: BTreeMap<(String, String), BTreeMap<String, usize>> =
                        BTreeMap::new();
                    for entry in &self.index_entries {
                        let sort_key = entry.sort.as_deref().unwrap_or(&entry.term).to_lowercase();
                        let subs = grouped.entry((sort_key, entry.term.clone())).or_default();
                        if let Some(ref sub) = entry.sub {
                            *subs.entry(sub.clone()).or_insert(0) += 1;
                        }
                    }
                    for ((_, term), subs) in grouped {
                        self.out
                            .push_str(&format!("- {}\n", escape_typst_text(&term)));
                        for (sub, _) in subs {
                            self.out
                                .push_str(&format!("  - {}\n", escape_typst_text(&sub)));
                        }
                    }
                    self.out.push('\n');
                }
            }
            _ => {}
        }
    }

    fn emit_fence_blocks(&mut self, blocks: &[FenceBlock]) {
        for block in blocks {
            match block {
                FenceBlock::Heading { level, text } => {
                    let lvl = (*level as usize).clamp(1, 6);
                    self.ensure_blank_line();
                    for _ in 0..lvl {
                        self.out.push('=');
                    }
                    self.out.push(' ');
                    self.out.push_str(&escape_typst_text(text));
                    self.out.push_str("\n\n");
                }
                FenceBlock::Paragraph { inlines, text } => {
                    self.ensure_blank_line();
                    if inlines.is_empty() {
                        self.out.push_str(&escape_typst_text(text));
                    } else {
                        self.out.push_str(&render_fence_inlines_typst(inlines));
                    }
                    self.out.push_str("\n\n");
                }
                FenceBlock::Table {
                    caption,
                    headers,
                    rows,
                } => {
                    self.ensure_blank_line();
                    let cols = headers
                        .len()
                        .max(rows.iter().map(Vec::len).max().unwrap_or(0))
                        .max(1);
                    let mut tbl = format!("#table(\n  columns: {cols},\n");
                    if !headers.is_empty() {
                        for cell in headers {
                            tbl.push_str(&format!("  [*{}*],\n", render_fence_cell_typst(cell)));
                        }
                    }
                    for row in rows {
                        for cell in row {
                            tbl.push_str(&format!("  [{}],\n", render_fence_cell_typst(cell)));
                        }
                    }
                    tbl.push(')');
                    if let Some(cap) = caption.as_deref().filter(|c| !c.trim().is_empty()) {
                        self.out.push_str(&format!(
                            "#figure(\n  {tbl},\n  caption: [{}],\n)\n\n",
                            escape_typst_text(cap.trim())
                        ));
                    } else {
                        self.out.push_str(&tbl);
                        self.out.push_str("\n\n");
                    }
                }
                FenceBlock::List { ordered, items } => {
                    self.ensure_blank_line();
                    let marker = if *ordered { "+ " } else { "- " };
                    for item in items {
                        self.out.push_str(marker);
                        self.out.push_str(&render_fence_inlines_typst(item));
                        self.out.push('\n');
                    }
                    self.out.push('\n');
                }
                FenceBlock::Callout {
                    kind,
                    title,
                    blocks,
                } => {
                    self.ensure_blank_line();
                    let rendered = self.emit_fence_blocks_to_string(blocks);
                    self.write_sorane_box(kind, title.as_deref(), None, rendered.trim());
                }
                FenceBlock::Code { language, text } => {
                    self.ensure_blank_line();
                    let fence = code_fence(text);
                    self.out.push_str(&fence);
                    if let Some(lang) = language.as_deref().filter(|l| !l.is_empty()) {
                        self.out.push_str(lang);
                    }
                    self.out.push('\n');
                    self.out.push_str(text);
                    if !text.ends_with('\n') {
                        self.out.push('\n');
                    }
                    self.out.push_str(&fence);
                    self.out.push_str("\n\n");
                }
                FenceBlock::Svg { alt, caption, .. } => {
                    if let Some(desc) = caption.as_deref().or(alt.as_deref()) {
                        self.ensure_blank_line();
                        self.out
                            .push_str(&format!("_{}_\n\n", escape_typst_text(desc)));
                    }
                }
                FenceBlock::Chart(spec) => {
                    if let Some(title) = spec.title.as_deref() {
                        self.ensure_blank_line();
                        self.out
                            .push_str(&format!("_{}_\n\n", escape_typst_text(title)));
                    }
                }
            }
        }
    }

    fn emit_table(&mut self, events: &[SpannedEvent<'a>]) {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut i = 0;
        while i < events.len() {
            match &events[i].0 {
                Event::Start(Tag::TableHead) => {
                    let end = find_matching_end(events, i);
                    rows.push(self.collect_table_cells(&events[i + 1..end]));
                    i = end + 1;
                }
                Event::Start(Tag::TableRow) => {
                    let end = find_matching_end(events, i);
                    rows.push(self.collect_table_cells(&events[i + 1..end]));
                    i = end + 1;
                }
                _ => i += 1,
            }
        }
        let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        self.out.push_str(&format!("#table(\n  columns: {cols},\n"));
        for row in rows {
            for cell in row {
                self.out.push_str(&format!("  [{cell}],\n"));
            }
        }
        self.out.push(')');
    }

    fn collect_table_cells(&mut self, events: &[SpannedEvent<'a>]) -> Vec<String> {
        let mut cells = Vec::new();
        let mut i = 0;
        while i < events.len() {
            if let Event::Start(Tag::TableCell) = &events[i].0 {
                let end = find_matching_end(events, i);
                let rendered = self.emit_slice_to_string(&events[i + 1..end], true);
                cells.push(rendered.trim().to_owned());
                i = end + 1;
            } else {
                i += 1;
            }
        }
        cells
    }

    fn emit_slice_to_string(&mut self, events: &[SpannedEvent<'a>], inline_only: bool) -> String {
        let prev_out = std::mem::take(&mut self.out);
        let prev_list_stack = std::mem::take(&mut self.list_stack);
        self.emit_slice(events, inline_only);
        let captured = std::mem::replace(&mut self.out, prev_out);
        self.list_stack = prev_list_stack;
        captured
    }

    fn emit_fence_blocks_to_string(&mut self, blocks: &[FenceBlock]) -> String {
        let prev_out = std::mem::take(&mut self.out);
        let prev_list_stack = std::mem::take(&mut self.list_stack);
        self.emit_fence_blocks(blocks);
        let captured = std::mem::replace(&mut self.out, prev_out);
        self.list_stack = prev_list_stack;
        captured
    }
}

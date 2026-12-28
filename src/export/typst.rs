// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure-Rust Typst (`.typ`) document export reusing the unified soraneMark IR.

use std::collections::{BTreeMap, HashSet};

use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};
use serde::{Deserialize, Serialize};

use crate::{
    Metadata, MetadataError, RenderOptions,
    inline::{Span, SpannedEvent, TextRun},
    ir::{PreparedDocument, PreparedOutcome, PreparedSource},
    myst::{LayoutMarkerKind, MATH},
    util::has_japanese,
};

use crate::util::default_true;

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

    let mut emitter = TypstEmitter {
        source: normalized.text(),
        normalized: &normalized,
        footnotes,
        heading_ids,
        heading_cursor: 0,
        active_footnotes: HashSet::new(),
        list_stack: Vec::new(),
        out,
    };
    emitter.emit_slice(&body_events, false);
    if !emitter.out.is_empty() && !emitter.out.ends_with('\n') {
        emitter.out.push('\n');
    }
    Ok(emitter.out)
}

fn meta_str<'a>(meta: &'a Metadata, key: &str) -> Option<&'a str> {
    meta.values
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn sanitize_typst_expr(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    if !trimmed.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(b, b' ' | b'.' | b'-' | b'%' | b',' | b':' | b'(' | b')')
    }) {
        return None;
    }
    Some(trimmed.to_owned())
}

fn write_preamble(
    out: &mut String,
    metadata: Option<&Metadata>,
    source: &str,
    opts: &TypstExportOptions,
) {
    let title = metadata.and_then(|m| meta_str(m, "title"));
    let author = metadata.and_then(|m| meta_str(m, "author"));
    if title.is_some() || author.is_some() {
        let mut args = Vec::new();
        if let Some(t) = title {
            args.push(format!("title: \"{}\"", escape_typst_string(t)));
        }
        if let Some(a) = author {
            args.push(format!("author: \"{}\"", escape_typst_string(a)));
        }
        out.push_str(&format!("#set document({})\n", args.join(", ")));
    }

    let mut page_args = Vec::new();
    if let Some(paper) = opts.paper.as_deref().and_then(sanitize_typst_expr) {
        page_args.push(format!("paper: \"{}\"", escape_typst_string(&paper)));
    }
    if let Some(margin) = opts.margin.as_deref().and_then(sanitize_typst_expr) {
        page_args.push(format!("margin: {margin}"));
    }
    if !page_args.is_empty() {
        out.push_str(&format!("#set page({})\n", page_args.join(", ")));
    }

    let lang = metadata
        .and_then(|m| meta_str(m, "lang"))
        .unwrap_or_else(|| if has_japanese(source) { "ja" } else { "en" });
    let mut text_args = vec![format!("lang: \"{}\"", escape_typst_string(lang))];
    if let Some(font) = opts
        .font
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        text_args.push(format!("font: \"{}\"", escape_typst_string(font)));
    }
    out.push_str(&format!("#set text({})\n", text_args.join(", ")));

    if let Some(numbering) = opts
        .heading_numbering
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push_str(&format!(
            "#set heading(numbering: \"{}\")\n",
            escape_typst_string(numbering)
        ));
    }

    out.push_str(
        "#let sorane-ruby(base, rt) = box[#base#super[#text(size: 0.6em)[#rt]]]\n\
         #let sorane-em(body) = strong(body)\n\
         #let sorane-callout(kind, body) = block(width: 100%, inset: 10pt, stroke: (left: 2pt + luma(120)), fill: luma(245))[#text(weight: \"bold\")[#kind]\\ #body]\n\n",
    );
}

fn write_title_block(out: &mut String, title: &str, meta: &Metadata) {
    out.push_str("#align(center)[\n");
    out.push_str(&format!(
        "  #text(size: 20pt, weight: \"bold\")[{}]\n",
        escape_typst_text(title)
    ));
    if let Some(subtitle) = meta_str(meta, "subtitle") {
        out.push_str(&format!(
            "  \\\n  #text(size: 12pt)[{}]\n",
            escape_typst_text(subtitle)
        ));
    }
    let mut meta_parts = Vec::new();
    if let Some(author) = meta_str(meta, "author") {
        meta_parts.push(escape_typst_text(author));
    }
    if let Some(date) = meta_str(meta, "date").or_else(|| meta_str(meta, "issued")) {
        meta_parts.push(escape_typst_text(date));
    }
    if !meta_parts.is_empty() {
        out.push_str(&format!("  \\\n  {}\n", meta_parts.join(" · ")));
    }
    out.push_str("]\n\n");
}

fn collect_heading_ids(doc: &PreparedDocument<'_>) -> Vec<String> {
    doc.headings.iter().map(|h| h.id.clone()).collect()
}

fn partition_footnotes<'a>(
    events: &'a [SpannedEvent<'a>],
) -> (
    Vec<SpannedEvent<'a>>,
    BTreeMap<String, Vec<SpannedEvent<'a>>>,
) {
    let mut body = Vec::with_capacity(events.len());
    let mut defs: BTreeMap<String, Vec<SpannedEvent<'a>>> = BTreeMap::new();
    let mut i = 0;
    while i < events.len() {
        if let Event::Start(Tag::FootnoteDefinition(label)) = &events[i].0 {
            let start = i + 1;
            let mut depth = 1usize;
            i += 1;
            while i < events.len() && depth > 0 {
                match &events[i].0 {
                    Event::Start(Tag::FootnoteDefinition(_)) => depth += 1,
                    Event::End(TagEnd::FootnoteDefinition) => depth -= 1,
                    _ => {}
                }
                if depth > 0 {
                    i += 1;
                }
            }
            defs.insert(label.to_string(), events[start..i].to_vec());
            i += 1; // skip End(FootnoteDefinition)
            continue;
        }
        body.push(events[i].clone());
        i += 1;
    }
    (body, defs)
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
                    let (detected_kind, inner_slice) = if let Some(k) = kind {
                        (
                            Some(format!("{k:?}").to_ascii_uppercase()),
                            &events[i + 1..end],
                        )
                    } else if let Some((k, rest)) = strip_callout_marker(&events[i + 1..end]) {
                        (Some(k), rest)
                    } else {
                        (None, &events[i + 1..end])
                    };
                    let mut sub = self.fork_buffer();
                    sub.emit_slice(inner_slice, false);
                    let inner = sub.out.trim();
                    self.heading_cursor = sub.heading_cursor;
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
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or(""),
                        CodeBlockKind::Indented => "",
                    };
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
                        let mut sub = self.fork_buffer();
                        sub.emit_slice(&events[i + 1..end], true);
                        let link_text = sub.out.trim();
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
                    if let Some(def) = self.footnotes.get(key).cloned()
                        && self.active_footnotes.insert(key.to_owned())
                    {
                        self.out.push_str("#footnote[");
                        let mut sub = self.fork_buffer();
                        sub.emit_slice(&def, true);
                        self.out.push_str(sub.out.trim());
                        self.active_footnotes.remove(key);
                        self.out.push(']');
                    } else {
                        self.out
                            .push_str(&format!("#footnote[{}]", escape_typst_text(key)));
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
                        && let LayoutMarkerKind::Html { html: tag, .. } = &marker.kind
                    {
                        if tag.contains("sorane-pagebreak-right")
                            || tag.contains("sorane-section-break-odd-page")
                        {
                            self.ensure_blank_line();
                            self.out.push_str("#pagebreak(to: \"odd\")\n\n");
                        } else if tag.contains("sorane-pagebreak-left")
                            || tag.contains("sorane-section-break-even-page")
                        {
                            self.ensure_blank_line();
                            self.out.push_str("#pagebreak(to: \"even\")\n\n");
                        } else if tag.contains("sorane-pagebreak")
                            || tag.contains("sorane-section-break-next-page")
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
                    i += 1;
                }
                Event::Text(_) => {
                    let (run, consumed) = TextRun::read(&events[i..], self.source);
                    for span in run.spans() {
                        match span {
                            Span::Text(t) => self.out.push_str(&escape_typst_text(t)),
                            Span::Ruby(base, rt) => {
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
                            Span::Term(raw, _) | Span::EntityRef(raw, _) | Span::Wiki(raw, _) => {
                                self.out.push_str(&escape_typst_text(raw));
                            }
                            Span::IndexTerm(text, _) => {
                                self.out.push_str(&escape_typst_text(text));
                            }
                            Span::Sidenote(text) => {
                                self.out.push_str("#footnote[");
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
                let mut sub = self.fork_buffer();
                sub.emit_slice(&events[i + 1..end], true);
                cells.push(sub.out.trim().to_owned());
                i = end + 1;
            } else {
                i += 1;
            }
        }
        cells
    }

    fn fork_buffer(&self) -> TypstEmitter<'a, '_, '_> {
        TypstEmitter {
            source: self.source,
            normalized: self.normalized,
            footnotes: self.footnotes.clone(),
            heading_ids: self.heading_ids.clone(),
            heading_cursor: self.heading_cursor,
            active_footnotes: self.active_footnotes.clone(),
            list_stack: Vec::new(),
            out: String::new(),
        }
    }
}

fn find_matching_end(events: &[SpannedEvent<'_>], start: usize) -> usize {
    let mut depth = 1usize;
    let mut i = start + 1;
    while i < events.len() {
        match &events[i].0 {
            Event::Start(_) => depth += 1,
            Event::End(_) => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
        i += 1;
    }
    events.len().saturating_sub(1)
}

fn strip_callout_marker<'a>(
    events: &'a [SpannedEvent<'a>],
) -> Option<(String, &'a [SpannedEvent<'a>])> {
    let Event::Start(Tag::Paragraph) = &events.first()?.0 else {
        return None;
    };
    let end = find_matching_end(events, 0);
    let text = plain_text(&events[1..end]);
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix("[!")?;
    let (kind, tail) = rest.split_once(']')?;
    let upper = kind.trim().to_ascii_uppercase();
    if !matches!(
        upper.as_str(),
        "NOTE" | "TIP" | "IMPORTANT" | "WARNING" | "CAUTION" | "HINT" | "ATTENTION" | "DETAILS"
    ) {
        return None;
    }
    // Only strip when the paragraph is just the marker (and optional +/- fold indicator).
    let tail_clean = tail.trim().trim_start_matches(['+', '-']).trim();
    if !tail_clean.is_empty() {
        return None;
    }
    Some((upper, &events[end + 1..]))
}

fn is_toc_paragraph(events: &[SpannedEvent<'_>]) -> bool {
    let mut text = String::new();
    for (ev, _) in events {
        match ev {
            Event::Text(t) => text.push_str(t),
            _ => return false,
        }
    }
    let trimmed = text.trim();
    trimmed.eq_ignore_ascii_case("[toc]") || trimmed.eq_ignore_ascii_case("[[_toc_]]")
}

fn plain_text(events: &[SpannedEvent<'_>]) -> String {
    let mut out = String::new();
    for (ev, _) in events {
        if let Event::Text(t) | Event::Code(t) = ev {
            out.push_str(t);
        }
    }
    out
}

fn sanitize_typst_label(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else if ch == ':' {
            out.push('-');
        }
    }
    (!out.is_empty()).then_some(out)
}

fn code_fence(body: &str) -> String {
    let mut max_run = 0usize;
    let mut run = 0usize;
    for b in body.bytes() {
        if b == b'`' {
            run += 1;
            max_run = max_run.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat(max_run.max(2) + 1)
}

fn inline_code_ticks(code: &str) -> String {
    let mut max_run = 0usize;
    let mut run = 0usize;
    for b in code.bytes() {
        if b == b'`' {
            run += 1;
            max_run = max_run.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat(max_run + 1)
}

fn escape_typst_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(
            ch,
            '\\' | '#' | '*' | '_' | '$' | '<' | '>' | '@' | '`' | '[' | ']'
        ) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn escape_typst_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

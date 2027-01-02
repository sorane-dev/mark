// SPDX-License-Identifier: MIT OR Apache-2.0

//! Typst preamble/title generation, footnote partitioning, fence/inline renderers, and escaping helpers.

use super::*;

pub(super) fn meta_str<'a>(meta: &'a Metadata, key: &str) -> Option<&'a str> {
    meta.values
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(super) fn sanitize_typst_expr(raw: &str) -> Option<String> {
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

pub(super) fn write_preamble(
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
         #let sorane-callout(kind, body) = block(width: 100%, inset: 10pt, stroke: (left: 2pt + luma(120)), fill: luma(245))[#text(weight: \"bold\")[#kind]\\ #body]\n\
         #let sorane-box(badge, title: none, body) = block(width: 100%, inset: 10pt, radius: 3pt, stroke: (left: 2.5pt + luma(100)), fill: luma(248))[#text(weight: \"bold\")[#badge]#if title != none [ — #emph[#title]]\\ #body]\n\
         #let sorane-sidenote(body) = footnote(body)\n\
         #let sorane-index(term, sub: none, sort: none, body) = [#body#metadata((kind: \"sorane-index\", term: term, sub: sub, sort: sort)) <sorane-index-entry>]\n\
         #let sorane-footnote-stream(stream, body) = footnote[#text(weight: \"bold\", size: 0.85em)[[#stream] ]#body]\n\n",
    );
}

pub(super) fn write_title_block(out: &mut String, title: &str, meta: &Metadata) {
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

pub(super) fn collect_heading_ids(doc: &PreparedDocument<'_>) -> Vec<String> {
    doc.headings.iter().map(|h| h.id.clone()).collect()
}

pub(super) fn partition_footnotes<'a>(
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

pub(super) fn render_fence_cell_typst(cell: &FenceTableCell) -> String {
    if cell.inlines.is_empty() {
        escape_typst_text(&cell.text)
    } else {
        render_fence_inlines_typst(&cell.inlines)
    }
}

pub(super) fn render_fence_inlines_typst(inlines: &[FenceInline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            FenceInline::Text { text } => out.push_str(&escape_typst_text(text)),
            FenceInline::Strong { children } => {
                out.push('*');
                out.push_str(&render_fence_inlines_typst(children));
                out.push('*');
            }
            FenceInline::Emphasis { children } => {
                out.push('_');
                out.push_str(&render_fence_inlines_typst(children));
                out.push('_');
            }
            FenceInline::Underline { children } => {
                out.push_str("#underline[");
                out.push_str(&render_fence_inlines_typst(children));
                out.push(']');
            }
            FenceInline::Superscript { children } => {
                out.push_str("#super[");
                out.push_str(&render_fence_inlines_typst(children));
                out.push(']');
            }
            FenceInline::Subscript { children } => {
                out.push_str("#sub[");
                out.push_str(&render_fence_inlines_typst(children));
                out.push(']');
            }
            FenceInline::Code { text } => {
                let ticks = inline_code_ticks(text);
                out.push_str(&ticks);
                out.push_str(text);
                out.push_str(&ticks);
            }
            FenceInline::Math { tex, display } => {
                if *display {
                    out.push_str(&format!("$ {} $", tex.trim()));
                } else {
                    out.push_str(&format!("${tex}$"));
                }
            }
            FenceInline::Ruby { base, ruby } => {
                out.push_str(&format!(
                    "#sorane-ruby(\"{}\", \"{}\")",
                    escape_typst_string(base),
                    escape_typst_string(ruby)
                ));
            }
            FenceInline::Ins { children } => {
                out.push_str("#underline[");
                out.push_str(&render_fence_inlines_typst(children));
                out.push(']');
            }
            FenceInline::Del { children } => {
                out.push_str("#strike[");
                out.push_str(&render_fence_inlines_typst(children));
                out.push(']');
            }
            FenceInline::Link { href, children } => {
                let label = render_fence_inlines_typst(children);
                if let Some(frag) = href.strip_prefix('#')
                    && let Some(clean) = sanitize_typst_label(frag)
                {
                    out.push_str(&format!("#link(<{clean}>)[{label}]"));
                } else {
                    out.push_str(&format!(
                        "#link(\"{}\")[{label}]",
                        escape_typst_string(href)
                    ));
                }
            }
            FenceInline::Anchor { children, .. } => {
                out.push_str(&render_fence_inlines_typst(children));
            }
            FenceInline::LineBreak => out.push_str(" \\\n"),
        }
    }
    out
}

pub(super) fn unescape_html_basic(raw: &str) -> String {
    crate::util::unescape_html_basic(raw).into_owned()
}

#[derive(Clone)]
pub(super) struct TypstIndexEntry {
    pub(super) term: String,
    pub(super) sub: Option<String>,
    pub(super) sort: Option<String>,
}

pub(super) fn collect_index_entries(
    events: &[SpannedEvent<'_>],
    source: &str,
) -> Vec<TypstIndexEntry> {
    let mut entries = Vec::new();
    let mut i = 0;
    while i < events.len() {
        if matches!(&events[i].0, Event::Text(_)) {
            let (run, consumed) = TextRun::read(&events[i..], source);
            for span in run.spans() {
                if let Span::IndexTerm(text, attrs) = span {
                    let (term, sub, sort) = crate::inline::parse_index_term_attrs(text, attrs);
                    entries.push(TypstIndexEntry { term, sub, sort });
                }
            }
            i += consumed.max(1);
        } else {
            i += 1;
        }
    }
    entries
}

pub(super) fn find_matching_end(events: &[SpannedEvent<'_>], start: usize) -> usize {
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

pub(super) fn strip_callout_marker<'e, 'a>(
    events: &'e [SpannedEvent<'a>],
) -> Option<(String, &'e [SpannedEvent<'a>])> {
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

pub(super) fn is_toc_paragraph(events: &[SpannedEvent<'_>]) -> bool {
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

pub(super) fn plain_text(events: &[SpannedEvent<'_>]) -> String {
    let mut out = String::new();
    for (ev, _) in events {
        if let Event::Text(t) | Event::Code(t) = ev {
            out.push_str(t);
        }
    }
    out
}

pub(super) fn sanitize_typst_label(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut last_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.') {
            out.push(ch);
            last_dash = false;
        } else if matches!(ch, '-' | ':') && !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches(['-', '.']);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

pub(super) fn code_fence(body: &str) -> String {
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

pub(super) fn inline_code_ticks(code: &str) -> String {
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

pub(super) fn escape_typst_text(input: &str) -> String {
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

pub(super) fn escape_typst_string(input: &str) -> String {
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

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Slide block/inline HTML rendering, chart directives, URL/CSP sanitization, and escaping helpers.

use super::*;

pub(super) fn is_visual_block(block: &DocumentBlock) -> bool {
    match block {
        DocumentBlock::Figure { .. } => true,
        DocumentBlock::CodeFence { language, .. } => {
            crate::is_registered_fence_language(&language.to_ascii_lowercase())
        }
        _ => false,
    }
}

pub(super) type H3Section<'a> = (&'a [DocumentInline], Vec<&'a DocumentBlock>);

pub(super) fn split_h3_sections<'a>(
    blocks: &'a [&'a DocumentBlock],
) -> (Vec<&'a DocumentBlock>, Vec<H3Section<'a>>) {
    let mut preamble = Vec::new();
    let mut sections: Vec<H3Section<'a>> = Vec::new();
    for &block in blocks {
        if let DocumentBlock::Heading {
            level: 3, inlines, ..
        } = block
        {
            sections.push((inlines.as_slice(), Vec::new()));
        } else if let Some((_, items)) = sections.last_mut() {
            items.push(block);
        } else {
            preamble.push(block);
        }
    }
    (preamble, sections)
}

#[cfg(feature = "diagrams")]
pub(super) fn parse_chart_directive(raw: &str) -> Option<(String, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let kind = parts.next()?.trim().to_ascii_lowercase();
    if kind.is_empty() {
        return None;
    }
    let title = parts
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|rest| {
            if (rest.starts_with('"') && rest.ends_with('"') && rest.len() >= 2)
                || (rest.starts_with('\'') && rest.ends_with('\'') && rest.len() >= 2)
            {
                rest[1..rest.len() - 1].to_owned()
            } else {
                rest.to_owned()
            }
        });
    Some((kind, title))
}

#[cfg(feature = "diagrams")]
pub(super) fn parse_numeric_cell(raw: &str) -> Option<(f64, bool)> {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        match ch {
            '０'..='９' => cleaned.push((b'0' + (ch as u32 - '０' as u32) as u8) as char),
            '．' => cleaned.push('.'),
            '，' | ',' | ' ' | '\u{3000}' | '_' => {}
            '－' | '−' => cleaned.push('-'),
            '％' => cleaned.push('%'),
            _ => cleaned.push(ch),
        }
    }
    let is_pct = cleaned.ends_with('%');
    let num_str = cleaned.strip_suffix('%').unwrap_or(&cleaned);
    let val = num_str.parse::<f64>().ok()?;
    val.is_finite().then_some((val, is_pct))
}

#[cfg(feature = "diagrams")]
pub(super) fn render_chart_directive(
    directive: &str,
    table: &DocumentBlock,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    let DocumentBlock::Table { headers, rows, .. } = table else {
        return Ok(None);
    };
    let Some((kind, title)) = parse_chart_directive(directive) else {
        return Ok(None);
    };
    if rows.is_empty() {
        return Ok(None);
    }
    let header_row = headers.first();
    let num_cols = header_row
        .map(|h| h.cells.len())
        .or_else(|| rows.first().map(|r| r.cells.len()))
        .unwrap_or(0);
    if num_cols < 2 {
        return Ok(None);
    }

    let mut categories = Vec::with_capacity(rows.len());
    for row in rows {
        categories.push(
            row.cells
                .first()
                .map(|c| c.text.trim().to_owned())
                .unwrap_or_default(),
        );
    }

    let mut all_pct = true;
    let mut series_entries = Vec::new();
    let mut alt_pairs = Vec::new();
    for col in 1..num_cols {
        let name = header_row
            .and_then(|h| h.cells.get(col))
            .map(|c| c.text.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Series {col}"));
        let mut values = Vec::with_capacity(rows.len());
        for (row_idx, row) in rows.iter().enumerate() {
            let cell_text = row.cells.get(col).map(|c| c.text.as_str()).unwrap_or("");
            let Some((val, is_pct)) = parse_numeric_cell(cell_text) else {
                return Ok(None);
            };
            if !is_pct {
                all_pct = false;
            }
            values.push(val);
            if col == 1
                && let Some(cat) = categories.get(row_idx)
            {
                alt_pairs.push(format!("{cat}: {cell_text}"));
            }
        }
        series_entries.push((name, values));
    }

    let mut yaml = String::new();
    let _ = writeln!(yaml, "type: {}", yaml_quote(&kind));
    if let Some(ref t) = title {
        let _ = writeln!(yaml, "title: {}", yaml_quote(t));
    }
    yaml.push_str("width: 960\nheight: 360\nshow_values: true\n");
    if all_pct {
        yaml.push_str("unit: \"%\"\n");
    }
    yaml.push_str("categories:\n");
    for cat in &categories {
        let _ = writeln!(yaml, "  - {}", yaml_quote(cat));
    }
    yaml.push_str("series:\n");
    for (name, values) in &series_entries {
        let _ = writeln!(yaml, "  - name: {}", yaml_quote(name));
        yaml.push_str("    values:\n");
        for v in values {
            let _ = writeln!(yaml, "      - {v}");
        }
    }

    let rendered = match theme {
        Some(t) => crate::render_fence_svg_with_theme(&yaml, "chart", t),
        None => crate::render_fence_svg(&yaml, "chart"),
    };
    let Some(res) = rendered else {
        return Ok(None);
    };
    let fence_svg = res.map_err(|e| format!("slide chart render failed: {e}"))?;
    let encoded = BASE64_STANDARD.encode(fence_svg.svg.as_bytes());
    let alt = match &title {
        Some(t) if !alt_pairs.is_empty() => format!("{t} ({})", alt_pairs.join(", ")),
        Some(t) => t.clone(),
        None => alt_pairs.join(", "),
    };
    let mut out = String::new();
    out.push_str("<figure class=\"slide-figure\">\n");
    let _ = writeln!(
        out,
        "  <img class=\"slide-chart-img\" src=\"data:image/svg+xml;base64,{encoded}\" alt=\"{}\">",
        escape_attr(&alt)
    );
    out.push_str("</figure>\n");
    Ok(Some(out))
}

#[cfg(not(feature = "diagrams"))]
pub(super) fn render_chart_directive(
    _directive: &str,
    _table: &DocumentBlock,
    _theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(feature = "diagrams")]
pub(super) fn yaml_quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{}\"", s.replace('"', "\\\"")))
}

pub(super) fn render_block(out: &mut String, block: &DocumentBlock, theme: Option<&Theme>) {
    match block {
        DocumentBlock::Heading { level, inlines, .. } => {
            let lvl = (*level).clamp(1, 6);
            let _ = write!(out, "<h{lvl}>");
            render_inlines(out, inlines);
            let _ = writeln!(out, "</h{lvl}>");
        }
        DocumentBlock::Paragraph { inlines, .. } => {
            out.push_str("<p>");
            render_inlines(out, inlines);
            out.push_str("</p>\n");
        }
        DocumentBlock::List {
            ordered,
            start,
            items,
            ..
        } => {
            if *ordered {
                if *start != 1 {
                    let _ = writeln!(out, "<ol start=\"{start}\">");
                } else {
                    out.push_str("<ol>\n");
                }
            } else {
                out.push_str("<ul>\n");
            }
            for item in items {
                out.push_str("<li>");
                if let Some(checked) = item.checked {
                    let checked_attr = if checked { " checked" } else { "" };
                    let _ = write!(out, "<input type=\"checkbox\" disabled{checked_attr}> ");
                }
                if item.blocks.len() == 1
                    && let DocumentBlock::Paragraph { inlines, .. } = &item.blocks[0]
                {
                    render_inlines(out, inlines);
                } else {
                    for b in &item.blocks {
                        render_block(out, b, theme);
                    }
                }
                out.push_str("</li>\n");
            }
            out.push_str(if *ordered { "</ol>\n" } else { "</ul>\n" });
        }
        DocumentBlock::Table {
            caption,
            alignments,
            headers,
            rows,
            ..
        } => {
            out.push_str("<div class=\"slide-table-wrap\"><table class=\"slide-table\">\n");
            if let Some(cap) = caption {
                let _ = writeln!(out, "<caption>{}</caption>", escape_html(cap));
            }
            if !headers.is_empty() {
                out.push_str("<thead>\n");
                for row in headers {
                    render_table_row(out, row, alignments, true);
                }
                out.push_str("</thead>\n");
            }
            if !rows.is_empty() {
                out.push_str("<tbody>\n");
                for row in rows {
                    render_table_row(out, row, alignments, false);
                }
                out.push_str("</tbody>\n");
            }
            out.push_str("</table></div>\n");
        }
        DocumentBlock::BlockQuote { blocks, .. } => {
            out.push_str("<blockquote class=\"slide-quote\">\n");
            for b in blocks {
                render_block(out, b, theme);
            }
            out.push_str("</blockquote>\n");
        }
        DocumentBlock::Callout {
            tone,
            title,
            blocks,
            ..
        } => {
            let _ = writeln!(
                out,
                "<aside class=\"slide-callout slide-callout-{}\">",
                escape_attr(tone)
            );
            if let Some(t) = title {
                let _ = writeln!(
                    out,
                    "<div class=\"slide-callout-title\">{}</div>",
                    escape_html(t)
                );
            }
            for b in blocks {
                render_block(out, b, theme);
            }
            out.push_str("</aside>\n");
        }
        DocumentBlock::Container {
            kind,
            title,
            blocks,
            ..
        } => {
            let _ = writeln!(
                out,
                "<div class=\"slide-container slide-container-{}\">",
                escape_attr(kind)
            );
            if let Some(t) = title {
                let _ = writeln!(
                    out,
                    "<div class=\"slide-container-title\">{}</div>",
                    escape_html(t)
                );
            }
            for b in blocks {
                render_block(out, b, theme);
            }
            out.push_str("</div>\n");
        }
        DocumentBlock::CodeFence {
            language,
            info,
            source,
            ..
        } => {
            let rendered_svg = match theme {
                Some(t) => crate::render_fence_svg_with_theme(source, info, t),
                None => crate::render_fence_svg(source, info),
            };
            if let Some(Ok(fence_svg)) = rendered_svg {
                let encoded = BASE64_STANDARD.encode(fence_svg.svg.as_bytes());
                let alt = if fence_svg.alt.is_empty() {
                    language.as_str()
                } else {
                    fence_svg.alt.as_str()
                };
                let _ = writeln!(
                    out,
                    "<figure class=\"slide-figure\"><img class=\"slide-svg-img\" src=\"data:image/svg+xml;base64,{encoded}\" alt=\"{}\"></figure>",
                    escape_attr(alt)
                );
            } else {
                let rendered_fence = match theme {
                    Some(t) => crate::render_fence_with_theme(source, info, t),
                    None => crate::render_fence(source, info),
                };
                if let Some(Ok(fragment)) = rendered_fence {
                    out.push_str(&enforce_strict_csp(&fragment));
                    out.push('\n');
                } else {
                    let lang_clean = language.trim();
                    let highlighted = crate::highlight::highlight_code(lang_clean, source);
                    let cls = if lang_clean.is_empty() {
                        "slide-code".to_owned()
                    } else {
                        format!("slide-code language-{}", escape_attr(lang_clean))
                    };
                    let _ = write!(out, "<pre class=\"slide-pre\"><code class=\"{cls}\">");
                    if let Some(h) = highlighted {
                        out.push_str(&h);
                    } else {
                        out.push_str(&escape_html(source));
                    }
                    out.push_str("</code></pre>\n");
                }
            }
        }
        DocumentBlock::MathBlock { tex, .. } => {
            let _ = writeln!(out, "<pre class=\"slide-math\">{}</pre>", escape_html(tex));
        }
        DocumentBlock::Figure {
            src, alt, caption, ..
        } => {
            if is_safe_img_src(src) {
                out.push_str("<figure class=\"slide-figure\">");
                let _ = write!(
                    out,
                    "<img src=\"{}\" alt=\"{}\">",
                    escape_attr(src),
                    escape_attr(alt)
                );
                if !caption.is_empty() {
                    out.push_str("<figcaption class=\"slide-figcaption\">");
                    render_inlines(out, caption);
                    out.push_str("</figcaption>");
                }
                out.push_str("</figure>\n");
            }
        }
        DocumentBlock::DefinitionList { items, .. } => {
            out.push_str("<dl class=\"slide-dl\">\n");
            for item in items {
                out.push_str("<dt>");
                render_inlines(out, &item.term);
                out.push_str("</dt>\n");
                for def in &item.definitions {
                    out.push_str("<dd>");
                    for b in def {
                        render_block(out, b, theme);
                    }
                    out.push_str("</dd>\n");
                }
            }
            out.push_str("</dl>\n");
        }
        DocumentBlock::ThematicBreak { .. } => {
            out.push_str("<hr>\n");
        }
        DocumentBlock::Toc { .. }
        | DocumentBlock::Bibliography { .. }
        | DocumentBlock::AutoList { .. } => {}
        DocumentBlock::RawHtml { html, .. } => {
            let lower = html.to_ascii_lowercase();
            if lower.contains("<style") || lower.contains("<script") {
                return;
            }
            out.push_str(&enforce_strict_csp(html));
            out.push('\n');
        }
    }
}

pub(super) fn render_table_row(
    out: &mut String,
    row: &DocumentTableRow,
    alignments: &[Option<FenceTableAlign>],
    is_header: bool,
) {
    out.push_str("<tr>");
    let tag = if is_header { "th" } else { "td" };
    for (idx, cell) in row.cells.iter().enumerate() {
        let align = cell
            .align
            .or_else(|| alignments.get(idx).copied().flatten());
        let align_cls = match align {
            Some(FenceTableAlign::Right) => " class=\"align-right\"",
            Some(FenceTableAlign::Center) => " class=\"align-center\"",
            Some(FenceTableAlign::Left) => " class=\"align-left\"",
            None => "",
        };
        let _ = write!(out, "<{tag}{align_cls}");
        if is_header {
            out.push_str(" scope=\"col\"");
        }
        if cell.colspan > 1 {
            let _ = write!(out, " colspan=\"{}\"", cell.colspan);
        }
        if cell.rowspan > 1 {
            let _ = write!(out, " rowspan=\"{}\"", cell.rowspan);
        }
        out.push('>');
        render_inlines(out, &cell.inlines);
        let _ = write!(out, "</{tag}>");
    }
    out.push_str("</tr>\n");
}

pub(super) fn render_inlines(out: &mut String, inlines: &[DocumentInline]) {
    for inline in inlines {
        match inline {
            DocumentInline::Text { text } => out.push_str(&escape_html(text)),
            DocumentInline::Strong { children } => {
                out.push_str("<strong>");
                render_inlines(out, children);
                out.push_str("</strong>");
            }
            DocumentInline::Emphasis { children } => {
                out.push_str("<em>");
                render_inlines(out, children);
                out.push_str("</em>");
            }
            DocumentInline::Strikethrough { children } => {
                out.push_str("<del>");
                render_inlines(out, children);
                out.push_str("</del>");
            }
            DocumentInline::Underline { children } => {
                out.push_str("<u>");
                render_inlines(out, children);
                out.push_str("</u>");
            }
            DocumentInline::Highlight { children }
            | DocumentInline::CriticHighlight { children } => {
                out.push_str("<mark>");
                render_inlines(out, children);
                out.push_str("</mark>");
            }
            DocumentInline::Superscript { children } => {
                out.push_str("<sup>");
                render_inlines(out, children);
                out.push_str("</sup>");
            }
            DocumentInline::Subscript { children } => {
                out.push_str("<sub>");
                render_inlines(out, children);
                out.push_str("</sub>");
            }
            DocumentInline::Code { text } => {
                out.push_str("<code>");
                out.push_str(&escape_html(text));
                out.push_str("</code>");
            }
            DocumentInline::Math { tex, .. } => {
                out.push_str("<code class=\"slide-math-inline\">");
                out.push_str(&escape_html(tex));
                out.push_str("</code>");
            }
            DocumentInline::Ruby { base, ruby } => {
                let _ = write!(
                    out,
                    "<ruby>{}<rp>(</rp><rt>{}</rt><rp>)</rp></ruby>",
                    escape_html(base),
                    escape_html(ruby)
                );
            }
            DocumentInline::JapaneseStyle { text, .. } => out.push_str(&escape_html(text)),
            DocumentInline::Link {
                href,
                title,
                children,
            } => {
                if is_safe_href(href) {
                    let _ = write!(out, "<a href=\"{}\"", escape_attr(href));
                    if let Some(t) = title {
                        let _ = write!(out, " title=\"{}\"", escape_attr(t));
                    }
                    out.push('>');
                    render_inlines(out, children);
                    out.push_str("</a>");
                } else {
                    render_inlines(out, children);
                }
            }
            DocumentInline::Image { src, alt, title } => {
                if is_safe_img_src(src) {
                    let _ = write!(
                        out,
                        "<img src=\"{}\" alt=\"{}\"",
                        escape_attr(src),
                        escape_attr(alt)
                    );
                    if let Some(t) = title {
                        let _ = write!(out, " title=\"{}\"", escape_attr(t));
                    }
                    out.push('>');
                }
            }
            DocumentInline::CrossRef { raw, label, .. } => {
                out.push_str(&escape_html(label.as_deref().unwrap_or(raw)));
            }
            DocumentInline::Citation { raw, formatted, .. } => {
                out.push_str(&escape_html(formatted.as_deref().unwrap_or(raw)));
            }
            DocumentInline::FootnoteRef { label, number, .. } => {
                let text = number
                    .map(|n| format!("[{n}]"))
                    .unwrap_or_else(|| format!("[{label}]"));
                let _ = write!(out, "<sup>{}</sup>", escape_html(&text));
            }
            DocumentInline::TermRef { display, .. }
            | DocumentInline::EntityRef { display, .. }
            | DocumentInline::WikiLink { display, .. } => out.push_str(&escape_html(display)),
            DocumentInline::CriticIns { children } => {
                out.push_str("<ins>");
                render_inlines(out, children);
                out.push_str("</ins>");
            }
            DocumentInline::CriticDel { children } => {
                out.push_str("<del>");
                render_inlines(out, children);
                out.push_str("</del>");
            }
            DocumentInline::CriticComment { .. } => {}
            DocumentInline::IndexTerm { text, .. } => out.push_str(&escape_html(text)),
            DocumentInline::Sidenote { text } => {
                let _ = write!(
                    out,
                    " <span class=\"slide-sidenote\">{}</span>",
                    escape_html(text)
                );
            }
            DocumentInline::SoftBreak => out.push('\n'),
            DocumentInline::HardBreak => out.push_str("<br>"),
            DocumentInline::RawHtml { html } => out.push_str(&escape_html(html)),
        }
    }
}

pub(super) fn is_safe_href(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty()
        || s.starts_with("//")
        || s.chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\'))
    {
        return false;
    }
    if let Some((scheme, _)) = s.split_once(':') {
        let is_scheme = !scheme.is_empty()
            && scheme.as_bytes()[0].is_ascii_alphabetic()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
        if is_scheme {
            return scheme.eq_ignore_ascii_case("https")
                || scheme.eq_ignore_ascii_case("http")
                || scheme.eq_ignore_ascii_case("mailto");
        }
    }
    true
}

pub(super) fn is_safe_img_src(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty()
        || s.starts_with("//")
        || s.chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\'))
    {
        return false;
    }
    if let Some(rest) = crate::util::strip_prefix_ci(s, "data:") {
        return crate::util::strip_prefix_ci(rest, "image/png;base64,").is_some()
            || crate::util::strip_prefix_ci(rest, "image/jpeg;base64,").is_some()
            || crate::util::strip_prefix_ci(rest, "image/webp;base64,").is_some()
            || crate::util::strip_prefix_ci(rest, "image/svg+xml;base64,").is_some();
    }
    is_safe_href(s)
}

pub(super) fn escape_html(s: &str) -> String {
    crate::inline::escape(s)
}

pub(super) fn escape_attr(s: &str) -> String {
    crate::inline::escape(s)
}

/// Remove any stray `<style>...</style>` blocks, `style="..."` attributes, and inline `on*=`
/// event handlers so the emitted HTML passes Strict-CSP (`style-src 'self'; script-src 'self'`).
pub(super) fn enforce_strict_csp(html: &str) -> String {
    static STYLE_TAG_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?is)<style\b[^>]*>.*?</style>").expect("valid style tag regex")
    });
    static STYLE_ATTR_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"(?i)\s+style\s*=\s*(?:"[^"]*"|'[^']*')"#).expect("valid style attr regex")
    });
    static ON_ATTR_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"(?i)\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*')"#).expect("valid on* attr regex")
    });
    let no_style_tag = STYLE_TAG_RE.replace_all(html, "");
    let no_style_attr = STYLE_ATTR_RE.replace_all(&no_style_tag, "");
    ON_ATTR_RE.replace_all(&no_style_attr, "").into_owned()
}

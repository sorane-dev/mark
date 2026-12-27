// SPDX-License-Identifier: MIT OR Apache-2.0

//! Structured block intermediate representation extracted from rendered fenced blocks.
//!
//! Allows host applications such as `soraneDocs` (DOCX/PPTX) to map tables, headings,
//! callouts, lists, code, and SVG diagrams into native document elements without
//! hand-maintained fence allowlists or ad-hoc HTML scraping.

use serde::Serialize;

use crate::{
    FenceError, FenceOutputKind, Theme, fence_capabilities, render_fence, render_fence_svg,
    render_fence_svg_with_theme, render_fence_with_theme,
};

/// Horizontal alignment for a [`FenceTableCell`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FenceTableAlign {
    Left,
    Center,
    Right,
}

/// Semantic tone token for a [`FenceTableCell`] (badges, severity, status cells).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FenceCellTone {
    #[default]
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
    Muted,
}

/// Structured data series inside [`ChartSpec`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChartSeriesSpec {
    pub name: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Option<f64>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tuples: Vec<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// Structured native chart specification for OOXML (DOCX/PPTX) or custom chart renderers.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChartSpec {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y_max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend_show: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub legend_position: Option<String>,
    pub smooth: bool,
    pub show_values: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub series: Vec<ChartSeriesSpec>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub palette: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_svg: Option<String>,
}

/// Inline rich-text element inside a [`FenceBlock`] or [`FenceTableCell`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum FenceInline {
    Text {
        text: String,
    },
    Strong {
        children: Vec<FenceInline>,
    },
    Emphasis {
        children: Vec<FenceInline>,
    },
    Underline {
        children: Vec<FenceInline>,
    },
    Superscript {
        children: Vec<FenceInline>,
    },
    Subscript {
        children: Vec<FenceInline>,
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
    Ins {
        children: Vec<FenceInline>,
    },
    Del {
        children: Vec<FenceInline>,
    },
    Link {
        href: String,
        children: Vec<FenceInline>,
    },
    Anchor {
        id: String,
        children: Vec<FenceInline>,
    },
    LineBreak,
}

/// A single header or body cell inside [`FenceBlock::Table`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FenceTableCell {
    pub inlines: Vec<FenceInline>,
    pub text: String,
    pub colspan: usize,
    pub rowspan: usize,
    pub is_header: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<FenceTableAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub tone: FenceCellTone,
}

impl FenceTableCell {
    /// Construct a plain-text cell with default spans and neutral tone.
    pub fn plain(text: impl Into<String>, is_header: bool) -> Self {
        let text = text.into();
        let inlines = if text.is_empty() {
            Vec::new()
        } else {
            vec![FenceInline::Text { text: text.clone() }]
        };
        Self {
            inlines,
            text,
            colspan: 1,
            rowspan: 1,
            is_header,
            align: None,
            width_hint: None,
            role: None,
            tone: FenceCellTone::Neutral,
        }
    }
}

/// A structured block produced from a recognized built-in or extension fence.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum FenceBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        inlines: Vec<FenceInline>,
        text: String,
    },
    Table {
        caption: Option<String>,
        headers: Vec<FenceTableCell>,
        rows: Vec<Vec<FenceTableCell>>,
    },
    List {
        ordered: bool,
        items: Vec<Vec<FenceInline>>,
    },
    Callout {
        kind: String,
        title: Option<String>,
        blocks: Vec<FenceBlock>,
    },
    Code {
        language: Option<String>,
        text: String,
    },
    Svg {
        svg: String,
        width: Option<u32>,
        height: Option<u32>,
        alt: Option<String>,
        caption: Option<String>,
    },
    Chart(Box<ChartSpec>),
}

/// Structured representation returned by [`render_fence_blocks`] and [`render_fence_blocks_with_theme`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FenceBlockDocument {
    pub canonical: String,
    pub output_kind: FenceOutputKind,
    pub blocks: Vec<FenceBlock>,
}

/// Render a recognized built-in fence into structured blocks without requiring callers
/// to parse HTML fragments directly.
///
/// Returns `None` for plain code fences or languages requiring `preview` / `diagram` when omitted.
pub fn render_fence_blocks(
    source: &str,
    info: &str,
) -> Option<Result<FenceBlockDocument, FenceError>> {
    render_fence_blocks_inner(source, info, None)
}

/// Render a recognized built-in fence into structured blocks using the supplied [`Theme`].
pub fn render_fence_blocks_with_theme(
    source: &str,
    info: &str,
    theme: &Theme,
) -> Option<Result<FenceBlockDocument, FenceError>> {
    render_fence_blocks_inner(source, info, Some(theme))
}

pub(crate) fn render_fence_blocks_inner(
    source: &str,
    info: &str,
    theme: Option<&Theme>,
) -> Option<Result<FenceBlockDocument, FenceError>> {
    let caps = fence_capabilities(info)?;
    #[cfg(feature = "diagrams")]
    if caps.canonical == "chart" {
        let attrs = crate::fence::fence_info(info).map_or("", |(_, a)| a);
        let spec_res = crate::chart::parse_spec(source, attrs, theme);
        let svg_res = match theme {
            Some(t) => render_fence_svg_with_theme(source, info, t),
            None => render_fence_svg(source, info),
        };
        if let Ok(mut spec) = spec_res {
            let mut svg_err = None;
            if let Some(res) = svg_res {
                match res {
                    Ok(fence_svg) => spec.fallback_svg = Some(fence_svg.svg),
                    Err(err) => svg_err = Some(err),
                }
            }
            if let Some(err) = svg_err
                && spec.series.is_empty()
                && spec.categories.is_empty()
            {
                return Some(Err(err));
            }
            return Some(Ok(FenceBlockDocument {
                canonical: caps.canonical.to_string(),
                output_kind: caps.output_kind,
                blocks: vec![FenceBlock::Chart(Box::new(spec))],
            }));
        }
        if let Some(Err(err)) = svg_res {
            return Some(Err(err));
        }
    }
    if caps.produces_svg {
        let svg_res = match theme {
            Some(t) => render_fence_svg_with_theme(source, info, t),
            None => render_fence_svg(source, info),
        };
        if let Some(res) = svg_res {
            return Some(res.map(|fence_svg| {
                let (width, height) = parse_svg_dimensions(&fence_svg.svg);
                let alt = (!fence_svg.alt.trim().is_empty())
                    .then_some(fence_svg.alt)
                    .or_else(|| caps.default_alt.as_deref().map(str::to_owned));
                FenceBlockDocument {
                    canonical: caps.canonical.to_string(),
                    output_kind: caps.output_kind,
                    blocks: vec![FenceBlock::Svg {
                        svg: fence_svg.svg,
                        width,
                        height,
                        alt,
                        caption: fence_svg.caption,
                    }],
                }
            }));
        }
    }

    let (html_res, captured) = crate::disclosure::with_block_capture(|| match theme {
        Some(t) => render_fence_with_theme(source, info, t),
        None => render_fence(source, info),
    });
    let html_res = html_res?;
    Some(html_res.map(|html| {
        let blocks = captured
            .filter(|b| !b.is_empty())
            .unwrap_or_else(|| html_to_blocks(&html));
        FenceBlockDocument {
            canonical: caps.canonical.to_string(),
            output_kind: caps.output_kind,
            blocks,
        }
    }))
}

/// Extract pixel `width` and `height` attributes (or `viewBox` dimensions) from an SVG fragment.
pub fn parse_svg_dimensions(svg: &str) -> (Option<u32>, Option<u32>) {
    if svg.len() > 2 * 1024 * 1024 {
        return (None, None);
    }
    let doc = match crate::fence::parse_xml(svg, 65_536) {
        Ok(doc) => doc,
        Err(_) => return (None, None),
    };
    let root = doc.root_element();
    let parse_len = |raw: &str| -> Option<u32> {
        let s = raw.trim();
        let num = s.trim_end_matches("px").trim_end_matches("pt").trim();
        let val = num.parse::<f64>().ok()?;
        (val.is_finite() && val > 0.0).then_some(val.round() as u32)
    };
    let mut w = root.attribute("width").and_then(parse_len);
    let mut h = root.attribute("height").and_then(parse_len);
    if (w.is_none() || h.is_none())
        && let Some(vb) = root.attribute("viewBox")
    {
        let parts: Vec<f64> = vb
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f64>().ok())
            .collect();
        if parts.len() == 4 {
            if w.is_none() && parts[2].is_finite() && parts[2] > 0.0 {
                w = Some(parts[2].round() as u32);
            }
            if h.is_none() && parts[3].is_finite() && parts[3] > 0.0 {
                h = Some(parts[3].round() as u32);
            }
        }
    }
    (w, h)
}

fn normalize_html_for_xml(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi_rel) = html[i..].find(';')
                && semi_rel > 1
                && semi_rel <= 12
            {
                let entity = &html[i + 1..i + semi_rel];
                let replacement = match entity {
                    "amp" | "lt" | "gt" | "quot" | "apos" => None,
                    "nbsp" => Some("&#160;"),
                    "mdash" => Some("&#8212;"),
                    "ndash" => Some("&#8211;"),
                    "hellip" => Some("&#8230;"),
                    "copy" => Some("&#169;"),
                    "times" => Some("&#215;"),
                    "larr" => Some("&#8592;"),
                    "rarr" => Some("&#8594;"),
                    "uarr" => Some("&#8593;"),
                    "darr" => Some("&#8595;"),
                    "bull" => Some("&#8226;"),
                    _ if entity.starts_with('#') => None,
                    _ => Some("&amp;"),
                };
                if let Some(rep) = replacement {
                    if rep == "&amp;" {
                        out.push_str("&amp;");
                        i += 1;
                    } else {
                        out.push_str(rep);
                        i += semi_rel + 1;
                    }
                    continue;
                }
            }
            out.push('&');
            i += 1;
            continue;
        }
        if bytes[i] == b'<'
            && let Some(tag_end) = find_tag_end(bytes, i)
        {
            let tag = &html[i..=tag_end];
            if tag.starts_with("<!--") || tag.starts_with("</") {
                out.push_str(tag);
            } else {
                out.push_str(&normalize_opening_tag(tag));
            }
            i = tag_end + 1;
            continue;
        }
        let ch = html[i..].chars().next().expect("valid utf8");
        out.push(ch);
        i += ch.len_utf8();
    }
    format!("<root>{out}</root>")
}

fn find_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes[start..].starts_with(b"<!--") {
        let rel = bytes[start + 4..].windows(3).position(|w| w == b"-->")?;
        return Some(start + 4 + rel + 2);
    }
    let mut i = start + 1;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

fn normalize_opening_tag(tag: &str) -> String {
    let inner = &tag[1..tag.len() - 1];
    let self_closing = inner.trim_end().ends_with('/');
    let body = if self_closing {
        inner
            .trim_end()
            .strip_suffix('/')
            .unwrap_or(inner)
            .trim_end()
    } else {
        inner.trim_end()
    };
    let name_end = body
        .find(|c: char| c.is_whitespace() || c == '/')
        .unwrap_or(body.len());
    let name = &body[..name_end];
    let lower = name.to_ascii_lowercase();
    let is_void = matches!(
        lower.as_str(),
        "br" | "hr" | "img" | "input" | "meta" | "link" | "col" | "area" | "base" | "source"
    );
    let mut attrs = body[name_end..].to_owned();
    for bool_attr in [
        "open", "checked", "disabled", "readonly", "selected", "hidden",
    ] {
        let needle_sp = format!(" {bool_attr}");
        if attrs.ends_with(&needle_sp) {
            attrs.push_str(&format!("=\"{bool_attr}\""));
        }
        let needle_mid = format!(" {bool_attr} ");
        if attrs.contains(&needle_mid) {
            attrs = attrs.replace(&needle_mid, &format!(" {bool_attr}=\"{bool_attr}\" "));
        }
    }
    if is_void || self_closing {
        format!("<{name}{attrs}/>")
    } else {
        format!("<{name}{attrs}>")
    }
}

pub(crate) fn html_to_blocks(html: &str) -> Vec<FenceBlock> {
    let wrapped = normalize_html_for_xml(html);
    let Ok(doc) = crate::fence::parse_xml(&wrapped, 65_536) else {
        let plain = strip_tags(html);
        if plain.is_empty() {
            return Vec::new();
        }
        return vec![FenceBlock::Paragraph {
            inlines: vec![FenceInline::Text {
                text: plain.clone(),
            }],
            text: plain,
        }];
    };
    let mut blocks = Vec::new();
    collect_blocks(doc.root_element(), &mut blocks);
    blocks
}

fn collect_blocks(node: roxmltree::Node<'_, '_>, out: &mut Vec<FenceBlock>) {
    for child in node.children().filter(|c| c.is_element()) {
        let name = child.tag_name().name();
        match name {
            "table" => {
                if let Some(mut tbl) = extract_table(child) {
                    if let FenceBlock::Table { caption, .. } = &mut tbl
                        && let (Some(FenceBlock::Heading { text: prev, .. }), Some(cap)) =
                            (out.last(), caption.as_deref())
                        && prev == cap
                    {
                        *caption = None;
                    }
                    out.push(tbl);
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name[1..].parse::<u8>().unwrap_or(3).clamp(1, 6);
                let text = normalized_plain_text(child);
                if !text.is_empty() {
                    out.push(FenceBlock::Heading { level, text });
                }
            }
            "figcaption" => {
                let text = normalized_plain_text(child);
                if !text.is_empty() {
                    out.push(FenceBlock::Heading { level: 3, text });
                }
            }
            "dl" => {
                if let Some(tbl) = extract_dl_table(child) {
                    out.push(tbl);
                }
            }
            "ul" | "ol" => {
                let ordered = name == "ol";
                let mut items = Vec::new();
                for li in child
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "li")
                {
                    let mut inlines = Vec::new();
                    extract_inlines(li, &mut inlines);
                    trim_inlines(&mut inlines);
                    if !inlines.is_empty() {
                        items.push(inlines);
                    }
                }
                if !items.is_empty() {
                    out.push(FenceBlock::List { ordered, items });
                }
            }
            "pre" => {
                let code_node = child
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "code")
                    .unwrap_or(child);
                let language = code_node
                    .attribute("class")
                    .and_then(|cls| {
                        cls.split_whitespace()
                            .find_map(|c| c.strip_prefix("language-"))
                    })
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let mut raw = String::new();
                collect_raw_text(code_node, &mut raw);
                let text = raw.trim_end_matches(['\r', '\n']).to_owned();
                if !text.is_empty() {
                    out.push(FenceBlock::Code { language, text });
                }
            }
            "aside" if has_class(child, "callout") => {
                let kind = child
                    .attribute("class")
                    .and_then(|cls| {
                        cls.split_whitespace()
                            .find_map(|c| c.strip_prefix("callout-"))
                    })
                    .unwrap_or("note")
                    .to_owned();
                let mut title = None;
                let mut inner_blocks = Vec::new();
                for sub in child.children().filter(|c| c.is_element()) {
                    if sub.tag_name().name() == "p" && has_class(sub, "callout-title") {
                        let t = normalized_plain_text(sub);
                        if !t.is_empty() {
                            title = Some(t);
                        }
                    } else {
                        collect_single_or_descend(sub, &mut inner_blocks);
                    }
                }
                out.push(FenceBlock::Callout {
                    kind,
                    title,
                    blocks: inner_blocks,
                });
            }
            "details" if has_class(child, "source") => {
                // Source disclosure wrappers duplicate structured blocks already extracted.
            }
            "details" => {
                for sub in child.children().filter(|c| c.is_element()) {
                    if sub.tag_name().name() == "summary" {
                        let t = normalized_plain_text(sub);
                        if !t.is_empty() {
                            out.push(FenceBlock::Heading { level: 4, text: t });
                        }
                    } else {
                        collect_single_or_descend(sub, out);
                    }
                }
            }
            "p" => {
                let mut inlines = Vec::new();
                extract_inlines(child, &mut inlines);
                trim_inlines(&mut inlines);
                let text = inlines_to_plain_text(&inlines);
                if !text.is_empty() {
                    out.push(FenceBlock::Paragraph { inlines, text });
                }
            }
            "svg" => {
                let start = child.range().start;
                let end = child.range().end;
                let src = child.document().input_text();
                let svg = src[start..end].to_owned();
                let (width, height) = parse_svg_dimensions(&svg);
                let alt = child.attribute("aria-label").map(str::to_owned);
                out.push(FenceBlock::Svg {
                    svg,
                    width,
                    height,
                    alt,
                    caption: None,
                });
            }
            _ => collect_blocks(child, out),
        }
    }
}

fn collect_single_or_descend(node: roxmltree::Node<'_, '_>, out: &mut Vec<FenceBlock>) {
    let mut single_wrapper = false;
    match node.tag_name().name() {
        "table" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "figcaption" | "dl" | "ul" | "ol"
        | "pre" | "aside" | "details" | "p" | "svg" => {
            single_wrapper = true;
        }
        _ => {}
    }
    if single_wrapper {
        let parent = node.parent();
        let _ = parent;
        // Re-use collect_blocks on a slice by matching directly on this node:
        match node.tag_name().name() {
            "table" => {
                if let Some(tbl) = extract_table(node) {
                    out.push(tbl);
                }
            }
            "p" => {
                let mut inlines = Vec::new();
                extract_inlines(node, &mut inlines);
                trim_inlines(&mut inlines);
                let text = inlines_to_plain_text(&inlines);
                if !text.is_empty() {
                    out.push(FenceBlock::Paragraph { inlines, text });
                }
            }
            "pre" => {
                let mut raw = String::new();
                collect_raw_text(node, &mut raw);
                let text = raw.trim_end_matches(['\r', '\n']).to_owned();
                if !text.is_empty() {
                    out.push(FenceBlock::Code {
                        language: None,
                        text,
                    });
                }
            }
            "ul" | "ol" => {
                let ordered = node.tag_name().name() == "ol";
                let mut items = Vec::new();
                for li in node
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "li")
                {
                    let mut inlines = Vec::new();
                    extract_inlines(li, &mut inlines);
                    trim_inlines(&mut inlines);
                    if !inlines.is_empty() {
                        items.push(inlines);
                    }
                }
                if !items.is_empty() {
                    out.push(FenceBlock::List { ordered, items });
                }
            }
            _ => collect_blocks(node, out),
        }
    } else {
        collect_blocks(node, out);
    }
}

fn extract_table(table: roxmltree::Node<'_, '_>) -> Option<FenceBlock> {
    let caption = table
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "caption")
        .map(normalized_plain_text)
        .filter(|s| !s.is_empty());

    let mut headers: Vec<FenceTableCell> = Vec::new();
    let mut rows: Vec<Vec<FenceTableCell>> = Vec::new();

    for section in table.children().filter(|c| c.is_element()) {
        match section.tag_name().name() {
            "thead" => {
                if let Some(tr) = section
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "tr")
                {
                    headers = extract_row_cells(tr, true);
                }
            }
            "tbody" | "tfoot" => {
                for tr in section
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "tr")
                {
                    let cells = extract_row_cells(tr, false);
                    if !cells.is_empty() {
                        rows.push(cells);
                    }
                }
            }
            "tr" => {
                let all_th = section
                    .children()
                    .filter(|c| c.is_element() && matches!(c.tag_name().name(), "th" | "td"))
                    .all(|c| c.tag_name().name() == "th");
                let cells = extract_row_cells(section, all_th && headers.is_empty());
                if !cells.is_empty() {
                    if headers.is_empty() && all_th {
                        headers = cells;
                    } else {
                        rows.push(cells);
                    }
                }
            }
            _ => {}
        }
    }

    if headers.is_empty() && rows.is_empty() {
        return None;
    }
    if headers.is_empty() {
        headers = rows.remove(0);
    }
    Some(FenceBlock::Table {
        caption,
        headers,
        rows,
    })
}

fn extract_row_cells(tr: roxmltree::Node<'_, '_>, force_header: bool) -> Vec<FenceTableCell> {
    tr.children()
        .filter(|c| c.is_element() && matches!(c.tag_name().name(), "th" | "td"))
        .map(|cell| {
            let mut inlines = Vec::new();
            extract_inlines(cell, &mut inlines);
            trim_inlines(&mut inlines);
            let text = inlines_to_plain_text(&inlines);
            let colspan = cell
                .attribute("colspan")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|&n| n >= 1)
                .unwrap_or(1);
            let rowspan = cell
                .attribute("rowspan")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|&n| n >= 1)
                .unwrap_or(1);
            let is_header = force_header || cell.tag_name().name() == "th";
            let align = extract_cell_align(cell);
            let width_hint = extract_cell_width(cell);
            let (role, tone) = extract_cell_role_and_tone(cell);
            FenceTableCell {
                inlines,
                text,
                colspan,
                rowspan,
                is_header,
                align,
                width_hint,
                role,
                tone,
            }
        })
        .collect()
}

fn extract_cell_align(cell: roxmltree::Node<'_, '_>) -> Option<FenceTableAlign> {
    let parse_tok = |raw: &str| match raw.trim().to_ascii_lowercase().as_str() {
        "left" | "start" => Some(FenceTableAlign::Left),
        "center" | "middle" => Some(FenceTableAlign::Center),
        "right" | "end" => Some(FenceTableAlign::Right),
        _ => None,
    };
    if let Some(a) = cell.attribute("align").and_then(parse_tok) {
        return Some(a);
    }
    extract_style_prop(cell.attribute("style")?, "text-align").and_then(parse_tok)
}

fn extract_cell_width(cell: roxmltree::Node<'_, '_>) -> Option<String> {
    if let Some(w) = cell
        .attribute("width")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(w.to_owned());
    }
    extract_style_prop(cell.attribute("style")?, "width").map(str::to_owned)
}

fn extract_style_prop<'a>(style: &'a str, prop: &str) -> Option<&'a str> {
    for decl in style.split(';') {
        if let Some((k, v)) = decl.split_once(':')
            && k.trim().eq_ignore_ascii_case(prop)
        {
            let val = v.trim();
            if !val.is_empty() {
                return Some(val);
            }
        }
    }
    None
}

fn map_tone_token(raw: &str) -> Option<FenceCellTone> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" | "high" | "error" | "fail" | "failed" | "danger" | "invalid" | "mismatch"
        | "revoked" => Some(FenceCellTone::Danger),
        "medium" | "warn" | "warning" | "caution" | "pending" | "unverified" | "partial" => {
            Some(FenceCellTone::Warning)
        }
        "low" | "ok" | "pass" | "passed" | "success" | "verified" | "valid" | "good" | "match" => {
            Some(FenceCellTone::Success)
        }
        "info" | "note" | "informational" => Some(FenceCellTone::Info),
        "muted" | "none" | "n/a" | "disabled" => Some(FenceCellTone::Muted),
        _ => None,
    }
}

fn extract_cell_role_and_tone(cell: roxmltree::Node<'_, '_>) -> (Option<String>, FenceCellTone) {
    let mut role: Option<String> = None;
    let mut tone = FenceCellTone::Neutral;

    let mut inspect = |node: roxmltree::Node<'_, '_>| {
        if let Some(sev) = node.attribute("data-severity") {
            if role.is_none() {
                role = Some("severity".to_owned());
            }
            if tone == FenceCellTone::Neutral
                && let Some(mapped) = map_tone_token(sev)
            {
                tone = mapped;
            }
        }
        if let Some(status) = node.attribute("data-status") {
            if role.is_none() {
                role = Some("status".to_owned());
            }
            if tone == FenceCellTone::Neutral
                && let Some(mapped) = map_tone_token(status)
            {
                tone = mapped;
            }
        }
        if let Some(cls) = node.attribute("class") {
            for tok in cls.split_whitespace() {
                let lower = tok.to_ascii_lowercase();
                if role.is_none() {
                    if lower.contains("severity") {
                        role = Some("severity".to_owned());
                    } else if lower.contains("status") {
                        role = Some("status".to_owned());
                    } else if lower.contains("badge") || lower.contains("pill") {
                        role = Some("badge".to_owned());
                    }
                }
                if tone == FenceCellTone::Neutral {
                    for part in lower.split(['-', '_']) {
                        if let Some(mapped) = map_tone_token(part) {
                            tone = mapped;
                            break;
                        }
                    }
                }
            }
        }
    };

    inspect(cell);
    for child in cell.children().filter(|c| c.is_element()) {
        if matches!(child.tag_name().name(), "span" | "em" | "strong" | "mark") {
            inspect(child);
        }
    }
    (role, tone)
}

fn extract_dl_table(dl: roxmltree::Node<'_, '_>) -> Option<FenceBlock> {
    let mut rows = Vec::new();
    let mut pending_term: Option<FenceTableCell> = None;
    for child in dl.children().filter(|c| c.is_element()) {
        match child.tag_name().name() {
            "dt" => {
                let mut inlines = Vec::new();
                extract_inlines(child, &mut inlines);
                trim_inlines(&mut inlines);
                let text = inlines_to_plain_text(&inlines);
                pending_term = Some(FenceTableCell {
                    inlines,
                    text,
                    colspan: 1,
                    rowspan: 1,
                    is_header: true,
                    align: None,
                    width_hint: None,
                    role: None,
                    tone: FenceCellTone::Neutral,
                });
            }
            "dd" => {
                let mut inlines = Vec::new();
                extract_inlines(child, &mut inlines);
                trim_inlines(&mut inlines);
                let text = inlines_to_plain_text(&inlines);
                let val_cell = FenceTableCell {
                    inlines,
                    text,
                    colspan: 1,
                    rowspan: 1,
                    is_header: false,
                    align: None,
                    width_hint: None,
                    role: None,
                    tone: FenceCellTone::Neutral,
                };
                let term_cell = pending_term
                    .take()
                    .unwrap_or_else(|| FenceTableCell::plain("", true));
                rows.push(vec![term_cell, val_cell]);
            }
            _ => {}
        }
    }
    if rows.is_empty() {
        return None;
    }
    Some(FenceBlock::Table {
        caption: None,
        headers: vec![
            FenceTableCell::plain("Term", true),
            FenceTableCell::plain("Value", true),
        ],
        rows,
    })
}

fn extract_inlines(node: roxmltree::Node<'_, '_>, out: &mut Vec<FenceInline>) {
    for child in node.children() {
        if child.is_text() {
            if let Some(t) = child.text() {
                let normalized = collapse_ws(t);
                if !normalized.is_empty() {
                    push_text(out, &normalized);
                }
            }
            continue;
        }
        if !child.is_element() {
            continue;
        }
        match child.tag_name().name() {
            "br" => out.push(FenceInline::LineBreak),
            "strong" | "b" => {
                let mut children = Vec::new();
                extract_inlines(child, &mut children);
                if !children.is_empty() {
                    out.push(FenceInline::Strong { children });
                }
            }
            "em" | "i" => {
                let mut children = Vec::new();
                extract_inlines(child, &mut children);
                if !children.is_empty() {
                    out.push(FenceInline::Emphasis { children });
                }
            }
            "u" => {
                let mut children = Vec::new();
                extract_inlines(child, &mut children);
                if !children.is_empty() {
                    out.push(FenceInline::Underline { children });
                }
            }
            "sup" => {
                let mut children = Vec::new();
                extract_inlines(child, &mut children);
                if !children.is_empty() {
                    out.push(FenceInline::Superscript { children });
                }
            }
            "sub" => {
                let mut children = Vec::new();
                extract_inlines(child, &mut children);
                if !children.is_empty() {
                    out.push(FenceInline::Subscript { children });
                }
            }
            "ruby" => {
                let mut base = String::new();
                let mut ruby = String::new();
                for part in child.children() {
                    if part.is_text() {
                        if let Some(t) = part.text() {
                            base.push_str(t);
                        }
                    } else if part.is_element() {
                        match part.tag_name().name() {
                            "rt" => collect_raw_text(part, &mut ruby),
                            "rp" => {}
                            _ => collect_raw_text(part, &mut base),
                        }
                    }
                }
                let base = base.trim().to_owned();
                let ruby = ruby.trim().to_owned();
                if !base.is_empty() {
                    if ruby.is_empty() {
                        push_text(out, &base);
                    } else {
                        out.push(FenceInline::Ruby { base, ruby });
                    }
                }
            }
            "math" => {
                let tex = child
                    .attribute("data-tex")
                    .or_else(|| child.attribute("alttext"))
                    .map(str::to_owned)
                    .unwrap_or_else(|| normalized_plain_text(child));
                let display = child.attribute("display") == Some("block");
                if !tex.is_empty() {
                    out.push(FenceInline::Math { tex, display });
                }
            }
            "code" | "kbd" => {
                let mut raw = String::new();
                collect_raw_text(child, &mut raw);
                if !raw.is_empty() {
                    out.push(FenceInline::Code { text: raw });
                }
            }
            "ins" => {
                let mut children = Vec::new();
                extract_inlines(child, &mut children);
                if !children.is_empty() {
                    out.push(FenceInline::Ins { children });
                }
            }
            "del" | "s" => {
                let mut children = Vec::new();
                extract_inlines(child, &mut children);
                if !children.is_empty() {
                    out.push(FenceInline::Del { children });
                }
            }
            "a" => {
                let href = child.attribute("href").unwrap_or("").to_owned();
                let id = child.attribute("id").unwrap_or("").to_owned();
                let mut children = Vec::new();
                extract_inlines(child, &mut children);
                if !href.is_empty() {
                    if !children.is_empty() {
                        out.push(FenceInline::Link { href, children });
                    }
                } else if !id.is_empty() {
                    out.push(FenceInline::Anchor { id, children });
                } else if !children.is_empty() {
                    out.extend(children);
                }
            }
            "span" => {
                if let Some(tex) = child.attribute("data-tex") {
                    let display = child.attribute("data-display") == Some("block");
                    out.push(FenceInline::Math {
                        tex: tex.to_owned(),
                        display,
                    });
                } else if let Some(id) = child.attribute("id").filter(|s| !s.is_empty()) {
                    let mut children = Vec::new();
                    extract_inlines(child, &mut children);
                    out.push(FenceInline::Anchor {
                        id: id.to_owned(),
                        children,
                    });
                } else {
                    extract_inlines(child, out);
                }
            }
            "li" => {
                if !out.is_empty() && !matches!(out.last(), Some(FenceInline::LineBreak)) {
                    out.push(FenceInline::LineBreak);
                }
                push_text(out, "• ");
                extract_inlines(child, out);
            }
            _ => extract_inlines(child, out),
        }
    }
}

fn push_text(out: &mut Vec<FenceInline>, text: &str) {
    if let Some(FenceInline::Text { text: last }) = out.last_mut() {
        last.push_str(text);
    } else {
        out.push(FenceInline::Text {
            text: text.to_owned(),
        });
    }
}

fn collapse_ws(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = false;
    for ch in input.chars() {
        if ch == '\n' || ch == '\r' || ch == '\t' || ch == ' ' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

fn trim_inlines(inlines: &mut Vec<FenceInline>) {
    while let Some(first) = inlines.first_mut() {
        match first {
            FenceInline::Text { text } => {
                let trimmed = text.trim_start();
                if trimmed.is_empty() {
                    inlines.remove(0);
                } else {
                    if trimmed.len() != text.len() {
                        *text = trimmed.to_owned();
                    }
                    break;
                }
            }
            FenceInline::LineBreak => {
                inlines.remove(0);
            }
            _ => break,
        }
    }
    while let Some(last) = inlines.last_mut() {
        match last {
            FenceInline::Text { text } => {
                let trimmed = text.trim_end();
                if trimmed.is_empty() {
                    inlines.pop();
                } else {
                    if trimmed.len() != text.len() {
                        *text = trimmed.to_owned();
                    }
                    break;
                }
            }
            FenceInline::LineBreak => {
                inlines.pop();
            }
            _ => break,
        }
    }
}

fn inlines_to_plain_text(inlines: &[FenceInline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            FenceInline::Text { text } | FenceInline::Code { text } => out.push_str(text),
            FenceInline::Math { tex, .. } => out.push_str(tex),
            FenceInline::Ruby { base, .. } => out.push_str(base),
            FenceInline::Strong { children }
            | FenceInline::Emphasis { children }
            | FenceInline::Underline { children }
            | FenceInline::Superscript { children }
            | FenceInline::Subscript { children }
            | FenceInline::Ins { children }
            | FenceInline::Del { children }
            | FenceInline::Link { children, .. }
            | FenceInline::Anchor { children, .. } => {
                out.push_str(&inlines_to_plain_text(children));
            }
            FenceInline::LineBreak => out.push('\n'),
        }
    }
    out
}

fn collect_raw_text(node: roxmltree::Node<'_, '_>, out: &mut String) {
    if node.is_text() {
        if let Some(t) = node.text() {
            out.push_str(t);
        }
        return;
    }
    if node.is_element() && node.tag_name().name() == "br" {
        out.push('\n');
        return;
    }
    for child in node.children() {
        collect_raw_text(child, out);
    }
}

fn normalized_plain_text(node: roxmltree::Node<'_, '_>) -> String {
    let mut raw = String::new();
    collect_raw_text(node, &mut raw);
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has_class(node: roxmltree::Node<'_, '_>, class: &str) -> bool {
    node.attribute("class")
        .is_some_and(|c| c.split_whitespace().any(|tok| tok == class))
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(all(test, feature = "spec-core"))]
mod tests {
    use super::*;

    #[test]
    fn disclosure_capture_populates_blocks_for_spec_fences() {
        let cases = [
            (
                "openapi layout=tree",
                "openapi: 3.1.0\ninfo:\n  title: Demo API\n  version: 1.0.0\npaths:\n  /ping:\n    get:\n      summary: Ping\n",
            ),
            (
                "oscal preview",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/fixtures/specs/oscal-catalog.yaml"
                )),
            ),
            ("cron preview", "0 9 * * 1-5 /usr/local/bin/backup.sh\n"),
            (
                "dockerfile preview",
                "FROM rust:1.85-slim\nRUN cargo --version\n",
            ),
            (
                "dcat",
                "title: Sample Dataset\npublisher: Digital Agency\ndistribution:\n  - title: CSV\n    format: CSV\n",
            ),
        ];

        for (info, source) in cases {
            let (html, captured) =
                crate::disclosure::with_block_capture(|| render_fence(source, info));
            assert!(
                matches!(html, Some(Ok(_))),
                "expected `{info}` fence to render ok, got {html:?}"
            );
            let blocks = captured
                .unwrap_or_else(|| panic!("expected direct disclosure capture for `{info}` fence"));
            assert!(
                !blocks.is_empty(),
                "captured blocks should be non-empty for `{info}`"
            );
            let doc = render_fence_blocks(source, info)
                .expect("recognized fence")
                .expect("renders blocks");
            assert_eq!(doc.blocks, blocks, "mismatch for `{info}`");
        }
    }
}

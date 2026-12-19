// SPDX-License-Identifier: MIT OR Apache-2.0

//! Public layout intermediate representation types and shared pagination helpers.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    box_tree::{BoxId, BoxKind, LogicalBoxTree},
    css::values::{ContentItem, ContentValue, PageSize, parse_length_percentage},
    font::{FontId, ShapedGlyph},
    inline::{PaintColor, ShapedLine, parse_css_paint_color},
    style::{FootnotePolicy, PageMarks, PhysicalEdges},
};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct RectPt {
    /// Left edge (`pt`).
    pub x: f32,
    /// Top edge (`pt`).
    pub y: f32,
    /// Width (`pt`).
    pub w: f32,
    /// Height (`pt`).
    pub h: f32,
}

/// Supported embedded raster image formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ImageFormat {
    /// PNG bitmap.
    Png,
    /// JPEG bitmap.
    Jpeg,
    /// WebP bitmap.
    Webp,
}

/// Semantic structure tag attached to a [`DrawItem`] for Tagged PDF export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SemanticTag {
    /// Root document container.
    Document,
    /// Heading level `1..=6`.
    Heading(u8),
    /// Paragraph block.
    Paragraph,
    /// List container.
    List,
    /// List item.
    ListItem,
    /// Block quote.
    BlockQuote,
    /// Code block.
    Code,
    /// Table container.
    Table,
    /// Table row.
    TableRow,
    /// Table header cell (`th`).
    TableHeaderCell,
    /// Table data cell (`td`).
    TableDataCell,
    /// Figure / diagram / image with optional alternate text.
    Figure {
        /// Alternative text description.
        alt: String,
    },
    /// Footnote content rendered in the `@footnote` area.
    Footnote,
    /// Generic section container.
    Section,
    /// Decorative or pagination artifact (running headers/footers, rules, watermarks).
    Artifact,
}

/// Low-level drawing primitive emitted by the paginator onto a [`PageFragment`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum DrawItem {
    /// Filled and/or stroked axis-aligned rectangle.
    Rect {
        /// Rectangle bounds in points (`pt`).
        rect: RectPt,
        /// Optional fill color.
        fill: Option<PaintColor>,
        /// Optional `(color, width_pt)` stroke.
        stroke: Option<(PaintColor, f32)>,
    },
    /// Stroked straight line segment.
    Line {
        /// Start X (`pt`).
        x1: f32,
        /// Start Y (`pt`).
        y1: f32,
        /// End X (`pt`).
        x2: f32,
        /// End Y (`pt`).
        y2: f32,
        /// Stroke color.
        color: PaintColor,
        /// Stroke width (`pt`).
        width_pt: f32,
    },
    /// Positioned font-homogeneous shaped text run.
    TextRun {
        /// Left origin X (`pt`).
        x: f32,
        /// Baseline Y (`pt`, measured downward from top edge of page).
        baseline_y: f32,
        /// Font face identifier inside [`crate::font::FontBundle`].
        font_id: FontId,
        /// Font size (`pt`).
        font_size_pt: f32,
        /// Foreground fill color.
        color: PaintColor,
        /// Original UTF-8 string covered by this run.
        text: String,
        /// Shaped glyph sequence.
        glyphs: Vec<ShapedGlyph>,
        /// Horizontal advance width (`pt`), or vertical span for upright vertical runs.
        advance_pt: f32,
        /// Clockwise rotation angle around `(x, baseline_y)` in degrees (`0.0` normal, `90.0` vertical sideways).
        rotation_deg: f32,
        /// Optional hyperlink URL.
        href: Option<String>,
    },
    /// Vector SVG artwork rendered via `krilla-svg`.
    Svg {
        /// Target bounding box (`pt`).
        rect: RectPt,
        /// Raw UTF-8 SVG XML bytes.
        svg_bytes: Vec<u8>,
    },
    /// Embedded raster bitmap image.
    RasterImage {
        /// Target bounding box (`pt`).
        rect: RectPt,
        /// Encoded image bytes.
        data: Vec<u8>,
        /// Source bitmap format.
        format: ImageFormat,
    },
}

/// A [`DrawItem`] paired with its PDF [`SemanticTag`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaggedDrawItem {
    /// Semantic accessibility tag.
    pub tag: SemanticTag,
    /// Drawing primitive.
    pub item: DrawItem,
}

/// PDF outline / bookmark entry recorded during pagination.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OutlineEntry {
    /// Heading level (`1..=6`).
    pub level: u8,
    /// Plain heading title text.
    pub title: String,
    /// 0-based page index in [`FragmentTree::pages`].
    pub page_index: usize,
    /// Top Y coordinate (`pt`) on the target page.
    pub y_pt: f32,
    /// Optional HTML anchor `id`.
    pub html_id: Option<String>,
}

/// Recorded anchor target location for cross-references and `target-counter()`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct AnchorTarget {
    /// 0-based physical page index in [`FragmentTree::pages`].
    pub page_index: usize,
    /// Logical display page number (reflects `counter-reset: page N`).
    pub display_page_number: usize,
    /// Top Y coordinate (`pt`).
    pub y_pt: f32,
}

/// Multi-pass pagination convergence metadata (`target-counter()`, `counter(pages)`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ConvergenceInfo {
    /// Total pagination passes executed (`>= 1`).
    pub passes: usize,
    /// Whether page counts and anchor targets stabilized before the pass cap.
    pub converged: bool,
}

/// One laid-out physical page with resolved dimensions, margins, and draw items.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageFragment {
    /// 1-based physical page sequence number.
    pub page_number: usize,
    /// Logical display page number (reflects `counter-reset: page N`).
    pub display_page_number: usize,
    /// Named page selector active on this page, if any.
    pub page_name: Option<String>,
    /// Physical trim page size (`pt`).
    pub size: PageSize,
    /// Physical page margins (`pt`).
    pub margin_pt: PhysicalEdges<f32>,
    /// Commercial print bleed allowance outside the trim box (`pt`).
    pub bleed_pt: f32,
    /// Commercial print crop/registration mark flags.
    pub marks: PageMarks,
    /// Ordered draw items (background watermark first, running headers/footers last).
    pub items: Vec<TaggedDrawItem>,
}

/// Complete paginated intermediate representation ready for PDF/SVG/raster backends.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FragmentTree {
    /// Ordered physical pages.
    pub pages: Vec<PageFragment>,
    /// Document outline entries collected from headings.
    pub outlines: Vec<OutlineEntry>,
    /// Anchor coordinates keyed deterministically by HTML `id`.
    pub anchors: BTreeMap<String, AnchorTarget>,
    /// Multi-pass convergence status for cross-references and page totals.
    pub convergence: ConvergenceInfo,
}

#[derive(Debug, Clone)]
pub(super) struct PreparedFootnote {
    pub(super) seq: usize,
    pub(super) box_id: BoxId,
    pub(super) policy: FootnotePolicy,
    pub(super) lines: Vec<ShapedLine>,
    pub(super) height_pt: f32,
}

pub(super) type SavedColumnState = (u8, f32, Option<(PaintColor, f32)>);

#[derive(Debug, Clone)]
pub(super) struct PreparedPageFloat {
    pub(super) height_pt: f32,
    pub(super) items: Vec<TaggedDrawItem>,
}

pub(super) fn shift_draw_items_y(items: &mut [TaggedDrawItem], dy: f32) {
    for ti in items {
        match &mut ti.item {
            DrawItem::Rect { rect, .. }
            | DrawItem::Svg { rect, .. }
            | DrawItem::RasterImage { rect, .. } => rect.y += dy,
            DrawItem::Line { y1, y2, .. } => {
                *y1 += dy;
                *y2 += dy;
            }
            DrawItem::TextRun { baseline_y, .. } => *baseline_y += dy,
        }
    }
}

pub(super) fn parse_column_rule(raw: &str) -> Option<(PaintColor, f32)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    let mut width_pt = 0.5_f32;
    let mut color = PaintColor::rgb(136, 136, 136);
    // Split on ASCII whitespace outside parentheses so `device-cmyk(...)` / `rgb(...)` stay intact.
    let mut tokens = Vec::new();
    let mut depth = 0usize;
    let mut start = None;
    for (idx, ch) in trimmed.char_indices() {
        match ch {
            '(' => {
                if start.is_none() {
                    start = Some(idx);
                }
                depth += 1;
            }
            ')' => {
                depth = depth.saturating_sub(1);
            }
            c if c.is_ascii_whitespace() && depth == 0 => {
                if let Some(s) = start.take() {
                    tokens.push(&trimmed[s..idx]);
                }
            }
            _ => {
                if start.is_none() {
                    start = Some(idx);
                }
            }
        }
    }
    if let Some(s) = start {
        tokens.push(&trimmed[s..]);
    }
    for tok in tokens {
        let lower = tok.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "none" | "hidden" | "solid" | "dashed" | "dotted" | "double"
        ) {
            if lower == "none" || lower == "hidden" {
                return None;
            }
            continue;
        }
        if let Some(c) = parse_css_paint_color(tok) {
            color = c;
        } else if let Some(pt) =
            parse_length_percentage(tok).and_then(|l| l.to_pt(12.0, 12.0, None))
        {
            width_pt = pt.max(0.25);
        } else if lower == "thin" {
            width_pt = 0.5;
        } else if lower == "medium" {
            width_pt = 1.0;
        } else if lower == "thick" {
            width_pt = 2.0;
        }
    }
    Some((color, width_pt))
}

pub(super) struct RawTableCell {
    pub(super) row: usize,
    pub(super) col: usize,
    pub(super) colspan: usize,
    pub(super) rowspan: usize,
    pub(super) is_header: bool,
    pub(super) box_id: BoxId,
}

pub(super) struct PlacedTableCell {
    pub(super) row: usize,
    pub(super) col: usize,
    pub(super) colspan: usize,
    pub(super) rowspan: usize,
    pub(super) is_header: bool,
    pub(super) box_id: BoxId,
    pub(super) lines: Vec<ShapedLine>,
}

pub(super) struct MeasuredTableSection {
    pub(super) row_count: usize,
    pub(super) row_heights: Vec<f32>,
    pub(super) cells: Vec<PlacedTableCell>,
}

pub(super) fn compute_row_groups(
    row_count: usize,
    cells: &[PlacedTableCell],
) -> Vec<std::ops::Range<usize>> {
    let mut groups = Vec::new();
    let mut r = 0usize;
    while r < row_count {
        let g_start = r;
        let mut g_end = r + 1;
        loop {
            let mut expanded = false;
            for c in cells {
                if c.row >= g_start && c.row < g_end && c.row + c.rowspan > g_end {
                    g_end = (c.row + c.rowspan).min(row_count);
                    expanded = true;
                }
            }
            if !expanded {
                break;
            }
        }
        groups.push(g_start..g_end);
        r = g_end;
    }
    groups
}

pub(super) fn resolve_target_id(
    target: &str,
    dom_node: Option<crate::dom::NodeId>,
    href: Option<&str>,
    dom: &crate::dom::Dom,
) -> Option<String> {
    let trimmed = target.trim();
    if let Some(pos) = trimmed.to_ascii_lowercase().find("attr(") {
        let rest = &trimmed[pos + "attr(".len()..];
        let end = rest.find(')').unwrap_or(rest.len());
        let attr_name = rest[..end].split_whitespace().next().unwrap_or("href");
        let raw_val = dom_node.and_then(|nid| dom.attr(nid, attr_name)).or(href)?;
        let id = raw_val.trim().trim_start_matches('#');
        return (!id.is_empty()).then(|| id.to_owned());
    }
    let id = trimmed
        .trim_matches(|c| matches!(c, '"' | '\''))
        .trim_start_matches('#');
    (!id.is_empty()).then(|| id.to_owned())
}

pub(super) trait DomClassExt {
    fn is_some_class(&self, node: Option<crate::dom::NodeId>, cls: &str) -> bool;
}

impl DomClassExt for crate::dom::Dom {
    fn is_some_class(&self, node: Option<crate::dom::NodeId>, cls: &str) -> bool {
        node.is_some_and(|nid| self.has_class(nid, cls))
    }
}

pub(super) fn eval_margin_box_content(
    content: &ContentValue,
    running_strings: &BTreeMap<String, String>,
    display_page: usize,
    total_pages: usize,
) -> String {
    let ContentValue::Items(items) = content else {
        return String::new();
    };
    let mut out = String::new();
    for item in items {
        match item {
            ContentItem::Text(t) => out.push_str(t),
            ContentItem::StringRef { name, .. } => {
                if let Some(v) = running_strings.get(name) {
                    out.push_str(v);
                }
            }
            ContentItem::Counter { name, .. } => match name.as_str() {
                "page" => out.push_str(&display_page.to_string()),
                "pages" => out.push_str(&total_pages.to_string()),
                _ => {}
            },
            _ => {}
        }
    }
    out
}

pub(super) fn contains_replaced(tree: &LogicalBoxTree, box_id: BoxId) -> bool {
    let b = tree.get(box_id);
    if matches!(b.kind, BoxKind::Replaced(_)) {
        return true;
    }
    if b.kind.is_block_level() {
        return false;
    }
    b.children.iter().any(|&cid| contains_replaced(tree, cid))
}

pub(super) fn collect_plain_text(tree: &LogicalBoxTree, box_id: BoxId) -> String {
    let mut out = String::new();
    append_plain_text(tree, box_id, &mut out);
    out
}

pub(super) fn append_plain_text(tree: &LogicalBoxTree, box_id: BoxId, out: &mut String) {
    let b = tree.get(box_id);
    match &b.kind {
        BoxKind::Text(t) => out.push_str(t),
        BoxKind::LineBreak => out.push('\n'),
        BoxKind::Footnote | BoxKind::Generated { .. } => {}
        _ => {
            for &cid in &b.children {
                append_plain_text(tree, cid, out);
            }
        }
    }
}

pub(super) fn strip_xml_tags(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut in_tag = false;
    for ch in xml.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

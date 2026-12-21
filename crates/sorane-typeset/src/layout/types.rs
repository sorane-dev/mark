// SPDX-License-Identifier: MIT OR Apache-2.0

//! Public layout intermediate representation types and shared pagination helpers.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    box_tree::{BoxId, BoxKind, LogicalBoxTree, ReplacedKind},
    counter_style::CounterStyleRegistry,
    css::values::{ContentItem, ContentValue, LengthPercentage, PageSize, parse_length_percentage},
    font::{FontId, ShapedGlyph},
    inline::{InlineSpan, PaintColor, ShapedLine, parse_css_paint_color},
    math::{MathBox, MathPathCmd, MathPrimitive},
    style::{ComputedStyle, FootnotePolicy, PageMarks, PhysicalEdges},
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

/// Vector path command used by [`DrawItem::Path`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum PathCommand {
    /// Move the current point without drawing.
    MoveTo {
        /// X coordinate (`pt`).
        x: f32,
        /// Y coordinate (`pt`).
        y: f32,
    },
    /// Draw a straight segment to `(x, y)`.
    LineTo {
        /// End X coordinate (`pt`).
        x: f32,
        /// End Y coordinate (`pt`).
        y: f32,
    },
    /// Draw a cubic Bezier segment.
    CubicTo {
        /// First control point X (`pt`).
        cx1: f32,
        /// First control point Y (`pt`).
        cy1: f32,
        /// Second control point X (`pt`).
        cx2: f32,
        /// Second control point Y (`pt`).
        cy2: f32,
        /// End X coordinate (`pt`).
        x: f32,
        /// End Y coordinate (`pt`).
        y: f32,
    },
    /// Close the current subpath.
    Close,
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

/// The axis covered by a semantic table header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum HeaderScope {
    /// Applies to cells in its column or column group.
    Column,
    /// Applies to cells in its row or row group.
    Row,
}

/// Position and span of a laid-out cell in its logical table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TableCellTag {
    /// Identity of the layout table.
    pub table: usize,
    /// Logical row across all table sections.
    pub row: usize,
    /// Logical column where the cell starts.
    pub column: usize,
    /// Number of columns occupied.
    pub colspan: usize,
    /// Number of rows occupied.
    pub rowspan: usize,
    /// Whether this is a header cell.
    pub header: bool,
    /// Header association from HTML scope or table position.
    pub header_scope: HeaderScope,
    /// Whether this is a visual repetition of the original header.
    pub repeated: bool,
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
    /// A cell belonging to a structured table and row.
    StructuredTableCell(TableCellTag),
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
    /// Filled and/or stroked axis-aligned rectangle with uniform rounded corners.
    RoundedRect {
        /// Rectangle bounds in points (`pt`).
        rect: RectPt,
        /// Corner radius in points (`pt`), clamped to `min(w, h) / 2`.
        radius_pt: f32,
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
    /// Filled and/or stroked vector path (used for math radicals and stretchy delimiters).
    Path {
        /// Ordered vector path commands in page coordinates (`pt`).
        commands: Vec<PathCommand>,
        /// Optional fill color.
        fill: Option<PaintColor>,
        /// Optional `(color, width_pt)` stroke.
        stroke: Option<(PaintColor, f32)>,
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

/// A layout finding attached to the final physical page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LayoutDiagnostic {
    /// One-based physical page.
    pub page: usize,
    /// Stable machine-readable reason.
    pub code: &'static str,
    /// "error" prevents strict export, "warning" is advisory.
    pub severity: &'static str,
    /// Human-readable details.
    pub message: String,
}

/// Complete paginated intermediate representation ready for PDF/SVG/raster backends.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FragmentTree {
    /// Findings from the final pagination pass only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<LayoutDiagnostic>,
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

/// Visual decoration descriptor for a container box that may fragment across pages or columns.
#[derive(Debug, Clone)]
pub(super) struct ContainerChromeSpec {
    pub(super) tag: SemanticTag,
    pub(super) fill: Option<PaintColor>,
    pub(super) stroke: Option<(PaintColor, f32)>,
    pub(super) accent_bar: Option<(PaintColor, f32)>,
    pub(super) radius_pt: f32,
    pub(super) pad_block_start: f32,
    pub(super) clone_decorations: bool,
}

/// Coordinate geometry for an active container frame in horizontal or vertical writing mode.
#[derive(Debug, Clone)]
pub(super) enum ActiveContainerAxis {
    Horizontal {
        left_offset_pt: f32,
        box_width_pt: Option<f32>,
        right_offset_pt: f32,
        start_y: f32,
    },
    Vertical {
        start_x: f32,
        top_indent_pt: f32,
    },
}

/// Stack entry tracking an open container box whose background/border/accent chrome spans breaks.
#[derive(Debug, Clone)]
pub(super) struct ActiveContainerFrame {
    pub(super) spec: ContainerChromeSpec,
    pub(super) axis: ActiveContainerAxis,
    pub(super) bg_insert_idx: usize,
    pub(super) is_first_fragment: bool,
}

/// Resolve a block/replaced box's horizontal `(box_x, box_w)` within `[avail_x, avail_x + avail_w]`,
/// honoring `width` (`inline_size`), `min-width`, `max-width`, and `margin-left`/`margin-right` (`auto` centering).
pub(super) fn resolve_horizontal_box_bounds(
    style: &ComputedStyle,
    avail_x: f32,
    avail_w: f32,
) -> (f32, f32) {
    let fs = style.font_size_pt.clamp(6.0, 48.0);
    let safe_avail = avail_w.max(24.0);
    let ml_auto = matches!(style.margin.inline_start, LengthPercentage::Auto);
    let mr_auto = matches!(style.margin.inline_end, LengthPercentage::Auto);
    let ml_pt = style
        .margin
        .inline_start
        .to_pt(fs, 12.0, Some(safe_avail))
        .unwrap_or(0.0)
        .max(0.0);
    let mr_pt = style
        .margin
        .inline_end
        .to_pt(fs, 12.0, Some(safe_avail))
        .unwrap_or(0.0)
        .max(0.0);

    let mut w = style
        .inline_size
        .to_pt(fs, 12.0, Some(safe_avail))
        .unwrap_or_else(|| (safe_avail - ml_pt - mr_pt).max(24.0));
    if let Some(max_w) = style
        .max_inline_size
        .and_then(|lp| lp.to_pt(fs, 12.0, Some(safe_avail)))
    {
        w = w.min(max_w);
    }
    if let Some(min_w) = style
        .min_inline_size
        .and_then(|lp| lp.to_pt(fs, 12.0, Some(safe_avail)))
    {
        w = w.max(min_w);
    }
    w = w.clamp(24.0, safe_avail);

    let box_x = if ml_auto && mr_auto {
        avail_x + ((safe_avail - w) * 0.5).max(0.0)
    } else if ml_auto {
        avail_x + (safe_avail - w - mr_pt).max(0.0)
    } else {
        avail_x + ml_pt
    };
    (box_x, w)
}

pub(super) fn shift_draw_items_y(items: &mut [TaggedDrawItem], dy: f32) {
    for ti in items {
        match &mut ti.item {
            DrawItem::Rect { rect, .. }
            | DrawItem::RoundedRect { rect, .. }
            | DrawItem::Svg { rect, .. }
            | DrawItem::RasterImage { rect, .. } => rect.y += dy,
            DrawItem::Line { y1, y2, .. } => {
                *y1 += dy;
                *y2 += dy;
            }
            DrawItem::Path { commands, .. } => {
                for cmd in commands {
                    match cmd {
                        PathCommand::MoveTo { y, .. } | PathCommand::LineTo { y, .. } => *y += dy,
                        PathCommand::CubicTo { cy1, cy2, y, .. } => {
                            *cy1 += dy;
                            *cy2 += dy;
                            *y += dy;
                        }
                        PathCommand::Close => {}
                    }
                }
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
    pub(super) header_scope: HeaderScope,
    pub(super) box_id: BoxId,
}

pub(super) struct PlacedTableCell {
    pub(super) row: usize,
    pub(super) col: usize,
    pub(super) colspan: usize,
    pub(super) rowspan: usize,
    pub(super) is_header: bool,
    pub(super) header_scope: HeaderScope,
    pub(super) box_id: BoxId,
    pub(super) lines: Vec<ShapedLine>,
}

pub(super) struct MeasuredTableSection<'a> {
    pub(super) row_ids: &'a [BoxId],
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

/// Per-page tracking record for GCPM running strings and running elements.
#[derive(Debug, Clone, Default)]
pub(in crate::layout) struct RunningEntry<T> {
    pub(in crate::layout) start: Option<T>,
    pub(in crate::layout) first: Option<T>,
    pub(in crate::layout) last: Option<T>,
}

impl<T> RunningEntry<T> {
    pub(in crate::layout) fn record(&mut self, value: T)
    where
        T: Clone,
    {
        if self.first.is_none() {
            self.first = Some(value.clone());
        }
        self.last = Some(value);
    }

    pub(in crate::layout) fn resolve(&self, policy: &str) -> Option<&T> {
        match policy {
            "start" => self.start.as_ref(),
            "last" => self.last.as_ref().or(self.start.as_ref()),
            "first-except" => {
                if self.first.is_some() {
                    None
                } else {
                    self.start.as_ref()
                }
            }
            _ => self.first.as_ref().or(self.start.as_ref()),
        }
    }
}

/// Captured inline representation of a GCPM `position: running(<ident>)` element.
#[derive(Debug, Clone, Default)]
pub(in crate::layout) struct RunningElementData {
    pub(in crate::layout) text: String,
    pub(in crate::layout) spans: Vec<InlineSpan>,
}

/// Scoped CSS Lists & Counters Level 3 counter stack store.
#[derive(Debug, Clone, Default)]
pub(in crate::layout) struct CounterState {
    stacks: BTreeMap<String, Vec<(usize, i32)>>,
}

impl CounterState {
    pub(in crate::layout) fn reset(&mut self, name: &str, value: i32, parent_depth: usize) {
        let stack = self.stacks.entry(name.to_owned()).or_default();
        if let Some(top) = stack.last_mut()
            && top.0 == parent_depth
        {
            top.1 = value;
        } else {
            stack.push((parent_depth, value));
        }
    }

    pub(in crate::layout) fn set(&mut self, name: &str, value: i32, parent_depth: usize) {
        let stack = self.stacks.entry(name.to_owned()).or_default();
        if let Some(top) = stack.last_mut() {
            top.1 = value;
        } else {
            stack.push((parent_depth, value));
        }
    }

    pub(in crate::layout) fn increment(&mut self, name: &str, delta: i32, parent_depth: usize) {
        let stack = self.stacks.entry(name.to_owned()).or_default();
        if let Some(top) = stack.last_mut() {
            top.1 += delta;
        } else {
            stack.push((parent_depth, delta));
        }
    }

    pub(in crate::layout) fn leave_depth(&mut self, self_depth: usize) {
        for stack in self.stacks.values_mut() {
            while stack.last().is_some_and(|&(d, _)| d >= self_depth) {
                stack.pop();
            }
        }
        self.stacks.retain(|_, stack| !stack.is_empty());
    }

    pub(in crate::layout) fn current_value(&self, name: &str) -> i32 {
        self.stacks
            .get(name)
            .and_then(|s| s.last())
            .map_or(0, |&(_, v)| v)
    }

    pub(in crate::layout) fn all_values(&self, name: &str) -> Vec<i32> {
        match self.stacks.get(name) {
            Some(s) if !s.is_empty() => s.iter().map(|&(_, v)| v).collect(),
            _ => vec![0],
        }
    }

    pub(in crate::layout) fn snapshot_values(&self) -> BTreeMap<String, Vec<i32>> {
        self.stacks
            .iter()
            .filter(|(_, s)| !s.is_empty())
            .map(|(k, s)| (k.clone(), s.iter().map(|&(_, v)| v).collect()))
            .collect()
    }
}

/// Captured text fragments for a box ID used to resolve `target-text()`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(in crate::layout) struct AnchorText {
    /// Text content of the element itself (excluding `::before`/`::after`).
    pub content: String,
    /// Generated `::before` text content.
    pub before: String,
    /// Generated `::after` text content.
    pub after: String,
    /// First extended grapheme/character of `content`.
    pub first_letter: String,
}

impl AnchorText {
    /// Select the text slice requested by `target-text(target, <mode>)`.
    pub(in crate::layout) fn select(&self, mode: &str) -> &str {
        match mode.trim().to_ascii_lowercase().as_str() {
            "before" => &self.before,
            "after" => &self.after,
            "first-letter" => &self.first_letter,
            _ => &self.content,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::layout) fn eval_margin_box_spans(
    content: &ContentValue,
    running_strings: &BTreeMap<String, RunningEntry<String>>,
    running_elements: &BTreeMap<String, RunningEntry<RunningElementData>>,
    page_counters: &BTreeMap<String, Vec<i32>>,
    counter_styles: &CounterStyleRegistry,
    display_page: usize,
    total_pages: usize,
    font_size_pt: f32,
    bold: bool,
    paint: PaintColor,
) -> Vec<InlineSpan> {
    let ContentValue::Items(items) = content else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        match item {
            ContentItem::Text(t) => {
                if !t.is_empty() {
                    out.push(InlineSpan::plain_paint(
                        t.clone(),
                        font_size_pt,
                        bold,
                        false,
                        paint.clone(),
                    ));
                }
            }
            ContentItem::StringRef { name, policy } => {
                if let Some(v) = running_strings.get(name).and_then(|e| e.resolve(policy))
                    && !v.is_empty()
                {
                    out.push(InlineSpan::plain_paint(
                        v.clone(),
                        font_size_pt,
                        bold,
                        false,
                        paint.clone(),
                    ));
                }
            }
            ContentItem::Element { name, policy } => {
                if let Some(el) = running_elements.get(name).and_then(|e| e.resolve(policy)) {
                    if !el.spans.is_empty() {
                        out.extend(el.spans.iter().cloned());
                    } else if !el.text.is_empty() {
                        out.push(InlineSpan::plain_paint(
                            el.text.clone(),
                            font_size_pt,
                            bold,
                            false,
                            paint.clone(),
                        ));
                    }
                }
            }
            ContentItem::Counter { name, style } => {
                let val = match name.as_str() {
                    "page" => display_page as i32,
                    "pages" => total_pages as i32,
                    _ => page_counters
                        .get(name)
                        .and_then(|s| s.last())
                        .copied()
                        .unwrap_or(0),
                };
                let formatted = counter_styles.format_representation(val, style.as_deref());
                if !formatted.is_empty() {
                    out.push(InlineSpan::plain_paint(
                        formatted,
                        font_size_pt,
                        bold,
                        false,
                        paint.clone(),
                    ));
                }
            }
            ContentItem::Counters {
                name,
                separator,
                style,
            } => {
                let vals = page_counters
                    .get(name)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.as_slice())
                    .unwrap_or(&[0]);
                let formatted = vals
                    .iter()
                    .map(|&v| counter_styles.format_representation(v, style.as_deref()))
                    .collect::<Vec<_>>()
                    .join(separator);
                if !formatted.is_empty() {
                    out.push(InlineSpan::plain_paint(
                        formatted,
                        font_size_pt,
                        bold,
                        false,
                        paint.clone(),
                    ));
                }
            }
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
        BoxKind::Replaced(ReplacedKind::MathMl { xml }) => out.push_str(&strip_xml_tags(xml)),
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

/// Build a [`DrawItem::RoundedRect`] when `radius_pt > 0.05`, otherwise [`DrawItem::Rect`].
pub(super) fn make_rect_item(
    rect: RectPt,
    radius_pt: f32,
    fill: Option<PaintColor>,
    stroke: Option<(PaintColor, f32)>,
) -> DrawItem {
    if radius_pt > 0.05 {
        DrawItem::RoundedRect {
            rect,
            radius_pt,
            fill,
            stroke,
        }
    } else {
        DrawItem::Rect { rect, fill, stroke }
    }
}

/// Resolve a CSS `line-height` string into a multiplier relative to `font_size_pt`.
pub(super) fn resolve_line_height_mult(
    raw: Option<&str>,
    font_size_pt: f32,
    default_mult: f32,
) -> f32 {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return default_mult;
    };
    if val.eq_ignore_ascii_case("normal") {
        return default_mult;
    }
    let fs = font_size_pt.max(1.0);
    if let Ok(unitless) = val.parse::<f32>()
        && unitless.is_finite()
        && unitless > 0.0
    {
        return unitless.clamp(0.95, 3.5);
    }
    if let Some(lp) = parse_length_percentage(val)
        && let Some(pt) = lp.to_pt(fs, 12.0, Some(fs))
        && pt.is_finite()
        && pt > 0.0
    {
        return (pt / fs).clamp(0.95, 3.5);
    }
    default_mult
}

/// Convert a laid-out [`MathBox`] into [`TaggedDrawItem`] primitives at `(origin_x, baseline_y)`.
///
/// Text runs keep `tag` so accessibility and footnote text extraction stay accurate;
/// geometric rules, rectangles, and vector paths are tagged as [`SemanticTag::Artifact`].
pub(super) fn emit_math_box(
    items: &mut Vec<TaggedDrawItem>,
    math: &MathBox,
    origin_x: f32,
    baseline_y: f32,
    tag: &SemanticTag,
    href: Option<&str>,
) {
    for prim in &math.primitives {
        match prim {
            MathPrimitive::TextRun {
                x,
                baseline_y: by,
                font_id,
                font_size_pt,
                color,
                text,
                glyphs,
                advance_pt,
            } => {
                items.push(TaggedDrawItem {
                    tag: tag.clone(),
                    item: DrawItem::TextRun {
                        x: origin_x + x,
                        baseline_y: baseline_y + by,
                        font_id: *font_id,
                        font_size_pt: *font_size_pt,
                        color: color.clone(),
                        text: text.clone(),
                        glyphs: glyphs.clone(),
                        advance_pt: *advance_pt,
                        rotation_deg: 0.0,
                        href: href.map(str::to_owned),
                    },
                });
            }
            MathPrimitive::Line {
                x1,
                y1,
                x2,
                y2,
                color,
                width_pt,
            } => {
                items.push(TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Line {
                        x1: origin_x + x1,
                        y1: baseline_y + y1,
                        x2: origin_x + x2,
                        y2: baseline_y + y2,
                        color: color.clone(),
                        width_pt: *width_pt,
                    },
                });
            }
            MathPrimitive::Rect {
                x,
                y,
                w,
                h,
                fill,
                stroke,
            } => {
                items.push(TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Rect {
                        rect: RectPt {
                            x: origin_x + x,
                            y: baseline_y + y,
                            w: *w,
                            h: *h,
                        },
                        fill: fill.clone(),
                        stroke: stroke.clone(),
                    },
                });
            }
            MathPrimitive::Path {
                commands,
                fill,
                stroke,
            } => {
                let mapped = commands
                    .iter()
                    .map(|cmd| match *cmd {
                        MathPathCmd::MoveTo { x, y } => PathCommand::MoveTo {
                            x: origin_x + x,
                            y: baseline_y + y,
                        },
                        MathPathCmd::LineTo { x, y } => PathCommand::LineTo {
                            x: origin_x + x,
                            y: baseline_y + y,
                        },
                        MathPathCmd::CubicTo {
                            cx1,
                            cy1,
                            cx2,
                            cy2,
                            x,
                            y,
                        } => PathCommand::CubicTo {
                            cx1: origin_x + cx1,
                            cy1: baseline_y + cy1,
                            cx2: origin_x + cx2,
                            cy2: baseline_y + cy2,
                            x: origin_x + x,
                            y: baseline_y + y,
                        },
                        MathPathCmd::Close => PathCommand::Close,
                    })
                    .collect();
                items.push(TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Path {
                        commands: mapped,
                        fill: fill.clone(),
                        stroke: stroke.clone(),
                    },
                });
            }
        }
    }
}

/// Emit a positioned run with optional inline background/border chip and underline/line-through lines.
pub(super) fn push_decorated_run(
    items: &mut Vec<TaggedDrawItem>,
    run: &crate::inline::PositionedRun,
    x_origin: f32,
    baseline_y: f32,
    tag: &SemanticTag,
) {
    let x = x_origin + run.inline_offset_pt;
    let by = baseline_y + run.baseline_shift_pt;
    if let Some(ref ruby) = run.inline_ruby {
        let fs = run.font_size_pt;
        let paint = run.effective_paint();
        if (run.inline_bg.is_some() || run.inline_border.is_some()) && ruby.width_pt > 0.0 {
            let radius = if run.inline_border.is_some() {
                2.0
            } else {
                0.0
            };
            items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: make_rect_item(
                    RectPt {
                        x: x - 1.2,
                        y: by - ruby.ascent_pt - 0.5,
                        w: ruby.width_pt + 2.4,
                        h: ruby.ascent_pt + ruby.descent_pt + 1.0,
                    },
                    radius,
                    run.inline_bg.clone(),
                    run.inline_border.clone().map(|c| (c, 0.5)),
                ),
            });
        }
        for br in &ruby.base_runs {
            items.push(TaggedDrawItem {
                tag: tag.clone(),
                item: DrawItem::TextRun {
                    x: x + br.x_pt,
                    baseline_y: by + br.y_offset_pt,
                    font_id: br.font_id,
                    font_size_pt: br.font_size_pt,
                    color: br.color.clone(),
                    text: br.text.clone(),
                    glyphs: br.glyphs.clone(),
                    advance_pt: br.advance_pt,
                    rotation_deg: 0.0,
                    href: run.href.clone(),
                },
            });
        }
        for rr in &ruby.ruby_runs {
            items.push(TaggedDrawItem {
                tag: tag.clone(),
                item: DrawItem::TextRun {
                    x: x + rr.x_pt,
                    baseline_y: by + rr.y_offset_pt,
                    font_id: rr.font_id,
                    font_size_pt: rr.font_size_pt,
                    color: rr.color.clone(),
                    text: rr.text.clone(),
                    glyphs: rr.glyphs.clone(),
                    advance_pt: rr.advance_pt,
                    rotation_deg: 0.0,
                    href: run.href.clone(),
                },
            });
        }
        if ruby.width_pt > 0.0 {
            let stroke_w = (fs * 0.065).clamp(0.45, 1.2);
            if run.underline {
                let y = by + (fs * 0.14).max(1.2);
                items.push(TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Line {
                        x1: x,
                        y1: y,
                        x2: x + ruby.width_pt,
                        y2: y,
                        color: paint.clone(),
                        width_pt: stroke_w,
                    },
                });
            }
            if run.line_through {
                let y = by - fs * 0.30;
                items.push(TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Line {
                        x1: x,
                        y1: y,
                        x2: x + ruby.width_pt,
                        y2: y,
                        color: paint,
                        width_pt: stroke_w,
                    },
                });
            }
        }
        return;
    }
    if let Some(ref math) = run.inline_math {
        if (run.inline_bg.is_some() || run.inline_border.is_some()) && math.width_pt > 0.0 {
            let radius = if run.inline_border.is_some() {
                2.0
            } else {
                0.0
            };
            items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: make_rect_item(
                    RectPt {
                        x: x - 1.2,
                        y: by - math.ascent_pt - 1.0,
                        w: math.width_pt + 2.4,
                        h: math.ascent_pt + math.descent_pt + 2.0,
                    },
                    radius,
                    run.inline_bg.clone(),
                    run.inline_border.clone().map(|c| (c, 0.5)),
                ),
            });
        }
        emit_math_box(items, math, x, by, tag, run.href.as_deref());
        return;
    }
    let fs = run.font_size_pt;
    let paint = run.effective_paint();

    if (run.inline_bg.is_some() || run.inline_border.is_some()) && run.advance_pt > 0.0 {
        let radius = if run.inline_border.is_some() {
            2.0
        } else {
            0.0
        };
        items.push(TaggedDrawItem {
            tag: SemanticTag::Artifact,
            item: make_rect_item(
                RectPt {
                    x: x - 1.2,
                    y: by - fs * 0.88,
                    w: run.advance_pt + 2.4,
                    h: fs * 1.18,
                },
                radius,
                run.inline_bg.clone(),
                run.inline_border.clone().map(|c| (c, 0.5)),
            ),
        });
    }

    items.push(TaggedDrawItem {
        tag: tag.clone(),
        item: DrawItem::TextRun {
            x,
            baseline_y: by,
            font_id: run.font_id,
            font_size_pt: fs,
            color: paint.clone(),
            text: run.text.clone(),
            glyphs: run.glyphs.clone(),
            advance_pt: run.advance_pt,
            rotation_deg: 0.0,
            href: run.href.clone(),
        },
    });

    if run.advance_pt > 0.0 {
        let stroke_w = (fs * 0.065).clamp(0.45, 1.2);
        if run.underline {
            let y = by + (fs * 0.14).max(1.2);
            items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: DrawItem::Line {
                    x1: x,
                    y1: y,
                    x2: x + run.advance_pt,
                    y2: y,
                    color: paint.clone(),
                    width_pt: stroke_w,
                },
            });
        }
        if run.line_through {
            let y = by - fs * 0.30;
            items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: DrawItem::Line {
                    x1: x,
                    y1: y,
                    x2: x + run.advance_pt,
                    y2: y,
                    color: paint,
                    width_pt: stroke_w,
                },
            });
        }
    }
}

/// Extract intrinsic pixel `(width, height)` from PNG, JPEG, or WebP headers without extra crates.
pub(super) fn detect_raster_dimensions(data: &[u8], format: ImageFormat) -> Option<(u32, u32)> {
    match format {
        ImageFormat::Png => {
            const SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
            if data.len() < 24 || &data[0..8] != SIG {
                return None;
            }
            let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
            let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
            (w > 0 && h > 0).then_some((w, h))
        }
        ImageFormat::Jpeg => {
            if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
                return None;
            }
            let mut pos = 2usize;
            while pos + 4 < data.len() {
                if data[pos] != 0xFF {
                    pos += 1;
                    continue;
                }
                while pos < data.len() && data[pos] == 0xFF {
                    pos += 1;
                }
                if pos >= data.len() {
                    break;
                }
                let marker = data[pos];
                pos += 1;
                if matches!(marker, 0xD8 | 0xD9 | 0x01 | 0xD0..=0xD7) {
                    continue;
                }
                if pos + 2 > data.len() {
                    break;
                }
                let seg_len = u16::from_be_bytes([data[pos], data[pos + 1]]) as usize;
                if seg_len < 2 || pos + seg_len > data.len() {
                    break;
                }
                if matches!(marker, 0xC0..=0xC2) && pos + 7 <= data.len() {
                    let h = u16::from_be_bytes([data[pos + 3], data[pos + 4]]) as u32;
                    let w = u16::from_be_bytes([data[pos + 5], data[pos + 6]]) as u32;
                    return (w > 0 && h > 0).then_some((w, h));
                }
                pos += seg_len;
            }
            None
        }
        ImageFormat::Webp => {
            if data.len() < 30 || &data[0..4] != b"RIFF" || &data[8..12] != b"WEBP" {
                return None;
            }
            match &data[12..16] {
                b"VP8X" if data.len() >= 30 => {
                    let w = 1 + u32::from_le_bytes([data[24], data[25], data[26], 0]);
                    let h = 1 + u32::from_le_bytes([data[27], data[28], data[29], 0]);
                    (w > 0 && h > 0).then_some((w, h))
                }
                b"VP8L" if data.len() >= 25 && data[20] == 0x2F => {
                    let b0 = u32::from(data[21]);
                    let b1 = u32::from(data[22]);
                    let b2 = u32::from(data[23]);
                    let b3 = u32::from(data[24]);
                    let w = 1 + (((b1 & 0x3F) << 8) | b0);
                    let h = 1 + (((b3 & 0x0F) << 10) | (b2 << 2) | ((b1 & 0xC0) >> 6));
                    (w > 0 && h > 0).then_some((w, h))
                }
                b"VP8 " if data.len() >= 30 => {
                    let w = (u16::from_le_bytes([data[26], data[27]]) & 0x3FFF) as u32;
                    let h = (u16::from_le_bytes([data[28], data[29]]) & 0x3FFF) as u32;
                    (w > 0 && h > 0).then_some((w, h))
                }
                _ => None,
            }
        }
    }
}

/// Shared SVG font database handle (`()` when built without the `svg` feature).
#[cfg(feature = "svg")]
pub(super) type SvgFontDb = std::sync::Arc<usvg::fontdb::Database>;

/// Shared SVG font database handle (`()` when built without the `svg` feature).
#[cfg(not(feature = "svg"))]
pub(super) type SvgFontDb = ();

/// Measure intrinsic `(width, height)` of an SVG document in `pt`.
#[cfg(feature = "svg")]
pub(super) fn measure_svg_intrinsic_size(
    bytes: &[u8],
    fontdb: &SvgFontDb,
    fallback: (f32, f32),
) -> (f32, f32) {
    let opts = usvg::Options {
        fontdb: fontdb.clone(),
        ..Default::default()
    };
    usvg::Tree::from_data(bytes, &opts)
        .map(|t| (t.size().width().max(1.0), t.size().height().max(1.0)))
        .unwrap_or(fallback)
}

/// Measure intrinsic `(width, height)` of an SVG document in `pt` (no-`svg` fallback).
#[cfg(not(feature = "svg"))]
pub(super) fn measure_svg_intrinsic_size(
    _bytes: &[u8],
    _fontdb: &SvgFontDb,
    fallback: (f32, f32),
) -> (f32, f32) {
    fallback
}

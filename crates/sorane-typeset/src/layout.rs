// SPDX-License-Identifier: MIT OR Apache-2.0

//! Fragmentation-first horizontal paginator transforming a [`TypesetDocument`] into a [`FragmentTree`].

use std::collections::BTreeMap;

use base64::Engine as _;
use serde::Serialize;

use crate::{
    TypesetDocument, TypesetError,
    box_tree::{BoxId, BoxKind, LayoutBox, LogicalBoxTree, ReplacedKind, TableSectionKind},
    css::{
        MarginBoxType,
        selector::PseudoElement,
        values::{ContentItem, ContentValue, PageSize, parse_length_percentage},
    },
    font::{FontBundle, FontId, ShapedGlyph},
    inline::{
        ColorRgba, InlineSpan, PaintColor, ShapedLine, layout_inline_spans, parse_css_color,
        parse_css_paint_color,
    },
    ja::parse_emphasis_mark,
    style::{
        AlignItemsStyle, BreakInside, BreakValue, ColumnSpan, FlexDirectionStyle, FlexWrapStyle,
        FloatValue, FootnotePolicy, JustifyContentStyle, PageMarks, PageMasterSet, PhysicalEdges,
        ResolvedPageMaster, TextAlign, TextCombineUpright, WritingMode,
    },
    vertical::{VerticalInlineItem, VerticalShapedLine, layout_vertical_items},
};

/// Axis-aligned rectangle in physical page points (`pt`, origin top-left).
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
        /// Font face identifier inside [`FontBundle`].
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
struct PreparedFootnote {
    seq: usize,
    box_id: BoxId,
    policy: FootnotePolicy,
    lines: Vec<ShapedLine>,
    height_pt: f32,
}

type SavedColumnState = (u8, f32, Option<(PaintColor, f32)>);

#[derive(Debug, Clone)]
struct PreparedPageFloat {
    height_pt: f32,
    items: Vec<TaggedDrawItem>,
}

fn shift_draw_items_y(items: &mut [TaggedDrawItem], dy: f32) {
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

fn parse_column_rule(raw: &str) -> Option<(PaintColor, f32)> {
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

struct ActivePage {
    page_number: usize,
    display_page_number: usize,
    page_name: Option<String>,
    master: ResolvedPageMaster,
    cursor_y: f32,
    cursor_x: f32,
    island_x: Option<f32>,
    island_w: f32,
    island_y: f32,
    col_count: u8,
    col_index: u8,
    col_gap_pt: f32,
    col_rule: Option<(PaintColor, f32)>,
    col_top_y: f32,
    col_max_y: f32,
    col_used_max_index: u8,
    items: Vec<TaggedDrawItem>,
    running_strings: BTreeMap<String, String>,
    footnotes: Vec<PreparedFootnote>,
    footnote_area_h: f32,
    bottom_floats: Vec<PreparedPageFloat>,
    bottom_float_h: f32,
    has_content: bool,
}

impl ActivePage {
    fn page_content_x(&self) -> f32 {
        self.master.margin_pt.left
    }

    fn page_content_w(&self) -> f32 {
        (self.master.size.width_pt - self.master.margin_pt.left - self.master.margin_pt.right)
            .max(72.0)
    }

    fn content_x(&self) -> f32 {
        if self.col_count > 1 {
            self.page_content_x() + f32::from(self.col_index) * (self.content_w() + self.col_gap_pt)
        } else {
            self.page_content_x()
        }
    }

    fn content_y(&self) -> f32 {
        self.master.margin_pt.top
    }

    fn content_w(&self) -> f32 {
        if self.col_count > 1 {
            let n = f32::from(self.col_count);
            ((self.page_content_w() - self.col_gap_pt * (n - 1.0)) / n).max(48.0)
        } else {
            self.page_content_w()
        }
    }

    fn content_h(&self) -> f32 {
        (self.master.size.height_pt - self.master.margin_pt.top - self.master.margin_pt.bottom)
            .max(72.0)
    }

    fn mark_col_progress(&mut self) {
        if self.col_count > 1 {
            self.col_used_max_index = self.col_used_max_index.max(self.col_index);
            self.col_max_y = self.col_max_y.max(self.cursor_y);
        }
    }

    fn emit_column_rules(&mut self) {
        if self.col_count <= 1 || self.col_used_max_index == 0 {
            return;
        }
        let Some((ref color, width_pt)) = self.col_rule else {
            return;
        };
        let bottom_y = self.col_max_y.max(self.cursor_y);
        if bottom_y <= self.col_top_y + 1.0 {
            return;
        }
        let col_w = self.content_w();
        let base_x = self.page_content_x();
        for i in 0..self.col_used_max_index {
            let rule_x = base_x + f32::from(i + 1) * col_w + (f32::from(i) + 0.5) * self.col_gap_pt;
            self.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: DrawItem::Line {
                    x1: rule_x,
                    y1: self.col_top_y,
                    x2: rule_x,
                    y2: bottom_y,
                    color: color.clone(),
                    width_pt,
                },
            });
        }
    }

    fn footnote_area_chrome_h(&self) -> f32 {
        let area = self.master.resolved_footnote_area();
        area.margin_top_pt + area.border_top_width_pt + area.padding_top_pt
    }

    fn remaining_h(&self) -> f32 {
        (self.content_y() + self.content_h()
            - self.footnote_area_h
            - self.bottom_float_h
            - self.cursor_y)
            .max(0.0)
    }

    fn remaining_block_w(&self) -> f32 {
        (self.cursor_x - self.page_content_x()).max(0.0)
    }

    fn vertical_inline_h(&self) -> f32 {
        (self.content_h() - self.footnote_area_h - self.bottom_float_h).max(48.0)
    }

    fn push_footnote(&mut self, note: PreparedFootnote) {
        if self.footnotes.is_empty() {
            self.footnote_area_h += self.footnote_area_chrome_h();
        }
        self.footnote_area_h += note.height_pt;
        self.footnotes.push(note);
        self.has_content = true;
    }

    fn finish(mut self) -> (PageFragment, ResolvedPageMaster, BTreeMap<String, String>) {
        self.emit_column_rules();

        if !self.bottom_floats.is_empty() {
            let mut y =
                self.content_y() + self.content_h() - self.footnote_area_h - self.bottom_float_h
                    + 6.0;
            for mut fl in std::mem::take(&mut self.bottom_floats) {
                shift_draw_items_y(&mut fl.items, y);
                self.items.extend(fl.items);
                y += fl.height_pt + 6.0;
            }
        }

        if !self.footnotes.is_empty() {
            let area = self.master.resolved_footnote_area();
            let content_x = self.page_content_x();
            let content_w = self.page_content_w();
            let area_top_y =
                self.content_y() + self.content_h() - self.footnote_area_h + area.margin_top_pt;
            if area.border_top_width_pt > 0.0 {
                let rule_color = area
                    .border_top_color
                    .as_deref()
                    .and_then(parse_css_paint_color)
                    .unwrap_or_else(|| PaintColor::rgb(136, 136, 136));
                self.items.push(TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Line {
                        x1: content_x,
                        y1: area_top_y,
                        x2: content_x + content_w,
                        y2: area_top_y,
                        color: rule_color,
                        width_pt: area.border_top_width_pt,
                    },
                });
            }
            let mut y = area_top_y + area.border_top_width_pt + area.padding_top_pt;
            for note in &self.footnotes {
                for line in &note.lines {
                    let baseline_y = y + line.ascent_pt;
                    for run in &line.runs {
                        self.items.push(TaggedDrawItem {
                            tag: SemanticTag::Footnote,
                            item: DrawItem::TextRun {
                                x: content_x + run.inline_offset_pt,
                                baseline_y: baseline_y + run.baseline_shift_pt,
                                font_id: run.font_id,
                                font_size_pt: run.font_size_pt,
                                color: run.effective_paint(),
                                text: run.text.clone(),
                                glyphs: run.glyphs.clone(),
                                advance_pt: run.advance_pt,
                                rotation_deg: 0.0,
                                href: run.href.clone(),
                            },
                        });
                    }
                    y += line.line_height_pt;
                }
                y += 2.0;
            }
        }
        let frag = PageFragment {
            page_number: self.page_number,
            display_page_number: self.display_page_number,
            page_name: self.page_name,
            size: self.master.size,
            margin_pt: self.master.margin_pt,
            bleed_pt: self.master.bleed_pt,
            marks: self.master.marks,
            items: self.items,
        };
        (frag, self.master, self.running_strings)
    }
}

struct Paginator<'a> {
    doc: &'a TypesetDocument,
    tree: &'a LogicalBoxTree,
    masters: &'a PageMasterSet,
    fonts: &'a FontBundle,
    usvg_fontdb: std::sync::Arc<usvg::fontdb::Database>,
    rtl_progression: bool,
    completed: Vec<(PageFragment, ResolvedPageMaster, BTreeMap<String, String>)>,
    current: ActivePage,
    running_strings: BTreeMap<String, String>,
    outlines: Vec<OutlineEntry>,
    anchors: BTreeMap<String, AnchorTarget>,
    anchor_pages: &'a BTreeMap<String, usize>,
    prev_total_pages: usize,
    used_forward_refs: bool,
    pending_break: Option<BreakValue>,
    footnote_seq: usize,
    deferred_footnotes: Vec<PreparedFootnote>,
    deferred_top_floats: Vec<PreparedPageFloat>,
    deferred_bottom_floats: Vec<PreparedPageFloat>,
}

impl<'a> Paginator<'a> {
    fn new(
        doc: &'a TypesetDocument,
        fonts: &'a FontBundle,
        anchor_pages: &'a BTreeMap<String, usize>,
        prev_total_pages: usize,
    ) -> Self {
        let rtl_progression = doc.reading_progression == WritingMode::VerticalRl;
        let master = doc.page_masters.resolve(None, 1, false, rtl_progression);
        let cursor_y = master.margin_pt.top;
        let cursor_x = master.size.width_pt - master.margin_pt.right;
        Self {
            doc,
            tree: &doc.box_tree,
            masters: &doc.page_masters,
            fonts,
            usvg_fontdb: fonts.build_usvg_fontdb(),
            rtl_progression,
            completed: Vec::new(),
            current: ActivePage {
                page_number: 1,
                display_page_number: 1,
                page_name: None,
                master,
                cursor_y,
                cursor_x,
                island_x: None,
                island_w: 0.0,
                island_y: cursor_y,
                col_count: 1,
                col_index: 0,
                col_gap_pt: 18.0,
                col_rule: None,
                col_top_y: cursor_y,
                col_max_y: cursor_y,
                col_used_max_index: 0,
                items: Vec::new(),
                running_strings: BTreeMap::new(),
                footnotes: Vec::new(),
                footnote_area_h: 0.0,
                bottom_floats: Vec::new(),
                bottom_float_h: 0.0,
                has_content: false,
            },
            running_strings: BTreeMap::new(),
            outlines: Vec::new(),
            anchors: BTreeMap::new(),
            anchor_pages,
            prev_total_pages,
            used_forward_refs: false,
            pending_break: None,
            footnote_seq: 0,
            deferred_footnotes: Vec::new(),
            deferred_top_floats: Vec::new(),
            deferred_bottom_floats: Vec::new(),
        }
    }

    fn start_new_page(&mut self, next_page_name: Option<String>, is_blank: bool) {
        let next_phys = self.current.page_number + 1;
        let next_disp = self.current.display_page_number + 1;
        let next_master = self.masters.resolve(
            next_page_name.as_deref(),
            next_phys,
            is_blank,
            self.rtl_progression,
        );
        let next_y = next_master.margin_pt.top;
        let next_x = next_master.size.width_pt - next_master.margin_pt.right;

        let mut prev = std::mem::replace(
            &mut self.current,
            ActivePage {
                page_number: next_phys,
                display_page_number: next_disp,
                page_name: next_page_name,
                master: next_master,
                cursor_y: next_y,
                cursor_x: next_x,
                island_x: None,
                island_w: 0.0,
                island_y: next_y,
                col_count: 1,
                col_index: 0,
                col_gap_pt: 18.0,
                col_rule: None,
                col_top_y: next_y,
                col_max_y: next_y,
                col_used_max_index: 0,
                items: Vec::new(),
                running_strings: self.running_strings.clone(),
                footnotes: Vec::new(),
                footnote_area_h: 0.0,
                bottom_floats: Vec::new(),
                bottom_float_h: 0.0,
                has_content: false,
            },
        );
        if prev.running_strings.is_empty() {
            prev.running_strings = self.running_strings.clone();
        }
        self.completed.push(prev.finish());

        // Drain deferred bottom floats first so they reserve space at the bottom of the fresh page.
        if !self.deferred_bottom_floats.is_empty() {
            let max_bf_h = self.current.content_h() * 0.5;
            let pending = std::mem::take(&mut self.deferred_bottom_floats);
            for fl in pending {
                let extra = fl.height_pt + 6.0;
                if !self.current.bottom_floats.is_empty()
                    && self.current.bottom_float_h + extra > max_bf_h
                {
                    self.deferred_bottom_floats.push(fl);
                } else {
                    self.current.bottom_float_h += extra;
                    self.current.bottom_floats.push(fl);
                    self.current.has_content = true;
                }
            }
        }

        // Place deferred top floats at the top of this fresh page before body flow.
        if !self.deferred_top_floats.is_empty() {
            let max_tf_h = self.current.content_h() * 0.5;
            let mut placed_any = false;
            let pending = std::mem::take(&mut self.deferred_top_floats);
            for mut fl in pending {
                let extra = fl.height_pt + 8.0;
                if placed_any && self.current.cursor_y - self.current.content_y() + extra > max_tf_h
                {
                    self.deferred_top_floats.push(fl);
                } else {
                    shift_draw_items_y(&mut fl.items, self.current.cursor_y);
                    self.current.items.extend(fl.items);
                    self.current.cursor_y += extra;
                    self.current.col_top_y = self.current.cursor_y;
                    self.current.col_max_y = self.current.cursor_y;
                    self.current.has_content = true;
                    placed_any = true;
                }
            }
        }

        // Place deferred footnotes (from `footnote-policy: auto` on prior page) at the bottom of this fresh page.
        if !self.deferred_footnotes.is_empty() {
            let max_fn_h = self.current.content_h() * 0.6;
            let pending = std::mem::take(&mut self.deferred_footnotes);
            for note in pending {
                let extra = if self.current.footnotes.is_empty() {
                    self.current.footnote_area_chrome_h() + note.height_pt
                } else {
                    note.height_pt
                };
                if !self.current.footnotes.is_empty()
                    && self.current.footnote_area_h + extra > max_fn_h
                {
                    self.deferred_footnotes.push(note);
                } else {
                    self.current.push_footnote(note);
                }
            }
        }
    }

    fn advance_column_or_page(&mut self) {
        if self.current.col_count > 1 && self.current.col_index + 1 < self.current.col_count {
            self.current.col_max_y = self.current.col_max_y.max(self.current.cursor_y);
            self.current.col_index += 1;
            self.current.cursor_y = self.current.col_top_y;
        } else {
            let col_count = self.current.col_count;
            let col_gap_pt = self.current.col_gap_pt;
            let col_rule = self.current.col_rule.clone();
            let pn = self.current.page_name.clone();
            self.start_new_page(pn, false);
            if col_count > 1 {
                self.current.col_count = col_count;
                self.current.col_gap_pt = col_gap_pt;
                self.current.col_rule = col_rule;
                self.current.col_index = 0;
                self.current.col_used_max_index = 0;
                self.current.col_top_y = self.current.cursor_y;
                self.current.col_max_y = self.current.cursor_y;
            }
        }
    }

    fn apply_break(&mut self, brk: BreakValue, target_page_name: Option<String>) {
        let need_new_page = matches!(brk, BreakValue::Page | BreakValue::Right | BreakValue::Left);
        if !need_new_page {
            return;
        }
        if self.current.has_content {
            self.start_new_page(target_page_name.clone(), false);
        } else if target_page_name != self.current.page_name {
            let master = self.masters.resolve(
                target_page_name.as_deref(),
                self.current.page_number,
                false,
                self.rtl_progression,
            );
            self.current.page_name = target_page_name.clone();
            self.current.cursor_y = master.margin_pt.top;
            self.current.cursor_x = master.size.width_pt - master.margin_pt.right;
            self.current.col_top_y = master.margin_pt.top;
            self.current.col_max_y = master.margin_pt.top;
            self.current.island_x = None;
            self.current.master = master;
        }
        // Satisfy LTR (:right = odd, :left = even) or RTL (:left = odd, :right = even) parity.
        let is_right_page = if self.rtl_progression {
            self.current.page_number.is_multiple_of(2)
        } else {
            !self.current.page_number.is_multiple_of(2)
        };
        if (brk == BreakValue::Right && !is_right_page)
            || (brk == BreakValue::Left && is_right_page)
        {
            self.start_new_page(target_page_name, true);
        }
    }

    fn flush_pending_break(&mut self) {
        if let Some(brk) = self.pending_break.take() {
            let cur_name = self.current.page_name.clone();
            self.apply_break(brk, cur_name);
        }
    }

    fn switch_page_name(&mut self, next_name: Option<String>) {
        if self.current.page_name == next_name {
            return;
        }
        if self.current.has_content {
            self.start_new_page(next_name, false);
        } else {
            let master = self.masters.resolve(
                next_name.as_deref(),
                self.current.page_number,
                false,
                self.rtl_progression,
            );
            self.current.page_name = next_name;
            self.current.cursor_y = master.margin_pt.top;
            self.current.cursor_x = master.size.width_pt - master.margin_pt.right;
            self.current.col_top_y = master.margin_pt.top;
            self.current.col_max_y = master.margin_pt.top;
            self.current.island_x = None;
            self.current.master = master;
        }
    }

    fn record_anchor(&mut self, b: &LayoutBox) {
        if let Some(ref id) = b.html_id {
            self.anchors.entry(id.clone()).or_insert(AnchorTarget {
                page_index: self.current.page_number - 1,
                display_page_number: self.current.display_page_number,
                y_pt: self.current.cursor_y,
            });
        }
    }

    fn update_anchor(&mut self, b: &LayoutBox) {
        if let Some(ref id) = b.html_id {
            self.anchors.insert(
                id.clone(),
                AnchorTarget {
                    page_index: self.current.page_number - 1,
                    display_page_number: self.current.display_page_number,
                    y_pt: self.current.cursor_y,
                },
            );
        }
    }

    fn layout_box(&mut self, box_id: BoxId, indent_pt: f32) {
        let b = self.tree.get(box_id).clone();

        // Check counter-reset: page N
        for op in &b.style.counter_reset {
            if op.name.eq_ignore_ascii_case("page") && op.value >= 1 {
                self.current.display_page_number = op.value as usize;
            }
        }

        // Handle explicit break-before / pending break-after
        if let Some(pending) = self.pending_break.take() {
            let target = b
                .style
                .page
                .clone()
                .or_else(|| self.current.page_name.clone());
            self.apply_break(pending, target);
        }
        if matches!(
            b.style.break_before,
            BreakValue::Page | BreakValue::Right | BreakValue::Left
        ) {
            let target = b
                .style
                .page
                .clone()
                .or_else(|| self.current.page_name.clone());
            self.apply_break(b.style.break_before, target);
        }

        // Named page scope switch
        let prev_page_name = self.current.page_name.clone();
        let changed_page_name = b.style.page.is_some() && b.style.page != prev_page_name;
        if changed_page_name {
            self.switch_page_name(b.style.page.clone());
        }

        self.record_anchor(&b);

        if self.doc.reading_progression.is_vertical() {
            self.layout_vertical_box(&b);
            if matches!(
                b.style.break_after,
                BreakValue::Page | BreakValue::Right | BreakValue::Left
            ) {
                self.pending_break = Some(b.style.break_after);
            }
            if changed_page_name {
                self.switch_page_name(prev_page_name);
            }
            return;
        }

        // Handle explicit column break (`break-before: column`, e.g. `<hr class="sorane-columnbreak">`).
        if b.style.break_before == BreakValue::Column {
            if self.current.col_count > 1 {
                self.advance_column_or_page();
            }
            if b.tag.as_deref() == Some("hr") {
                if changed_page_name {
                    self.switch_page_name(prev_page_name);
                }
                return;
            }
        }

        // Handle page floats (`float: top | bottom | block-start | block-end`).
        if matches!(
            b.style.float,
            FloatValue::Top | FloatValue::BlockStart | FloatValue::Bottom | FloatValue::BlockEnd
        ) {
            let is_top = matches!(b.style.float, FloatValue::Top | FloatValue::BlockStart);
            let mut fl = self.prepare_page_float(&b);
            if is_top {
                let extra = fl.height_pt + 8.0;
                if (!self.current.has_content
                    || self.current.cursor_y <= self.current.content_y() + 1.0)
                    && self.current.remaining_h() >= fl.height_pt
                {
                    shift_draw_items_y(&mut fl.items, self.current.cursor_y);
                    self.current.items.extend(fl.items);
                    self.current.cursor_y += extra;
                    self.current.col_top_y = self.current.cursor_y;
                    self.current.col_max_y = self.current.cursor_y;
                    self.current.has_content = true;
                } else {
                    self.deferred_top_floats.push(fl);
                }
            } else {
                let extra = fl.height_pt + 6.0;
                if self.current.remaining_h() >= extra {
                    self.current.bottom_float_h += extra;
                    self.current.bottom_floats.push(fl);
                    self.current.has_content = true;
                } else {
                    self.deferred_bottom_floats.push(fl);
                }
            }
            if changed_page_name {
                self.switch_page_name(prev_page_name);
            }
            return;
        }

        // Handle `column-span: all` inside an active multi-column context.
        let saved_cols_for_span =
            if self.current.col_count > 1 && b.style.column_span == ColumnSpan::All {
                let saved = (
                    self.current.col_count,
                    self.current.col_gap_pt,
                    self.current.col_rule.clone(),
                );
                self.current.emit_column_rules();
                self.current.cursor_y = self.current.col_max_y.max(self.current.cursor_y);
                self.current.col_count = 1;
                self.current.col_index = 0;
                self.current.col_used_max_index = 0;
                self.current.col_rule = None;
                Some(saved)
            } else {
                None
            };

        if matches!(b.kind, BoxKind::FlexContainer | BoxKind::GridContainer)
            && can_delegate_to_taffy(self.tree, b.id)
        {
            self.layout_taffy_container(&b, indent_pt);
            self.restore_columns_after_span(saved_cols_for_span);
            if matches!(
                b.style.break_after,
                BreakValue::Page | BreakValue::Right | BreakValue::Left
            ) {
                self.pending_break = Some(b.style.break_after);
            }
            if changed_page_name {
                self.switch_page_name(prev_page_name);
            }
            return;
        }

        let tag = b.tag.as_deref().unwrap_or("");
        match &b.kind {
            BoxKind::Replaced(kind) => {
                self.layout_replaced(&b, kind, indent_pt);
            }
            BoxKind::Table => {
                self.layout_table(&b, indent_pt);
            }
            _ => match tag {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = tag[1..].parse::<u8>().unwrap_or(1);
                    self.layout_heading(&b, level, indent_pt);
                }
                "pre" => {
                    self.layout_pre_block(&b, indent_pt);
                }
                "hr" => {
                    self.layout_hr(&b, indent_pt);
                }
                "ul" | "ol" => {
                    let ordered = tag == "ol";
                    let mut idx = 1usize;
                    for &cid in &b.children {
                        let child = self.tree.get(cid);
                        if child.tag.as_deref() == Some("li") {
                            self.layout_list_item(child, ordered, idx, indent_pt);
                            idx += 1;
                        } else {
                            self.layout_box(cid, indent_pt);
                        }
                    }
                    self.current.cursor_y += 4.0;
                    self.current.mark_col_progress();
                }
                "dl" => {
                    for &cid in &b.children {
                        let child = self.tree.get(cid);
                        match child.tag.as_deref() {
                            Some("dt") => self.layout_paragraph_box(
                                child,
                                SemanticTag::Paragraph,
                                indent_pt,
                                true,
                                true,
                            ),
                            Some("dd") => self.layout_paragraph_box(
                                child,
                                SemanticTag::Paragraph,
                                indent_pt + 16.0,
                                false,
                                false,
                            ),
                            _ => self.layout_box(cid, indent_pt),
                        }
                    }
                }
                "blockquote" => {
                    self.layout_chrome_container(&b, SemanticTag::BlockQuote, indent_pt, true);
                }
                "aside" | "details" => {
                    self.layout_chrome_container(&b, SemanticTag::Section, indent_pt, false);
                }
                "p" | "dt" | "dd" | "figcaption" | "summary" => {
                    let is_dt = tag == "dt";
                    self.layout_paragraph_box(&b, SemanticTag::Paragraph, indent_pt, is_dt, is_dt);
                }
                "li" => {
                    self.layout_list_item(&b, false, 1, indent_pt);
                }
                _ => {
                    if matches!(b.kind, BoxKind::AnonymousBlock) {
                        self.layout_paragraph_box(
                            &b,
                            SemanticTag::Paragraph,
                            indent_pt,
                            false,
                            false,
                        );
                    } else if matches!(
                        b.kind,
                        BoxKind::Block | BoxKind::FlexContainer | BoxKind::GridContainer
                    ) {
                        // Emit direct inline/text children as a paragraph only if there are no block or replaced children.
                        let has_block_or_replaced = b.children.iter().any(|&cid| {
                            let child = self.tree.get(cid);
                            child.kind.is_block_level() || contains_replaced(self.tree, cid)
                        });
                        if !has_block_or_replaced && !b.children.is_empty() {
                            self.layout_paragraph_box(
                                &b,
                                SemanticTag::Paragraph,
                                indent_pt,
                                false,
                                false,
                            );
                        } else {
                            // Subtle card/requirement/tab chrome
                            let has_chrome = b.tag.as_deref() == Some("section")
                                && b.role.is_none()
                                && b.style.border_width.block_start > 0.0;
                            if has_chrome
                                && b.style.break_inside == BreakInside::Avoid
                                && self.current.has_content
                                && self.current.remaining_h() < 80.0
                            {
                                self.advance_column_or_page();
                            }
                            let enter_cols = b
                                .style
                                .column_count
                                .filter(|&c| c >= 2 && self.current.col_count == 1);
                            if let Some(cols) = enter_cols {
                                self.current.col_count = cols.min(6);
                                self.current.col_gap_pt = b.style.column_gap_pt.unwrap_or(18.0);
                                self.current.col_rule =
                                    b.style.column_rule.as_deref().and_then(parse_column_rule);
                                self.current.col_index = 0;
                                self.current.col_used_max_index = 0;
                                self.current.col_top_y = self.current.cursor_y;
                                self.current.col_max_y = self.current.cursor_y;
                            }
                            for &cid in &b.children {
                                self.layout_box(cid, indent_pt);
                            }
                            if enter_cols.is_some() {
                                self.current.mark_col_progress();
                                self.current.emit_column_rules();
                                self.current.cursor_y =
                                    self.current.col_max_y.max(self.current.cursor_y);
                                self.current.col_count = 1;
                                self.current.col_index = 0;
                                self.current.col_used_max_index = 0;
                                self.current.col_rule = None;
                            }
                        }
                    } else if matches!(b.kind, BoxKind::Text(_)) {
                        self.layout_paragraph_box(
                            &b,
                            SemanticTag::Paragraph,
                            indent_pt,
                            false,
                            false,
                        );
                    }
                }
            },
        }

        self.restore_columns_after_span(saved_cols_for_span);

        if matches!(
            b.style.break_after,
            BreakValue::Page | BreakValue::Right | BreakValue::Left
        ) {
            self.pending_break = Some(b.style.break_after);
        }

        if changed_page_name {
            self.switch_page_name(prev_page_name);
        }
    }

    fn restore_columns_after_span(&mut self, saved: Option<SavedColumnState>) {
        if let Some((col_count, col_gap_pt, col_rule)) = saved {
            self.current.col_count = col_count;
            self.current.col_gap_pt = col_gap_pt;
            self.current.col_rule = col_rule;
            self.current.col_index = 0;
            self.current.col_used_max_index = 0;
            self.current.col_top_y = self.current.cursor_y;
            self.current.col_max_y = self.current.cursor_y;
        }
    }

    fn prepare_page_float(&mut self, b: &LayoutBox) -> PreparedPageFloat {
        let saved_items = std::mem::take(&mut self.current.items);
        let saved_has_content = self.current.has_content;
        let x = self.current.page_content_x();
        let max_w = self.current.page_content_w();
        let fill = b
            .style
            .background_color
            .as_deref()
            .and_then(parse_css_paint_color);
        let stroke = if b.style.border_width.block_start > 0.0 {
            let sc = b
                .style
                .border_color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or_else(|| PaintColor::rgb(180, 188, 200));
            Some((sc, b.style.border_width.block_start.clamp(0.5, 3.0)))
        } else {
            None
        };
        let pad = if fill.is_some() || stroke.is_some() {
            6.0_f32
        } else {
            0.0_f32
        };
        let mut cur_y = pad;
        self.render_subtree_in_column(b.id, x + pad, (max_w - pad * 2.0).max(24.0), &mut cur_y);
        let mut items = std::mem::replace(&mut self.current.items, saved_items);
        self.current.has_content = saved_has_content;
        let height_pt = (cur_y + pad).max(12.0);
        if fill.is_some() || stroke.is_some() {
            items.insert(
                0,
                TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Rect {
                        rect: RectPt {
                            x,
                            y: 0.0,
                            w: max_w,
                            h: height_pt,
                        },
                        fill,
                        stroke,
                    },
                },
            );
        }
        PreparedPageFloat { height_pt, items }
    }

    fn collect_inline_spans(
        &mut self,
        box_id: BoxId,
        out: &mut Vec<InlineSpan>,
        bold: bool,
        mono: bool,
        href: Option<String>,
        superscript: bool,
    ) {
        let b = self.tree.get(box_id).clone();
        if matches!(b.kind, BoxKind::Footnote) {
            self.footnote_seq += 1;
            let seq = self.footnote_seq;
            let call_text = self
                .find_footnote_pseudo_text(&b, PseudoElement::FootnoteCall, seq)
                .unwrap_or_else(|| format!("[{seq}]"));
            out.push(InlineSpan {
                text: call_text,
                font_size_pt: (b.style.font_size_pt * 0.72).max(6.5),
                bold: false,
                mono: false,
                color: ColorRgba::rgb(60, 60, 120),
                paint: None,
                href: None,
                preserve_whitespace: false,
                superscript: true,
                footnote_call: Some((seq, box_id)),
                leader_pattern: None,
            });
            return;
        }
        if matches!(b.kind, BoxKind::LineBreak) {
            out.push(InlineSpan {
                text: "\n".to_owned(),
                font_size_pt: b.style.font_size_pt,
                bold,
                mono,
                color: ColorRgba::BLACK,
                paint: None,
                href,
                preserve_whitespace: true,
                superscript,
                footnote_call: None,
                leader_pattern: None,
            });
            return;
        }
        if let BoxKind::Replaced(ReplacedKind::MathMl { ref xml }) = b.kind {
            let text = strip_xml_tags(xml);
            if !text.trim().is_empty() {
                out.push(InlineSpan {
                    text: text.trim().to_owned(),
                    font_size_pt: b.style.font_size_pt.clamp(6.5, 24.0),
                    bold,
                    mono: true,
                    color: ColorRgba::rgb(25, 45, 70),
                    paint: None,
                    href,
                    preserve_whitespace: false,
                    superscript,
                    footnote_call: None,
                    leader_pattern: None,
                });
            }
            return;
        }
        if let BoxKind::Generated {
            pseudo,
            ref content,
        } = b.kind
        {
            if matches!(pseudo, PseudoElement::Before | PseudoElement::After) {
                self.collect_generated_spans(&b, content, out, bold, mono, href, superscript);
            }
            return;
        }
        if let BoxKind::Text(ref t) = b.kind {
            let paint = b
                .style
                .color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or(PaintColor::BLACK);
            let color = paint.to_rgba_fallback();
            let preserve = matches!(b.style.white_space.as_str(), "pre" | "pre-wrap");
            out.push(InlineSpan {
                text: t.clone(),
                font_size_pt: b.style.font_size_pt.clamp(6.0, 48.0),
                bold,
                mono,
                color,
                paint: Some(paint),
                href,
                preserve_whitespace: preserve,
                superscript,
                footnote_call: None,
                leader_pattern: None,
            });
            return;
        }
        let next_bold = bold
            || b.style.font_weight >= 600
            || matches!(b.tag.as_deref(), Some("strong" | "b" | "th"));
        let next_mono = mono
            || matches!(b.tag.as_deref(), Some("code" | "kbd" | "samp" | "pre"))
            || b.style
                .font_family
                .as_deref()
                .is_some_and(|f| f.to_ascii_lowercase().contains("mono"));
        let next_sup = superscript || b.tag.as_deref() == Some("sup");
        let next_href = if b.tag.as_deref() == Some("a") {
            b.dom_node
                .and_then(|nid| self.doc.dom.attr(nid, "href"))
                .map(str::to_owned)
                .or(href)
        } else {
            href
        };
        if matches!(b.kind, BoxKind::Ruby) {
            // In horizontal mode, emit ruby base text followed by `(rt)`.
            let mut base_text = String::new();
            let mut rt_text = String::new();
            for &cid in &b.children {
                let child = self.tree.get(cid);
                match child.kind {
                    BoxKind::RubyText => rt_text.push_str(&collect_plain_text(self.tree, cid)),
                    _ => base_text.push_str(&collect_plain_text(self.tree, cid)),
                }
            }
            if !base_text.is_empty() {
                out.push(InlineSpan {
                    text: base_text,
                    font_size_pt: b.style.font_size_pt,
                    bold: next_bold,
                    mono: next_mono,
                    color: ColorRgba::BLACK,
                    paint: None,
                    href: next_href.clone(),
                    preserve_whitespace: false,
                    superscript: next_sup,
                    footnote_call: None,
                    leader_pattern: None,
                });
            }
            if !rt_text.is_empty() {
                out.push(InlineSpan {
                    text: format!("({rt_text})"),
                    font_size_pt: (b.style.font_size_pt * 0.6).max(6.0),
                    bold: false,
                    mono: false,
                    color: ColorRgba::rgb(90, 90, 90),
                    paint: None,
                    href: next_href,
                    preserve_whitespace: false,
                    superscript: next_sup,
                    footnote_call: None,
                    leader_pattern: None,
                });
            }
            return;
        }
        for &cid in &b.children {
            self.collect_inline_spans(cid, out, next_bold, next_mono, next_href.clone(), next_sup);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_generated_spans(
        &mut self,
        b: &LayoutBox,
        content: &ContentValue,
        out: &mut Vec<InlineSpan>,
        bold: bool,
        mono: bool,
        href: Option<String>,
        superscript: bool,
    ) {
        let ContentValue::Items(items) = content else {
            return;
        };
        let fs = b.style.font_size_pt.clamp(6.0, 48.0);
        let gen_bold = bold || b.style.font_weight >= 600;
        let gen_mono = mono
            || b.style
                .font_family
                .as_deref()
                .is_some_and(|f| f.to_ascii_lowercase().contains("mono"));
        let paint = b
            .style
            .color
            .as_deref()
            .and_then(parse_css_paint_color)
            .unwrap_or(PaintColor::BLACK);
        let color = paint.to_rgba_fallback();

        for item in items {
            match item {
                ContentItem::Text(t) => {
                    if !t.is_empty() {
                        out.push(InlineSpan {
                            text: t.clone(),
                            font_size_pt: fs,
                            bold: gen_bold,
                            mono: gen_mono,
                            color,
                            paint: Some(paint.clone()),
                            href: href.clone(),
                            preserve_whitespace: false,
                            superscript,
                            footnote_call: None,
                            leader_pattern: None,
                        });
                    }
                }
                ContentItem::Attr { name, .. } => {
                    if let Some(val) = b
                        .dom_node
                        .and_then(|nid| self.doc.dom.attr(nid, name))
                        .filter(|v| !v.is_empty())
                    {
                        out.push(InlineSpan {
                            text: val.to_owned(),
                            font_size_pt: fs,
                            bold: gen_bold,
                            mono: gen_mono,
                            color,
                            paint: Some(paint.clone()),
                            href: href.clone(),
                            preserve_whitespace: false,
                            superscript,
                            footnote_call: None,
                            leader_pattern: None,
                        });
                    }
                }
                ContentItem::Leader { pattern } => {
                    let leader_paint = b
                        .style
                        .color
                        .as_deref()
                        .and_then(parse_css_paint_color)
                        .unwrap_or_else(|| PaintColor::rgb(120, 120, 120));
                    out.push(InlineSpan {
                        text: String::new(),
                        font_size_pt: fs,
                        bold: false,
                        mono: false,
                        color: leader_paint.to_rgba_fallback(),
                        paint: Some(leader_paint),
                        href: None,
                        preserve_whitespace: false,
                        superscript: false,
                        footnote_call: None,
                        leader_pattern: Some(pattern.clone()),
                    });
                }
                ContentItem::TargetCounter {
                    target, counter, ..
                } => {
                    self.used_forward_refs = true;
                    if counter.eq_ignore_ascii_case("page") {
                        let text =
                            resolve_target_id(target, b.dom_node, href.as_deref(), &self.doc.dom)
                                .and_then(|id| self.anchor_pages.get(&id).copied())
                                .map(|p| p.to_string())
                                .unwrap_or_else(|| "0".to_owned());
                        out.push(InlineSpan {
                            text,
                            font_size_pt: fs,
                            bold: gen_bold,
                            mono: false,
                            color,
                            paint: Some(paint.clone()),
                            href: href.clone(),
                            preserve_whitespace: false,
                            superscript,
                            footnote_call: None,
                            leader_pattern: None,
                        });
                    }
                }
                ContentItem::Counter { name, .. } => {
                    let text = match name.as_str() {
                        "page" => Some(self.current.display_page_number.to_string()),
                        "pages" => {
                            self.used_forward_refs = true;
                            Some(self.prev_total_pages.max(1).to_string())
                        }
                        _ => None,
                    };
                    if let Some(t) = text {
                        out.push(InlineSpan {
                            text: t,
                            font_size_pt: fs,
                            bold: gen_bold,
                            mono: false,
                            color,
                            paint: Some(paint.clone()),
                            href: href.clone(),
                            preserve_whitespace: false,
                            superscript,
                            footnote_call: None,
                            leader_pattern: None,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    fn find_footnote_pseudo_text(
        &self,
        b: &LayoutBox,
        target_pseudo: PseudoElement,
        seq: usize,
    ) -> Option<String> {
        for &cid in &b.children {
            let child = self.tree.get(cid);
            if let BoxKind::Generated {
                pseudo,
                ref content,
            } = child.kind
                && pseudo == target_pseudo
                && let ContentValue::Items(items) = content
            {
                let mut out = String::new();
                for item in items {
                    match item {
                        ContentItem::Text(t) => out.push_str(t),
                        ContentItem::Counter { name, .. }
                            if name.eq_ignore_ascii_case("footnote") =>
                        {
                            out.push_str(&seq.to_string());
                        }
                        _ => {}
                    }
                }
                if !out.is_empty() {
                    return Some(out);
                }
            }
        }
        None
    }

    fn prepare_footnote(&mut self, seq: usize, box_id: BoxId, max_w: f32) -> PreparedFootnote {
        let b = self.tree.get(box_id).clone();
        let fn_font_size = b.style.font_size_pt.clamp(7.5, 9.5);
        let marker = self
            .find_footnote_pseudo_text(&b, PseudoElement::FootnoteMarker, seq)
            .unwrap_or_else(|| format!("{seq}. "));
        let mut spans = vec![InlineSpan::plain(
            marker,
            fn_font_size,
            false,
            false,
            ColorRgba::rgb(40, 40, 40),
        )];
        let mut body_spans = Vec::new();
        for &cid in &b.children {
            let child = self.tree.get(cid);
            if matches!(
                child.kind,
                BoxKind::Generated {
                    pseudo: PseudoElement::FootnoteCall | PseudoElement::FootnoteMarker,
                    ..
                }
            ) {
                continue;
            }
            if child.kind.is_block_level() && !body_spans.is_empty() {
                body_spans.push(InlineSpan {
                    text: "\n".to_owned(),
                    font_size_pt: fn_font_size,
                    bold: false,
                    mono: false,
                    color: ColorRgba::BLACK,
                    paint: None,
                    href: None,
                    preserve_whitespace: true,
                    superscript: false,
                    footnote_call: None,
                    leader_pattern: None,
                });
            }
            self.collect_inline_spans(cid, &mut body_spans, false, false, None, false);
        }
        for s in &mut body_spans {
            s.font_size_pt = s.font_size_pt.min(fn_font_size);
        }
        spans.extend(body_spans);
        let lines = layout_inline_spans(
            &spans,
            max_w.max(48.0),
            TextAlign::Left,
            Some(1.35),
            self.fonts,
        );
        let height_pt = lines
            .iter()
            .map(|l| l.line_height_pt)
            .sum::<f32>()
            .max(10.0)
            + 2.0;
        PreparedFootnote {
            seq,
            box_id,
            policy: b.style.footnote_policy,
            lines,
            height_pt,
        }
    }

    fn emit_shaped_line(&mut self, line: &ShapedLine, x_origin: f32, tag: &SemanticTag) {
        let baseline_y = self.current.cursor_y + line.ascent_pt;
        for run in &line.runs {
            self.current.items.push(TaggedDrawItem {
                tag: tag.clone(),
                item: DrawItem::TextRun {
                    x: x_origin + run.inline_offset_pt,
                    baseline_y: baseline_y + run.baseline_shift_pt,
                    font_id: run.font_id,
                    font_size_pt: run.font_size_pt,
                    color: run.effective_paint(),
                    text: run.text.clone(),
                    glyphs: run.glyphs.clone(),
                    advance_pt: run.advance_pt,
                    rotation_deg: 0.0,
                    href: run.href.clone(),
                },
            });
        }
        self.current.cursor_y += line.line_height_pt;
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    fn layout_heading(&mut self, b: &LayoutBox, level: u8, indent_pt: f32) {
        let plain_title = collect_plain_text(self.tree, b.id).trim().to_owned();
        if plain_title.is_empty() {
            return;
        }
        let font_size = match level {
            1 => 20.0_f32,
            2 => 15.0,
            3 => 12.5,
            4 => 11.0,
            _ => 10.0,
        };
        let paint = b
            .style
            .color
            .as_deref()
            .and_then(parse_css_paint_color)
            .unwrap_or(PaintColor::BLACK);
        let span = InlineSpan::plain_paint(plain_title.clone(), font_size, true, false, paint);
        let max_w = (self.current.content_w() - indent_pt).max(72.0);
        let lines = layout_inline_spans(&[span], max_w, b.style.text_align, Some(1.3), self.fonts);
        let block_h: f32 = lines.iter().map(|l| l.line_height_pt).sum();
        let top_gap = if self.current.has_content {
            match level {
                1 => 14.0,
                2 => 11.0,
                _ => 8.0,
            }
        } else {
            0.0
        };
        // Keep heading with at least ~28pt of following body text.
        if self.current.has_content && self.current.remaining_h() < top_gap + block_h + 28.0 {
            self.advance_column_or_page();
        } else {
            self.current.cursor_y += top_gap;
        }
        self.update_anchor(b);

        // Update running strings (e.g. `h1 { string-set: doc-title content(text); }`).
        for entry in &b.style.string_set {
            self.running_strings
                .insert(entry.name.clone(), plain_title.clone());
            self.current
                .running_strings
                .insert(entry.name.clone(), plain_title.clone());
        }

        let outline_y = self.current.cursor_y;
        self.outlines.push(OutlineEntry {
            level,
            title: plain_title,
            page_index: self.current.page_number - 1,
            y_pt: outline_y,
            html_id: b.html_id.clone(),
        });

        let x_origin = self.current.content_x() + indent_pt;
        let tag = SemanticTag::Heading(level);
        for line in &lines {
            self.emit_shaped_line(line, x_origin, &tag);
        }
        if level == 1 {
            let y = self.current.cursor_y + 1.5;
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: DrawItem::Line {
                    x1: x_origin,
                    y1: y,
                    x2: x_origin + max_w,
                    y2: y,
                    color: PaintColor::rgb(180, 180, 180),
                    width_pt: 0.75,
                },
            });
            self.current.cursor_y += 6.0;
        } else {
            self.current.cursor_y += 3.0;
        }
        self.current.mark_col_progress();
    }

    fn layout_paragraph_box(
        &mut self,
        b: &LayoutBox,
        tag: SemanticTag,
        indent_pt: f32,
        bold: bool,
        keep_with_next: bool,
    ) {
        let mut spans = Vec::new();
        self.collect_inline_spans(b.id, &mut spans, bold, false, None, false);
        if spans
            .iter()
            .all(|s| s.text.trim().is_empty() && s.leader_pattern.is_none())
        {
            return;
        }
        let bg_fill = b
            .style
            .background_color
            .as_deref()
            .and_then(parse_css_paint_color);
        let max_w = (self.current.content_w() - indent_pt).max(72.0);
        let lines = layout_inline_spans(&spans, max_w, b.style.text_align, Some(1.45), self.fonts);
        if lines.is_empty() {
            return;
        }
        let total_h: f32 = lines.iter().map(|l| l.line_height_pt).sum();
        if keep_with_next && self.current.has_content && self.current.remaining_h() < total_h + 18.0
        {
            self.advance_column_or_page();
        }
        self.update_anchor(b);
        if let Some(fill) = bg_fill {
            let x = self.current.content_x() + indent_pt;
            let y = self.current.cursor_y;
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: DrawItem::Rect {
                    rect: RectPt {
                        x,
                        y,
                        w: max_w,
                        h: total_h,
                    },
                    fill: Some(fill),
                    stroke: None,
                },
            });
        }
        self.emit_lines_paginated(
            &lines,
            indent_pt,
            &tag,
            b.style.orphans,
            b.style.widows,
            b.style.break_inside,
        );
        self.current.cursor_y += 5.0;
        self.current.mark_col_progress();
    }

    fn emit_lines_paginated(
        &mut self,
        lines: &[ShapedLine],
        indent_pt: f32,
        tag: &SemanticTag,
        orphans: u16,
        widows: u16,
        break_inside: BreakInside,
    ) {
        let has_footnotes = lines.iter().any(|l| !l.footnote_calls.is_empty());
        if !has_footnotes {
            let total_h: f32 = lines.iter().map(|l| l.line_height_pt).sum();
            if break_inside == BreakInside::Avoid
                && self.current.has_content
                && total_h <= self.current.content_h()
                && total_h > self.current.remaining_h()
            {
                self.advance_column_or_page();
            }

            let orphans_n = orphans.max(1) as usize;
            let widows_n = widows.max(1) as usize;
            let mut idx = 0usize;
            while idx < lines.len() {
                let line = &lines[idx];
                if line.line_height_pt > self.current.remaining_h() && self.current.has_content {
                    self.advance_column_or_page();
                }
                let mut fit = 0usize;
                let mut used = 0.0_f32;
                while idx + fit < lines.len()
                    && used + lines[idx + fit].line_height_pt <= self.current.remaining_h()
                {
                    used += lines[idx + fit].line_height_pt;
                    fit += 1;
                }
                if fit == 0 {
                    fit = 1;
                }
                let remaining_after = lines.len() - (idx + fit);
                if remaining_after > 0 && self.current.has_content {
                    if fit < orphans_n {
                        self.advance_column_or_page();
                        continue;
                    }
                    if remaining_after < widows_n && fit > orphans_n {
                        fit = fit.saturating_sub(widows_n - remaining_after).max(1);
                    }
                }

                let x_origin = self.current.content_x() + indent_pt;
                for l in &lines[idx..idx + fit] {
                    self.emit_shaped_line(l, x_origin, tag);
                }
                idx += fit;
                if idx < lines.len() {
                    self.advance_column_or_page();
                }
            }
            return;
        }

        // Line-by-line placement when the block contains footnote calls (`float: footnote`).
        if break_inside == BreakInside::Avoid && self.current.has_content {
            let total_body_h: f32 = lines.iter().map(|l| l.line_height_pt).sum();
            if total_body_h <= self.current.content_h() && total_body_h > self.current.remaining_h()
            {
                self.advance_column_or_page();
            }
        }
        for line in lines {
            if line.footnote_calls.is_empty() {
                if line.line_height_pt > self.current.remaining_h() && self.current.has_content {
                    self.advance_column_or_page();
                }
                let x_origin = self.current.content_x() + indent_pt;
                self.emit_shaped_line(line, x_origin, tag);
                continue;
            }

            let notes: Vec<PreparedFootnote> = line
                .footnote_calls
                .iter()
                .map(|&(seq, fid)| self.prepare_footnote(seq, fid, self.current.page_content_w()))
                .collect();
            let chrome = if self.current.footnotes.is_empty() {
                self.current.footnote_area_chrome_h()
            } else {
                0.0
            };
            let delta_fn_h = chrome + notes.iter().map(|n| n.height_pt).sum::<f32>();
            let any_line_policy = notes
                .iter()
                .any(|n| matches!(n.policy, FootnotePolicy::Line | FootnotePolicy::Block));

            if line.line_height_pt + delta_fn_h <= self.current.remaining_h() {
                let x_origin = self.current.content_x() + indent_pt;
                self.emit_shaped_line(line, x_origin, tag);
                for note in notes {
                    self.current.push_footnote(note);
                }
            } else if any_line_policy {
                if self.current.has_content {
                    let prev_w = self.current.page_content_w();
                    self.advance_column_or_page();
                    let new_w = self.current.page_content_w();
                    let placed_notes = if (new_w - prev_w).abs() > 1.0 {
                        notes
                            .iter()
                            .map(|n| self.prepare_footnote(n.seq, n.box_id, new_w))
                            .collect()
                    } else {
                        notes
                    };
                    for note in placed_notes {
                        self.current.push_footnote(note);
                    }
                    let x_origin = self.current.content_x() + indent_pt;
                    self.emit_shaped_line(line, x_origin, tag);
                } else {
                    // Empty page: place both to guarantee termination.
                    let x_origin = self.current.content_x() + indent_pt;
                    self.emit_shaped_line(line, x_origin, tag);
                    for note in notes {
                        self.current.push_footnote(note);
                    }
                }
            } else if line.line_height_pt <= self.current.remaining_h() {
                // `footnote-policy: auto`: keep body line here, defer notes to next page.
                let x_origin = self.current.content_x() + indent_pt;
                self.emit_shaped_line(line, x_origin, tag);
                self.deferred_footnotes.extend(notes);
            } else {
                if self.current.has_content {
                    self.advance_column_or_page();
                }
                let x_origin = self.current.content_x() + indent_pt;
                self.emit_shaped_line(line, x_origin, tag);
                for note in notes {
                    if note.height_pt <= self.current.remaining_h() {
                        self.current.push_footnote(note);
                    } else {
                        self.deferred_footnotes.push(note);
                    }
                }
            }
        }
    }

    fn layout_pre_block(&mut self, b: &LayoutBox, indent_pt: f32) {
        let raw = collect_plain_text(self.tree, b.id);
        let text = raw.trim_end_matches('\n');
        if text.is_empty() {
            return;
        }
        let pad = 6.0_f32;
        let max_w = (self.current.content_w() - indent_pt - pad * 2.0).max(48.0);
        let mut span = InlineSpan::plain(
            text.to_owned(),
            8.5,
            false,
            true,
            ColorRgba::rgb(30, 35, 45),
        );
        span.preserve_whitespace = true;
        let lines = layout_inline_spans(&[span], max_w, TextAlign::Left, Some(1.35), self.fonts);
        let box_h: f32 = lines.iter().map(|l| l.line_height_pt).sum::<f32>() + pad * 2.0;

        if self.current.has_content
            && box_h <= self.current.content_h()
            && box_h > self.current.remaining_h()
        {
            self.advance_column_or_page();
        }

        let rect = RectPt {
            x: self.current.content_x() + indent_pt,
            y: self.current.cursor_y,
            w: (self.current.content_w() - indent_pt).max(48.0),
            h: box_h.min(self.current.remaining_h().max(box_h)),
        };
        self.current.items.push(TaggedDrawItem {
            tag: SemanticTag::Artifact,
            item: DrawItem::Rect {
                rect,
                fill: Some(PaintColor::rgb(245, 247, 250)),
                stroke: Some((PaintColor::rgb(210, 216, 224), 0.5)),
            },
        });
        self.current.cursor_y += pad;
        for line in &lines {
            if line.line_height_pt > self.current.remaining_h() && self.current.has_content {
                self.advance_column_or_page();
            }
            self.emit_shaped_line(
                line,
                self.current.content_x() + indent_pt + pad,
                &SemanticTag::Code,
            );
        }
        self.current.cursor_y += pad + 5.0;
        self.current.mark_col_progress();
    }

    fn layout_chrome_container(
        &mut self,
        b: &LayoutBox,
        tag: SemanticTag,
        indent_pt: f32,
        is_quote: bool,
    ) {
        let pad = 8.0_f32;
        let inner_indent = indent_pt + pad + 4.0;
        let start_y = self.current.cursor_y;
        let start_page = self.current.page_number;
        let start_col = self.current.col_index;

        if self.current.has_content && self.current.remaining_h() < 36.0 {
            self.advance_column_or_page();
        }
        let draw_start_y =
            if self.current.page_number == start_page && self.current.col_index == start_col {
                start_y
            } else {
                self.current.cursor_y
            };
        let draw_page = self.current.page_number;
        let draw_col = self.current.col_index;

        self.current.cursor_y += pad * 0.6;
        for &cid in &b.children {
            self.layout_box(cid, inner_indent);
        }
        self.current.cursor_y += pad * 0.3;

        if self.current.page_number == draw_page && self.current.col_index == draw_col {
            let h = (self.current.cursor_y - draw_start_y).max(16.0);
            let bar_x = self.current.content_x() + indent_pt;
            let bar_color = if is_quote {
                PaintColor::rgb(160, 170, 185)
            } else {
                PaintColor::rgb(66, 133, 244)
            };
            self.current.items.insert(
                0,
                TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Rect {
                        rect: RectPt {
                            x: bar_x,
                            y: draw_start_y,
                            w: (self.current.content_w() - indent_pt).max(48.0),
                            h,
                        },
                        fill: Some(if is_quote {
                            PaintColor::rgb(250, 250, 252)
                        } else {
                            PaintColor::rgb(242, 246, 253)
                        }),
                        stroke: None,
                    },
                },
            );
            self.current.items.push(TaggedDrawItem {
                tag,
                item: DrawItem::Line {
                    x1: bar_x + 1.5,
                    y1: draw_start_y,
                    x2: bar_x + 1.5,
                    y2: draw_start_y + h,
                    color: bar_color,
                    width_pt: 2.5,
                },
            });
        }
        self.current.cursor_y += 5.0;
        self.current.mark_col_progress();
    }

    fn layout_list_item(&mut self, b: &LayoutBox, ordered: bool, index: usize, indent_pt: f32) {
        let bullet = if ordered {
            format!("{index}.")
        } else {
            "•".to_owned()
        };
        let marker_w = 16.0_f32;
        let marker_span = InlineSpan::plain(
            bullet,
            b.style.font_size_pt.clamp(8.0, 14.0),
            false,
            false,
            ColorRgba::BLACK,
        );
        let marker_lines = layout_inline_spans(
            &[marker_span],
            marker_w,
            TextAlign::Left,
            Some(1.45),
            self.fonts,
        );
        let mut spans = Vec::new();
        let mut nested_blocks = Vec::new();
        for &cid in &b.children {
            let child = self.tree.get(cid);
            if matches!(child.tag.as_deref(), Some("ul" | "ol")) {
                nested_blocks.push(cid);
            } else {
                self.collect_inline_spans(cid, &mut spans, false, false, None, false);
            }
        }
        let body_indent = indent_pt + marker_w;
        let max_w = (self.current.content_w() - body_indent).max(48.0);
        let body_lines =
            layout_inline_spans(&spans, max_w, TextAlign::Left, Some(1.45), self.fonts);

        if let Some(first_body) = body_lines.first()
            && first_body.line_height_pt > self.current.remaining_h()
            && self.current.has_content
        {
            self.advance_column_or_page();
        }

        let start_y = self.current.cursor_y;
        if let Some(ml) = marker_lines.first() {
            let saved_y = self.current.cursor_y;
            self.current.cursor_y = start_y;
            self.emit_shaped_line(
                ml,
                self.current.content_x() + indent_pt + 2.0,
                &SemanticTag::ListItem,
            );
            self.current.cursor_y = saved_y;
        }
        self.emit_lines_paginated(
            &body_lines,
            body_indent,
            &SemanticTag::ListItem,
            1,
            1,
            BreakInside::Auto,
        );
        self.current.cursor_y += 2.0;
        self.current.mark_col_progress();
        for nested in nested_blocks {
            self.layout_box(nested, body_indent);
        }
    }

    fn layout_hr(&mut self, b: &LayoutBox, indent_pt: f32) {
        if b.dom_node.is_some_and(|nid| {
            self.doc.dom.has_class(nid, "sorane-pagebreak")
                || self.doc.dom.has_class(nid, "sorane-columnbreak")
        }) {
            return;
        }
        if self.current.remaining_h() < 12.0 && self.current.has_content {
            self.advance_column_or_page();
        }
        let y = self.current.cursor_y + 5.0;
        let x = self.current.content_x() + indent_pt;
        self.current.items.push(TaggedDrawItem {
            tag: SemanticTag::Artifact,
            item: DrawItem::Line {
                x1: x,
                y1: y,
                x2: x + (self.current.content_w() - indent_pt).max(32.0),
                y2: y,
                color: PaintColor::rgb(200, 200, 200),
                width_pt: 0.75,
            },
        });
        self.current.cursor_y += 10.0;
        self.current.mark_col_progress();
    }

    fn place_table_section_grid(
        &self,
        row_ids: &[BoxId],
        is_header_section: bool,
    ) -> (Vec<RawTableCell>, usize) {
        let row_count = row_ids.len();
        let mut occupied: Vec<Vec<bool>> = vec![Vec::new(); row_count];
        let mut placed = Vec::new();
        let mut max_cols = 1usize;

        for (r, &tr_id) in row_ids.iter().enumerate() {
            let tr = self.tree.get(tr_id);
            let mut col = 0usize;
            for &cid in &tr.children {
                let cell = self.tree.get(cid);
                let (colspan, rowspan) = match cell.kind {
                    BoxKind::TableCell { colspan, rowspan } => {
                        ((colspan as usize).max(1), (rowspan as usize).max(1))
                    }
                    _ => continue,
                };
                let eff_rowspan = rowspan.min((row_count - r).max(1));
                loop {
                    let slot_free = (r..r + eff_rowspan).all(|rr| {
                        (col..col + colspan)
                            .all(|cc| !occupied[rr].get(cc).copied().unwrap_or(false))
                    });
                    if slot_free {
                        break;
                    }
                    col += 1;
                }
                for occ_row in &mut occupied[r..r + eff_rowspan] {
                    if occ_row.len() < col + colspan {
                        occ_row.resize(col + colspan, false);
                    }
                    for slot in &mut occ_row[col..col + colspan] {
                        *slot = true;
                    }
                }
                max_cols = max_cols.max(col + colspan);
                let is_header = is_header_section || cell.tag.as_deref() == Some("th");
                placed.push(RawTableCell {
                    row: r,
                    col,
                    colspan,
                    rowspan: eff_rowspan,
                    is_header,
                    box_id: cid,
                });
                col += colspan;
            }
        }
        (placed, max_cols)
    }

    fn measure_table_section(
        &mut self,
        row_count: usize,
        raw_cells: Vec<RawTableCell>,
        col_w: f32,
        pad: f32,
    ) -> MeasuredTableSection {
        let mut row_heights = vec![16.0_f32; row_count];
        let mut cells = Vec::with_capacity(raw_cells.len());
        let mut min_heights = Vec::with_capacity(raw_cells.len());

        for rc in raw_cells {
            let cell_w = col_w * rc.colspan as f32;
            let mut spans = Vec::new();
            self.collect_inline_spans(rc.box_id, &mut spans, rc.is_header, false, None, false);
            if spans.is_empty() {
                let text = collect_plain_text(self.tree, rc.box_id);
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    spans.push(InlineSpan::plain(
                        trimmed.to_owned(),
                        9.0,
                        rc.is_header,
                        false,
                        ColorRgba::BLACK,
                    ));
                }
            } else {
                for s in &mut spans {
                    s.font_size_pt = s.font_size_pt.min(9.0);
                    if rc.is_header {
                        s.bold = true;
                    }
                }
            }
            let lines = layout_inline_spans(
                &spans,
                (cell_w - pad * 2.0).max(16.0),
                TextAlign::Left,
                Some(1.3),
                self.fonts,
            );
            let min_h = lines.iter().map(|l| l.line_height_pt).sum::<f32>() + pad * 2.0;
            min_heights.push(min_h);
            cells.push(PlacedTableCell {
                row: rc.row,
                col: rc.col,
                colspan: rc.colspan,
                rowspan: rc.rowspan,
                is_header: rc.is_header,
                box_id: rc.box_id,
                lines,
            });
        }

        // Pass 1: single-row cells establish baseline row heights.
        for (cell, &min_h) in cells.iter().zip(min_heights.iter()) {
            if cell.rowspan == 1 {
                row_heights[cell.row] = row_heights[cell.row].max(min_h);
            }
        }
        // Pass 2: distribute any excess height of rowspan > 1 cells across their spanned rows.
        for (cell, &min_h) in cells.iter().zip(min_heights.iter()) {
            if cell.rowspan > 1 {
                let span_sum: f32 = row_heights[cell.row..cell.row + cell.rowspan].iter().sum();
                if min_h > span_sum {
                    let add = (min_h - span_sum) / cell.rowspan as f32;
                    for h in &mut row_heights[cell.row..cell.row + cell.rowspan] {
                        *h += add;
                    }
                }
            }
        }

        MeasuredTableSection {
            row_count,
            row_heights,
            cells,
        }
    }

    fn emit_table_band(
        &mut self,
        section: &MeasuredTableSection,
        rows: std::ops::Range<usize>,
        base_x: f32,
        col_w: f32,
        pad: f32,
    ) {
        if rows.is_empty() {
            return;
        }
        let band_start_y = self.current.cursor_y;
        let mut y_offsets = Vec::with_capacity(rows.len() + 1);
        let mut acc = 0.0_f32;
        for r in rows.clone() {
            y_offsets.push(acc);
            acc += section.row_heights[r];
        }
        let band_h = acc;

        for cell in &section.cells {
            if !rows.contains(&cell.row) {
                continue;
            }
            let cell_x = base_x + cell.col as f32 * col_w;
            let cell_w = cell.colspan as f32 * col_w;
            let cell_y = band_start_y + y_offsets[cell.row - rows.start];
            let end_row = (cell.row + cell.rowspan).min(rows.end);
            let cell_h: f32 = section.row_heights[cell.row..end_row].iter().sum();
            let cell_box = self.tree.get(cell.box_id).clone();
            if cell_box.html_id.is_some() {
                let saved_y = self.current.cursor_y;
                self.current.cursor_y = cell_y;
                self.record_anchor(&cell_box);
                self.current.cursor_y = saved_y;
            }

            let fill = cell.is_header.then(|| PaintColor::rgb(240, 243, 248));
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: DrawItem::Rect {
                    rect: RectPt {
                        x: cell_x,
                        y: cell_y,
                        w: cell_w,
                        h: cell_h,
                    },
                    fill,
                    stroke: Some((PaintColor::rgb(190, 198, 210), 0.5)),
                },
            });
            let cell_tag = if cell.is_header {
                SemanticTag::TableHeaderCell
            } else {
                SemanticTag::TableDataCell
            };
            let saved_y = self.current.cursor_y;
            self.current.cursor_y = cell_y + pad;
            for line in &cell.lines {
                self.emit_shaped_line(line, cell_x + pad, &cell_tag);
            }
            self.current.cursor_y = saved_y;
        }
        self.current.cursor_y = band_start_y + band_h;
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    fn layout_table(&mut self, b: &LayoutBox, indent_pt: f32) {
        let mut header_rows = Vec::new();
        let mut body_rows = Vec::new();
        let mut footer_rows = Vec::new();

        for &sec_id in &b.children {
            let sec = self.tree.get(sec_id);
            match sec.kind {
                BoxKind::TableSection(TableSectionKind::Header) => {
                    for &tr_id in &sec.children {
                        if matches!(self.tree.get(tr_id).kind, BoxKind::TableRow) {
                            header_rows.push(tr_id);
                        }
                    }
                }
                BoxKind::TableSection(TableSectionKind::Body) => {
                    for &tr_id in &sec.children {
                        if matches!(self.tree.get(tr_id).kind, BoxKind::TableRow) {
                            body_rows.push(tr_id);
                        }
                    }
                }
                BoxKind::TableSection(TableSectionKind::Footer) => {
                    for &tr_id in &sec.children {
                        if matches!(self.tree.get(tr_id).kind, BoxKind::TableRow) {
                            footer_rows.push(tr_id);
                        }
                    }
                }
                BoxKind::TableRow => body_rows.push(sec_id),
                _ => {}
            }
        }
        if header_rows.is_empty() && body_rows.is_empty() && footer_rows.is_empty() {
            return;
        }

        let (raw_hdr, hdr_cols) = self.place_table_section_grid(&header_rows, true);
        let (raw_body, body_cols) = self.place_table_section_grid(&body_rows, false);
        let (raw_ftr, ftr_cols) = self.place_table_section_grid(&footer_rows, false);
        let total_cols = hdr_cols.max(body_cols).max(ftr_cols).max(1);

        let table_w = (self.current.content_w() - indent_pt).max(48.0);
        let col_w = table_w / total_cols as f32;
        let pad = 4.0_f32;

        let hdr_sec = self.measure_table_section(header_rows.len(), raw_hdr, col_w, pad);
        let body_sec = self.measure_table_section(body_rows.len(), raw_body, col_w, pad);
        let ftr_sec = self.measure_table_section(footer_rows.len(), raw_ftr, col_w, pad);

        let body_groups = compute_row_groups(body_sec.row_count, &body_sec.cells);
        let header_h: f32 = hdr_sec.row_heights.iter().sum();
        let body_h: f32 = body_sec.row_heights.iter().sum();
        let footer_h: f32 = ftr_sec.row_heights.iter().sum();
        let total_h = header_h + body_h + footer_h;

        self.current.cursor_y += 4.0;
        if b.style.break_inside == BreakInside::Avoid
            && self.current.has_content
            && total_h <= self.current.content_h()
            && total_h > self.current.remaining_h()
        {
            self.advance_column_or_page();
        } else {
            let first_body_h = body_groups
                .first()
                .map(|g| body_sec.row_heights[g.clone()].iter().sum::<f32>())
                .unwrap_or(0.0);
            if !hdr_sec.cells.is_empty()
                && self.current.has_content
                && (header_h + first_body_h) > self.current.remaining_h()
                && (header_h + first_body_h) <= self.current.content_h()
            {
                self.advance_column_or_page();
            }
        }
        self.update_anchor(b);

        if !hdr_sec.cells.is_empty() {
            let base_x = self.current.content_x() + indent_pt;
            self.emit_table_band(&hdr_sec, 0..hdr_sec.row_count, base_x, col_w, pad);
        }

        let repeat_hdr = !hdr_sec.cells.is_empty();
        for group in body_groups {
            let group_h: f32 = body_sec.row_heights[group.clone()].iter().sum();
            if group_h > self.current.remaining_h() && self.current.has_content {
                self.advance_column_or_page();
                if repeat_hdr && header_h < self.current.content_h() * 0.5 {
                    let base_x = self.current.content_x() + indent_pt;
                    self.emit_table_band(&hdr_sec, 0..hdr_sec.row_count, base_x, col_w, pad);
                }
            }
            let base_x = self.current.content_x() + indent_pt;
            self.emit_table_band(&body_sec, group, base_x, col_w, pad);
        }

        if !ftr_sec.cells.is_empty() {
            if footer_h > self.current.remaining_h() && self.current.has_content {
                self.advance_column_or_page();
                if repeat_hdr && header_h < self.current.content_h() * 0.5 {
                    let base_x = self.current.content_x() + indent_pt;
                    self.emit_table_band(&hdr_sec, 0..hdr_sec.row_count, base_x, col_w, pad);
                }
            }
            let base_x = self.current.content_x() + indent_pt;
            self.emit_table_band(&ftr_sec, 0..ftr_sec.row_count, base_x, col_w, pad);
        }
        self.current.cursor_y += 6.0;
        self.current.mark_col_progress();
    }

    fn layout_replaced(&mut self, b: &LayoutBox, kind: &ReplacedKind, indent_pt: f32) {
        let max_w = (self.current.content_w() - indent_pt).max(32.0);
        let max_h = (self.current.content_h() * 0.6).max(32.0);

        match kind {
            ReplacedKind::Svg { xml } => {
                self.place_svg_bytes(xml.as_bytes(), "", max_w, max_h, indent_pt);
            }
            ReplacedKind::Image { src, alt } => {
                if let Some(b64) = src.strip_prefix("data:image/svg+xml;base64,") {
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                    {
                        self.place_svg_bytes(&bytes, alt, max_w, max_h, indent_pt);
                    }
                } else if let Some(b64) = src.strip_prefix("data:image/png;base64,") {
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                    {
                        self.place_raster_bytes(
                            bytes,
                            ImageFormat::Png,
                            alt,
                            max_w,
                            max_h,
                            indent_pt,
                        );
                    }
                } else if let Some(b64) = src
                    .strip_prefix("data:image/jpeg;base64,")
                    .or_else(|| src.strip_prefix("data:image/jpg;base64,"))
                    && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                {
                    self.place_raster_bytes(bytes, ImageFormat::Jpeg, alt, max_w, max_h, indent_pt);
                }
            }
            ReplacedKind::MathMl { xml } => {
                let text = strip_xml_tags(xml);
                if text.trim().is_empty() {
                    return;
                }
                let pad = 6.0_f32;
                let span = InlineSpan::plain(
                    text.trim().to_owned(),
                    b.style.font_size_pt.clamp(9.0, 14.0),
                    false,
                    true,
                    ColorRgba::rgb(25, 45, 70),
                );
                let lines = layout_inline_spans(
                    &[span],
                    (max_w - pad * 2.0).max(32.0),
                    TextAlign::Center,
                    Some(1.4),
                    self.fonts,
                );
                let box_h = lines.iter().map(|l| l.line_height_pt).sum::<f32>() + pad * 2.0;
                if box_h > self.current.remaining_h() && self.current.has_content {
                    self.advance_column_or_page();
                }
                self.update_anchor(b);
                let x = self.current.content_x() + indent_pt;
                let y = self.current.cursor_y;
                self.current.items.push(TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Rect {
                        rect: RectPt {
                            x,
                            y,
                            w: max_w,
                            h: box_h,
                        },
                        fill: Some(PaintColor::rgb(248, 250, 252)),
                        stroke: None,
                    },
                });
                self.current.cursor_y += pad;
                for line in &lines {
                    self.emit_shaped_line(line, x + pad, &SemanticTag::Paragraph);
                }
                self.current.cursor_y += pad + 4.0;
                self.current.mark_col_progress();
            }
        }
    }

    fn place_svg_bytes(&mut self, bytes: &[u8], alt: &str, max_w: f32, max_h: f32, indent_pt: f32) {
        let opts = usvg::Options {
            fontdb: self.usvg_fontdb.clone(),
            ..Default::default()
        };
        let (iw, ih) = usvg::Tree::from_data(bytes, &opts)
            .map(|t| (t.size().width().max(1.0), t.size().height().max(1.0)))
            .unwrap_or((240.0, 120.0));
        let scale = (max_w / iw).min(max_h / ih).min(1.0);
        let w = (iw * scale).max(1.0);
        let h = (ih * scale).max(1.0);

        if h > self.current.remaining_h() && self.current.has_content {
            self.advance_column_or_page();
        }
        let x = self.current.content_x() + indent_pt + ((max_w - w) * 0.5).max(0.0);
        let y = self.current.cursor_y;
        self.current.items.push(TaggedDrawItem {
            tag: SemanticTag::Figure {
                alt: alt.to_owned(),
            },
            item: DrawItem::Svg {
                rect: RectPt { x, y, w, h },
                svg_bytes: bytes.to_vec(),
            },
        });
        self.current.cursor_y += h + 6.0;
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    fn place_raster_bytes(
        &mut self,
        data: Vec<u8>,
        format: ImageFormat,
        alt: &str,
        max_w: f32,
        max_h: f32,
        indent_pt: f32,
    ) {
        let w = max_w.min(320.0);
        let h = (w * 0.6).min(max_h);
        if h > self.current.remaining_h() && self.current.has_content {
            self.advance_column_or_page();
        }
        let x = self.current.content_x() + indent_pt + ((max_w - w) * 0.5).max(0.0);
        let y = self.current.cursor_y;
        self.current.items.push(TaggedDrawItem {
            tag: SemanticTag::Figure {
                alt: alt.to_owned(),
            },
            item: DrawItem::RasterImage {
                rect: RectPt { x, y, w, h },
                data,
                format,
            },
        });
        self.current.cursor_y += h + 6.0;
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    fn layout_taffy_container(&mut self, b: &LayoutBox, indent_pt: f32) {
        use taffy::prelude::*;

        let children: Vec<BoxId> = b
            .children
            .iter()
            .copied()
            .filter(|&cid| !is_empty_whitespace_box(self.tree, cid))
            .collect();
        if children.is_empty() {
            return;
        }

        let container_w = (self.current.content_w() - indent_pt).max(48.0);
        let root_fs = self
            .doc
            .dom
            .document_element()
            .map(|_id| self.tree.boxes[0].style.font_size_pt)
            .unwrap_or(12.0);
        let col_gap = b.style.column_gap_pt.unwrap_or(0.0).max(0.0);
        let row_gap = b.style.row_gap_pt.unwrap_or(col_gap).max(0.0);

        let mut taffy: TaffyTree<BoxId> = TaffyTree::new();
        let mut child_nodes = Vec::with_capacity(children.len());
        for &cid in &children {
            let cs = &self.tree.get(cid).style;
            let leaf_style = Style {
                flex_grow: cs.flex_grow,
                flex_shrink: cs.flex_shrink,
                size: Size::auto(),
                ..Default::default()
            };
            let Ok(nid) = taffy.new_leaf_with_context(leaf_style, cid) else {
                return;
            };
            child_nodes.push((nid, cid));
        }

        let mut root_style = Style {
            display: if matches!(b.kind, BoxKind::GridContainer) {
                taffy::Display::Grid
            } else {
                taffy::Display::Flex
            },
            size: Size {
                width: Dimension::length(container_w),
                height: Dimension::auto(),
            },
            gap: Size {
                width: LengthPercentage::length(col_gap),
                height: LengthPercentage::length(row_gap),
            },
            flex_direction: match b.style.flex_direction {
                FlexDirectionStyle::Row => FlexDirection::Row,
                FlexDirectionStyle::RowReverse => FlexDirection::RowReverse,
                FlexDirectionStyle::Column => FlexDirection::Column,
                FlexDirectionStyle::ColumnReverse => FlexDirection::ColumnReverse,
            },
            flex_wrap: match b.style.flex_wrap {
                FlexWrapStyle::NoWrap => FlexWrap::NoWrap,
                FlexWrapStyle::Wrap => FlexWrap::Wrap,
                FlexWrapStyle::WrapReverse => FlexWrap::WrapReverse,
            },
            align_items: Some(match b.style.align_items {
                AlignItemsStyle::Stretch => AlignItems::Stretch,
                AlignItemsStyle::Start => AlignItems::Start,
                AlignItemsStyle::End => AlignItems::End,
                AlignItemsStyle::Center => AlignItems::Center,
            }),
            justify_content: Some(match b.style.justify_content {
                JustifyContentStyle::Start => JustifyContent::Start,
                JustifyContentStyle::End => JustifyContent::End,
                JustifyContentStyle::Center => JustifyContent::Center,
                JustifyContentStyle::SpaceBetween => JustifyContent::SpaceBetween,
                JustifyContentStyle::SpaceAround => JustifyContent::SpaceAround,
                JustifyContentStyle::SpaceEvenly => JustifyContent::SpaceEvenly,
            }),
            ..Default::default()
        };

        if matches!(b.kind, BoxKind::GridContainer) {
            let spec = b
                .style
                .grid_template_columns
                .as_deref()
                .unwrap_or("repeat(2, 1fr)");
            root_style.grid_template_columns =
                parse_grid_template_columns(spec, b.style.font_size_pt, root_fs, container_w);
        }

        let taffy_children: Vec<taffy::NodeId> = child_nodes.iter().map(|(n, _)| *n).collect();
        let Ok(root) = taffy.new_with_children(root_style, &taffy_children) else {
            return;
        };

        let tree_ref = self.tree;
        let fonts_ref = self.fonts;
        let usvg_ref = &self.usvg_fontdb;
        let _ = taffy.compute_layout_with_measure(
            root,
            Size {
                width: AvailableSpace::Definite(container_w),
                height: AvailableSpace::MaxContent,
            },
            |known, avail, _nid, ctx, _style| {
                let Some(&cid) = ctx.as_deref() else {
                    return Size::ZERO;
                };
                let probe_w = known
                    .width
                    .unwrap_or(match avail.width {
                        AvailableSpace::Definite(w) => w,
                        AvailableSpace::MinContent => 72.0,
                        AvailableSpace::MaxContent => container_w,
                    })
                    .max(24.0);
                let h = measure_box_in_width(tree_ref, cid, probe_w, fonts_ref, usvg_ref);
                Size {
                    width: known.width.unwrap_or(probe_w),
                    height: known.height.unwrap_or(h),
                }
            },
        );

        let total_h = taffy
            .layout(root)
            .map(|l| l.size.height)
            .unwrap_or(16.0)
            .max(12.0);
        if self.current.has_content
            && total_h <= self.current.content_h()
            && total_h > self.current.remaining_h()
        {
            self.advance_column_or_page();
        }
        self.update_anchor(b);

        let origin_x = self.current.content_x() + indent_pt;
        let origin_y = self.current.cursor_y;

        for (nid, cid) in child_nodes {
            let Ok(cl) = taffy.layout(nid) else {
                continue;
            };
            let rect = RectPt {
                x: origin_x + cl.location.x,
                y: origin_y + cl.location.y,
                w: cl.size.width.max(1.0),
                h: cl.size.height.max(1.0),
            };
            self.render_box_in_rect(cid, rect);
        }
        self.current.cursor_y = origin_y + total_h + 8.0;
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    fn render_box_in_rect(&mut self, box_id: BoxId, rect: RectPt) {
        let b = self.tree.get(box_id).clone();
        let saved_y = self.current.cursor_y;
        self.current.cursor_y = rect.y;
        self.record_anchor(&b);
        self.current.cursor_y = saved_y;

        let is_card = self.doc.dom.is_some_class(b.dom_node, "sorane-card")
            || b.style.border_width.block_start > 0.0
            || b.style.background_color.is_some();

        let (pad_l, pad_r, pad_t) = resolved_inner_padding(&b, is_card);
        if is_card {
            let fill = b
                .style
                .background_color
                .as_deref()
                .and_then(parse_css_paint_color)
                .or_else(|| Some(PaintColor::rgb(250, 251, 253)));
            let stroke_w = if b.style.border_width.block_start > 0.0 {
                b.style.border_width.block_start.clamp(0.5, 2.0)
            } else {
                0.6
            };
            let stroke_color = b
                .style
                .border_color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or_else(|| PaintColor::rgb(205, 212, 224));
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: DrawItem::Rect {
                    rect,
                    fill,
                    stroke: Some((stroke_color, stroke_w)),
                },
            });
        }

        let inner_x = rect.x + pad_l;
        let inner_w = (rect.w - pad_l - pad_r).max(16.0);
        let mut cur_y = rect.y + pad_t;
        self.render_subtree_in_column(box_id, inner_x, inner_w, &mut cur_y);
    }

    fn render_subtree_in_column(&mut self, box_id: BoxId, x: f32, max_w: f32, cur_y: &mut f32) {
        let b = self.tree.get(box_id).clone();
        if matches!(b.kind, BoxKind::Text(_)) {
            let mut spans = Vec::new();
            self.collect_inline_spans(box_id, &mut spans, false, false, None, false);
            let lines =
                layout_inline_spans(&spans, max_w, b.style.text_align, Some(1.4), self.fonts);
            for line in &lines {
                self.emit_line_at(line, x, *cur_y, &SemanticTag::Paragraph);
                *cur_y += line.line_height_pt;
            }
            return;
        }
        if let BoxKind::Replaced(ReplacedKind::Svg { ref xml }) = b.kind {
            let bytes = xml.as_bytes();
            let opts = usvg::Options {
                fontdb: self.usvg_fontdb.clone(),
                ..Default::default()
            };
            let (iw, ih) = usvg::Tree::from_data(bytes, &opts)
                .map(|t| (t.size().width().max(1.0), t.size().height().max(1.0)))
                .unwrap_or((120.0, 60.0));
            let scale = (max_w / iw).min(1.0);
            let w = (iw * scale).max(1.0);
            let h = (ih * scale).max(1.0);
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Figure { alt: String::new() },
                item: DrawItem::Svg {
                    rect: RectPt { x, y: *cur_y, w, h },
                    svg_bytes: bytes.to_vec(),
                },
            });
            *cur_y += h + 4.0;
            return;
        }
        if let BoxKind::Replaced(ReplacedKind::Image { ref src, ref alt }) = b.kind {
            if let Some(b64) = src.strip_prefix("data:image/svg+xml;base64,")
                && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
            {
                let opts = usvg::Options {
                    fontdb: self.usvg_fontdb.clone(),
                    ..Default::default()
                };
                let (iw, ih) = usvg::Tree::from_data(&bytes, &opts)
                    .map(|t| (t.size().width().max(1.0), t.size().height().max(1.0)))
                    .unwrap_or((180.0, 60.0));
                let scale = (max_w / iw).min(1.0);
                let w = (iw * scale).max(1.0);
                let h = (ih * scale).max(1.0);
                self.current.items.push(TaggedDrawItem {
                    tag: SemanticTag::Figure { alt: alt.clone() },
                    item: DrawItem::Svg {
                        rect: RectPt {
                            x: x + (max_w - w) * 0.5,
                            y: *cur_y,
                            w,
                            h,
                        },
                        svg_bytes: bytes,
                    },
                });
                *cur_y += h + 6.0;
                self.current.has_content = true;
            }
            return;
        }

        let tag = b.tag.as_deref().unwrap_or("");
        if matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
            let level = tag[1..].parse::<u8>().unwrap_or(3);
            let text = collect_plain_text(self.tree, b.id).trim().to_owned();
            if !text.is_empty() {
                let fs = match level {
                    1 => 14.0,
                    2 => 12.5,
                    3 => 11.0,
                    _ => 10.0,
                };
                let span = InlineSpan::plain(text, fs, true, false, ColorRgba::BLACK);
                let lines =
                    layout_inline_spans(&[span], max_w, b.style.text_align, Some(1.3), self.fonts);
                for line in &lines {
                    self.emit_line_at(line, x, *cur_y, &SemanticTag::Heading(level));
                    *cur_y += line.line_height_pt;
                }
                *cur_y += 3.0;
            }
            return;
        }

        if tag == "pre" {
            let text = collect_plain_text(self.tree, b.id);
            let trimmed = text.trim_end_matches('\n');
            if !trimmed.is_empty() {
                let mut span = InlineSpan::plain(
                    trimmed.to_owned(),
                    8.0,
                    false,
                    true,
                    ColorRgba::rgb(30, 35, 45),
                );
                span.preserve_whitespace = true;
                let lines =
                    layout_inline_spans(&[span], max_w, TextAlign::Left, Some(1.3), self.fonts);
                for line in &lines {
                    self.emit_line_at(line, x, *cur_y, &SemanticTag::Code);
                    *cur_y += line.line_height_pt;
                }
                *cur_y += 3.0;
            }
            return;
        }

        let has_block_or_replaced = b.children.iter().any(|&cid| {
            let child = self.tree.get(cid);
            child.kind.is_block_level() || contains_replaced(self.tree, cid)
        });
        if matches!(b.kind, BoxKind::AnonymousBlock)
            || matches!(tag, "p" | "li" | "dt" | "dd" | "figcaption" | "summary")
            || (!has_block_or_replaced && !b.children.is_empty())
        {
            let mut spans = Vec::new();
            let bold = tag == "dt" || self.doc.dom.is_some_class(b.dom_node, "sorane-card-title");
            self.collect_inline_spans(b.id, &mut spans, bold, false, None, false);
            if !spans
                .iter()
                .all(|s| s.text.trim().is_empty() && s.leader_pattern.is_none())
            {
                let lines =
                    layout_inline_spans(&spans, max_w, b.style.text_align, Some(1.4), self.fonts);
                let sem_tag = if tag == "li" {
                    SemanticTag::ListItem
                } else {
                    SemanticTag::Paragraph
                };
                for line in &lines {
                    self.emit_line_at(line, x, *cur_y, &sem_tag);
                    *cur_y += line.line_height_pt;
                }
                *cur_y += 3.0;
            }
            return;
        }

        for &cid in &b.children {
            let child = self.tree.get(cid).clone();
            let saved_y = self.current.cursor_y;
            self.current.cursor_y = *cur_y;
            self.record_anchor(&child);
            self.current.cursor_y = saved_y;
            self.render_subtree_in_column(cid, x, max_w, cur_y);
        }
    }

    fn layout_vertical_box(&mut self, b: &LayoutBox) {
        if b.style.writing_mode == WritingMode::HorizontalTb {
            self.layout_horizontal_island(b);
            return;
        }
        let tag = b.tag.as_deref().unwrap_or("");
        match &b.kind {
            BoxKind::Replaced(kind) => {
                self.layout_horizontal_island_replaced(b, kind);
            }
            BoxKind::Table => {
                self.layout_horizontal_island(b);
            }
            _ => match tag {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = tag[1..].parse::<u8>().unwrap_or(1);
                    self.layout_vertical_heading(b, level);
                }
                "pre" => {
                    self.layout_horizontal_island(b);
                }
                "hr" => {
                    if !b
                        .dom_node
                        .is_some_and(|nid| self.doc.dom.has_class(nid, "sorane-pagebreak"))
                    {
                        self.current.island_x = None;
                        self.current.cursor_x -= 12.0;
                    }
                }
                "p" | "dt" | "dd" | "figcaption" | "summary" | "li" => {
                    let sem = if tag == "li" {
                        SemanticTag::ListItem
                    } else {
                        SemanticTag::Paragraph
                    };
                    self.layout_vertical_paragraph(b, sem, tag == "dt");
                }
                _ => {
                    if matches!(b.kind, BoxKind::AnonymousBlock | BoxKind::Text(_)) {
                        self.layout_vertical_paragraph(b, SemanticTag::Paragraph, false);
                    } else {
                        let has_block_or_replaced = b.children.iter().any(|&cid| {
                            let child = self.tree.get(cid);
                            child.kind.is_block_level() || contains_replaced(self.tree, cid)
                        });
                        if !has_block_or_replaced && !b.children.is_empty() {
                            self.layout_vertical_paragraph(b, SemanticTag::Paragraph, false);
                        } else {
                            for &cid in &b.children {
                                self.layout_box(cid, 0.0);
                            }
                        }
                    }
                }
            },
        }
    }

    fn layout_vertical_heading(&mut self, b: &LayoutBox, level: u8) {
        self.current.island_x = None;
        let plain_title = collect_plain_text(self.tree, b.id).trim().to_owned();
        if plain_title.is_empty() {
            return;
        }
        let fs = match level {
            1 => 18.0_f32,
            2 => 14.0,
            3 => 12.0,
            _ => 10.5,
        };
        let item = VerticalInlineItem::Text {
            text: plain_title.clone(),
            font_size_pt: fs,
            bold: true,
            mono: false,
            color: ColorRgba::BLACK,
            orientation: b.style.text_orientation,
            emphasis: None,
            href: None,
            footnote_call: None,
        };
        let max_h = self.current.vertical_inline_h();
        let lines = layout_vertical_items(
            &[item],
            max_h,
            b.style.line_break,
            b.style.hanging_punctuation,
            1.65,
            self.fonts,
        );
        let needed_w: f32 = lines.iter().map(|l| l.line_pitch_pt).sum();
        if self.current.has_content && needed_w + 12.0 > self.current.remaining_block_w() {
            let pn = self.current.page_name.clone();
            self.start_new_page(pn, false);
        }
        self.update_anchor(b);

        for entry in &b.style.string_set {
            self.running_strings
                .insert(entry.name.clone(), plain_title.clone());
            self.current
                .running_strings
                .insert(entry.name.clone(), plain_title.clone());
        }
        self.outlines.push(OutlineEntry {
            level,
            title: plain_title,
            page_index: self.current.page_number - 1,
            y_pt: self.current.content_y(),
            html_id: b.html_id.clone(),
        });

        let tag = SemanticTag::Heading(level);
        self.emit_vertical_lines_paginated(&lines, &tag);
        self.current.cursor_x -= match level {
            1 => 12.0,
            2 => 8.0,
            _ => 6.0,
        };
    }

    fn layout_vertical_paragraph(&mut self, b: &LayoutBox, tag: SemanticTag, bold: bool) {
        self.current.island_x = None;
        let mut items = Vec::new();
        self.collect_vertical_items(b.id, &mut items, bold, false, None, None);
        if items.is_empty() {
            return;
        }
        let max_h = self.current.vertical_inline_h();
        let lines = layout_vertical_items(
            &items,
            max_h,
            b.style.line_break,
            b.style.hanging_punctuation,
            1.75,
            self.fonts,
        );
        if lines.is_empty() {
            return;
        }
        self.update_anchor(b);
        self.emit_vertical_lines_paginated(&lines, &tag);
        self.current.cursor_x -= 6.0;
    }

    fn collect_vertical_items(
        &mut self,
        box_id: BoxId,
        out: &mut Vec<VerticalInlineItem>,
        bold: bool,
        mono: bool,
        emphasis: Option<char>,
        href: Option<String>,
    ) {
        let b = self.tree.get(box_id).clone();
        let cur_emph = b
            .style
            .text_emphasis
            .as_deref()
            .and_then(parse_emphasis_mark)
            .or(emphasis);
        let next_bold = bold
            || b.style.font_weight >= 600
            || matches!(b.tag.as_deref(), Some("strong" | "b" | "th"));
        let next_mono = mono
            || matches!(b.tag.as_deref(), Some("code" | "kbd" | "samp" | "pre"))
            || b.style
                .font_family
                .as_deref()
                .is_some_and(|f| f.to_ascii_lowercase().contains("mono"));
        let next_href = if b.tag.as_deref() == Some("a") {
            b.dom_node
                .and_then(|nid| self.doc.dom.attr(nid, "href"))
                .map(str::to_owned)
                .or(href)
        } else {
            href
        };
        let color = b
            .style
            .color
            .as_deref()
            .and_then(parse_css_color)
            .unwrap_or(ColorRgba::BLACK);

        if matches!(b.kind, BoxKind::Footnote) {
            self.footnote_seq += 1;
            let seq = self.footnote_seq;
            let call_text = self
                .find_footnote_pseudo_text(&b, PseudoElement::FootnoteCall, seq)
                .unwrap_or_else(|| format!("[{seq}]"));
            out.push(VerticalInlineItem::Text {
                text: call_text,
                font_size_pt: (b.style.font_size_pt * 0.65).max(6.5),
                bold: false,
                mono: false,
                color: ColorRgba::rgb(60, 60, 120),
                orientation: b.style.text_orientation,
                emphasis: None,
                href: None,
                footnote_call: Some((seq, box_id)),
            });
            return;
        }
        if matches!(b.kind, BoxKind::LineBreak) {
            out.push(VerticalInlineItem::LineBreak);
            return;
        }
        if matches!(b.kind, BoxKind::Generated { .. }) {
            return;
        }
        if b.style.text_combine_upright == TextCombineUpright::All {
            let t = collect_plain_text(self.tree, box_id);
            if !t.trim().is_empty() {
                out.push(VerticalInlineItem::TateChuYoko {
                    text: t,
                    font_size_pt: b.style.font_size_pt.clamp(6.0, 36.0),
                    bold: next_bold,
                    color,
                    emphasis: cur_emph,
                    href: next_href,
                });
            }
            return;
        }
        if matches!(b.kind, BoxKind::Ruby) {
            let mut base = String::new();
            let mut ruby_text = String::new();
            for &cid in &b.children {
                let child = self.tree.get(cid);
                match child.kind {
                    BoxKind::RubyText => ruby_text.push_str(&collect_plain_text(self.tree, cid)),
                    _ => base.push_str(&collect_plain_text(self.tree, cid)),
                }
            }
            if !base.is_empty() {
                out.push(VerticalInlineItem::Ruby {
                    base,
                    ruby_text,
                    font_size_pt: b.style.font_size_pt.clamp(6.0, 36.0),
                    bold: next_bold,
                    color,
                    ruby_position: b.style.ruby_position,
                    ruby_align: b.style.ruby_align,
                    href: next_href,
                });
            }
            return;
        }
        if let BoxKind::Text(ref t) = b.kind {
            if !t.is_empty() {
                out.push(VerticalInlineItem::Text {
                    text: t.clone(),
                    font_size_pt: b.style.font_size_pt.clamp(6.0, 36.0),
                    bold: next_bold,
                    mono: next_mono,
                    color,
                    orientation: b.style.text_orientation,
                    emphasis: cur_emph,
                    href: next_href,
                    footnote_call: None,
                });
            }
            return;
        }
        for &cid in &b.children {
            self.collect_vertical_items(
                cid,
                out,
                next_bold,
                next_mono,
                cur_emph,
                next_href.clone(),
            );
        }
    }

    fn emit_vertical_lines_paginated(&mut self, lines: &[VerticalShapedLine], tag: &SemanticTag) {
        for line in lines {
            if line.line_pitch_pt > self.current.remaining_block_w() && self.current.has_content {
                let pn = self.current.page_name.clone();
                self.start_new_page(pn, false);
            }
            if !line.footnote_calls.is_empty() {
                let notes: Vec<PreparedFootnote> = line
                    .footnote_calls
                    .iter()
                    .map(|&(seq, fid)| self.prepare_footnote(seq, fid, self.current.content_w()))
                    .collect();
                for note in notes {
                    let chrome = if self.current.footnotes.is_empty() {
                        self.current.footnote_area_chrome_h()
                    } else {
                        0.0
                    };
                    if self.current.footnote_area_h + chrome + note.height_pt
                        <= self.current.content_h() * 0.45
                    {
                        self.current.push_footnote(note);
                    } else {
                        self.deferred_footnotes.push(note);
                    }
                }
            }
            let col_center_x = self.current.cursor_x - line.line_pitch_pt * 0.5;
            let top_y = self.current.content_y();
            for run in &line.runs {
                self.current.items.push(TaggedDrawItem {
                    tag: tag.clone(),
                    item: DrawItem::TextRun {
                        x: col_center_x + run.cross_offset_pt,
                        baseline_y: top_y + run.inline_offset_pt,
                        font_id: run.font_id,
                        font_size_pt: run.font_size_pt,
                        color: PaintColor::Rgba(run.color),
                        text: run.text.clone(),
                        glyphs: run.glyphs.clone(),
                        advance_pt: run.advance_pt,
                        rotation_deg: run.rotation_deg,
                        href: run.href.clone(),
                    },
                });
            }
            self.current.cursor_x -= line.line_pitch_pt;
            self.current.has_content = true;
        }
    }

    fn ensure_horizontal_island_band(&mut self) -> (f32, f32) {
        if let Some(bx) = self.current.island_x {
            return (bx, self.current.island_w);
        }
        let band_w = (self.current.content_w() * 0.62).clamp(160.0, self.current.content_w());
        if band_w > self.current.remaining_block_w() && self.current.has_content {
            let pn = self.current.page_name.clone();
            self.start_new_page(pn, false);
        }
        let band_x = (self.current.cursor_x - band_w).max(self.current.content_x());
        self.current.cursor_x = band_x - 8.0;
        self.current.island_x = Some(band_x);
        self.current.island_w = band_w;
        self.current.island_y = self.current.content_y();
        (band_x, band_w)
    }

    fn layout_horizontal_island(&mut self, b: &LayoutBox) {
        let (band_x, band_w) = self.ensure_horizontal_island_band();
        let mut cur_y = self.current.island_y;
        let max_y = self.current.content_y() + self.current.vertical_inline_h();

        let tag = b.tag.as_deref().unwrap_or("");
        if matches!(b.kind, BoxKind::Table) {
            let mut hdr_rows = Vec::new();
            let mut body_rows = Vec::new();
            for &sec_id in &b.children {
                let sec = self.tree.get(sec_id);
                match sec.kind {
                    BoxKind::TableSection(TableSectionKind::Header) => {
                        for &tr_id in &sec.children {
                            if matches!(self.tree.get(tr_id).kind, BoxKind::TableRow) {
                                hdr_rows.push(tr_id);
                            }
                        }
                    }
                    BoxKind::TableSection(TableSectionKind::Body) => {
                        for &tr_id in &sec.children {
                            if matches!(self.tree.get(tr_id).kind, BoxKind::TableRow) {
                                body_rows.push(tr_id);
                            }
                        }
                    }
                    BoxKind::TableRow => body_rows.push(sec_id),
                    _ => {}
                }
            }
            let (raw_hdr, hdr_cols) = self.place_table_section_grid(&hdr_rows, true);
            let (raw_body, body_cols) = self.place_table_section_grid(&body_rows, false);
            let total_cols = hdr_cols.max(body_cols).max(1);
            let col_w = band_w / total_cols as f32;
            let pad = 4.0_f32;
            let hdr_sec = self.measure_table_section(hdr_rows.len(), raw_hdr, col_w, pad);
            let body_sec = self.measure_table_section(body_rows.len(), raw_body, col_w, pad);
            let est_h: f32 =
                hdr_sec.row_heights.iter().sum::<f32>() + body_sec.row_heights.iter().sum::<f32>();
            if cur_y + est_h > max_y && cur_y > self.current.content_y() + 1.0 {
                self.current.island_x = None;
                let (nbx, _nbw) = self.ensure_horizontal_island_band();
                cur_y = self.current.island_y;
                let saved_y = self.current.cursor_y;
                self.current.cursor_y = cur_y;
                self.emit_table_band(&hdr_sec, 0..hdr_sec.row_count, nbx, col_w, pad);
                self.emit_table_band(&body_sec, 0..body_sec.row_count, nbx, col_w, pad);
                self.current.island_y = self.current.cursor_y + 10.0;
                self.current.cursor_y = saved_y;
                return;
            }
            let saved_y = self.current.cursor_y;
            self.current.cursor_y = cur_y;
            if !hdr_sec.cells.is_empty() {
                self.emit_table_band(&hdr_sec, 0..hdr_sec.row_count, band_x, col_w, pad);
            }
            if !body_sec.cells.is_empty() {
                self.emit_table_band(&body_sec, 0..body_sec.row_count, band_x, col_w, pad);
            }
            self.current.island_y = self.current.cursor_y + 10.0;
            self.current.cursor_y = saved_y;
            return;
        }

        if tag == "pre" {
            let text = collect_plain_text(self.tree, b.id);
            let trimmed = text.trim_end_matches('\n');
            if trimmed.is_empty() {
                return;
            }
            let pad = 6.0_f32;
            let mut span = InlineSpan::plain(
                trimmed.to_owned(),
                8.5,
                false,
                true,
                ColorRgba::rgb(30, 35, 45),
            );
            span.preserve_whitespace = true;
            let lines = layout_inline_spans(
                &[span],
                (band_w - pad * 2.0).max(32.0),
                TextAlign::Left,
                Some(1.35),
                self.fonts,
            );
            let box_h = lines.iter().map(|l| l.line_height_pt).sum::<f32>() + pad * 2.0;
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: DrawItem::Rect {
                    rect: RectPt {
                        x: band_x,
                        y: cur_y,
                        w: band_w,
                        h: box_h,
                    },
                    fill: Some(PaintColor::rgb(245, 247, 250)),
                    stroke: Some((PaintColor::rgb(210, 216, 224), 0.5)),
                },
            });
            cur_y += pad;
            for line in &lines {
                self.emit_line_at(line, band_x + pad, cur_y, &SemanticTag::Code);
                cur_y += line.line_height_pt;
            }
            self.current.island_y = cur_y + pad + 10.0;
            return;
        }

        if let BoxKind::Replaced(ref kind) = b.kind {
            self.layout_horizontal_island_replaced(b, kind);
            return;
        }

        self.render_subtree_in_column(b.id, band_x, band_w, &mut cur_y);
        self.current.island_y = cur_y + 10.0;
    }

    fn layout_horizontal_island_replaced(&mut self, _b: &LayoutBox, kind: &ReplacedKind) {
        let (band_x, band_w) = self.ensure_horizontal_island_band();
        let cur_y = self.current.island_y;
        match kind {
            ReplacedKind::Svg { xml } => {
                let bytes = xml.as_bytes();
                let opts = usvg::Options {
                    fontdb: self.usvg_fontdb.clone(),
                    ..Default::default()
                };
                let (iw, ih) = usvg::Tree::from_data(bytes, &opts)
                    .map(|t| (t.size().width().max(1.0), t.size().height().max(1.0)))
                    .unwrap_or((180.0, 60.0));
                let scale = (band_w / iw).min(1.0);
                let w = (iw * scale).max(1.0);
                let h = (ih * scale).max(1.0);
                self.current.items.push(TaggedDrawItem {
                    tag: SemanticTag::Figure { alt: String::new() },
                    item: DrawItem::Svg {
                        rect: RectPt {
                            x: band_x + (band_w - w) * 0.5,
                            y: cur_y,
                            w,
                            h,
                        },
                        svg_bytes: bytes.to_vec(),
                    },
                });
                self.current.island_y = cur_y + h + 10.0;
                self.current.has_content = true;
            }
            ReplacedKind::Image { src, alt } => {
                if let Some(b64) = src.strip_prefix("data:image/svg+xml;base64,")
                    && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                {
                    let opts = usvg::Options {
                        fontdb: self.usvg_fontdb.clone(),
                        ..Default::default()
                    };
                    let (iw, ih) = usvg::Tree::from_data(&bytes, &opts)
                        .map(|t| (t.size().width().max(1.0), t.size().height().max(1.0)))
                        .unwrap_or((180.0, 60.0));
                    let scale = (band_w / iw).min(1.0);
                    let w = (iw * scale).max(1.0);
                    let h = (ih * scale).max(1.0);
                    self.current.items.push(TaggedDrawItem {
                        tag: SemanticTag::Figure { alt: alt.clone() },
                        item: DrawItem::Svg {
                            rect: RectPt {
                                x: band_x + (band_w - w) * 0.5,
                                y: cur_y,
                                w,
                                h,
                            },
                            svg_bytes: bytes,
                        },
                    });
                    self.current.island_y = cur_y + h + 10.0;
                    self.current.has_content = true;
                }
            }
            ReplacedKind::MathMl { xml } => {
                let text = strip_xml_tags(xml);
                if !text.trim().is_empty() {
                    let span = InlineSpan::plain(
                        text.trim().to_owned(),
                        10.0,
                        false,
                        true,
                        ColorRgba::rgb(25, 45, 70),
                    );
                    let lines = layout_inline_spans(
                        &[span],
                        band_w,
                        TextAlign::Center,
                        Some(1.4),
                        self.fonts,
                    );
                    let mut y = cur_y;
                    for line in &lines {
                        self.emit_line_at(line, band_x, y, &SemanticTag::Paragraph);
                        y += line.line_height_pt;
                    }
                    self.current.island_y = y + 8.0;
                }
            }
        }
    }

    fn emit_line_at(&mut self, line: &ShapedLine, x_origin: f32, top_y: f32, tag: &SemanticTag) {
        let baseline_y = top_y + line.ascent_pt;
        for run in &line.runs {
            self.current.items.push(TaggedDrawItem {
                tag: tag.clone(),
                item: DrawItem::TextRun {
                    x: x_origin + run.inline_offset_pt,
                    baseline_y: baseline_y + run.baseline_shift_pt,
                    font_id: run.font_id,
                    font_size_pt: run.font_size_pt,
                    color: run.effective_paint(),
                    text: run.text.clone(),
                    glyphs: run.glyphs.clone(),
                    advance_pt: run.advance_pt,
                    rotation_deg: 0.0,
                    href: run.href.clone(),
                },
            });
        }
        self.current.has_content = true;
    }

    fn finalize(mut self) -> (FragmentTree, bool) {
        self.flush_pending_break();
        let mut guard = 0usize;
        while (!self.deferred_footnotes.is_empty()
            || !self.deferred_top_floats.is_empty()
            || !self.deferred_bottom_floats.is_empty())
            && guard < 16
        {
            let pn = self.current.page_name.clone();
            self.start_new_page(pn, false);
            guard += 1;
        }
        let last = self.current.finish();
        self.completed.push(last);
        let total_pages = self.completed.len();

        let mut pages = Vec::with_capacity(total_pages);
        for (mut page, master, running_strings) in self.completed {
            let mut prefix_items = Vec::new();
            // 1. Watermark SVG behind page content.
            if let Some(bg) = master.background_image.as_deref()
                && let Some(b64_start) = bg.find("data:image/svg+xml;base64,")
            {
                let rest = &bg[b64_start + "data:image/svg+xml;base64,".len()..];
                let end = rest.find(['"', '\'', ')']).unwrap_or(rest.len());
                if let Ok(svg_bytes) =
                    base64::engine::general_purpose::STANDARD.decode(rest[..end].trim())
                {
                    let wm_size = page.size.width_pt.min(page.size.height_pt) * 0.72;
                    let wm_rect = RectPt {
                        x: (page.size.width_pt - wm_size) * 0.5,
                        y: (page.size.height_pt - wm_size) * 0.5,
                        w: wm_size,
                        h: wm_size,
                    };
                    prefix_items.push(TaggedDrawItem {
                        tag: SemanticTag::Artifact,
                        item: DrawItem::Svg {
                            rect: wm_rect,
                            svg_bytes,
                        },
                    });
                }
            }
            if !prefix_items.is_empty() {
                prefix_items.extend(page.items);
                page.items = prefix_items;
            }

            // 2. Evaluate running header / footer margin boxes.
            let content_w =
                (page.size.width_pt - page.margin_pt.left - page.margin_pt.right).max(72.0);
            for (box_type, mb) in &master.margin_boxes {
                let text = eval_margin_box_content(
                    &mb.content,
                    &running_strings,
                    page.display_page_number,
                    total_pages,
                );
                if text.trim().is_empty() {
                    continue;
                }
                let (is_top, align) = match box_type {
                    MarginBoxType::TopLeft => (true, TextAlign::Left),
                    MarginBoxType::TopCenter => (true, TextAlign::Center),
                    MarginBoxType::TopRight => (true, TextAlign::Right),
                    MarginBoxType::BottomLeft => (false, TextAlign::Left),
                    MarginBoxType::BottomCenter => (false, TextAlign::Center),
                    MarginBoxType::BottomRight => (false, TextAlign::Right),
                    _ => continue,
                };
                let font_size_pt = mb.font_size_pt.unwrap_or(9.0);
                let paint = mb
                    .color
                    .as_deref()
                    .and_then(parse_css_paint_color)
                    .unwrap_or_else(|| PaintColor::rgb(85, 85, 85));
                let span = InlineSpan::plain_paint(
                    text,
                    font_size_pt,
                    matches!(box_type, MarginBoxType::TopCenter),
                    false,
                    paint,
                );
                let lines = layout_inline_spans(&[span], content_w, align, Some(1.2), self.fonts);
                if let Some(line) = lines.first() {
                    let baseline_y = if is_top {
                        (page.margin_pt.top * 0.55).max(font_size_pt + 2.0)
                    } else {
                        page.size.height_pt - (page.margin_pt.bottom * 0.45).max(10.0)
                    };
                    for run in &line.runs {
                        page.items.push(TaggedDrawItem {
                            tag: SemanticTag::Artifact,
                            item: DrawItem::TextRun {
                                x: page.margin_pt.left + run.inline_offset_pt,
                                baseline_y: baseline_y + run.baseline_shift_pt,
                                font_id: run.font_id,
                                font_size_pt: run.font_size_pt,
                                color: run.effective_paint(),
                                text: run.text.clone(),
                                glyphs: run.glyphs.clone(),
                                advance_pt: run.advance_pt,
                                rotation_deg: 0.0,
                                href: None,
                            },
                        });
                    }
                }
            }

            pages.push(page);
        }

        let used_forward_refs = self.used_forward_refs;
        (
            FragmentTree {
                pages,
                outlines: self.outlines,
                anchors: self.anchors,
                convergence: ConvergenceInfo::default(),
            },
            used_forward_refs,
        )
    }
}

struct RawTableCell {
    row: usize,
    col: usize,
    colspan: usize,
    rowspan: usize,
    is_header: bool,
    box_id: BoxId,
}

struct PlacedTableCell {
    row: usize,
    col: usize,
    colspan: usize,
    rowspan: usize,
    is_header: bool,
    box_id: BoxId,
    lines: Vec<ShapedLine>,
}

struct MeasuredTableSection {
    row_count: usize,
    row_heights: Vec<f32>,
    cells: Vec<PlacedTableCell>,
}

fn compute_row_groups(row_count: usize, cells: &[PlacedTableCell]) -> Vec<std::ops::Range<usize>> {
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

fn resolve_target_id(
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

fn can_delegate_to_taffy(tree: &LogicalBoxTree, box_id: BoxId) -> bool {
    let b = tree.get(box_id);
    if b.children
        .iter()
        .all(|&cid| is_empty_whitespace_box(tree, cid))
    {
        return false;
    }
    for &cid in &b.children {
        if has_fragmentation_barrier(tree, cid) {
            return false;
        }
    }
    true
}

fn has_fragmentation_barrier(tree: &LogicalBoxTree, box_id: BoxId) -> bool {
    let b = tree.get(box_id);
    if matches!(b.kind, BoxKind::Footnote | BoxKind::Table)
        || matches!(
            b.style.break_before,
            BreakValue::Page | BreakValue::Right | BreakValue::Left
        )
        || matches!(
            b.style.break_after,
            BreakValue::Page | BreakValue::Right | BreakValue::Left
        )
        || b.style.page.is_some()
    {
        return true;
    }
    b.children
        .iter()
        .any(|&cid| has_fragmentation_barrier(tree, cid))
}

fn is_empty_whitespace_box(tree: &LogicalBoxTree, box_id: BoxId) -> bool {
    let b = tree.get(box_id);
    matches!(&b.kind, BoxKind::Text(t) if t.trim().is_empty())
}

trait DomClassExt {
    fn is_some_class(&self, node: Option<crate::dom::NodeId>, cls: &str) -> bool;
}

impl DomClassExt for crate::dom::Dom {
    fn is_some_class(&self, node: Option<crate::dom::NodeId>, cls: &str) -> bool {
        node.is_some_and(|nid| self.has_class(nid, cls))
    }
}

fn resolved_inner_padding(b: &LayoutBox, is_card: bool) -> (f32, f32, f32) {
    let fs = b.style.font_size_pt;
    let default_pad = if is_card { 8.0 } else { 0.0 };
    let pad_l = b
        .style
        .padding
        .inline_start
        .to_pt(fs, 12.0, None)
        .unwrap_or(default_pad)
        .max(default_pad);
    let pad_r = b
        .style
        .padding
        .inline_end
        .to_pt(fs, 12.0, None)
        .unwrap_or(default_pad)
        .max(default_pad);
    let pad_t = b
        .style
        .padding
        .block_start
        .to_pt(fs, 12.0, None)
        .unwrap_or(default_pad)
        .max(default_pad);
    (pad_l, pad_r, pad_t)
}

fn measure_box_in_width(
    tree: &LogicalBoxTree,
    box_id: BoxId,
    max_w: f32,
    fonts: &FontBundle,
    usvg_fontdb: &std::sync::Arc<usvg::fontdb::Database>,
) -> f32 {
    let b = tree.get(box_id);
    let is_card = b.style.border_width.block_start > 0.0 || b.style.background_color.is_some();
    let (pad_l, pad_r, pad_t) = resolved_inner_padding(b, is_card);
    let inner_w = (max_w - pad_l - pad_r).max(16.0);
    let inner_h = measure_subtree_height(tree, box_id, inner_w, fonts, usvg_fontdb);
    (inner_h + pad_t * 2.0).max(14.0)
}

fn measure_subtree_height(
    tree: &LogicalBoxTree,
    box_id: BoxId,
    max_w: f32,
    fonts: &FontBundle,
    usvg_fontdb: &std::sync::Arc<usvg::fontdb::Database>,
) -> f32 {
    let b = tree.get(box_id);
    if matches!(b.kind, BoxKind::Text(_)) {
        let mut spans = Vec::new();
        collect_measure_spans(tree, box_id, &mut spans, false, false);
        let lines = layout_inline_spans(&spans, max_w, b.style.text_align, Some(1.4), fonts);
        return lines.iter().map(|l| l.line_height_pt).sum();
    }
    if let BoxKind::Replaced(ReplacedKind::Svg { ref xml }) = b.kind {
        let opts = usvg::Options {
            fontdb: usvg_fontdb.clone(),
            ..Default::default()
        };
        let (iw, ih) = usvg::Tree::from_data(xml.as_bytes(), &opts)
            .map(|t| (t.size().width().max(1.0), t.size().height().max(1.0)))
            .unwrap_or((120.0, 60.0));
        let scale = (max_w / iw).min(1.0);
        return (ih * scale).max(1.0) + 4.0;
    }
    let tag = b.tag.as_deref().unwrap_or("");
    if matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
        let level = tag[1..].parse::<u8>().unwrap_or(3);
        let text = collect_plain_text(tree, b.id).trim().to_owned();
        if text.is_empty() {
            return 0.0;
        }
        let fs = match level {
            1 => 14.0,
            2 => 12.5,
            3 => 11.0,
            _ => 10.0,
        };
        let span = InlineSpan::plain(text, fs, true, false, ColorRgba::BLACK);
        let lines = layout_inline_spans(&[span], max_w, b.style.text_align, Some(1.3), fonts);
        return lines.iter().map(|l| l.line_height_pt).sum::<f32>() + 3.0;
    }
    if tag == "pre" {
        let text = collect_plain_text(tree, b.id);
        let trimmed = text.trim_end_matches('\n');
        if trimmed.is_empty() {
            return 0.0;
        }
        let mut span = InlineSpan::plain(
            trimmed.to_owned(),
            8.0,
            false,
            true,
            ColorRgba::rgb(30, 35, 45),
        );
        span.preserve_whitespace = true;
        let lines = layout_inline_spans(&[span], max_w, TextAlign::Left, Some(1.3), fonts);
        return lines.iter().map(|l| l.line_height_pt).sum::<f32>() + 3.0;
    }
    let has_block_or_replaced = b.children.iter().any(|&cid| {
        let child = tree.get(cid);
        child.kind.is_block_level() || contains_replaced(tree, cid)
    });
    if matches!(b.kind, BoxKind::AnonymousBlock)
        || matches!(tag, "p" | "li" | "dt" | "dd" | "figcaption" | "summary")
        || (!has_block_or_replaced && !b.children.is_empty())
    {
        let mut spans = Vec::new();
        collect_measure_spans(tree, b.id, &mut spans, tag == "dt", false);
        if spans.iter().all(|s| s.text.trim().is_empty()) {
            return 0.0;
        }
        let lines = layout_inline_spans(&spans, max_w, b.style.text_align, Some(1.4), fonts);
        return lines.iter().map(|l| l.line_height_pt).sum::<f32>() + 3.0;
    }
    b.children
        .iter()
        .map(|&cid| measure_subtree_height(tree, cid, max_w, fonts, usvg_fontdb))
        .sum()
}

fn collect_measure_spans(
    tree: &LogicalBoxTree,
    box_id: BoxId,
    out: &mut Vec<InlineSpan>,
    bold: bool,
    mono: bool,
) {
    let b = tree.get(box_id);
    if matches!(b.kind, BoxKind::LineBreak) {
        let mut s = InlineSpan::plain(
            "\n".to_owned(),
            b.style.font_size_pt,
            bold,
            mono,
            ColorRgba::BLACK,
        );
        s.preserve_whitespace = true;
        out.push(s);
        return;
    }
    if let BoxKind::Text(ref t) = b.kind {
        let mut s = InlineSpan::plain(
            t.clone(),
            b.style.font_size_pt.clamp(6.0, 24.0),
            bold,
            mono,
            ColorRgba::BLACK,
        );
        s.preserve_whitespace = matches!(b.style.white_space.as_str(), "pre" | "pre-wrap");
        out.push(s);
        return;
    }
    let next_bold = bold
        || b.style.font_weight >= 600
        || matches!(b.tag.as_deref(), Some("strong" | "b" | "th"));
    let next_mono = mono || matches!(b.tag.as_deref(), Some("code" | "kbd" | "samp" | "pre"));
    for &cid in &b.children {
        collect_measure_spans(tree, cid, out, next_bold, next_mono);
    }
}

fn split_top_level_tracks(raw: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start: Option<usize> = None;
    for (i, ch) in raw.char_indices() {
        match ch {
            '(' => {
                if start.is_none() {
                    start = Some(i);
                }
                depth += 1;
            }
            ')' => {
                depth = depth.saturating_sub(1);
            }
            c if c.is_whitespace() && depth == 0 => {
                if let Some(s) = start.take() {
                    out.push(&raw[s..i]);
                }
            }
            _ => {
                if start.is_none() {
                    start = Some(i);
                }
            }
        }
    }
    if let Some(s) = start {
        out.push(&raw[s..]);
    }
    out
}

fn split_top_level_two_args(raw: &str) -> Option<(&str, &str)> {
    let mut depth = 0usize;
    for (i, ch) in raw.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => return Some((raw[..i].trim(), raw[i + 1..].trim())),
            _ => {}
        }
    }
    None
}

fn parse_grid_template_columns(
    raw: &str,
    fs: f32,
    root_fs: f32,
    container_w: f32,
) -> Vec<taffy::TrackSizingFunction> {
    use taffy::style_helpers::{evenly_sized_tracks, flex, repeat};

    let tokens = split_top_level_tracks(raw.trim());
    let mut tracks = Vec::new();
    for tok in tokens {
        let lower = tok.to_ascii_lowercase();
        if let Some(inner) = lower
            .strip_prefix("repeat(")
            .and_then(|s| s.strip_suffix(')'))
            && let Some((count_s, track_s)) = split_top_level_two_args(inner)
        {
            if matches!(count_s, "auto-fit" | "auto-fill") {
                let min_pt = extract_min_length_pt(track_s, fs, root_fs, container_w)
                    .unwrap_or(15.0 * root_fs);
                let cols = (container_w / min_pt.max(72.0)).floor().max(1.0) as u16;
                return evenly_sized_tracks(cols);
            }
            if let Ok(n) = count_s.parse::<u16>()
                && n >= 1
            {
                let nr = parse_non_repeated_track(track_s, fs, root_fs);
                tracks.push(repeat(n.min(12), vec![nr]));
                continue;
            }
        }
        tracks.push(parse_non_repeated_track(&lower, fs, root_fs).into());
    }
    if tracks.is_empty() {
        vec![flex(1.0_f32)]
    } else {
        tracks
    }
}

fn extract_min_length_pt(raw: &str, fs: f32, root_fs: f32, container_w: f32) -> Option<f32> {
    let lower = raw.trim().to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("minmax(")
        .and_then(|s| s.strip_suffix(')'))
        && let Some((min_s, _)) = split_top_level_two_args(inner)
    {
        if let Some(mi) = min_s.strip_prefix("min(").and_then(|s| s.strip_suffix(')'))
            && let Some((a, b)) = split_top_level_two_args(mi)
        {
            let av =
                parse_length_percentage(a).and_then(|l| l.to_pt(fs, root_fs, Some(container_w)));
            let bv =
                parse_length_percentage(b).and_then(|l| l.to_pt(fs, root_fs, Some(container_w)));
            return match (av, bv) {
                (Some(x), Some(y)) => Some(x.min(y)),
                (Some(x), None) | (None, Some(x)) => Some(x),
                _ => None,
            };
        }
        return parse_length_percentage(min_s)
            .and_then(|l| l.to_pt(fs, root_fs, Some(container_w)));
    }
    parse_length_percentage(&lower).and_then(|l| l.to_pt(fs, root_fs, Some(container_w)))
}

fn parse_non_repeated_track(
    raw: &str,
    fs: f32,
    root_fs: f32,
) -> taffy::NonRepeatedTrackSizingFunction {
    use taffy::style_helpers::{auto, flex, fr, length, minmax, percent, zero};

    let t = raw.trim();
    if let Some(inner) = t.strip_prefix("minmax(").and_then(|s| s.strip_suffix(')'))
        && let Some((min_s, max_s)) = split_top_level_two_args(inner)
    {
        let min_fn = if min_s == "0" || min_s.starts_with("min(") {
            zero()
        } else if let Some(lp) = parse_length_percentage(min_s) {
            if let Some(pt) = lp.to_pt(fs, root_fs, None) {
                length(pt)
            } else {
                zero()
            }
        } else {
            auto()
        };
        let max_fn = if let Some(fr_s) = max_s.strip_suffix("fr") {
            fr(fr_s.trim().parse::<f32>().unwrap_or(1.0).max(0.01))
        } else if let Some(pct_s) = max_s.strip_suffix('%') {
            percent(pct_s.trim().parse::<f32>().unwrap_or(100.0) / 100.0)
        } else if let Some(pt) =
            parse_length_percentage(max_s).and_then(|l| l.to_pt(fs, root_fs, None))
        {
            length(pt)
        } else {
            auto()
        };
        return minmax(min_fn, max_fn);
    }
    if let Some(fr_s) = t.strip_suffix("fr") {
        return flex(fr_s.trim().parse::<f32>().unwrap_or(1.0).max(0.01));
    }
    if let Some(pct_s) = t.strip_suffix('%') {
        let p = pct_s.trim().parse::<f32>().unwrap_or(100.0) / 100.0;
        return minmax(percent(p), percent(p));
    }
    if let Some(pt) = parse_length_percentage(t).and_then(|l| l.to_pt(fs, root_fs, None)) {
        return minmax(length(pt), length(pt));
    }
    minmax(auto(), auto())
}

fn eval_margin_box_content(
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

fn contains_replaced(tree: &LogicalBoxTree, box_id: BoxId) -> bool {
    let b = tree.get(box_id);
    if matches!(b.kind, BoxKind::Replaced(_)) {
        return true;
    }
    if b.kind.is_block_level() {
        return false;
    }
    b.children.iter().any(|&cid| contains_replaced(tree, cid))
}

fn collect_plain_text(tree: &LogicalBoxTree, box_id: BoxId) -> String {
    let mut out = String::new();
    append_plain_text(tree, box_id, &mut out);
    out
}

fn append_plain_text(tree: &LogicalBoxTree, box_id: BoxId, out: &mut String) {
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

fn strip_xml_tags(xml: &str) -> String {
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

fn run_single_pass(
    doc: &TypesetDocument,
    fonts: &FontBundle,
    anchor_pages: &BTreeMap<String, usize>,
    prev_total_pages: usize,
) -> (FragmentTree, bool) {
    let mut paginator = Paginator::new(doc, fonts, anchor_pages, prev_total_pages);
    let root_id = doc.box_tree.root;
    let root_children = doc.box_tree.get(root_id).children.clone();
    if root_children.is_empty() {
        paginator.layout_box(root_id, 0.0);
    } else {
        for cid in root_children {
            paginator.layout_box(cid, 0.0);
        }
    }
    paginator.finalize()
}

/// Paginate a [`TypesetDocument`] into a horizontal [`FragmentTree`] with multi-pass convergence.
pub fn paginate_document(
    doc: &TypesetDocument,
    fonts: &FontBundle,
) -> Result<FragmentTree, TypesetError> {
    if fonts.is_empty() {
        return Err(TypesetError::NoFontsLoaded);
    }
    const MAX_PASSES: usize = 5;
    let mut anchor_pages: BTreeMap<String, usize> = BTreeMap::new();
    let mut prev_total_pages = 0usize;
    let mut final_tree: Option<FragmentTree> = None;
    let mut passes_run = 0usize;
    let mut converged = false;

    for pass in 1..=MAX_PASSES {
        passes_run = pass;
        let (tree, used_forward_refs) =
            run_single_pass(doc, fonts, &anchor_pages, prev_total_pages);
        let next_total_pages = tree.pages.len();
        let next_anchor_pages: BTreeMap<String, usize> = tree
            .anchors
            .iter()
            .map(|(k, v)| (k.clone(), v.display_page_number))
            .collect();

        if !used_forward_refs
            || (pass >= 2
                && next_total_pages == prev_total_pages
                && next_anchor_pages == anchor_pages)
        {
            converged = true;
            final_tree = Some(tree);
            break;
        }
        anchor_pages = next_anchor_pages;
        prev_total_pages = next_total_pages;
        final_tree = Some(tree);
    }

    let mut tree = final_tree.expect("at least one pagination pass runs");
    tree.convergence = ConvergenceInfo {
        passes: passes_run,
        converged,
    };
    Ok(tree)
}

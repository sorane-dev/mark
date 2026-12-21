// SPDX-License-Identifier: MIT OR Apache-2.0

//! Fragmentation-first paginator transforming a [`TypesetDocument`] into a [`FragmentTree`].

mod diagnostics;
mod horizontal;
mod table;
mod taffy_bridge;
mod types;
mod vertical;

use std::collections::BTreeMap;

use base64::Engine as _;

use crate::{
    TypesetDocument, TypesetError,
    box_tree::{BoxId, BoxKind, LayoutBox, LogicalBoxTree},
    counter_style::CounterStyleRegistry,
    css::{
        MarginBoxType,
        values::{ContentItem, LengthPercentage},
    },
    font::FontBundle,
    inline::{PaintColor, layout_inline_spans, parse_css_paint_color},
    style::{
        BreakInside, BreakValue, ColumnSpan, FloatValue, PageMasterSet, PositionValue,
        ResolvedPageMaster, TextAlign, WritingMode,
    },
};

use taffy_bridge::can_delegate_to_taffy;
use types::{
    ActiveContainerAxis, ActiveContainerFrame, AnchorText, ContainerChromeSpec, CounterState,
    PreparedFootnote, PreparedPageFloat, RunningElementData, RunningEntry, SavedColumnState,
    SvgFontDb, contains_replaced, eval_margin_box_spans, make_rect_item, parse_column_rule,
    push_decorated_run, resolve_horizontal_box_bounds, resolve_target_id, shift_draw_items_y,
};
pub use types::{
    AnchorTarget, ConvergenceInfo, DrawItem, FragmentTree, HeaderScope, ImageFormat,
    LayoutDiagnostic, OutlineEntry, PageFragment, PathCommand, RectPt, SemanticTag, TableCellTag,
    TaggedDrawItem,
};

/// Body-wide vertical composition. Columns flow right-to-left in each band,
/// then top-to-bottom. Keep the physical page margins independent of the grid.
#[derive(Clone, Default)]
struct VerticalGrid {
    count: u8,
    index: u8,
    gap: f32,
    rule: Option<(PaintColor, f32)>,
    line_length: Option<f32>,
    lines: Option<u16>,
}

impl VerticalGrid {
    fn new(doc: &TypesetDocument) -> Self {
        let root = doc.box_tree.get(doc.box_tree.root);
        // Standalone Markdown puts print columns on the document wrapper.
        let s = root
            .children
            .iter()
            .map(|&id| doc.box_tree.get(id))
            .find(|b| {
                b.style.column_count.is_some()
                    && b.dom_node
                        .is_some_and(|id| doc.dom.has_class(id, "sorane-document"))
            })
            .map_or(&root.style, |b| &b.style);
        let positive = |key: &str| {
            s.custom_properties
                .get(key)
                .and_then(|v| v.trim().parse::<u16>().ok())
                .filter(|n| *n > 0)
        };
        Self {
            count: s.column_count.unwrap_or(1).clamp(1, 16),
            index: 0,
            gap: s.column_gap_pt.unwrap_or(18.).max(0.),
            rule: s.column_rule.as_deref().and_then(parse_column_rule),
            line_length: positive("--sorane-characters-per-line")
                .map(|n| f32::from(n) * s.font_size_pt),
            lines: positive("--sorane-lines-per-column"),
        }
    }
}

#[derive(Clone)]
struct ActivePage {
    grid: VerticalGrid,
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
    running_strings: BTreeMap<String, RunningEntry<String>>,
    running_elements: BTreeMap<String, RunningEntry<RunningElementData>>,
    page_counters: BTreeMap<String, Vec<i32>>,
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

    fn band_geometry(&self) -> (u8, f32) {
        let height = (self.content_h() - self.footnote_area_h - self.bottom_float_h).max(48.);
        let count = self
            .grid
            .count
            .min(((height + self.grid.gap) / (48. + self.grid.gap)).floor() as u8)
            .max(1);
        (
            count,
            (height - f32::from(count - 1) * self.grid.gap) / f32::from(count),
        )
    }

    fn vertical_top(&self) -> f32 {
        self.content_y() + f32::from(self.grid.index) * (self.band_geometry().1 + self.grid.gap)
    }

    fn vertical_inline_h(&self) -> f32 {
        let available = self.band_geometry().1;
        self.grid
            .line_length
            .unwrap_or(available)
            .clamp(24., available.max(24.))
    }

    fn grid_pitch(&self, natural: f32) -> f32 {
        let Some(n) = self.grid.lines else {
            return natural;
        };
        let unit = self.page_content_w() / f32::from(n);
        ((natural / unit - 0.0001).ceil().max(1.)) * unit
    }
    fn push_footnote(&mut self, note: PreparedFootnote) {
        if self.footnotes.is_empty() {
            self.footnote_area_h += self.footnote_area_chrome_h();
        }
        self.footnote_area_h += note.height_pt;
        self.footnotes.push(note);
        self.has_content = true;
    }

    fn finish(mut self) -> CompletedPage {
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
                        push_decorated_run(
                            &mut self.items,
                            run,
                            content_x,
                            baseline_y,
                            &SemanticTag::Footnote,
                        );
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
        CompletedPage {
            fragment: frag,
            master: self.master,
            running_strings: self.running_strings,
            running_elements: self.running_elements,
            page_counters: self.page_counters,
        }
    }
}

struct CompletedPage {
    fragment: PageFragment,
    master: ResolvedPageMaster,
    running_strings: BTreeMap<String, RunningEntry<String>>,
    running_elements: BTreeMap<String, RunningEntry<RunningElementData>>,
    page_counters: BTreeMap<String, Vec<i32>>,
}

struct Paginator<'a> {
    doc: &'a TypesetDocument,
    tree: &'a LogicalBoxTree,
    masters: &'a PageMasterSet,
    fonts: &'a FontBundle,
    counter_styles: CounterStyleRegistry,
    usvg_fontdb: SvgFontDb,
    rtl_progression: bool,
    completed: Vec<CompletedPage>,
    current: ActivePage,
    running_strings: BTreeMap<String, String>,
    running_elements: BTreeMap<String, RunningElementData>,
    counter_state: CounterState,
    counter_depth: usize,
    diagnostics: Vec<LayoutDiagnostic>,
    outlines: Vec<OutlineEntry>,
    anchors: BTreeMap<String, AnchorTarget>,
    anchor_pages: &'a BTreeMap<String, usize>,
    anchor_texts: &'a BTreeMap<String, AnchorText>,
    collected_anchor_texts: BTreeMap<String, AnchorText>,
    prev_total_pages: usize,
    used_forward_refs: bool,
    pending_break: Option<BreakValue>,
    footnote_seq: usize,
    deferred_footnotes: Vec<PreparedFootnote>,
    deferred_top_floats: Vec<PreparedPageFloat>,
    deferred_bottom_floats: Vec<PreparedPageFloat>,
    active_frames: Vec<ActiveContainerFrame>,
    right_inset_pt: f32,
    in_avoid_retry: bool,
}

struct PaginatorSnapshot {
    completed_len: usize,
    current: ActivePage,
    running_strings: BTreeMap<String, String>,
    running_elements: BTreeMap<String, RunningElementData>,
    counter_state: CounterState,
    counter_depth: usize,
    diagnostics_len: usize,
    outlines_len: usize,
    anchors: BTreeMap<String, AnchorTarget>,
    collected_anchor_texts: BTreeMap<String, AnchorText>,
    used_forward_refs: bool,
    pending_break: Option<BreakValue>,
    footnote_seq: usize,
    deferred_footnotes: Vec<PreparedFootnote>,
    deferred_top_floats: Vec<PreparedPageFloat>,
    deferred_bottom_floats: Vec<PreparedPageFloat>,
    active_frames: Vec<ActiveContainerFrame>,
    right_inset_pt: f32,
}

impl<'a> Paginator<'a> {
    fn new(
        doc: &'a TypesetDocument,
        fonts: &'a FontBundle,
        anchor_pages: &'a BTreeMap<String, usize>,
        anchor_texts: &'a BTreeMap<String, AnchorText>,
        prev_total_pages: usize,
    ) -> Self {
        let rtl_progression = doc.reading_progression == WritingMode::VerticalRl;
        let master = doc.page_masters.resolve(None, 1, false, rtl_progression);
        let cursor_y = master.margin_pt.top;
        let cursor_x = master.size.width_pt - master.margin_pt.right;
        let counter_styles = CounterStyleRegistry::from_rules(&doc.stylesheet.counter_styles);
        #[cfg(feature = "svg")]
        let usvg_fontdb = fonts.build_usvg_fontdb();
        #[cfg(not(feature = "svg"))]
        let usvg_fontdb = ();
        Self {
            doc,
            tree: &doc.box_tree,
            masters: &doc.page_masters,
            fonts,
            counter_styles,
            usvg_fontdb,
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
                grid: VerticalGrid::new(doc),
                col_count: 1,
                col_index: 0,
                col_gap_pt: 18.0,
                col_rule: None,
                col_top_y: cursor_y,
                col_max_y: cursor_y,
                col_used_max_index: 0,
                items: Vec::new(),
                running_strings: BTreeMap::new(),
                running_elements: BTreeMap::new(),
                page_counters: BTreeMap::new(),
                footnotes: Vec::new(),
                footnote_area_h: 0.0,
                bottom_floats: Vec::new(),
                bottom_float_h: 0.0,
                has_content: false,
            },
            running_strings: BTreeMap::new(),
            running_elements: BTreeMap::new(),
            counter_state: CounterState::default(),
            counter_depth: 0,
            diagnostics: Vec::new(),
            outlines: Vec::new(),
            anchors: BTreeMap::new(),
            anchor_pages,
            anchor_texts,
            collected_anchor_texts: BTreeMap::new(),
            prev_total_pages,
            used_forward_refs: false,
            pending_break: None,
            footnote_seq: 0,
            deferred_footnotes: Vec::new(),
            deferred_top_floats: Vec::new(),
            deferred_bottom_floats: Vec::new(),
            active_frames: Vec::new(),
            right_inset_pt: 0.0,
            in_avoid_retry: false,
        }
    }

    pub(super) fn effective_content_w(&self) -> f32 {
        (self.current.content_w() - self.right_inset_pt).max(48.0)
    }

    fn snapshot(&self) -> PaginatorSnapshot {
        PaginatorSnapshot {
            completed_len: self.completed.len(),
            current: self.current.clone(),
            running_strings: self.running_strings.clone(),
            running_elements: self.running_elements.clone(),
            counter_state: self.counter_state.clone(),
            counter_depth: self.counter_depth,
            diagnostics_len: self.diagnostics.len(),
            outlines_len: self.outlines.len(),
            anchors: self.anchors.clone(),
            collected_anchor_texts: self.collected_anchor_texts.clone(),
            used_forward_refs: self.used_forward_refs,
            pending_break: self.pending_break,
            footnote_seq: self.footnote_seq,
            deferred_footnotes: self.deferred_footnotes.clone(),
            deferred_top_floats: self.deferred_top_floats.clone(),
            deferred_bottom_floats: self.deferred_bottom_floats.clone(),
            active_frames: self.active_frames.clone(),
            right_inset_pt: self.right_inset_pt,
        }
    }

    fn restore(&mut self, snap: PaginatorSnapshot) {
        self.completed.truncate(snap.completed_len);
        self.current = snap.current;
        self.running_strings = snap.running_strings;
        self.running_elements = snap.running_elements;
        self.counter_state = snap.counter_state;
        self.counter_depth = snap.counter_depth;
        self.diagnostics.truncate(snap.diagnostics_len);
        self.outlines.truncate(snap.outlines_len);
        self.anchors = snap.anchors;
        self.collected_anchor_texts = snap.collected_anchor_texts;
        self.used_forward_refs = snap.used_forward_refs;
        self.pending_break = snap.pending_break;
        self.footnote_seq = snap.footnote_seq;
        self.deferred_footnotes = snap.deferred_footnotes;
        self.deferred_top_floats = snap.deferred_top_floats;
        self.deferred_bottom_floats = snap.deferred_bottom_floats;
        self.active_frames = snap.active_frames;
        self.right_inset_pt = snap.right_inset_pt;
    }

    pub(super) fn push_container_frame(
        &mut self,
        spec: ContainerChromeSpec,
        axis: ActiveContainerAxis,
    ) {
        self.active_frames.push(ActiveContainerFrame {
            spec,
            axis,
            bg_insert_idx: self.current.items.len(),
            is_first_fragment: true,
        });
    }

    fn emit_container_frame_fragment(
        &mut self,
        frame: &ActiveContainerFrame,
        is_last_fragment: bool,
    ) {
        match &frame.axis {
            ActiveContainerAxis::Horizontal {
                left_offset_pt,
                box_width_pt,
                right_offset_pt,
                start_y,
            } => {
                let raw_h = self.current.cursor_y - *start_y;
                if !is_last_fragment && raw_h <= 0.5 {
                    return;
                }
                if is_last_fragment && !frame.is_first_fragment && raw_h <= 0.5 {
                    return;
                }
                let h = if frame.is_first_fragment && is_last_fragment {
                    raw_h.max(12.0)
                } else {
                    raw_h.max(4.0)
                };
                let x = self.current.content_x() + *left_offset_pt;
                let w = box_width_pt.unwrap_or_else(|| {
                    (self.current.content_w() - *left_offset_pt - *right_offset_pt).max(32.0)
                });
                let radius = if (frame.is_first_fragment && is_last_fragment)
                    || frame.spec.clone_decorations
                {
                    frame.spec.radius_pt
                } else {
                    0.0
                };
                if frame.spec.fill.is_some() || frame.spec.stroke.is_some() {
                    let idx = frame.bg_insert_idx.min(self.current.items.len());
                    self.current.items.insert(
                        idx,
                        TaggedDrawItem {
                            tag: SemanticTag::Artifact,
                            item: make_rect_item(
                                RectPt {
                                    x,
                                    y: *start_y,
                                    w,
                                    h,
                                },
                                radius,
                                frame.spec.fill.clone(),
                                frame.spec.stroke.clone(),
                            ),
                        },
                    );
                }
                if let Some((ref bar_color, bar_w)) = frame.spec.accent_bar {
                    self.current.items.push(TaggedDrawItem {
                        tag: frame.spec.tag.clone(),
                        item: DrawItem::Line {
                            x1: x + bar_w * 0.5,
                            y1: *start_y,
                            x2: x + bar_w * 0.5,
                            y2: *start_y + h,
                            color: bar_color.clone(),
                            width_pt: bar_w,
                        },
                    });
                }
            }
            ActiveContainerAxis::Vertical {
                start_x,
                top_indent_pt,
            } => {
                let raw_w = *start_x - self.current.cursor_x;
                if !is_last_fragment && raw_w <= 0.5 {
                    return;
                }
                if is_last_fragment && !frame.is_first_fragment && raw_w <= 0.5 {
                    return;
                }
                let w = if frame.is_first_fragment && is_last_fragment {
                    raw_w.max(16.0)
                } else {
                    raw_w.max(8.0)
                };
                let x = *start_x - w;
                let y = self.current.vertical_top() + *top_indent_pt;
                let h = (self.current.vertical_inline_h() - *top_indent_pt).max(24.0);
                let radius = if (frame.is_first_fragment && is_last_fragment)
                    || frame.spec.clone_decorations
                {
                    frame.spec.radius_pt
                } else {
                    0.0
                };
                if frame.spec.fill.is_some() || frame.spec.stroke.is_some() {
                    let idx = frame.bg_insert_idx.min(self.current.items.len());
                    self.current.items.insert(
                        idx,
                        TaggedDrawItem {
                            tag: SemanticTag::Artifact,
                            item: make_rect_item(
                                RectPt { x, y, w, h },
                                radius,
                                frame.spec.fill.clone(),
                                frame.spec.stroke.clone(),
                            ),
                        },
                    );
                }
                if let Some((ref bar_color, bar_w)) = frame.spec.accent_bar {
                    self.current.items.push(TaggedDrawItem {
                        tag: frame.spec.tag.clone(),
                        item: DrawItem::Line {
                            x1: *start_x - bar_w * 0.5,
                            y1: y,
                            x2: *start_x - bar_w * 0.5,
                            y2: y + h,
                            color: bar_color.clone(),
                            width_pt: bar_w,
                        },
                    });
                }
            }
        }
    }

    pub(super) fn pop_container_frame(&mut self) {
        if let Some(frame) = self.active_frames.pop() {
            self.emit_container_frame_fragment(&frame, true);
        }
    }

    fn close_active_frames_for_break(&mut self) {
        for idx in (0..self.active_frames.len()).rev() {
            let frame = self.active_frames[idx].clone();
            self.emit_container_frame_fragment(&frame, false);
        }
    }

    fn reopen_active_frames_after_break(&mut self) {
        for frame in &mut self.active_frames {
            frame.is_first_fragment = false;
            frame.bg_insert_idx = self.current.items.len();
            match &mut frame.axis {
                ActiveContainerAxis::Horizontal { start_y, .. } => {
                    *start_y = self.current.cursor_y;
                    let cont_pad = if frame.spec.clone_decorations {
                        frame.spec.pad_block_start
                    } else {
                        frame.spec.pad_block_start.min(4.0)
                    };
                    self.current.cursor_y += cont_pad;
                }
                ActiveContainerAxis::Vertical { start_x, .. } => {
                    *start_x = self.current.cursor_x;
                    self.current.cursor_x -= 6.0;
                }
            }
        }
    }

    fn start_new_page(&mut self, next_page_name: Option<String>, is_blank: bool) {
        self.close_active_frames_for_break();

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

        let seeded_strings = self
            .running_strings
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    RunningEntry {
                        start: Some(v.clone()),
                        first: None,
                        last: None,
                    },
                )
            })
            .collect();
        let seeded_elements = self
            .running_elements
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    RunningEntry {
                        start: Some(v.clone()),
                        first: None,
                        last: None,
                    },
                )
            })
            .collect();
        let prev = std::mem::replace(
            &mut self.current,
            ActivePage {
                grid: VerticalGrid::new(self.doc),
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
                running_strings: seeded_strings,
                running_elements: seeded_elements,
                page_counters: self.counter_state.snapshot_values(),
                footnotes: Vec::new(),
                footnote_area_h: 0.0,
                bottom_floats: Vec::new(),
                bottom_float_h: 0.0,
                has_content: false,
            },
        );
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

        if !self.active_frames.is_empty() {
            self.reopen_active_frames_after_break();
        }
    }

    fn advance_column_or_page(&mut self) {
        if self.current.col_count > 1 && self.current.col_index + 1 < self.current.col_count {
            self.close_active_frames_for_break();
            self.current.col_max_y = self.current.col_max_y.max(self.current.cursor_y);
            self.current.col_index += 1;
            self.current.cursor_y = self.current.col_top_y;
            if !self.active_frames.is_empty() {
                self.reopen_active_frames_after_break();
            }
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
            self.capture_anchor_text(b);
        }
    }

    fn capture_anchor_text(&mut self, b: &LayoutBox) {
        let Some(ref id) = b.html_id else {
            return;
        };
        if self.collected_anchor_texts.contains_key(id) {
            return;
        }
        let content = types::collect_plain_text(self.tree, b.id).trim().to_owned();
        let mut before = String::new();
        let mut after = String::new();
        let mut generated = Vec::new();
        for &cid in &b.children {
            let child = self.tree.get(cid);
            if let BoxKind::Generated {
                pseudo,
                content: cv,
            } = &child.kind
                && let crate::css::values::ContentValue::Items(items) = cv
            {
                generated.push((*pseudo, child.clone(), items.clone()));
            }
        }
        for (pseudo, child_box, items) in generated {
            let evaluated =
                self.eval_content_items_text_inner(&child_box, &items, Some(&content), false);
            match pseudo {
                crate::css::selector::PseudoElement::Before => before.push_str(&evaluated),
                crate::css::selector::PseudoElement::After => after.push_str(&evaluated),
                _ => {}
            }
        }
        let first_letter = content
            .chars()
            .next()
            .map(|c| c.to_string())
            .unwrap_or_default();
        self.collected_anchor_texts.insert(
            id.clone(),
            AnchorText {
                content,
                before,
                after,
                first_letter,
            },
        );
    }

    pub(in crate::layout) fn resolve_target_text(
        &mut self,
        target: &str,
        mode: &str,
        b: &LayoutBox,
        fallback_href: Option<&str>,
    ) -> String {
        self.used_forward_refs = true;
        let Some(id) = resolve_target_id(target, b.dom_node, fallback_href, &self.doc.dom) else {
            return String::new();
        };
        // Read consistently from `anchor_texts` populated by the previous pass so
        // convergence checks verify every emitted `target-text()` matches the final pass.
        self.anchor_texts
            .get(&id)
            .map(|entry| entry.select(mode).to_owned())
            .unwrap_or_default()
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

    pub(in crate::layout) fn enter_box_counters(&mut self, b: &LayoutBox) -> usize {
        let parent_depth = self.counter_depth;
        let self_depth = parent_depth + 1;
        let mut changed = false;
        for op in &b.style.counter_reset {
            if op.name.eq_ignore_ascii_case("page") {
                if op.value >= 1 {
                    self.current.display_page_number = op.value as usize;
                }
            } else {
                self.counter_state.reset(&op.name, op.value, parent_depth);
                changed = true;
            }
        }
        for op in &b.style.counter_set {
            if op.name.eq_ignore_ascii_case("page") {
                if op.value >= 1 {
                    self.current.display_page_number = op.value as usize;
                }
            } else {
                self.counter_state.set(&op.name, op.value, parent_depth);
                changed = true;
            }
        }
        for op in &b.style.counter_increment {
            if !op.name.eq_ignore_ascii_case("page") && !op.name.eq_ignore_ascii_case("pages") {
                self.counter_state
                    .increment(&op.name, op.value, parent_depth);
                changed = true;
            }
        }
        if changed {
            self.current.page_counters = self.counter_state.snapshot_values();
        }
        self.counter_depth = self_depth;
        self_depth
    }

    pub(in crate::layout) fn leave_box_counters(&mut self, self_depth: usize) {
        self.counter_depth = self_depth.saturating_sub(1);
        self.counter_state.leave_depth(self_depth);
    }

    pub(in crate::layout) fn eval_content_items_text(
        &mut self,
        b: &LayoutBox,
        items: &[ContentItem],
        content_text_override: Option<&str>,
    ) -> String {
        self.eval_content_items_text_inner(b, items, content_text_override, true)
    }

    fn eval_content_items_text_inner(
        &mut self,
        b: &LayoutBox,
        items: &[ContentItem],
        content_text_override: Option<&str>,
        allow_targets: bool,
    ) -> String {
        let mut out = String::new();
        for item in items {
            match item {
                ContentItem::Text(t) => out.push_str(t),
                ContentItem::ContentText => {
                    if let Some(t) = content_text_override {
                        out.push_str(t);
                    } else {
                        out.push_str(types::collect_plain_text(self.tree, b.id).trim());
                    }
                }
                ContentItem::Attr { name, .. } => {
                    if let Some(val) = b.dom_node.and_then(|nid| self.doc.dom.attr(nid, name)) {
                        out.push_str(val);
                    }
                }
                ContentItem::Counter { name, style } => {
                    let val = match name.as_str() {
                        "page" => self.current.display_page_number as i32,
                        "pages" => {
                            self.used_forward_refs = true;
                            self.prev_total_pages.max(1) as i32
                        }
                        _ => self.counter_state.current_value(name),
                    };
                    out.push_str(
                        &self
                            .counter_styles
                            .format_representation(val, style.as_deref()),
                    );
                }
                ContentItem::Counters {
                    name,
                    separator,
                    style,
                } => {
                    let vals = self.counter_state.all_values(name);
                    let joined = vals
                        .iter()
                        .map(|&v| {
                            self.counter_styles
                                .format_representation(v, style.as_deref())
                        })
                        .collect::<Vec<_>>()
                        .join(separator);
                    out.push_str(&joined);
                }
                ContentItem::TargetText { target, content } if allow_targets => {
                    let text = self.resolve_target_text(target, content, b, None);
                    out.push_str(&text);
                }
                ContentItem::TargetCounter {
                    target,
                    counter,
                    style,
                } if allow_targets => {
                    self.used_forward_refs = true;
                    if counter.eq_ignore_ascii_case("page") {
                        let page_num = resolve_target_id(target, b.dom_node, None, &self.doc.dom)
                            .and_then(|id| self.anchor_pages.get(&id).copied())
                            .unwrap_or(0);
                        out.push_str(
                            &self
                                .counter_styles
                                .format_representation(page_num as i32, style.as_deref()),
                        );
                    }
                }
                _ => {}
            }
        }
        out
    }

    pub(in crate::layout) fn apply_string_set(
        &mut self,
        b: &LayoutBox,
        plain_override: Option<&str>,
    ) {
        if b.style.string_set.is_empty() {
            return;
        }
        for entry in &b.style.string_set {
            let val = self.eval_content_items_text(b, &entry.value, plain_override);
            self.running_strings.insert(entry.name.clone(), val.clone());
            self.current
                .running_strings
                .entry(entry.name.clone())
                .or_default()
                .record(val);
        }
    }

    pub(in crate::layout) fn capture_running_element(&mut self, name: &str, b: &LayoutBox) {
        let mut spans = Vec::new();
        self.collect_running_element_spans(b, &mut spans);
        let text = spans
            .iter()
            .map(|s| s.text.as_str())
            .collect::<String>()
            .trim()
            .to_owned();
        let data = RunningElementData { text, spans };
        self.running_elements.insert(name.to_owned(), data.clone());
        self.current
            .running_elements
            .entry(name.to_owned())
            .or_default()
            .record(data);
    }

    fn layout_box(&mut self, box_id: BoxId, indent_pt: f32) {
        let b = self.tree.get(box_id).clone();
        let counter_depth = self.enter_box_counters(&b);
        self.layout_box_scoped(&b, indent_pt);
        self.leave_box_counters(counter_depth);
    }

    fn layout_box_scoped(&mut self, b: &LayoutBox, indent_pt: f32) {
        // GCPM `position: running(<ident>)`: capture element content and remove from normal flow.
        if let PositionValue::Running(ref rname) = b.style.position {
            self.capture_running_element(rname, b);
            return;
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

        self.record_anchor(b);

        // Handle explicit column break (`break-before: column`, e.g. `<hr class="sorane-columnbreak">`).
        if b.style.break_before == BreakValue::Column {
            if self.doc.reading_progression.is_vertical() {
                self.advance_vertical_column();
            } else if self.current.col_count > 1 {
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
        if !self.doc.reading_progression.is_vertical()
            && matches!(
                b.style.float,
                FloatValue::Top
                    | FloatValue::BlockStart
                    | FloatValue::Bottom
                    | FloatValue::BlockEnd
            )
        {
            let is_top = matches!(b.style.float, FloatValue::Top | FloatValue::BlockStart);
            let mut fl = self.prepare_page_float(b);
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

        let is_heading = matches!(
            b.tag.as_deref(),
            Some("h1" | "h2" | "h3" | "h4" | "h5" | "h6")
        );
        if !is_heading && !b.style.string_set.is_empty() {
            self.apply_string_set(b, None);
        }

        let should_guard_avoid = b.style.break_inside == BreakInside::Avoid
            && !self.in_avoid_retry
            && self.current.has_content
            && b.style.column_count.is_none()
            && b.style.float == FloatValue::None
            && !matches!(b.tag.as_deref(), Some("html" | "body" | "main" | "article"))
            && b.kind.is_block_level();

        if should_guard_avoid {
            let snap = self.snapshot();
            let start_page = self.current.page_number;
            let start_col = self.current.col_index;
            self.layout_box_inner(b, indent_pt);
            if self.current.page_number > start_page || self.current.col_index != start_col {
                self.restore(snap);
                if self.doc.reading_progression.is_vertical() {
                    let pn = self.current.page_name.clone();
                    self.start_new_page(pn, false);
                } else {
                    self.advance_column_or_page();
                }
                self.in_avoid_retry = true;
                self.layout_box_inner(b, indent_pt);
                self.in_avoid_retry = false;
            }
        } else {
            self.layout_box_inner(b, indent_pt);
        }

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

    fn layout_box_inner(&mut self, b: &LayoutBox, indent_pt: f32) {
        if self.doc.reading_progression.is_vertical() {
            self.layout_vertical_box(b, indent_pt);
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
            self.layout_taffy_container(b, indent_pt);
            self.restore_columns_after_span(saved_cols_for_span);
            return;
        }

        let tag = b.tag.as_deref().unwrap_or("");
        match &b.kind {
            BoxKind::Replaced(kind) => {
                self.layout_replaced(b, kind, indent_pt);
            }
            BoxKind::Table => {
                self.layout_table(b, indent_pt);
            }
            _ => match tag {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = tag[1..].parse::<u8>().unwrap_or(1);
                    self.layout_heading(b, level, indent_pt);
                }
                "pre" => {
                    self.layout_pre_block(b, indent_pt);
                }
                "hr" => {
                    self.layout_hr(b, indent_pt);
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
                        let child = self.tree.get(cid).clone();
                        match child.tag.as_deref() {
                            Some("dt") => {
                                let d = self.enter_box_counters(&child);
                                self.layout_paragraph_box(
                                    &child,
                                    SemanticTag::Paragraph,
                                    indent_pt,
                                    true,
                                    true,
                                );
                                self.leave_box_counters(d);
                            }
                            Some("dd") => {
                                let d = self.enter_box_counters(&child);
                                self.layout_paragraph_box(
                                    &child,
                                    SemanticTag::Paragraph,
                                    indent_pt + 16.0,
                                    false,
                                    false,
                                );
                                self.leave_box_counters(d);
                            }
                            _ => self.layout_box(cid, indent_pt),
                        }
                    }
                }
                "blockquote" => {
                    self.layout_chrome_container(b, SemanticTag::BlockQuote, indent_pt, true);
                }
                "aside" | "details" => {
                    self.layout_chrome_container(b, SemanticTag::Section, indent_pt, false);
                }
                "p" | "dt" | "dd" | "figcaption" | "summary" => {
                    let is_dt = tag == "dt";
                    self.layout_paragraph_box(b, SemanticTag::Paragraph, indent_pt, is_dt, is_dt);
                }
                "li" => {
                    self.layout_list_item(b, false, 1, indent_pt);
                }
                _ => {
                    if matches!(b.kind, BoxKind::AnonymousBlock) {
                        self.layout_paragraph_box(
                            b,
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
                                b,
                                SemanticTag::Paragraph,
                                indent_pt,
                                false,
                                false,
                            );
                        } else {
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
                            let has_explicit_box_style = b.style.background_color.is_some()
                                || b.style.border_radius_pt > 0.0
                                || b.style.border_width.block_start > 0.0
                                || b.style.border_width.block_end > 0.0
                                || b.style.border_width.inline_start > 0.0
                                || b.style.border_width.inline_end > 0.0;
                            let has_width_constraint = b.style.inline_size
                                != LengthPercentage::Auto
                                || b.style.max_inline_size.is_some();
                            if enter_cols.is_none() && has_explicit_box_style {
                                self.layout_styled_block_container(b, indent_pt);
                            } else if enter_cols.is_none() && has_width_constraint {
                                let fs = b.style.font_size_pt.clamp(6.0, 48.0);
                                let mt = b
                                    .style
                                    .margin
                                    .block_start
                                    .to_pt(fs, 12.0, None)
                                    .unwrap_or(0.0)
                                    .max(0.0);
                                let mb = b
                                    .style
                                    .margin
                                    .block_end
                                    .to_pt(fs, 12.0, None)
                                    .unwrap_or(0.0)
                                    .max(0.0);
                                if mt > 0.0 && self.current.has_content {
                                    self.current.cursor_y += mt;
                                }
                                let avail_w = (self.effective_content_w() - indent_pt).max(48.0);
                                let (box_x, box_w) = resolve_horizontal_box_bounds(
                                    &b.style,
                                    self.current.content_x() + indent_pt,
                                    avail_w,
                                );
                                let child_indent =
                                    (box_x - self.current.content_x()).max(indent_pt);
                                let box_right_offset =
                                    (self.current.content_w() - child_indent - box_w).max(0.0);
                                let saved_right = self.right_inset_pt;
                                self.right_inset_pt = saved_right.max(box_right_offset);
                                for &cid in &b.children {
                                    self.layout_box(cid, child_indent);
                                }
                                self.right_inset_pt = saved_right;
                                if mb > 0.0 {
                                    self.current.cursor_y += mb;
                                }
                            } else {
                                for &cid in &b.children {
                                    self.layout_box(cid, indent_pt);
                                }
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
                            b,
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

    fn finalize(mut self) -> (FragmentTree, bool, BTreeMap<String, AnchorText>) {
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
        for CompletedPage {
            fragment: mut page,
            master,
            running_strings,
            running_elements,
            page_counters,
        } in self.completed
        {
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
                let bold = mb
                    .bold
                    .unwrap_or(matches!(box_type, MarginBoxType::TopCenter));
                let spans = eval_margin_box_spans(
                    &mb.content,
                    &running_strings,
                    &running_elements,
                    &page_counters,
                    &self.counter_styles,
                    page.display_page_number,
                    total_pages,
                    font_size_pt,
                    bold,
                    paint,
                );
                if spans.is_empty()
                    || spans.iter().all(|s| {
                        s.text.trim().is_empty()
                            && s.inline_ruby.is_none()
                            && s.inline_math.is_none()
                    })
                {
                    continue;
                }
                let lines = layout_inline_spans(&spans, content_w, align, Some(1.2), self.fonts);
                if let Some(line) = lines.first() {
                    let baseline_y = if is_top {
                        (page.margin_pt.top * 0.55).max(font_size_pt + 2.0)
                    } else {
                        page.size.height_pt - (page.margin_pt.bottom * 0.45).max(10.0)
                    };
                    if let Some(fill) = mb
                        .background_color
                        .as_deref()
                        .and_then(parse_css_paint_color)
                        && let Some(first) = line.runs.first()
                        && let Some(last) = line.runs.last()
                    {
                        let padding = font_size_pt * 0.45;
                        let left = first.inline_offset_pt;
                        let right = last.inline_offset_pt + last.advance_pt;
                        let rect = RectPt {
                            x: page.margin_pt.left + left - padding,
                            y: baseline_y - line.ascent_pt,
                            w: right - left + 2.0 * padding,
                            h: line.ascent_pt + line.descent_pt,
                        };
                        page.items.push(TaggedDrawItem {
                            item: make_rect_item(rect, 0.0, Some(fill), None),
                            tag: SemanticTag::Artifact,
                        });
                    }
                    for run in &line.runs {
                        push_decorated_run(
                            &mut page.items,
                            run,
                            page.margin_pt.left,
                            baseline_y,
                            &SemanticTag::Artifact,
                        );
                    }
                }
            }

            pages.push(page);
        }

        let used_forward_refs = self.used_forward_refs;
        let collected_anchor_texts = self.collected_anchor_texts;
        (
            FragmentTree {
                diagnostics: self.diagnostics,
                pages,
                outlines: self.outlines,
                anchors: self.anchors,
                convergence: ConvergenceInfo::default(),
            },
            used_forward_refs,
            collected_anchor_texts,
        )
    }
}

fn run_single_pass(
    doc: &TypesetDocument,
    fonts: &FontBundle,
    anchor_pages: &BTreeMap<String, usize>,
    anchor_texts: &BTreeMap<String, AnchorText>,
    prev_total_pages: usize,
) -> (FragmentTree, bool, BTreeMap<String, AnchorText>) {
    let mut paginator = Paginator::new(doc, fonts, anchor_pages, anchor_texts, prev_total_pages);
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
    let mut anchor_texts: BTreeMap<String, AnchorText> = BTreeMap::new();
    let mut prev_total_pages = 0usize;
    let mut final_tree: Option<FragmentTree> = None;
    let mut passes_run = 0usize;
    let mut converged = false;

    for pass in 1..=MAX_PASSES {
        passes_run = pass;
        let (tree, used_forward_refs, next_anchor_texts) =
            run_single_pass(doc, fonts, &anchor_pages, &anchor_texts, prev_total_pages);
        let next_total_pages = tree.pages.len();
        let next_anchor_pages: BTreeMap<String, usize> = tree
            .anchors
            .iter()
            .map(|(k, v)| (k.clone(), v.display_page_number))
            .collect();

        if !used_forward_refs
            || (pass >= 2
                && next_total_pages == prev_total_pages
                && next_anchor_pages == anchor_pages
                && next_anchor_texts == anchor_texts)
        {
            converged = true;
            final_tree = Some(tree);
            break;
        }
        anchor_pages = next_anchor_pages;
        anchor_texts = next_anchor_texts;
        prev_total_pages = next_total_pages;
        final_tree = Some(tree);
    }

    let mut tree = final_tree.expect("at least one pagination pass runs");
    tree.convergence = ConvergenceInfo {
        passes: passes_run,
        converged,
    };
    diagnostics::inspect(&mut tree, fonts);
    Ok(tree)
}

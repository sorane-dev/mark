// SPDX-License-Identifier: MIT OR Apache-2.0

//! Local `taffy` Flex/Grid delegation for unfragmented containers and subtree measurement helpers.

use base64::Engine as _;

use crate::{
    box_tree::{BoxId, BoxKind, LayoutBox, LogicalBoxTree, ReplacedKind},
    css::values::parse_length_percentage,
    font::FontBundle,
    inline::{ColorRgba, InlineSpan, PaintColor, layout_inline_spans, parse_css_paint_color},
    math::{MathEnv, layout_math, parse_mathml_xml},
    style::{
        AlignItemsStyle, BreakValue, FlexDirectionStyle, FlexWrapStyle, JustifyContentStyle,
        TextAlign,
    },
};

use super::{
    Paginator,
    types::{
        DomClassExt, DrawItem, ImageFormat, RectPt, SemanticTag, SvgFontDb, TaggedDrawItem,
        collect_plain_text, contains_replaced, detect_raster_dimensions, emit_math_box,
        measure_svg_intrinsic_size,
    },
};

impl Paginator<'_> {
    pub(super) fn layout_taffy_container(&mut self, b: &LayoutBox, indent_pt: f32) {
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
            let leaf_w = cs
                .inline_size
                .to_pt(cs.font_size_pt, root_fs, Some(container_w))
                .map(|w| Dimension::length(w.clamp(1.0, container_w)))
                .unwrap_or_else(Dimension::auto);
            let leaf_min_w = cs
                .min_inline_size
                .and_then(|v| v.to_pt(cs.font_size_pt, root_fs, Some(container_w)))
                .map(|w| Dimension::length(w.clamp(0.0, container_w)))
                .unwrap_or_else(Dimension::auto);
            let leaf_max_w = cs
                .max_inline_size
                .and_then(|v| v.to_pt(cs.font_size_pt, root_fs, Some(container_w)))
                .map(|w| Dimension::length(w.clamp(1.0, container_w)))
                .unwrap_or_else(Dimension::auto);
            let leaf_style = Style {
                flex_grow: cs.flex_grow,
                flex_shrink: cs.flex_shrink,
                size: Size {
                    width: leaf_w,
                    height: Dimension::auto(),
                },
                min_size: Size {
                    width: leaf_min_w,
                    height: Dimension::auto(),
                },
                max_size: Size {
                    width: leaf_max_w,
                    height: Dimension::auto(),
                },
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
        let mut actual_bottom_y = origin_y + total_h;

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
            let child_bottom = self.render_box_in_rect(cid, rect);
            actual_bottom_y = actual_bottom_y.max(child_bottom);
        }
        self.current.cursor_y = (origin_y + total_h).max(actual_bottom_y) + 8.0;
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    pub(super) fn render_box_in_rect(&mut self, box_id: BoxId, rect: RectPt) -> f32 {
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
                item: super::types::make_rect_item(
                    rect,
                    b.style.border_radius_pt,
                    fill,
                    Some((stroke_color, stroke_w)),
                ),
            });
        }

        let inner_x = rect.x + pad_l;
        let inner_w = (rect.w - pad_l - pad_r).max(16.0);
        let mut cur_y = rect.y + pad_t;
        self.render_subtree_in_column(box_id, inner_x, inner_w, &mut cur_y);
        (rect.y + rect.h).max(cur_y + pad_t)
    }

    pub(super) fn render_subtree_in_column(
        &mut self,
        box_id: BoxId,
        x: f32,
        max_w: f32,
        cur_y: &mut f32,
    ) {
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
            let (iw, ih) = measure_svg_intrinsic_size(bytes, &self.usvg_fontdb, (120.0, 60.0));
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
            if let Some((decoded, iw, ih)) = decode_data_uri_image(src, &self.usvg_fontdb) {
                let scale = (max_w / iw).min(1.0);
                let w = (iw * scale).max(1.0);
                let h = (ih * scale).max(1.0);
                let item = match decoded {
                    DecodedDataImage::Svg(bytes) => DrawItem::Svg {
                        rect: RectPt {
                            x: x + (max_w - w) * 0.5,
                            y: *cur_y,
                            w,
                            h,
                        },
                        svg_bytes: bytes,
                    },
                    DecodedDataImage::Raster(data, format) => DrawItem::RasterImage {
                        rect: RectPt {
                            x: x + (max_w - w) * 0.5,
                            y: *cur_y,
                            w,
                            h,
                        },
                        data,
                        format,
                    },
                };
                self.current.items.push(TaggedDrawItem {
                    tag: SemanticTag::Figure { alt: alt.clone() },
                    item,
                });
                *cur_y += h + 6.0;
                self.current.has_content = true;
            }
            return;
        }
        if let BoxKind::Replaced(ReplacedKind::MathMl { ref xml }) = b.kind {
            if let Some(math_node) = parse_mathml_xml(xml) {
                let fs = b.style.font_size_pt.clamp(6.0, 28.0);
                let color = b
                    .style
                    .color
                    .as_deref()
                    .and_then(parse_css_paint_color)
                    .unwrap_or(PaintColor::BLACK);
                let env = MathEnv {
                    base_font_size_pt: fs,
                    display_style: xml.contains("display=\"block\"")
                        || xml.contains("display='block'"),
                    script_level: 0,
                    cramped: false,
                    color,
                    font_family: b.style.font_family.clone(),
                    variant: None,
                    background: None,
                };
                let mut math = layout_math(&math_node, &env, self.fonts);
                if math.width_pt > max_w && max_w > 16.0 {
                    math.scale(max_w / math.width_pt);
                }
                let draw_x = x + ((max_w - math.width_pt) * 0.5).max(0.0);
                let baseline_y = *cur_y + math.ascent_pt + 2.0;
                emit_math_box(
                    &mut self.current.items,
                    &math,
                    draw_x,
                    baseline_y,
                    &SemanticTag::Paragraph,
                    None,
                );
                *cur_y += math.ascent_pt + math.descent_pt + 6.0;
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
}

pub(super) fn can_delegate_to_taffy(tree: &LogicalBoxTree, box_id: BoxId) -> bool {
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

pub(super) fn has_fragmentation_barrier(tree: &LogicalBoxTree, box_id: BoxId) -> bool {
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

pub(super) fn is_empty_whitespace_box(tree: &LogicalBoxTree, box_id: BoxId) -> bool {
    let b = tree.get(box_id);
    matches!(&b.kind, BoxKind::Text(t) if t.trim().is_empty())
}

pub(super) fn resolved_inner_padding(b: &LayoutBox, is_card: bool) -> (f32, f32, f32) {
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

pub(super) fn measure_box_in_width(
    tree: &LogicalBoxTree,
    box_id: BoxId,
    max_w: f32,
    fonts: &FontBundle,
    usvg_fontdb: &SvgFontDb,
) -> f32 {
    let b = tree.get(box_id);
    let is_card = b.style.border_width.block_start > 0.0 || b.style.background_color.is_some();
    let (pad_l, pad_r, pad_t) = resolved_inner_padding(b, is_card);
    let inner_w = (max_w - pad_l - pad_r).max(16.0);
    let inner_h = measure_subtree_height(tree, box_id, inner_w, fonts, usvg_fontdb);
    (inner_h + pad_t * 2.0).max(14.0)
}

pub(super) fn measure_subtree_height(
    tree: &LogicalBoxTree,
    box_id: BoxId,
    max_w: f32,
    fonts: &FontBundle,
    usvg_fontdb: &SvgFontDb,
) -> f32 {
    let b = tree.get(box_id);
    if matches!(b.kind, BoxKind::Text(_)) {
        let mut spans = Vec::new();
        collect_measure_spans(tree, box_id, &mut spans, false, false);
        let lines = layout_inline_spans(&spans, max_w, b.style.text_align, Some(1.4), fonts);
        return lines.iter().map(|l| l.line_height_pt).sum();
    }
    if let BoxKind::Replaced(ReplacedKind::Svg { ref xml }) = b.kind {
        let (iw, ih) = measure_svg_intrinsic_size(xml.as_bytes(), usvg_fontdb, (120.0, 60.0));
        let scale = (max_w / iw).min(1.0);
        return (ih * scale).max(1.0) + 4.0;
    }
    if let BoxKind::Replaced(ReplacedKind::Image { ref src, .. }) = b.kind {
        if let Some((_, h)) = measure_image_data_uri_size(src, max_w, usvg_fontdb) {
            return h + 6.0;
        }
        return 0.0;
    }
    if let BoxKind::Replaced(ReplacedKind::MathMl { ref xml }) = b.kind {
        if let Some(math_node) = parse_mathml_xml(xml) {
            let fs = b.style.font_size_pt.clamp(6.0, 28.0);
            let color = b
                .style
                .color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or(PaintColor::BLACK);
            let env = MathEnv {
                base_font_size_pt: fs,
                display_style: xml.contains("display=\"block\"") || xml.contains("display='block'"),
                script_level: 0,
                cramped: false,
                color,
                font_family: b.style.font_family.clone(),
                variant: None,
                background: None,
            };
            let mut math = layout_math(&math_node, &env, fonts);
            if math.width_pt > max_w && max_w > 16.0 {
                math.scale(max_w / math.width_pt);
            }
            return math.ascent_pt + math.descent_pt + 6.0;
        }
        return 0.0;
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

pub(super) fn collect_measure_spans(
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

pub(super) fn split_top_level_tracks(raw: &str) -> Vec<&str> {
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

pub(super) fn split_top_level_two_args(raw: &str) -> Option<(&str, &str)> {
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

pub(super) fn parse_grid_template_columns(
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

pub(super) fn extract_min_length_pt(
    raw: &str,
    fs: f32,
    root_fs: f32,
    container_w: f32,
) -> Option<f32> {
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

pub(super) fn parse_non_repeated_track(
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

enum DecodedDataImage {
    Svg(Vec<u8>),
    Raster(Vec<u8>, ImageFormat),
}

fn decode_data_uri_image(
    src: &str,
    usvg_fontdb: &SvgFontDb,
) -> Option<(DecodedDataImage, f32, f32)> {
    let trimmed = src.trim();
    if let Some(b64) = trimmed.strip_prefix("data:image/svg+xml;base64,") {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .ok()?;
        let (iw, ih) = measure_svg_intrinsic_size(&bytes, usvg_fontdb, (180.0, 60.0));
        return Some((DecodedDataImage::Svg(bytes), iw, ih));
    }
    let (format, b64) = if let Some(rest) = trimmed.strip_prefix("data:image/png;base64,") {
        (ImageFormat::Png, rest)
    } else if let Some(rest) = trimmed
        .strip_prefix("data:image/jpeg;base64,")
        .or_else(|| trimmed.strip_prefix("data:image/jpg;base64,"))
    {
        (ImageFormat::Jpeg, rest)
    } else {
        let rest = trimmed.strip_prefix("data:image/webp;base64,")?;
        (ImageFormat::Webp, rest)
    };
    let data = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .ok()?;
    let (px_w, px_h) = detect_raster_dimensions(&data, format)?;
    let iw = (px_w as f32 * 0.75).max(1.0);
    let ih = (px_h as f32 * 0.75).max(1.0);
    Some((DecodedDataImage::Raster(data, format), iw, ih))
}

fn measure_image_data_uri_size(
    src: &str,
    max_w: f32,
    usvg_fontdb: &SvgFontDb,
) -> Option<(f32, f32)> {
    let (_, iw, ih) = decode_data_uri_image(src, usvg_fontdb)?;
    let scale = (max_w / iw).min(1.0);
    Some(((iw * scale).max(1.0), (ih * scale).max(1.0)))
}

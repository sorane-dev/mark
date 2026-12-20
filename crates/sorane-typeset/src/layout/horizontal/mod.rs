// SPDX-License-Identifier: MIT OR Apache-2.0

//! Horizontal pagination for headings, paragraphs, code blocks, chrome containers, lists, and rules.

mod inline_collect;
mod replaced;

use crate::{
    box_tree::{BoxId, BoxKind, LayoutBox, ReplacedKind},
    css::{
        selector::PseudoElement,
        values::{ContentValue, LengthPercentage},
    },
    inline::{
        ColorRgba, InlineLayoutOptions, InlineSpan, PaintColor, ShapedLine, layout_inline_spans,
        layout_inline_spans_with_options, parse_css_paint_color,
    },
    math::{is_block_math_dom, is_block_math_xml},
    style::{BoxDecorationBreak, BreakInside, FootnotePolicy, TextAlign},
};

use inline_collect::InlineStyleCtx;

use super::{
    Paginator,
    types::{
        ActiveContainerAxis, ContainerChromeSpec, DrawItem, OutlineEntry, PreparedFootnote, RectPt,
        SemanticTag, TaggedDrawItem, collect_plain_text, make_rect_item, push_decorated_run,
        resolve_horizontal_box_bounds, resolve_line_height_mult,
    },
};

impl Paginator<'_> {
    pub(super) fn emit_shaped_line(&mut self, line: &ShapedLine, x_origin: f32, tag: &SemanticTag) {
        let baseline_y = self.current.cursor_y + line.ascent_pt;
        for run in &line.runs {
            push_decorated_run(&mut self.current.items, run, x_origin, baseline_y, tag);
        }
        self.current.cursor_y += line.line_height_pt;
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    pub(super) fn layout_heading(&mut self, b: &LayoutBox, level: u8, indent_pt: f32) {
        let plain_title = collect_plain_text(self.tree, b.id).trim().to_owned();
        if plain_title.is_empty() {
            return;
        }
        let mut prefix = String::new();
        let mut suffix = String::new();
        for &cid in &b.children {
            let child = self.tree.get(cid).clone();
            if let BoxKind::Generated {
                pseudo,
                ref content,
            } = child.kind
                && let ContentValue::Items(ref items) = *content
            {
                let txt = self.eval_content_items_text(&child, items, None);
                match pseudo {
                    PseudoElement::Before => prefix.push_str(&txt),
                    PseudoElement::After => suffix.push_str(&txt),
                    _ => {}
                }
            }
        }
        let display_title = format!("{prefix}{plain_title}{suffix}");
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
        let mut span =
            InlineSpan::plain_paint(display_title.clone(), font_size, true, false, paint);
        span.font_family = b.style.font_family.clone();
        span.letter_spacing_pt = b.style.letter_spacing_pt;
        let max_w = (self.effective_content_w() - indent_pt).max(72.0);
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
        self.apply_string_set(b, Some(&plain_title));

        let outline_y = self.current.cursor_y;
        self.outlines.push(OutlineEntry {
            level,
            title: display_title,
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

    pub(super) fn layout_paragraph_box(
        &mut self,
        b: &LayoutBox,
        tag: SemanticTag,
        indent_pt: f32,
        bold: bool,
        keep_with_next: bool,
    ) {
        let mut block_math_children = Vec::new();
        let mut only_block_math_or_ws = !b.children.is_empty();
        for &cid in &b.children {
            let child = self.tree.get(cid);
            match &child.kind {
                BoxKind::Replaced(ReplacedKind::MathMl { xml }) => {
                    let is_block = child
                        .dom_node
                        .map(|nid| is_block_math_dom(&self.doc.dom, nid))
                        .unwrap_or_else(|| is_block_math_xml(xml));
                    if is_block {
                        block_math_children.push((child.clone(), xml.clone()));
                    } else {
                        only_block_math_or_ws = false;
                        break;
                    }
                }
                BoxKind::Text(t) if t.trim().is_empty() => {}
                _ => {
                    only_block_math_or_ws = false;
                    break;
                }
            }
        }
        if only_block_math_or_ws && !block_math_children.is_empty() {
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
            self.update_anchor(b);
            for (child_box, xml) in &block_math_children {
                self.layout_display_math(child_box, xml, indent_pt);
            }
            if mb > 0.0 {
                self.current.cursor_y += mb;
            }
            self.current.mark_col_progress();
            return;
        }

        let mut spans = Vec::new();
        self.collect_inline_spans(b.id, &mut spans, bold, false, None, false);
        if spans.iter().all(|s| {
            s.text.trim().is_empty() && s.leader_pattern.is_none() && s.inline_math.is_none()
        }) {
            self.emit_nested_visual_replaced(b.id, indent_pt);
            return;
        }
        let bg_fill = b
            .style
            .background_color
            .as_deref()
            .and_then(parse_css_paint_color);
        let fs = b.style.font_size_pt.clamp(6.0, 48.0);
        let avail_w = (self.effective_content_w() - indent_pt).max(72.0);
        let has_width_constraint =
            b.style.inline_size != LengthPercentage::Auto || b.style.max_inline_size.is_some();
        let (eff_indent, max_w) = if has_width_constraint {
            let (box_x, box_w) = resolve_horizontal_box_bounds(
                &b.style,
                self.current.content_x() + indent_pt,
                avail_w,
            );
            (
                (box_x - self.current.content_x()).max(indent_pt),
                box_w.max(24.0),
            )
        } else {
            (indent_pt, avail_w)
        };
        let pad_start_pt = b
            .style
            .padding
            .inline_start
            .to_pt(fs, 12.0, Some(max_w))
            .unwrap_or(0.0)
            .max(0.0);
        let pad_end_pt = b
            .style
            .padding
            .inline_end
            .to_pt(fs, 12.0, Some(max_w))
            .unwrap_or(0.0)
            .max(0.0);
        let eff_indent = eff_indent + pad_start_pt;
        let max_w = (max_w - pad_start_pt - pad_end_pt).max(24.0);
        let line_height_mult = resolve_line_height_mult(b.style.line_height.as_deref(), fs, 1.45);
        let raw_first_indent = b
            .style
            .text_indent
            .and_then(|l| l.to_pt(fs, 12.0, Some(max_w)))
            .unwrap_or(0.0);
        let first_line_indent_pt = raw_first_indent.max(-pad_start_pt);
        let lines = layout_inline_spans_with_options(
            &spans,
            max_w,
            InlineLayoutOptions {
                align: b.style.text_align,
                align_last: b.style.text_align_last,
                line_height_override: Some(line_height_mult),
                first_line_indent_pt,
            },
            self.fonts,
        );
        if lines.is_empty() {
            return;
        }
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
        let total_h: f32 = lines.iter().map(|l| l.line_height_pt).sum();
        if keep_with_next && self.current.has_content && self.current.remaining_h() < total_h + 18.0
        {
            self.advance_column_or_page();
        }
        self.update_anchor(b);
        if let Some(fill) = bg_fill {
            let x = self.current.content_x() + eff_indent;
            let y = self.current.cursor_y;
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: make_rect_item(
                    RectPt {
                        x,
                        y,
                        w: max_w,
                        h: total_h,
                    },
                    b.style.border_radius_pt,
                    Some(fill),
                    None,
                ),
            });
        }
        self.emit_lines_paginated(
            &lines,
            eff_indent,
            &tag,
            b.style.orphans,
            b.style.widows,
            b.style.break_inside,
        );
        self.emit_nested_visual_replaced(b.id, indent_pt);
        self.current.cursor_y += if mb > 0.0 { mb } else { 5.0 };
        self.current.mark_col_progress();
    }

    pub(super) fn emit_lines_paginated(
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

    /// Emit non-MathML replaced descendants (`img`, `svg`) nested inside a paragraph or anonymous block.
    fn emit_nested_visual_replaced(&mut self, box_id: BoxId, indent_pt: f32) {
        let children = self.tree.get(box_id).children.clone();
        for cid in children {
            let child = self.tree.get(cid).clone();
            match &child.kind {
                BoxKind::Replaced(
                    kind @ (ReplacedKind::Image { .. } | ReplacedKind::Svg { .. }),
                ) => {
                    self.layout_replaced(&child, kind, indent_pt);
                }
                BoxKind::Replaced(ReplacedKind::MathMl { .. }) => {}
                k if !k.is_block_level() => {
                    self.emit_nested_visual_replaced(cid, indent_pt);
                }
                _ => {}
            }
        }
    }

    pub(super) fn collect_pre_spans(&mut self, b: &LayoutBox) -> Vec<InlineSpan> {
        let mut spans = Vec::new();
        let ctx = InlineStyleCtx {
            bold: b.style.font_weight >= 600,
            italic: matches!(b.style.font_style.as_str(), "italic" | "oblique"),
            mono: true,
            font_family: b.style.font_family.clone(),
            in_pre: true,
            ..Default::default()
        };
        for &cid in &b.children {
            self.collect_inline_spans_styled(cid, &mut spans, &ctx);
        }
        // Trim trailing newline characters so `<code>...\n</code>` does not leave a blank bottom row.
        while let Some(last) = spans.last_mut() {
            if last.text.ends_with('\n') {
                last.text.pop();
                if last.text.is_empty() {
                    spans.pop();
                }
            } else {
                break;
            }
        }
        spans
    }

    pub(super) fn layout_pre_block(&mut self, b: &LayoutBox, indent_pt: f32) {
        let spans = self.collect_pre_spans(b);
        if spans.is_empty() || spans.iter().all(|s| s.text.is_empty()) {
            return;
        }
        let fs = b.style.font_size_pt.clamp(6.0, 48.0);
        let code_fs = spans.first().map_or(8.5, |s| s.font_size_pt);
        let pad_top = b
            .style
            .padding
            .block_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0);
        let pad_bot = b
            .style
            .padding
            .block_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0);
        let pad_left = b
            .style
            .padding
            .inline_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0);
        let pad_right = b
            .style
            .padding
            .inline_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0);
        let has_explicit_pad = pad_top > 0.0 || pad_bot > 0.0 || pad_left > 0.0 || pad_right > 0.0;
        let (pt, pb, pl, pr) = if has_explicit_pad {
            (pad_top, pad_bot, pad_left, pad_right)
        } else {
            (6.0, 6.0, 6.0, 6.0)
        };

        let margin_top = b
            .style
            .margin
            .block_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0);
        let margin_bot = b
            .style
            .margin
            .block_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0);
        if self.current.has_content && margin_top > 0.0 {
            self.current.cursor_y += margin_top;
        }

        let avail_w = (self.effective_content_w() - indent_pt).max(48.0);
        let (box_x, box_w) =
            resolve_horizontal_box_bounds(&b.style, self.current.content_x() + indent_pt, avail_w);
        let box_left_offset = box_x - self.current.content_x();
        let box_right_offset = (self.current.content_w() - box_left_offset - box_w).max(0.0);
        let max_w = (box_w - pl - pr).max(32.0);
        let lh_mult = resolve_line_height_mult(b.style.line_height.as_deref(), code_fs, 1.35);
        let lines = layout_inline_spans(&spans, max_w, TextAlign::Left, Some(lh_mult), self.fonts);
        let box_h: f32 = lines.iter().map(|l| l.line_height_pt).sum::<f32>() + pt + pb;

        if self.current.has_content
            && box_h <= self.current.content_h()
            && box_h > self.current.remaining_h()
        {
            self.advance_column_or_page();
        }

        let fill = b
            .style
            .background_color
            .as_deref()
            .and_then(parse_css_paint_color)
            .unwrap_or_else(|| PaintColor::rgb(245, 247, 250));
        let stroke_color = b
            .style
            .border_color
            .as_deref()
            .and_then(parse_css_paint_color)
            .unwrap_or_else(|| PaintColor::rgb(210, 216, 224));
        let stroke_w = if b.style.border_width.block_start > 0.0 {
            b.style.border_width.block_start.clamp(0.4, 4.0)
        } else {
            0.5
        };
        let radius = if b.style.border_radius_pt > 0.0 {
            b.style.border_radius_pt
        } else {
            2.5
        };
        let frame_start_y = self.current.cursor_y;
        self.push_container_frame(
            ContainerChromeSpec {
                tag: SemanticTag::Code,
                fill: Some(fill),
                stroke: Some((stroke_color, stroke_w)),
                accent_bar: None,
                radius_pt: radius,
                pad_block_start: pt,
                clone_decorations: b.style.box_decoration_break == BoxDecorationBreak::Clone,
            },
            ActiveContainerAxis::Horizontal {
                left_offset_pt: box_left_offset,
                box_width_pt: Some(box_w),
                right_offset_pt: box_right_offset,
                start_y: frame_start_y,
            },
        );
        self.current.cursor_y += pt;
        for line in &lines {
            if line.line_height_pt > self.current.remaining_h() && self.current.has_content {
                self.advance_column_or_page();
            }
            self.emit_shaped_line(
                line,
                self.current.content_x() + box_left_offset + pl,
                &SemanticTag::Code,
            );
        }
        self.current.cursor_y += pb;
        self.pop_container_frame();
        let after_gap = if margin_bot > 0.0 { margin_bot } else { 5.0 };
        self.current.cursor_y += after_gap;
        self.current.mark_col_progress();
    }

    pub(super) fn layout_chrome_container(
        &mut self,
        b: &LayoutBox,
        tag: SemanticTag,
        indent_pt: f32,
        is_quote: bool,
    ) {
        let fs = b.style.font_size_pt.clamp(6.0, 48.0);
        let pad_top = b
            .style
            .padding
            .block_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0);
        let pad_bot = b
            .style
            .padding
            .block_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0);
        let pad_left = b
            .style
            .padding
            .inline_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0);
        let pad_right = b
            .style
            .padding
            .inline_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);
        let eff_pad_top = if pad_top > 0.0 { pad_top } else { 4.8 };
        let eff_pad_bot = if pad_bot > 0.0 { pad_bot } else { 2.4 };
        let eff_pad_left = if pad_left > 0.0 { pad_left } else { 12.0 };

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

        if self.current.has_content && self.current.remaining_h() < 36.0 {
            self.advance_column_or_page();
        }
        let avail_w = (self.effective_content_w() - indent_pt).max(48.0);
        let (box_x, box_w) =
            resolve_horizontal_box_bounds(&b.style, self.current.content_x() + indent_pt, avail_w);
        let box_left_offset = box_x - self.current.content_x();
        let box_right_offset = (self.current.content_w() - box_left_offset - box_w).max(0.0);
        let inner_indent = box_left_offset + eff_pad_left;

        let bar_color = b
            .style
            .border_inline_start_color
            .as_deref()
            .and_then(parse_css_paint_color)
            .unwrap_or_else(|| {
                if is_quote {
                    PaintColor::rgb(160, 170, 185)
                } else {
                    PaintColor::rgb(66, 133, 244)
                }
            });
        let bar_w = if b.style.border_width.inline_start > 0.0 {
            b.style.border_width.inline_start.clamp(1.0, 8.0)
        } else {
            2.5
        };
        let bg_fill = b
            .style
            .background_color
            .as_deref()
            .and_then(parse_css_paint_color)
            .unwrap_or_else(|| {
                if is_quote {
                    PaintColor::rgb(250, 250, 252)
                } else {
                    PaintColor::rgb(242, 246, 253)
                }
            });
        let outer_stroke = if b.style.border_width.block_start > 0.0
            && b.style.border_width.block_end > 0.0
            && b.style.border_width.inline_end > 0.0
        {
            let sc = b
                .style
                .border_color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or_else(|| PaintColor::rgb(205, 212, 224));
            Some((sc, b.style.border_width.block_start.clamp(0.4, 4.0)))
        } else {
            None
        };

        let draw_start_y = self.current.cursor_y;
        let saved_right = self.right_inset_pt;
        self.right_inset_pt = saved_right.max(box_right_offset + pad_right);
        self.push_container_frame(
            ContainerChromeSpec {
                tag,
                fill: Some(bg_fill),
                stroke: outer_stroke,
                accent_bar: Some((bar_color, bar_w)),
                radius_pt: b.style.border_radius_pt,
                pad_block_start: eff_pad_top,
                clone_decorations: b.style.box_decoration_break == BoxDecorationBreak::Clone,
            },
            ActiveContainerAxis::Horizontal {
                left_offset_pt: box_left_offset,
                box_width_pt: Some(box_w),
                right_offset_pt: box_right_offset,
                start_y: draw_start_y,
            },
        );

        self.current.cursor_y += eff_pad_top;
        for &cid in &b.children {
            self.layout_box(cid, inner_indent);
        }
        self.current.cursor_y += eff_pad_bot;
        self.pop_container_frame();
        self.right_inset_pt = saved_right;

        self.current.cursor_y += if mb > 0.0 { mb } else { 5.0 };
        self.current.mark_col_progress();
    }

    pub(super) fn layout_styled_block_container(&mut self, b: &LayoutBox, indent_pt: f32) {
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
        let pad_top = b
            .style
            .padding
            .block_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);
        let pad_bot = b
            .style
            .padding
            .block_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);
        let pad_left = b
            .style
            .padding
            .inline_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);
        let pad_right = b
            .style
            .padding
            .inline_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);
        let has_accent_bar =
            b.style.border_width.inline_start > b.style.border_width.block_start + 0.5;

        if mt > 0.0 && self.current.has_content {
            self.current.cursor_y += mt;
        }
        self.update_anchor(b);

        let avail_w = (self.effective_content_w() - indent_pt).max(48.0);
        let (box_x, box_w) =
            resolve_horizontal_box_bounds(&b.style, self.current.content_x() + indent_pt, avail_w);
        let box_left_offset = box_x - self.current.content_x();
        let box_right_offset = (self.current.content_w() - box_left_offset - box_w).max(0.0);
        let inner_indent = box_left_offset + pad_left.max(if has_accent_bar { 6.0 } else { 0.0 });

        let fill = b
            .style
            .background_color
            .as_deref()
            .and_then(parse_css_paint_color);
        let outer_bw = b
            .style
            .border_width
            .block_start
            .min(b.style.border_width.block_end)
            .min(b.style.border_width.inline_end);
        let stroke = (outer_bw > 0.0).then(|| {
            let sc = b
                .style
                .border_color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or_else(|| PaintColor::rgb(200, 208, 220));
            (sc, outer_bw.clamp(0.4, 4.0))
        });
        let accent_bar = has_accent_bar.then(|| {
            let bar_w = b.style.border_width.inline_start.clamp(1.0, 10.0);
            let bar_color = b
                .style
                .border_inline_start_color
                .as_deref()
                .or(b.style.border_color.as_deref())
                .and_then(parse_css_paint_color)
                .unwrap_or_else(|| PaintColor::rgb(66, 133, 244));
            (bar_color, bar_w)
        });

        let draw_start_y = self.current.cursor_y;
        let saved_right = self.right_inset_pt;
        self.right_inset_pt = saved_right.max(box_right_offset + pad_right);
        self.push_container_frame(
            ContainerChromeSpec {
                tag: SemanticTag::Artifact,
                fill,
                stroke,
                accent_bar,
                radius_pt: b.style.border_radius_pt,
                pad_block_start: pad_top,
                clone_decorations: b.style.box_decoration_break == BoxDecorationBreak::Clone,
            },
            ActiveContainerAxis::Horizontal {
                left_offset_pt: box_left_offset,
                box_width_pt: Some(box_w),
                right_offset_pt: box_right_offset,
                start_y: draw_start_y,
            },
        );

        self.current.cursor_y += pad_top;
        for &cid in &b.children {
            self.layout_box(cid, inner_indent);
        }
        self.current.cursor_y += pad_bot;
        self.pop_container_frame();
        self.right_inset_pt = saved_right;

        self.current.cursor_y += if mb > 0.0 { mb } else { 4.0 };
        self.current.mark_col_progress();
    }

    pub(super) fn layout_list_item(
        &mut self,
        b: &LayoutBox,
        ordered: bool,
        index: usize,
        indent_pt: f32,
    ) {
        let counter_depth = self.enter_box_counters(b);
        let suppress_marker = b.style.list_style_none
            || b.style
                .list_style_type
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("none"));
        let (marker_w, marker_lines) = if suppress_marker {
            (0.0_f32, Vec::new())
        } else {
            let bullet = if let Some(ref lst) = b.style.list_style_type {
                self.counter_styles.format_marker(index as i32, Some(lst))
            } else if ordered {
                format!("{index}. ")
            } else {
                "•".to_owned()
            };
            let marker_span = InlineSpan::plain(
                bullet,
                b.style.font_size_pt.clamp(8.0, 14.0),
                false,
                false,
                ColorRgba::BLACK,
            );
            let lines = layout_inline_spans(
                &[marker_span],
                120.0,
                TextAlign::Left,
                Some(1.45),
                self.fonts,
            );
            let measured_w = lines.first().map(|l| l.inline_size_pt).unwrap_or(0.0);
            let width = (measured_w + 6.0).clamp(16.0, 120.0);
            (width, lines)
        };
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
        let nested_indent = if suppress_marker {
            indent_pt + 14.0
        } else {
            body_indent
        };
        let max_w = (self.effective_content_w() - body_indent).max(48.0);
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
            self.layout_box(nested, nested_indent);
        }
        self.leave_box_counters(counter_depth);
    }

    pub(super) fn layout_hr(&mut self, b: &LayoutBox, indent_pt: f32) {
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
                x2: x + (self.effective_content_w() - indent_pt).max(32.0),
                y2: y,
                color: PaintColor::rgb(200, 200, 200),
                width_pt: 0.75,
            },
        });
        self.current.cursor_y += 10.0;
        self.current.mark_col_progress();
    }

    pub(super) fn emit_line_at(
        &mut self,
        line: &ShapedLine,
        x_origin: f32,
        top_y: f32,
        tag: &SemanticTag,
    ) {
        let baseline_y = top_y + line.ascent_pt;
        for run in &line.runs {
            push_decorated_run(&mut self.current.items, run, x_origin, baseline_y, tag);
        }
        self.current.has_content = true;
    }
}

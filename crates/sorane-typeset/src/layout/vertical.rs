// SPDX-License-Identifier: MIT OR Apache-2.0

//! Vertical writing (`vertical-rl`) pagination, ruby/TCY/emphasis collection, and horizontal islands.

use base64::Engine as _;

use crate::{
    box_tree::{BoxId, BoxKind, LayoutBox, ReplacedKind, TableSectionKind},
    css::{selector::PseudoElement, values::ContentValue},
    inline::{ColorRgba, PaintColor, layout_inline_spans, parse_css_color},
    ja::parse_emphasis_mark,
    math::{
        MathEnv, is_block_math_dom, is_block_math_xml, layout_math, parse_mathml_dom,
        parse_mathml_xml,
    },
    style::{TextAlign, TextCombineUpright, WritingMode},
    vertical::{
        VerticalInlineItem, VerticalLayoutOptions, VerticalShapedLine,
        layout_vertical_items_with_indent, layout_vertical_items_with_options,
    },
};

use super::{
    Paginator,
    types::{
        DrawItem, OutlineEntry, PreparedFootnote, RectPt, SemanticTag, TaggedDrawItem,
        collect_plain_text, contains_replaced, emit_math_box, make_rect_item,
        measure_svg_intrinsic_size, resolve_line_height_mult,
    },
};

#[derive(Clone, Default)]
struct VerticalStyleCtx {
    bold: bool,
    mono: bool,
    font_family: Option<String>,
    emphasis: Option<char>,
    href: Option<String>,
    underline: bool,
    line_through: bool,
    inline_bg: Option<ColorRgba>,
    letter_spacing_pt: f32,
}

impl Paginator<'_> {
    pub(super) fn layout_vertical_box(&mut self, b: &LayoutBox, top_indent_pt: f32) {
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
                if b.dom_node
                    .is_some_and(|id| self.doc.dom.has_class(id, "sorane-vertical-comparison"))
                    && self.try_vertical_comparison(b, top_indent_pt)
                {
                    return;
                }
                self.layout_horizontal_island(b);
            }
            _ => match tag {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = tag[1..].parse::<u8>().unwrap_or(1);
                    self.layout_vertical_heading(b, level, top_indent_pt);
                }
                "blockquote" | "aside" => {
                    let is_quote = tag == "blockquote";
                    let sem = if is_quote {
                        SemanticTag::BlockQuote
                    } else {
                        SemanticTag::Section
                    };
                    self.layout_vertical_chrome_container(b, sem, is_quote, top_indent_pt);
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
                    self.layout_vertical_paragraph(b, sem, tag == "dt", top_indent_pt);
                }
                _ => {
                    if matches!(b.kind, BoxKind::AnonymousBlock | BoxKind::Text(_)) {
                        self.layout_vertical_paragraph(
                            b,
                            SemanticTag::Paragraph,
                            false,
                            top_indent_pt,
                        );
                    } else {
                        let has_block_or_replaced = b.children.iter().any(|&cid| {
                            let child = self.tree.get(cid);
                            child.kind.is_block_level() || contains_replaced(self.tree, cid)
                        });
                        if !has_block_or_replaced && !b.children.is_empty() {
                            self.layout_vertical_paragraph(
                                b,
                                SemanticTag::Paragraph,
                                false,
                                top_indent_pt,
                            );
                        } else {
                            for &cid in &b.children {
                                self.layout_box(cid, top_indent_pt);
                            }
                        }
                    }
                }
            },
        }
    }

    fn layout_vertical_chrome_container(
        &mut self,
        b: &LayoutBox,
        tag: SemanticTag,
        is_quote: bool,
        outer_top_indent_pt: f32,
    ) {
        self.current.island_x = None;
        let pad_right = 8.0_f32;
        let pad_left = 6.0_f32;
        let inner_top_indent = outer_top_indent_pt + 12.0;

        let start_x = self.current.cursor_x;
        let bg_fill = b
            .style
            .background_color
            .as_deref()
            .and_then(parse_css_color)
            .map(PaintColor::Rgba)
            .unwrap_or_else(|| {
                if is_quote {
                    PaintColor::rgb(250, 250, 252)
                } else {
                    PaintColor::rgb(242, 246, 253)
                }
            });
        let bar_color = b
            .style
            .border_inline_start_color
            .as_deref()
            .or(b.style.border_color.as_deref())
            .and_then(parse_css_color)
            .map(PaintColor::Rgba)
            .unwrap_or_else(|| {
                if is_quote {
                    PaintColor::rgb(160, 170, 185)
                } else {
                    PaintColor::rgb(66, 133, 244)
                }
            });
        let bar_w = if b.style.border_width.block_start > 0.0 {
            b.style.border_width.block_start.clamp(1.0, 8.0)
        } else {
            2.5
        };

        self.push_container_frame(
            super::types::ContainerChromeSpec {
                tag,
                fill: Some(bg_fill),
                stroke: None,
                accent_bar: Some((bar_color, bar_w)),
                radius_pt: b.style.border_radius_pt,
                pad_block_start: pad_right,
                clone_decorations: b.style.box_decoration_break
                    == crate::style::BoxDecorationBreak::Clone,
            },
            super::types::ActiveContainerAxis::Vertical {
                start_x,
                top_indent_pt: outer_top_indent_pt,
            },
        );

        self.current.cursor_x -= pad_right;
        for &cid in &b.children {
            self.layout_box(cid, inner_top_indent);
        }
        self.current.cursor_x -= pad_left;

        self.pop_container_frame();
        self.current.cursor_x -= 8.0;
    }

    // Each HTML row is one correspondence. Reserve the same horizontal
    // extent above and below the rule, including an entirely empty side.
    fn try_vertical_comparison(&mut self, table: &LayoutBox, top: f32) -> bool {
        const PAD: f32 = 4.0;
        let half = (self.current.vertical_inline_h() - top) / 2.0;
        if half < 24.0 + PAD * 2.0 {
            return false;
        }
        let significant = |id: &&BoxId| !matches!(&self.tree.get(**id).kind, BoxKind::Text(s) if s.trim().is_empty());
        let mut rows = Vec::new();
        for &id in table.children.iter().filter(significant) {
            let section = self.tree.get(id);
            match section.kind {
                BoxKind::TableSection(_) => {
                    rows.extend(section.children.iter().filter(significant).copied())
                }
                BoxKind::TableRow => rows.push(id),
                _ => return false,
            }
        }
        if rows.is_empty() {
            return false;
        }
        // Validate before emitting anything, so ordinary tables retain their
        // existing horizontal layout, including merged cells.
        let mut pairs = Vec::new();
        for row in rows {
            let row = self.tree.get(row);
            let mut cells = row.children.iter().filter(significant).copied();
            let (Some(upper), Some(lower), None) = (cells.next(), cells.next(), cells.next())
            else {
                return false;
            };
            for id in [upper, lower] {
                if !matches!(
                    self.tree.get(id).kind,
                    BoxKind::TableCell {
                        colspan: 1,
                        rowspan: 1
                    }
                ) || !self.comparison_inline_content(id)
                {
                    return false;
                }
            }
            pairs.push([upper, lower]);
        }
        self.current.island_x = None;
        let mut first_fragment = true;
        for pair in pairs {
            let cells = pair.map(|id| {
                let mut items = Vec::new();
                self.collect_vertical_items(id, &mut items, &VerticalStyleCtx::default());
                let cell = self.tree.get(id);
                let style = &cell.style;
                let lines = layout_vertical_items_with_options(
                    &items,
                    half - 2.0 * PAD,
                    style.line_break,
                    style.hanging_punctuation,
                    resolve_line_height_mult(style.line_height.as_deref(), style.font_size_pt, 1.6),
                    VerticalLayoutOptions {
                        first_line_indent_pt: 0.0,
                        justify: style.text_align == TextAlign::Justify,
                    },
                    self.fonts,
                );
                let tag = if cell.tag.as_deref() == Some("th") {
                    SemanticTag::TableHeaderCell
                } else {
                    SemanticTag::TableDataCell
                };
                (lines, tag)
            });
            let count = cells[0].0.len().max(cells[1].0.len()).max(1);
            let pitch_at = |index: usize| {
                cells
                    .iter()
                    .filter_map(|(lines, _)| lines.get(index))
                    .map(|l| l.line_pitch_pt)
                    .fold(12_f32, f32::max)
            };
            // Keep a complete correspondence together when a fresh page can hold it.
            let whole = 2.0 * PAD + (0..count).map(pitch_at).sum::<f32>();
            if self.current.has_content
                && whole > self.current.remaining_block_w()
                && whole <= self.current.page_content_w()
            {
                self.start_new_page(self.current.page_name.clone(), false);
            }
            // A wide pair can continue on the next page. Always advance both
            // sides together, even when one side has already ended.
            let mut start = 0;
            while start < count {
                let mut end = start;
                let mut width = PAD * 2.0;
                while end < count {
                    let pitch = pitch_at(end);
                    if width + pitch > self.current.remaining_block_w()
                        && (end > start || self.current.has_content)
                    {
                        break;
                    }
                    width += pitch;
                    end += 1;
                }
                if end > start {
                    if first_fragment {
                        self.update_anchor(table);
                        first_fragment = false;
                    }
                    let right = self.current.cursor_x;
                    for (side, (lines, tag)) in cells.iter().enumerate() {
                        let offset = top + side as f32 * half;
                        self.current.items.push(TaggedDrawItem {
                            tag: SemanticTag::Artifact,
                            item: DrawItem::Rect {
                                rect: RectPt {
                                    x: right - width,
                                    y: self.current.content_y() + offset,
                                    w: width,
                                    h: half,
                                },
                                fill: None,
                                stroke: Some((PaintColor::Rgba(ColorRgba::BLACK), 0.5)),
                            },
                        });
                        self.current.cursor_x = right - PAD;
                        self.emit_vertical_lines_paginated(
                            &lines[start.min(lines.len())..end.min(lines.len())],
                            tag,
                            offset + PAD,
                        );
                    }
                    self.current.cursor_x = right - width;
                    self.current.has_content = true;
                    start = end;
                }
                if start < count {
                    self.start_new_page(self.current.page_name.clone(), false);
                }
            }
        }
        self.current.cursor_x -= 6.0;
        true
    }

    fn comparison_inline_content(&self, id: BoxId) -> bool {
        self.tree.get(id).children.iter().all(|&child| {
            let kind = &self.tree.get(child).kind;
            !matches!(
                kind,
                BoxKind::Replaced(_) | BoxKind::Footnote | BoxKind::Table
            ) && !kind.is_block_level()
                && self.comparison_inline_content(child)
        })
    }

    pub(super) fn layout_vertical_heading(&mut self, b: &LayoutBox, level: u8, top_indent_pt: f32) {
        self.current.island_x = None;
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
        let fs = match level {
            1 => 18.0_f32,
            2 => 14.0,
            3 => 12.0,
            _ => 10.5,
        };
        let item = VerticalInlineItem::Text {
            text: display_title.clone(),
            font_size_pt: fs,
            bold: true,
            mono: false,
            font_family: b.style.font_family.clone(),
            color: ColorRgba::BLACK,
            orientation: b.style.text_orientation,
            emphasis: None,
            href: None,
            footnote_call: None,
            underline: false,
            line_through: false,
            inline_bg: None,
            letter_spacing_pt: b.style.letter_spacing_pt,
        };
        let max_h = (self.current.vertical_inline_h() - top_indent_pt).max(24.0);
        let lh_mult = resolve_line_height_mult(b.style.line_height.as_deref(), fs, 1.65);
        let lines = layout_vertical_items_with_indent(
            &[item],
            max_h,
            b.style.line_break,
            b.style.hanging_punctuation,
            lh_mult,
            0.0,
            self.fonts,
        );
        let needed_w: f32 = lines.iter().map(|l| l.line_pitch_pt).sum();
        if self.current.has_content && needed_w + 12.0 > self.current.remaining_block_w() {
            let pn = self.current.page_name.clone();
            self.start_new_page(pn, false);
        }
        self.update_anchor(b);

        self.apply_string_set(b, Some(&plain_title));
        self.outlines.push(OutlineEntry {
            level,
            title: display_title,
            page_index: self.current.page_number - 1,
            y_pt: self.current.content_y() + top_indent_pt,
            html_id: b.html_id.clone(),
        });

        let tag = SemanticTag::Heading(level);
        self.emit_vertical_lines_paginated(&lines, &tag, top_indent_pt);
        self.current.cursor_x -= match level {
            1 => 12.0,
            2 => 8.0,
            _ => 6.0,
        };
    }

    pub(super) fn layout_vertical_paragraph(
        &mut self,
        b: &LayoutBox,
        tag: SemanticTag,
        bold: bool,
        top_indent_pt: f32,
    ) {
        let mut math_children = Vec::new();
        let mut only_math_or_ws = !b.children.is_empty();
        for &cid in &b.children {
            let child = self.tree.get(cid);
            match &child.kind {
                BoxKind::Replaced(kind @ ReplacedKind::MathMl { .. }) => {
                    math_children.push((child.clone(), kind.clone()));
                }
                BoxKind::Text(t) if t.trim().is_empty() => {}
                _ => {
                    only_math_or_ws = false;
                    break;
                }
            }
        }
        if only_math_or_ws && !math_children.is_empty() {
            for (child_box, kind) in &math_children {
                self.layout_horizontal_island_replaced(child_box, kind);
            }
            return;
        }

        self.current.island_x = None;
        let mut items = Vec::new();
        let ctx = VerticalStyleCtx {
            bold,
            font_family: b.style.font_family.clone(),
            ..Default::default()
        };
        self.collect_vertical_items(b.id, &mut items, &ctx);
        if items.is_empty() {
            return;
        }
        let fs = b.style.font_size_pt.clamp(6.0, 36.0);
        let available = (self.current.vertical_inline_h() - top_indent_pt).max(24.0);
        let margin = |value: &crate::css::values::LengthPercentage| {
            value
                .to_pt(fs, 12.0, Some(available))
                .unwrap_or(0.0)
                .max(0.0)
        };
        let start = margin(&b.style.margin.inline_start) + margin(&b.style.padding.inline_start);
        let eff_top_indent = top_indent_pt + start;
        let max_h = (available
            - start
            - margin(&b.style.margin.inline_end)
            - margin(&b.style.padding.inline_end))
        .max(24.0);
        let lh_mult = resolve_line_height_mult(b.style.line_height.as_deref(), fs, 1.75);
        let first_indent = b
            .style
            .text_indent
            .and_then(|l| l.to_pt(fs, 12.0, Some(max_h)))
            .unwrap_or(0.0)
            .max(-start);
        let lines = layout_vertical_items_with_options(
            &items,
            max_h,
            b.style.line_break,
            b.style.hanging_punctuation,
            lh_mult,
            VerticalLayoutOptions {
                first_line_indent_pt: first_indent,
                justify: matches!(b.style.text_align, TextAlign::Justify),
            },
            self.fonts,
        );
        if lines.is_empty() {
            return;
        }
        self.update_anchor(b);
        self.emit_vertical_lines_paginated(&lines, &tag, eff_top_indent);
        self.current.cursor_x -= 6.0;
    }

    fn collect_vertical_items(
        &mut self,
        box_id: BoxId,
        out: &mut Vec<VerticalInlineItem>,
        ctx: &VerticalStyleCtx,
    ) {
        let b = self.tree.get(box_id).clone();
        let tag = b.tag.as_deref().unwrap_or("");
        let cur_emph = b
            .style
            .text_emphasis
            .as_deref()
            .and_then(parse_emphasis_mark)
            .or(ctx.emphasis);
        let next_bold =
            ctx.bold || b.style.font_weight >= 600 || matches!(tag, "strong" | "b" | "th");
        let next_mono = ctx.mono
            || matches!(tag, "code" | "kbd" | "samp" | "pre")
            || b.style
                .font_family
                .as_deref()
                .is_some_and(|f| f.to_ascii_lowercase().contains("mono"));
        let next_href = if tag == "a" {
            b.dom_node
                .and_then(|nid| self.doc.dom.attr(nid, "href"))
                .map(str::to_owned)
                .or_else(|| ctx.href.clone())
        } else {
            ctx.href.clone()
        };
        let color = b
            .style
            .color
            .as_deref()
            .and_then(parse_css_color)
            .unwrap_or(ColorRgba::BLACK);
        let explicit_bg = if !matches!(b.kind, BoxKind::Block | BoxKind::AnonymousBlock) {
            b.style
                .background_color
                .as_deref()
                .and_then(parse_css_color)
        } else {
            None
        };
        let chip_bg = if tag == "mark" {
            Some(ColorRgba::rgb(255, 243, 163))
        } else if tag == "code" || tag == "kbd" {
            Some(ColorRgba::rgb(241, 243, 246))
        } else if tag == "ins" {
            Some(ColorRgba::rgb(230, 246, 230))
        } else {
            None
        };
        let next_inline_bg = match explicit_bg {
            Some(c) if c.a == 0 => None,
            Some(c) => Some(c),
            None => chip_bg.or(ctx.inline_bg),
        };
        let next_ctx = VerticalStyleCtx {
            bold: next_bold,
            mono: next_mono,
            font_family: b
                .style
                .font_family
                .clone()
                .or_else(|| ctx.font_family.clone()),
            emphasis: cur_emph,
            href: next_href.clone(),
            underline: ctx.underline
                || b.style.text_decoration_underline
                || matches!(tag, "u" | "ins"),
            line_through: ctx.line_through
                || b.style.text_decoration_line_through
                || matches!(tag, "del" | "s"),
            inline_bg: next_inline_bg,
            letter_spacing_pt: if b.style.letter_spacing_pt.abs() > 0.001 {
                b.style.letter_spacing_pt
            } else {
                ctx.letter_spacing_pt
            },
        };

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
                font_family: None,
                color: ColorRgba::rgb(60, 60, 120),
                orientation: b.style.text_orientation,
                emphasis: None,
                href: None,
                footnote_call: Some((seq, box_id)),
                underline: false,
                line_through: false,
                inline_bg: None,
                letter_spacing_pt: 0.0,
            });
            return;
        }
        if matches!(b.kind, BoxKind::LineBreak) {
            out.push(VerticalInlineItem::LineBreak);
            return;
        }
        if let BoxKind::Generated {
            pseudo,
            ref content,
        } = b.kind
        {
            if matches!(pseudo, PseudoElement::Before | PseudoElement::After)
                && let ContentValue::Items(ref items) = *content
            {
                let text = self.eval_content_items_text(&b, items, None);
                if !text.is_empty() {
                    out.push(VerticalInlineItem::Text {
                        text,
                        font_size_pt: b.style.font_size_pt.clamp(6.0, 36.0),
                        bold: next_ctx.bold,
                        mono: next_ctx.mono,
                        font_family: b
                            .style
                            .font_family
                            .clone()
                            .or_else(|| next_ctx.font_family.clone()),
                        color,
                        orientation: b.style.text_orientation,
                        emphasis: next_ctx.emphasis,
                        href: next_ctx.href.clone(),
                        footnote_call: None,
                        underline: next_ctx.underline,
                        line_through: next_ctx.line_through,
                        inline_bg: next_ctx.inline_bg,
                        letter_spacing_pt: next_ctx.letter_spacing_pt,
                    });
                }
            }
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
                    bold: next_ctx.bold,
                    mono: next_ctx.mono,
                    font_family: b
                        .style
                        .font_family
                        .clone()
                        .or_else(|| next_ctx.font_family.clone()),
                    color,
                    orientation: b.style.text_orientation,
                    emphasis: next_ctx.emphasis,
                    href: next_ctx.href.clone(),
                    footnote_call: None,
                    underline: next_ctx.underline,
                    line_through: next_ctx.line_through,
                    inline_bg: next_ctx.inline_bg,
                    letter_spacing_pt: next_ctx.letter_spacing_pt,
                });
            }
            return;
        }
        for &cid in &b.children {
            self.collect_vertical_items(cid, out, &next_ctx);
        }
    }

    pub(super) fn emit_vertical_lines_paginated(
        &mut self,
        lines: &[VerticalShapedLine],
        tag: &SemanticTag,
        top_indent_pt: f32,
    ) {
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
            let top_y = self.current.content_y() + top_indent_pt;
            for run in &line.runs {
                let rx = col_center_x + run.cross_offset_pt;
                let ry = top_y + run.inline_offset_pt;
                let fs = run.font_size_pt;
                if let Some(bg) = run.inline_bg
                    && run.advance_pt > 0.0
                {
                    self.current.items.push(TaggedDrawItem {
                        tag: SemanticTag::Artifact,
                        item: DrawItem::Rect {
                            rect: RectPt {
                                x: col_center_x - fs * 0.54,
                                y: ry - 0.8,
                                w: fs * 1.08,
                                h: run.advance_pt + 1.6,
                            },
                            fill: Some(PaintColor::Rgba(bg)),
                            stroke: None,
                        },
                    });
                }
                self.current.items.push(TaggedDrawItem {
                    tag: tag.clone(),
                    item: DrawItem::TextRun {
                        x: rx,
                        baseline_y: ry,
                        font_id: run.font_id,
                        font_size_pt: fs,
                        color: PaintColor::Rgba(run.color),
                        text: run.text.clone(),
                        glyphs: run.glyphs.clone(),
                        advance_pt: run.advance_pt,
                        rotation_deg: run.rotation_deg,
                        href: run.href.clone(),
                    },
                });
                if run.advance_pt > 0.0 {
                    let stroke_w = (fs * 0.065).clamp(0.45, 1.2);
                    if run.underline {
                        // Right-side vertical line (傍線) in vertical-rl.
                        let lx = col_center_x + fs * 0.56;
                        self.current.items.push(TaggedDrawItem {
                            tag: SemanticTag::Artifact,
                            item: DrawItem::Line {
                                x1: lx,
                                y1: ry,
                                x2: lx,
                                y2: ry + run.advance_pt,
                                color: PaintColor::Rgba(run.color),
                                width_pt: stroke_w,
                            },
                        });
                    }
                    if run.line_through {
                        self.current.items.push(TaggedDrawItem {
                            tag: SemanticTag::Artifact,
                            item: DrawItem::Line {
                                x1: col_center_x,
                                y1: ry,
                                x2: col_center_x,
                                y2: ry + run.advance_pt,
                                color: PaintColor::Rgba(run.color),
                                width_pt: stroke_w,
                            },
                        });
                    }
                }
            }
            self.current.cursor_x -= line.line_pitch_pt;
            self.current.has_content = true;
        }
    }

    pub(super) fn ensure_horizontal_island_band(&mut self) -> (f32, f32) {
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

    pub(super) fn layout_horizontal_island(&mut self, b: &LayoutBox) {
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
            let pad = 4.0_f32;
            let col_widths =
                self.compute_table_column_widths(total_cols, band_w, pad, &[&raw_hdr, &raw_body]);
            let hdr_sec = self.measure_table_section(hdr_rows.len(), raw_hdr, &col_widths, pad);
            let body_sec = self.measure_table_section(body_rows.len(), raw_body, &col_widths, pad);
            let est_h: f32 =
                hdr_sec.row_heights.iter().sum::<f32>() + body_sec.row_heights.iter().sum::<f32>();
            if cur_y + est_h > max_y && cur_y > self.current.content_y() + 1.0 {
                self.current.island_x = None;
                let (nbx, _nbw) = self.ensure_horizontal_island_band();
                cur_y = self.current.island_y;
                let saved_y = self.current.cursor_y;
                self.current.cursor_y = cur_y;
                self.emit_table_band(&hdr_sec, 0..hdr_sec.row_count, nbx, &col_widths, pad);
                self.emit_table_band(&body_sec, 0..body_sec.row_count, nbx, &col_widths, pad);
                self.current.island_y = self.current.cursor_y + 10.0;
                self.current.cursor_y = saved_y;
                return;
            }
            let saved_y = self.current.cursor_y;
            self.current.cursor_y = cur_y;
            if !hdr_sec.cells.is_empty() {
                self.emit_table_band(&hdr_sec, 0..hdr_sec.row_count, band_x, &col_widths, pad);
            }
            if !body_sec.cells.is_empty() {
                self.emit_table_band(&body_sec, 0..body_sec.row_count, band_x, &col_widths, pad);
            }
            self.current.island_y = self.current.cursor_y + 10.0;
            self.current.cursor_y = saved_y;
            return;
        }

        if tag == "pre" {
            let spans = self.collect_pre_spans(b);
            if spans.is_empty() || spans.iter().all(|s| s.text.is_empty()) {
                return;
            }
            let pad = 6.0_f32;
            let code_fs = spans.first().map_or(8.5, |s| s.font_size_pt);
            let lh_mult = resolve_line_height_mult(b.style.line_height.as_deref(), code_fs, 1.35);
            let lines = layout_inline_spans(
                &spans,
                (band_w - pad * 2.0).max(32.0),
                TextAlign::Left,
                Some(lh_mult),
                self.fonts,
            );
            let box_h = lines.iter().map(|l| l.line_height_pt).sum::<f32>() + pad * 2.0;
            let fill = b
                .style
                .background_color
                .as_deref()
                .and_then(crate::inline::parse_css_paint_color)
                .unwrap_or_else(|| PaintColor::rgb(245, 247, 250));
            let stroke_color = b
                .style
                .border_color
                .as_deref()
                .and_then(crate::inline::parse_css_paint_color)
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
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: make_rect_item(
                    RectPt {
                        x: band_x,
                        y: cur_y,
                        w: band_w,
                        h: box_h,
                    },
                    radius,
                    Some(fill),
                    Some((stroke_color, stroke_w)),
                ),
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

    pub(super) fn layout_horizontal_island_replaced(&mut self, b: &LayoutBox, kind: &ReplacedKind) {
        let (band_x, band_w) = self.ensure_horizontal_island_band();
        let cur_y = self.current.island_y;
        match kind {
            ReplacedKind::Svg { xml } => {
                let bytes = xml.as_bytes();
                let (iw, ih) = measure_svg_intrinsic_size(bytes, &self.usvg_fontdb, (180.0, 60.0));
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
                    let (iw, ih) =
                        measure_svg_intrinsic_size(&bytes, &self.usvg_fontdb, (180.0, 60.0));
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
                if let Some(math_node) = b
                    .dom_node
                    .and_then(|nid| parse_mathml_dom(&self.doc.dom, nid))
                    .or_else(|| parse_mathml_xml(xml))
                {
                    let display_style = b
                        .dom_node
                        .map(|nid| is_block_math_dom(&self.doc.dom, nid))
                        .unwrap_or_else(|| is_block_math_xml(xml))
                        || !xml.to_ascii_lowercase().contains("display=\"inline\"");
                    let env = MathEnv {
                        base_font_size_pt: b.style.font_size_pt.clamp(8.5, 22.0),
                        display_style,
                        script_level: 0,
                        cramped: false,
                        color: PaintColor::BLACK,
                        font_family: b.style.font_family.clone(),
                        variant: None,
                        background: None,
                    };
                    let mut math = layout_math(&math_node, &env, self.fonts);
                    if math.width_pt > band_w && band_w > 16.0 {
                        math.scale(band_w / math.width_pt);
                    }
                    let draw_x = band_x + ((band_w - math.width_pt) * 0.5).max(0.0);
                    let baseline_y = cur_y + math.ascent_pt + 2.0;
                    emit_math_box(
                        &mut self.current.items,
                        &math,
                        draw_x,
                        baseline_y,
                        &SemanticTag::Paragraph,
                        None,
                    );
                    self.current.island_y = cur_y + math.ascent_pt + math.descent_pt + 10.0;
                    self.current.has_content = true;
                }
            }
        }
    }
}

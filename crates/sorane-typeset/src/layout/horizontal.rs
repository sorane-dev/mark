// SPDX-License-Identifier: MIT OR Apache-2.0

//! Horizontal inline collection, heading/paragraph/code/list/chrome/replaced layout, and footnotes.

use base64::Engine as _;

use crate::{
    box_tree::{BoxId, BoxKind, LayoutBox, ReplacedKind},
    css::{
        selector::PseudoElement,
        values::{ContentItem, ContentValue, LengthPercentage},
    },
    inline::{
        ColorRgba, InlineLayoutOptions, InlineSpan, PaintColor, ShapedLine, layout_inline_spans,
        layout_inline_spans_with_options, parse_css_paint_color,
    },
    math::{
        MathEnv, is_block_math_dom, is_block_math_xml, layout_math, parse_mathml_dom,
        parse_mathml_xml,
    },
    style::{BoxDecorationBreak, BreakInside, ComputedStyle, FootnotePolicy, TextAlign},
};

use super::{
    Paginator,
    types::{
        ActiveContainerAxis, ContainerChromeSpec, DrawItem, ImageFormat, OutlineEntry,
        PreparedFootnote, RectPt, SemanticTag, TaggedDrawItem, collect_plain_text,
        detect_raster_dimensions, emit_math_box, make_rect_item, measure_svg_intrinsic_size,
        push_decorated_run, resolve_horizontal_box_bounds, resolve_line_height_mult,
        resolve_target_id,
    },
};

#[derive(Clone, Default)]
struct InlineStyleCtx {
    bold: bool,
    italic: bool,
    mono: bool,
    font_family: Option<String>,
    in_pre: bool,
    href: Option<String>,
    superscript: bool,
    subscript: bool,
    underline: bool,
    line_through: bool,
    inline_bg: Option<PaintColor>,
    inline_border: Option<PaintColor>,
    letter_spacing_pt: f32,
}

impl Paginator<'_> {
    pub(super) fn collect_inline_spans(
        &mut self,
        box_id: BoxId,
        out: &mut Vec<InlineSpan>,
        bold: bool,
        mono: bool,
        href: Option<String>,
        superscript: bool,
    ) {
        let ctx = InlineStyleCtx {
            bold,
            mono,
            href,
            superscript,
            ..Default::default()
        };
        self.collect_inline_spans_styled(box_id, out, &ctx);
    }

    fn collect_inline_spans_styled(
        &mut self,
        box_id: BoxId,
        out: &mut Vec<InlineSpan>,
        ctx: &InlineStyleCtx,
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
                italic: false,
                mono: false,
                font_family: None,
                color: ColorRgba::rgb(60, 60, 120),
                paint: None,
                href: None,
                preserve_whitespace: false,
                superscript: true,
                subscript: false,
                underline: false,
                line_through: false,
                inline_bg: None,
                inline_border: None,
                letter_spacing_pt: 0.0,
                footnote_call: Some((seq, box_id)),
                leader_pattern: None,
                inline_math: None,
            });
            return;
        }
        if matches!(b.kind, BoxKind::LineBreak) {
            out.push(InlineSpan {
                text: "\n".to_owned(),
                font_size_pt: b.style.font_size_pt,
                bold: ctx.bold,
                italic: ctx.italic,
                mono: ctx.mono,
                font_family: ctx.font_family.clone(),
                color: ColorRgba::BLACK,
                paint: None,
                href: ctx.href.clone(),
                preserve_whitespace: true,
                superscript: ctx.superscript,
                subscript: ctx.subscript,
                underline: false,
                line_through: false,
                inline_bg: None,
                inline_border: None,
                letter_spacing_pt: 0.0,
                footnote_call: None,
                leader_pattern: None,
                inline_math: None,
            });
            return;
        }
        if let BoxKind::Replaced(ReplacedKind::MathMl { ref xml }) = b.kind {
            if let Some(math_node) = b
                .dom_node
                .and_then(|nid| parse_mathml_dom(&self.doc.dom, nid))
                .or_else(|| parse_mathml_xml(xml))
            {
                let paint = b
                    .style
                    .color
                    .as_deref()
                    .and_then(parse_css_paint_color)
                    .unwrap_or(PaintColor::BLACK);
                let color = paint.to_rgba_fallback();
                out.push(InlineSpan {
                    text: String::new(),
                    font_size_pt: b.style.font_size_pt.clamp(6.5, 24.0),
                    bold: ctx.bold,
                    italic: ctx.italic,
                    mono: false,
                    font_family: b
                        .style
                        .font_family
                        .clone()
                        .or_else(|| ctx.font_family.clone()),
                    color,
                    paint: Some(paint),
                    href: ctx.href.clone(),
                    preserve_whitespace: false,
                    superscript: ctx.superscript,
                    subscript: ctx.subscript,
                    underline: false,
                    line_through: false,
                    inline_bg: ctx.inline_bg.clone(),
                    inline_border: ctx.inline_border.clone(),
                    letter_spacing_pt: 0.0,
                    footnote_call: None,
                    leader_pattern: None,
                    inline_math: Some(math_node),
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
                self.collect_generated_spans(
                    &b,
                    content,
                    out,
                    ctx.bold,
                    ctx.mono,
                    ctx.href.clone(),
                    ctx.superscript,
                );
            }
            return;
        }
        if let BoxKind::Text(ref t) = b.kind {
            let default_paint = if ctx.in_pre {
                PaintColor::rgb(30, 35, 45)
            } else {
                PaintColor::BLACK
            };
            let paint = b
                .style
                .color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or(default_paint);
            let color = paint.to_rgba_fallback();
            let preserve = ctx.in_pre || matches!(b.style.white_space.as_str(), "pre" | "pre-wrap");
            let text = if ctx.in_pre && t.contains('\t') {
                t.replace('\t', "    ")
            } else {
                t.clone()
            };
            let font_size_pt = if ctx.in_pre {
                if b.style.font_size_pt >= 10.5 {
                    8.5
                } else {
                    b.style.font_size_pt.clamp(6.5, 24.0)
                }
            } else {
                b.style.font_size_pt.clamp(6.0, 48.0)
            };
            out.push(InlineSpan {
                text,
                font_size_pt,
                bold: ctx.bold,
                italic: ctx.italic,
                mono: ctx.mono,
                font_family: b
                    .style
                    .font_family
                    .clone()
                    .or_else(|| ctx.font_family.clone()),
                color,
                paint: Some(paint),
                href: ctx.href.clone(),
                preserve_whitespace: preserve,
                superscript: ctx.superscript,
                subscript: ctx.subscript,
                underline: ctx.underline,
                line_through: ctx.line_through,
                inline_bg: ctx.inline_bg.clone(),
                inline_border: ctx.inline_border.clone(),
                letter_spacing_pt: ctx.letter_spacing_pt,
                footnote_call: None,
                leader_pattern: None,
                inline_math: None,
            });
            return;
        }

        let tag = b.tag.as_deref().unwrap_or("");
        let next_in_pre = ctx.in_pre || tag == "pre";
        let (chip_bg, chip_border) = if !next_in_pre && tag == "code" {
            (
                Some(PaintColor::rgb(241, 243, 246)),
                Some(PaintColor::rgb(212, 218, 226)),
            )
        } else if tag == "kbd" {
            (
                Some(PaintColor::rgb(245, 246, 248)),
                Some(PaintColor::rgb(175, 182, 194)),
            )
        } else {
            (None, None)
        };
        let explicit_bg = if !matches!(b.kind, BoxKind::Block | BoxKind::AnonymousBlock) {
            b.style
                .background_color
                .as_deref()
                .and_then(parse_css_paint_color)
        } else {
            None
        };
        let next_inline_bg = match explicit_bg {
            Some(c) if c.alpha() == 0 => None,
            Some(c) => Some(c),
            None => chip_bg.or_else(|| ctx.inline_bg.clone()),
        };
        let explicit_border = if !matches!(b.kind, BoxKind::Block | BoxKind::AnonymousBlock)
            && b.style.border_width.block_start > 0.0
        {
            b.style
                .border_color
                .as_deref()
                .and_then(parse_css_paint_color)
                .filter(|c| c.alpha() > 0)
        } else {
            None
        };

        let next_ctx = InlineStyleCtx {
            bold: ctx.bold || b.style.font_weight >= 600 || matches!(tag, "strong" | "b" | "th"),
            italic: ctx.italic
                || matches!(b.style.font_style.as_str(), "italic" | "oblique")
                || matches!(tag, "em" | "i"),
            mono: ctx.mono
                || matches!(tag, "code" | "kbd" | "samp" | "pre")
                || b.style
                    .font_family
                    .as_deref()
                    .is_some_and(|f| f.to_ascii_lowercase().contains("mono")),
            font_family: b
                .style
                .font_family
                .clone()
                .or_else(|| ctx.font_family.clone()),
            in_pre: next_in_pre,
            href: if tag == "a" {
                b.dom_node
                    .and_then(|nid| self.doc.dom.attr(nid, "href"))
                    .map(str::to_owned)
                    .or_else(|| ctx.href.clone())
            } else {
                ctx.href.clone()
            },
            superscript: ctx.superscript || tag == "sup",
            subscript: ctx.subscript || tag == "sub",
            underline: ctx.underline
                || b.style.text_decoration_underline
                || matches!(tag, "u" | "ins"),
            line_through: ctx.line_through
                || b.style.text_decoration_line_through
                || matches!(tag, "del" | "s"),
            inline_bg: next_inline_bg,
            inline_border: explicit_border
                .or(chip_border)
                .or_else(|| ctx.inline_border.clone()),
            letter_spacing_pt: if b.style.letter_spacing_pt.abs() > 0.001 {
                b.style.letter_spacing_pt
            } else {
                ctx.letter_spacing_pt
            },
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
                    bold: next_ctx.bold,
                    italic: next_ctx.italic,
                    mono: next_ctx.mono,
                    font_family: next_ctx.font_family.clone(),
                    color: ColorRgba::BLACK,
                    paint: None,
                    href: next_ctx.href.clone(),
                    preserve_whitespace: false,
                    superscript: next_ctx.superscript,
                    subscript: next_ctx.subscript,
                    underline: next_ctx.underline,
                    line_through: next_ctx.line_through,
                    inline_bg: next_ctx.inline_bg.clone(),
                    inline_border: next_ctx.inline_border.clone(),
                    letter_spacing_pt: next_ctx.letter_spacing_pt,
                    footnote_call: None,
                    leader_pattern: None,
                    inline_math: None,
                });
            }
            if !rt_text.is_empty() {
                out.push(InlineSpan {
                    text: format!("({rt_text})"),
                    font_size_pt: (b.style.font_size_pt * 0.6).max(6.0),
                    bold: false,
                    italic: false,
                    mono: false,
                    font_family: next_ctx.font_family.clone(),
                    color: ColorRgba::rgb(90, 90, 90),
                    paint: None,
                    href: next_ctx.href,
                    preserve_whitespace: false,
                    superscript: next_ctx.superscript,
                    subscript: next_ctx.subscript,
                    underline: false,
                    line_through: false,
                    inline_bg: None,
                    inline_border: None,
                    letter_spacing_pt: 0.0,
                    footnote_call: None,
                    leader_pattern: None,
                    inline_math: None,
                });
            }
            return;
        }
        for &cid in &b.children {
            self.collect_inline_spans_styled(cid, out, &next_ctx);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn collect_generated_spans(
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
                            italic: false,
                            mono: gen_mono,
                            font_family: b.style.font_family.clone(),
                            color,
                            paint: Some(paint.clone()),
                            href: href.clone(),
                            preserve_whitespace: false,
                            superscript,
                            subscript: false,
                            underline: false,
                            line_through: false,
                            inline_bg: None,
                            inline_border: None,
                            letter_spacing_pt: 0.0,
                            footnote_call: None,
                            leader_pattern: None,
                            inline_math: None,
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
                            italic: false,
                            mono: gen_mono,
                            font_family: b.style.font_family.clone(),
                            color,
                            paint: Some(paint.clone()),
                            href: href.clone(),
                            preserve_whitespace: false,
                            superscript,
                            subscript: false,
                            underline: false,
                            line_through: false,
                            inline_bg: None,
                            inline_border: None,
                            letter_spacing_pt: 0.0,
                            footnote_call: None,
                            leader_pattern: None,
                            inline_math: None,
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
                        italic: false,
                        mono: false,
                        font_family: b.style.font_family.clone(),
                        color: leader_paint.to_rgba_fallback(),
                        paint: Some(leader_paint),
                        href: None,
                        preserve_whitespace: false,
                        superscript: false,
                        subscript: false,
                        underline: false,
                        line_through: false,
                        inline_bg: None,
                        inline_border: None,
                        letter_spacing_pt: 0.0,
                        footnote_call: None,
                        leader_pattern: Some(pattern.clone()),
                        inline_math: None,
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
                            italic: false,
                            mono: false,
                            font_family: b.style.font_family.clone(),
                            color,
                            paint: Some(paint.clone()),
                            href: href.clone(),
                            preserve_whitespace: false,
                            superscript,
                            subscript: false,
                            underline: false,
                            line_through: false,
                            inline_bg: None,
                            inline_border: None,
                            letter_spacing_pt: 0.0,
                            footnote_call: None,
                            leader_pattern: None,
                            inline_math: None,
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
                            italic: false,
                            mono: false,
                            font_family: b.style.font_family.clone(),
                            color,
                            paint: Some(paint.clone()),
                            href: href.clone(),
                            preserve_whitespace: false,
                            superscript,
                            subscript: false,
                            underline: false,
                            line_through: false,
                            inline_bg: None,
                            inline_border: None,
                            letter_spacing_pt: 0.0,
                            footnote_call: None,
                            leader_pattern: None,
                            inline_math: None,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn find_footnote_pseudo_text(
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

    pub(super) fn prepare_footnote(
        &mut self,
        seq: usize,
        box_id: BoxId,
        max_w: f32,
    ) -> PreparedFootnote {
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
                    italic: false,
                    mono: false,
                    font_family: None,
                    color: ColorRgba::BLACK,
                    paint: None,
                    href: None,
                    preserve_whitespace: true,
                    superscript: false,
                    subscript: false,
                    underline: false,
                    line_through: false,
                    inline_bg: None,
                    inline_border: None,
                    letter_spacing_pt: 0.0,
                    footnote_call: None,
                    leader_pattern: None,
                    inline_math: None,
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
        let mut span = InlineSpan::plain_paint(plain_title.clone(), font_size, true, false, paint);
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
        let line_height_mult = resolve_line_height_mult(b.style.line_height.as_deref(), fs, 1.45);
        let first_line_indent_pt = b
            .style
            .text_indent
            .and_then(|l| l.to_pt(fs, 12.0, Some(max_w)))
            .unwrap_or(0.0);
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
            self.layout_box(nested, body_indent);
        }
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

    pub(super) fn layout_replaced(&mut self, b: &LayoutBox, kind: &ReplacedKind, indent_pt: f32) {
        let max_w = (self.effective_content_w() - indent_pt).max(32.0);
        let max_h = (self.current.content_h() * 0.6).max(32.0);

        match kind {
            ReplacedKind::Svg { xml } => {
                self.place_svg_bytes(xml.as_bytes(), "", &b.style, max_w, max_h, indent_pt);
            }
            ReplacedKind::Image { src, alt } => {
                if let Some(b64) = src.strip_prefix("data:image/svg+xml;base64,") {
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                    {
                        self.place_svg_bytes(&bytes, alt, &b.style, max_w, max_h, indent_pt);
                    }
                } else if let Some(b64) = src.strip_prefix("data:image/png;base64,") {
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                    {
                        self.place_raster_bytes(
                            bytes,
                            ImageFormat::Png,
                            alt,
                            &b.style,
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
                    self.place_raster_bytes(
                        bytes,
                        ImageFormat::Jpeg,
                        alt,
                        &b.style,
                        max_w,
                        max_h,
                        indent_pt,
                    );
                }
            }
            ReplacedKind::MathMl { xml } => {
                self.layout_display_math(b, xml, indent_pt);
            }
        }
    }

    pub(super) fn layout_display_math(&mut self, b: &LayoutBox, xml: &str, indent_pt: f32) {
        let Some(math_node) = b
            .dom_node
            .and_then(|nid| parse_mathml_dom(&self.doc.dom, nid))
            .or_else(|| parse_mathml_xml(xml))
        else {
            return;
        };
        let is_inline_attr = xml.to_ascii_lowercase().contains("display=\"inline\"");
        let display_style = b
            .dom_node
            .map(|nid| is_block_math_dom(&self.doc.dom, nid))
            .unwrap_or_else(|| is_block_math_xml(xml))
            || !is_inline_attr;
        let fs = b.style.font_size_pt.clamp(8.5, 24.0);
        let paint = b
            .style
            .color
            .as_deref()
            .and_then(parse_css_paint_color)
            .unwrap_or(PaintColor::BLACK);
        let env = MathEnv {
            base_font_size_pt: fs,
            display_style,
            script_level: 0,
            cramped: false,
            color: paint,
            font_family: b.style.font_family.clone(),
            variant: None,
            background: None,
        };
        let mut math = layout_math(&math_node, &env, self.fonts);
        if math.width_pt <= 0.0 && math.primitives.is_empty() {
            return;
        }

        let avail_w = (self.effective_content_w() - indent_pt).max(48.0);
        let (box_x, box_w) =
            resolve_horizontal_box_bounds(&b.style, self.current.content_x() + indent_pt, avail_w);
        let pad_l = b
            .style
            .padding
            .inline_start
            .to_pt(fs, 12.0, Some(box_w))
            .unwrap_or(0.0)
            .max(0.0);
        let pad_r = b
            .style
            .padding
            .inline_end
            .to_pt(fs, 12.0, Some(box_w))
            .unwrap_or(0.0)
            .max(0.0);
        let pad_v = b
            .style
            .padding
            .block_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(6.0)
            .max(4.0);
        let pad_b = b
            .style
            .padding
            .block_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(pad_v)
            .max(4.0);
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

        let inner_w = (box_w - pad_l - pad_r).max(24.0);
        if math.width_pt > inner_w {
            math.scale(inner_w / math.width_pt);
        }

        let box_h = math.ascent_pt + math.descent_pt + pad_v + pad_b;
        if mt > 0.0 && self.current.has_content {
            self.current.cursor_y += mt;
        }
        if box_h > self.current.remaining_h() && self.current.has_content {
            self.advance_column_or_page();
        }
        self.update_anchor(b);

        let bg_fill = b
            .style
            .background_color
            .as_deref()
            .and_then(parse_css_paint_color)
            .filter(|c| c.alpha() > 0);
        let border_w = b
            .style
            .border_width
            .block_start
            .max(b.style.border_width.block_end)
            .max(b.style.border_width.inline_start)
            .max(b.style.border_width.inline_end);
        let stroke = if border_w > 0.0 {
            let bc = b
                .style
                .border_color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or_else(|| PaintColor::rgb(203, 213, 225));
            Some((bc, border_w))
        } else {
            None
        };
        let box_y = self.current.cursor_y;
        if bg_fill.is_some() || stroke.is_some() {
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: make_rect_item(
                    RectPt {
                        x: box_x,
                        y: box_y,
                        w: box_w,
                        h: box_h,
                    },
                    b.style.border_radius_pt,
                    bg_fill,
                    stroke,
                ),
            });
        }

        let draw_x = match b.style.text_align {
            TextAlign::Left | TextAlign::Start if b.style.inline_size != LengthPercentage::Auto => {
                box_x + pad_l
            }
            TextAlign::Left => box_x + pad_l,
            TextAlign::Right | TextAlign::End => box_x + pad_l + (inner_w - math.width_pt).max(0.0),
            _ => box_x + pad_l + ((inner_w - math.width_pt) * 0.5).max(0.0),
        };
        let baseline_y = box_y + pad_v + math.ascent_pt;
        emit_math_box(
            &mut self.current.items,
            &math,
            draw_x,
            baseline_y,
            &SemanticTag::Paragraph,
            None,
        );
        self.current.cursor_y += box_h + if mb > 0.0 { mb } else { 4.0 };
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    fn compute_replaced_layout(
        style: &ComputedStyle,
        iw: f32,
        ih: f32,
        avail_w: f32,
        avail_h: f32,
    ) -> (f32, f32, f32, f32, f32) {
        let fs = style.font_size_pt.clamp(6.0, 48.0);
        let safe_iw = iw.max(1.0);
        let safe_ih = ih.max(1.0);
        let aspect = safe_iw / safe_ih;

        let ml_auto = matches!(style.margin.inline_start, LengthPercentage::Auto);
        let mr_auto = matches!(style.margin.inline_end, LengthPercentage::Auto);
        let ml_pt = style
            .margin
            .inline_start
            .to_pt(fs, 12.0, Some(avail_w))
            .unwrap_or(0.0)
            .max(0.0);
        let mr_pt = style
            .margin
            .inline_end
            .to_pt(fs, 12.0, Some(avail_w))
            .unwrap_or(0.0)
            .max(0.0);
        let mt = style
            .margin
            .block_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);
        let mb = style
            .margin
            .block_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);

        let eff_max_w = style
            .max_inline_size
            .and_then(|lp| lp.to_pt(fs, 12.0, Some(avail_w)))
            .map_or(avail_w, |m| m.min(avail_w))
            .max(1.0);
        let eff_max_h = style
            .max_block_size
            .and_then(|lp| lp.to_pt(fs, 12.0, Some(avail_h)))
            .map_or(avail_h, |m| m.min(avail_h))
            .max(1.0);

        let exp_w = style.inline_size.to_pt(fs, 12.0, Some(avail_w));
        let exp_h = style.block_size.to_pt(fs, 12.0, Some(avail_h));

        let (mut w, mut h) = match (exp_w, exp_h) {
            (Some(ew), Some(eh)) => (ew.max(1.0), eh.max(1.0)),
            (Some(ew), None) => (ew.max(1.0), (ew / aspect).max(1.0)),
            (None, Some(eh)) => ((eh * aspect).max(1.0), eh.max(1.0)),
            (None, None) => {
                let scale = (eff_max_w / safe_iw).min(eff_max_h / safe_ih).min(1.0);
                ((safe_iw * scale).max(1.0), (safe_ih * scale).max(1.0))
            }
        };

        // Clamp into max bounds while keeping aspect ratio.
        let clamp_scale = (eff_max_w / w).min(eff_max_h / h).min(1.0);
        w = (w * clamp_scale).max(1.0);
        h = (h * clamp_scale).max(1.0);

        let x_offset = if ml_auto && mr_auto {
            ((avail_w - w) * 0.5).max(0.0)
        } else if ml_auto {
            (avail_w - w - mr_pt).max(0.0)
        } else if ml_pt > 0.0 || mr_pt > 0.0 {
            ml_pt
        } else {
            ((avail_w - w) * 0.5).max(0.0)
        };
        (x_offset, w, h, mt, mb)
    }

    pub(super) fn place_svg_bytes(
        &mut self,
        bytes: &[u8],
        alt: &str,
        style: &ComputedStyle,
        max_w: f32,
        max_h: f32,
        indent_pt: f32,
    ) {
        let (iw, ih) = measure_svg_intrinsic_size(bytes, &self.usvg_fontdb, (240.0, 120.0));
        let (x_off, w, h, mt, mb) = Self::compute_replaced_layout(style, iw, ih, max_w, max_h);

        if mt > 0.0 && self.current.has_content {
            self.current.cursor_y += mt;
        }
        if h > self.current.remaining_h() && self.current.has_content {
            self.advance_column_or_page();
        }
        let x = self.current.content_x() + indent_pt + x_off;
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
        self.current.cursor_y += h + if mb > 0.0 { mb } else { 6.0 };
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn place_raster_bytes(
        &mut self,
        data: Vec<u8>,
        format: ImageFormat,
        alt: &str,
        style: &ComputedStyle,
        max_w: f32,
        max_h: f32,
        indent_pt: f32,
    ) {
        let (iw, ih) = if let Some((pw, ph)) = detect_raster_dimensions(&data, format) {
            ((pw as f32) * 0.75, (ph as f32) * 0.75)
        } else {
            let iw = max_w.min(320.0);
            (iw, (iw * 0.6).min(max_h))
        };
        let (x_off, w, h, mt, mb) = Self::compute_replaced_layout(style, iw, ih, max_w, max_h);
        if mt > 0.0 && self.current.has_content {
            self.current.cursor_y += mt;
        }
        if h > self.current.remaining_h() && self.current.has_content {
            self.advance_column_or_page();
        }
        let x = self.current.content_x() + indent_pt + x_off;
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
        self.current.cursor_y += h + if mb > 0.0 { mb } else { 6.0 };
        self.current.has_content = true;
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

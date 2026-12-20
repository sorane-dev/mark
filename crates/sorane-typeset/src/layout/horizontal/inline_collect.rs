// SPDX-License-Identifier: MIT OR Apache-2.0

//! Horizontal inline span collection, generated pseudo-element content, and footnote preparation.

use crate::{
    box_tree::{BoxId, BoxKind, LayoutBox, ReplacedKind},
    css::{
        selector::PseudoElement,
        values::{ContentItem, ContentValue},
    },
    inline::{
        ColorRgba, InlineRuby, InlineSpan, PaintColor, layout_inline_spans, parse_css_paint_color,
    },
    math::{parse_mathml_dom, parse_mathml_xml},
    style::TextAlign,
};

use crate::layout::{
    Paginator,
    types::{PreparedFootnote, collect_plain_text, resolve_target_id},
};

#[derive(Clone, Default)]
pub(super) struct InlineStyleCtx {
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) mono: bool,
    pub(super) font_family: Option<String>,
    pub(super) in_pre: bool,
    pub(super) href: Option<String>,
    pub(super) superscript: bool,
    pub(super) subscript: bool,
    pub(super) underline: bool,
    pub(super) line_through: bool,
    pub(super) inline_bg: Option<PaintColor>,
    pub(super) inline_border: Option<PaintColor>,
    pub(super) letter_spacing_pt: f32,
}

impl Paginator<'_> {
    pub(in crate::layout) fn collect_inline_spans(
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

    pub(in crate::layout) fn collect_running_element_spans(
        &mut self,
        b: &LayoutBox,
        out: &mut Vec<InlineSpan>,
    ) {
        let ctx = InlineStyleCtx {
            bold: b.style.font_weight >= 600,
            italic: matches!(b.style.font_style.as_str(), "italic" | "oblique"),
            mono: b
                .style
                .font_family
                .as_deref()
                .is_some_and(|f| f.to_ascii_lowercase().contains("mono")),
            font_family: b.style.font_family.clone(),
            underline: b.style.text_decoration_underline,
            line_through: b.style.text_decoration_line_through,
            letter_spacing_pt: b.style.letter_spacing_pt,
            ..Default::default()
        };
        for &cid in &b.children {
            self.collect_inline_spans_styled(cid, out, &ctx);
        }
    }

    pub(super) fn collect_inline_spans_styled(
        &mut self,
        box_id: BoxId,
        out: &mut Vec<InlineSpan>,
        ctx: &InlineStyleCtx,
    ) {
        let b = self.tree.get(box_id).clone();
        if b.html_id.is_some() {
            self.record_anchor(&b);
        }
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
                inline_ruby: None,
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
                inline_ruby: None,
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
                    inline_ruby: None,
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
                inline_ruby: None,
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
            let base_paint = b
                .style
                .color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or(PaintColor::BLACK);
            let base_color = base_paint.to_rgba_fallback();

            // Support both interleaved (`rb rt rb rt`) and grouped (`rb rb rt rt`) structures.
            let mut bases: Vec<String> = Vec::new();
            let mut rts: Vec<(String, PaintColor)> = Vec::new();
            let mut pairs: Vec<(String, Option<(String, PaintColor)>)> = Vec::new();
            let mut saw_rt_after_base = false;

            let flush_pairs =
                |bases: &mut Vec<String>,
                 rts: &mut Vec<(String, PaintColor)>,
                 pairs: &mut Vec<(String, Option<(String, PaintColor)>)>| {
                    if bases.is_empty() {
                        if !rts.is_empty() {
                            let joined_rt: String = rts.iter().map(|(t, _)| t.as_str()).collect();
                            let rt_paint = rts[0].1.clone();
                            rts.clear();
                            pairs.push((String::new(), Some((joined_rt, rt_paint))));
                        }
                        return;
                    }
                    if bases.len() == rts.len() {
                        for (bt, rt) in bases.drain(..).zip(rts.drain(..)) {
                            pairs.push((bt, Some(rt)));
                        }
                    } else if rts.is_empty() {
                        for bt in bases.drain(..) {
                            pairs.push((bt, None));
                        }
                    } else {
                        let joined_base: String = bases.drain(..).collect();
                        let joined_rt: String = rts.iter().map(|(t, _)| t.as_str()).collect();
                        let rt_paint = rts[0].1.clone();
                        rts.clear();
                        pairs.push((joined_base, Some((joined_rt, rt_paint))));
                    }
                };

            for &cid in &b.children {
                let child = self.tree.get(cid);
                match child.kind {
                    BoxKind::RubyText => {
                        let txt = collect_plain_text(self.tree, cid);
                        let rt_paint = child
                            .style
                            .color
                            .as_deref()
                            .and_then(parse_css_paint_color)
                            .unwrap_or_else(|| base_paint.clone());
                        rts.push((txt, rt_paint));
                        if !bases.is_empty() {
                            saw_rt_after_base = true;
                        }
                    }
                    _ => {
                        if saw_rt_after_base {
                            flush_pairs(&mut bases, &mut rts, &mut pairs);
                            saw_rt_after_base = false;
                        }
                        let txt = collect_plain_text(self.tree, cid);
                        if !txt.is_empty() {
                            bases.push(txt);
                        }
                    }
                }
            }
            flush_pairs(&mut bases, &mut rts, &mut pairs);

            for (base_text, rt_opt) in pairs {
                let rt_opt = rt_opt.filter(|(t, _)| !t.is_empty());
                if base_text.is_empty() && rt_opt.is_none() {
                    continue;
                }
                if let Some((ruby_text, rt_paint)) = rt_opt {
                    let ruby_color = rt_paint.to_rgba_fallback();
                    out.push(InlineSpan {
                        text: base_text.clone(),
                        font_size_pt: b.style.font_size_pt,
                        bold: next_ctx.bold,
                        italic: next_ctx.italic,
                        mono: next_ctx.mono,
                        font_family: next_ctx.font_family.clone(),
                        color: base_color,
                        paint: Some(base_paint.clone()),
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
                        inline_ruby: Some(InlineRuby {
                            base_text,
                            ruby_text,
                            position: b.style.ruby_position,
                            align: b.style.ruby_align,
                            ruby_color,
                            ruby_paint: Some(rt_paint),
                        }),
                    });
                } else {
                    out.push(InlineSpan {
                        text: base_text,
                        font_size_pt: b.style.font_size_pt,
                        bold: next_ctx.bold,
                        italic: next_ctx.italic,
                        mono: next_ctx.mono,
                        font_family: next_ctx.font_family.clone(),
                        color: base_color,
                        paint: Some(base_paint.clone()),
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
                        inline_ruby: None,
                    });
                }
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
                            inline_ruby: None,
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
                            inline_ruby: None,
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
                        inline_ruby: None,
                    });
                }
                ContentItem::TargetCounter {
                    target,
                    counter,
                    style,
                } => {
                    self.used_forward_refs = true;
                    if counter.eq_ignore_ascii_case("page") {
                        let page_num =
                            resolve_target_id(target, b.dom_node, href.as_deref(), &self.doc.dom)
                                .and_then(|id| self.anchor_pages.get(&id).copied())
                                .unwrap_or(0);
                        let text = self
                            .counter_styles
                            .format_representation(page_num as i32, style.as_deref());
                        if !text.is_empty() {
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
                                inline_ruby: None,
                            });
                        }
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
                    let text = self
                        .counter_styles
                        .format_representation(val, style.as_deref());
                    if !text.is_empty() {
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
                            inline_ruby: None,
                        });
                    }
                }
                ContentItem::TargetText { target, content } => {
                    let text = self.resolve_target_text(target, content, b, href.as_deref());
                    if !text.is_empty() {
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
                            inline_ruby: None,
                        });
                    }
                }
                ContentItem::Counters {
                    name,
                    separator,
                    style,
                } => {
                    let vals = self.counter_state.all_values(name);
                    let text = vals
                        .iter()
                        .map(|&v| {
                            self.counter_styles
                                .format_representation(v, style.as_deref())
                        })
                        .collect::<Vec<_>>()
                        .join(separator);
                    if !text.is_empty() {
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
                            inline_ruby: None,
                        });
                    }
                }
                _ => {}
            }
        }
    }

    pub(in crate::layout) fn find_footnote_pseudo_text(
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

    pub(in crate::layout) fn prepare_footnote(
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
                    inline_ruby: None,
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
}

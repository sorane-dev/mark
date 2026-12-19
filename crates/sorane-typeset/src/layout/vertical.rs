// SPDX-License-Identifier: MIT OR Apache-2.0

//! Vertical writing (`vertical-rl`) pagination, ruby/TCY/emphasis collection, and horizontal islands.

use base64::Engine as _;

use crate::{
    box_tree::{BoxId, BoxKind, LayoutBox, ReplacedKind, TableSectionKind},
    css::selector::PseudoElement,
    inline::{ColorRgba, InlineSpan, PaintColor, layout_inline_spans, parse_css_color},
    ja::parse_emphasis_mark,
    style::{TextAlign, TextCombineUpright, WritingMode},
    vertical::{VerticalInlineItem, VerticalShapedLine, layout_vertical_items},
};

use super::{
    Paginator,
    types::{
        DrawItem, OutlineEntry, PreparedFootnote, RectPt, SemanticTag, TaggedDrawItem,
        collect_plain_text, contains_replaced, strip_xml_tags,
    },
};

impl Paginator<'_> {
    pub(super) fn layout_vertical_box(&mut self, b: &LayoutBox) {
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

    pub(super) fn layout_vertical_heading(&mut self, b: &LayoutBox, level: u8) {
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

    pub(super) fn layout_vertical_paragraph(
        &mut self,
        b: &LayoutBox,
        tag: SemanticTag,
        bold: bool,
    ) {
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

    pub(super) fn collect_vertical_items(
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

    pub(super) fn emit_vertical_lines_paginated(
        &mut self,
        lines: &[VerticalShapedLine],
        tag: &SemanticTag,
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

    pub(super) fn layout_horizontal_island_replaced(
        &mut self,
        _b: &LayoutBox,
        kind: &ReplacedKind,
    ) {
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
}

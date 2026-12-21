// SPDX-License-Identifier: MIT OR Apache-2.0

//! 2D table grid layout with `colspan`/`rowspan`, atomic rowspan bands, and repeating `thead`.

use crate::{
    box_tree::{BoxId, BoxKind, LayoutBox, TableSectionKind},
    inline::{
        ColorRgba, InlineLayoutOptions, InlineSpan, PaintColor, layout_inline_spans_with_break,
    },
    style::{BreakInside, TextAlign},
};

use super::{
    Paginator,
    types::{
        DrawItem, HeaderScope, MeasuredTableSection, PlacedTableCell, RawTableCell, RectPt,
        SemanticTag, TableCellTag, TaggedDrawItem, collect_plain_text, compute_row_groups,
    },
};

#[derive(Clone, Copy)]
pub(super) struct TableBand {
    pub(super) table: BoxId,
    pub(super) first_row: usize,
    pub(super) repeated: bool,
}

impl Paginator<'_> {
    pub(super) fn table_header_scope(&self, cell: &LayoutBox, row_header: bool) -> HeaderScope {
        let scope = cell.dom_node.and_then(|id| self.doc.dom.attr(id, "scope"));
        match scope.map(str::to_ascii_lowercase).as_deref() {
            Some("row" | "rowgroup") => HeaderScope::Row,
            Some("col" | "colgroup") => HeaderScope::Column,
            _ if row_header => HeaderScope::Row,
            _ => HeaderScope::Column,
        }
    }

    pub(super) fn place_table_section_grid(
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
                let header_scope = self.table_header_scope(cell, !is_header_section && col == 0);
                placed.push(RawTableCell {
                    row: r,
                    col,
                    colspan,
                    rowspan: eff_rowspan,
                    is_header,
                    header_scope,
                    box_id: cid,
                });
                col += colspan;
            }
        }
        (placed, max_cols)
    }

    pub(super) fn compute_table_column_widths(
        &mut self,
        total_cols: usize,
        table_w: f32,
        pad: f32,
        sections: &[&[RawTableCell]],
    ) -> Vec<f32> {
        let mut min_w = vec![32.0_f32; total_cols];
        let mut pref_w = vec![32.0_f32; total_cols];
        let max_single = (table_w * 0.65).max(48.0);

        for section in sections {
            for rc in *section {
                let text = collect_plain_text(self.tree, rc.box_id);
                let trimmed = text.trim();
                let mut natural_w = pad * 2.0 + 16.0;
                if !trimmed.is_empty() {
                    let fid = self
                        .fonts
                        .select_font_for_char(
                            trimmed.chars().next().unwrap_or(' '),
                            rc.is_header,
                            false,
                        )
                        .unwrap_or(crate::font::FontId(0));
                    let mut unwrapped = 0.0_f32;
                    for ch in trimmed.chars() {
                        let c_fid = self
                            .fonts
                            .select_font_for_char(ch, rc.is_header, false)
                            .unwrap_or(fid);
                        let mut buf = [0u8; 4];
                        let s = ch.encode_utf8(&mut buf);
                        unwrapped += self.fonts.shape_run(c_fid, s, 9.0).advance_pt;
                    }
                    natural_w = (unwrapped + pad * 2.0 + 4.0).min(max_single);
                }

                let span = rc.colspan.max(1);
                let share = natural_w / span as f32;
                let end = (rc.col + span).min(total_cols);
                for w in &mut pref_w[rc.col..end] {
                    *w = w.max(share);
                }
                let min_share = (natural_w.min(48.0) / span as f32).max(24.0);
                for w in &mut min_w[rc.col..end] {
                    *w = w.max(min_share);
                }
            }
        }

        let sum_pref: f32 = pref_w.iter().sum();
        if sum_pref <= table_w && sum_pref > 0.0 {
            let slack = table_w - sum_pref;
            return pref_w.iter().map(|&p| p + slack * (p / sum_pref)).collect();
        }
        let sum_min: f32 = min_w.iter().sum();
        if sum_min >= table_w && sum_min > 0.0 {
            let scale = table_w / sum_min;
            return min_w.iter().map(|&m| m * scale).collect();
        }
        let extra_need: f32 = pref_w
            .iter()
            .zip(min_w.iter())
            .map(|(p, m)| (p - m).max(0.0))
            .sum();
        if extra_need <= 0.001 {
            return min_w;
        }
        let avail_extra = table_w - sum_min;
        pref_w
            .iter()
            .zip(min_w.iter())
            .map(|(p, m)| m + avail_extra * ((p - m).max(0.0) / extra_need))
            .collect()
    }

    pub(super) fn measure_table_section<'a>(
        &mut self,
        row_ids: &'a [BoxId],
        raw_cells: Vec<RawTableCell>,
        col_widths: &[f32],
        pad: f32,
    ) -> MeasuredTableSection<'a> {
        let mut row_heights = vec![16.0_f32; row_ids.len()];
        let mut cells = Vec::with_capacity(raw_cells.len());
        let mut min_heights = Vec::with_capacity(raw_cells.len());

        for rc in raw_cells {
            let end_col = (rc.col + rc.colspan).min(col_widths.len());
            let cell_w: f32 = col_widths[rc.col..end_col].iter().sum();
            // Keep direct paragraph boundaries in correspondence cells.
            let cell = self.tree.get(rc.box_id);
            let blocks = if cell
                .children
                .iter()
                .any(|&id| self.tree.get(id).tag.as_deref() == Some("p"))
            {
                cell.children.clone()
            } else {
                vec![rc.box_id]
            };
            let mut lines = Vec::new();
            for block in blocks {
                if matches!(&self.tree.get(block).kind, BoxKind::Text(t) if t.trim().is_empty()) {
                    continue;
                }
                let cell_align = match self.tree.get(block).style.text_align {
                    TextAlign::Start => TextAlign::Left,
                    other => other,
                };
                let mut spans = Vec::new();
                self.collect_inline_spans(block, &mut spans, rc.is_header, false, None, false);
                if spans.is_empty() {
                    let text = collect_plain_text(self.tree, block);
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
                let style = &self.tree.get(block).style;
                let available = (cell_w - pad * 2.0).max(16.);
                let fs = style.font_size_pt.min(9.);
                let inset = style
                    .margin
                    .inline_start
                    .to_pt(fs, 12., Some(available))
                    .unwrap_or(0.)
                    .clamp(0., available - 12.);
                let indent = style
                    .text_indent
                    .and_then(|v| v.to_pt(fs, 12., Some(available)))
                    .unwrap_or(0.)
                    .max(-inset);
                let mut paragraph = layout_inline_spans_with_break(
                    &spans,
                    available - inset,
                    InlineLayoutOptions {
                        align: cell_align,
                        align_last: style.text_align_last,
                        line_height_override: Some(1.3),
                        first_line_indent_pt: indent,
                    },
                    style.line_break,
                    self.fonts,
                );
                for line in &mut paragraph {
                    line.inline_size_pt += inset;
                    for run in &mut line.runs {
                        run.inline_offset_pt += inset;
                    }
                }
                lines.extend(paragraph);
            }
            let min_h = lines.iter().map(|l| l.line_height_pt).sum::<f32>() + pad * 2.0;
            min_heights.push(min_h);
            cells.push(PlacedTableCell {
                row: rc.row,
                col: rc.col,
                colspan: rc.colspan,
                rowspan: rc.rowspan,
                is_header: rc.is_header,
                header_scope: rc.header_scope,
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
            row_ids,
            row_heights,
            cells,
        }
    }

    pub(super) fn emit_table_band(
        &mut self,
        section: &MeasuredTableSection<'_>,
        rows: std::ops::Range<usize>,
        band: TableBand,
        base_x: f32,
        col_widths: &[f32],
        pad: f32,
    ) {
        if rows.is_empty() {
            return;
        }
        let mut col_offsets = Vec::with_capacity(col_widths.len() + 1);
        let mut x_acc = 0.0_f32;
        for &cw in col_widths {
            col_offsets.push(x_acc);
            x_acc += cw;
        }
        col_offsets.push(x_acc);

        let band_start_y = self.current.cursor_y;
        let mut y_offsets = Vec::with_capacity(rows.len() + 1);
        let mut acc = 0.0_f32;
        for r in rows.clone() {
            y_offsets.push(acc);
            acc += section.row_heights[r];
        }
        let band_h = acc;
        if !band.repeated {
            for (row, y) in rows.clone().zip(&y_offsets) {
                let row_box = self.tree.get(section.row_ids[row]);
                if row_box.html_id.is_some() {
                    self.current.cursor_y = band_start_y + y;
                    self.record_anchor(&row_box.clone());
                }
            }
            self.current.cursor_y = band_start_y;
        }

        for cell in &section.cells {
            if !rows.contains(&cell.row) {
                continue;
            }
            let end_col = (cell.col + cell.colspan).min(col_widths.len());
            let cell_x = base_x + col_offsets[cell.col];
            let cell_w: f32 = col_widths[cell.col..end_col].iter().sum();
            let cell_y = band_start_y + y_offsets[cell.row - rows.start];
            let end_row = (cell.row + cell.rowspan).min(rows.end);
            let cell_h: f32 = section.row_heights[cell.row..end_row].iter().sum();
            let cell_box = self.tree.get(cell.box_id).clone();
            if !band.repeated && cell_box.html_id.is_some() {
                let saved_y = self.current.cursor_y;
                self.current.cursor_y = cell_y;
                self.record_anchor(&cell_box);
                self.current.cursor_y = saved_y;
            }

            let fill = cell_box
                .style
                .background_color
                .as_deref()
                .and_then(crate::inline::parse_css_paint_color)
                .or_else(|| cell.is_header.then(|| PaintColor::rgb(240, 243, 248)));
            let cell_tag = SemanticTag::StructuredTableCell(TableCellTag {
                table: band.table.0,
                row: band.first_row + cell.row,
                column: cell.col,
                colspan: cell.colspan,
                rowspan: cell.rowspan,
                header: cell.is_header,
                header_scope: cell.header_scope,
                repeated: band.repeated,
            });
            let has_text = cell.lines.iter().any(|line| !line.runs.is_empty());
            self.current.items.push(TaggedDrawItem {
                tag: if has_text {
                    SemanticTag::Artifact
                } else {
                    cell_tag.clone()
                },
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

    pub(super) fn layout_table(&mut self, b: &LayoutBox, indent_pt: f32) {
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

        let avail_w = (self.effective_content_w() - indent_pt).max(48.0);
        let (box_x, table_w) = super::types::resolve_horizontal_box_bounds(
            &b.style,
            self.current.content_x() + indent_pt,
            avail_w,
        );
        let table_x_offset = box_x - self.current.content_x();
        let pad = 4.0_f32;
        let col_widths = self.compute_table_column_widths(
            total_cols,
            table_w,
            pad,
            &[&raw_hdr, &raw_body, &raw_ftr],
        );

        let hdr_sec = self.measure_table_section(&header_rows, raw_hdr, &col_widths, pad);
        let body_sec = self.measure_table_section(&body_rows, raw_body, &col_widths, pad);
        let ftr_sec = self.measure_table_section(&footer_rows, raw_ftr, &col_widths, pad);

        let body_groups = compute_row_groups(body_sec.row_ids.len(), &body_sec.cells);
        let header_h: f32 = hdr_sec.row_heights.iter().sum();
        let body_h: f32 = body_sec.row_heights.iter().sum();
        let footer_h: f32 = ftr_sec.row_heights.iter().sum();
        let total_h = header_h + body_h + footer_h;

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
        self.current.cursor_y += if mt > 0.0 { mt } else { 4.0 };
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

        let header_band = TableBand {
            table: b.id,
            first_row: 0,
            repeated: false,
        };
        let repeat_band = TableBand {
            repeated: true,
            ..header_band
        };
        let body_band = TableBand {
            first_row: hdr_sec.row_ids.len(),
            ..header_band
        };
        let footer_band = TableBand {
            first_row: hdr_sec.row_ids.len() + body_sec.row_ids.len(),
            ..header_band
        };
        if !hdr_sec.cells.is_empty() {
            let base_x = self.current.content_x() + table_x_offset;
            self.emit_table_band(
                &hdr_sec,
                0..hdr_sec.row_ids.len(),
                header_band,
                base_x,
                &col_widths,
                pad,
            );
        }

        let repeat_hdr = !hdr_sec.cells.is_empty();
        for group in body_groups {
            let group_h: f32 = body_sec.row_heights[group.clone()].iter().sum();
            if group_h > self.current.remaining_h() && self.current.has_content {
                self.advance_column_or_page();
                if repeat_hdr && header_h < self.current.content_h() * 0.5 {
                    let base_x = self.current.content_x() + table_x_offset;
                    self.emit_table_band(
                        &hdr_sec,
                        0..hdr_sec.row_ids.len(),
                        repeat_band,
                        base_x,
                        &col_widths,
                        pad,
                    );
                }
            }
            let base_x = self.current.content_x() + table_x_offset;
            self.emit_table_band(&body_sec, group, body_band, base_x, &col_widths, pad);
        }

        if !ftr_sec.cells.is_empty() {
            if footer_h > self.current.remaining_h() && self.current.has_content {
                self.advance_column_or_page();
                if repeat_hdr && header_h < self.current.content_h() * 0.5 {
                    let base_x = self.current.content_x() + table_x_offset;
                    self.emit_table_band(
                        &hdr_sec,
                        0..hdr_sec.row_ids.len(),
                        repeat_band,
                        base_x,
                        &col_widths,
                        pad,
                    );
                }
            }
            let base_x = self.current.content_x() + table_x_offset;
            self.emit_table_band(
                &ftr_sec,
                0..ftr_sec.row_ids.len(),
                footer_band,
                base_x,
                &col_widths,
                pad,
            );
        }
        self.current.cursor_y += if mb > 0.0 { mb } else { 6.0 };
        self.current.mark_col_progress();
    }
}

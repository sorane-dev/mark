// SPDX-License-Identifier: MIT OR Apache-2.0

//! 2D table grid layout with `colspan`/`rowspan`, atomic rowspan bands, and repeating `thead`.

use crate::{
    box_tree::{BoxId, BoxKind, LayoutBox, TableSectionKind},
    inline::{ColorRgba, InlineSpan, PaintColor, layout_inline_spans},
    style::{BreakInside, TextAlign},
};

use super::{
    Paginator,
    types::{
        DrawItem, MeasuredTableSection, PlacedTableCell, RawTableCell, RectPt, SemanticTag,
        TaggedDrawItem, collect_plain_text, compute_row_groups,
    },
};

impl Paginator<'_> {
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

    pub(super) fn measure_table_section(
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

    pub(super) fn emit_table_band(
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
}

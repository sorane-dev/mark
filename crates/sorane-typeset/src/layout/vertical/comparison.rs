// SPDX-License-Identifier: MIT OR Apache-2.0
//! Paired vertical amendment tables. A single th pair is repeated on each continuation.
use super::*;
use crate::style::HangingPunctuation;

const PAD: f32 = 4.;
struct Pair {
    cells: [(Vec<VerticalShapedLine>, SemanticTag); 2],
    pitches: Vec<f32>,
}

impl Pair {
    fn width(&self) -> f32 {
        2. * PAD + self.pitches.iter().sum::<f32>()
    }
}

impl Paginator<'_> {
    // Each HTML row is one correspondence. Reserve the same horizontal
    // extent above and below the rule, including an entirely empty side.
    pub(super) fn try_vertical_comparison(&mut self, table: &LayoutBox, top: f32) -> bool {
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
                ) || !self.comparison_content(id)
                {
                    return false;
                }
            }
            pairs.push([upper, lower]);
        }
        let mut pairs = pairs.into_iter().peekable();
        let header = if pairs.len() > 1
            && pairs.peek().is_some_and(|ids| {
                ids.iter()
                    .all(|&id| self.tree.get(id).tag.as_deref() == Some("th"))
            }) {
            Some(self.shape_pair(pairs.next().unwrap(), half))
        } else {
            None
        };
        let header_width = header.as_ref().map_or(0., Pair::width);
        let capacity = self.current.page_content_w() - header_width;
        // Avoid emitting partial output before falling back on a too-small master.
        let rows: Vec<_> = pairs.map(|ids| self.shape_pair(ids, half)).collect();
        if rows
            .iter()
            .any(|row| row.pitches.iter().any(|p| p + 2. * PAD > capacity))
        {
            return false;
        }
        self.current.island_x = None;
        let mut needs_header = true;
        let mut first = true;
        for pair in rows {
            let mut start = 0;
            while start < pair.pitches.len() {
                let reserve = if needs_header { header_width } else { 0. };
                let minimum = if start == 0 && pair.width() <= capacity {
                    pair.width()
                } else {
                    pair.pitches[start] + 2. * PAD
                };
                if self.current.has_content
                    && self.current.remaining_block_w() + 0.001 < reserve + minimum
                {
                    self.advance_vertical_column();
                    needs_header = true;
                }
                if first {
                    self.update_anchor(table);
                    first = false;
                }
                if needs_header && let Some(head) = &header {
                    self.paint_pair(head, 0..head.pitches.len(), top, half);
                }
                needs_header = false;
                let mut end = start + 1;
                let mut width = pair.pitches[start] + 2. * PAD;
                while end < pair.pitches.len()
                    && width + pair.pitches[end] <= self.current.remaining_block_w() + 0.001
                {
                    width += pair.pitches[end];
                    end += 1;
                }
                self.paint_pair(&pair, start..end, top, half);
                start = end;
            }
        }
        self.current.cursor_x -= 6.;
        true
    }

    fn shape_pair(&mut self, ids: [BoxId; 2], half: f32) -> Pair {
        let cells = ids.map(|id| {
            let cell = self.tree.get(id);
            let header = cell.tag.as_deref() == Some("th");
            let tag = if header {
                SemanticTag::TableHeaderCell
            } else {
                SemanticTag::TableDataCell
            };
            let mut lines = Vec::new();
            let blocks = if cell
                .children
                .iter()
                .any(|&c| self.tree.get(c).kind.is_block_level())
            {
                cell.children.clone()
            } else {
                vec![id]
            };
            for block in blocks {
                if matches!(&self.tree.get(block).kind,BoxKind::Text(s) if s.trim().is_empty()) {
                    continue;
                }
                let mut items = Vec::new();
                self.collect_vertical_items(
                    block,
                    &mut items,
                    &VerticalStyleCtx {
                        bold: header,
                        ..Default::default()
                    },
                );
                let style = &self.tree.get(block).style;
                let length = half - 2. * PAD;
                let start = style
                    .margin
                    .inline_start
                    .to_pt(style.font_size_pt, 12., Some(length))
                    .unwrap_or(0.)
                    .clamp(0., length - 24.);
                let indent = style
                    .text_indent
                    .and_then(|v| v.to_pt(style.font_size_pt, 12., Some(length)))
                    .unwrap_or(0.)
                    .max(-start);
                let mut paragraph = layout_vertical_items_with_options(
                    &items,
                    length - start,
                    style.line_break,
                    HangingPunctuation::None,
                    resolve_line_height_mult(style.line_height.as_deref(), style.font_size_pt, 1.6),
                    VerticalLayoutOptions {
                        first_line_indent_pt: indent,
                        justify: style.text_align == TextAlign::Justify,
                    },
                    self.fonts,
                );
                for l in &mut paragraph {
                    for r in &mut l.runs {
                        r.inline_offset_pt += start;
                    }
                    l.inline_size_pt += start;
                }
                lines.extend(paragraph);
            }
            (lines, tag)
        });
        let n = cells[0].0.len().max(cells[1].0.len()).max(1);
        let pitches = (0..n)
            .map(|index| {
                cells
                    .iter()
                    .filter_map(|(lines, _)| lines.get(index))
                    .map(|l| l.line_pitch_pt)
                    .fold(12_f32, f32::max)
            })
            .collect();
        Pair { cells, pitches }
    }

    fn paint_pair(&mut self, pair: &Pair, range: std::ops::Range<usize>, top: f32, half: f32) {
        let width = 2. * PAD + pair.pitches[range.clone()].iter().sum::<f32>();
        let right = self.current.cursor_x;
        for (side, (lines, tag)) in pair.cells.iter().enumerate() {
            let offset = top + side as f32 * half;
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: DrawItem::Rect {
                    rect: RectPt {
                        x: right - width,
                        y: self.current.vertical_top() + offset,
                        w: width,
                        h: half,
                    },
                    fill: None,
                    stroke: Some((PaintColor::Rgba(ColorRgba::BLACK), 0.5)),
                },
            });
            self.current.cursor_x = right - PAD;
            self.emit_vertical_lines_paginated(
                &lines[range.start.min(lines.len())..range.end.min(lines.len())],
                tag,
                offset + PAD,
            );
        }
        self.current.cursor_x = right - width;
        self.current.has_content = true;
    }

    fn comparison_content(&self, id: BoxId) -> bool {
        let parent = self.tree.get(id);
        parent.children.iter().all(|&child| {
            let b = self.tree.get(child);
            !matches!(
                b.kind,
                BoxKind::Replaced(_) | BoxKind::Footnote | BoxKind::Table
            ) && (!b.kind.is_block_level()
                || (matches!(parent.kind, BoxKind::TableCell { .. })
                    && (b.tag.as_deref() == Some("p")
                        || matches!(b.kind, BoxKind::AnonymousBlock))))
                && self.comparison_content(child)
        })
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! Paired vertical amendment tables. A single th pair is repeated on each continuation.
use super::*;
use crate::style::HangingPunctuation;

const PAD: f32 = 4.;
struct Cell {
    lines: Vec<VerticalShapedLine>,
    tag: SemanticTag,
    divisions: Vec<usize>,
}

struct Pair {
    cells: Vec<Cell>,
    continuous: bool,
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
        // Validate the entire grid before painting. One group ends where
        // neither side has a pending rowspan.
        let continuous = table
            .dom_node
            .is_some_and(|id| self.doc.dom.attr(id, "data-rules") == Some("continuous"));
        let mut groups = Vec::new();
        let mut rows = rows.into_iter().peekable();
        while let Some(id) = rows.next() {
            let mut ids = self
                .tree
                .get(id)
                .children
                .iter()
                .filter(significant)
                .copied();
            let Some(first) = ids.next() else {
                return false;
            };
            let Some(second) = ids.next() else {
                if !matches!(
                    self.tree.get(first).kind,
                    BoxKind::TableCell {
                        colspan: 2,
                        rowspan: 1
                    }
                ) || !self.comparison_content(first)
                {
                    return false;
                }
                groups.push(vec![vec![first]]);
                continue;
            };
            if ids.next().is_some() {
                return false;
            }
            let mut sides = vec![vec![first], vec![second]];
            let mut left = [0u16; 2];
            loop {
                for (i, side) in sides.iter().enumerate() {
                    if left[i] == 0 {
                        let id = *side.last().unwrap();
                        let BoxKind::TableCell {
                            colspan: 1,
                            rowspan: n @ 1..,
                        } = self.tree.get(id).kind
                        else {
                            return false;
                        };
                        if !self.comparison_content(id) {
                            return false;
                        }
                        left[i] = n;
                    }
                    left[i] -= 1;
                }
                if left == [0, 0] {
                    break;
                }
                let Some(id) = rows.next() else {
                    return false;
                };
                let mut ids = self
                    .tree
                    .get(id)
                    .children
                    .iter()
                    .filter(significant)
                    .copied();
                for (i, side) in sides.iter_mut().enumerate() {
                    if left[i] == 0 {
                        let Some(id) = ids.next() else {
                            return false;
                        };
                        side.push(id);
                    }
                }
                if ids.next().is_some() {
                    return false;
                }
            }
            groups.push(sides);
        }
        let mut pairs = groups.into_iter().peekable();
        let header = if pairs.len() > 1
            && pairs.peek().is_some_and(|sides| {
                sides.len() == 2
                    && sides.iter().all(|ids| {
                        ids.len() == 1 && self.tree.get(ids[0]).tag.as_deref() == Some("th")
                    })
            }) {
            Some(self.shape_pair(pairs.next().unwrap(), half, false))
        } else {
            None
        };
        let header_width = header.as_ref().map_or(0., Pair::width);
        let capacity = self.current.page_content_w() - header_width;
        // Avoid emitting partial output before falling back on a too-small master.
        let rows: Vec<_> = pairs
            .map(|ids| self.shape_pair(ids, half, continuous))
            .collect();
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

    fn shape_pair(&mut self, sides: Vec<Vec<BoxId>>, half: f32, continuous: bool) -> Pair {
        let extent = 2. * half / sides.len() as f32;
        let mut cells = Vec::new();
        for ids in sides {
            let mut lines = Vec::new();
            let mut divisions = Vec::new();
            let header = ids
                .iter()
                .all(|&id| self.tree.get(id).tag.as_deref() == Some("th"));
            let tag = if header {
                SemanticTag::TableHeaderCell
            } else {
                SemanticTag::TableDataCell
            };
            for id in ids {
                if !lines.is_empty() {
                    divisions.push(lines.len());
                }
                let before = lines.len();
                let cell = self.tree.get(id);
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
                    if matches!(&self.tree.get(block).kind,BoxKind::Text(s) if s.trim().is_empty())
                    {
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
                    let length = extent - 2. * PAD;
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
                        resolve_line_height_mult(
                            style.line_height.as_deref(),
                            style.font_size_pt,
                            1.6,
                        ),
                        VerticalLayoutOptions {
                            first_line_indent_pt: indent,
                            justify: style.text_align == TextAlign::Justify,
                        },
                        self.fonts,
                    );
                    for l in &mut paragraph {
                        // Center the visible characters, excluding trailing tracking.
                        let tracking = if l.runs.last().is_some_and(|r| {
                            r.cross_offset_pt.abs() < 0.001 && r.rotation_deg == 0.
                        }) {
                            style.letter_spacing_pt
                        } else {
                            0.
                        };
                        let slack = (length - start - l.inline_size_pt + tracking).max(0.);
                        let offset = start
                            + match style.text_align {
                                TextAlign::Center => slack * 0.5,
                                TextAlign::End => slack,
                                _ => 0.,
                            };
                        for r in &mut l.runs {
                            r.inline_offset_pt += offset;
                        }
                        l.inline_size_pt += start;
                    }
                    lines.extend(paragraph);
                }
                if before == lines.len() {
                    lines.push(VerticalShapedLine {
                        runs: Vec::new(),
                        inline_size_pt: 0.,
                        line_pitch_pt: 12.,
                        has_ruby: false,
                        footnote_calls: Vec::new(),
                    });
                }
            }
            cells.push(Cell {
                lines,
                tag,
                divisions,
            });
        }
        let n = cells.iter().map(|cell| cell.lines.len()).max().unwrap_or(1);
        let pitches: Vec<f32> = (0..n)
            .map(|index| {
                cells
                    .iter()
                    .filter_map(|cell| cell.lines.get(index))
                    .map(|l| l.line_pitch_pt)
                    .fold(12_f32, f32::max)
            })
            .collect();
        for cell in &mut cells {
            for (line, pitch) in cell.lines.iter_mut().zip(&pitches) {
                line.line_pitch_pt = *pitch;
            }
        }
        Pair {
            cells,
            pitches,
            continuous,
        }
    }

    fn paint_pair(&mut self, pair: &Pair, range: std::ops::Range<usize>, top: f32, half: f32) {
        let width = 2. * PAD + pair.pitches[range.clone()].iter().sum::<f32>();
        let right = self.current.cursor_x;
        let half = 2. * half / pair.cells.len() as f32;
        for (
            side,
            Cell {
                lines,
                tag,
                divisions,
            },
        ) in pair.cells.iter().enumerate()
        {
            let offset = top + side as f32 * half;
            let y = self.current.vertical_top() + offset;
            let mut rule = |x1, y1, x2, y2| {
                self.current.items.push(TaggedDrawItem {
                    tag: SemanticTag::Artifact,
                    item: DrawItem::Line {
                        x1,
                        y1,
                        x2,
                        y2,
                        color: PaintColor::Rgba(ColorRgba::BLACK),
                        width_pt: 0.5,
                    },
                })
            };
            if pair.continuous && pair.cells.len() == 2 {
                rule(right - width, y, right, y);
                if side == 1 {
                    rule(right - width, y + half, right, y + half);
                }
            } else {
                for &idx in divisions {
                    if idx > range.start && idx < range.end {
                        let x = right - PAD - pair.pitches[range.start..idx].iter().sum::<f32>();
                        rule(x, y, x, y + half);
                    }
                }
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
            }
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

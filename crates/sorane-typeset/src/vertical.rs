// SPDX-License-Identifier: MIT OR Apache-2.0

//! Vertical (`vertical-rl`) inline layout engine with UAX #50 orientation, OpenType `vert` GSUB,
//! ruby annotations, tate-chu-yoko (`text-combine-upright: all`), emphasis marks (圏点),
//! JLREQ kinsoku shori, hanging punctuation, and IVS cluster preservation.

use serde::Serialize;

use crate::{
    box_tree::BoxId,
    font::{FontBundle, FontId, ShapedGlyph},
    inline::ColorRgba,
    ja::{
        JlreqCharClass, VerticalOrientation, classify_jlreq, is_hanging_punctuation_end,
        is_inseparable_pair, is_jlreq_opening_bracket, is_kinsoku_no_end, is_kinsoku_no_start,
        iter_ivs_clusters, ruby_overhang_limit_ruby_em, vertical_orientation,
        vertical_yakumono_kerning_em,
    },
    style::{HangingPunctuation, LineBreak, RubyAlign, RubyPosition, TextOrientation},
};

/// Input inline item fed into the vertical (`vertical-rl`) line breaker.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum VerticalInlineItem {
    /// Normal styled text run.
    Text {
        /// UTF-8 text (IVS sequences preserved verbatim).
        text: String,
        /// Font size in points (`pt`).
        font_size_pt: f32,
        /// Bold weight preference.
        bold: bool,
        /// Monospace family preference.
        mono: bool,
        /// Optional CSS `font-family` priority list override.
        font_family: Option<String>,
        /// Foreground color.
        color: ColorRgba,
        /// UAX #50 / CSS `text-orientation` mode.
        orientation: TextOrientation,
        /// Optional emphasis mark character (`text-emphasis`).
        emphasis: Option<char>,
        /// Optional hyperlink target URL.
        href: Option<String>,
        /// Optional footnote call reference `(seq_num, footnote_box_id)`.
        footnote_call: Option<(usize, BoxId)>,
        /// Draw vertical side line (傍線 / underline).
        underline: bool,
        /// Draw vertical strikethrough line through column center.
        line_through: bool,
        /// Optional highlight background behind the vertical run.
        inline_bg: Option<ColorRgba>,
        /// Extra vertical tracking added per glyph (`letter-spacing`).
        letter_spacing_pt: f32,
    },
    /// Atomic tate-chu-yoko (`text-combine-upright: all`) run laid out horizontally inside 1em.
    TateChuYoko {
        /// Short text combined horizontally upright.
        text: String,
        /// Base font size in points (`pt`).
        font_size_pt: f32,
        /// Bold weight preference.
        bold: bool,
        /// Foreground color.
        color: ColorRgba,
        /// Optional emphasis mark character.
        emphasis: Option<char>,
        /// Optional hyperlink target URL.
        href: Option<String>,
    },
    /// Tate-chu-yoko with CSS font selection and inline decorations.
    StyledTateChuYoko {
        /// Short text combined horizontally upright.
        text: String,
        /// Base font size in points (`pt`).
        font_size_pt: f32,
        /// Bold weight preference.
        bold: bool,
        /// Foreground color.
        color: ColorRgba,
        /// Optional emphasis mark character.
        emphasis: Option<char>,
        /// Optional hyperlink target URL.
        href: Option<String>,

        /// CSS family list.
        font_family: Option<String>,
        /// Monospace preference.
        mono: bool,
        /// Right-side underline.
        underline: bool,
        /// Center strike.
        line_through: bool,
        /// Highlight fill.
        inline_bg: Option<ColorRgba>,
    },

    /// Atomic ruby annotation unit (`<ruby>base<rt>annotation</rt></ruby>`).
    Ruby {
        /// Base characters.
        base: String,
        /// Ruby annotation text.
        ruby_text: String,
        /// Base font size in points (`pt`).
        font_size_pt: f32,
        /// Bold weight preference.
        bold: bool,
        /// Foreground color.
        color: ColorRgba,
        /// Annotation placement (`Over` = right side in `vertical-rl`, `Under` = left side).
        ruby_position: RubyPosition,
        /// Alignment along the base run.
        ruby_align: RubyAlign,
        /// Optional hyperlink target URL.
        href: Option<String>,
    },
    /// Two short parallel columns of smaller text inside the main line.
    Warichu {
        /// Plain note without enclosing brackets.
        text: String,
        /// Surrounding size.
        font_size_pt: f32,
        /// Bold preference.
        bold: bool,
        /// Foreground.
        color: ColorRgba,
        /// Link target.
        href: Option<String>,
    },
    /// Explicit line break (`<br>`).
    LineBreak,
}

/// A positioned glyph run within a [`VerticalShapedLine`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VerticalPositionedRun {
    /// Original square occupied by a combined run before glyph scaling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combined_em_pt: Option<f32>,
    /// Font face identifier inside [`FontBundle`].
    pub font_id: FontId,
    /// Effective font size in points (`pt`).
    pub font_size_pt: f32,
    /// Foreground fill color.
    pub color: ColorRgba,
    /// Original UTF-8 text covered by this run.
    pub text: String,
    /// Shaped glyph sequence.
    pub glyphs: Vec<ShapedGlyph>,
    /// Downward offset from the top of the vertical line in points (`pt`).
    pub inline_offset_pt: f32,
    /// Horizontal offset from the column centerline (`col_center_x`) in points (`pt`).
    /// Positive shifts rightward (ruby/emphasis marks); negative shifts leftward (TCY centering / `under` ruby).
    pub cross_offset_pt: f32,
    /// Vertical inline span consumed along the column (`pt`), or horizontal width for TCY/rotated runs.
    pub advance_pt: f32,
    /// Clockwise rotation angle in degrees (`0.0` for upright/TCY/ruby/emphasis, `90.0` for sideways runs).
    pub rotation_deg: f32,
    /// Optional hyperlink target URL.
    pub href: Option<String>,
    /// Draw vertical side line (傍線 / underline).
    pub underline: bool,
    /// Draw vertical strikethrough line through column center.
    pub line_through: bool,
    /// Optional highlight background behind the vertical run.
    pub inline_bg: Option<ColorRgba>,
}

/// One laid-out vertical line (column) running top-to-bottom.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VerticalShapedLine {
    /// Ordered positioned runs inside this vertical line.
    pub runs: Vec<VerticalPositionedRun>,
    /// Total vertical length consumed along the column (`pt`).
    pub inline_size_pt: f32,
    /// Horizontal width allocated to this vertical line (`pt`), widening automatically for ruby/emphasis.
    pub line_pitch_pt: f32,
    /// Whether this line carries ruby annotations.
    pub has_ruby: bool,
    /// Footnote calls referenced on this specific vertical line `(seq_num, footnote_box_id)`.
    pub footnote_calls: Vec<(usize, BoxId)>,
}

#[derive(Debug, Clone)]
enum VAtomKind {
    Warichu {
        columns: [Vec<ShapedVerticalSegment>; 2],
        color: ColorRgba,
        href: Option<String>,
    },
    Upright {
        text: String,
        font_id: FontId,
        font_size_pt: f32,
        color: ColorRgba,
        emphasis: Option<char>,
        href: Option<String>,
        footnote_call: Option<(usize, BoxId)>,
        underline: bool,
        line_through: bool,
        inline_bg: Option<ColorRgba>,
        letter_spacing_pt: f32,
    },
    Rotated {
        text: String,
        font_id: FontId,
        font_size_pt: f32,
        color: ColorRgba,
        glyphs: Vec<ShapedGlyph>,
        href: Option<String>,
        footnote_call: Option<(usize, BoxId)>,
        underline: bool,
        line_through: bool,
        inline_bg: Option<ColorRgba>,
    },
    TateChuYoko {
        text: String,
        font_id: FontId,
        underline: bool,
        line_through: bool,
        inline_bg: Option<ColorRgba>,
        eff_font_size_pt: f32,
        base_font_size_pt: f32,
        color: ColorRgba,
        glyphs: Vec<ShapedGlyph>,
        horiz_advance_pt: f32,
        emphasis: Option<char>,
        href: Option<String>,
    },
    Ruby {
        base_font_size_pt: f32,
        color: ColorRgba,
        ruby_position: RubyPosition,
        ruby_align: RubyAlign,
        href: Option<String>,
        base_runs: Vec<(FontId, String, Vec<ShapedGlyph>, f32)>,
        ruby_runs: Vec<(FontId, String, Vec<ShapedGlyph>, f32)>,
        base_h: f32,
        ruby_h: f32,
    },
    Break,
}

#[derive(Debug, Clone)]
struct VAtom {
    kind: VAtomKind,
    first_char: char,
    last_char: char,
    advance_pt: f32,
    font_size_pt: f32,
    is_single_char: bool,
    has_side_annotation: bool,
    has_ruby: bool,
}

/// Extended layout options for vertical (`vertical-rl`) inline flow.
#[derive(Debug, Clone, Copy, Default)]
pub struct VerticalLayoutOptions {
    /// First-line downward indentation in points (`text-indent`).
    pub first_line_indent_pt: f32,
    /// Justify non-final vertical lines to fill the column height (`text-align: justify`).
    pub justify: bool,
}

/// Lay out a sequence of [`VerticalInlineItem`] values into top-to-bottom [`VerticalShapedLine`] columns.
pub fn layout_vertical_items(
    items: &[VerticalInlineItem],
    max_inline_pt: f32,
    line_break: LineBreak,
    hanging: HangingPunctuation,
    line_height_mult: f32,
    fonts: &FontBundle,
) -> Vec<VerticalShapedLine> {
    layout_vertical_items_with_options(
        items,
        max_inline_pt,
        line_break,
        hanging,
        line_height_mult,
        VerticalLayoutOptions::default(),
        fonts,
    )
}

/// Lay out vertical inline items with optional first-line downward indentation (`text-indent`).
pub fn layout_vertical_items_with_indent(
    items: &[VerticalInlineItem],
    max_inline_pt: f32,
    line_break: LineBreak,
    hanging: HangingPunctuation,
    line_height_mult: f32,
    first_line_indent_pt: f32,
    fonts: &FontBundle,
) -> Vec<VerticalShapedLine> {
    layout_vertical_items_with_options(
        items,
        max_inline_pt,
        line_break,
        hanging,
        line_height_mult,
        VerticalLayoutOptions {
            first_line_indent_pt,
            justify: false,
        },
        fonts,
    )
}

/// Lay out vertical inline items with full indentation and justification options.
pub fn layout_vertical_items_with_options(
    items: &[VerticalInlineItem],
    max_inline_pt: f32,
    line_break: LineBreak,
    hanging: HangingPunctuation,
    line_height_mult: f32,
    opts: VerticalLayoutOptions,
    fonts: &FontBundle,
) -> Vec<VerticalShapedLine> {
    layout_vertical_with_spacing(
        items,
        max_inline_pt,
        VerticalSpacing {
            line_break,
            space_all: false,
        },
        hanging,
        line_height_mult,
        opts,
        fonts,
    )
}

#[derive(Clone, Copy)]
pub(crate) struct VerticalSpacing {
    line_break: LineBreak,
    space_all: bool,
}

impl From<&crate::style::ComputedStyle> for VerticalSpacing {
    fn from(style: &crate::style::ComputedStyle) -> Self {
        Self {
            line_break: style.line_break,
            space_all: style.space_all,
        }
    }
}

pub(crate) fn layout_vertical_with_spacing(
    items: &[VerticalInlineItem],
    max_inline_pt: f32,
    spacing: VerticalSpacing,
    hanging: HangingPunctuation,
    line_height_mult: f32,
    opts: VerticalLayoutOptions,
    fonts: &FontBundle,
) -> Vec<VerticalShapedLine> {
    let line_break = spacing.line_break;
    if fonts.is_empty() || items.is_empty() {
        return Vec::new();
    }
    let max_h = max_inline_pt.max(24.0);
    let indent = opts.first_line_indent_pt.clamp(-max_h, max_h * 0.5);
    let atoms = atomize_items(items, fonts, max_h);
    if atoms.is_empty() {
        return Vec::new();
    }

    let line_start_trim = |cur: &[VAtom], a: &VAtom| -> f32 {
        if cur.is_empty()
            && !spacing.space_all
            && line_break != LineBreak::Anywhere
            && matches!(a.kind, VAtomKind::Upright { .. })
            && is_jlreq_opening_bracket(a.first_char)
        {
            (a.font_size_pt * 0.5).min((a.advance_pt - a.font_size_pt * 0.5).max(0.0))
        } else {
            0.0
        }
    };

    let mut lines = Vec::new();
    let mut cur: Vec<VAtom> = Vec::new();
    let mut cursor_y = indent;
    let mut elastic = 0_f32;

    let mut atoms = atoms.into_iter().peekable();
    while let Some(atom) = atoms.next() {
        if matches!(atom.kind, VAtomKind::Break) {
            let line_indent = if lines.is_empty() { indent } else { 0.0 };
            lines.push(finish_vertical_line(
                &cur,
                spacing,
                line_height_mult,
                line_indent,
                None,
                max_h,
                fonts,
            ));
            cur.clear();
            cursor_y = 0.0;
            elastic = 0.;
            continue;
        }

        // Skip ASCII space at the very start of a vertical line.
        if cur.is_empty()
            && atom.is_single_char
            && atom.first_char == ' '
            && matches!(atom.kind, VAtomKind::Rotated { .. })
        {
            continue;
        }

        let pair_adj = cur
            .last()
            .map_or(0.0, |prev| atom_pair_adjustment_pt(spacing, prev, &atom));
        let start_trim = line_start_trim(&cur, &atom);
        let eff_atom_adv = (atom.advance_pt - start_trim).max(0.0);

        if cursor_y + pair_adj + eff_atom_adv <= max_h || cur.is_empty() {
            elastic += pair_adj.max(0.);
            cursor_y += pair_adj + eff_atom_adv;
            cur.push(atom);
            continue;
        }

        // Use the trailing half-em of a fullwidth mark before resorting
        // to hanging or push-out. Never strand a following closing mark.
        let over = cursor_y + pair_adj + eff_atom_adv - max_h;
        let trim = !spacing.space_all
            && line_break == LineBreak::Strict
            && hanging != HangingPunctuation::ForceEnd
            && matches!(atom.kind, VAtomKind::Upright { .. })
            && matches!(
                classify_jlreq(atom.first_char),
                JlreqCharClass::CommaPeriod | JlreqCharClass::ClosingBracket
            )
            && over <= atom.font_size_pt * 0.5;
        let hang = is_hanging_punctuation_end(atom.first_char, hanging)
            && over <= atom.font_size_pt * 1.05;
        if atom.is_single_char
            && (trim || hang)
            && !atoms
                .peek()
                .is_some_and(|next| is_kinsoku_no_start(next.first_char, line_break))
        {
            cur.push(atom);
            let line_indent = if lines.is_empty() { indent } else { 0.0 };
            let mut line = finish_vertical_line(
                &cur,
                spacing,
                line_height_mult,
                line_indent,
                None,
                f32::INFINITY,
                fonts,
            );
            if trim
                && let Some(run) = line
                    .runs
                    .iter_mut()
                    .rev()
                    .find(|r| r.cross_offset_pt.abs() < 0.01)
                && let Some(glyph) = run.glyphs.last_mut()
            {
                let excess = (line.inline_size_pt - max_h)
                    .max(0.)
                    .min((-glyph.y_advance_pt - run.font_size_pt * 0.5).max(0.));
                glyph.y_advance_pt += excess;
                run.advance_pt -= excess;
                line.inline_size_pt -= excess;
            }
            lines.push(line);
            cur.clear();
            cursor_y = 0.0;
            elastic = 0.;
            continue;
        }

        // Only the quarter-em gaps at Japanese/Latin boundaries are elastic.
        // Keep the natural advance until the final set of atoms is known.
        if line_break == LineBreak::Strict && over <= elastic + pair_adj.max(0.) + 0.001 {
            elastic += pair_adj.max(0.);
            cursor_y += pair_adj + eff_atom_adv;
            cur.push(atom);
            continue;
        }

        // JLREQ kinsoku push-out (追い出し): move trailing prohibited characters with `atom` to the next column.
        let mut split = cur.len();
        let mut next = &atom;
        let mut carry_height = atom.advance_pt;
        while line_break != LineBreak::Anywhere && split > 0 {
            let prev = &cur[split - 1];
            if !is_kinsoku_no_start(next.first_char, line_break)
                && !is_kinsoku_no_end(prev.last_char)
                && !is_inseparable_pair(prev.last_char, next.first_char)
            {
                break;
            }
            carry_height += prev.advance_pt + atom_pair_adjustment_pt(spacing, prev, next);
            // No legal break fits (e.g. digits longer than a column).
            // Keep the original full column rather than leaving a single digit.
            if split == 1 || carry_height > max_h {
                split = cur.len();
                break;
            }
            split -= 1;
            next = prev;
        }
        let carried = cur.split_off(split);

        let line_indent = if lines.is_empty() { indent } else { 0.0 };
        let justify_target = opts.justify.then_some(max_h);
        lines.push(finish_vertical_line(
            &cur,
            spacing,
            line_height_mult,
            line_indent,
            justify_target,
            max_h,
            fonts,
        ));
        cur.clear();
        cursor_y = 0.0;
        elastic = 0.;

        for c in carried {
            let adj = cur
                .last()
                .map_or(0.0, |prev| atom_pair_adjustment_pt(spacing, prev, &c));
            let c_trim = line_start_trim(&cur, &c);
            elastic += adj.max(0.);
            cursor_y += adj + (c.advance_pt - c_trim).max(0.0);
            cur.push(c);
        }
        // Trim leading ASCII space after wrap.
        if !(cur.is_empty()
            && atom.is_single_char
            && atom.first_char == ' '
            && matches!(atom.kind, VAtomKind::Rotated { .. }))
        {
            let adj = cur
                .last()
                .map_or(0.0, |prev| atom_pair_adjustment_pt(spacing, prev, &atom));
            let a_trim = line_start_trim(&cur, &atom);
            elastic += adj.max(0.);
            cursor_y += adj + (atom.advance_pt - a_trim).max(0.0);
            cur.push(atom);
        }
    }

    if !cur.is_empty() {
        let line_indent = if lines.is_empty() { indent } else { 0.0 };
        lines.push(finish_vertical_line(
            &cur,
            spacing,
            line_height_mult,
            line_indent,
            None,
            max_h,
            fonts,
        ));
    }
    lines
}

fn is_ideographic_end(a: &VAtom) -> bool {
    matches!(a.kind, VAtomKind::Upright { .. } | VAtomKind::Ruby { .. })
        && classify_jlreq(a.last_char) == JlreqCharClass::FullwidthIdeograph
}

fn is_ideographic_start(a: &VAtom) -> bool {
    matches!(a.kind, VAtomKind::Upright { .. } | VAtomKind::Ruby { .. })
        && classify_jlreq(a.first_char) == JlreqCharClass::FullwidthIdeograph
}

fn is_nonspace_latin_atom(a: &VAtom) -> bool {
    matches!(a.kind, VAtomKind::Rotated { .. } if a.first_char != ' ')
}

/// Compute JLREQ spacing adjustment between two adjacent vertical atoms:
/// - negative compression between consecutive punctuation marks (約物詰め, JLREQ §3.1.4)
/// - positive quarter-ish space between CJK ideographs and rotated Latin (和欧間アキ, JLREQ §3.2.2).
fn atom_pair_adjustment_pt(spacing: VerticalSpacing, prev: &VAtom, next: &VAtom) -> f32 {
    let base_fs = prev.font_size_pt.min(next.font_size_pt);
    if matches!(prev.kind, VAtomKind::Upright { .. })
        && matches!(next.kind, VAtomKind::Upright { .. })
    {
        if spacing.space_all {
            return 0.;
        }
        return vertical_yakumono_kerning_em(prev.last_char, next.first_char) * base_fs;
    }
    if (is_ideographic_end(prev) && is_nonspace_latin_atom(next))
        || (is_nonspace_latin_atom(prev) && is_ideographic_start(next))
    {
        return 0.25 * base_fs;
    }
    0.0
}

type ShapedVerticalSegment = (FontId, String, Vec<ShapedGlyph>, f32);

fn shape_vertical_segmented(
    text: &str,
    font_size_pt: f32,
    bold: bool,
    mono: bool,
    fonts: &FontBundle,
) -> (Vec<ShapedVerticalSegment>, f32) {
    let clusters = iter_ivs_clusters(text);
    if clusters.is_empty() {
        return (Vec::new(), 0.0);
    }
    let mut runs = Vec::new();
    let mut total_h = 0.0_f32;
    let first = clusters[0];
    let mut cur_font = fonts
        .select_font_for_cluster(first.base, first.selector, bold, mono)
        .unwrap_or(FontId(0));
    let mut start = first.byte_start;
    for c in &clusters[1..] {
        let next_font = fonts
            .select_font_for_cluster(c.base, c.selector, bold, mono)
            .unwrap_or(cur_font);
        if next_font != cur_font {
            let slice = &text[start..c.byte_start];
            let shaped = fonts.shape_run_vertical(cur_font, slice, font_size_pt);
            total_h += shaped.advance_pt;
            runs.push((cur_font, slice.to_owned(), shaped.glyphs, shaped.advance_pt));
            cur_font = next_font;
            start = c.byte_start;
        }
    }
    let tail = &text[start..];
    if !tail.is_empty() {
        let shaped = fonts.shape_run_vertical(cur_font, tail, font_size_pt);
        total_h += shaped.advance_pt;
        runs.push((cur_font, tail.to_owned(), shaped.glyphs, shaped.advance_pt));
    }
    (runs, total_h)
}

/// Center the scaled horizontal face in the original vertical cell.
pub(crate) fn combined_baseline(cell: f32, font_size: f32) -> f32 {
    cell * 0.5 + font_size * 0.35
}

fn atomize_items(items: &[VerticalInlineItem], fonts: &FontBundle, max_h: f32) -> Vec<VAtom> {
    let mut out = Vec::new();
    for item in items {
        match item {
            VerticalInlineItem::Warichu {
                text,
                font_size_pt,
                bold,
                color,
                href,
            } => {
                let fs = font_size_pt * 0.5;
                let capacity = (max_h / fs).floor().max(1.) as usize;
                let boundaries: Vec<_> = icu_segmenter::GraphemeClusterSegmenter::new()
                    .segment_str(text)
                    .collect();
                let count = boundaries.len().saturating_sub(1);
                let legal = |idx: usize| {
                    let (a, b) = text.split_at(boundaries[idx]);
                    let (Some(l), Some(r)) = (a.chars().next_back(), b.chars().next()) else {
                        return true;
                    };
                    !is_kinsoku_no_end(l)
                        && !is_kinsoku_no_start(r, LineBreak::Strict)
                        && !is_inseparable_pair(l, r)
                };
                let mut start = 0;
                while start < count {
                    let max_end = (start + 2 * capacity).min(count);
                    let end = (start + 1..=max_end)
                        .rev()
                        .find(|&idx| legal(idx))
                        .unwrap_or(max_end);
                    let mid = start + (end - start).div_ceil(2);
                    let split = ((start + 1).max(end.saturating_sub(capacity))
                        ..=(start + capacity).min(end - 1))
                        .filter(|&idx| legal(idx))
                        .min_by_key(|idx| idx.abs_diff(mid))
                        .unwrap_or(mid);
                    let mut advance = 0_f32;
                    let columns = [start..split, split..end].map(|range| {
                        let (runs, h) = shape_vertical_segmented(
                            &text[boundaries[range.start]..boundaries[range.end]],
                            fs,
                            *bold,
                            false,
                            fonts,
                        );
                        advance = advance.max(h);
                        runs
                    });
                    let slice = &text[boundaries[start]..boundaries[end]];
                    out.push(VAtom {
                        kind: VAtomKind::Warichu {
                            columns,
                            color: *color,
                            href: href.clone(),
                        },
                        first_char: slice.chars().next().unwrap(),
                        last_char: slice.chars().next_back().unwrap(),
                        advance_pt: advance,
                        font_size_pt: *font_size_pt,
                        is_single_char: false,
                        has_side_annotation: false,
                        has_ruby: false,
                    });
                    start = end;
                }
            }
            VerticalInlineItem::LineBreak => {
                out.push(VAtom {
                    kind: VAtomKind::Break,
                    first_char: '\n',
                    last_char: '\n',
                    advance_pt: 0.0,
                    font_size_pt: 0.0,
                    is_single_char: true,
                    has_side_annotation: false,
                    has_ruby: false,
                });
            }
            VerticalInlineItem::TateChuYoko {
                text,
                font_size_pt,
                bold,
                color,
                emphasis,
                href,
            }
            | VerticalInlineItem::StyledTateChuYoko {
                text,
                font_size_pt,
                bold,
                color,
                emphasis,
                href,
                ..
            } => {
                let (family, mono, underline, line_through, inline_bg) = match item {
                    VerticalInlineItem::StyledTateChuYoko {
                        font_family,
                        mono,
                        underline,
                        line_through,
                        inline_bg,
                        ..
                    } => (
                        font_family.as_deref(),
                        *mono,
                        *underline,
                        *line_through,
                        *inline_bg,
                    ),
                    _ => (None, false, false, false, None),
                };
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let first_ch = trimmed.chars().next().unwrap_or('0');
                let last_ch = trimmed.chars().last().unwrap_or('0');
                let fid = fonts
                    .select_font_for_char_family(first_ch, family, *bold, false, mono)
                    .unwrap_or(FontId(0));
                let raw_shaped = fonts.shape_run(fid, trimmed, *font_size_pt);
                let max_w = *font_size_pt;
                let (eff_fs, shaped) =
                    if raw_shaped.advance_pt > max_w && raw_shaped.advance_pt > 0.0 {
                        let scaled = *font_size_pt * (max_w / raw_shaped.advance_pt);
                        (scaled, fonts.shape_run(fid, trimmed, scaled))
                    } else {
                        (*font_size_pt, raw_shaped)
                    };
                out.push(VAtom {
                    kind: VAtomKind::TateChuYoko {
                        text: trimmed.to_owned(),
                        font_id: fid,
                        eff_font_size_pt: eff_fs,
                        underline,
                        line_through,
                        inline_bg,
                        base_font_size_pt: *font_size_pt,
                        color: *color,
                        glyphs: shaped.glyphs,
                        horiz_advance_pt: shaped.advance_pt,
                        emphasis: *emphasis,
                        href: href.clone(),
                    },
                    first_char: first_ch,
                    last_char: last_ch,
                    advance_pt: *font_size_pt,
                    font_size_pt: *font_size_pt,
                    is_single_char: false,
                    has_side_annotation: emphasis.is_some(),
                    has_ruby: false,
                });
            }
            VerticalInlineItem::Ruby {
                base,
                ruby_text,
                font_size_pt,
                bold,
                color,
                ruby_position,
                ruby_align,
                href,
            } => {
                if base.is_empty() {
                    continue;
                }
                let ruby_fs = (*font_size_pt * 0.5).max(5.5);
                let (base_runs, base_h) =
                    shape_vertical_segmented(base, *font_size_pt, *bold, false, fonts);
                let (ruby_runs, ruby_h) =
                    shape_vertical_segmented(ruby_text, ruby_fs, false, false, fonts);
                let slot_h = base_h.max(ruby_h).max(*font_size_pt * 0.5);
                out.push(VAtom {
                    kind: VAtomKind::Ruby {
                        base_font_size_pt: *font_size_pt,
                        color: *color,
                        ruby_position: *ruby_position,
                        ruby_align: *ruby_align,
                        href: href.clone(),
                        base_runs,
                        ruby_runs,
                        base_h,
                        ruby_h,
                    },
                    first_char: base.chars().next().unwrap_or(' '),
                    last_char: base.chars().last().unwrap_or(' '),
                    advance_pt: slot_h,
                    font_size_pt: *font_size_pt,
                    is_single_char: false,
                    has_side_annotation: true,
                    has_ruby: true,
                });
            }
            VerticalInlineItem::Text {
                text,
                font_size_pt,
                bold,
                mono,
                font_family,
                color,
                orientation,
                emphasis,
                href,
                footnote_call,
                underline,
                line_through,
                inline_bg,
                letter_spacing_pt,
            } => {
                let clusters = iter_ivs_clusters(text);
                let mut i = 0usize;
                while i < clusters.len() {
                    let c = clusters[i];
                    if c.base == '\n' {
                        out.push(VAtom {
                            kind: VAtomKind::Break,
                            first_char: '\n',
                            last_char: '\n',
                            advance_pt: 0.0,
                            font_size_pt: *font_size_pt,
                            is_single_char: true,
                            has_side_annotation: false,
                            has_ruby: false,
                        });
                        i += 1;
                        continue;
                    }
                    if c.base == '\r' {
                        i += 1;
                        continue;
                    }
                    let orient = vertical_orientation(c.base, *orientation);
                    if orient == VerticalOrientation::Rotated {
                        if c.base.is_ascii_whitespace() {
                            let fid = fonts
                                .select_font_for_char_family(
                                    ' ',
                                    font_family.as_deref(),
                                    *bold,
                                    false,
                                    *mono,
                                )
                                .unwrap_or(FontId(0));
                            let shaped = fonts.shape_run(fid, " ", *font_size_pt);
                            out.push(VAtom {
                                kind: VAtomKind::Rotated {
                                    text: " ".to_owned(),
                                    font_id: fid,
                                    font_size_pt: *font_size_pt,
                                    color: *color,
                                    glyphs: shaped.glyphs,
                                    href: href.clone(),
                                    footnote_call: *footnote_call,
                                    underline: *underline,
                                    line_through: *line_through,
                                    inline_bg: *inline_bg,
                                },
                                first_char: ' ',
                                last_char: ' ',
                                advance_pt: shaped.advance_pt.max(*font_size_pt * 0.25),
                                font_size_pt: *font_size_pt,
                                is_single_char: true,
                                has_side_annotation: false,
                                has_ruby: false,
                            });
                            i += 1;
                            continue;
                        }
                        // Group contiguous non-whitespace rotated runs sharing the same font.
                        let fid = fonts
                            .select_font_for_cluster_family(
                                c.base,
                                c.selector,
                                font_family.as_deref(),
                                *bold,
                                false,
                                *mono,
                            )
                            .unwrap_or(FontId(0));
                        let start = c.byte_start;
                        let mut end = c.byte_end;
                        let first_ch = c.base;
                        let mut last_ch = c.base;
                        i += 1;
                        while i < clusters.len() {
                            let nc = clusters[i];
                            if nc.base.is_ascii_whitespace()
                                || nc.base == '\n'
                                || nc.base == '\r'
                                || vertical_orientation(nc.base, *orientation)
                                    != VerticalOrientation::Rotated
                            {
                                break;
                            }
                            let nfid = fonts
                                .select_font_for_cluster_family(
                                    nc.base,
                                    nc.selector,
                                    font_family.as_deref(),
                                    *bold,
                                    false,
                                    *mono,
                                )
                                .unwrap_or(fid);
                            if nfid != fid {
                                break;
                            }
                            end = nc.byte_end;
                            last_ch = nc.base;
                            i += 1;
                        }
                        let slice = &text[start..end];
                        let shaped = fonts.shape_run(fid, slice, *font_size_pt);
                        out.push(VAtom {
                            kind: VAtomKind::Rotated {
                                text: slice.to_owned(),
                                font_id: fid,
                                font_size_pt: *font_size_pt,
                                color: *color,
                                glyphs: shaped.glyphs,
                                href: href.clone(),
                                footnote_call: *footnote_call,
                                underline: *underline,
                                line_through: *line_through,
                                inline_bg: *inline_bg,
                            },
                            first_char: first_ch,
                            last_char: last_ch,
                            advance_pt: shaped.advance_pt,
                            font_size_pt: *font_size_pt,
                            is_single_char: slice.chars().count() == 1,
                            has_side_annotation: false,
                            has_ruby: false,
                        });
                    } else {
                        let fid = fonts
                            .select_font_for_cluster_family(
                                c.base,
                                c.selector,
                                font_family.as_deref(),
                                *bold,
                                false,
                                *mono,
                            )
                            .unwrap_or(FontId(0));
                        let shaped = fonts.shape_run_vertical(fid, c.slice, *font_size_pt);
                        let adv = if letter_spacing_pt.abs() > 0.001 {
                            (shaped.advance_pt + *letter_spacing_pt).max(0.0)
                        } else {
                            shaped.advance_pt
                        };
                        let emphasis = emphasis.filter(|_| {
                            !c.base.is_whitespace()
                                && !matches!(
                                    classify_jlreq(c.base),
                                    JlreqCharClass::OpeningBracket
                                        | JlreqCharClass::ClosingBracket
                                        | JlreqCharClass::CommaPeriod
                                        | JlreqCharClass::MiddleDot
                                )
                        });
                        out.push(VAtom {
                            kind: VAtomKind::Upright {
                                text: c.slice.to_owned(),
                                font_id: fid,
                                font_size_pt: *font_size_pt,
                                color: *color,
                                emphasis,
                                href: href.clone(),
                                footnote_call: *footnote_call,
                                underline: *underline,
                                line_through: *line_through,
                                inline_bg: *inline_bg,
                                letter_spacing_pt: *letter_spacing_pt,
                            },
                            first_char: c.base,
                            last_char: c.base,
                            advance_pt: adv,
                            font_size_pt: *font_size_pt,
                            is_single_char: true,
                            has_side_annotation: emphasis.is_some(),
                            has_ruby: false,
                        });
                        i += 1;
                    }
                }
            }
        }
    }
    out
}

fn adjacent_ruby_overhang_cap(
    adj: &VAtom,
    ch: char,
    shared_with_other_ruby: bool,
    ruby_fs: f32,
) -> f32 {
    if !matches!(adj.kind, VAtomKind::Upright { .. }) || adj.has_side_annotation || adj.has_ruby {
        return 0.0;
    }
    let mut cap = ruby_overhang_limit_ruby_em(ch) * ruby_fs;
    if shared_with_other_ruby {
        cap *= 0.5;
    }
    cap.min(adj.advance_pt * 0.5).max(0.0)
}

fn finish_vertical_line(
    atoms: &[VAtom],
    spacing: VerticalSpacing,
    line_height_mult: f32,
    first_line_indent_pt: f32,
    justify_target_h: Option<f32>,
    limit: f32,
    fonts: &FontBundle,
) -> VerticalShapedLine {
    let mut runs: Vec<VerticalPositionedRun> = Vec::new();
    let mut footnote_calls: Vec<(usize, BoxId)> = Vec::new();
    let mut cursor_y = first_line_indent_pt;
    let mut gaps = Vec::new();
    let mut max_fs = 10.0_f32;
    let mut has_side = false;
    let mut has_ruby = false;
    // Track (run_index_of_parent_upright, glyph_index_within_parent) for emphasis marks so
    // vertical justification keeps 圏点 locked to their base glyphs.
    let mut emph_anchors: Vec<(usize, usize, usize)> = Vec::new();

    let mut i = 0usize;
    while i < atoms.len() {
        let atom = &atoms[i];
        if i > 0 {
            let adj = atom_pair_adjustment_pt(spacing, &atoms[i - 1], atom);
            if adj > 0. && spacing.line_break == LineBreak::Strict {
                gaps.push((runs.len(), adj));
            }
            cursor_y += adj;
        }
        max_fs = max_fs.max(atom.font_size_pt);
        has_side |= atom.has_side_annotation;
        has_ruby |= atom.has_ruby;

        match &atom.kind {
            VAtomKind::Upright {
                text,
                font_id,
                font_size_pt,
                color,
                emphasis,
                href,
                footnote_call,
                underline,
                line_through,
                inline_bg,
                letter_spacing_pt,
            } => {
                // Coalesce consecutive upright atoms sharing style so `vert` GSUB runs smoothly.
                let mut combined = text.clone();
                let mut emph_marks: Vec<(usize, char)> = Vec::new();
                if let Some(fc) = *footnote_call
                    && !footnote_calls.contains(&fc)
                {
                    footnote_calls.push(fc);
                }
                if let Some(m) = *emphasis {
                    emph_marks.push((0, m));
                }
                let start_y = cursor_y;
                let mut local_atom_count = 1usize;
                let mut j = i + 1;
                while j < atoms.len() {
                    if let VAtomKind::Upright {
                        text: nt,
                        font_id: nfid,
                        font_size_pt: nfs,
                        color: nc,
                        emphasis: ne,
                        href: nhref,
                        footnote_call: nfc,
                        underline: nu,
                        line_through: nlt,
                        inline_bg: nbg,
                        letter_spacing_pt: nls,
                    } = &atoms[j].kind
                        && *nfid == *font_id
                        && (*nfs - *font_size_pt).abs() < 0.001
                        && *nc == *color
                        && *nhref == *href
                        && *nfc == *footnote_call
                        && *nu == *underline
                        && *nlt == *line_through
                        && *nbg == *inline_bg
                        && (*nls - *letter_spacing_pt).abs() < 0.001
                    {
                        if let Some(m) = *ne {
                            has_side = true;
                            emph_marks.push((local_atom_count, m));
                        }
                        combined.push_str(nt);
                        local_atom_count += 1;
                        j += 1;
                    } else {
                        break;
                    }
                }
                let mut shaped = fonts.shape_run_vertical(*font_id, &combined, *font_size_pt);
                let mut eff_adv = shaped.advance_pt;
                if letter_spacing_pt.abs() > 0.001 {
                    for g in &mut shaped.glyphs {
                        let next_y = (g.y_advance_pt - *letter_spacing_pt).min(0.0);
                        eff_adv += g.y_advance_pt - next_y;
                        g.y_advance_pt = next_y;
                    }
                }
                // Apply JLREQ §3.1.5 line-start opening bracket half-width kerning (行頭始め括弧半角起こし)
                // and §3.1.4 consecutive-punctuation compression (約物詰め) inside coalesced runs.
                let clusters = iter_ivs_clusters(&combined);
                if !spacing.space_all
                    && clusters.len() == shaped.glyphs.len()
                    && !clusters.is_empty()
                {
                    let mut start_yakumono_idx = 0usize;
                    if i == 0 && spacing.line_break != LineBreak::Anywhere {
                        let leading_open_count = clusters
                            .iter()
                            .take_while(|c| is_jlreq_opening_bracket(c.base))
                            .count();
                        for g in shaped.glyphs.iter_mut().take(leading_open_count) {
                            let cur_y = g.y_advance_pt;
                            let trim =
                                (*font_size_pt * 0.5).min((-cur_y - *font_size_pt * 0.5).max(0.0));
                            if trim > 0.0 {
                                g.y_offset_pt += trim;
                                g.y_advance_pt += trim;
                                eff_adv = (eff_adv - trim).max(0.0);
                            }
                        }
                        start_yakumono_idx = leading_open_count.saturating_sub(1);
                    }
                    if clusters.len() >= 2 {
                        let min_y_adv = -(*font_size_pt * 0.45);
                        for k in start_yakumono_idx..clusters.len() - 1 {
                            let adj_em = vertical_yakumono_kerning_em(
                                clusters[k].base,
                                clusters[k + 1].base,
                            );
                            if adj_em < 0.0 {
                                let cur_y = shaped.glyphs[k].y_advance_pt;
                                let target = (cur_y + (-adj_em) * *font_size_pt).min(min_y_adv);
                                let saved = (target - cur_y).max(0.0);
                                if saved > 0.0 {
                                    shaped.glyphs[k].y_advance_pt = target;
                                    eff_adv = (eff_adv - saved).max(0.0);
                                }
                            }
                        }
                    }
                }
                let mut glyph_offsets_y = Vec::with_capacity(shaped.glyphs.len());
                let mut gy = start_y;
                for g in &shaped.glyphs {
                    glyph_offsets_y.push(gy);
                    gy += (-g.y_advance_pt).max(0.0);
                }
                let cross_offset_pt = if footnote_call.is_some() {
                    *font_size_pt * 0.45
                } else {
                    0.0
                };
                let parent_run_idx = runs.len();
                runs.push(VerticalPositionedRun {
                    combined_em_pt: None,
                    font_id: *font_id,
                    font_size_pt: *font_size_pt,
                    color: *color,
                    text: combined,
                    glyphs: shaped.glyphs,
                    inline_offset_pt: start_y,
                    cross_offset_pt,
                    advance_pt: eff_adv,
                    rotation_deg: 0.0,
                    href: href.clone(),
                    underline: *underline,
                    line_through: *line_through,
                    inline_bg: *inline_bg,
                });

                // Emit emphasis marks (圏点) on the right side of each emphasized character.
                if !emph_marks.is_empty() {
                    let em_fs = (*font_size_pt * 0.5).max(5.0);
                    let mark_cross = *font_size_pt * 0.5 + em_fs * 0.5 + 0.5;
                    for (glyph_idx, m_ch) in emph_marks {
                        let my = glyph_offsets_y
                            .get(glyph_idx)
                            .copied()
                            .unwrap_or(start_y + glyph_idx as f32 * *font_size_pt);
                        let resolved = resolve_emphasis_glyph(m_ch, fonts);
                        let m_fid = fonts
                            .select_font_for_char(resolved, false, false)
                            .unwrap_or(FontId(0));
                        let mut m_buf = [0u8; 4];
                        let m_str = resolved.encode_utf8(&mut m_buf);
                        let m_shaped = fonts.shape_run_vertical(m_fid, m_str, em_fs);
                        emph_anchors.push((runs.len(), parent_run_idx, glyph_idx));
                        runs.push(VerticalPositionedRun {
                            combined_em_pt: None,
                            font_id: m_fid,
                            font_size_pt: em_fs,
                            color: *color,
                            text: m_str.to_owned(),
                            glyphs: m_shaped.glyphs,
                            inline_offset_pt: my + (*font_size_pt - em_fs) * 0.5,
                            cross_offset_pt: mark_cross,
                            advance_pt: m_shaped.advance_pt,
                            rotation_deg: 0.0,
                            href: None,
                            underline: false,
                            line_through: false,
                            inline_bg: None,
                        });
                    }
                }

                cursor_y = start_y + eff_adv;
                i = j;
                continue;
            }
            VAtomKind::Rotated {
                text,
                font_id,
                font_size_pt,
                color,
                glyphs,
                href,
                footnote_call,
                underline,
                line_through,
                inline_bg,
            } => {
                if let Some(fc) = *footnote_call
                    && !footnote_calls.contains(&fc)
                {
                    footnote_calls.push(fc);
                }
                runs.push(VerticalPositionedRun {
                    combined_em_pt: None,
                    font_id: *font_id,
                    font_size_pt: *font_size_pt,
                    color: *color,
                    text: text.clone(),
                    glyphs: glyphs.clone(),
                    inline_offset_pt: cursor_y,
                    cross_offset_pt: -(*font_size_pt * 0.30),
                    advance_pt: atom.advance_pt,
                    rotation_deg: 90.0,
                    href: href.clone(),
                    underline: *underline,
                    line_through: *line_through,
                    inline_bg: *inline_bg,
                });
                cursor_y += atom.advance_pt;
            }
            VAtomKind::TateChuYoko {
                text,
                font_id,
                eff_font_size_pt,
                underline,
                line_through,
                inline_bg,
                base_font_size_pt,
                color,
                glyphs,
                horiz_advance_pt,
                emphasis,
                href,
            } => {
                runs.push(VerticalPositionedRun {
                    combined_em_pt: Some(*base_font_size_pt),
                    font_id: *font_id,
                    font_size_pt: *eff_font_size_pt,
                    color: *color,
                    text: text.clone(),
                    glyphs: glyphs.clone(),
                    inline_offset_pt: cursor_y
                        + combined_baseline(*base_font_size_pt, *eff_font_size_pt),
                    cross_offset_pt: -(horiz_advance_pt * 0.5),
                    advance_pt: *horiz_advance_pt,
                    rotation_deg: 0.0,
                    href: href.clone(),
                    underline: *underline,
                    line_through: *line_through,
                    inline_bg: *inline_bg,
                });
                if let Some(m_ch) = *emphasis {
                    let em_fs = (*base_font_size_pt * 0.5).max(5.0);
                    let resolved = resolve_emphasis_glyph(m_ch, fonts);
                    let m_fid = fonts
                        .select_font_for_char(resolved, false, false)
                        .unwrap_or(FontId(0));
                    let mut m_buf = [0u8; 4];
                    let m_str = resolved.encode_utf8(&mut m_buf);
                    let m_shaped = fonts.shape_run_vertical(m_fid, m_str, em_fs);
                    runs.push(VerticalPositionedRun {
                        combined_em_pt: None,
                        font_id: m_fid,
                        font_size_pt: em_fs,
                        color: *color,
                        text: m_str.to_owned(),
                        glyphs: m_shaped.glyphs,
                        inline_offset_pt: cursor_y + (*base_font_size_pt - em_fs) * 0.5,
                        cross_offset_pt: *base_font_size_pt * 0.5 + em_fs * 0.5 + 0.5,
                        advance_pt: m_shaped.advance_pt,
                        rotation_deg: 0.0,
                        href: None,
                        underline: false,
                        line_through: false,
                        inline_bg: None,
                    });
                }
                cursor_y += atom.advance_pt;
            }
            VAtomKind::Ruby {
                base_font_size_pt,
                color,
                ruby_position,
                ruby_align,
                href,
                base_runs,
                ruby_runs,
                base_h,
                ruby_h,
                ..
            } => {
                let ruby_fs = (*base_font_size_pt * 0.5).max(5.5);
                // JLREQ §3.3: allow ruby longer than its base to overhang onto eligible
                // adjacent characters (up to 1 ruby-em on kana, 0.5 ruby-em on kanji, 0 on punctuation/edges).
                let (over_before, over_after, eff_slot_h) = if *ruby_h > *base_h {
                    let half_over = (*ruby_h - *base_h) * 0.5;
                    let over_b = if i > 0 {
                        let shared_prev =
                            i >= 2 && matches!(atoms[i - 2].kind, VAtomKind::Ruby { .. });
                        half_over.min(adjacent_ruby_overhang_cap(
                            &atoms[i - 1],
                            atoms[i - 1].last_char,
                            shared_prev,
                            ruby_fs,
                        ))
                    } else {
                        0.0
                    };
                    let over_a = if i + 1 < atoms.len() {
                        let shared_next = i + 2 < atoms.len()
                            && matches!(atoms[i + 2].kind, VAtomKind::Ruby { .. });
                        half_over.min(adjacent_ruby_overhang_cap(
                            &atoms[i + 1],
                            atoms[i + 1].first_char,
                            shared_next,
                            ruby_fs,
                        ))
                    } else {
                        0.0
                    };
                    let eff_h = (*ruby_h - over_b - over_a).max(*base_h);
                    (over_b, over_a, eff_h)
                } else {
                    (0.0, 0.0, atom.advance_pt)
                };

                let n_base: usize = base_runs.iter().map(|(_, _, g, _)| g.len()).sum();
                let (base_start_off, base_gap_extra) = if *base_h < eff_slot_h && n_base >= 2 {
                    let u = (eff_slot_h - *base_h) / (2.0 * n_base as f32);
                    (u, 2.0 * u)
                } else {
                    (((eff_slot_h - *base_h) * 0.5).max(0.0), 0.0)
                };
                let mut by = cursor_y + base_start_off;
                let mut base_seen = 0usize;
                for (fid, txt, glyphs, adv) in base_runs {
                    let mut g_vec = glyphs.clone();
                    let mut run_adv = *adv;
                    if base_gap_extra > 0.0 {
                        for g in &mut g_vec {
                            if base_seen + 1 < n_base {
                                g.y_advance_pt -= base_gap_extra;
                                run_adv += base_gap_extra;
                            }
                            base_seen += 1;
                        }
                    }
                    runs.push(VerticalPositionedRun {
                        combined_em_pt: None,
                        font_id: *fid,
                        font_size_pt: *base_font_size_pt,
                        color: *color,
                        text: txt.clone(),
                        glyphs: g_vec,
                        inline_offset_pt: by,
                        cross_offset_pt: 0.0,
                        advance_pt: run_adv,
                        rotation_deg: 0.0,
                        href: href.clone(),
                        underline: false,
                        line_through: false,
                        inline_bg: None,
                    });
                    by += run_adv;
                }

                let ruby_cross = match ruby_position {
                    RubyPosition::Over => *base_font_size_pt * 0.5 + ruby_fs * 0.5 + 1.2,
                    RubyPosition::Under => -(*base_font_size_pt * 0.5 + ruby_fs * 0.5 + 1.2),
                };
                let ruby_box_h = eff_slot_h + over_before + over_after;
                let n_ruby: usize = ruby_runs.iter().map(|(_, _, g, _)| g.len()).sum();
                let (ruby_start_off, ruby_gap_extra) = if *ruby_h < ruby_box_h && n_ruby >= 2 {
                    match ruby_align {
                        RubyAlign::Start => (0.0, 0.0),
                        RubyAlign::Center => (((ruby_box_h - *ruby_h) * 0.5).max(0.0), 0.0),
                        RubyAlign::SpaceAround => {
                            let u = (ruby_box_h - *ruby_h) / (2.0 * n_ruby as f32);
                            (u, 2.0 * u)
                        }
                        RubyAlign::SpaceBetween => {
                            let g_extra = (ruby_box_h - *ruby_h) / (n_ruby - 1) as f32;
                            (0.0, g_extra)
                        }
                    }
                } else {
                    match ruby_align {
                        RubyAlign::Start => (0.0, 0.0),
                        RubyAlign::Center | RubyAlign::SpaceAround | RubyAlign::SpaceBetween => {
                            (((ruby_box_h - *ruby_h) * 0.5).max(0.0), 0.0)
                        }
                    }
                };
                let mut ry = cursor_y - over_before + ruby_start_off;
                let mut ruby_seen = 0usize;
                for (fid, txt, glyphs, adv) in ruby_runs {
                    let mut g_vec = glyphs.clone();
                    let mut run_adv = *adv;
                    if ruby_gap_extra > 0.0 {
                        for g in &mut g_vec {
                            if ruby_seen + 1 < n_ruby {
                                g.y_advance_pt -= ruby_gap_extra;
                                run_adv += ruby_gap_extra;
                            }
                            ruby_seen += 1;
                        }
                    }
                    runs.push(VerticalPositionedRun {
                        combined_em_pt: None,
                        font_id: *fid,
                        font_size_pt: ruby_fs,
                        color: *color,
                        text: txt.clone(),
                        glyphs: g_vec,
                        inline_offset_pt: ry,
                        cross_offset_pt: ruby_cross,
                        advance_pt: run_adv,
                        rotation_deg: 0.0,
                        href: href.clone(),
                        underline: false,
                        line_through: false,
                        inline_bg: None,
                    });
                    ry += run_adv;
                }
                cursor_y += eff_slot_h;
            }
            VAtomKind::Warichu {
                columns,
                color,
                href,
            } => {
                for (side, column) in columns.iter().enumerate() {
                    let mut y = cursor_y;
                    for (fid, text, glyphs, adv) in column {
                        runs.push(VerticalPositionedRun {
                            combined_em_pt: None,
                            font_id: *fid,
                            font_size_pt: atom.font_size_pt * 0.5,
                            color: *color,
                            text: text.clone(),
                            glyphs: glyphs.clone(),
                            inline_offset_pt: y,
                            cross_offset_pt: atom.font_size_pt
                                * if side == 0 { 0.27 } else { -0.27 },
                            advance_pt: *adv,
                            rotation_deg: 0.,
                            href: href.clone(),
                            underline: false,
                            line_through: false,
                            inline_bg: None,
                        });
                        y += adv;
                    }
                }
                cursor_y += atom.advance_pt;
            }
            VAtomKind::Break => {}
        }
        i += 1;
    }

    if cursor_y > limit && !gaps.is_empty() {
        let total = gaps.iter().map(|(_, gap)| *gap).sum::<f32>();
        let ratio = ((cursor_y - limit) / total).min(1.);
        let mut shift = 0.;
        let mut gaps = gaps.into_iter().peekable();
        for (i, run) in runs.iter_mut().enumerate() {
            while let Some((_, gap)) = gaps.next_if(|(index, _)| *index == i) {
                shift += gap * ratio;
            }
            run.inline_offset_pt -= shift;
        }
        cursor_y -= shift;
    }
    // Vertical justification (`text-align: justify`): distribute column slack across main-column
    // upright glyphs while keeping side emphasis marks (圏点) anchored to their base glyphs.
    if let Some(target_h) = justify_target_h {
        let slack = target_h - cursor_y;
        if slack > 0.5 && slack < target_h * 0.35 {
            let is_main_upright = |r: &VerticalPositionedRun| {
                r.rotation_deg.abs() < 0.01
                    && r.cross_offset_pt.abs() < 0.01
                    && !r.glyphs.is_empty()
            };
            let offsets = crate::ja::justification_offsets(
                runs.iter()
                    .filter(|r| is_main_upright(r))
                    .map(|r| (r.text.as_str(), r.glyphs.as_slice())),
            );
            let gaps = *offsets.last().unwrap();
            if gaps > 0 {
                let extra = slack / gaps as f32;
                let mut seen_glyphs = 0usize;
                let mut cum_shift = 0.0_f32;
                let mut parent_shift_before: Vec<(usize, usize)> = Vec::new();
                for (ri, run) in runs.iter_mut().enumerate() {
                    let is_emph = emph_anchors.iter().any(|&(ei, _, _)| ei == ri);
                    if is_emph {
                        if let Some(&(_, p_idx, g_idx)) =
                            emph_anchors.iter().find(|&&(ei, _, _)| ei == ri)
                            && let Some(&(_, start_seen)) =
                                parent_shift_before.iter().find(|&&(pi, _)| pi == p_idx)
                        {
                            run.inline_offset_pt +=
                                offsets[(start_seen + g_idx).min(offsets.len() - 1)] as f32 * extra;
                        }
                        continue;
                    }
                    run.inline_offset_pt += cum_shift;
                    if is_main_upright(run) {
                        parent_shift_before.push((ri, seen_glyphs));
                        for g in &mut run.glyphs {
                            if offsets[seen_glyphs + 1] > offsets[seen_glyphs] {
                                g.y_advance_pt -= extra;
                                run.advance_pt += extra;
                                cum_shift += extra;
                            }
                            seen_glyphs += 1;
                        }
                    }
                }
                cursor_y += cum_shift;
            }
        }
    }

    let extra_side = if has_side { max_fs * 0.6 + 2.0 } else { 0.0 };
    let line_pitch_pt =
        (max_fs * line_height_mult).max(max_fs + extra_side + 2.0) + extra_side * 0.5;

    VerticalShapedLine {
        runs,
        inline_size_pt: cursor_y,
        line_pitch_pt,
        has_ruby,
        footnote_calls,
    }
}

fn resolve_emphasis_glyph(ch: char, fonts: &FontBundle) -> char {
    if let Some(fid) = fonts.select_font_for_char(ch, false, false)
        && fonts.covers_char(fid, ch)
    {
        return ch;
    }
    for fallback in ['・', '•', '●', '.'] {
        if let Some(fid) = fonts.select_font_for_char(fallback, false, false)
            && fonts.covers_char(fid, fallback)
        {
            return fallback;
        }
    }
    ch
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Horizontal inline layout with UAX #14 line wrapping via `icu_segmenter`.

use icu_segmenter::LineSegmenter;
use serde::Serialize;

use crate::{
    box_tree::BoxId,
    font::{FontBundle, FontId, ShapedGlyph},
    style::TextAlign,
};

/// 8-bit sRGBA color literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ColorRgba {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Alpha channel (`0..=255`).
    pub a: u8,
}

impl ColorRgba {
    /// Opaque black (`#000000`).
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    /// Opaque white (`#ffffff`).
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    /// Construct an opaque RGB color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
}

/// Print-aware paint color supporting sRGB, `DeviceCMYK`, and PDF `Separation` spot colorants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum PaintColor {
    /// Standard 8-bit sRGBA color.
    Rgba(ColorRgba),
    /// Commercial print CMYK channels (`0..=255`, representing `0%..=100%`) plus alpha (`0..=255`).
    Cmyk {
        /// Cyan (`0..=255`).
        c: u8,
        /// Magenta (`0..=255`).
        m: u8,
        /// Yellow (`0..=255`).
        y: u8,
        /// Key/Black (`0..=255`).
        k: u8,
        /// Opacity (`0..=255`).
        a: u8,
    },
    /// PDF `Separation` spot colorant (e.g. Pantone / DIC / custom ink) with tint and sRGB fallback.
    Spot {
        /// Colorant name written into the PDF `/Separation` color space (e.g. `"Pantone 186 C"`).
        name: String,
        /// Ink tint (`0..=255`, representing `0%..=100%`).
        tint: u8,
        /// sRGB fallback color used on non-spot devices and rasterizers.
        fallback: ColorRgba,
    },
}

impl PaintColor {
    /// Opaque black (`#000000`).
    pub const BLACK: Self = Self::Rgba(ColorRgba::BLACK);
    /// Opaque white (`#ffffff`).
    pub const WHITE: Self = Self::Rgba(ColorRgba::WHITE);

    /// Construct an opaque sRGB paint color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::Rgba(ColorRgba::rgb(r, g, b))
    }

    /// Construct an opaque CMYK paint color (`0..=255` per channel).
    pub const fn cmyk(c: u8, m: u8, y: u8, k: u8) -> Self {
        Self::Cmyk { c, m, y, k, a: 255 }
    }

    /// Construct a spot/separation paint color with tint (`0..=255`) and sRGB fallback.
    pub fn spot(name: impl Into<String>, tint: u8, fallback: ColorRgba) -> Self {
        Self::Spot {
            name: name.into(),
            tint,
            fallback,
        }
    }

    /// Extract the effective opacity channel (`0..=255`).
    pub const fn alpha(&self) -> u8 {
        match self {
            Self::Rgba(c) => c.a,
            Self::Cmyk { a, .. } => *a,
            Self::Spot { .. } => 255,
        }
    }

    /// Convert to an sRGBA fallback color (used for raster previews and legacy RGB fields).
    pub fn to_rgba_fallback(&self) -> ColorRgba {
        match self {
            Self::Rgba(c) => *c,
            Self::Cmyk { c, m, y, k, a } => {
                let cf = f32::from(*c) / 255.0;
                let mf = f32::from(*m) / 255.0;
                let yf = f32::from(*y) / 255.0;
                let kf = f32::from(*k) / 255.0;
                let r = (255.0 * (1.0 - cf) * (1.0 - kf)).round().clamp(0.0, 255.0) as u8;
                let g = (255.0 * (1.0 - mf) * (1.0 - kf)).round().clamp(0.0, 255.0) as u8;
                let b = (255.0 * (1.0 - yf) * (1.0 - kf)).round().clamp(0.0, 255.0) as u8;
                ColorRgba { r, g, b, a: *a }
            }
            Self::Spot { fallback, .. } => *fallback,
        }
    }
}

impl From<ColorRgba> for PaintColor {
    fn from(value: ColorRgba) -> Self {
        Self::Rgba(value)
    }
}

fn parse_unit_or_pct_u8(raw: &str) -> Option<u8> {
    let s = raw.trim();
    if let Some(pct) = s.strip_suffix('%') {
        let v = pct.trim().parse::<f32>().ok()?;
        if !v.is_finite() {
            return None;
        }
        Some((v.clamp(0.0, 100.0) / 100.0 * 255.0).round() as u8)
    } else {
        let v = s.parse::<f32>().ok()?;
        if !v.is_finite() {
            return None;
        }
        Some((v.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

fn parse_device_cmyk(inner: &str) -> Option<PaintColor> {
    let (main, slash_alpha) = match inner.split_once('/') {
        Some((l, r)) => (l.trim(), Some(r.trim())),
        None => (inner.trim(), None),
    };
    let tokens: Vec<&str> = if main.contains(',') {
        main.split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect()
    } else {
        main.split_ascii_whitespace().collect()
    };
    if tokens.len() < 4 {
        return None;
    }
    let c = parse_unit_or_pct_u8(tokens[0])?;
    let m = parse_unit_or_pct_u8(tokens[1])?;
    let y = parse_unit_or_pct_u8(tokens[2])?;
    let k = parse_unit_or_pct_u8(tokens[3])?;
    let a = if let Some(alpha_tok) = slash_alpha {
        parse_unit_or_pct_u8(alpha_tok)?
    } else if let Some(alpha_tok) = tokens.get(4) {
        parse_unit_or_pct_u8(alpha_tok)?
    } else {
        255
    };
    Some(PaintColor::Cmyk { c, m, y, k, a })
}

fn parse_spot_color(inner: &str) -> Option<PaintColor> {
    let mut s = inner.trim();
    // Allow optional leading `--spot` token inside `color(--spot "Name" tint fallback)`.
    if let Some(rest) = s
        .strip_prefix("--spot")
        .or_else(|| s.strip_prefix("--SPOT"))
    {
        s = rest.trim_start();
    }
    let quote = s.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let after_open = &s[quote.len_utf8()..];
    let end_quote = after_open.find(quote)?;
    let name = after_open[..end_quote].trim();
    if name.is_empty() {
        return None;
    }
    let rest = after_open[end_quote + quote.len_utf8()..]
        .trim()
        .trim_start_matches(',')
        .trim();
    let mut tint = 255_u8;
    let mut fallback = ColorRgba::BLACK;
    if !rest.is_empty() {
        let parts: Vec<&str> = if rest.contains(',') {
            rest.split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect()
        } else {
            rest.split_ascii_whitespace().collect()
        };
        if let Some(first) = parts.first() {
            if let Some(t) = parse_unit_or_pct_u8(first) {
                tint = t;
                if let Some(fb_slice) = parts.get(1..)
                    && !fb_slice.is_empty()
                {
                    let fb_str = fb_slice.join(" ");
                    if let Some(PaintColor::Rgba(c)) = parse_css_paint_color(&fb_str) {
                        fallback = c;
                    }
                }
            } else if let Some(PaintColor::Rgba(c)) = parse_css_paint_color(&parts.join(" ")) {
                fallback = c;
            }
        }
    }
    Some(PaintColor::Spot {
        name: name.to_owned(),
        tint,
        fallback,
    })
}

/// Parse CSS color literals including `device-cmyk(...)`, spot colors (`color(--spot ...)` / `spot(...)`),
/// `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(...)`, `rgba(...)`, and common named colors.
pub fn parse_css_paint_color(raw: &str) -> Option<PaintColor> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();

    if let Some(inner_start) = lower.strip_prefix("device-cmyk(")
        && lower.ends_with(')')
    {
        let start = trimmed.len() - inner_start.len();
        return parse_device_cmyk(&trimmed[start..trimmed.len() - 1]);
    }
    if let Some(inner_start) = lower.strip_prefix("spot(")
        && lower.ends_with(')')
    {
        let start = trimmed.len() - inner_start.len();
        return parse_spot_color(&trimmed[start..trimmed.len() - 1]);
    }
    if let Some(inner_start) = lower.strip_prefix("color(")
        && lower.ends_with(')')
    {
        let start = trimmed.len() - inner_start.len();
        let inner = trimmed[start..trimmed.len() - 1].trim();
        let inner_lower = inner.to_ascii_lowercase();
        if inner_lower.starts_with("--spot") {
            return parse_spot_color(inner);
        }
    }
    if let Some(hex) = lower.strip_prefix('#') {
        return match hex.len() {
            3 => {
                let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
                let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
                let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
                Some(PaintColor::rgb(r, g, b))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(PaintColor::rgb(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some(PaintColor::Rgba(ColorRgba { r, g, b, a }))
            }
            _ => None,
        };
    }
    if let Some(inner) = lower.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let mut parts = inner.split(',').map(|p| p.trim().parse::<u8>().ok());
        let r = parts.next()??;
        let g = parts.next()??;
        let b = parts.next()??;
        return Some(PaintColor::rgb(r, g, b));
    }
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let mut parts = inner.split(',').map(str::trim);
        let r = parts.next()?.parse::<u8>().ok()?;
        let g = parts.next()?.parse::<u8>().ok()?;
        let b = parts.next()?.parse::<u8>().ok()?;
        let a = parts.next().and_then(parse_unit_or_pct_u8).unwrap_or(255);
        return Some(PaintColor::Rgba(ColorRgba { r, g, b, a }));
    }
    match lower.as_str() {
        "black" => Some(PaintColor::rgb(0, 0, 0)),
        "white" => Some(PaintColor::rgb(255, 255, 255)),
        "red" => Some(PaintColor::rgb(198, 40, 40)),
        "gray" | "grey" => Some(PaintColor::rgb(102, 102, 102)),
        "blue" => Some(PaintColor::rgb(25, 118, 210)),
        "green" => Some(PaintColor::rgb(46, 125, 50)),
        "cyan" => Some(PaintColor::rgb(0, 188, 212)),
        "magenta" => Some(PaintColor::rgb(233, 30, 99)),
        "yellow" => Some(PaintColor::rgb(255, 235, 59)),
        "transparent" => Some(PaintColor::Rgba(ColorRgba {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        })),
        _ => None,
    }
}

/// Parse common CSS color literals (`#rgb`, `#rrggbb`, `rgb(r, g, b)`, and basic named colors).
pub fn parse_css_color(raw: &str) -> Option<ColorRgba> {
    parse_css_paint_color(raw).map(|p| p.to_rgba_fallback())
}

/// One styled inline text span fed into the horizontal line breaker.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InlineSpan {
    /// UTF-8 span text.
    pub text: String,
    /// Font size in typographic points (`pt`).
    pub font_size_pt: f32,
    /// Bold weight preference.
    pub bold: bool,
    /// Monospace family preference.
    pub mono: bool,
    /// Foreground sRGBA color fallback.
    pub color: ColorRgba,
    /// Optional print-aware paint color (`DeviceCMYK` / `Separation` spot).
    pub paint: Option<PaintColor>,
    /// Optional hyperlink target URL.
    pub href: Option<String>,
    /// Whether to preserve whitespace and explicit newlines (`pre` / `pre-wrap`).
    pub preserve_whitespace: bool,
    /// Raise run above baseline (used for `sup` and footnote call markers).
    pub superscript: bool,
    /// Footnote call attachment `(sequence_number, footnote_box_id)`.
    pub footnote_call: Option<(usize, BoxId)>,
    /// CSS `leader(pattern)` filler marker when `Some`.
    pub leader_pattern: Option<String>,
}

impl InlineSpan {
    /// Construct a plain text span with default superscript/footnote/leader metadata.
    pub fn plain(
        text: String,
        font_size_pt: f32,
        bold: bool,
        mono: bool,
        color: ColorRgba,
    ) -> Self {
        Self {
            text,
            font_size_pt,
            bold,
            mono,
            color,
            paint: None,
            href: None,
            preserve_whitespace: false,
            superscript: false,
            footnote_call: None,
            leader_pattern: None,
        }
    }

    /// Construct a plain text span preserving a [`PaintColor`] (CMYK/spot/sRGBA).
    pub fn plain_paint(
        text: String,
        font_size_pt: f32,
        bold: bool,
        mono: bool,
        paint: PaintColor,
    ) -> Self {
        let color = paint.to_rgba_fallback();
        Self {
            text,
            font_size_pt,
            bold,
            mono,
            color,
            paint: Some(paint),
            href: None,
            preserve_whitespace: false,
            superscript: false,
            footnote_call: None,
            leader_pattern: None,
        }
    }
}

/// A single font-homogeneous positioned glyph run within a [`ShapedLine`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PositionedRun {
    /// Font face identifier inside [`FontBundle`].
    pub font_id: FontId,
    /// Font size in points (`pt`).
    pub font_size_pt: f32,
    /// Foreground sRGBA fallback fill color.
    pub color: ColorRgba,
    /// Optional print-aware paint color (`DeviceCMYK` / `Separation` spot).
    pub paint: Option<PaintColor>,
    /// Original UTF-8 text covered by this run.
    pub text: String,
    /// Shaped glyph sequence.
    pub glyphs: Vec<ShapedGlyph>,
    /// Offset from line inline-start in points (`pt`).
    pub inline_offset_pt: f32,
    /// Advance width of this run in points (`pt`).
    pub advance_pt: f32,
    /// Vertical baseline shift in points (`pt`, negative lifts upward for superscripts).
    pub baseline_shift_pt: f32,
    /// Optional hyperlink target URL.
    pub href: Option<String>,
}

impl PositionedRun {
    /// Return the print-aware [`PaintColor`] for this run, falling back to `self.color`.
    pub fn effective_paint(&self) -> PaintColor {
        self.paint.clone().unwrap_or(PaintColor::Rgba(self.color))
    }
}

/// One wrapped and aligned horizontal line of shaped runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShapedLine {
    /// Ordered glyph runs along the inline axis.
    pub runs: Vec<PositionedRun>,
    /// Total inline width of the line content in points (`pt`).
    pub inline_size_pt: f32,
    /// Maximum ascent above baseline in points (`pt`).
    pub ascent_pt: f32,
    /// Maximum descent below baseline in points (`pt`).
    pub descent_pt: f32,
    /// Total line height (`pt`).
    pub line_height_pt: f32,
    /// Footnote calls referenced on this specific line `(seq_num, footnote_box_id)`.
    pub footnote_calls: Vec<(usize, BoxId)>,
}

/// Collapse runs of ASCII whitespace to a single space when `!preserve_whitespace`.
fn collapse_whitespace(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_ws = false;
    for ch in raw.chars() {
        if ch.is_ascii_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

/// Split `text` into font-homogeneous slices using [`FontBundle::select_font_for_cluster`],
/// keeping IVS variation-selector clusters intact.
fn split_by_font<'a>(
    text: &'a str,
    bold: bool,
    mono: bool,
    fonts: &FontBundle,
) -> Vec<(FontId, &'a str)> {
    let mut out = Vec::new();
    let clusters = crate::ja::iter_ivs_clusters(text);
    let Some(first) = clusters.first() else {
        return out;
    };
    let Some(mut cur_font) = fonts.select_font_for_cluster(first.base, first.selector, bold, mono)
    else {
        return out;
    };
    let mut start = first.byte_start;
    for c in &clusters[1..] {
        let next_font = fonts
            .select_font_for_cluster(c.base, c.selector, bold, mono)
            .unwrap_or(cur_font);
        if next_font != cur_font {
            out.push((cur_font, &text[start..c.byte_start]));
            cur_font = next_font;
            start = c.byte_start;
        }
    }
    out.push((cur_font, &text[start..]));
    out
}

struct PendingLine {
    runs: Vec<PositionedRun>,
    footnote_calls: Vec<(usize, BoxId)>,
    cursor_x: f32,
    ascent_pt: f32,
    descent_pt: f32,
    line_height_pt: f32,
}

impl PendingLine {
    fn new() -> Self {
        Self {
            runs: Vec::new(),
            footnote_calls: Vec::new(),
            cursor_x: 0.0,
            ascent_pt: 0.0,
            descent_pt: 0.0,
            line_height_pt: 0.0,
        }
    }

    fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    fn push_run(
        &mut self,
        run_text: &str,
        font_id: FontId,
        span: &InlineSpan,
        fonts: &FontBundle,
        line_height_override: Option<f32>,
    ) {
        if let Some(fc) = span.footnote_call
            && !self.footnote_calls.contains(&fc)
        {
            self.footnote_calls.push(fc);
        }
        let shaped = fonts.shape_run(font_id, run_text, span.font_size_pt);
        let m = fonts.metrics(font_id, span.font_size_pt);
        self.ascent_pt = self.ascent_pt.max(m.ascent_pt);
        self.descent_pt = self.descent_pt.max(m.descent_pt);
        let lh = line_height_override
            .map(|mult| span.font_size_pt * mult)
            .unwrap_or(m.line_height_pt)
            .max(m.ascent_pt + m.descent_pt);
        self.line_height_pt = self.line_height_pt.max(lh);

        let adv = shaped.advance_pt;
        let baseline_shift_pt = if span.superscript {
            -(span.font_size_pt * 0.35)
        } else {
            0.0
        };
        self.runs.push(PositionedRun {
            font_id,
            font_size_pt: span.font_size_pt,
            color: span.color,
            paint: span.paint.clone(),
            text: run_text.to_owned(),
            glyphs: shaped.glyphs,
            inline_offset_pt: self.cursor_x,
            advance_pt: adv,
            baseline_shift_pt,
            href: span.href.clone(),
        });
        self.cursor_x += adv;
    }

    fn trim_trailing_space(&mut self) {
        while let Some(last) = self.runs.last_mut() {
            if last.text.chars().all(|c| c == ' ') {
                self.cursor_x = (self.cursor_x - last.advance_pt).max(0.0);
                self.runs.pop();
            } else {
                break;
            }
        }
    }

    fn finish(
        mut self,
        max_inline_pt: f32,
        align: TextAlign,
        trim_end: bool,
        fonts: &FontBundle,
    ) -> ShapedLine {
        if trim_end {
            self.trim_trailing_space();
        }
        // Coalesce contiguous runs sharing (font, size, color, shift, href) so CJK/Latin words
        // stay intact as single TextRuns with proper shaping & clean PDF text extraction.
        let mut merged: Vec<PositionedRun> = Vec::with_capacity(self.runs.len());
        for run in self.runs.drain(..) {
            if let Some(last) = merged.last_mut()
                && last.font_id == run.font_id
                && (last.font_size_pt - run.font_size_pt).abs() < 0.001
                && (last.baseline_shift_pt - run.baseline_shift_pt).abs() < 0.01
                && last.color == run.color
                && last.paint == run.paint
                && last.href == run.href
            {
                last.text.push_str(&run.text);
                let shaped = fonts.shape_run(last.font_id, &last.text, last.font_size_pt);
                last.glyphs = shaped.glyphs;
                last.advance_pt = shaped.advance_pt;
            } else {
                merged.push(run);
            }
        }
        let mut cur_x = 0.0_f32;
        for r in &mut merged {
            r.inline_offset_pt = cur_x;
            cur_x += r.advance_pt;
        }
        let width = cur_x;
        let offset = match align {
            TextAlign::Center => ((max_inline_pt - width) * 0.5).max(0.0),
            TextAlign::Right | TextAlign::End => (max_inline_pt - width).max(0.0),
            TextAlign::Start | TextAlign::Left | TextAlign::Justify => 0.0,
        };
        if offset > 0.0 {
            for r in &mut merged {
                r.inline_offset_pt += offset;
            }
        }
        ShapedLine {
            runs: merged,
            inline_size_pt: width,
            ascent_pt: self.ascent_pt,
            descent_pt: self.descent_pt,
            line_height_pt: self.line_height_pt,
            footnote_calls: self.footnote_calls,
        }
    }
}

fn normalize_leader_unit(raw: &str) -> &str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "." | "dotted" => ". ",
        "solid" => "_",
        "space" => " ",
        _ => raw,
    }
}

fn layout_leader_spans(
    left_spans: &[InlineSpan],
    leader_span: &InlineSpan,
    right_spans: &[InlineSpan],
    max_w: f32,
    line_height_override: Option<f32>,
    fonts: &FontBundle,
) -> Vec<ShapedLine> {
    let mut left_lines = layout_inline_spans(
        left_spans,
        max_w,
        TextAlign::Left,
        line_height_override,
        fonts,
    );
    let right_lines = layout_inline_spans(
        right_spans,
        max_w,
        TextAlign::Left,
        line_height_override,
        fonts,
    );
    let Some(mut right_line) = right_lines.into_iter().next() else {
        return left_lines;
    };
    let right_w = right_line.inline_size_pt;

    if left_lines.is_empty() {
        left_lines.push(ShapedLine {
            runs: Vec::new(),
            inline_size_pt: 0.0,
            ascent_pt: right_line.ascent_pt,
            descent_pt: right_line.descent_pt,
            line_height_pt: right_line.line_height_pt,
            footnote_calls: Vec::new(),
        });
    }

    let gap = max_w - left_lines.last().unwrap().inline_size_pt - right_w;
    if gap < 10.0 {
        left_lines.push(ShapedLine {
            runs: Vec::new(),
            inline_size_pt: 0.0,
            ascent_pt: right_line.ascent_pt,
            descent_pt: right_line.descent_pt,
            line_height_pt: right_line.line_height_pt,
            footnote_calls: Vec::new(),
        });
    }

    let last = left_lines.last_mut().unwrap();
    let pad = 4.0_f32;
    let avail_leader = (max_w - last.inline_size_pt - right_w - pad * 2.0).max(0.0);

    let unit = normalize_leader_unit(leader_span.leader_pattern.as_deref().unwrap_or("."));
    let leader_font = unit
        .chars()
        .next()
        .and_then(|ch| fonts.select_font_for_char(ch, false, false))
        .unwrap_or(FontId(0));
    let unit_w = fonts
        .shape_run(leader_font, unit, leader_span.font_size_pt)
        .advance_pt
        .max(1.0);
    let repeat_count = (avail_leader / unit_w).floor() as usize;
    if repeat_count > 0 {
        let leader_str = unit.repeat(repeat_count);
        let shaped = fonts.shape_run(leader_font, &leader_str, leader_span.font_size_pt);
        let leader_x = (max_w - right_w - pad - shaped.advance_pt).max(last.inline_size_pt + pad);
        last.runs.push(PositionedRun {
            font_id: leader_font,
            font_size_pt: leader_span.font_size_pt,
            color: leader_span.color,
            paint: leader_span.paint.clone(),
            text: leader_str,
            glyphs: shaped.glyphs,
            inline_offset_pt: leader_x,
            advance_pt: shaped.advance_pt,
            baseline_shift_pt: 0.0,
            href: None,
        });
    }

    let shift_x = (max_w - right_w).max(0.0);
    for run in &mut right_line.runs {
        run.inline_offset_pt += shift_x;
    }
    last.runs.extend(right_line.runs);
    for fc in right_line.footnote_calls {
        if !last.footnote_calls.contains(&fc) {
            last.footnote_calls.push(fc);
        }
    }
    last.inline_size_pt = max_w;
    last.ascent_pt = last.ascent_pt.max(right_line.ascent_pt);
    last.descent_pt = last.descent_pt.max(right_line.descent_pt);
    last.line_height_pt = last.line_height_pt.max(right_line.line_height_pt);
    left_lines
}

/// Lay out a sequence of horizontal [`InlineSpan`] items within `max_inline_pt`.
pub fn layout_inline_spans(
    spans: &[InlineSpan],
    max_inline_pt: f32,
    align: TextAlign,
    line_height_override: Option<f32>,
    fonts: &FontBundle,
) -> Vec<ShapedLine> {
    if fonts.is_empty() || spans.is_empty() {
        return Vec::new();
    }
    let max_w = max_inline_pt.max(12.0);
    if let Some(leader_idx) = spans.iter().position(|s| s.leader_pattern.is_some()) {
        return layout_leader_spans(
            &spans[..leader_idx],
            &spans[leader_idx],
            &spans[leader_idx + 1..],
            max_w,
            line_height_override,
            fonts,
        );
    }
    let segmenter = LineSegmenter::new_auto(Default::default());
    let mut lines = Vec::new();
    let mut cur = PendingLine::new();

    let flush_line = |cur: &mut PendingLine, lines: &mut Vec<ShapedLine>, trim_end: bool| {
        if !cur.is_empty() {
            let finished = std::mem::replace(cur, PendingLine::new());
            lines.push(finished.finish(max_w, align, trim_end, fonts));
        }
    };

    for span in spans {
        if span.preserve_whitespace {
            let mut segments = span.text.split('\n').peekable();
            while let Some(seg) = segments.next() {
                if !seg.is_empty() {
                    place_text_chunk(
                        seg,
                        span,
                        max_w,
                        align,
                        line_height_override,
                        fonts,
                        &segmenter,
                        &mut cur,
                        &mut lines,
                        true,
                    );
                }
                if segments.peek().is_some() {
                    if cur.is_empty() {
                        let fid = fonts
                            .select_font_for_char(' ', span.bold, span.mono)
                            .unwrap_or(FontId(0));
                        let m = fonts.metrics(fid, span.font_size_pt);
                        let lh = line_height_override
                            .map(|mult| span.font_size_pt * mult)
                            .unwrap_or(m.line_height_pt);
                        lines.push(ShapedLine {
                            runs: Vec::new(),
                            inline_size_pt: 0.0,
                            ascent_pt: m.ascent_pt,
                            descent_pt: m.descent_pt,
                            line_height_pt: lh,
                            footnote_calls: Vec::new(),
                        });
                    } else {
                        flush_line(&mut cur, &mut lines, false);
                    }
                }
            }
        } else {
            let normalized = collapse_whitespace(&span.text);
            let mut seg_text = normalized.as_str();
            if cur.is_empty() && lines.is_empty() {
                seg_text = seg_text.trim_start_matches(' ');
            }
            if !seg_text.is_empty() {
                place_text_chunk(
                    seg_text,
                    span,
                    max_w,
                    align,
                    line_height_override,
                    fonts,
                    &segmenter,
                    &mut cur,
                    &mut lines,
                    false,
                );
            }
        }
    }

    flush_line(&mut cur, &mut lines, true);
    lines
}

#[allow(clippy::too_many_arguments)]
fn place_text_chunk(
    text: &str,
    span: &InlineSpan,
    max_w: f32,
    align: TextAlign,
    line_height_override: Option<f32>,
    fonts: &FontBundle,
    segmenter: &icu_segmenter::LineSegmenterBorrowed<'_>,
    cur: &mut PendingLine,
    lines: &mut Vec<ShapedLine>,
    preserve_ws: bool,
) {
    let bounds: Vec<usize> = segmenter.segment_str(text).collect();
    for pair in bounds.windows(2) {
        let mut piece = &text[pair[0]..pair[1]];
        if piece.is_empty() {
            continue;
        }
        if !preserve_ws && cur.is_empty() {
            piece = piece.trim_start_matches(' ');
            if piece.is_empty() {
                continue;
            }
        }

        let piece_runs = split_by_font(piece, span.bold, span.mono, fonts);
        let piece_w: f32 = piece_runs
            .iter()
            .map(|(fid, s)| fonts.shape_run(*fid, s, span.font_size_pt).advance_pt)
            .sum();

        if cur.cursor_x + piece_w <= max_w {
            for (fid, s) in piece_runs {
                cur.push_run(s, fid, span, fonts, line_height_override);
            }
            continue;
        }

        // Piece does not fit on the current line.
        if !cur.is_empty() {
            let finished = std::mem::replace(cur, PendingLine::new());
            lines.push(finished.finish(max_w, align, !preserve_ws, fonts));
            if !preserve_ws {
                piece = piece.trim_start_matches(' ');
                if piece.is_empty() {
                    continue;
                }
            }
        }

        let retry_runs = split_by_font(piece, span.bold, span.mono, fonts);
        let retry_w: f32 = retry_runs
            .iter()
            .map(|(fid, s)| fonts.shape_run(*fid, s, span.font_size_pt).advance_pt)
            .sum();

        if retry_w <= max_w {
            for (fid, s) in retry_runs {
                cur.push_run(s, fid, span, fonts, line_height_override);
            }
        } else {
            // Emergency character-level break for oversized unbreakable runs (e.g. long URLs).
            for (fid, s) in retry_runs {
                let mut chunk_start = 0usize;
                for (ci, ch) in s.char_indices() {
                    let next_end = ci + ch.len_utf8();
                    let candidate = &s[chunk_start..next_end];
                    let cand_w = fonts
                        .shape_run(fid, candidate, span.font_size_pt)
                        .advance_pt;
                    if cur.cursor_x + cand_w > max_w && (ci > chunk_start || !cur.is_empty()) {
                        if ci > chunk_start {
                            cur.push_run(
                                &s[chunk_start..ci],
                                fid,
                                span,
                                fonts,
                                line_height_override,
                            );
                            chunk_start = ci;
                        }
                        let finished = std::mem::replace(cur, PendingLine::new());
                        lines.push(finished.finish(max_w, align, false, fonts));
                    }
                }
                if chunk_start < s.len() {
                    cur.push_run(&s[chunk_start..], fid, span, fonts, line_height_override);
                }
            }
        }
    }
}

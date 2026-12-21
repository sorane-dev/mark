// SPDX-License-Identifier: MIT OR Apache-2.0

//! Horizontal inline layout with UAX #14 line wrapping via `icu_segmenter`.

use icu_segmenter::LineSegmenter;
use serde::Serialize;

use crate::{
    box_tree::BoxId,
    font::{FontBundle, FontId, ShapedGlyph},
    style::{LineBreak, RubyAlign, RubyPosition, TextAlign, TextAlignLast},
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

/// Horizontal 2-tier ruby annotation specification carried on an [`InlineSpan`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InlineRuby {
    /// Base text (`<rb>` / direct text inside `<ruby>`).
    pub base_text: String,
    /// Annotation text (`<rt>`).
    pub ruby_text: String,
    /// Placement (`over` or `under`).
    pub position: RubyPosition,
    /// Alignment/justification within the wider of base and ruby.
    pub align: RubyAlign,
    /// Annotation foreground sRGBA color fallback.
    pub ruby_color: ColorRgba,
    /// Optional print-aware annotation paint color.
    pub ruby_paint: Option<PaintColor>,
}

/// A single font-homogeneous run inside a [`HorizontalRubyBox`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HorizontalRubyRun {
    /// Font face identifier inside [`FontBundle`].
    pub font_id: FontId,
    /// Font size in points (`pt`).
    pub font_size_pt: f32,
    /// Print-aware foreground paint color.
    pub color: PaintColor,
    /// UTF-8 text covered by this run.
    pub text: String,
    /// Shaped glyphs relative to this run's origin.
    pub glyphs: Vec<ShapedGlyph>,
    /// X offset from the ruby box inline-start in points (`pt`).
    pub x_pt: f32,
    /// Baseline Y offset relative to the enclosing line baseline (`pt`, negative = above).
    pub y_offset_pt: f32,
    /// Advance width of this run in points (`pt`).
    pub advance_pt: f32,
}

/// Laid-out horizontal 2-tier ruby box (`<ruby><rb>...</rb><rt>...</rt></ruby>`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HorizontalRubyBox {
    /// Shaped base runs positioned on the line baseline.
    pub base_runs: Vec<HorizontalRubyRun>,
    /// Shaped ruby annotation runs positioned above or below the base.
    pub ruby_runs: Vec<HorizontalRubyRun>,
    /// Total inline advance width of the ruby box (`max(base_w, ruby_w)`).
    pub width_pt: f32,
    /// Total ascent above the line baseline (`pt`).
    pub ascent_pt: f32,
    /// Total descent below the line baseline (`pt`).
    pub descent_pt: f32,
    /// Start X offset of the base content relative to box start (`pt`).
    pub base_start_x_pt: f32,
    /// Total span width of the base content (`pt`).
    pub base_width_pt: f32,
    /// Start X offset of the ruby annotation relative to box start (`pt`).
    pub ruby_start_x_pt: f32,
    /// Total span width of the ruby annotation (`pt`).
    pub ruby_width_pt: f32,
    /// Ruby placement (`over` or `under`).
    pub position: RubyPosition,
    /// Ruby alignment/justification mode.
    pub align: RubyAlign,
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
    /// Italic/oblique style preference.
    pub italic: bool,
    /// Monospace family preference.
    pub mono: bool,
    /// Optional CSS `font-family` priority list override.
    pub font_family: Option<String>,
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
    /// Lower run below baseline (used for `sub`).
    pub subscript: bool,
    /// Draw underline beneath this run (`u`, `ins`, `text-decoration: underline`).
    pub underline: bool,
    /// Draw strikethrough through this run (`del`, `s`, `text-decoration: line-through`).
    pub line_through: bool,
    /// Optional inline highlight/chip background fill (`mark`, `ins`, `code`, `kbd`).
    pub inline_bg: Option<PaintColor>,
    /// Optional inline chip border stroke (`code`, `kbd`, styled inline spans).
    pub inline_border: Option<PaintColor>,
    /// Additional horizontal glyph tracking in points (`letter-spacing`).
    pub letter_spacing_pt: f32,
    /// Footnote call attachment `(sequence_number, footnote_box_id)`.
    pub footnote_call: Option<(usize, BoxId)>,
    /// CSS `leader(pattern)` filler marker when `Some`.
    pub leader_pattern: Option<String>,
    /// Optional inline 2D MathML expression (`<math>`).
    pub inline_math: Option<crate::math::MathNode>,
    /// Optional horizontal 2-tier ruby annotation (`<ruby>`).
    pub inline_ruby: Option<InlineRuby>,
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
            italic: false,
            mono,
            font_family: None,
            color,
            paint: None,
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
            leader_pattern: None,
            inline_math: None,
            inline_ruby: None,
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
            italic: false,
            mono,
            font_family: None,
            color,
            paint: Some(paint),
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
            leader_pattern: None,
            inline_math: None,
            inline_ruby: None,
        }
    }

    /// Return the print-aware [`PaintColor`] for this span, falling back to `self.color`.
    pub fn effective_paint(&self) -> PaintColor {
        self.paint.clone().unwrap_or(PaintColor::Rgba(self.color))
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
    /// Draw underline beneath this run.
    pub underline: bool,
    /// Draw strikethrough through this run.
    pub line_through: bool,
    /// Optional inline highlight/chip background fill.
    pub inline_bg: Option<PaintColor>,
    /// Optional inline chip border stroke.
    pub inline_border: Option<PaintColor>,
    /// Additional horizontal glyph tracking in points (`letter-spacing`).
    pub letter_spacing_pt: f32,
    /// Optional laid-out inline 2D math expression.
    pub inline_math: Option<crate::math::MathBox>,
    /// Optional laid-out horizontal 2-tier ruby annotation.
    pub inline_ruby: Option<HorizontalRubyBox>,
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

/// Split `text` into font-homogeneous slices using [`FontBundle::select_font_for_cluster_family`],
/// keeping IVS variation-selector clusters intact.
fn split_by_font<'a>(
    text: &'a str,
    font_family: Option<&str>,
    bold: bool,
    italic: bool,
    mono: bool,
    fonts: &FontBundle,
) -> Vec<(FontId, &'a str)> {
    let mut out = Vec::new();
    let clusters = crate::ja::iter_ivs_clusters(text);
    let Some(first) = clusters.first() else {
        return out;
    };
    let Some(mut cur_font) = fonts.select_font_for_cluster_family(
        first.base,
        first.selector,
        font_family,
        bold,
        italic,
        mono,
    ) else {
        return out;
    };
    let mut start = first.byte_start;
    for c in &clusters[1..] {
        let next_font = fonts
            .select_font_for_cluster_family(c.base, c.selector, font_family, bold, italic, mono)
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

fn resolve_last_line_align(align: TextAlign, align_last: TextAlignLast) -> TextAlign {
    match align_last {
        TextAlignLast::Auto => {
            if align == TextAlign::Justify {
                TextAlign::Start
            } else {
                align
            }
        }
        TextAlignLast::Start => TextAlign::Start,
        TextAlignLast::End => TextAlign::End,
        TextAlignLast::Left => TextAlign::Left,
        TextAlignLast::Right => TextAlign::Right,
        TextAlignLast::Center => TextAlign::Center,
        TextAlignLast::Justify => TextAlign::Justify,
    }
}

fn is_space_glyph(run: &PositionedRun, glyph: &ShapedGlyph) -> bool {
    let idx = glyph.cluster as usize;
    run.text
        .get(idx..)
        .and_then(|s| s.chars().next())
        .is_some_and(|ch| ch == ' ')
}

/// Distribute horizontal slack across ASCII word spaces (Latin) or inter-glyph gaps (CJK).
fn justify_line_runs(runs: &mut [PositionedRun], max_inline_pt: f32, force_justify: bool) -> f32 {
    let width: f32 = runs.iter().map(|r| r.advance_pt).sum();
    let slack = max_inline_pt - width;
    let max_slack_ratio = if force_justify { 0.85 } else { 0.70 };
    if slack <= 0.5 || slack >= max_inline_pt * max_slack_ratio || width <= 0.0 {
        return width;
    }

    let total_glyphs: usize = runs
        .iter()
        .filter(|r| r.inline_math.is_none() && r.inline_ruby.is_none())
        .map(|r| r.glyphs.len())
        .sum();
    if total_glyphs < 2 {
        return width;
    }

    // Count non-final ASCII space glyphs (skipping atomic inline math/ruby runs).
    let mut seen = 0usize;
    let mut space_positions = Vec::new();
    for (ri, run) in runs.iter().enumerate() {
        if run.inline_math.is_some() || run.inline_ruby.is_some() {
            continue;
        }
        for (gi, glyph) in run.glyphs.iter().enumerate() {
            let is_last = seen + 1 == total_glyphs;
            if !is_last && is_space_glyph(run, glyph) {
                space_positions.push((ri, gi));
            }
            seen += 1;
        }
    }

    if !space_positions.is_empty() {
        let extra = slack / space_positions.len() as f32;
        for (ri, gi) in space_positions {
            runs[ri].glyphs[gi].x_advance_pt += extra;
            runs[ri].advance_pt += extra;
        }
    } else {
        let offsets = crate::ja::justification_offsets(
            runs.iter().map(|r| (r.text.as_str(), r.glyphs.as_slice())),
        );
        let gaps = offsets[total_glyphs];
        if gaps > 0 && total_glyphs >= 3 {
            let extra = slack / gaps as f32;
            let mut idx = 0usize;
            for run in runs.iter_mut() {
                if run.inline_math.is_some() || run.inline_ruby.is_some() {
                    continue;
                }
                for glyph in &mut run.glyphs {
                    if offsets[idx + 1] > offsets[idx] {
                        glyph.x_advance_pt += extra;
                        run.advance_pt += extra;
                    }
                    idx += 1;
                }
            }
        }
    }

    let mut cur_x = 0.0_f32;
    for r in runs.iter_mut() {
        r.inline_offset_pt = cur_x;
        cur_x += r.advance_pt;
    }
    cur_x
}

fn apply_line_alignment(
    line: &mut ShapedLine,
    max_inline_pt: f32,
    align: TextAlign,
    force_justify: bool,
) {
    let width = line.inline_size_pt;
    match align {
        TextAlign::Justify => {
            line.inline_size_pt = justify_line_runs(&mut line.runs, max_inline_pt, force_justify);
        }
        TextAlign::Center => {
            let offset = ((max_inline_pt - width) * 0.5).max(0.0);
            if offset > 0.0 {
                for r in &mut line.runs {
                    r.inline_offset_pt += offset;
                }
            }
        }
        TextAlign::Right | TextAlign::End => {
            let offset = (max_inline_pt - width).max(0.0);
            if offset > 0.0 {
                for r in &mut line.runs {
                    r.inline_offset_pt += offset;
                }
            }
        }
        TextAlign::Start | TextAlign::Left => {}
    }
}

/// Track the same Japanese pair adjustments during fitting and final shaping.
/// Positive gaps can be reduced before pushing a whole unit to the next line.
#[derive(Clone, Copy, Default)]
struct JapaneseSpacing {
    previous: Option<(char, f32)>,
    delta: f32,
    elastic: f32,
}

impl JapaneseSpacing {
    fn consume(&mut self, ch: char, size: f32) -> f32 {
        use crate::ja::{
            JlreqCharClass, classify_jlreq, is_jlreq_opening_bracket, is_variation_selector,
            vertical_yakumono_kerning_em,
        };
        if is_variation_selector(ch) {
            return 0.;
        }
        let previous = self.previous.replace((ch, size));
        let adjustment = if let Some((prev, fs)) = previous {
            let japanese = |c| classify_jlreq(c) == JlreqCharClass::FullwidthIdeograph;
            let em = fs.min(size);
            if (japanese(prev) && ch.is_ascii_alphanumeric())
                || (japanese(ch) && prev.is_ascii_alphanumeric())
            {
                0.25 * em
            } else {
                vertical_yakumono_kerning_em(prev, ch) * em
            }
        } else if is_jlreq_opening_bracket(ch) {
            -size * 0.5
        } else {
            0.
        };
        self.delta += adjustment;
        self.elastic += adjustment.max(0.);
        adjustment
    }

    fn end_space(&self) -> f32 {
        use crate::ja::{JlreqCharClass, classify_jlreq};
        match self.previous {
            Some((ch, fs))
                if matches!(
                    classify_jlreq(ch),
                    JlreqCharClass::ClosingBracket | JlreqCharClass::CommaPeriod
                ) =>
            {
                fs * 0.5
            }
            _ => 0.,
        }
    }
}

fn adjust_japanese_runs(runs: &mut [PositionedRun], limit: f32) {
    let mut spacing = JapaneseSpacing::default();
    let mut gaps = Vec::new();
    let mut last = None;
    for (ri, run) in runs.iter_mut().enumerate() {
        if run.inline_math.is_some() || run.inline_ruby.is_some() {
            spacing.previous = Some((' ', 0.));
            last = None;
            continue;
        }
        let mut cluster = None;
        for (gi, g) in run.glyphs.iter_mut().enumerate() {
            if cluster == Some(g.cluster) {
                continue;
            }
            cluster = Some(g.cluster);
            let Some(ch) = run
                .text
                .get(g.cluster as usize..)
                .and_then(|t| t.chars().next())
            else {
                continue;
            };
            let shift = spacing.consume(ch, run.font_size_pt).max(-g.x_advance_pt);
            // Shift the ink and the advance together so subsequent glyphs follow.
            g.x_offset_pt += shift;
            g.x_advance_pt += shift;
            run.advance_pt += shift;
            if shift > 0. {
                gaps.push((ri, gi, shift));
            }
            last = Some((ri, gi));
        }
    }
    let excess = runs.iter().map(|r| r.advance_pt).sum::<f32>() - limit;
    if excess <= 0. {
        return;
    }
    let mut needed = excess;
    // First remove only the trailing blank half of an end mark.
    if let Some((ri, gi)) = last {
        let r = &mut runs[ri];
        let g = &mut r.glyphs[gi];
        let trim = needed
            .min(spacing.end_space())
            .min((g.x_advance_pt - r.font_size_pt * 0.5).max(0.));
        g.x_advance_pt -= trim;
        r.advance_pt -= trim;
        needed -= trim;
    }
    if needed > 0. && spacing.elastic > 0. {
        let ratio = (needed / spacing.elastic).min(1.);
        for (ri, gi, gap) in gaps {
            let trim = gap * ratio;
            let r = &mut runs[ri];
            r.glyphs[gi].x_offset_pt -= trim;
            r.glyphs[gi].x_advance_pt -= trim;
            r.advance_pt -= trim;
        }
    }
}

struct PendingLine {
    spacing: Option<JapaneseSpacing>,
    limit: f32,
    runs: Vec<PositionedRun>,
    footnote_calls: Vec<(usize, BoxId)>,
    cursor_x: f32,
    ascent_pt: f32,
    descent_pt: f32,
    line_height_pt: f32,
    has_preserve_ws: bool,
}

fn apply_letter_spacing(
    glyphs: &mut [ShapedGlyph],
    base_advance: f32,
    letter_spacing_pt: f32,
) -> f32 {
    if letter_spacing_pt.abs() <= 0.001 || glyphs.is_empty() {
        return base_advance;
    }
    let mut adv = base_advance;
    for g in glyphs.iter_mut() {
        let next = (g.x_advance_pt + letter_spacing_pt).max(0.0);
        adv += next - g.x_advance_pt;
        g.x_advance_pt = next;
    }
    adv.max(0.0)
}

impl PendingLine {
    fn new(strict: bool, limit: f32) -> Self {
        Self {
            spacing: strict.then(JapaneseSpacing::default),
            limit,
            runs: Vec::new(),
            footnote_calls: Vec::new(),
            cursor_x: 0.0,
            ascent_pt: 0.0,
            descent_pt: 0.0,
            line_height_pt: 0.0,
            has_preserve_ws: false,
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
        if span.preserve_whitespace {
            self.has_preserve_ws = true;
        } else if let Some(spacing) = &mut self.spacing {
            for c in run_text.chars() {
                self.cursor_x += spacing.consume(c, span.font_size_pt);
            }
        }
        if let Some(fc) = span.footnote_call
            && !self.footnote_calls.contains(&fc)
        {
            self.footnote_calls.push(fc);
        }
        let mut shaped = fonts.shape_run(font_id, run_text, span.font_size_pt);
        let adv = apply_letter_spacing(
            &mut shaped.glyphs,
            shaped.advance_pt,
            span.letter_spacing_pt,
        );
        let m = fonts.metrics(font_id, span.font_size_pt);
        self.ascent_pt = self.ascent_pt.max(m.ascent_pt);
        self.descent_pt = self.descent_pt.max(m.descent_pt);
        let lh = line_height_override
            .map(|mult| span.font_size_pt * mult)
            .unwrap_or(m.line_height_pt)
            .max(m.ascent_pt + m.descent_pt);
        self.line_height_pt = self
            .line_height_pt
            .max(lh)
            .max(self.ascent_pt + self.descent_pt + 1.5);

        let baseline_shift_pt = if span.superscript {
            -(span.font_size_pt * 0.35)
        } else if span.subscript {
            span.font_size_pt * 0.22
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
            underline: span.underline,
            line_through: span.line_through,
            inline_bg: span.inline_bg.clone(),
            inline_border: span.inline_border.clone(),
            letter_spacing_pt: span.letter_spacing_pt,
            inline_math: None,
            inline_ruby: None,
        });
        self.cursor_x += adv;
    }

    fn push_math_box(
        &mut self,
        math: crate::math::MathBox,
        span: &InlineSpan,
        line_height_override: Option<f32>,
    ) {
        if let Some(fc) = span.footnote_call
            && !self.footnote_calls.contains(&fc)
        {
            self.footnote_calls.push(fc);
        }
        let adv = math.width_pt;
        self.ascent_pt = self.ascent_pt.max(math.ascent_pt + 1.0);
        self.descent_pt = self.descent_pt.max(math.descent_pt + 1.0);
        let min_lh = line_height_override
            .map(|mult| span.font_size_pt * mult)
            .unwrap_or(span.font_size_pt * 1.35);
        self.line_height_pt = self
            .line_height_pt
            .max(min_lh)
            .max(self.ascent_pt + self.descent_pt + 2.0);
        self.runs.push(PositionedRun {
            font_id: FontId(0),
            font_size_pt: span.font_size_pt,
            color: span.color,
            paint: span.paint.clone(),
            text: String::new(),
            glyphs: Vec::new(),
            inline_offset_pt: self.cursor_x,
            advance_pt: adv,
            baseline_shift_pt: 0.0,
            href: span.href.clone(),
            underline: span.underline,
            line_through: span.line_through,
            inline_bg: span.inline_bg.clone(),
            inline_border: span.inline_border.clone(),
            letter_spacing_pt: 0.0,
            inline_math: Some(math),
            inline_ruby: None,
        });
        self.cursor_x += adv;
    }

    fn push_ruby_box(
        &mut self,
        ruby: HorizontalRubyBox,
        span: &InlineSpan,
        line_height_override: Option<f32>,
    ) {
        if let Some(fc) = span.footnote_call
            && !self.footnote_calls.contains(&fc)
        {
            self.footnote_calls.push(fc);
        }
        let adv = ruby.width_pt;
        self.ascent_pt = self.ascent_pt.max(ruby.ascent_pt);
        self.descent_pt = self.descent_pt.max(ruby.descent_pt);
        let min_lh = line_height_override
            .map(|mult| span.font_size_pt * mult)
            .unwrap_or(span.font_size_pt * 1.35);
        self.line_height_pt = self
            .line_height_pt
            .max(min_lh)
            .max(self.ascent_pt + self.descent_pt + 1.5);
        self.runs.push(PositionedRun {
            font_id: FontId(0),
            font_size_pt: span.font_size_pt,
            color: span.color,
            paint: span.paint.clone(),
            text: String::new(),
            glyphs: Vec::new(),
            inline_offset_pt: self.cursor_x,
            advance_pt: adv,
            baseline_shift_pt: 0.0,
            href: span.href.clone(),
            underline: span.underline,
            line_through: span.line_through,
            inline_bg: span.inline_bg.clone(),
            inline_border: span.inline_border.clone(),
            letter_spacing_pt: 0.0,
            inline_math: None,
            inline_ruby: Some(ruby),
        });
        self.cursor_x += adv;
    }

    fn trim_trailing_space(&mut self) {
        while let Some(last) = self.runs.last_mut() {
            if last.inline_math.is_none()
                && last.inline_ruby.is_none()
                && last.text.chars().all(|c| c == ' ')
            {
                self.cursor_x = (self.cursor_x - last.advance_pt).max(0.0);
                self.runs.pop();
            } else {
                break;
            }
        }
    }

    fn finish(mut self, trim_end: bool, fonts: &FontBundle) -> ShapedLine {
        if trim_end {
            self.trim_trailing_space();
        }
        // Coalesce contiguous runs sharing style metadata so CJK/Latin words stay intact as
        // single TextRuns with proper shaping & clean PDF text extraction.
        let mut merged: Vec<PositionedRun> = Vec::with_capacity(self.runs.len());
        for run in self.runs.drain(..) {
            if let Some(last) = merged.last_mut()
                && last.inline_math.is_none()
                && run.inline_math.is_none()
                && last.inline_ruby.is_none()
                && run.inline_ruby.is_none()
                && last.font_id == run.font_id
                && (last.font_size_pt - run.font_size_pt).abs() < 0.001
                && (last.baseline_shift_pt - run.baseline_shift_pt).abs() < 0.01
                && (last.letter_spacing_pt - run.letter_spacing_pt).abs() < 0.001
                && last.color == run.color
                && last.paint == run.paint
                && last.href == run.href
                && last.underline == run.underline
                && last.line_through == run.line_through
                && last.inline_bg == run.inline_bg
                && last.inline_border == run.inline_border
            {
                last.text.push_str(&run.text);
                let mut shaped = fonts.shape_run(last.font_id, &last.text, last.font_size_pt);
                last.advance_pt = apply_letter_spacing(
                    &mut shaped.glyphs,
                    shaped.advance_pt,
                    last.letter_spacing_pt,
                );
                last.glyphs = shaped.glyphs;
            } else {
                merged.push(run);
            }
        }
        // JLREQ §3.1.5: half-width line-start opening bracket kerning (行頭始め括弧半角起こし)
        // on wrapped prose lines (skip preserve_whitespace / <pre> blocks).
        if self.spacing.is_some() && !self.has_preserve_ws {
            adjust_japanese_runs(&mut merged, self.limit);
        } else if trim_end
            && !self.has_preserve_ws
            && let Some(first_run) = merged.first_mut()
            && first_run.inline_math.is_none()
            && first_run.inline_ruby.is_none()
            && !first_run.text.is_empty()
        {
            let clusters = crate::ja::iter_ivs_clusters(&first_run.text);
            if clusters.len() == first_run.glyphs.len() {
                let leading_open = clusters
                    .iter()
                    .take_while(|c| crate::ja::is_jlreq_opening_bracket(c.base))
                    .count();
                for g in first_run.glyphs.iter_mut().take(leading_open) {
                    let trim = (first_run.font_size_pt * 0.5)
                        .min((g.x_advance_pt - first_run.font_size_pt * 0.5).max(0.0));
                    if trim > 0.0 {
                        g.x_offset_pt -= trim;
                        g.x_advance_pt -= trim;
                        first_run.advance_pt = (first_run.advance_pt - trim).max(0.0);
                    }
                }
            }
        }
        let mut cur_x = 0.0_f32;
        for r in &mut merged {
            r.inline_offset_pt = cur_x;
            cur_x += r.advance_pt;
        }
        ShapedLine {
            runs: merged,
            inline_size_pt: cur_x,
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
            underline: false,
            line_through: false,
            inline_bg: None,
            inline_border: None,
            letter_spacing_pt: 0.0,
            inline_math: None,
            inline_ruby: None,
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
    layout_inline_spans_with_last(
        spans,
        max_inline_pt,
        align,
        TextAlignLast::Auto,
        line_height_override,
        fonts,
    )
}

/// Extended layout options for horizontal inline flow.
#[derive(Debug, Clone, Copy, Default)]
pub struct InlineLayoutOptions {
    /// Primary line alignment (`text-align`).
    pub align: TextAlign,
    /// Last-line alignment (`text-align-last`).
    pub align_last: TextAlignLast,
    /// Optional line-height multiplier override relative to font size.
    pub line_height_override: Option<f32>,
    /// First-line indentation along the inline axis in points (`text-indent`).
    pub first_line_indent_pt: f32,
}

/// Lay out horizontal [`InlineSpan`] items with explicit `text-align-last` control for justification.
pub fn layout_inline_spans_with_last(
    spans: &[InlineSpan],
    max_inline_pt: f32,
    align: TextAlign,
    align_last: TextAlignLast,
    line_height_override: Option<f32>,
    fonts: &FontBundle,
) -> Vec<ShapedLine> {
    layout_inline_spans_with_options(
        spans,
        max_inline_pt,
        InlineLayoutOptions {
            align,
            align_last,
            line_height_override,
            first_line_indent_pt: 0.0,
        },
        fonts,
    )
}

/// Lay out horizontal [`InlineSpan`] items with full alignment, line-height, and first-line indent options.
pub fn layout_inline_spans_with_options(
    spans: &[InlineSpan],
    max_inline_pt: f32,
    opts: InlineLayoutOptions,
    fonts: &FontBundle,
) -> Vec<ShapedLine> {
    layout_inline_spans_with_break(spans, max_inline_pt, opts, LineBreak::Auto, fonts)
}

/// Lay out styled text with CSS line breaking across inline style boundaries.
pub fn layout_inline_spans_with_break(
    spans: &[InlineSpan],
    max_inline_pt: f32,
    opts: InlineLayoutOptions,
    line_break: LineBreak,
    fonts: &FontBundle,
) -> Vec<ShapedLine> {
    use icu_segmenter::options::{LineBreakOptions, LineBreakStrictness};
    let mut options = LineBreakOptions::default();
    options.strictness = Some(match line_break {
        LineBreak::Anywhere => LineBreakStrictness::Anywhere,
        LineBreak::Normal => LineBreakStrictness::Normal,
        LineBreak::Loose => LineBreakStrictness::Loose,
        LineBreak::Auto | LineBreak::Strict => LineBreakStrictness::Strict,
    });
    if fonts.is_empty() || spans.is_empty() {
        return Vec::new();
    }
    let max_w = max_inline_pt.max(12.0);
    let indent = opts.first_line_indent_pt.clamp(-max_w, max_w * 0.5);
    let first_max_w = (max_w - indent).max(12.0);
    let align = opts.align;
    let align_last = opts.align_last;
    let line_height_override = opts.line_height_override;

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
    #[cfg(feature = "sea-line-break")]
    let segmenter = LineSegmenter::new_auto(options);
    #[cfg(not(feature = "sea-line-break"))]
    let segmenter = LineSegmenter::new_for_non_complex_scripts(options);
    let mut lines = Vec::new();
    let mut forced_break_indices = Vec::new();
    let mut cur = PendingLine::new(line_break == LineBreak::Strict, first_max_w);

    let flush_line = |cur: &mut PendingLine,
                      lines: &mut Vec<ShapedLine>,
                      forced: &mut Vec<usize>,
                      trim_end: bool,
                      is_hard_break: bool| {
        if !cur.is_empty() {
            let finished = std::mem::replace(cur, PendingLine::new(cur.spacing.is_some(), max_w));
            if is_hard_break {
                forced.push(lines.len());
            }
            lines.push(finished.finish(trim_end, fonts));
        }
    };

    let mut iter = spans.iter().peekable();
    while let Some(span) = iter.next() {
        if let Some(ref ruby) = span.inline_ruby {
            let ruby_box = layout_horizontal_ruby(ruby, span, fonts);
            if ruby_box.width_pt <= 0.0 && ruby_box.base_runs.is_empty() {
                continue;
            }
            let cur_max_w = if lines.is_empty() { first_max_w } else { max_w };
            if !cur.is_empty() && cur.cursor_x + ruby_box.width_pt > cur_max_w {
                flush_line(&mut cur, &mut lines, &mut forced_break_indices, true, false);
            }
            if let Some(spacing) = &mut cur.spacing {
                spacing.previous = Some((' ', 0.));
            }
            cur.push_ruby_box(ruby_box, span, line_height_override);
            continue;
        }
        if let Some(ref math_node) = span.inline_math {
            let env = crate::math::MathEnv {
                base_font_size_pt: span.font_size_pt.clamp(6.0, 48.0),
                display_style: false,
                script_level: 0,
                cramped: false,
                color: span.effective_paint(),
                font_family: span.font_family.clone(),
                variant: None,
                background: None,
            };
            let mut math = crate::math::layout_math(math_node, &env, fonts);
            if math.width_pt <= 0.0 && math.primitives.is_empty() {
                continue;
            }
            let cur_max_w = if lines.is_empty() { first_max_w } else { max_w };
            if !cur.is_empty() && cur.cursor_x + math.width_pt > cur_max_w {
                flush_line(&mut cur, &mut lines, &mut forced_break_indices, true, false);
            }
            let avail = if lines.is_empty() { first_max_w } else { max_w };
            if math.width_pt > avail && avail > 12.0 {
                math.scale(avail / math.width_pt);
            }
            if let Some(spacing) = &mut cur.spacing {
                spacing.previous = Some((' ', 0.));
            }
            cur.push_math_box(math, span, line_height_override);
            continue;
        }
        if span.preserve_whitespace {
            let mut segments = span.text.split('\n').peekable();
            while let Some(seg) = segments.next() {
                if !seg.is_empty() {
                    place_text_chunk(
                        seg,
                        &[(seg.len(), span)],
                        max_w,
                        first_max_w,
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
                            .select_font_for_char_family(
                                ' ',
                                span.font_family.as_deref(),
                                span.bold,
                                span.italic,
                                span.mono,
                            )
                            .unwrap_or(FontId(0));
                        let m = fonts.metrics(fid, span.font_size_pt);
                        let lh = line_height_override
                            .map(|mult| span.font_size_pt * mult)
                            .unwrap_or(m.line_height_pt);
                        forced_break_indices.push(lines.len());
                        lines.push(ShapedLine {
                            runs: Vec::new(),
                            inline_size_pt: 0.0,
                            ascent_pt: m.ascent_pt,
                            descent_pt: m.descent_pt,
                            line_height_pt: lh,
                            footnote_calls: Vec::new(),
                        });
                    } else {
                        flush_line(&mut cur, &mut lines, &mut forced_break_indices, false, true);
                    }
                }
            }
        } else {
            // Shape with each original style, but find soft breaks on the whole
            // text. In particular an amendment underline must not strand a 。.
            let mut text = collapse_whitespace(&span.text);
            let mut styles = vec![(text.len(), span)];
            while let Some(next) = iter.next_if(|s| {
                !s.preserve_whitespace && s.inline_math.is_none() && s.inline_ruby.is_none()
            }) {
                text.push_str(&collapse_whitespace(&next.text));
                styles.push((text.len(), next));
            }
            if !text.is_empty() {
                place_text_chunk(
                    &text,
                    &styles,
                    max_w,
                    first_max_w,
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

    flush_line(&mut cur, &mut lines, &mut forced_break_indices, true, true);

    let last_idx = lines.len().saturating_sub(1);
    for (idx, line) in lines.iter_mut().enumerate() {
        let is_last = idx == last_idx || forced_break_indices.contains(&idx);
        let eff_align = if is_last {
            resolve_last_line_align(align, align_last)
        } else {
            align
        };
        let force_justify = is_last && align_last == TextAlignLast::Justify;
        let line_indent = if idx == 0 { indent } else { 0.0 };
        let avail_w = (max_w - line_indent).max(12.0);
        apply_line_alignment(line, avail_w, eff_align, force_justify);
        if line_indent != 0.0 {
            for r in &mut line.runs {
                r.inline_offset_pt += line_indent;
            }
            line.inline_size_pt = (line.inline_size_pt + line_indent).max(0.0);
        }
    }
    lines
}

fn measure_run_width(fid: FontId, text: &str, span: &InlineSpan, fonts: &FontBundle) -> f32 {
    let shaped = fonts.shape_run(fid, text, span.font_size_pt);
    if span.letter_spacing_pt.abs() <= 0.001 || shaped.glyphs.is_empty() {
        shaped.advance_pt
    } else {
        shaped
            .glyphs
            .iter()
            .map(|g| (g.x_advance_pt + span.letter_spacing_pt).max(0.0))
            .sum()
    }
}

#[allow(clippy::too_many_arguments)]
fn place_text_chunk(
    text: &str,
    styles: &[(usize, &InlineSpan)],
    max_w: f32,
    first_max_w: f32,
    line_height_override: Option<f32>,
    fonts: &FontBundle,
    segmenter: &icu_segmenter::LineSegmenterBorrowed<'_>,
    cur: &mut PendingLine,
    lines: &mut Vec<ShapedLine>,
    preserve_ws: bool,
) {
    let mut start = 0;
    let mut style_index = 0;
    for end in segmenter.segment_str(text).skip(1) {
        let mut runs = Vec::new();
        let mut width = 0.0;
        while start < end {
            while styles[style_index].0 <= start {
                style_index += 1;
            }
            let (limit, span) = styles[style_index];
            let mut piece = &text[start..end.min(limit)];
            start = end.min(limit);
            if !preserve_ws && cur.is_empty() && runs.is_empty() {
                piece = piece.trim_start_matches(' ');
            }
            for (fid, part) in split_by_font(
                piece,
                span.font_family.as_deref(),
                span.bold,
                span.italic,
                span.mono,
                fonts,
            ) {
                width += measure_run_width(fid, part, span, fonts);
                runs.push((fid, part, span));
            }
        }
        let available = if lines.is_empty() { first_max_w } else { max_w };
        let adjustment = |state: Option<JapaneseSpacing>| {
            let Some(mut trial) = state.filter(|_| !preserve_ws) else {
                return 0.;
            };
            let before = trial.delta;
            for &(_, part, span) in &runs {
                for c in part.chars() {
                    trial.consume(c, span.font_size_pt);
                }
            }
            trial.delta - before - trial.elastic - trial.end_space()
        };
        if !cur.is_empty() && cur.cursor_x + width + adjustment(cur.spacing) > available + 0.001 {
            let finished = std::mem::replace(cur, PendingLine::new(cur.spacing.is_some(), max_w));
            lines.push(finished.finish(!preserve_ws, fonts));
        }
        let available = if lines.is_empty() { first_max_w } else { max_w };
        let fits = width + adjustment(cur.spacing) <= available + 0.001;
        for (fid, mut s, span) in runs {
            if !preserve_ws && cur.is_empty() {
                s = s.trim_start_matches(' ');
            }
            if s.is_empty() {
                continue;
            }
            if fits {
                cur.push_run(s, fid, span, fonts, line_height_override);
                continue;
            }
            // Emergency wrapping for oversized words must preserve IVS and combining marks.
            let mut chunk_start = 0;
            let mut ci = 0;
            for next_end in icu_segmenter::GraphemeClusterSegmenter::new()
                .segment_str(s)
                .skip(1)
            {
                let limit = if lines.is_empty() { first_max_w } else { max_w };
                let candidate = &s[chunk_start..next_end];
                if cur.cursor_x + measure_run_width(fid, candidate, span, fonts) > limit
                    && (ci > chunk_start || !cur.is_empty())
                {
                    if ci > chunk_start {
                        cur.push_run(&s[chunk_start..ci], fid, span, fonts, line_height_override);
                        chunk_start = ci;
                    }
                    let finished =
                        std::mem::replace(cur, PendingLine::new(cur.spacing.is_some(), max_w));
                    lines.push(finished.finish(false, fonts));
                }
                ci = next_end;
            }
            if chunk_start < s.len() {
                cur.push_run(&s[chunk_start..], fid, span, fonts, line_height_override);
            }
        }
    }
}

struct RubyPartStyle<'a> {
    font_size_pt: f32,
    font_family: Option<&'a str>,
    bold: bool,
    italic: bool,
    mono: bool,
    color: &'a PaintColor,
    letter_spacing_pt: f32,
}

fn shape_ruby_part(
    text: &str,
    style: &RubyPartStyle<'_>,
    fonts: &FontBundle,
) -> (Vec<HorizontalRubyRun>, f32, f32, f32) {
    let mut runs = Vec::new();
    let mut total_w = 0.0_f32;
    let mut max_ascent = 0.0_f32;
    let mut max_descent = 0.0_f32;
    for (fid, seg) in split_by_font(
        text,
        style.font_family,
        style.bold,
        style.italic,
        style.mono,
        fonts,
    ) {
        let mut shaped = fonts.shape_run(fid, seg, style.font_size_pt);
        let adv = apply_letter_spacing(
            &mut shaped.glyphs,
            shaped.advance_pt,
            style.letter_spacing_pt,
        );
        let m = fonts.metrics(fid, style.font_size_pt);
        max_ascent = max_ascent.max(m.ascent_pt);
        max_descent = max_descent.max(m.descent_pt);
        runs.push(HorizontalRubyRun {
            font_id: fid,
            font_size_pt: style.font_size_pt,
            color: style.color.clone(),
            text: seg.to_owned(),
            glyphs: shaped.glyphs,
            x_pt: total_w,
            y_offset_pt: 0.0,
            advance_pt: adv,
        });
        total_w += adv;
    }
    if max_ascent <= 0.0 {
        max_ascent = style.font_size_pt * 0.85;
    }
    if max_descent <= 0.0 {
        max_descent = style.font_size_pt * 0.25;
    }
    (runs, total_w, max_ascent, max_descent)
}

/// Position and optionally distribute glyphs inside `runs` across `target_w` according to `align`.
/// Returns `(visual_start_x, visual_span_width)`.
fn distribute_ruby_runs(
    runs: &mut [HorizontalRubyRun],
    target_w: f32,
    align: RubyAlign,
) -> (f32, f32) {
    let natural_w: f32 = runs.iter().map(|r| r.advance_pt).sum();
    if target_w <= natural_w + 0.001 || runs.is_empty() {
        let mut x = 0.0_f32;
        for r in runs.iter_mut() {
            r.x_pt = x;
            x += r.advance_pt;
        }
        return (0.0, natural_w);
    }
    let slack = target_w - natural_w;
    let total_glyphs: usize = runs.iter().map(|r| r.glyphs.len()).sum();
    match align {
        RubyAlign::Start => {
            let mut x = 0.0_f32;
            for r in runs.iter_mut() {
                r.x_pt = x;
                x += r.advance_pt;
            }
            (0.0, natural_w)
        }
        RubyAlign::Center => {
            let lead = slack * 0.5;
            let mut x = lead;
            for r in runs.iter_mut() {
                r.x_pt = x;
                x += r.advance_pt;
            }
            (lead, natural_w)
        }
        RubyAlign::SpaceBetween => {
            if total_glyphs <= 1 {
                let lead = slack * 0.5;
                let mut x = lead;
                for r in runs.iter_mut() {
                    r.x_pt = x;
                    x += r.advance_pt;
                }
                return (lead, natural_w);
            }
            let extra = slack / (total_glyphs - 1) as f32;
            let mut idx = 0usize;
            let mut x = 0.0_f32;
            for r in runs.iter_mut() {
                r.x_pt = x;
                for g in &mut r.glyphs {
                    if idx + 1 < total_glyphs {
                        g.x_advance_pt += extra;
                        r.advance_pt += extra;
                    }
                    idx += 1;
                }
                x += r.advance_pt;
            }
            (0.0, x)
        }
        RubyAlign::SpaceAround => {
            if total_glyphs == 0 {
                return (0.0, 0.0);
            }
            let extra = slack / total_glyphs as f32;
            let lead = extra * 0.5;
            let mut idx = 0usize;
            let mut x = lead;
            for r in runs.iter_mut() {
                r.x_pt = x;
                for g in &mut r.glyphs {
                    if idx + 1 < total_glyphs {
                        g.x_advance_pt += extra;
                        r.advance_pt += extra;
                    }
                    idx += 1;
                }
                x += r.advance_pt;
            }
            (lead, (x - lead).max(natural_w))
        }
    }
}

/// Lay out a horizontal 2-tier ruby annotation box (`<ruby><rb>...</rb><rt>...</rt></ruby>`).
pub fn layout_horizontal_ruby(
    ruby: &InlineRuby,
    span: &InlineSpan,
    fonts: &FontBundle,
) -> HorizontalRubyBox {
    let base_fs = span.font_size_pt.max(4.0);
    let ruby_fs = (base_fs * 0.5).max(4.5);
    let base_paint = span.effective_paint();
    let ruby_paint = ruby
        .ruby_paint
        .clone()
        .unwrap_or(PaintColor::Rgba(ruby.ruby_color));

    let (mut base_runs, base_w, base_ascent, base_descent) = shape_ruby_part(
        &ruby.base_text,
        &RubyPartStyle {
            font_size_pt: base_fs,
            font_family: span.font_family.as_deref(),
            bold: span.bold,
            italic: span.italic,
            mono: span.mono,
            color: &base_paint,
            letter_spacing_pt: span.letter_spacing_pt,
        },
        fonts,
    );
    let (mut ruby_runs, ruby_w, ruby_ascent, ruby_descent) = shape_ruby_part(
        &ruby.ruby_text,
        &RubyPartStyle {
            font_size_pt: ruby_fs,
            font_family: span.font_family.as_deref(),
            bold: false,
            italic: false,
            mono: false,
            color: &ruby_paint,
            letter_spacing_pt: 0.0,
        },
        fonts,
    );

    let box_w = base_w.max(ruby_w);
    let base_align = if base_w < box_w {
        RubyAlign::SpaceAround
    } else {
        RubyAlign::Start
    };
    let (base_start_x_pt, base_width_pt) = distribute_ruby_runs(&mut base_runs, box_w, base_align);
    let (ruby_start_x_pt, ruby_width_pt) = distribute_ruby_runs(&mut ruby_runs, box_w, ruby.align);

    let gap = (base_fs * 0.08).max(0.6);
    let (ruby_y, ascent_pt, descent_pt) = match ruby.position {
        RubyPosition::Over => (
            -(base_ascent + gap + ruby_descent),
            base_ascent + gap + ruby_descent + ruby_ascent,
            base_descent,
        ),
        RubyPosition::Under => (
            base_descent + gap + ruby_ascent,
            base_ascent,
            base_descent + gap + ruby_ascent + ruby_descent,
        ),
    };
    for rr in &mut ruby_runs {
        rr.y_offset_pt = ruby_y;
    }

    HorizontalRubyBox {
        base_runs,
        ruby_runs,
        width_pt: box_w,
        ascent_pt,
        descent_pt,
        base_start_x_pt,
        base_width_pt,
        ruby_start_x_pt,
        ruby_width_pt,
        position: ruby.position,
        align: ruby.align,
    }
}

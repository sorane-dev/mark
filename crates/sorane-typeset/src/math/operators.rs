// SPDX-License-Identifier: MIT OR Apache-2.0

//! MathML operator classification, spacing, Mathematical Alphanumeric fallbacks,
//! stretchy vector delimiters, and horizontal braces.

use crate::{
    font::{FontBundle, FontId, ShapedGlyph},
    inline::PaintColor,
};

use super::{
    MathAttrs, MathBox, MathNode, MathPathCmd, MathPrimitive, opentype::OpenTypeMathTable,
};

/// Attempt to select a native OpenType `MATH` vertical variant glyph for a delimiter or large
/// operator whose advance matches `target_h_pt`.
///
/// For display large operators (`require_min_height = true`), selects the first variant distinct
/// from the base glyph whose advance meets or exceeds `target_h_pt`.
/// For stretchy delimiters (`require_min_height = false`), selects the smallest variant within
/// `[target_h_pt * 0.90, target_h_pt * 1.18]` so tall matrix brackets without matching glyph
/// variants fall back cleanly to crisp Bezier vector paths.
#[allow(clippy::too_many_arguments)]
pub(super) fn try_opentype_vertical_variant(
    op_text: &str,
    target_h_pt: f32,
    fs: f32,
    axis_pt: f32,
    color: &PaintColor,
    fonts: &FontBundle,
    math_font_id: Option<FontId>,
    table: Option<&OpenTypeMathTable>,
    require_min_height: bool,
) -> Option<MathBox> {
    let fid = math_font_id?;
    let tbl = table?;
    let ch = op_text
        .chars()
        .next()
        .filter(|_| op_text.chars().count() == 1)?;
    let base_gid = fonts.glyph_id_for_char(fid, ch)?;
    let variants = tbl.vertical_variants(base_gid);
    if variants.is_empty() {
        return None;
    }

    let chosen = if require_min_height {
        variants
            .iter()
            .find(|v| v.variant_glyph != base_gid && v.advance_measurement_em * fs >= target_h_pt)?
    } else {
        let min_h = target_h_pt * 0.90;
        let max_h = target_h_pt * 1.18;
        variants.iter().find(|v| {
            let h = v.advance_measurement_em * fs;
            v.variant_glyph != base_gid && h >= min_h && h <= max_h
        })?
    };

    let (adv_pt, asc_pt, desc_pt) =
        fonts.glyph_advance_and_bounds_pt(fid, chosen.variant_glyph, fs)?;
    let glyph_mid = (asc_pt - desc_pt) * 0.5;
    let baseline_y = glyph_mid - axis_pt;
    let mut b = MathBox {
        width_pt: adv_pt.max(0.0),
        ascent_pt: (asc_pt - baseline_y).max(0.0),
        descent_pt: (desc_pt + baseline_y).max(0.0),
        primitives: vec![MathPrimitive::TextRun {
            x: 0.0,
            baseline_y,
            font_id: fid,
            font_size_pt: fs,
            color: color.clone(),
            text: op_text.to_owned(),
            glyphs: vec![ShapedGlyph {
                glyph_id: u32::from(chosen.variant_glyph),
                cluster: 0,
                x_advance_pt: adv_pt,
                y_advance_pt: 0.0,
                x_offset_pt: 0.0,
                y_offset_pt: 0.0,
            }],
            advance_pt: adv_pt,
        }],
    };
    if b.ascent_pt + b.descent_pt <= 0.0 {
        b.ascent_pt = target_h_pt * 0.5 + axis_pt;
        b.descent_pt = (target_h_pt * 0.5 - axis_pt).max(0.0);
    }
    Some(b)
}

pub(super) fn is_greek_letter(ch: char) -> bool {
    matches!(ch, '\u{0391}'..='\u{03A9}' | '\u{03B1}'..='\u{03C9}' | '\u{03D1}' | '\u{03D5}' | '\u{03D6}' | '\u{03F0}' | '\u{03F1}' | '\u{03F5}')
}

/// Map a Plane-1 Mathematical Alphanumeric Symbol (or BMP math letter hole) to
/// `(base_char, bold, italic, mono)` when the font bundle lacks the original codepoint.
pub(super) fn map_math_alphanumeric(ch: char) -> Option<(char, bool, bool, bool)> {
    let cp = ch as u32;
    let ascii_az = |offset: u32| -> Option<char> {
        if offset < 26 {
            char::from_u32('A' as u32 + offset)
        } else if offset < 52 {
            char::from_u32('a' as u32 + (offset - 26))
        } else {
            None
        }
    };
    let greek_map = |offset: u32| -> Option<char> {
        match offset {
            0..=16 => char::from_u32(0x0391 + offset),         // Α..Ρ
            17 => Some('\u{03F4}'),                            // ϴ
            18..=24 => char::from_u32(0x03A3 + (offset - 18)), // Σ..Ω
            25 => Some('\u{2207}'),                            // ∇
            26..=50 => char::from_u32(0x03B1 + (offset - 26)), // α..ω
            51 => Some('\u{2202}'),                            // ∂
            52 => Some('\u{03F5}'),                            // ϵ
            53 => Some('\u{03D1}'),                            // ϑ
            54 => Some('\u{03F0}'),                            // ϰ
            55 => Some('\u{03D5}'),                            // ϕ
            56 => Some('\u{03F1}'),                            // ϱ
            57 => Some('\u{03D6}'),                            // ϖ
            _ => None,
        }
    };

    // Mathematical Latin blocks (52 chars each).
    match cp {
        0x210E => Some(('h', false, true, false)), // Planck constant ℎ
        0x210B => Some(('H', false, false, false)),
        0x210C => Some(('H', false, false, false)),
        0x210D => Some(('H', true, false, false)),
        0x2110 => Some(('I', false, false, false)),
        0x2111 => Some(('I', false, false, false)),
        0x2112 => Some(('L', false, false, false)),
        0x2113 => Some(('l', false, true, false)),
        0x2115 => Some(('N', true, false, false)),
        0x2119 => Some(('P', true, false, false)),
        0x211A => Some(('Q', true, false, false)),
        0x211B => Some(('R', false, false, false)),
        0x211C => Some(('R', false, false, false)),
        0x211D => Some(('R', true, false, false)),
        0x2124 => Some(('Z', true, false, false)),
        0x2128 => Some(('Z', false, false, false)),
        0x212C => Some(('B', false, false, false)),
        0x212D => Some(('C', false, false, false)),
        0x212F => Some(('e', false, true, false)),
        0x2130 => Some(('E', false, false, false)),
        0x2131 => Some(('F', false, false, false)),
        0x2133 => Some(('M', false, false, false)),
        0x2134 => Some(('o', false, true, false)),
        0x2102 => Some(('C', true, false, false)),
        0x210A => Some(('g', false, true, false)),
        0x1D400..=0x1D433 => ascii_az(cp - 0x1D400).map(|c| (c, true, false, false)),
        0x1D434..=0x1D467 => ascii_az(cp - 0x1D434).map(|c| (c, false, true, false)),
        0x1D468..=0x1D49B => ascii_az(cp - 0x1D468).map(|c| (c, true, true, false)),
        0x1D49C..=0x1D4CF => ascii_az(cp - 0x1D49C).map(|c| (c, false, true, false)),
        0x1D4D0..=0x1D503 => ascii_az(cp - 0x1D4D0).map(|c| (c, true, true, false)),
        0x1D504..=0x1D537 => ascii_az(cp - 0x1D504).map(|c| (c, false, false, false)),
        0x1D538..=0x1D56B => ascii_az(cp - 0x1D538).map(|c| (c, true, false, false)),
        0x1D56C..=0x1D59F => ascii_az(cp - 0x1D56C).map(|c| (c, true, false, false)),
        0x1D5A0..=0x1D5D3 => ascii_az(cp - 0x1D5A0).map(|c| (c, false, false, false)),
        0x1D5D4..=0x1D607 => ascii_az(cp - 0x1D5D4).map(|c| (c, true, false, false)),
        0x1D608..=0x1D63B => ascii_az(cp - 0x1D608).map(|c| (c, false, true, false)),
        0x1D63C..=0x1D66F => ascii_az(cp - 0x1D63C).map(|c| (c, true, true, false)),
        0x1D670..=0x1D6A3 => ascii_az(cp - 0x1D670).map(|c| (c, false, false, true)),
        0x1D6A4 => Some(('ı', false, true, false)),
        0x1D6A5 => Some(('ȷ', false, true, false)),
        // Mathematical Greek blocks (58 chars each).
        0x1D6A8..=0x1D6E1 => greek_map(cp - 0x1D6A8).map(|c| (c, true, false, false)),
        0x1D6E2..=0x1D71B => greek_map(cp - 0x1D6E2).map(|c| (c, false, true, false)),
        0x1D71C..=0x1D755 => greek_map(cp - 0x1D71C).map(|c| (c, true, true, false)),
        0x1D756..=0x1D78F => greek_map(cp - 0x1D756).map(|c| (c, true, false, false)),
        0x1D790..=0x1D7C9 => greek_map(cp - 0x1D790).map(|c| (c, true, true, false)),
        0x1D7CA => Some(('Ϝ', true, false, false)),
        0x1D7CB => Some(('ϝ', true, false, false)),
        // Mathematical digits (10 chars each).
        0x1D7CE..=0x1D7D7 => {
            char::from_u32('0' as u32 + (cp - 0x1D7CE)).map(|c| (c, true, false, false))
        }
        0x1D7D8..=0x1D7E1 => {
            char::from_u32('0' as u32 + (cp - 0x1D7D8)).map(|c| (c, true, false, false))
        }
        0x1D7E2..=0x1D7EB => {
            char::from_u32('0' as u32 + (cp - 0x1D7E2)).map(|c| (c, false, false, false))
        }
        0x1D7EC..=0x1D7F5 => {
            char::from_u32('0' as u32 + (cp - 0x1D7EC)).map(|c| (c, true, false, false))
        }
        0x1D7F6..=0x1D7FF => {
            char::from_u32('0' as u32 + (cp - 0x1D7F6)).map(|c| (c, false, false, true))
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Operators, <mrow>, stretchy fences, and <mfenced>
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OpClass {
    Relation,
    Binary,
    Punctuation,
    OpenFence,
    CloseFence,
    BarFence,
    LargeOp,
    Other,
}

pub(super) fn classify_op(op: &str, attrs: &MathAttrs) -> OpClass {
    if attrs
        .get("largeop")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
    {
        return OpClass::LargeOp;
    }
    match op {
        "=" | "<" | ">" | "≤" | "≥" | "≠" | "≈" | "≡" | "∼" | "≃" | "≅" | "∝" | "∈" | "∉" | "⊂"
        | "⊃" | "⊆" | "⊇" | "→" | "←" | "↔" | "⇒" | "⇐" | "⇔" | "↦" | "⟶" | "⟵" | "⟹" | "⟺"
        | "≪" | "≫" | "⊥" | "∥" | ":=" | "≔" => OpClass::Relation,
        "+" | "-" | "−" | "±" | "∓" | "×" | "÷" | "·" | "⋅" | "∗" | "∘" | "⊗" | "⊕" | "∧" | "∨"
        | "∪" | "∩" | "∖" | "⋆" => OpClass::Binary,
        "," | ";" | ":" => OpClass::Punctuation,
        "(" | "[" | "{" | "⟨" | "⌈" | "⌊" | "〈" | "⟪" => OpClass::OpenFence,
        ")" | "]" | "}" | "⟩" | "⌉" | "⌋" | "〉" | "⟫" => OpClass::CloseFence,
        "|" | "‖" => OpClass::BarFence,
        "∑" | "∏" | "∐" | "∫" | "∬" | "∭" | "∮" | "⋃" | "⋂" | "⨁" | "⨂" | "⋁" | "⋀" => {
            OpClass::LargeOp
        }
        _ => OpClass::Other,
    }
}

pub(super) fn is_integral_op(op: &str) -> bool {
    matches!(op, "∫" | "∬" | "∭" | "∮" | "∯" | "∰")
}

pub(super) fn is_stretchy_fence_str(op: &str) -> bool {
    matches!(
        op,
        "(" | ")"
            | "["
            | "]"
            | "{"
            | "}"
            | "|"
            | "‖"
            | "⟨"
            | "⟩"
            | "⌈"
            | "⌉"
            | "⌊"
            | "⌋"
            | "〈"
            | "〉"
    )
}

pub(super) fn normalize_op_text(raw: &str, fonts: &FontBundle) -> String {
    let t = raw.trim();
    if t == "-" && fonts.has_any_face_covering('\u{2212}') {
        "\u{2212}".to_owned()
    } else if t == "〈" && !fonts.has_any_face_covering('〈') && fonts.has_any_face_covering('⟨')
    {
        "⟨".to_owned()
    } else if t == "〉" && !fonts.has_any_face_covering('〉') && fonts.has_any_face_covering('⟩')
    {
        "⟩".to_owned()
    } else {
        t.to_owned()
    }
}

pub(super) fn parse_math_len(raw: &str, fs: f32) -> Option<f32> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    match lower.as_str() {
        "zero" => return Some(0.0),
        "veryverythinmathspace" => return Some(fs / 18.0),
        "verythinmathspace" => return Some(fs * 2.0 / 18.0),
        "thinmathspace" => return Some(fs * 3.0 / 18.0),
        "mediummathspace" => return Some(fs * 4.0 / 18.0),
        "thickmathspace" => return Some(fs * 5.0 / 18.0),
        "verythickmathspace" => return Some(fs * 6.0 / 18.0),
        "veryverythickmathspace" => return Some(fs * 7.0 / 18.0),
        "negativeveryverythinmathspace" => return Some(-fs / 18.0),
        "negativeverythinmathspace" => return Some(-fs * 2.0 / 18.0),
        "negativethinmathspace" => return Some(-fs * 3.0 / 18.0),
        "negativemediummathspace" => return Some(-fs * 4.0 / 18.0),
        "negativethickmathspace" => return Some(-fs * 5.0 / 18.0),
        "negativeverythickmathspace" => return Some(-fs * 6.0 / 18.0),
        "negativeveryverythickmathspace" => return Some(-fs * 7.0 / 18.0),
        _ => {}
    }
    if let Some(mu) = lower.strip_suffix("mu") {
        let v = mu.trim().parse::<f32>().ok()?;
        return v.is_finite().then_some(v * fs / 18.0);
    }
    if let Some(ex) = lower.strip_suffix("ex") {
        let v = ex.trim().parse::<f32>().ok()?;
        return v.is_finite().then_some(v * fs * 0.5);
    }
    if let Some(em) = lower.strip_suffix("em") {
        let v = em.trim().parse::<f32>().ok()?;
        return v.is_finite().then_some(v * fs);
    }
    if let Some(pt) = lower.strip_suffix("pt") {
        let v = pt.trim().parse::<f32>().ok()?;
        return v.is_finite().then_some(v);
    }
    if let Some(px) = lower.strip_suffix("px") {
        let v = px.trim().parse::<f32>().ok()?;
        return v.is_finite().then_some(v * 0.75);
    }
    if let Some(pct) = lower.strip_suffix('%') {
        let v = pct.trim().parse::<f32>().ok()?;
        return v.is_finite().then_some(v * 0.01 * fs);
    }
    lower.parse::<f32>().ok().filter(|v| v.is_finite())
}

pub(super) fn op_spacing(
    class: OpClass,
    is_prefix: bool,
    attrs: &MathAttrs,
    fs: f32,
) -> (f32, f32) {
    let (def_l, def_r) = match class {
        OpClass::Relation => (fs * 0.28, fs * 0.28),
        OpClass::Binary if is_prefix => (0.0, fs * 0.04),
        OpClass::Binary => (fs * 0.22, fs * 0.22),
        OpClass::Punctuation => (0.0, fs * 0.17),
        OpClass::OpenFence => (0.0, fs * 0.03),
        OpClass::CloseFence => (fs * 0.03, 0.0),
        OpClass::BarFence => (fs * 0.06, fs * 0.06),
        OpClass::LargeOp => (fs * 0.08, fs * 0.16),
        OpClass::Other => (0.0, 0.0),
    };
    let l = attrs
        .get("lspace")
        .and_then(|v| parse_math_len(v, fs))
        .unwrap_or(def_l)
        .max(0.0);
    let r = attrs
        .get("rspace")
        .and_then(|v| parse_math_len(v, fs))
        .unwrap_or(def_r)
        .max(0.0);
    (l, r)
}

pub(super) fn is_prefix_context(prev_class: Option<OpClass>) -> bool {
    matches!(
        prev_class,
        None | Some(
            OpClass::Relation
                | OpClass::Binary
                | OpClass::Punctuation
                | OpClass::OpenFence
                | OpClass::LargeOp
        )
    )
}

pub(super) fn build_stretchy_delimiter(
    op: &str,
    top_y: f32,
    bot_y: f32,
    fs: f32,
    color: &PaintColor,
) -> MathBox {
    let h = (bot_y - top_y).max(fs);
    let mid_y = (top_y + bot_y) * 0.5;
    let sw = (fs * 0.068).clamp(0.55, 1.35);
    let pad = sw * 0.6;
    let mut cmds = Vec::new();
    let w = match op {
        "(" => {
            let dw = (fs * 0.34).max(h * 0.09).min(fs * 0.62);
            let x_right = dw + pad;
            let x_left = pad + sw * 0.5;
            cmds.push(MathPathCmd::MoveTo {
                x: x_right,
                y: top_y,
            });
            cmds.push(MathPathCmd::CubicTo {
                cx1: x_left,
                cy1: top_y + h * 0.22,
                cx2: x_left,
                cy2: bot_y - h * 0.22,
                x: x_right,
                y: bot_y,
            });
            dw + pad * 2.0
        }
        ")" => {
            let dw = (fs * 0.34).max(h * 0.09).min(fs * 0.62);
            let x_left = pad;
            let x_right = dw + pad - sw * 0.5;
            cmds.push(MathPathCmd::MoveTo {
                x: x_left,
                y: top_y,
            });
            cmds.push(MathPathCmd::CubicTo {
                cx1: x_right,
                cy1: top_y + h * 0.22,
                cx2: x_right,
                cy2: bot_y - h * 0.22,
                x: x_left,
                y: bot_y,
            });
            dw + pad * 2.0
        }
        "[" => {
            let dw = (fs * 0.28).max(2.6);
            cmds.push(MathPathCmd::MoveTo {
                x: pad + dw,
                y: top_y,
            });
            cmds.push(MathPathCmd::LineTo { x: pad, y: top_y });
            cmds.push(MathPathCmd::LineTo { x: pad, y: bot_y });
            cmds.push(MathPathCmd::LineTo {
                x: pad + dw,
                y: bot_y,
            });
            dw + pad * 2.0
        }
        "]" => {
            let dw = (fs * 0.28).max(2.6);
            cmds.push(MathPathCmd::MoveTo { x: pad, y: top_y });
            cmds.push(MathPathCmd::LineTo {
                x: pad + dw,
                y: top_y,
            });
            cmds.push(MathPathCmd::LineTo {
                x: pad + dw,
                y: bot_y,
            });
            cmds.push(MathPathCmd::LineTo { x: pad, y: bot_y });
            dw + pad * 2.0
        }
        "{" => {
            let dw = (fs * 0.44).max(h * 0.08).min(fs * 0.68);
            let x_tip = pad;
            let x_mid = pad + dw * 0.52;
            let x_end = pad + dw;
            cmds.push(MathPathCmd::MoveTo { x: x_end, y: top_y });
            cmds.push(MathPathCmd::CubicTo {
                cx1: x_mid,
                cy1: top_y,
                cx2: x_mid,
                cy2: mid_y - h * 0.08,
                x: x_tip,
                y: mid_y,
            });
            cmds.push(MathPathCmd::CubicTo {
                cx1: x_mid,
                cy1: mid_y + h * 0.08,
                cx2: x_mid,
                cy2: bot_y,
                x: x_end,
                y: bot_y,
            });
            dw + pad * 2.0
        }
        "}" => {
            let dw = (fs * 0.44).max(h * 0.08).min(fs * 0.68);
            let x_end = pad;
            let x_mid = pad + dw * 0.48;
            let x_tip = pad + dw;
            cmds.push(MathPathCmd::MoveTo { x: x_end, y: top_y });
            cmds.push(MathPathCmd::CubicTo {
                cx1: x_mid,
                cy1: top_y,
                cx2: x_mid,
                cy2: mid_y - h * 0.08,
                x: x_tip,
                y: mid_y,
            });
            cmds.push(MathPathCmd::CubicTo {
                cx1: x_mid,
                cy1: mid_y + h * 0.08,
                cx2: x_mid,
                cy2: bot_y,
                x: x_end,
                y: bot_y,
            });
            dw + pad * 2.0
        }
        "⟨" | "〈" => {
            let dw = (fs * 0.34).max(h * 0.08).min(fs * 0.6);
            cmds.push(MathPathCmd::MoveTo {
                x: pad + dw,
                y: top_y,
            });
            cmds.push(MathPathCmd::LineTo { x: pad, y: mid_y });
            cmds.push(MathPathCmd::LineTo {
                x: pad + dw,
                y: bot_y,
            });
            dw + pad * 2.0
        }
        "⟩" | "〉" => {
            let dw = (fs * 0.34).max(h * 0.08).min(fs * 0.6);
            cmds.push(MathPathCmd::MoveTo { x: pad, y: top_y });
            cmds.push(MathPathCmd::LineTo {
                x: pad + dw,
                y: mid_y,
            });
            cmds.push(MathPathCmd::LineTo { x: pad, y: bot_y });
            dw + pad * 2.0
        }
        "⌈" => {
            let dw = (fs * 0.28).max(2.6);
            cmds.push(MathPathCmd::MoveTo {
                x: pad + dw,
                y: top_y,
            });
            cmds.push(MathPathCmd::LineTo { x: pad, y: top_y });
            cmds.push(MathPathCmd::LineTo { x: pad, y: bot_y });
            dw + pad * 2.0
        }
        "⌉" => {
            let dw = (fs * 0.28).max(2.6);
            cmds.push(MathPathCmd::MoveTo { x: pad, y: top_y });
            cmds.push(MathPathCmd::LineTo {
                x: pad + dw,
                y: top_y,
            });
            cmds.push(MathPathCmd::LineTo {
                x: pad + dw,
                y: bot_y,
            });
            dw + pad * 2.0
        }
        "⌊" => {
            let dw = (fs * 0.28).max(2.6);
            cmds.push(MathPathCmd::MoveTo { x: pad, y: top_y });
            cmds.push(MathPathCmd::LineTo { x: pad, y: bot_y });
            cmds.push(MathPathCmd::LineTo {
                x: pad + dw,
                y: bot_y,
            });
            dw + pad * 2.0
        }
        "⌋" => {
            let dw = (fs * 0.28).max(2.6);
            cmds.push(MathPathCmd::MoveTo {
                x: pad + dw,
                y: top_y,
            });
            cmds.push(MathPathCmd::LineTo {
                x: pad + dw,
                y: bot_y,
            });
            cmds.push(MathPathCmd::LineTo { x: pad, y: bot_y });
            dw + pad * 2.0
        }
        "‖" => {
            let gap = (fs * 0.16).max(1.8);
            cmds.push(MathPathCmd::MoveTo { x: pad, y: top_y });
            cmds.push(MathPathCmd::LineTo { x: pad, y: bot_y });
            cmds.push(MathPathCmd::MoveTo {
                x: pad + gap,
                y: top_y,
            });
            cmds.push(MathPathCmd::LineTo {
                x: pad + gap,
                y: bot_y,
            });
            gap + pad * 2.0
        }
        _ => {
            // Single vertical bar `|`.
            cmds.push(MathPathCmd::MoveTo { x: pad, y: top_y });
            cmds.push(MathPathCmd::LineTo { x: pad, y: bot_y });
            pad * 2.0
        }
    };

    MathBox {
        width_pt: w,
        ascent_pt: (-top_y).max(0.0),
        descent_pt: bot_y.max(0.0),
        primitives: vec![MathPrimitive::Path {
            commands: cmds,
            fill: None,
            stroke: Some((color.clone(), sw)),
        }],
    }
}

pub(super) fn node_plain_text(node: &MathNode) -> Option<&str> {
    match node {
        MathNode::Mo { text, .. } | MathNode::Mi { text, .. } | MathNode::Mtext { text, .. } => {
            Some(text.trim())
        }
        _ => None,
    }
}

pub(super) fn is_movable_limits_base(node: &MathNode) -> bool {
    if let Some(attrs) = node.attrs()
        && let Some(ml) = attrs.get("movablelimits")
    {
        return ml.trim().eq_ignore_ascii_case("true");
    }
    match node_plain_text(node) {
        Some(t) => matches!(
            t,
            "∑" | "∏"
                | "⋃"
                | "⋂"
                | "∐"
                | "⨁"
                | "⨂"
                | "⋁"
                | "⋀"
                | "lim"
                | "max"
                | "min"
                | "sup"
                | "inf"
                | "det"
                | "gcd"
                | "Pr"
                | "limsup"
                | "liminf"
                | "argmin"
                | "argmax"
        ),
        None => false,
    }
}

pub(super) fn is_accent_bar(text: &str) -> bool {
    matches!(text, "¯" | "‾" | "_" | "─" | "―" | "−" | "—" | "̲" | "̅")
}

pub(super) fn is_horizontal_brace(text: &str) -> bool {
    matches!(text, "⏞" | "⏟" | "⏠" | "⏡")
}

pub(super) fn build_horizontal_brace(
    over: bool,
    width: f32,
    fs: f32,
    color: &PaintColor,
) -> MathBox {
    let h = (fs * 0.28).clamp(2.4, 5.0);
    let sw = (fs * 0.055).clamp(0.45, 0.95);
    let mid_x = width * 0.5;
    let (y_end, y_mid, y_tip) = if over {
        (0.0, -h * 0.5, -h)
    } else {
        (-h, -h * 0.5, 0.0)
    };
    let cmds = vec![
        MathPathCmd::MoveTo { x: 0.0, y: y_end },
        MathPathCmd::CubicTo {
            cx1: 0.0,
            cy1: y_mid,
            cx2: mid_x - width * 0.08,
            cy2: y_mid,
            x: mid_x,
            y: y_tip,
        },
        MathPathCmd::CubicTo {
            cx1: mid_x + width * 0.08,
            cy1: y_mid,
            cx2: width,
            cy2: y_mid,
            x: width,
            y: y_end,
        },
    ];
    MathBox {
        width_pt: width,
        ascent_pt: h,
        descent_pt: 0.0,
        primitives: vec![MathPrimitive::Path {
            commands: cmds,
            fill: None,
            stroke: Some((color.clone(), sw)),
        }],
    }
}

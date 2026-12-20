// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure Rust OpenType `MATH` table (v1.0) parser and metric resolver.
//!
//! Reads `MathConstants`, `MathGlyphInfo` (italics correction & top accent attachment), and
//! `MathVariants` (vertical/horizontal glyph variant lists) directly from raw SFNT table bytes
//! without extra dependencies, falling back cleanly to geometric defaults when a font lacks a
//! `MATH` table or omits a field.

use std::collections::HashMap;

use crate::font::{FontBundle, FontId};

/// Parsed OpenType `MathConstants` table (normalized in em units = `design_units / units_per_em`).
#[derive(Debug, Clone, PartialEq)]
pub struct MathConstantsTable {
    /// Percentage scale down for first-level scripts (`scriptlevel = 1`), e.g. `80`.
    pub script_percent_scale_down: i16,
    /// Percentage scale down for second-level scripts (`scriptlevel = 2`), e.g. `60`.
    pub script_script_percent_scale_down: i16,
    /// Minimum height of delimited subformula (`em`).
    pub delimited_sub_formula_min_height_em: f32,
    /// Minimum height of display-style large operators (`em`).
    pub display_operator_min_height_em: f32,
    /// Height of mathematical axis above baseline (`em`).
    pub axis_height_em: f32,
    /// Maximum base height for unflattened accent placement (`em`).
    pub accent_base_height_em: f32,
    /// Base height threshold for flattened accents (`em`).
    pub flattened_accent_base_height_em: f32,
    /// Default subscript shift down (`em`).
    pub subscript_shift_down_em: f32,
    /// Maximum top of subscript relative to baseline (`em`).
    pub subscript_top_max_em: f32,
    /// Minimum drop of subscript baseline below base descender (`em`).
    pub subscript_baseline_drop_min_em: f32,
    /// Default superscript shift up in uncramped style (`em`).
    pub superscript_shift_up_em: f32,
    /// Default superscript shift up in cramped style (`em`).
    pub superscript_shift_up_cramped_em: f32,
    /// Minimum bottom of superscript above baseline (`em`).
    pub superscript_bottom_min_em: f32,
    /// Maximum drop of superscript baseline below base ascender (`em`).
    pub superscript_baseline_drop_max_em: f32,
    /// Minimum vertical gap between subscript and superscript (`em`).
    pub sub_superscript_gap_min_em: f32,
    /// Extra horizontal space added after a script (`em`).
    pub space_after_script_em: f32,
    /// Minimum gap below upper limit (`em`).
    pub upper_limit_gap_min_em: f32,
    /// Minimum baseline rise for upper limit (`em`).
    pub upper_limit_baseline_rise_min_em: f32,
    /// Minimum gap above lower limit (`em`).
    pub lower_limit_gap_min_em: f32,
    /// Minimum baseline drop for lower limit (`em`).
    pub lower_limit_baseline_drop_min_em: f32,
    /// Standard stack top shift up (`em`).
    pub stack_top_shift_up_em: f32,
    /// Standard stack bottom shift down (`em`).
    pub stack_bottom_shift_down_em: f32,
    /// Minimum vertical gap in stacked constructions (`em`).
    pub stack_gap_min_em: f32,
    /// Inline fraction numerator shift up (`em`).
    pub fraction_numerator_shift_up_em: f32,
    /// Display-style fraction numerator shift up (`em`).
    pub fraction_numerator_display_style_shift_up_em: f32,
    /// Inline fraction denominator shift down (`em`).
    pub fraction_denominator_shift_down_em: f32,
    /// Display-style fraction denominator shift down (`em`).
    pub fraction_denominator_display_style_shift_down_em: f32,
    /// Minimum gap between inline fraction numerator and bar (`em`).
    pub fraction_numerator_gap_min_em: f32,
    /// Minimum gap between display-style fraction numerator and bar (`em`).
    pub fraction_num_display_style_gap_min_em: f32,
    /// Thickness of fraction bar rule (`em`).
    pub fraction_rule_thickness_em: f32,
    /// Minimum gap between inline fraction denominator and bar (`em`).
    pub fraction_denominator_gap_min_em: f32,
    /// Minimum gap between display-style fraction denominator and bar (`em`).
    pub fraction_denom_display_style_gap_min_em: f32,
    /// Vertical gap between base and overbar (`em`).
    pub overbar_vertical_gap_em: f32,
    /// Rule thickness of overbar (`em`).
    pub overbar_rule_thickness_em: f32,
    /// Vertical gap between base and underbar (`em`).
    pub underbar_vertical_gap_em: f32,
    /// Rule thickness of underbar (`em`).
    pub underbar_rule_thickness_em: f32,
    /// Inline radical vertical gap (`em`).
    pub radical_vertical_gap_em: f32,
    /// Display-style radical vertical gap (`em`).
    pub radical_display_style_vertical_gap_em: f32,
    /// Radical rule (vinculum) thickness (`em`).
    pub radical_rule_thickness_em: f32,
    /// Extra ascender reserved above radical vinculum (`em`).
    pub radical_extra_ascender_em: f32,
    /// Horizontal kern before radical degree (`em`).
    pub radical_kern_before_degree_em: f32,
    /// Horizontal kern after radical degree (`em`).
    pub radical_kern_after_degree_em: f32,
    /// Percentage of total radical height by which the degree bottom is raised, e.g. `60`.
    pub radical_degree_bottom_raise_percent: i16,
}

/// One alternate sized glyph entry from `MathGlyphVariantRecord`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MathGlyphVariant {
    /// OpenType glyph ID of the variant glyph.
    pub variant_glyph: u16,
    /// Advance measurement along the growth direction (`em`).
    pub advance_measurement_em: f32,
}

/// Parsed OpenType `MATH` v1.0 table.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenTypeMathTable {
    /// Global mathematical typesetting constants.
    pub constants: MathConstantsTable,
    /// Per-glyph italic correction values (`em`).
    pub italics_correction: HashMap<u16, f32>,
    /// Per-glyph horizontal top accent attachment positions (`em`).
    pub top_accent_attachment: HashMap<u16, f32>,
    /// Minimum overlap between assembled glyph construction parts (`em`).
    pub min_connector_overlap_em: f32,
    /// Vertical growing variants keyed by base glyph ID.
    pub vert_variants: HashMap<u16, Vec<MathGlyphVariant>>,
    /// Horizontal growing variants keyed by base glyph ID.
    pub horiz_variants: HashMap<u16, Vec<MathGlyphVariant>>,
}

impl OpenTypeMathTable {
    /// Parse a raw OpenType `MATH` v1.0 table buffer using the font's `units_per_em`.
    pub fn parse(data: &[u8], units_per_em: f32) -> Option<Self> {
        if units_per_em <= 0.0 || data.len() < 10 {
            return None;
        }
        let major = read_u16(data, 0)?;
        let minor = read_u16(data, 2)?;
        if major != 1 || minor != 0 {
            return None;
        }
        let const_off = read_u16(data, 4)? as usize;
        let glyph_info_off = read_u16(data, 6)? as usize;
        let variants_off = read_u16(data, 8)? as usize;

        let constants = parse_constants(data, const_off, units_per_em)?;
        let (italics_correction, top_accent_attachment) = if glyph_info_off > 0 {
            parse_glyph_info(data, glyph_info_off, units_per_em).unwrap_or_default()
        } else {
            (HashMap::new(), HashMap::new())
        };
        let (min_connector_overlap_em, vert_variants, horiz_variants) = if variants_off > 0 {
            parse_variants(data, variants_off, units_per_em).unwrap_or_default()
        } else {
            (0.0, HashMap::new(), HashMap::new())
        };

        Some(Self {
            constants,
            italics_correction,
            top_accent_attachment,
            min_connector_overlap_em,
            vert_variants,
            horiz_variants,
        })
    }

    /// Load and parse the `MATH` table from a font face inside `fonts`, if present.
    pub fn from_font(fonts: &FontBundle, font_id: FontId) -> Option<Self> {
        let (bytes, upem) = fonts.raw_table_data(font_id, *b"MATH")?;
        Self::parse(&bytes, upem)
    }

    /// Look up per-glyph italics correction in em units.
    pub fn italics_correction_em(&self, glyph_id: u16) -> Option<f32> {
        self.italics_correction.get(&glyph_id).copied()
    }

    /// Look up per-glyph top accent horizontal attachment coordinate in em units.
    pub fn top_accent_attachment_em(&self, glyph_id: u16) -> Option<f32> {
        self.top_accent_attachment.get(&glyph_id).copied()
    }

    /// Return ordered vertical glyph variants for `glyph_id`.
    pub fn vertical_variants(&self, glyph_id: u16) -> &[MathGlyphVariant] {
        self.vert_variants
            .get(&glyph_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Return ordered horizontal glyph variants for `glyph_id`.
    pub fn horizontal_variants(&self, glyph_id: u16) -> &[MathGlyphVariant] {
        self.horiz_variants
            .get(&glyph_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

/// Point-scaled math layout metrics derived from an optional [`OpenTypeMathTable`] with safe
/// geometric fallbacks for fonts without a `MATH` table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedMathMetrics {
    /// Script size multiplier for `scriptlevel = 1`.
    pub script_scale: f32,
    /// Script size multiplier for `scriptlevel = 2`.
    pub script_script_scale: f32,
    /// Height of mathematical axis above baseline (`pt`).
    pub axis_pt: f32,
    /// Minimum height of display-style large operators (`pt`).
    pub display_operator_min_height_pt: f32,
    /// Fraction rule thickness (`pt`).
    pub fraction_rule_pt: f32,
    /// Inline/display fraction numerator shift up (`pt`).
    pub fraction_num_shift_up_pt: f32,
    /// Inline/display fraction denominator shift down (`pt`).
    pub fraction_denom_shift_down_pt: f32,
    /// Inline/display minimum gap between numerator and rule (`pt`).
    pub fraction_num_gap_min_pt: f32,
    /// Inline/display minimum gap between denominator and rule (`pt`).
    pub fraction_denom_gap_min_pt: f32,
    /// Superscript minimum shift up (`pt`, respects cramped mode).
    pub sup_shift_up_pt: f32,
    /// Subscript minimum shift down (`pt`).
    pub sub_shift_down_pt: f32,
    /// Minimum gap between stacked subscript and superscript (`pt`).
    pub sub_sup_gap_min_pt: f32,
    /// Extra horizontal space after scripts (`pt`).
    pub space_after_script_pt: f32,
    /// Minimum vertical gap beneath upper limit (`pt`).
    pub upper_limit_gap_min_pt: f32,
    /// Minimum vertical gap above lower limit (`pt`).
    pub lower_limit_gap_min_pt: f32,
    /// Overbar rule thickness (`pt`).
    pub overbar_rule_pt: f32,
    /// Overbar gap above base (`pt`).
    pub overbar_gap_pt: f32,
    /// Underbar rule thickness (`pt`).
    pub underbar_rule_pt: f32,
    /// Underbar gap below base (`pt`).
    pub underbar_gap_pt: f32,
    /// Radical rule (vinculum) thickness (`pt`).
    pub radical_rule_pt: f32,
    /// Radical vertical gap above radicand (`pt`, respects display style).
    pub radical_gap_pt: f32,
    /// Extra ascender above radical vinculum (`pt`).
    pub radical_extra_ascender_pt: f32,
    /// Radical degree bottom raise ratio (`0.1..=0.9`).
    pub radical_degree_bottom_raise_ratio: f32,
    /// Whether these metrics came from a parsed OpenType `MATH` table.
    pub from_opentype_table: bool,
}

impl ResolvedMathMetrics {
    /// Resolve point-scaled math metrics for effective font size `fs`, display style, and cramped mode.
    pub fn resolve(
        table: Option<&OpenTypeMathTable>,
        fs: f32,
        display_style: bool,
        cramped: bool,
    ) -> Self {
        let default_rule = (fs * 0.055).clamp(0.45, 1.1);
        let default_gap = if display_style { fs * 0.22 } else { fs * 0.14 };
        let Some(tbl) = table else {
            return Self {
                script_scale: 0.71,
                script_script_scale: 0.55,
                axis_pt: fs * 0.27,
                display_operator_min_height_pt: fs * 1.35,
                fraction_rule_pt: default_rule,
                fraction_num_shift_up_pt: if display_style { fs * 0.62 } else { fs * 0.40 },
                fraction_denom_shift_down_pt: if display_style { fs * 0.62 } else { fs * 0.36 },
                fraction_num_gap_min_pt: default_gap,
                fraction_denom_gap_min_pt: default_gap,
                sup_shift_up_pt: if cramped { fs * 0.30 } else { fs * 0.38 },
                sub_shift_down_pt: fs * 0.24,
                sub_sup_gap_min_pt: fs * 0.14,
                space_after_script_pt: fs * 0.03,
                upper_limit_gap_min_pt: fs * 0.10,
                lower_limit_gap_min_pt: fs * 0.10,
                overbar_rule_pt: default_rule,
                overbar_gap_pt: fs * 0.10,
                underbar_rule_pt: default_rule,
                underbar_gap_pt: fs * 0.10,
                radical_rule_pt: default_rule,
                radical_gap_pt: fs * 0.15,
                radical_extra_ascender_pt: fs * 0.04,
                radical_degree_bottom_raise_ratio: 0.58,
                from_opentype_table: false,
            };
        };

        let c = &tbl.constants;
        let em = |val: f32, fallback: f32, lo: f32, hi: f32| -> f32 {
            if val > 0.0 {
                (val * fs).clamp(lo, hi)
            } else {
                fallback
            }
        };

        let script_scale = if c.script_percent_scale_down > 0 {
            (f32::from(c.script_percent_scale_down) / 100.0).clamp(0.50, 0.90)
        } else {
            0.71
        };
        let script_script_scale = if c.script_script_percent_scale_down > 0 {
            (f32::from(c.script_script_percent_scale_down) / 100.0).clamp(0.35, 0.80)
        } else {
            0.55
        };

        let frac_rule_pt = em(c.fraction_rule_thickness_em, default_rule, 0.30, fs * 0.28);
        let frac_num_shift = if display_style {
            em(
                c.fraction_numerator_display_style_shift_up_em,
                fs * 0.62,
                fs * 0.25,
                fs * 1.6,
            )
        } else {
            em(
                c.fraction_numerator_shift_up_em,
                fs * 0.40,
                fs * 0.18,
                fs * 1.2,
            )
        };
        let frac_den_shift = if display_style {
            em(
                c.fraction_denominator_display_style_shift_down_em,
                fs * 0.62,
                fs * 0.20,
                fs * 1.6,
            )
        } else {
            em(
                c.fraction_denominator_shift_down_em,
                fs * 0.36,
                fs * 0.15,
                fs * 1.2,
            )
        };
        let frac_num_gap = if display_style {
            em(
                c.fraction_num_display_style_gap_min_em,
                default_gap,
                fs * 0.08,
                fs * 0.6,
            )
        } else {
            em(
                c.fraction_numerator_gap_min_em,
                default_gap,
                fs * 0.06,
                fs * 0.5,
            )
        };
        let frac_den_gap = if display_style {
            em(
                c.fraction_denom_display_style_gap_min_em,
                default_gap,
                fs * 0.08,
                fs * 0.6,
            )
        } else {
            em(
                c.fraction_denominator_gap_min_em,
                default_gap,
                fs * 0.06,
                fs * 0.5,
            )
        };

        let sup_shift = if cramped {
            em(
                c.superscript_shift_up_cramped_em,
                fs * 0.30,
                fs * 0.15,
                fs * 1.2,
            )
        } else {
            em(c.superscript_shift_up_em, fs * 0.38, fs * 0.18, fs * 1.2)
        };
        let rad_gap = if display_style {
            em(
                c.radical_display_style_vertical_gap_em,
                fs * 0.15,
                fs * 0.06,
                fs * 0.5,
            )
        } else {
            em(c.radical_vertical_gap_em, fs * 0.15, fs * 0.05, fs * 0.45)
        };
        let rad_raise = if c.radical_degree_bottom_raise_percent > 0 {
            (f32::from(c.radical_degree_bottom_raise_percent) / 100.0).clamp(0.10, 0.90)
        } else {
            0.58
        };

        Self {
            script_scale,
            script_script_scale,
            axis_pt: em(c.axis_height_em, fs * 0.27, fs * 0.15, fs * 0.65),
            display_operator_min_height_pt: em(
                c.display_operator_min_height_em,
                fs * 1.35,
                fs * 1.0,
                fs * 2.5,
            ),
            fraction_rule_pt: frac_rule_pt,
            fraction_num_shift_up_pt: frac_num_shift,
            fraction_denom_shift_down_pt: frac_den_shift,
            fraction_num_gap_min_pt: frac_num_gap,
            fraction_denom_gap_min_pt: frac_den_gap,
            sup_shift_up_pt: sup_shift,
            sub_shift_down_pt: em(c.subscript_shift_down_em, fs * 0.24, fs * 0.12, fs * 0.9),
            sub_sup_gap_min_pt: em(c.sub_superscript_gap_min_em, fs * 0.14, fs * 0.06, fs * 0.5),
            space_after_script_pt: if c.space_after_script_em >= 0.0 {
                (c.space_after_script_em * fs).clamp(0.0, fs * 0.25)
            } else {
                fs * 0.03
            },
            upper_limit_gap_min_pt: em(c.upper_limit_gap_min_em, fs * 0.10, fs * 0.05, fs * 0.4),
            lower_limit_gap_min_pt: em(c.lower_limit_gap_min_em, fs * 0.10, fs * 0.05, fs * 0.4),
            overbar_rule_pt: em(c.overbar_rule_thickness_em, default_rule, 0.30, fs * 0.25),
            overbar_gap_pt: em(c.overbar_vertical_gap_em, fs * 0.10, fs * 0.05, fs * 0.4),
            underbar_rule_pt: em(c.underbar_rule_thickness_em, default_rule, 0.30, fs * 0.25),
            underbar_gap_pt: em(c.underbar_vertical_gap_em, fs * 0.10, fs * 0.05, fs * 0.4),
            radical_rule_pt: em(c.radical_rule_thickness_em, default_rule, 0.30, fs * 0.28),
            radical_gap_pt: rad_gap,
            radical_extra_ascender_pt: em(c.radical_extra_ascender_em, fs * 0.04, 0.0, fs * 0.3),
            radical_degree_bottom_raise_ratio: rad_raise,
            from_opentype_table: true,
        }
    }
}

fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    let bytes = data.get(offset..offset + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_i16(data: &[u8], offset: usize) -> Option<i16> {
    let bytes = data.get(offset..offset + 2)?;
    Some(i16::from_be_bytes([bytes[0], bytes[1]]))
}

fn read_math_val_em(data: &[u8], offset: usize, upem: f32) -> Option<f32> {
    Some(f32::from(read_i16(data, offset)?) / upem)
}

fn parse_constants(data: &[u8], base: usize, upem: f32) -> Option<MathConstantsTable> {
    if data.len() < base + 214 {
        return None;
    }
    let m = |rel: usize| read_math_val_em(data, base + rel, upem);
    let uf = |rel: usize| Some(f32::from(read_u16(data, base + rel)?) / upem);

    Some(MathConstantsTable {
        script_percent_scale_down: read_i16(data, base)?,
        script_script_percent_scale_down: read_i16(data, base + 2)?,
        delimited_sub_formula_min_height_em: uf(4)?,
        display_operator_min_height_em: uf(6)?,
        axis_height_em: m(12)?,
        accent_base_height_em: m(16)?,
        flattened_accent_base_height_em: m(20)?,
        subscript_shift_down_em: m(24)?,
        subscript_top_max_em: m(28)?,
        subscript_baseline_drop_min_em: m(32)?,
        superscript_shift_up_em: m(36)?,
        superscript_shift_up_cramped_em: m(40)?,
        superscript_bottom_min_em: m(44)?,
        superscript_baseline_drop_max_em: m(48)?,
        sub_superscript_gap_min_em: m(52)?,
        space_after_script_em: m(60)?,
        upper_limit_gap_min_em: m(64)?,
        upper_limit_baseline_rise_min_em: m(68)?,
        lower_limit_gap_min_em: m(72)?,
        lower_limit_baseline_drop_min_em: m(76)?,
        stack_top_shift_up_em: m(80)?,
        stack_bottom_shift_down_em: m(88)?,
        stack_gap_min_em: m(96)?,
        fraction_numerator_shift_up_em: m(120)?,
        fraction_numerator_display_style_shift_up_em: m(124)?,
        fraction_denominator_shift_down_em: m(128)?,
        fraction_denominator_display_style_shift_down_em: m(132)?,
        fraction_numerator_gap_min_em: m(136)?,
        fraction_num_display_style_gap_min_em: m(140)?,
        fraction_rule_thickness_em: m(144)?,
        fraction_denominator_gap_min_em: m(148)?,
        fraction_denom_display_style_gap_min_em: m(152)?,
        overbar_vertical_gap_em: m(164)?,
        overbar_rule_thickness_em: m(168)?,
        underbar_vertical_gap_em: m(176)?,
        underbar_rule_thickness_em: m(180)?,
        radical_vertical_gap_em: m(188)?,
        radical_display_style_vertical_gap_em: m(192)?,
        radical_rule_thickness_em: m(196)?,
        radical_extra_ascender_em: m(200)?,
        radical_kern_before_degree_em: m(204)?,
        radical_kern_after_degree_em: m(208)?,
        radical_degree_bottom_raise_percent: read_i16(data, base + 212)?,
    })
}

fn parse_coverage_glyphs(data: &[u8], off: usize) -> Vec<u16> {
    let Some(format) = read_u16(data, off) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    match format {
        1 => {
            let Some(count) = read_u16(data, off + 2) else {
                return out;
            };
            for i in 0..usize::from(count) {
                if let Some(gid) = read_u16(data, off + 4 + i * 2) {
                    out.push(gid);
                }
            }
        }
        2 => {
            let Some(range_count) = read_u16(data, off + 2) else {
                return out;
            };
            for i in 0..usize::from(range_count) {
                let rec = off + 4 + i * 6;
                let (Some(start), Some(end), Some(start_cov)) = (
                    read_u16(data, rec),
                    read_u16(data, rec + 2),
                    read_u16(data, rec + 4),
                ) else {
                    break;
                };
                if end < start {
                    continue;
                }
                let span = usize::from(end - start) + 1;
                let base_idx = usize::from(start_cov);
                if out.len() < base_idx + span {
                    out.resize(base_idx + span, 0);
                }
                for d in 0..span {
                    out[base_idx + d] = start.saturating_add(d as u16);
                }
            }
        }
        _ => {}
    }
    out
}

fn parse_math_value_map(data: &[u8], table_off: usize, upem: f32) -> HashMap<u16, f32> {
    let mut map = HashMap::new();
    let (Some(cov_rel), Some(count)) = (read_u16(data, table_off), read_u16(data, table_off + 2))
    else {
        return map;
    };
    if cov_rel == 0 || count == 0 {
        return map;
    }
    let glyphs = parse_coverage_glyphs(data, table_off + usize::from(cov_rel));
    let lim = usize::from(count).min(glyphs.len());
    for (i, &gid) in glyphs.iter().take(lim).enumerate() {
        if let Some(val_em) = read_math_val_em(data, table_off + 4 + i * 4, upem) {
            map.insert(gid, val_em);
        }
    }
    map
}

fn parse_glyph_info(
    data: &[u8],
    base: usize,
    upem: f32,
) -> Option<(HashMap<u16, f32>, HashMap<u16, f32>)> {
    let italics_rel = read_u16(data, base)? as usize;
    let accent_rel = read_u16(data, base + 2)? as usize;
    let italics = if italics_rel > 0 {
        parse_math_value_map(data, base + italics_rel, upem)
    } else {
        HashMap::new()
    };
    let accents = if accent_rel > 0 {
        parse_math_value_map(data, base + accent_rel, upem)
    } else {
        HashMap::new()
    };
    Some((italics, accents))
}

type VariantsMap = HashMap<u16, Vec<MathGlyphVariant>>;

fn parse_variants(data: &[u8], base: usize, upem: f32) -> Option<(f32, VariantsMap, VariantsMap)> {
    let min_ov_em = f32::from(read_u16(data, base)?) / upem;
    let v_cov_rel = read_u16(data, base + 2)? as usize;
    let h_cov_rel = read_u16(data, base + 4)? as usize;
    let v_cnt = read_u16(data, base + 6)? as usize;
    let h_cnt = read_u16(data, base + 8)? as usize;

    let read_axis = |cov_rel: usize, count: usize, offs_start: usize| -> VariantsMap {
        let mut map = HashMap::new();
        if cov_rel == 0 || count == 0 {
            return map;
        }
        let glyphs = parse_coverage_glyphs(data, base + cov_rel);
        let lim = count.min(glyphs.len());
        for (i, &gid) in glyphs.iter().take(lim).enumerate() {
            let Some(constr_rel) = read_u16(data, offs_start + i * 2) else {
                continue;
            };
            if constr_rel == 0 {
                continue;
            }
            let c_off = base + usize::from(constr_rel);
            let Some(var_count) = read_u16(data, c_off + 2) else {
                continue;
            };
            let mut vars = Vec::with_capacity(usize::from(var_count));
            for v in 0..usize::from(var_count) {
                let rec = c_off + 4 + v * 4;
                if let (Some(vgid), Some(adv)) = (read_u16(data, rec), read_u16(data, rec + 2)) {
                    vars.push(MathGlyphVariant {
                        variant_glyph: vgid,
                        advance_measurement_em: f32::from(adv) / upem,
                    });
                }
            }
            if !vars.is_empty() {
                map.insert(gid, vars);
            }
        }
        map
    };

    let vert_start = base + 10;
    let horiz_start = vert_start + v_cnt * 2;
    let vert_variants = read_axis(v_cov_rel, v_cnt, vert_start);
    let horiz_variants = read_axis(h_cov_rel, h_cnt, horiz_start);
    Some((min_ov_em, vert_variants, horiz_variants))
}

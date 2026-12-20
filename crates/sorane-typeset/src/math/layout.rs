// SPDX-License-Identifier: MIT OR Apache-2.0

//! 2D Presentation MathML box layout engine with OpenType `MATH` table support.

use crate::{
    font::{FontBundle, FontId},
    inline::PaintColor,
};

use super::{
    MathAttrs, MathBox, MathEnv, MathNode, MathPathCmd, MathPrimitive,
    opentype::{OpenTypeMathTable, ResolvedMathMetrics},
    operators::{
        OpClass, build_horizontal_brace, build_stretchy_delimiter, classify_op, is_accent_bar,
        is_greek_letter, is_horizontal_brace, is_integral_op, is_movable_limits_base,
        is_prefix_context, is_stretchy_fence_str, map_math_alphanumeric, node_plain_text,
        normalize_op_text, op_spacing, parse_math_len, try_opentype_vertical_variant,
    },
};

fn active_math_table(
    env: &MathEnv,
    fonts: &FontBundle,
) -> (Option<FontId>, Option<OpenTypeMathTable>) {
    let fid = fonts.preferred_math_font_id(env.font_family.as_deref());
    let table = fid.and_then(|id| OpenTypeMathTable::from_font(fonts, id));
    (fid, table)
}

fn resolved_metrics(
    env: &MathEnv,
    fonts: &FontBundle,
) -> (
    Option<FontId>,
    Option<OpenTypeMathTable>,
    ResolvedMathMetrics,
) {
    let (fid, table) = active_math_table(env, fonts);
    let metrics = ResolvedMathMetrics::resolve(
        table.as_ref(),
        env.eff_font_size(),
        env.display_style,
        env.cramped,
    );
    (fid, table, metrics)
}

fn base_rightmost_italic_correction_pt(
    base: &MathBox,
    table: Option<&OpenTypeMathTable>,
    math_font_id: Option<FontId>,
) -> f32 {
    let (Some(tbl), Some(fid)) = (table, math_font_id) else {
        return 0.0;
    };
    let Some(MathPrimitive::TextRun {
        font_id,
        font_size_pt,
        glyphs,
        ..
    }) = base
        .primitives
        .iter()
        .rev()
        .find(|p| matches!(p, MathPrimitive::TextRun { glyphs, .. } if !glyphs.is_empty()))
    else {
        return 0.0;
    };
    if *font_id != fid {
        // Still allow lookup when the glyph ID matches the math font's coverage only if same face.
        return 0.0;
    }
    let Some(last_g) = glyphs.last() else {
        return 0.0;
    };
    let Ok(gid) = u16::try_from(last_g.glyph_id) else {
        return 0.0;
    };
    tbl.italics_correction_em(gid)
        .map(|ic| (ic * *font_size_pt).max(0.0))
        .unwrap_or(0.0)
}

fn base_top_accent_x_pt(
    base: &MathBox,
    table: Option<&OpenTypeMathTable>,
    math_font_id: Option<FontId>,
) -> Option<f32> {
    let (tbl, fid) = (table?, math_font_id?);
    if base.primitives.len() != 1 {
        return None;
    }
    let MathPrimitive::TextRun {
        x,
        font_id,
        font_size_pt,
        glyphs,
        ..
    } = &base.primitives[0]
    else {
        return None;
    };
    if *font_id != fid || glyphs.len() != 1 {
        return None;
    }
    let gid = u16::try_from(glyphs[0].glyph_id).ok()?;
    let attach_em = tbl.top_accent_attachment_em(gid)?;
    Some(*x + attach_em * *font_size_pt)
}

/// Lay out a parsed [`MathNode`] tree into a positioned 2D [`MathBox`].
pub fn layout_math(node: &MathNode, env: &MathEnv, fonts: &FontBundle) -> MathBox {
    if fonts.is_empty() {
        return MathBox::empty();
    }
    let eff_env = node
        .attrs()
        .map_or_else(|| env.clone(), |a| env.apply_attrs(a));
    let mut b = layout_node_inner(node, &eff_env, fonts);
    if let Some(ref bg) = eff_env.background
        && b.width_pt > 0.0
        && (b.ascent_pt > 0.0 || b.descent_pt > 0.0)
        && !matches!(node, MathNode::Phantom { .. })
    {
        b.primitives.insert(
            0,
            MathPrimitive::Rect {
                x: 0.0,
                y: -b.ascent_pt,
                w: b.width_pt,
                h: b.ascent_pt + b.descent_pt,
                fill: Some(bg.clone()),
                stroke: None,
            },
        );
    }
    b
}

fn layout_node_inner(node: &MathNode, env: &MathEnv, fonts: &FontBundle) -> MathBox {
    match node {
        MathNode::NoneSlot => MathBox::empty(),
        MathNode::Math { children, .. }
        | MathNode::Row { children, .. }
        | MathNode::Style { children, .. }
        | MathNode::Padded { children, .. } => layout_row(children, env, fonts),
        MathNode::Phantom { children, .. } => {
            let mut b = layout_row(children, env, fonts);
            b.primitives.clear();
            b
        }
        MathNode::Error { children, .. } => layout_error(children, env, fonts),
        MathNode::Enclose { attrs, children } => layout_enclose(attrs, children, env, fonts),
        MathNode::Mfenced { attrs, children } => layout_mfenced(attrs, children, env, fonts),
        MathNode::Mi { text, .. } => layout_mi(text, env, fonts),
        MathNode::Mn { text, .. } => layout_token(text, false, false, false, true, env, fonts),
        MathNode::Mtext { text, .. } => layout_token(text, false, false, false, false, env, fonts),
        MathNode::Ms { text, .. } => {
            let quoted = format!("\"{text}\"");
            layout_token(&quoted, false, false, false, false, env, fonts)
        }
        MathNode::Mo { attrs, text } => layout_standalone_mo(attrs, text, env, fonts),
        MathNode::Mspace { attrs } => layout_mspace(attrs, env),
        MathNode::Mfrac { attrs, num, den } => layout_frac(attrs, num, den, env, fonts),
        MathNode::Msup { base, sup, .. } => layout_sup(base, sup, env, fonts),
        MathNode::Msub { base, sub, .. } => layout_sub(base, sub, env, fonts),
        MathNode::Msubsup { base, sub, sup, .. } => layout_subsup(base, sub, sup, env, fonts),
        MathNode::Mmultiscripts {
            base, post, pre, ..
        } => layout_multiscripts(base, post, pre, env, fonts),
        MathNode::Msqrt { children, .. } => {
            let rad = layout_row(children, &with_cramped(env, true), fonts);
            let (_, _, metrics) = resolved_metrics(env, fonts);
            layout_radical(rad, None, env, &metrics)
        }
        MathNode::Mroot { base, index, .. } => {
            let rad = layout_math(base, &with_cramped(env, true), fonts);
            let mut idx_env = env.clone();
            idx_env.script_level = 2;
            idx_env.display_style = false;
            idx_env.cramped = false;
            let idx = layout_math(index, &idx_env, fonts);
            let (_, _, metrics) = resolved_metrics(env, fonts);
            layout_radical(rad, Some(idx), env, &metrics)
        }
        MathNode::Munder { attrs, base, under } => {
            layout_under_over(attrs, base, Some(under), None, env, fonts)
        }
        MathNode::Mover { attrs, base, over } => {
            layout_under_over(attrs, base, None, Some(over), env, fonts)
        }
        MathNode::Munderover {
            attrs,
            base,
            under,
            over,
        } => layout_under_over(attrs, base, Some(under), Some(over), env, fonts),
        MathNode::Mtable { attrs, rows } => layout_table(attrs, rows, env, fonts),
        MathNode::Mtr { cells, .. } => layout_row(cells, env, fonts),
        MathNode::Mtd { children, .. } => layout_row(children, env, fonts),
    }
}

fn with_cramped(env: &MathEnv, cramped: bool) -> MathEnv {
    let mut next = env.clone();
    next.cramped = cramped;
    next
}

fn layout_mi(raw: &str, env: &MathEnv, fonts: &FontBundle) -> MathBox {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return MathBox::empty();
    }
    let (bold, italic, mono) = match env.variant {
        Some(mv) => mv.style_flags(),
        None => {
            let single = trimmed.chars().count() == 1;
            let ch = trimmed.chars().next().unwrap_or(' ');
            let is_alpha = ch.is_ascii_alphabetic() || is_greek_letter(ch);
            (false, single && is_alpha, false)
        }
    };
    layout_token(trimmed, bold, italic, mono, false, env, fonts)
}

fn layout_token(
    raw: &str,
    default_bold: bool,
    default_italic: bool,
    default_mono: bool,
    trim: bool,
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let text = if trim { raw.trim() } else { raw };
    if text.is_empty() {
        return MathBox::empty();
    }
    let (bold_base, italic_base, mono_base) = match env.variant {
        Some(mv) => mv.style_flags(),
        None => (default_bold, default_italic, default_mono),
    };
    let fs = env.eff_font_size();
    layout_styled_text(
        text,
        fs,
        bold_base,
        italic_base,
        mono_base,
        env,
        fonts,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
fn layout_styled_text(
    text: &str,
    fs: f32,
    bold_base: bool,
    italic_base: bool,
    mono_base: bool,
    env: &MathEnv,
    fonts: &FontBundle,
    clamp_min_ascent: bool,
) -> MathBox {
    // Expand any missing Plane-1 Mathematical Alphanumeric Symbols to base chars + style flags.
    let mut segments: Vec<(String, bool, bool, bool)> = Vec::new();
    for ch in text.chars() {
        let (mapped_ch, b, it, mo) = if !fonts.has_any_face_covering(ch)
            && let Some((base, mb, mit, mmo)) = map_math_alphanumeric(ch)
        {
            (base, mb || bold_base, mit, mmo || mono_base)
        } else {
            (ch, bold_base, italic_base, mono_base)
        };
        if let Some((last_s, lb, lit, lmo)) = segments.last_mut()
            && *lb == b
            && *lit == it
            && *lmo == mo
        {
            last_s.push(mapped_ch);
        } else {
            let mut s = String::new();
            s.push(mapped_ch);
            segments.push((s, b, it, mo));
        }
    }

    let mut cur_x = 0.0_f32;
    let mut max_asc = 0.0_f32;
    let mut max_desc = 0.0_f32;
    let mut primitives = Vec::new();

    for (seg, b, it, mo) in segments {
        // Split segment by covering font face so mixed Greek/Latin/CJK tokens never drop glyphs.
        let mut font_runs: Vec<(FontId, String)> = Vec::new();
        for ch in seg.chars() {
            let fid = fonts
                .select_font_for_cluster_family(ch, None, env.font_family.as_deref(), b, it, mo)
                .unwrap_or(FontId(0));
            if let Some((last_f, last_s)) = font_runs.last_mut()
                && *last_f == fid
            {
                last_s.push(ch);
            } else {
                let mut s = String::new();
                s.push(ch);
                font_runs.push((fid, s));
            }
        }
        for (fid, run_text) in font_runs {
            let shaped = fonts.shape_run(fid, &run_text, fs);
            let (asc, desc) = fonts
                .glyph_ink_bounds(fid, &shaped.glyphs, fs)
                .unwrap_or_else(|| {
                    let m = fonts.metrics(fid, fs);
                    (m.ascent_pt * 0.78, m.descent_pt * 0.45)
                });
            max_asc = max_asc.max(asc);
            max_desc = max_desc.max(desc);
            primitives.push(MathPrimitive::TextRun {
                x: cur_x,
                baseline_y: 0.0,
                font_id: fid,
                font_size_pt: fs,
                color: env.color.clone(),
                text: run_text,
                glyphs: shaped.glyphs,
                advance_pt: shaped.advance_pt,
            });
            cur_x += shaped.advance_pt;
        }
    }

    if clamp_min_ascent {
        max_asc = max_asc.max(fs * 0.42);
    }
    MathBox {
        width_pt: cur_x,
        ascent_pt: max_asc,
        descent_pt: max_desc,
        primitives,
    }
}

fn layout_op_glyph(op_text: &str, class: OpClass, env: &MathEnv, fonts: &FontBundle) -> MathBox {
    let base_fs = env.eff_font_size();
    let (math_fid, math_tbl, metrics) = resolved_metrics(env, fonts);
    if class == OpClass::LargeOp
        && env.display_style
        && let Some(variant_box) = try_opentype_vertical_variant(
            op_text,
            metrics.display_operator_min_height_pt,
            base_fs,
            metrics.axis_pt,
            &env.color,
            fonts,
            math_fid,
            math_tbl.as_ref(),
            true,
        )
    {
        return variant_box;
    }

    let op_fs = if class == OpClass::LargeOp {
        if is_integral_op(op_text) {
            base_fs * if env.display_style { 1.65 } else { 1.25 }
        } else {
            base_fs * if env.display_style { 1.45 } else { 1.15 }
        }
    } else {
        base_fs
    };

    let b = layout_styled_text(op_text, op_fs, false, false, false, env, fonts, false);
    if class == OpClass::LargeOp
        && let Some(MathPrimitive::TextRun {
            font_id,
            glyphs,
            font_size_pt,
            ..
        }) = b.primitives.first()
        && let Some(vcenter) = fonts.glyph_vertical_center(*font_id, glyphs, *font_size_pt)
    {
        // Shift so glyph vertical midpoint aligns with `-metrics.axis_pt`.
        let shift_y = vcenter - metrics.axis_pt;
        let mut shifted = MathBox::empty();
        shifted.place(b, 0.0, shift_y);
        return shifted;
    }
    b
}

fn layout_standalone_mo(
    attrs: &MathAttrs,
    raw: &str,
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let op_text = normalize_op_text(raw, fonts);
    if op_text.is_empty() {
        return MathBox::empty();
    }
    let class = classify_op(&op_text, attrs);
    let is_prefix = attrs
        .get("form")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("prefix"));
    let (l, r) = op_spacing(class, is_prefix, attrs, env.eff_font_size());
    let inner = layout_op_glyph(&op_text, class, env, fonts);
    let mut out = MathBox::empty();
    out.place(inner, l, 0.0);
    out.width_pt += r;
    out
}

fn layout_row(children: &[MathNode], env: &MathEnv, fonts: &FontBundle) -> MathBox {
    if children.is_empty() {
        return MathBox::empty();
    }
    let fs = env.eff_font_size();
    let axis = env.axis_pt();

    enum RowItem {
        Placed {
            b: MathBox,
            lspace: f32,
            rspace: f32,
        },
        Fence {
            op: String,
            attrs: MathAttrs,
            lspace: f32,
            rspace: f32,
            env: MathEnv,
        },
    }

    let mut items = Vec::with_capacity(children.len());
    let mut prev_is_prefix_ctx = true;
    let mut row_asc = 0.0_f32;
    let mut row_desc = 0.0_f32;

    for child in children {
        match child {
            MathNode::Mo { attrs, text } => {
                let op_env = env.apply_attrs(attrs);
                let op_text = normalize_op_text(text, fonts);
                if op_text.is_empty() {
                    continue;
                }
                let class = classify_op(&op_text, attrs);
                let is_prefix = attrs
                    .get("form")
                    .map(|v| v.trim().eq_ignore_ascii_case("prefix"))
                    .unwrap_or(prev_is_prefix_ctx);
                let (lspace, rspace) = op_spacing(class, is_prefix, attrs, op_env.eff_font_size());
                let stretchy = attrs
                    .get("stretchy")
                    .is_none_or(|v| !v.trim().eq_ignore_ascii_case("false"));
                if stretchy && is_stretchy_fence_str(&op_text) {
                    items.push(RowItem::Fence {
                        op: op_text,
                        attrs: attrs.clone(),
                        lspace,
                        rspace,
                        env: op_env,
                    });
                } else {
                    let b = layout_op_glyph(&op_text, class, &op_env, fonts);
                    row_asc = row_asc.max(b.ascent_pt);
                    row_desc = row_desc.max(b.descent_pt);
                    items.push(RowItem::Placed { b, lspace, rspace });
                }
                prev_is_prefix_ctx = is_prefix_context(Some(class));
            }
            _ => {
                let b = layout_math(child, env, fonts);
                row_asc = row_asc.max(b.ascent_pt);
                row_desc = row_desc.max(b.descent_pt);
                items.push(RowItem::Placed {
                    b,
                    lspace: 0.0,
                    rspace: 0.0,
                });
                prev_is_prefix_ctx = false;
            }
        }
    }

    let mut out = MathBox::empty();
    let mut cur_x = 0.0_f32;
    for item in items {
        match item {
            RowItem::Placed { b, lspace, rspace } => {
                cur_x += lspace;
                let w = b.width_pt;
                out.place(b, cur_x, 0.0);
                cur_x += w + rspace;
            }
            RowItem::Fence {
                op,
                attrs,
                lspace,
                rspace,
                env: op_env,
            } => {
                cur_x += lspace;
                let symmetric = attrs
                    .get("symmetric")
                    .is_none_or(|v| !v.trim().eq_ignore_ascii_case("false"));
                let (mut top_y, mut bot_y) = if symmetric {
                    let half = (row_asc - axis).max(row_desc + axis) + fs * 0.08;
                    (-axis - half, -axis + half)
                } else {
                    (-(row_asc + fs * 0.06), row_desc + fs * 0.06)
                };
                if let Some(min_h) = attrs.get("minsize").and_then(|v| parse_math_len(v, fs)) {
                    let cur_h = bot_y - top_y;
                    if cur_h < min_h {
                        let pad = (min_h - cur_h) * 0.5;
                        top_y -= pad;
                        bot_y += pad;
                    }
                }
                if let Some(max_h) = attrs.get("maxsize").and_then(|v| parse_math_len(v, fs)) {
                    let cur_h = bot_y - top_y;
                    if cur_h > max_h && max_h > 0.0 {
                        let mid = (top_y + bot_y) * 0.5;
                        top_y = mid - max_h * 0.5;
                        bot_y = mid + max_h * 0.5;
                    }
                }
                let fence_box = if bot_y - top_y > op_env.eff_font_size() * 1.38 {
                    let (math_fid, math_tbl, metrics) = resolved_metrics(&op_env, fonts);
                    try_opentype_vertical_variant(
                        &op,
                        bot_y - top_y,
                        op_env.eff_font_size(),
                        metrics.axis_pt,
                        &op_env.color,
                        fonts,
                        math_fid,
                        math_tbl.as_ref(),
                        false,
                    )
                    .unwrap_or_else(|| {
                        build_stretchy_delimiter(
                            &op,
                            top_y,
                            bot_y,
                            op_env.eff_font_size(),
                            &op_env.color,
                        )
                    })
                } else {
                    layout_op_glyph(&op, classify_op(&op, &attrs), &op_env, fonts)
                };
                let w = fence_box.width_pt;
                out.place(fence_box, cur_x, 0.0);
                cur_x += w + rspace;
            }
        }
    }
    out.width_pt = cur_x;
    out
}

fn layout_mfenced(
    attrs: &MathAttrs,
    children: &[MathNode],
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let open = attrs.get("open").unwrap_or("(");
    let close = attrs.get("close").unwrap_or(")");
    let seps: Vec<char> = attrs
        .get("separators")
        .unwrap_or(",")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let mut seq = Vec::new();
    if !open.is_empty() {
        seq.push(MathNode::Mo {
            attrs: MathAttrs::default(),
            text: open.to_owned(),
        });
    }
    for (i, ch) in children.iter().enumerate() {
        if i > 0 && !seps.is_empty() {
            let sep = seps[(i - 1).min(seps.len() - 1)];
            seq.push(MathNode::Mo {
                attrs: MathAttrs::default(),
                text: sep.to_string(),
            });
        }
        seq.push(ch.clone());
    }
    if !close.is_empty() {
        seq.push(MathNode::Mo {
            attrs: MathAttrs::default(),
            text: close.to_owned(),
        });
    }
    layout_row(&seq, env, fonts)
}

// ---------------------------------------------------------------------------
// Fractions, scripts, radicals, limits, accents
// ---------------------------------------------------------------------------

fn layout_frac(
    attrs: &MathAttrs,
    num_node: &MathNode,
    den_node: &MathNode,
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let fs = env.eff_font_size();
    let (_, _, metrics) = resolved_metrics(env, fonts);
    let axis = metrics.axis_pt;
    let num = layout_math(num_node, &env.fraction_child_env(false), fonts);
    let den = layout_math(den_node, &env.fraction_child_env(true), fonts);

    let default_rule = metrics.fraction_rule_pt;
    let rule_h = match attrs.get("linethickness") {
        Some(v) => {
            let lv = v.trim().to_ascii_lowercase();
            match lv.as_str() {
                "0" | "0pt" | "0em" | "0px" | "none" => 0.0,
                "thin" => (default_rule * 0.6).max(0.35),
                "medium" => default_rule,
                "thick" => (default_rule * 1.8).min(2.4),
                _ => parse_math_len(v, fs).unwrap_or(default_rule).max(0.0),
            }
        }
        None => default_rule,
    };

    let side_pad = fs * 0.10;
    let inner_pad = fs * 0.09;
    let bar_w = num.width_pt.max(den.width_pt) + inner_pad * 2.0;
    let total_w = bar_w + side_pad * 2.0;

    let min_dy_num = -(axis + rule_h * 0.5 + metrics.fraction_num_gap_min_pt + num.descent_pt);
    let dy_num = min_dy_num.min(-metrics.fraction_num_shift_up_pt);
    let min_dy_den = -axis + rule_h * 0.5 + metrics.fraction_denom_gap_min_pt + den.ascent_pt;
    let dy_den = min_dy_den.max(metrics.fraction_denom_shift_down_pt);

    let mut out = MathBox::empty();
    let num_x = side_pad + (bar_w - num.width_pt) * 0.5;
    let den_x = side_pad + (bar_w - den.width_pt) * 0.5;
    out.place(num, num_x, dy_num);
    out.place(den, den_x, dy_den);

    if rule_h > 0.01 {
        out.primitives.push(MathPrimitive::Line {
            x1: side_pad,
            y1: -axis,
            x2: side_pad + bar_w,
            y2: -axis,
            color: env.color.clone(),
            width_pt: rule_h,
        });
        out.ascent_pt = out.ascent_pt.max(axis + rule_h * 0.5);
        out.descent_pt = out.descent_pt.max((-axis + rule_h * 0.5).max(0.0));
    }
    out.width_pt = total_w;
    out
}

fn layout_sup(
    base_node: &MathNode,
    sup_node: &MathNode,
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let base = layout_math(base_node, env, fonts);
    let sup = layout_math(sup_node, &env.child_script_env(env.cramped), fonts);
    let (fid, tbl, metrics) = resolved_metrics(env, fonts);
    let ic = base_rightmost_italic_correction_pt(&base, tbl.as_ref(), fid);
    layout_sup_boxes(base, sup, env, &metrics, ic)
}

fn layout_sup_boxes(
    base: MathBox,
    sup: MathBox,
    env: &MathEnv,
    metrics: &ResolvedMathMetrics,
    italic_corr_pt: f32,
) -> MathBox {
    let fs = env.eff_font_size();
    let shift_up = metrics
        .sup_shift_up_pt
        .max(base.ascent_pt - fs * 0.28 + sup.descent_pt);
    let kern = metrics.space_after_script_pt.max(fs * 0.03);
    let mut out = MathBox::empty();
    let sup_x = base.width_pt + italic_corr_pt + kern;
    out.place(base, 0.0, 0.0);
    out.place(sup, sup_x, -shift_up);
    out
}

fn layout_sub(
    base_node: &MathNode,
    sub_node: &MathNode,
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let base = layout_math(base_node, env, fonts);
    let sub = layout_math(sub_node, &env.child_script_env(true), fonts);
    let (_, _, metrics) = resolved_metrics(env, fonts);
    layout_sub_boxes(base, sub, env, &metrics)
}

fn layout_sub_boxes(
    base: MathBox,
    sub: MathBox,
    env: &MathEnv,
    metrics: &ResolvedMathMetrics,
) -> MathBox {
    let fs = env.eff_font_size();
    let shift_down = metrics
        .sub_shift_down_pt
        .max(base.descent_pt + fs * 0.10)
        .max(sub.ascent_pt - fs * 0.32);
    let kern = (metrics.space_after_script_pt * 0.67).max(fs * 0.02);
    let mut out = MathBox::empty();
    let sub_x = base.width_pt + kern;
    out.place(base, 0.0, 0.0);
    out.place(sub, sub_x, shift_down);
    out
}

fn layout_subsup(
    base_node: &MathNode,
    sub_node: &MathNode,
    sup_node: &MathNode,
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let base = layout_math(base_node, env, fonts);
    let sub = layout_math(sub_node, &env.child_script_env(true), fonts);
    let sup = layout_math(sup_node, &env.child_script_env(env.cramped), fonts);
    let (fid, tbl, metrics) = resolved_metrics(env, fonts);
    let ic = base_rightmost_italic_correction_pt(&base, tbl.as_ref(), fid);
    layout_subsup_boxes(base, Some(sub), Some(sup), env, &metrics, ic)
}

fn layout_subsup_boxes(
    base: MathBox,
    sub_opt: Option<MathBox>,
    sup_opt: Option<MathBox>,
    env: &MathEnv,
    metrics: &ResolvedMathMetrics,
    italic_corr_pt: f32,
) -> MathBox {
    let fs = env.eff_font_size();
    match (sub_opt, sup_opt) {
        (None, None) => base,
        (Some(sub), None) => layout_sub_boxes(base, sub, env, metrics),
        (None, Some(sup)) => layout_sup_boxes(base, sup, env, metrics, italic_corr_pt),
        (Some(sub), Some(sup)) => {
            let mut shift_up = metrics
                .sup_shift_up_pt
                .max(base.ascent_pt - fs * 0.28 + sup.descent_pt);
            let mut shift_down = metrics
                .sub_shift_down_pt
                .max(base.descent_pt + fs * 0.10)
                .max(sub.ascent_pt - fs * 0.32);
            let sup_bottom = -shift_up + sup.descent_pt;
            let sub_top = shift_down - sub.ascent_pt;
            let min_gap = metrics.sub_sup_gap_min_pt;
            if sup_bottom + min_gap > sub_top {
                let overlap = sup_bottom + min_gap - sub_top;
                shift_up += overlap * 0.55;
                shift_down += overlap * 0.45;
            }
            let x_sub = base.width_pt + fs * 0.03;
            let x_sup = x_sub + italic_corr_pt;
            let mut out = MathBox::empty();
            out.place(base, 0.0, 0.0);
            out.place(sub, x_sub, shift_down);
            out.place(sup, x_sup, -shift_up);
            out
        }
    }
}

fn layout_multiscripts(
    base_node: &MathNode,
    post: &[(MathNode, MathNode)],
    pre: &[(MathNode, MathNode)],
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let (fid, tbl, metrics) = resolved_metrics(env, fonts);
    let mut cur = MathBox::empty();
    let mut x = 0.0_f32;
    for (sub_n, sup_n) in pre {
        let sub = (!matches!(sub_n, MathNode::NoneSlot))
            .then(|| layout_math(sub_n, &env.child_script_env(true), fonts));
        let sup = (!matches!(sup_n, MathNode::NoneSlot))
            .then(|| layout_math(sup_n, &env.child_script_env(env.cramped), fonts));
        let pair_w = sub
            .as_ref()
            .map_or(0.0, |b| b.width_pt)
            .max(sup.as_ref().map_or(0.0, |b| b.width_pt));
        if let Some(s) = sub {
            let off = (pair_w - s.width_pt).max(0.0);
            cur.place(s, x + off, metrics.sub_shift_down_pt);
        }
        if let Some(s) = sup {
            let off = (pair_w - s.width_pt).max(0.0);
            cur.place(s, x + off, -metrics.sup_shift_up_pt);
        }
        x += pair_w + env.eff_font_size() * 0.04;
    }
    let base = layout_math(base_node, env, fonts);
    let mut combined = MathBox::empty();
    combined.place(cur, 0.0, 0.0);
    combined.place(base, x, 0.0);
    for (sub_n, sup_n) in post {
        let sub = (!matches!(sub_n, MathNode::NoneSlot))
            .then(|| layout_math(sub_n, &env.child_script_env(true), fonts));
        let sup = (!matches!(sup_n, MathNode::NoneSlot))
            .then(|| layout_math(sup_n, &env.child_script_env(env.cramped), fonts));
        let ic = base_rightmost_italic_correction_pt(&combined, tbl.as_ref(), fid);
        combined = layout_subsup_boxes(combined, sub, sup, env, &metrics, ic);
    }
    combined
}

fn layout_radical(
    rad: MathBox,
    index: Option<MathBox>,
    env: &MathEnv,
    metrics: &ResolvedMathMetrics,
) -> MathBox {
    let fs = env.eff_font_size();
    let rule_w = metrics.radical_rule_pt;
    let y_top = -(rad.ascent_pt + metrics.radical_gap_pt + rule_w * 0.5);
    let y_bot = rad.descent_pt + fs * 0.08;
    let rad_h = (y_bot - y_top).max(fs);
    let sym_w = (fs * 0.58).max(rad_h * 0.24).min(fs * 0.95);
    let y_hook = y_bot - rad_h * metrics.radical_degree_bottom_raise_ratio;

    let mut x0 = 0.0_f32;
    let mut idx_shift_x = 0.0_f32;
    let mut dy_idx = 0.0_f32;
    if let Some(ref idx) = index {
        let reserve = sym_w * 0.45;
        if idx.width_pt > reserve {
            x0 = idx.width_pt - reserve + fs * 0.04;
        }
        idx_shift_x = x0 + reserve - idx.width_pt;
        dy_idx = y_hook - fs * 0.14 - idx.descent_pt;
    }

    let rad_pad_l = fs * 0.08;
    let rad_pad_r = fs * 0.10;
    let x_rad = x0 + sym_w + rad_pad_l;
    let x_end = x_rad + rad.width_pt + rad_pad_r;

    let cmds = vec![
        MathPathCmd::MoveTo {
            x: x0 + sym_w * 0.04,
            y: y_hook + rad_h * 0.06,
        },
        MathPathCmd::LineTo {
            x: x0 + sym_w * 0.26,
            y: y_hook,
        },
        MathPathCmd::LineTo {
            x: x0 + sym_w * 0.56,
            y: y_bot,
        },
        MathPathCmd::LineTo {
            x: x0 + sym_w,
            y: y_top,
        },
        MathPathCmd::LineTo { x: x_end, y: y_top },
    ];

    let mut out = MathBox::empty();
    if let Some(idx) = index {
        out.place(idx, idx_shift_x, dy_idx);
    }
    out.place(rad, x_rad, 0.0);
    out.primitives.push(MathPrimitive::Path {
        commands: cmds,
        fill: None,
        stroke: Some((env.color.clone(), rule_w)),
    });
    out.ascent_pt = out
        .ascent_pt
        .max((-y_top + rule_w * 0.5 + metrics.radical_extra_ascender_pt).max(0.0));
    out.descent_pt = out.descent_pt.max((y_bot + rule_w * 0.5).max(0.0));
    out.width_pt = x_end;
    out
}

fn layout_under_over(
    attrs: &MathAttrs,
    base_node: &MathNode,
    under_node: Option<&MathNode>,
    over_node: Option<&MathNode>,
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let (fid, tbl, metrics) = resolved_metrics(env, fonts);
    let is_accent_over = attrs
        .get("accent")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
        || over_node.is_some_and(|n| {
            node_plain_text(n).is_some_and(|t| is_accent_bar(t) || is_horizontal_brace(t))
        });
    let is_accent_under = attrs
        .get("accentunder")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
        || under_node.is_some_and(|n| {
            node_plain_text(n).is_some_and(|t| is_accent_bar(t) || is_horizontal_brace(t))
        });

    let movable = is_movable_limits_base(base_node)
        && !attrs
            .get("movablelimits")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("false"));

    if !env.display_style && movable && !is_accent_over && !is_accent_under {
        let base = layout_math(base_node, env, fonts);
        let sub = under_node.map(|n| layout_math(n, &env.child_script_env(true), fonts));
        let sup = over_node.map(|n| layout_math(n, &env.child_script_env(env.cramped), fonts));
        let ic = base_rightmost_italic_correction_pt(&base, tbl.as_ref(), fid);
        return layout_subsup_boxes(base, sub, sup, env, &metrics, ic);
    }

    let fs = env.eff_font_size();
    let base = layout_math(base_node, env, fonts);
    let is_overbar = over_node.is_some_and(|n| node_plain_text(n).is_some_and(is_accent_bar));
    let is_underbar = under_node.is_some_and(|n| node_plain_text(n).is_some_and(is_accent_bar));

    let under_box = under_node.map(|n| {
        if let Some(t) = node_plain_text(n) {
            if is_accent_bar(t) {
                let sw = metrics.underbar_rule_pt;
                return MathBox {
                    width_pt: base.width_pt,
                    ascent_pt: sw * 0.5,
                    descent_pt: sw * 0.5,
                    primitives: vec![MathPrimitive::Line {
                        x1: 0.0,
                        y1: 0.0,
                        x2: base.width_pt,
                        y2: 0.0,
                        color: env.color.clone(),
                        width_pt: sw,
                    }],
                };
            }
            if is_horizontal_brace(t) {
                return build_horizontal_brace(false, base.width_pt.max(fs), fs, &env.color);
            }
        }
        let s_env = if is_accent_under {
            with_cramped(env, true)
        } else {
            env.child_script_env(true)
        };
        layout_math(n, &s_env, fonts)
    });

    let over_box = over_node.map(|n| {
        if let Some(t) = node_plain_text(n) {
            if is_accent_bar(t) {
                let sw = metrics.overbar_rule_pt;
                return MathBox {
                    width_pt: base.width_pt,
                    ascent_pt: sw * 0.5,
                    descent_pt: sw * 0.5,
                    primitives: vec![MathPrimitive::Line {
                        x1: 0.0,
                        y1: 0.0,
                        x2: base.width_pt,
                        y2: 0.0,
                        color: env.color.clone(),
                        width_pt: sw,
                    }],
                };
            }
            if is_horizontal_brace(t) {
                return build_horizontal_brace(true, base.width_pt.max(fs), fs, &env.color);
            }
        }
        let s_env = if is_accent_over {
            with_cramped(env, false)
        } else {
            env.child_script_env(false)
        };
        layout_math(n, &s_env, fonts)
    });

    let base_asc = base.ascent_pt;
    let base_desc = base.descent_pt;
    let top_accent_x = if is_accent_over && !is_overbar {
        base_top_accent_x_pt(&base, tbl.as_ref(), fid)
    } else {
        None
    };

    let mut max_w = base
        .width_pt
        .max(under_box.as_ref().map_or(0.0, |b| b.width_pt))
        .max(over_box.as_ref().map_or(0.0, |b| b.width_pt));

    let base_x = (max_w - base.width_pt) * 0.5;
    let mut out = MathBox::empty();
    out.place(base, base_x, 0.0);

    if let Some(over) = over_box {
        let gap = if is_overbar {
            metrics.overbar_gap_pt
        } else if is_accent_over {
            fs * 0.09
        } else {
            metrics.upper_limit_gap_min_pt.max(fs * 0.14)
        };
        let dy = -(base_asc + gap + over.descent_pt);
        let ox = if let Some(attach_x) = top_accent_x {
            let target_x = base_x + attach_x - over.width_pt * 0.5;
            max_w = max_w.max(target_x + over.width_pt);
            target_x.max(0.0)
        } else {
            (max_w - over.width_pt) * 0.5
        };
        out.place(over, ox, dy);
    }
    if let Some(under) = under_box {
        let gap = if is_underbar {
            metrics.underbar_gap_pt
        } else if is_accent_under {
            fs * 0.09
        } else {
            metrics.lower_limit_gap_min_pt.max(fs * 0.14)
        };
        let dy = base_desc + gap + under.ascent_pt;
        let ux = (max_w - under.width_pt) * 0.5;
        out.place(under, ux, dy);
    }
    out.width_pt = max_w;
    out
}

// ---------------------------------------------------------------------------
// Matrices & aligned tables (<mtable>)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellAlign {
    Left,
    Center,
    Right,
}

fn parse_cell_align(raw: &str) -> CellAlign {
    match raw.trim().to_ascii_lowercase().as_str() {
        "left" | "start" => CellAlign::Left,
        "right" | "end" => CellAlign::Right,
        _ => CellAlign::Center,
    }
}

fn parse_table_align_list(raw: Option<&str>) -> Vec<CellAlign> {
    raw.map(|s| s.split_whitespace().map(parse_cell_align).collect())
        .unwrap_or_default()
}

fn parse_line_style_list(raw: Option<&str>) -> Vec<bool> {
    raw.map(|s| {
        s.split_whitespace()
            .map(|t| !t.eq_ignore_ascii_case("none"))
            .collect()
    })
    .unwrap_or_default()
}

fn layout_table(
    attrs: &MathAttrs,
    row_nodes: &[MathNode],
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let fs = env.eff_font_size();
    let axis = env.axis_pt();
    let col_aligns = parse_table_align_list(attrs.get("columnalign"));
    let col_gap = attrs
        .get("columnspacing")
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| parse_math_len(v, fs))
        .unwrap_or(fs * 0.65);
    let row_gap = attrs
        .get("rowspacing")
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| parse_math_len(v, fs))
        .unwrap_or(fs * 0.35);
    let col_lines = parse_line_style_list(attrs.get("columnlines"));
    let row_lines = parse_line_style_list(attrs.get("rowlines"));
    let has_frame = attrs
        .get("frame")
        .is_some_and(|v| !v.trim().eq_ignore_ascii_case("none"));
    let sw = (fs * 0.05).clamp(0.4, 0.9);

    let mut grid: Vec<Vec<(MathBox, Option<CellAlign>)>> = Vec::with_capacity(row_nodes.len());
    let mut num_cols = 0usize;
    for rn in row_nodes {
        let cells = match rn {
            MathNode::Mtr { cells, .. } => cells.as_slice(),
            other => std::slice::from_ref(other),
        };
        let mut row_out = Vec::with_capacity(cells.len());
        for cn in cells {
            let cell_align = cn.attrs().and_then(|a| {
                a.get("columnalign").map(parse_cell_align).or_else(|| {
                    a.get("style").and_then(|st| {
                        st.split(';').find_map(|d| {
                            let (k, v) = d.split_once(':')?;
                            k.trim()
                                .eq_ignore_ascii_case("text-align")
                                .then(|| parse_cell_align(v))
                        })
                    })
                })
            });
            let cb = layout_math(cn, env, fonts);
            row_out.push((cb, cell_align));
        }
        num_cols = num_cols.max(row_out.len());
        grid.push(row_out);
    }
    if grid.is_empty() || num_cols == 0 {
        return MathBox::empty();
    }

    let mut col_widths = vec![0.0_f32; num_cols];
    let mut row_ascents = vec![fs * 0.72; grid.len()];
    let mut row_descents = vec![fs * 0.24; grid.len()];

    for (r, row) in grid.iter().enumerate() {
        for (c, (cb, _)) in row.iter().enumerate() {
            col_widths[c] = col_widths[c].max(cb.width_pt);
            row_ascents[r] = row_ascents[r].max(cb.ascent_pt);
            row_descents[r] = row_descents[r].max(cb.descent_pt);
        }
    }

    let pad_x = if has_frame { fs * 0.35 } else { fs * 0.12 };
    let pad_y = if has_frame { fs * 0.25 } else { fs * 0.08 };

    let total_rows = grid.len();
    let total_w =
        pad_x * 2.0 + col_widths.iter().sum::<f32>() + col_gap * num_cols.saturating_sub(1) as f32;
    let total_h = pad_y * 2.0
        + row_ascents.iter().sum::<f32>()
        + row_descents.iter().sum::<f32>()
        + row_gap * total_rows.saturating_sub(1) as f32;

    // Vertically center the table on `-axis`.
    let top_y = -axis - total_h * 0.5;
    let mut out = MathBox::empty();
    let mut cur_y = top_y + pad_y;
    let mut row_divider_ys = Vec::new();

    for (r, row) in grid.into_iter().enumerate() {
        let baseline_y = cur_y + row_ascents[r];
        let mut cur_x = pad_x;
        for (c, (cb, explicit_align)) in row.into_iter().enumerate() {
            let align = explicit_align
                .or_else(|| {
                    if col_aligns.is_empty() {
                        None
                    } else {
                        Some(col_aligns[c.min(col_aligns.len() - 1)])
                    }
                })
                .unwrap_or(CellAlign::Center);
            let ox = match align {
                CellAlign::Left => 0.0,
                CellAlign::Center => (col_widths[c] - cb.width_pt) * 0.5,
                CellAlign::Right => col_widths[c] - cb.width_pt,
            };
            out.place(cb, cur_x + ox, baseline_y);
            cur_x += col_widths[c] + col_gap;
        }
        cur_y += row_ascents[r] + row_descents[r];
        if r + 1 < total_rows {
            row_divider_ys.push(cur_y + row_gap * 0.5);
            cur_y += row_gap;
        }
    }

    for (r, &y) in row_divider_ys.iter().enumerate() {
        if !row_lines.is_empty() && row_lines[r.min(row_lines.len() - 1)] {
            out.primitives.push(MathPrimitive::Line {
                x1: 0.0,
                y1: y,
                x2: total_w,
                y2: y,
                color: env.color.clone(),
                width_pt: sw,
            });
        }
    }

    let mut cx = pad_x;
    for (c, &cw) in col_widths
        .iter()
        .enumerate()
        .take(num_cols.saturating_sub(1))
    {
        cx += cw;
        let line_x = cx + col_gap * 0.5;
        if !col_lines.is_empty() && col_lines[c.min(col_lines.len() - 1)] {
            out.primitives.push(MathPrimitive::Line {
                x1: line_x,
                y1: top_y,
                x2: line_x,
                y2: top_y + total_h,
                color: env.color.clone(),
                width_pt: sw,
            });
        }
        cx += col_gap;
    }

    if has_frame {
        out.primitives.push(MathPrimitive::Rect {
            x: 0.0,
            y: top_y,
            w: total_w,
            h: total_h,
            fill: None,
            stroke: Some((env.color.clone(), sw)),
        });
    }

    out.width_pt = total_w;
    out.ascent_pt = out.ascent_pt.max((-top_y).max(0.0));
    out.descent_pt = out.descent_pt.max((top_y + total_h).max(0.0));
    out
}

// ---------------------------------------------------------------------------
// Spaces, error, enclosures
// ---------------------------------------------------------------------------

fn layout_mspace(attrs: &MathAttrs, env: &MathEnv) -> MathBox {
    let fs = env.eff_font_size();
    let w = attrs
        .get("width")
        .and_then(|v| parse_math_len(v, fs))
        .unwrap_or(0.0)
        .max(0.0);
    let h = attrs
        .get("height")
        .and_then(|v| parse_math_len(v, fs))
        .unwrap_or(0.0)
        .max(0.0);
    let d = attrs
        .get("depth")
        .and_then(|v| parse_math_len(v, fs))
        .unwrap_or(0.0)
        .max(0.0);
    MathBox::spacer(w, h, d)
}

fn layout_error(children: &[MathNode], env: &MathEnv, fonts: &FontBundle) -> MathBox {
    let fs = env.eff_font_size();
    let pad = fs * 0.16;
    let mut err_env = env.clone();
    err_env.color = PaintColor::rgb(185, 28, 28);
    let inner = layout_row(children, &err_env, fonts);
    let w = inner.width_pt + pad * 2.0;
    let asc = inner.ascent_pt + pad;
    let desc = inner.descent_pt + pad;
    let mut out = MathBox::empty();
    out.primitives.push(MathPrimitive::Rect {
        x: 0.0,
        y: -asc,
        w,
        h: asc + desc,
        fill: Some(PaintColor::rgb(254, 242, 242)),
        stroke: Some((PaintColor::rgb(220, 38, 38), 0.7)),
    });
    out.place(inner, pad, 0.0);
    out.width_pt = w;
    out.ascent_pt = asc;
    out.descent_pt = desc;
    out
}

fn layout_enclose(
    attrs: &MathAttrs,
    children: &[MathNode],
    env: &MathEnv,
    fonts: &FontBundle,
) -> MathBox {
    let fs = env.eff_font_size();
    let sw = (fs * 0.055).clamp(0.45, 0.95);
    let inner = layout_row(children, env, fonts);
    let notations: Vec<String> = attrs
        .get("notation")
        .unwrap_or("longdiv")
        .split_whitespace()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    if notations.iter().any(|n| n == "radical") {
        let (_, _, metrics) = resolved_metrics(env, fonts);
        return layout_radical(inner, None, env, &metrics);
    }

    let pad = fs * 0.24;
    let w = inner.width_pt + pad * 2.0;
    let asc = inner.ascent_pt + pad;
    let desc = inner.descent_pt + pad;
    let y0 = -asc;
    let y1 = desc;
    let mut out = MathBox::empty();
    out.place(inner, pad, 0.0);
    out.width_pt = w;
    out.ascent_pt = asc;
    out.descent_pt = desc;

    let stroke = Some((env.color.clone(), sw));
    for n in notations {
        match n.as_str() {
            "box" | "roundedbox" => {
                out.primitives.push(MathPrimitive::Rect {
                    x: 0.0,
                    y: y0,
                    w,
                    h: asc + desc,
                    fill: None,
                    stroke: stroke.clone(),
                });
            }
            "top" => out.primitives.push(MathPrimitive::Line {
                x1: 0.0,
                y1: y0,
                x2: w,
                y2: y0,
                color: env.color.clone(),
                width_pt: sw,
            }),
            "bottom" => out.primitives.push(MathPrimitive::Line {
                x1: 0.0,
                y1,
                x2: w,
                y2: y1,
                color: env.color.clone(),
                width_pt: sw,
            }),
            "left" => out.primitives.push(MathPrimitive::Line {
                x1: 0.0,
                y1: y0,
                x2: 0.0,
                y2: y1,
                color: env.color.clone(),
                width_pt: sw,
            }),
            "right" => out.primitives.push(MathPrimitive::Line {
                x1: w,
                y1: y0,
                x2: w,
                y2: y1,
                color: env.color.clone(),
                width_pt: sw,
            }),
            "actuarial" => {
                out.primitives.push(MathPrimitive::Line {
                    x1: 0.0,
                    y1: y0,
                    x2: w,
                    y2: y0,
                    color: env.color.clone(),
                    width_pt: sw,
                });
                out.primitives.push(MathPrimitive::Line {
                    x1: w,
                    y1: y0,
                    x2: w,
                    y2: y1,
                    color: env.color.clone(),
                    width_pt: sw,
                });
            }
            "updiagonalstrike" => out.primitives.push(MathPrimitive::Line {
                x1: 0.0,
                y1,
                x2: w,
                y2: y0,
                color: env.color.clone(),
                width_pt: sw,
            }),
            "downdiagonalstrike" => out.primitives.push(MathPrimitive::Line {
                x1: 0.0,
                y1: y0,
                x2: w,
                y2: y1,
                color: env.color.clone(),
                width_pt: sw,
            }),
            "horizontalstrike" => {
                let mid = (y0 + y1) * 0.5;
                out.primitives.push(MathPrimitive::Line {
                    x1: 0.0,
                    y1: mid,
                    x2: w,
                    y2: mid,
                    color: env.color.clone(),
                    width_pt: sw,
                });
            }
            "verticalstrike" => {
                let mid = w * 0.5;
                out.primitives.push(MathPrimitive::Line {
                    x1: mid,
                    y1: y0,
                    x2: mid,
                    y2: y1,
                    color: env.color.clone(),
                    width_pt: sw,
                });
            }
            _ => {}
        }
    }
    out
}

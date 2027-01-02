// SPDX-License-Identifier: MIT OR Apache-2.0

//! CSS Color 4/5 expression evaluation (`color-mix`, relative colors, RGB/HSL/hex/named colors).

use super::*;

pub(super) fn eval_css_color_functions(input: &str, depth: usize) -> String {
    if depth >= MAX_EXPR_DEPTH {
        return input.to_owned();
    }
    let trimmed = input.trim();
    if let Some(rgba) = eval_color_expr(trimmed, depth) {
        return format_rgba(rgba);
    }

    // Also evaluate color functions embedded inside larger values (e.g. `drop-shadow(...)`, `1px solid color-mix(...)`).
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let next_fn = ["color-mix(", "color(from ", "hsl(from ", "rgb(from "]
            .iter()
            .filter_map(|pat| find_ascii_ci(&input[i..], pat).map(|r| (r, *pat)))
            .min_by_key(|(r, _)| *r);
        let Some((rel, pat)) = next_fn else {
            out.push_str(&input[i..]);
            break;
        };
        let start = i + rel;
        out.push_str(&input[i..start]);
        let paren_offset = pat.find('(').unwrap_or(0);
        let arg_start = start + paren_offset + 1;
        let Some(close_rel) = find_matching_paren(&input[arg_start..]) else {
            out.push_str(&input[start..]);
            break;
        };
        let full_call = &input[start..arg_start + close_rel + 1];
        if let Some(rgba) = eval_color_expr(full_call, depth + 1) {
            out.push_str(&format_rgba(rgba));
        } else {
            out.push_str(full_call);
        }
        i = arg_start + close_rel + 1;
    }
    out
}

pub(super) type Rgba = [f64; 4]; // r, g, b in [0, 255], a in [0, 1]

pub(super) fn eval_color_expr(expr: &str, depth: usize) -> Option<Rgba> {
    if depth >= MAX_EXPR_DEPTH {
        return None;
    }
    let s = expr.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(inner) = strip_func_ci(s, "color-mix") {
        return eval_color_mix(inner, depth + 1);
    }
    if let Some(inner) = strip_func_ci(s, "hsl")
        && strip_prefix_ci(inner.trim_start(), "from ").is_some()
    {
        return eval_relative_hsl(inner, depth + 1);
    }
    if let Some(inner) = strip_func_ci(s, "rgb")
        && strip_prefix_ci(inner.trim_start(), "from ").is_some()
    {
        return eval_relative_rgb(inner, depth + 1);
    }
    if let Some(inner) = strip_func_ci(s, "color")
        && strip_prefix_ci(inner.trim_start(), "from ").is_some()
    {
        return eval_relative_color(inner, depth + 1);
    }
    parse_static_color(s)
}

pub(super) fn eval_color_mix(inner: &str, depth: usize) -> Option<Rgba> {
    let args = split_top_level_delim(inner, ',');
    if args.len() != 3 {
        return None;
    }
    // args[0] is e.g. `in srgb`
    let (c1, p1) = parse_mix_stop(args[1].trim(), depth)?;
    let (c2, p2) = parse_mix_stop(args[2].trim(), depth)?;

    let (w1, w2) = match (p1, p2) {
        (Some(a), Some(b)) => (a, b),
        (Some(a), None) => (a, 1.0 - a),
        (None, Some(b)) => (1.0 - b, b),
        (None, None) => (0.5, 0.5),
    };
    let sum = w1 + w2;
    if sum <= 0.0 {
        return Some([0.0, 0.0, 0.0, 0.0]);
    }
    let alpha_mult = if sum < 1.0 { sum } else { 1.0 };
    let n1 = w1 / sum;
    let n2 = w2 / sum;
    let a = (c1[3] * n1 + c2[3] * n2) * alpha_mult;
    if a <= 1e-9 {
        return Some([0.0, 0.0, 0.0, 0.0]);
    }
    let premul_a = c1[3] * n1 + c2[3] * n2;
    let mix_ch =
        |i: usize| ((c1[i] * c1[3] * n1 + c2[i] * c2[3] * n2) / premul_a).clamp(0.0, 255.0);
    Some([mix_ch(0), mix_ch(1), mix_ch(2), a.clamp(0.0, 1.0)])
}

pub(super) fn parse_mix_stop(stop: &str, depth: usize) -> Option<(Rgba, Option<f64>)> {
    let tokens = split_top_level_ws(stop);
    match tokens.as_slice() {
        [c] => Some((eval_color_expr(c, depth)?, None)),
        [a, b] => {
            if let Some(pct) = parse_percent(b) {
                Some((eval_color_expr(a, depth)?, Some(pct)))
            } else if let Some(pct) = parse_percent(a) {
                Some((eval_color_expr(b, depth)?, Some(pct)))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn eval_relative_hsl(inner: &str, depth: usize) -> Option<Rgba> {
    let rest = strip_prefix_ci(inner.trim_start(), "from ")?.trim_start();
    let (origin_str, tail) = split_first_top_level_token(rest)?;
    let origin = eval_color_expr(origin_str, depth)?;
    let (h0, s0, l0) = rgb_to_hsl(origin);
    let a0 = origin[3];

    let (channels_str, alpha_str) = split_top_level_slash(tail);
    let ch = split_top_level_ws(channels_str);
    if ch.len() != 3 {
        return None;
    }
    let env = [
        ("h", h0),
        ("s", s0),
        ("l", l0),
        ("alpha", a0),
        ("r", origin[0]),
        ("g", origin[1]),
        ("b", origin[2]),
    ];
    let h = eval_math_expr(ch[0], &env, 0)?;
    let s = eval_math_expr(ch[1], &env, 0)?.clamp(0.0, 100.0);
    let l = eval_math_expr(ch[2], &env, 0)?.clamp(0.0, 100.0);
    let a = match alpha_str {
        Some(a_expr) => eval_math_expr(a_expr.trim(), &env, 0)?.clamp(0.0, 1.0),
        None => a0,
    };
    Some(hsl_to_rgb(h, s, l, a))
}

pub(super) fn eval_relative_rgb(inner: &str, depth: usize) -> Option<Rgba> {
    let rest = strip_prefix_ci(inner.trim_start(), "from ")?.trim_start();
    let (origin_str, tail) = split_first_top_level_token(rest)?;
    let origin = eval_color_expr(origin_str, depth)?;
    let (channels_str, alpha_str) = split_top_level_slash(tail);
    let ch = split_top_level_ws(channels_str);
    if ch.len() != 3 {
        return None;
    }
    let env = [
        ("r", origin[0]),
        ("g", origin[1]),
        ("b", origin[2]),
        ("alpha", origin[3]),
    ];
    let r = eval_math_expr(ch[0], &env, 0)?.clamp(0.0, 255.0);
    let g = eval_math_expr(ch[1], &env, 0)?.clamp(0.0, 255.0);
    let b = eval_math_expr(ch[2], &env, 0)?.clamp(0.0, 255.0);
    let a = match alpha_str {
        Some(a_expr) => eval_math_expr(a_expr.trim(), &env, 0)?.clamp(0.0, 1.0),
        None => origin[3],
    };
    Some([r, g, b, a])
}

/// Evaluates `color(from <origin> srgb|srgb-linear <c0> <c1> <c2> [/ <alpha>])`.
pub(super) fn eval_relative_color(inner: &str, depth: usize) -> Option<Rgba> {
    let rest = strip_prefix_ci(inner.trim_start(), "from ")?.trim_start();
    let (origin_str, after_origin) = split_first_top_level_token(rest)?;
    let origin = eval_color_expr(origin_str, depth)?;
    let (space, tail) = split_first_top_level_token(after_origin.trim_start())?;

    let (r0, g0, b0) = if space.eq_ignore_ascii_case("srgb-linear") {
        (
            srgb_to_linear(origin[0] / 255.0),
            srgb_to_linear(origin[1] / 255.0),
            srgb_to_linear(origin[2] / 255.0),
        )
    } else if space.eq_ignore_ascii_case("srgb") {
        (origin[0] / 255.0, origin[1] / 255.0, origin[2] / 255.0)
    } else {
        return None;
    };

    let (channels_str, alpha_str) = split_top_level_slash(tail);
    let ch = split_top_level_ws(channels_str);
    if ch.len() != 3 {
        return None;
    }
    let env = [("r", r0), ("g", g0), ("b", b0), ("alpha", origin[3])];
    let c0 = eval_math_expr(ch[0], &env, 0)?;
    let c1 = eval_math_expr(ch[1], &env, 0)?;
    let c2 = eval_math_expr(ch[2], &env, 0)?;
    let a = match alpha_str {
        Some(a_expr) => eval_math_expr(a_expr.trim(), &env, 0)?.clamp(0.0, 1.0),
        None => origin[3],
    };

    if space.eq_ignore_ascii_case("srgb-linear") {
        Some([
            linear_to_srgb(c0).clamp(0.0, 1.0) * 255.0,
            linear_to_srgb(c1).clamp(0.0, 1.0) * 255.0,
            linear_to_srgb(c2).clamp(0.0, 1.0) * 255.0,
            a,
        ])
    } else {
        Some([
            c0.clamp(0.0, 1.0) * 255.0,
            c1.clamp(0.0, 1.0) * 255.0,
            c2.clamp(0.0, 1.0) * 255.0,
            a,
        ])
    }
}

pub(super) fn srgb_to_linear(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn linear_to_srgb(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

pub(super) fn parse_static_color(s: &str) -> Option<Rgba> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("transparent") {
        return Some([0.0, 0.0, 0.0, 0.0]);
    }
    if let Some(hex) = s.strip_prefix('#') {
        return parse_hex(hex);
    }
    if let Some(inner) = strip_func_ci(s, "rgb").or_else(|| strip_func_ci(s, "rgba")) {
        return parse_rgb_fn(inner);
    }
    if let Some(inner) = strip_func_ci(s, "hsl").or_else(|| strip_func_ci(s, "hsla")) {
        return parse_hsl_fn(inner);
    }
    named_css_color(s)
}

pub(super) fn parse_hex(hex: &str) -> Option<Rgba> {
    let (r, g, b, a) = cssparser::color::parse_hash_color(hex.as_bytes()).ok()?;
    Some([f64::from(r), f64::from(g), f64::from(b), f64::from(a)])
}

pub(super) fn parse_rgb_fn(inner: &str) -> Option<Rgba> {
    let parse_ch = |tok: &str| -> Option<f64> {
        let t = tok.trim();
        if let Some(p) = t.strip_suffix('%') {
            Some((p.trim().parse::<f64>().ok()? * 2.55).clamp(0.0, 255.0))
        } else {
            Some(t.parse::<f64>().ok()?.clamp(0.0, 255.0))
        }
    };
    let parse_alpha = |tok: &str| -> Option<f64> {
        let t = tok.trim();
        if let Some(p) = t.strip_suffix('%') {
            Some((p.trim().parse::<f64>().ok()? / 100.0).clamp(0.0, 1.0))
        } else {
            Some(t.parse::<f64>().ok()?.clamp(0.0, 1.0))
        }
    };
    if inner.contains(',') {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() != 3 && parts.len() != 4 {
            return None;
        }
        let a = if parts.len() == 4 {
            parse_alpha(parts[3])?
        } else {
            1.0
        };
        return Some([
            parse_ch(parts[0])?,
            parse_ch(parts[1])?,
            parse_ch(parts[2])?,
            a,
        ]);
    }
    let (channels, alpha) = split_top_level_slash(inner);
    let parts = split_top_level_ws(channels);
    if parts.len() != 3 {
        return None;
    }
    let a = match alpha {
        Some(tok) => parse_alpha(tok)?,
        None => 1.0,
    };
    Some([
        parse_ch(parts[0])?,
        parse_ch(parts[1])?,
        parse_ch(parts[2])?,
        a,
    ])
}

pub(super) fn parse_hsl_fn(inner: &str) -> Option<Rgba> {
    let parse_angle = |tok: &str| -> Option<f64> {
        let t = tok.trim();
        let num = t
            .strip_suffix("deg")
            .or_else(|| t.strip_suffix("DEG"))
            .unwrap_or(t);
        num.trim().parse::<f64>().ok()
    };
    let parse_pct = |tok: &str| -> Option<f64> {
        let t = tok.trim().strip_suffix('%').unwrap_or(tok.trim());
        Some(t.trim().parse::<f64>().ok()?.clamp(0.0, 100.0))
    };
    let parse_alpha = |tok: &str| -> Option<f64> {
        let t = tok.trim();
        if let Some(p) = t.strip_suffix('%') {
            Some((p.trim().parse::<f64>().ok()? / 100.0).clamp(0.0, 1.0))
        } else {
            Some(t.parse::<f64>().ok()?.clamp(0.0, 1.0))
        }
    };
    if inner.contains(',') {
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() != 3 && parts.len() != 4 {
            return None;
        }
        let a = if parts.len() == 4 {
            parse_alpha(parts[3])?
        } else {
            1.0
        };
        return Some(hsl_to_rgb(
            parse_angle(parts[0])?,
            parse_pct(parts[1])?,
            parse_pct(parts[2])?,
            a,
        ));
    }
    let (channels, alpha) = split_top_level_slash(inner);
    let parts = split_top_level_ws(channels);
    if parts.len() != 3 {
        return None;
    }
    let a = match alpha {
        Some(tok) => parse_alpha(tok)?,
        None => 1.0,
    };
    Some(hsl_to_rgb(
        parse_angle(parts[0])?,
        parse_pct(parts[1])?,
        parse_pct(parts[2])?,
        a,
    ))
}

pub(super) fn rgb_to_hsl(rgba: Rgba) -> (f64, f64, f64) {
    let r = (rgba[0] / 255.0).clamp(0.0, 1.0);
    let g = (rgba[1] / 255.0).clamp(0.0, 1.0);
    let b = (rgba[2] / 255.0).clamp(0.0, 1.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let l = (max + min) * 0.5;
    if d <= 1e-12 {
        return (0.0, 0.0, l * 100.0);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() <= 1e-12 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() <= 1e-12 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    ((h * 60.0).rem_euclid(360.0), s * 100.0, l * 100.0)
}

pub(super) fn hsl_to_rgb(h: f64, s: f64, l: f64, a: f64) -> Rgba {
    let h = h.rem_euclid(360.0) / 360.0;
    let s = (s / 100.0).clamp(0.0, 1.0);
    let l = (l / 100.0).clamp(0.0, 1.0);
    if s <= 1e-12 {
        let v = l * 255.0;
        return [v, v, v, a];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue2rgb = |mut t: f64| -> f64 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [
        hue2rgb(h + 1.0 / 3.0) * 255.0,
        hue2rgb(h) * 255.0,
        hue2rgb(h - 1.0 / 3.0) * 255.0,
        a,
    ]
}

pub(super) fn format_rgba(rgba: Rgba) -> String {
    let r = rgba[0].round().clamp(0.0, 255.0) as u8;
    let g = rgba[1].round().clamp(0.0, 255.0) as u8;
    let b = rgba[2].round().clamp(0.0, 255.0) as u8;
    let a = rgba[3].clamp(0.0, 1.0);
    if a <= 1e-6 {
        return "transparent".to_owned();
    }
    if a >= 1.0 - 1e-4 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        let a_str = format!("{a:.3}");
        let a_trimmed = a_str.trim_end_matches('0').trim_end_matches('.');
        format!("rgba({r},{g},{b},{a_trimmed})")
    }
}

pub(super) fn named_css_color(name: &str) -> Option<Rgba> {
    if !name.is_ascii() || name.len() > 32 {
        return None;
    }
    let mut lower = [0u8; 32];
    for (dst, &src) in lower.iter_mut().zip(name.as_bytes()) {
        *dst = src.to_ascii_lowercase();
    }
    let lower_str = std::str::from_utf8(&lower[..name.len()]).ok()?;
    let (r, g, b) = cssparser::color::parse_named_color(lower_str).ok()?;
    Some([f64::from(r), f64::from(g), f64::from(b), 1.0])
}

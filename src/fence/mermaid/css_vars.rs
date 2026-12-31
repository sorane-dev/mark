// SPDX-License-Identifier: MIT OR Apache-2.0

//! Resolve Mermaid v13 CSS custom properties (`var(--_...)`, `var(--mermaid-...)`) and
//! CSS Color 5 expressions (`color-mix()`, relative `rgb(from ...)`, `hsl(from ...)`,
//! `color(from ... srgb|srgb-linear ...)`) into static SVG/CSS values.
//!
//! Static resolution ensures Mermaid v13 SVGs render identically in browsers and in
//! browser-free SVG engines such as `usvg` / `sorane-typeset`, Inkscape, and `resvg`.

use std::collections::BTreeMap;

const MAX_VAR_DEPTH: usize = 32;
const MAX_EXPR_DEPTH: usize = 24;

/// Resolve all CSS custom properties and CSS Color 5 color functions in an SVG document.
///
/// Supports nested `<svg>` elements (Mermaid v13 embedded diagrams), scoping `--*`
/// declarations on each `<svg style="...">` and `<style>` block to that subtree.
pub(super) fn resolve_svg_css_vars(svg: &str) -> String {
    if !svg.contains("var(--")
        && !svg.contains("color-mix(")
        && !svg.contains("hsl(from ")
        && !svg.contains("rgb(from ")
        && !svg.contains("color(from ")
    {
        return svg.to_owned();
    }

    // Collect top-level `<style>` custom properties first (e.g., `theme: auto` light defaults).
    let base_vars = collect_style_element_vars(svg);
    let mut scope_stack: Vec<BTreeMap<String, String>> = vec![base_vars];

    let mut out = String::with_capacity(svg.len());
    let mut cursor = 0usize;
    let bytes = svg.as_bytes();

    while cursor < bytes.len() {
        let Some(rel_lt) = svg[cursor..].find('<') else {
            out.push_str(&svg[cursor..]);
            break;
        };
        let lt = cursor + rel_lt;
        out.push_str(&svg[cursor..lt]);

        // Handle comments, CDATA, processing instructions verbatim.
        if svg[lt..].starts_with("<!--") {
            let end = svg[lt + 4..]
                .find("-->")
                .map_or(svg.len(), |i| lt + 4 + i + 3);
            out.push_str(&svg[lt..end]);
            cursor = end;
            continue;
        }
        if svg[lt..].starts_with("<![CDATA[") {
            let end = svg[lt + 9..]
                .find("]]>")
                .map_or(svg.len(), |i| lt + 9 + i + 3);
            out.push_str(&svg[lt..end]);
            cursor = end;
            continue;
        }
        if svg[lt..].starts_with("<?") {
            let end = svg[lt + 2..]
                .find("?>")
                .map_or(svg.len(), |i| lt + 2 + i + 2);
            out.push_str(&svg[lt..end]);
            cursor = end;
            continue;
        }

        let Some(gt_rel) = find_tag_end(&svg[lt..]) else {
            out.push_str(&svg[lt..]);
            break;
        };
        let gt = lt + gt_rel;
        let tag = &svg[lt..=gt];

        // Handle closing tags.
        if let Some(rest) = tag.strip_prefix("</") {
            let name = rest
                .trim_start()
                .split(|c: char| c.is_ascii_whitespace() || c == '>')
                .next()
                .unwrap_or("");
            if name.eq_ignore_ascii_case("svg") && scope_stack.len() > 1 {
                scope_stack.pop();
            }
            out.push_str(tag);
            cursor = gt + 1;
            continue;
        }

        // Determine tag name.
        let inner = &tag[1..tag.len() - 1];
        let self_closing = inner.trim_end().ends_with('/');
        let name = inner
            .trim_start()
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or("");

        // Handle `<style>...</style>` block content.
        if name.eq_ignore_ascii_case("style") && !self_closing {
            out.push_str(tag);
            cursor = gt + 1;
            let close_pos = find_ascii_ci(&svg[cursor..], "</style");
            let content_end = close_pos.map_or(svg.len(), |rel| cursor + rel);
            let css = &svg[cursor..content_end];
            let current_vars = scope_stack.last().cloned().unwrap_or_default();
            let resolved_css = resolve_css_stylesheet(css, &current_vars);
            out.push_str(&resolved_css);
            cursor = content_end;
            continue;
        }

        // If opening `<svg ...>`, push a new scope inheriting parent vars plus its own style vars.
        if name.eq_ignore_ascii_case("svg") {
            let mut next_vars = scope_stack.last().cloned().unwrap_or_default();
            if let Some(style_val) = extract_attr_value(tag, "style") {
                parse_var_declarations(&xml_unescape_attr(&style_val), &mut next_vars);
            }
            let rewritten = rewrite_tag_attrs(tag, &next_vars, true);
            out.push_str(&rewritten);
            if !self_closing {
                scope_stack.push(next_vars);
            }
            cursor = gt + 1;
            continue;
        }

        let current_vars = scope_stack.last();
        if let Some(vars) = current_vars
            && (tag.contains("var(--")
                || tag.contains("color-mix(")
                || tag.contains("hsl(from ")
                || tag.contains("rgb(from ")
                || tag.contains("color(from "))
        {
            let rewritten = rewrite_tag_attrs(tag, vars, false);
            out.push_str(&rewritten);
        } else {
            out.push_str(tag);
        }
        cursor = gt + 1;
    }

    out
}

/// Collect `--*` declarations from `<style>` blocks outside `@media (...)` dark overrides.
fn collect_style_element_vars(svg: &str) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    let mut pos = 0usize;
    while let Some(rel) = find_ascii_ci(&svg[pos..], "<style") {
        let start = pos + rel;
        let Some(open_end_rel) = svg[start..].find('>') else {
            break;
        };
        let body_start = start + open_end_rel + 1;
        let Some(close_rel) = find_ascii_ci(&svg[body_start..], "</style") else {
            break;
        };
        let css = &svg[body_start..body_start + close_rel];
        collect_non_media_vars(css, &mut vars);
        pos = body_start + close_rel + 7;
    }
    vars
}

fn collect_non_media_vars(css: &str, out: &mut BTreeMap<String, String>) {
    let mut i = 0usize;
    let bytes = css.as_bytes();
    while i < bytes.len() {
        // Skip comments
        if css[i..].starts_with("/*") {
            i = css[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |r| i + 2 + r + 2);
            continue;
        }
        // Skip @media blocks (so `prefers-color-scheme: dark` doesn't overwrite light defaults).
        if (css[i..].starts_with("@media") || css[i..].starts_with("@supports"))
            && let Some(brace_rel) = css[i..].find('{')
        {
            let mut depth = 0usize;
            let mut j = i + brace_rel;
            while j < bytes.len() {
                match bytes[j] {
                    b'{' => depth += 1,
                    b'}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            i = j;
            continue;
        }
        if let Some(brace_rel) = css[i..].find('{') {
            let block_start = i + brace_rel + 1;
            let Some(close_rel) = css[block_start..].find('}') else {
                break;
            };
            let decls = &css[block_start..block_start + close_rel];
            parse_var_declarations(decls, out);
            i = block_start + close_rel + 1;
        } else {
            break;
        }
    }
}

fn parse_var_declarations(decls: &str, out: &mut BTreeMap<String, String>) {
    for part in split_top_level_delim(decls, ';') {
        let trimmed = part.trim();
        let Some((name, val)) = trimmed.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name.starts_with("--") {
            out.insert(name.to_owned(), val.trim().to_owned());
        }
    }
}

fn resolve_css_stylesheet(css: &str, vars: &BTreeMap<String, String>) -> String {
    if !css.contains("var(--")
        && !css.contains("color-mix(")
        && !css.contains("hsl(from ")
        && !css.contains("rgb(from ")
        && !css.contains("color(from ")
    {
        return css.to_owned();
    }

    // Resolve each declaration value inside `{ ... }` blocks while keeping `@media` blocks valid.
    let mut out = String::with_capacity(css.len());
    let mut i = 0usize;
    let bytes = css.as_bytes();
    while i < bytes.len() {
        if css[i..].starts_with("/*") {
            let end = css[i + 2..]
                .find("*/")
                .map_or(bytes.len(), |r| i + 2 + r + 2);
            out.push_str(&css[i..end]);
            i = end;
            continue;
        }
        // Skip @media header up to its opening `{` and recurse into its body.
        if css[i..].starts_with("@media")
            && let Some(brace_rel) = css[i..].find('{')
        {
            let open = i + brace_rel;
            let mut depth = 0usize;
            let mut j = open;
            while j < bytes.len() {
                match bytes[j] {
                    b'{' => depth += 1,
                    b'}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            if j < bytes.len() {
                let body = &css[open + 1..j];
                let mut media_vars = vars.clone();
                collect_non_media_vars(body, &mut media_vars);
                out.push_str(&css[i..=open]);
                out.push_str(&resolve_css_stylesheet(body, &media_vars));
                out.push('}');
                i = j + 1;
                continue;
            }
        }
        if let Some(brace_rel) = css[i..].find('{') {
            let open = i + brace_rel;
            let Some(close_rel) = css[open + 1..].find('}') else {
                out.push_str(&css[i..]);
                break;
            };
            let close = open + 1 + close_rel;
            out.push_str(&css[i..=open]);
            let decls = &css[open + 1..close];
            let resolved_decls = resolve_style_declarations(decls, vars, false);
            out.push_str(&resolved_decls);
            out.push('}');
            i = close + 1;
        } else {
            out.push_str(&css[i..]);
            break;
        }
    }
    out
}

fn rewrite_tag_attrs(tag: &str, vars: &BTreeMap<String, String>, is_svg_root: bool) -> String {
    let inner = &tag[1..tag.len() - 1];
    let self_closing = inner.trim_end().ends_with('/');
    let body = if self_closing {
        inner.trim_end().strip_suffix('/').unwrap_or(inner)
    } else {
        inner
    };

    // Preserve tag name.
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let mut out = String::with_capacity(tag.len());
    out.push('<');
    out.push_str(&body[name_start..i]);

    while i < bytes.len() {
        let ws_start = i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let attr_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let attr_name = &body[attr_start..i];
        let mut j = i;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'=' {
            out.push_str(&body[ws_start..i]);
            continue;
        }
        j += 1;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || !matches!(bytes[j], b'"' | b'\'') {
            out.push_str(&body[ws_start..j]);
            i = j;
            continue;
        }
        let quote = bytes[j];
        let val_start = j + 1;
        let Some(val_end_rel) = body[val_start..].find(quote as char) else {
            out.push_str(&body[ws_start..]);
            break;
        };
        let val_end = val_start + val_end_rel;
        let raw_val = &body[val_start..val_end];
        let unescaped = xml_unescape_attr(raw_val);

        let new_val = if attr_name.eq_ignore_ascii_case("style") {
            let resolved = resolve_style_declarations(&unescaped, vars, is_svg_root);
            if is_svg_root && resolved.trim().is_empty() {
                i = val_end + 1;
                continue;
            }
            resolved
        } else if unescaped.contains("var(--")
            || unescaped.contains("color-mix(")
            || unescaped.contains("hsl(from ")
            || unescaped.contains("rgb(from ")
            || unescaped.contains("color(from ")
        {
            resolve_value(&unescaped, vars, 0)
        } else {
            out.push_str(&body[ws_start..=val_end]);
            i = val_end + 1;
            continue;
        };

        out.push_str(&body[ws_start..attr_start]);
        out.push_str(attr_name);
        out.push('=');
        out.push('"');
        out.push_str(&xml_escape_attr(&new_val));
        out.push('"');
        i = val_end + 1;
    }

    if self_closing {
        out.push_str("/>");
    } else {
        out.push('>');
    }
    out
}

fn resolve_style_declarations(
    decls: &str,
    vars: &BTreeMap<String, String>,
    strip_custom_props: bool,
) -> String {
    let mut parts = Vec::new();
    for part in split_top_level_delim(decls, ';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((name, val)) = trimmed.split_once(':') else {
            parts.push(trimmed.to_owned());
            continue;
        };
        let prop = name.trim();
        if prop.starts_with("--") {
            if strip_custom_props {
                continue;
            }
            // Keep non-root custom property declarations resolved if needed, or strip private `--_*`.
            if prop.starts_with("--_") {
                continue;
            }
        }
        let resolved_val = resolve_value(val.trim(), vars, 0);
        parts.push(format!("{prop}:{resolved_val}"));
    }
    parts.join(";")
}

fn resolve_value(expr: &str, vars: &BTreeMap<String, String>, depth: usize) -> String {
    if depth >= MAX_VAR_DEPTH {
        return expr.to_owned();
    }
    // Step 1: Expand all `var(--name[, fallback])`.
    let expanded = expand_vars(expr, vars, depth);
    // Step 2: Evaluate CSS Color 5 functions (`color-mix`, `hsl(from ...)`, `rgb(from ...)`, `color(from ...)`).
    eval_css_color_functions(&expanded, 0)
}

fn expand_vars(input: &str, vars: &BTreeMap<String, String>, depth: usize) -> String {
    if depth >= MAX_VAR_DEPTH || !input.contains("var(") {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < input.len() {
        let Some(rel) = find_ascii_ci(&input[i..], "var(") else {
            out.push_str(&input[i..]);
            break;
        };
        let start = i + rel;
        out.push_str(&input[i..start]);
        let arg_start = start + 4;
        let Some(close_rel) = find_matching_paren(&input[arg_start..]) else {
            out.push_str(&input[start..]);
            break;
        };
        let inner = &input[arg_start..arg_start + close_rel];
        let (var_name, fallback) = split_first_top_level_comma(inner);
        let var_name = var_name.trim();
        if let Some(bound) = vars.get(var_name) {
            out.push_str(&expand_vars(bound, vars, depth + 1));
        } else if let Some(fb) = fallback {
            out.push_str(&expand_vars(fb.trim(), vars, depth + 1));
        } else {
            out.push_str(&input[start..arg_start + close_rel + 1]);
        }
        i = arg_start + close_rel + 1;
    }
    out
}

fn eval_css_color_functions(input: &str, depth: usize) -> String {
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

type Rgba = [f64; 4]; // r, g, b in [0, 255], a in [0, 1]

fn eval_color_expr(expr: &str, depth: usize) -> Option<Rgba> {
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

fn eval_color_mix(inner: &str, depth: usize) -> Option<Rgba> {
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

fn parse_mix_stop(stop: &str, depth: usize) -> Option<(Rgba, Option<f64>)> {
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

fn eval_relative_hsl(inner: &str, depth: usize) -> Option<Rgba> {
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

fn eval_relative_rgb(inner: &str, depth: usize) -> Option<Rgba> {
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
fn eval_relative_color(inner: &str, depth: usize) -> Option<Rgba> {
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

fn srgb_to_linear(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f64) -> f64 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn eval_math_expr(expr: &str, env: &[(&str, f64)], depth: usize) -> Option<f64> {
    if depth >= MAX_EXPR_DEPTH {
        return None;
    }
    let s = expr.trim();
    if let Some(inner) = strip_func_ci(s, "calc") {
        return eval_math_expr(inner, env, depth + 1);
    }
    if let Some(inner) = strip_func_ci(s, "clamp") {
        let parts = split_top_level_delim(inner, ',');
        if parts.len() != 3 {
            return None;
        }
        let lo = eval_math_expr(parts[0], env, depth + 1)?;
        let v = eval_math_expr(parts[1], env, depth + 1)?;
        let hi = eval_math_expr(parts[2], env, depth + 1)?;
        return Some(v.clamp(lo, hi));
    }
    if let Some(inner) = strip_func_ci(s, "min") {
        let parts = split_top_level_delim(inner, ',');
        let mut acc = f64::INFINITY;
        for p in parts {
            acc = acc.min(eval_math_expr(p, env, depth + 1)?);
        }
        return acc.is_finite().then_some(acc);
    }
    if let Some(inner) = strip_func_ci(s, "max") {
        let parts = split_top_level_delim(inner, ',');
        let mut acc = f64::NEG_INFINITY;
        for p in parts {
            acc = acc.max(eval_math_expr(p, env, depth + 1)?);
        }
        return acc.is_finite().then_some(acc);
    }
    let mut parser = MathParser {
        input: s,
        pos: 0,
        env,
        depth,
    };
    let val = parser.parse_add()?;
    parser.skip_ws();
    if parser.pos == parser.input.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

struct MathParser<'a> {
    input: &'a str,
    pos: usize,
    env: &'a [(&'a str, f64)],
    depth: usize,
}

impl<'a> MathParser<'a> {
    fn skip_ws(&mut self) {
        while let Some(b) = self.input.as_bytes().get(self.pos) {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.input.as_bytes().get(self.pos).copied()
    }

    fn parse_add(&mut self) -> Option<f64> {
        let mut left = self.parse_mul()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    left += self.parse_mul()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    left -= self.parse_mul()?;
                }
                _ => return Some(left),
            }
        }
    }

    fn parse_mul(&mut self) -> Option<f64> {
        let mut left = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    left *= self.parse_unary()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let right = self.parse_unary()?;
                    if right == 0.0 {
                        return None;
                    }
                    left /= right;
                }
                _ => return Some(left),
            }
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        if self.depth >= MAX_EXPR_DEPTH {
            return None;
        }
        self.skip_ws();
        let bytes = self.input.as_bytes();
        let ch = *bytes.get(self.pos)?;
        if ch == b'(' {
            self.pos += 1;
            self.depth += 1;
            let val = self.parse_add()?;
            self.depth -= 1;
            if self.peek() != Some(b')') {
                return None;
            }
            self.pos += 1;
            return Some(val);
        }
        if ch.is_ascii_alphabetic() {
            let start = self.pos;
            while self.pos < bytes.len()
                && (bytes[self.pos].is_ascii_alphanumeric() || bytes[self.pos] == b'_')
            {
                self.pos += 1;
            }
            let ident = &self.input[start..self.pos];
            if bytes.get(self.pos) == Some(&b'(') {
                let arg_start = self.pos + 1;
                let close_rel = find_matching_paren(&self.input[arg_start..])?;
                let call = &self.input[start..arg_start + close_rel + 1];
                self.pos = arg_start + close_rel + 1;
                return eval_math_expr(call, self.env, self.depth + 1);
            }
            return self
                .env
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(ident))
                .map(|(_, v)| *v);
        }
        // Parse number (including scientific notation like 1e9, optional `deg` or `%` suffix).
        let start = self.pos;
        while self.pos < bytes.len()
            && (bytes[self.pos].is_ascii_digit() || bytes[self.pos] == b'.')
        {
            self.pos += 1;
        }
        if self.pos < bytes.len() && matches!(bytes[self.pos], b'e' | b'E') {
            self.pos += 1;
            if self.pos < bytes.len() && matches!(bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            while self.pos < bytes.len() && bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.pos == start {
            return None;
        }
        let num: f64 = self.input[start..self.pos].parse().ok()?;
        // Consume optional unit suffix (`%`, `deg`).
        if self.input[self.pos..].starts_with('%') {
            self.pos += 1;
        } else if self.input[self.pos..].len() >= 3
            && self.input[self.pos..self.pos + 3].eq_ignore_ascii_case("deg")
        {
            self.pos += 3;
        }
        Some(num)
    }
}

fn parse_static_color(s: &str) -> Option<Rgba> {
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

fn parse_hex(hex: &str) -> Option<Rgba> {
    let b = hex.as_bytes();
    let hex_digit = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let pair = |hi: u8, lo: u8| Some((hex_digit(hi)? << 4) | hex_digit(lo)?);
    match b.len() {
        3 => Some([
            f64::from(pair(b[0], b[0])?),
            f64::from(pair(b[1], b[1])?),
            f64::from(pair(b[2], b[2])?),
            1.0,
        ]),
        4 => Some([
            f64::from(pair(b[0], b[0])?),
            f64::from(pair(b[1], b[1])?),
            f64::from(pair(b[2], b[2])?),
            f64::from(pair(b[3], b[3])?) / 255.0,
        ]),
        6 => Some([
            f64::from(pair(b[0], b[1])?),
            f64::from(pair(b[2], b[3])?),
            f64::from(pair(b[4], b[5])?),
            1.0,
        ]),
        8 => Some([
            f64::from(pair(b[0], b[1])?),
            f64::from(pair(b[2], b[3])?),
            f64::from(pair(b[4], b[5])?),
            f64::from(pair(b[6], b[7])?) / 255.0,
        ]),
        _ => None,
    }
}

fn parse_rgb_fn(inner: &str) -> Option<Rgba> {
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

fn parse_hsl_fn(inner: &str) -> Option<Rgba> {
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

fn rgb_to_hsl(rgba: Rgba) -> (f64, f64, f64) {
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

fn hsl_to_rgb(h: f64, s: f64, l: f64, a: f64) -> Rgba {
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

fn format_rgba(rgba: Rgba) -> String {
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

fn named_css_color(name: &str) -> Option<Rgba> {
    let hex = match name.to_ascii_lowercase().as_str() {
        "black" => "000000",
        "white" => "ffffff",
        "red" => "ff0000",
        "green" => "008000",
        "blue" => "0000ff",
        "yellow" => "ffff00",
        "cyan" | "aqua" => "00ffff",
        "magenta" | "fuchsia" => "ff00ff",
        "gray" | "grey" => "808080",
        "lightgray" | "lightgrey" => "d3d3d3",
        "darkgray" | "darkgrey" => "a9a9a9",
        "dimgray" | "dimgrey" => "696969",
        "silver" => "c0c0c0",
        "whitesmoke" => "f5f5f5",
        "gainsboro" => "dcdcdc",
        "orange" => "ffa500",
        "purple" => "800080",
        "navy" => "000080",
        "teal" => "008080",
        "olive" => "808000",
        "maroon" => "800000",
        "lime" => "00ff00",
        "pink" => "ffc0cb",
        "brown" => "a52a2a",
        "gold" => "ffd700",
        "indigo" => "4b0082",
        "violet" => "ee82ee",
        "crimson" => "dc143c",
        "coral" => "ff7f50",
        "tomato" => "ff6347",
        "salmon" => "fa8072",
        "khaki" => "f0e68c",
        "ivory" => "fffff0",
        "beige" => "f5f5dc",
        "linen" => "faf0e6",
        "lavender" => "e6e6fa",
        "plum" => "dda0dd",
        "orchid" => "da70d6",
        "steelblue" => "4682b4",
        "royalblue" => "4169e1",
        "skyblue" => "87ceeb",
        "lightblue" => "add8e6",
        "darkblue" => "00008b",
        "darkgreen" => "006400",
        "darkred" => "8b0000",
        "lightgreen" => "90ee90",
        "lightyellow" => "ffffe0",
        "lightcoral" => "f08080",
        "slategray" | "slategrey" => "708090",
        "darkslategray" | "darkslategrey" => "2f4f4f",
        "lightslategray" | "lightslategrey" => "778899",
        "rebeccapurple" => "663399",
        _ => return None,
    };
    parse_hex(hex)
}

fn parse_percent(tok: &str) -> Option<f64> {
    let p = tok.trim().strip_suffix('%')?;
    let v: f64 = p.trim().parse().ok()?;
    (v.is_finite() && (0.0..=100.0).contains(&v)).then_some(v / 100.0)
}

fn strip_func_ci<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let rest = strip_prefix_ci(s, name)?;
    let rest = rest.strip_prefix('(')?;
    let close = find_matching_paren(rest)?;
    (close + 1 == rest.len()).then_some(&rest[..close])
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (idx, b) in s.bytes().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if matches!(b, b'"' | b'\'') => quote = Some(b),
            None if b == b'>' => return Some(idx),
            None => {}
        }
    }
    None
}

fn split_first_top_level_comma(s: &str) -> (&str, Option<&str>) {
    let mut depth = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => return (&s[..idx], Some(&s[idx + 1..])),
            _ => {}
        }
    }
    (s, None)
}

fn split_top_level_delim(s: &str, delim: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut start = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if matches!(b, b'"' | b'\'') => quote = Some(b),
            None if b == b'(' => depth += 1,
            None if b == b')' => depth = depth.saturating_sub(1),
            None if depth == 0 && b as char == delim => {
                out.push(&s[start..idx]);
                start = idx + 1;
            }
            None => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn split_top_level_slash(s: &str) -> (&str, Option<&str>) {
    let mut depth = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'/' if depth == 0 => return (&s[..idx], Some(&s[idx + 1..])),
            _ => {}
        }
    }
    (s, None)
}

fn split_first_top_level_token(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    let mut depth = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            _ if depth == 0 && b.is_ascii_whitespace() => return Some((&s[..idx], &s[idx..])),
            _ => {}
        }
    }
    Some((s, ""))
}

fn split_top_level_ws(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s.trim();
    while !rest.is_empty() {
        if let Some((tok, tail)) = split_first_top_level_token(rest) {
            out.push(tok);
            rest = tail.trim_start();
        } else {
            break;
        }
    }
    out
}

fn extract_attr_value(tag: &str, target: &str) -> Option<String> {
    let inner = &tag[1..tag.len() - 1];
    let bytes = inner.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = &inner[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            i += 1;
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || !matches!(bytes[i], b'"' | b'\'') {
            continue;
        }
        let q = bytes[i];
        let vstart = i + 1;
        let vend_rel = inner[vstart..].find(q as char)?;
        let val = &inner[vstart..vstart + vend_rel];
        if name.eq_ignore_ascii_case(target) {
            return Some(val.to_owned());
        }
        i = vstart + vend_rel + 1;
    }
    None
}

fn xml_unescape_attr(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn xml_escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_nested_vars_color_mix_and_relative_colors() {
        let svg = r##"<svg style="--_tx:var(--mermaid-textColor,var(--_pt));--_pt:var(--mermaid-primaryTextColor,#1f2240);--_bg:var(--mermaid-mainBkg,color-mix(in srgb,#38bdf8 25%,#0f172a));--_lt:var(--mermaid-lineColor,hsl(from #38bdf8 h s clamp(0, l + 10, 100) / alpha));--_ct:var(--mermaid-ink,color(from color(from #0f172a srgb-linear clamp(0,((0.2126*r + 0.7152*g + 0.0722*b) - 0.179129)*1e9,1) 0 0 / 1) srgb calc(1 + -1*r) calc(1 + -1*r) calc(1 + -1*r)))"><rect fill="var(--_bg)" stroke="var(--_lt)"/><text fill="var(--_tx)">Hi</text><text fill="var(--_ct)">Contrast</text></svg>"##;
        let resolved = resolve_svg_css_vars(svg);
        assert!(!resolved.contains("var(--"), "{resolved}");
        assert!(!resolved.contains("color-mix("), "{resolved}");
        assert!(!resolved.contains("hsl(from "), "{resolved}");
        assert!(!resolved.contains("color(from "), "{resolved}");
        assert!(resolved.contains(r##"fill="#1f2240""##), "{resolved}");
        assert!(resolved.contains(r##"fill="#ffffff""##), "{resolved}");
        assert!(roxmltree::Document::parse(&resolved).is_ok(), "{resolved}");
    }

    #[test]
    fn bounds_cyclic_and_deeply_nested_css_vars_without_panic() {
        let cyclic = r##"<svg style="--a:var(--b);--b:var(--a)"><rect fill="var(--a)"/></svg>"##;
        let out = resolve_svg_css_vars(cyclic);
        assert!(out.starts_with("<svg"));

        let deep_expr = format!(
            r##"<svg style="--c:{}#ff0000{}"><rect fill="var(--c)"/></svg>"##,
            "color-mix(in srgb,".repeat(40),
            " 50%,#0000ff)".repeat(40)
        );
        let deep_out = resolve_svg_css_vars(&deep_expr);
        assert!(deep_out.starts_with("<svg"));
    }
}

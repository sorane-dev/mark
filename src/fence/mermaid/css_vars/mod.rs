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
const MAX_MEDIA_DEPTH: usize = 16;

mod color;
mod math;

use color::*;
use math::*;

fn has_css_dynamic_value(s: &str) -> bool {
    s.contains("var(--")
        || s.contains("color-mix(")
        || s.contains("hsl(from ")
        || s.contains("rgb(from ")
        || s.contains("color(from ")
        || find_ascii_ci(s, "var(--").is_some()
}

/// Resolve all CSS custom properties and CSS Color 5 color functions in an SVG document.
///
/// Supports nested `<svg>` elements (Mermaid v13 embedded diagrams), scoping `--*`
/// declarations on each `<svg style="...">` and `<style>` block to that subtree.
pub(super) fn resolve_svg_css_vars(svg: &str) -> String {
    if !has_css_dynamic_value(svg) {
        return svg.to_owned();
    }

    // Collect top-level `<style>` custom properties first (e.g., `theme: auto` light defaults).
    let base_vars = collect_style_element_vars(svg);
    let mut scope_stack: Vec<BTreeMap<String, String>> = vec![base_vars];
    let empty_vars = BTreeMap::new();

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

        let Some(gt) = crate::util::find_html_tag_end(bytes, lt) else {
            out.push_str(&svg[lt..]);
            break;
        };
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
            let current_vars = scope_stack.last().unwrap_or(&empty_vars);
            let resolved_css = resolve_css_stylesheet(css, current_vars, 0);
            out.push_str(&resolved_css);
            cursor = content_end;
            continue;
        }

        // If opening `<svg ...>`, push a new scope inheriting parent vars plus its own style vars.
        if name.eq_ignore_ascii_case("svg") {
            let mut next_vars = scope_stack.last().cloned().unwrap_or_default();
            if let Some(style_val) = extract_attr_value(tag, "style") {
                parse_var_declarations(
                    &crate::util::unescape_html_basic(&style_val),
                    &mut next_vars,
                );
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
            && has_css_dynamic_value(tag)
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

fn resolve_css_stylesheet(
    css: &str,
    vars: &BTreeMap<String, String>,
    media_depth: usize,
) -> String {
    if media_depth >= MAX_MEDIA_DEPTH || !has_css_dynamic_value(css) {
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
                out.push_str(&resolve_css_stylesheet(body, &media_vars, media_depth + 1));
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
        let unescaped = crate::util::unescape_html_basic(raw_val);

        let new_val = if attr_name.eq_ignore_ascii_case("style") {
            let resolved = resolve_style_declarations(&unescaped, vars, is_svg_root);
            if is_svg_root && resolved.trim().is_empty() {
                i = val_end + 1;
                continue;
            }
            resolved
        } else if has_css_dynamic_value(&unescaped) {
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
        crate::inline::escape_into(&mut out, &new_val);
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
    if depth >= MAX_VAR_DEPTH || find_ascii_ci(input, "var(").is_none() {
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

        let deep_media = format!(
            r##"<svg><style>{}.x{{color:var(--a,#123456);}}{}</style></svg>"##,
            "@media screen{".repeat(64),
            "}".repeat(64)
        );
        let media_out = resolve_svg_css_vars(&deep_media);
        assert!(media_out.starts_with("<svg"));

        let upper_var = r##"<svg style="--a:rebeccapurple"><rect fill="VAR(--a)"/></svg>"##;
        let upper_out = resolve_svg_css_vars(upper_var);
        assert!(upper_out.contains(r##"fill="#663399""##), "{upper_out}");
    }
}

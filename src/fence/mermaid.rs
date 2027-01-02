// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;
use std::sync::OnceLock;

use oxmaid::RenderOptions;
use serde_json::{Map as JsonMap, Value as JsonValue};

mod css_vars;
mod labels;

pub(super) fn render_mermaid(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    static DEFAULT_OPTIONS: OnceLock<RenderOptions> = OnceLock::new();
    let options = DEFAULT_OPTIONS.get_or_init(RenderOptions::mermaid13);

    let themed = theme.filter(|t| t.has_diagram_roles());
    let theme_font = themed.and_then(crate::Theme::font_family);
    let resolved_font = crate::chart::cjk_svg::resolve_svg_font(theme_font, source);

    let prepared = prepare_source(source, themed, resolved_font.as_deref());
    let with_labels = labels::preserve_symbol_labels(&prepared.source);

    let mut svg = oxmaid::render_with(&with_labels, options)
        .or_else(|error| labels::retry(&with_labels, options).ok_or(error))
        .map_err(|error| error.to_string())?;

    // Resolve Mermaid v13 CSS custom properties and CSS Color 5 functions into static
    // colors/values so SVGs render identically in browsers and in browser-free engines
    // such as `usvg` / `sorane-typeset`.
    svg = css_vars::resolve_svg_css_vars(&svg);

    if prepared.is_zenuml {
        svg = normalize_zenuml_svg(svg, prepared.explicit_zenuml_bg.as_deref(), themed);
    }

    let needs_fix = (svg.contains("<br>") || svg.contains("&nbsp;") || svg.contains("xlink:"))
        && super::parse_xml(&svg, 32_768).is_err();
    if needs_fix {
        svg = normalize_svg(svg);
    }

    let edge_bg = themed
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#ffffff");
    let text_color = themed.and_then(|t| t.color("text")).unwrap_or("#1a1a1a");
    if let Some(font_family) = resolved_font {
        let escaped_font = crate::chart::cjk_svg::xml_escape_attr(&font_family);
        svg = replace_latin_fonts(&svg, &escaped_font);
        if svg.contains("<foreignObject") {
            svg = convert_foreign_objects_to_svg_text(&svg, &font_family, text_color, edge_bg);
        }
    }

    Ok(svg)
}

struct PreparedSource {
    source: String,
    is_zenuml: bool,
    explicit_zenuml_bg: Option<String>,
}

/// Merge Sorane theme defaults and transparent-canvas defaults into Mermaid v13 YAML
/// frontmatter without overriding author-supplied config or mutating the manuscript.
fn prepare_source(
    source: &str,
    themed: Option<&crate::Theme>,
    resolved_font: Option<&str>,
) -> PreparedSource {
    let (fm_raw, body) = labels::split_front_matter(source);
    let header_kind = labels::first_non_comment_line(body)
        .and_then(|line| line.split_whitespace().next())
        .unwrap_or("");
    let is_wardley = header_kind.starts_with("wardley-beta") || header_kind == "wardley";
    let is_xychart = header_kind == "xychart"
        || header_kind == "xychart-beta"
        || header_kind.starts_with("xychart%%")
        || header_kind.starts_with("xychart-beta%%");
    let is_zenuml = header_kind.starts_with("zenuml");

    // Parse existing frontmatter YAML if present. If parsing fails, pass through untouched
    // so `oxmaid` reports the original frontmatter syntax error.
    let mut root_map: JsonMap<String, JsonValue> = if fm_raw.is_empty() {
        JsonMap::new()
    } else {
        let fm_body = extract_front_matter_body(fm_raw);
        if fm_body.trim().is_empty() {
            JsonMap::new()
        } else {
            match crate::metadata::parse_yaml::<JsonValue>(fm_body) {
                Ok(JsonValue::Object(map)) => map,
                Ok(JsonValue::Null) => JsonMap::new(),
                _ => {
                    return PreparedSource {
                        source: source.to_owned(),
                        is_zenuml,
                        explicit_zenuml_bg: None,
                    };
                }
            }
        }
    };

    let has_init_directive = body.contains("%%{");
    let existing_config = root_map
        .get("config")
        .and_then(JsonValue::as_object)
        .cloned();
    let existing_tv = existing_config
        .as_ref()
        .and_then(|c| c.get("themeVariables"))
        .and_then(JsonValue::as_object);

    let explicit_zenuml_bg = if is_zenuml {
        find_explicit_zenuml_bg(existing_tv)
    } else {
        None
    };

    let needs_wardley_bg = is_wardley && !has_explicit_background(existing_tv, "wardley");
    let needs_xychart_bg = is_xychart && !has_explicit_background(existing_tv, "xyChart");
    let needs_zenuml_bg = is_zenuml && !has_explicit_zenuml_frame_bkg(existing_tv);

    let needs_front_matter = themed.is_some()
        || resolved_font.is_some()
        || needs_wardley_bg
        || needs_xychart_bg
        || needs_zenuml_bg
        || (is_zenuml && explicit_zenuml_bg.is_some());
    if !needs_front_matter {
        return PreparedSource {
            source: source.to_owned(),
            is_zenuml,
            explicit_zenuml_bg,
        };
    }

    let config_val = root_map
        .entry("config")
        .or_insert_with(|| JsonValue::Object(JsonMap::new()));
    if !config_val.is_object() {
        return PreparedSource {
            source: source.to_owned(),
            is_zenuml,
            explicit_zenuml_bg,
        };
    }
    let Some(config_map) = config_val.as_object_mut() else {
        return PreparedSource {
            source: source.to_owned(),
            is_zenuml,
            explicit_zenuml_bg,
        };
    };

    if let Some(t) = themed {
        let is_dark = theme_is_dark(t);
        if is_dark
            && !config_map.contains_key("theme")
            && !(has_init_directive && body.contains("theme"))
        {
            config_map.insert("theme".into(), JsonValue::String("dark".into()));
        }
    }

    let tv_val = config_map
        .entry("themeVariables")
        .or_insert_with(|| JsonValue::Object(JsonMap::new()));
    let Some(vars) = tv_val.as_object_mut() else {
        return PreparedSource {
            source: source.to_owned(),
            is_zenuml,
            explicit_zenuml_bg,
        };
    };

    if let Some(t) = themed {
        let has_user_primary_color = vars.contains_key("primaryColor");
        let has_user_primary_border = vars.contains_key("primaryBorderColor");
        let insert_if_absent = |map: &mut JsonMap<String, JsonValue>, key: &str, val: &str| {
            map.entry(key)
                .or_insert_with(|| JsonValue::String(val.to_owned()));
        };

        if let Some(subtle) = t.color("surface_subtle") {
            if !has_user_primary_color {
                insert_if_absent(vars, "mainBkg", subtle);
                insert_if_absent(vars, "actorBkg", subtle);
            }
            insert_if_absent(vars, "primaryColor", subtle);
            insert_if_absent(vars, "clusterBkg", subtle);
            insert_if_absent(vars, "compositeBackground", subtle);
            insert_if_absent(vars, "zenumlActorBkg", subtle);
            insert_if_absent(vars, "zenumlActivationBkg", subtle);
        } else if let Some(primary) = t.color("primary") {
            insert_if_absent(vars, "primaryColor", primary);
        }
        if let Some(primary) = t.color("primary") {
            if !has_user_primary_border {
                insert_if_absent(vars, "nodeBorder", primary);
                insert_if_absent(vars, "actorBorder", primary);
            }
            insert_if_absent(vars, "primaryBorderColor", primary);
            insert_if_absent(vars, "clusterBorder", primary);
            insert_if_absent(vars, "zenumlFrameBorder", primary);
            insert_if_absent(vars, "zenumlActorBorder", primary);
            insert_if_absent(vars, "zenumlLifelineColor", primary);
            insert_if_absent(vars, "zenumlFragmentBorder", primary);
            insert_if_absent(vars, "zenumlActivationBorder", primary);
        }
        if let Some(ink) = t.color("text") {
            insert_if_absent(vars, "textColor", ink);
            insert_if_absent(vars, "primaryTextColor", ink);
            insert_if_absent(vars, "nodeTextColor", ink);
            insert_if_absent(vars, "lineColor", ink);
            insert_if_absent(vars, "actorTextColor", ink);
            insert_if_absent(vars, "signalColor", ink);
            insert_if_absent(vars, "signalTextColor", ink);
            insert_if_absent(vars, "zenumlActorTextColor", ink);
            insert_if_absent(vars, "zenumlMessageColor", ink);
            insert_if_absent(vars, "zenumlMessageTextColor", ink);
            insert_if_absent(vars, "zenumlSequenceColor", ink);
        }
    }

    if let Some(font) = resolved_font
        && !vars.contains_key("fontFamily")
    {
        let value = if font.contains("sans-serif") || font.contains("serif") {
            font.to_owned()
        } else {
            format!("{font}, Arial, sans-serif")
        };
        vars.insert("fontFamily".into(), JsonValue::String(value));
    }

    if needs_wardley_bg {
        let group = vars
            .entry("wardley")
            .or_insert_with(|| JsonValue::Object(JsonMap::new()));
        if let Some(map) = group.as_object_mut() {
            map.insert(
                "backgroundColor".into(),
                JsonValue::String("transparent".into()),
            );
        }
        vars.entry("wardleyBackgroundColor")
            .or_insert_with(|| JsonValue::String("transparent".into()));
    }
    if needs_xychart_bg {
        let group = vars
            .entry("xyChart")
            .or_insert_with(|| JsonValue::Object(JsonMap::new()));
        if let Some(map) = group.as_object_mut() {
            map.insert(
                "backgroundColor".into(),
                JsonValue::String("transparent".into()),
            );
        }
        vars.entry("xyChartBackgroundColor")
            .or_insert_with(|| JsonValue::String("transparent".into()));
    }
    if is_zenuml {
        if let Some(explicit) = explicit_zenuml_bg.as_deref() {
            vars.entry("zenumlFrameBkg")
                .or_insert_with(|| JsonValue::String(explicit.to_owned()));
        } else if needs_zenuml_bg {
            vars.entry("zenumlFrameBkg")
                .or_insert_with(|| JsonValue::String("transparent".into()));
        }
    }

    let mut rebuilt = String::with_capacity(source.len() + 256);
    rebuilt.push_str("---\n");
    write_yaml_map(&mut rebuilt, &root_map, 0);
    rebuilt.push_str("---\n");
    rebuilt.push_str(body);

    PreparedSource {
        source: rebuilt,
        is_zenuml,
        explicit_zenuml_bg,
    }
}

fn extract_front_matter_body(fm_raw: &str) -> &str {
    let s = fm_raw.strip_prefix('\u{feff}').unwrap_or(fm_raw);
    let after_open = s.find('\n').map_or("", |i| &s[i + 1..]);
    let trimmed = after_open.trim_end();
    trimmed
        .strip_suffix("---")
        .map_or(after_open, |inner| inner.trim_end_matches(['\r', '\n']))
}

fn has_explicit_background(tv: Option<&JsonMap<String, JsonValue>>, section: &str) -> bool {
    let Some(vars) = tv else {
        return false;
    };
    let nested = vars
        .get(section)
        .and_then(JsonValue::as_object)
        .and_then(|g| g.get("backgroundColor"))
        .is_some_and(|v| !v.is_null());
    if nested {
        return true;
    }
    let flat_key = match section {
        "wardley" => "wardleyBackgroundColor",
        "xyChart" => "xyChartBackgroundColor",
        _ => "",
    };
    if !flat_key.is_empty() && vars.get(flat_key).is_some_and(|v| !v.is_null()) {
        return true;
    }
    section == "wardley" && vars.get("background").is_some_and(|v| !v.is_null())
}

fn has_explicit_zenuml_frame_bkg(tv: Option<&JsonMap<String, JsonValue>>) -> bool {
    tv.and_then(|v| v.get("zenumlFrameBkg"))
        .is_some_and(|v| !v.is_null())
}

fn find_explicit_zenuml_bg(tv: Option<&JsonMap<String, JsonValue>>) -> Option<String> {
    let vars = tv?;
    let val = vars
        .get("zenumlFrameBkg")
        .or_else(|| {
            vars.get("zenuml")
                .and_then(JsonValue::as_object)
                .and_then(|g| g.get("backgroundColor"))
        })
        .or_else(|| {
            vars.get("sequence")
                .and_then(JsonValue::as_object)
                .and_then(|g| g.get("backgroundColor"))
        })
        .or_else(|| vars.get("backgroundColor"))
        .or_else(|| vars.get("background"))?;
    val.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn theme_is_dark(t: &crate::Theme) -> bool {
    let bg = t
        .color("surface")
        .or_else(|| t.color("surface_subtle"))
        .unwrap_or("");
    hex_relative_luminance(bg).is_some_and(|lum| lum < 0.35)
}

fn hex_relative_luminance(color: &str) -> Option<f64> {
    let hex = color.trim().strip_prefix('#')?;
    let b = hex.as_bytes();
    let parse_byte = |hi: u8, lo: u8| -> Option<u8> {
        let d = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        };
        Some((d(hi)? << 4) | d(lo)?)
    };
    let (r, g, bl) = match b.len() {
        3 => (
            parse_byte(b[0], b[0])?,
            parse_byte(b[1], b[1])?,
            parse_byte(b[2], b[2])?,
        ),
        6 | 8 => (
            parse_byte(b[0], b[1])?,
            parse_byte(b[2], b[3])?,
            parse_byte(b[4], b[5])?,
        ),
        _ => return None,
    };
    let lin = |c: u8| {
        let v = f64::from(c) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(bl))
}

fn write_yaml_map(out: &mut String, map: &JsonMap<String, JsonValue>, indent: usize) {
    for (k, v) in map {
        for _ in 0..indent {
            out.push(' ');
        }
        write_yaml_key(out, k);
        match v {
            JsonValue::Object(child) if !child.is_empty() => {
                out.push_str(":\n");
                write_yaml_map(out, child, indent + 2);
            }
            JsonValue::Array(items) if !items.is_empty() => {
                out.push_str(":\n");
                write_yaml_seq(out, items, indent + 2);
            }
            _ => {
                out.push_str(": ");
                write_yaml_scalar(out, v);
                out.push('\n');
            }
        }
    }
}

fn write_yaml_seq(out: &mut String, items: &[JsonValue], indent: usize) {
    for item in items {
        for _ in 0..indent {
            out.push(' ');
        }
        out.push_str("- ");
        match item {
            JsonValue::Object(map) if !map.is_empty() => {
                out.push('\n');
                write_yaml_map(out, map, indent + 2);
            }
            JsonValue::Array(nested) if !nested.is_empty() => {
                out.push('\n');
                write_yaml_seq(out, nested, indent + 2);
            }
            _ => {
                write_yaml_scalar(out, item);
                out.push('\n');
            }
        }
    }
}

fn write_yaml_key(out: &mut String, key: &str) {
    let safe_bare = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    if safe_bare {
        out.push_str(key);
    } else if let Ok(quoted) = serde_json::to_string(key) {
        out.push_str(&quoted);
    }
}

fn write_yaml_scalar(out: &mut String, val: &JsonValue) {
    match val {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(n) => {
            let _ = write!(out, "{n}");
        }
        JsonValue::String(s) => {
            if let Ok(quoted) = serde_json::to_string(s) {
                out.push_str(&quoted);
            }
        }
        JsonValue::Object(_) => out.push_str("{}"),
        JsonValue::Array(_) => out.push_str("[]"),
    }
}

fn replace_latin_fonts(svg: &str, escaped_font: &str) -> String {
    let replacement = if escaped_font.contains("sans-serif") || escaped_font.contains("serif") {
        escaped_font.to_owned()
    } else {
        format!("{escaped_font}, Arial, sans-serif")
    };
    svg.replace(
        "font-family:\"Recursive Variable\",arial,sans-serif",
        &format!("font-family:{replacement}"),
    )
    .replace(
        "Arimo, Arial, &quot;Liberation Sans&quot;, Helvetica, sans-serif",
        &replacement,
    )
    .replace(
        "Arimo, Arial, \"Liberation Sans\", Helvetica, sans-serif",
        &replacement,
    )
}

/// Convert `<foreignObject>` HTML labels into pure SVG `<text>`/`<tspan>` elements with
/// CJK-aware line wrapping and automatic node rectangle expansion so labels render
/// faithfully in browser-free SVG engines such as `sorane-typeset`.
fn convert_foreign_objects_to_svg_text(
    svg: &str,
    font_family: &str,
    text_color: &str,
    edge_bg: &str,
) -> String {
    use crate::chart::cjk_svg::{
        cjk_text_width_px, get_attr, set_or_insert_attr, xml_escape_attr, xml_escape_text,
        xml_unescape,
    };

    fn extract_lines(html: &str) -> Vec<String> {
        let normalized = html
            .replace("<br/>", "\n")
            .replace("<br />", "\n")
            .replace("<br>", "\n")
            .replace("</p>", "\n")
            .replace("</div>", "\n");
        let mut plain = String::with_capacity(normalized.len());
        let mut in_tag = false;
        for ch in normalized.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => plain.push(ch),
                _ => {}
            }
        }
        let unescaped = xml_unescape(&plain);
        unescaped
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn tokenize_for_wrap(line: &str) -> Vec<String> {
        let mut tokens = Vec::new();
        let mut ascii = String::new();
        let is_ascii_word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.');
        for ch in line.chars() {
            if is_ascii_word(ch) {
                ascii.push(ch);
            } else {
                if !ascii.is_empty() {
                    tokens.push(std::mem::take(&mut ascii));
                }
                tokens.push(ch.to_string());
            }
        }
        if !ascii.is_empty() {
            tokens.push(ascii);
        }
        tokens
    }

    fn is_break_after(tok: &str) -> bool {
        matches!(tok, "・" | "、" | "。" | "／" | "/" | " " | "\t")
    }

    fn is_break_before(tok: &str) -> bool {
        matches!(tok, "（" | "(" | "「" | "『")
    }

    fn wrap_line(line: &str, max_w: f32, font_size: f32) -> Vec<String> {
        let full_w = cjk_text_width_px(line, font_size);
        if full_w <= max_w + font_size * 2.4 || max_w <= font_size * 1.5 {
            return vec![line.to_owned()];
        }
        let tokens = tokenize_for_wrap(line);
        let mut rows = Vec::new();
        let mut cur = String::new();
        let mut cur_w = 0.0_f32;
        let mut last_good_byte: Option<usize> = None;

        for tok in tokens {
            let tw = cjk_text_width_px(&tok, font_size);
            if !cur.is_empty() && cur_w + tw > max_w {
                if let Some(bp) = last_good_byte
                    && bp > 0
                    && bp < cur.len()
                {
                    let head = cur[..bp].trim_end().to_owned();
                    let tail = cur[bp..].trim_start().to_owned();
                    if !head.is_empty() {
                        rows.push(head);
                    }
                    cur = tail;
                    cur_w = cjk_text_width_px(&cur, font_size);
                } else {
                    rows.push(cur.trim_end().to_owned());
                    cur.clear();
                    cur_w = 0.0;
                }
                last_good_byte = None;
                if tok.chars().all(|c| c.is_ascii_whitespace()) {
                    continue;
                }
            }
            if is_break_before(&tok) && !cur.trim().is_empty() {
                last_good_byte = Some(cur.len());
            }
            cur.push_str(&tok);
            cur_w += tw;
            if is_break_after(&tok) && !cur.trim().is_empty() {
                last_good_byte = Some(cur.len());
            }
        }
        if !cur.trim().is_empty() {
            rows.push(cur.trim().to_owned());
        }
        if rows.len() >= 2
            && let Some(last) = rows.last()
            && last.chars().count() <= 2
            && let Some(tail) = rows.pop()
            && let Some(prev) = rows.last_mut()
        {
            prev.push_str(&tail);
        }
        if rows.is_empty() {
            vec![line.to_owned()]
        } else {
            rows
        }
    }

    fn fmt_px(v: f32) -> String {
        if (v - v.round()).abs() < 0.05 {
            format!("{}", v.round() as i32)
        } else {
            format!("{v:.1}")
        }
    }

    let escaped_font = xml_escape_attr(font_family);
    let mut out = String::with_capacity(svg.len() + 256);
    let mut cursor = 0;

    while let Some(rel_fo) = svg[cursor..].find("<foreignObject") {
        let fo_start = cursor + rel_fo;
        let Some(rel_open_end) = svg[fo_start..].find('>') else {
            break;
        };
        let fo_open_end = fo_start + rel_open_end + 1;
        let Some(rel_close) = svg[fo_open_end..].find("</foreignObject>") else {
            break;
        };
        let fo_close_start = fo_open_end + rel_close;
        let fo_close_end = fo_close_start + "</foreignObject>".len();

        let fo_tag = &svg[fo_start..fo_open_end];
        let fo_inner = &svg[fo_open_end..fo_close_start];
        let fo_w = get_attr(fo_tag, "width")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(120.0);
        let fo_h = get_attr(fo_tag, "height")
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(24.0);
        let is_edge = fo_inner.contains("labelBkg") || fo_inner.contains("edgeLabel");
        let raw_lines = extract_lines(fo_inner);
        if raw_lines.is_empty() {
            out.push_str(&svg[cursor..fo_start]);
            cursor = fo_close_end;
            continue;
        }

        let base_fs = if is_edge { 12.0_f32 } else { 13.0_f32 };
        let mut wrap_w = if is_edge {
            raw_lines
                .iter()
                .map(|l| cjk_text_width_px(l, base_fs))
                .fold(fo_w, f32::max)
                .max(fo_w)
                + 8.0
        } else {
            (fo_w - 4.0).max(88.0)
        };

        let mut chosen_fs = base_fs;
        let mut wrapped = Vec::new();
        for candidate in [base_fs, 12.0, 11.5, 11.0, 10.5, 10.0] {
            if candidate > base_fs {
                continue;
            }
            let mut lines = Vec::new();
            for l in &raw_lines {
                lines.extend(wrap_line(l, wrap_w, candidate));
            }
            let total_h = lines.len() as f32 * candidate * 1.38;
            chosen_fs = candidate;
            wrapped = lines;
            if total_h <= fo_h + 10.0 || is_edge {
                break;
            }
            wrap_w = wrap_w.max(fo_w + 16.0);
        }

        let line_h = chosen_fs * 1.38;
        let total_h = wrapped.len() as f32 * line_h;
        let max_line_w = wrapped
            .iter()
            .map(|l| cjk_text_width_px(l, chosen_fs))
            .fold(0.0_f32, f32::max);

        let mut prefix = svg[cursor..fo_start].to_owned();
        if !is_edge
            && let Some(rect_pos) = prefix.rfind("<rect class=\"basic label-container\"")
            && let Some(rect_end_rel) = prefix[rect_pos..].find('>')
        {
            let rect_end = rect_pos + rect_end_rel + 1;
            let rect_tag = prefix[rect_pos..rect_end].to_owned();
            let rw = get_attr(&rect_tag, "width")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0);
            let rh = get_attr(&rect_tag, "height")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0);
            let need_w = (max_line_w + 26.0).max(rw);
            let need_h = (total_h + 20.0).max(rh);
            if need_w > rw + 0.5 || need_h > rh + 0.5 {
                let mut updated = set_or_insert_attr(&rect_tag, "width", &fmt_px(need_w));
                updated = set_or_insert_attr(&updated, "height", &fmt_px(need_h));
                updated = set_or_insert_attr(&updated, "x", &fmt_px(-need_w * 0.5));
                updated = set_or_insert_attr(&updated, "y", &fmt_px(-need_h * 0.5));
                prefix.replace_range(rect_pos..rect_end, &updated);
            }
        }

        out.push_str(&prefix);
        let cx = fo_w * 0.5;
        let cy = fo_h * 0.5;
        if is_edge {
            let bg_w = max_line_w + 10.0;
            let bg_h = total_h + 4.0;
            out.push_str(&format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"3\" fill=\"{}\" fill-opacity=\"0.92\"/>",
                fmt_px(cx - bg_w * 0.5),
                fmt_px(cy - bg_h * 0.5),
                fmt_px(bg_w),
                fmt_px(bg_h),
                xml_escape_attr(edge_bg),
            ));
        }
        let first_y = cy - (wrapped.len() as f32 - 1.0) * line_h * 0.5;
        out.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"{escaped_font}\" font-size=\"{}\" fill=\"{}\" text-anchor=\"middle\" dominant-baseline=\"central\">",
            fmt_px(cx),
            fmt_px(first_y),
            fmt_px(chosen_fs),
            xml_escape_attr(text_color),
        ));
        for (idx, line) in wrapped.iter().enumerate() {
            let dy = if idx == 0 {
                "0".to_owned()
            } else {
                fmt_px(line_h)
            };
            out.push_str(&format!(
                "<tspan x=\"{}\" dy=\"{dy}\">{}</tspan>",
                fmt_px(cx),
                xml_escape_text(line),
            ));
        }
        out.push_str("</text>");
        cursor = fo_close_end;
    }
    out.push_str(&svg[cursor..]);
    out
}

fn normalize_svg(svg: String) -> String {
    let mut svg = svg.replace("<br>", "<br/>").replace("&nbsp;", "&#160;");
    if svg.starts_with("<svg ")
        && svg
            .split_once('>')
            .is_some_and(|(root, _)| !root.contains("xmlns:xlink"))
        && svg.contains("xlink:")
    {
        svg.insert_str(4, r#" xmlns:xlink="http://www.w3.org/1999/xlink""#);
    }
    svg
}

/// Convert ZenUML v13's filled outer frame (`zenuml-frame-outline`) into a thin stroked
/// border so the diagram canvas remains transparent unless an explicit background was set.
fn normalize_zenuml_svg(
    mut svg: String,
    explicit_bg: Option<&str>,
    themed: Option<&crate::Theme>,
) -> String {
    use crate::chart::cjk_svg::{get_attr, set_or_insert_attr};

    let fallback_border = themed.and_then(|t| t.color("primary")).unwrap_or("#666666");
    if let Some(pos) = svg.find("<rect class=\"zenuml-frame-outline\"")
        && let Some(end_rel) = svg[pos..].find('>')
    {
        let end = pos + end_rel + 1;
        let tag = svg[pos..end].to_owned();
        let stroke = get_attr(&tag, "fill")
            .filter(|v| !matches!(v.trim(), "" | "none" | "transparent"))
            .unwrap_or(fallback_border)
            .to_owned();
        let mut updated = set_or_insert_attr(&tag, "fill", "none");
        updated = set_or_insert_attr(&updated, "stroke", &stroke);
        updated = set_or_insert_attr(&updated, "stroke-width", "1");
        svg.replace_range(pos..end, &updated);
    }

    if let Some(pos) = svg.find("<rect class=\"zenuml-frame-background\"")
        && let Some(end_rel) = svg[pos..].find('>')
    {
        let end = pos + end_rel + 1;
        let tag = svg[pos..end].to_owned();
        let fill = match explicit_bg {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.eq_ignore_ascii_case("none")
                    || trimmed.eq_ignore_ascii_case("transparent")
                {
                    "none".to_owned()
                } else {
                    crate::theme::color_literal(trimmed).unwrap_or_else(|| "none".to_owned())
                }
            }
            None => "none".to_owned(),
        };
        let updated = set_or_insert_attr(&tag, "fill", &fill);
        svg.replace_range(pos..end, &updated);
    }

    svg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_cjk_mermaid_with_pure_svg_text_and_resolved_colors() {
        let source = "flowchart LR\n  A[\"1. 自動偵察・不要API発掘\"] --> B[\"2. クレデンシャル攻撃\"]\n  A -.->|\"遮断\"| B\n";
        let svg = render_mermaid(source, None).expect("mermaid render succeeds");
        assert!(
            !svg.contains("<foreignObject"),
            "expected pure SVG <text> without <foreignObject>"
        );
        assert!(
            !svg.contains("var(--"),
            "expected all CSS variables to be statically resolved:\n{svg}"
        );
        assert!(svg.contains("<text "));
        assert!(svg.contains("Noto Sans JP"));
    }

    #[test]
    fn renders_mermaid_v13_new_diagram_types() {
        let cases = [
            (
                "json",
                "json\n{\n  \"service\": \"checkout\",\n  \"version\": 3,\n  \"retry\": { \"attempts\": 3 }\n}\n",
                "checkout",
            ),
            (
                "yaml",
                "yaml\nname: deploy\njobs:\n  build:\n    runs-on: ubuntu-latest\n",
                "deploy",
            ),
            (
                "c4-beta",
                "c4-beta\n  person user \"User\"\n  softwareSystem app \"App\"\n  user --> app : \"Uses\"\n",
                "User",
            ),
            (
                "embedded",
                "flowchart LR\n  Start([Request]) --> auth\n  mermaid auth[\"Auth\"] {\n    sequenceDiagram\n      Client->>IdP: Token\n  }\n  auth --> Done([App])\n",
                "Client",
            ),
            (
                "swimlane",
                "swimlane LR\n  subgraph Customer\n    req[Request]\n  end\n  subgraph Support\n    ans[Answer]\n  end\n  req --> ans\n",
                "Support",
            ),
            (
                "grid",
                "---\nconfig:\n  layout: grid\n---\nflowchart TB\n  A@{ row: 1, column: 1 } --> B@{ row: 1, column: 2 }\n",
                "A",
            ),
        ];
        for (name, src, needle) in cases {
            let svg = render_mermaid(src, None)
                .unwrap_or_else(|e| panic!("{name} failed to render: {e}"));
            assert!(svg.contains("<svg"), "{name}: missing <svg>");
            assert!(svg.contains(needle), "{name}: missing {needle:?} in {svg}");
            assert!(
                !svg.contains("var(--"),
                "{name}: unresolved CSS variable in {svg}"
            );
            assert!(
                roxmltree::Document::parse(&svg).is_ok(),
                "{name}: invalid SVG XML"
            );
        }
    }
}

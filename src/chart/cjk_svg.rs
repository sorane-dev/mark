// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure-Rust CJK typography and layout fixes for SVG diagrams and charts.
//!
//! `charts-rs` and `oxmaid` measure text assuming Latin metrics (`Roboto` / `Recursive`).
//! This module estimates East Asian display widths, substitutes the active theme font
//! (defaulting to `Noto Sans JP` when non-ASCII characters are present), reflows crowded
//! horizontal chart legends, expands narrow D2 pills / shrinks oversized box labels, and
//! widens SVG `viewBox` bounds so labels are never clipped.

pub(crate) const DEFAULT_CJK_FONT: &str = "Noto Sans JP, Noto Sans CJK JP, sans-serif";

/// Returns `true` when `text` contains any non-ASCII character.
pub(crate) fn has_non_ascii(text: &str) -> bool {
    !text.is_ascii()
}

/// Conservative character-class width heuristic tuned for Noto Sans JP / CJK sans fonts.
pub(crate) fn cjk_text_width_px(text: &str, font_size: f32) -> f32 {
    let mut width = 0.0_f32;
    for ch in text.chars() {
        width += if is_wide_cjk(ch) {
            1.04
        } else if ch.is_ascii_whitespace() {
            0.30
        } else if ch.is_ascii_uppercase() {
            0.66
        } else if ch.is_ascii_digit() {
            0.58
        } else if ch.is_ascii_punctuation() {
            0.38
        } else if ch.is_ascii() {
            0.55
        } else {
            // Arrows, math symbols, Greek, Latin-1 supplements, etc.
            0.85
        };
    }
    width * font_size
}

pub(crate) fn is_wide_cjk(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3040..=0x30FF
            | 0x3100..=0x32FF
            | 0x3300..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA960..=0xA97F
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    )
}

pub(crate) fn resolve_svg_font(theme_font: Option<&str>, text_sample: &str) -> Option<String> {
    if let Some(raw) = theme_font {
        let cleaned = raw.trim();
        if !cleaned.is_empty() {
            return Some(cleaned.replace('"', "'"));
        }
    }
    if has_non_ascii(text_sample) {
        Some(DEFAULT_CJK_FONT.to_owned())
    } else {
        None
    }
}

pub(crate) fn xml_unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        if let Some(semi) = after.find(';')
            && semi <= 12
        {
            let entity = &after[..semi];
            let decoded = match entity {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" | "#160" | "#xA0" | "#xa0" => Some('\u{00A0}'),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub(crate) fn xml_escape_attr(s: &str) -> String {
    crate::inline::escape(s)
}

pub(crate) fn xml_escape_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last = 0usize;
    for (idx, ch) in s.char_indices() {
        let repl = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            _ => continue,
        };
        if idx > last {
            out.push_str(&s[last..idx]);
        }
        out.push_str(repl);
        last = idx + ch.len_utf8();
    }
    if last < s.len() {
        out.push_str(&s[last..]);
    }
    out
}

fn replace_roboto_font(svg: &str, font_family: &str) -> String {
    let escaped = xml_escape_attr(font_family);
    svg.replace(
        "font-family=\"Roboto\"",
        &format!("font-family=\"{escaped}\""),
    )
}

pub(crate) fn get_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Find whitespace before attribute name.
        if bytes[i].is_ascii_whitespace() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
            {
                i += 1;
            }
            let attr_name = &tag[start..i];
            if attr_name == name && i < bytes.len() && bytes[i] == b'=' {
                i += 1;
                if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                    let quote = bytes[i];
                    i += 1;
                    let val_start = i;
                    while i < bytes.len() && bytes[i] != quote {
                        i += 1;
                    }
                    if i < bytes.len() {
                        return Some(&tag[val_start..i]);
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    None
}

pub(crate) fn set_or_insert_attr(tag: &str, name: &str, value: &str) -> String {
    let bytes = tag.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_')
            {
                i += 1;
            }
            let attr_name = &tag[start..i];
            if attr_name == name && i < bytes.len() && bytes[i] == b'=' {
                i += 1;
                if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                    let quote = bytes[i];
                    i += 1;
                    let val_start = i;
                    while i < bytes.len() && bytes[i] != quote {
                        i += 1;
                    }
                    if i < bytes.len() {
                        let mut out = String::with_capacity(tag.len() + value.len());
                        out.push_str(&tag[..val_start]);
                        out.push_str(value);
                        out.push_str(&tag[i..]);
                        return out;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    // Insert before closing `/>` or `>`.
    if let Some(prefix) = tag.strip_suffix("/>") {
        format!("{prefix} {name}=\"{value}\"/>")
    } else if let Some(prefix) = tag.strip_suffix('>') {
        format!("{prefix} {name}=\"{value}\">")
    } else {
        tag.to_owned()
    }
}

fn fmt_num(v: f32) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{}", v.round() as i32)
    } else {
        format!("{v:.1}")
    }
}

fn parse_viewbox(svg: &str) -> Option<(usize, usize, [f32; 4])> {
    let svg_start = svg.find("<svg")?;
    let svg_end = svg_start + svg[svg_start..].find('>')? + 1;
    let open_tag = &svg[svg_start..svg_end];
    let vb = get_attr(open_tag, "viewBox")?;
    let nums: Vec<f32> = vb
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f32>().ok())
        .collect();
    if nums.len() == 4 {
        Some((svg_start, svg_end, [nums[0], nums[1], nums[2], nums[3]]))
    } else {
        None
    }
}

/// Reflow horizontal legends emitted by `charts-rs` so CJK labels never overlap.
///
/// Matches `<g font-size="14" ...>` groups consisting solely of repeated
/// `<g stroke="..." ...><line x1="..." y1="..." x2="..." y2="..."/><circle cx="..." .../></g><text x="..." y="...">LABEL</text>`
/// items placed on a single horizontal row.
fn reflow_horizontal_legend(svg: &str) -> String {
    let Some((_, _, [vb_x, _, vb_w, _])) = parse_viewbox(svg) else {
        return svg.to_owned();
    };
    let mut out = String::with_capacity(svg.len() + 64);
    let mut cursor = 0;

    while let Some(rel_start) = svg[cursor..].find("<g ") {
        let g_start = cursor + rel_start;
        let Some(rel_end) = svg[g_start..].find('>') else {
            break;
        };
        let g_open_end = g_start + rel_end + 1;
        let open_tag = &svg[g_start..g_open_end];
        if open_tag.ends_with("/>") {
            out.push_str(&svg[cursor..g_open_end]);
            cursor = g_open_end;
            continue;
        }
        let Some(fs_str) = get_attr(open_tag, "font-size") else {
            out.push_str(&svg[cursor..g_open_end]);
            cursor = g_open_end;
            continue;
        };
        let Ok(font_size) = fs_str.parse::<f32>() else {
            out.push_str(&svg[cursor..g_open_end]);
            cursor = g_open_end;
            continue;
        };
        // Only match top-level legend <g> containing icon+<text> pairs.
        if let Some((g_close_start, g_close_end)) = find_matching_g_close(svg, g_open_end) {
            let inner = &svg[g_open_end..g_close_start];
            if let Some(items) = parse_legend_items(inner)
                && items.len() >= 2
                && items.iter().any(|item| has_non_ascii(&item.label))
            {
                let gap = 22.0_f32;
                let icon_text_gap = 5.0_f32;
                let total_w: f32 = items
                    .iter()
                    .map(|item| {
                        item.icon_w + icon_text_gap + cjk_text_width_px(&item.label, font_size)
                    })
                    .sum::<f32>()
                    + gap * (items.len() - 1) as f32;
                let center_x = vb_x + vb_w * 0.5;
                let mut cur_x = center_x - total_w * 0.5;

                out.push_str(&svg[cursor..g_open_end]);
                for item in &items {
                    let dx = cur_x - item.icon_min_x;
                    let shifted_icon = shift_icon_x(item.icon_xml, dx);
                    out.push_str(&shifted_icon);
                    let text_x = cur_x + item.icon_w + icon_text_gap;
                    let updated_text_tag =
                        set_or_insert_attr(item.text_open_tag, "x", &fmt_num(text_x));
                    out.push_str(&updated_text_tag);
                    out.push_str(item.label_raw);
                    out.push_str("</text>");
                    cur_x = text_x + cjk_text_width_px(&item.label, font_size) + gap;
                }
                out.push_str(&svg[g_close_start..g_close_end]);
                cursor = g_close_end;
                continue;
            }
        }
        out.push_str(&svg[cursor..g_open_end]);
        cursor = g_open_end;
    }
    out.push_str(&svg[cursor..]);
    out
}

struct LegendItem<'a> {
    icon_xml: &'a str,
    icon_min_x: f32,
    icon_w: f32,
    text_open_tag: &'a str,
    label_raw: &'a str,
    label: String,
}

fn find_matching_g_close(svg: &str, after_open: usize) -> Option<(usize, usize)> {
    let mut depth = 1usize;
    let mut pos = after_open;
    while pos < svg.len() {
        let next_open = svg[pos..].find("<g").map(|o| pos + o);
        let next_close = svg[pos..].find("</g>").map(|c| pos + c);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                // Ensure `<g` is followed by whitespace or `>`.
                let after = svg.as_bytes().get(o + 2).copied().unwrap_or(b' ');
                if after == b' ' || after == b'>' || after == b'\n' || after == b'\t' {
                    let rel_end = svg[o..].find('>')?;
                    if !svg[o..o + rel_end + 1].ends_with("/>") {
                        depth += 1;
                    }
                    pos = o + rel_end + 1;
                } else {
                    pos = o + 2;
                }
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    return Some((c, c + 4));
                }
                pos = c + 4;
            }
            _ => return None,
        }
    }
    None
}

fn parse_legend_items(inner: &str) -> Option<Vec<LegendItem<'_>>> {
    let mut items = Vec::new();
    let mut pos = 0;
    while pos < inner.len() {
        let trimmed_start = inner[pos..]
            .find(|c: char| !c.is_ascii_whitespace())
            .map(|o| pos + o);
        let Some(start) = trimmed_start else {
            break;
        };
        if !inner[start..].starts_with("<g ") {
            return None;
        }
        let open_end = start + inner[start..].find('>')? + 1;
        let (close_start, close_end) = find_matching_g_close(inner, open_end)?;
        let icon_xml = &inner[start..close_end];
        let icon_inner = &inner[open_end..close_start];
        let (min_x, max_x) = icon_x_bounds(icon_inner)?;

        let after_icon = close_end + inner[close_end..].find(|c: char| !c.is_ascii_whitespace())?;
        if !inner[after_icon..].starts_with("<text ") {
            return None;
        }
        let t_open_end = after_icon + inner[after_icon..].find('>')? + 1;
        let t_close = t_open_end + inner[t_open_end..].find("</text>")?;
        let text_open_tag = &inner[after_icon..t_open_end];
        let label_raw = &inner[t_open_end..t_close];
        if label_raw.contains('<') {
            return None;
        }
        let label = xml_unescape(label_raw);
        items.push(LegendItem {
            icon_xml,
            icon_min_x: min_x,
            icon_w: (max_x - min_x).max(16.0),
            text_open_tag,
            label_raw,
            label,
        });
        pos = t_close + 7;
    }
    if items.is_empty() { None } else { Some(items) }
}

fn icon_x_bounds(icon_inner: &str) -> Option<(f32, f32)> {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut pos = 0;
    while let Some(rel) = icon_inner[pos..].find('<') {
        let s = pos + rel;
        let e = s + icon_inner[s..].find('>')? + 1;
        let tag = &icon_inner[s..e];
        for attr in ["x1", "x2", "cx", "x"] {
            if let Some(val) = get_attr(tag, attr).and_then(|v| v.parse::<f32>().ok()) {
                min_x = min_x.min(val);
                max_x = max_x.max(val);
                if attr == "x"
                    && let Some(w) = get_attr(tag, "width").and_then(|v| v.parse::<f32>().ok())
                {
                    max_x = max_x.max(val + w);
                }
            }
        }
        pos = e;
    }
    if min_x.is_finite() && max_x.is_finite() {
        Some((min_x, max_x))
    } else {
        None
    }
}

fn shift_icon_x(icon_xml: &str, dx: f32) -> String {
    let mut out = String::with_capacity(icon_xml.len() + 16);
    let mut pos = 0;
    while let Some(rel) = icon_xml[pos..].find('<') {
        let s = pos + rel;
        out.push_str(&icon_xml[pos..s]);
        let Some(rel_e) = icon_xml[s..].find('>') else {
            out.push_str(&icon_xml[s..]);
            return out;
        };
        let e = s + rel_e + 1;
        let mut tag = icon_xml[s..e].to_owned();
        if tag.starts_with("<line ") || tag.starts_with("<circle ") || tag.starts_with("<rect ") {
            for attr in ["x1", "x2", "cx", "x"] {
                if let Some(val) = get_attr(&tag, attr).and_then(|v| v.parse::<f32>().ok()) {
                    tag = set_or_insert_attr(&tag, attr, &fmt_num(val + dx));
                }
            }
        }
        out.push_str(&tag);
        pos = e;
    }
    out.push_str(&icon_xml[pos..]);
    out
}

/// Ensure every `<text>` element fits comfortably inside the SVG `viewBox` horizontally.
pub(crate) fn expand_viewbox_for_cjk_text(svg: String) -> String {
    let Some((svg_start, svg_end, [vb_x, vb_y, vb_w, vb_h])) = parse_viewbox(&svg) else {
        return svg;
    };
    let mut min_left = vb_x;
    let mut max_right = vb_x + vb_w;

    // Lightweight stack tracking inherited font-size and text-anchor on <g> tags.
    let mut stack: Vec<(f32, &str)> = vec![(14.0, "start")];
    let mut pos = svg_end;
    while let Some(rel) = svg[pos..].find('<') {
        let s = pos + rel;
        let Some(rel_e) = svg[s..].find('>') else {
            break;
        };
        let e = s + rel_e + 1;
        let tag = &svg[s..e];
        if tag.starts_with("</g") {
            if stack.len() > 1 {
                stack.pop();
            }
            pos = e;
            continue;
        }
        if tag.starts_with("<g ") || tag == "<g>" {
            let (parent_fs, parent_anchor) = *stack.last().unwrap_or(&(14.0, "start"));
            let fs = get_attr(tag, "font-size")
                .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
                .unwrap_or(parent_fs);
            let anchor = get_attr(tag, "text-anchor").unwrap_or(parent_anchor);
            if !tag.ends_with("/>") {
                stack.push((fs, anchor));
            }
            pos = e;
            continue;
        }
        if tag.starts_with("<text ")
            && let Some(close_rel) = svg[e..].find("</text>")
        {
            let inner = &svg[e..e + close_rel];
            if !inner.contains('<') {
                let (parent_fs, parent_anchor) = *stack.last().unwrap_or(&(14.0, "start"));
                let fs = get_attr(tag, "font-size")
                    .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
                    .unwrap_or(parent_fs);
                let anchor = get_attr(tag, "text-anchor").unwrap_or(parent_anchor);
                if let Some(x) = get_attr(tag, "x").and_then(|v| v.parse::<f32>().ok()) {
                    let label = xml_unescape(inner);
                    let w = cjk_text_width_px(&label, fs);
                    let (left, right) = match anchor {
                        "middle" => (x - w * 0.5, x + w * 0.5),
                        "end" => (x - w, x),
                        _ => (x, x + w),
                    };
                    min_left = min_left.min(left - 14.0);
                    max_right = max_right.max(right + 14.0);
                }
            }
            pos = e + close_rel + 7;
            continue;
        }
        pos = e;
    }

    if min_left >= vb_x - 0.5 && max_right <= vb_x + vb_w + 0.5 {
        return svg;
    }
    let new_x = min_left.min(vb_x);
    let new_w = (max_right.max(vb_x + vb_w) - new_x).ceil();
    let new_vb = format!(
        "{} {} {} {}",
        fmt_num(new_x),
        fmt_num(vb_y),
        fmt_num(new_w),
        fmt_num(vb_h)
    );
    let open_tag = &svg[svg_start..svg_end];
    let mut updated = set_or_insert_attr(open_tag, "viewBox", &new_vb);
    if get_attr(&updated, "width").is_some_and(|w| !w.ends_with('%')) {
        updated = set_or_insert_attr(&updated, "width", &fmt_num(new_w));
    }
    let mut out = String::with_capacity(svg.len() + 32);
    out.push_str(&svg[..svg_start]);
    out.push_str(&updated);
    out.push_str(&svg[svg_end..]);
    out
}

/// Apply font substitution, horizontal legend reflow, and `viewBox` clipping protection to
/// charts emitted by `charts-rs`.
pub(crate) fn fix_cjk_chart_svg(mut svg: String, theme_font: Option<&str>) -> String {
    if let Some(font_family) = resolve_svg_font(theme_font, &svg) {
        svg = replace_roboto_font(&svg, &font_family);
    }
    if has_non_ascii(&svg) {
        svg = reflow_horizontal_legend(&svg);
        svg = expand_viewbox_for_cjk_text(svg);
    }
    svg
}

/// Fix D2 SVGs emitted by `charts-rs`: substitute theme/CJK font, expand narrow edge label
/// pills around CJK text, shrink node/cylinder `<g>` font-size if labels overflow their shape,
/// and protect `viewBox` margins.
pub(crate) fn fix_cjk_d2_svg(mut svg: String, theme_font: Option<&str>) -> String {
    if let Some(font_family) = resolve_svg_font(theme_font, &svg) {
        svg = replace_roboto_font(&svg, &font_family);
    }
    if !has_non_ascii(&svg) {
        return svg;
    }
    svg = expand_d2_edge_pills(&svg);
    svg = fit_d2_shape_labels(&svg);
    expand_viewbox_for_cjk_text(svg)
}

fn expand_d2_edge_pills(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() + 64);
    let mut pos = 0;
    while let Some(rel) = svg[pos..].find("<rect ") {
        let r_start = pos + rel;
        let Some(rel_end) = svg[r_start..].find("/>") else {
            break;
        };
        let r_end = r_start + rel_end + 2;
        let rect_tag = &svg[r_start..r_end];
        if get_attr(rect_tag, "rx") == Some("9")
            && svg[r_end..].starts_with("<text ")
            && let Some(t_open_rel) = svg[r_end..].find('>')
            && let Some(t_close_rel) = svg[r_end + t_open_rel + 1..].find("</text>")
        {
            let t_open_end = r_end + t_open_rel + 1;
            let t_close = t_open_end + t_close_rel;
            let text_tag = &svg[r_end..t_open_end];
            let label = xml_unescape(&svg[t_open_end..t_close]);
            let fs = get_attr(text_tag, "font-size")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(12.0);
            let rw = get_attr(rect_tag, "width")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0);
            let rx = get_attr(rect_tag, "x")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0);
            let needed = cjk_text_width_px(&label, fs) + 18.0;
            if needed > rw {
                let cx = get_attr(text_tag, "x")
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(rx + rw * 0.5);
                let new_x = cx - needed * 0.5;
                let mut updated = set_or_insert_attr(rect_tag, "x", &fmt_num(new_x));
                updated = set_or_insert_attr(&updated, "width", &fmt_num(needed));
                out.push_str(&svg[pos..r_start]);
                out.push_str(&updated);
                out.push_str(&svg[r_end..t_close + 7]);
                pos = t_close + 7;
                continue;
            }
        }
        out.push_str(&svg[pos..r_end]);
        pos = r_end;
    }
    out.push_str(&svg[pos..]);
    out
}

fn parse_cylinder_width(path_d: &str) -> Option<f32> {
    // Matches `M X1 Y1 A RX RY ...` where width is 2 * RX.
    let after_a = path_d.split_once(" A ")?.1;
    let rx: f32 = after_a.split_whitespace().next()?.parse().ok()?;
    (rx > 10.0).then_some(rx * 2.0)
}

fn fit_d2_shape_labels(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() + 32);
    let mut pos = 0;
    let mut last_shape_width: Option<f32> = None;

    while let Some(rel) = svg[pos..].find('<') {
        let s = pos + rel;
        let Some(rel_e) = svg[s..].find('>') else {
            break;
        };
        let e = s + rel_e + 1;
        let tag = &svg[s..e];

        if tag.starts_with("<rect ") {
            last_shape_width = if get_attr(tag, "rx") == Some("9") {
                None
            } else {
                get_attr(tag, "width").and_then(|v| v.parse::<f32>().ok())
            };
            out.push_str(&svg[pos..e]);
            pos = e;
            continue;
        }
        if tag.starts_with("<path ") {
            if let Some(d) = get_attr(tag, "d")
                && let Some(cw) = parse_cylinder_width(d)
            {
                last_shape_width = Some(cw);
            }
            out.push_str(&svg[pos..e]);
            pos = e;
            continue;
        }
        if tag.starts_with("<g ")
            && let Some(shape_w) = last_shape_width
            && let Some(fs_str) = get_attr(tag, "font-size")
            && let Ok(fs) = fs_str.parse::<f32>()
            && let Some((close_s, close_e)) = find_matching_g_close(svg, e)
        {
            let inner = &svg[e..close_s];
            let mut max_line_w = 0.0_f32;
            let mut tpos = 0;
            while let Some(tr) = inner[tpos..].find("<text ") {
                let ts = tpos + tr;
                let Some(te_rel) = inner[ts..].find('>') else {
                    break;
                };
                let te = ts + te_rel + 1;
                let Some(tc_rel) = inner[te..].find("</text>") else {
                    break;
                };
                let line = xml_unescape(&inner[te..te + tc_rel]);
                max_line_w = max_line_w.max(cjk_text_width_px(&line, fs));
                tpos = te + tc_rel + 7;
            }
            let usable = (shape_w - 16.0).max(40.0);
            if max_line_w > usable {
                let new_fs = ((usable / max_line_w) * fs).clamp(8.5, fs);
                let updated = set_or_insert_attr(tag, "font-size", &fmt_num(new_fs));
                out.push_str(&svg[pos..s]);
                out.push_str(&updated);
                out.push_str(&svg[e..close_e]);
                pos = close_e;
                last_shape_width = None;
                continue;
            }
            last_shape_width = None;
        }
        out.push_str(&svg[pos..e]);
        pos = e;
    }
    out.push_str(&svg[pos..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflows_overlapping_cjk_radar_legend() {
        let svg = r##"<svg width="600" height="400" viewBox="0 0 600 400" xmlns="http://www.w3.org/2000/svg" font-family="Roboto"><g font-size="14" fill="#464646"><g stroke="#5470C6" stroke-width="2"><line x1="175" y1="50" x2="200" y2="50"/><circle cx="187.5" cy="50" r="5.5" fill-opacity="0" fill="#FFF"/></g><text x="203" y="54">現行設計 (2026.12)</text><g stroke="#91CC75" stroke-width="2"><line x1="301" y1="50" x2="326" y2="50"/><circle cx="313.5" cy="50" r="5.5" fill-opacity="0" fill="#FFF"/></g><text x="329" y="54">目標水準 (2027.12)</text></g></svg>"##;
        let fixed = fix_cjk_chart_svg(svg.to_owned(), Some("Noto Sans JP"));
        assert!(fixed.contains("font-family=\"Noto Sans JP\""));
        // Second legend icon must start strictly after first label's end!
        let x2_start = fixed
            .find("stroke=\"#91CC75\"")
            .and_then(|pos| get_attr(&fixed[pos..pos + 120], "x1"))
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap();
        let text1_x = fixed
            .find(">現行設計 (2026.12)</text>")
            .and_then(|pos| {
                let start = fixed[..pos].rfind("<text ").unwrap();
                get_attr(&fixed[start..pos + 1], "x")
            })
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap();
        let text1_end = text1_x + cjk_text_width_px("現行設計 (2026.12)", 14.0);
        assert!(
            x2_start > text1_end,
            "second legend icon x1={x2_start} overlaps first label end={text1_end}"
        );
    }

    #[test]
    fn expands_viewbox_when_cjk_gantt_label_clips_left() {
        let svg = r#"<svg width="600" height="400" viewBox="0 0 600 400" xmlns="http://www.w3.org/2000/svg" font-family="Roboto"><g font-size="14" text-anchor="end"><text x="200" y="100">X-Wing / ML-KEM-1024 全面化 (BSI/NCSC 2031)</text></g></svg>"#;
        let fixed = fix_cjk_chart_svg(svg.to_owned(), None);
        assert!(fixed.contains("Noto Sans JP"));
        let (_, _, [vb_x, _, vb_w, _]) = parse_viewbox(&fixed).unwrap();
        assert!(vb_x < 0.0, "expected negative viewBox min-x, got {vb_x}");
        assert!(vb_w > 600.0, "expected expanded viewBox width, got {vb_w}");
    }

    #[test]
    fn expands_d2_edge_pill_and_shrinks_cylinder_text() {
        let svg = r##"<svg width="600" height="200" viewBox="0 0 600 200" xmlns="http://www.w3.org/2000/svg" font-family="Roboto"><rect x="100" y="50" width="80" height="22" rx="9" stroke="#E9E9E9" fill="#FFF"/><text font-size="12" x="140" y="61" dominant-baseline="central" text-anchor="middle" fill="#464646">一方向依存 (逆流禁止)</text><path d="M 300 50 A 70 10 0 0 1 440 50 L 440 150 A 70 10 0 0 1 300 150 Z" fill="#F1F4FA" stroke="#8C9ACA"/><g font-size="14" dominant-baseline="central" text-anchor="middle" fill="#464646"><text x="370" y="90">隔離フォーク + 短命トークン</text></g></svg>"##;
        let fixed = fix_cjk_d2_svg(svg.to_owned(), Some("Noto Sans JP"));
        assert!(fixed.contains("font-family=\"Noto Sans JP\""));
        let pill_w = get_attr(
            &fixed[fixed.find("<rect ").unwrap()..fixed.find("/>").unwrap() + 2],
            "width",
        )
        .unwrap()
        .parse::<f32>()
        .unwrap();
        assert!(pill_w > 120.0, "expected widened pill, got {pill_w}");
        let g_pos = fixed.find("<g font-size=").unwrap();
        let g_tag = &fixed[g_pos..g_pos + fixed[g_pos..].find('>').unwrap() + 1];
        let g_fs = get_attr(g_tag, "font-size")
            .unwrap()
            .parse::<f32>()
            .unwrap();
        assert!(
            g_fs < 14.0,
            "expected shrunk font-size in cylinder, got {g_fs}"
        );
    }
}

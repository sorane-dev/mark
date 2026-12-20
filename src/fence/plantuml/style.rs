// SPDX-License-Identifier: MIT OR Apache-2.0

use super::{starts_with_ci, strip_block_comments, strip_prefix_ci};

#[derive(Default)]
pub(super) struct ExtractedStyles {
    pub(super) source: String,
    pub(super) explicit_canvas_bg: Option<String>,
    pub(super) participant_bg: Option<String>,
    pub(super) note_bg: Option<String>,
    pub(super) scale: Option<f64>,
}

const ALLOWED_CHARTS_RS_SKINPARAMS: &[&str] = &[
    "handwritten",
    "monochrome",
    "defaultfontname",
    "defaultfontsize",
    "titlefontsize",
];

pub(super) fn preprocess_styles(source: &str) -> ExtractedStyles {
    let mut out = String::with_capacity(source.len());
    let mut explicit_canvas_bg = None;
    let mut participant_bg = None;
    let mut note_bg = None;
    let mut scale = None;

    let mut in_comment = false;
    let mut in_style = false;
    let mut style_buf = String::new();
    let mut skinparam_block_prefix: Option<String> = None;

    for raw in source.lines() {
        let cleaned = strip_block_comments(raw, &mut in_comment);
        let trimmed = cleaned.trim();

        if in_style {
            if let Some(end_pos) = trimmed.to_ascii_lowercase().find("</style>") {
                style_buf.push_str(&trimmed[..end_pos]);
                style_buf.push('\n');
                in_style = false;
                parse_style_block(&style_buf, &mut explicit_canvas_bg, &mut note_bg);
                style_buf.clear();
                let after = trimmed[end_pos + "</style>".len()..].trim();
                if !after.is_empty() {
                    out.push_str(after);
                    out.push('\n');
                }
            } else {
                style_buf.push_str(trimmed);
                style_buf.push('\n');
            }
            continue;
        }

        if let Some(pos) = trimmed.to_ascii_lowercase().find("<style>") {
            let before = trimmed[..pos].trim();
            if !before.is_empty() {
                out.push_str(before);
                out.push('\n');
            }
            let rest = &trimmed[pos + "<style>".len()..];
            if let Some(end_pos) = rest.to_ascii_lowercase().find("</style>") {
                parse_style_block(&rest[..end_pos], &mut explicit_canvas_bg, &mut note_bg);
                let after = rest[end_pos + "</style>".len()..].trim();
                if !after.is_empty() {
                    out.push_str(after);
                    out.push('\n');
                }
            } else {
                in_style = true;
                style_buf.push_str(rest);
                style_buf.push('\n');
            }
            continue;
        }

        if let Some(prefix) = skinparam_block_prefix.clone() {
            if trimmed == "}" {
                skinparam_block_prefix = None;
                continue;
            }
            if let Some((k, v)) = split_key_value(trimmed) {
                let full_key = format!("{prefix}{k}");
                record_skinparam(
                    &full_key,
                    v,
                    &mut explicit_canvas_bg,
                    &mut participant_bg,
                    &mut note_bg,
                );
            }
            continue;
        }

        if let Some(rest) = strip_prefix_ci(trimmed, "skinparam ") {
            let rest = rest.trim();
            if let Some(block_name) = rest.strip_suffix('{') {
                skinparam_block_prefix = Some(block_name.trim().to_owned());
                continue;
            }
            if let Some((k, v)) = split_key_value(rest) {
                let k_lower = k.to_ascii_lowercase();
                if ALLOWED_CHARTS_RS_SKINPARAMS.contains(&k_lower.as_str()) {
                    out.push_str(raw);
                    out.push('\n');
                } else {
                    record_skinparam(
                        k,
                        v,
                        &mut explicit_canvas_bg,
                        &mut participant_bg,
                        &mut note_bg,
                    );
                }
                continue;
            }
            continue;
        }

        if let Some(rest) = strip_prefix_ci(trimmed, "scale ") {
            if let Some(factor) = parse_scale_factor(rest) {
                scale = Some(factor);
            }
            continue;
        }

        out.push_str(raw);
        out.push('\n');
    }

    if in_style && !style_buf.is_empty() {
        parse_style_block(&style_buf, &mut explicit_canvas_bg, &mut note_bg);
    }

    ExtractedStyles {
        source: out,
        explicit_canvas_bg,
        participant_bg,
        note_bg,
        scale,
    }
}

fn split_key_value(s: &str) -> Option<(&str, &str)> {
    let mut parts = s.splitn(2, char::is_whitespace);
    let key = parts.next()?.trim();
    let val = parts.next()?.trim();
    if key.is_empty() || val.is_empty() {
        None
    } else {
        Some((key, val))
    }
}

fn parse_scale_factor(rest: &str) -> Option<f64> {
    let tok = rest.split_whitespace().next()?;
    let val = if let Some((num, den)) = tok.split_once('/') {
        let n = num.parse::<f64>().ok()?;
        let d = den.parse::<f64>().ok()?;
        if d.abs() < f64::EPSILON {
            return None;
        }
        n / d
    } else {
        tok.parse::<f64>().ok()?
    };
    (val.is_finite() && (0.1..=10.0).contains(&val)).then_some(val)
}

fn record_skinparam(
    key: &str,
    raw_value: &str,
    explicit_canvas_bg: &mut Option<String>,
    participant_bg: &mut Option<String>,
    note_bg: &mut Option<String>,
) {
    let Some(color) = normalize_color(raw_value) else {
        return;
    };
    let lower = key.to_ascii_lowercase();
    if is_canvas_background_key(&lower) {
        if color != "transparent" && color != "none" {
            *explicit_canvas_bg = Some(color);
        } else {
            *explicit_canvas_bg = None;
        }
    } else if matches!(
        lower.as_str(),
        "participantbackgroundcolor" | "actorbackgroundcolor"
    ) {
        *participant_bg = Some(color);
    } else if lower == "notebackgroundcolor" {
        *note_bg = Some(color);
    }
}

fn is_canvas_background_key(lower: &str) -> bool {
    matches!(
        lower,
        "backgroundcolor"
            | "saltbackgroundcolor"
            | "canvascolor"
            | "chartbackgroundcolor"
            | "ganttbackgroundcolor"
            | "ganttdiagrambackgroundcolor"
    )
}

fn is_canvas_selector(stack: &[String]) -> bool {
    stack.iter().all(|sel| {
        let s = sel.to_ascii_lowercase();
        let head = s
            .split(|c: char| c.is_whitespace() || c == '.' || c == ':')
            .next()
            .unwrap_or("");
        matches!(
            head,
            "root"
                | "document"
                | "canvas"
                | "activitydiagram"
                | "classdiagram"
                | "componentdiagram"
                | "cheneerdiagram"
                | "filesdiagram"
                | "ganttdiagram"
                | "gitdiagram"
                | "jsondiagram"
                | "mindmapdiagram"
                | "nwdiagdiagram"
                | "objectdiagram"
                | "packetdiagdiagram"
                | "saltdiagram"
                | "sequencediagram"
                | "statediagram"
                | "timingdiagram"
                | "wbsdiagram"
                | "yamldiagram"
                | "chartdiagram"
        )
    })
}

fn parse_style_block(
    css: &str,
    explicit_canvas_bg: &mut Option<String>,
    note_bg: &mut Option<String>,
) {
    let mut stack: Vec<String> = Vec::new();
    let mut buf = String::new();
    for ch in css.chars() {
        match ch {
            '{' => {
                let sel = buf.trim().to_owned();
                buf.clear();
                stack.push(sel);
            }
            '}' => {
                apply_style_decl(&buf, &stack, explicit_canvas_bg, note_bg);
                buf.clear();
                stack.pop();
            }
            ';' | '\n' => {
                apply_style_decl(&buf, &stack, explicit_canvas_bg, note_bg);
                buf.clear();
            }
            _ => buf.push(ch),
        }
    }
    if !buf.trim().is_empty() {
        apply_style_decl(&buf, &stack, explicit_canvas_bg, note_bg);
    }
}

fn apply_style_decl(
    line: &str,
    stack: &[String],
    explicit_canvas_bg: &mut Option<String>,
    note_bg: &mut Option<String>,
) {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return;
    }
    let Some((prop, val)) = trimmed.split_once(':').or_else(|| split_key_value(trimmed)) else {
        return;
    };
    let prop_lower = prop.trim().to_ascii_lowercase();
    if prop_lower != "backgroundcolor" && prop_lower != "background-color" {
        return;
    }
    let Some(color) = normalize_color(val.trim()) else {
        return;
    };
    if is_canvas_selector(stack) {
        if color != "transparent" && color != "none" {
            *explicit_canvas_bg = Some(color);
        }
    } else if stack.last().is_some_and(|s| s.eq_ignore_ascii_case("note")) {
        *note_bg = Some(color);
    }
}

pub(super) fn normalize_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("transparent") || trimmed.eq_ignore_ascii_case("none") {
        return Some(trimmed.to_ascii_lowercase());
    }
    if let Some(hex) = trimmed.strip_prefix('#')
        && matches!(hex.len(), 3 | 4 | 6 | 8)
        && hex.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Some(format!("#{}", hex.to_ascii_lowercase()));
    }
    crate::theme::color_literal(trimmed).map(|c| c.to_ascii_lowercase())
}

pub(super) fn strip_canvas_backgrounds(svg: &mut String) {
    let Ok(doc) = super::super::parse_xml(svg, 32_768) else {
        return;
    };
    let root = doc.root_element();
    let vb: Vec<&str> = root
        .attribute("viewBox")
        .map(|v| {
            v.split(|c: char| c.is_ascii_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let (vb_x, vb_y, vb_w, vb_h) = match vb.as_slice() {
        [x, y, w, h] => (Some(*x), Some(*y), Some(*w), Some(*h)),
        _ => (None, None, None, None),
    };
    let root_w = root.attribute("width");
    let root_h = root.attribute("height");

    let mut strip_ranges = Vec::new();
    for node in root.children().filter(|n| {
        n.is_element()
            && !matches!(
                n.tag_name().name(),
                "defs" | "style" | "title" | "desc" | "metadata"
            )
    }) {
        if is_full_canvas_rect(node, root_w, root_h, vb_x, vb_y, vb_w, vb_h) {
            strip_ranges.push(node.range());
        } else {
            break;
        }
    }

    strip_ranges.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));
    let mut prev_start = usize::MAX;
    for range in strip_ranges {
        if range.end <= prev_start {
            prev_start = range.start;
            svg.replace_range(range, "");
        }
    }
}

pub(super) fn apply_explicit_background(svg: &mut String, color: &str) {
    let Some(svg_start) = svg.find("<svg") else {
        return;
    };
    let Some(rel_end) = svg[svg_start..].find('>') else {
        return;
    };
    let insert_pos = svg_start + rel_end + 1;
    let rect = format!(
        r#"<rect width="100%" height="100%" fill="{}"/>"#,
        super::escape_xml(color)
    );
    svg.insert_str(insert_pos, &rect);
}

pub(super) fn apply_scale(svg: &mut String, scale: f64) {
    let Ok(doc) = super::super::parse_xml(svg, 32_768) else {
        return;
    };
    let root = doc.root_element();
    let Some(w) = root
        .attribute("width")
        .and_then(|s| s.trim_end_matches("px").parse::<f64>().ok())
    else {
        return;
    };
    let Some(h) = root
        .attribute("height")
        .and_then(|s| s.trim_end_matches("px").parse::<f64>().ok())
    else {
        return;
    };
    let Some(svg_start) = svg.find("<svg") else {
        return;
    };
    let Some(rel_end) = svg[svg_start..].find('>') else {
        return;
    };
    let tag_end = svg_start + rel_end;
    let mut open_tag = svg[svg_start..tag_end].to_owned();
    let new_w = format!("{:.1}", w * scale);
    let new_h = format!("{:.1}", h * scale);
    replace_attr_in_tag(&mut open_tag, "width", &new_w);
    replace_attr_in_tag(&mut open_tag, "height", &new_h);
    svg.replace_range(svg_start..tag_end, &open_tag);
}

fn replace_attr_in_tag(tag: &mut String, attr: &str, new_val: &str) {
    let needle = format!("{attr}=\"");
    if let Some(pos) = tag.find(&needle) {
        let val_start = pos + needle.len();
        if let Some(rel_end) = tag[val_start..].find('"') {
            tag.replace_range(val_start..val_start + rel_end, new_val);
        }
    }
}

/// Recolor sequence participant boxes emitted by `charts-rs` when a user explicitly
/// specifies `skinparam participantBackgroundColor` or `actorBackgroundColor`.
pub(super) fn apply_participant_bg(svg: &mut String, color: &str) {
    let Ok(doc) = super::super::parse_xml(svg, 32_768) else {
        return;
    };
    let mut replacements: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("rect")) {
        let Some(rx) = node.attribute("rx").and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        let Some(h) = node.attribute("height").and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        let Some(w) = node.attribute("width").and_then(|v| v.parse::<f64>().ok()) else {
            continue;
        };
        // Participant header/footer boxes are rounded rects with modest height.
        if rx > 0.0 && (24.0..=64.0).contains(&h) && w >= 40.0 && node.attribute("fill").is_some() {
            let range = node.range();
            let raw = &svg[range.clone()];
            if let Some(updated) = replace_fill_attr(raw, color) {
                replacements.push((range, updated));
            }
        }
    }
    replacements.sort_by_key(|a| std::cmp::Reverse(a.0.start));
    for (range, updated) in replacements {
        svg.replace_range(range, &updated);
    }
}

pub(super) fn apply_note_bg(svg: &mut String, color: &str) {
    let Ok(doc) = super::super::parse_xml(svg, 32_768) else {
        return;
    };
    let mut replacements: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("path")) {
        let Some(d) = node.attribute("d") else {
            continue;
        };
        let Some(fill) = node.attribute("fill") else {
            continue;
        };
        // Folded-corner note polygons have fill != none and 5-6 straight segments.
        if fill != "none" && !d.contains('C') && !d.contains('Q') && d.matches('L').count() == 5 {
            let range = node.range();
            let raw = &svg[range.clone()];
            if let Some(updated) = replace_fill_attr(raw, color) {
                replacements.push((range, updated));
            }
        }
    }
    replacements.sort_by_key(|a| std::cmp::Reverse(a.0.start));
    for (range, updated) in replacements {
        svg.replace_range(range, &updated);
    }
}

fn replace_fill_attr(raw_elem: &str, color: &str) -> Option<String> {
    let needle = "fill=\"";
    let pos = raw_elem.find(needle)?;
    let start = pos + needle.len();
    let end = start + raw_elem[start..].find('"')?;
    let mut out = raw_elem.to_owned();
    out.replace_range(start..end, color);
    Some(out)
}

fn same_number(a: &str, b: &str) -> bool {
    a == b
        || a.parse::<f64>()
            .ok()
            .zip(b.parse::<f64>().ok())
            .is_some_and(|(x, y)| (x - y).abs() < 1e-6)
}

fn matches_extent(attr: Option<&str>, root_edge: Option<&str>, vb_edge: Option<&str>) -> bool {
    let Some(size) = attr else {
        return false;
    };
    size == "100%"
        || root_edge.is_some_and(|edge| same_number(size, edge))
        || vb_edge.is_some_and(|edge| same_number(size, edge))
}

fn matches_origin(attr: Option<&str>, vb_origin: Option<&str>) -> bool {
    match attr {
        None => true,
        Some(pos) => {
            same_number(pos, "0") || vb_origin.is_some_and(|origin| same_number(pos, origin))
        }
    }
}

fn is_full_canvas_rect(
    node: roxmltree::Node<'_, '_>,
    root_w: Option<&str>,
    root_h: Option<&str>,
    vb_x: Option<&str>,
    vb_y: Option<&str>,
    vb_w: Option<&str>,
    vb_h: Option<&str>,
) -> bool {
    node.has_tag_name("rect")
        && node.attribute("fill").is_some()
        && matches!(node.attribute("stroke"), None | Some("none"))
        && matches_extent(node.attribute("width"), root_w, vb_w)
        && matches_extent(node.attribute("height"), root_h, vb_h)
        && matches_origin(node.attribute("x"), vb_x)
        && matches_origin(node.attribute("y"), vb_y)
}

pub(super) fn parse_ditaa_background(source: &str) -> Option<String> {
    let header = source.trim_start().lines().next().unwrap_or_default();
    if !starts_with_ci(header, "@startditaa") {
        return None;
    }
    let lower = header.to_ascii_lowercase();
    let pos = lower.find("background=")?;
    let rest = &header[pos + "background=".len()..];
    if rest.chars().next().is_none_or(char::is_whitespace) {
        return None;
    }
    let tok = rest.split_whitespace().next()?;
    let color = normalize_color(tok)?;
    (color != "transparent" && color != "none").then_some(color)
}

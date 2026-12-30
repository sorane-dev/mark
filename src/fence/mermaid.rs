// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, sync::OnceLock};

use oxmaid::{Diagram, RenderOptions, config::Value};

mod labels;

pub(super) fn render_mermaid(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    static DEFAULT_OPTIONS: OnceLock<RenderOptions> = OnceLock::new();
    let themed = theme.filter(|t| t.has_diagram_roles());
    let custom_options = themed.map(|t| {
        let mut opts = RenderOptions::default();
        if let Some(primary) = t.color("primary") {
            opts.theme.node_stroke = primary.to_owned();
            opts.theme.cluster_stroke = primary.to_owned();
        }
        if let Some(subtle) = t.color("surface_subtle") {
            opts.theme.node_fill = subtle.to_owned();
            opts.theme.cluster_fill = subtle.to_owned();
            opts.theme.edge_label_background = subtle.to_owned();
        }
        if let Some(ink) = t.color("text") {
            opts.theme.text = ink.to_owned();
            opts.theme.line = ink.to_owned();
        }
        opts
    });
    let options = custom_options
        .as_ref()
        .unwrap_or_else(|| DEFAULT_OPTIONS.get_or_init(RenderOptions::default));

    let mut diagram = oxmaid::parse_with(source, options)
        .or_else(|error| labels::retry(source, options).ok_or(error))
        .map_err(|error| error.to_string())?;
    if let Diagram::Flowchart(chart) = &mut diagram {
        labels::preserve_node_labels(chart);
    }
    if let Some(t) = themed
        && let Some(config) = diagram_config_mut(&mut diagram)
    {
        let vars = map_value(
            map_value(config.raw.get_or_insert_with(empty_map))
                .entry("themeVariables".into())
                .or_insert_with(empty_map),
        );
        let has_user_primary_color = vars.contains_key("primaryColor");
        let has_user_primary_border = vars.contains_key("primaryBorderColor");
        let insert_if_absent = |map: &mut BTreeMap<String, Value>, key: &str, val: &str| {
            map.entry(key.into())
                .or_insert_with(|| Value::Str(val.to_owned()));
        };
        if let Some(subtle) = t.color("surface_subtle") {
            if !has_user_primary_color {
                insert_if_absent(vars, "mainBkg", subtle);
                insert_if_absent(vars, "actorBkg", subtle);
            }
            insert_if_absent(vars, "primaryColor", subtle);
            insert_if_absent(vars, "clusterBkg", subtle);
            insert_if_absent(vars, "compositeBackground", subtle);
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
        }
        if let Some(ink) = t.color("text") {
            insert_if_absent(vars, "textColor", ink);
            insert_if_absent(vars, "primaryTextColor", ink);
            insert_if_absent(vars, "lineColor", ink);
            insert_if_absent(vars, "actorTextColor", ink);
            insert_if_absent(vars, "signalColor", ink);
            insert_if_absent(vars, "signalTextColor", ink);
        }
    }

    if let Some((config, section)) = match &mut diagram {
        Diagram::Wardley(map) => Some((&mut map.config, "wardley")),
        Diagram::XYChart(chart) => Some((&mut chart.config, "xyChart")),
        _ => None,
    } {
        let vars = config
            .raw
            .as_ref()
            .and_then(|raw| raw.get("themeVariables"));
        let has_background = vars.is_some_and(|vars| {
            let background = vars
                .get(section)
                .and_then(|group| group.get("backgroundColor"));
            background.is_some_and(|value| !matches!(value, Value::Null))
                || (section == "wardley"
                    && vars
                        .get("background")
                        .is_some_and(|value| !matches!(value, Value::Null)))
        });
        if !has_background {
            let vars = map_value(config.raw.get_or_insert_with(empty_map))
                .entry("themeVariables".into())
                .or_insert_with(empty_map);
            let group = map_value(vars)
                .entry(section.into())
                .or_insert_with(empty_map);
            map_value(group).insert("backgroundColor".into(), Value::Str("transparent".into()));
        }
    }
    let zenuml_background = if let Diagram::ZenUml(zen) = &diagram {
        let explicit = zen
            .sequence
            .config
            .raw
            .as_ref()
            .and_then(|raw| raw.get("themeVariables"))
            .and_then(|vars| {
                vars.get("zenuml")
                    .and_then(|group| group.get("backgroundColor"))
                    .or_else(|| {
                        vars.get("sequence")
                            .and_then(|group| group.get("backgroundColor"))
                    })
                    .or_else(|| vars.get("backgroundColor"))
                    .or_else(|| vars.get("background"))
            })
            .and_then(|value| match value {
                Value::Str(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
                _ => None,
            });
        Some(explicit)
    } else {
        None
    };

    let mut svg = diagram.to_svg(options);
    if let Some(explicit_bg) = zenuml_background {
        svg = normalize_zenuml_svg(svg, explicit_bg.as_deref(), themed);
    }
    let needs_fix = (svg.contains("<br>") || svg.contains("&nbsp;") || svg.contains("xlink:"))
        && super::parse_xml(&svg, 32_768).is_err();
    if needs_fix {
        svg = normalize_svg(svg);
    }
    let theme_font = themed.and_then(crate::Theme::font_family);
    let edge_bg = themed
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#ffffff");
    let text_color = themed.and_then(|t| t.color("text")).unwrap_or("#1a1a1a");
    if let Some(font_family) = crate::chart::cjk_svg::resolve_svg_font(theme_font, source) {
        let escaped_font = crate::chart::cjk_svg::xml_escape_attr(&font_family);
        svg = svg.replace(
            "font-family:\"Recursive Variable\",arial,sans-serif",
            &format!("font-family:{escaped_font},arial,sans-serif"),
        );
        if svg.contains("<foreignObject") {
            svg = convert_foreign_objects_to_svg_text(&svg, &font_family, text_color, edge_bg);
        }
    }
    Ok(svg)
}

/// Convert `<foreignObject>` HTML labels emitted by `oxmaid` into pure SVG `<text>`/`<tspan>`
/// elements with CJK-aware line wrapping and automatic node rectangle expansion so labels render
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
        // Allow modest horizontal growth so rect auto-expansion prevents 1–2 char orphans.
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
        // Prevent a tiny 1–2 char orphan on the final line by merging back into the previous line.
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
        // Allow edge labels to breathe horizontally without shrinking aggressively.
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

        // If inside a node group with `<rect class="basic label-container" ...>`, expand it if needed.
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
    // Oxmaid emits HTML line breaks and named spaces inside some SVG labels.
    // SVG served as an image uses XML syntax for both.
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

fn normalize_zenuml_svg(
    mut svg: String,
    explicit_bg: Option<&str>,
    themed: Option<&crate::Theme>,
) -> String {
    let border = themed.and_then(|t| t.color("primary")).unwrap_or("#666");
    let box_fill = themed
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#fff");
    let frame_fill = match explicit_bg {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("transparent") {
                "none".to_owned()
            } else {
                crate::theme::color_literal(trimmed).unwrap_or_else(|| "none".to_owned())
            }
        }
        None => "none".to_owned(),
    };

    let outer_rule = ".zenuml .frame-border-outer { fill: #666; }";
    let inner_rule = ".zenuml .frame-border-inner, .zenuml .participant-box { fill: #fff; }";
    let outer_replacement = ".zenuml .frame-border-outer { fill: none; }";
    let inner_replacement = format!(
        ".zenuml .frame-border-inner {{ fill: {frame_fill}; stroke: {border}; stroke-width: 1; }}\n.zenuml .participant-box {{ fill: {box_fill}; }}"
    );

    let replaced_outer = svg.contains(outer_rule);
    if replaced_outer {
        svg = svg.replacen(outer_rule, outer_replacement, 1);
    }
    let replaced_inner = svg.contains(inner_rule);
    if replaced_inner {
        svg = svg.replacen(inner_rule, &inner_replacement, 1);
    }

    let mut extra_css = String::new();
    if !replaced_outer {
        extra_css.push('\n');
        extra_css.push_str(outer_replacement);
    }
    if !replaced_inner {
        extra_css.push('\n');
        extra_css.push_str(&inner_replacement);
    }
    if let Some(t) = themed {
        use std::fmt::Write as _;
        if let Some(ink) = t.color("text") {
            let _ = write!(
                extra_css,
                "\n.zenuml, .zenuml .seq-number {{ color: {ink}; fill: {ink}; }}\n\
                 .zenuml .participant-icon, .zenuml .message-line, .zenuml .return-line {{ stroke: {ink}; }}\n\
                 .zenuml .arrow-head {{ fill: {ink}; stroke: {ink}; }}"
            );
        }
        if let Some(primary) = t.color("primary") {
            let _ = write!(
                extra_css,
                "\n.zenuml .frame-header-line, .zenuml .lifeline, .zenuml .participant-box, \
                 .zenuml .fragment-border, .zenuml .group-outline, .zenuml .occurrence {{ stroke: {primary}; }}"
            );
        }
        if let Some(subtle) = t.color("surface_subtle") {
            let _ = write!(extra_css, "\n.zenuml .occurrence {{ fill: {subtle}; }}");
        }
    }
    if !extra_css.is_empty()
        && let Some(pos) = svg.find("</style>")
    {
        svg.insert_str(pos, &extra_css);
    }
    svg
}

fn diagram_config_mut(diagram: &mut Diagram) -> Option<&mut oxmaid::config::DiagramConfig> {
    Some(match diagram {
        Diagram::Flowchart(d) => &mut d.config,
        Diagram::Sequence(d) => &mut d.config,
        Diagram::ZenUml(d) => &mut d.sequence.config,
        Diagram::Class(d) => &mut d.config,
        Diagram::Wardley(d) => &mut d.config,
        Diagram::Mindmap(d) => &mut d.config,
        Diagram::Agentflow(d) => &mut d.graph.config,
        Diagram::EventModeling(d) => &mut d.config,
        Diagram::Block(d) => &mut d.config,
        Diagram::Railroad(d) => &mut d.config,
        Diagram::GitGraph(d) => &mut d.config,
        Diagram::UseCase(d) => &mut d.config,
        Diagram::Cynefin(d) => &mut d.config,
        Diagram::Architecture(d) => &mut d.config,
        Diagram::Ishikawa(d) => &mut d.config,
        Diagram::C4(d) => &mut d.config,
        Diagram::Treemap(d) => &mut d.config,
        Diagram::Requirement(d) => &mut d.config,
        Diagram::State(d) => &mut d.config,
        Diagram::Er(d) => &mut d.config,
        Diagram::TreeView(d) => &mut d.config,
        Diagram::Sankey(d) => &mut d.config,
        Diagram::Gantt(d) => &mut d.config,
        Diagram::Venn(d) => &mut d.config,
        Diagram::Timeline(d) => &mut d.config,
        Diagram::Journey(d) => &mut d.config,
        Diagram::Kanban(d) => &mut d.config,
        Diagram::XYChart(d) => &mut d.config,
        Diagram::Radar(d) => &mut d.config,
        Diagram::Quadrant(d) => &mut d.config,
        Diagram::Packet(d) => &mut d.config,
        Diagram::Pie(d) => &mut d.config,
        _ => return None,
    })
}

fn empty_map() -> Value {
    Value::Map(BTreeMap::new())
}

fn map_value(value: &mut Value) -> &mut BTreeMap<String, Value> {
    if !matches!(value, Value::Map(_)) {
        *value = empty_map();
    }
    let Value::Map(map) = value else {
        unreachable!()
    };
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_cjk_mermaid_foreign_objects_to_svg_text() {
        let source = "flowchart LR\n  A[\"1. 自動偵察・不要API発掘\"] --> B[\"2. クレデンシャル攻撃\"]\n  A -.->|\"遮断\"| B\n";
        let svg = render_mermaid(source, None).expect("mermaid render succeeds");
        assert!(
            !svg.contains("<foreignObject"),
            "expected <foreignObject> elements to be converted to SVG <text>"
        );
        assert!(svg.contains("<text "));
        assert!(svg.contains("<tspan "));
        assert!(svg.contains("Noto Sans JP"));
    }

    #[test]
    fn avoids_cjk_orphans_and_midword_ascii_splits_in_mermaid() {
        let source = concat!(
            "flowchart LR\n",
            "  A[\"2. 資格情報スプレー\"] --> B[\"3. 脆弱性連鎖・侵入\"]\n",
            "  B --> C[\"2. 分類・ラベル付与\"]\n",
            "  C --> D[\"メモリ安全・CDR・Strict-CSP\"]\n",
        );
        let svg = render_mermaid(source, None).expect("mermaid render succeeds");
        for line in svg.split("<tspan ") {
            if let Some((_, rest)) = line.split_once('>')
                && let Some((txt, _)) = rest.split_once("</tspan>")
            {
                let trimmed = txt.trim();
                if !trimmed.is_empty() {
                    assert!(
                        trimmed.chars().count() > 2,
                        "unexpected orphan tspan {trimmed:?} in svg:\n{svg}"
                    );
                }
            }
        }
        assert!(
            !svg.contains("Stric<") && !svg.contains(">t-CSP"),
            "Strict-CSP must not split mid-word:\n{svg}"
        );
    }
}

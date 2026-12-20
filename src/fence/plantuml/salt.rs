// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lightweight pure-Rust SVG wireframe renderer for PlantUML `@startsalt`.

use std::fmt::Write as _;

use super::{
    PlantumlPalette, escape_xml, estimate_text_width, extract_envelope_body, strip_prefix_ci,
};

const MAX_SALT_DEPTH: usize = 16;
const MAX_SALT_NODES: usize = 256;
const CELL_PAD_X: f32 = 8.0;
const CELL_PAD_Y: f32 = 5.0;
const ROW_MIN_H: f32 = 24.0;
const PANEL_PAD: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BorderStyle {
    None,
    Box,
    Grid,
    VBar,
    HBar,
}

enum SaltNode {
    Panel {
        style: BorderStyle,
        title: Option<String>,
        rows: Vec<Vec<SaltNode>>,
    },
    Button(String),
    Input(String),
    Checkbox {
        checked: bool,
        label: String,
    },
    Radio {
        checked: bool,
        label: String,
    },
    Dropdown(String),
    Separator(char),
    Label(String),
}

pub(super) fn render_salt(source: &str, palette: &PlantumlPalette<'_>) -> Result<String, String> {
    let body = extract_envelope_body(source, "@endsalt");
    let mut title: Option<String> = None;
    let mut lines: Vec<&str> = Vec::new();
    for line in body.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('\'') {
            continue;
        }
        if let Some(rest) = strip_prefix_ci(t, "title ") {
            let clean = rest.trim();
            if !clean.is_empty() {
                title = Some(clean.to_owned());
            }
            continue;
        }
        lines.push(t);
    }
    if lines.is_empty() {
        return Err("salt wireframe is empty".into());
    }

    let mut pos = 0usize;
    let mut budget = MAX_SALT_NODES;
    let root = parse_panel_or_rows(&lines, &mut pos, 0, &mut budget)?;

    let (root_w, root_h) = measure(&root);
    let pad = 12.0f32;
    let title_h = if title.is_some() { 26.0 } else { 0.0 };
    let total_w = (root_w + pad * 2.0).max(80.0);
    let total_h = (root_h + pad * 2.0 + title_h).max(40.0);

    let mut svg = String::with_capacity(2048);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {total_w:.0} {total_h:.0}" width="{total_w:.0}" height="{total_h:.0}" font-family="system-ui, -apple-system, 'Segoe UI', sans-serif" font-size="12">"#
    );
    if let Some(t) = title {
        let _ = write!(
            svg,
            r#"<text x="{:.1}" y="20" text-anchor="middle" font-size="13" font-weight="600" fill="{}">{}</text>"#,
            total_w / 2.0,
            escape_xml(palette.ink),
            escape_xml(&t)
        );
    }
    draw(&mut svg, &root, pad, pad + title_h, root_w, root_h, palette);
    svg.push_str("</svg>");
    Ok(svg)
}

fn parse_panel_or_rows(
    lines: &[&str],
    pos: &mut usize,
    depth: usize,
    budget: &mut usize,
) -> Result<SaltNode, String> {
    if depth > MAX_SALT_DEPTH {
        return Err("salt nesting exceeds maximum depth".into());
    }
    *budget = budget
        .checked_sub(1)
        .ok_or("salt wireframe exceeds maximum node count")?;

    let first = lines.get(*pos).copied().unwrap_or_default();
    if first.starts_with('{') {
        let (style, title) = parse_panel_header(first);
        *pos += 1;
        let rows = parse_rows_until_close(lines, pos, depth + 1, budget)?;
        Ok(SaltNode::Panel { style, title, rows })
    } else {
        let rows = parse_rows_until_close(lines, pos, depth + 1, budget)?;
        Ok(SaltNode::Panel {
            style: BorderStyle::None,
            title: None,
            rows,
        })
    }
}

fn parse_panel_header(line: &str) -> (BorderStyle, Option<String>) {
    let rest = line.strip_prefix('{').unwrap_or(line).trim();
    if let Some(after) = rest.strip_prefix('+') {
        (BorderStyle::Box, parse_optional_title(after))
    } else if let Some(after) = rest.strip_prefix('#') {
        (BorderStyle::Grid, parse_optional_title(after))
    } else if let Some(after) = rest.strip_prefix('!') {
        (BorderStyle::VBar, parse_optional_title(after))
    } else if let Some(after) = rest.strip_prefix('-') {
        (BorderStyle::HBar, parse_optional_title(after))
    } else if let Some(after) = rest.strip_prefix('^') {
        (BorderStyle::Box, parse_optional_title(after))
    } else {
        (BorderStyle::None, parse_optional_title(rest))
    }
}

fn parse_optional_title(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.trim_matches('"').to_owned())
    }
}

fn parse_rows_until_close(
    lines: &[&str],
    pos: &mut usize,
    depth: usize,
    budget: &mut usize,
) -> Result<Vec<Vec<SaltNode>>, String> {
    let mut rows = Vec::new();
    while *pos < lines.len() {
        let line = lines[*pos];
        if line == "}" {
            *pos += 1;
            break;
        }
        if line.starts_with('{') {
            let panel = parse_panel_or_rows(lines, pos, depth, budget)?;
            rows.push(vec![panel]);
            continue;
        }
        *pos += 1;
        if let Some(sep) = separator_char(line) {
            rows.push(vec![SaltNode::Separator(sep)]);
            continue;
        }
        let mut cells = Vec::new();
        for part in line.split('|') {
            *budget = budget
                .checked_sub(1)
                .ok_or("salt wireframe exceeds maximum node count")?;
            cells.push(parse_cell(part.trim()));
        }
        rows.push(cells);
    }
    Ok(rows)
}

fn separator_char(line: &str) -> Option<char> {
    let mut chars = line.chars();
    let first = chars.next()?;
    if matches!(first, '-' | '=' | '.' | '~') && line.len() >= 2 && line.chars().all(|c| c == first)
    {
        Some(first)
    } else {
        None
    }
}

fn parse_cell(raw: &str) -> SaltNode {
    if raw.is_empty() {
        return SaltNode::Label(String::new());
    }
    if let Some(inner) = raw.strip_prefix("[X]").or_else(|| raw.strip_prefix("[x]")) {
        return SaltNode::Checkbox {
            checked: true,
            label: inner.trim().to_owned(),
        };
    }
    if let Some(inner) = raw.strip_prefix("[]").or_else(|| raw.strip_prefix("[ ]")) {
        return SaltNode::Checkbox {
            checked: false,
            label: inner.trim().to_owned(),
        };
    }
    if let Some(inner) = raw.strip_prefix("(X)").or_else(|| raw.strip_prefix("(x)")) {
        return SaltNode::Radio {
            checked: true,
            label: inner.trim().to_owned(),
        };
    }
    if let Some(inner) = raw.strip_prefix("()").or_else(|| raw.strip_prefix("( )")) {
        return SaltNode::Radio {
            checked: false,
            label: inner.trim().to_owned(),
        };
    }
    if let Some(inner) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        return SaltNode::Button(inner.trim().to_owned());
    }
    if let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return SaltNode::Input(inner.to_owned());
    }
    if let Some(inner) = raw.strip_prefix('^').and_then(|s| s.strip_suffix('^')) {
        return SaltNode::Dropdown(inner.trim().to_owned());
    }
    SaltNode::Label(raw.to_owned())
}

fn panel_layout(rows: &[Vec<SaltNode>]) -> (Vec<f32>, Vec<f32>) {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut col_w = vec![0.0f32; cols];
    let mut row_h = vec![ROW_MIN_H; rows.len()];
    for (ri, row) in rows.iter().enumerate() {
        for (ci, cell) in row.iter().enumerate() {
            if matches!(cell, SaltNode::Separator(_)) {
                row_h[ri] = 10.0;
                continue;
            }
            let (cw, ch) = measure(cell);
            col_w[ci] = col_w[ci].max(cw + CELL_PAD_X * 2.0);
            row_h[ri] = row_h[ri].max(ch + CELL_PAD_Y * 2.0);
        }
    }
    (col_w, row_h)
}

fn measure(node: &SaltNode) -> (f32, f32) {
    match node {
        SaltNode::Panel { title, rows, .. } => {
            let (col_w, row_h) = panel_layout(rows);
            let inner_w: f32 = col_w.iter().sum();
            let inner_h: f32 = row_h.iter().sum();
            let title_w = title
                .as_deref()
                .map_or(0.0, |t| estimate_text_width(t, 11.0) + 20.0);
            let title_h = if title.is_some() { 10.0 } else { 0.0 };
            (
                inner_w.max(title_w) + PANEL_PAD * 2.0,
                inner_h + PANEL_PAD * 2.0 + title_h,
            )
        }
        SaltNode::Button(lbl) => (estimate_text_width(lbl, 12.0) + 22.0, 24.0),
        SaltNode::Input(val) => (estimate_text_width(val, 12.0).max(56.0) + 18.0, 24.0),
        SaltNode::Dropdown(val) => (estimate_text_width(val, 12.0).max(48.0) + 32.0, 24.0),
        SaltNode::Checkbox { label, .. } | SaltNode::Radio { label, .. } => {
            (20.0 + estimate_text_width(label, 12.0), 18.0)
        }
        SaltNode::Separator(_) => (24.0, 8.0),
        SaltNode::Label(lbl) => (estimate_text_width(lbl, 12.0), 18.0),
    }
}

fn draw(
    svg: &mut String,
    node: &SaltNode,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    palette: &PlantumlPalette<'_>,
) {
    let ink = escape_xml(palette.ink);
    let border = escape_xml(palette.border);
    let fill = escape_xml(palette.fill);
    let muted = escape_xml(palette.muted_border);

    match node {
        SaltNode::Panel { style, title, rows } => {
            let top_offset = if title.is_some() { 10.0 } else { 0.0 };
            if matches!(style, BorderStyle::Box | BorderStyle::Grid) {
                let _ = write!(
                    svg,
                    r#"<rect x="{x:.1}" y="{:.1}" width="{w:.1}" height="{:.1}" rx="3" fill="none" stroke="{border}" stroke-width="1.2"/>"#,
                    y + top_offset * 0.5,
                    h - top_offset * 0.5
                );
            }
            if let Some(t) = title {
                let _ = write!(
                    svg,
                    r#"<text x="{:.1}" y="{:.1}" font-size="11" font-weight="600" fill="{ink}">{}</text>"#,
                    x + 8.0,
                    y + 9.0,
                    escape_xml(t)
                );
            }
            let (col_w, row_h) = panel_layout(rows);
            let inner_x = x + PANEL_PAD;
            let mut ry = y + PANEL_PAD + top_offset;
            let inner_w = w - PANEL_PAD * 2.0;

            for (ri, row) in rows.iter().enumerate() {
                let rh = row_h[ri];
                if matches!(style, BorderStyle::Grid | BorderStyle::HBar) && ri > 0 {
                    let _ = write!(
                        svg,
                        r#"<line x1="{x:.1}" y1="{ry:.1}" x2="{:.1}" y2="{ry:.1}" stroke="{muted}" stroke-width="0.9"/>"#,
                        x + w
                    );
                }
                let mut rx = inner_x;
                for (ci, cell) in row.iter().enumerate() {
                    let cw = col_w[ci];
                    if matches!(style, BorderStyle::Grid | BorderStyle::VBar) && ci > 0 {
                        let _ = write!(
                            svg,
                            r#"<line x1="{rx:.1}" y1="{:.1}" x2="{rx:.1}" y2="{:.1}" stroke="{muted}" stroke-width="0.9"/>"#,
                            y + top_offset * 0.5,
                            y + h
                        );
                    }
                    if matches!(cell, SaltNode::Separator(_)) {
                        draw(svg, cell, inner_x, ry, inner_w, rh, palette);
                    } else {
                        let (mw, mh) = measure(cell);
                        let cy = ry + (rh - mh) * 0.5;
                        draw(svg, cell, rx + CELL_PAD_X, cy, mw, mh, palette);
                    }
                    rx += cw;
                }
                ry += rh;
            }
        }
        SaltNode::Button(lbl) => {
            let _ = write!(
                svg,
                r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="4" fill="{fill}" stroke="{border}" stroke-width="1.2"/>"#
            );
            let _ = write!(
                svg,
                r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" fill="{ink}">{}</text>"#,
                x + w * 0.5,
                y + h * 0.5 + 4.0,
                escape_xml(lbl)
            );
        }
        SaltNode::Input(val) => {
            let input_fill = if palette.is_dark {
                palette.fill
            } else {
                "#ffffff"
            };
            let _ = write!(
                svg,
                r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="2" fill="{}" stroke="{muted}" stroke-width="1.2"/>"#,
                escape_xml(input_fill)
            );
            let _ = write!(
                svg,
                r#"<text x="{:.1}" y="{:.1}" fill="{ink}">{}</text>"#,
                x + 6.0,
                y + h * 0.5 + 4.0,
                escape_xml(val)
            );
        }
        SaltNode::Dropdown(val) => {
            let _ = write!(
                svg,
                r#"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" rx="2" fill="{fill}" stroke="{border}" stroke-width="1.1"/>"#
            );
            let _ = write!(
                svg,
                r#"<text x="{:.1}" y="{:.1}" fill="{ink}">{}</text>"#,
                x + 6.0,
                y + h * 0.5 + 4.0,
                escape_xml(val)
            );
            let ax = x + w - 12.0;
            let ay = y + h * 0.5 - 2.0;
            let _ = write!(
                svg,
                r#"<path d="M {ax:.1} {ay:.1} L {:.1} {ay:.1} L {:.1} {:.1} Z" fill="{ink}"/>"#,
                ax + 8.0,
                ax + 4.0,
                ay + 5.0
            );
        }
        SaltNode::Checkbox { checked, label } => {
            let _ = write!(
                svg,
                r#"<rect x="{x:.1}" y="{:.1}" width="12" height="12" rx="2" fill="none" stroke="{border}" stroke-width="1.2"/>"#,
                y + 3.0
            );
            if *checked {
                let _ = write!(
                    svg,
                    r#"<path d="M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1}" fill="none" stroke="{border}" stroke-width="1.6"/>"#,
                    x + 2.5,
                    y + 9.0,
                    x + 5.0,
                    y + 12.0,
                    x + 9.5,
                    y + 5.5
                );
            }
            let _ = write!(
                svg,
                r#"<text x="{:.1}" y="{:.1}" fill="{ink}">{}</text>"#,
                x + 18.0,
                y + 13.0,
                escape_xml(label)
            );
        }
        SaltNode::Radio { checked, label } => {
            let cx = x + 6.0;
            let cy = y + 9.0;
            let _ = write!(
                svg,
                r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="6" fill="none" stroke="{border}" stroke-width="1.2"/>"#
            );
            if *checked {
                let _ = write!(
                    svg,
                    r#"<circle cx="{cx:.1}" cy="{cy:.1}" r="3" fill="{border}"/>"#
                );
            }
            let _ = write!(
                svg,
                r#"<text x="{:.1}" y="{:.1}" fill="{ink}">{}</text>"#,
                x + 18.0,
                y + 13.0,
                escape_xml(label)
            );
        }
        SaltNode::Separator(ch) => {
            let sy = y + h * 0.5;
            match ch {
                '=' => {
                    let _ = write!(
                        svg,
                        r#"<line x1="{x:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{muted}" stroke-width="1.2"/><line x1="{x:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{muted}" stroke-width="1.2"/>"#,
                        sy - 1.5,
                        x + w,
                        sy - 1.5,
                        sy + 1.5,
                        x + w,
                        sy + 1.5
                    );
                }
                '.' => {
                    let _ = write!(
                        svg,
                        r#"<line x1="{x:.1}" y1="{sy:.1}" x2="{:.1}" y2="{sy:.1}" stroke="{muted}" stroke-width="1.2" stroke-dasharray="2,3"/>"#,
                        x + w
                    );
                }
                _ => {
                    let _ = write!(
                        svg,
                        r#"<line x1="{x:.1}" y1="{sy:.1}" x2="{:.1}" y2="{sy:.1}" stroke="{muted}" stroke-width="1.2"/>"#,
                        x + w
                    );
                }
            }
        }
        SaltNode::Label(lbl) => {
            if !lbl.is_empty() {
                let _ = write!(
                    svg,
                    r#"<text x="{x:.1}" y="{:.1}" fill="{ink}">{}</text>"#,
                    y + 13.0,
                    escape_xml(lbl)
                );
            }
        }
    }
}

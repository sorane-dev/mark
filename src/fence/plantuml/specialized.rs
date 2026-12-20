// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use math_core::{LatexToMathML, MathCoreConfig, MathDisplay};
use railroad::{
    Choice, Comment, Empty, End, LabeledBox, Node as Track, NonTerminal, Optional, Repeat,
    Sequence, Start, Terminal, VerticalGrid,
};

use super::{PlantumlPalette, escape_xml, estimate_text_width, extract_envelope_body, style};

const MAX_EBNF_DEPTH: usize = 32;
const MAX_EBNF_NODES: usize = 1_024;
const MAX_JSON_DEPTH: usize = 16;
const MAX_JSON_NODES: usize = 256;

// ============================================================================
// @startditaa via charts-rs DiagramLanguage::Svgbob
// ============================================================================

pub(super) fn render_ditaa(
    source: &str,
    theme: Option<&crate::Theme>,
) -> Result<(String, Option<String>), String> {
    let explicit_bg = style::parse_ditaa_background(source);
    let body = extract_envelope_body(source, "@endditaa");
    if body.is_empty() {
        return Err("ditaa diagram is empty".into());
    }
    let svg = crate::chart::render_diagram(charts_rs::DiagramLanguage::Svgbob, body, theme)?;
    Ok((svg, explicit_bg))
}

// ============================================================================
// @startregex via existing grammar::render_regex_svg
// ============================================================================

pub(super) fn render_regex(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    let body = extract_envelope_body(source, "@endregex");
    crate::grammar::render_regex_svg(body, theme)
}

// ============================================================================
// @startmath / @startlatex via math-core
// ============================================================================

const MAX_MATH_DEPTH: usize = 32;
const MAX_MATH_NODES: usize = 1_024;

pub(super) fn render_math(source: &str, palette: &PlantumlPalette<'_>) -> Result<String, String> {
    let body = extract_envelope_body(source, "@end");
    if body.is_empty() {
        return Err("math expression is empty".into());
    }
    let converter = LatexToMathML::new(MathCoreConfig::default(), Vec::new())
        .map_err(|_| "failed to initialize math converter".to_owned())?;
    let mathml = converter
        .convert_with_local_state(body, MathDisplay::Block)
        .map_err(|e| format!("invalid LaTeX math: {e}"))?
        .mathml;
    let doc = super::super::parse_xml(&mathml, 4_096)
        .map_err(|e| format!("invalid generated MathML: {e}"))?;
    let mut budget = MAX_MATH_NODES;
    let ink = escape_xml(palette.ink);
    let mbox = layout_math_node(doc.root_element(), 18.0, &ink, 0, &mut budget)?;
    let pad = 10.0f32;
    let w = (mbox.width + pad * 2.0).max(24.0);
    let h = (mbox.ascent + mbox.descent + pad * 2.0).max(24.0);
    let base_y = pad + mbox.ascent;
    Ok(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.1} {h:.1}" width="{w:.1}" height="{h:.1}" font-family="'STIX Two Math', 'Cambria Math', 'Noto Serif Math', Georgia, serif"><g transform="translate({pad:.1},{base_y:.1})">{}</g></svg>"#,
        mbox.svg
    ))
}

struct MathBox {
    width: f32,
    ascent: f32,
    descent: f32,
    svg: String,
}

impl MathBox {
    fn empty() -> Self {
        Self {
            width: 0.0,
            ascent: 0.0,
            descent: 0.0,
            svg: String::new(),
        }
    }
}

fn layout_math_text(text: &str, font_size: f32, ink: &str, italic: bool, pad_x: f32) -> MathBox {
    let w = estimate_text_width(text, font_size) + pad_x * 2.0;
    let style = if italic {
        r#" font-style="italic""#
    } else {
        ""
    };
    let svg = format!(
        r#"<text x="{pad_x:.1}" y="0" font-size="{font_size:.1}" fill="{ink}"{style}>{}</text>"#,
        escape_xml(text)
    );
    MathBox {
        width: w,
        ascent: font_size * 0.76,
        descent: font_size * 0.24,
        svg,
    }
}

fn layout_math_row(
    nodes: &[roxmltree::Node<'_, '_>],
    font_size: f32,
    ink: &str,
    depth: usize,
    budget: &mut usize,
) -> Result<MathBox, String> {
    let mut x = 0.0f32;
    let mut ascent = 0.0f32;
    let mut descent = 0.0f32;
    let mut svg = String::new();
    for node in nodes {
        let child = layout_math_node(*node, font_size, ink, depth + 1, budget)?;
        if !child.svg.is_empty() {
            let _ = write!(
                svg,
                r#"<g transform="translate({x:.1},0)">{}</g>"#,
                child.svg
            );
        }
        x += child.width;
        ascent = ascent.max(child.ascent);
        descent = descent.max(child.descent);
    }
    Ok(MathBox {
        width: x,
        ascent,
        descent,
        svg,
    })
}

fn layout_math_node(
    node: roxmltree::Node<'_, '_>,
    font_size: f32,
    ink: &str,
    depth: usize,
    budget: &mut usize,
) -> Result<MathBox, String> {
    if depth > MAX_MATH_DEPTH {
        return Err("math expression nesting exceeds maximum depth".into());
    }
    *budget = budget
        .checked_sub(1)
        .ok_or("math expression exceeds maximum node count")?;
    let children: Vec<_> = node
        .children()
        .filter(roxmltree::Node::is_element)
        .collect();
    let tag = node.tag_name().name();
    match tag {
        "mi" => {
            let text = node.text().unwrap_or_default();
            let italic = text.chars().count() == 1 && text.chars().all(char::is_alphabetic);
            Ok(layout_math_text(text, font_size, ink, italic, 0.5))
        }
        "mn" | "mtext" | "ms" => {
            let text = node.text().unwrap_or_default();
            Ok(layout_math_text(text, font_size, ink, false, 0.5))
        }
        "mo" => {
            let text = node.text().unwrap_or_default();
            let pad = if matches!(
                text,
                "=" | "+" | "-" | "−" | "×" | "·" | "<" | ">" | "≤" | "≥"
            ) {
                font_size * 0.22
            } else {
                0.8
            };
            Ok(layout_math_text(text, font_size, ink, false, pad))
        }
        "mspace" => Ok(MathBox {
            width: font_size * 0.35,
            ascent: 0.0,
            descent: 0.0,
            svg: String::new(),
        }),
        "mfrac" if children.len() >= 2 => {
            let sub_fs = (font_size * 0.8).max(8.0);
            let num = layout_math_node(children[0], sub_fs, ink, depth + 1, budget)?;
            let den = layout_math_node(children[1], sub_fs, ink, depth + 1, budget)?;
            let gap = font_size * 0.14;
            let bar_y = -font_size * 0.26;
            let pad_x = 3.0f32;
            let w = num.width.max(den.width) + pad_x * 2.0;
            let num_x = (w - num.width) * 0.5;
            let num_y = bar_y - gap - num.descent;
            let den_x = (w - den.width) * 0.5;
            let den_y = bar_y + gap + den.ascent;
            let mut svg = String::new();
            let _ = write!(
                svg,
                r#"<g transform="translate({num_x:.1},{num_y:.1})">{}</g>"#,
                num.svg
            );
            let _ = write!(
                svg,
                r#"<line x1="1" y1="{bar_y:.1}" x2="{:.1}" y2="{bar_y:.1}" stroke="{ink}" stroke-width="1.2"/>"#,
                w - 1.0
            );
            let _ = write!(
                svg,
                r#"<g transform="translate({den_x:.1},{den_y:.1})">{}</g>"#,
                den.svg
            );
            Ok(MathBox {
                width: w,
                ascent: (-(num_y - num.ascent)).max(font_size * 0.76),
                descent: (den_y + den.descent).max(font_size * 0.24),
                svg,
            })
        }
        "msup" if children.len() >= 2 => {
            let base = layout_math_node(children[0], font_size, ink, depth + 1, budget)?;
            let sup_fs = (font_size * 0.7).max(7.5);
            let sup = layout_math_node(children[1], sup_fs, ink, depth + 1, budget)?;
            let sup_y = -(base.ascent * 0.55);
            let mut svg = base.svg;
            let _ = write!(
                svg,
                r#"<g transform="translate({:.1},{sup_y:.1})">{}</g>"#,
                base.width + 0.5,
                sup.svg
            );
            Ok(MathBox {
                width: base.width + sup.width + 1.0,
                ascent: base.ascent.max(-sup_y + sup.ascent),
                descent: base.descent,
                svg,
            })
        }
        "msub" if children.len() >= 2 => {
            let base = layout_math_node(children[0], font_size, ink, depth + 1, budget)?;
            let sub_fs = (font_size * 0.7).max(7.5);
            let sub = layout_math_node(children[1], sub_fs, ink, depth + 1, budget)?;
            let sub_y = font_size * 0.22;
            let mut svg = base.svg;
            let _ = write!(
                svg,
                r#"<g transform="translate({:.1},{sub_y:.1})">{}</g>"#,
                base.width + 0.5,
                sub.svg
            );
            Ok(MathBox {
                width: base.width + sub.width + 1.0,
                ascent: base.ascent,
                descent: base.descent.max(sub_y + sub.descent),
                svg,
            })
        }
        "msubsup" if children.len() >= 3 => {
            let base = layout_math_node(children[0], font_size, ink, depth + 1, budget)?;
            let script_fs = (font_size * 0.7).max(7.5);
            let sub = layout_math_node(children[1], script_fs, ink, depth + 1, budget)?;
            let sup = layout_math_node(children[2], script_fs, ink, depth + 1, budget)?;
            let sup_y = -(base.ascent * 0.55);
            let sub_y = font_size * 0.24;
            let mut svg = base.svg;
            let sx = base.width + 0.5;
            let _ = write!(
                svg,
                r#"<g transform="translate({sx:.1},{sub_y:.1})">{}</g>"#,
                sub.svg
            );
            let _ = write!(
                svg,
                r#"<g transform="translate({sx:.1},{sup_y:.1})">{}</g>"#,
                sup.svg
            );
            Ok(MathBox {
                width: base.width + sub.width.max(sup.width) + 1.0,
                ascent: base.ascent.max(-sup_y + sup.ascent),
                descent: base.descent.max(sub_y + sub.descent),
                svg,
            })
        }
        "msqrt" => {
            let inner = layout_math_row(&children, font_size, ink, depth, budget)?;
            let hook_w = font_size * 0.58;
            let top_y = -(inner.ascent + font_size * 0.14);
            let bot_y = inner.descent + 1.0;
            let total_w = hook_w + inner.width + 2.0;
            let mut svg = String::new();
            let _ = write!(
                svg,
                r#"<path d="M 1 {:.1} L {:.1} {:.1} L {:.1} {bot_y:.1} L {:.1} {top_y:.1} L {total_w:.1} {top_y:.1}" fill="none" stroke="{ink}" stroke-width="1.2"/>"#,
                -font_size * 0.18,
                hook_w * 0.28,
                -font_size * 0.24,
                hook_w * 0.55,
                hook_w
            );
            let _ = write!(
                svg,
                r#"<g transform="translate({:.1},0)">{}</g>"#,
                hook_w + 1.0,
                inner.svg
            );
            Ok(MathBox {
                width: total_w,
                ascent: -top_y + 1.0,
                descent: bot_y,
                svg,
            })
        }
        "mroot" if children.len() >= 2 => {
            let inner = layout_math_node(children[0], font_size, ink, depth + 1, budget)?;
            let idx_fs = (font_size * 0.55).max(7.0);
            let index = layout_math_node(children[1], idx_fs, ink, depth + 1, budget)?;
            let hook_w = font_size * 0.58;
            let lead = (index.width - hook_w * 0.3).max(0.0);
            let top_y = -(inner.ascent + font_size * 0.14);
            let bot_y = inner.descent + 1.0;
            let total_w = lead + hook_w + inner.width + 2.0;
            let idx_y = -(inner.ascent * 0.52);
            let mut svg = String::new();
            let _ = write!(
                svg,
                r#"<g transform="translate(0,{idx_y:.1})">{}</g>"#,
                index.svg
            );
            let _ = write!(
                svg,
                r#"<path d="M {:.1} {:.1} L {:.1} {:.1} L {:.1} {bot_y:.1} L {:.1} {top_y:.1} L {total_w:.1} {top_y:.1}" fill="none" stroke="{ink}" stroke-width="1.2"/>"#,
                lead + 1.0,
                -font_size * 0.18,
                lead + hook_w * 0.28,
                -font_size * 0.24,
                lead + hook_w * 0.55,
                lead + hook_w
            );
            let _ = write!(
                svg,
                r#"<g transform="translate({:.1},0)">{}</g>"#,
                lead + hook_w + 1.0,
                inner.svg
            );
            Ok(MathBox {
                width: total_w,
                ascent: (-top_y + 1.0).max(-idx_y + index.ascent),
                descent: bot_y,
                svg,
            })
        }
        "mover" if children.len() >= 2 => {
            let base = layout_math_node(children[0], font_size, ink, depth + 1, budget)?;
            let over_fs = (font_size * 0.7).max(7.5);
            let over = layout_math_node(children[1], over_fs, ink, depth + 1, budget)?;
            let w = base.width.max(over.width);
            let bx = (w - base.width) * 0.5;
            let ox = (w - over.width) * 0.5;
            let oy = -(base.ascent + font_size * 0.1 + over.descent);
            let mut svg = String::new();
            let _ = write!(
                svg,
                r#"<g transform="translate({bx:.1},0)">{}</g>"#,
                base.svg
            );
            let _ = write!(
                svg,
                r#"<g transform="translate({ox:.1},{oy:.1})">{}</g>"#,
                over.svg
            );
            Ok(MathBox {
                width: w,
                ascent: -(oy - over.ascent),
                descent: base.descent,
                svg,
            })
        }
        "munder" if children.len() >= 2 => {
            let base = layout_math_node(children[0], font_size, ink, depth + 1, budget)?;
            let under_fs = (font_size * 0.7).max(7.5);
            let under = layout_math_node(children[1], under_fs, ink, depth + 1, budget)?;
            let w = base.width.max(under.width);
            let bx = (w - base.width) * 0.5;
            let ux = (w - under.width) * 0.5;
            let uy = base.descent + font_size * 0.1 + under.ascent;
            let mut svg = String::new();
            let _ = write!(
                svg,
                r#"<g transform="translate({bx:.1},0)">{}</g>"#,
                base.svg
            );
            let _ = write!(
                svg,
                r#"<g transform="translate({ux:.1},{uy:.1})">{}</g>"#,
                under.svg
            );
            Ok(MathBox {
                width: w,
                ascent: base.ascent,
                descent: uy + under.descent,
                svg,
            })
        }
        "munderover" if children.len() >= 3 => {
            let base = layout_math_node(children[0], font_size, ink, depth + 1, budget)?;
            let script_fs = (font_size * 0.7).max(7.5);
            let under = layout_math_node(children[1], script_fs, ink, depth + 1, budget)?;
            let over = layout_math_node(children[2], script_fs, ink, depth + 1, budget)?;
            let w = base.width.max(under.width).max(over.width);
            let bx = (w - base.width) * 0.5;
            let ox = (w - over.width) * 0.5;
            let ux = (w - under.width) * 0.5;
            let oy = -(base.ascent + font_size * 0.1 + over.descent);
            let uy = base.descent + font_size * 0.1 + under.ascent;
            let mut svg = String::new();
            let _ = write!(
                svg,
                r#"<g transform="translate({bx:.1},0)">{}</g>"#,
                base.svg
            );
            let _ = write!(
                svg,
                r#"<g transform="translate({ox:.1},{oy:.1})">{}</g>"#,
                over.svg
            );
            let _ = write!(
                svg,
                r#"<g transform="translate({ux:.1},{uy:.1})">{}</g>"#,
                under.svg
            );
            Ok(MathBox {
                width: w,
                ascent: -(oy - over.ascent),
                descent: uy + under.descent,
                svg,
            })
        }
        "mtable" => {
            let mut rows = Vec::new();
            for row_node in children {
                let cells: Vec<_> = row_node
                    .children()
                    .filter(roxmltree::Node::is_element)
                    .collect();
                let mut laid = Vec::with_capacity(cells.len());
                for cell in cells {
                    laid.push(layout_math_node(cell, font_size, ink, depth + 1, budget)?);
                }
                rows.push(laid);
            }
            let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
            let mut col_w = vec![0.0f32; cols];
            let mut row_asc = vec![0.0f32; rows.len()];
            let mut row_desc = vec![0.0f32; rows.len()];
            for (ri, r) in rows.iter().enumerate() {
                for (ci, c) in r.iter().enumerate() {
                    col_w[ci] = col_w[ci].max(c.width);
                    row_asc[ri] = row_asc[ri].max(c.ascent);
                    row_desc[ri] = row_desc[ri].max(c.descent);
                }
            }
            let col_gap = font_size * 0.6;
            let row_gap = font_size * 0.35;
            let total_w = col_w.iter().sum::<f32>() + col_gap * cols.saturating_sub(1) as f32;
            let total_h = row_asc.iter().sum::<f32>()
                + row_desc.iter().sum::<f32>()
                + row_gap * rows.len().saturating_sub(1) as f32;
            let mut y = -total_h * 0.5;
            let mut svg = String::new();
            for (ri, r) in rows.into_iter().enumerate() {
                y += row_asc[ri];
                let mut x = 0.0f32;
                for (ci, c) in r.into_iter().enumerate() {
                    let cx = x + (col_w[ci] - c.width) * 0.5;
                    let _ = write!(
                        svg,
                        r#"<g transform="translate({cx:.1},{y:.1})">{}</g>"#,
                        c.svg
                    );
                    x += col_w[ci] + col_gap;
                }
                y += row_desc[ri] + row_gap;
            }
            Ok(MathBox {
                width: total_w,
                ascent: total_h * 0.5,
                descent: total_h * 0.5,
                svg,
            })
        }
        "semantics" => match children.first() {
            Some(first) => layout_math_node(*first, font_size, ink, depth + 1, budget),
            None => Ok(MathBox::empty()),
        },
        "annotation" | "annotation-xml" => Ok(MathBox::empty()),
        _ => {
            if children.is_empty() {
                let text = node.text().unwrap_or_default().trim();
                if text.is_empty() {
                    Ok(MathBox::empty())
                } else {
                    Ok(layout_math_text(text, font_size, ink, false, 0.5))
                }
            } else {
                layout_math_row(&children, font_size, ink, depth, budget)
            }
        }
    }
}

// ============================================================================
// @startjson / @startyaml structured key-value table tree SVG
// ============================================================================

pub(super) fn render_json(source: &str, palette: &PlantumlPalette<'_>) -> Result<String, String> {
    let body = strip_json_highlights(extract_envelope_body(source, "@endjson"));
    let value: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("invalid PlantUML JSON: {e}"))?;
    render_value_tree(&value, palette)
}

pub(super) fn render_yaml(source: &str, palette: &PlantumlPalette<'_>) -> Result<String, String> {
    let body = strip_json_highlights(extract_envelope_body(source, "@endyaml"));
    let value: serde_json::Value =
        crate::metadata::parse_yaml(&body).map_err(|e| format!("invalid PlantUML YAML: {e}"))?;
    render_value_tree(&value, palette)
}

fn strip_json_highlights(raw: &str) -> String {
    raw.lines()
        .filter(|l| {
            let t = l.trim_start();
            !t.starts_with("#highlight") && !t.to_ascii_lowercase().starts_with("title ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

struct TreeBox {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rows: Vec<(String, String, bool)>,
    children: Vec<(usize, usize)>, // (row_index, child_box_index)
}

const ROW_H: f32 = 24.0;
const BOX_PAD_X: f32 = 10.0;
const COL_GAP: f32 = 36.0;
const ROW_GAP: f32 = 12.0;

fn render_value_tree(
    root: &serde_json::Value,
    palette: &PlantumlPalette<'_>,
) -> Result<String, String> {
    let mut boxes = Vec::new();
    let mut budget = MAX_JSON_NODES;
    let mut next_y = vec![16.0f32; MAX_JSON_DEPTH + 1];
    let root_idx = build_tree_box(root, 0, &mut next_y, &mut boxes, &mut budget)?;

    let mut max_w = 0.0f32;
    let mut max_h = 0.0f32;
    let mut col_x = [16.0f32; MAX_JSON_DEPTH + 1];
    let mut depth_widths = [0.0f32; MAX_JSON_DEPTH + 1];
    let mut box_depths = vec![0usize; boxes.len()];
    assign_depths(root_idx, 0, &boxes, &mut box_depths);
    for (i, b) in boxes.iter().enumerate() {
        let d = box_depths[i];
        depth_widths[d] = depth_widths[d].max(b.w);
    }
    for d in 1..col_x.len() {
        col_x[d] = col_x[d - 1] + depth_widths[d - 1] + COL_GAP;
    }
    for (i, b) in boxes.iter_mut().enumerate() {
        b.x = col_x[box_depths[i]];
        max_w = max_w.max(b.x + b.w + 16.0);
        max_h = max_h.max(b.y + b.h + 16.0);
    }

    let mut svg = String::with_capacity(2048);
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {max_w:.0} {max_h:.0}" width="{max_w:.0}" height="{max_h:.0}" font-family="system-ui, -apple-system, 'Segoe UI', sans-serif" font-size="12">"#
    );

    // Bezier connector curves between parent rows and child boxes.
    for b in &boxes {
        for &(row_idx, child_idx) in &b.children {
            let child = &boxes[child_idx];
            let x1 = b.x + b.w;
            let y1 = b.y + (row_idx as f32 + 0.5) * ROW_H;
            let x2 = child.x;
            let y2 = child.y + ROW_H * 0.5;
            let cx = (x1 + x2) * 0.5;
            let _ = write!(
                svg,
                r#"<path d="M {x1:.1} {y1:.1} C {cx:.1} {y1:.1}, {cx:.1} {y2:.1}, {x2:.1} {y2:.1}" fill="none" stroke="{}" stroke-width="1.3"/>"#,
                escape_xml(palette.border)
            );
            let _ = write!(
                svg,
                r#"<circle cx="{x1:.1}" cy="{y1:.1}" r="2.2" fill="{}"/>"#,
                escape_xml(palette.border)
            );
        }
    }

    for b in &boxes {
        let _ = write!(
            svg,
            r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="4" fill="{}" stroke="{}" stroke-width="1.2"/>"#,
            b.x,
            b.y,
            b.w,
            b.h,
            escape_xml(palette.fill),
            escape_xml(palette.border)
        );
        let key_w = b
            .rows
            .iter()
            .map(|(k, _, _)| estimate_text_width(k, 12.0))
            .fold(0.0f32, f32::max)
            + BOX_PAD_X * 2.0;
        let has_values = b
            .rows
            .iter()
            .any(|(_, v, is_child)| !v.is_empty() || *is_child);
        if has_values && key_w < b.w - 4.0 {
            let sep_x = b.x + key_w;
            let _ = write!(
                svg,
                r#"<line x1="{sep_x:.1}" y1="{:.1}" x2="{sep_x:.1}" y2="{:.1}" stroke="{}" stroke-width="0.9"/>"#,
                b.y,
                b.y + b.h,
                escape_xml(palette.muted_border)
            );
        }
        for (ri, (k, v, is_child)) in b.rows.iter().enumerate() {
            let ry = b.y + ri as f32 * ROW_H;
            if ri > 0 {
                let _ = write!(
                    svg,
                    r#"<line x1="{:.1}" y1="{ry:.1}" x2="{:.1}" y2="{ry:.1}" stroke="{}" stroke-width="0.8"/>"#,
                    b.x,
                    b.x + b.w,
                    escape_xml(palette.muted_border)
                );
            }
            let _ = write!(
                svg,
                r#"<text x="{:.1}" y="{:.1}" font-weight="600" fill="{}">{}</text>"#,
                b.x + BOX_PAD_X,
                ry + 16.0,
                escape_xml(palette.ink),
                escape_xml(k)
            );
            if !v.is_empty() && !*is_child {
                let _ = write!(
                    svg,
                    r#"<text x="{:.1}" y="{:.1}" fill="{}">{}</text>"#,
                    b.x + key_w + BOX_PAD_X,
                    ry + 16.0,
                    escape_xml(palette.ink),
                    escape_xml(v)
                );
            }
        }
    }

    svg.push_str("</svg>");
    Ok(svg)
}

fn assign_depths(idx: usize, depth: usize, boxes: &[TreeBox], depths: &mut [usize]) {
    depths[idx] = depth;
    for &(_, child) in &boxes[idx].children {
        if depth + 1 < MAX_JSON_DEPTH {
            assign_depths(child, depth + 1, boxes, depths);
        }
    }
}

fn format_scalar(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "null".into(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => s.clone(),
        _ => String::new(),
    }
}

fn build_tree_box(
    val: &serde_json::Value,
    depth: usize,
    next_y: &mut [f32],
    boxes: &mut Vec<TreeBox>,
    budget: &mut usize,
) -> Result<usize, String> {
    if depth >= MAX_JSON_DEPTH {
        return Err("PlantUML JSON/YAML nesting exceeds maximum depth".into());
    }
    *budget = budget
        .checked_sub(1)
        .ok_or("PlantUML JSON/YAML exceeds maximum node count")?;

    let my_idx = boxes.len();
    boxes.push(TreeBox {
        x: 0.0,
        y: next_y[depth],
        w: 60.0,
        h: ROW_H,
        rows: Vec::new(),
        children: Vec::new(),
    });

    let mut rows = Vec::new();
    let mut children = Vec::new();

    match val {
        serde_json::Value::Object(map) => {
            if map.is_empty() {
                rows.push(("{}".to_owned(), String::new(), false));
            } else {
                for (k, v) in map {
                    *budget = budget
                        .checked_sub(1)
                        .ok_or("PlantUML JSON/YAML exceeds maximum node count")?;
                    let row_i = rows.len();
                    if matches!(
                        v,
                        serde_json::Value::Object(_) | serde_json::Value::Array(_)
                    ) {
                        let c_idx = build_tree_box(v, depth + 1, next_y, boxes, budget)?;
                        children.push((row_i, c_idx));
                        rows.push((k.clone(), String::new(), true));
                    } else {
                        rows.push((k.clone(), format_scalar(v), false));
                    }
                }
            }
        }
        serde_json::Value::Array(arr) => {
            if arr.is_empty() {
                rows.push(("[]".to_owned(), String::new(), false));
            } else {
                for (i, v) in arr.iter().enumerate() {
                    *budget = budget
                        .checked_sub(1)
                        .ok_or("PlantUML JSON/YAML exceeds maximum node count")?;
                    let row_i = rows.len();
                    if matches!(
                        v,
                        serde_json::Value::Object(_) | serde_json::Value::Array(_)
                    ) {
                        let c_idx = build_tree_box(v, depth + 1, next_y, boxes, budget)?;
                        children.push((row_i, c_idx));
                        rows.push((format!("[{i}]"), String::new(), true));
                    } else {
                        rows.push((format_scalar(v), String::new(), false));
                    }
                }
            }
        }
        scalar => {
            rows.push((format_scalar(scalar), String::new(), false));
        }
    }

    let key_w = rows
        .iter()
        .map(|(k, _, _)| estimate_text_width(k, 12.0))
        .fold(28.0f32, f32::max)
        + BOX_PAD_X * 2.0;
    let val_w = rows
        .iter()
        .map(|(_, v, is_child)| {
            if *is_child {
                16.0
            } else if v.is_empty() {
                0.0
            } else {
                estimate_text_width(v, 12.0) + BOX_PAD_X * 2.0
            }
        })
        .fold(0.0f32, f32::max);
    let h = rows.len() as f32 * ROW_H;
    let y = next_y[depth];
    next_y[depth] = y + h + ROW_GAP;

    let b = &mut boxes[my_idx];
    b.y = y;
    b.w = (key_w + val_w).max(60.0);
    b.h = h;
    b.rows = rows;
    b.children = children;
    Ok(my_idx)
}

// ============================================================================
// @startebnf via lightweight EBNF parser + railroad
// ============================================================================

pub(super) fn render_ebnf(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    let body = extract_envelope_body(source, "@endebnf");
    let stripped = strip_ebnf_comments(body);
    let mut rules: Vec<(String, String)> = Vec::new();
    let mut buf = String::new();
    let mut in_quote: Option<char> = None;
    for ch in stripped.chars() {
        if let Some(q) = in_quote {
            buf.push(ch);
            if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                in_quote = Some(ch);
                buf.push(ch);
            }
            ';' => {
                push_ebnf_rule(&buf, &mut rules);
                buf.clear();
            }
            _ => buf.push(ch),
        }
    }
    push_ebnf_rule(&buf, &mut rules);

    if rules.is_empty() {
        return Err("EBNF diagram has no rules".into());
    }

    let mut budget = MAX_EBNF_NODES;
    let mut diagrams = Vec::with_capacity(rules.len());
    for (name, rhs) in rules {
        let mut p = EbnfParser::new(&rhs, &mut budget);
        let node = p.parse_alt(0)?;
        let line = Sequence::<Box<dyn Track>>::new(vec![Box::new(Start), node, Box::new(End)]);
        diagrams.push(LabeledBox::new(line, Comment::new(name)));
    }
    crate::grammar::finalize_railroad_svg(
        VerticalGrid::new(diagrams),
        "EBNF railroad diagram exceeds maximum dimensions",
        theme,
    )
}

fn push_ebnf_rule(raw: &str, rules: &mut Vec<(String, String)>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.to_ascii_lowercase().starts_with("title ") {
        return;
    }
    if let Some((lhs, rhs)) = trimmed.split_once('=') {
        let name = lhs.trim();
        let expr = rhs.trim();
        if !name.is_empty() && !expr.is_empty() {
            rules.push((name.to_owned(), expr.to_owned()));
        }
    }
}

fn strip_ebnf_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    let mut depth = 0usize;
    while i < chars.len() {
        if chars[i] == '(' && i + 1 < chars.len() && chars[i + 1] == '*' {
            depth += 1;
            i += 2;
        } else if depth > 0 && chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == ')' {
            depth -= 1;
            i += 2;
        } else if depth == 0 {
            out.push(chars[i]);
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}

struct EbnfParser<'a> {
    chars: Vec<char>,
    pos: usize,
    budget: &'a mut usize,
}

impl<'a> EbnfParser<'a> {
    fn new(input: &str, budget: &'a mut usize) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
            budget,
        }
    }

    fn take_budget(&mut self) -> Result<(), String> {
        *self.budget = self
            .budget
            .checked_sub(1)
            .ok_or("EBNF diagram exceeds 1024 grammar nodes")?;
        Ok(())
    }

    fn skip_ws(&mut self) {
        while self.pos < self.chars.len()
            && (self.chars[self.pos].is_whitespace() || self.chars[self.pos] == ',')
        {
            self.pos += 1;
        }
    }

    fn parse_alt(&mut self, depth: usize) -> Result<Box<dyn Track>, String> {
        if depth > MAX_EBNF_DEPTH {
            return Err("EBNF nesting exceeds maximum depth".into());
        }
        let mut alts = vec![self.parse_seq(depth)?];
        loop {
            self.skip_ws();
            if self.pos < self.chars.len() && self.chars[self.pos] == '|' {
                self.pos += 1;
                alts.push(self.parse_seq(depth)?);
            } else {
                break;
            }
        }
        self.take_budget()?;
        if alts.len() == 1 {
            Ok(alts.pop().unwrap())
        } else {
            Ok(Box::new(Choice::new(alts)))
        }
    }

    fn parse_seq(&mut self, depth: usize) -> Result<Box<dyn Track>, String> {
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.pos >= self.chars.len() || matches!(self.chars[self.pos], '|' | ')' | ']' | '}')
            {
                break;
            }
            items.push(self.parse_atom(depth)?);
        }
        self.take_budget()?;
        match items.len() {
            0 => Ok(Box::new(Empty)),
            1 => Ok(items.pop().unwrap()),
            _ => Ok(Box::new(Sequence::new(items))),
        }
    }

    fn parse_atom(&mut self, depth: usize) -> Result<Box<dyn Track>, String> {
        self.skip_ws();
        let ch = self.chars[self.pos];
        self.take_budget()?;
        match ch {
            '(' => {
                self.pos += 1;
                let inner = self.parse_alt(depth + 1)?;
                self.skip_ws();
                if self.pos < self.chars.len() && self.chars[self.pos] == ')' {
                    self.pos += 1;
                }
                Ok(inner)
            }
            '[' => {
                self.pos += 1;
                let inner = self.parse_alt(depth + 1)?;
                self.skip_ws();
                if self.pos < self.chars.len() && self.chars[self.pos] == ']' {
                    self.pos += 1;
                }
                Ok(Box::new(Optional::new(inner)))
            }
            '{' => {
                self.pos += 1;
                let inner = self.parse_alt(depth + 1)?;
                self.skip_ws();
                if self.pos < self.chars.len() && self.chars[self.pos] == '}' {
                    self.pos += 1;
                }
                Ok(Box::new(Optional::new(Repeat::new(
                    inner,
                    Comment::new("0+".to_owned()),
                ))))
            }
            '"' | '\'' => {
                let quote = ch;
                self.pos += 1;
                let mut lit = String::new();
                while self.pos < self.chars.len() && self.chars[self.pos] != quote {
                    lit.push(self.chars[self.pos]);
                    self.pos += 1;
                }
                if self.pos < self.chars.len() {
                    self.pos += 1;
                }
                Ok(Box::new(Terminal::new(lit)))
            }
            '?' => {
                self.pos += 1;
                let mut special = String::new();
                while self.pos < self.chars.len() && self.chars[self.pos] != '?' {
                    special.push(self.chars[self.pos]);
                    self.pos += 1;
                }
                if self.pos < self.chars.len() {
                    self.pos += 1;
                }
                Ok(Box::new(Comment::new(special.trim().to_owned())))
            }
            _ => {
                let mut ident = String::new();
                while self.pos < self.chars.len()
                    && !self.chars[self.pos].is_whitespace()
                    && !matches!(
                        self.chars[self.pos],
                        '|' | ',' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | ';'
                    )
                {
                    ident.push(self.chars[self.pos]);
                    self.pos += 1;
                }
                Ok(Box::new(NonTerminal::new(ident)))
            }
        }
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::Deserialize;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::{fence::nonempty_attr, inline::escape};

#[derive(Deserialize)]
struct Canvas {
    #[serde(default)]
    nodes: Vec<Node>,
    #[serde(default)]
    edges: Vec<Edge>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    color: Option<String>,
    #[serde(flatten)]
    content: Content,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Content {
    Text {
        text: String,
    },
    File {
        file: String,
        subpath: Option<String>,
    },
    Link {
        url: String,
    },
    Group {
        label: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Edge {
    id: String,
    from_node: String,
    to_node: String,
    from_side: Option<Side>,
    to_side: Option<Side>,
    from_end: Option<End>,
    to_end: Option<End>,
    color: Option<String>,
    label: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum End {
    None,
    Arrow,
}

pub(crate) fn render(source: &str, attrs: &str) -> Result<String, String> {
    let canvas: Canvas = serde_json::from_str(source).map_err(|error| error.to_string())?;
    if canvas.nodes.is_empty() || canvas.nodes.len() > 256 || canvas.edges.len() > 512 {
        return Err("expected 1–256 Canvas nodes and at most 512 edges".into());
    }
    let mut nodes = HashMap::new();
    let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for node in &canvas.nodes {
        if node.id.is_empty() || nodes.insert(node.id.as_str(), node).is_some() {
            return Err("Canvas node IDs must be unique and nonempty".into());
        }
        if node.x.unsigned_abs() > 1_000_000
            || node.y.unsigned_abs() > 1_000_000
            || !(1..=20_000).contains(&node.width)
            || !(1..=20_000).contains(&node.height)
        {
            return Err("Canvas node position or size is out of range".into());
        }
        left = left.min(node.x);
        top = top.min(node.y);
        right = right.max(node.x + node.width as i32);
        bottom = bottom.max(node.y + node.height as i32);
    }
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "JSON Canvas".into());
    let width = right - left + 96;
    let height = bottom - top + 96;
    let scale = 1.0_f64
        .min(960.0 / f64::from(width))
        .min(1600.0 / f64::from(height));
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{:.2}" height="{:.2}" viewBox="{} {} {width} {height}" role="img"><title>{}</title>"#,
        f64::from(width) * scale,
        f64::from(height) * scale,
        left - 48,
        top - 48,
        escape(&title)
    );
    svg.push_str(r##"<defs><marker id="arrow" viewBox="0 0 10 10" markerWidth="6" markerHeight="6" refX="9" refY="5" orient="auto-start-reverse"><path d="M0 0L10 5L0 10" fill="#46596d"/></marker></defs>"##);
    // JSON Canvas explicitly stores node stacking order in the array; draw edges above nodes/groups.
    for (index, node) in canvas.nodes.iter().enumerate() {
        node.render(&mut svg, index)?;
    }
    let mut edges = HashSet::new();
    for edge in &canvas.edges {
        if edge.id.is_empty() || !edges.insert(edge.id.as_str()) {
            return Err("Canvas edge IDs must be unique and nonempty".into());
        }
        let from = nodes
            .get(edge.from_node.as_str())
            .ok_or("edge references a missing source node")?;
        let to = nodes
            .get(edge.to_node.as_str())
            .ok_or("edge references a missing destination node")?;
        render_edge(&mut svg, edge, from, to)?;
    }
    svg.push_str("</svg>");
    Ok(svg)
}

impl Node {
    fn center(&self) -> (f64, f64) {
        (
            f64::from(self.x) + f64::from(self.width) / 2.0,
            f64::from(self.y) + f64::from(self.height) / 2.0,
        )
    }

    fn anchor(&self, side: Side) -> ((f64, f64), (f64, f64)) {
        let (x, y) = self.center();
        let (x0, y0) = (f64::from(self.x), f64::from(self.y));
        let (w, h) = (f64::from(self.width), f64::from(self.height));
        match side {
            Side::Top => ((x, y0), (0.0, -1.0)),
            Side::Right => ((x0 + w, y), (1.0, 0.0)),
            Side::Bottom => ((x, y0 + h), (0.0, 1.0)),
            Side::Left => ((x0, y), (-1.0, 0.0)),
        }
    }

    fn render(&self, svg: &mut String, index: usize) -> Result<(), String> {
        let group = matches!(self.content, Content::Group { .. });
        let color = color(self.color.as_deref(), "#64748b")?;
        let (x, y, width, height) = (self.x, self.y, self.width, self.height);
        let (fill, opacity) = if group {
            (color, "0.10")
        } else {
            ("#fff", "1")
        };
        let (kind, body) = match &self.content {
            Content::Text { text } => ("text", plain_markdown(text)),
            Content::File { file, subpath } => (
                "file",
                format!("{file}{}", subpath.as_deref().unwrap_or_default()),
            ),
            Content::Link { url } => ("link", url.clone()),
            Content::Group { label } => ("group", label.clone().unwrap_or_default()),
        };
        write!(svg, r#"<g class="canvas-{kind}"><rect x="{x}" y="{y}" width="{width}" height="{height}" rx="5" fill="{fill}" fill-opacity="{opacity}" stroke="{color}" stroke-width="2"/><clipPath id="node-{index}"><rect x="{x}" y="{y}" width="{width}" height="{height}"/></clipPath>"#).unwrap();
        if !body.trim().is_empty() && width >= 28 && height >= 24 {
            write!(svg, r##"<text x="{}" y="{}" clip-path="url(#node-{index})" fill="#182435" font-family="sans-serif" font-size="14">"##, x + 10, y + 18).unwrap();
            let rows = ((height - 6) / 18) as usize;
            let columns = ((width - 20) / 8) as usize;
            for (line_index, line) in wrap(&body, columns, rows).iter().enumerate() {
                let dy = if line_index == 0 { 0 } else { 18 };
                write!(
                    svg,
                    r#"<tspan x="{}" dy="{dy}">{}</tspan>"#,
                    x + 10,
                    escape(line)
                )
                .unwrap();
            }
            svg.push_str("</text>");
        }
        svg.push_str("</g>");
        Ok(())
    }
}

fn facing(from: &Node, to: &Node) -> Side {
    let (x0, y0) = from.center();
    let (x1, y1) = to.center();
    if (x1 - x0).abs() >= (y1 - y0).abs() {
        if x1 >= x0 { Side::Right } else { Side::Left }
    } else if y1 >= y0 {
        Side::Bottom
    } else {
        Side::Top
    }
}

fn render_edge(svg: &mut String, edge: &Edge, from: &Node, to: &Node) -> Result<(), String> {
    let same = from.id == to.id;
    let start_side = edge.from_side.unwrap_or_else(|| facing(from, to));
    let end_side = edge
        .to_side
        .unwrap_or_else(|| if same { Side::Top } else { facing(to, from) });
    let ((x0, y0), (dx0, dy0)) = from.anchor(start_side);
    let ((x1, y1), (dx1, dy1)) = to.anchor(end_side);
    let handle = 32.0;
    let (cx0, cy0) = (x0 + handle * dx0, y0 + handle * dy0);
    let (cx1, cy1) = (x1 + handle * dx1, y1 + handle * dy1);
    let start_marker = if edge.from_end.as_ref() == Some(&End::Arrow) {
        " marker-start=\"url(#arrow)\""
    } else {
        ""
    };
    let end_marker = if edge.to_end.as_ref() == Some(&End::None) {
        ""
    } else {
        " marker-end=\"url(#arrow)\""
    };
    let color = color(edge.color.as_deref(), "#46596d")?;
    write!(svg, r#"<path class="canvas-edge" d="M{x0:.1} {y0:.1} C{cx0:.1} {cy0:.1} {cx1:.1} {cy1:.1} {x1:.1} {y1:.1}" fill="none" stroke="{color}" stroke-width="2"{start_marker}{end_marker}/>"#).unwrap();
    if let Some(label) = &edge.label {
        let x = (x0 + 3.0 * cx0 + 3.0 * cx1 + x1) / 8.0;
        let y = (y0 + 3.0 * cy0 + 3.0 * cy1 + y1) / 8.0;
        write!(svg, r##"<text x="{x:.1}" y="{y:.1}" text-anchor="middle" font-family="sans-serif" font-size="13" fill="#182435" stroke="#fff" stroke-width="3" paint-order="stroke">{}</text>"##, escape(label)).unwrap();
    }
    Ok(())
}

fn color<'a>(value: Option<&'a str>, fallback: &'a str) -> Result<&'a str, String> {
    Ok(match value {
        None => fallback,
        Some("1") => "#b94149",
        Some("2") => "#af5220",
        Some("3") => "#9a6a06",
        Some("4") => "#2a7852",
        Some("5") => "#097687",
        Some("6") => "#7358a8",
        Some(color)
            if color.strip_prefix('#').is_some_and(|hex| {
                matches!(hex.len(), 3 | 6) && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            }) =>
        {
            color
        }
        Some(_) => return Err("invalid Canvas color".into()),
    })
}

fn plain_markdown(markdown: &str) -> String {
    let mut text = String::new();
    for event in Parser::new(markdown) {
        match event {
            Event::Text(value)
            | Event::Code(value)
            | Event::Html(value)
            | Event::InlineHtml(value) => text.push_str(&value),
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item) => text.push('\n'),
            Event::Start(Tag::Item) => text.push_str("• "),
            _ => {}
        }
    }
    text.trim_end().to_owned()
}

fn wrap(text: &str, columns: usize, rows: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        let mut width = 0;
        for character in paragraph.chars() {
            let next = character.width().unwrap_or(0);
            if !line.is_empty() && width + next > columns {
                lines.push(std::mem::take(&mut line));
                width = 0;
            }
            line.push(character);
            width += next;
        }
        lines.push(line);
    }
    if lines.len() > rows {
        lines.truncate(rows);
        if let Some(last) = lines.last_mut() {
            if last.width() >= columns {
                last.pop();
            }
            last.push('…');
        }
    }
    lines
}

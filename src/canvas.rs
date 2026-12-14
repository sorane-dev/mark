// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use serde::Deserialize;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::{
    disclosure::{
        self, Cell, Entry, RenderConfig, Section, append_source_disclosure, parse_include_source,
        render_source_only, render_tree,
    },
    fence::{DiagramImage, attribute, nonempty_attr, render_image, table},
    inline::escape,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum CanvasLayout {
    Svg,
    Tree,
    Table,
    Source,
}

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

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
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

fn parse_canvas_layout(attrs: &str) -> Result<CanvasLayout, String> {
    match attribute(attrs, "layout").as_deref() {
        None | Some("svg") => Ok(CanvasLayout::Svg),
        Some("tree") => Ok(CanvasLayout::Tree),
        Some("table") => Ok(CanvasLayout::Table),
        Some("source") => Ok(CanvasLayout::Source),
        Some(_) => Err("expected layout=svg, tree, table, or source".into()),
    }
}

pub(crate) fn render(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    render_inner(source, attrs, theme, false)
}

pub(crate) fn render_svg_only(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<Option<String>, String> {
    if parse_canvas_layout(attrs)? != CanvasLayout::Svg {
        return Ok(None);
    }
    render_inner(source, attrs, theme, true).map(Some)
}

fn render_inner(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
    svg_only: bool,
) -> Result<String, String> {
    let layout = parse_canvas_layout(attrs)?;
    let include_source = parse_include_source(attrs)?;
    let canvas: Canvas = serde_json::from_str(source).map_err(|error| error.to_string())?;
    if canvas.nodes.is_empty() || canvas.nodes.len() > 256 || canvas.edges.len() > 512 {
        return Err("expected 1–256 Canvas nodes and at most 512 edges".into());
    }
    let mut nodes = HashMap::new();
    let mut left = i32::MAX;
    let mut top = i32::MAX;
    let mut right = i32::MIN;
    let mut bottom = i32::MIN;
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

    let edge_fallback = theme.and_then(|t| t.color("primary")).unwrap_or("#46596d");
    let border_fallback = theme.and_then(|t| t.color("primary")).unwrap_or("#64748b");
    let card_fill = theme
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#fff");
    let ink = theme.and_then(|t| t.color("text")).unwrap_or("#182435");

    let mut edge_ids = HashSet::new();
    let mut marker_colors = vec![edge_fallback];
    let mut prepared_edges = Vec::with_capacity(canvas.edges.len());
    for edge in &canvas.edges {
        if edge.id.is_empty() || !edge_ids.insert(edge.id.as_str()) {
            return Err("Canvas edge IDs must be unique and nonempty".into());
        }
        let from = nodes
            .get(edge.from_node.as_str())
            .ok_or("edge references a missing source node")?;
        let to = nodes
            .get(edge.to_node.as_str())
            .ok_or("edge references a missing destination node")?;
        let stroke = color(edge.color.as_deref(), edge_fallback)?;
        let marker_id = if stroke == edge_fallback {
            "arrow".to_owned()
        } else {
            let pos = marker_colors[1..]
                .iter()
                .position(|&existing| existing == stroke)
                .map(|idx| idx + 1)
                .unwrap_or_else(|| {
                    marker_colors.push(stroke);
                    marker_colors.len() - 1
                });
            format!("arrow-{pos}")
        };
        let same = from.id == to.id;
        let start_side = edge.from_side.unwrap_or_else(|| facing(from, to));
        let end_side = edge
            .to_side
            .unwrap_or_else(|| if same { Side::Top } else { facing(to, from) });
        let ((mut x0, mut y0), (dx0, dy0)) = from.anchor(start_side);
        let ((mut x1, mut y1), (dx1, dy1)) = to.anchor(end_side);
        let handle = if same {
            if start_side == end_side { 56.0 } else { 48.0 }
        } else {
            32.0
        };
        let (mut cx0, mut cy0) = (x0 + handle * dx0, y0 + handle * dy0);
        let (mut cx1, mut cy1) = (x1 + handle * dx1, y1 + handle * dy1);
        if same && start_side == end_side {
            let (tx, ty, side_len) = if dx0 == 0.0 {
                (1.0, 0.0, f64::from(from.width))
            } else {
                (0.0, 1.0, f64::from(from.height))
            };
            let offset = (side_len * 0.2).min(14.0);
            x0 -= offset * tx;
            y0 -= offset * ty;
            x1 += offset * tx;
            y1 += offset * ty;
            cx0 = x0 + handle * dx0 - 36.0 * tx;
            cy0 = y0 + handle * dy0 - 36.0 * ty;
            cx1 = x1 + handle * dx1 + 36.0 * tx;
            cy1 = y1 + handle * dy1 + 36.0 * ty;
        }
        let mx = (x0 + 3.0 * cx0 + 3.0 * cx1 + x1) / 8.0;
        let my = (y0 + 3.0 * cy0 + 3.0 * cy1 + y1) / 8.0;

        left = left.min(mx.floor() as i32);
        top = top.min(my.floor() as i32);
        right = right.max(mx.ceil() as i32);
        bottom = bottom.max(my.ceil() as i32);
        if same {
            for (px, py) in [(cx0, cy0), (cx1, cy1)] {
                left = left.min(px.floor() as i32);
                top = top.min(py.floor() as i32);
                right = right.max(px.ceil() as i32);
                bottom = bottom.max(py.ceil() as i32);
            }
        }
        if let Some(label) = edge.label.as_deref() {
            let half_w = label.width() as f64 * 7.5 / 2.0;
            left = left.min((mx - half_w).floor() as i32);
            right = right.max((mx + half_w).ceil() as i32);
            top = top.min((my - 14.0).floor() as i32);
            bottom = bottom.max((my + 6.0).ceil() as i32);
        }

        prepared_edges.push(PreparedEdge {
            x0,
            y0,
            cx0,
            cy0,
            cx1,
            cy1,
            x1,
            y1,
            mx,
            my,
            color: stroke,
            marker_id,
            from_arrow: edge.from_end.as_ref() == Some(&End::Arrow),
            to_arrow: edge.to_end.as_ref() != Some(&End::None),
            label: edge.label.as_deref(),
        });
    }

    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "JSON Canvas".into());
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "json",
        source_label: disclosure::source_label_for_lang("jsoncanvas"),
        include_source,
    };

    for node in &canvas.nodes {
        color(node.color.as_deref(), border_fallback)?;
    }

    if layout == CanvasLayout::Source {
        return Ok(render_source_only(&config));
    }

    if matches!(layout, CanvasLayout::Tree | CanvasLayout::Table) {
        return render_structured(&config, &canvas, &nodes, layout, include_source);
    }

    let width = right - left + 96;
    let height = bottom - top + 96;
    let scale = 1.0_f64
        .min(960.0 / f64::from(width))
        .min(1600.0 / f64::from(height));
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{:.2}" height="{:.2}" viewBox="{} {} {width} {height}" role="img"><title>{}</title><defs>"#,
        f64::from(width) * scale,
        f64::from(height) * scale,
        left - 48,
        top - 48,
        escape(&title)
    );
    write!(
        svg,
        r#"<marker id="arrow" viewBox="0 0 10 10" markerWidth="6" markerHeight="6" refX="9" refY="5" orient="auto-start-reverse"><path d="M0 0L10 5L0 10" fill="{edge_fallback}"/></marker>"#
    )
    .unwrap();
    for (idx, fill) in marker_colors.iter().enumerate().skip(1) {
        write!(
            svg,
            r#"<marker id="arrow-{idx}" viewBox="0 0 10 10" markerWidth="6" markerHeight="6" refX="9" refY="5" orient="auto-start-reverse"><path d="M0 0L10 5L0 10" fill="{fill}"/></marker>"#
        )
        .unwrap();
    }
    svg.push_str("</defs>");
    // JSON Canvas explicitly stores node stacking order in the array; draw edges above nodes/groups.
    for (index, node) in canvas.nodes.iter().enumerate() {
        node.render(&mut svg, index, border_fallback, card_fill, ink)?;
    }
    for edge in &prepared_edges {
        render_prepared_edge(&mut svg, edge, ink, card_fill);
    }
    svg.push_str("</svg>");
    if svg_only {
        return Ok(svg);
    }
    let mut html = render_image(source, "jsoncanvas", attrs, DiagramImage::Svg(svg))?;
    if include_source {
        append_source_disclosure(&mut html, &config);
    }
    Ok(html)
}

fn render_structured(
    config: &RenderConfig<'_>,
    canvas: &Canvas,
    nodes: &HashMap<&str, &Node>,
    layout: CanvasLayout,
    include_source: bool,
) -> Result<String, String> {
    let cols = |list: &[&str]| list.iter().map(|&s| s.to_owned()).collect();
    let node_entries: Vec<Entry> = canvas
        .nodes
        .iter()
        .map(|node| {
            let (kind, content) = match &node.content {
                Content::Text { text } => ("text", plain_markdown(text)),
                Content::File { file, subpath } => (
                    "file",
                    format!("{file}{}", subpath.as_deref().unwrap_or_default()),
                ),
                Content::Link { url } => ("link", url.clone()),
                Content::Group { label } => ("group", label.clone().unwrap_or_default()),
            };
            let pos = format!("{}, {} ({}×{})", node.x, node.y, node.width, node.height);
            Entry {
                name: node.id.clone(),
                cells: [
                    kind.to_owned(),
                    content,
                    pos,
                    node.color.clone().unwrap_or_default(),
                ]
                .into_iter()
                .map(Cell::Text)
                .collect(),
            }
        })
        .collect();

    let node_label = |id: &str| {
        nodes.get(id).map_or_else(
            || id.to_owned(),
            |node| match &node.content {
                Content::Group { label: Some(l) } if !l.trim().is_empty() => format!("{l} ({id})"),
                Content::File { file, .. } if !file.trim().is_empty() => format!("{file} ({id})"),
                _ => id.to_owned(),
            },
        )
    };
    let edge_entries: Vec<Entry> = canvas
        .edges
        .iter()
        .map(|edge| Entry {
            name: node_label(&edge.from_node),
            cells: [
                node_label(&edge.to_node),
                edge.label.clone().unwrap_or_default(),
                edge.color.clone().unwrap_or_default(),
            ]
            .into_iter()
            .map(Cell::Text)
            .collect(),
        })
        .collect();

    let mut sections = vec![Section {
        title: "Nodes".into(),
        columns: cols(&["ID", "Type", "Content", "Position", "Color"]),
        entries: node_entries,
    }];
    if !edge_entries.is_empty() {
        sections.push(Section {
            title: "Edges".into(),
            columns: cols(&["From", "To", "Label", "Color"]),
            entries: edge_entries,
        });
    }

    if layout == CanvasLayout::Table {
        let mut html = String::new();
        for section in &sections {
            let col_refs: Vec<&str> = section.columns.iter().map(String::as_str).collect();
            let rows = section.entries.iter().map(|entry| {
                std::iter::once(entry.name.clone())
                    .chain(entry.cells.iter().map(Cell::table_text))
                    .collect()
            });
            let caption = format!("{} · {}", config.title, section.title);
            html.push_str(&table(&caption, &col_refs, rows));
        }
        if include_source {
            append_source_disclosure(&mut html, config);
        }
        return Ok(html);
    }

    let node_count = canvas.nodes.len().to_string();
    let edge_count = canvas.edges.len().to_string();
    Ok(render_tree(
        config,
        &[("Nodes", &node_count), ("Edges", &edge_count)],
        &sections,
    ))
}

struct PreparedEdge<'a> {
    x0: f64,
    y0: f64,
    cx0: f64,
    cy0: f64,
    cx1: f64,
    cy1: f64,
    x1: f64,
    y1: f64,
    mx: f64,
    my: f64,
    color: &'a str,
    marker_id: String,
    from_arrow: bool,
    to_arrow: bool,
    label: Option<&'a str>,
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

    fn render(
        &self,
        svg: &mut String,
        index: usize,
        border_fallback: &str,
        card_fill: &str,
        ink: &str,
    ) -> Result<(), String> {
        let group = matches!(self.content, Content::Group { .. });
        let color = color(self.color.as_deref(), border_fallback)?;
        let (x, y, width, height) = (self.x, self.y, self.width, self.height);
        let (fill, opacity) = if group {
            (color, "0.10")
        } else {
            (card_fill, "1")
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
            write!(svg, r##"<text x="{}" y="{}" clip-path="url(#node-{index})" fill="{ink}" font-family="sans-serif" font-size="14">"##, x + 10, y + 18).unwrap();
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

fn render_prepared_edge(svg: &mut String, edge: &PreparedEdge<'_>, ink: &str, halo: &str) {
    let start_marker = if edge.from_arrow {
        format!(" marker-start=\"url(#{})\"", edge.marker_id)
    } else {
        String::new()
    };
    let end_marker = if edge.to_arrow {
        format!(" marker-end=\"url(#{})\"", edge.marker_id)
    } else {
        String::new()
    };
    write!(
        svg,
        r#"<path class="canvas-edge" d="M{:.1} {:.1} C{:.1} {:.1} {:.1} {:.1} {:.1} {:.1}" fill="none" stroke="{}" stroke-width="2"{start_marker}{end_marker}/>"#,
        edge.x0, edge.y0, edge.cx0, edge.cy0, edge.cx1, edge.cy1, edge.x1, edge.y1, edge.color
    )
    .unwrap();
    if let Some(label) = edge.label {
        write!(
            svg,
            r##"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-family="sans-serif" font-size="13" fill="{ink}" stroke="{halo}" stroke-width="3" paint-order="stroke">{}</text>"##,
            edge.mx,
            edge.my,
            escape(label)
        )
        .unwrap();
    }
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

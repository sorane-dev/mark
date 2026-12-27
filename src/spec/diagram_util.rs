// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared layout parsing, SVG theme palette, arrow/edge drawing, and HTML figure
//! wrapping helpers for specification fences supporting `layout=diagram | svg`.

use std::fmt::Write as _;

use crate::{
    Theme,
    disclosure::{
        Layout, RenderConfig, append_source_disclosure, parse_include_source, source_label_for_lang,
    },
    fence::{DiagramImage, render_image},
};

use super::{Rendered, attribute, nonempty_attr};

/// Shared 4-mode layout selector (`table`, `tree`, `diagram`/`svg`, `source`) for
/// specification fences that also render themed SVG diagrams.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DiagramLayout {
    Table,
    Tree,
    Diagram,
    Source,
}

impl DiagramLayout {
    pub(super) fn parse(attrs: &str) -> Result<Self, String> {
        match attribute(attrs, "layout").as_deref() {
            None | Some("table") => Ok(Self::Table),
            Some("tree") => Ok(Self::Tree),
            Some("diagram" | "svg") => Ok(Self::Diagram),
            Some("source") => Ok(Self::Source),
            Some(_) => Err("expected layout=table, tree, diagram, svg, or source".into()),
        }
    }

    pub(super) const fn to_disclosure_layout(self) -> Layout {
        match self {
            Self::Tree => Layout::Tree,
            Self::Source => Layout::Source,
            Self::Table | Self::Diagram => Layout::Table,
        }
    }
}

pub(super) fn is_diagram_layout(attrs: &str) -> bool {
    matches!(
        attribute(attrs, "layout").as_deref(),
        Some("diagram" | "svg")
    )
}

/// Resolved theme colors used across pure-Rust specification SVG diagrams.
#[derive(Clone, Copy)]
pub(super) struct SvgPalette<'a> {
    pub(super) text: &'a str,
    pub(super) muted: &'a str,
    pub(super) accent: &'a str,
    pub(super) surface: &'a str,
    pub(super) border: &'a str,
}

impl<'a> SvgPalette<'a> {
    pub(super) fn from_theme(theme: Option<&'a Theme>) -> Self {
        let text = theme.and_then(|t| t.color("text")).unwrap_or("#1f2937");
        let muted = theme.and_then(|t| t.color("muted")).unwrap_or("#6b7280");
        let accent = theme
            .and_then(|t| t.color("primary"))
            .or_else(|| theme.and_then(|t| t.chart_colors().first().map(String::as_str)))
            .unwrap_or("#2563eb");
        let surface = theme
            .and_then(|t| t.color("surface_subtle"))
            .unwrap_or("#f8fafc");
        let border = theme.and_then(|t| t.color("border")).unwrap_or("#cbd5e1");
        Self {
            text,
            muted,
            accent,
            surface,
            border,
        }
    }
}

/// Emit the transparent root `<svg>` tag with a consistent font stack and optional arrow `<defs>`.
pub(super) fn start_svg(
    svg: &mut String,
    width: usize,
    height: usize,
    monospace: bool,
    arrow_marker: Option<(&str, &str)>,
) {
    let font = if monospace {
        "ui-monospace,SFMono-Regular,Menlo,monospace"
    } else {
        "ui-sans-serif,system-ui,sans-serif"
    };
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" style=\"background:transparent;font-family:{font}\">"
    );
    if let Some((marker_id, fill)) = arrow_marker {
        let _ = writeln!(
            svg,
            "<defs><marker id=\"{marker_id}\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"{fill}\"/></marker></defs>"
        );
    }
}

/// Draw a cubic Bezier arrow connecting two rectangular node cards.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_box_edge(
    svg: &mut String,
    sx: usize,
    sy: usize,
    tx: usize,
    ty: usize,
    box_w: usize,
    box_h: usize,
    accent: &str,
    marker_id: &str,
    opacity: Option<&str>,
) {
    let (x1, y1, x2, y2, cx1, cy1, cx2, cy2) = if sx < tx {
        let x1 = sx + box_w;
        let y1 = sy + box_h / 2;
        let x2 = tx;
        let y2 = ty + box_h / 2;
        let mid = (x1 + x2) / 2;
        (x1, y1, x2, y2, mid, y1, mid, y2)
    } else if sx > tx {
        let x1 = sx;
        let y1 = sy + box_h / 2;
        let x2 = tx + box_w;
        let y2 = ty + box_h / 2;
        let mid = (x1 + x2) / 2;
        (x1, y1, x2, y2, mid, y1, mid, y2)
    } else {
        let x1 = sx + box_w;
        let y1 = sy + box_h / 2;
        let x2 = tx + box_w;
        let y2 = ty + box_h / 2;
        let ctrl = x1 + 24;
        (x1, y1, x2, y2, ctrl, y1, ctrl, y2)
    };
    let op_attr = opacity
        .map(|v| format!(" stroke-opacity=\"{v}\""))
        .unwrap_or_default();
    let _ = writeln!(
        svg,
        "<path d=\"M {x1} {y1} C {cx1} {cy1}, {cx2} {cy2}, {x2} {y2}\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"1.5\"{op_attr} marker-end=\"url(#{marker_id})\"/>"
    );
}

/// Wrap an SVG diagram in `<figure>` and optionally append a collapsible original source block.
pub(super) fn wrap_diagram_html(
    source: &str,
    lang: &str,
    source_lang: &str,
    default_title: &str,
    attrs: &str,
    svg: String,
) -> Rendered {
    let include_source = parse_include_source(attrs)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| default_title.into());
    let mut html = render_image(source, lang, attrs, DiagramImage::Svg(svg))?;
    if include_source {
        let config = RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang,
            source_label: source_label_for_lang(lang),
            include_source: true,
        };
        append_source_disclosure(&mut html, &config);
    }
    Ok(html)
}

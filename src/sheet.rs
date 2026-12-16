// SPDX-License-Identifier: MIT OR Apache-2.0

//! Overview sheet diagram (`sheet`, `overview-sheet`, `policy-sheet`) parsing, HTML rendering,
//! and plain-text formatting for A4-landscape summary slides and RAG indexing.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::{inline::escape, metadata::parse_yaml};

/// Top-level banner inside a sheet or row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetBanner {
    pub text: String,
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

/// A compact panel inside a column or matrix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetPanel {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// A column cell within a sheet row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetCol {
    #[serde(default, alias = "width")]
    pub width_ratio: Option<f64>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub rows: Vec<SheetRow>,
    #[serde(default)]
    pub panels: Vec<SheetPanel>,
}

/// A horizontal row inside an overview sheet or nested column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetRow {
    #[serde(default, alias = "height")]
    pub height_ratio: Option<f64>,
    #[serde(default)]
    pub banner: Option<SheetBanner>,
    #[serde(default)]
    pub arrow_between: bool,
    #[serde(default)]
    pub cols: Vec<SheetCol>,
}

/// Declarative overview sheet ("ポンチ絵") specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SheetSpec {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default, alias = "frame_title")]
    pub legend_frame: Option<String>,
    #[serde(default)]
    pub banner: Option<SheetBanner>,
    #[serde(default)]
    pub sidebar: Option<SheetPanel>,
    #[serde(default)]
    pub rows: Vec<SheetRow>,
    #[serde(default)]
    pub cols: Vec<SheetCol>,
    #[serde(default)]
    pub notes: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// Parse a `sheet`, `overview-sheet`, or `policy-sheet` YAML/JSON fence.
pub fn parse_sheet_fence(raw: &str) -> Result<SheetSpec, String> {
    let val = parse_yaml(raw).map_err(|e| format!("invalid sheet YAML: {e}"))?;
    let spec: SheetSpec =
        serde_json::from_value(val).map_err(|e| format!("invalid sheet schema: {e}"))?;
    if spec.rows.is_empty()
        && spec.cols.is_empty()
        && spec.banner.is_none()
        && spec.sidebar.is_none()
    {
        return Err("sheet fence must declare at least one row, col, banner, or sidebar".into());
    }
    Ok(spec)
}

/// Render an overview sheet as semantic HTML cards and panels.
pub(crate) fn render_sheet_html(raw: &str) -> Result<String, String> {
    let spec = parse_sheet_fence(raw)?;
    let mut html = String::from("<div class=\"sorane-sheet\">\n");
    if let Some(frame) = &spec.legend_frame {
        html.push_str(
            "<div class=\"sorane-sheet-frame\"><span class=\"sorane-sheet-frame-title\">",
        );
        html.push_str(&escape(frame));
        html.push_str("</span>");
    }
    if let Some(title) = &spec.title {
        html.push_str("<h3 class=\"sorane-sheet-title\">");
        html.push_str(&escape(title));
        html.push_str("</h3>\n");
    }
    if let Some(sub) = &spec.subtitle {
        html.push_str("<p class=\"sorane-sheet-subtitle\">");
        html.push_str(&escape(sub));
        html.push_str("</p>\n");
    }
    if let Some(banner) = &spec.banner {
        render_banner_html(&mut html, banner);
    }
    if let Some(sidebar) = &spec.sidebar {
        render_panel_html(&mut html, sidebar);
    }
    if !spec.cols.is_empty() {
        render_row_html(
            &mut html,
            &SheetRow {
                height_ratio: None,
                banner: None,
                arrow_between: false,
                cols: spec.cols.clone(),
            },
        );
    }
    for row in &spec.rows {
        render_row_html(&mut html, row);
    }
    if !spec.notes.is_empty() || spec.note.is_some() {
        html.push_str("<div class=\"sorane-sheet-notes\">\n");
        for n in spec.notes.iter().chain(spec.note.iter()) {
            html.push_str("<p>");
            html.push_str(&escape(n));
            html.push_str("</p>\n");
        }
        html.push_str("</div>\n");
    }
    if spec.legend_frame.is_some() {
        html.push_str("</div>\n");
    }
    html.push_str("</div>\n");
    Ok(html)
}

fn render_banner_html(html: &mut String, banner: &SheetBanner) {
    html.push_str("<div class=\"sorane-sheet-banner\"><strong>");
    html.push_str(&escape(&banner.text));
    html.push_str("</strong>");
    if let Some(sub) = &banner.sub {
        html.push_str(" <span>");
        html.push_str(&escape(sub));
        html.push_str("</span>");
    }
    html.push_str("</div>\n");
}

fn render_panel_html(html: &mut String, panel: &SheetPanel) {
    html.push_str("<div class=\"sorane-sheet-card\">\n");
    if panel.title.is_some() || panel.badge.is_some() {
        html.push_str("<div class=\"sorane-sheet-card-header\">");
        if let Some(badge) = &panel.badge {
            html.push_str("<span class=\"sorane-sheet-badge\">");
            html.push_str(&escape(badge));
            html.push_str("</span> ");
        }
        if let Some(title) = &panel.title {
            html.push_str("<strong>");
            html.push_str(&escape(title));
            html.push_str("</strong>");
        }
        html.push_str("</div>\n");
    }
    if !panel.items.is_empty() {
        html.push_str("<ul>\n");
        for item in &panel.items {
            html.push_str("<li>");
            html.push_str(&escape(item));
            html.push_str("</li>\n");
        }
        html.push_str("</ul>\n");
    }
    if let Some(note) = &panel.note {
        html.push_str("<p class=\"sorane-sheet-note\">");
        html.push_str(&escape(note));
        html.push_str("</p>\n");
    }
    html.push_str("</div>\n");
}

fn render_col_html(html: &mut String, col: &SheetCol) {
    html.push_str("<div class=\"sorane-sheet-card\">\n");
    if col.title.is_some() || col.badge.is_some() {
        html.push_str("<div class=\"sorane-sheet-card-header\">");
        if let Some(badge) = &col.badge {
            html.push_str("<span class=\"sorane-sheet-badge\">");
            html.push_str(&escape(badge));
            html.push_str("</span> ");
        }
        if let Some(title) = &col.title {
            html.push_str("<strong>");
            html.push_str(&escape(title));
            html.push_str("</strong>");
        }
        html.push_str("</div>\n");
    }
    if !col.items.is_empty() {
        html.push_str("<ul>\n");
        for item in &col.items {
            html.push_str("<li>");
            html.push_str(&escape(item));
            html.push_str("</li>\n");
        }
        html.push_str("</ul>\n");
    }
    for panel in &col.panels {
        render_panel_html(html, panel);
    }
    for row in &col.rows {
        render_row_html(html, row);
    }
    if let Some(note) = &col.note {
        html.push_str("<p class=\"sorane-sheet-note\">");
        html.push_str(&escape(note));
        html.push_str("</p>\n");
    }
    html.push_str("</div>\n");
}

fn render_row_html(html: &mut String, row: &SheetRow) {
    if let Some(banner) = &row.banner {
        render_banner_html(html, banner);
    }
    if !row.cols.is_empty() {
        html.push_str("<div class=\"sorane-sheet-grid\">\n");
        for col in &row.cols {
            render_col_html(html, col);
        }
        html.push_str("</div>\n");
    }
}

/// Format an overview sheet specification into readable plain text for RAG indexing.
pub fn format_sheet_plain_text(spec: &SheetSpec) -> String {
    let mut out = String::from("[概要シート]");
    if let Some(frame) = &spec.legend_frame {
        let _ = write!(out, "\n枠: {frame}");
    }
    if let Some(title) = &spec.title {
        let _ = write!(out, "\nタイトル: {title}");
    }
    if let Some(sub) = &spec.subtitle {
        let _ = write!(out, "\n副題: {sub}");
    }
    if let Some(banner) = &spec.banner {
        let _ = write!(out, "\nバナー: {}", banner.text);
        if let Some(sub) = &banner.sub {
            let _ = write!(out, " ({sub})");
        }
    }
    if let Some(sidebar) = &spec.sidebar {
        append_panel_text(&mut out, sidebar);
    }
    for col in &spec.cols {
        append_col_text(&mut out, col);
    }
    for row in &spec.rows {
        append_row_text(&mut out, row);
    }
    for note in spec.notes.iter().chain(spec.note.iter()) {
        let _ = write!(out, "\n注記: {note}");
    }
    out
}

fn append_panel_text(out: &mut String, panel: &SheetPanel) {
    if let Some(title) = &panel.title {
        let _ = write!(out, "\n■ {title}");
        if let Some(badge) = &panel.badge {
            let _ = write!(out, " [{badge}]");
        }
    }
    for item in &panel.items {
        let _ = write!(out, "\n・ {item}");
    }
    if let Some(note) = &panel.note {
        let _ = write!(out, "\n  {note}");
    }
}

fn append_row_text(out: &mut String, row: &SheetRow) {
    if let Some(banner) = &row.banner {
        let _ = write!(out, "\n== {} ==", banner.text);
    }
    for col in &row.cols {
        append_col_text(out, col);
    }
}

fn append_col_text(out: &mut String, col: &SheetCol) {
    if let Some(title) = &col.title {
        let _ = write!(out, "\n■ {title}");
        if let Some(badge) = &col.badge {
            let _ = write!(out, " [{badge}]");
        }
    }
    for item in &col.items {
        let _ = write!(out, "\n・ {item}");
    }
    for panel in &col.panels {
        append_panel_text(out, panel);
    }
    for row in &col.rows {
        append_row_text(out, row);
    }
    if let Some(note) = &col.note {
        let _ = write!(out, "\n  {note}");
    }
}

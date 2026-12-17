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

/// An image inside a sheet column (path string or object with caption/alt).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SheetImage {
    Path(String),
    Detailed {
        src: String,
        #[serde(default)]
        caption: Option<String>,
        #[serde(default)]
        alt: Option<String>,
    },
}

impl SheetImage {
    pub fn src(&self) -> &str {
        match self {
            Self::Path(s) => s.as_str(),
            Self::Detailed { src, .. } => src.as_str(),
        }
    }

    pub fn caption(&self) -> Option<&str> {
        match self {
            Self::Path(_) => None,
            Self::Detailed { caption, .. } => caption.as_deref(),
        }
    }

    pub fn alt(&self) -> Option<&str> {
        match self {
            Self::Path(_) => None,
            Self::Detailed { alt, .. } => alt.as_deref(),
        }
    }
}

/// One side (`before` or `after`) inside a sheet comparison cell.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SheetCompareSide {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// A Before → After comparison block inside a sheet column (`compare`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SheetCompare {
    pub before: SheetCompareSide,
    pub after: SheetCompareSide,
    #[serde(default)]
    pub arrow_label: Option<String>,
}

/// A compact panel inside a column or matrix.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SheetPanel {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub note: Option<String>,
}

/// A column cell within a sheet row.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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
    pub icon: Option<String>,
    #[serde(default)]
    pub style: Option<String>,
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
    #[serde(default)]
    pub image: Option<SheetImage>,
    #[serde(default)]
    pub chart: Option<serde_json::Value>,
    #[serde(default)]
    pub arch: Option<serde_json::Value>,
    #[serde(default)]
    pub compare: Option<SheetCompare>,
}

/// A horizontal row inside an overview sheet or nested column.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SheetRow {
    #[serde(default, alias = "height")]
    pub height_ratio: Option<f64>,
    #[serde(default)]
    pub banner: Option<SheetBanner>,
    #[serde(default)]
    pub arrow_between: bool,
    #[serde(default)]
    pub arrow_label: Option<String>,
    #[serde(default)]
    pub cols: Vec<SheetCol>,
}

/// Declarative overview sheet ("ポンチ絵") specification.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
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

const MAX_SHEET_DEPTH: usize = 8;

fn validate_sheet_rows(rows: &[SheetRow], depth: usize) -> Result<(), String> {
    if depth > MAX_SHEET_DEPTH {
        return Err(format!("sheet nesting exceeds {MAX_SHEET_DEPTH} levels"));
    }
    for row in rows {
        validate_sheet_cols(&row.cols, depth)?;
    }
    Ok(())
}

fn validate_sheet_cols(cols: &[SheetCol], depth: usize) -> Result<(), String> {
    for col in cols {
        if let Some(img) = &col.image
            && !crate::inline::safe_url(img.src(), true)
        {
            return Err("sheet image URL uses an unsupported or unsafe scheme".into());
        }
        if !col.rows.is_empty() {
            validate_sheet_rows(&col.rows, depth + 1)?;
        }
    }
    Ok(())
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
    validate_sheet_cols(&spec.cols, 0)?;
    validate_sheet_rows(&spec.rows, 0)?;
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
                cols: spec.cols.clone(),
                ..SheetRow::default()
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

fn render_compare_side_html(html: &mut String, side: &SheetCompareSide) {
    html.push_str("<div class=\"sorane-sheet-compare-side\">\n");
    if let Some(title) = &side.title {
        let _ = writeln!(html, "<strong>{}</strong>", escape(title));
    }
    if !side.items.is_empty() {
        html.push_str("<ul>\n");
        for item in &side.items {
            let _ = writeln!(html, "<li>{}</li>", escape(item));
        }
        html.push_str("</ul>\n");
    }
    if let Some(note) = &side.note {
        let _ = writeln!(html, "<p>{}</p>", escape(note));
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
    if let Some(cmp) = &col.compare {
        html.push_str("<div class=\"sorane-sheet-compare\">\n");
        render_compare_side_html(html, &cmp.before);
        if let Some(lbl) = &cmp.arrow_label {
            let _ = writeln!(
                html,
                "<span class=\"sorane-sheet-arrow\">{} ▶</span>",
                escape(lbl)
            );
        } else {
            html.push_str("<span class=\"sorane-sheet-arrow\">▶</span>");
        }
        render_compare_side_html(html, &cmp.after);
        html.push_str("</div>\n");
    }
    if let Some(img) = &col.image {
        let alt = img.alt().unwrap_or("");
        let _ = writeln!(
            html,
            "<img src=\"{}\" alt=\"{}\">",
            escape(img.src()),
            escape(alt)
        );
        if let Some(cap) = img.caption() {
            let _ = writeln!(
                html,
                "<p class=\"sorane-sheet-caption\">{}</p>",
                escape(cap)
            );
        }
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
        append_col_text(&mut out, col, 0);
    }
    for row in &spec.rows {
        append_row_text(&mut out, row, 0);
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

fn append_row_text(out: &mut String, row: &SheetRow, depth: usize) {
    if depth >= MAX_SHEET_DEPTH {
        return;
    }
    if let Some(banner) = &row.banner {
        let _ = write!(out, "\n== {} ==", banner.text);
    }
    for col in &row.cols {
        append_col_text(out, col, depth);
    }
}

fn append_col_text(out: &mut String, col: &SheetCol, depth: usize) {
    if depth >= MAX_SHEET_DEPTH {
        return;
    }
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
        append_row_text(out, row, depth + 1);
    }
    if let Some(cmp) = &col.compare {
        if let Some(t) = &cmp.before.title {
            let _ = write!(out, "\n[Before] {t}");
        }
        for item in &cmp.before.items {
            let _ = write!(out, "\n・ {item}");
        }
        if let Some(note) = &cmp.before.note {
            let _ = write!(out, "\n  {note}");
        }
        if let Some(t) = &cmp.after.title {
            let _ = write!(out, "\n[After] {t}");
        }
        for item in &cmp.after.items {
            let _ = write!(out, "\n・ {item}");
        }
        if let Some(note) = &cmp.after.note {
            let _ = write!(out, "\n  {note}");
        }
    }
    if let Some(img) = &col.image
        && let Some(cap) = img.caption().or_else(|| img.alt())
    {
        let _ = write!(out, "\n[図] {cap}");
    }
    if let Some(chart) = &col.chart
        && let Some(title) = chart.get("title").and_then(|v| v.as_str())
    {
        let _ = write!(out, "\n[グラフ] {title}");
    }
    if let Some(arch) = &col.arch
        && let Some(zones) = arch.get("zones").and_then(|v| v.as_array())
    {
        for z in zones {
            if let Some(lbl) = z.get("label").and_then(|v| v.as_str()) {
                let _ = write!(out, "\n[構成] {lbl}");
            }
        }
    }
    if let Some(note) = &col.note {
        let _ = write!(out, "\n  {note}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_composite_policy_sheet_fields() {
        let yaml = r#"
title: 全体像ポンチ絵
rows:
  - arrow_between: true
    arrow_label: "連携"
    cols:
      - title: フロー
        kind: chevron-flow
        icon: gov:agency
        items: ["申請", "審査", "通知"]
      - title: ボトルネック
        style: bottleneck
        items: ["手入力残存"]
  - cols:
      - title: 業務比較
        compare:
          arrow_label: "自動化"
          before:
            title: Before
            items: ["紙申請"]
          after:
            title: After
            items: ["オンライン"]
      - title: 推移グラフ
        chart:
          type: column
          categories: [R5, R6]
          series:
            - name: 件数
              values: [10, 20]
      - title: 画面例
        image:
          src: ui.png
          caption: "▲ 新規画面"
"#;
        let spec = parse_sheet_fence(yaml).expect("parse composite sheet");
        assert_eq!(spec.rows.len(), 2);
        assert_eq!(spec.rows[0].arrow_label.as_deref(), Some("連携"));
        assert_eq!(spec.rows[0].cols[0].icon.as_deref(), Some("gov:agency"));
        assert_eq!(spec.rows[0].cols[1].style.as_deref(), Some("bottleneck"));
        assert!(spec.rows[1].cols[0].compare.is_some());
        assert!(spec.rows[1].cols[1].chart.is_some());
        assert_eq!(
            spec.rows[1].cols[2]
                .image
                .as_ref()
                .and_then(|i| i.caption()),
            Some("▲ 新規画面")
        );
        let txt = format_sheet_plain_text(&spec);
        assert!(txt.contains("紙申請") && txt.contains("▲ 新規画面"));
    }
}

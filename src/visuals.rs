// SPDX-License-Identifier: MIT OR Apache-2.0

//! Structured visual fence models (`era-timeline`, `policy-timeline`,
//! `annotated-image`, `callout-image`), HTML renderers, and RAG plain-text formatters.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use crate::{inline::escape, metadata::parse_yaml};

/// Milestone bullet inside an era/phase lane.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EraMilestone {
    pub label: String,
    #[serde(default)]
    pub year: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub highlight: bool,
}

/// One era or phase column in a progressive multi-era timeline (`era-timeline`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EraPhase {
    pub title: String,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub milestones: Vec<EraMilestone>,
    #[serde(default)]
    pub items: Vec<String>,
}

/// Declarative multi-era roadmap specification (` ```era-timeline `).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EraTimelineSpec {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, alias = "phases")]
    pub eras: Vec<EraPhase>,
    #[serde(default)]
    pub note: Option<String>,
}

/// A numbered callout annotation referencing a point on an image (`annotated-image`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ImageCallout {
    #[serde(default, alias = "no")]
    pub number: Option<String>,
    pub label: String,
    #[serde(default)]
    pub detail: Option<String>,
    /// Horizontal anchor percentage across the image (`0.0..=100.0`).
    #[serde(default = "default_center")]
    pub x: f64,
    /// Vertical anchor percentage down the image (`0.0..=100.0`).
    #[serde(default = "default_center")]
    pub y: f64,
    #[serde(default)]
    pub side: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

fn default_center() -> f64 {
    50.0
}

/// Declarative image + pin/leader callout specification (` ```annotated-image `).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AnnotatedImageSpec {
    #[serde(alias = "image")]
    pub src: String,
    #[serde(default)]
    pub alt: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default, alias = "pins", alias = "annotations")]
    pub callouts: Vec<ImageCallout>,
}

/// Parse an `era-timeline` or `policy-timeline` YAML/JSON fence.
pub fn parse_era_timeline_fence(raw: &str) -> Result<EraTimelineSpec, String> {
    let val = parse_yaml(raw).map_err(|e| format!("invalid era-timeline YAML: {e}"))?;
    let spec: EraTimelineSpec =
        serde_json::from_value(val).map_err(|e| format!("invalid era-timeline schema: {e}"))?;
    if spec.eras.is_empty() {
        return Err("era-timeline fence must declare at least one era".into());
    }
    Ok(spec)
}

/// Parse an `annotated-image` or `callout-image` YAML/JSON fence.
pub fn parse_annotated_image_fence(raw: &str) -> Result<AnnotatedImageSpec, String> {
    let val = parse_yaml(raw).map_err(|e| format!("invalid annotated-image YAML: {e}"))?;
    let spec: AnnotatedImageSpec =
        serde_json::from_value(val).map_err(|e| format!("invalid annotated-image schema: {e}"))?;
    if spec.src.trim().is_empty() {
        return Err("annotated-image fence must specify `src`".into());
    }
    Ok(spec)
}

/// Render an `era-timeline` block as semantic HTML.
pub(crate) fn render_era_timeline_html(raw: &str) -> Result<String, String> {
    let spec = parse_era_timeline_fence(raw)?;
    let mut html = String::from("<div class=\"sorane-era-timeline\">\n");
    if let Some(title) = &spec.title {
        let _ = writeln!(
            html,
            "<h3 class=\"sorane-era-title\">{}</h3>",
            escape(title)
        );
    }
    html.push_str("<div class=\"sorane-era-grid\">\n");
    for era in &spec.eras {
        html.push_str("<div class=\"sorane-era-col\">\n<div class=\"sorane-era-header\">");
        if let Some(period) = &era.period {
            let _ = write!(
                html,
                "<span class=\"sorane-era-period\">{}</span> ",
                escape(period)
            );
        }
        let _ = writeln!(html, "<strong>{}</strong></div>", escape(&era.title));
        if let Some(summary) = &era.summary {
            let _ = writeln!(
                html,
                "<p class=\"sorane-era-summary\">{}</p>",
                escape(summary)
            );
        }
        if !era.milestones.is_empty() || !era.items.is_empty() {
            html.push_str("<ul>\n");
            for m in &era.milestones {
                let cls = if m.highlight {
                    " class=\"is-highlight\""
                } else {
                    ""
                };
                html.push_str("<li");
                html.push_str(cls);
                html.push('>');
                if let Some(y) = &m.year {
                    let _ = write!(html, "<strong>{}</strong> ", escape(y));
                }
                html.push_str(&escape(&m.label));
                if let Some(detail) = &m.detail {
                    let _ = write!(html, " — {}", escape(detail));
                }
                html.push_str("</li>\n");
            }
            for item in &era.items {
                let _ = writeln!(html, "<li>{}</li>", escape(item));
            }
            html.push_str("</ul>\n");
        }
        html.push_str("</div>\n");
    }
    html.push_str("</div>\n");
    if let Some(note) = &spec.note {
        let _ = writeln!(html, "<p class=\"sorane-era-note\">{}</p>", escape(note));
    }
    html.push_str("</div>\n");
    Ok(html)
}

/// Render an `annotated-image` block as semantic HTML.
pub(crate) fn render_annotated_image_html(raw: &str) -> Result<String, String> {
    let spec = parse_annotated_image_fence(raw)?;
    if !crate::inline::safe_url(&spec.src, true) {
        return Err("annotated image URL uses an unsupported or unsafe scheme".into());
    }
    let mut html = String::from("<figure class=\"sorane-annotated-image\">\n");
    let alt = spec.alt.as_deref().unwrap_or("");
    let _ = writeln!(
        html,
        "<img src=\"{}\" alt=\"{}\">",
        escape(&spec.src),
        escape(alt)
    );
    if !spec.callouts.is_empty() {
        html.push_str("<ol class=\"sorane-annotated-callouts\">\n");
        for (i, c) in spec.callouts.iter().enumerate() {
            let num = c
                .number
                .as_deref()
                .map_or_else(|| (i + 1).to_string(), str::to_owned);
            html.push_str("<li>");
            let _ = write!(
                html,
                "<strong>[{}] {}</strong>",
                escape(&num),
                escape(&c.label)
            );
            if let Some(detail) = &c.detail {
                let _ = write!(html, " — {}", escape(detail));
            }
            html.push_str("</li>\n");
        }
        html.push_str("</ol>\n");
    }
    if let Some(cap) = &spec.caption {
        let _ = writeln!(html, "<figcaption>{}</figcaption>", escape(cap));
    }
    html.push_str("</figure>\n");
    Ok(html)
}

/// Format an `era-timeline` into readable plain text for RAG indexing.
pub fn format_era_timeline_plain_text(spec: &EraTimelineSpec) -> String {
    let mut out = String::from("[長期ロードマップ]");
    if let Some(title) = &spec.title {
        let _ = write!(out, "\nタイトル: {title}");
    }
    for era in &spec.eras {
        if let Some(period) = &era.period {
            let _ = write!(out, "\n■ [{period}] {}", era.title);
        } else {
            let _ = write!(out, "\n■ {}", era.title);
        }
        if let Some(summary) = &era.summary {
            let _ = write!(out, "\n  {summary}");
        }
        for m in &era.milestones {
            if let Some(y) = &m.year {
                let _ = write!(out, "\n・ ({y}) {}", m.label);
            } else {
                let _ = write!(out, "\n・ {}", m.label);
            }
            if let Some(d) = &m.detail {
                let _ = write!(out, " — {d}");
            }
        }
        for item in &era.items {
            let _ = write!(out, "\n・ {item}");
        }
    }
    if let Some(note) = &spec.note {
        let _ = write!(out, "\n注記: {note}");
    }
    out
}

/// Format an `annotated-image` into readable plain text for RAG indexing.
pub fn format_annotated_image_plain_text(spec: &AnnotatedImageSpec) -> String {
    let mut out = String::from("[注釈付き図版]");
    if let Some(alt) = &spec.alt {
        let _ = write!(out, "\n説明: {alt}");
    }
    for (i, c) in spec.callouts.iter().enumerate() {
        let num = c
            .number
            .as_deref()
            .map_or_else(|| (i + 1).to_string(), str::to_owned);
        let _ = write!(out, "\n{num}. {}", c.label);
        if let Some(d) = &c.detail {
            let _ = write!(out, " — {d}");
        }
    }
    if let Some(cap) = &spec.caption {
        let _ = write!(out, "\nキャプション: {cap}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_era_timeline_and_annotated_image() {
        let timeline_yaml = r#"
title: デジタル社会形成の歩み
eras:
  - title: 基盤構築期
    period: "2021-2023"
    milestones:
      - year: "2021.09"
        label: デジタル庁発足
        highlight: true
      - year: "2022"
        label: ガバメントクラウド先行
  - title: 展開・加速期
    period: "2024-"
    items:
      - 生成AIの行政業務活用
note: "※ モデル資料"
"#;
        let t = parse_era_timeline_fence(timeline_yaml).expect("parse timeline");
        assert_eq!(t.eras.len(), 2);
        assert!(t.eras[0].milestones[0].highlight);
        let txt = format_era_timeline_plain_text(&t);
        assert!(txt.contains("デジタル庁発足"));

        let ann_yaml = r#"
src: ui.png
alt: 行政画面例
caption: "▲ ポータル画面構成"
callouts:
  - number: "1"
    label: 検索バー
    x: 35
    y: 20
    side: left
  - label: 申請ボタン
    detail: ワンストップ手続へ遷移
    x: 75
    y: 65
"#;
        let ann = parse_annotated_image_fence(ann_yaml).expect("parse annotated image");
        assert_eq!(ann.callouts.len(), 2);
        assert_eq!(ann.callouts[1].x, 75.0);
        let ann_txt = format_annotated_image_plain_text(&ann);
        assert!(ann_txt.contains("検索バー") && ann_txt.contains("▲ ポータル画面構成"));
    }
}

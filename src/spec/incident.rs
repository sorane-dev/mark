// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::{
    Theme,
    analysis::incident::{Report, diagram, entities, parse},
    analysis::spec_extract::{SpecBlockExtraction, entity_anchor_id},
    disclosure::append_source_disclosure,
    fence::{DiagramImage, render_image},
    inline::escape,
};

use super::{Layout, Rendered, Section, SpecLayout, attribute, bool_attr, text_entry};

fn japanese(attrs: &str) -> bool {
    attribute(attrs, "lang").as_deref() == Some("ja")
}

pub(super) fn render(source: &str, language: &str, attrs: &str, theme: Option<&Theme>) -> Rendered {
    let (report, source_lang) = parse(source, attrs)?;
    let ja = japanese(attrs);
    let heading = if ja {
        "インシデント時系列"
    } else {
        "Incident timeline"
    };
    let title = if report.title.is_empty() {
        heading
    } else {
        &report.title
    };
    let impact = if ja { "影響" } else { "Impact" };
    let layout = if diagram(attrs) {
        SpecLayout {
            layout: Layout::Table,
            include_source: crate::disclosure::parse_include_source(attrs)?,
        }
    } else {
        SpecLayout::parse(attrs, Layout::Table, false)?
    };
    let view = layout.view(title, source, source_lang, source_lang);
    let mut html = String::new();
    if diagram(attrs) {
        let svg = render_diagram(&report, title, ja, theme)?;
        html = render_image(source, language, attrs, DiagramImage::Svg(svg))?;
        if !bool_attr(attrs, "table", false)? {
            if view.config.include_source {
                append_source_disclosure(&mut html, &view.config);
            }
            return Ok(html);
        }
    }
    let columns = if ja {
        [
            "時刻",
            "ID",
            "システム",
            "段階",
            "概要",
            "確度",
            "精度",
            "根拠 ID",
        ]
    } else {
        [
            "Time",
            "ID",
            "System",
            "Phase",
            "Summary",
            "Certainty",
            "Precision",
            "Evidence ID",
        ]
    };
    let rows = report
        .events
        .iter()
        .map(|event| {
            text_entry(
                &event.time,
                [
                    event.id.clone(),
                    event.system.clone(),
                    event.phase.clone(),
                    event.summary.clone(),
                    event.certainty.clone(),
                    event.precision.clone(),
                    event.evidence.clone(),
                ],
            )
        })
        .collect();
    let section = Section::new(heading, &columns, rows).with_entry_ids(
        report
            .events
            .iter()
            .map(|event| (!event.id.is_empty()).then(|| entity_anchor_id("event", &event.id)))
            .collect(),
    );
    let mut overview: Vec<(&str, &str)> = Vec::new();
    for (label_ja, label_en, val) in [
        ("ID", "ID", report.id.as_str()),
        ("重大度", "Severity", report.severity.as_str()),
        ("状態", "Status", report.status.as_str()),
        ("指揮者", "Commander", report.commander.as_str()),
        (impact, impact, report.impact.as_str()),
        ("根本原因", "Root Cause", report.root_cause.as_str()),
        ("概要", "Summary", report.summary.as_str()),
    ] {
        if !val.trim().is_empty() {
            overview.push((if ja { label_ja } else { label_en }, val));
        }
    }
    let mut sections = vec![section];
    if !report.actions.is_empty() {
        let action_rows = report
            .actions
            .iter()
            .enumerate()
            .map(|(i, act)| text_entry(format!("#{}", i + 1), [act.clone()]))
            .collect();
        sections.push(Section::new(
            if ja {
                "対応アクション"
            } else {
                "Action Items"
            },
            if ja {
                &["#", "内容"]
            } else {
                &["#", "Action"]
            },
            action_rows,
        ));
    }
    html.push_str(&view.render(&overview, &sections));
    Ok(html)
}

pub(super) fn extract(source: &str, attrs: &str) -> SpecBlockExtraction {
    match parse(source, attrs) {
        Err(error) => SpecBlockExtraction::from_error(error),
        Ok((report, _)) => {
            let title = (!report.title.is_empty()).then(|| report.title.clone());
            let entities = entities(&report, attrs);
            SpecBlockExtraction::ok(title, entities, Vec::new(), serde_json::json!(report))
        }
    }
}

pub(super) fn render_svg_only(
    source: &str,
    attrs: &str,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    if !diagram(attrs) {
        return Ok(None);
    }
    let (report, _) = parse(source, attrs)?;
    let ja = japanese(attrs);
    let title = if !report.title.is_empty() {
        &report.title
    } else if ja {
        "インシデント時系列"
    } else {
        "Incident timeline"
    };
    render_diagram(&report, title, ja, theme).map(Some)
}

fn render_diagram(report: &Report, title: &str, ja: bool, theme: Option<&Theme>) -> Rendered {
    let unspecified = if ja {
        "システム未指定"
    } else {
        "Unspecified system"
    };
    let mut lanes = Vec::new();
    let mut placements = Vec::new();
    for event in &report.events {
        let system = event.system.as_str();
        let lane = lanes
            .iter()
            .position(|&name| name == system)
            .unwrap_or_else(|| {
                lanes.push(system);
                lanes.len() - 1
            });
        placements.push(lane);
    }
    let color = |role, fallback| {
        escape(
            theme
                .and_then(|theme| theme.color(role))
                .unwrap_or(fallback),
        )
    };
    let dark = theme.is_some_and(Theme::is_dark);
    let background = color("surface", if dark { "#0f172a" } else { "#ffffff" });
    let foreground = color("text", if dark { "#f1f5f9" } else { "#17243b" });
    let muted = if dark { "#94a3b8" } else { "#46556e" };
    let border = if dark { "#41516c" } else { "#b6c2d2" };
    let accent = color("primary", if dark { "#64bde9" } else { "#176b91" });
    let width = 200 + lanes.len() * 224;
    let height = 102 + report.events.len() * 74;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img"><title>{}</title><g font-family="Hiragino Sans, Noto Sans CJK JP, sans-serif" fill="{foreground}">"#,
        escape(title),
    );
    let subtitle = if ja {
        "発生順・時刻は原記録のオフセット"
    } else {
        "Chronological order · original offsets"
    };
    svg_text(&mut svg, 18, 27, 18, title, 40);
    svg_text(&mut svg, 18, 49, 12, subtitle, 56);
    for (lane, system) in lanes.iter().enumerate() {
        let x = 192 + lane * 224;
        let divider = x - 8;
        let _ = write!(
            svg,
            r#"<path d="M{divider} 59V{height}" stroke="{border}"/>"#
        );
        svg_text(
            &mut svg,
            x,
            77,
            14,
            if system.is_empty() {
                unspecified
            } else {
                system
            },
            26,
        );
    }
    for (index, (event, lane)) in report.events.iter().zip(placements).enumerate() {
        let y = 88 + index * 74;
        let x = 192 + lane * 224;
        let _ = write!(
            svg,
            r#"<path d="M14 {y}H{}" stroke="{border}"/><rect x="{x}" y="{}" width="208" height="62" rx="5" fill="{background}" stroke="{accent}"/>"#,
            width - 14,
            y + 6
        );
        svg_text(&mut svg, 18, y + 23, 10, &event.time, 35);
        svg_text(&mut svg, 18, y + 42, 12, &event.id, 25);
        svg_text(&mut svg, 18, y + 59, 11, &event.evidence, 27);
        let details = [&event.phase, &event.certainty, &event.precision]
            .into_iter()
            .filter(|value| !value.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" · ");
        let _ = write!(svg, r#"<g fill="{muted}">"#);
        svg_text(&mut svg, x + 9, y + 59, 11, &details, 31);
        svg.push_str("</g>");
        let summary = event
            .summary
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let split = fit_width(&summary, 28);
        svg_text(&mut svg, x + 9, y + 25, 13, &summary[..split], 28);
        svg_text(
            &mut svg,
            x + 9,
            y + 42,
            13,
            summary[split..].trim_start(),
            28,
        );
    }
    svg.push_str("</g></svg>");
    Ok(svg)
}

fn fit_width(text: &str, limit: usize) -> usize {
    let mut width = 0;
    for (index, grapheme) in text.grapheme_indices(true) {
        width += grapheme.width();
        if width > limit {
            return index;
        }
    }
    text.len()
}

fn svg_text(svg: &mut String, x: usize, y: usize, size: usize, text: &str, limit: usize) {
    let text = if fit_width(text, limit) < text.len() {
        format!("{}…", &text[..fit_width(text, limit - 2)])
    } else {
        text.to_owned()
    };
    let _ = write!(
        svg,
        r#"<text x="{x}" y="{y}" font-size="{size}">{}</text>"#,
        escape(&text)
    );
}

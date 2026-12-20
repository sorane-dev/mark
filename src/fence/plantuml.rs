// SPDX-License-Identifier: MIT OR Apache-2.0

mod converters;
mod salt;
mod specialized;
mod style;
mod timing;

use super::{DiagramImage, render_image};

pub(super) fn render(
    source: &str,
    language: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    let svg = plantuml(source, theme)?;
    let mut html = render_image(source, language, attrs, DiagramImage::Svg(svg))?;
    crate::disclosure::maybe_append_source(&mut html, source, language, attrs)?;
    Ok(html)
}

pub(super) fn render_svg(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    plantuml(source, theme)
}

pub(super) struct PlantumlPalette<'a> {
    pub(super) ink: &'a str,
    pub(super) border: &'a str,
    pub(super) fill: &'a str,
    pub(super) note_fill: &'a str,
    pub(super) accent: &'a str,
    pub(super) muted_border: &'a str,
    pub(super) is_dark: bool,
}

impl<'a> PlantumlPalette<'a> {
    pub(super) fn from_theme(theme: &'a crate::Theme) -> Self {
        let is_dark = theme.is_dark();
        Self {
            ink: theme
                .color("text")
                .unwrap_or(if is_dark { "#f1f5f9" } else { "#0f172a" }),
            border: theme
                .color("primary")
                .unwrap_or(if is_dark { "#60a5fa" } else { "#1e293b" }),
            fill: theme.color("surface_subtle").unwrap_or(if is_dark {
                "#1e293b"
            } else {
                "#f0f4f8"
            }),
            note_fill: theme.color("surface_subtle").unwrap_or(if is_dark {
                "#273449"
            } else {
                "#fef9c3"
            }),
            accent: theme
                .chart_colors()
                .first()
                .map(String::as_str)
                .or_else(|| theme.color("primary"))
                .unwrap_or(if is_dark { "#60a5fa" } else { "#1d4ed8" }),
            muted_border: theme
                .color("text_muted")
                .or_else(|| theme.color("primary"))
                .unwrap_or(if is_dark { "#64748b" } else { "#94a3b8" }),
            is_dark,
        }
    }

    pub(super) fn default_light() -> Self {
        Self {
            ink: "#0f172a",
            border: "#334155",
            fill: "#f8fafc",
            note_fill: "#fef9c3",
            accent: "#2563eb",
            muted_border: "#cbd5e1",
            is_dark: false,
        }
    }
}

fn plantuml(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    if source
        .lines()
        .any(|line| line.trim_start().starts_with('!'))
    {
        return Err("PlantUML preprocessor directives are disabled in Markdown fences".into());
    }
    if source.trim().is_empty() {
        return Err("PlantUML source is empty".into());
    }
    reject_multiple_start_blocks(source)?;

    let active_theme = theme.filter(|t| t.has_diagram_roles() || t.is_dark());
    let palette = active_theme
        .map(PlantumlPalette::from_theme)
        .unwrap_or_else(PlantumlPalette::default_light);

    let first_line = source
        .lines()
        .map(str::trim_start)
        .find(|l| !l.is_empty())
        .unwrap_or_default();

    let (mut svg, explicit_bg, scale) = if starts_with_ci(first_line, "@startditaa") {
        let (svg, bg) = specialized::render_ditaa(source, active_theme)?;
        (svg, bg, None)
    } else if starts_with_ci(first_line, "@startjson") {
        let extracted = style::preprocess_styles(source);
        let svg = specialized::render_json(&extracted.source, &palette)?;
        (svg, extracted.explicit_canvas_bg, extracted.scale)
    } else if starts_with_ci(first_line, "@startyaml") {
        let extracted = style::preprocess_styles(source);
        let svg = specialized::render_yaml(&extracted.source, &palette)?;
        (svg, extracted.explicit_canvas_bg, extracted.scale)
    } else if starts_with_ci(first_line, "@startebnf") {
        let extracted = style::preprocess_styles(source);
        let svg = specialized::render_ebnf(&extracted.source, active_theme)?;
        (svg, extracted.explicit_canvas_bg, extracted.scale)
    } else if starts_with_ci(first_line, "@startregex") {
        let svg = specialized::render_regex(source, active_theme)?;
        (svg, None, None)
    } else if starts_with_ci(first_line, "@startmath") || starts_with_ci(first_line, "@startlatex")
    {
        let svg = specialized::render_math(source, &palette)?;
        (svg, None, None)
    } else if starts_with_ci(first_line, "@startsalt") {
        let extracted = style::preprocess_styles(source);
        let svg = salt::render_salt(&extracted.source, &palette)?;
        (svg, extracted.explicit_canvas_bg, extracted.scale)
    } else if starts_with_ci(first_line, "@startchronology") {
        let extracted = style::preprocess_styles(source);
        let mermaid = converters::convert_chronology(&extracted.source)
            .ok_or_else(|| "unable to parse PlantUML chronology diagram".to_owned())?;
        let svg = super::mermaid::render_mermaid(&mermaid, active_theme)?;
        (svg, extracted.explicit_canvas_bg, extracted.scale)
    } else if starts_with_ci(first_line, "@startnwdiag") {
        let extracted = style::preprocess_styles(source);
        let mermaid = converters::convert_nwdiag(&extracted.source)
            .ok_or_else(|| "unable to parse PlantUML nwdiag diagram".to_owned())?;
        let svg = super::mermaid::render_mermaid(&mermaid, active_theme)?;
        (svg, extracted.explicit_canvas_bg, extracted.scale)
    } else {
        let extracted = style::preprocess_styles(source);
        let cleaned = extracted.source;
        let svg = if is_timing_diagram(&cleaned) {
            timing::render_timing(&cleaned, &palette)?
        } else if is_er_diagram(&cleaned) {
            let mermaid = converters::convert_er(&cleaned)
                .ok_or_else(|| "unable to parse PlantUML ER diagram".to_owned())?;
            super::mermaid::render_mermaid(&mermaid, active_theme)?
        } else {
            let mut svg = render_via_charts_rs(&cleaned, active_theme)?;
            if let Some(ref color) = extracted.participant_bg {
                style::apply_participant_bg(&mut svg, color);
            }
            if let Some(ref color) = extracted.note_bg {
                style::apply_note_bg(&mut svg, color);
            }
            svg
        };
        (svg, extracted.explicit_canvas_bg, extracted.scale)
    };

    if explicit_bg.is_none() {
        style::strip_canvas_backgrounds(&mut svg);
    } else if let Some(ref color) = explicit_bg {
        style::strip_canvas_backgrounds(&mut svg);
        style::apply_explicit_background(&mut svg, color);
    }
    if let Some(factor) = scale {
        style::apply_scale(&mut svg, factor);
    }
    Ok(svg)
}

fn render_via_charts_rs(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    let wrapped = wrap_if_bare(source);
    crate::chart::render_diagram(charts_rs::DiagramLanguage::PlantUml, &wrapped, theme)
}

fn wrap_if_bare(source: &str) -> std::borrow::Cow<'_, str> {
    let mut in_comment = false;
    let has_start = source.lines().find_map(|raw| {
        let cleaned = strip_block_comments(raw, &mut in_comment);
        let t = cleaned.trim();
        if t.is_empty() || t.starts_with('\'') {
            None
        } else {
            Some(starts_with_ci(t, "@start"))
        }
    });
    if has_start == Some(true) {
        std::borrow::Cow::Borrowed(source)
    } else {
        std::borrow::Cow::Owned(format!("@startuml\n{source}\n@enduml"))
    }
}

fn reject_multiple_start_blocks(source: &str) -> Result<(), String> {
    let mut count = 0usize;
    let mut in_comment = false;
    for raw in source.lines() {
        let cleaned = strip_block_comments(raw, &mut in_comment);
        let t = cleaned.trim();
        if starts_with_ci(t, "@start") {
            count += 1;
            if count > 1 {
                return Err(
                    "multiple @start blocks in a single PlantUML fence are not supported".into(),
                );
            }
        }
    }
    Ok(())
}

fn is_timing_diagram(source: &str) -> bool {
    let mut in_comment = false;
    for raw in source.lines() {
        let cleaned = strip_block_comments(raw, &mut in_comment);
        let t = cleaned.trim();
        if t.is_empty() || t.starts_with('\'') {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if lower.starts_with("@start") {
            if !starts_with_ci(t, "@startuml") {
                return false;
            }
            continue;
        }
        if lower.starts_with("@end") {
            break;
        }
        if is_timing_statement(t, &lower) {
            return true;
        }
    }
    false
}

fn is_er_diagram(source: &str) -> bool {
    let mut in_comment = false;
    let mut saw_er = false;
    let mut saw_seq = false;
    for raw in source.lines() {
        let cleaned = strip_block_comments(raw, &mut in_comment);
        let t = cleaned.trim();
        if t.is_empty() || t.starts_with('\'') {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if lower.starts_with("@start") {
            if !starts_with_ci(t, "@startuml") {
                return false;
            }
            continue;
        }
        if lower.starts_with("@end") {
            break;
        }
        if lower.starts_with("participant ")
            || lower.starts_with("actor ")
            || lower.starts_with("autonumber")
            || lower.starts_with("activate ")
        {
            saw_seq = true;
        }
        if contains_crows_foot(t) || (lower.starts_with("entity ") && t.ends_with('{')) {
            saw_er = true;
        }
    }
    saw_er && !saw_seq
}

pub(super) fn starts_with_ci(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

pub(super) fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if starts_with_ci(s, prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

pub(super) fn strip_block_comments(line: &str, in_comment: &mut bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        if *in_comment {
            if let Some(pos) = rest.find("'/") {
                *in_comment = false;
                rest = &rest[pos + 2..];
            } else {
                return out;
            }
        } else if let Some(pos) = rest.find("/'") {
            out.push_str(&rest[..pos]);
            *in_comment = true;
            rest = &rest[pos + 2..];
        } else {
            out.push_str(rest);
            break;
        }
    }
    out
}

pub(super) fn strip_quotes(s: &str) -> &str {
    let s = s.trim();
    s.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(s)
}

pub(super) fn sanitize_label(raw: &str) -> String {
    raw.trim()
        .replace("\\n", " / ")
        .replace('\r', "")
        .replace('\n', " / ")
}

pub(super) fn split_trailing_color(s: &str) -> (&str, bool) {
    if let Some((head, tail)) = s.rsplit_once('#') {
        let tail = tail.trim();
        let head_trimmed = head.trim_end();
        if !head_trimmed.is_empty()
            && head.ends_with(char::is_whitespace)
            && !tail.is_empty()
            && !tail.contains(char::is_whitespace)
            && !tail.contains('"')
        {
            return (head_trimmed, true);
        }
    }
    (s, false)
}

pub(super) fn split_as_outside_quotes(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut in_quotes = false;
    for i in 0..bytes.len() {
        if bytes[i] == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes
            && i + 4 <= bytes.len()
            && s.is_char_boundary(i)
            && s.is_char_boundary(i + 4)
            && s[i..i + 4].eq_ignore_ascii_case(" as ")
        {
            return Some((&s[..i], &s[i + 4..]));
        }
    }
    None
}

pub(super) fn split_colon_outside_quotes(s: &str) -> Option<(&str, &str)> {
    let mut in_quotes = false;
    for (i, ch) in s.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => return Some((&s[..i], &s[i + 1..])),
            _ => {}
        }
    }
    None
}

pub(super) fn safe_id(raw: &str) -> String {
    let s = strip_quotes(raw.trim());
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "N".to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn strip_stereotype(s: &str) -> (&str, Option<&str>) {
    let s = s.trim();
    if s.ends_with(">>")
        && let Some(open) = s.rfind("<<")
    {
        let st = s[open + 2..s.len() - 2].trim();
        return (s[..open].trim(), (!st.is_empty()).then_some(st));
    }
    (s, None)
}

pub(super) fn is_timing_statement(trimmed: &str, lower: &str) -> bool {
    if trimmed.starts_with('@') && !lower.starts_with("@start") && !lower.starts_with("@end") {
        let after = &trimmed[1..];
        if after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == '+')
        {
            return true;
        }
    }
    [
        "robust ", "concise ", "clock ", "binary ", "analog ", "mode ",
    ]
    .iter()
    .any(|kw| lower.starts_with(kw))
}

pub(super) fn contains_crows_foot(line: &str) -> bool {
    const MARKERS: &[&str] = &[
        "||--", "|o--", "o|--", "}|--", "}o--", "--||", "--|o", "--o|", "--|{", "--o{", "||..",
        "|o..", "o|..", "}|..", "}o..", "..||", "..|o", "..o|", "..|{", "..o{",
    ];
    MARKERS.iter().any(|m| line.contains(m))
}

pub(super) fn extract_envelope_body<'a>(source: &'a str, end_prefix: &str) -> &'a str {
    let trimmed = source.trim_start();
    let after_start = match trimmed.split_once('\n') {
        Some((first, rest)) if starts_with_ci(first.trim_start(), "@start") => rest,
        _ => trimmed,
    };
    let mut end_offset = after_start.len();
    let mut offset = 0usize;
    for line in after_start.split_inclusive('\n') {
        let t = line.trim();
        if starts_with_ci(t, end_prefix) || starts_with_ci(t, "@end") {
            end_offset = offset;
            break;
        }
        offset += line.len();
    }
    after_start[..end_offset].trim()
}

pub(super) fn estimate_text_width(text: &str, font_size: f32) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { 0.58 } else { 1.0 })
        .sum::<f32>()
        * font_size
}

pub(super) fn escape_xml(s: &str) -> String {
    crate::inline::escape(s)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UmlSkip {
    StyleTag,
    BraceBlock,
    EndKeyword(&'static str),
}

pub(super) fn multi_line_unsupported_block(lower: &str) -> Option<&'static str> {
    if lower == "header" || lower.starts_with("header ") {
        Some("end header")
    } else if lower == "footer" || lower.starts_with("footer ") {
        Some("end footer")
    } else if lower == "legend" || lower.starts_with("legend ") {
        Some("end legend")
    } else {
        None
    }
}

pub(super) fn should_skip_common_directive(
    trimmed: &str,
    lower: &str,
    skip_until: &mut Option<UmlSkip>,
) -> bool {
    if lower.starts_with("skinparam") {
        if trimmed.ends_with('{') {
            *skip_until = Some(UmlSkip::BraceBlock);
        }
        return true;
    }
    if lower.starts_with("<style>") {
        if !lower.contains("</style>") {
            *skip_until = Some(UmlSkip::StyleTag);
        }
        return true;
    }
    if lower.starts_with("hide ")
        || lower.starts_with("show ")
        || lower.starts_with("scale ")
        || lower == "newpage"
        || lower.starts_with("newpage ")
        || lower.starts_with("caption ")
    {
        return true;
    }
    if let Some(end_kw) = multi_line_unsupported_block(lower) {
        if !trimmed.contains(' ') || matches!(lower, "legend" | "header" | "footer") {
            *skip_until = Some(UmlSkip::EndKeyword(end_kw));
        }
        return true;
    }
    false
}

pub(super) fn advance_skip(trimmed: &str, skip_until: &mut Option<UmlSkip>) -> bool {
    let Some(mode) = *skip_until else {
        return false;
    };
    let lower = trimmed.to_ascii_lowercase();
    let done = match mode {
        UmlSkip::StyleTag => lower.contains("</style>"),
        UmlSkip::BraceBlock => trimmed == "}" || trimmed.ends_with('}'),
        UmlSkip::EndKeyword(end_kw) => lower == end_kw,
    };
    if done {
        *skip_until = None;
    }
    true
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, fmt::Write as _, ops::Range};

use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};
use serde_json::Value;

use crate::{
    RenderOptions,
    analysis::policy::{format_policies_plain_text, parse_policy_fence, parse_policy_refs_entries},
    inline::{Span, TextRun},
    local_links::Target,
    metadata::parse_yaml,
    render::document_events,
};

pub(super) fn plain_text_with_options(
    slice: &str,
    options: &RenderOptions,
    include_code: bool,
    expand_fences: bool,
    policy_titles: &BTreeMap<String, String>,
) -> String {
    let normalized = crate::myst::normalize(slice);
    let events = document_events(&normalized.text);
    plain_text_from_events(
        &events,
        normalized.text.as_ref(),
        Some(&normalized),
        options,
        include_code,
        expand_fences,
        policy_titles,
    )
}

pub(super) fn plain_text_from_events(
    events: &[(Event<'_>, Range<usize>)],
    slice: &str,
    normalized: Option<&crate::myst::Normalized<'_>>,
    options: &RenderOptions,
    include_code: bool,
    expand_fences: bool,
    policy_titles: &BTreeMap<String, String>,
) -> String {
    let mut out = String::new();
    let mut code_block = false;
    let mut code_lang: Option<String> = None;
    let mut code_buf = String::new();
    let mut image_depth = 0usize;
    let mut index = 0usize;

    while index < events.len() {
        let (event, range) = &events[index];
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                code_block = true;
                code_buf.clear();
                code_lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        Some(info.trim().to_owned()).filter(|s| !s.is_empty())
                    }
                    CodeBlockKind::Indented => None,
                };
                index += 1;
            }
            Event::End(TagEnd::CodeBlock) => {
                let expanded = if expand_fences {
                    code_lang
                        .as_deref()
                        .and_then(|info| expand_fence_text(info, &code_buf, policy_titles))
                } else {
                    None
                };
                if let Some(text) = expanded {
                    if !text.is_empty() {
                        push_block_break(&mut out);
                        out.push_str(&text);
                        push_block_break(&mut out);
                    }
                } else if include_code {
                    out.push_str(&code_buf);
                    push_block_break(&mut out);
                }
                code_buf.clear();
                code_lang = None;
                code_block = false;
                index += 1;
            }
            Event::Start(Tag::Image { .. }) => {
                image_depth += 1;
                index += 1;
            }
            Event::End(TagEnd::Image) => {
                image_depth = image_depth.saturating_sub(1);
                index += 1;
            }
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::BlockQuote(_)
                | TagEnd::Item
                | TagEnd::Table
                | TagEnd::TableHead
                | TagEnd::TableRow,
            ) => {
                push_block_break(&mut out);
                index += 1;
            }
            Event::Html(_) => {
                if let Some(marker) = normalized.and_then(|n| n.layout_marker(range.start))
                    && let Some(label) = &marker.plain_label
                {
                    push_block_break(&mut out);
                    out.push_str(label);
                    push_block_break(&mut out);
                }
                index += 1;
            }
            Event::End(TagEnd::TableCell) => {
                if !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
                index += 1;
            }
            Event::SoftBreak | Event::HardBreak if !code_block => {
                if !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
                index += 1;
            }
            Event::Code(code) if include_code => {
                out.push_str(code);
                index += 1;
            }
            Event::InlineMath(math) | Event::DisplayMath(math) if image_depth == 0 => {
                out.push_str(math);
                index += 1;
            }
            Event::Text(text) if code_block => {
                code_buf.push_str(text);
                index += 1;
            }
            Event::Text(_) if !code_block && image_depth == 0 => {
                let (run, count) = TextRun::read(&events[index..], slice);
                for span in run.spans() {
                    match span {
                        Span::Term(raw, _) => {
                            if let Some(label) = term_label(raw, options) {
                                out.push_str(label);
                            } else {
                                out.push_str(raw);
                            }
                        }
                        Span::EntityRef(raw, _) => {
                            if let Some(er) = crate::inline::EntityRef::parse(raw) {
                                out.push_str(er.label.unwrap_or(er.id));
                            } else {
                                out.push_str(raw);
                            }
                        }
                        Span::Wiki(raw, _) => {
                            if raw.starts_with("![[") {
                                continue;
                            }
                            if let Some(target) = Target::wiki(raw) {
                                out.push_str(target.label);
                            } else {
                                out.push_str(raw);
                            }
                        }
                        Span::CrossRef(raw, _) => {
                            if let Some(pid) = raw.strip_prefix("@policy:")
                                && let Some(title) = policy_titles.get(pid)
                            {
                                let _ = write!(out, "{pid} {title}");
                            } else {
                                out.push_str(raw);
                            }
                        }
                        _ => out.push_str(span.text()),
                    }
                }
                index += count;
            }
            _ => {
                index += 1;
            }
        }
    }

    normalize_plain_text(&out)
}

pub(crate) fn expand_fence_text(
    info: &str,
    source: &str,
    policy_titles: &BTreeMap<String, String>,
) -> Option<String> {
    let (lang, _attrs) = crate::fence::fence_info(info)?;
    let lang_lower = lang.to_ascii_lowercase();
    match lang_lower.as_str() {
        "policy" | "policy-list" => {
            let items = parse_policy_fence(source).ok()?;
            Some(format_policies_plain_text(&items))
        }
        "policy-refs" => {
            let entries = parse_policy_refs_entries(source).ok()?;
            let mut out = String::from("【施策例】");
            for entry in entries {
                let title = entry
                    .title
                    .as_deref()
                    .or_else(|| policy_titles.get(&entry.id).map(String::as_str));
                match title {
                    Some(t) if !t.is_empty() => {
                        let _ = write!(out, "\n・ {} {}", entry.id, t);
                    }
                    _ => {
                        let _ = write!(out, "\n・ {}", entry.id);
                    }
                }
            }
            Some(out)
        }
        "roadmap" | "gantt" => format_roadmap_plain_text(source),
        "arch" | "c4" => format_arch_plain_text(source),
        "sheet" | "overview-sheet" | "policy-sheet" => {
            let spec = crate::sheet::parse_sheet_fence(source).ok()?;
            Some(crate::sheet::format_sheet_plain_text(&spec))
        }
        "era-timeline" | "policy-timeline" => {
            let spec = crate::visuals::parse_era_timeline_fence(source).ok()?;
            Some(crate::visuals::format_era_timeline_plain_text(&spec))
        }
        "annotated-image" | "callout-image" => {
            let spec = crate::visuals::parse_annotated_image_fence(source).ok()?;
            Some(crate::visuals::format_annotated_image_plain_text(&spec))
        }
        #[cfg(feature = "specifications")]
        _ => crate::fence::is_registered_fence(&lang_lower, _attrs)
            .then(|| crate::spec::expand_plain_text(&lang_lower, source))
            .flatten(),
        #[cfg(not(feature = "specifications"))]
        _ => None,
    }
}

fn format_roadmap_plain_text(source: &str) -> Option<String> {
    let val: Value = parse_yaml(source).ok()?;
    let obj = val.as_object()?;
    let periods: Vec<String> = obj
        .get("periods")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(scalar_as_string).collect())
        .unwrap_or_default();
    let lanes = obj.get("lanes")?.as_array()?;
    let mut out = String::from("[工程表]");
    if !periods.is_empty() {
        let _ = write!(out, "\n期間: {}", periods.join(" / "));
    }
    for lane in lanes {
        let lane_label = lane
            .get("label")
            .and_then(scalar_as_string)
            .unwrap_or_default();
        if let Some(items) = lane.get("items").and_then(Value::as_array) {
            for item in items {
                let label = item
                    .get("label")
                    .and_then(scalar_as_string)
                    .unwrap_or_default();
                if label.is_empty() {
                    continue;
                }
                let start = item
                    .get("start")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .clamp(1, u64::from(u32::MAX)) as usize;
                let span = item
                    .get("span")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .min(u64::from(u32::MAX)) as usize;
                let milestone = item
                    .get("milestone")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let span_end = start.saturating_add(span.saturating_sub(1));
                let period_desc = if !periods.is_empty() && start >= 1 && start <= periods.len() {
                    let end = span_end.min(periods.len()).max(start);
                    if start == end {
                        periods[start - 1].clone()
                    } else {
                        format!("{}〜{}", periods[start - 1], periods[end - 1])
                    }
                } else {
                    format!("{start}..{span_end}")
                };
                let mark = if milestone {
                    " [マイルストーン]"
                } else {
                    ""
                };
                if lane_label.is_empty() {
                    let _ = write!(out, "\n・ {label}（{period_desc}）{mark}");
                } else {
                    let _ = write!(out, "\n・ [{lane_label}] {label}（{period_desc}）{mark}");
                }
            }
        }
    }
    Some(out)
}

fn format_arch_plain_text(source: &str) -> Option<String> {
    let val: Value = parse_yaml(source).ok()?;
    let obj = val.as_object()?;
    let mut out = String::from("[構成図]");
    if let Some(nodes) = obj.get("nodes").and_then(Value::as_array) {
        let labels: Vec<String> = nodes
            .iter()
            .filter_map(|n| {
                let id = n.get("id").and_then(scalar_as_string)?;
                let label = n.get("label").and_then(scalar_as_string);
                Some(match label {
                    Some(l) if l != id => format!("{l}({id})"),
                    _ => id,
                })
            })
            .collect();
        if !labels.is_empty() {
            let _ = write!(out, "\n構成要素: {}", labels.join("、"));
        }
    }
    if let Some(edges) = obj.get("edges").and_then(Value::as_array) {
        for edge in edges {
            if let Some(s) = edge.as_str() {
                let _ = write!(out, "\n・ {s}");
            } else if let Some(m) = edge.as_object() {
                let from = m.get("from").and_then(scalar_as_string).unwrap_or_default();
                let to = m.get("to").and_then(scalar_as_string).unwrap_or_default();
                let label = m.get("label").and_then(scalar_as_string);
                if !from.is_empty() && !to.is_empty() {
                    match label {
                        Some(l) => {
                            let _ = write!(out, "\n・ {from} -> {to}: {l}");
                        }
                        None => {
                            let _ = write!(out, "\n・ {from} -> {to}");
                        }
                    }
                }
            }
        }
    }
    Some(out)
}

fn scalar_as_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn push_block_break(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn term_label<'a>(raw: &'a str, options: &'a RenderOptions) -> Option<&'a str> {
    let inner = raw.strip_prefix("[[term:")?.strip_suffix("]]")?;
    let (id, label) = inner
        .split_once('|')
        .map_or((inner, None), |(id, label)| (id, Some(label)));
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    Some(
        label
            .filter(|l| !l.is_empty())
            .or_else(|| options.glossary.get(id).map(|entry| entry.title.as_str()))
            .unwrap_or(id),
    )
}

fn normalize_plain_text(raw: &str) -> String {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if lines.last().is_some_and(|prev: &String| !prev.is_empty()) {
                lines.push(String::new());
            }
        } else {
            lines.push(trimmed.to_owned());
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

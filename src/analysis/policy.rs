// SPDX-License-Identifier: MIT OR Apache-2.0

//! Structured policy catalog (`policy`, `policy-list`, `policy-refs`) parsing, HTML rendering,
//! and plain-text formatting for single-source government policy documents and RAG indexing.

use std::{collections::BTreeMap, fmt::Write as _};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    analysis::analyze::{AnalyzedFence, TextSpan},
    fence::attribute,
    inline::escape,
    metadata::parse_yaml,
};

/// A structured policy item inside a `policy` or `policy-list` fenced block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub pillar: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub brief: Option<String>,
    #[serde(default)]
    pub overview: Vec<String>,
    #[serde(default)]
    pub goals: Vec<String>,
    #[serde(default)]
    pub lead_ministry: Option<String>,
    #[serde(default)]
    pub related_ministries: Vec<String>,
    #[serde(default)]
    pub deadline: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub refs: Vec<String>,
}

/// An entry parsed from a `policy-refs` fence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PolicyRefEntry {
    pub id: String,
    pub title: Option<String>,
}

/// Canonical HTML anchor ID for a policy card (`policy-<id>`).
pub(crate) fn policy_anchor_id(id: &str) -> String {
    format!("policy-{}", id.trim())
}

/// Parse a `policy` or `policy-list` YAML/JSON fence into one or more [`PolicyItem`]s.
pub fn parse_policy_fence(source: &str) -> Result<Vec<PolicyItem>, String> {
    let value = parse_value(source)?;
    let raw_items: Vec<&Value> = match &value {
        Value::Array(items) => items.iter().collect(),
        Value::Object(map) => {
            if let Some(items) = map.get("policies").or_else(|| map.get("items")) {
                items
                    .as_array()
                    .ok_or_else(|| "`policies` must be a list".to_owned())?
                    .iter()
                    .collect()
            } else {
                vec![&value]
            }
        }
        _ => return Err("policy fence must be a YAML/JSON object or list".into()),
    };
    if raw_items.is_empty() {
        return Err("policy fence must define at least one policy".into());
    }
    raw_items.into_iter().map(parse_policy_item).collect()
}

pub(crate) fn for_each_policy_fence(
    events: &[crate::inline::SpannedEvent<'_>],
    mut visit: impl FnMut(Vec<PolicyItem>, std::ops::Range<usize>),
) {
    let mut index = 0usize;
    while index < events.len() {
        if let (
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(
                pulldown_cmark::CodeBlockKind::Fenced(info),
            )),
            range,
        ) = &events[index]
        {
            let lang = info.split_whitespace().next().unwrap_or_default();
            if matches!(lang, "policy" | "policy-list") {
                let mut content = String::new();
                let mut end = index + 1;
                while end < events.len() {
                    match &events[end].0 {
                        pulldown_cmark::Event::Text(text) => content.push_str(text),
                        pulldown_cmark::Event::End(pulldown_cmark::TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                    end += 1;
                }
                if let Ok(items) = parse_policy_fence(&content) {
                    let end_idx = end.min(events.len().saturating_sub(1));
                    let block_end = events[end_idx].1.end;
                    visit(items, range.start..block_end);
                }
                index = end + 1;
                continue;
            }
        }
        index += 1;
    }
}

/// Parse a `policy-refs` fence into referenced policy IDs.
pub fn parse_policy_refs_fence(source: &str) -> Result<Vec<String>, String> {
    Ok(parse_policy_refs_entries(source)?
        .into_iter()
        .map(|entry| entry.id)
        .collect())
}

pub(crate) fn parse_policy_refs_entries(source: &str) -> Result<Vec<PolicyRefEntry>, String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("policy-refs fence cannot be empty".into());
    }
    if let Ok(value) = parse_value(trimmed) {
        let items: Vec<&Value> = match &value {
            Value::Array(arr) => arr.iter().collect(),
            Value::Object(map) => {
                if let Some(list) = map
                    .get("ids")
                    .or_else(|| map.get("refs"))
                    .or_else(|| map.get("items"))
                    .or_else(|| map.get("policies"))
                {
                    list.as_array()
                        .ok_or_else(|| "policy-refs list must be an array".to_owned())?
                        .iter()
                        .collect()
                } else if map.contains_key("id") {
                    vec![&value]
                } else {
                    return Err("policy-refs object must contain `ids`, `refs`, or `items`".into());
                }
            }
            Value::String(s) => {
                if !trimmed.starts_with(['"', '\'', '|', '>']) {
                    return parse_plain_policy_ref_lines(trimmed);
                }
                return parse_plain_policy_ref_lines(s);
            }
            _ => return Err("policy-refs must be a list or plain text IDs".into()),
        };
        let mut entries = Vec::with_capacity(items.len());
        for item in items {
            match item {
                Value::String(s) => {
                    if let Some(entry) = parse_ref_line(s) {
                        entries.push(entry);
                    }
                }
                Value::Number(n) => entries.push(PolicyRefEntry {
                    id: n.to_string(),
                    title: None,
                }),
                Value::Object(map) => {
                    let id = map
                        .get("id")
                        .and_then(scalar_string)
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty() && !s.chars().any(char::is_whitespace))
                        .ok_or_else(|| {
                            "policy-refs entry missing valid non-blank `id`".to_owned()
                        })?;
                    let title = map
                        .get("title")
                        .and_then(scalar_string)
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty());
                    entries.push(PolicyRefEntry { id, title });
                }
                _ => return Err("policy-refs item must be a string or {id, title} object".into()),
            }
        }
        if entries.is_empty() {
            return Err("policy-refs fence has no policy IDs".into());
        }
        return Ok(entries);
    }
    parse_plain_policy_ref_lines(trimmed)
}

fn parse_plain_policy_ref_lines(source: &str) -> Result<Vec<PolicyRefEntry>, String> {
    let mut entries = Vec::new();
    for line in source.lines() {
        if let Some(entry) = parse_ref_line(line) {
            entries.push(entry);
        }
    }
    if entries.is_empty() {
        return Err("policy-refs fence has no policy IDs".into());
    }
    Ok(entries)
}

fn parse_ref_line(line: &str) -> Option<PolicyRefEntry> {
    let mut s = line.trim();
    if s.is_empty() || s.starts_with('#') {
        return None;
    }
    for prefix in ["- ", "* ", "・", "• "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim();
            break;
        }
    }
    if s.is_empty() {
        return None;
    }
    let split_at = s.find(|c: char| c.is_whitespace());
    let (id, title) = match split_at {
        Some(idx) => {
            let id = s[..idx].trim();
            let rest = s[idx..].trim();
            (id, (!rest.is_empty()).then(|| rest.to_owned()))
        }
        None => (s, None),
    };
    (!id.is_empty()).then(|| PolicyRefEntry {
        id: id.to_owned(),
        title,
    })
}

/// Extract all valid [`PolicyItem`]s and their source spans from analyzed fences.
pub fn extract_policies_from_fences(fences: &[AnalyzedFence]) -> Vec<(PolicyItem, TextSpan)> {
    let mut out = Vec::new();
    for fence in fences {
        if matches!(fence.language.as_str(), "policy" | "policy-list")
            && let Ok(items) = parse_policy_fence(&fence.source)
        {
            for item in items {
                out.push((item, fence.span.clone()));
            }
        }
    }
    out
}

/// Format structured policies into clean plain text suitable for RAG chunks and search indexing.
pub fn format_policies_plain_text(items: &[PolicyItem]) -> String {
    let mut out = String::new();
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n\n");
        }
        let _ = write!(out, "施策 {}: {}", item.id, item.title);
        if let Some(pillar) = &item.pillar {
            let _ = write!(out, "（{pillar}）");
        }
        if let Some(brief) = &item.brief {
            let _ = write!(out, "\n要点: {brief}");
        }
        if !item.overview.is_empty() {
            out.push_str("\n【取組概要】");
            for line in &item.overview {
                let _ = write!(out, "\n・ {line}");
            }
        }
        if !item.goals.is_empty() {
            out.push_str("\n【目標と取組期限】");
            for line in &item.goals {
                let _ = write!(out, "\n・ {line}");
            }
        }
        if item.lead_ministry.is_some() || !item.related_ministries.is_empty() {
            let lead = item.lead_ministry.as_deref().unwrap_or("—");
            let related = if item.related_ministries.is_empty() {
                "—".to_owned()
            } else {
                item.related_ministries.join("、")
            };
            let _ = write!(out, "\n【主担当府省庁】{lead} 【関係府省庁】{related}");
        }
        if let Some(deadline) = &item.deadline {
            let _ = write!(out, " 【期限】{deadline}");
        }
    }
    out
}

pub(crate) fn render_policy_html(source: &str, attrs: &str) -> Result<String, String> {
    let items = parse_policy_fence(source)?;
    let cols = match attribute(attrs, "columns").as_deref() {
        Some("1") => 1,
        Some("2") => 2,
        Some(other) => {
            return Err(format!(
                "unsupported columns={other:?} on policy fence (expected 1 or 2)"
            ));
        }
        None => {
            if items.len() > 1 {
                2
            } else {
                1
            }
        }
    };
    let mut html = format!("<section class=\"sorane-policy-grid\" data-columns=\"{cols}\">\n");
    for item in &items {
        let anchor = policy_anchor_id(&item.id);
        let _ = writeln!(
            html,
            "<article class=\"sorane-policy-card\" id=\"{}\" data-policy-id=\"{}\">",
            escape(&anchor),
            escape(&item.id)
        );
        let _ = writeln!(
            html,
            "<h4 class=\"sorane-policy-title\"><span class=\"sorane-policy-id\">{}</span> {}</h4>",
            escape(&item.id),
            escape(&item.title)
        );
        if !item.overview.is_empty() {
            html.push_str("<p class=\"sorane-policy-heading\">【取組概要】</p>\n<ul class=\"sorane-policy-list\">\n");
            for line in &item.overview {
                let _ = writeln!(html, "<li>{}</li>", escape(line));
            }
            html.push_str("</ul>\n");
        }
        if !item.goals.is_empty() {
            html.push_str("<p class=\"sorane-policy-heading\">【目標と取組期限】</p>\n<ul class=\"sorane-policy-list\">\n");
            for line in &item.goals {
                let _ = writeln!(html, "<li>{}</li>", escape(line));
            }
            html.push_str("</ul>\n");
        }
        if item.lead_ministry.is_some() || !item.related_ministries.is_empty() {
            let lead = item.lead_ministry.as_deref().unwrap_or("—");
            let related = if item.related_ministries.is_empty() {
                "—".to_owned()
            } else {
                item.related_ministries.join("　")
            };
            let _ = writeln!(
                html,
                "<p class=\"sorane-policy-ministries\"><strong>【主担当府省庁】</strong>{}　<strong>【関係府省庁】</strong>{}</p>",
                escape(lead),
                escape(&related)
            );
        }
        html.push_str("</article>\n");
    }
    html.push_str("</section>\n");
    Ok(html)
}

pub(crate) fn render_policy_refs_html(
    source: &str,
    attrs: &str,
    policy_titles: &BTreeMap<String, String>,
) -> Result<String, String> {
    let entries = parse_policy_refs_entries(source)?;
    let heading = attribute(attrs, "title").unwrap_or_else(|| "【施策例】".to_owned());
    let mut html = String::from("<aside class=\"sorane-policy-refs\">\n");
    let _ = writeln!(
        html,
        "<p class=\"sorane-policy-refs-title\">{}</p>\n<ul>",
        escape(&heading)
    );
    for entry in &entries {
        let resolved_title = entry
            .title
            .as_deref()
            .or_else(|| policy_titles.get(&entry.id).map(String::as_str));
        let anchor = policy_anchor_id(&entry.id);
        let label = match resolved_title {
            Some(title) if !title.is_empty() => format!("{}　{}", entry.id, title),
            _ => entry.id.clone(),
        };
        let _ = writeln!(
            html,
            "<li><a href=\"#{}\" data-policy-ref=\"{}\">{}</a></li>",
            escape(&anchor),
            escape(&entry.id),
            escape(&label)
        );
    }
    html.push_str("</ul>\n</aside>\n");
    Ok(html)
}

fn parse_value(source: &str) -> Result<Value, String> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("empty policy fence".into());
    }
    if trimmed.starts_with(['{', '['])
        && let Ok(parsed) = serde_json::from_str::<Value>(trimmed)
    {
        return Ok(parsed);
    }
    parse_yaml::<Value>(trimmed).map_err(|e| e.to_string())
}

fn parse_policy_item(value: &Value) -> Result<PolicyItem, String> {
    let map = value
        .as_object()
        .ok_or_else(|| "each policy entry must be a mapping".to_owned())?;
    let id = get_field(map, &["id", "policy_id", "番号"])
        .and_then(scalar_string)
        .ok_or_else(|| "policy entry is missing `id`".to_owned())?;
    if id.chars().any(char::is_whitespace) {
        return Err(format!("policy id {id:?} must not contain whitespace"));
    }
    let title = get_field(map, &["title", "name", "施策名", "項目名"])
        .and_then(scalar_string)
        .ok_or_else(|| format!("policy {id:?} is missing `title`"))?;
    let pillar = get_field(map, &["pillar", "柱"]).and_then(scalar_string);
    let category = get_field(map, &["category", "分野"]).and_then(scalar_string);
    let brief = get_field(map, &["brief", "概要要約"]).and_then(scalar_string);
    let overview = get_field(map, &["overview", "summary", "取組概要", "取り組み概要"])
        .map(string_list)
        .transpose()?
        .unwrap_or_default();
    let goals = get_field(map, &["goals", "targets", "goal", "目標と取組期限", "目標"])
        .map(string_list)
        .transpose()?
        .unwrap_or_default();
    let lead_ministry = get_field(map, &["lead_ministry", "lead", "主担当府省庁"])
        .and_then(scalar_string)
        .filter(|s| !is_placeholder_dash(s));
    let related_ministries = get_field(map, &["related_ministries", "related", "関係府省庁"])
        .map(ministry_list)
        .transpose()?
        .unwrap_or_default();
    let deadline = get_field(map, &["deadline", "target_fy", "期限"]).and_then(scalar_string);
    let tags = get_field(map, &["tags", "タグ"])
        .map(string_list)
        .transpose()?
        .unwrap_or_default();
    let refs = get_field(map, &["refs", "related_policies", "施策例"])
        .map(string_list)
        .transpose()?
        .unwrap_or_default();

    Ok(PolicyItem {
        id,
        title,
        pillar,
        category,
        brief,
        overview,
        goals,
        lead_ministry,
        related_ministries,
        deadline,
        tags,
        refs,
    })
}

fn get_field<'a>(map: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| map.get(*k))
}

fn scalar_string(value: &Value) -> Option<String> {
    let raw = match value {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return None,
    };
    (!raw.is_empty()).then_some(raw)
}

fn string_list(value: &Value) -> Result<Vec<String>, String> {
    match value {
        Value::Null => Ok(Vec::new()),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || is_placeholder_dash(trimmed) {
                Ok(Vec::new())
            } else {
                Ok(vec![trimmed.to_owned()])
            }
        }
        Value::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                if let Some(s) = scalar_string(item) {
                    out.push(s);
                } else if !item.is_null() {
                    return Err("list entries in policy fence must be strings".into());
                }
            }
            Ok(out)
        }
        _ => Err("expected string or list in policy fence".into()),
    }
}

fn ministry_list(value: &Value) -> Result<Vec<String>, String> {
    match value {
        Value::Null => Ok(Vec::new()),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || is_placeholder_dash(trimmed) {
                return Ok(Vec::new());
            }
            let items: Vec<String> = trimmed
                .split([',', '、', '・', '\u{3000}'])
                .map(str::trim)
                .filter(|item| !item.is_empty() && !is_placeholder_dash(item))
                .map(str::to_owned)
                .collect();
            Ok(items)
        }
        Value::Array(_) => Ok(string_list(value)?
            .into_iter()
            .filter(|s| !is_placeholder_dash(s))
            .collect()),
        _ => Err("expected string or list for related_ministries".into()),
    }
}

fn is_placeholder_dash(s: &str) -> bool {
    matches!(s.trim(), "-" | "—" | "－" | "―" | "なし" | "none")
}

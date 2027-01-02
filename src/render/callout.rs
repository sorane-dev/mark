// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use crate::inline::escape;

pub(crate) fn resolve_callout_meta(
    attrs: &BTreeMap<String, String>,
    label: Option<&str>,
    definitions: Option<&serde_json::Value>,
) -> (String, String, String, Option<bool>) {
    let kind = attrs
        .get("kind")
        .map(String::as_str)
        .unwrap_or("note")
        .to_ascii_lowercase();
    let default_tone = attrs.get("tone").map(String::as_str).unwrap_or("note");
    let rule = definitions.and_then(|rules| rules.get(&kind));
    let tone = rule
        .and_then(|r| r.get("tone"))
        .and_then(serde_json::Value::as_str)
        .map(|t| match t.to_ascii_lowercase().as_str() {
            "tip" | "hint" => "tip",
            "important" => "important",
            "warning" | "attention" => "warning",
            "caution" => "caution",
            _ => "note",
        })
        .unwrap_or(default_tone)
        .to_owned();
    let has_explicit = attrs.contains_key("explicit-title");
    let title = if has_explicit {
        label.unwrap_or_default().to_owned()
    } else {
        rule.and_then(|r| r.get("title"))
            .and_then(serde_json::Value::as_str)
            .or(label)
            .unwrap_or(&kind)
            .to_owned()
    };
    let fold = match attrs.get("fold").map(String::as_str) {
        Some("open") => Some(true),
        Some("closed") => Some(false),
        _ => None,
    };
    (kind, tone, title, fold)
}

pub(crate) fn render_callout_open_html(
    attrs: &BTreeMap<String, String>,
    label: Option<&str>,
    definitions: Option<&serde_json::Value>,
) -> String {
    let (kind, tone, title, fold) = resolve_callout_meta(attrs, label, definitions);
    let html_attrs = format!(
        "class=\"callout callout-{}\" data-callout=\"{}\"",
        escape(&tone),
        escape(&kind)
    );
    if attrs.contains_key("inline-title") {
        if let Some(open) = fold {
            let open_attr = if open { " open" } else { "" };
            return format!("<details {html_attrs}{open_attr}>\n");
        }
        return format!("<aside {html_attrs}>\n");
    }
    let escaped_title = escape(&title);
    if let Some(open) = fold {
        let open_attr = if open { " open" } else { "" };
        format!("<details {html_attrs}{open_attr}>\n<summary>{escaped_title}</summary>\n")
    } else {
        format!("<aside {html_attrs}>\n<p class=\"callout-title\">{escaped_title}</p>\n")
    }
}

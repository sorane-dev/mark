// SPDX-License-Identifier: MIT OR Apache-2.0

mod anchors;
mod directives;
mod vars;

use std::{collections::BTreeMap, path::PathBuf, sync::LazyLock};

use regex::Regex;
use serde_json::{Value, json};
use sorane_mark::TextSpan;

use super::{
    utf16::{Position, Range},
    workspace::uri_to_path,
};

pub(super) use anchors::*;
pub(super) use directives::*;
pub(super) use vars::*;

static BIBTEX_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)@[A-Za-z]+\s*\{\s*([A-Za-z0-9_.-]+)\s*,").expect("bibtex entry pattern")
});

pub(super) fn respond(id: Option<Value>, result: Value) -> Vec<Value> {
    match id {
        Some(id) => vec![json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        })],
        None => Vec::new(),
    }
}

pub(super) fn invalid_params(id: Option<Value>, message: &str) -> Vec<Value> {
    match id {
        Some(id) => vec![json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32602,
                "message": message
            }
        })],
        None => Vec::new(),
    }
}

pub(super) fn text_doc_position(params: &Value) -> Option<(&str, Position)> {
    let uri = params
        .get("textDocument")
        .and_then(|d| d.get("uri"))
        .and_then(Value::as_str)?;
    let position = serde_json::from_value(params.get("position")?.clone()).ok()?;
    Some((uri, position))
}

pub(super) fn span_contains(span: &TextSpan, offset: usize) -> bool {
    span.start <= offset && offset <= span.end
}

pub(super) fn is_unclosed_prefix(prefix: &str, open: &str, closers: &[&str]) -> bool {
    let Some(pos) = prefix.rfind(open) else {
        return false;
    };
    let tail = &prefix[pos + open.len()..];
    !closers.iter().any(|closer| tail.contains(closer))
}

pub(super) fn is_citation_context(prefix: &str) -> bool {
    let Some(open) = prefix.rfind('[') else {
        return false;
    };
    let tail = &prefix[open + 1..];
    if tail.contains(']') {
        return false;
    }
    let Some(at_pos) = tail.rfind('@') else {
        return false;
    };
    let before_at = &tail[..at_pos];
    let after_at = &tail[at_pos + 1..];
    (before_at.is_empty() || before_at.trim_end().ends_with(';'))
        && after_at
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

pub(super) fn is_crossref_context(prefix: &str) -> bool {
    let Some(at_pos) = prefix.rfind('@') else {
        return false;
    };
    if at_pos > 0 {
        let prev = prefix[..at_pos].chars().next_back().unwrap_or(' ');
        if prev == '[' || prev.is_alphanumeric() {
            return false;
        }
    }
    let after = &prefix[at_pos + 1..];
    after
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
}

pub(super) fn extract_bibtex_keys(source: &str, detail: &str, out: &mut BTreeMap<String, String>) {
    for caps in BIBTEX_ENTRY.captures_iter(source) {
        out.entry(caps[1].to_owned())
            .or_insert_with(|| detail.to_owned());
    }
}

pub(super) fn extract_csl_keys(source: &str, detail: &str, out: &mut BTreeMap<String, String>) {
    let Ok(val) = serde_json::from_str::<Value>(source) else {
        return;
    };
    let entries = if let Some(arr) = val.as_array() {
        arr.as_slice()
    } else if let Some(arr) = val.get("items").and_then(Value::as_array) {
        arr.as_slice()
    } else {
        return;
    };
    for entry in entries {
        if let Some(id) = entry.get("id").and_then(Value::as_str) {
            let title = entry
                .get("title")
                .and_then(Value::as_str)
                .map_or_else(|| detail.to_owned(), |t| format!("{detail}: {t}"));
            out.entry(id.to_owned()).or_insert(title);
        }
    }
}

pub(super) fn citation_keys_from_raw(raw: &str) -> Vec<&str> {
    raw.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .map_or_else(Vec::new, |inner| {
            inner
                .split(';')
                .filter_map(|part| {
                    let key = part.trim().strip_prefix('@')?;
                    Some(key.split(',').next().unwrap_or(key).trim())
                })
                .collect()
        })
}

pub(super) fn extract_initialize_roots(params: &Value) -> Vec<PathBuf> {
    if let Some(folders) = params.get("workspaceFolders").and_then(Value::as_array) {
        let paths: Vec<PathBuf> = folders
            .iter()
            .filter_map(|folder| folder.get("uri").and_then(Value::as_str))
            .filter_map(uri_to_path)
            .collect();
        if !paths.is_empty() {
            return paths;
        }
    }
    if let Some(root_path) = params
        .get("rootUri")
        .and_then(Value::as_str)
        .and_then(uri_to_path)
    {
        return vec![root_path];
    }
    if let Some(root_path) = params.get("rootPath").and_then(Value::as_str) {
        return vec![PathBuf::from(root_path)];
    }
    Vec::new()
}

pub(super) fn parse_folder_paths(value: Option<&Value>) -> Vec<PathBuf> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("uri").and_then(Value::as_str))
                .filter_map(uri_to_path)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn code_action_params(params: &Value) -> Option<(&str, Range, Option<Vec<String>>)> {
    let uri = params
        .get("textDocument")
        .and_then(|d| d.get("uri"))
        .and_then(Value::as_str)?;
    let range = serde_json::from_value(params.get("range")?.clone()).ok()?;
    let only = params
        .get("context")
        .and_then(|c| c.get("only"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        });
    Some((uri, range, only))
}

pub(super) fn extract_target_tokens_from_source(
    source: &str,
    out: &mut std::collections::BTreeSet<String>,
) {
    crate::cli_support::paths::extract_target_tokens_from_source(source, out);
}

pub(super) fn parse_code_fence_opener(trimmed: &str) -> Option<(u8, usize, &str)> {
    let fc = *trimmed.as_bytes().first()?;
    if fc != b'`' && fc != b'~' {
        return None;
    }
    let width = trimmed.bytes().take_while(|&b| b == fc).count();
    if width < 3 {
        return None;
    }
    let after = trimmed[width..].trim();
    if fc == b'`' && after.contains('`') {
        return None;
    }
    let lang = after.split_whitespace().next().unwrap_or("");
    Some((fc, width, lang))
}

#[cfg(test)]
mod tests {
    use super::{collect_include_spans, placeholder_at};

    #[test]
    fn placeholder_at_stays_on_current_line_and_handles_unicode() {
        let mut doc = String::from("Plain line {{alpha}}\n");
        for i in 0..200 {
            doc.push_str(&format!("Other {{var_{i}}}\n"));
        }
        doc.push_str("日本語 {{vars.title}} suffix\n");
        let off = doc.find("vars.title").unwrap() + 2;
        let (span, key, has_prefix) = placeholder_at(&doc, off).expect("finds line placeholder");
        assert_eq!(&doc[span], "{{vars.title}}");
        assert_eq!(key, "vars.title");
        assert!(has_prefix);

        let no_brace_off = doc.find("Plain line").unwrap();
        assert_eq!(placeholder_at(&doc, no_brace_off), None);
    }

    #[test]
    fn collect_include_spans_fast_paths_and_handles_quoted_directives() {
        assert!(collect_include_spans("Plain markdown without directives\n").is_empty());
        let src = "::: include \"partials/one.md\"\n\nInline {{include:two.md}} end\n";
        let spans = collect_include_spans(src);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].0, "partials/one.md");
        assert_eq!(&src[spans[0].1..spans[0].2], "partials/one.md");
        assert_eq!(spans[1].0, "two.md");
        assert_eq!(&src[spans[1].1..spans[1].2], "two.md");
    }
}

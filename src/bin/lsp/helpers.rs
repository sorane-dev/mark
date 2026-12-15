// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::LazyLock,
};

use regex::Regex;
use serde_json::{Value, json};
use sorane_mark::{DocumentAnalysis, TextSpan};

use super::{
    utf16::{Position, Range, Utf16Index},
    workspace::{WorkspaceDoc, doc_title, percent_decode, uri_to_path},
};

static BIBTEX_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)@[A-Za-z]+\s*\{\s*([A-Za-z0-9_.-]+)\s*,").expect("bibtex entry pattern")
});
static VAR_PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{[ \t]*([^\s{}:]+)[ \t]*\}\}").expect("var pattern"));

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

pub(super) fn flatten_vars(value: &Value, prefix: String, out: &mut Vec<(String, String)>) {
    let Some(obj) = value.as_object() else {
        return;
    };
    for (key, child) in obj {
        let next = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match child {
            Value::Object(_) => flatten_vars(child, next, out),
            Value::String(s) if !s.contains(['\r', '\n']) => out.push((next, s.clone())),
            Value::Number(n) => out.push((next, n.to_string())),
            Value::Bool(b) => out.push((next, if *b { "true" } else { "false" }.into())),
            _ => {}
        }
    }
}

pub(super) fn lookup_var(vars: &Value, key: &str) -> Option<String> {
    let path = key.strip_prefix("vars.").unwrap_or(key);
    let value = path
        .split('.')
        .try_fold(vars, |node, part| node.as_object()?.get(part))?;
    match value {
        Value::String(s) if !s.contains(['\r', '\n']) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "true" } else { "false" }.into()),
        _ => None,
    }
}

pub(super) fn placeholder_at(
    text: &str,
    offset: usize,
) -> Option<(std::ops::Range<usize>, &str, bool)> {
    for caps in VAR_PLACEHOLDER.captures_iter(text) {
        let whole = caps.get(0)?;
        if whole.start() <= offset && offset <= whole.end() {
            let key = caps.get(1)?.as_str();
            return Some((whole.range(), key, key.starts_with("vars.")));
        }
    }
    None
}

pub(super) fn find_var_definition_span(text: &str, key: &str) -> (usize, usize) {
    let path = key.strip_prefix("vars.").unwrap_or(key);
    let parts: Vec<&str> = path.split('.').collect();
    let fm_end = front_matter_end(text).unwrap_or(0);
    let fm = &text[..fm_end];

    let mut search_from = 0usize;
    let mut found = None;
    for part in std::iter::once("vars").chain(parts) {
        if let Some(pos) = find_key_line(fm, search_from, part) {
            search_from = pos + part.len();
            found = Some((pos, pos + part.len()));
        } else {
            break;
        }
    }
    found.unwrap_or((0, fm.lines().next().map_or(0, str::len)))
}

pub(super) fn front_matter_end(text: &str) -> Option<usize> {
    let mut offset = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let first_line = text[offset..].split_inclusive('\n').next()?;
    let trimmed = first_line.trim_end_matches(['\r', '\n']);
    let close = match trimmed {
        "---" => &["---", "..."][..],
        "+++" => &["+++"][..],
        _ => return None,
    };
    offset += first_line.len();
    for line in text[offset..].split_inclusive('\n') {
        let end = offset + line.len();
        if close.contains(&line.trim_end_matches(['\r', '\n'])) {
            return Some(end);
        }
        offset = end;
    }
    None
}

pub(super) fn find_key_line(fm: &str, search_from: usize, key: &str) -> Option<usize> {
    let mut offset = 0usize;
    for line in fm.split_inclusive('\n') {
        let line_end = offset + line.len();
        if line_end > search_from {
            let trimmed = line.trim_start();
            let indent = line.len() - trimmed.len();
            if let Some(after) = trimmed.strip_prefix(key) {
                let after_ws = after.trim_start();
                if after_ws.starts_with(':') || after_ws.starts_with('=') {
                    return Some(offset + indent);
                }
            } else if let Some(table) = trimmed.strip_prefix('[')
                && let Some(header) = table.split(']').next()
                && header.split('.').any(|seg| seg.trim() == key)
            {
                return Some(offset + indent);
            }
        }
        offset = line_end;
    }
    None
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

pub(super) fn find_anchor_span(analysis: &DocumentAnalysis, raw_target: &str) -> Option<TextSpan> {
    let decoded = percent_decode(raw_target);
    for candidate in [raw_target, decoded.as_str()] {
        if let Some(heading) = analysis.headings.iter().find(|h| h.id == candidate) {
            return Some(heading.span.clone());
        }
        if let Some(label) = analysis.labels.iter().find(|l| l.id == candidate) {
            return Some(label.span.clone());
        }
        if let Some(num) = candidate
            .strip_prefix("sorane-fn-")
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|&n| n >= 1)
            && let Some(span) = ordered_footnote_def(analysis, num - 1)
        {
            return Some(span);
        }
    }
    None
}

pub(super) fn ordered_footnote_def(analysis: &DocumentAnalysis, idx: usize) -> Option<TextSpan> {
    let mut ordered: Vec<&sorane_mark::AnalyzedFootnote> = analysis.footnotes.iter().collect();
    ordered.sort_by_key(|f| {
        let first_ref = f.references.first().map_or(usize::MAX, |s| s.start);
        let first_def = f.defined.first().map_or(usize::MAX, |s| s.start);
        (first_ref, first_def)
    });
    ordered.get(idx)?.defined.first().cloned()
}

pub(super) fn describe_anchor(analysis: &DocumentAnalysis, raw_target: &str) -> Option<String> {
    let decoded = percent_decode(raw_target);
    for candidate in [raw_target, decoded.as_str()] {
        if let Some(heading) = analysis.headings.iter().find(|h| h.id == candidate) {
            return Some(format!(
                "**Heading (h{})**: {} (`#{}`)\n\nLine {}",
                heading.level, heading.text, heading.id, heading.span.line
            ));
        }
        if let Some(label) = analysis.labels.iter().find(|l| l.id == candidate) {
            return Some(format!(
                "**Label**: `{}`\n\nLine {}",
                label.id, label.span.line
            ));
        }
    }
    None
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

pub(super) fn collect_anchor_completions(
    analysis: &DocumentAnalysis,
    file_prefix: Option<&str>,
    items: &mut Vec<Value>,
) {
    let mut seen = HashSet::new();
    for heading in &analysis.headings {
        if seen.insert(heading.id.clone()) {
            let detail = match file_prefix {
                Some(path) => format!("{path}: h{}: {}", heading.level, heading.text),
                None => format!("h{}: {}", heading.level, heading.text),
            };
            items.push(json!({
                "label": heading.id,
                "kind": 18,
                "detail": detail
            }));
        }
    }
    for label in &analysis.labels {
        if seen.insert(label.id.clone()) {
            let detail = match file_prefix {
                Some(path) => format!("{path}: label"),
                None => "label".to_owned(),
            };
            items.push(json!({
                "label": label.id,
                "kind": 18,
                "detail": detail
            }));
        }
    }
}

pub(super) fn find_workspace_anchor(analysis: &DocumentAnalysis, frag: &str) -> Option<TextSpan> {
    find_anchor_span(analysis, frag).or_else(|| {
        let decoded = percent_decode(frag);
        analysis
            .headings
            .iter()
            .find(|h| h.text.eq_ignore_ascii_case(frag) || h.text.eq_ignore_ascii_case(&decoded))
            .map(|h| h.span.clone())
    })
}

pub(super) fn doc_target_location(doc: &WorkspaceDoc, frag: Option<&str>) -> Value {
    let range = if let Some(frag) = frag
        && let Some(analysis) = &doc.analysis
        && let Some(span) = find_workspace_anchor(analysis, frag)
    {
        Utf16Index::new(&doc.text).span_to_range(span.start, span.end)
    } else {
        Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end: Position {
                line: 0,
                character: 0,
            },
        }
    };
    json!({
        "uri": doc.uri,
        "range": range
    })
}

pub(super) fn describe_workspace_target(doc: &WorkspaceDoc, frag: Option<&str>) -> String {
    let title = doc_title(doc);
    let mut md = match title {
        Some(title) => format!("**{title}** (`{}`)", doc.rel_path),
        None => format!("`{}`", doc.rel_path),
    };
    if let Some(frag) = frag {
        let detail = doc.analysis.as_ref().and_then(|analysis| {
            describe_anchor(analysis, frag).or_else(|| {
                let decoded = percent_decode(frag);
                analysis
                    .headings
                    .iter()
                    .find(|h| {
                        h.text.eq_ignore_ascii_case(frag) || h.text.eq_ignore_ascii_case(&decoded)
                    })
                    .map(|h| {
                        format!(
                            "**Heading (h{})**: {} (`#{}`)\n\nLine {}",
                            h.level, h.text, h.id, h.span.line
                        )
                    })
            })
        });
        match detail {
            Some(info) => md.push_str(&format!("\n\n{info}")),
            None => md.push_str(&format!("\n\nTarget fragment: `#{frag}`")),
        }
    }
    md
}

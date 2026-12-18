// SPDX-License-Identifier: MIT OR Apache-2.0

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

static VAR_PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{[ \t]*([^\s{}:]+)[ \t]*\}\}").expect("var pattern"));

pub(in crate::lsp) fn flatten_vars(value: &Value, prefix: String, out: &mut Vec<(String, String)>) {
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

pub(in crate::lsp) fn lookup_var(vars: &Value, key: &str) -> Option<String> {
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

pub(in crate::lsp) fn placeholder_at(
    text: &str,
    offset: usize,
) -> Option<(std::ops::Range<usize>, &str, bool)> {
    let clamped = text.floor_char_boundary(offset);
    let line_start = text[..clamped].rfind(['\r', '\n']).map_or(0, |pos| pos + 1);
    let line_end = text[clamped..]
        .find(['\r', '\n'])
        .map_or(text.len(), |pos| clamped + pos);
    let line = &text[line_start..line_end];
    if !line.contains("{{") {
        return None;
    }
    let rel = clamped - line_start;
    for caps in VAR_PLACEHOLDER.captures_iter(line) {
        let whole = caps.get(0)?;
        if whole.start() <= rel && rel <= whole.end() {
            let key = caps.get(1)?.as_str();
            return Some((
                line_start + whole.start()..line_start + whole.end(),
                key,
                key.starts_with("vars."),
            ));
        }
    }
    None
}

pub(in crate::lsp) fn find_var_definition_span(text: &str, key: &str) -> (usize, usize) {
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

pub(in crate::lsp) fn front_matter_end(text: &str) -> Option<usize> {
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

pub(in crate::lsp) fn find_key_line(fm: &str, search_from: usize, key: &str) -> Option<usize> {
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

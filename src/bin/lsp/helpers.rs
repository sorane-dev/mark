// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::LazyLock,
};

use regex::Regex;
use serde_json::{Value, json};
use sorane_mark::{DocumentAnalysis, PolicyItem, TextSpan};

use super::{
    utf16::{Position, Range},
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
    let mut clamped = offset.min(text.len());
    while clamped > 0 && !text.is_char_boundary(clamped) {
        clamped -= 1;
    }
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
        doc.utf16_index().span_to_range(span.start, span.end)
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

fn open_fence_before<'a>(text: &'a str, limit: usize) -> Option<(u8, usize, &'a str)> {
    let mut open: Option<(u8, usize, &'a str)> = None;
    for line in text[..limit].split_inclusive('\n') {
        let trimmed = line.trim_start();
        if let Some((marker, min_len, _)) = open {
            let run = trimmed.bytes().take_while(|&b| b == marker).count();
            if run >= min_len && trimmed[run..].trim().is_empty() {
                open = None;
            }
        } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = trimmed.as_bytes()[0];
            let len = trimmed.bytes().take_while(|&b| b == marker).count();
            let lang = trimmed[len..].split_whitespace().next().unwrap_or("");
            open = Some((marker, len, lang));
        }
    }
    open
}

pub(super) fn is_policy_refs_body_context(text: &str, cursor: usize) -> bool {
    let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
    let trimmed = text[line_start..cursor].trim_start();
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        return false;
    }
    matches!(
        open_fence_before(text, line_start),
        Some((_, _, "policy-refs"))
    )
}

pub(super) fn policy_ref_id_at(text: &str, cursor: usize) -> Option<(String, usize, usize)> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
    let line_end = text[cursor..]
        .find('\n')
        .map_or(text.len(), |pos| cursor + pos);
    let raw_line = &text[line_start..line_end];
    let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
    let Some((marker, min_len, "policy-refs")) = open_fence_before(text, line_start) else {
        return None;
    };
    let trimmed_start = line.trim_start();
    let run = trimmed_start.bytes().take_while(|&b| b == marker).count();
    if run >= min_len && trimmed_start[run..].trim().is_empty() {
        return None;
    }

    let mut rel = line.len() - trimmed_start.len();
    if line[rel..].starts_with('-') {
        let after_dash = &line[rel + 1..];
        if after_dash.is_empty() || after_dash.starts_with(char::is_whitespace) {
            rel += 1;
            rel += after_dash.len() - after_dash.trim_start().len();
        }
    }
    let slice = &line[rel..];
    if slice.is_empty() || slice.starts_with('#') || slice.starts_with("refs:") {
        return None;
    }
    let mut tok_base = rel;
    let slice = if let Some(after_id) = slice.strip_prefix("id:") {
        let ws = after_id.len() - after_id.trim_start().len();
        tok_base += 3 + ws;
        after_id.trim_start()
    } else {
        slice
    };
    if slice.is_empty() || slice.starts_with('#') {
        return None;
    }
    let quote = slice.as_bytes()[0];
    let (tok_start, tok_end) = if quote == b'"' || quote == b'\'' {
        let close = slice[1..].find(quote as char)?;
        (tok_base + 1, tok_base + 1 + close)
    } else {
        let end = slice
            .find(|c: char| c.is_ascii_whitespace() || c == '#')
            .unwrap_or(slice.len());
        (tok_base, tok_base + end)
    };
    if tok_start >= tok_end {
        return None;
    }
    let candidate = &line[tok_start..tok_end];
    if candidate.ends_with(':') {
        return None;
    }
    let rel_cursor = cursor.saturating_sub(line_start);
    if rel_cursor <= tok_end && cursor <= line_start + line.len() {
        Some((
            candidate.to_owned(),
            line_start + tok_start,
            line_start + tok_end,
        ))
    } else {
        None
    }
}

pub(super) fn include_completion_context(prefix: &str) -> Option<&str> {
    if let Some(pos) = prefix.rfind("{{")
        && (pos == 0 || prefix.as_bytes()[pos - 1] != b'\\')
        && !prefix[pos..].contains("}}")
    {
        let after = prefix[pos + 2..].trim_start();
        if let Some(rest) = after.strip_prefix("include:") {
            let partial = rest.trim_start();
            if !partial.contains(char::is_whitespace) {
                return Some(partial);
            }
        }
    }
    let trimmed = prefix.trim_start();
    if let Some(after_colons) = trimmed.strip_prefix(":::") {
        let rest = after_colons.trim_start_matches(':').trim_start();
        if let Some(after_kw) = rest.strip_prefix("include")
            && after_kw.chars().next().is_some_and(char::is_whitespace)
        {
            let partial = after_kw.trim_start();
            if !partial.contains(char::is_whitespace) {
                return Some(partial);
            }
        }
    }
    None
}

pub(super) fn include_target_at(text: &str, cursor: usize) -> Option<(String, usize, usize)> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
    if open_fence_before(text, line_start).is_some() {
        return None;
    }
    let line_end = text[cursor..]
        .find('\n')
        .map_or(text.len(), |pos| cursor + pos);
    let raw_line = &text[line_start..line_end];
    let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);

    let leading = line.len() - line.trim_start().len();
    if line[leading..].starts_with(":::") {
        let mut idx = leading + 3;
        while idx < line.len() && line.as_bytes()[idx] == b':' {
            idx += 1;
        }
        while idx < line.len() && line.as_bytes()[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if line[idx..].starts_with("include") {
            let after_kw = idx + "include".len();
            if after_kw < line.len() && line.as_bytes()[after_kw].is_ascii_whitespace() {
                let mut path_start = after_kw;
                while path_start < line.len() && line.as_bytes()[path_start].is_ascii_whitespace() {
                    path_start += 1;
                }
                let path_end = line[path_start..]
                    .find(char::is_whitespace)
                    .map_or(line.len(), |p| path_start + p);
                if path_start < path_end {
                    let abs_start = line_start + path_start;
                    let abs_end = line_start + path_end;
                    if cursor >= abs_start && cursor <= abs_end {
                        return Some((line[path_start..path_end].to_owned(), abs_start, abs_end));
                    }
                }
            }
        }
    }

    let mut scan = 0usize;
    while let Some(rel_open) = line[scan..].find("{{") {
        let open = scan + rel_open;
        if open > 0 && line.as_bytes()[open - 1] == b'\\' {
            scan = open + 2;
            continue;
        }
        let Some(rel_close) = line[open + 2..].find("}}") else {
            break;
        };
        let close = open + 2 + rel_close;
        let inner = &line[open + 2..close];
        let trimmed_ws = inner.len() - inner.trim_start().len();
        if let Some(after_inc) = inner[trimmed_ws..].strip_prefix("include:") {
            let ws_after = after_inc.len() - after_inc.trim_start().len();
            let path_trimmed = after_inc.trim();
            if !path_trimmed.is_empty() && !path_trimmed.contains(char::is_whitespace) {
                let path_start = open + 2 + trimmed_ws + "include:".len() + ws_after;
                let path_end = path_start + path_trimmed.len();
                if cursor >= line_start + open && cursor <= line_start + close + 2 {
                    return Some((
                        path_trimmed.to_owned(),
                        line_start + path_start,
                        line_start + path_end,
                    ));
                }
            }
        }
        scan = close + 2;
    }

    None
}

pub(super) fn target_directive_completion_context(prefix: &str) -> Option<&str> {
    let trimmed = prefix.trim_start();
    let after_colons = trimmed.strip_prefix(":::")?;
    let rest = after_colons.trim_start_matches(':').trim_start();
    let after_kw = ["only", "exclude", "target"].iter().find_map(|kw| {
        if rest
            .get(..kw.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(kw))
            && rest
                .as_bytes()
                .get(kw.len())
                .is_some_and(|&b| matches!(b, b' ' | b'\t' | b'['))
        {
            rest.get(kw.len()..)
        } else {
            None
        }
    })?;
    let args = after_kw.trim_start();
    let partial = args
        .rsplit(|c: char| c == ',' || c.is_ascii_whitespace() || c == '[')
        .next()
        .unwrap_or(args);
    Some(partial)
}

pub(super) fn directive_name_completion_context(prefix: &str) -> Option<&str> {
    let trimmed = prefix.trim_start();
    let after_colons = trimmed.strip_prefix(":::")?.trim_start_matches(':');
    let partial = after_colons.trim_start();
    if partial
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '[' | '{'))
    {
        return None;
    }
    Some(partial)
}

pub(super) fn directive_hover_at(
    text: &str,
    cursor: usize,
) -> Option<(&'static str, usize, usize)> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
    if open_fence_before(text, line_start).is_some() {
        return None;
    }
    let line_end = text[cursor..]
        .find('\n')
        .map_or(text.len(), |pos| cursor + pos);
    let raw_line = &text[line_start..line_end];
    let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
    let leading = line.len() - line.trim_start().len();
    if !line[leading..].starts_with(":::") {
        return None;
    }
    let mut idx = leading + 3;
    while idx < line.len() && line.as_bytes()[idx] == b':' {
        idx += 1;
    }
    while idx < line.len() && line.as_bytes()[idx].is_ascii_whitespace() {
        idx += 1;
    }
    if idx >= line.len() {
        return None;
    }
    let kw_rel_end = line[idx..]
        .find(|c: char| c.is_ascii_whitespace() || c == '[')
        .unwrap_or(line.len() - idx);
    let kw_end = idx + kw_rel_end;
    let abs_start = line_start + leading;
    let abs_end = line_start + kw_end;
    if cursor < abs_start || cursor > abs_end {
        return None;
    }
    let kw = line[idx..kw_end].to_ascii_lowercase();
    let doc = match kw.as_str() {
        "only" | "target" => {
            "**Target conditional block (`:::only`)**\n\nRenders inner content only when at least one listed target is active in `RenderOptions.targets` or front matter `targets:`."
        }
        "exclude" => {
            "**Target exclusion block (`:::exclude`)**\n\nOmits inner content when any listed target is active in `RenderOptions.targets` or front matter `targets:`."
        }
        "slide-only" | "slides-only" => {
            "**Slide edition block (`:::slide-only`)**\n\nIncluded only when targeting `slides` or `pptx` editions (omitted from `doc`, `handout`, `full`, and `list`)."
        }
        "summary-only" => {
            "**Summary edition block (`:::summary-only`)**\n\nIncluded only when the `summary` target is active."
        }
        "rag-only" => {
            "**RAG edition block (`:::rag-only`)**\n\nIncluded only when the `rag` target is active."
        }
        "include" => {
            "**Markdown include directive (`:::include`)**\n\nExpands the referenced Markdown snippet (stripping its front matter) before parsing."
        }
        "notes" | "speaker-notes" => {
            "**Speaker notes container (`:::notes`)**\n\nHidden from standard outputs unless `preserve_speaker_notes` is enabled."
        }
        "handout" | "doc-only" => {
            "**Handout container (`:::handout`)**\n\nKept in document/handout builds and omitted in `slides`/`pptx`-only editions."
        }
        "internal-only" => {
            "**Internal edition block (`:::internal-only`)**\n\nIncluded only for the `internal` audience edition and omitted from `external` outputs."
        }
        "redacted" => {
            "**Redacted block (`:::redacted`)**\n\nShown in `internal` editions and replaced with `[REDACTED]` in `external` outputs."
        }
        "instructor-only" => {
            "**Instructor edition block (`:::instructor-only`)**\n\nIncluded only when `manual_profile = \"instructor\"` and omitted for `student`."
        }
        "answer" => {
            "**Exercise answer block (`:::answer`)**\n\nShown in `instructor` editions and replaced with an answer blank for `student`."
        }
        "tabs" => {
            "**CSS-only tab group (`:::tabs`)**\n\nGroups `:::tab[Label]` panels using zero-JS radio controls; expands all panels for print/PDF."
        }
        "tab" => {
            "**Tab panel (`:::tab`)**\n\nMust appear inside `:::tabs`. Supports `:::tab[Label] active` or `:::tab[Label] default`."
        }
        "steps" => {
            "**Step-by-step guide (`:::steps`)**\n\nNumbers top-level ordered list items or headings with step badges and a visual timeline rail."
        }
        "columns" => {
            "**Multi-column grid (`:::columns`)**\n\nArranges `:::column` blocks or `:::columnbreak` sections horizontally (`cols=2|3|4`, `ratio=2:1|1:2|...`, `align=start|center|stretch`)."
        }
        "column" => {
            "**Column item (`:::column`)**\n\nExplicit column container inside `:::columns`."
        }
        "columnbreak" => {
            "**Column break (`:::columnbreak`)**\n\nSplits content into adjacent columns inside `:::columns`."
        }
        "cards" => {
            "**Card grid (`:::cards`)**\n\nResponsive grid of `:::card[Title]` panels (optional `2|3|4` or `cols=`)."
        }
        "card" => "**Card panel (`:::card`)**\n\nCard item with optional title inside `:::cards`.",
        "lead" => {
            "**Lead paragraph (`:::lead`)**\n\nEmphasizes introductory prose or slide hero statements with larger typography."
        }
        "center" => {
            "**Centered container (`:::center`)**\n\nCenters text and block figures cleanly without inline CSS."
        }
        "align" => {
            "**Alignment container (`:::align`)**\n\nSets block alignment (`left`, `center`, or `right`)."
        }
        "details" => {
            "**Collapsible disclosure (`:::details`)**\n\nRenders a `<details><summary>` disclosure block (content remains in HTML/searchable)."
        }
        "toc" => {
            "**Table of contents (`:::toc`)**\n\nInserts a generated table of contents linked to document heading IDs (`depth=N` optional)."
        }
        "bibliography" => {
            "**Bibliography placement (`:::bibliography`)**\n\nPlaces resolved citations at this position instead of the end of the document."
        }
        _ => return None,
    };
    Some((doc, abs_start, abs_end))
}

pub(super) fn format_policy_hover(item: &PolicyItem, source_label: Option<&str>) -> String {
    let mut md = format!("**Policy `{}`**: {}", item.id, item.title);
    if let Some(source) = source_label {
        md.push_str(&format!(" (`{source}`)"));
    }
    if let Some(brief) = &item.brief {
        md.push_str(&format!("\n\n{brief}"));
    } else if let Some(first) = item.overview.first() {
        md.push_str(&format!("\n\n{first}"));
    }
    let mut details = Vec::new();
    if let Some(pillar) = &item.pillar {
        details.push(format!("- Pillar: {pillar}"));
    }
    if let Some(category) = &item.category {
        details.push(format!("- Category: {category}"));
    }
    if let Some(lead) = &item.lead_ministry {
        details.push(format!("- Lead: {lead}"));
    }
    if let Some(deadline) = &item.deadline {
        details.push(format!("- Deadline: {deadline}"));
    }
    if !item.tags.is_empty() {
        details.push(format!("- Tags: {}", item.tags.join(", ")));
    }
    if !details.is_empty() {
        md.push_str(&format!("\n\n{}", details.join("\n")));
    }
    md
}

pub(super) fn extract_target_tokens_from_source(
    source: &str,
    out: &mut std::collections::BTreeSet<String>,
) {
    let mut fence_char: Option<u8> = None;
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(fc) = fence_char {
            if trimmed.bytes().take_while(|&b| b == fc).count() >= 3
                && trimmed.bytes().all(|b| b == fc || b.is_ascii_whitespace())
            {
                fence_char = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            fence_char = Some(b'`');
            continue;
        }
        if trimmed.starts_with("~~~") {
            fence_char = Some(b'~');
            continue;
        }
        let Some(after) = trimmed.strip_prefix(":::") else {
            continue;
        };
        let info = after.trim_start_matches(':').trim();
        if info.is_empty() {
            continue;
        }
        let lower = info.to_ascii_lowercase();
        if matches!(lower.as_str(), "slide-only" | "slides-only") {
            out.insert("slides".into());
            out.insert("pptx".into());
            continue;
        }
        if lower == "summary-only" {
            out.insert("summary".into());
            continue;
        }
        if lower == "rag-only" {
            out.insert("rag".into());
            continue;
        }
        let rest = ["only", "target", "exclude"].iter().find_map(|kw| {
            if info
                .get(..kw.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(kw))
                && info
                    .as_bytes()
                    .get(kw.len())
                    .is_some_and(|&b| matches!(b, b' ' | b'\t' | b'['))
            {
                info.get(kw.len()..).map(str::trim)
            } else {
                None
            }
        });
        let Some(rest) = rest else {
            continue;
        };
        let inner = if let Some(bracketed) = rest.strip_prefix('[') {
            match bracketed.find(']') {
                Some(end) if bracketed[end + 1..].trim().is_empty() => &bracketed[..end],
                _ => continue,
            }
        } else {
            rest
        };
        for tok in inner.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
            let norm = tok.trim().to_ascii_lowercase();
            if !norm.is_empty() {
                out.insert(norm);
            }
        }
    }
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

pub(super) fn collect_include_spans(text: &str) -> Vec<(String, usize, usize)> {
    if !text.contains(":::") && !text.contains("include:") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0usize;
    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start();
        if let Some((fc, width)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some((fc, width, _)) = parse_code_fence_opener(trimmed) {
            fence = Some((fc, width));
            continue;
        }
        if trimmed.starts_with(":::") {
            let leading = line.len() - trimmed.len();
            let mut idx = leading + 3;
            while idx < line.len() && line.as_bytes()[idx] == b':' {
                idx += 1;
            }
            while idx < line.len() && line.as_bytes()[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if let Some(after) = line[idx..].strip_prefix("include")
                && after.chars().next().is_some_and(char::is_whitespace)
            {
                let mut p_start = idx + "include".len();
                while p_start < line.len() && line.as_bytes()[p_start].is_ascii_whitespace() {
                    p_start += 1;
                }
                let raw_tail = &line[p_start..];
                let trimmed_tail = raw_tail.trim_end();
                let unquoted = trimmed_tail.trim_matches(|c| c == '"' || c == '\'').trim();
                let path = if trimmed_tail.starts_with(['"', '\'']) {
                    unquoted
                } else {
                    trimmed_tail
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_matches(|c| c == '"' || c == '\'')
                };
                if !path.is_empty()
                    && let Some(rel) = raw_tail.find(path)
                {
                    let span_start = line_start + p_start + rel;
                    out.push((path.to_owned(), span_start, span_start + path.len()));
                }
            }
            continue;
        }
        let mut scan = 0usize;
        while let Some(rel) = line[scan..].find("{{") {
            let open = scan + rel;
            if open > 0 && line.as_bytes()[open - 1] == b'\\' {
                scan = open + 2;
                continue;
            }
            let Some(rel_close) = line[open + 2..].find("}}") else {
                break;
            };
            let close = open + 2 + rel_close;
            let inner = &line[open + 2..close];
            let trimmed_ws = inner.len() - inner.trim_start().len();
            if let Some(after_inc) = inner[trimmed_ws..].strip_prefix("include:") {
                let ws_after = after_inc.len() - after_inc.trim_start().len();
                let path = after_inc.trim();
                if !path.is_empty() && !path.contains(char::is_whitespace) {
                    let start = line_start + open + 2 + trimmed_ws + "include:".len() + ws_after;
                    out.push((path.to_owned(), start, start + path.len()));
                }
            }
            scan = close + 2;
        }
    }
    out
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

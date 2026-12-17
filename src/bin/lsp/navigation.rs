// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::LazyLock,
};

use regex::Regex;
use serde_json::{Value, json};
use sorane_mark::{
    Audience, DocumentAnalysis, LinkKind, RenderOptions, analyze, extract_policies_from_fences,
};

use super::{
    helpers::{
        find_var_definition_span, include_target_at, lookup_var, placeholder_at, policy_ref_id_at,
        span_contains,
    },
    utf16::{Position, Range, Utf16Index},
    workspace::{WorkspaceIndex, doc_title},
};

static VAR_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{[ \t]*([^\s{}:]+)[ \t]*\}\}").expect("var token regex"));
static CROSSREF_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"@((?:fig|tbl|eq|sec|policy):[A-Za-z0-9_.-]+)").expect("crossref token regex")
});

enum SymbolTarget {
    Policy(String),
    Anchor { def_uri: String, id: String },
    Var { uri: String, name: String },
    Include { target_uri: String },
}

struct DocEntry<'a> {
    uri: &'a str,
    text: &'a str,
    analysis: Option<DocumentAnalysis>,
}

fn collect_docs<'a>(
    open_docs: &'a HashMap<String, String>,
    workspace: &'a WorkspaceIndex,
    current_uri: &'a str,
    render_options: &RenderOptions,
) -> Vec<DocEntry<'a>> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for doc in workspace.docs() {
        seen.insert(doc.uri.clone());
        let text = open_docs
            .get(&doc.uri)
            .map_or(doc.text.as_str(), String::as_str);
        let analysis = if open_docs.contains_key(&doc.uri) {
            analyze(text, render_options).ok()
        } else {
            doc.analysis.clone()
        };
        out.push(DocEntry {
            uri: doc.uri.as_str(),
            text,
            analysis,
        });
    }
    if !seen.contains(current_uri)
        && let Some(text) = open_docs.get(current_uri)
    {
        out.push(DocEntry {
            uri: current_uri,
            text: text.as_str(),
            analysis: analyze(text, render_options).ok(),
        });
    }
    out
}

pub(super) fn references(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    position: Position,
    include_declaration: bool,
    render_options: &RenderOptions,
) -> Vec<Value> {
    let Some(text) = open_docs.get(uri) else {
        return Vec::new();
    };
    let index = Utf16Index::new(text);
    let cursor = index.position_to_byte(position);
    let analysis = analyze(text, render_options).ok();
    let Some(target) = detect_symbol_at(
        uri,
        text,
        cursor,
        analysis.as_ref(),
        workspace,
        render_options,
    ) else {
        return Vec::new();
    };

    let docs = collect_docs(open_docs, workspace, uri, render_options);
    let mut raw_locs: Vec<(String, usize, usize, bool)> = Vec::new();
    match target {
        SymbolTarget::Policy(policy_id) => {
            for doc in &docs {
                for (id, start, end, is_def) in collect_policy_occurrences(doc.text) {
                    if id == policy_id {
                        raw_locs.push((doc.uri.to_owned(), start, end, is_def));
                    }
                }
            }
        }
        SymbolTarget::Anchor { def_uri, id } => {
            if let Some(def_doc) = docs.iter().find(|d| d.uri == def_uri) {
                for (found_id, start, end, is_def) in collect_anchor_def_occurrences(def_doc.text) {
                    if found_id == id {
                        raw_locs.push((def_doc.uri.to_owned(), start, end, is_def));
                    }
                }
                for (start, end) in collect_same_file_anchor_refs(def_doc.text, &id) {
                    raw_locs.push((def_doc.uri.to_owned(), start, end, false));
                }
            }
            for doc in &docs {
                for (start, end) in collect_cross_file_anchor_refs(
                    doc.uri,
                    doc.text,
                    doc.analysis.as_ref(),
                    workspace,
                    &def_uri,
                    &id,
                ) {
                    raw_locs.push((doc.uri.to_owned(), start, end, false));
                }
            }
        }
        SymbolTarget::Var {
            uri: target_uri,
            name,
        } => {
            if let Some(doc) = docs.iter().find(|d| d.uri == target_uri) {
                for (start, end, is_def) in collect_var_occurrences(doc.text, &name, false) {
                    raw_locs.push((doc.uri.to_owned(), start, end, is_def));
                }
            }
        }
        SymbolTarget::Include { target_uri } => {
            for doc in &docs {
                for (inc_path, start, end) in collect_include_spans(doc.text) {
                    if let Some(resolved) = workspace.resolve_include(doc.uri, &inc_path)
                        && resolved.uri == target_uri
                    {
                        raw_locs.push((doc.uri.to_owned(), start, end, false));
                    }
                }
            }
        }
    }

    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (doc_uri, start, end, is_def) in raw_locs {
        if !include_declaration && is_def {
            continue;
        }
        if !seen.insert((doc_uri.clone(), start, end)) {
            continue;
        }
        let Some(doc_text) = docs
            .iter()
            .find(|d| d.uri == doc_uri)
            .map(|d| d.text)
            .or_else(|| open_docs.get(&doc_uri).map(String::as_str))
        else {
            continue;
        };
        let doc_idx = Utf16Index::new(doc_text);
        out.push(json!({
            "uri": doc_uri,
            "range": doc_idx.span_to_range(start, end)
        }));
    }
    out
}

pub(super) fn prepare_rename(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    position: Position,
    render_options: &RenderOptions,
) -> Option<Value> {
    let text = open_docs.get(uri)?;
    let index = Utf16Index::new(text);
    let cursor = index.position_to_byte(position);
    let analysis = analyze(text, render_options).ok();
    let target = detect_symbol_at(
        uri,
        text,
        cursor,
        analysis.as_ref(),
        workspace,
        render_options,
    )?;

    match target {
        SymbolTarget::Policy(id) => {
            let (start, end) = find_policy_token_at(text, cursor, &id)?;
            Some(json!({
                "range": index.span_to_range(start, end),
                "placeholder": id
            }))
        }
        SymbolTarget::Anchor { def_uri, id } => {
            let docs = collect_docs(open_docs, workspace, uri, render_options);
            let def_doc = docs.iter().find(|d| d.uri == def_uri)?;
            if !collect_anchor_def_occurrences(def_doc.text)
                .into_iter()
                .any(|(found_id, _, _, is_def)| is_def && found_id == id)
            {
                return None;
            }
            let (start, end) = find_anchor_token_at(
                uri,
                text,
                analysis.as_ref(),
                workspace,
                &def_uri,
                cursor,
                &id,
            )?;
            Some(json!({
                "range": index.span_to_range(start, end),
                "placeholder": id
            }))
        }
        SymbolTarget::Var { name, .. } => {
            if name.contains('.') {
                return None;
            }
            let (start, end) = find_var_token_at(text, cursor, &name)?;
            Some(json!({
                "range": index.span_to_range(start, end),
                "placeholder": name
            }))
        }
        SymbolTarget::Include { .. } => None,
    }
}

pub(super) fn rename(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    position: Position,
    new_name: &str,
    render_options: &RenderOptions,
) -> Result<Value, String> {
    let text = open_docs
        .get(uri)
        .ok_or_else(|| "unknown document".to_owned())?;
    let index = Utf16Index::new(text);
    let cursor = index.position_to_byte(position);
    let analysis = analyze(text, render_options).ok();
    let Some(target) = detect_symbol_at(
        uri,
        text,
        cursor,
        analysis.as_ref(),
        workspace,
        render_options,
    ) else {
        return Ok(Value::Null);
    };

    let docs = collect_docs(open_docs, workspace, uri, render_options);
    let mut edits_by_uri: BTreeMap<String, Vec<(usize, usize)>> = BTreeMap::new();

    match target {
        SymbolTarget::Policy(policy_id) => {
            validate_policy_id(new_name)?;
            for doc in &docs {
                for (id, start, end, _) in collect_policy_occurrences(doc.text) {
                    if id == policy_id {
                        edits_by_uri
                            .entry(doc.uri.to_owned())
                            .or_default()
                            .push((start, end));
                    }
                }
            }
        }
        SymbolTarget::Anchor { def_uri, id } => {
            validate_anchor_id(new_name)?;
            let Some(def_doc) = docs.iter().find(|d| d.uri == def_uri) else {
                return Ok(Value::Null);
            };
            let defs: Vec<_> = collect_anchor_def_occurrences(def_doc.text)
                .into_iter()
                .filter(|(found_id, _, _, is_def)| *is_def && found_id == &id)
                .collect();
            if defs.is_empty() {
                return Err("cannot rename auto-generated heading without explicit {#id}".into());
            }
            for (_, start, end, _) in defs {
                edits_by_uri
                    .entry(def_doc.uri.to_owned())
                    .or_default()
                    .push((start, end));
            }
            for (start, end) in collect_same_file_anchor_refs(def_doc.text, &id) {
                edits_by_uri
                    .entry(def_doc.uri.to_owned())
                    .or_default()
                    .push((start, end));
            }
            for doc in &docs {
                for (start, end) in collect_cross_file_anchor_refs(
                    doc.uri,
                    doc.text,
                    doc.analysis.as_ref(),
                    workspace,
                    &def_uri,
                    &id,
                ) {
                    edits_by_uri
                        .entry(doc.uri.to_owned())
                        .or_default()
                        .push((start, end));
                }
            }
        }
        SymbolTarget::Var {
            uri: target_uri,
            name,
        } => {
            if name.contains('.') {
                return Err("nested variable keys cannot be renamed inline".into());
            }
            validate_var_name(new_name)?;
            if let Some(doc) = docs.iter().find(|d| d.uri == target_uri) {
                for (start, end, _) in collect_var_occurrences(doc.text, &name, true) {
                    edits_by_uri
                        .entry(doc.uri.to_owned())
                        .or_default()
                        .push((start, end));
                }
            }
        }
        SymbolTarget::Include { .. } => {
            return Err("include targets cannot be renamed".into());
        }
    }

    let mut changes = serde_json::Map::new();
    for (doc_uri, mut spans) in edits_by_uri {
        let Some(doc_text) = docs
            .iter()
            .find(|d| d.uri == doc_uri)
            .map(|d| d.text)
            .or_else(|| open_docs.get(&doc_uri).map(String::as_str))
        else {
            continue;
        };
        spans.sort_unstable();
        spans.dedup();
        let mut filtered: Vec<(usize, usize)> = Vec::new();
        for (start, end) in spans {
            if filtered
                .last()
                .is_some_and(|&(_, prev_end)| start < prev_end)
            {
                continue;
            }
            filtered.push((start, end));
        }
        let doc_idx = Utf16Index::new(doc_text);
        let text_edits: Vec<Value> = filtered
            .into_iter()
            .map(|(start, end)| {
                json!({
                    "range": doc_idx.span_to_range(start, end),
                    "newText": new_name
                })
            })
            .collect();
        changes.insert(doc_uri, Value::Array(text_edits));
    }

    Ok(json!({ "changes": changes }))
}

fn validate_policy_id(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.chars().any(char::is_whitespace)
        || name.contains([':', '#', '/', '"', '\'', '{', '}', '[', ']'])
    {
        return Err("invalid policy identifier".into());
    }
    Ok(())
}

fn validate_anchor_id(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.chars().any(char::is_whitespace)
        || name.contains(['}', '#', ']', ')', '<', '>', '{', '['])
    {
        return Err("invalid anchor identifier".into());
    }
    Ok(())
}

fn validate_var_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.chars().any(char::is_whitespace)
        || name.contains(['{', '}', ':', '.', '#', '"', '\''])
    {
        return Err("invalid front matter variable key".into());
    }
    Ok(())
}

pub(super) fn inlay_hints(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    range: Option<Range>,
    render_options: &RenderOptions,
) -> Vec<Value> {
    let Some(text) = open_docs.get(uri) else {
        return Vec::new();
    };
    let index = Utf16Index::new(text);
    let analysis = analyze(text, render_options).ok();
    let mut vars_map = serde_json::Map::new();
    if let Some(meta_vars) = analysis
        .as_ref()
        .and_then(|a| a.metadata.as_ref())
        .and_then(|m| m.values.get("vars"))
        .and_then(Value::as_object)
    {
        for (k, v) in meta_vars {
            vars_map.insert(k.clone(), v.clone());
        }
    }
    for (k, v) in &render_options.vars {
        vars_map.insert(k.clone(), v.clone());
    }
    let vars_val = Value::Object(vars_map);

    let mut local_policies: HashMap<String, String> = HashMap::new();
    if let Some(ref analysis) = analysis {
        for (item, _) in extract_policies_from_fences(&analysis.fences) {
            local_policies.insert(item.id, item.title);
        }
    }
    let lookup_policy_title = |id: &str| -> Option<String> {
        workspace
            .find_policy(id)
            .map(|(_, item, _)| item.title.clone())
            .or_else(|| local_policies.get(id).cloned())
    };

    let active_targets: Vec<String> = if !render_options.targets.is_empty() {
        render_options
            .targets
            .iter()
            .map(|t| t.trim().to_ascii_lowercase())
            .collect()
    } else if let Some(val) = analysis
        .as_ref()
        .and_then(|a| a.metadata.as_ref())
        .and_then(|m| m.values.get("targets").or_else(|| m.values.get("target")))
    {
        match val {
            Value::Array(arr) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .collect(),
            Value::String(s) => s
                .split(',')
                .map(|p| p.trim().to_ascii_lowercase())
                .filter(|p| !p.is_empty())
                .collect(),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let active_audience = render_options.audience.or_else(|| {
        analysis
            .as_ref()
            .and_then(|a| a.metadata.as_ref())
            .and_then(|m| m.values.get("audience"))
            .and_then(Value::as_str)
            .and_then(|s| match s.trim().to_ascii_lowercase().as_str() {
                "internal" | "社内" => Some(Audience::Internal),
                "external" | "public" | "client" | "customer" | "社外" | "公開" => {
                    Some(Audience::External)
                }
                _ => None,
            })
    });

    let mut hints = Vec::new();
    let mut fence: Option<(u8, usize, &str)> = None;
    let mut offset = 0usize;
    let fm_end = super::helpers::front_matter_end(text).unwrap_or(0);

    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);

        if line_start < fm_end {
            continue;
        }

        let trimmed = line.trim_start();
        if let Some((fc, width, lang)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
                continue;
            }
            if lang == "policy-refs"
                && let Some((id, _, tok_end)) = parse_policy_refs_line(line, line_start)
                && let Some(title) = lookup_policy_title(&id)
            {
                let pos = index.byte_to_position(tok_end);
                if position_in_opt_range(pos, range) {
                    hints.push(json!({
                        "position": pos,
                        "label": format!(" — {}", truncate_hint(&title, 40)),
                        "kind": 2,
                        "paddingLeft": true
                    }));
                }
            }
            continue;
        }

        if let Some((fc, width, lang)) = parse_code_fence_opener(trimmed) {
            fence = Some((fc, width, lang));
            continue;
        }

        for caps in VAR_TOKEN.captures_iter(line) {
            let Some(whole) = caps.get(0) else {
                continue;
            };
            let Some(key) = caps.get(1).map(|m| m.as_str()) else {
                continue;
            };
            if let Some(val) = lookup_var(&vars_val, key) {
                let pos = index.byte_to_position(line_start + whole.end());
                if position_in_opt_range(pos, range) {
                    hints.push(json!({
                        "position": pos,
                        "label": format!(" = {}", truncate_hint(&val, 40)),
                        "kind": 2,
                        "paddingLeft": false
                    }));
                }
            }
        }

        for caps in CROSSREF_TOKEN.captures_iter(line) {
            let Some(whole) = caps.get(0) else {
                continue;
            };
            let target = &caps[1];
            if let Some(pid) = target.strip_prefix("policy:")
                && let Some(title) = lookup_policy_title(pid)
            {
                let pos = index.byte_to_position(line_start + whole.end());
                if position_in_opt_range(pos, range) {
                    hints.push(json!({
                        "position": pos,
                        "label": format!(" — {}", truncate_hint(&title, 40)),
                        "kind": 2,
                        "paddingLeft": true
                    }));
                }
            }
        }

        for (inc_path, inc_end) in find_line_includes(line, line_start) {
            if let Some(doc) = workspace.resolve_include(uri, &inc_path)
                && let Some(title) = doc_title(doc)
            {
                let pos = index.byte_to_position(inc_end);
                if position_in_opt_range(pos, range) {
                    hints.push(json!({
                        "position": pos,
                        "label": format!(" — {}", truncate_hint(&title, 40)),
                        "kind": 2,
                        "paddingLeft": true
                    }));
                }
            }
        }

        if let Some(after) = trimmed.strip_prefix(":::") {
            let info = after.trim_start_matches(':').trim();
            if is_omitted_directive(info, &active_targets, active_audience, render_options) {
                let pos = index.byte_to_position(line_start + line.len());
                if position_in_opt_range(pos, range) {
                    hints.push(json!({
                        "position": pos,
                        "label": " [omitted in active profile]",
                        "kind": 2,
                        "paddingLeft": true
                    }));
                }
            }
        }
    }

    hints
}

pub(super) fn document_links(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    render_options: &RenderOptions,
) -> Vec<Value> {
    let Some(text) = open_docs.get(uri) else {
        return Vec::new();
    };
    let index = Utf16Index::new(text);
    let mut links = Vec::new();
    let mut seen = BTreeSet::new();

    for (inc_path, start, end) in collect_include_spans(text) {
        if let Some(doc) = workspace.resolve_include(uri, &inc_path)
            && seen.insert((start, end))
        {
            links.push(json!({
                "range": index.span_to_range(start, end),
                "target": doc.uri
            }));
        }
    }

    if let Ok(analysis) = analyze(text, render_options) {
        for link in &analysis.links {
            match link.kind {
                LinkKind::Markdown if !link.target.starts_with('#') => {
                    if let Some(target_doc) = workspace.resolve_relative_link(uri, &link.target)
                        && seen.insert((link.span.start, link.span.end))
                    {
                        links.push(json!({
                            "range": index.span_to_range(link.span.start, link.span.end),
                            "target": target_doc.uri
                        }));
                    }
                }
                LinkKind::WikiNote => {
                    let note = link.target.split('#').next().unwrap_or(&link.target);
                    if let Some(target_doc) = workspace.resolve_wikilink(uri, note)
                        && seen.insert((link.span.start, link.span.end))
                    {
                        links.push(json!({
                            "range": index.span_to_range(link.span.start, link.span.end),
                            "target": target_doc.uri
                        }));
                    }
                }
                _ => {}
            }
        }
    }

    links
}

pub(super) fn folding_ranges(open_docs: &HashMap<String, String>, uri: &str) -> Vec<Value> {
    let Some(text) = open_docs.get(uri) else {
        return Vec::new();
    };
    let mut ranges = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push_range = |start_line: usize, end_line: usize| {
        if end_line > start_line && seen.insert((start_line, end_line)) {
            ranges.push(json!({
                "startLine": start_line,
                "endLine": end_line,
                "kind": "region"
            }));
        }
    };

    let lines: Vec<&str> = text.lines().collect();
    if let Some(fm_end) = super::helpers::front_matter_end(text) {
        let fm_lines = text[..fm_end].lines().count();
        if fm_lines > 1 {
            push_range(0, fm_lines - 1);
        }
    }

    let mut code: Option<(u8, usize, usize)> = None;
    let mut colon_stack: Vec<(usize, usize)> = Vec::new();
    let mut heading_stack: Vec<(u8, usize)> = Vec::new();

    for (line_idx, raw_line) in lines.iter().enumerate() {
        let trimmed = raw_line.trim_start();
        if let Some((fc, width, start_line)) = code {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                push_range(start_line, line_idx);
                code = None;
            }
            continue;
        }
        if let Some((fc, width, _)) = parse_code_fence_opener(trimmed) {
            code = Some((fc, width, line_idx));
            continue;
        }
        if let Some(after) = trimmed.strip_prefix(":::") {
            let width = trimmed.bytes().take_while(|&b| b == b':').count();
            let info = after.trim_start_matches(':').trim();
            if info.is_empty() {
                if let Some((open_width, _)) = colon_stack.last().copied()
                    && width >= open_width
                {
                    let (_, start_line) = colon_stack.pop().unwrap();
                    push_range(start_line, line_idx);
                }
            } else if !is_single_line_directive(info) {
                colon_stack.push((width, line_idx));
            }
            continue;
        }
        if trimmed.starts_with('#') {
            let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
            if (1..=6).contains(&hashes)
                && trimmed
                    .as_bytes()
                    .get(hashes)
                    .is_some_and(|&b| b == b' ' || b == b'\t')
            {
                let level = hashes as u8;
                while heading_stack.last().is_some_and(|&(lvl, _)| lvl >= level) {
                    let (_, start_line) = heading_stack.pop().unwrap();
                    if line_idx > 0 {
                        push_range(start_line, line_idx - 1);
                    }
                }
                heading_stack.push((level, line_idx));
            }
        }
    }

    let last_line = lines.len().saturating_sub(1);
    while let Some((_, start_line)) = heading_stack.pop() {
        push_range(start_line, last_line);
    }

    ranges
}

fn is_single_line_directive(info: &str) -> bool {
    let first = info.split_whitespace().next().unwrap_or("");
    matches!(
        first.to_ascii_lowercase().as_str(),
        "toc" | "bibliography" | "pagebreak" | "columnbreak" | "include" | "section"
    )
}

fn parse_code_fence_opener(trimmed: &str) -> Option<(u8, usize, &str)> {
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

fn position_in_opt_range(pos: Position, range: Option<Range>) -> bool {
    let Some(r) = range else {
        return true;
    };
    (pos.line, pos.character) >= (r.start.line, r.start.character)
        && (pos.line, pos.character) <= (r.end.line, r.end.character)
}

fn truncate_hint(value: &str, max_chars: usize) -> String {
    let count = value.chars().count();
    if count <= max_chars {
        return value.to_owned();
    }
    let prefix: String = value.chars().take(max_chars).collect();
    format!("{prefix}…")
}

fn inline_code_ranges(line: &str) -> Vec<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut ranges = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_punctuation() {
            i += 2;
            continue;
        }
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let start = i;
        let mut ticks = 0usize;
        while i < bytes.len() && bytes[i] == b'`' {
            ticks += 1;
            i += 1;
        }
        let mut j = i;
        let mut closed = None;
        while j < bytes.len() {
            if bytes[j] == b'`' {
                let mut close_ticks = 0usize;
                while j < bytes.len() && bytes[j] == b'`' {
                    close_ticks += 1;
                    j += 1;
                }
                if close_ticks == ticks {
                    closed = Some(j);
                    break;
                }
            } else {
                j += 1;
            }
        }
        if let Some(end) = closed {
            ranges.push((start, end));
            i = end;
        }
    }
    ranges
}

fn in_ranges(ranges: &[(usize, usize)], pos: usize) -> bool {
    ranges.iter().any(|&(start, end)| pos >= start && pos < end)
}

fn cursor_in_inline_code(text: &str, cursor: usize) -> bool {
    let cursor = cursor.min(text.len());
    let fm_end = super::helpers::front_matter_end(text).unwrap_or(0);
    if cursor < fm_end {
        return false;
    }
    let line_start = text[..cursor].rfind(['\r', '\n']).map_or(0, |p| p + 1);
    let line_end = text[cursor..]
        .find(['\r', '\n'])
        .map_or(text.len(), |p| cursor + p);
    let line = &text[line_start..line_end];
    let rel = cursor - line_start;
    in_ranges(&inline_code_ranges(line), rel)
}

fn detect_symbol_at(
    uri: &str,
    text: &str,
    cursor: usize,
    analysis: Option<&DocumentAnalysis>,
    workspace: &WorkspaceIndex,
    render_options: &RenderOptions,
) -> Option<SymbolTarget> {
    let in_code = cursor_in_inline_code(text, cursor);
    if !in_code && let Some((id, _, _)) = policy_ref_id_at(text, cursor) {
        return Some(SymbolTarget::Policy(id));
    }
    for (id, start, end, _) in collect_policy_occurrences(text) {
        if cursor >= start && cursor <= end {
            return Some(SymbolTarget::Policy(id));
        }
    }
    if !in_code
        && let Some((inc_path, _, _)) = include_target_at(text, cursor)
        && let Some(target_doc) = workspace.resolve_include(uri, &inc_path)
    {
        return Some(SymbolTarget::Include {
            target_uri: target_doc.uri.clone(),
        });
    }
    if !in_code && let Some((whole, key, _)) = placeholder_at(text, cursor) {
        let bs = text.as_bytes()[..whole.start]
            .iter()
            .rev()
            .take_while(|&&b| b == b'\\')
            .count();
        if bs % 2 == 0 {
            let name = key.strip_prefix("vars.").unwrap_or(key).to_owned();
            return Some(SymbolTarget::Var {
                uri: uri.to_owned(),
                name,
            });
        }
    }
    if let Some(var_name) = front_matter_var_key_at(text, cursor) {
        return Some(SymbolTarget::Var {
            uri: uri.to_owned(),
            name: var_name,
        });
    }

    if let Some(analysis) = analysis
        && let Some(link) = analysis
            .links
            .iter()
            .find(|l| span_contains(&l.span, cursor))
        && (!in_code || link.kind == LinkKind::MystRef)
    {
        match link.kind {
            LinkKind::CrossRef => {
                if let Some(pid) = link.target.strip_prefix("policy:") {
                    return Some(SymbolTarget::Policy(pid.to_owned()));
                }
                return Some(SymbolTarget::Anchor {
                    def_uri: uri.to_owned(),
                    id: link.target.clone(),
                });
            }
            LinkKind::MystRef => {
                return Some(SymbolTarget::Anchor {
                    def_uri: uri.to_owned(),
                    id: link.target.clone(),
                });
            }
            LinkKind::Markdown => {
                if let Some(frag) = link.target.strip_prefix('#') {
                    if !frag.is_empty() {
                        return Some(SymbolTarget::Anchor {
                            def_uri: uri.to_owned(),
                            id: frag.to_owned(),
                        });
                    }
                } else if let Some((path_part, frag)) = link.target.split_once('#')
                    && !frag.is_empty()
                    && let Some(target_doc) = workspace.resolve_relative_link(uri, path_part)
                {
                    let resolved_id = target_doc
                        .analysis
                        .as_ref()
                        .and_then(|a| {
                            a.headings
                                .iter()
                                .find(|h| h.id == frag || h.text.eq_ignore_ascii_case(frag))
                                .map(|h| h.id.clone())
                        })
                        .unwrap_or_else(|| frag.to_owned());
                    return Some(SymbolTarget::Anchor {
                        def_uri: target_doc.uri.clone(),
                        id: resolved_id,
                    });
                }
            }
            LinkKind::WikiHeading => {
                let resolved_id = analysis
                    .headings
                    .iter()
                    .find(|h| h.id == link.target || h.text.eq_ignore_ascii_case(&link.target))
                    .map(|h| h.id.clone())
                    .unwrap_or_else(|| link.target.clone());
                return Some(SymbolTarget::Anchor {
                    def_uri: uri.to_owned(),
                    id: resolved_id,
                });
            }
            LinkKind::WikiNote => {
                if let Some((note, frag)) = link.target.split_once('#')
                    && !frag.is_empty()
                    && let Some(target_doc) = workspace.resolve_wikilink(uri, note)
                {
                    let resolved_id = target_doc
                        .analysis
                        .as_ref()
                        .and_then(|a| {
                            a.headings
                                .iter()
                                .find(|h| h.id == frag || h.text.eq_ignore_ascii_case(frag))
                                .map(|h| h.id.clone())
                        })
                        .unwrap_or_else(|| frag.to_owned());
                    return Some(SymbolTarget::Anchor {
                        def_uri: target_doc.uri.clone(),
                        id: resolved_id,
                    });
                }
            }
            _ => {}
        }
    }

    for (id, start, end, _) in collect_anchor_def_occurrences(text) {
        if cursor >= start && cursor <= end {
            return Some(SymbolTarget::Anchor {
                def_uri: uri.to_owned(),
                id,
            });
        }
    }
    if let Some(analysis) = analysis {
        for heading in &analysis.headings {
            if span_contains(&heading.span, cursor) {
                return Some(SymbolTarget::Anchor {
                    def_uri: uri.to_owned(),
                    id: heading.id.clone(),
                });
            }
        }
    }
    let _ = render_options;
    None
}

fn collect_policy_occurrences(text: &str) -> Vec<(String, usize, usize, bool)> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize, &str)> = None;
    let mut offset = 0usize;

    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start();

        if let Some((fc, width, lang)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
                continue;
            }
            if matches!(lang, "policy" | "policy-list")
                && let Some((id, start, end)) = parse_policy_def_id_line(line, line_start)
            {
                out.push((id, start, end, true));
            } else if lang == "policy-refs"
                && let Some((id, start, end)) = parse_policy_refs_line(line, line_start)
            {
                out.push((id, start, end, false));
            }
            continue;
        }

        if let Some((fc, width, lang)) = parse_code_fence_opener(trimmed) {
            fence = Some((fc, width, lang));
            continue;
        }

        let code_ranges = inline_code_ranges(line);
        for caps in CROSSREF_TOKEN.captures_iter(line) {
            let Some(m) = caps.get(1) else {
                continue;
            };
            if in_ranges(&code_ranges, m.start()) {
                continue;
            }
            if let Some(pid) = m.as_str().strip_prefix("policy:") {
                let start = line_start + m.start() + "policy:".len();
                let end = line_start + m.end();
                out.push((pid.to_owned(), start, end, false));
            }
        }
    }

    out
}

fn parse_policy_def_id_line(line: &str, line_start: usize) -> Option<(String, usize, usize)> {
    let trimmed_start = line.trim_start();
    let mut rel = line.len() - trimmed_start.len();
    let slice = if let Some(after) = trimmed_start.strip_prefix("- ") {
        let ws = after.len() - after.trim_start().len();
        rel += 2 + ws;
        after.trim_start()
    } else {
        trimmed_start
    };
    let after_key = slice.strip_prefix("id:")?;
    let ws = after_key.len() - after_key.trim_start().len();
    let val_start = rel + "id:".len() + ws;
    let rest = &line[val_start..];
    if rest.is_empty() || rest.starts_with('#') {
        return None;
    }
    let quote = rest.as_bytes()[0];
    let (tok_start, tok_end) = if quote == b'"' || quote == b'\'' {
        let close = rest[1..].find(quote as char)?;
        (val_start + 1, val_start + 1 + close)
    } else {
        let end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '#')
            .unwrap_or(rest.len());
        (val_start, val_start + end)
    };
    (tok_start < tok_end).then(|| {
        (
            line[tok_start..tok_end].to_owned(),
            line_start + tok_start,
            line_start + tok_end,
        )
    })
}

fn parse_policy_refs_line(line: &str, line_start: usize) -> Option<(String, usize, usize)> {
    let trimmed_start = line.trim_start();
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
    Some((
        candidate.to_owned(),
        line_start + tok_start,
        line_start + tok_end,
    ))
}

fn collect_anchor_def_occurrences(text: &str) -> Vec<(String, usize, usize, bool)> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0usize;
    let fm_end = super::helpers::front_matter_end(text).unwrap_or(0);

    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        if line_start < fm_end {
            continue;
        }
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
        if let Some(after) = trimmed.strip_prefix('(')
            && let Some(label) = after.strip_suffix(")=")
            && !label.is_empty()
            && !label.chars().any(char::is_whitespace)
        {
            let start = line_start + (line.len() - trimmed.len()) + 1;
            out.push((label.to_owned(), start, start + label.len(), true));
            continue;
        }
        if line.trim_end().ends_with('}')
            && let Some(open) = line.rfind("{#")
            && !in_ranges(&inline_code_ranges(line), open)
        {
            let after_hash = &line[open + 2..];
            if let Some(rel_close) = after_hash.find('}') {
                let id_part = &after_hash[..rel_close];
                let id = id_part.split_whitespace().next().unwrap_or("");
                if !id.is_empty() {
                    let start = line_start + open + 2;
                    out.push((id.to_owned(), start, start + id.len(), true));
                }
            }
        }
    }
    out
}

fn collect_same_file_anchor_refs(text: &str, id: &str) -> Vec<(usize, usize)> {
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

        let code_ranges = inline_code_ranges(line);

        // Cross-refs @sec:id / @fig:id / etc.
        let mut scan = 0usize;
        let pat_at = format!("@{id}");
        while let Some(rel) = line[scan..].find(&pat_at) {
            let idx = scan + rel;
            let after_idx = idx + pat_at.len();
            let valid_prev = idx == 0
                || !line[..idx]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c == '[' || c.is_alphanumeric());
            let valid_next = after_idx == line.len()
                || !line.as_bytes()[after_idx].is_ascii_alphanumeric()
                    && !matches!(line.as_bytes()[after_idx], b'_' | b'-' | b':');
            if valid_prev && valid_next && !in_ranges(&code_ranges, idx) {
                out.push((line_start + idx + 1, line_start + after_idx));
            }
            scan = after_idx;
        }

        // Markdown fragment links ](#id)
        let pat_md = format!("](#{id}");
        scan = 0;
        while let Some(rel) = line[scan..].find(&pat_md) {
            let id_start = scan + rel + 3;
            let id_end = id_start + id.len();
            if matches!(line.as_bytes().get(id_end), Some(b')' | b' '))
                && !in_ranges(&code_ranges, id_start)
            {
                out.push((line_start + id_start, line_start + id_end));
            }
            scan = id_end;
        }

        // Wiki heading links [[#id]] or [[#id|...]]
        let pat_wiki = format!("[[#{id}");
        scan = 0;
        while let Some(rel) = line[scan..].find(&pat_wiki) {
            let id_start = scan + rel + 3;
            let id_end = id_start + id.len();
            if (line[id_end..].starts_with("]]") || line.as_bytes().get(id_end) == Some(&b'|'))
                && !in_ranges(&code_ranges, id_start)
            {
                out.push((line_start + id_start, line_start + id_end));
            }
            scan = id_end;
        }

        // MyST {ref}`...`
        scan = 0;
        while let Some(rel) = line[scan..].find("{ref}`") {
            let open = scan + rel;
            let arg_start = open + "{ref}`".len();
            if let Some(rel_close) = line[arg_start..].find('`') {
                if !in_ranges(&code_ranges, open) {
                    let arg = &line[arg_start..arg_start + rel_close];
                    if arg == id {
                        out.push((line_start + arg_start, line_start + arg_start + rel_close));
                    } else if let Some(lt) = arg.rfind('<')
                        && arg.ends_with('>')
                        && &arg[lt + 1..arg.len() - 1] == id
                    {
                        let id_start = arg_start + lt + 1;
                        out.push((line_start + id_start, line_start + id_start + id.len()));
                    }
                }
                scan = arg_start + rel_close + 1;
            } else {
                break;
            }
        }
    }
    out
}

fn collect_cross_file_anchor_refs(
    doc_uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    workspace: &WorkspaceIndex,
    def_uri: &str,
    id: &str,
) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let Some(analysis) = analysis else {
        return out;
    };
    for link in &analysis.links {
        let (target_doc, frag) = match link.kind {
            LinkKind::Markdown if !link.target.starts_with('#') => {
                let Some((path_part, frag)) = link.target.split_once('#') else {
                    continue;
                };
                (workspace.resolve_relative_link(doc_uri, path_part), frag)
            }
            LinkKind::WikiNote => {
                let Some((note, frag)) = link.target.split_once('#') else {
                    continue;
                };
                (workspace.resolve_wikilink(doc_uri, note), frag)
            }
            _ => continue,
        };
        let Some(target_doc) = target_doc else {
            continue;
        };
        if target_doc.uri != def_uri || frag != id {
            continue;
        }
        let slice = &text[link.span.start..link.span.end];
        let needle = format!("#{id}");
        if let Some(pos) = slice.rfind(&needle) {
            let start = link.span.start + pos + 1;
            out.push((start, start + id.len()));
        }
    }
    out
}

fn find_policy_token_at(text: &str, cursor: usize, id: &str) -> Option<(usize, usize)> {
    if cursor_in_inline_code(text, cursor) {
        return None;
    }
    if let Some((found, start, end)) = policy_ref_id_at(text, cursor)
        && found == id
    {
        return Some((start, end));
    }
    for (found, start, end, _) in collect_policy_occurrences(text) {
        if found == id && cursor >= start && cursor <= end {
            return Some((start, end));
        }
    }
    None
}

fn find_anchor_token_at(
    uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    workspace: &WorkspaceIndex,
    def_uri: &str,
    cursor: usize,
    id: &str,
) -> Option<(usize, usize)> {
    for (found, start, end, _) in collect_anchor_def_occurrences(text) {
        if found == id && cursor >= start && cursor <= end {
            return Some((start, end));
        }
    }
    if uri == def_uri {
        for (start, end) in collect_same_file_anchor_refs(text, id) {
            if cursor >= start && cursor <= end {
                return Some((start, end));
            }
        }
    }
    for (start, end) in collect_cross_file_anchor_refs(uri, text, analysis, workspace, def_uri, id)
    {
        if cursor >= start && cursor <= end {
            return Some((start, end));
        }
    }
    None
}

fn find_var_token_at(text: &str, cursor: usize, name: &str) -> Option<(usize, usize)> {
    if !cursor_in_inline_code(text, cursor)
        && let Some((whole, key, has_prefix)) = placeholder_at(text, cursor)
    {
        let bs = text.as_bytes()[..whole.start]
            .iter()
            .rev()
            .take_while(|&&b| b == b'\\')
            .count();
        let stripped = key.strip_prefix("vars.").unwrap_or(key);
        if bs % 2 == 0 && stripped == name {
            let inner = &text[whole.start..whole.end];
            let needle = if has_prefix {
                format!("vars.{name}")
            } else {
                name.to_owned()
            };
            if let Some(rel) = inner.find(&needle) {
                let start = whole.start + rel + if has_prefix { "vars.".len() } else { 0 };
                return Some((start, start + name.len()));
            }
        }
    }
    let (def_start, def_end) = find_var_definition_span(text, name);
    if def_end > def_start && cursor >= def_start && cursor <= def_end {
        return Some((def_start, def_end));
    }
    None
}

fn front_matter_var_key_at(text: &str, cursor: usize) -> Option<String> {
    let fm_end = super::helpers::front_matter_end(text)?;
    if cursor >= fm_end {
        return None;
    }
    let fm = &text[..fm_end];
    let mut vars_line_indent: Option<usize> = None;
    let mut in_toml_vars = false;
    let mut offset = 0usize;
    for raw_line in fm.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if trimmed == "[vars]" {
            in_toml_vars = true;
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_toml_vars = false;
            continue;
        }
        if trimmed.starts_with("vars:") {
            vars_line_indent = Some(indent);
            continue;
        }
        if in_toml_vars && let Some((raw_k, _)) = trimmed.split_once('=') {
            let key = raw_k.trim();
            if cursor >= line_start + indent && cursor <= line_start + indent + key.len() {
                return (!key.is_empty()).then(|| key.to_owned());
            }
        } else if let Some(v_indent) = vars_line_indent
            && !trimmed.is_empty()
            && !trimmed.starts_with('#')
        {
            if indent <= v_indent {
                vars_line_indent = None;
            } else if indent == v_indent + 2
                && let Some((raw_k, _)) = trimmed.split_once(':')
            {
                let key = raw_k.trim();
                if cursor >= line_start + indent && cursor <= line_start + indent + key.len() {
                    return (!key.is_empty()).then(|| key.to_owned());
                }
            }
        }
    }
    None
}

fn collect_var_occurrences(
    text: &str,
    name: &str,
    key_token_only: bool,
) -> Vec<(usize, usize, bool)> {
    let mut out = Vec::new();
    let (def_start, def_end) = find_var_definition_span(text, name);
    if def_end > def_start && &text[def_start..def_end] == name {
        out.push((def_start, def_end, true));
    }

    let fm_end = super::helpers::front_matter_end(text).unwrap_or(0);
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0usize;
    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        if line_start < fm_end {
            continue;
        }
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
        let code_ranges = inline_code_ranges(line);
        for caps in VAR_TOKEN.captures_iter(line) {
            let Some(whole) = caps.get(0) else {
                continue;
            };
            if in_ranges(&code_ranges, whole.start()) {
                continue;
            }
            let bs = line.as_bytes()[..whole.start()]
                .iter()
                .rev()
                .take_while(|&&b| b == b'\\')
                .count();
            if bs % 2 == 1 {
                continue;
            }
            let Some(key_m) = caps.get(1) else {
                continue;
            };
            let raw_key = key_m.as_str();
            if raw_key == name {
                if key_token_only {
                    out.push((line_start + key_m.start(), line_start + key_m.end(), false));
                } else {
                    out.push((line_start + whole.start(), line_start + whole.end(), false));
                }
            } else if raw_key.strip_prefix("vars.") == Some(name) {
                if key_token_only {
                    out.push((
                        line_start + key_m.start() + "vars.".len(),
                        line_start + key_m.end(),
                        false,
                    ));
                } else {
                    out.push((line_start + whole.start(), line_start + whole.end(), false));
                }
            }
        }
    }
    out
}

fn find_line_includes(line: &str, line_start: usize) -> Vec<(String, usize)> {
    let mut found = Vec::new();
    let trimmed = line.trim_start();
    if let Some(after) = trimmed.strip_prefix(":::") {
        let rest = after.trim_start_matches(':').trim_start();
        if let Some(after_inc) = rest.strip_prefix("include")
            && after_inc.starts_with(char::is_whitespace)
        {
            let path = after_inc.trim();
            if !path.is_empty() && !path.contains(char::is_whitespace) {
                let end = line_start + line.trim_end().len();
                found.push((path.to_owned(), end));
                return found;
            }
        }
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
        let inner = line[open + 2..close].trim();
        if let Some(after) = inner.strip_prefix("include:") {
            let path = after.trim();
            if !path.is_empty() && !path.contains(char::is_whitespace) {
                found.push((path.to_owned(), line_start + close + 2));
            }
        }
        scan = close + 2;
    }
    found
}

fn collect_include_spans(text: &str) -> Vec<(String, usize, usize)> {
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
                let p_end = line[p_start..]
                    .find(char::is_whitespace)
                    .map_or(line.len(), |p| p_start + p);
                if p_start < p_end {
                    out.push((
                        line[p_start..p_end].to_owned(),
                        line_start + p_start,
                        line_start + p_end,
                    ));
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

fn is_omitted_directive(
    info: &str,
    active_targets: &[String],
    active_audience: Option<Audience>,
    render_options: &RenderOptions,
) -> bool {
    let lower = info.to_ascii_lowercase();
    if matches!(lower.as_str(), "internal-only" | "redacted") {
        return active_audience.unwrap_or(Audience::External) == Audience::External;
    }
    if matches!(lower.as_str(), "notes" | "speaker-notes") {
        return !render_options.preserve_speaker_notes;
    }
    if matches!(lower.as_str(), "handout" | "doc-only") {
        let slides_only = active_targets
            .iter()
            .any(|t| matches!(t.as_str(), "slides" | "pptx"))
            && !active_targets
                .iter()
                .any(|t| matches!(t.as_str(), "doc" | "handout" | "full" | "list"));
        return slides_only;
    }
    let check_only = |list: &[String]| {
        if active_targets.is_empty() {
            !list.iter().any(|t| matches!(t.as_str(), "default" | "all"))
        } else {
            !active_targets.iter().any(|a| list.contains(a))
        }
    };
    if matches!(lower.as_str(), "slide-only" | "slides-only") {
        return check_only(&["slides".into(), "pptx".into()]);
    }
    if lower == "summary-only" {
        return check_only(&["summary".into()]);
    }
    if lower == "rag-only" {
        return check_only(&["rag".into()]);
    }
    if let Some((is_only, rest)) = parse_target_kw(info) {
        let inner = if let Some(b) = rest.strip_prefix('[') {
            match b.split_once(']') {
                Some((inside, trail)) if trail.trim().is_empty() => inside,
                _ => return false,
            }
        } else {
            rest
        };
        let list: Vec<String> = inner
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if list.is_empty() {
            return false;
        }
        return if is_only {
            check_only(&list)
        } else {
            !active_targets.is_empty() && active_targets.iter().any(|a| list.contains(a))
        };
    }
    false
}

fn parse_target_kw(info: &str) -> Option<(bool, &str)> {
    for (kw, is_only) in [("only", true), ("target", true), ("exclude", false)] {
        if info
            .get(..kw.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(kw))
            && info
                .as_bytes()
                .get(kw.len())
                .is_some_and(|&b| matches!(b, b' ' | b'\t' | b'['))
            && let Some(rest) = info.get(kw.len()..)
        {
            return Some((is_only, rest.trim()));
        }
    }
    None
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeSet, HashMap};

use serde_json::{Value, json};
use sorane_mark::{LinkKind, RenderOptions, analyze};

use super::{
    super::{
        fences::collect_fence_src_spans,
        helpers::{collect_include_spans, front_matter_end, parse_code_fence_opener},
        utf16::Utf16Index,
        workspace::{WorkspaceDoc, WorkspaceIndex, path_to_uri},
    },
    scan::cached_doc_for,
};

pub(in super::super) fn document_links(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    render_options: &RenderOptions,
) -> Vec<Value> {
    let Some(text) = open_docs.get(uri) else {
        return Vec::new();
    };
    let cached = cached_doc_for(workspace, uri, text);
    let index = cached.map_or_else(|| Utf16Index::new(text), WorkspaceDoc::utf16_index);
    let mut links = Vec::new();
    let mut seen = BTreeSet::new();

    let owned_inc;
    let inc_refs = match cached {
        Some(doc) => doc.include_refs.as_slice(),
        None => {
            owned_inc = collect_include_spans(text);
            &owned_inc
        }
    };
    for (inc_path, start, end) in inc_refs {
        if let Some(doc) = workspace.resolve_include(uri, inc_path)
            && seen.insert((*start, *end))
        {
            links.push(json!({
                "range": index.span_to_range(*start, *end),
                "target": doc.uri
            }));
        }
    }

    let owned_analysis;
    let analysis = match cached {
        Some(doc) => doc.analysis.as_ref(),
        None => {
            owned_analysis = analyze(text, render_options).ok();
            owned_analysis.as_ref()
        }
    };
    if let Some(analysis) = analysis {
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

    for (lang, src_path, start, end) in collect_fence_src_spans(text) {
        if matches!(lang.as_str(), "plantuml" | "puml") {
            continue;
        }
        if let Ok(target_path) = workspace.resolve_fence_src(uri, &src_path)
            && seen.insert((start, end))
        {
            links.push(json!({
                "range": index.span_to_range(start, end),
                "target": path_to_uri(&target_path)
            }));
        }
    }

    links
}

pub(in super::super) fn folding_ranges(
    open_docs: &HashMap<String, String>,
    uri: &str,
) -> Vec<Value> {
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
    if let Some(fm_end) = front_matter_end(text) {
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
                    && let Some((_, start_line)) = colon_stack.pop()
                {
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
                while heading_stack.last().is_some_and(|&(lvl, _)| lvl >= level)
                    && let Some((_, start_line)) = heading_stack.pop()
                {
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
        "toc"
            | "bibliography"
            | "pagebreak"
            | "columnbreak"
            | "include"
            | "section"
            | "index"
            | "list-of-figures"
            | "list-of-tables"
            | "list-of-requirements"
            | "list-of-issues"
    )
}

pub(super) fn find_line_includes(line: &str, line_start: usize) -> Vec<(String, usize)> {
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

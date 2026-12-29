// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeSet, HashMap},
    sync::LazyLock,
};

use regex::Regex;
use sorane_mark::{DocumentAnalysis, LinkKind, RenderOptions, analyze};

use super::{
    super::{
        helpers::{
            find_var_definition_span, front_matter_end, include_target_at, placeholder_at,
            policy_ref_id_at, span_contains,
        },
        utf16::Utf16Index,
        workspace::{WorkspaceDoc, WorkspaceIndex},
    },
    occurrences::{
        collect_anchor_def_occurrences, collect_cross_file_anchor_refs, collect_policy_occurrences,
        collect_same_file_anchor_refs,
    },
};

pub(super) static VAR_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{[ \t]*([^\s{}:]+)[ \t]*\}\}").expect("var token regex"));
pub(super) static CROSSREF_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"@((?:fig|tbl|eq|sec|lst|algo|def|ex|policy):[A-Za-z0-9_.-]+)")
        .expect("crossref token regex")
});

pub(super) enum SymbolTarget {
    Policy(String),
    Entity { prefix: String, id: String },
    Anchor { def_uri: String, id: String },
    Var { uri: String, name: String },
    Include { target_uri: String },
}

pub(super) enum CowAnalysis<'a> {
    Borrowed(&'a DocumentAnalysis),
    Owned(DocumentAnalysis),
}

impl CowAnalysis<'_> {
    pub(super) fn as_ref(&self) -> &DocumentAnalysis {
        match self {
            Self::Borrowed(a) => a,
            Self::Owned(a) => a,
        }
    }
}

pub(super) struct DocEntry<'a> {
    pub(super) uri: &'a str,
    pub(super) text: &'a str,
    pub(super) index: Utf16Index<'a>,
    pub(super) analysis: Option<CowAnalysis<'a>>,
    pub(super) include_refs: Option<&'a [(String, usize, usize)]>,
}

pub(in super::super) fn cached_doc_for<'a>(
    workspace: &'a WorkspaceIndex,
    uri: &str,
    text: &str,
) -> Option<&'a WorkspaceDoc> {
    workspace.get(uri).filter(|doc| doc.text == text)
}

pub(super) fn collect_docs<'a>(
    open_docs: &'a HashMap<String, String>,
    workspace: &'a WorkspaceIndex,
    current_uri: &'a str,
    render_options: &RenderOptions,
) -> Vec<DocEntry<'a>> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for doc in workspace.docs() {
        seen.insert(doc.uri.clone());
        let (text, cached) = match open_docs.get(&doc.uri) {
            Some(open) if open.as_str() != doc.text.as_str() => (open.as_str(), false),
            Some(open) => (open.as_str(), true),
            None => (doc.text.as_str(), true),
        };
        if cached {
            out.push(DocEntry {
                uri: doc.uri.as_str(),
                text,
                index: Utf16Index::with_starts(text, &doc.line_starts),
                analysis: doc.analysis.as_ref().map(CowAnalysis::Borrowed),
                include_refs: Some(&doc.include_refs),
            });
        } else {
            out.push(DocEntry {
                uri: doc.uri.as_str(),
                text,
                index: Utf16Index::new(text),
                analysis: analyze(text, render_options).ok().map(CowAnalysis::Owned),
                include_refs: None,
            });
        }
    }
    if !seen.contains(current_uri)
        && let Some(text) = open_docs.get(current_uri)
    {
        out.push(DocEntry {
            uri: current_uri,
            text: text.as_str(),
            index: Utf16Index::new(text),
            analysis: analyze(text, render_options).ok().map(CowAnalysis::Owned),
            include_refs: None,
        });
    }
    out
}

pub(in super::super) fn inline_code_ranges(line: &str) -> Vec<(usize, usize)> {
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

pub(in super::super) fn in_ranges(ranges: &[(usize, usize)], pos: usize) -> bool {
    ranges.iter().any(|&(start, end)| pos >= start && pos < end)
}

fn cursor_in_inline_code(text: &str, cursor: usize) -> bool {
    let cursor = cursor.min(text.len());
    let fm_end = front_matter_end(text).unwrap_or(0);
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

pub(super) fn detect_symbol_at(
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
                let def_uri = if super::super::helpers::find_anchor_span(analysis, &link.target)
                    .is_some()
                {
                    uri.to_owned()
                } else if let Some((target_doc, _)) =
                    super::super::helpers::find_workspace_crossref_target(workspace, &link.target)
                {
                    target_doc.uri.clone()
                } else {
                    uri.to_owned()
                };
                return Some(SymbolTarget::Anchor {
                    def_uri,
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
            LinkKind::EntityRef => {
                if let Some((prefix, id)) = link.target.split_once(':') {
                    return Some(SymbolTarget::Entity {
                        prefix: prefix.to_owned(),
                        id: id.to_owned(),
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

pub(super) fn find_policy_token_at(text: &str, cursor: usize, id: &str) -> Option<(usize, usize)> {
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

pub(super) fn find_anchor_token_at(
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

pub(super) fn find_var_token_at(text: &str, cursor: usize, name: &str) -> Option<(usize, usize)> {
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
    let fm_end = front_matter_end(text)?;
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

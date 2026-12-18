// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Value, json};
use sorane_mark::{LinkKind, RenderOptions, analyze, lsp_entity_prefix, lsp_scan_source_entities};

use super::{
    super::{
        helpers::collect_include_spans,
        utf16::{Position, Utf16Index},
        workspace::{WorkspaceDoc, WorkspaceIndex},
    },
    occurrences::{
        collect_anchor_def_occurrences, collect_cross_file_anchor_refs, collect_policy_occurrences,
        collect_same_file_anchor_refs, collect_var_occurrences,
    },
    scan::{
        CowAnalysis, SymbolTarget, cached_doc_for, collect_docs, detect_symbol_at,
        find_anchor_token_at, find_policy_token_at, find_var_token_at,
    },
};

pub(in super::super) fn references(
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
    let cached = cached_doc_for(workspace, uri, text);
    let index = cached.map_or_else(|| Utf16Index::new(text), WorkspaceDoc::utf16_index);
    let cursor = index.position_to_byte(position);
    let owned_analysis;
    let analysis = match cached {
        Some(doc) => doc.analysis.as_ref(),
        None => {
            owned_analysis = analyze(text, render_options).ok();
            owned_analysis.as_ref()
        }
    };
    let Some(target) = detect_symbol_at(uri, text, cursor, analysis, workspace, render_options)
    else {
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
                    doc.analysis.as_ref().map(CowAnalysis::as_ref),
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
                let owned_inc;
                let inc_refs = match doc.include_refs {
                    Some(refs) => refs,
                    None => {
                        owned_inc = collect_include_spans(doc.text);
                        &owned_inc
                    }
                };
                for (inc_path, start, end) in inc_refs {
                    if let Some(resolved) = workspace.resolve_include(doc.uri, inc_path)
                        && resolved.uri == target_uri
                    {
                        raw_locs.push((doc.uri.to_owned(), *start, *end, false));
                    }
                }
            }
        }
        SymbolTarget::Entity { prefix, id } => {
            let full_target = format!("{prefix}:{id}");
            for doc in &docs {
                if let Some(ref analysis_cow) = doc.analysis {
                    let analysis = analysis_cow.as_ref();
                    if include_declaration {
                        let cached_entities =
                            cached_doc_for(workspace, doc.uri, doc.text).map(|wd| &wd.entities);
                        let owned_entities;
                        let entities = match cached_entities {
                            Some(e) => e,
                            None => {
                                owned_entities =
                                    lsp_scan_source_entities(doc.text, &analysis.fences);
                                &owned_entities
                            }
                        };
                        for (entity, span) in entities {
                            if lsp_entity_prefix(&entity.kind) == prefix && entity.id == id {
                                raw_locs.push((doc.uri.to_owned(), span.start, span.end, true));
                            }
                        }
                    }
                    for link in &analysis.links {
                        if link.kind == LinkKind::EntityRef && link.target == full_target {
                            raw_locs.push((
                                doc.uri.to_owned(),
                                link.span.start,
                                link.span.end,
                                false,
                            ));
                        }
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
        let doc_idx = docs.iter().find(|d| d.uri == doc_uri).map(|d| &d.index);
        let fallback_idx;
        let idx_ref = match doc_idx {
            Some(i) => i,
            None => {
                let Some(doc_text) = open_docs.get(&doc_uri).map(String::as_str) else {
                    continue;
                };
                fallback_idx = Utf16Index::new(doc_text);
                &fallback_idx
            }
        };
        out.push(json!({
            "uri": doc_uri,
            "range": idx_ref.span_to_range(start, end)
        }));
    }
    out
}

pub(in super::super) fn prepare_rename(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    position: Position,
    render_options: &RenderOptions,
) -> Option<Value> {
    let text = open_docs.get(uri)?;
    let cached = cached_doc_for(workspace, uri, text);
    let index = cached.map_or_else(|| Utf16Index::new(text), WorkspaceDoc::utf16_index);
    let cursor = index.position_to_byte(position);
    let owned_analysis;
    let analysis = match cached {
        Some(doc) => doc.analysis.as_ref(),
        None => {
            owned_analysis = analyze(text, render_options).ok();
            owned_analysis.as_ref()
        }
    };
    let target = detect_symbol_at(uri, text, cursor, analysis, workspace, render_options)?;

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
            let (start, end) =
                find_anchor_token_at(uri, text, analysis, workspace, &def_uri, cursor, &id)?;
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
        SymbolTarget::Include { .. } | SymbolTarget::Entity { .. } => None,
    }
}

pub(in super::super) fn rename(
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
    let cached = cached_doc_for(workspace, uri, text);
    let index = cached.map_or_else(|| Utf16Index::new(text), WorkspaceDoc::utf16_index);
    let cursor = index.position_to_byte(position);
    let owned_analysis;
    let analysis = match cached {
        Some(doc) => doc.analysis.as_ref(),
        None => {
            owned_analysis = analyze(text, render_options).ok();
            owned_analysis.as_ref()
        }
    };
    let Some(target) = detect_symbol_at(uri, text, cursor, analysis, workspace, render_options)
    else {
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
                    doc.analysis.as_ref().map(CowAnalysis::as_ref),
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
        SymbolTarget::Entity { .. } => {
            return Err("typed spec entities cannot be renamed".into());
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
        let doc_idx = docs.iter().find(|d| d.uri == doc_uri).map(|d| &d.index);
        let fallback_idx;
        let idx_ref = match doc_idx {
            Some(i) => i,
            None => {
                fallback_idx = Utf16Index::new(doc_text);
                &fallback_idx
            }
        };
        let text_edits: Vec<Value> = filtered
            .into_iter()
            .map(|(start, end)| {
                json!({
                    "range": idx_ref.span_to_range(start, end),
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

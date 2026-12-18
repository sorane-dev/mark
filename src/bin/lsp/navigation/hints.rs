// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use serde_json::{Value, json};
use sorane_mark::{Audience, RenderOptions, analyze, extract_policies_from_fences};

use super::{
    super::{
        helpers::{front_matter_end, lookup_var, parse_code_fence_opener},
        utf16::{Position, Range, Utf16Index},
        workspace::{WorkspaceDoc, WorkspaceIndex, doc_title},
    },
    links_folding::find_line_includes,
    occurrences::parse_policy_refs_line,
    scan::{CROSSREF_TOKEN, VAR_TOKEN, cached_doc_for},
};

pub(in super::super) fn inlay_hints(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    range: Option<Range>,
    render_options: &RenderOptions,
) -> Vec<Value> {
    let Some(text) = open_docs.get(uri) else {
        return Vec::new();
    };
    let cached = cached_doc_for(workspace, uri, text);
    let index = cached.map_or_else(|| Utf16Index::new(text), WorkspaceDoc::utf16_index);
    let owned_analysis;
    let analysis = match cached {
        Some(doc) => doc.analysis.as_ref(),
        None => {
            owned_analysis = analyze(text, render_options).ok();
            owned_analysis.as_ref()
        }
    };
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

    let mut local_policies: HashMap<&str, &str> = HashMap::new();
    let owned_policies;
    let policy_slice = match cached {
        Some(doc) => doc.policies.as_slice(),
        None => {
            owned_policies = analysis
                .map(|a| extract_policies_from_fences(&a.fences))
                .unwrap_or_default();
            &owned_policies
        }
    };
    for (item, _) in policy_slice {
        local_policies.insert(item.id.as_str(), item.title.as_str());
    }
    let lookup_policy_title = |id: &str| -> Option<String> {
        workspace
            .find_policy(id)
            .map(|(_, item, _)| item.title.clone())
            .or_else(|| local_policies.get(id).map(|t| (*t).to_owned()))
    };

    let edition = resolve_active_edition(analysis, render_options);
    let active_targets = edition.targets;
    let active_audience = edition.audience;

    let mut hints = Vec::new();
    let mut fence: Option<(u8, usize, &str)> = None;
    let mut offset = 0usize;
    let fm_end = front_matter_end(text).unwrap_or(0);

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

pub(in super::super) struct ActiveEdition {
    pub(in super::super) targets: Vec<String>,
    pub(in super::super) audience: Option<Audience>,
}

pub(in super::super) fn resolve_active_edition(
    analysis: Option<&sorane_mark::DocumentAnalysis>,
    render_options: &RenderOptions,
) -> ActiveEdition {
    let targets = if !render_options.targets.is_empty() {
        render_options
            .targets
            .iter()
            .map(|t| t.trim().to_ascii_lowercase())
            .collect()
    } else if let Some(val) = analysis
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
    let audience = render_options.audience.or_else(|| {
        analysis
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
    ActiveEdition { targets, audience }
}

pub(in super::super) fn is_omitted_directive(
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

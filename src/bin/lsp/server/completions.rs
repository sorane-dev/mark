// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeSet, HashSet},
    path::PathBuf,
};

use serde_json::{Value, json};
use sorane_mark::{
    LSP_ENTITY_REF_PREFIXES, analyze, extract_policies_from_fences, lsp_entity_prefix,
    lsp_scan_source_entities,
};

use super::{
    super::{
        fences::{fence_completions, fence_src_completion_context},
        helpers::*,
        utf16::{Position, Utf16Index},
        workspace::{WorkspaceDoc, doc_title, relative_path_between, uri_to_path},
    },
    Server,
};

impl Server {
    pub(super) fn completions(&self, uri: &str, text: &str, position: Position) -> Vec<Value> {
        let cached = self.workspace.get(uri).filter(|d| d.text == text);
        let index = cached
            .map(WorkspaceDoc::utf16_index)
            .unwrap_or_else(|| Utf16Index::new(text));
        let cursor = index.position_to_byte(position);
        let line_start = text[..cursor].rfind(['\r', '\n']).map_or(0, |pos| pos + 1);
        let prefix = &text[line_start..cursor];
        if let Some(partial) = fence_src_completion_context(text, cursor) {
            return self
                .workspace
                .list_fence_src_candidates(uri, partial)
                .into_iter()
                .map(|rel| {
                    json!({
                        "label": rel,
                        "kind": 17,
                        "detail": "fence src= asset"
                    })
                })
                .collect();
        }
        if let Some(items) = fence_completions(text, cursor) {
            return items;
        }
        let owned_analysis;
        let analysis = if let Some(doc) = cached {
            doc.analysis.as_ref()
        } else {
            owned_analysis = analyze(text, &self.render_options).ok();
            owned_analysis.as_ref()
        };

        if let Some(partial) = target_directive_completion_context(prefix) {
            let mut targets = BTreeSet::new();
            for t in &self.render_options.targets {
                let norm = t.trim().to_ascii_lowercase();
                if !norm.is_empty() {
                    targets.insert(norm);
                }
            }
            if let Some(analysis) = analysis
                && let Some(meta) = analysis.metadata.as_ref()
            {
                crate::cli_support::paths::extract_metadata_targets(meta, &mut targets);
            }
            if cached.is_none() {
                extract_target_tokens_from_source(text, &mut targets);
            }
            for doc in self.workspace.docs() {
                targets.extend(doc.targets.iter().cloned());
            }
            for preset in [
                "doc", "slides", "summary", "full", "rag", "internal", "external", "web", "print",
            ] {
                targets.insert(preset.to_owned());
            }
            let partial_lower = partial.to_ascii_lowercase();
            return targets
                .into_iter()
                .filter(|t| t.starts_with(&partial_lower))
                .map(|t| {
                    json!({
                        "label": t,
                        "kind": 12,
                        "detail": "publication target"
                    })
                })
                .collect();
        }

        if let Some(partial) = include_completion_context(prefix) {
            let current_dir = self
                .workspace
                .get(uri)
                .and_then(|d| d.path.as_ref())
                .and_then(|p| p.parent().map(PathBuf::from))
                .or_else(|| uri_to_path(uri).and_then(|p| p.parent().map(PathBuf::from)));
            let mut seen = HashSet::new();
            let mut items = Vec::new();
            for doc in self.workspace.docs() {
                if doc.uri == uri {
                    continue;
                }
                let rel = match (&current_dir, &doc.path) {
                    (Some(from_dir), Some(to_file)) => relative_path_between(from_dir, to_file),
                    _ => doc.rel_path.clone(),
                };
                if !rel.starts_with(partial) || !seen.insert(rel.clone()) {
                    continue;
                }
                let mut item = json!({
                    "label": rel,
                    "kind": 17,
                    "detail": doc.rel_path
                });
                if let Some(title) = doc_title(doc) {
                    item["documentation"] = json!(title);
                }
                items.push(item);
            }
            for key in self.render_options.includes.keys() {
                if !partial.starts_with("./") && key.starts_with("./") {
                    continue;
                }
                if !key.starts_with(partial) || !seen.insert(key.clone()) {
                    continue;
                }
                items.push(json!({
                    "label": key,
                    "kind": 17,
                    "detail": "host include"
                }));
            }
            return items;
        }

        if let Some(partial) = directive_name_completion_context(prefix) {
            let partial_lower = partial.to_ascii_lowercase();
            const DIRECTIVES: &[(&str, &str)] = &[
                ("tabs", "CSS-only tab container (contains :::tab)"),
                ("tab", "Tab panel inside :::tabs"),
                ("steps", "Step-by-step numbered guide"),
                ("columns", "Multi-column grid (2..4, ratio=, align=)"),
                ("column", "Explicit column container inside :::columns"),
                ("columnbreak", "Divider between columns inside :::columns"),
                ("cards", "Responsive card grid (2..4, cols=)"),
                ("card", "Card panel with optional title inside :::cards"),
                ("lead", "Lead hero / intro typography container"),
                ("center", "Centered block container"),
                ("align", "Aligned block container (left | center | right)"),
                ("pagebreak", "Explicit page break (optional: right | left)"),
                (
                    "page",
                    "Named CSS Paged Media page container (e.g. landscape, cover, colophon)",
                ),
                ("details", "Collapsible <details> disclosure container"),
                ("tip", "Tip callout container"),
                ("note", "Note callout container"),
                ("info", "Info callout container"),
                ("warning", "Warning callout container"),
                ("caution", "Caution callout container"),
                ("danger", "Danger callout container"),
                ("only", "Include block only for listed targets"),
                ("exclude", "Exclude block for listed targets"),
                ("slide-only", "Include block only for slides/pptx targets"),
                ("summary-only", "Include block only for summary target"),
                ("rag-only", "Include block only for rag target"),
                (
                    "handout",
                    "Keep in handout/doc editions, omit in slides-only",
                ),
                ("doc-only", "Keep in doc editions, omit in slides-only"),
                (
                    "notes",
                    "Speaker notes container (preserved via preserve_speaker_notes)",
                ),
                (
                    "speaker-notes",
                    "Alias for :::notes speaker notes container",
                ),
                ("internal-only", "Include only in internal audience edition"),
                (
                    "redacted",
                    "Mask with [REDACTED] in external audience edition",
                ),
                (
                    "instructor-only",
                    "Include only in instructor manual profile",
                ),
                (
                    "answer",
                    "Replace with [ 解答欄 ] in student manual profile",
                ),
                ("include", "Inline another Markdown file cleanly"),
                (
                    "requirement",
                    "Normative requirement container (id=, level=, basis=)",
                ),
                ("toc", "Insert generated table of contents"),
                (
                    "bibliography",
                    "Place resolved bibliography at this point (optional locale/LCID)",
                ),
                ("finding-summary", "Structured security finding summary box"),
                ("ioc", "Indicators of Compromise table (key: value lines)"),
                ("timeline", "Chronological timeline list (- time: event)"),
                (
                    "normative",
                    "Normative specification section container (RFC 2119 / ISO)",
                ),
                (
                    "informative",
                    "Informative / non-normative section container",
                ),
                (
                    "non-normative",
                    "Alias for :::informative non-normative container",
                ),
                (
                    "example",
                    "Numbered specification example container (id=, title=)",
                ),
                (
                    "issue",
                    "Tracked specification issue container (id=, status=, owner=)",
                ),
                (
                    "algorithm",
                    "Numbered algorithm procedure container (id=, title=)",
                ),
                (
                    "sidenote",
                    "Margin sidenote container for print/paged media",
                ),
                (
                    "index",
                    "Insert generated publication-wide back-of-book index",
                ),
                ("list-of-figures", "Insert generated list of figures"),
                ("list-of-tables", "Insert generated list of tables"),
                (
                    "list-of-requirements",
                    "Insert generated list of normative requirements",
                ),
                (
                    "list-of-issues",
                    "Insert generated list of tracked specification issues",
                ),
            ];
            return DIRECTIVES
                .iter()
                .filter(|&&(name, _)| name.starts_with(&partial_lower))
                .map(|&(name, detail)| {
                    json!({
                        "label": name,
                        "kind": 14,
                        "detail": detail,
                        "insertText": name
                    })
                })
                .collect();
        }

        if is_policy_refs_body_context(text, cursor) {
            let mut seen = HashSet::new();
            let mut items = Vec::new();
            for (doc, policy, _) in self.workspace.all_policies() {
                if seen.insert(policy.id.clone()) {
                    items.push(json!({
                        "label": policy.id,
                        "kind": 18,
                        "detail": format!("{} ({})", policy.title, doc.rel_path),
                        "documentation": {
                            "kind": "markdown",
                            "value": format_policy_hover(policy, Some(&doc.rel_path))
                        }
                    }));
                }
            }
            if let Some(doc) = cached {
                for (policy, _) in &doc.policies {
                    if seen.insert(policy.id.clone()) {
                        items.push(json!({
                            "label": policy.id,
                            "kind": 18,
                            "detail": policy.title,
                            "documentation": {
                                "kind": "markdown",
                                "value": format_policy_hover(policy, None)
                            }
                        }));
                    }
                }
            } else if let Some(analysis) = analysis {
                for (policy, _) in extract_policies_from_fences(&analysis.fences) {
                    if seen.insert(policy.id.clone()) {
                        items.push(json!({
                            "label": policy.id,
                            "kind": 18,
                            "detail": policy.title,
                            "documentation": {
                                "kind": "markdown",
                                "value": format_policy_hover(&policy, None)
                            }
                        }));
                    }
                }
            }
            return items;
        }

        if is_unclosed_prefix(prefix, "[[term:", &["]]", "|"]) {
            return self
                .render_options
                .glossary
                .iter()
                .map(|(id, term)| {
                    let mut item = json!({
                        "label": id,
                        "kind": 21,
                        "detail": term.title
                    });
                    if let Some(desc) = &term.description {
                        item["documentation"] = json!(desc);
                    }
                    item
                })
                .collect();
        }

        if is_unclosed_prefix(prefix, "](#", &[")", " ", "\t"])
            || is_unclosed_prefix(prefix, "[[#", &["]]", "|"])
        {
            let mut items = Vec::new();
            if let Some(analysis) = analysis {
                collect_anchor_completions(analysis, None, &mut items);
            }
            return items;
        }

        if let Some(wiki_pos) = prefix.rfind("[[") {
            let tail = &prefix[wiki_pos + 2..];
            if !tail.contains("]]")
                && !tail.contains('|')
                && let Some((typed_prefix, partial_id)) = tail.split_once(':')
            {
                let typed_prefix = typed_prefix.trim();
                if LSP_ENTITY_REF_PREFIXES.contains(&typed_prefix) {
                    let partial_id = partial_id.trim();
                    let mut seen = HashSet::new();
                    let mut items = Vec::new();
                    for (doc, entity, _) in self.workspace.entities_for_prefix(typed_prefix) {
                        if entity.id.starts_with(partial_id) && seen.insert(entity.id.clone()) {
                            let kind_label = entity.label.as_deref().unwrap_or(&entity.kind);
                            items.push(json!({
                                "label": entity.id,
                                "kind": 18,
                                "detail": format!("{kind_label} ({})", doc.rel_path)
                            }));
                        }
                    }
                    let local_entities;
                    let entities = if let Some(doc) = cached {
                        &doc.entities
                    } else if let Some(analysis) = analysis {
                        local_entities = lsp_scan_source_entities(text, &analysis.fences);
                        &local_entities
                    } else {
                        local_entities = Vec::new();
                        &local_entities
                    };
                    for (entity, _) in entities {
                        if lsp_entity_prefix(&entity.kind) == typed_prefix
                            && entity.id.starts_with(partial_id)
                            && seen.insert(entity.id.clone())
                        {
                            items.push(json!({
                                "label": entity.id,
                                "kind": 18,
                                "detail": entity.label.as_deref().unwrap_or(&entity.kind)
                            }));
                        }
                    }
                    return items;
                }
            }
        }

        if let Some(wiki_pos) = prefix.rfind("[[") {
            let tail = &prefix[wiki_pos + 2..];
            if !tail.contains("]]") && !tail.contains('|') {
                if let Some((raw_note, _)) = tail.split_once('#') {
                    let note = raw_note.trim();
                    let mut items = Vec::new();
                    if let Some(target_doc) = self.workspace.resolve_wikilink(uri, note)
                        && let Some(target_analysis) = &target_doc.analysis
                    {
                        collect_anchor_completions(
                            target_analysis,
                            Some(&target_doc.rel_path),
                            &mut items,
                        );
                    }
                    if let Some(note_link) = self.render_options.note_links.get(note) {
                        for (heading, id) in &note_link.headings {
                            items.push(json!({
                                "label": id,
                                "kind": 18,
                                "detail": format!("{}: {}", note_link.href, heading)
                            }));
                        }
                    }
                    return items;
                }

                let mut items = Vec::new();
                let mut seen = HashSet::new();
                for (key, note) in &self.render_options.note_links {
                    seen.insert(key.clone());
                    items.push(json!({
                        "label": key,
                        "kind": 17,
                        "detail": note.href
                    }));
                }
                for doc in self.workspace.docs() {
                    if doc.uri == uri || !seen.insert(doc.rel_stem.clone()) {
                        continue;
                    }
                    let mut item = json!({
                        "label": doc.rel_stem,
                        "kind": 17,
                        "detail": doc.rel_path
                    });
                    if let Some(title) = doc_title(doc) {
                        item["documentation"] = json!(title);
                    }
                    items.push(item);
                }
                return items;
            }
        }

        if let Some(var_start) = prefix.rfind("{{")
            && !prefix[var_start + 2..].contains("}}")
        {
            let typed = &prefix[var_start + 2..];
            let include_short = !typed.trim_start().starts_with("vars.");
            let mut items = Vec::new();
            if let Some(vars) = self.merged_vars(analysis) {
                let mut pairs = Vec::new();
                flatten_vars(&vars, String::new(), &mut pairs);
                for (path, val) in pairs {
                    items.push(json!({
                        "label": format!("vars.{path}"),
                        "kind": 6,
                        "detail": val
                    }));
                    if include_short {
                        items.push(json!({
                            "label": path,
                            "kind": 6,
                            "detail": val
                        }));
                    }
                }
            }
            return items;
        }

        if is_citation_context(prefix) {
            let keys = self.collect_citation_keys(analysis);
            return keys
                .into_iter()
                .map(|(key, detail)| {
                    json!({
                        "label": key,
                        "kind": 18,
                        "detail": detail
                    })
                })
                .collect();
        }

        if is_crossref_context(prefix) {
            let mut items = Vec::new();
            let mut seen_labels = HashSet::new();
            if let Some(analysis) = analysis {
                for label in &analysis.labels {
                    if is_crossref_label_id(&label.id) && seen_labels.insert(label.id.clone()) {
                        items.push(json!({
                            "label": label.id,
                            "kind": 18,
                            "detail": format!("line {}", label.span.line)
                        }));
                    }
                }
            }
            for doc in self.workspace.docs() {
                if doc.uri == uri {
                    continue;
                }
                if let Some(doc_analysis) = &doc.analysis {
                    for label in &doc_analysis.labels {
                        if is_crossref_label_id(&label.id) && seen_labels.insert(label.id.clone()) {
                            items.push(json!({
                                "label": label.id,
                                "kind": 18,
                                "detail": format!("{} (line {})", doc.rel_path, label.span.line)
                            }));
                        }
                    }
                }
            }
            let mut seen_policies = HashSet::new();
            for (doc, policy, _) in self.workspace.all_policies() {
                if seen_policies.insert(policy.id.clone()) {
                    items.push(json!({
                        "label": format!("policy:{}", policy.id),
                        "kind": 18,
                        "detail": format!("{} ({})", policy.title, doc.rel_path),
                        "documentation": {
                            "kind": "markdown",
                            "value": format_policy_hover(policy, Some(&doc.rel_path))
                        }
                    }));
                }
            }
            if let Some(doc) = cached {
                for (policy, _) in &doc.policies {
                    if seen_policies.insert(policy.id.clone()) {
                        items.push(json!({
                            "label": format!("policy:{}", policy.id),
                            "kind": 18,
                            "detail": policy.title,
                            "documentation": {
                                "kind": "markdown",
                                "value": format_policy_hover(policy, None)
                            }
                        }));
                    }
                }
            } else if let Some(analysis) = analysis {
                for (policy, _) in extract_policies_from_fences(&analysis.fences) {
                    if seen_policies.insert(policy.id.clone()) {
                        items.push(json!({
                            "label": format!("policy:{}", policy.id),
                            "kind": 18,
                            "detail": policy.title,
                            "documentation": {
                                "kind": "markdown",
                                "value": format_policy_hover(&policy, None)
                            }
                        }));
                    }
                }
            }
            return items;
        }

        if is_unclosed_prefix(prefix, "](", &[")", " ", "\t"])
            && let Some(link_open) = prefix.rfind("](")
        {
            let tail = &prefix[link_open + 2..];
            if let Some((raw_path, _)) = tail.split_once('#') {
                let mut items = Vec::new();
                if let Some(target_doc) = self.workspace.resolve_relative_link(uri, raw_path)
                    && let Some(target_analysis) = &target_doc.analysis
                {
                    collect_anchor_completions(
                        target_analysis,
                        Some(&target_doc.rel_path),
                        &mut items,
                    );
                }
                return items;
            }
            if !tail.contains("://") && !tail.starts_with("mailto:") {
                let current_dir = self
                    .workspace
                    .get(uri)
                    .and_then(|d| d.path.as_ref())
                    .and_then(|p| p.parent().map(PathBuf::from))
                    .or_else(|| uri_to_path(uri).and_then(|p| p.parent().map(PathBuf::from)));
                let mut items = Vec::new();
                for doc in self.workspace.docs() {
                    if doc.uri == uri {
                        continue;
                    }
                    let rel = match (&current_dir, &doc.path) {
                        (Some(from_dir), Some(to_file)) => relative_path_between(from_dir, to_file),
                        _ => doc.rel_path.clone(),
                    };
                    let mut item = json!({
                        "label": rel,
                        "kind": 17,
                        "detail": doc.rel_path
                    });
                    if let Some(title) = doc_title(doc) {
                        item["documentation"] = json!(title);
                    }
                    items.push(item);
                }
                return items;
            }
        }

        Vec::new()
    }
}

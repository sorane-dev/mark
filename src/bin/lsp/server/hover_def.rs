// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use serde_json::{Value, json};
use sorane_mark::{
    DocumentAnalysis, LinkKind, analyze, extract_policies_from_fences, lsp_entity_prefix,
    lsp_scan_source_entities,
};

use super::{
    super::{
        fences::{fence_hover, fence_src_target_at},
        helpers::*,
        utf16::{Position, Utf16Index},
        workspace::{WorkspaceDoc, path_to_uri},
    },
    Server,
};

impl Server {
    pub(super) fn definition(&self, uri: &str, text: &str, position: Position) -> Option<Value> {
        let cached = self.workspace.get(uri).filter(|d| d.text == text);
        let index = cached
            .map(WorkspaceDoc::utf16_index)
            .unwrap_or_else(|| Utf16Index::new(text));
        let cursor = index.position_to_byte(position);
        let owned_analysis;
        let analysis = if let Some(doc) = cached {
            doc.analysis.as_ref()
        } else {
            owned_analysis = analyze(text, &self.render_options).ok();
            owned_analysis.as_ref()
        };

        if let Some(analysis) = analysis
            && let Some(link) = analysis
                .links
                .iter()
                .find(|l| span_contains(&l.span, cursor))
        {
            match link.kind {
                LinkKind::Markdown => {
                    if let Some(frag) = link.target.strip_prefix('#') {
                        if frag.is_empty() {
                            return None;
                        }
                        let target_span = find_anchor_span(analysis, frag)?;
                        return Some(json!({
                            "uri": uri,
                            "range": index.span_to_range(target_span.start, target_span.end)
                        }));
                    }
                    let target_doc = self.workspace.resolve_relative_link(uri, &link.target)?;
                    let frag = link
                        .target
                        .split_once('#')
                        .map(|(_, f)| f)
                        .filter(|f| !f.is_empty());
                    return Some(doc_target_location(target_doc, frag));
                }
                LinkKind::WikiHeading => {
                    let target_span = analysis
                        .headings
                        .iter()
                        .find(|h| h.id == link.target || h.text.eq_ignore_ascii_case(&link.target))
                        .map(|h| h.span.clone())?;
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(target_span.start, target_span.end)
                    }));
                }
                LinkKind::WikiNote => {
                    let (note_part, frag) = link
                        .target
                        .split_once('#')
                        .map_or((link.target.as_str(), None), |(n, f)| {
                            (n, (!f.is_empty()).then_some(f))
                        });
                    let target_doc = self.workspace.resolve_wikilink(uri, note_part)?;
                    return Some(doc_target_location(target_doc, frag));
                }
                LinkKind::CrossRef => {
                    if let Some(policy_id) = link.target.strip_prefix("policy:") {
                        if let Some((target_doc, _, span)) = self.workspace.find_policy(policy_id) {
                            return Some(json!({
                                "uri": target_doc.uri,
                                "range": target_doc.utf16_index().span_to_range(span.start, span.end)
                            }));
                        }
                        let span = if let Some(doc) = cached {
                            doc.policy_ids
                                .contains(policy_id)
                                .then(|| doc.policies.iter().find(|(item, _)| item.id == policy_id))
                                .flatten()?
                                .1
                                .clone()
                        } else {
                            extract_policies_from_fences(&analysis.fences)
                                .into_iter()
                                .find(|(item, _)| item.id == policy_id)?
                                .1
                        };
                        return Some(json!({
                            "uri": uri,
                            "range": index.span_to_range(span.start, span.end)
                        }));
                    }
                    if let Some(target_span) = find_anchor_span(analysis, &link.target) {
                        return Some(json!({
                            "uri": uri,
                            "range": index.span_to_range(target_span.start, target_span.end)
                        }));
                    }
                    let (target_doc, target_span) =
                        find_workspace_crossref_target(&self.workspace, &link.target)?;
                    return Some(json!({
                        "uri": target_doc.uri,
                        "range": target_doc
                            .utf16_index()
                            .span_to_range(target_span.start, target_span.end)
                    }));
                }
                LinkKind::MystRef => {
                    let target_span = find_anchor_span(analysis, &link.target)?;
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(target_span.start, target_span.end)
                    }));
                }
                LinkKind::EntityRef => {
                    let (prefix, id) = link.target.split_once(':')?;
                    if let Some((target_doc, _, span)) = self.workspace.find_entity(prefix, id) {
                        return Some(json!({
                            "uri": target_doc.uri,
                            "range": target_doc.utf16_index().span_to_range(span.start, span.end)
                        }));
                    }
                    let local_entities;
                    let entities = if let Some(doc) = cached {
                        &doc.entities
                    } else {
                        local_entities = lsp_scan_source_entities(text, &analysis.fences);
                        &local_entities
                    };
                    if let Some((_, span)) = entities
                        .iter()
                        .find(|(e, _)| lsp_entity_prefix(&e.kind) == prefix && e.id == id)
                    {
                        return Some(json!({
                            "uri": uri,
                            "range": index.span_to_range(span.start, span.end)
                        }));
                    }
                    return None;
                }
                _ => return None,
            }
        }

        if let Some((ref_id, _, _)) = policy_ref_id_at(text, cursor) {
            if let Some((target_doc, _, span)) = self.workspace.find_policy(&ref_id) {
                return Some(json!({
                    "uri": target_doc.uri,
                    "range": target_doc.utf16_index().span_to_range(span.start, span.end)
                }));
            }
            if let Some(doc) = cached {
                if let Some((_, span)) = doc
                    .policy_ids
                    .contains(&ref_id)
                    .then(|| doc.policies.iter().find(|(item, _)| item.id == ref_id))
                    .flatten()
                {
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(span.start, span.end)
                    }));
                }
            } else if let Some(analysis) = analysis
                && let Some((_, span)) = extract_policies_from_fences(&analysis.fences)
                    .into_iter()
                    .find(|(item, _)| item.id == ref_id)
            {
                return Some(json!({
                    "uri": uri,
                    "range": index.span_to_range(span.start, span.end)
                }));
            }
        }

        if let Some((inc_path, _, _)) = include_target_at(text, cursor)
            && let Some(target_doc) = self.workspace.resolve_include(uri, &inc_path)
        {
            return Some(doc_target_location(target_doc, None));
        }

        if let Some((src_path, _, _)) = fence_src_target_at(text, cursor)
            && let Ok(target_path) = self.workspace.resolve_fence_src(uri, &src_path)
        {
            return Some(json!({
                "uri": path_to_uri(&target_path),
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 0, "character": 0 }
                }
            }));
        }

        if let Some(analysis) = analysis {
            for footnote in &analysis.footnotes {
                if footnote
                    .references
                    .iter()
                    .any(|span| span_contains(span, cursor))
                    && let Some(def) = footnote.defined.first()
                {
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(def.start, def.end)
                    }));
                }
            }

            if let Some((_, key, _)) = placeholder_at(text, cursor)
                && let Some(vars) = analysis
                    .metadata
                    .as_ref()
                    .and_then(|m| m.values.get("vars"))
                && lookup_var(vars, key).is_some()
            {
                let (start, end) = find_var_definition_span(text, key);
                return Some(json!({
                    "uri": uri,
                    "range": index.span_to_range(start, end)
                }));
            }
        }

        None
    }

    pub(super) fn hover(&self, uri: &str, text: &str, position: Position) -> Option<Value> {
        let cached = self.workspace.get(uri).filter(|d| d.text == text);
        let index = cached
            .map(WorkspaceDoc::utf16_index)
            .unwrap_or_else(|| Utf16Index::new(text));
        let cursor = index.position_to_byte(position);
        let owned_analysis;
        let analysis = if let Some(doc) = cached {
            doc.analysis.as_ref()
        } else {
            owned_analysis = analyze(text, &self.render_options).ok();
            owned_analysis.as_ref()
        };

        if let Some(analysis) = analysis
            && let Some(link) = analysis
                .links
                .iter()
                .find(|l| span_contains(&l.span, cursor))
        {
            let range = index.span_to_range(link.span.start, link.span.end);
            let value = match link.kind {
                LinkKind::Term => match self.render_options.glossary.get(&link.target) {
                    Some(term) => {
                        let mut md = format!("**{}**", term.title);
                        if let Some(desc) = &term.description {
                            md.push_str(&format!("\n\n{desc}"));
                        }
                        md.push_str(&format!("\n\nLink: `{}`", term.href));
                        md
                    }
                    None => format!("Unknown glossary term: `{}`", link.target),
                },
                LinkKind::Markdown => {
                    if let Some(frag) = link.target.strip_prefix('#') {
                        if frag.is_empty() {
                            return None;
                        }
                        describe_anchor(analysis, frag)?
                    } else {
                        let target_doc = self.workspace.resolve_relative_link(uri, &link.target)?;
                        let frag = link
                            .target
                            .split_once('#')
                            .map(|(_, f)| f)
                            .filter(|f| !f.is_empty());
                        describe_workspace_target(target_doc, frag)
                    }
                }
                LinkKind::WikiHeading => analysis
                    .headings
                    .iter()
                    .find(|h| h.id == link.target || h.text.eq_ignore_ascii_case(&link.target))
                    .map(|h| {
                        format!(
                            "**Heading (h{})**: {} (`#{}`)\n\nLine {}",
                            h.level, h.text, h.id, h.span.line
                        )
                    })?,
                LinkKind::WikiNote => {
                    let (note_part, frag) = link
                        .target
                        .split_once('#')
                        .map_or((link.target.as_str(), None), |(n, f)| {
                            (n, (!f.is_empty()).then_some(f))
                        });
                    let target_doc = self.workspace.resolve_wikilink(uri, note_part)?;
                    describe_workspace_target(target_doc, frag)
                }
                LinkKind::CrossRef => {
                    if let Some(policy_id) = link.target.strip_prefix("policy:") {
                        if let Some((target_doc, item, _)) = self.workspace.find_policy(policy_id) {
                            format_policy_hover(item, Some(&target_doc.rel_path))
                        } else if let Some(doc) = cached {
                            let (item, _) = doc
                                .policy_ids
                                .contains(policy_id)
                                .then(|| doc.policies.iter().find(|(item, _)| item.id == policy_id))
                                .flatten()?;
                            format_policy_hover(item, None)
                        } else {
                            let (item, _) = extract_policies_from_fences(&analysis.fences)
                                .into_iter()
                                .find(|(item, _)| item.id == policy_id)?;
                            format_policy_hover(&item, None)
                        }
                    } else if let Some(local) = describe_anchor(analysis, &link.target) {
                        local
                    } else if let Some((target_doc, _)) =
                        find_workspace_crossref_target(&self.workspace, &link.target)
                    {
                        describe_workspace_target(target_doc, Some(&link.target))
                    } else {
                        return None;
                    }
                }
                LinkKind::MystRef => describe_anchor(analysis, &link.target)?,
                LinkKind::Citation => {
                    let known = self.collect_citation_keys(Some(analysis));
                    let keys = citation_keys_from_raw(&link.target);
                    let lines: Vec<String> = keys
                        .into_iter()
                        .map(|key| match known.get(key) {
                            Some(detail) => format!("- `@{key}`: {detail}"),
                            None => format!("- `@{key}`: unresolved citation"),
                        })
                        .collect();
                    format!("**Citations**\n\n{}", lines.join("\n"))
                }
                LinkKind::EntityRef => {
                    let (prefix, id) = link.target.split_once(':')?;
                    if let Some((target_doc, entity, span)) = self.workspace.find_entity(prefix, id)
                    {
                        format_entity_hover(prefix, entity, Some(&target_doc.rel_path), span.line)
                    } else {
                        let local_entities;
                        let entities = if let Some(doc) = cached {
                            &doc.entities
                        } else {
                            local_entities = lsp_scan_source_entities(text, &analysis.fences);
                            &local_entities
                        };
                        let (entity, span) = entities
                            .iter()
                            .find(|(e, _)| lsp_entity_prefix(&e.kind) == prefix && e.id == id)?;
                        format_entity_hover(prefix, entity, None, span.line)
                    }
                }
                _ => return None,
            };
            return Some(json!({
                "contents": {
                    "kind": "markdown",
                    "value": value
                },
                "range": range
            }));
        }

        if let Some((ref_id, start, end)) = policy_ref_id_at(text, cursor) {
            let md = if let Some((target_doc, item, _)) = self.workspace.find_policy(&ref_id) {
                Some(format_policy_hover(item, Some(&target_doc.rel_path)))
            } else if let Some(doc) = cached {
                doc.policy_ids
                    .contains(&ref_id)
                    .then(|| doc.policies.iter().find(|(item, _)| item.id == ref_id))
                    .flatten()
                    .map(|(item, _)| format_policy_hover(item, None))
            } else {
                analysis.and_then(|a| {
                    extract_policies_from_fences(&a.fences)
                        .into_iter()
                        .find(|(item, _)| item.id == ref_id)
                        .map(|(item, _)| format_policy_hover(&item, None))
                })
            };
            if let Some(value) = md {
                return Some(json!({
                    "contents": {
                        "kind": "markdown",
                        "value": value
                    },
                    "range": index.span_to_range(start, end)
                }));
            }
        }

        if let Some((inc_path, start, end)) = include_target_at(text, cursor) {
            let md = if let Some(target_doc) = self.workspace.resolve_include(uri, &inc_path) {
                let header = describe_workspace_target(target_doc, None);
                let snippet: String = target_doc
                    .text
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .take(5)
                    .collect::<Vec<_>>()
                    .join("\n");
                if snippet.is_empty() {
                    header
                } else {
                    format!("{header}\n\n```markdown\n{snippet}\n```")
                }
            } else if let Some(raw) = self.render_options.includes.get(&inc_path).or_else(|| {
                self.render_options
                    .includes
                    .get(inc_path.strip_prefix("./").unwrap_or(&inc_path))
            }) {
                let snippet: String = raw
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .take(5)
                    .collect::<Vec<_>>()
                    .join("\n");
                if snippet.is_empty() {
                    format!("**Include** `{inc_path}`")
                } else {
                    format!("**Include** `{inc_path}`\n\n```markdown\n{snippet}\n```")
                }
            } else {
                String::new()
            };
            if !md.is_empty() {
                return Some(json!({
                    "contents": {
                        "kind": "markdown",
                        "value": md
                    },
                    "range": index.span_to_range(start, end)
                }));
            }
        }

        if let Some((src_path, start, end)) = fence_src_target_at(text, cursor) {
            let md = match self.workspace.resolve_fence_src(uri, &src_path) {
                Ok(target_path) => {
                    let preview = std::fs::File::open(&target_path)
                        .ok()
                        .and_then(|mut file| {
                            use std::io::Read as _;
                            let mut buf = Vec::new();
                            file.by_ref().take(4096).read_to_end(&mut buf).ok()?;
                            String::from_utf8(buf).ok()
                        })
                        .map(|raw| raw.lines().take(5).collect::<Vec<_>>().join("\n"))
                        .unwrap_or_default();
                    if preview.is_empty() {
                        format!("**Fence Asset** `{src_path}`")
                    } else {
                        format!("**Fence Asset** `{src_path}`\n\n```text\n{preview}\n```")
                    }
                }
                Err(reason) => format!("**Fence Asset** `{src_path}`\n\nWarning: {reason}"),
            };
            return Some(json!({
                "contents": {
                    "kind": "markdown",
                    "value": md
                },
                "range": index.span_to_range(start, end)
            }));
        }

        if let Some((doc_md, start, end)) = directive_hover_at(text, cursor) {
            return Some(json!({
                "contents": {
                    "kind": "markdown",
                    "value": doc_md
                },
                "range": index.span_to_range(start, end)
            }));
        }

        if let Some(analysis) = analysis {
            for footnote in &analysis.footnotes {
                if let Some(ref_span) = footnote
                    .references
                    .iter()
                    .find(|span| span_contains(span, cursor))
                    && let Some(def) = footnote.defined.first()
                {
                    let snippet = text.get(def.start..def.end).unwrap_or("").trim();
                    return Some(json!({
                        "contents": {
                            "kind": "markdown",
                            "value": format!("**Footnote `[^{}]`** (line {})\n\n{}", footnote.label, def.line, snippet)
                        },
                        "range": index.span_to_range(ref_span.start, ref_span.end)
                    }));
                }
            }
        }

        if let Some((span, key, _)) = placeholder_at(text, cursor)
            && let Some(vars) = self.merged_vars(analysis)
            && let Some(value) = lookup_var(&vars, key)
        {
            return Some(json!({
                "contents": {
                    "kind": "markdown",
                    "value": format!("**Front matter variable** `{{{key}}}`\n\nValue: `{value}`")
                },
                "range": index.span_to_range(span.start, span.end)
            }));
        }

        if let Some(h) = fence_hover(text, cursor, &index) {
            return Some(h);
        }

        None
    }

    pub(super) fn merged_vars(&self, analysis: Option<&DocumentAnalysis>) -> Option<Value> {
        let mut map = serde_json::Map::new();
        for (k, v) in &self.render_options.vars {
            map.insert(k.clone(), v.clone());
        }
        if let Some(Value::Object(fm_vars)) = analysis
            .and_then(|a| a.metadata.as_ref())
            .and_then(|m| m.values.get("vars"))
        {
            for (k, v) in fm_vars {
                map.insert(k.clone(), v.clone());
            }
        }
        (!map.is_empty()).then_some(Value::Object(map))
    }

    pub(super) fn collect_citation_keys(
        &self,
        analysis: Option<&DocumentAnalysis>,
    ) -> BTreeMap<String, String> {
        let mut keys = BTreeMap::new();
        if let Some(analysis) = analysis {
            for fence in &analysis.fences {
                match fence.language.as_str() {
                    "bib" | "bibtex" => {
                        extract_bibtex_keys(&fence.source, "inline BibTeX", &mut keys)
                    }
                    "csl-json" => extract_csl_keys(&fence.source, "inline CSL-JSON", &mut keys),
                    _ => {}
                }
            }
        }
        for (path, content) in &self.render_options.bibliographies {
            match path.rsplit('.').next() {
                Some("bib" | "bibtex") => {
                    extract_bibtex_keys(content, &format!("bibliography {path}"), &mut keys);
                }
                Some("json") => {
                    extract_csl_keys(content, &format!("bibliography {path}"), &mut keys);
                }
                _ => {}
            }
        }
        keys
    }
}

fn format_entity_hover(
    prefix: &str,
    entity: &sorane_mark::ExtractedEntity,
    rel_path: Option<&str>,
    line: usize,
) -> String {
    let mut out = format!("**Entity** `{prefix}:{}` (`{}`)", entity.id, entity.kind);
    if let Some(ref label) = entity.label
        && !label.trim().is_empty()
    {
        out.push_str("\n\n");
        out.push_str(label.trim());
    }
    if let Some(ref anchor) = entity.anchor {
        out.push_str(&format!("\n\nAnchor: `#{anchor}`"));
    }
    match rel_path {
        Some(path) => out.push_str(&format!("\n\nDeclared in `{path}` (line {line})")),
        None => out.push_str(&format!("\n\nDeclared at line {line}")),
    }
    out
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use serde_json::{Value, json};
use sorane_mark::{RenderOptions, lsp_entity_prefix};

use super::{
    navigation::{cached_doc_for, collect_policy_occurrences},
    utf16::Utf16Index,
    workspace::{WorkspaceDoc, WorkspaceIndex},
};

pub(crate) fn code_lenses(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    render_options: &RenderOptions,
) -> Vec<Value> {
    let Some(text) = open_docs.get(uri) else {
        return Vec::new();
    };
    let cached = cached_doc_for(workspace, uri, text);
    let owned_analysis;
    let analysis = match cached {
        Some(doc) => doc.analysis.as_ref(),
        None => {
            owned_analysis = sorane_mark::analyze(text, render_options).ok();
            owned_analysis.as_ref()
        }
    };
    let index = cached.map_or_else(|| Utf16Index::new(text), WorkspaceDoc::utf16_index);

    let mut lenses = Vec::new();

    // Policy reference counts
    if let Some(doc) = cached
        && !doc.policies.is_empty()
    {
        let mut ref_counts: HashMap<String, usize> = HashMap::new();
        for wdoc in workspace.docs() {
            for (pid, _, _, is_def) in collect_policy_occurrences(&wdoc.text) {
                if !is_def {
                    *ref_counts.entry(pid).or_insert(0) += 1;
                }
            }
        }
        if !workspace.docs().any(|d| d.uri == uri) {
            for (pid, _, _, is_def) in collect_policy_occurrences(text) {
                if !is_def {
                    *ref_counts.entry(pid).or_insert(0) += 1;
                }
            }
        }
        for (item, span) in &doc.policies {
            let count = ref_counts.get(&item.id).copied().unwrap_or(0);
            let pos = index.byte_to_position(span.start);
            let title = if count == 1 {
                "1 reference".to_owned()
            } else {
                format!("{count} references")
            };
            lenses.push(json!({
                "range": { "start": pos, "end": pos },
                "command": {
                    "title": title,
                    "command": "sorane.showReferences",
                    "arguments": [uri, pos]
                }
            }));
        }
    }

    // Typed specification entity reference counts
    if let Some(doc) = cached
        && !doc.entities.is_empty()
    {
        // Count `[[prefix:id]]` references across workspace documents
        let mut ref_counts: HashMap<(String, String), usize> = HashMap::new();
        for wdoc in workspace.docs() {
            count_entity_refs_in_text(&wdoc.text, &mut ref_counts);
        }
        if !workspace.docs().any(|d| d.uri == uri) {
            count_entity_refs_in_text(text, &mut ref_counts);
        }
        for (entity, span) in &doc.entities {
            let prefix = lsp_entity_prefix(&entity.kind).to_owned();
            let count = ref_counts
                .get(&(prefix, entity.id.clone()))
                .copied()
                .unwrap_or(0);
            let pos = index.byte_to_position(span.start);
            let title = if count == 1 {
                "1 reference".to_owned()
            } else {
                format!("{count} references")
            };
            lenses.push(json!({
                "range": { "start": pos, "end": pos },
                "command": {
                    "title": title,
                    "command": "sorane.showReferences",
                    "arguments": [uri, pos]
                }
            }));
        }
    }

    // Decision table FEEL verification status
    #[cfg(feature = "specifications")]
    if let Some(a) = analysis {
        let decision_fences: Vec<_> = a
            .fences
            .iter()
            .filter(|f| matches!(f.language.as_str(), "decision-table" | "decision"))
            .collect();
        if !decision_fences.is_empty()
            && let Ok(report) = sorane_mark::verify_decision_tables(text, render_options)
        {
            for fence in decision_fences {
                let pos = index.byte_to_position(fence.span.start);
                let title = if report.ok {
                    format!(
                        "FEEL valid ({}/{} tests)",
                        report.tests_passed, report.total_tests
                    )
                } else {
                    let issues = report
                        .tables
                        .iter()
                        .map(|t| t.findings.len())
                        .sum::<usize>()
                        + report.total_tests.saturating_sub(report.tests_passed);
                    format!("FEEL check: {issues} issue(s)")
                };
                lenses.push(json!({
                    "range": { "start": pos, "end": pos },
                    "command": {
                        "title": title,
                        "command": "sorane.verifyDecisions",
                        "arguments": [uri]
                    }
                }));
            }
        }
    }

    #[cfg(not(feature = "specifications"))]
    let _ = analysis;

    lenses
}

fn count_entity_refs_in_text(text: &str, counts: &mut HashMap<(String, String), usize>) {
    let mut cursor = 0;
    while let Some(rel) = text[cursor..].find("[[") {
        let start = cursor + rel + 2;
        let Some(end_rel) = text[start..].find("]]") else {
            break;
        };
        let inside = &text[start..start + end_rel];
        cursor = start + end_rel + 2;
        if inside.contains('\n') || inside.contains('\r') {
            continue;
        }
        let target = inside.split('|').next().unwrap_or("").trim();
        if let Some((prefix, id)) = target.split_once(':') {
            let prefix = prefix.trim();
            let id = id.trim();
            if !prefix.is_empty()
                && !id.is_empty()
                && sorane_mark::LSP_ENTITY_REF_PREFIXES.contains(&prefix)
            {
                *counts
                    .entry((prefix.to_owned(), id.to_owned()))
                    .or_insert(0) += 1;
            }
        }
    }
}

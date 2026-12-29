// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::{Value, json};
use sorane_mark::{DocumentAnalysis, TextSpan};

use super::super::{
    utf16::{Position, Range},
    workspace::{WorkspaceDoc, WorkspaceIndex, doc_title, percent_decode},
};

pub(in crate::lsp) fn is_crossref_label_id(id: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "fig:", "tbl:", "eq:", "sec:", "lst:", "algo:", "def:", "ex:",
    ];
    PREFIXES.iter().any(|p| id.starts_with(p))
}

pub(in crate::lsp) fn find_workspace_crossref_target<'a>(
    workspace: &'a WorkspaceIndex,
    raw_target: &str,
) -> Option<(&'a WorkspaceDoc, TextSpan)> {
    for doc in workspace.docs() {
        if let Some(analysis) = &doc.analysis
            && let Some(span) = find_anchor_span(analysis, raw_target)
        {
            return Some((doc, span));
        }
    }
    None
}

pub(in crate::lsp) fn find_anchor_span(
    analysis: &DocumentAnalysis,
    raw_target: &str,
) -> Option<TextSpan> {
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

pub(in crate::lsp) fn ordered_footnote_def(
    analysis: &DocumentAnalysis,
    idx: usize,
) -> Option<TextSpan> {
    let mut ordered: Vec<&sorane_mark::AnalyzedFootnote> = analysis.footnotes.iter().collect();
    ordered.sort_by_key(|f| {
        let first_ref = f.references.first().map_or(usize::MAX, |s| s.start);
        let first_def = f.defined.first().map_or(usize::MAX, |s| s.start);
        (first_ref, first_def)
    });
    ordered.get(idx)?.defined.first().cloned()
}

pub(in crate::lsp) fn describe_anchor(
    analysis: &DocumentAnalysis,
    raw_target: &str,
) -> Option<String> {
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

pub(in crate::lsp) fn collect_anchor_completions(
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

pub(in crate::lsp) fn find_workspace_anchor(
    analysis: &DocumentAnalysis,
    frag: &str,
) -> Option<TextSpan> {
    find_anchor_span(analysis, frag).or_else(|| {
        let decoded = percent_decode(frag);
        analysis
            .headings
            .iter()
            .find(|h| h.text.eq_ignore_ascii_case(frag) || h.text.eq_ignore_ascii_case(&decoded))
            .map(|h| h.span.clone())
    })
}

pub(in crate::lsp) fn doc_target_location(doc: &WorkspaceDoc, frag: Option<&str>) -> Value {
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

pub(in crate::lsp) fn describe_workspace_target(doc: &WorkspaceDoc, frag: Option<&str>) -> String {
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

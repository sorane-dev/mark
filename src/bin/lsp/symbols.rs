// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::{Value, json};
use sorane_mark::{DocumentAnalysis, LabelKind, RenderOptions, analyze, lsp_entity_prefix};

use super::{
    utf16::{Range, Utf16Index},
    workspace::WorkspaceIndex,
};

pub(super) fn document_symbols(
    text: &str,
    render_options: &RenderOptions,
    cached_analysis: Option<&DocumentAnalysis>,
    cached_index: Option<&Utf16Index<'_>>,
) -> Vec<Value> {
    let owned_analysis;
    let analysis = match cached_analysis {
        Some(a) => a,
        None => {
            let Ok(a) = analyze(text, render_options) else {
                return Vec::new();
            };
            owned_analysis = a;
            &owned_analysis
        }
    };
    let owned_index;
    let index = match cached_index {
        Some(idx) => idx,
        None => {
            owned_index = Utf16Index::new(text);
            &owned_index
        }
    };

    struct Node {
        level: u8,
        name: String,
        detail: String,
        range: Range,
        selection_range: Range,
        children: Vec<Node>,
    }

    impl Node {
        fn into_value(self) -> Value {
            let children: Vec<Value> = self.children.into_iter().map(Node::into_value).collect();
            json!({
                "name": self.name,
                "detail": self.detail,
                "kind": 15,
                "range": self.range,
                "selectionRange": self.selection_range,
                "children": children
            })
        }
    }

    let mut roots: Vec<Node> = Vec::new();
    let mut stack: Vec<Node> = Vec::new();
    for heading in &analysis.headings {
        let name = if heading.text.is_empty() {
            format!("#{}", heading.id)
        } else {
            heading.text.clone()
        };
        let node = Node {
            level: heading.level,
            name,
            detail: format!("#{}", heading.id),
            range: index.span_to_range(
                heading.span.start,
                heading.section_end.max(heading.span.end),
            ),
            selection_range: index.span_to_range(heading.span.start, heading.span.end),
            children: Vec::new(),
        };
        while stack.last().is_some_and(|top| top.level >= node.level)
            && let Some(popped) = stack.pop()
        {
            match stack.last_mut() {
                Some(parent) => parent.children.push(popped),
                None => roots.push(popped),
            }
        }
        stack.push(node);
    }
    while let Some(popped) = stack.pop() {
        match stack.last_mut() {
            Some(parent) => parent.children.push(popped),
            None => roots.push(popped),
        }
    }
    roots.into_iter().map(Node::into_value).collect()
}

pub(super) fn workspace_symbols(workspace: &WorkspaceIndex, raw_query: &str) -> Vec<Value> {
    let query = raw_query.trim().to_lowercase();
    let mut items = Vec::new();
    for doc in workspace.docs() {
        let Some(analysis) = &doc.analysis else {
            continue;
        };
        let index = doc.utf16_index();
        for heading in &analysis.headings {
            let name = if heading.text.trim().is_empty() {
                format!("#{}", heading.id)
            } else {
                heading.text.clone()
            };
            if query.is_empty()
                || name.to_lowercase().contains(&query)
                || heading.id.to_lowercase().contains(&query)
            {
                items.push(json!({
                    "name": name,
                    "kind": 15,
                    "containerName": doc.rel_path,
                    "location": {
                        "uri": doc.uri,
                        "range": index.span_to_range(heading.span.start, heading.span.end)
                    }
                }));
                if items.len() >= 500 {
                    return items;
                }
            }
        }
        for label in &analysis.labels {
            if label.kind == LabelKind::Heading
                && analysis
                    .headings
                    .iter()
                    .any(|h| h.span.start == label.span.start && h.span.end == label.span.end)
            {
                continue;
            }
            if query.is_empty() || label.id.to_lowercase().contains(&query) {
                items.push(json!({
                    "name": label.id,
                    "kind": 18,
                    "containerName": doc.rel_path,
                    "location": {
                        "uri": doc.uri,
                        "range": index.span_to_range(label.span.start, label.span.end)
                    }
                }));
                if items.len() >= 500 {
                    return items;
                }
            }
        }
        for (entity, span) in &doc.entities {
            let prefix = lsp_entity_prefix(&entity.kind);
            let key = format!("{prefix}:{}", entity.id);
            let label_match = entity
                .label
                .as_deref()
                .is_some_and(|l| l.to_lowercase().contains(&query));
            if query.is_empty() || key.to_lowercase().contains(&query) || label_match {
                let name = match &entity.label {
                    Some(lbl) if !lbl.trim().is_empty() && lbl.trim() != entity.id => {
                        format!("{key} — {lbl}")
                    }
                    _ => key,
                };
                items.push(json!({
                    "name": name,
                    "kind": 18,
                    "containerName": doc.rel_path,
                    "location": {
                        "uri": doc.uri,
                        "range": index.span_to_range(span.start, span.end)
                    }
                }));
                if items.len() >= 500 {
                    return items;
                }
            }
        }
    }
    items
}

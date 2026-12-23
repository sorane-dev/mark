// SPDX-License-Identifier: MIT OR Apache-2.0

//! Unified cross-document semantic specification graph, coverage analysis,
//! impact analysis, and Mermaid / SVG graph export (`sorane-mark/spec-graph/v1`).

use std::{
    collections::{BTreeMap, BTreeSet, HashSet, VecDeque},
    fmt::Write as _,
};

use serde::Serialize;

use crate::{
    MetadataError, RenderOptions,
    analysis::analyze::LinkKind,
    analysis::spec_extract::{
        entity_anchor_id, entity_prefix_for_kind, extract_specs, scan_source_entities,
    },
    inline::escape,
};

/// Schema identifier emitted by [`build_spec_graph`].
pub const SPEC_GRAPH_SCHEMA_VERSION: &str = "sorane-mark/spec-graph/v1";

/// Unified cross-document specification dependency graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpecGraph {
    pub schema_version: &'static str,
    pub files: Vec<String>,
    pub nodes: Vec<SpecNode>,
    pub edges: Vec<SpecEdge>,
    pub coverage: SpecCoverage,
}

/// A specification entity or document source node in [`SpecGraph`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpecNode {
    pub key: String,
    pub prefix: String,
    pub kind: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub file: String,
    pub anchor: String,
    pub defined: bool,
    pub line: usize,
}

/// A directed reference or traceability edge between two [`SpecNode`]s.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpecEdge {
    pub from: String,
    pub to: String,
    pub relation: String,
    pub file: String,
    pub line: usize,
}

/// Coverage summary computed across all nodes and requirements in a [`SpecGraph`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SpecCoverage {
    pub total_nodes: usize,
    pub defined_nodes: usize,
    pub unresolved_targets: Vec<String>,
    pub requirements: Vec<RequirementCoverage>,
    pub orphan_requirements: Vec<String>,
    pub unreferenced_nodes: Vec<String>,
}

/// Decision and test coverage metrics for a single requirement node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RequirementCoverage {
    pub key: String,
    pub id: String,
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub has_decision: bool,
    pub has_test: bool,
    pub decisions: Vec<String>,
    pub tests: Vec<String>,
}

/// Reverse-dependency impact analysis result starting from a target entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImpactReport {
    pub root: String,
    pub found: bool,
    pub impacted_nodes: Vec<String>,
    pub impacted_files: Vec<String>,
    pub edges: Vec<SpecEdge>,
}

struct PendingEntityRef {
    from_key: String,
    from_kind: String,
    raw_ref: String,
    file: String,
    line: usize,
}

struct PendingLinkRef {
    from_doc_file: String,
    target: String,
    relation: &'static str,
    line: usize,
}

/// Build a unified specification dependency graph across `(path, source)` Markdown files.
pub fn build_spec_graph(
    files: &[(&str, &str)],
    options: &RenderOptions,
) -> Result<SpecGraph, MetadataError> {
    let mut file_paths = Vec::with_capacity(files.len());
    let mut nodes: BTreeMap<String, SpecNode> = BTreeMap::new();
    let mut pending_entity_refs = Vec::new();
    let mut pending_links = Vec::new();
    let mut req_seed: BTreeMap<String, (Vec<String>, Vec<String>)> = BTreeMap::new();

    for &(file_path, source) in files {
        file_paths.push(file_path.to_owned());
        let extracted = extract_specs(source, options)?;
        let analyzed = crate::analyze(source, options)?;

        for spec in extracted.specs {
            let line = spec.span.line;
            for entity in spec.entities {
                let prefix = entity_prefix_for_kind(&entity.kind);
                let key = format!("{prefix}:{}", entity.id);
                let anchor = entity
                    .anchor
                    .unwrap_or_else(|| entity_anchor_id(prefix, &entity.id));
                let kind = entity.kind;
                let id = entity.id;

                if prefix == "req"
                    && let Some(val) = spec.data.as_ref()
                    && let Some(reqs) = val.get("requirements").and_then(|v| v.as_array())
                    && let Some(req_obj) = reqs.iter().find(|r| {
                        r.get("id").and_then(|v| v.as_str()).map(str::trim) == Some(id.as_str())
                    })
                {
                    let decisions = json_str_array(req_obj.get("decisions"));
                    let tests = json_str_array(req_obj.get("tests"));
                    req_seed.insert(key.clone(), (decisions, tests));
                }

                nodes.entry(key.clone()).or_insert_with(|| SpecNode {
                    key: key.clone(),
                    prefix: prefix.to_owned(),
                    kind: kind.clone(),
                    id,
                    label: entity.label,
                    file: file_path.to_owned(),
                    anchor,
                    defined: true,
                    line,
                });

                for raw_ref in entity.references {
                    pending_entity_refs.push(PendingEntityRef {
                        from_key: key.clone(),
                        from_kind: kind.clone(),
                        raw_ref,
                        file: file_path.to_owned(),
                        line,
                    });
                }
            }
        }

        // Core fallback ensures consistent graph nodes when `feature = "specifications"` is off.
        for (entity, span) in scan_source_entities(source, &analyzed.fences) {
            let prefix = entity_prefix_for_kind(&entity.kind);
            let key = format!("{prefix}:{}", entity.id);
            let anchor = entity
                .anchor
                .unwrap_or_else(|| entity_anchor_id(prefix, &entity.id));
            let kind = entity.kind;
            let inserted = !nodes.contains_key(&key);
            nodes.entry(key.clone()).or_insert_with(|| SpecNode {
                key: key.clone(),
                prefix: prefix.to_owned(),
                kind: kind.clone(),
                id: entity.id,
                label: entity.label,
                file: file_path.to_owned(),
                anchor,
                defined: true,
                line: span.line,
            });
            if inserted {
                for raw_ref in entity.references {
                    pending_entity_refs.push(PendingEntityRef {
                        from_key: key.clone(),
                        from_kind: kind.clone(),
                        raw_ref,
                        file: file_path.to_owned(),
                        line: span.line,
                    });
                }
            }
        }

        for link in &analyzed.links {
            match link.kind {
                LinkKind::EntityRef => {
                    pending_links.push(PendingLinkRef {
                        from_doc_file: file_path.to_owned(),
                        target: link.target.clone(),
                        relation: "inline-ref",
                        line: link.span.line,
                    });
                }
                LinkKind::CrossRef if link.target.starts_with("policy:") => {
                    pending_links.push(PendingLinkRef {
                        from_doc_file: file_path.to_owned(),
                        target: link.target.clone(),
                        relation: "policy-ref",
                        line: link.span.line,
                    });
                }
                _ => {}
            }
        }
    }

    // Build lookup indexes over defined entities.
    let mut by_id_lower: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut by_anchor_lower: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut by_compact_lower: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (key, node) in &nodes {
        by_id_lower
            .entry(node.id.to_ascii_lowercase())
            .or_default()
            .push(key.clone());
        by_anchor_lower
            .entry(node.anchor.to_ascii_lowercase())
            .or_default()
            .push(key.clone());
        let compact = compact_token(&node.id);
        if !compact.is_empty() {
            by_compact_lower
                .entry(compact)
                .or_default()
                .push(key.clone());
        }
    }

    let mut edge_set: BTreeSet<(String, String, String, String, usize)> = BTreeSet::new();

    for pending in pending_entity_refs {
        let to_key = resolve_or_synthesize_target(
            &pending.raw_ref,
            &pending.from_kind,
            &nodes,
            &by_id_lower,
            &by_anchor_lower,
            &by_compact_lower,
        );
        ensure_target_node(&mut nodes, &to_key);
        let relation =
            infer_edge_relation(&pending.from_kind, nodes.get(&to_key), &pending.raw_ref);
        edge_set.insert((
            pending.from_key,
            to_key,
            relation.to_owned(),
            pending.file,
            pending.line,
        ));
    }

    for pending in pending_links {
        let doc_key = format!("doc:{}", pending.from_doc_file);
        nodes.entry(doc_key.clone()).or_insert_with(|| SpecNode {
            key: doc_key.clone(),
            prefix: "doc".into(),
            kind: "document".into(),
            id: pending.from_doc_file.clone(),
            label: Some(pending.from_doc_file.clone()),
            file: pending.from_doc_file.clone(),
            anchor: String::new(),
            defined: true,
            line: 1,
        });
        ensure_target_node(&mut nodes, &pending.target);
        edge_set.insert((
            doc_key,
            pending.target,
            pending.relation.to_owned(),
            pending.from_doc_file,
            pending.line,
        ));
    }

    let edges: Vec<SpecEdge> = edge_set
        .into_iter()
        .map(|(from, to, relation, file, line)| SpecEdge {
            from,
            to,
            relation,
            file,
            line,
        })
        .collect();
    let nodes_vec: Vec<SpecNode> = nodes.into_values().collect();
    let coverage = compute_coverage(&nodes_vec, &edges, &req_seed);

    Ok(SpecGraph {
        schema_version: SPEC_GRAPH_SCHEMA_VERSION,
        files: file_paths,
        nodes: nodes_vec,
        edges,
        coverage,
    })
}

impl SpecGraph {
    /// Compute the reverse-dependency impact cone starting from `target_key`
    /// (accepts `"prefix:id"` or an entity `id`).
    pub fn impact_of(&self, target_key: &str) -> ImpactReport {
        let trimmed = target_key.trim();
        let root_node = self
            .nodes
            .iter()
            .find(|n| n.key == trimmed)
            .or_else(|| {
                self.nodes
                    .iter()
                    .find(|n| n.key.eq_ignore_ascii_case(trimmed))
            })
            .or_else(|| {
                self.nodes
                    .iter()
                    .find(|n| n.id.eq_ignore_ascii_case(trimmed))
            });

        let Some(root_node) = root_node else {
            return ImpactReport {
                root: trimmed.to_owned(),
                found: false,
                impacted_nodes: Vec::new(),
                impacted_files: Vec::new(),
                edges: Vec::new(),
            };
        };

        let root = root_node.key.clone();
        let mut queue = VecDeque::new();
        let mut visited = HashSet::new();
        let mut impacted_nodes = BTreeSet::new();
        let mut impacted_files = BTreeSet::new();
        let mut impact_edges = Vec::new();
        let mut seen_edges = HashSet::new();

        visited.insert(root.clone());
        queue.push_back(root.clone());
        if !root_node.file.is_empty() {
            impacted_files.insert(root_node.file.clone());
        }

        let node_files: BTreeMap<&str, &str> = self
            .nodes
            .iter()
            .map(|n| (n.key.as_str(), n.file.as_str()))
            .collect();

        while let Some(cur) = queue.pop_front() {
            for edge in &self.edges {
                if edge.to == cur {
                    let edge_key = (
                        edge.from.as_str(),
                        edge.to.as_str(),
                        edge.relation.as_str(),
                        edge.file.as_str(),
                        edge.line,
                    );
                    if seen_edges.insert(edge_key) {
                        impact_edges.push(edge.clone());
                    }
                    if edge.from != root {
                        impacted_nodes.insert(edge.from.clone());
                        if let Some(&file) = node_files.get(edge.from.as_str())
                            && !file.is_empty()
                        {
                            impacted_files.insert(file.to_owned());
                        }
                    }
                    if visited.insert(edge.from.clone()) {
                        queue.push_back(edge.from.clone());
                    }
                }
            }
        }

        ImpactReport {
            root,
            found: true,
            impacted_nodes: impacted_nodes.into_iter().collect(),
            impacted_files: impacted_files.into_iter().collect(),
            edges: impact_edges,
        }
    }
}

/// Export [`SpecGraph`] as a Mermaid `flowchart LR` diagram.
pub fn spec_graph_to_mermaid(graph: &SpecGraph) -> String {
    let mut out = String::from("flowchart LR\n");
    let mut aliases: BTreeMap<&str, String> = BTreeMap::new();
    for (idx, node) in graph.nodes.iter().enumerate() {
        let alias = format!("N{idx}");
        let label = match node.label.as_deref() {
            Some(l) if !l.trim().is_empty() => format!("{}<br/>{}", node.key, l.trim()),
            _ => node.key.clone(),
        };
        let safe_label = mermaid_escape(&label);
        let (open, close) = if node.defined {
            ("[\"", "\"]")
        } else {
            ("([\"", "\"])")
        };
        let _ = writeln!(out, "  {alias}{open}{safe_label}{close}");
        aliases.insert(node.key.as_str(), alias);
    }
    for edge in &graph.edges {
        if let (Some(from_id), Some(to_id)) = (
            aliases.get(edge.from.as_str()),
            aliases.get(edge.to.as_str()),
        ) {
            let rel = mermaid_escape(&edge.relation);
            let _ = writeln!(out, "  {from_id} -->|\"{rel}\"| {to_id}");
        }
    }
    out
}

/// Export [`SpecGraph`] as a deterministic layered standalone SVG diagram.
pub fn spec_graph_to_svg(graph: &SpecGraph) -> String {
    if graph.nodes.is_empty() {
        return String::from(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 360 80\" width=\"360\" height=\"80\" role=\"img\"><title>Empty Specification Graph</title><rect x=\"1\" y=\"1\" width=\"358\" height=\"78\" rx=\"8\" fill=\"#f8fafc\" stroke=\"#cbd5e1\"/><text x=\"180\" y=\"44\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"13\" fill=\"#475569\">No specification entities found</text></svg>\n",
        );
    }

    let mut buckets: BTreeMap<usize, Vec<&SpecNode>> = BTreeMap::new();
    for node in &graph.nodes {
        buckets
            .entry(layer_rank(&node.prefix))
            .or_default()
            .push(node);
    }

    const PAD_X: usize = 24;
    const PAD_Y: usize = 24;
    const NODE_W: usize = 200;
    const NODE_H: usize = 52;
    const COL_GAP: usize = 72;
    const ROW_GAP: usize = 16;

    let columns: Vec<Vec<&SpecNode>> = buckets.into_values().collect();
    let max_rows = columns.iter().map(Vec::len).max().unwrap_or(1);
    let width = PAD_X * 2 + columns.len() * NODE_W + columns.len().saturating_sub(1) * COL_GAP;
    let height = PAD_Y * 2 + max_rows * NODE_H + max_rows.saturating_sub(1) * ROW_GAP;

    let mut coords: BTreeMap<&str, (usize, usize, bool, &SpecNode)> = BTreeMap::new();
    for (col_idx, col) in columns.iter().enumerate() {
        let x = PAD_X + col_idx * (NODE_W + COL_GAP);
        for (row_idx, node) in col.iter().enumerate() {
            let y = PAD_Y + row_idx * (NODE_H + ROW_GAP);
            coords.insert(node.key.as_str(), (x, y, node.defined, node));
        }
    }

    let mut svg = String::with_capacity(1024 + graph.nodes.len() * 180 + graph.edges.len() * 120);
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\">"
    );
    svg.push_str("<title>Specification Dependency Graph</title>\n");
    svg.push_str("<defs><marker id=\"sg-arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"#64748b\"/></marker></defs>\n");
    let _ = writeln!(
        svg,
        "<rect x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" fill=\"#ffffff\"/>"
    );

    svg.push_str("<g fill=\"none\" stroke=\"#64748b\" stroke-width=\"1.4\">\n");
    for edge in &graph.edges {
        let (Some(&(fx, fy, _, _)), Some(&(tx, ty, _, _))) =
            (coords.get(edge.from.as_str()), coords.get(edge.to.as_str()))
        else {
            continue;
        };
        let (x1, y1, x2, y2) = if fx == tx {
            (fx + NODE_W, fy + NODE_H / 2, tx + NODE_W, ty + NODE_H / 2)
        } else if fx < tx {
            (fx + NODE_W, fy + NODE_H / 2, tx, ty + NODE_H / 2)
        } else {
            (fx, fy + NODE_H / 2, tx + NODE_W, ty + NODE_H / 2)
        };
        let dx = if fx == tx {
            34.0
        } else {
            ((x2 as f64 - x1 as f64).abs() * 0.45).max(24.0)
        };
        let c1x = if fx <= tx {
            x1 as f64 + dx
        } else {
            x1 as f64 - dx
        };
        let c2x = if fx == tx {
            x2 as f64 + dx
        } else if fx < tx {
            x2 as f64 - dx
        } else {
            x2 as f64 + dx
        };
        let _ = writeln!(
            svg,
            "  <path d=\"M {x1} {y1} C {c1x:.1} {y1} {c2x:.1} {y2} {x2} {y2}\" marker-end=\"url(#sg-arrow)\"><title>{} -&gt; {} ({})</title></path>",
            escape(&edge.from),
            escape(&edge.to),
            escape(&edge.relation)
        );
    }
    svg.push_str("</g>\n<g font-family=\"sans-serif\">\n");

    for &(x, y, defined, node) in coords.values() {
        let (fill, stroke, dash) = if !defined {
            ("#fef2f2", "#ef4444", " stroke-dasharray=\"4 3\"")
        } else {
            match node.prefix.as_str() {
                "doc" => ("#f8fafc", "#94a3b8", ""),
                "law" | "policy" => ("#eff6ff", "#2563eb", ""),
                "req" => ("#ecfdf5", "#059669", ""),
                "decision" | "rule" => ("#fffbeb", "#d97706", ""),
                "test" => ("#f5f3ff", "#7c3aed", ""),
                _ => ("#f1f5f9", "#475569", ""),
            }
        };
        let title_line = truncate_chars(&node.key, 26);
        let sub_line = node
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| truncate_chars(s, 26))
            .unwrap_or_else(|| truncate_chars(&node.file, 26));
        let _ = writeln!(
            svg,
            "  <g><rect x=\"{x}\" y=\"{y}\" width=\"{NODE_W}\" height=\"{NODE_H}\" rx=\"8\" fill=\"{fill}\" stroke=\"{stroke}\" stroke-width=\"1.5\"{dash}/><text x=\"{}\" y=\"{}\" font-size=\"12\" font-weight=\"600\" fill=\"#0f172a\">{}</text><text x=\"{}\" y=\"{}\" font-size=\"11\" fill=\"#475569\">{}</text><title>{} ({})</title></g>",
            x + 12,
            y + 21,
            escape(&title_line),
            x + 12,
            y + 39,
            escape(&sub_line),
            escape(&node.key),
            escape(&node.file)
        );
    }
    svg.push_str("</g>\n</svg>\n");
    svg
}

fn layer_rank(prefix: &str) -> usize {
    match prefix {
        "doc" => 0,
        "law" | "policy" => 1,
        "req" => 2,
        "adr" | "decision" | "rule" | "op" | "wf" | "ctrl" | "screen" => 3,
        _ => 4,
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn mermaid_escape(s: &str) -> String {
    s.replace('"', "'").replace(['\r', '\n'], " ")
}

fn compact_token(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn json_str_array(val: Option<&serde_json::Value>) -> Vec<String> {
    match val.and_then(|v| v.as_array()) {
        Some(arr) => arr
            .iter()
            .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
            .map(str::to_owned)
            .collect(),
        None => Vec::new(),
    }
}

fn resolve_or_synthesize_target(
    raw_ref: &str,
    from_kind: &str,
    nodes: &BTreeMap<String, SpecNode>,
    by_id_lower: &BTreeMap<String, Vec<String>>,
    by_anchor_lower: &BTreeMap<String, Vec<String>>,
    by_compact_lower: &BTreeMap<String, Vec<String>>,
) -> String {
    let trimmed = raw_ref.trim();
    if let Some((prefix, id)) = trimmed.split_once(':') {
        let prefix = prefix.trim();
        let id = id.trim();
        if crate::analysis::spec_extract::ENTITY_REF_PREFIXES.contains(&prefix) && !id.is_empty() {
            return format!("{prefix}:{id}");
        }
    }
    if nodes.contains_key(trimmed) {
        return trimmed.to_owned();
    }
    let frag = trimmed.rsplit_once('#').map_or(trimmed, |(_, f)| f).trim();
    let cand = frag.trim_start_matches('@');
    let lower = cand.to_ascii_lowercase();
    if let Some(matches) = by_id_lower.get(&lower)
        && let Some(first) = matches.first()
    {
        return first.clone();
    }
    if let Some(matches) = by_anchor_lower.get(&lower)
        && let Some(first) = matches.first()
    {
        return first.clone();
    }
    let compact = compact_token(cand);
    if !compact.is_empty()
        && let Some(matches) = by_compact_lower.get(&compact)
        && let Some(first) = matches.first()
    {
        return first.clone();
    }
    let default_prefix = match from_kind {
        "policy" | "policy-ref" => "policy",
        "scenario" => "req",
        _ => "ref",
    };
    format!("{default_prefix}:{cand}")
}

fn ensure_target_node(nodes: &mut BTreeMap<String, SpecNode>, key: &str) {
    if nodes.contains_key(key) {
        return;
    }
    let (prefix, id) = key.split_once(':').unwrap_or(("ref", key));
    let anchor = entity_anchor_id(prefix, id);
    nodes.insert(
        key.to_owned(),
        SpecNode {
            key: key.to_owned(),
            prefix: prefix.to_owned(),
            kind: prefix.to_owned(),
            id: id.to_owned(),
            label: None,
            file: String::new(),
            anchor,
            defined: false,
            line: 0,
        },
    );
}

fn infer_edge_relation(from_kind: &str, to_node: Option<&SpecNode>, raw_ref: &str) -> &'static str {
    if from_kind == "policy" || from_kind == "policy-ref" {
        return "policy-ref";
    }
    if from_kind == "scenario" {
        return "verifies";
    }
    if let Some(target) = to_node {
        match target.prefix.as_str() {
            "law" | "policy" | "ctrl" if from_kind == "requirement" => return "derived_from",
            "decision" | "rule" => return "decision",
            "test" => return "test",
            "law" => return "basis",
            _ => {}
        }
    }
    let lower = raw_ref.to_ascii_lowercase();
    if lower.contains("decision") || lower.contains("#dt-") {
        "decision"
    } else if lower.contains(".feature") || lower.contains("test") {
        "test"
    } else {
        "references"
    }
}

fn compute_coverage(
    nodes: &[SpecNode],
    edges: &[SpecEdge],
    req_seed: &BTreeMap<String, (Vec<String>, Vec<String>)>,
) -> SpecCoverage {
    let total_nodes = nodes.len();
    let defined_nodes = nodes.iter().filter(|n| n.defined).count();
    let unresolved_targets: Vec<String> = nodes
        .iter()
        .filter(|n| !n.defined)
        .map(|n| n.key.clone())
        .collect();

    let mut incoming: HashSet<&str> = HashSet::new();
    let mut outgoing: HashSet<&str> = HashSet::new();
    for edge in edges {
        outgoing.insert(edge.from.as_str());
        incoming.insert(edge.to.as_str());
    }

    let mut requirements = Vec::new();
    let mut orphan_requirements = Vec::new();
    for node in nodes {
        if node.prefix != "req" || !node.defined {
            continue;
        }
        let mut decisions = BTreeSet::new();
        let mut tests = BTreeSet::new();
        if let Some((seed_d, seed_t)) = req_seed.get(&node.key) {
            decisions.extend(seed_d.iter().cloned());
            tests.extend(seed_t.iter().cloned());
        }
        for edge in edges {
            if edge.from == node.key {
                if edge.relation == "decision" {
                    decisions.insert(edge.to.clone());
                } else if edge.relation == "test" {
                    tests.insert(edge.to.clone());
                }
            } else if edge.to == node.key && edge.relation == "verifies" {
                tests.insert(edge.from.clone());
            }
        }
        let dec_vec: Vec<String> = decisions.into_iter().collect();
        let test_vec: Vec<String> = tests.into_iter().collect();
        let has_decision = !dec_vec.is_empty();
        let has_test = !test_vec.is_empty();
        if !has_decision && !has_test {
            orphan_requirements.push(node.key.clone());
        }
        requirements.push(RequirementCoverage {
            key: node.key.clone(),
            id: node.id.clone(),
            file: node.file.clone(),
            label: node.label.clone(),
            has_decision,
            has_test,
            decisions: dec_vec,
            tests: test_vec,
        });
    }

    let unreferenced_nodes = nodes
        .iter()
        .filter(|n| {
            n.defined
                && n.prefix != "doc"
                && !incoming.contains(n.key.as_str())
                && !outgoing.contains(n.key.as_str())
        })
        .map(|n| n.key.clone())
        .collect();

    SpecCoverage {
        total_nodes,
        defined_nodes,
        unresolved_targets,
        requirements,
        orphan_requirements,
        unreferenced_nodes,
    }
}

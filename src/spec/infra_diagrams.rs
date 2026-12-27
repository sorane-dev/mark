// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
};

use serde_json::Value;

use crate::{
    Theme,
    disclosure::{
        RenderConfig, append_source_disclosure, parse_include_source, source_label_for_lang,
    },
    fence::{DiagramImage, render_image},
    inline::escape,
    util::truncate_chars,
};

use super::{Rendered, attribute, entries, items, nonempty_attr, text, value_with_lang};

const MAX_DIAGRAM_NODES: usize = 48;

pub(super) fn is_diagram_layout(attrs: &str) -> bool {
    matches!(
        attribute(attrs, "layout").as_deref(),
        Some("diagram" | "svg")
    )
}

pub(super) fn wrap_diagram_html(
    source: &str,
    lang: &str,
    source_lang: &str,
    default_title: &str,
    attrs: &str,
    svg: String,
) -> Rendered {
    let include_source = parse_include_source(attrs)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| default_title.into());
    let mut html = render_image(source, lang, attrs, DiagramImage::Svg(svg))?;
    if include_source {
        let config = RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang,
            source_label: source_label_for_lang(lang),
            include_source: true,
        };
        append_source_disclosure(&mut html, &config);
    }
    Ok(html)
}

// ============================================================================
// 1. GitHub Actions Job DAG (`github-actions preview layout=diagram`)
// ============================================================================

pub(super) fn render_github_actions_svg(
    source: &str,
    attrs: &str,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    if !is_diagram_layout(attrs) {
        return Ok(None);
    }
    let (root, _) = value_with_lang(source)?;
    let jobs_val = root
        .get("jobs")
        .filter(|v| v.is_object() && !v.as_object().expect("obj").is_empty())
        .ok_or("GitHub Actions workflow requires a non-empty 'jobs' mapping")?;

    let mut nodes: Vec<(String, String, Vec<String>)> = Vec::new();
    for (job_id, job_val) in entries(jobs_val) {
        if nodes.len() >= MAX_DIAGRAM_NODES {
            return Err(format!(
                "GitHub Actions diagram supports at most {MAX_DIAGRAM_NODES} jobs"
            ));
        }
        let runs_on = match &job_val["runs-on"] {
            Value::String(s) => s.clone(),
            Value::Array(arr) => arr
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", "),
            _ => String::new(),
        };
        let step_count = items(&job_val["steps"]).count();
        let subtitle = if runs_on.is_empty() {
            format!("{step_count} step(s)")
        } else {
            format!("{runs_on} · {step_count} step(s)")
        };
        let needs = match &job_val["needs"] {
            Value::String(s) if !s.trim().is_empty() => vec![s.trim().to_owned()],
            Value::Array(arr) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            _ => Vec::new(),
        };
        nodes.push((job_id.to_owned(), subtitle, needs));
    }

    Ok(Some(render_layered_dag_svg("JOB", &nodes, theme)))
}

// ============================================================================
// 2. Docker Compose Service Graph (`docker-compose preview layout=diagram`)
// ============================================================================

pub(super) fn render_docker_compose_svg(
    source: &str,
    attrs: &str,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    if !is_diagram_layout(attrs) {
        return Ok(None);
    }
    let (root, _) = value_with_lang(source)?;
    let services_val = root
        .get("services")
        .filter(|v| v.is_object() && !v.as_object().expect("obj").is_empty())
        .ok_or("Docker Compose specification requires a non-empty 'services' mapping")?;

    let mut nodes: Vec<(String, String, Vec<String>)> = Vec::new();
    for (svc_name, svc) in entries(services_val) {
        if nodes.len() >= MAX_DIAGRAM_NODES {
            return Err(format!(
                "Docker Compose diagram supports at most {MAX_DIAGRAM_NODES} services"
            ));
        }
        let image = svc
            .get("image")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if svc.get("build").is_some() {
                    "local build".into()
                } else {
                    "service".into()
                }
            });
        let ports: Vec<String> = match &svc["ports"] {
            Value::Array(arr) => arr
                .iter()
                .filter_map(|p| match p {
                    Value::String(s) => Some(s.clone()),
                    Value::Number(n) => Some(n.to_string()),
                    Value::Object(m) => {
                        let pub_p = m
                            .get("published")
                            .map(|v| v.to_string())
                            .unwrap_or_default();
                        let tgt_p = m.get("target").map(|v| v.to_string()).unwrap_or_default();
                        if !tgt_p.is_empty() {
                            Some(format!("{pub_p}:{tgt_p}"))
                        } else {
                            None
                        }
                    }
                    _ => None,
                })
                .take(2)
                .collect(),
            _ => Vec::new(),
        };
        let subtitle = if ports.is_empty() {
            image
        } else {
            format!("{image} ({})", ports.join(", "))
        };
        let deps: Vec<String> = match &svc["depends_on"] {
            Value::Array(arr) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            Value::Object(map) => map.keys().cloned().collect(),
            _ => Vec::new(),
        };
        nodes.push((svc_name.to_owned(), subtitle, deps));
    }

    // Invert dependency direction so upstream dependencies appear on the right (app -> db)
    Ok(Some(render_layered_dag_svg("SVC", &nodes, theme)))
}

// ============================================================================
// 3. Kubernetes Topology Graph (`k8s preview layout=diagram`)
// ============================================================================

struct K8sDiagramNode {
    key: String,
    kind: String,
    name: String,
    layer: usize, // 0=Ingress, 1=Service, 2=Workload, 3=Config/Storage
    pod_labels: HashMap<String, String>,
    selector: HashMap<String, String>,
    edges_to_names: Vec<(usize, String)>,
}

pub(super) fn render_k8s_svg(
    source: &str,
    attrs: &str,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    if !is_diagram_layout(attrs) {
        return Ok(None);
    }
    let (raw_docs, _) = super::parse_yaml_or_json_docs(source, 256)?;
    let mut manifests = Vec::new();
    for doc in raw_docs {
        if doc.get("kind").and_then(Value::as_str) == Some("List")
            && let Some(arr) = doc.get("items").and_then(Value::as_array)
        {
            manifests.extend(arr.iter().cloned());
        } else {
            manifests.push(doc);
        }
    }
    if manifests.is_empty() {
        return Err("expected at least one Kubernetes manifest object".into());
    }
    if manifests.len() > MAX_DIAGRAM_NODES {
        return Err(format!(
            "Kubernetes diagram supports at most {MAX_DIAGRAM_NODES} manifests"
        ));
    }

    let mut nodes = Vec::new();
    for (idx, doc) in manifests.iter().enumerate() {
        let Some(obj) = doc.as_object() else {
            continue;
        };
        let kind = text(obj.get("kind").unwrap_or(&Value::Null)).to_owned();
        if kind.is_empty() {
            continue;
        }
        let name = obj
            .get("metadata")
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("(unnamed)")
            .to_owned();
        let layer = match kind.as_str() {
            "Ingress" | "HTTPRoute" | "Gateway" => 0,
            "Service" => 1,
            "Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet" | "Job" | "CronJob"
            | "Pod" => 2,
            _ => 3,
        };

        let mut pod_labels = HashMap::new();
        let mut selector = HashMap::new();
        let mut edges_to_names = Vec::new();

        if kind == "Service" {
            if let Some(sel) = obj
                .get("spec")
                .and_then(|s| s.get("selector"))
                .and_then(Value::as_object)
            {
                for (k, v) in sel {
                    if let Some(vs) = v.as_str() {
                        selector.insert(k.clone(), vs.to_owned());
                    }
                }
            }
        } else if kind == "Ingress" {
            collect_ingress_services(doc, &mut edges_to_names);
        } else if layer == 2 {
            // Pod template labels
            let tmpl = obj
                .get("spec")
                .and_then(|s| s.get("template"))
                .unwrap_or(doc);
            if let Some(lbls) = tmpl
                .get("metadata")
                .and_then(|m| m.get("labels"))
                .and_then(Value::as_object)
            {
                for (k, v) in lbls {
                    if let Some(vs) = v.as_str() {
                        pod_labels.insert(k.clone(), vs.to_owned());
                    }
                }
            }
            collect_workload_refs(tmpl, &mut edges_to_names);
        }

        nodes.push(K8sDiagramNode {
            key: format!("{kind}/{name}#{idx}"),
            kind,
            name,
            layer,
            pod_labels,
            selector,
            edges_to_names,
        });
    }

    if nodes.is_empty() {
        return Err("no Kubernetes resources available to diagram".into());
    }

    // Group into active layers
    let mut by_layer: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, n) in nodes.iter().enumerate() {
        by_layer.entry(n.layer).or_default().push(i);
    }

    let layer_titles = [
        "Ingress / Edge",
        "Services",
        "Workloads",
        "Config & Storage",
    ];
    let text_color = theme.and_then(|t| t.color("text")).unwrap_or("#1f2937");
    let muted = theme.and_then(|t| t.color("muted")).unwrap_or("#6b7280");
    let accent = theme
        .and_then(|t| t.color("primary"))
        .or_else(|| theme.and_then(|t| t.chart_colors().first().map(String::as_str)))
        .unwrap_or("#2563eb");
    let surface = theme
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#f8fafc");
    let border = theme.and_then(|t| t.color("border")).unwrap_or("#cbd5e1");

    let pad = 20usize;
    let col_w = 195usize;
    let col_gap = 64usize;
    let box_h = 54usize;
    let row_gap = 16usize;
    let header_h = 28usize;

    let active_layers: Vec<(usize, &Vec<usize>)> = by_layer.iter().map(|(&l, v)| (l, v)).collect();
    let max_rows = active_layers
        .iter()
        .map(|(_, v)| v.len())
        .max()
        .unwrap_or(1);
    let width =
        pad * 2 + active_layers.len() * col_w + active_layers.len().saturating_sub(1) * col_gap;
    let height = pad * 2 + header_h + max_rows * box_h + max_rows.saturating_sub(1) * row_gap;

    let mut pos: HashMap<&str, (usize, usize)> = HashMap::new();
    for (col_idx, (_, idxs)) in active_layers.iter().enumerate() {
        let x = pad + col_idx * (col_w + col_gap);
        for (row_idx, &n_idx) in idxs.iter().enumerate() {
            let y = pad + header_h + row_idx * (box_h + row_gap);
            pos.insert(nodes[n_idx].key.as_str(), (x, y));
        }
    }

    let mut svg = String::new();
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" style=\"background:transparent;font-family:ui-sans-serif,system-ui,sans-serif\">"
    );
    let _ = writeln!(
        svg,
        "<defs><marker id=\"k8s-arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"{accent}\"/></marker></defs>"
    );

    for (col_idx, (layer_id, _)) in active_layers.iter().enumerate() {
        let x = pad + col_idx * (col_w + col_gap);
        let label = layer_titles.get(*layer_id).copied().unwrap_or("Resources");
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"11\" font-weight=\"700\" fill=\"{muted}\">{}</text>",
            x + 4,
            pad + 14,
            escape(label)
        );
    }

    // Draw edges
    let mut drawn_edges: HashSet<(&str, &str)> = HashSet::new();
    for src in &nodes {
        let Some(&(sx, sy)) = pos.get(src.key.as_str()) else {
            continue;
        };
        // Explicit named references (Ingress -> Service, Workload -> ConfigMap/Secret/PVC)
        for (target_layer, target_name) in &src.edges_to_names {
            for dst in &nodes {
                if dst.layer == *target_layer
                    && dst.name == *target_name
                    && drawn_edges.insert((src.key.as_str(), dst.key.as_str()))
                    && let Some(&(tx, ty)) = pos.get(dst.key.as_str())
                {
                    draw_edge(&mut svg, sx, sy, tx, ty, col_w, box_h, accent, "k8s-arrow");
                }
            }
        }
        // Service selector -> matching Workload pod template labels
        if src.layer == 1 && !src.selector.is_empty() {
            for dst in &nodes {
                if dst.layer == 2
                    && src
                        .selector
                        .iter()
                        .all(|(k, v)| dst.pod_labels.get(k) == Some(v))
                    && drawn_edges.insert((src.key.as_str(), dst.key.as_str()))
                    && let Some(&(tx, ty)) = pos.get(dst.key.as_str())
                {
                    draw_edge(&mut svg, sx, sy, tx, ty, col_w, box_h, accent, "k8s-arrow");
                }
            }
        }
    }

    // Draw nodes
    for node in &nodes {
        let Some(&(x, y)) = pos.get(node.key.as_str()) else {
            continue;
        };
        let _ = writeln!(
            svg,
            "<g><rect x=\"{x}\" y=\"{y}\" width=\"{col_w}\" height=\"{box_h}\" rx=\"8\" fill=\"{surface}\" stroke=\"{border}\" stroke-width=\"1.5\"/>"
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"10\" font-weight=\"700\" fill=\"{accent}\">{}</text>",
            x + 12,
            y + 18,
            escape(&node.kind)
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"12\" font-weight=\"600\" fill=\"{text_color}\">{}</text></g>",
            x + 12,
            y + 38,
            escape(&truncate_chars(&node.name, 22))
        );
    }

    svg.push_str("</svg>");
    Ok(Some(svg))
}

fn collect_ingress_services(doc: &Value, out: &mut Vec<(usize, String)>) {
    let Some(rules) = doc
        .get("spec")
        .and_then(|s| s.get("rules"))
        .and_then(Value::as_array)
    else {
        return;
    };
    for rule in rules {
        if let Some(paths) = rule
            .get("http")
            .and_then(|h| h.get("paths"))
            .and_then(Value::as_array)
        {
            for p in paths {
                if let Some(svc) = p
                    .get("backend")
                    .and_then(|b| {
                        b.get("service")
                            .and_then(|s| s.get("name"))
                            .or_else(|| b.get("serviceName"))
                    })
                    .and_then(Value::as_str)
                {
                    out.push((1, svc.to_owned()));
                }
            }
        }
    }
}

fn collect_workload_refs(tmpl: &Value, out: &mut Vec<(usize, String)>) {
    let Some(spec) = tmpl.get("spec").and_then(Value::as_object) else {
        return;
    };
    if let Some(vols) = spec.get("volumes").and_then(Value::as_array) {
        for v in vols {
            if let Some(cm) = v
                .get("configMap")
                .and_then(|c| c.get("name"))
                .and_then(Value::as_str)
            {
                out.push((3, cm.to_owned()));
            }
            if let Some(sec) = v
                .get("secret")
                .and_then(|s| s.get("secretName"))
                .and_then(Value::as_str)
            {
                out.push((3, sec.to_owned()));
            }
            if let Some(pvc) = v
                .get("persistentVolumeClaim")
                .and_then(|p| p.get("claimName"))
                .and_then(Value::as_str)
            {
                out.push((3, pvc.to_owned()));
            }
        }
    }
    if let Some(containers) = spec.get("containers").and_then(Value::as_array) {
        for c in containers {
            if let Some(env_from) = c.get("envFrom").and_then(Value::as_array) {
                for ef in env_from {
                    if let Some(cm) = ef
                        .get("configMapRef")
                        .and_then(|r| r.get("name"))
                        .and_then(Value::as_str)
                    {
                        out.push((3, cm.to_owned()));
                    }
                    if let Some(sec) = ef
                        .get("secretRef")
                        .and_then(|r| r.get("name"))
                        .and_then(Value::as_str)
                    {
                        out.push((3, sec.to_owned()));
                    }
                }
            }
            if let Some(envs) = c.get("env").and_then(Value::as_array) {
                for e in envs {
                    if let Some(cm) = e
                        .get("valueFrom")
                        .and_then(|vf| vf.get("configMapKeyRef"))
                        .and_then(|r| r.get("name"))
                        .and_then(Value::as_str)
                    {
                        out.push((3, cm.to_owned()));
                    }
                    if let Some(sec) = e
                        .get("valueFrom")
                        .and_then(|vf| vf.get("secretKeyRef"))
                        .and_then(|r| r.get("name"))
                        .and_then(Value::as_str)
                    {
                        out.push((3, sec.to_owned()));
                    }
                }
            }
        }
    }
}

fn render_layered_dag_svg(
    badge: &str,
    nodes: &[(String, String, Vec<String>)],
    theme: Option<&Theme>,
) -> String {
    let text_color = theme.and_then(|t| t.color("text")).unwrap_or("#1f2937");
    let muted = theme.and_then(|t| t.color("muted")).unwrap_or("#6b7280");
    let accent = theme
        .and_then(|t| t.color("primary"))
        .or_else(|| theme.and_then(|t| t.chart_colors().first().map(String::as_str)))
        .unwrap_or("#2563eb");
    let surface = theme
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#f8fafc");
    let border = theme.and_then(|t| t.color("border")).unwrap_or("#cbd5e1");

    // Compute topological depth (bounded to avoid cycles)
    let mut depth_map: HashMap<&str, usize> = HashMap::new();
    for (id, _, _) in nodes {
        depth_map.insert(id.as_str(), 0);
    }
    for _ in 0..nodes.len().min(16) {
        let mut changed = false;
        for (id, _, deps) in nodes {
            let mut max_d = 0usize;
            for dep in deps {
                if let Some(&dd) = depth_map.get(dep.as_str()) {
                    max_d = max_d.max(dd + 1);
                }
            }
            if let Some(cur) = depth_map.get_mut(id.as_str())
                && max_d > *cur
            {
                *cur = max_d;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    let mut cols: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (idx, (id, _, _)) in nodes.iter().enumerate() {
        let d = depth_map.get(id.as_str()).copied().unwrap_or(0);
        cols.entry(d).or_default().push(idx);
    }

    let col_w = 200usize;
    let col_gap = 64usize;
    let box_h = 56usize;
    let row_gap = 18usize;
    let pad = 20usize;
    let max_rows = cols.values().map(Vec::len).max().unwrap_or(1);
    let width = pad * 2 + cols.len() * col_w + cols.len().saturating_sub(1) * col_gap;
    let height = pad * 2 + max_rows * box_h + max_rows.saturating_sub(1) * row_gap;

    let mut pos: HashMap<&str, (usize, usize)> = HashMap::new();
    for (c_idx, idxs) in cols.values().enumerate() {
        let x = pad + c_idx * (col_w + col_gap);
        for (r_idx, &n_idx) in idxs.iter().enumerate() {
            let y = pad + r_idx * (box_h + row_gap);
            pos.insert(nodes[n_idx].0.as_str(), (x, y));
        }
    }

    let mut svg = String::new();
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" style=\"background:transparent;font-family:ui-sans-serif,system-ui,sans-serif\">"
    );
    let _ = writeln!(
        svg,
        "<defs><marker id=\"dag-arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"{accent}\"/></marker></defs>"
    );

    // Draw edges dep -> node
    for (id, _, deps) in nodes {
        let Some(&(tx, ty)) = pos.get(id.as_str()) else {
            continue;
        };
        for dep in deps {
            if let Some(&(sx, sy)) = pos.get(dep.as_str()) {
                draw_edge(&mut svg, sx, sy, tx, ty, col_w, box_h, accent, "dag-arrow");
            }
        }
    }

    // Draw cards
    for (id, subtitle, _) in nodes {
        let Some(&(x, y)) = pos.get(id.as_str()) else {
            continue;
        };
        let _ = writeln!(
            svg,
            "<g><rect x=\"{x}\" y=\"{y}\" width=\"{col_w}\" height=\"{box_h}\" rx=\"8\" fill=\"{surface}\" stroke=\"{border}\" stroke-width=\"1.5\"/>"
        );
        let _ = writeln!(
            svg,
            "<rect x=\"{}\" y=\"{}\" width=\"36\" height=\"16\" rx=\"4\" fill=\"{accent}\" fill-opacity=\"0.14\"/>",
            x + 10,
            y + 9
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"9.5\" font-weight=\"700\" fill=\"{accent}\">{}</text>",
            x + 15,
            y + 20,
            escape(badge)
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"12\" font-weight=\"700\" fill=\"{text_color}\">{}</text>",
            x + 54,
            y + 21,
            escape(&truncate_chars(id, 18))
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"10\" fill=\"{muted}\">{}</text></g>",
            x + 10,
            y + 42,
            escape(&truncate_chars(subtitle, 28))
        );
    }

    svg.push_str("</svg>");
    svg
}

#[allow(clippy::too_many_arguments)]
fn draw_edge(
    svg: &mut String,
    sx: usize,
    sy: usize,
    tx: usize,
    ty: usize,
    box_w: usize,
    box_h: usize,
    accent: &str,
    marker_id: &str,
) {
    let (x1, y1, x2, y2, cx1, cy1, cx2, cy2) = if sx < tx {
        let x1 = sx + box_w;
        let y1 = sy + box_h / 2;
        let x2 = tx;
        let y2 = ty + box_h / 2;
        let mid = (x1 + x2) / 2;
        (x1, y1, x2, y2, mid, y1, mid, y2)
    } else if sx > tx {
        let x1 = sx;
        let y1 = sy + box_h / 2;
        let x2 = tx + box_w;
        let y2 = ty + box_h / 2;
        let mid = (x1 + x2) / 2;
        (x1, y1, x2, y2, mid, y1, mid, y2)
    } else {
        let x1 = sx + box_w;
        let y1 = sy + box_h / 2;
        let x2 = tx + box_w;
        let y2 = ty + box_h / 2;
        let ctrl = x1 + 24;
        (x1, y1, x2, y2, ctrl, y1, ctrl, y2)
    };
    let _ = writeln!(
        svg,
        "<path d=\"M {x1} {y1} C {cx1} {cy1}, {cx2} {cy2}, {x2} {y2}\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"1.5\" marker-end=\"url(#{marker_id})\"/>"
    );
}

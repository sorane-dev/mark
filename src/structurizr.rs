// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use charts_rs::DiagramLanguage;
use serde_json::Value;

use crate::chart::{self, quote};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewKind {
    Landscape,
    Context,
    Container,
    Component,
    Deployment,
    Dynamic,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ElementKind {
    Person,
    SoftwareSystem,
    Container,
    Component,
    DeploymentNode,
    InfrastructureNode,
    SoftwareSystemInstance,
    ContainerInstance,
}

struct ElementInfo<'a> {
    value: &'a Value,
    kind: ElementKind,
    parent_id: Option<&'a str>,
}

pub(crate) fn render(
    source: &str,
    selected: Option<&str>,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    if !source.trim_start().starts_with('{') && looks_like_structurizr_dsl(source) {
        if selected.is_some() {
            return Err("view= selection requires a Structurizr JSON workspace".into());
        }
        return chart::render_diagram(DiagramLanguage::C4, source, theme);
    }

    let workspace: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
    let views = [
        ("systemLandscapeViews", ViewKind::Landscape),
        ("systemContextViews", ViewKind::Context),
        ("containerViews", ViewKind::Container),
        ("componentViews", ViewKind::Component),
        ("deploymentViews", ViewKind::Deployment),
        ("dynamicViews", ViewKind::Dynamic),
    ];
    let (view, view_kind) = views
        .iter()
        .find_map(|&(kind_key, view_kind)| {
            items(&workspace["views"][kind_key])
                .find(|view| selected.is_none_or(|key| view["key"].as_str() == Some(key)))
                .map(|view| (view, view_kind))
        })
        .ok_or("Structurizr view was not found")?;

    let mut elements = BTreeMap::new();
    let mut relationships = BTreeMap::new();
    collect_model(&workspace["model"], &mut elements, &mut relationships);

    let mut visible_order = Vec::new();
    let mut visible = BTreeSet::new();
    for id in items(&view["elements"]).filter_map(|element| element["id"].as_str()) {
        if visible.insert(id) {
            visible_order.push(id);
        }
    }
    if visible.is_empty() || visible.len() > 150 {
        return Err("expected 1–150 elements in the Structurizr view".into());
    }
    for &id in &visible_order {
        if !elements.contains_key(id) {
            return Err(format!("unknown view element {id}"));
        }
    }

    let edges = collect_view_edges(view, view_kind, &visible, &relationships);
    let mut edge_endpoints = BTreeSet::new();
    for &(from, to, _) in &edges {
        edge_endpoints.insert(from);
        edge_endpoints.insert(to);
    }

    let title_base = view["title"]
        .as_str()
        .or_else(|| view["key"].as_str())
        .unwrap_or_default();
    let view_desc = view["description"].as_str().unwrap_or_default();
    let graph_title = if !title_base.is_empty() && !view_desc.is_empty() {
        format!("{title_base}\n{view_desc}")
    } else if !title_base.is_empty() {
        title_base.to_owned()
    } else {
        view_desc.to_owned()
    };

    let cluster_border = theme.and_then(|t| t.color("primary")).unwrap_or("#64748b");
    let edge_color = theme.and_then(|t| t.color("primary")).unwrap_or("#475569");
    let font_color = theme.and_then(|t| t.color("text")).unwrap_or("#334155");

    let mut graph = format!(
        "digraph view {{ rankdir=LR; label={}; labelloc=t; fontcolor={};\n",
        quote(&graph_title),
        quote(font_color),
    );
    let mut emitted = BTreeSet::new();

    if view_kind == ViewKind::Deployment {
        let mut cluster_counter = 0usize;
        let cluster_nodes: BTreeSet<&str> = visible_order
            .iter()
            .copied()
            .filter(|&id| {
                elements
                    .get(id)
                    .is_some_and(|info| info.kind == ElementKind::DeploymentNode)
                    && !edge_endpoints.contains(id)
                    && visible_order
                        .iter()
                        .any(|&other| other != id && is_ancestor(other, id, &elements))
            })
            .collect();
        let ctx = DeploymentClusterCtx {
            visible_order: &visible_order,
            cluster_nodes: &cluster_nodes,
            elements: &elements,
            theme,
        };
        for &id in &visible_order {
            if cluster_nodes.contains(id)
                && !emitted.contains(id)
                && nearest_visible_cluster(id, &cluster_nodes, &elements).is_none()
            {
                emit_deployment_cluster(&mut graph, id, &ctx, &mut emitted, &mut cluster_counter);
            }
        }
    } else if matches!(
        view_kind,
        ViewKind::Container | ViewKind::Component | ViewKind::Dynamic
    ) && let Some(boundary_id) = view["softwareSystemId"]
        .as_str()
        .or_else(|| view["containerId"].as_str())
        .or_else(|| view["elementId"].as_str())
        && !edge_endpoints.contains(boundary_id)
        && let Some(parent_info) = elements.get(boundary_id)
    {
        let boundary_children: Vec<&str> = visible_order
            .iter()
            .copied()
            .filter(|&id| {
                !emitted.contains(id)
                    && id != boundary_id
                    && (elements.get(id).and_then(|info| info.parent_id) == Some(boundary_id)
                        || is_ancestor(id, boundary_id, &elements))
            })
            .collect();
        if !boundary_children.is_empty() {
            let label = cluster_label(boundary_id, parent_info, &elements);
            writeln!(
                graph,
                "subgraph cluster_0 {{ label={}; style=\"dashed,rounded\"; color=\"{cluster_border}\"; fontcolor=\"{font_color}\";",
                quote(&label)
            )
            .unwrap();
            for child_id in boundary_children {
                if emitted.insert(child_id) {
                    emit_node(&mut graph, child_id, &elements[child_id], &elements, theme);
                }
            }
            graph.push_str("}\n");
        }
    }

    for &id in &visible_order {
        if emitted.insert(id) {
            emit_node(&mut graph, id, &elements[id], &elements, theme);
        }
    }

    for (from, to, label) in edges {
        if emitted.contains(from) && emitted.contains(to) {
            writeln!(
                graph,
                "{} -> {} [label={}, color=\"{edge_color}\", fontcolor=\"{font_color}\"];",
                quote(from),
                quote(to),
                quote(&label)
            )
            .unwrap();
        }
    }
    graph.push('}');
    chart::render_diagram(DiagramLanguage::Dot, &graph, theme)
}

fn looks_like_structurizr_dsl(source: &str) -> bool {
    let mut in_block_comment = false;
    for line in source.lines() {
        let mut t = line.trim().trim_start_matches('\u{feff}');
        if in_block_comment {
            if let Some(end) = t.find("*/") {
                in_block_comment = false;
                t = t[end + 2..].trim();
            } else {
                continue;
            }
        }
        while let Some(after) = t.strip_prefix("/*") {
            if let Some(end) = after.find("*/") {
                t = after[end + 2..].trim();
            } else {
                in_block_comment = true;
                t = "";
                break;
            }
        }
        if t.is_empty() || t.starts_with("//") || t.starts_with('#') {
            continue;
        }
        return t
            .as_bytes()
            .get(..9)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"workspace"))
            && t[9..]
                .chars()
                .next()
                .is_none_or(|ch| ch.is_whitespace() || ch == '{');
    }
    false
}

fn collect_view_edges<'a>(
    view: &'a Value,
    view_kind: ViewKind,
    visible: &BTreeSet<&'a str>,
    relationships: &BTreeMap<&'a str, &'a Value>,
) -> Vec<(&'a str, &'a str, String)> {
    let mut edges = Vec::new();
    if view_kind == ViewKind::Dynamic {
        for (index, entry) in items(&view["relationships"]).enumerate() {
            let Some(rel_id) = entry["id"].as_str() else {
                continue;
            };
            let Some(relation) = relationships.get(rel_id) else {
                continue;
            };
            let (Some(from), Some(to)) = (
                relation["sourceId"].as_str(),
                relation["destinationId"].as_str(),
            ) else {
                continue;
            };
            if !visible.contains(from) || !visible.contains(to) {
                continue;
            }
            if edges.len() >= 512 {
                break;
            }
            let order = entry["order"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| entry["order"].as_u64().map(|n| n.to_string()))
                .unwrap_or_else(|| (index + 1).to_string());
            let desc = entry["description"]
                .as_str()
                .filter(|text| !text.is_empty())
                .or_else(|| relation["description"].as_str())
                .unwrap_or_default();
            let tech = relation["technology"].as_str().unwrap_or_default();
            let mut label = if desc.is_empty() {
                format!("{order}.")
            } else {
                format!("{order}. {desc}")
            };
            if !tech.is_empty() {
                writeln!(label).unwrap();
                write!(label, "[{tech}]").unwrap();
            }
            edges.push((from, to, label));
        }
        return edges;
    }

    let specified = view["relationships"].as_array().map(|relationships| {
        relationships
            .iter()
            .filter_map(|relation| relation["id"].as_str())
            .collect::<BTreeSet<_>>()
    });
    for (&id, &relation) in relationships {
        if specified
            .as_ref()
            .is_some_and(|specified| !specified.contains(id))
        {
            continue;
        }
        let (Some(from), Some(to)) = (
            relation["sourceId"].as_str(),
            relation["destinationId"].as_str(),
        ) else {
            continue;
        };
        if visible.contains(from) && visible.contains(to) {
            if edges.len() >= 512 {
                break;
            }
            let desc = relation["description"].as_str().unwrap_or_default();
            let tech = relation["technology"].as_str().unwrap_or_default();
            let label = match (desc.is_empty(), tech.is_empty()) {
                (false, false) => format!("{desc}\n[{tech}]"),
                (false, true) => desc.to_owned(),
                (true, false) => format!("[{tech}]"),
                (true, true) => String::new(),
            };
            edges.push((from, to, label));
        }
    }
    edges
}

fn is_ancestor<'a>(
    mut id: &'a str,
    ancestor_id: &str,
    elements: &BTreeMap<&str, ElementInfo<'a>>,
) -> bool {
    let mut depth = 0usize;
    while depth < 16
        && let Some(parent) = elements.get(id).and_then(|info| info.parent_id)
    {
        if parent == ancestor_id {
            return true;
        }
        id = parent;
        depth += 1;
    }
    false
}

fn nearest_visible_cluster<'a>(
    mut id: &'a str,
    clusters: &BTreeSet<&'a str>,
    elements: &BTreeMap<&'a str, ElementInfo<'a>>,
) -> Option<&'a str> {
    let mut depth = 0usize;
    while depth < 16
        && let Some(parent) = elements.get(id).and_then(|info| info.parent_id)
    {
        if clusters.contains(parent) {
            return Some(parent);
        }
        id = parent;
        depth += 1;
    }
    None
}

struct DeploymentClusterCtx<'c, 'a, 't> {
    visible_order: &'c [&'a str],
    cluster_nodes: &'c BTreeSet<&'a str>,
    elements: &'c BTreeMap<&'a str, ElementInfo<'a>>,
    theme: Option<&'t crate::Theme>,
}

fn emit_deployment_cluster<'a>(
    graph: &mut String,
    cluster_id: &'a str,
    ctx: &DeploymentClusterCtx<'_, 'a, '_>,
    emitted: &mut BTreeSet<&'a str>,
    cluster_counter: &mut usize,
) {
    if !emitted.insert(cluster_id) {
        return;
    }
    let cluster_border = ctx
        .theme
        .and_then(|t| t.color("primary"))
        .unwrap_or("#64748b");
    let font_color = ctx.theme.and_then(|t| t.color("text")).unwrap_or("#0f172a");
    let label = cluster_label(cluster_id, &ctx.elements[cluster_id], ctx.elements);
    writeln!(
        graph,
        "subgraph cluster_{} {{ label={}; style=\"dashed,rounded\"; color=\"{cluster_border}\"; fontcolor=\"{font_color}\";",
        *cluster_counter,
        quote(&label)
    )
    .unwrap();
    *cluster_counter += 1;
    for &child_id in ctx.visible_order {
        if emitted.contains(child_id)
            || nearest_visible_cluster(child_id, ctx.cluster_nodes, ctx.elements)
                != Some(cluster_id)
        {
            continue;
        }
        if ctx.cluster_nodes.contains(child_id) {
            emit_deployment_cluster(graph, child_id, ctx, emitted, cluster_counter);
        } else if emitted.insert(child_id) {
            emit_node(
                graph,
                child_id,
                &ctx.elements[child_id],
                ctx.elements,
                ctx.theme,
            );
        }
    }
    graph.push_str("}\n");
}

fn resolve_element_fields<'a>(
    id: &'a str,
    info: &'a ElementInfo<'a>,
    elements: &'a BTreeMap<&'a str, ElementInfo<'a>>,
) -> (&'a str, &'a str, &'a str, &'a str, &'a str, ElementKind) {
    let target = match info.kind {
        ElementKind::SoftwareSystemInstance => info.value["softwareSystemId"]
            .as_str()
            .and_then(|target_id| elements.get(target_id)),
        ElementKind::ContainerInstance => info.value["containerId"]
            .as_str()
            .and_then(|target_id| elements.get(target_id)),
        _ => None,
    };
    let field = |key: &str| {
        info.value[key]
            .as_str()
            .filter(|text| !text.is_empty())
            .or_else(|| target.and_then(|t| t.value[key].as_str()))
            .unwrap_or_default()
    };
    let name = {
        let found = field("name");
        if found.is_empty() { id } else { found }
    };
    let tech = field("technology");
    let desc = field("description");
    let location = field("location");
    let tags = field("tags");
    let effective_kind = target.map_or(info.kind, |t| t.kind);
    (name, tech, desc, location, tags, effective_kind)
}

fn kind_badge(kind: ElementKind, tech: &str) -> String {
    let label = match kind {
        ElementKind::Person => "Person",
        ElementKind::SoftwareSystem | ElementKind::SoftwareSystemInstance => "Software System",
        ElementKind::Container | ElementKind::ContainerInstance => "Container",
        ElementKind::Component => "Component",
        ElementKind::DeploymentNode => "Deployment Node",
        ElementKind::InfrastructureNode => "Infrastructure Node",
    };
    if tech.is_empty() {
        format!("[{label}]")
    } else {
        format!("[{label}: {tech}]")
    }
}

fn cluster_label<'a>(
    id: &'a str,
    info: &'a ElementInfo<'a>,
    elements: &'a BTreeMap<&'a str, ElementInfo<'a>>,
) -> String {
    let (name, tech, _, _, _, effective_kind) = resolve_element_fields(id, info, elements);
    let badge = kind_badge(effective_kind, tech);
    format!("{name} {badge}")
}

fn has_tag(tags: &str, target: &str) -> bool {
    tags.split(',')
        .any(|tag| tag.trim().eq_ignore_ascii_case(target))
}

fn contains_db_keyword(text: &str) -> bool {
    text.split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .any(|token| {
            matches!(
                token.to_ascii_lowercase().as_str(),
                "database"
                    | "db"
                    | "postgres"
                    | "postgresql"
                    | "mysql"
                    | "sqlite"
                    | "redis"
                    | "mongo"
                    | "mongodb"
                    | "mariadb"
            )
        })
}

fn contrast_ink(hex: &str) -> &'static str {
    if let Some(body) = hex.strip_prefix('#')
        && body.len() == 6
        && body.is_ascii()
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&body[0..2], 16),
            u8::from_str_radix(&body[2..4], 16),
            u8::from_str_radix(&body[4..6], 16),
        )
    {
        let luma = 0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b);
        if luma > 145.0 {
            return "#0f172a";
        }
    }
    "#ffffff"
}

fn emit_node<'a>(
    graph: &mut String,
    id: &'a str,
    info: &'a ElementInfo<'a>,
    elements: &'a BTreeMap<&'a str, ElementInfo<'a>>,
    theme: Option<&crate::Theme>,
) {
    let (name, tech, desc, location, tags, effective_kind) =
        resolve_element_fields(id, info, elements);
    let badge = kind_badge(effective_kind, tech);
    let label = if desc.is_empty() {
        format!("{name}\n{badge}")
    } else {
        format!("{name}\n{badge}\n{desc}")
    };
    let external = location.eq_ignore_ascii_case("external")
        || has_tag(tags, "external")
        || info.value["tags"]
            .as_str()
            .is_some_and(|raw| has_tag(raw, "external"));
    let is_db = matches!(effective_kind, ElementKind::Container)
        && (contains_db_keyword(tech) || contains_db_keyword(tags));
    let theme_primary = theme.and_then(|t| t.color("primary"));
    let theme_subtle = theme.and_then(|t| t.color("surface_subtle"));
    let theme_text = theme.and_then(|t| t.color("text"));
    let (shape, style, fill, color, fontcolor) = match info.kind {
        ElementKind::Person => {
            if external {
                ("box", "rounded,filled", "#686868", "#475569", "#ffffff")
            } else {
                ("box", "rounded,filled", "#08427b", "#052e56", "#ffffff")
            }
        }
        ElementKind::SoftwareSystem | ElementKind::SoftwareSystemInstance => {
            if external {
                ("box", "rounded,filled", "#999999", "#64748b", "#ffffff")
            } else if let Some(primary) = theme_primary {
                (
                    "box",
                    "rounded,filled",
                    primary,
                    primary,
                    contrast_ink(primary),
                )
            } else {
                ("box", "rounded,filled", "#1168bd", "#0b4884", "#ffffff")
            }
        }
        ElementKind::Container | ElementKind::ContainerInstance => {
            let shape = if is_db { "cylinder" } else { "box" };
            let style = if is_db { "filled" } else { "rounded,filled" };
            if external {
                (shape, style, "#999999", "#64748b", "#ffffff")
            } else if let Some(primary) = theme_primary {
                (shape, style, primary, primary, contrast_ink(primary))
            } else {
                (shape, style, "#438dd5", "#2e6295", "#ffffff")
            }
        }
        ElementKind::Component => ("component", "filled", "#85bbf0", "#5d82a8", "#0f172a"),
        ElementKind::InfrastructureNode => (
            "box",
            "rounded,filled",
            theme_subtle.unwrap_or("#e2e8f0"),
            theme_primary.unwrap_or("#64748b"),
            theme_text.unwrap_or("#0f172a"),
        ),
        ElementKind::DeploymentNode => (
            "box",
            "rounded,filled,dashed",
            theme_subtle.unwrap_or("#f8fafc"),
            theme_primary.unwrap_or("#64748b"),
            theme_text.unwrap_or("#0f172a"),
        ),
    };
    writeln!(
        graph,
        "{} [shape={shape}, style=\"{style}\", fillcolor=\"{fill}\", color=\"{color}\", fontcolor=\"{fontcolor}\", label={}];",
        quote(id),
        quote(&label)
    )
    .unwrap();
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn record_relationships<'a>(element: &'a Value, relationships: &mut BTreeMap<&'a str, &'a Value>) {
    for relation in items(&element["relationships"]) {
        if relationships.len() >= 4_096 {
            return;
        }
        if let Some(id) = relation["id"].as_str() {
            relationships.insert(id, relation);
        }
    }
}

fn collect_model<'a>(
    model: &'a Value,
    elements: &mut BTreeMap<&'a str, ElementInfo<'a>>,
    relationships: &mut BTreeMap<&'a str, &'a Value>,
) {
    record_relationships(model, relationships);
    for person in items(&model["people"]) {
        if elements.len() >= 2_048 {
            return;
        }
        if let Some(id) = person["id"].as_str() {
            elements.insert(
                id,
                ElementInfo {
                    value: person,
                    kind: ElementKind::Person,
                    parent_id: None,
                },
            );
        }
        record_relationships(person, relationships);
    }
    for system in items(&model["softwareSystems"]) {
        if elements.len() >= 2_048 {
            return;
        }
        let sys_id = system["id"].as_str();
        if let Some(id) = sys_id {
            elements.insert(
                id,
                ElementInfo {
                    value: system,
                    kind: ElementKind::SoftwareSystem,
                    parent_id: None,
                },
            );
        }
        record_relationships(system, relationships);
        for container in items(&system["containers"]) {
            if elements.len() >= 2_048 {
                return;
            }
            let cont_id = container["id"].as_str();
            if let Some(id) = cont_id {
                elements.insert(
                    id,
                    ElementInfo {
                        value: container,
                        kind: ElementKind::Container,
                        parent_id: sys_id,
                    },
                );
            }
            record_relationships(container, relationships);
            for component in items(&container["components"]) {
                if elements.len() >= 2_048 {
                    return;
                }
                if let Some(id) = component["id"].as_str() {
                    elements.insert(
                        id,
                        ElementInfo {
                            value: component,
                            kind: ElementKind::Component,
                            parent_id: cont_id,
                        },
                    );
                }
                record_relationships(component, relationships);
            }
        }
    }
    for node in items(&model["deploymentNodes"]) {
        collect_deployment_node(node, None, elements, relationships, 0);
    }
}

fn collect_deployment_node<'a>(
    node: &'a Value,
    parent_id: Option<&'a str>,
    elements: &mut BTreeMap<&'a str, ElementInfo<'a>>,
    relationships: &mut BTreeMap<&'a str, &'a Value>,
    depth: u8,
) {
    if depth > 12 || elements.len() >= 2_048 {
        return;
    }
    let node_id = node["id"].as_str();
    if let Some(id) = node_id {
        elements.insert(
            id,
            ElementInfo {
                value: node,
                kind: ElementKind::DeploymentNode,
                parent_id,
            },
        );
    }
    record_relationships(node, relationships);
    for child in items(&node["children"]) {
        collect_deployment_node(child, node_id, elements, relationships, depth + 1);
    }
    for (key, kind) in [
        ("infrastructureNodes", ElementKind::InfrastructureNode),
        (
            "softwareSystemInstances",
            ElementKind::SoftwareSystemInstance,
        ),
        ("containerInstances", ElementKind::ContainerInstance),
    ] {
        for item in items(&node[key]) {
            if elements.len() >= 2_048 {
                return;
            }
            if let Some(id) = item["id"].as_str() {
                elements.insert(
                    id,
                    ElementInfo {
                        value: item,
                        kind,
                        parent_id: node_id,
                    },
                );
            }
            record_relationships(item, relationships);
        }
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use charts_rs::{DiagramLanguage, diagram_to_svg};
use serde_json::Value;

use crate::bpmn::quote;

pub(crate) fn render(source: &str, selected: Option<&str>) -> Result<String, String> {
    let workspace: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
    let views = [
        "systemLandscapeViews",
        "systemContextViews",
        "containerViews",
        "componentViews",
    ];
    let view = views
        .iter()
        .flat_map(|kind| items(&workspace["views"][kind]))
        .find(|view| selected.is_none_or(|key| view["key"].as_str() == Some(key)))
        .ok_or("Structurizr view was not found")?;
    let mut elements = BTreeMap::new();
    let mut relationships = BTreeMap::new();
    collect(&workspace["model"], &mut elements, &mut relationships, 0);
    let visible = items(&view["elements"])
        .filter_map(|element| element["id"].as_str())
        .collect::<BTreeSet<_>>();
    if visible.is_empty() || visible.len() > 150 {
        return Err("expected 1–150 elements in the Structurizr view".into());
    }
    let mut graph = format!(
        "digraph view {{ rankdir=LR; label={}; labelloc=t;\n",
        quote(
            view["title"]
                .as_str()
                .or_else(|| view["key"].as_str())
                .unwrap_or_default()
        )
    );
    for id in &visible {
        let element = elements
            .get(id)
            .ok_or_else(|| format!("unknown view element {id}"))?;
        let name = element["name"].as_str().unwrap_or(id);
        let description = element["description"].as_str().unwrap_or_default();
        let label = if description.is_empty() {
            name.into()
        } else {
            format!("{name}\n{description}")
        };
        writeln!(graph, "{} [shape=box,label={}];", quote(id), quote(&label)).unwrap();
    }
    let specified = view["relationships"].as_array().map(|relationships| {
        relationships
            .iter()
            .filter_map(|relation| relation["id"].as_str())
            .collect::<BTreeSet<_>>()
    });
    for (id, relation) in relationships {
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
            let label = relation["description"].as_str().unwrap_or_default();
            writeln!(
                graph,
                "{} -> {} [label={}];",
                quote(from),
                quote(to),
                quote(label)
            )
            .unwrap();
        }
    }
    graph.push('}');
    diagram_to_svg(DiagramLanguage::Dot, &graph).map_err(|error| error.to_string())
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn collect<'a>(
    element: &'a Value,
    elements: &mut BTreeMap<&'a str, &'a Value>,
    relationships: &mut BTreeMap<&'a str, &'a Value>,
    depth: u8,
) {
    if depth > 8 {
        return;
    }
    if let Some(id) = element["id"].as_str() {
        elements.insert(id, element);
    }
    for relation in items(&element["relationships"]) {
        if let Some(id) = relation["id"].as_str() {
            relationships.insert(id, relation);
        }
    }
    for key in ["people", "softwareSystems", "containers", "components"] {
        for child in items(&element[key]) {
            collect(child, elements, relationships, depth + 1);
        }
    }
}

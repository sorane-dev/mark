// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
};

use charts_rs::DiagramLanguage;
use serde::Deserialize;

use crate::{
    chart::{self, quote},
    fence::parse_xml,
    inline::escape,
    metadata::parse_yaml,
};

const MODEL: &str = "http://www.omg.org/spec/BPMN/20100524/MODEL";
const DIAGRAM: &str = "http://www.omg.org/spec/BPMN/20100524/DI";
const COORDS: &str = "http://www.omg.org/spec/DD/20100524/DC";
const WAYPOINTS: &str = "http://www.omg.org/spec/DD/20100524/DI";

#[derive(Deserialize)]
struct Workflow {
    process: Named,
    #[serde(default)]
    lanes: Vec<Named>,
    nodes: Vec<Task>,
    #[serde(default)]
    flows: Vec<Flow>,
}

#[derive(Deserialize)]
struct Named {
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Task {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    name: String,
    lane: Option<String>,
    default: Option<String>,
}

#[derive(Deserialize)]
struct Flow {
    id: Option<String>,
    condition: Option<String>,
    from: String,
    to: String,
    #[serde(default)]
    name: String,
}

pub(crate) fn yaml(source: &str) -> Result<String, String> {
    let workflow: Workflow = parse_yaml(source).map_err(|error| error.to_string())?;
    if workflow.nodes.is_empty() || workflow.nodes.len() > 150 || workflow.flows.len() > 400 {
        return Err("expected 1–150 BPMN nodes and at most 400 flows".into());
    }
    let mut graph = format!(
        "digraph {} {{ rankdir=LR; labelloc=t; label={};\n",
        quote(&workflow.process.id),
        quote(&workflow.process.name)
    );
    let mut ids = BTreeSet::new();
    register_id(&mut ids, &workflow.process.id)?;
    for lane in &workflow.lanes {
        register_id(&mut ids, &lane.id)?;
    }
    let mut tasks = BTreeMap::new();
    let mut groups = workflow
        .lanes
        .iter()
        .map(|lane| (lane.id.as_str(), Vec::new()))
        .collect::<BTreeMap<_, _>>();
    for task in &workflow.nodes {
        register_id(&mut ids, &task.id)?;
        tasks.insert(task.id.as_str(), task);
        if task.default.is_some() && task.kind != "exclusiveGateway" {
            return Err(format!(
                "only an exclusive gateway can declare a default flow: {}",
                task.id
            ));
        }
        let (shape, marker) = match task.kind.as_str() {
            "startEvent" => ("circle", ""),
            "endEvent" => ("doublecircle", ""),
            "task" | "userTask" | "manualTask" | "serviceTask" => ("box", ""),
            "exclusiveGateway" => ("diamond", "×"),
            "parallelGateway" => ("diamond", "+"),
            _ => return Err(format!("unsupported BPMN node type {}", task.kind)),
        };
        let label = if task.name.is_empty() {
            marker
        } else {
            &task.name
        };
        let node = format!(
            "{} [shape={shape}, label={}];\n",
            quote(&task.id),
            quote(label)
        );
        if let Some(lane) = &task.lane {
            groups
                .get_mut(lane.as_str())
                .ok_or_else(|| format!("unknown lane {lane}"))?
                .push(node);
        } else {
            graph.push_str(&node);
        }
    }
    for (index, lane) in workflow.lanes.iter().enumerate() {
        writeln!(
            graph,
            "subgraph cluster_{index} {{ label={};",
            quote(&lane.name)
        )
        .unwrap();
        for task in &groups[lane.id.as_str()] {
            graph.push_str(task);
        }
        graph.push_str("}\n");
    }
    let mut flow_ids = BTreeMap::new();
    for flow in &workflow.flows {
        if let Some(id) = &flow.id {
            register_id(&mut ids, id)?;
            flow_ids.insert(id.as_str(), flow);
        }
        let task = tasks
            .get(flow.from.as_str())
            .filter(|_| tasks.contains_key(flow.to.as_str()))
            .ok_or("flow references an unknown BPMN node")?;
        let is_default = task.default.is_some() && task.default == flow.id;
        if flow.condition.is_some() && (task.kind != "exclusiveGateway" || is_default) {
            return Err(format!(
                "a condition needs a non-default flow from an exclusive gateway: {} -> {}",
                flow.from, flow.to
            ));
        }
        let label = flow_label(&flow.name, flow.condition.as_deref(), is_default);
        writeln!(
            graph,
            "{} -> {} [label={}];",
            quote(&flow.from),
            quote(&flow.to),
            quote(&label)
        )
        .unwrap();
    }
    for task in &workflow.nodes {
        if let Some(id) = &task.default
            && flow_ids
                .get(id.as_str())
                .is_none_or(|flow| flow.from != task.id)
        {
            return Err(format!("default flow {id} must leave gateway {}", task.id));
        }
    }
    graph.push('}');
    chart::render_diagram(DiagramLanguage::Dot, &graph)
}

fn register_id<'a>(ids: &mut BTreeSet<&'a str>, id: &'a str) -> Result<(), String> {
    if id.trim().is_empty() || !ids.insert(id) {
        return Err(format!("duplicate or empty BPMN ID {id}"));
    }
    Ok(())
}

fn flow_label(name: &str, condition: Option<&str>, is_default: bool) -> String {
    let qualifier = if is_default {
        Some("default")
    } else {
        condition
    };
    match qualifier.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) if name.is_empty() => value.to_owned(),
        Some(value) => format!("{name} ({value})"),
        None => name.to_owned(),
    }
}

pub(crate) fn xml(source: &str) -> Result<String, String> {
    let doc = parse_xml(source, 8_192).map_err(|error| error.to_string())?;
    if !doc.root_element().has_tag_name((MODEL, "definitions")) {
        return Err("expected BPMN 2.0 definitions".into());
    }
    let diagram = doc
        .root_element()
        .children()
        .find(|element| element.has_tag_name((DIAGRAM, "BPMNDiagram")))
        .ok_or("BPMN XML needs a BPMN Diagram Interchange view")?;
    let plane = diagram
        .children()
        .find(|element| element.has_tag_name((DIAGRAM, "BPMNPlane")))
        .ok_or("BPMN diagram has no plane")?;
    let elements = doc
        .descendants()
        .filter(|node| node.tag_name().namespace() == Some(MODEL))
        .filter_map(|node| Some((node.attribute("id")?, node)))
        .collect::<BTreeMap<_, _>>();
    let mut view = View::default();
    let mut background = String::new();
    let mut edges = String::new();
    let mut nodes = String::new();
    for element in plane.children() {
        let Some(model) = element
            .attribute("bpmnElement")
            .and_then(|id| elements.get(id))
        else {
            continue;
        };
        let label = model.attribute("name").unwrap_or_default();
        if element.has_tag_name((DIAGRAM, "BPMNEdge")) {
            let points = element
                .children()
                .filter(|node| node.has_tag_name((WAYPOINTS, "waypoint")))
                .map(|point| Ok::<_, String>((coordinate(point, "x")?, coordinate(point, "y")?)))
                .collect::<Result<Vec<_>, _>>()?;
            if points.len() < 2 {
                continue;
            }
            for (x, y) in &points {
                view.include(*x, *y);
            }
            let path = points
                .iter()
                .map(|(x, y)| format!("{x},{y}"))
                .collect::<Vec<_>>()
                .join(" ");
            writeln!(edges, "<polyline points=\"{path}\" fill=\"none\" stroke=\"#334155\" marker-end=\"url(#arrow)\"/>").unwrap();
            let mid = points.len() / 2;
            let (x0, y0) = points[mid - 1];
            let (x1, y1) = points[mid];
            let (x, y) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let label = if model.has_tag_name((MODEL, "sequenceFlow")) {
                let condition = model
                    .children()
                    .find(|child| child.has_tag_name((MODEL, "conditionExpression")))
                    .and_then(|child| child.text());
                let is_default = model
                    .attribute("sourceRef")
                    .and_then(|id| elements.get(id))
                    .and_then(|source| source.attribute("default"))
                    .is_some_and(|id| model.attribute("id") == Some(id));
                flow_label(label, condition, is_default)
            } else {
                label.to_owned()
            };
            text(&mut edges, &mut view, x, y - 6.0, &label);
        } else if element.has_tag_name((DIAGRAM, "BPMNShape")) {
            let bounds = element
                .children()
                .find(|node| node.has_tag_name((COORDS, "Bounds")))
                .ok_or("BPMN shape lacks bounds")?;
            let (x, y, w, h) = (
                coordinate(bounds, "x")?,
                coordinate(bounds, "y")?,
                coordinate(bounds, "width")?,
                coordinate(bounds, "height")?,
            );
            if w <= 0.0 || h <= 0.0 {
                return Err("BPMN shape must have positive dimensions".into());
            }
            view.include(x, y);
            view.include(x + w, y + h);
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            let kind = model.tag_name().name();
            if matches!(kind, "participant" | "lane") {
                writeln!(background, "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"none\" stroke=\"#64748b\"/>").unwrap();
                text(&mut background, &mut view, x + 30.0, y + 16.0, label);
                continue;
            }
            if kind.ends_with("Event") {
                let stroke = if kind == "endEvent" { 4 } else { 2 };
                writeln!(nodes, "<ellipse cx=\"{cx}\" cy=\"{cy}\" rx=\"{}\" ry=\"{}\" fill=\"white\" stroke=\"#0f172a\" stroke-width=\"{stroke}\"/>", w/2.0, h/2.0).unwrap();
                text(&mut nodes, &mut view, cx, y + h + 14.0, label);
            } else if kind.ends_with("Gateway") {
                writeln!(nodes, "<polygon points=\"{cx},{y} {},{cy} {cx},{} {x},{cy}\" fill=\"#fef3c7\" stroke=\"#0f172a\"/>", x+w,y+h).unwrap();
                text(
                    &mut nodes,
                    &mut view,
                    cx,
                    cy + 4.0,
                    if kind == "parallelGateway" { "+" } else { "×" },
                );
                text(&mut nodes, &mut view, cx, y + h + 14.0, label);
            } else {
                writeln!(nodes, "<rect x=\"{x}\" y=\"{y}\" rx=\"8\" width=\"{w}\" height=\"{h}\" fill=\"#eff6ff\" stroke=\"#334155\"/>").unwrap();
                text(&mut nodes, &mut view, cx, cy + 4.0, label);
            }
        }
    }
    let Some((x, y, right, bottom)) = view.extents else {
        return Err("BPMN diagram has no visible geometry".into());
    };
    let (width, height) = (right - x + 40.0, bottom - y + 40.0);
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"{} {} {width} {height}\"><defs><marker id=\"arrow\" markerWidth=\"8\" markerHeight=\"8\" refX=\"7\" refY=\"3\" orient=\"auto\"><path d=\"M0,0 L8,3 L0,6 Z\" fill=\"#334155\"/></marker></defs>{background}{edges}{nodes}</svg>",
        x - 20.0,
        y - 20.0
    ))
}

#[derive(Default)]
struct View {
    extents: Option<(f64, f64, f64, f64)>,
}

impl View {
    fn include(&mut self, x: f64, y: f64) {
        self.extents = Some(match self.extents {
            Some((left, top, right, bottom)) => {
                (left.min(x), top.min(y), right.max(x), bottom.max(y))
            }
            None => (x, y, x, y),
        });
    }

    fn include_label(&mut self, x: f64, y: f64, label: &str) {
        let half = label
            .chars()
            .map(|ch| if ch.is_ascii() { 7.5 } else { 13.0 })
            .sum::<f64>()
            / 2.0;
        self.include(x - half, y - 14.0);
        self.include(x + half, y + 4.0);
    }
}

fn coordinate(node: roxmltree::Node<'_, '_>, key: &str) -> Result<f64, String> {
    node.attribute(key)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && value.abs() <= 20_000.0)
        .ok_or_else(|| format!("invalid BPMN coordinate {key}"))
}

fn text(svg: &mut String, view: &mut View, x: f64, y: f64, label: &str) {
    if !label.is_empty() {
        view.include_label(x, y, label);
        writeln!(svg, "<text x=\"{x}\" y=\"{y}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"13\" fill=\"#0f172a\">{}</text>", escape(label)).unwrap();
    }
}

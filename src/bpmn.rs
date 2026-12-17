// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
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
    #[serde(rename = "type", default)]
    kind: Option<String>,
    condition: Option<String>,
    from: String,
    to: String,
    #[serde(default)]
    name: String,
}

fn bpmn_palette(theme: Option<&crate::Theme>) -> (&str, &str, &str, &str) {
    match theme {
        Some(t) => (
            t.color("surface_subtle").unwrap_or("#eff6ff"),
            t.color("primary").unwrap_or("#334155"),
            t.color("text").unwrap_or("#0f172a"),
            t.color("surface_subtle").unwrap_or("#f8fafc"),
        ),
        None => ("#eff6ff", "#334155", "#0f172a", "#f8fafc"),
    }
}

pub(crate) fn yaml(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    let workflow: Workflow = parse_yaml(source).map_err(|error| error.to_string())?;
    if workflow.nodes.is_empty() || workflow.nodes.len() > 150 || workflow.flows.len() > 400 {
        return Err("expected 1–150 BPMN nodes and at most 400 flows".into());
    }
    let (task_fill, stroke, ink, lane_fill) = bpmn_palette(theme);
    let is_dark = theme.is_some_and(crate::Theme::is_dark);
    let gateway_fill = if is_dark { task_fill } else { "#fef3c7" };
    let event_fill = if is_dark { lane_fill } else { "#fffbeb" };
    let mut graph = format!(
        "digraph {} {{ rankdir=LR; labelloc=t; label={}; fontcolor={};\n",
        quote(&workflow.process.id),
        quote(&workflow.process.name),
        quote(ink),
    );
    let mut ids = HashSet::with_capacity(
        1 + workflow.lanes.len() + workflow.nodes.len() + workflow.flows.len(),
    );
    register_id(&mut ids, &workflow.process.id)?;
    for lane in &workflow.lanes {
        register_id(&mut ids, &lane.id)?;
    }
    let mut tasks = HashMap::with_capacity(workflow.nodes.len());
    let mut groups: HashMap<&str, String> = HashMap::with_capacity(workflow.lanes.len());
    for lane in &workflow.lanes {
        groups.insert(lane.id.as_str(), String::new());
    }
    for task in &workflow.nodes {
        register_id(&mut ids, &task.id)?;
        tasks.insert(task.id.as_str(), task);
        if task.default.is_some()
            && !matches!(task.kind.as_str(), "exclusiveGateway" | "inclusiveGateway")
        {
            return Err(format!(
                "only an exclusive or inclusive gateway can declare a default flow: {}",
                task.id
            ));
        }
        let marker = match task.kind.as_str() {
            "startEvent"
            | "endEvent"
            | "intermediateCatchEvent"
            | "intermediateThrowEvent"
            | "boundaryEvent"
            | "task"
            | "userTask"
            | "manualTask"
            | "serviceTask"
            | "scriptTask"
            | "businessRuleTask"
            | "sendTask"
            | "receiveTask"
            | "subProcess"
            | "callActivity" => "",
            "exclusiveGateway" => "×",
            "parallelGateway" => "+",
            "inclusiveGateway" => "○",
            "eventBasedGateway" => "◎",
            "complexGateway" => "*",
            _ => return Err(format!("unsupported BPMN node type {}", task.kind)),
        };
        let label = if task.name.is_empty() {
            marker
        } else {
            &task.name
        };
        let out = match &task.lane {
            Some(lane) => groups
                .get_mut(lane.as_str())
                .ok_or_else(|| format!("unknown lane {lane}"))?,
            None => &mut graph,
        };
        write!(out, "{} [", quote(&task.id)).unwrap();
        match task.kind.as_str() {
            "startEvent" => write!(
                out,
                "shape=circle, style=filled, fillcolor=\"{lane_fill}\", color=\"{ink}\", fontcolor=\"{ink}\", penwidth=1.8"
            )
            .unwrap(),
            "endEvent" => write!(
                out,
                "shape=doublecircle, style=filled, fillcolor=\"{lane_fill}\", color=\"{ink}\", fontcolor=\"{ink}\", penwidth=2.4"
            )
            .unwrap(),
            "intermediateCatchEvent" | "intermediateThrowEvent" | "boundaryEvent" => write!(
                out,
                "shape=doublecircle, style=filled, fillcolor=\"{event_fill}\", color=\"#b45309\", fontcolor=\"{ink}\", penwidth=1.4"
            )
            .unwrap(),
            "task" | "userTask" | "manualTask" | "serviceTask" | "scriptTask"
            | "businessRuleTask" | "sendTask" | "receiveTask" => write!(
                out,
                "shape=box, style=\"rounded,filled\", fillcolor=\"{task_fill}\", color=\"{stroke}\", fontcolor=\"{ink}\""
            )
            .unwrap(),
            "subProcess" => write!(
                out,
                "shape=box, style=\"rounded,filled,dashed\", fillcolor=\"{lane_fill}\", color=\"{stroke}\", fontcolor=\"{ink}\""
            )
            .unwrap(),
            "callActivity" => write!(
                out,
                "shape=box, style=\"rounded,filled,bold\", fillcolor=\"{task_fill}\", color=\"{ink}\", fontcolor=\"{ink}\", penwidth=2.6"
            )
            .unwrap(),
            "exclusiveGateway" | "parallelGateway" | "inclusiveGateway" | "eventBasedGateway"
            | "complexGateway" => write!(
                out,
                "shape=diamond, style=filled, fillcolor=\"{gateway_fill}\", color=\"{ink}\", fontcolor=\"{ink}\""
            )
            .unwrap(),
            _ => unreachable!(),
        }
        writeln!(out, ", label={}];", quote(label)).unwrap();
    }
    for (index, lane) in workflow.lanes.iter().enumerate() {
        writeln!(
            graph,
            "subgraph cluster_{index} {{ label={}; style=\"rounded,dashed\"; color=\"{stroke}\"; fontcolor=\"{ink}\";",
            quote(&lane.name)
        )
        .unwrap();
        graph.push_str(&groups[lane.id.as_str()]);
        graph.push_str("}\n");
    }
    let mut flow_ids = HashMap::with_capacity(workflow.flows.len());
    for flow in &workflow.flows {
        if let Some(id) = &flow.id {
            register_id(&mut ids, id)?;
            flow_ids.insert(id.as_str(), flow);
        }
        let task = tasks
            .get(flow.from.as_str())
            .filter(|_| tasks.contains_key(flow.to.as_str()))
            .ok_or("flow references an unknown BPMN node")?;
        let flow_kind = flow.kind.as_deref().unwrap_or("sequenceFlow");
        match flow_kind {
            "sequenceFlow" => {
                let is_default = task.default.is_some() && task.default == flow.id;
                if flow.condition.is_some()
                    && (!matches!(task.kind.as_str(), "exclusiveGateway" | "inclusiveGateway")
                        || is_default)
                {
                    return Err(format!(
                        "a condition needs a non-default flow from a gateway: {} -> {}",
                        flow.from, flow.to
                    ));
                }
                let label = flow_label(&flow.name, flow.condition.as_deref(), is_default);
                if is_default {
                    writeln!(
                        graph,
                        "{} -> {} [label={}, color=\"{stroke}\", fontcolor=\"{ink}\", dir=both, arrowtail=tee, arrowhead=normal];",
                        quote(&flow.from),
                        quote(&flow.to),
                        quote(&label)
                    )
                    .unwrap();
                } else {
                    writeln!(
                        graph,
                        "{} -> {} [label={}, color=\"{stroke}\", fontcolor=\"{ink}\"];",
                        quote(&flow.from),
                        quote(&flow.to),
                        quote(&label)
                    )
                    .unwrap();
                }
            }
            "messageFlow" => {
                if flow.condition.is_some() {
                    return Err(format!(
                        "BPMN messageFlow cannot declare a condition: {} -> {}",
                        flow.from, flow.to
                    ));
                }
                writeln!(
                    graph,
                    "{} -> {} [label={}, style=dashed, color=\"{stroke}\", fontcolor=\"{ink}\", dir=both, arrowtail=odot, arrowhead=empty];",
                    quote(&flow.from),
                    quote(&flow.to),
                    quote(&flow.name)
                )
                .unwrap();
            }
            "association" => {
                if flow.condition.is_some() {
                    return Err(format!(
                        "BPMN association cannot declare a condition: {} -> {}",
                        flow.from, flow.to
                    ));
                }
                writeln!(
                    graph,
                    "{} -> {} [label={}, style=dotted, color=\"{stroke}\", fontcolor=\"{ink}\", arrowhead=none];",
                    quote(&flow.from),
                    quote(&flow.to),
                    quote(&flow.name)
                )
                .unwrap();
            }
            other => return Err(format!("unsupported BPMN flow type {other}")),
        }
    }
    for task in &workflow.nodes {
        if let Some(id) = &task.default
            && flow_ids.get(id.as_str()).is_none_or(|flow| {
                flow.from != task.id || !matches!(flow.kind.as_deref(), None | Some("sequenceFlow"))
            })
        {
            return Err(format!("default flow {id} must leave gateway {}", task.id));
        }
    }
    graph.push('}');
    chart::render_diagram(DiagramLanguage::Dot, &graph, theme)
}

fn register_id<'a>(ids: &mut HashSet<&'a str>, id: &'a str) -> Result<(), String> {
    if id.trim().is_empty() || !ids.insert(id) {
        return Err(format!("duplicate or empty BPMN ID {id}"));
    }
    Ok(())
}

fn flow_label(name: &str, condition: Option<&str>, is_default: bool) -> String {
    let name = name.trim();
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

pub(crate) fn xml(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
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
    let mut elements = HashMap::new();
    let mut fallback_title = None;
    for node in doc.descendants() {
        if node.tag_name().namespace() != Some(MODEL) {
            continue;
        }
        if fallback_title.is_none()
            && matches!(node.tag_name().name(), "process" | "collaboration")
            && let Some(name) = node.attribute("name").filter(|n| !n.trim().is_empty())
        {
            fallback_title = Some(name);
        }
        if let Some(id) = node.attribute("id") {
            elements.insert(id, node);
        }
    }
    let title = plane
        .attribute("bpmnElement")
        .and_then(|id| elements.get(id))
        .and_then(|node| node.attribute("name"))
        .filter(|name| !name.trim().is_empty())
        .or(fallback_title)
        .unwrap_or("BPMN diagram");
    let (task_fill, stroke, ink, lane_fill) = bpmn_palette(theme);
    let surface = theme.and_then(|t| t.color("surface"));
    let event_fill = theme
        .and_then(|t| t.color("surface_subtle").or_else(|| t.color("surface")))
        .unwrap_or(lane_fill);
    let marker_fill = surface.unwrap_or(event_fill);
    let gateway_fill = if theme.is_some_and(crate::Theme::is_dark) {
        task_fill
    } else {
        "#fef3c7"
    };
    let mut view = View::default();
    let mut background = String::new();
    let mut edges = String::new();
    let mut nodes = String::new();
    for element in plane.children() {
        let Some(&model) = element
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
            edges.push_str("<polyline points=\"");
            for (idx, (x, y)) in points.iter().enumerate() {
                view.include(*x, *y);
                if idx > 0 {
                    edges.push(' ');
                }
                write!(edges, "{x},{y}").unwrap();
            }
            edges.push_str("\" fill=\"none\" ");
            let edge_kind = model.tag_name().name();
            let edge_label = match edge_kind {
                "messageFlow" => {
                    writeln!(
                        edges,
                        "stroke=\"{stroke}\" stroke-dasharray=\"6 4\" marker-start=\"url(#circle-start)\" marker-end=\"url(#arrow-open)\"/>"
                    )
                    .unwrap();
                    Cow::Borrowed(label)
                }
                "association" | "dataInputAssociation" | "dataOutputAssociation" => {
                    let dir = model.attribute("associationDirection");
                    let marker_start = if edge_kind == "association" && dir == Some("Both") {
                        " marker-start=\"url(#arrow-open-start)\""
                    } else {
                        ""
                    };
                    let marker_end =
                        if edge_kind != "association" || matches!(dir, Some("One" | "Both")) {
                            " marker-end=\"url(#arrow-open)\""
                        } else {
                            ""
                        };
                    writeln!(
                        edges,
                        "stroke=\"{stroke}\" stroke-dasharray=\"2 4\"{marker_start}{marker_end}/>"
                    )
                    .unwrap();
                    Cow::Borrowed(label)
                }
                _ => {
                    let condition = model
                        .children()
                        .find(|child| child.has_tag_name((MODEL, "conditionExpression")))
                        .and_then(|child| child.text())
                        .map(str::trim)
                        .filter(|value| !value.is_empty());
                    let source_node = model
                        .attribute("sourceRef")
                        .and_then(|id| elements.get(id))
                        .copied();
                    let is_default = source_node
                        .and_then(|source| source.attribute("default"))
                        .is_some_and(|id| model.attribute("id") == Some(id));
                    let source_is_gateway = source_node
                        .is_some_and(|source| source.tag_name().name().ends_with("Gateway"));
                    let marker_start = if is_default {
                        " marker-start=\"url(#default-slash)\""
                    } else if condition.is_some() && !source_is_gateway {
                        " marker-start=\"url(#cond-diamond)\""
                    } else {
                        ""
                    };
                    writeln!(
                        edges,
                        "stroke=\"{stroke}\" marker-end=\"url(#arrow)\"{marker_start}/>"
                    )
                    .unwrap();
                    Cow::Owned(flow_label(label, condition, is_default))
                }
            };
            let mid = points.len() / 2;
            let (x0, y0) = points[mid - 1];
            let (x1, y1) = points[mid];
            let (x, y) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            edge_text(&mut edges, &mut view, x, y - 6.0, &edge_label, ink, surface);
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
                if kind == "participant" {
                    writeln!(
                        background,
                        "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{lane_fill}\" fill-opacity=\"0.35\" stroke=\"{stroke}\" stroke-width=\"1.5\"/>"
                    )
                    .unwrap();
                } else {
                    writeln!(
                        background,
                        "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"none\" stroke=\"{stroke}\"/>"
                    )
                    .unwrap();
                }
                text_start(&mut background, &mut view, x + 10.0, y + 18.0, label, ink);
                continue;
            }
            if kind.ends_with("Event") {
                let dashed = (kind == "startEvent"
                    && model.attribute("isInterrupting") == Some("false"))
                    || (kind == "boundaryEvent"
                        && model.attribute("cancelActivity") == Some("false"));
                let dash_attr = if dashed {
                    " stroke-dasharray=\"4 3\""
                } else {
                    ""
                };
                let stroke_w = match kind {
                    "endEvent" => "4",
                    "startEvent" => "2",
                    _ => "1.8",
                };
                writeln!(
                    nodes,
                    "<ellipse cx=\"{cx}\" cy=\"{cy}\" rx=\"{}\" ry=\"{}\" fill=\"{event_fill}\" stroke=\"{ink}\" stroke-width=\"{stroke_w}\"{dash_attr}/>",
                    w / 2.0,
                    h / 2.0
                )
                .unwrap();
                if matches!(
                    kind,
                    "intermediateCatchEvent" | "intermediateThrowEvent" | "boundaryEvent"
                ) && w > 12.0
                    && h > 12.0
                {
                    writeln!(
                        nodes,
                        "<ellipse cx=\"{cx}\" cy=\"{cy}\" rx=\"{}\" ry=\"{}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"1.5\"{dash_attr}/>",
                        w / 2.0 - 3.5,
                        h / 2.0 - 3.5
                    )
                    .unwrap();
                }
                draw_event_definition(&mut nodes, model, kind, (cx, cy), w.min(h), ink, event_fill);
                text(&mut nodes, &mut view, cx, y + h + 14.0, label, ink);
            } else if kind.ends_with("Gateway") {
                writeln!(
                    nodes,
                    "<polygon points=\"{cx},{y} {},{cy} {cx},{} {x},{cy}\" fill=\"{gateway_fill}\" stroke=\"{ink}\"/>",
                    x + w,
                    y + h
                )
                .unwrap();
                match kind {
                    "parallelGateway" => text(&mut nodes, &mut view, cx, cy + 4.5, "+", ink),
                    "inclusiveGateway" => {
                        let r = (w.min(h) * 0.22).max(4.0);
                        writeln!(
                            nodes,
                            "<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"2.2\"/>"
                        )
                        .unwrap();
                    }
                    "eventBasedGateway" => {
                        let r1 = (w.min(h) * 0.24).max(5.0);
                        let r2 = (r1 * 0.65).max(3.0);
                        writeln!(
                            nodes,
                            "<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r1}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"1.5\"/><circle cx=\"{cx}\" cy=\"{cy}\" r=\"{r2}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"1.5\"/>"
                        )
                        .unwrap();
                    }
                    "complexGateway" => text(&mut nodes, &mut view, cx, cy + 4.5, "*", ink),
                    _ => text(&mut nodes, &mut view, cx, cy + 4.5, "×", ink),
                }
                text(&mut nodes, &mut view, cx, y + h + 14.0, label, ink);
            } else if matches!(kind, "subProcess" | "adHocSubProcess" | "transaction") {
                let expanded = match element.attribute("isExpanded") {
                    Some("true") => true,
                    Some("false") => false,
                    _ => w >= 160.0 && h >= 120.0,
                };
                let dash_attr = if model.attribute("triggeredByEvent") == Some("true") {
                    " stroke-dasharray=\"5 3\""
                } else {
                    ""
                };
                if expanded {
                    writeln!(
                        background,
                        "<rect x=\"{x}\" y=\"{y}\" rx=\"10\" width=\"{w}\" height=\"{h}\" fill=\"{lane_fill}\" fill-opacity=\"0.5\" stroke=\"{stroke}\" stroke-width=\"1.5\"{dash_attr}/>"
                    )
                    .unwrap();
                    if kind == "transaction" && w > 12.0 && h > 12.0 {
                        writeln!(
                            background,
                            "<rect x=\"{}\" y=\"{}\" rx=\"7\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"1\"/>",
                            x + 4.0,
                            y + 4.0,
                            w - 8.0,
                            h - 8.0
                        )
                        .unwrap();
                    }
                    text_start(&mut background, &mut view, x + 10.0, y + 18.0, label, ink);
                } else {
                    writeln!(
                        nodes,
                        "<rect x=\"{x}\" y=\"{y}\" rx=\"10\" width=\"{w}\" height=\"{h}\" fill=\"{task_fill}\" stroke=\"{stroke}\"{dash_attr}/>"
                    )
                    .unwrap();
                    let label_cy = if h >= 44.0 { cy - 4.0 } else { cy };
                    text_wrapped_center(&mut nodes, &mut view, cx, label_cy, w - 12.0, label, ink);
                    if w >= 36.0 && h >= 40.0 {
                        writeln!(
                            nodes,
                            "<rect x=\"{}\" y=\"{}\" width=\"12\" height=\"12\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"1\"/><text x=\"{cx}\" y=\"{}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"10\" fill=\"{stroke}\">+</text>",
                            cx - 6.0,
                            y + h - 15.0,
                            y + h - 5.5
                        )
                        .unwrap();
                    }
                }
            } else if kind == "callActivity" {
                writeln!(
                    nodes,
                    "<rect x=\"{x}\" y=\"{y}\" rx=\"8\" width=\"{w}\" height=\"{h}\" fill=\"{task_fill}\" stroke=\"{ink}\" stroke-width=\"3\"/>"
                )
                .unwrap();
                text_wrapped_center(&mut nodes, &mut view, cx, cy, w - 12.0, label, ink);
            } else if matches!(
                kind,
                "dataObjectReference" | "dataObject" | "dataInput" | "dataOutput"
            ) {
                let fold = w.min(h).min(12.0);
                writeln!(
                    nodes,
                    "<path d=\"M{x},{y} L{},{} L{},{} L{},{} L{x},{} Z M{},{} L{},{} L{},{}\" fill=\"{lane_fill}\" stroke=\"{stroke}\" stroke-width=\"1.5\"/>",
                    x + w - fold,
                    y,
                    x + w,
                    y + fold,
                    x + w,
                    y + h,
                    y + h,
                    x + w - fold,
                    y,
                    x + w - fold,
                    y + fold,
                    x + w,
                    y + fold
                )
                .unwrap();
                text(&mut nodes, &mut view, cx, y + h + 14.0, label, ink);
            } else if kind == "dataStoreReference" {
                let ry = (h * 0.16).clamp(1.0, 8.0).min(h * 0.4);
                writeln!(
                    nodes,
                    "<path d=\"M{x},{} L{x},{} A{},{} 0 0,0 {},{} L{},{} Z\" fill=\"{lane_fill}\" stroke=\"{stroke}\" stroke-width=\"1.5\"/><ellipse cx=\"{cx}\" cy=\"{}\" rx=\"{}\" ry=\"{ry}\" fill=\"{lane_fill}\" stroke=\"{stroke}\" stroke-width=\"1.5\"/>",
                    y + ry,
                    y + h - ry,
                    w / 2.0,
                    ry,
                    x + w,
                    y + h - ry,
                    x + w,
                    y + ry,
                    y + ry,
                    w / 2.0
                )
                .unwrap();
                text(&mut nodes, &mut view, cx, y + h + 14.0, label, ink);
            } else if kind == "textAnnotation" {
                let bracket = w.min(12.0);
                writeln!(
                    nodes,
                    "<polyline points=\"{},{y} {x},{y} {x},{} {},{}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"1.5\"/>",
                    x + bracket,
                    y + h,
                    x + bracket,
                    y + h
                )
                .unwrap();
                let child_text = model
                    .children()
                    .find(|c| c.has_tag_name((MODEL, "text")))
                    .map(|c| {
                        c.children()
                            .filter(roxmltree::Node::is_text)
                            .filter_map(|n| n.text())
                            .collect::<String>()
                    });
                let annotation = child_text
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(label);
                text_wrapped_start(
                    &mut nodes,
                    &mut view,
                    x + 8.0,
                    y + 18.0,
                    (w - 14.0).max(20.0),
                    annotation,
                    ink,
                );
            } else {
                writeln!(
                    nodes,
                    "<rect x=\"{x}\" y=\"{y}\" rx=\"8\" width=\"{w}\" height=\"{h}\" fill=\"{task_fill}\" stroke=\"{stroke}\"/>"
                )
                .unwrap();
                if let Some(badge) = task_badge(kind)
                    && w >= 64.0
                    && h >= 44.0
                {
                    writeln!(
                        nodes,
                        "<text x=\"{}\" y=\"{}\" text-anchor=\"start\" font-family=\"sans-serif\" font-size=\"9\" fill=\"{stroke}\">{badge}</text>",
                        x + 6.0,
                        y + 12.0
                    )
                    .unwrap();
                }
                text_wrapped_center(&mut nodes, &mut view, cx, cy, w - 12.0, label, ink);
            }
        }
    }
    let Some((x, y, right, bottom)) = view.extents else {
        return Err("BPMN diagram has no visible geometry".into());
    };
    let (width, height) = (right - x + 40.0, bottom - y + 40.0);
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"{} {} {width} {height}\" role=\"img\"><title>{}</title><defs>\
<marker id=\"arrow\" markerWidth=\"8\" markerHeight=\"8\" refX=\"7\" refY=\"3\" orient=\"auto\"><path d=\"M0,0 L8,3 L0,6 Z\" fill=\"{stroke}\"/></marker>\
<marker id=\"arrow-open\" markerWidth=\"8\" markerHeight=\"8\" refX=\"7\" refY=\"3\" orient=\"auto\"><path d=\"M0,0 L7,3 L0,6 Z\" fill=\"{marker_fill}\" stroke=\"{stroke}\" stroke-width=\"1\"/></marker>\
<marker id=\"arrow-open-start\" viewBox=\"0 0 8 6\" markerWidth=\"8\" markerHeight=\"6\" refX=\"0\" refY=\"3\" orient=\"auto\"><path d=\"M7,0 L0,3 L7,6 Z\" fill=\"{marker_fill}\" stroke=\"{stroke}\" stroke-width=\"1\"/></marker>\
<marker id=\"circle-start\" markerWidth=\"8\" markerHeight=\"8\" refX=\"4\" refY=\"4\" orient=\"auto\"><circle cx=\"4\" cy=\"4\" r=\"2.5\" fill=\"{marker_fill}\" stroke=\"{stroke}\" stroke-width=\"1.2\"/></marker>\
<marker id=\"default-slash\" markerWidth=\"8\" markerHeight=\"8\" refX=\"2\" refY=\"4\" orient=\"auto\"><path d=\"M1,7 L6,1\" stroke=\"{stroke}\" stroke-width=\"1.5\"/></marker>\
<marker id=\"cond-diamond\" markerWidth=\"10\" markerHeight=\"8\" refX=\"1\" refY=\"4\" orient=\"auto\"><path d=\"M1,4 L5,1 L9,4 L5,7 Z\" fill=\"{marker_fill}\" stroke=\"{stroke}\" stroke-width=\"1.2\"/></marker>\
</defs>{background}{edges}{nodes}</svg>",
        x - 20.0,
        y - 20.0,
        escape(title)
    ))
}

fn task_badge(kind: &str) -> Option<&'static str> {
    match kind {
        "userTask" => Some("User"),
        "serviceTask" => Some("Service"),
        "manualTask" => Some("Manual"),
        "scriptTask" => Some("Script"),
        "businessRuleTask" => Some("Rule"),
        "sendTask" => Some("Send"),
        "receiveTask" => Some("Receive"),
        _ => None,
    }
}

fn draw_event_definition(
    svg: &mut String,
    model: roxmltree::Node<'_, '_>,
    event_kind: &str,
    (cx, cy): (f64, f64),
    size: f64,
    ink: &str,
    event_fill: &str,
) {
    let Some(def) = model.children().find(|child| {
        child.tag_name().namespace() == Some(MODEL)
            && child.tag_name().name().ends_with("EventDefinition")
    }) else {
        return;
    };
    let filled = matches!(event_kind, "endEvent" | "intermediateThrowEvent");
    let r = (size / 2.0 - 6.0).clamp(4.0, 9.0);
    match def.tag_name().name() {
        "messageEventDefinition" => {
            let ew = r * 1.4;
            let eh = r * 0.95;
            let fill = if filled { ink } else { event_fill };
            let flap = if filled { event_fill } else { ink };
            writeln!(
                svg,
                "<rect x=\"{}\" y=\"{}\" width=\"{ew}\" height=\"{eh}\" fill=\"{fill}\" stroke=\"{ink}\" stroke-width=\"1.2\"/><polyline points=\"{},{} {cx},{} {},{}\" fill=\"none\" stroke=\"{flap}\" stroke-width=\"1.2\"/>",
                cx - ew / 2.0,
                cy - eh / 2.0,
                cx - ew / 2.0,
                cy - eh / 2.0,
                cy + eh * 0.1,
                cx + ew / 2.0,
                cy - eh / 2.0
            )
            .unwrap();
        }
        "timerEventDefinition" => {
            let tr = r * 0.85;
            writeln!(
                svg,
                "<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{tr}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"1.2\"/><polyline points=\"{cx},{} {cx},{cy} {},{cy}\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"1.2\"/>",
                cy - tr * 0.55,
                cx + tr * 0.45
            )
            .unwrap();
        }
        "errorEventDefinition" => {
            let fill = if filled { ink } else { event_fill };
            writeln!(
                svg,
                "<polygon points=\"{},{} {},{} {},{} {},{} {},{} {},{}\" fill=\"{fill}\" stroke=\"{ink}\" stroke-width=\"1.1\"/>",
                cx - r * 0.65,
                cy + r * 0.55,
                cx - r * 0.1,
                cy - r * 0.55,
                cx + r * 0.15,
                cy + r * 0.05,
                cx + r * 0.65,
                cy - r * 0.55,
                cx + r * 0.1,
                cy + r * 0.55,
                cx - r * 0.15,
                cy - r * 0.05
            )
            .unwrap();
        }
        "signalEventDefinition" => {
            let fill = if filled { ink } else { event_fill };
            writeln!(
                svg,
                "<polygon points=\"{cx},{} {},{} {},{}\" fill=\"{fill}\" stroke=\"{ink}\" stroke-width=\"1.2\"/>",
                cy - r * 0.75,
                cx + r * 0.7,
                cy + r * 0.55,
                cx - r * 0.7,
                cy + r * 0.55
            )
            .unwrap();
        }
        "terminateEventDefinition" => {
            writeln!(
                svg,
                "<circle cx=\"{cx}\" cy=\"{cy}\" r=\"{}\" fill=\"{ink}\"/>",
                r * 0.68
            )
            .unwrap();
        }
        _ => {}
    }
}

#[derive(Default)]
struct View {
    extents: Option<(f64, f64, f64, f64)>,
}

fn label_width(label: &str) -> f64 {
    label
        .chars()
        .map(|ch| if ch.is_ascii() { 7.5 } else { 13.0 })
        .sum()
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
        let half = label_width(label) / 2.0;
        self.include(x - half, y - 14.0);
        self.include(x + half, y + 4.0);
    }

    fn include_label_start(&mut self, x: f64, y: f64, label: &str) {
        let width = label_width(label);
        self.include(x, y - 14.0);
        self.include(x + width, y + 4.0);
    }
}

fn coordinate(node: roxmltree::Node<'_, '_>, key: &str) -> Result<f64, String> {
    node.attribute(key)
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && value.abs() <= 20_000.0)
        .ok_or_else(|| format!("invalid BPMN coordinate {key}"))
}

fn text(svg: &mut String, view: &mut View, x: f64, y: f64, label: &str, ink: &str) {
    if !label.is_empty() {
        view.include_label(x, y, label);
        writeln!(svg, "<text x=\"{x}\" y=\"{y}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"13\" fill=\"{ink}\">{}</text>", escape(label)).unwrap();
    }
}

fn text_start(svg: &mut String, view: &mut View, x: f64, y: f64, label: &str, ink: &str) {
    if !label.is_empty() {
        view.include_label_start(x, y, label);
        writeln!(svg, "<text x=\"{x}\" y=\"{y}\" text-anchor=\"start\" font-family=\"sans-serif\" font-size=\"13\" fill=\"{ink}\">{}</text>", escape(label)).unwrap();
    }
}

fn edge_text(
    svg: &mut String,
    view: &mut View,
    x: f64,
    y: f64,
    label: &str,
    ink: &str,
    halo: Option<&str>,
) {
    if !label.is_empty() {
        view.include_label(x, y, label);
        write!(
            svg,
            "<text x=\"{x}\" y=\"{y}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"13\" fill=\"{ink}\""
        )
        .unwrap();
        if let Some(h) = halo {
            write!(
                svg,
                " paint-order=\"stroke\" stroke=\"{h}\" stroke-width=\"3\""
            )
            .unwrap();
        }
        writeln!(svg, ">{}</text>", escape(label)).unwrap();
    }
}

fn wrap_label(label: &str, max_width: f64) -> Vec<String> {
    let limit = max_width.max(30.0);
    if label_width(label) <= limit && !label.contains('\n') {
        return vec![label.to_owned()];
    }
    let mut lines = Vec::new();
    for raw_line in label.lines() {
        let mut current = String::new();
        let mut current_width = 0.0_f64;
        for token in raw_line.split_inclusive(char::is_whitespace) {
            let token_trimmed = token.trim_end();
            let token_trimmed_w = label_width(token_trimmed);
            if !current.is_empty() && current_width + token_trimmed_w > limit {
                lines.push(current.trim_end().to_owned());
                current.clear();
                current_width = 0.0;
            }
            if token_trimmed_w > limit {
                if !current.is_empty() {
                    lines.push(current.trim_end().to_owned());
                    current.clear();
                    current_width = 0.0;
                }
                for ch in token.chars() {
                    let ch_w = if ch.is_ascii() { 7.5 } else { 13.0 };
                    if !current.is_empty() && current_width + ch_w > limit {
                        lines.push(current.trim_end().to_owned());
                        current.clear();
                        current_width = 0.0;
                    }
                    current.push(ch);
                    current_width += ch_w;
                }
            } else {
                current.push_str(token);
                current_width += if token_trimmed.len() == token.len() {
                    token_trimmed_w
                } else {
                    token_trimmed_w + label_width(&token[token_trimmed.len()..])
                };
            }
        }
        if !current.trim().is_empty() {
            lines.push(current.trim_end().to_owned());
        }
    }
    if lines.is_empty() {
        vec![label.to_owned()]
    } else {
        lines
    }
}

fn text_wrapped_center(
    svg: &mut String,
    view: &mut View,
    cx: f64,
    cy: f64,
    max_width: f64,
    label: &str,
    ink: &str,
) {
    if label.is_empty() {
        return;
    }
    let lines = wrap_label(label, max_width);
    if lines.len() == 1 {
        text(svg, view, cx, cy + 4.0, &lines[0], ink);
        return;
    }
    let line_height = 15.0;
    let first_y = cy + 4.0 - ((lines.len() - 1) as f64 * line_height) / 2.0;
    write!(
        svg,
        "<text text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"13\" fill=\"{ink}\">"
    )
    .unwrap();
    for (index, line) in lines.iter().enumerate() {
        let y = first_y + index as f64 * line_height;
        view.include_label(cx, y, line);
        write!(svg, "<tspan x=\"{cx}\" y=\"{y}\">{}</tspan>", escape(line)).unwrap();
    }
    svg.push_str("</text>\n");
}

fn text_wrapped_start(
    svg: &mut String,
    view: &mut View,
    x: f64,
    y: f64,
    max_width: f64,
    label: &str,
    ink: &str,
) {
    if label.is_empty() {
        return;
    }
    let lines = wrap_label(label, max_width);
    if lines.len() == 1 {
        text_start(svg, view, x, y, &lines[0], ink);
        return;
    }
    let line_height = 15.0;
    write!(
        svg,
        "<text text-anchor=\"start\" font-family=\"sans-serif\" font-size=\"13\" fill=\"{ink}\">"
    )
    .unwrap();
    for (index, line) in lines.iter().enumerate() {
        let line_y = y + index as f64 * line_height;
        view.include_label_start(x, line_y, line);
        write!(
            svg,
            "<tspan x=\"{x}\" y=\"{line_y}\">{}</tspan>",
            escape(line)
        )
        .unwrap();
    }
    svg.push_str("</text>\n");
}

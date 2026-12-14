// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use oxrdf::{Literal, Term, Triple, vocab::rdf};

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::{attribute, nonempty_attr, table};

use super::{blank, choose, subject};

const SH: &str = "http://www.w3.org/ns/shacl#";

enum Object {
    Node(String),
    Literal(Literal),
}

impl Object {
    fn node(&self) -> Option<&str> {
        match self {
            Self::Node(id) => Some(id),
            Self::Literal(_) => None,
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Node(id) => id.clone(),
            Self::Literal(literal) => literal.to_string(),
        }
    }
}

struct Graph(BTreeMap<String, Vec<(String, Object)>>);

impl Graph {
    fn from_triples(triples: Vec<Triple>) -> Self {
        let mut graph = BTreeMap::<String, Vec<_>>::new();
        let mut blank_ids = HashMap::new();
        for triple in triples {
            let subject = subject(&triple.subject, &mut blank_ids);
            let object = match triple.object {
                Term::NamedNode(node) => Object::Node(node.into_string()),
                Term::BlankNode(node) => Object::Node(blank(node.as_str(), &mut blank_ids)),
                Term::Literal(value) => Object::Literal(value),
            };
            graph
                .entry(subject)
                .or_default()
                .push((triple.predicate.into_string(), object));
        }
        Self(graph)
    }

    fn objects<'a>(&'a self, id: &str, iri: &'a str) -> impl Iterator<Item = &'a Object> {
        self.0
            .get(id)
            .into_iter()
            .flatten()
            .filter_map(move |(predicate, value)| (predicate == iri).then_some(value))
    }

    fn values<'a, 'p>(
        &'a self,
        id: &str,
        property: &'p str,
    ) -> impl Iterator<Item = &'a Object> + use<'a, 'p> {
        self.0
            .get(id)
            .into_iter()
            .flatten()
            .filter_map(move |(predicate, value)| {
                (predicate.strip_prefix(SH) == Some(property)).then_some(value)
            })
    }

    fn has_type(&self, id: &str, kind: &str) -> bool {
        self.objects(id, rdf::TYPE.as_str())
            .any(|object| object.node().and_then(|node| node.strip_prefix(SH)) == Some(kind))
    }

    fn localized(&self, id: &str, field: &str, lang: &str) -> String {
        let values = self
            .values(id, field)
            .filter_map(|value| match value {
                Object::Literal(literal) => Some((
                    literal.language().unwrap_or_default().to_owned(),
                    literal.value().to_owned(),
                )),
                Object::Node(_) => None,
            })
            .collect::<Vec<_>>();
        choose(&values, lang).unwrap_or_default().into()
    }

    fn label(&self, id: &str, lang: &str) -> String {
        let name = self.localized(id, "name", lang);
        if name.is_empty() {
            id.into()
        } else {
            format!("{name} ({id})")
        }
    }

    fn list<'a>(&'a self, head: &'a str) -> Result<Vec<&'a Object>, String> {
        let mut current = head;
        let mut values = Vec::new();
        let mut seen = HashSet::new();
        while current != rdf::NIL.as_str() {
            if values.len() == 64 || !seen.insert(current) {
                return Err("SHACL list is cyclic or exceeds 64 items".into());
            }
            let mut first = self.objects(current, rdf::FIRST.as_str());
            let value = first.next().ok_or("SHACL list requires rdf:first")?;
            if first.next().is_some() {
                return Err("SHACL list cell has multiple rdf:first values".into());
            }
            let mut rest = self.objects(current, rdf::REST.as_str());
            current = rest
                .next()
                .and_then(Object::node)
                .ok_or("SHACL list requires rdf:rest")?;
            if rest.next().is_some() {
                return Err("SHACL list cell has multiple rdf:rest values".into());
            }
            values.push(value);
        }
        Ok(values)
    }

    fn path(&self, id: &str, depth: usize, budget: &mut usize) -> Result<String, String> {
        *budget = budget
            .checked_sub(1)
            .ok_or("SHACL path preview exceeds 1024 nodes")?;
        if !id.starts_with("_:") {
            return Ok(format!("<{id}>"));
        }
        if depth == 16 {
            return Err("SHACL path is cyclic or exceeds 16 levels".into());
        }
        if let Some(other) = self.values(id, "inversePath").next() {
            let node = other
                .node()
                .ok_or("SHACL inverse path requires a path node")?;
            return Ok(format!("^{}", self.path(node, depth + 1, budget)?));
        }
        for (property, operator) in [
            ("zeroOrMorePath", "*"),
            ("oneOrMorePath", "+"),
            ("zeroOrOnePath", "?"),
        ] {
            if let Some(other) = self.values(id, property).next() {
                let node = other
                    .node()
                    .ok_or("SHACL repeated path requires a path node")?;
                return Ok(format!(
                    "{}{}",
                    self.path(node, depth + 1, budget)?,
                    operator
                ));
            }
        }
        let (head, glue) = if let Some(other) = self.values(id, "alternativePath").next() {
            (
                other
                    .node()
                    .ok_or("SHACL alternative path requires a list")?,
                " | ",
            )
        } else {
            (id, " / ")
        };
        let paths = self
            .list(head)?
            .iter()
            .map(|value| {
                let node = value.node().ok_or("SHACL path list requires path nodes")?;
                self.path(node, depth + 1, budget)
            })
            .collect::<Result<Vec<_>, String>>()?;
        if paths.len() < 2 {
            return Err("SHACL sequence and alternative paths need at least two elements".into());
        }
        Ok(format!("({})", paths.join(glue)))
    }

    fn summarize(&self, id: &str, properties: &[&str]) -> Result<String, String> {
        let mut result = Vec::new();
        for property in properties {
            for value in self.values(id, property) {
                let value = if matches!(
                    *property,
                    "in" | "languageIn" | "ignoredProperties" | "and" | "or" | "xone"
                ) {
                    let list = self.list(value.node().ok_or("expected a SHACL list")?)?;
                    format!(
                        "[{}]",
                        list.into_iter()
                            .map(Object::display)
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                } else {
                    value.display()
                };
                result.push(format!("sh:{property} {value}"));
            }
        }
        Ok(result.join(" · "))
    }
}

const TARGETS: &[&str] = &[
    "targetClass",
    "targetNode",
    "targetSubjectsOf",
    "targetObjectsOf",
];
const CONSTRAINTS: &[&str] = &[
    "datatype",
    "class",
    "nodeKind",
    "node",
    "pattern",
    "flags",
    "minLength",
    "maxLength",
    "minInclusive",
    "maxInclusive",
    "minExclusive",
    "maxExclusive",
    "in",
    "languageIn",
    "uniqueLang",
    "hasValue",
    "equals",
    "disjoint",
    "lessThan",
    "lessThanOrEquals",
    "qualifiedValueShape",
    "qualifiedMinCount",
    "qualifiedMaxCount",
    "qualifiedValueShapesDisjoint",
    "closed",
    "ignoredProperties",
    "and",
    "or",
    "xone",
    "not",
    "severity",
    "deactivated",
];

pub(super) fn render(
    triples: Vec<Triple>,
    source: &str,
    language: &str,
    attrs: &str,
) -> Result<String, String> {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let graph = Graph::from_triples(triples);
    let lang = attribute(attrs, "lang").unwrap_or_else(|| "ja".into());
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "SHACL shapes".into());
    let mut owners = BTreeMap::<&str, BTreeSet<&str>>::new();
    let mut nodes = Vec::new();
    for id in graph.0.keys() {
        let mut properties = graph.values(id, "property").peekable();
        let property_shape =
            graph.has_type(id, "PropertyShape") || graph.values(id, "path").next().is_some();
        if property_shape {
            owners.entry(id).or_default();
        }
        if graph.has_type(id, "NodeShape")
            || (!property_shape
                && (properties.peek().is_some()
                    || TARGETS
                        .iter()
                        .any(|target| graph.values(id, target).next().is_some())))
        {
            nodes.push(vec![
                graph.label(id, &lang),
                graph.summarize(id, TARGETS)?,
                graph.summarize(id, CONSTRAINTS)?,
                graph.localized(id, "description", &lang),
            ]);
        }
        for property in properties {
            let property = property
                .node()
                .ok_or("SHACL property must refer to a shape node")?;
            owners.entry(property).or_default().insert(id);
        }
    }
    let mut budget = 1_024;
    let mut properties = Vec::new();
    for (id, owners) in owners {
        let mut paths = graph.values(id, "path");
        let path = paths
            .next()
            .and_then(Object::node)
            .ok_or("SHACL property shape requires a path")?;
        if paths.next().is_some() {
            return Err("SHACL property shape has multiple paths".into());
        }
        let mut constraints = graph.summarize(id, CONSTRAINTS)?;
        let targets = graph.summarize(id, TARGETS)?;
        if !targets.is_empty() {
            if !constraints.is_empty() {
                constraints.push_str(" · ");
            }
            constraints.push_str(&targets);
        }
        properties.push(vec![
            owners
                .into_iter()
                .map(|owner| graph.label(owner, &lang))
                .collect::<Vec<_>>()
                .join(", "),
            graph.label(id, &lang),
            graph.path(path, 0, &mut budget)?,
            counts(&graph, id, "minCount"),
            counts(&graph, id, "maxCount"),
            constraints,
            graph.localized(id, "description", &lang),
        ]);
    }
    if nodes.is_empty() && properties.is_empty() {
        return Err("no SHACL shapes found".into());
    }
    let source_lang = if language == "ntriples" {
        "ntriples"
    } else {
        "turtle"
    };
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang,
        source_label: source_label_for_lang(source_lang),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut html = String::new();
            if !nodes.is_empty() {
                html.push_str(&table(
                    &title,
                    &["Node shape", "Targets", "Constraints", "Description"],
                    nodes,
                ));
            }
            if !properties.is_empty() {
                let caption = if html.is_empty() {
                    title.as_str()
                } else {
                    "SHACL property shapes"
                };
                html.push_str(&table(
                    caption,
                    &[
                        "Owner",
                        "Property shape",
                        "Path",
                        "Minimum",
                        "Maximum",
                        "Constraints",
                        "Description",
                    ],
                    properties,
                ));
            }
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let nodes_count = nodes.len().to_string();
            let props_count = properties.len().to_string();
            let overview = [
                ("Node shapes", nodes_count.as_str()),
                ("Property shapes", props_count.as_str()),
                ("Language", lang.as_str()),
            ];
            let mut sections = Vec::new();
            if !nodes.is_empty() {
                let node_entries = nodes
                    .into_iter()
                    .map(|mut row| {
                        let name = row.remove(0);
                        Entry {
                            name,
                            cells: row.into_iter().map(Cell::Text).collect(),
                        }
                    })
                    .collect();
                sections.push(Section {
                    title: "Node shapes".into(),
                    columns: vec![
                        "Node shape".into(),
                        "Targets".into(),
                        "Constraints".into(),
                        "Description".into(),
                    ],
                    entries: node_entries,
                });
            }
            if !properties.is_empty() {
                let prop_entries = properties
                    .into_iter()
                    .map(|mut row| {
                        let owner = row.remove(0);
                        let name = row.remove(0);
                        let mut cells = Vec::with_capacity(row.len() + 1);
                        cells.push(Cell::Text(owner));
                        cells.extend(row.into_iter().map(Cell::Text));
                        Entry { name, cells }
                    })
                    .collect();
                sections.push(Section {
                    title: "Property shapes".into(),
                    columns: vec![
                        "Property shape".into(),
                        "Owner".into(),
                        "Path".into(),
                        "Minimum".into(),
                        "Maximum".into(),
                        "Constraints".into(),
                        "Description".into(),
                    ],
                    entries: prop_entries,
                });
            }
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn counts(graph: &Graph, id: &str, property: &str) -> String {
    graph
        .values(id, property)
        .map(|value| match value {
            Object::Literal(value) => value.value().to_owned(),
            Object::Node(id) => id.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

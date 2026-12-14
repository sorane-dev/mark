// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet, HashMap};

use oxrdf::{NamedOrBlankNode, Term, Triple, vocab::rdf};
use oxttl::{NTriplesParser, TurtleParser};

use crate::fence::{attribute, nonempty_attr, table};

mod shacl;

const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
const SKOS_CONCEPT: &str = "http://www.w3.org/2004/02/skos/core#Concept";
const MAX_TRIPLES: usize = 512;
const MAX_PREVIEW_BYTES: usize = 512 * 1024;

pub(crate) fn render(source: &str, language: &str, attrs: &str) -> Result<String, String> {
    let triples = if language == "ntriples" {
        parse(NTriplesParser::new().for_slice(source.as_bytes()))?
    } else {
        let mut parser = TurtleParser::new();
        if let Some(base) = attribute(attrs, "base") {
            parser = parser
                .with_base_iri(base)
                .map_err(|error| error.to_string())?;
        }
        parse(parser.for_slice(source.as_bytes()))?
    };
    let mut blank_ids = HashMap::new();
    let table = match attribute(attrs, "view").as_deref() {
        Some("skos") => concepts(triples, &mut blank_ids, attrs),
        Some("shacl") => shacl::render(triples, source, language, attrs),
        Some("triples") | None => {
            let rows = triples.into_iter().map(|triple| {
                vec![
                    subject(&triple.subject, &mut blank_ids),
                    triple.predicate.into_string(),
                    match triple.object {
                        Term::NamedNode(node) => node.into_string(),
                        Term::BlankNode(node) => blank(node.as_str(), &mut blank_ids),
                        Term::Literal(literal) => literal.to_string(),
                    },
                ]
            });
            let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "RDF triples".into());
            Ok(table(&title, &["Subject", "Predicate", "Object"], rows))
        }
        _ => Err("expected view=triples, view=skos, or view=shacl".into()),
    }?;
    if table.len() > MAX_PREVIEW_BYTES {
        return Err("RDF table exceeds 512 KiB".into());
    }
    Ok(format!("<div class=\"rdf-preview\">{table}</div>\n"))
}

fn parse(
    input: impl IntoIterator<Item = Result<Triple, oxttl::TurtleSyntaxError>>,
) -> Result<Vec<Triple>, String> {
    let mut triples = Vec::new();
    let mut expanded = 0;
    for triple in input {
        if triples.len() == MAX_TRIPLES {
            return Err("expected 1–512 RDF triples".into());
        }
        let triple = triple.map_err(|error| error.to_string())?;
        expanded += triple.to_string().len();
        if expanded > MAX_PREVIEW_BYTES {
            return Err("expanded RDF exceeds 512 KiB".into());
        }
        triples.push(triple);
    }
    if triples.is_empty() {
        return Err("expected 1–512 RDF triples".into());
    }
    Ok(triples)
}

fn blank(source: &str, ids: &mut HashMap<String, usize>) -> String {
    // Generated RDF blank node IDs may be random. Keep preview IDs stable
    // and distinct within the fence, including IDs explicitly in the input.
    let next = ids.len() + 1;
    format!("_:b{}", ids.entry(source.to_owned()).or_insert(next))
}

fn subject(node: &NamedOrBlankNode, ids: &mut HashMap<String, usize>) -> String {
    match node {
        NamedOrBlankNode::NamedNode(node) => node.as_str().to_owned(),
        NamedOrBlankNode::BlankNode(node) => blank(node.as_str(), ids),
    }
}

#[derive(Default)]
struct Concept {
    names: Vec<(String, String)>,
    definitions: Vec<(String, String)>,
    broader: BTreeSet<String>,
}

fn concepts(
    triples: Vec<Triple>,
    ids: &mut HashMap<String, usize>,
    attrs: &str,
) -> Result<String, String> {
    let mut concepts = BTreeMap::<String, Concept>::new();
    for triple in triples {
        let Some(predicate) = triple.predicate.as_str().strip_prefix(SKOS) else {
            if triple.predicate.as_str() == rdf::TYPE.as_str()
                && matches!(&triple.object, Term::NamedNode(node) if node.as_str() == SKOS_CONCEPT)
            {
                concepts.entry(subject(&triple.subject, ids)).or_default();
            }
            continue;
        };
        let id = subject(&triple.subject, ids);
        match (predicate, triple.object) {
            ("prefLabel" | "definition", Term::Literal(value)) => {
                let concept = concepts.entry(id).or_default();
                let dest = if predicate == "prefLabel" {
                    &mut concept.names
                } else {
                    &mut concept.definitions
                };
                dest.push((
                    value.language().unwrap_or_default().to_owned(),
                    value.value().to_owned(),
                ));
            }
            ("broader" | "narrower", object) => {
                let other = match object {
                    Term::NamedNode(node) => node.into_string(),
                    Term::BlankNode(node) => blank(node.as_str(), ids),
                    Term::Literal(_) => {
                        return Err(
                            "SKOS broader and narrower need a concept, not a literal".into()
                        );
                    }
                };
                let (child, parent) = if predicate == "broader" {
                    (id, other)
                } else {
                    (other, id)
                };
                concepts.entry(parent.clone()).or_default();
                concepts.entry(child).or_default().broader.insert(parent);
            }
            _ => {}
        }
    }
    if concepts.is_empty() {
        return Err("no SKOS concepts found".into());
    }
    let lang = attribute(attrs, "lang").unwrap_or_else(|| "ja".into());
    let label = |id: &str| choose(&concepts[id].names, &lang).unwrap_or(id).to_owned();
    let mut rows: Vec<_> = concepts
        .iter()
        .map(|(id, concept)| {
            vec![
                label(id),
                id.clone(),
                concept
                    .broader
                    .iter()
                    .map(|parent| label(parent))
                    .collect::<Vec<_>>()
                    .join(", "),
                choose(&concept.definitions, &lang)
                    .unwrap_or_default()
                    .to_owned(),
            ]
        })
        .collect();
    rows.sort_by(|a, b| (&a[0], &a[1]).cmp(&(&b[0], &b[1])));
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "SKOS concepts".into());
    Ok(table(
        &title,
        &["Concept", "Identifier", "Broader concepts", "Definition"],
        rows,
    ))
}

fn choose<'a>(texts: &'a [(String, String)], lang: &str) -> Option<&'a str> {
    texts
        .iter()
        .min_by_key(|(tag, _)| {
            if tag.eq_ignore_ascii_case(lang) {
                0
            } else if tag
                .split('-')
                .next()
                .zip(lang.split('-').next())
                .is_some_and(|(left, right)| left.eq_ignore_ascii_case(right))
            {
                1
            } else if tag.is_empty() {
                2
            } else {
                3
            }
        })
        .map(|(_, text)| text.as_str())
}

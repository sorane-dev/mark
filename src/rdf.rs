// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt::{self, Write as _},
};

use oxrdf::{NamedOrBlankNode, Term, Triple, vocab::rdf};
use oxttl::{NTriplesParser, TurtleParser};

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::{attribute, nonempty_attr, table};

mod shacl;

const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
const SKOS_CONCEPT: &str = "http://www.w3.org/2004/02/skos/core#Concept";
const SKOS_CONCEPT_SCHEME: &str = "http://www.w3.org/2004/02/skos/core#ConceptScheme";
const MAX_TRIPLES: usize = 512;
const MAX_PREVIEW_BYTES: usize = 512 * 1024;

pub(crate) fn render(source: &str, language: &str, attrs: &str) -> Result<String, String> {
    let base = attribute(attrs, "base");
    let triples = if language == "ntriples" {
        parse(NTriplesParser::new().for_slice(source.as_bytes()))?
    } else {
        let mut parser = TurtleParser::new();
        if let Some(ref base) = base {
            parser = parser
                .with_base_iri(base)
                .map_err(|error| error.to_string())?;
        }
        parse(parser.for_slice(source.as_bytes()))?
    };
    let mut blank_ids = HashMap::new();
    let body = match attribute(attrs, "view").as_deref() {
        Some("skos") => concepts(triples, source, language, &mut blank_ids, attrs),
        Some("shacl") => shacl::render(triples, source, language, attrs),
        Some("triples") | None => render_triples(
            triples,
            source,
            language,
            base.as_deref(),
            &mut blank_ids,
            attrs,
        ),
        _ => Err("expected view=triples, view=skos, or view=shacl".into()),
    }?;
    if body.len() > MAX_PREVIEW_BYTES {
        return Err("RDF table exceeds 512 KiB".into());
    }
    Ok(format!("<div class=\"rdf-preview\">{body}</div>\n"))
}

pub(super) struct RdfViewConfig {
    pub(super) layout: Layout,
    pub(super) include_source: bool,
    pub(super) title: String,
    pub(super) source_lang: &'static str,
}

impl RdfViewConfig {
    pub(super) fn parse(attrs: &str, language: &str, default_title: &str) -> Result<Self, String> {
        let layout = parse_layout(attrs, Layout::Table, false)?;
        let include_source = parse_include_source(attrs)?;
        let title = nonempty_attr(attrs, "title").unwrap_or_else(|| default_title.into());
        Ok(Self {
            layout,
            include_source,
            title,
            source_lang: source_lang(language),
        })
    }

    pub(super) fn render_config<'a>(&'a self, source: &'a str) -> RenderConfig<'a> {
        RenderConfig {
            prefix: "spec",
            title: &self.title,
            source,
            source_lang: self.source_lang,
            source_label: source_label_for_lang(self.source_lang),
            include_source: self.include_source,
        }
    }

    pub(super) fn finish_table(&self, mut html: String, source: &str) -> String {
        if self.include_source {
            append_source_disclosure(&mut html, &self.render_config(source));
        }
        html
    }
}

fn source_lang(language: &str) -> &'static str {
    if language == "ntriples" {
        "ntriples"
    } else {
        "turtle"
    }
}

fn render_triples(
    triples: Vec<Triple>,
    source: &str,
    language: &str,
    base: Option<&str>,
    blank_ids: &mut HashMap<String, usize>,
    attrs: &str,
) -> Result<String, String> {
    let view = RdfViewConfig::parse(attrs, language, "RDF triples")?;
    match view.layout {
        Layout::Source => Ok(render_source_only(&view.render_config(source))),
        Layout::Table => {
            let rows = triples.into_iter().map(|triple| {
                vec![
                    subject(&triple.subject, blank_ids),
                    triple.predicate.into_string(),
                    term_text(triple.object, blank_ids),
                ]
            });
            Ok(view.finish_table(
                table(&view.title, &["Subject", "Predicate", "Object"], rows),
                source,
            ))
        }
        Layout::Tree => {
            let triple_count = triples.len().to_string();
            let mut groups: Vec<(String, Vec<(String, String)>)> = Vec::new();
            let mut indices: HashMap<String, usize> = HashMap::new();
            for triple in triples {
                let subj = subject(&triple.subject, blank_ids);
                let pred = triple.predicate.into_string();
                let obj = term_text(triple.object, blank_ids);
                if let Some(&idx) = indices.get(&subj) {
                    groups[idx].1.push((pred, obj));
                } else {
                    indices.insert(subj.clone(), groups.len());
                    groups.push((subj, vec![(pred, obj)]));
                }
            }
            let subject_count = groups.len().to_string();
            let format_label = if view.source_lang == "ntriples" {
                "N-Triples"
            } else {
                "Turtle"
            };
            let overview = [
                ("Format", format_label),
                ("Subjects", subject_count.as_str()),
                ("Triples", triple_count.as_str()),
                ("Base", base.unwrap_or_default()),
            ];
            let entries = groups
                .into_iter()
                .map(|(name, values)| Entry {
                    name,
                    cells: vec![Cell::Fields {
                        values,
                        table_labels: false,
                    }],
                })
                .collect();
            let sections = [Section {
                title: "Subjects".into(),
                columns: vec!["Subject".into(), "Statements".into()],
                entries,
                id: None,
                entry_ids: Vec::new(),
            }];
            Ok(render_tree(
                &view.render_config(source),
                &overview,
                &sections,
            ))
        }
    }
}

fn term_text(term: Term, ids: &mut HashMap<String, usize>) -> String {
    match term {
        Term::NamedNode(node) => node.into_string(),
        Term::BlankNode(node) => blank(node.as_str(), ids),
        Term::Literal(literal) => literal.to_string(),
    }
}

struct ByteCounter(usize);

impl fmt::Write for ByteCounter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 += s.len();
        Ok(())
    }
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
        let mut counter = ByteCounter(0);
        let _ = write!(counter, "{triple}");
        expanded += counter.0;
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
    alt_names: Vec<(String, String)>,
    definitions: Vec<(String, String)>,
    notations: BTreeSet<String>,
    broader: BTreeSet<String>,
    narrower: BTreeSet<String>,
    related: BTreeSet<String>,
    schemes: BTreeSet<String>,
    top_concept: bool,
}

fn resource_id(
    term: Term,
    ids: &mut HashMap<String, usize>,
    literal_error: &str,
) -> Result<String, String> {
    match term {
        Term::NamedNode(node) => Ok(node.into_string()),
        Term::BlankNode(node) => Ok(blank(node.as_str(), ids)),
        Term::Literal(_) => Err(literal_error.into()),
    }
}

fn concepts(
    triples: Vec<Triple>,
    source: &str,
    language: &str,
    ids: &mut HashMap<String, usize>,
    attrs: &str,
) -> Result<String, String> {
    let view = RdfViewConfig::parse(attrs, language, "SKOS concepts")?;
    let mut concepts = BTreeMap::<String, Concept>::new();
    let mut explicit_concepts = BTreeSet::<String>::new();
    let mut concept_schemes = BTreeSet::<String>::new();
    let mut scheme_names = BTreeMap::<String, Vec<(String, String)>>::new();

    for triple in triples {
        let Some(predicate) = triple.predicate.as_str().strip_prefix(SKOS) else {
            if triple.predicate.as_str() == rdf::TYPE.as_str()
                && let Term::NamedNode(node) = &triple.object
            {
                if node.as_str() == SKOS_CONCEPT {
                    let id = subject(&triple.subject, ids);
                    explicit_concepts.insert(id.clone());
                    concepts.entry(id).or_default();
                } else if node.as_str() == SKOS_CONCEPT_SCHEME {
                    concept_schemes.insert(subject(&triple.subject, ids));
                }
            }
            continue;
        };
        let id = subject(&triple.subject, ids);
        match (predicate, triple.object) {
            ("prefLabel" | "altLabel" | "definition", Term::Literal(value)) => {
                let concept = concepts.entry(id).or_default();
                let dest = match predicate {
                    "prefLabel" => &mut concept.names,
                    "altLabel" => &mut concept.alt_names,
                    _ => &mut concept.definitions,
                };
                dest.push((
                    value.language().unwrap_or_default().to_owned(),
                    value.value().to_owned(),
                ));
            }
            ("notation", Term::Literal(value)) => {
                concepts
                    .entry(id)
                    .or_default()
                    .notations
                    .insert(value.value().to_owned());
            }
            ("broader" | "narrower", object) => {
                let other = resource_id(
                    object,
                    ids,
                    "SKOS broader and narrower need a concept, not a literal",
                )?;
                let (child, parent) = if predicate == "broader" {
                    (id, other)
                } else {
                    (other, id)
                };
                concepts.entry(parent.clone()).or_default();
                concepts.entry(child).or_default().broader.insert(parent);
            }
            ("related", object) => {
                let other =
                    resource_id(object, ids, "SKOS related needs a concept, not a literal")?;
                if id == other {
                    concepts.entry(id).or_default();
                } else {
                    concepts
                        .entry(id.clone())
                        .or_default()
                        .related
                        .insert(other.clone());
                    concepts.entry(other).or_default().related.insert(id);
                }
            }
            ("inScheme" | "topConceptOf", object) => {
                let scheme = resource_id(
                    object,
                    ids,
                    "SKOS scheme relations need a resource, not a literal",
                )?;
                concept_schemes.insert(scheme.clone());
                let concept = concepts.entry(id).or_default();
                concept.schemes.insert(scheme);
                if predicate == "topConceptOf" {
                    concept.top_concept = true;
                }
            }
            ("hasTopConcept", object) => {
                let target = resource_id(
                    object,
                    ids,
                    "SKOS scheme relations need a resource, not a literal",
                )?;
                concept_schemes.insert(id.clone());
                let concept = concepts.entry(target).or_default();
                concept.schemes.insert(id);
                concept.top_concept = true;
            }
            _ => {}
        }
    }

    for scheme_id in &concept_schemes {
        if !explicit_concepts.contains(scheme_id) {
            if let Some(removed) = concepts.remove(scheme_id)
                && !removed.names.is_empty()
            {
                scheme_names.insert(scheme_id.clone(), removed.names);
            }
        } else if let Some(concept) = concepts.get(scheme_id)
            && !concept.names.is_empty()
        {
            scheme_names.insert(scheme_id.clone(), concept.names.clone());
        }
    }

    if concepts.is_empty() {
        return Err("no SKOS concepts found".into());
    }

    if view.layout == Layout::Tree {
        let broader_edges: Vec<(String, String)> = concepts
            .iter()
            .flat_map(|(child, concept)| {
                concept
                    .broader
                    .iter()
                    .map(|parent| (child.clone(), parent.clone()))
            })
            .collect();
        for (child, parent) in broader_edges {
            if let Some(parent_concept) = concepts.get_mut(&parent) {
                parent_concept.narrower.insert(child);
            }
        }
    }

    let lang = attribute(attrs, "lang").unwrap_or_else(|| "ja".into());

    if view.layout == Layout::Source {
        return Ok(render_source_only(&view.render_config(source)));
    }

    let pref_labels: HashMap<&str, &str> = concepts
        .iter()
        .map(|(id, concept)| {
            (
                id.as_str(),
                choose(&concept.names, &lang).unwrap_or(id.as_str()),
            )
        })
        .collect();
    let scheme_labels: HashMap<&str, &str> = scheme_names
        .iter()
        .map(|(id, names)| (id.as_str(), choose(names, &lang).unwrap_or(id.as_str())))
        .collect();
    let mut ordered_ids: Vec<(&str, &String)> = concepts
        .keys()
        .map(|id| (lookup_label(&pref_labels, id.as_str()), id))
        .collect();
    ordered_ids.sort();

    match view.layout {
        Layout::Source => unreachable!(),
        Layout::Table => {
            let mut has_alt = false;
            let mut has_notation = false;
            let mut has_related = false;
            let mut has_schemes = false;
            for c in concepts.values() {
                has_alt |= !c.alt_names.is_empty();
                has_notation |= !c.notations.is_empty();
                has_related |= !c.related.is_empty();
                has_schemes |= !c.schemes.is_empty();
                if has_alt && has_notation && has_related && has_schemes {
                    break;
                }
            }

            let mut headers = vec!["Concept", "Identifier", "Broader concepts", "Definition"];
            if has_alt {
                headers.push("Alternative labels");
            }
            if has_notation {
                headers.push("Notation");
            }
            if has_related {
                headers.push("Related concepts");
            }
            if has_schemes {
                headers.push("Scheme");
            }

            let rows = ordered_ids.iter().map(|&(pref, id)| {
                let concept = &concepts[id];
                let broader = join_labels(&concept.broader, &pref_labels);
                let definition = choose(&concept.definitions, &lang)
                    .unwrap_or_default()
                    .to_owned();
                let mut row = vec![pref.to_owned(), id.clone(), broader, definition];
                if has_alt {
                    row.push(choose_all_joined(&concept.alt_names, &lang));
                }
                if has_notation {
                    row.push(join_set(&concept.notations));
                }
                if has_related {
                    row.push(join_labels(&concept.related, &pref_labels));
                }
                if has_schemes {
                    row.push(join_labels(&concept.schemes, &scheme_labels));
                }
                row
            });
            Ok(view.finish_table(table(&view.title, &headers, rows), source))
        }
        Layout::Tree => {
            let count = ordered_ids.len().to_string();
            let schemes_summary = join_labels(&concept_schemes, &scheme_labels);
            let overview = [
                ("Language", lang.as_str()),
                ("Concepts", count.as_str()),
                ("Schemes", schemes_summary.as_str()),
            ];
            let entries = ordered_ids
                .into_iter()
                .map(|(pref, id)| {
                    let concept = &concepts[id];
                    let notations = join_set(&concept.notations);
                    let name = if notations.is_empty() {
                        pref.to_owned()
                    } else {
                        format!("{pref} ({notations})")
                    };
                    let alt_labels = choose_all_joined(&concept.alt_names, &lang);
                    let broader = join_labels(&concept.broader, &pref_labels);
                    let narrower = join_labels(&concept.narrower, &pref_labels);
                    let related = join_labels(&concept.related, &pref_labels);
                    let schemes = join_labels(&concept.schemes, &scheme_labels);
                    let top_concept = if concept.top_concept { "yes" } else { "" };
                    let definition = choose(&concept.definitions, &lang)
                        .unwrap_or_default()
                        .to_owned();
                    Entry {
                        name,
                        cells: vec![
                            Cell::Text(id.clone()),
                            Cell::Text(alt_labels),
                            Cell::Text(notations),
                            Cell::Text(broader),
                            Cell::Text(narrower),
                            Cell::Text(related),
                            Cell::Text(schemes),
                            Cell::Text(top_concept.into()),
                            Cell::Text(definition),
                        ],
                    }
                })
                .collect();
            let sections = [Section {
                title: "Concepts".into(),
                columns: vec![
                    "Concept".into(),
                    "Identifier".into(),
                    "Alternative labels".into(),
                    "Notation".into(),
                    "Broader concepts".into(),
                    "Narrower concepts".into(),
                    "Related concepts".into(),
                    "Scheme".into(),
                    "Top concept".into(),
                    "Definition".into(),
                ],
                entries,
                id: None,
                entry_ids: Vec::new(),
            }];
            Ok(render_tree(
                &view.render_config(source),
                &overview,
                &sections,
            ))
        }
    }
}

pub(super) fn append_comma_joined<T>(
    out: &mut String,
    items: impl IntoIterator<Item = T>,
    mut write_item: impl FnMut(&mut String, T),
) {
    for (idx, item) in items.into_iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        write_item(out, item);
    }
}

pub(super) fn join_comma_with<T>(
    items: impl IntoIterator<Item = T>,
    write_item: impl FnMut(&mut String, T),
) -> String {
    let mut out = String::new();
    append_comma_joined(&mut out, items, write_item);
    out
}

fn join_set(values: &BTreeSet<String>) -> String {
    join_comma_with(values, |out, value| out.push_str(value))
}

fn lookup_label<'a>(labels: &HashMap<&str, &'a str>, id: &'a str) -> &'a str {
    labels.get(id).copied().unwrap_or(id)
}

fn join_labels(ids: &BTreeSet<String>, labels: &HashMap<&str, &str>) -> String {
    join_comma_with(ids, |out, id| out.push_str(lookup_label(labels, id)))
}

fn lang_rank(tag: &str, lang: &str) -> u8 {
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
}

pub(super) fn pick_localized<'a>(
    items: impl IntoIterator<Item = (&'a str, &'a str)>,
    lang: &str,
) -> Option<&'a str> {
    let mut best: Option<(u8, &'a str)> = None;
    for (tag, text) in items {
        let rank = lang_rank(tag, lang);
        if best.is_none_or(|(best_rank, _)| rank < best_rank) {
            best = Some((rank, text));
            if rank == 0 {
                break;
            }
        }
    }
    best.map(|(_, text)| text)
}

fn choose<'a>(texts: &'a [(String, String)], lang: &str) -> Option<&'a str> {
    pick_localized(
        texts
            .iter()
            .map(|(tag, text)| (tag.as_str(), text.as_str())),
        lang,
    )
}

fn choose_all_joined(texts: &[(String, String)], lang: &str) -> String {
    let mut best_rank = u8::MAX;
    let mut seen = HashSet::new();
    let mut out = String::new();
    for (tag, text) in texts {
        let rank = lang_rank(tag, lang);
        if rank < best_rank {
            best_rank = rank;
            seen.clear();
            out.clear();
            seen.insert(text.as_str());
            out.push_str(text);
        } else if rank == best_rank && seen.insert(text.as_str()) {
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(text);
        }
    }
    out
}

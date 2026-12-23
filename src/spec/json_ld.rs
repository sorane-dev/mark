// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write as _,
};

use serde_json::Value;

use crate::disclosure::{Cell, Entry, Layout, Section};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, entries,
    findings_section, findings_summary_count, is_unsafe_uri_scheme, items, lang_map_text,
    nonempty_attr, push_finding, push_section, repr, text_entry, value_with_lang,
};

const MAX_CONTEXT_DEPTH: usize = 8;
const MAX_CONTEXT_TERMS: usize = 512;
const MAX_NODE_DEPTH: usize = 16;

const WELL_KNOWN_PREFIXES: &[&str] = &[
    "akn", "adms", "csvw", "dc", "dcat", "dcterms", "eli", "foaf", "geo", "org", "owl", "prov",
    "rdf", "rdfs", "schema", "sh", "skos", "spdx", "vc", "void", "xsd",
];

const KNOWN_URI_SCHEMES: &[&str] = &[
    "did", "doi", "file", "ftp", "geo", "http", "https", "isbn", "mailto", "tel", "urn",
];

#[derive(Default)]
struct ContextInfo {
    terms: BTreeMap<String, String>,
    declared: HashSet<String>,
    remote_urls: Vec<String>,
    vocab: String,
    base: String,
    language: String,
}

struct JsonLdNode {
    id: String,
    types: Vec<String>,
    label: String,
    props: Vec<(String, String)>,
}

struct JsonLdStmt {
    subject: String,
    predicate: String,
    object: String,
}

struct ParsedJsonLd {
    title: String,
    context: ContextInfo,
    nodes: Vec<JsonLdNode>,
    statements: Vec<JsonLdStmt>,
    findings: Vec<AuditFinding>,
}

struct ExtractState<'a> {
    ctx: &'a ContextInfo,
    nodes: Vec<JsonLdNode>,
    statements: Vec<JsonLdStmt>,
    findings: Vec<AuditFinding>,
    bnode_counter: usize,
    dup_prefixes: HashSet<String>,
    dup_unsafe: HashSet<String>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (root, src_lang) = value_with_lang(source)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let type_filter = attribute(attrs, "type").map(|s| s.trim().to_ascii_lowercase());
    let id_filter = attribute(attrs, "id").map(|s| s.trim().to_ascii_lowercase());

    let parsed = parse_json_ld(
        &root,
        type_filter.as_deref().filter(|s| !s.is_empty()),
        id_filter.as_deref().filter(|s| !s.is_empty()),
        nonempty_attr(attrs, "title").as_deref(),
    )?;

    let view = spec_layout.view(&parsed.title, source, src_lang, "json-ld");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let node_count = parsed.nodes.len().to_string();
    let stmt_count = parsed.statements.len().to_string();
    let findings_count = findings_summary_count(parsed.findings.len());

    let overview = [
        ("Nodes", node_count.as_str()),
        ("Statements", stmt_count.as_str()),
        ("Vocabulary", parsed.context.vocab.as_str()),
        ("Base", parsed.context.base.as_str()),
        ("Language", parsed.context.language.as_str()),
        ("Audit Findings", findings_count.as_str()),
    ];

    let mut sections = Vec::new();
    let mut ctx_entries = Vec::new();
    for url in &parsed.context.remote_urls {
        ctx_entries.push(text_entry(
            "@context",
            ["Remote context".into(), url.clone()],
        ));
    }
    if !parsed.context.vocab.is_empty() {
        ctx_entries.push(text_entry(
            "@vocab",
            ["Default vocabulary".into(), parsed.context.vocab.clone()],
        ));
    }
    if !parsed.context.base.is_empty() {
        ctx_entries.push(text_entry(
            "@base",
            ["Base IRI".into(), parsed.context.base.clone()],
        ));
    }
    if !parsed.context.language.is_empty() {
        ctx_entries.push(text_entry(
            "@language",
            ["Default language".into(), parsed.context.language.clone()],
        ));
    }
    for (term, target) in &parsed.context.terms {
        ctx_entries.push(text_entry(term, ["Term mapping".into(), target.clone()]));
    }
    push_section(
        &mut sections,
        "Context",
        &["Term / Directive", "Kind", "Target / Value"],
        ctx_entries,
    );

    let entity_entries: Vec<_> = parsed
        .nodes
        .iter()
        .map(|node| {
            let title = if node.label.is_empty() || node.label == node.id {
                node.id.clone()
            } else {
                format!("{} ({})", node.id, node.label)
            };
            let types = node.types.join(", ");
            Entry {
                name: title,
                cells: vec![
                    Cell::Text(types),
                    Cell::Fields {
                        values: node.props.clone(),
                        table_labels: false,
                    },
                ],
            }
        })
        .collect();
    let node_row_ids: Vec<Option<String>> = parsed
        .nodes
        .iter()
        .map(|node| {
            let id = node.id.trim();
            (!id.is_empty())
                .then(|| crate::analysis::spec_extract::entity_anchor_id("json-ld-node", id))
        })
        .collect();
    push_section(
        &mut sections,
        "Entities",
        &["Node ID", "@type", "Properties"],
        entity_entries,
    );

    let stmt_entries: Vec<_> = parsed
        .statements
        .iter()
        .map(|stmt| text_entry(&stmt.subject, [stmt.predicate.clone(), stmt.object.clone()]))
        .collect();
    push_section(
        &mut sections,
        "Statements",
        &["Subject", "Predicate", "Object"],
        stmt_entries,
    );

    for sec in &mut sections {
        if sec.title == "Entities" {
            *sec = std::mem::replace(sec, Section::new("", &[], Vec::new()))
                .with_entry_ids(node_row_ids.clone());
        }
    }

    if let Some(sec) = findings_section("Audit Findings", "Target", &parsed.findings) {
        sections.push(sec);
    }

    Ok(view.render(&overview, &sections))
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let parsed = parse_json_ld(&root, None, None, None).ok()?;
    let mut out = format!(
        "[JSON-LD] {} (nodes: {}, statements: {})",
        parsed.title,
        parsed.nodes.len(),
        parsed.statements.len()
    );
    if !parsed.context.vocab.is_empty() {
        let _ = write!(out, "\nVocabulary: {}", parsed.context.vocab);
    }
    for node in parsed.nodes.iter().take(40) {
        let types = if node.types.is_empty() {
            "untyped".to_owned()
        } else {
            node.types.join(", ")
        };
        if node.label.is_empty() || node.label == node.id {
            let _ = write!(out, "\n・ {} [{types}]", node.id);
        } else {
            let _ = write!(out, "\n・ {} ({}) [{types}]", node.label, node.id);
        }
    }
    if !parsed.findings.is_empty() {
        let _ = write!(out, "\nFindings: {}", parsed.findings.len());
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let (root, _) = match value_with_lang(source) {
        Ok(v) => v,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let parsed = match parse_json_ld(&root, None, None, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let entities = parsed
        .nodes
        .iter()
        .map(|node| crate::analysis::spec_extract::ExtractedEntity {
            kind: "json-ld-node".into(),
            id: node.id.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "json-ld-node",
                &node.id,
            )),
            label: (!node.label.trim().is_empty()).then(|| node.label.clone()),
            references: Vec::new(),
        })
        .collect();
    let findings = super::findings_to_extract(&parsed.findings);
    let data = serde_json::json!({
        "title": parsed.title,
        "vocab": parsed.context.vocab,
        "base": parsed.context.base,
        "language": parsed.context.language,
        "nodes": parsed.nodes.iter().map(|n| serde_json::json!({
            "id": n.id,
            "types": n.types,
            "label": n.label,
            "properties": n.props.iter().map(|(k, v)| serde_json::json!([k, v])).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "statements_count": parsed.statements.len(),
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_json_ld(
    root: &Value,
    type_filter: Option<&str>,
    id_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedJsonLd, String> {
    if !looks_like_json_ld(root) {
        return Err(
            "expected a JSON-LD document with '@context', '@graph', '@id', or '@type'".into(),
        );
    }

    let mut ctx = ContextInfo::default();
    let mut findings = Vec::new();
    let mut has_any_context = false;

    match root {
        Value::Object(map) => {
            if let Some(ctx_val) = map.get("@context") {
                has_any_context = true;
                collect_context(ctx_val, 0, &mut ctx, &mut findings)?;
            }
        }
        Value::Array(arr) => {
            for item in arr {
                if let Some(ctx_val) = item.get("@context") {
                    has_any_context = true;
                    collect_context(ctx_val, 0, &mut ctx, &mut findings)?;
                }
            }
        }
        _ => {}
    }

    if !has_any_context {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing @context",
            "@context",
            "Document omits a JSON-LD @context declaration",
        );
    }

    let mut state = ExtractState {
        ctx: &ctx,
        nodes: Vec::new(),
        statements: Vec::new(),
        findings,
        bnode_counter: 0,
        dup_prefixes: HashSet::new(),
        dup_unsafe: HashSet::new(),
    };

    match root {
        Value::Array(arr) => {
            for item in arr {
                if item.is_object() {
                    extract_node(item, true, 0, &mut state)?;
                }
            }
        }
        Value::Object(map) => {
            if let Some(graph) = map.get("@graph") {
                match graph {
                    Value::Array(arr) => {
                        if arr.is_empty() {
                            push_finding(
                                &mut state.findings,
                                Severity::Medium,
                                "Empty @graph",
                                "@graph",
                                "@graph array contains zero entities",
                            );
                        }
                        for item in arr {
                            if item.is_object() {
                                extract_node(item, true, 0, &mut state)?;
                            }
                        }
                    }
                    Value::Object(_) => {
                        extract_node(graph, true, 0, &mut state)?;
                    }
                    _ => return Err("@graph must be a JSON-LD object or array".into()),
                }
            }
            let has_top_entity_keys = map
                .keys()
                .any(|k| !matches!(k.as_str(), "@context" | "@graph"));
            if has_top_entity_keys || !map.contains_key("@graph") {
                extract_node(root, true, 0, &mut state)?;
            }
        }
        _ => unreachable!(),
    }

    if type_filter.is_some() || id_filter.is_some() {
        state.nodes.retain(|node| {
            let type_ok = type_filter.is_none_or(|want| {
                node.types
                    .iter()
                    .any(|t| t.to_ascii_lowercase().contains(want))
            });
            let id_ok = id_filter.is_none_or(|want| {
                node.id.to_ascii_lowercase().contains(want)
                    || node.label.to_ascii_lowercase().contains(want)
            });
            type_ok && id_ok
        });
        let matched_ids: HashSet<String> = state.nodes.iter().map(|n| n.id.clone()).collect();
        state
            .statements
            .retain(|stmt| matched_ids.contains(&stmt.subject));
    }

    let auto_title = state
        .nodes
        .iter()
        .find_map(|n| (!n.label.is_empty()).then(|| n.label.clone()))
        .or_else(|| state.nodes.first().map(|n| format!("JSON-LD: {}", n.id)))
        .unwrap_or_else(|| "JSON-LD Document".into());
    let title = title_override
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .unwrap_or(auto_title);

    let (nodes, statements, findings) = (state.nodes, state.statements, state.findings);
    Ok(ParsedJsonLd {
        title,
        context: ctx,
        nodes,
        statements,
        findings,
    })
}

fn looks_like_json_ld(root: &Value) -> bool {
    let has_kw = |val: &Value| {
        val.as_object().is_some_and(|m| {
            [
                "@context",
                "@graph",
                "@id",
                "@type",
                "@reverse",
                "@included",
            ]
            .iter()
            .any(|k| m.contains_key(*k))
        })
    };
    match root {
        Value::Object(_) => has_kw(root),
        Value::Array(arr) => !arr.is_empty() && arr.iter().any(has_kw),
        _ => false,
    }
}

fn collect_context(
    val: &Value,
    depth: usize,
    ctx: &mut ContextInfo,
    findings: &mut Vec<AuditFinding>,
) -> Result<(), String> {
    if depth >= MAX_CONTEXT_DEPTH {
        return Err("JSON-LD @context nesting exceeds 8 levels".into());
    }
    match val {
        Value::Null => {}
        Value::String(url) => {
            let trimmed = url.trim();
            if is_unsafe_uri_scheme(trimmed) {
                push_finding(
                    findings,
                    Severity::High,
                    "Unsafe URI",
                    "@context",
                    format!("Disallowed URI scheme in @context '{trimmed}'"),
                );
            } else if !trimmed.is_empty() {
                ctx.remote_urls.push(trimmed.to_owned());
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_context(item, depth + 1, ctx, findings)?;
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                match k.as_str() {
                    "@vocab" => {
                        if let Some(s) = v.as_str() {
                            if is_unsafe_uri_scheme(s) {
                                push_finding(
                                    findings,
                                    Severity::High,
                                    "Unsafe URI",
                                    "@context.@vocab",
                                    "Disallowed URI scheme in @vocab",
                                );
                            }
                            ctx.vocab = s.trim().to_owned();
                        }
                    }
                    "@base" => {
                        if let Some(s) = v.as_str() {
                            if is_unsafe_uri_scheme(s) {
                                push_finding(
                                    findings,
                                    Severity::High,
                                    "Unsafe URI",
                                    "@context.@base",
                                    "Disallowed URI scheme in @base",
                                );
                            }
                            ctx.base = s.trim().to_owned();
                        }
                    }
                    "@language" => {
                        if let Some(s) = v.as_str() {
                            ctx.language = s.trim().to_owned();
                        }
                    }
                    "@version" | "@import" | "@propagate" | "@protected" => {}
                    key if !key.starts_with('@') => {
                        if ctx.terms.len() >= MAX_CONTEXT_TERMS {
                            return Err(format!(
                                "JSON-LD @context exceeds {MAX_CONTEXT_TERMS} term mappings"
                            ));
                        }
                        let target = match v {
                            Value::String(iri) => {
                                let iri = iri.trim();
                                if is_unsafe_uri_scheme(iri) {
                                    push_finding(
                                        findings,
                                        Severity::High,
                                        "Unsafe URI",
                                        format!("@context.{key}"),
                                        format!("Disallowed URI scheme for term '{key}'"),
                                    );
                                }
                                iri.to_owned()
                            }
                            Value::Object(def) => {
                                let mut parts = Vec::new();
                                if let Some(id) = def.get("@id").and_then(Value::as_str) {
                                    if is_unsafe_uri_scheme(id) {
                                        push_finding(
                                            findings,
                                            Severity::High,
                                            "Unsafe URI",
                                            format!("@context.{key}.@id"),
                                            format!("Disallowed URI scheme for term '{key}'"),
                                        );
                                    }
                                    parts.push(id.trim().to_owned());
                                }
                                if let Some(ty) = def.get("@type").and_then(Value::as_str) {
                                    parts.push(format!("@type={}", ty.trim()));
                                }
                                if let Some(cont) = def.get("@container").and_then(Value::as_str) {
                                    parts.push(format!("@container={}", cont.trim()));
                                }
                                if parts.is_empty() {
                                    repr(v)
                                } else {
                                    parts.join(" ")
                                }
                            }
                            _ => repr(v),
                        };
                        ctx.declared.insert(key.to_owned());
                        ctx.terms.insert(key.to_owned(), target);
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn extract_node(
    val: &Value,
    top_level: bool,
    depth: usize,
    state: &mut ExtractState<'_>,
) -> Result<String, String> {
    if depth >= MAX_NODE_DEPTH {
        return Err("JSON-LD object nesting exceeds 16 levels".into());
    }
    let Some(obj) = val.as_object() else {
        return Ok(lang_map_text(val));
    };

    if state.nodes.len() >= MAX_SPEC_ROWS {
        return Err(format!("JSON-LD document exceeds {MAX_SPEC_ROWS} entities"));
    }

    let id = match obj.get("@id").and_then(Value::as_str).map(str::trim) {
        Some(raw) if !raw.is_empty() => {
            check_iri_token(raw, "@id", state);
            raw.to_owned()
        }
        _ => {
            state.bnode_counter += 1;
            format!("_:b{}", state.bnode_counter)
        }
    };

    let types = extract_types(obj.get("@type"), &id, state);
    if top_level && types.is_empty() {
        let has_data = obj
            .keys()
            .any(|k| !matches!(k.as_str(), "@context" | "@graph"));
        if has_data {
            push_finding(
                &mut state.findings,
                Severity::Info,
                "Untyped node",
                &id,
                format!("Entity '{id}' omits @type"),
            );
        }
    }

    let label = extract_node_label(obj);
    let node_idx = state.nodes.len();
    state.nodes.push(JsonLdNode {
        id: id.clone(),
        types: types.clone(),
        label,
        props: Vec::new(),
    });

    for t in &types {
        push_statement(state, &id, "rdf:type", t)?;
    }

    let mut props = Vec::new();
    for (pred, v) in entries(val) {
        match pred {
            "@context" | "@id" | "@type" | "@graph" => continue,
            "@reverse" => {
                for (rev_pred, rev_target) in entries(v) {
                    check_iri_token(rev_pred, &format!("{id} @reverse"), state);
                    let rev_vals = value_array_or_single(rev_target);
                    let mut display_vals = Vec::new();
                    for item in rev_vals {
                        let subj_id = render_property_object(item, depth + 1, state)?;
                        if !subj_id.is_empty() {
                            push_statement(state, &subj_id, rev_pred, &id)?;
                            display_vals.push(subj_id);
                        }
                    }
                    if !display_vals.is_empty() {
                        props.push((format!("<- {rev_pred}"), display_vals.join(", ")));
                    }
                }
                continue;
            }
            _ => {}
        }

        check_iri_token(pred, &id, state);
        let obj_items = unwrap_container_items(v);
        let mut formatted_vals = Vec::new();
        for item in obj_items {
            let obj_str = render_property_object(item, depth + 1, state)?;
            if !obj_str.is_empty() {
                push_statement(state, &id, pred, &obj_str)?;
                formatted_vals.push(obj_str);
            }
        }
        if !formatted_vals.is_empty() {
            props.push((pred.to_owned(), formatted_vals.join(", ")));
        }
    }

    state.nodes[node_idx].props = props;
    Ok(id)
}

fn render_property_object(
    val: &Value,
    depth: usize,
    state: &mut ExtractState<'_>,
) -> Result<String, String> {
    match val {
        Value::Null => Ok(String::new()),
        Value::Object(map) => {
            if map.contains_key("@value") {
                return Ok(lang_map_text(val));
            }
            if let Some(list) = map.get("@list").or_else(|| map.get("@set")) {
                let mut elems = Vec::new();
                for item in items(list) {
                    let s = render_property_object(item, depth + 1, state)?;
                    if !s.is_empty() {
                        elems.push(s);
                    }
                }
                return Ok(elems.join(", "));
            }
            let is_ref_only = map.len() == 1 && map.contains_key("@id");
            if is_ref_only {
                let target = map["@id"].as_str().map(str::trim).unwrap_or("");
                if !target.is_empty() {
                    check_iri_token(target, "@id", state);
                }
                return Ok(target.to_owned());
            }
            let looks_like_lang_map = map.values().all(|v| v.is_string() || v.is_array())
                && !map.keys().any(|k| k.starts_with('@'))
                && map.keys().all(|k| k.len() <= 12 && !k.contains(':'));
            if looks_like_lang_map && !map.is_empty() {
                return Ok(lang_map_text(val));
            }
            extract_node(val, false, depth, state)
        }
        _ => Ok(repr(val)),
    }
}

fn unwrap_container_items(val: &Value) -> Vec<&Value> {
    if let Some(arr) = val.as_array() {
        arr.iter().collect()
    } else if let Some(obj) = val.as_object()
        && let Some(inner) = obj.get("@list").or_else(|| obj.get("@set"))
        && let Some(arr) = inner.as_array()
    {
        arr.iter().collect()
    } else {
        vec![val]
    }
}

fn value_array_or_single(val: &Value) -> Vec<&Value> {
    if let Some(arr) = val.as_array() {
        arr.iter().collect()
    } else {
        vec![val]
    }
}

fn push_statement(
    state: &mut ExtractState<'_>,
    subject: &str,
    predicate: &str,
    object: &str,
) -> Result<(), String> {
    if state.statements.len() >= MAX_SPEC_ROWS {
        return Err(format!(
            "JSON-LD document exceeds {MAX_SPEC_ROWS} statements"
        ));
    }
    state.statements.push(JsonLdStmt {
        subject: subject.to_owned(),
        predicate: predicate.to_owned(),
        object: object.to_owned(),
    });
    Ok(())
}

fn extract_types(val: Option<&Value>, subject: &str, state: &mut ExtractState<'_>) -> Vec<String> {
    let Some(val) = val else {
        return Vec::new();
    };
    let raw: Vec<&str> = match val {
        Value::String(s) => vec![s.trim()],
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .collect(),
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for t in raw {
        if !t.is_empty() {
            check_iri_token(t, subject, state);
            out.push(t.to_owned());
        }
    }
    out
}

fn extract_node_label(obj: &serde_json::Map<String, Value>) -> String {
    for key in [
        "name",
        "title",
        "dcterms:title",
        "dc:title",
        "skos:prefLabel",
        "rdfs:label",
        "schema:name",
        "headline",
    ] {
        if let Some(v) = obj.get(key) {
            let text = lang_map_text(v);
            if !text.is_empty() {
                return text;
            }
        }
    }
    String::new()
}

fn check_iri_token(token: &str, subject: &str, state: &mut ExtractState<'_>) {
    let trimmed = token.trim();
    if trimmed.is_empty() || trimmed.starts_with('@') || trimmed.starts_with("_:") {
        return;
    }
    if is_unsafe_uri_scheme(trimmed) {
        if state.dup_unsafe.insert(format!("{subject}:{trimmed}")) {
            push_finding(
                &mut state.findings,
                Severity::High,
                "Unsafe URI",
                subject,
                format!("Disallowed URI scheme in '{trimmed}'"),
            );
        }
        return;
    }
    if trimmed.contains("://") || !trimmed.contains(':') {
        return;
    }
    let Some((prefix, local)) = trimmed.split_once(':') else {
        return;
    };
    if prefix.is_empty() || local.is_empty() || prefix.contains(char::is_whitespace) {
        return;
    }
    let lower_prefix = prefix.to_ascii_lowercase();
    if KNOWN_URI_SCHEMES.contains(&lower_prefix.as_str())
        || WELL_KNOWN_PREFIXES.contains(&lower_prefix.as_str())
        || state.ctx.declared.contains(prefix)
    {
        return;
    }
    if state.dup_prefixes.insert(prefix.to_owned()) {
        push_finding(
            &mut state.findings,
            Severity::Medium,
            "Undefined prefix",
            trimmed,
            format!("Compact IRI prefix '{prefix}' is not defined in @context"),
        );
    }
}

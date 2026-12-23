// SPDX-License-Identifier: MIT OR Apache-2.0

//! Core-only Schema.org and custom JSON-LD script generation for standalone HTML5 output.
//!
//! Intentionally depends only on unconditionally compiled core modules so native builds,
//! monolithic Wasm, and split `core.wasm` produce identical `<head>` metadata.

use std::fmt::Write as _;

use serde_json::{Map, Value, json};

use crate::{
    Fence, Heading, Metadata,
    analysis::policy::parse_policy_fence,
    fence::{parse_xml, resolve_spec_fence},
    metadata::parse_json_or_yaml_value,
};

const MAX_JSON_LD_PARTS: usize = 64;
const MAX_JSON_LD_TERMS: usize = 128;

pub(crate) fn build_standalone_json_ld_scripts(
    title: &str,
    lang: &str,
    metadata: Option<&Metadata>,
    headings: &[Heading],
    fences: &[Fence],
    has_explicit_title: bool,
) -> String {
    let has_doc_signal =
        metadata.is_some() || !headings.is_empty() || !fences.is_empty() || has_explicit_title;
    if !has_doc_signal {
        return String::new();
    }

    let mut graph = Vec::new();
    let mut law_fences = Vec::new();
    let mut policy_items = Vec::new();
    let mut glossary_terms = Vec::new();
    let mut raw_json_ld_scripts = Vec::new();

    for fence in fences {
        let Some((resolved, _)) = resolve_spec_fence(&fence.info) else {
            continue;
        };
        match resolved.canonical {
            "egov-law" | "law-provision" | "akoma-ntoso" => {
                if law_fences.len() < 8 {
                    law_fences.push(fence.source.as_str());
                }
            }
            "policy" | "policy-list" => {
                if policy_items.len() < MAX_JSON_LD_PARTS
                    && let Ok(items) = parse_policy_fence(&fence.source)
                {
                    policy_items.extend(items);
                }
            }
            "terms" => {
                if glossary_terms.len() < MAX_JSON_LD_TERMS {
                    collect_terms_from_fence(&fence.source, &mut glossary_terms);
                }
            }
            "json-ld" => {
                if let Ok((val, _)) = parse_json_or_yaml_value(&fence.source, true)
                    && (val.is_object() || val.is_array())
                {
                    raw_json_ld_scripts.push(val);
                }
            }
            _ => {}
        }
    }

    let has_law_meta =
        metadata.is_some_and(|m| m.values.contains_key("law_num") || m.values.contains_key("eli"));
    let primary_type = metadata
        .and_then(|m| meta_str(m, &["schema_type"]))
        .unwrap_or_else(|| {
            if !law_fences.is_empty() || has_law_meta {
                "Legislation"
            } else if metadata.is_some() || !headings.is_empty() || !fences.is_empty() {
                "TechArticle"
            } else {
                "WebPage"
            }
        });

    let mut primary = Map::new();
    primary.insert("@type".into(), Value::String(primary_type.to_owned()));
    primary.insert("name".into(), Value::String(title.to_owned()));
    primary.insert("headline".into(), Value::String(title.to_owned()));
    primary.insert("inLanguage".into(), Value::String(lang.to_owned()));

    if let Some(meta) = metadata {
        if let Some(desc) = meta_str(meta, &["description", "summary"]) {
            primary.insert("description".into(), Value::String(desc.to_owned()));
        }
        if let Some(pub_date) =
            meta_str_or_display(meta, &["datePublished", "date_published", "date"])
        {
            primary.insert("datePublished".into(), Value::String(pub_date));
        }
        if let Some(mod_date) = meta_str_or_display(meta, &["dateModified", "date_modified"]) {
            primary.insert("dateModified".into(), Value::String(mod_date));
        }
        if let Some(author_val) = meta
            .values
            .get("author")
            .or_else(|| meta.values.get("authors"))
            && let Some(mapped) = map_author_value(author_val)
        {
            primary.insert("author".into(), mapped);
        }
        if let Some(org) = meta_str(meta, &["publisher", "organization"]) {
            primary.insert(
                "publisher".into(),
                json!({
                    "@type": "Organization",
                    "name": org,
                }),
            );
        }
        if let Some(lic) = meta_str(meta, &["license"]).filter(|s| is_safe_uri(s)) {
            primary.insert("license".into(), Value::String(lic.to_owned()));
        }
        if let Some(url) = meta_str(meta, &["url", "canonical"]).filter(|s| is_safe_uri(s)) {
            primary.insert("url".into(), Value::String(url.to_owned()));
        }
        if let Some(id) = meta_str(meta, &["identifier", "law_num", "eli"]) {
            let key = if primary_type == "Legislation" {
                "legislationIdentifier"
            } else {
                "identifier"
            };
            primary.insert(key.into(), Value::String(id.to_owned()));
        }
        if let Some(kw) = meta
            .values
            .get("keywords")
            .or_else(|| meta.values.get("tags"))
            && let Some(mapped) = map_keywords_value(kw)
        {
            primary.insert("keywords".into(), mapped);
        }
        if let Some(sec) = meta_str(meta, &["section", "category"]) {
            primary.insert("articleSection".into(), Value::String(sec.to_owned()));
        }
    }

    graph.push(Value::Object(primary));

    for law_src in law_fences {
        if let Some(node) = extract_lightweight_legislation(law_src, lang) {
            graph.push(node);
        }
    }

    for item in policy_items.into_iter().take(MAX_JSON_LD_PARTS) {
        let mut node = Map::new();
        node.insert("@type".into(), Value::String("GovernmentService".into()));
        node.insert("identifier".into(), Value::String(item.id));
        node.insert("name".into(), Value::String(item.title));
        if let Some(brief) = item
            .brief
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            node.insert("description".into(), Value::String(brief.to_owned()));
        }
        if let Some(cat) = item
            .category
            .as_deref()
            .or(item.pillar.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            node.insert("serviceType".into(), Value::String(cat.to_owned()));
        }
        if let Some(ministry) = item
            .lead_ministry
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            node.insert(
                "provider".into(),
                json!({ "@type": "GovernmentOrganization", "name": ministry }),
            );
        }
        if let Some(deadline) = item
            .deadline
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            node.insert(
                "temporalCoverage".into(),
                Value::String(deadline.to_owned()),
            );
        }
        graph.push(Value::Object(node));
    }

    if !glossary_terms.is_empty() {
        let terms_json: Vec<Value> = glossary_terms
            .into_iter()
            .take(MAX_JSON_LD_TERMS)
            .map(|(term, desc)| {
                let mut entry = Map::new();
                entry.insert("@type".into(), Value::String("DefinedTerm".into()));
                entry.insert("name".into(), Value::String(term));
                if let Some(d) = desc {
                    entry.insert("description".into(), Value::String(d));
                }
                Value::Object(entry)
            })
            .collect();
        graph.push(json!({
            "@type": "DefinedTermSet",
            "name": format!("{title} — Glossary"),
            "hasDefinedTerm": terms_json,
        }));
    }

    let doc_ld = json!({
        "@context": "https://schema.org",
        "@graph": graph,
    });

    let mut out = String::new();
    append_json_ld_script(&mut out, &doc_ld);
    for raw in raw_json_ld_scripts {
        append_json_ld_script(&mut out, &raw);
    }
    out
}

fn append_json_ld_script(out: &mut String, value: &Value) {
    let Ok(serialized) = serde_json::to_string(value) else {
        return;
    };
    out.push_str("<script type=\"application/ld+json\">\n");
    for ch in serialized.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    let _ = writeln!(out, "\n</script>");
}

fn meta_str<'a>(meta: &'a Metadata, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| {
        meta.values
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })
}

fn meta_str_or_display(meta: &Metadata, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        meta.values.get(*key).and_then(|val| match val {
            Value::String(s) => {
                let s = s.trim();
                (!s.is_empty()).then(|| s.to_owned())
            }
            Value::Number(_) => Some(val.to_string()),
            _ => None,
        })
    })
}

fn map_author_value(value: &Value) -> Option<Value> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| json!({ "@type": "Person", "name": trimmed }))
        }
        Value::Array(items) => {
            let list: Vec<Value> = items.iter().filter_map(map_author_value).collect();
            (!list.is_empty()).then_some(Value::Array(list))
        }
        Value::Object(map) => {
            let name = map
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let ty = map
                .get("type")
                .or_else(|| map.get("@type"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Person");
            let mut obj = Map::new();
            obj.insert("@type".into(), Value::String(ty.to_owned()));
            obj.insert("name".into(), Value::String(name.to_owned()));
            if let Some(url) = map
                .get("url")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && is_safe_uri(s))
            {
                obj.insert("url".into(), Value::String(url.to_owned()));
            }
            Some(Value::Object(obj))
        }
        _ => None,
    }
}

fn map_keywords_value(value: &Value) -> Option<Value> {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| Value::String(trimmed.to_owned()))
        }
        Value::Array(items) => {
            let list: Vec<Value> = items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| Value::String(s.to_owned()))
                .collect();
            (!list.is_empty()).then_some(Value::Array(list))
        }
        _ => None,
    }
}

fn is_safe_uri(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    let prefix: String = trimmed
        .chars()
        .take(24)
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect();
    let lower = prefix.to_ascii_lowercase();
    !lower.starts_with("javascript:")
        && !lower.starts_with("vbscript:")
        && !lower.starts_with("data:")
}

fn collect_terms_from_fence(source: &str, out: &mut Vec<(String, Option<String>)>) {
    let Ok((val, _)) = parse_json_or_yaml_value(source, true) else {
        return;
    };
    let rows: Vec<&Value> = match &val {
        Value::Array(arr) => arr.iter().collect(),
        Value::Object(map) => {
            if let Some(arr) = map
                .get("terms")
                .or_else(|| map.get("entries"))
                .or_else(|| map.get("items"))
                .and_then(Value::as_array)
            {
                arr.iter().collect()
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };
    for row in rows {
        if out.len() >= MAX_JSON_LD_TERMS {
            break;
        }
        let Some(obj) = row.as_object() else {
            continue;
        };
        let Some(name) = ["term", "name", "id", "title"]
            .iter()
            .find_map(|k| obj.get(*k).and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let desc = ["definition", "description", "summary", "meaning"]
            .iter()
            .find_map(|k| obj.get(*k).and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        out.push((name.to_owned(), desc));
    }
}

fn extract_lightweight_legislation(source: &str, lang: &str) -> Option<Value> {
    let trimmed = source.trim_start();
    let mut name: Option<String> = None;
    let mut identifier: Option<String> = None;
    let mut parts: Vec<Value> = Vec::new();

    if trimmed.starts_with('<') {
        let xml = parse_xml(source, 8_192).ok()?;
        let root = xml.root_element();
        for node in root.descendants().filter(|n| n.is_element()) {
            match node.tag_name().name() {
                "LawTitle" | "docTitle" if name.is_none() => {
                    let t: String = node.descendants().filter_map(|d| d.text()).collect();
                    let t = t.trim();
                    if !t.is_empty() {
                        name = Some(t.to_owned());
                    }
                }
                "LawNum" | "docNumber" if identifier.is_none() => {
                    let t: String = node.descendants().filter_map(|d| d.text()).collect();
                    let t = t.trim();
                    if !t.is_empty() {
                        identifier = Some(t.to_owned());
                    }
                }
                "Article" | "article" if parts.len() < MAX_JSON_LD_PARTS => {
                    let num = node
                        .attribute("Num")
                        .or_else(|| node.attribute("eId"))
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let art_title = node
                        .children()
                        .find(|c| {
                            c.is_element()
                                && matches!(
                                    c.tag_name().name(),
                                    "ArticleTitle" | "ArticleCaption" | "heading" | "num"
                                )
                        })
                        .map(|c| c.descendants().filter_map(|d| d.text()).collect::<String>())
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .or_else(|| num.map(|n| format!("Article {n}")));
                    if let Some(part_name) = art_title {
                        let mut p = json!({
                            "@type": "LegislationObject",
                            "name": part_name,
                        });
                        if let Some(n) = num {
                            p.as_object_mut().expect("object").insert(
                                "legislationIdentifier".into(),
                                Value::String(n.to_owned()),
                            );
                        }
                        parts.push(p);
                    }
                }
                _ => {}
            }
        }
    } else if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
        if let Some(obj) = val.as_object() {
            name = obj
                .get("title")
                .or_else(|| obj.get("law_title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            identifier = obj
                .get("law_num")
                .or_else(|| obj.get("number"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            if let Some(arr) = obj
                .get("articles")
                .or_else(|| obj.get("provisions"))
                .and_then(Value::as_array)
            {
                for item in arr.iter().take(MAX_JSON_LD_PARTS) {
                    if let Some(item_obj) = item.as_object() {
                        let title = item_obj
                            .get("title")
                            .or_else(|| item_obj.get("caption"))
                            .or_else(|| item_obj.get("num"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        if let Some(t) = title {
                            parts.push(json!({
                                "@type": "LegislationObject",
                                "name": t,
                            }));
                        }
                    }
                }
            }
        }
    } else {
        return None;
    }

    if name.is_none() && identifier.is_none() && parts.is_empty() {
        return None;
    }

    let mut leg = Map::new();
    leg.insert("@type".into(), Value::String("Legislation".into()));
    if let Some(n) = name {
        leg.insert("name".into(), Value::String(n));
    }
    if let Some(id) = identifier {
        leg.insert("legislationIdentifier".into(), Value::String(id));
    }
    leg.insert("inLanguage".into(), Value::String(lang.to_owned()));
    if !parts.is_empty() {
        leg.insert("hasPart".into(), Value::Array(parts));
    }
    Some(Value::Object(leg))
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashMap},
    ops::Range,
};

use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};
use serde_json::Value;

use crate::{
    Metadata, RenderOptions,
    analysis::policy::{parse_policy_fence, parse_policy_refs_entries},
    inline::{Span, TextRun},
    render::document_events,
};

use super::{ChunkFootnote, text::plain_text_from_events};

pub(super) struct FootnoteRefOccurrence {
    range: Range<usize>,
    key: String,
}

pub(super) fn collect_footnotes(
    body_text: &str,
    options: &RenderOptions,
    include_code: bool,
    expand_fences: bool,
    policy_titles: &BTreeMap<String, String>,
) -> (
    HashMap<String, (String, String)>,
    Vec<FootnoteRefOccurrence>,
) {
    let mut defs = HashMap::new();
    let mut refs = Vec::new();
    let events = document_events(body_text);
    let mut image_depth = 0usize;
    let mut i = 0usize;
    while i < events.len() {
        match &events[i].0 {
            Event::Start(Tag::Image { .. }) => {
                image_depth += 1;
                i += 1;
            }
            Event::End(TagEnd::Image) => {
                image_depth = image_depth.saturating_sub(1);
                i += 1;
            }
            Event::FootnoteReference(label) if image_depth == 0 => {
                refs.push(FootnoteRefOccurrence {
                    range: events[i].1.clone(),
                    key: label.to_lowercase(),
                });
                i += 1;
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let mut depth = 1usize;
                let mut end = i + 1;
                while end < events.len() {
                    match &events[end].0 {
                        Event::Start(Tag::FootnoteDefinition(_)) => depth += 1,
                        Event::End(TagEnd::FootnoteDefinition) => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    end += 1;
                }
                let inner = &events[i + 1..end];
                let text = plain_text_from_events(
                    inner,
                    body_text,
                    None,
                    options,
                    include_code,
                    expand_fences,
                    policy_titles,
                );
                let key = label.to_lowercase();
                defs.entry(key).or_insert_with(|| (label.to_string(), text));
                i = end + 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    (defs, refs)
}

pub(super) fn collect_chunk_footnotes(
    range: Range<usize>,
    footnote_refs: &[FootnoteRefOccurrence],
    footnote_defs: &HashMap<String, (String, String)>,
) -> Vec<ChunkFootnote> {
    if footnote_defs.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for occ in footnote_refs {
        if occ.range.start >= range.start
            && occ.range.end <= range.end
            && !seen.contains(&occ.key)
            && let Some((orig_label, text)) = footnote_defs.get(&occ.key)
        {
            seen.push(occ.key.clone());
            out.push(ChunkFootnote {
                label: orig_label.clone(),
                text: text.clone(),
            });
        }
    }
    out
}

pub(super) fn extract_doc_metadata(metadata: Option<&Metadata>) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let Some(meta) = metadata else {
        return out;
    };
    for key in [
        "title",
        "subtitle",
        "doc_part",
        "fiscal_year",
        "pillar",
        "category",
        "tags",
        "date",
        "organization",
    ] {
        if let Some(v) = meta.values.get(key) {
            out.insert(key.to_owned(), v.clone());
        }
    }
    out
}

pub(super) fn build_chunk_metadata(
    doc_meta: &BTreeMap<String, Value>,
    raw_markdown: &str,
    options: &RenderOptions,
) -> BTreeMap<String, Value> {
    let mut meta = doc_meta.clone();
    let mut policy_ids: Vec<String> = Vec::new();
    let mut lead_ministries: Vec<String> = Vec::new();
    let mut related_ministries: Vec<String> = Vec::new();
    let mut deadlines: Vec<String> = Vec::new();
    let mut pillars: Vec<String> = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    let mut policy_refs: Vec<String> = Vec::new();
    let mut entity_refs: Vec<String> = Vec::new();
    let mut glossary_map: serde_json::Map<String, Value> = serde_json::Map::new();

    let push_unique = |vec: &mut Vec<String>, val: String| {
        if !val.is_empty() && !vec.contains(&val) {
            vec.push(val);
        }
    };

    let events = document_events(raw_markdown);
    let mut i = 0usize;
    let mut code_block = false;
    while i < events.len() {
        match &events[i].0 {
            Event::Start(Tag::CodeBlock(kind)) => {
                code_block = true;
                if let CodeBlockKind::Fenced(info) = kind {
                    let lang = info.split_whitespace().next().unwrap_or_default();
                    if matches!(lang, "policy" | "policy-list" | "policy-refs") {
                        let mut content = String::new();
                        let mut j = i + 1;
                        while j < events.len() {
                            match &events[j].0 {
                                Event::Text(t) => content.push_str(t),
                                Event::End(TagEnd::CodeBlock) => break,
                                _ => {}
                            }
                            j += 1;
                        }
                        if matches!(lang, "policy" | "policy-list")
                            && let Ok(items) = parse_policy_fence(&content)
                        {
                            for item in items {
                                push_unique(&mut policy_ids, item.id);
                                if let Some(lead) = item.lead_ministry {
                                    push_unique(&mut lead_ministries, lead);
                                }
                                for rel in item.related_ministries {
                                    push_unique(&mut related_ministries, rel);
                                }
                                if let Some(dl) = item.deadline {
                                    push_unique(&mut deadlines, dl);
                                }
                                if let Some(p) = item.pillar {
                                    push_unique(&mut pillars, p);
                                }
                                for t in item.tags {
                                    push_unique(&mut tags, t);
                                }
                                for r in item.refs {
                                    push_unique(&mut policy_refs, r);
                                }
                            }
                        } else if lang == "policy-refs"
                            && let Ok(entries) = parse_policy_refs_entries(&content)
                        {
                            for entry in entries {
                                push_unique(&mut policy_refs, entry.id);
                            }
                        }
                        code_block = false;
                        i = j + 1;
                        continue;
                    }
                }
                i += 1;
            }
            Event::End(TagEnd::CodeBlock) => {
                code_block = false;
                i += 1;
            }
            Event::Text(_) if !code_block => {
                let (run, count) = TextRun::read(&events[i..], raw_markdown);
                for span in run.spans() {
                    match span {
                        Span::CrossRef(raw, _) => {
                            if let Some(pid) = raw.strip_prefix("@policy:") {
                                push_unique(&mut policy_refs, pid.to_owned());
                            }
                        }
                        Span::Term(raw, _) => {
                            if let Some(inner) = raw
                                .strip_prefix("[[term:")
                                .and_then(|s| s.strip_suffix("]]"))
                            {
                                let id = inner.split_once('|').map_or(inner, |(id, _)| id).trim();
                                if let Some(entry) = options.glossary.get(id) {
                                    let desc = entry.description.as_deref().unwrap_or(&entry.title);
                                    glossary_map
                                        .insert(id.to_owned(), Value::String(desc.to_owned()));
                                }
                            }
                        }
                        Span::EntityRef(raw, _) => {
                            if let Some(er) = crate::inline::EntityRef::parse(raw) {
                                push_unique(&mut entity_refs, format!("{}:{}", er.prefix, er.id));
                            }
                        }
                        _ => {}
                    }
                }
                i += count;
            }
            _ => {
                i += 1;
            }
        }
    }

    let insert_vec = |map: &mut BTreeMap<String, Value>, key: &str, items: Vec<String>| {
        if !items.is_empty() {
            map.insert(
                key.to_owned(),
                Value::Array(items.into_iter().map(Value::String).collect()),
            );
        }
    };
    insert_vec(&mut meta, "policy_ids", policy_ids);
    insert_vec(&mut meta, "lead_ministries", lead_ministries);
    insert_vec(&mut meta, "related_ministries", related_ministries);
    insert_vec(&mut meta, "deadlines", deadlines);
    insert_vec(&mut meta, "pillars", pillars);
    insert_vec(&mut meta, "policy_tags", tags);
    insert_vec(&mut meta, "policy_refs", policy_refs);
    insert_vec(&mut meta, "entity_refs", entity_refs);
    if !glossary_map.is_empty() {
        meta.insert("glossary".to_owned(), Value::Object(glossary_map));
    }
    meta
}

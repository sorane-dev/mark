// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, sync::LazyLock};

use pulldown_cmark::{Event, Tag, TagEnd};
use regex::Regex;

use crate::{Metadata, inline::SpannedEvent};

static CAPTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{#((?:fig|tbl|eq|sec|lst|algo|def|ex):[a-zA-Z0-9_-]+)\}[ \t]*$").unwrap()
});

#[derive(Default)]
pub(crate) struct CrossRefs {
    labels: HashMap<String, String>,
    ordered: Vec<(String, String, String)>,
    pub(crate) captions: HashMap<usize, String>,
    pub(crate) duplicates: Vec<usize>,
    pub(crate) japanese: bool,
}

impl CrossRefs {
    // Index only parsed headings and plain text at the end of a paragraph.
    // Keep the original event ranges so captions never shift a later diagnostic.
    pub(crate) fn collect(
        events: &mut [SpannedEvent<'_>],
        source: &str,
        metadata: Option<&Metadata>,
    ) -> Self {
        let mut refs = Self {
            japanese: metadata
                .and_then(|meta| meta.values.get("lang")?.as_str())
                .map_or_else(
                    || crate::util::has_japanese(source),
                    |lang| {
                        lang.split(['-', '_'])
                            .next()
                            .is_some_and(|s| s.eq_ignore_ascii_case("ja"))
                    },
                ),
            ..Self::default()
        };
        if !source.contains('#') {
            return refs;
        }
        let mut found = Vec::new();
        let mut counts = HashMap::new();
        let mut paragraph = None;
        for (index, (event, range)) in events.iter().enumerate() {
            let (id, offset, caption) = match event {
                Event::Start(Tag::Heading { id: Some(id), .. }) if is_label(id) => {
                    (id.as_ref(), range.start, None)
                }
                Event::Start(Tag::Paragraph) => {
                    paragraph = Some(range.start);
                    continue;
                }
                Event::End(TagEnd::Paragraph) => {
                    let Some(start) = paragraph.take() else {
                        continue;
                    };
                    let (Event::Text(text), span) = &events[index - 1] else {
                        continue;
                    };
                    let Some(captures) = CAPTION.captures(text) else {
                        continue;
                    };
                    let token = captures.get(0).unwrap();
                    if !source[span.clone()].ends_with(token.as_str()) {
                        continue;
                    }
                    let offset = span.end - token.len();
                    if crate::inline::escaped(source, offset) {
                        continue;
                    }
                    (
                        captures.get(1).unwrap().as_str(),
                        offset,
                        Some((start, index - 1, token.start())),
                    )
                }
                _ => continue,
            };
            *counts.entry(id.to_owned()).or_insert(0) += 1;
            found.push((id.to_owned(), offset, caption));
        }
        let mut counters = HashMap::new();
        for (id, offset, caption) in found {
            if counts[&id] > 1 {
                refs.duplicates.push(offset);
                continue;
            }
            let (kind, _) = id.split_once(':').unwrap();
            let n = counters.entry(kind.to_owned()).or_insert(0usize);
            *n += 1;
            let label = match (refs.japanese, kind) {
                (true, "fig") => format!("図 {n}"),
                (true, "tbl") => format!("表 {n}"),
                (true, "eq") => format!("式 ({n})"),
                (true, "lst") => format!("リスト {n}"),
                (true, "algo") => format!("アルゴリズム {n}"),
                (true, "def") => format!("定義 {n}"),
                (true, "ex") => format!("例 {n}"),
                (true, _) => format!("第{n}節"),
                (false, "fig") => format!("Figure {n}"),
                (false, "tbl") => format!("Table {n}"),
                (false, "eq") => format!("Eq. ({n})"),
                (false, "lst") => format!("Listing {n}"),
                (false, "algo") => format!("Algorithm {n}"),
                (false, "def") => format!("Definition {n}"),
                (false, "ex") => format!("Example {n}"),
                (false, _) => format!("Section {n}"),
            };
            let mut caption_text = String::new();
            if let Some((start, index, end)) = caption {
                let Event::Text(text) = &mut events[index].0 else {
                    unreachable!()
                };
                let cleaned = text[..end].trim_end_matches([' ', '\t']).to_owned();
                caption_text = cleaned.trim().to_owned();
                *text = cleaned.into();
                let mut open = format!("<p id=\"{id}\">");
                if kind != "sec" {
                    open.push_str(&format!("<strong>{label}</strong>: "));
                }
                refs.captions.insert(start, open);
            }
            refs.ordered.push((id.clone(), label.clone(), caption_text));
            refs.labels.insert(id, label);
        }
        refs
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = &String> {
        self.labels.keys()
    }

    pub(crate) fn label(&self, id: &str) -> Option<&str> {
        self.labels.get(id).map(String::as_str)
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&String, &String)> {
        self.labels.iter()
    }

    pub(crate) fn ordered_by_kind<'a>(
        &'a self,
        prefix: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a str, &'a str)> + 'a {
        self.ordered
            .iter()
            .filter(move |(id, _, _)| id.split_once(':').is_some_and(|(kind, _)| kind == prefix))
            .map(|(id, label, text)| (id.as_str(), label.as_str(), text.as_str()))
    }

    /// Register a directive-generated cross-reference target (such as `:::algorithm{id=...}`
    /// or `:::example{id=...}`) if not already present.
    pub(crate) fn register_directive_label(
        &mut self,
        kind: &str,
        raw_id: &str,
        title: Option<&str>,
    ) -> String {
        let key = if raw_id.starts_with(&format!("{kind}:")) {
            raw_id.to_owned()
        } else {
            format!("{kind}:{raw_id}")
        };
        if let Some(existing) = self.labels.get(&key) {
            return existing.clone();
        }
        let n = self
            .ordered
            .iter()
            .filter(|(id, _, _)| id.split_once(':').is_some_and(|(k, _)| k == kind))
            .count()
            + 1;
        let label = match (self.japanese, kind) {
            (true, "algo") => format!("アルゴリズム {n}"),
            (true, "ex") => format!("例 {n}"),
            (true, "def") => format!("定義 {n}"),
            (true, "lst") => format!("リスト {n}"),
            (false, "algo") => format!("Algorithm {n}"),
            (false, "ex") => format!("Example {n}"),
            (false, "def") => format!("Definition {n}"),
            (false, "lst") => format!("Listing {n}"),
            _ => format!("{kind} {n}"),
        };
        self.ordered.push((
            key.clone(),
            label.clone(),
            title.unwrap_or("").trim().to_owned(),
        ));
        self.labels.insert(key, label.clone());
        label
    }
}

fn is_label(id: &str) -> bool {
    matches!(
        id.split_once(':'),
        Some(("fig" | "tbl" | "eq" | "sec" | "lst" | "algo" | "def" | "ex", key))
            if !key.is_empty()
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    )
}

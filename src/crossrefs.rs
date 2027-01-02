// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, sync::LazyLock};

use pulldown_cmark::{Event, HeadingLevel, Tag, TagEnd};
use regex::Regex;

use crate::{Metadata, inline::SpannedEvent};

static CAPTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{#((?:fig|tbl|eq|sec|lst|algo|def|ex|thm|lem|prop|cor):[a-zA-Z0-9_-]+)\}[ \t]*$")
        .unwrap()
});

#[derive(Default)]
pub(crate) struct CrossRefs {
    labels: HashMap<String, String>,
    ordered: Vec<(String, String, String)>,
    pub(crate) captions: HashMap<usize, String>,
    pub(crate) eq_numbers: HashMap<usize, (String, String)>,
    pub(crate) duplicates: Vec<usize>,
    pub(crate) japanese: bool,
    pub(crate) chapter_scoped: bool,
}

fn strip_table_caption_prefix(text: &str) -> &str {
    for prefix in ["Table:", "表:", "表："] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return rest.trim_start();
        }
    }
    text
}

impl CrossRefs {
    // Index only parsed headings and plain text at the end of a paragraph.
    // Keep the original event ranges so captions never shift a later diagnostic.
    pub(crate) fn collect(
        events: &mut [SpannedEvent<'_>],
        source: &str,
        metadata: Option<&Metadata>,
    ) -> Self {
        let chapter_scoped = metadata
            .and_then(|meta| meta.values.get("crossref_numbering")?.as_str())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("chapter"));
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
            chapter_scoped,
            ..Self::default()
        };
        if !source.contains('#') {
            return refs;
        }
        let mut found = Vec::new();
        let mut counts = HashMap::new();
        let mut paragraph: Option<(usize, usize)> = None;
        let mut current_chapter = 0usize;
        for (index, (event, range)) in events.iter().enumerate() {
            let (id, offset, caption, chapter) = match event {
                Event::Start(Tag::Heading {
                    level,
                    id: maybe_id,
                    ..
                }) => {
                    if *level == HeadingLevel::H1 {
                        current_chapter += 1;
                    }
                    if let Some(id) = maybe_id
                        && is_label(id)
                    {
                        (id.as_ref(), range.start, None, current_chapter)
                    } else {
                        continue;
                    }
                }
                Event::Start(Tag::Paragraph) => {
                    paragraph = Some((index, range.start));
                    continue;
                }
                Event::End(TagEnd::Paragraph) => {
                    let Some((start_idx, start)) = paragraph.take() else {
                        continue;
                    };
                    // Detect standalone image with trailing brace attrs containing {#fig:id ...}
                    if matches!(
                        events.get(start_idx + 1).map(|(e, _)| e),
                        Some(Event::Start(Tag::Image { .. }))
                    ) && let Some(img_end_rel) = events[start_idx + 2..index]
                        .iter()
                        .position(|(e, _)| *e == Event::End(TagEnd::Image))
                    {
                        let img_end = start_idx + 2 + img_end_rel;
                        let mut trailing = String::new();
                        let mut ok = true;
                        for (ev, _) in &events[img_end + 1..index] {
                            match ev {
                                Event::Text(t) => trailing.push_str(t),
                                _ => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                        if ok
                            && let Some(attrs) =
                                crate::render::safe_html::parse_brace_attrs(&trailing)
                            && let Some(ref fig_id) = attrs.id
                            && is_label(fig_id)
                        {
                            if trailing.starts_with(char::is_whitespace) {
                                continue;
                            }
                            let mut alt = String::new();
                            for (ev, _) in &events[start_idx + 2..img_end] {
                                match ev {
                                    Event::Text(t) | Event::Code(t) => alt.push_str(t),
                                    Event::SoftBreak | Event::HardBreak => alt.push(' '),
                                    _ => {}
                                }
                            }
                            *counts.entry(fig_id.clone()).or_insert(0) += 1;
                            found.push((
                                fig_id.clone(),
                                range.start,
                                Some((start, usize::MAX, 0, false, alt)),
                                current_chapter,
                            ));
                            continue;
                        }
                    }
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
                    let is_display_math_only = {
                        let inner = &events[start_idx + 1..index - 1];
                        let mut math_count = 0usize;
                        let mut only_ws = true;
                        for (ev, _) in inner {
                            match ev {
                                Event::DisplayMath(_) => math_count += 1,
                                Event::Text(t) if t.trim().is_empty() => {}
                                Event::SoftBreak | Event::HardBreak => {}
                                _ => {
                                    only_ws = false;
                                    break;
                                }
                            }
                        }
                        only_ws && math_count == 1 && text[..token.start()].trim().is_empty()
                    };
                    (
                        captures.get(1).unwrap().as_str(),
                        offset,
                        Some((
                            start,
                            index - 1,
                            token.start(),
                            is_display_math_only,
                            String::new(),
                        )),
                        current_chapter,
                    )
                }
                _ => continue,
            };
            *counts.entry(id.to_owned()).or_insert(0) += 1;
            found.push((id.to_owned(), offset, caption, chapter));
        }
        let mut counters: HashMap<String, usize> = HashMap::new();
        let mut last_chapter = 0usize;
        for (id, offset, caption, chapter) in found {
            if refs.chapter_scoped && chapter != last_chapter {
                counters.clear();
                last_chapter = chapter;
            }
            if counts[&id] > 1 {
                refs.duplicates.push(offset);
                continue;
            }
            let (kind, _) = id.split_once(':').unwrap();
            let n = counters.entry(kind.to_owned()).or_insert(0usize);
            *n += 1;
            let seq = if refs.chapter_scoped && chapter > 0 && kind != "sec" {
                format!("{chapter}.{n}")
            } else {
                n.to_string()
            };
            let label = format_kind_label(refs.japanese, kind, &seq);
            let mut caption_text = String::new();
            if let Some((start, index, end, is_display_math_only, img_alt)) = caption {
                if index == usize::MAX {
                    caption_text = img_alt.trim().to_owned();
                } else {
                    let Event::Text(text) = &mut events[index].0 else {
                        unreachable!()
                    };
                    let cleaned = text[..end].trim_end_matches([' ', '\t']).to_owned();
                    caption_text = strip_table_caption_prefix(cleaned.trim()).to_owned();
                    *text = cleaned.into();
                    let mut open = format!("<p id=\"{id}\">");
                    if kind != "sec" {
                        open.push_str(&format!("<strong>{label}</strong>: "));
                    }
                    refs.captions.insert(start, open);
                    if kind == "eq" && is_display_math_only {
                        refs.eq_numbers.insert(start, (id.clone(), seq));
                    }
                }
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

    /// Return the formatted sequence number (e.g. `"1"` or `"2.1"`) for a target of `kind`.
    pub(crate) fn kind_seq(&self, kind: &str, raw_id: &str) -> Option<String> {
        let key = if raw_id.starts_with(&format!("{kind}:")) {
            raw_id.to_owned()
        } else {
            format!("{kind}:{raw_id}")
        };
        if let Some(label) = self.labels.get(&key) {
            if let Some(start) = label.find('(')
                && let Some(end) = label.rfind(')')
                && end > start + 1
            {
                return Some(label[start + 1..end].to_owned());
            }
            if let Some(num) = label.split_whitespace().last() {
                return Some(num.to_owned());
            }
        }
        None
    }

    /// Register a directive-generated cross-reference target (such as `:::algorithm{id=...}`,
    /// `:::example{id=...}`, or `:::theorem{id=...}`) if not already present.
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
        let label = format_kind_label(self.japanese, kind, &n.to_string());
        self.ordered.push((
            key.clone(),
            label.clone(),
            title.unwrap_or("").trim().to_owned(),
        ));
        self.labels.insert(key, label.clone());
        label
    }
}

fn format_kind_label(japanese: bool, kind: &str, seq: &str) -> String {
    match (japanese, kind) {
        (true, "fig") => format!("図 {seq}"),
        (true, "tbl") => format!("表 {seq}"),
        (true, "eq") => format!("式 ({seq})"),
        (true, "lst") => format!("リスト {seq}"),
        (true, "algo") => format!("アルゴリズム {seq}"),
        (true, "def") => format!("定義 {seq}"),
        (true, "ex") => format!("例 {seq}"),
        (true, "thm") => format!("定理 {seq}"),
        (true, "lem") => format!("補題 {seq}"),
        (true, "prop") => format!("命題 {seq}"),
        (true, "cor") => format!("系 {seq}"),
        (true, "sec") => format!("第{seq}節"),
        (false, "fig") => format!("Figure {seq}"),
        (false, "tbl") => format!("Table {seq}"),
        (false, "eq") => format!("Eq. ({seq})"),
        (false, "lst") => format!("Listing {seq}"),
        (false, "algo") => format!("Algorithm {seq}"),
        (false, "def") => format!("Definition {seq}"),
        (false, "ex") => format!("Example {seq}"),
        (false, "thm") => format!("Theorem {seq}"),
        (false, "lem") => format!("Lemma {seq}"),
        (false, "prop") => format!("Proposition {seq}"),
        (false, "cor") => format!("Corollary {seq}"),
        (false, "sec") => format!("Section {seq}"),
        (_, other) => format!("{other} {seq}"),
    }
}

fn is_label(id: &str) -> bool {
    matches!(
        id.split_once(':'),
        Some((
            "fig" | "tbl" | "eq" | "sec" | "lst" | "algo" | "def" | "ex" | "thm" | "lem" | "prop"
            | "cor",
            key
        ))
            if !key.is_empty()
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    )
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, sync::LazyLock};

use pulldown_cmark::{Event, Tag, TagEnd};
use regex::Regex;

use crate::inline::{escape, html};

const NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";
static CITATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{cite:([^{}\r\n]+)\}\}").unwrap());
static ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([A-Za-z0-9_.-]+)(?::[0-9]+)?(?:#([0-9]+(?:[-–][0-9]+)?))?$").unwrap()
});

pub(crate) fn read(source: &str) -> Option<Vec<(String, String)>> {
    if source.len() > 65_536 {
        return None;
    }
    let doc = roxmltree::Document::parse(source).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name((NS, "Sources")) {
        return None;
    }
    let mut entries = Vec::new();
    for node in root.children().filter(|n| n.has_tag_name((NS, "Source"))) {
        let field = |key| {
            node.children()
                .find(|n| n.has_tag_name((NS, key)))
                .and_then(|n| n.text())
                .unwrap_or_default()
                .trim()
        };
        let tag = field("Tag");
        let title = field("Title");
        if !valid_id(tag) || title.is_empty() || entries.iter().any(|(id, _)| id == tag) {
            return None;
        }
        let authors = node
            .descendants()
            .filter(|n| n.has_tag_name((NS, "Last")))
            .filter_map(|n| n.text())
            .collect::<Vec<_>>()
            .join(", ");
        let description = [authors.as_str(), title, field("Year")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(". ");
        entries.push((tag.to_owned(), description));
    }
    (!entries.is_empty()).then_some(entries)
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

pub(crate) fn is_academic_fence(language: &str) -> bool {
    matches!(language, "bibtex" | "csl-json")
}

pub(crate) fn read_rendered(html: &str) -> Option<Vec<(String, String)>> {
    let document = roxmltree::Document::parse(html).ok()?;
    let list = document.root_element();
    if !list.has_tag_name("ol")
        || list.attribute("class") != Some("bibliography bibliography-academic")
    {
        return None;
    }
    list.children()
        .filter(roxmltree::Node::is_element)
        .map(|item| {
            let id = item.attribute("id")?.strip_prefix("sorane-bib-")?;
            (item.has_tag_name("li") && valid_id(id))
                .then(|| (id.to_owned(), item.text().unwrap_or_default().to_owned()))
        })
        .collect()
}

pub(crate) fn resolve(events: &mut Vec<Event<'_>>, entries: &[(String, String)], academic: bool) {
    let mut printed = false;
    let mut cited = false;
    let numbers: HashMap<_, _> = entries
        .iter()
        .enumerate()
        .map(|(idx, (id, _))| (id.as_str(), idx + 1))
        .collect();
    let list = list_html(entries, academic);
    let mut output = Vec::with_capacity(events.len());
    let mut iter = std::mem::take(events).into_iter().peekable();
    let mut literal = false;
    let mut link = false;
    while let Some(event) = iter.next() {
        match &event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => literal = true,
            Event::End(TagEnd::CodeBlock | TagEnd::Image) => literal = false,
            Event::Start(Tag::Link { .. }) => link = true,
            Event::End(TagEnd::Link) => link = false,
            Event::Text(text) if !literal => {
                if matches!(text.trim(), "::: bibliography" | "::: bibliography 1041")
                    && matches!(output.last(), Some(Event::Start(Tag::Paragraph)))
                    && matches!(iter.peek(), Some(Event::End(TagEnd::Paragraph)))
                {
                    output.pop();
                    iter.next();
                    if !printed {
                        output.push(html(list.clone()));
                    }
                    printed = true;
                    continue;
                }
                if text.contains("{{cite:") {
                    let escaped = escape(text);
                    let value = CITATION.replace_all(&escaped, |capture: &regex::Captures<'_>| {
                        let parts: Option<Vec<_>> = capture[1]
                            .split(';')
                            .map(|item| {
                                let item = ITEM.captures(item.trim())?;
                                let id = item.get(1)?.as_str();
                                let number = numbers.get(id)?;
                                let label = item.get(2).map_or_else(
                                    || number.to_string(),
                                    |page| format!("{number}, p. {}", page.as_str()),
                                );
                                Some(if link {
                                    label
                                } else {
                                    format!("<a href=\"#sorane-bib-{id}\">{label}</a>")
                                })
                            })
                            .collect();
                        parts.map_or_else(
                            || capture[0].to_owned(),
                            |parts| {
                                cited = true;
                                format!("[{}]", parts.join("; "))
                            },
                        )
                    });
                    output.push(html(value.into_owned()));
                    continue;
                }
            }
            _ => {}
        }
        output.push(event);
    }
    if (cited || academic) && !printed {
        output.push(html(list));
    }
    *events = output;
}

pub(crate) fn list_html(entries: &[(String, String)], academic: bool) -> String {
    let mut list = String::from(if academic {
        "<ol class=\"bibliography bibliography-academic\">"
    } else {
        "<ol class=\"bibliography\">"
    });
    for (id, description) in entries {
        use std::fmt::Write;
        write!(
            list,
            "<li id=\"sorane-bib-{id}\">{}</li>",
            escape(description)
        )
        .unwrap();
    }
    list.push_str("</ol>\n");
    list
}

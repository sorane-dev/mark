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
    let doc = crate::fence::parse_xml(source, 8_192).ok()?;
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
    matches!(language, "bib" | "bibtex" | "csl-json")
}

pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) description: String,
    pub(crate) author_year: Option<String>,
}

pub(crate) fn read_rendered(html: &str) -> Option<Vec<Entry>> {
    let document = crate::fence::parse_xml(html, 8_192).ok()?;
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
            (item.has_tag_name("li") && valid_id(id)).then(|| Entry {
                id: id.to_owned(),
                description: item.text().unwrap_or_default().to_owned(),
                author_year: item.attribute("data-author-year").map(str::to_owned),
            })
        })
        .collect()
}

pub(crate) fn has_marker(events: &[Event<'_>]) -> bool {
    events.windows(3).any(|window| {
        matches!(window,
        [Event::Start(Tag::Paragraph), Event::Text(text), Event::End(TagEnd::Paragraph)]
        if is_marker(text))
    })
}

fn is_marker(text: &str) -> bool {
    matches!(text.trim(), "::: bibliography" | "::: bibliography 1041")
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
    let mut literal_depth = 0usize;
    let mut link_depth = 0usize;
    while let Some(event) = iter.next() {
        match &event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => literal_depth += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image) => {
                literal_depth = literal_depth.saturating_sub(1);
            }
            Event::Start(Tag::Link { .. }) => link_depth += 1,
            Event::End(TagEnd::Link) => link_depth = link_depth.saturating_sub(1),
            Event::Text(text) if literal_depth == 0 => {
                if is_marker(text)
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
                    let mut cursor = 0usize;
                    let mut replaced = false;
                    for capture in CITATION.captures_iter(text) {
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
                                Some(if link_depth > 0 {
                                    label
                                } else {
                                    format!("<a href=\"#sorane-bib-{id}\">{label}</a>")
                                })
                            })
                            .collect();
                        let Some(parts) = parts else {
                            continue;
                        };
                        replaced = true;
                        cited = true;
                        let whole = capture.get(0).unwrap();
                        if whole.start() > cursor {
                            output.push(Event::Text(text[cursor..whole.start()].to_owned().into()));
                        }
                        output.push(html(format!("[{}]", parts.join("; "))));
                        cursor = whole.end();
                    }
                    if replaced {
                        if cursor < text.len() {
                            output.push(Event::Text(text[cursor..].to_owned().into()));
                        }
                        continue;
                    }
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
    list_with_labels(entries, academic, &[])
}

pub(crate) fn list_with_labels(
    entries: &[(String, String)],
    academic: bool,
    labels: &[String],
) -> String {
    let mut list = String::from(if academic {
        "<ol class=\"bibliography bibliography-academic\">"
    } else {
        "<ol class=\"bibliography\">"
    });
    for (index, (id, description)) in entries.iter().enumerate() {
        let label = labels.get(index).map_or_else(String::new, |label| {
            format!(" data-author-year=\"{}\"", escape(label))
        });
        use std::fmt::Write;
        write!(
            list,
            "<li id=\"sorane-bib-{id}\"{label}>{}</li>",
            escape(description)
        )
        .unwrap();
    }
    list.push_str("</ol>\n");
    list
}

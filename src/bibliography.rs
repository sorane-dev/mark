// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, sync::LazyLock};

use pulldown_cmark::{Event, Tag, TagEnd};
use regex::Regex;

use crate::inline::{escape_into, html};

#[cfg(feature = "legacy-word-bibliography")]
mod word;

pub(crate) const LEGACY: &str = "word-bibliography";

static CITATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{cite:([^{}\r\n]+)\}\}").unwrap());
static ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([A-Za-z0-9_.-]+)(?::[0-9]+)?(?:#([0-9]+(?:[-–][0-9]+)?))?$").unwrap()
});

#[cfg(feature = "legacy-word-bibliography")]
pub(crate) use word::read as read_legacy;

#[cfg(not(feature = "legacy-word-bibliography"))]
pub(crate) fn read_legacy(_source: &str) -> Option<Vec<(String, String)>> {
    None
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
    pub(crate) author: Option<String>,
    pub(crate) year: Option<String>,
}

fn serialize_safe_bib_node(node: roxmltree::Node<'_, '_>, out: &mut String) {
    for child in node.children() {
        if child.is_text() {
            if let Some(text) = child.text() {
                escape_into(out, text);
            }
            continue;
        }
        if !child.is_element() {
            continue;
        }
        let tag = child.tag_name().name();
        match tag {
            "i" | "b" | "em" | "strong" | "u" | "sup" | "sub" => {
                out.push('<');
                out.push_str(tag);
                out.push('>');
                serialize_safe_bib_node(child, out);
                out.push_str("</");
                out.push_str(tag);
                out.push('>');
            }
            "span" if child.attribute("class") == Some("sorane-smallcaps") => {
                out.push_str("<span class=\"sorane-smallcaps\">");
                serialize_safe_bib_node(child, out);
                out.push_str("</span>");
            }
            "a" => {
                if let Some(href) = child.attribute("href")
                    && crate::inline::safe_url(href, false)
                {
                    out.push_str("<a href=\"");
                    escape_into(out, href);
                    out.push_str("\">");
                    serialize_safe_bib_node(child, out);
                    out.push_str("</a>");
                } else {
                    serialize_safe_bib_node(child, out);
                }
            }
            _ => serialize_safe_bib_node(child, out),
        }
    }
}

pub(crate) fn read_rendered(html: &str) -> Option<Vec<Entry>> {
    let document = crate::fence::parse_xml(html, 65_536).ok()?;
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
            (item.has_tag_name("li") && valid_id(id)).then(|| {
                let mut description = String::new();
                serialize_safe_bib_node(item, &mut description);
                Entry {
                    id: id.to_owned(),
                    description,
                    author_year: item.attribute("data-author-year").map(str::to_owned),
                    author: item.attribute("data-author").map(str::to_owned),
                    year: item.attribute("data-year").map(str::to_owned),
                }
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

pub(crate) fn has_spanned_marker(events: &[crate::inline::SpannedEvent<'_>]) -> bool {
    events.windows(3).any(|window| {
        matches!(
            window,
            [
                (Event::Start(Tag::Paragraph), _),
                (Event::Text(text), _),
                (Event::End(TagEnd::Paragraph), _)
            ] if is_marker(text)
        )
    })
}

pub(crate) fn parse_marker_locale(text: &str) -> Option<Option<&str>> {
    let trimmed = text.trim();
    let rest = trimmed
        .strip_prefix("::: bibliography")
        .or_else(|| trimmed.strip_prefix(":::bibliography"))?;
    if rest.is_empty() {
        return Some(None);
    }
    let rest = rest.strip_prefix(char::is_whitespace)?;
    let locale = rest.trim();
    if locale.is_empty()
        || !locale
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    Some(Some(locale))
}

pub(crate) fn is_marker(text: &str) -> bool {
    parse_marker_locale(text).is_some()
}

fn locale_to_bcp47(locale: &str) -> &str {
    match locale {
        "1041" => "ja-JP",
        "1033" => "en-US",
        "2052" => "zh-CN",
        "1042" => "ko-KR",
        "1031" => "de-DE",
        "1036" => "fr-FR",
        other => other,
    }
}

pub(crate) fn resolve(events: &mut Vec<Event<'_>>, entries: &[(String, String)], academic: bool) {
    let mut printed = false;
    let mut cited = false;
    let numbers: HashMap<_, _> = entries
        .iter()
        .enumerate()
        .map(|(idx, (id, _))| (id.as_str(), idx + 1))
        .collect();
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
                if let Some(locale) = parse_marker_locale(text)
                    && matches!(output.last(), Some(Event::Start(Tag::Paragraph)))
                    && matches!(iter.peek(), Some(Event::End(TagEnd::Paragraph)))
                {
                    output.pop();
                    iter.next();
                    if !printed {
                        output.push(html(list_html_with_locale(entries, academic, locale)));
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
        output.push(html(list_html(entries, academic)));
    }
    *events = output;
}

pub(crate) fn list_html(entries: &[(String, String)], academic: bool) -> String {
    list_with_labels_and_locale(entries, academic, &[], None)
}

pub(crate) fn list_html_with_locale(
    entries: &[(String, String)],
    academic: bool,
    locale: Option<&str>,
) -> String {
    list_with_labels_and_locale(entries, academic, &[], locale)
}

#[cfg(feature = "references")]
pub(crate) fn list_academic_rich(
    entries: &[(String, String)],
    labels: &[String],
    authors: &[String],
    years: &[String],
) -> String {
    let mut list = String::from("<ol class=\"bibliography bibliography-academic\">");
    for (index, (id, description)) in entries.iter().enumerate() {
        list.push_str("<li id=\"sorane-bib-");
        list.push_str(id);
        list.push('"');
        if let Some(label) = labels.get(index)
            && !label.is_empty()
        {
            list.push_str(" data-author-year=\"");
            escape_into(&mut list, label);
            list.push('"');
        }
        if let Some(author) = authors.get(index)
            && !author.is_empty()
        {
            list.push_str(" data-author=\"");
            escape_into(&mut list, author);
            list.push('"');
        }
        if let Some(year) = years.get(index)
            && !year.is_empty()
        {
            list.push_str(" data-year=\"");
            escape_into(&mut list, year);
            list.push('"');
        }
        list.push('>');
        list.push_str(description);
        list.push_str("</li>");
    }
    list.push_str("</ol>\n");
    list
}

#[cfg(feature = "references")]
#[allow(dead_code)]
pub(crate) fn list_with_labels(
    entries: &[(String, String)],
    academic: bool,
    labels: &[String],
) -> String {
    list_with_labels_and_locale(entries, academic, labels, None)
}

pub(crate) fn list_with_labels_and_locale(
    entries: &[(String, String)],
    academic: bool,
    labels: &[String],
    locale: Option<&str>,
) -> String {
    let mut list = String::from(if academic {
        "<ol class=\"bibliography bibliography-academic\""
    } else {
        "<ol class=\"bibliography\""
    });
    if let Some(raw_loc) = locale {
        let lang = locale_to_bcp47(raw_loc);
        list.push_str(" lang=\"");
        escape_into(&mut list, lang);
        list.push_str("\" data-locale=\"");
        escape_into(&mut list, raw_loc);
        list.push('"');
    }
    list.push('>');
    for (index, (id, description)) in entries.iter().enumerate() {
        list.push_str("<li id=\"sorane-bib-");
        list.push_str(id);
        list.push('"');
        if let Some(label) = labels.get(index) {
            list.push_str(" data-author-year=\"");
            escape_into(&mut list, label);
            list.push('"');
        }
        list.push('>');
        if academic {
            list.push_str(description);
        } else {
            escape_into(&mut list, description);
        }
        list.push_str("</li>");
    }
    list.push_str("</ol>\n");
    list
}

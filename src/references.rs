// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use pulldown_cmark::{Event, Tag, TagEnd};
use regex::Regex;

use crate::{Heading, inline::html};

static SEQUENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{seq:(equation|figure|table)\}\}").unwrap());
static REFERENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{ref:([A-Za-z][A-Za-z0-9_]{0,39})\}\}").unwrap());
static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[ \t]*\{#([A-Za-z][A-Za-z0-9_]{0,39})(?: align=(left|center|right))?\}\s*$")
        .unwrap()
});

pub(crate) fn resolve(events: &mut [Event<'_>], headings: &[Heading]) {
    let mut ids: HashSet<_> = headings.iter().map(|heading| heading.id.clone()).collect();
    let mut counters = HashMap::new();
    let mut numbers = HashMap::new();
    let mut paragraph = None;
    let mut first = None;
    let mut literal = false;

    for index in 0..events.len() {
        match &events[index] {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => literal = true,
            Event::End(TagEnd::CodeBlock | TagEnd::Image) => literal = false,
            Event::Start(Tag::Paragraph) => {
                paragraph = Some(index);
                first = None;
            }
            Event::End(TagEnd::Paragraph) => {
                if let (Some(open), Some(number), Some(Event::Text(text))) =
                    (paragraph, first, events.get(index - 1))
                    && let Some(label) = LABEL.captures(text)
                    && ids.insert(label[1].to_owned())
                {
                    let id = &label[1];
                    numbers.insert(id.to_owned(), number);
                    let align = label.get(2).map_or(String::new(), |value| {
                        format!(" align=\"{}\"", value.as_str())
                    });
                    let start = label.get(0).unwrap().start();
                    let content = text[..start].to_owned();
                    events[open] = html(format!("<p id=\"{id}\"{align}>"));
                    events[index - 1] = Event::Text(content.into());
                }
                paragraph = None;
            }
            Event::Text(text) if !literal && text.contains("{{seq:") => {
                let value = SEQUENCE.replace_all(text, |captures: &regex::Captures<'_>| {
                    let counter = counters.entry(captures[1].to_owned()).or_insert(0u32);
                    *counter += 1;
                    first.get_or_insert(*counter);
                    counter.to_string()
                });
                if let std::borrow::Cow::Owned(value) = value {
                    events[index] = Event::Text(value.into());
                }
            }
            _ => {}
        }
    }

    let mut inside_link = false;
    for event in events {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => literal = true,
            Event::End(TagEnd::CodeBlock | TagEnd::Image) => literal = false,
            Event::Start(Tag::Link { .. }) => inside_link = true,
            Event::End(TagEnd::Link) => inside_link = false,
            Event::Text(text) if !literal && text.contains("{{ref:") => {
                let escaped = crate::inline::escape(text);
                let value = REFERENCE.replace_all(&escaped, |captures: &regex::Captures<'_>| {
                    let id = &captures[1];
                    match numbers.get(id) {
                        Some(number) if inside_link => format!("<span>{number}</span>"),
                        Some(number) => format!("<a href=\"#{id}\">{number}</a>"),
                        None => format!(
                            "<span class=\"unresolved-reference\">{}</span>",
                            &captures[0]
                        ),
                    }
                });
                if let std::borrow::Cow::Owned(value) = value {
                    *event = html(value);
                }
            }
            _ => {}
        }
    }
}

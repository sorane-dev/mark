// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use pulldown_cmark::{Event, Tag, TagEnd};
use regex::Regex;

use crate::inline::{escape, html};

static SEQUENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{seq:(equation|figure|table)\}\}").unwrap());
static REFERENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{ref:([A-Za-z][A-Za-z0-9_]{0,39})\}\}").unwrap());
static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[ \t]*\{#([A-Za-z][A-Za-z0-9_]{0,39})(?: align=(left|center|right))?\}\s*$")
        .unwrap()
});

fn is_reserved_id(id: &str) -> bool {
    id.starts_with(crate::notes::NOTE_PREFIX)
        || id.starts_with(crate::notes::REFERENCE_PREFIX)
        || id.starts_with(crate::notes::ENDNOTE_PREFIX)
        || id.starts_with(crate::notes::ENDNOTE_REF_PREFIX)
        || id.starts_with("sorane-bib-")
}

fn parse_paragraph_attrs(text: &str) -> Option<(usize, Option<&str>, Option<&'static str>)> {
    let trimmed = text.trim_end_matches([' ', '\t']);
    let body = trimmed.strip_suffix('}')?;
    let open = body.rfind('{')?;
    if open > 0 && body.as_bytes()[open - 1] == b'{' {
        return None;
    }
    let inner = body[open + 1..].trim();
    if inner.is_empty() || inner.starts_with(['+', '-', '~', '>', '=']) {
        return None;
    }
    let mut id_out = None;
    let mut align_out = None;
    for token in inner.split_ascii_whitespace() {
        if let Some(id) = token.strip_prefix('#') {
            if id_out.is_some()
                || id.is_empty()
                || id.len() > 64
                || !id.as_bytes()[0].is_ascii_alphabetic()
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                || is_reserved_id(id)
            {
                return None;
            }
            id_out = Some(id);
        } else {
            let val = token
                .strip_prefix("align=")
                .or_else(|| token.strip_prefix("text-align="))?;
            if align_out.is_some() {
                return None;
            }
            let mapped = match val.to_ascii_lowercase().as_str() {
                "left" => "left",
                "center" => "center",
                "right" => "right",
                "justify" | "both" => "justify",
                "distribute" => "distribute",
                _ => return None,
            };
            align_out = Some(mapped);
        }
    }
    if id_out.is_none() && align_out.is_none() {
        return None;
    }
    let strip_start = trimmed[..open].trim_end_matches([' ', '\t']).len();
    Some((strip_start, id_out, align_out))
}

pub(crate) fn collect_numbered_labels(
    events: &[crate::inline::SpannedEvent<'_>],
    used_ids: &HashSet<String>,
) -> Vec<(String, std::ops::Range<usize>)> {
    let mut ids = used_ids.clone();
    let mut out = Vec::new();
    let mut paragraph = None;
    let mut has_sequence = false;
    let mut literal_depth = 0usize;

    for (index, (event, _)) in events.iter().enumerate() {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => literal_depth += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image) => {
                literal_depth = literal_depth.saturating_sub(1);
            }
            Event::Start(Tag::Paragraph) => {
                paragraph = Some(index);
                has_sequence = false;
            }
            Event::End(TagEnd::Paragraph) => {
                if let (Some(open), true, Some(prev)) =
                    (paragraph, has_sequence, index.checked_sub(1))
                    && let Some((Event::Text(text), _)) = events.get(prev)
                    && let Some(label) = LABEL.captures(text)
                    && !is_reserved_id(&label[1])
                    && ids.insert(label[1].to_owned())
                {
                    out.push((
                        label[1].to_owned(),
                        events[open].1.start..events[index].1.end,
                    ));
                }
                paragraph = None;
            }
            Event::Text(text)
                if literal_depth == 0 && text.contains("{{seq:") && SEQUENCE.is_match(text) =>
            {
                has_sequence = true;
            }
            _ => {}
        }
    }
    out
}

pub(crate) fn resolve(events: &mut Vec<Event<'_>>, used_ids: &HashSet<String>) {
    let mut ids = used_ids.clone();
    let mut counters = HashMap::new();
    let mut numbers = HashMap::new();
    let mut paragraph = None;
    let mut first = None;
    let mut literal_depth = 0usize;

    for index in 0..events.len() {
        match &events[index] {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => literal_depth += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image) => {
                literal_depth = literal_depth.saturating_sub(1);
            }
            Event::Start(Tag::Paragraph) => {
                paragraph = Some(index);
                first = None;
            }
            Event::End(TagEnd::Paragraph) => {
                if let (Some(open), Some(number), Some(prev)) =
                    (paragraph, first, index.checked_sub(1))
                    && let Some(Event::Text(text)) = events.get(prev)
                    && let Some(label) = LABEL.captures(text)
                    && !is_reserved_id(&label[1])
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
                    events[prev] = Event::Text(content.into());
                } else if first.is_none()
                    && let (Some(open), Some(prev)) = (paragraph, index.checked_sub(1))
                    && matches!(events[open], Event::Start(Tag::Paragraph))
                    && let Some(Event::Text(text)) = events.get(prev)
                    && let Some((strip_start, opt_id, opt_align)) = parse_paragraph_attrs(text)
                    && !(open + 1 == prev && text[..strip_start].trim().is_empty())
                {
                    let accepted_id = opt_id
                        .filter(|id| ids.insert((*id).to_owned()))
                        .map(str::to_owned);
                    if accepted_id.is_some() || opt_align.is_some() {
                        let mut open_tag = String::from("<p");
                        if let Some(ref id) = accepted_id {
                            open_tag.push_str(&format!(" id=\"{id}\""));
                        }
                        if let Some(align) = opt_align {
                            open_tag.push_str(&format!(" class=\"sorane-align-{align}\""));
                        }
                        open_tag.push('>');
                        let content = text[..strip_start].to_owned();
                        events[open] = html(open_tag);
                        events[prev] = Event::Text(content.into());
                    }
                }
                paragraph = None;
            }
            Event::Text(text) if literal_depth == 0 && text.contains("{{seq:") => {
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

    let mut output = Vec::with_capacity(events.len());
    literal_depth = 0;
    let mut link_depth = 0usize;
    for event in std::mem::take(events) {
        match &event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. }) => literal_depth += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image) => {
                literal_depth = literal_depth.saturating_sub(1);
            }
            Event::Start(Tag::Link { .. }) => link_depth += 1,
            Event::End(TagEnd::Link) => link_depth = link_depth.saturating_sub(1),
            Event::Text(text) if literal_depth == 0 && text.contains("{{ref:") => {
                let mut cursor = 0usize;
                let mut matched = false;
                for captures in REFERENCE.captures_iter(text) {
                    matched = true;
                    let whole = captures.get(0).unwrap();
                    if whole.start() > cursor {
                        output.push(Event::Text(text[cursor..whole.start()].to_owned().into()));
                    }
                    let id = &captures[1];
                    let replacement = match numbers.get(id) {
                        Some(number) if link_depth > 0 => format!("<span>{number}</span>"),
                        Some(number) => format!("<a href=\"#{id}\">{number}</a>"),
                        None => format!(
                            "<span class=\"unresolved-reference\">{}</span>",
                            escape(whole.as_str())
                        ),
                    };
                    output.push(html(replacement));
                    cursor = whole.end();
                }
                if matched {
                    if cursor < text.len() {
                        output.push(Event::Text(text[cursor..].to_owned().into()));
                    }
                    continue;
                }
            }
            _ => {}
        }
        output.push(event);
    }
    *events = output;
}

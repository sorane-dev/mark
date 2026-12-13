// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use pulldown_cmark::{Event, Tag, TagEnd};

use crate::{
    Heading,
    inline::{SpannedEvent, escape, html},
};

pub(crate) fn valid_label(label: &str) -> bool {
    label.len() <= 40
        && label
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && label
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
}

pub(crate) fn heading_label<'a>(events: &[SpannedEvent<'_>], source: &'a str) -> Option<&'a str> {
    let [
        (Event::Start(Tag::Paragraph), range),
        (Event::Text(_), _),
        (Event::End(TagEnd::Paragraph), _),
        (Event::Start(Tag::Heading { .. }), _),
        ..,
    ] = events
    else {
        return None;
    };
    let label = source[range.clone()]
        .trim()
        .strip_prefix('(')?
        .strip_suffix(")=")?;
    valid_label(label).then_some(label)
}

pub(crate) struct Target<'a> {
    kind: Kind,
    pub(crate) target: &'a str,
    pub(crate) label: &'a str,
}

#[derive(Clone, Copy)]
enum Kind {
    Label,
    Heading,
}

impl<'a> Target<'a> {
    pub(crate) fn role(body: &'a str) -> Option<Self> {
        let (label, target) = body.trim().strip_suffix('>')?.rsplit_once('<')?;
        let (label, target) = (label.trim(), target.trim());
        (!label.is_empty() && valid_label(target)).then_some(Self {
            kind: Kind::Label,
            target,
            label,
        })
    }

    pub(crate) fn wiki(source: &'a str) -> Option<Self> {
        let body = source.strip_prefix("[[#")?.strip_suffix("]]")?;
        let (target, label) = body.split_once('|').unwrap_or((body, body));
        let (target, label) = (target.trim(), label.trim());
        (!target.is_empty() && !label.is_empty()).then_some(Self {
            kind: Kind::Heading,
            target,
            label,
        })
    }
}

pub(crate) fn role_prefix(source: &str) -> bool {
    let Some(prefix) = source.strip_suffix("{ref}") else {
        return false;
    };
    prefix
        .as_bytes()
        .iter()
        .rev()
        .take_while(|&&ch| ch == b'\\')
        .count()
        % 2
        == 0
}

pub(crate) struct Pending {
    index: usize,
    kind: Kind,
    target: String,
    label: String,
}

impl Pending {
    pub(crate) fn new(index: usize, target: Target<'_>) -> Self {
        Self {
            index,
            kind: target.kind,
            target: target.target.to_owned(),
            label: target.label.to_owned(),
        }
    }
}

pub(crate) fn resolve(
    events: &mut [Event<'_>],
    headings: &[Heading],
    labels: &HashMap<String, usize>,
    links: Vec<Pending>,
) {
    let by_id: HashMap<_, _> = headings
        .iter()
        .map(|heading| (heading.id.as_str(), heading))
        .collect();
    let mut by_title = HashMap::new();
    for heading in headings {
        by_title
            .entry(heading.text.to_lowercase())
            .and_modify(|value| *value = None)
            .or_insert(Some(heading));
    }

    for link in links {
        let exact = by_id.get(link.target.as_str()).copied();
        let heading = match link.kind {
            Kind::Label if labels.get(&link.target).is_some_and(|&count| count > 1) => None,
            Kind::Label => exact,
            Kind::Heading => {
                exact.or_else(|| by_title.get(&link.target.to_lowercase()).copied().flatten())
            }
        };
        if let Some(heading) = heading {
            events[link.index] = html(format!(
                "<a href=\"#{}\">{}</a>",
                escape(&heading.id),
                escape(&link.label),
            ));
        }
    }
}

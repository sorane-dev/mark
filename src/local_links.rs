// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use pulldown_cmark::{Event, Tag, TagEnd};

use crate::{
    Heading, RenderOptions,
    inline::{SpannedEvent, escape, html, safe_url},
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
    Note,
}

impl<'a> Target<'a> {
    pub(crate) fn is_heading(&self) -> bool {
        matches!(self.kind, Kind::Heading)
    }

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
        let body = source.strip_prefix("[[")?.strip_suffix("]]")?;
        let (target, label) = body.split_once('|').unwrap_or((body, body));
        let target = target.trim();
        let (kind, target) = if let Some(heading) = target.strip_prefix('#') {
            (Kind::Heading, heading.trim())
        } else {
            (Kind::Note, target)
        };
        let label = label.trim().strip_prefix('#').unwrap_or(label.trim());
        (!target.is_empty() && !label.is_empty()).then_some(Self {
            kind,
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
    offset: usize,
    kind: Kind,
    target: String,
    label: String,
}

impl Pending {
    pub(crate) fn new(index: usize, target: Target<'_>, offset: usize) -> Self {
        Self {
            index,
            offset,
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
    directives: &HashMap<String, Option<String>>,
    links: Vec<Pending>,
    options: &RenderOptions,
) -> Vec<usize> {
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

    let mut unsafe_offsets = Vec::new();
    for link in links {
        let exact = by_id.get(link.target.as_str()).copied();
        let href = match link.kind {
            Kind::Label
                if labels.get(&link.target).is_some_and(|&count| count > 1)
                    || (labels.contains_key(&link.target)
                        && directives.contains_key(&link.target)) =>
            {
                None
            }
            Kind::Label => directives.get(&link.target).map_or_else(
                || exact.map(|heading| format!("#{}", heading.id)),
                |id| id.as_ref().map(|id| format!("#{id}")),
            ),
            Kind::Heading => exact
                .or_else(|| by_title.get(&link.target.to_lowercase()).copied().flatten())
                .map(|heading| format!("#{}", heading.id)),
            Kind::Note => match note_href(&link.target, options) {
                NoteHref::Found(href) => Some(href),
                NoteHref::Unsafe => {
                    unsafe_offsets.push(link.offset);
                    None
                }
                NoteHref::Missing => None,
            },
        };
        if let Some(href) = href {
            events[link.index] = html(format!(
                "<a href=\"{}\">{}</a>",
                escape(&href),
                escape(&link.label)
            ));
        }
    }
    unsafe_offsets
}

enum NoteHref {
    Found(String),
    Missing,
    Unsafe,
}

fn note_href(target: &str, options: &RenderOptions) -> NoteHref {
    let (note, section) = target
        .split_once('#')
        .map_or((target, None), |(note, part)| (note, Some(part)));
    let raw_note = note.trim();
    let name = raw_note.to_lowercase();
    let key = name.strip_suffix(".md").unwrap_or(&name);
    let destination = options
        .note_links
        .get(key)
        .or_else(|| options.note_links.get(raw_note))
        .or_else(|| {
            options
                .note_links
                .iter()
                .find(|(k, _)| {
                    let k_low = k.trim().to_lowercase();
                    k_low.strip_suffix(".md").unwrap_or(&k_low) == key
                })
                .map(|(_, v)| v)
        });
    let Some(destination) = destination else {
        return NoteHref::Missing;
    };
    if !safe_url(&destination.href, false) {
        return NoteHref::Unsafe;
    }
    match section {
        None => NoteHref::Found(destination.href.clone()),
        Some(section) => {
            let section = section.trim();
            let Some(anchor) = destination
                .headings
                .get(section)
                .or_else(|| destination.headings.get(&section.to_lowercase()))
            else {
                return NoteHref::Missing;
            };
            let base_href = destination
                .href
                .split_once('#')
                .map_or(destination.href.as_str(), |(base, _)| base);
            NoteHref::Found(format!("{base_href}#{anchor}"))
        }
    }
}

pub(crate) enum WikiImage {
    Resolved(Event<'static>),
    Unresolved,
    UnsafeUrl,
}

pub(crate) fn wiki_image(source: &str, options: &RenderOptions) -> WikiImage {
    let Some(body) = source
        .strip_prefix("![[")
        .and_then(|s| s.strip_suffix("]]"))
    else {
        return WikiImage::Unresolved;
    };
    let (path, size) = body
        .split_once('|')
        .map_or((body, None), |(path, size)| (path, Some(size)));
    let path = path.trim();
    let Some(url) = options.image_links.get(path) else {
        return WikiImage::Unresolved;
    };
    if !safe_url(url, true) {
        return WikiImage::UnsafeUrl;
    }
    let mut attributes = String::new();
    if let Some(size) = size {
        use std::fmt::Write;
        let (width, height) = size
            .trim()
            .split_once('x')
            .map_or((size.trim(), None), |(w, h)| (w, Some(h)));
        let parse = |dimension: &str| {
            dimension
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=10_000).contains(n))
        };
        let Some(w) = parse(width) else {
            return WikiImage::Unresolved;
        };
        write!(attributes, " width=\"{w}\"").unwrap();
        if let Some(height) = height {
            let Some(h) = parse(height) else {
                return WikiImage::Unresolved;
            };
            write!(attributes, " height=\"{h}\"").unwrap();
        }
    }
    let alt = path.rsplit('/').next().unwrap_or(path);
    WikiImage::Resolved(html(format!(
        "<img src=\"{}\" alt=\"{}\"{attributes}>",
        escape(url),
        escape(alt)
    )))
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{HashMap, HashSet};

use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};

use crate::{
    HeadingIds, RenderOptions,
    citations::Citations,
    crossrefs::CrossRefs,
    inline::{Span, SpannedEvent, TextRun},
    local_links,
    notes::{NOTE_PREFIX, REFERENCE_PREFIX},
};

pub(crate) struct Term<'a> {
    pub(crate) id: &'a str,
    pub(crate) label: &'a str,
    pub(super) entry: Option<&'a crate::GlossaryTerm>,
}

impl<'a> Term<'a> {
    pub(crate) fn read(raw: &'a str, options: &'a RenderOptions) -> Option<Self> {
        let term = raw.strip_prefix("[[term:")?.strip_suffix("]]")?;
        let (id, label) = term
            .split_once('|')
            .map_or((term, None), |(id, label)| (id, Some(label)));
        let id = id.trim();
        if id.is_empty() {
            return None;
        }
        let entry = options.glossary.get(id);
        let label = label
            .filter(|label| !label.is_empty())
            .or(entry.map(|entry| entry.title.as_str()))
            .unwrap_or(id);
        Some(Self { id, label, entry })
    }
}

pub(crate) fn heading_text(
    mut events: &[SpannedEvent<'_>],
    source: &str,
    options: &RenderOptions,
    crossrefs: &CrossRefs,
    citations: &Citations,
) -> String {
    let mut text = String::new();
    let mut literal = 0usize;
    while let Some(((event, _), tail)) = events.split_first() {
        match event {
            Event::End(TagEnd::Heading(_)) => break,
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => literal += 1,
            Event::End(TagEnd::Link | TagEnd::Image) => literal -= 1,
            Event::Text(_) => {
                let (run, count) = TextRun::read(events, source);
                for span in run.spans() {
                    let label = match span {
                        Span::Citation(raw, _) if literal == 0 && citations.declared => {
                            text.push_str(&citations.format(raw, false).0);
                            continue;
                        }
                        Span::NarrativeCitation(raw)
                            if literal == 0
                                && citations.declared
                                && citations.contains_key(&raw[1..]) =>
                        {
                            text.push_str(&citations.format_narrative(&raw[1..], false));
                            continue;
                        }
                        Span::CrossRef(raw, _) if literal == 0 => {
                            crossrefs.label(&raw[1..]).unwrap_or(raw)
                        }
                        Span::Term(raw, _) => {
                            Term::read(raw, options).map_or(raw, |term| term.label)
                        }
                        Span::EntityRef(raw, _) => crate::inline::EntityRef::parse(raw)
                            .map_or(raw, |er| er.label.unwrap_or(er.id)),
                        _ => span.text(),
                    };
                    text.push_str(label);
                }
                events = &events[count..];
                continue;
            }
            Event::Code(code) | Event::InlineMath(code) | Event::DisplayMath(code) => {
                text.push_str(code)
            }
            Event::SoftBreak | Event::HardBreak => text.push(' '),
            _ => {}
        }
        events = tail;
    }
    text.trim().to_owned()
}

/// Fences can be rendered in isolation (or reused from a cache). Allocate
/// their row anchors only when assembling the surrounding document.
pub(super) struct TraceabilityAnchors {
    next: HashMap<String, usize>,
}

impl TraceabilityAnchors {
    pub(super) fn new(normalized: &crate::myst::Normalized<'_>) -> Self {
        // A definition owns the public fragment even if the matrix comes first.
        let next = normalized
            .requirements
            .iter()
            .map(|req| {
                (
                    crate::analysis::spec_extract::entity_anchor_id("requirement", &req.id),
                    1,
                )
            })
            .collect();
        Self { next }
    }

    pub(super) fn assign(&mut self, markup: String, used: &mut HashSet<String>) -> String {
        // Match only the opening tags emitted by the table and tree views.
        // Ignore links, escaped source previews and all other attributes.
        static ENTRY: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            regex::Regex::new(
                r#"(?:<tr|<details class="spec-entry") id="(req-[\p{Alphabetic}\p{N}_.-]+)""#,
            )
            .expect("traceability entry pattern")
        });
        let mut out = String::new();
        let mut start = 0;
        for captures in ENTRY.captures_iter(&markup) {
            let id = captures.get(1).expect("entry id");
            let ordinal = self.next.entry(id.as_str().to_owned()).or_default();
            if *ordinal == 0 {
                *ordinal = 1;
                continue;
            }
            let replacement = loop {
                let candidate = format!("trace-{}-{ordinal}", id.as_str());
                *ordinal += 1;
                if used.insert(candidate.clone()) {
                    break candidate;
                }
            };
            out.push_str(&markup[start..id.start()]);
            out.push_str(&replacement);
            start = id.end();
        }
        if start == 0 {
            return markup;
        }
        out.push_str(&markup[start..]);
        out
    }
}

pub(crate) struct Anchors {
    policy: HeadingIds,
    pub(crate) used: HashSet<String>,
    pub(crate) explicit: HashSet<String>,
    suffix: HashMap<String, usize>,
}

impl Anchors {
    pub(crate) fn new(
        events: &[SpannedEvent<'_>],
        source: &str,
        normalized: &crate::myst::Normalized<'_>,
        policy: HeadingIds,
    ) -> Self {
        let explicit = events
            .iter()
            .filter_map(|(event, _)| match event {
                Event::Start(Tag::Heading { id: Some(id), .. }) if valid_id(id) => {
                    Some(id.to_string())
                }
                _ => None,
            })
            .chain((0..events.len()).filter_map(|index| {
                local_links::heading_label(&events[index..], source).map(str::to_owned)
            }))
            .chain(
                events
                    .iter()
                    .enumerate()
                    .filter_map(|(index, (event, range))| {
                        let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event
                        else {
                            return None;
                        };
                        if !normalized.is_generated_fence(range.start)
                            || !matches!(info.as_ref(), crate::myst::FIGURE | crate::myst::MATH)
                        {
                            return None;
                        }
                        let mut source = String::new();
                        for (event, _) in &events[index + 1..] {
                            match event {
                                Event::Text(text) => source.push_str(text),
                                Event::End(TagEnd::CodeBlock) => break,
                                _ => {}
                            }
                        }
                        crate::myst::Options::read(&source).label.map(str::to_owned)
                    }),
            )
            .collect();
        Self {
            policy,
            used: HashSet::new(),
            explicit,
            suffix: HashMap::new(),
        }
    }

    pub(crate) fn next(&mut self, id: Option<&str>, text: &str) -> String {
        if let Some(id) = id.filter(|id| valid_id(id))
            && self.used.insert(id.to_owned())
        {
            return id.to_owned();
        }
        let base = id
            .filter(|id| valid_id(id))
            .map_or_else(|| slug(text, self.policy), str::to_owned);
        if !self.explicit.contains(&base) && self.used.insert(base.clone()) {
            return base;
        }
        let count = self
            .suffix
            .entry(base.clone())
            .or_insert(match self.policy {
                HeadingIds::Sites => 1,
                HeadingIds::Docs => 0,
            });
        loop {
            *count += 1;
            let candidate = format!("{base}-{count}");
            if !self.explicit.contains(&candidate) && self.used.insert(candidate.clone()) {
                return candidate;
            }
        }
    }
}

fn reserved_id(id: &str) -> bool {
    id.starts_with(NOTE_PREFIX) || id.starts_with(REFERENCE_PREFIX)
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !reserved_id(id)
        && id
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | ':' | '.'))
}

fn slug(text: &str, policy: HeadingIds) -> String {
    let mut id = match policy {
        HeadingIds::Sites => sites_slug(text),
        HeadingIds::Docs => docs_slug(text),
    };
    // Mark always publishes a usable target, even for punctuation-only headings.
    if id.is_empty() {
        id.push_str("section");
    }
    if reserved_id(&id) {
        id.insert_str(0, "section-");
    }
    id
}

fn docs_slug(text: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;

    let mut id = String::new();
    for cluster in text.to_lowercase().graphemes(true) {
        match cluster.chars().next() {
            Some(' ' | '-') => id.push('-'),
            Some(c) if c.is_alphanumeric() || c == '_' => id.push_str(cluster),
            _ => {}
        }
    }
    id
}

fn sites_slug(text: &str) -> String {
    let mut slug = String::new();
    for ch in text.chars().flat_map(char::to_lowercase) {
        if ch == '-' || ch.is_whitespace() {
            if !slug.is_empty() && !slug.ends_with('-') {
                slug.push('-');
            }
        } else if matches!(ch, 'a'..='z' | '0'..='9' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff66}'..='\u{ff9f}')
        {
            slug.push(ch);
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

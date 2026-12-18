// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, fmt::Write as _};

use pulldown_cmark::{Event, Tag, TagEnd};

use crate::inline::{SpannedEvent, html};

pub(crate) const NOTE_PREFIX: &str = "sorane-fn-";
pub(crate) const REFERENCE_PREFIX: &str = "sorane-fnref-";

#[derive(Default)]
struct Note {
    number: usize,
    emitted: usize,
    ref_count: usize,
    defined: bool,
}

pub(crate) struct Footnotes {
    list: HashMap<String, Note>,
    definitions: Vec<Option<String>>,
    backlinks: Vec<(usize, String)>,
    paged_inline: bool,
}

impl Footnotes {
    pub(crate) fn new(events: &[SpannedEvent<'_>]) -> Self {
        let mut list = HashMap::new();
        // Number the notes by their first reference even when definitions
        // precede the body. Preserve definitions that are never referenced.
        let mut images = 0;
        for (event, _) in events {
            match event {
                Event::Start(Tag::Image { .. }) => images += 1,
                Event::End(TagEnd::Image) => images -= 1,
                _ => {}
            }
            if let Event::FootnoteReference(label) = event
                && images == 0
            {
                let next = list.len() + 1;
                let entry = list.entry(label.to_lowercase()).or_insert_with(|| Note {
                    number: next,
                    ..Note::default()
                });
                entry.ref_count += 1;
            }
        }
        for (event, _) in events {
            if let Event::Start(Tag::FootnoteDefinition(label)) = event {
                let next = list.len() + 1;
                list.entry(label.to_lowercase()).or_insert_with(|| Note {
                    number: next,
                    ..Note::default()
                });
            }
        }
        Self {
            list,
            definitions: Vec::new(),
            backlinks: Vec::new(),
            paged_inline: false,
        }
    }

    pub(crate) fn set_paged_inline(&mut self, enabled: bool) {
        self.paged_inline = enabled;
    }

    pub(crate) fn is_paged_inline(&self) -> bool {
        self.paged_inline
    }

    pub(crate) fn anchor_ids(&self) -> Vec<String> {
        let mut notes: Vec<&Note> = self.list.values().collect();
        notes.sort_unstable_by_key(|note| note.number);
        let mut ids = Vec::new();
        for note in notes {
            ids.push(format!("{NOTE_PREFIX}{}", note.number));
            for r in 1..=note.ref_count {
                ids.push(format!("{REFERENCE_PREFIX}{}-{r}", note.number));
            }
        }
        ids
    }

    pub(crate) fn reference(&mut self, label: &str) -> Event<'static> {
        let note = self
            .list
            .get_mut(&label.to_lowercase())
            .expect("indexed reference");
        note.emitted += 1;
        let Note {
            number, emitted, ..
        } = *note;
        if self.paged_inline {
            return html(format!("<!--sorane-fnref-inline:{number}:{emitted}-->"));
        }
        html(format!(
            "<sup class=\"footnote-reference\"><a href=\"#{NOTE_PREFIX}{number}\" id=\"{REFERENCE_PREFIX}{number}-{emitted}\" role=\"doc-noteref\">{number}</a></sup>"
        ))
    }

    pub(crate) fn start_definition(&mut self, label: &str) -> (Event<'static>, bool) {
        let key = label.to_lowercase();
        let note = self.list.get_mut(&key).expect("indexed definition");
        if note.defined {
            let number = note.number;
            self.definitions.push(None);
            if self.paged_inline {
                return (
                    html(format!("<!--sorane-fndef-start:{number}:dup-->")),
                    true,
                );
            }
            return (
                html("<div class=\"footnote-definition-duplicate\">\n".into()),
                true,
            );
        }
        note.defined = true;
        let number = note.number;
        self.definitions.push(Some(key));
        if self.paged_inline {
            return (html(format!("<!--sorane-fndef-start:{number}-->")), false);
        }
        (
            html(format!(
                "<div class=\"footnote-definition\" id=\"{NOTE_PREFIX}{number}\" role=\"doc-footnote\"><sup class=\"footnote-definition-label\">{number}</sup>"
            )),
            false,
        )
    }

    pub(crate) fn end_definition(&mut self, output_index: usize) -> Event<'static> {
        let popped = self.definitions.pop().expect("balanced footnotes");
        if self.paged_inline {
            return html("<!--sorane-fndef-end-->".into());
        }
        if let Some(key) = popped {
            self.backlinks.push((output_index, key));
        }
        html("</div>\n".into())
    }

    pub(crate) fn link_back(&self, output: &mut [Event<'_>]) {
        // At this point the renderer has encountered every visible reference.
        for (index, key) in &self.backlinks {
            let Note {
                number, emitted, ..
            } = self.list[key];
            let mut closing = String::new();
            for reference in 1..=emitted {
                write!(closing, "<a class=\"footnote-backref\" href=\"#{REFERENCE_PREFIX}{number}-{reference}\" aria-label=\"Back to reference {number}.{reference}\">↩</a>").expect("write to String");
                if reference != emitted {
                    closing.push(' ');
                }
            }
            closing.push_str("</div>\n");
            output[*index] = html(closing);
        }
    }

    pub(crate) fn apply_inline_paged(&self, output: &mut Vec<Event<'_>>) {
        const PREFIX: &str = "<!--sorane-fnref-inline:";
        const SUFFIX: &str = "-->";

        // Pass 1: extract inner events between paired start/end definition markers.
        let mut def_html: HashMap<usize, String> = HashMap::new();
        let mut kept: Vec<Event<'_>> = Vec::with_capacity(output.len());
        let mut active: Option<(usize, bool, Vec<Event<'_>>)> = None;

        for ev in std::mem::take(output) {
            if let Event::Html(ref raw) | Event::InlineHtml(ref raw) = ev {
                if let Some(rest) = raw
                    .strip_prefix("<!--sorane-fndef-start:")
                    .and_then(|s| s.strip_suffix(SUFFIX))
                {
                    let mut parts = rest.split(':');
                    let num = parts
                        .next()
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(0);
                    let dup = parts.next() == Some("dup");
                    active = Some((num, dup, Vec::new()));
                    continue;
                }
                if raw.as_ref() == "<!--sorane-fndef-end-->" {
                    if let Some((num, dup, inner)) = active.take()
                        && !dup
                    {
                        let mut rendered = String::new();
                        pulldown_cmark::html::push_html(&mut rendered, inner.into_iter());
                        let inline_body = flatten_footnote_to_phrasing(&rendered);
                        def_html.insert(num, inline_body);
                    }
                    continue;
                }
            }
            if let Some((_, _, ref mut buf)) = active {
                buf.push(ev);
            } else {
                kept.push(ev);
            }
        }
        if let Some((num, dup, inner)) = active.take()
            && !dup
        {
            let mut rendered = String::new();
            pulldown_cmark::html::push_html(&mut rendered, inner.into_iter());
            def_html.insert(num, flatten_footnote_to_phrasing(&rendered));
        }

        // Pass 2: substitute inline footnote references.
        for ev in &mut kept {
            if let Event::Html(raw) | Event::InlineHtml(raw) = ev
                && let Some(rest) = raw
                    .strip_prefix(PREFIX)
                    .and_then(|s| s.strip_suffix(SUFFIX))
            {
                let mut parts = rest.split(':');
                let (Some(num_s), Some(emitted_s)) = (parts.next(), parts.next()) else {
                    continue;
                };
                let (Ok(number), Ok(emitted)) =
                    (num_s.parse::<usize>(), emitted_s.parse::<usize>())
                else {
                    continue;
                };
                if let Some(body) = def_html.get(&number) {
                    if emitted == 1 {
                        *ev = html(format!(
                            "<span class=\"footnote\" id=\"{NOTE_PREFIX}{number}\" role=\"doc-footnote\">{body}</span>"
                        ));
                    } else {
                        *ev = html(format!(
                            "<span class=\"footnote\" role=\"doc-footnote\">{body}</span>"
                        ));
                    }
                } else {
                    *ev = html(format!(
                        "<sup class=\"footnote-reference\"><a href=\"#{NOTE_PREFIX}{number}\" id=\"{REFERENCE_PREFIX}{number}-{emitted}\" role=\"doc-noteref\">{number}</a></sup>"
                    ));
                }
            }
        }

        *output = kept;
    }
}

fn flatten_footnote_to_phrasing(raw_html: &str) -> String {
    let trimmed = raw_html.trim();
    if let Some(inner) = trimmed
        .strip_prefix("<p>")
        .and_then(|s| s.strip_suffix("</p>"))
    {
        return inner
            .replace("</p>\n<p>", "<br>")
            .replace("</p><p>", "<br>");
    }
    trimmed.to_owned()
}

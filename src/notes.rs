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
        }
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
        html(format!(
            "<sup class=\"footnote-reference\"><a href=\"#{NOTE_PREFIX}{number}\" id=\"{REFERENCE_PREFIX}{number}-{emitted}\" role=\"doc-noteref\">{number}</a></sup>"
        ))
    }

    pub(crate) fn start_definition(&mut self, label: &str) -> (Event<'static>, bool) {
        let key = label.to_lowercase();
        let note = self.list.get_mut(&key).expect("indexed definition");
        if note.defined {
            self.definitions.push(None);
            return (
                html("<div class=\"footnote-definition-duplicate\">\n".into()),
                true,
            );
        }
        note.defined = true;
        let number = note.number;
        self.definitions.push(Some(key));
        (
            html(format!(
                "<div class=\"footnote-definition\" id=\"{NOTE_PREFIX}{number}\" role=\"doc-footnote\"><sup class=\"footnote-definition-label\">{number}</sup>"
            )),
            false,
        )
    }

    pub(crate) fn end_definition(&mut self, output_index: usize) -> Event<'static> {
        if let Some(key) = self.definitions.pop().expect("balanced footnotes") {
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
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, fmt::Write as _};

use pulldown_cmark::{Event, Tag, TagEnd};

use crate::inline::{SpannedEvent, html};

pub(crate) const NOTE_PREFIX: &str = "sorane-fn-";
pub(crate) const REFERENCE_PREFIX: &str = "sorane-fnref-";
pub(crate) const ENDNOTE_PREFIX: &str = "sorane-en-";
pub(crate) const ENDNOTE_REF_PREFIX: &str = "sorane-enref-";

fn is_endnote_label(label: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    lower
        .strip_prefix("en-")
        .is_some_and(|rest| !rest.is_empty())
}

pub(crate) fn is_sidenote_label(label: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    lower
        .strip_prefix("sn-")
        .is_some_and(|rest| !rest.is_empty())
}

pub(crate) fn footnote_stream_for_label(label: &str) -> Option<String> {
    let lower = label.to_ascii_lowercase();
    if lower.strip_prefix("norm-").is_some_and(|r| !r.is_empty()) {
        return Some("normative".to_owned());
    }
    if lower.strip_prefix("note-").is_some_and(|r| !r.is_empty()) {
        return Some("note".to_owned());
    }
    if lower.strip_prefix("ed-").is_some_and(|r| !r.is_empty()) {
        return Some("editorial".to_owned());
    }
    if let Some(rest) = lower.strip_prefix("stream-")
        && let Some((name, suffix)) = rest.split_once('-')
        && !name.is_empty()
        && name.len() <= 24
        && !suffix.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    {
        return Some(name.to_owned());
    }
    None
}

#[derive(Default)]
struct Note {
    number: usize,
    emitted: usize,
    ref_count: usize,
    defined: bool,
    endnote: bool,
    sidenote: bool,
    stream: Option<String>,
}

pub(crate) struct Footnotes {
    list: HashMap<String, Note>,
    definitions: Vec<(Option<String>, bool)>,
    backlinks: Vec<(usize, String)>,
    paged_inline: bool,
}

impl Footnotes {
    pub(crate) fn new(events: &[SpannedEvent<'_>]) -> Self {
        fn allocate<'a>(
            map: &'a mut HashMap<String, Note>,
            fn_count: &mut usize,
            en_count: &mut usize,
            label: &str,
        ) -> &'a mut Note {
            let key = label.to_lowercase();
            let endnote = is_endnote_label(&key);
            let sidenote = !endnote && is_sidenote_label(&key);
            let stream = if endnote || sidenote {
                None
            } else {
                footnote_stream_for_label(&key)
            };
            map.entry(key).or_insert_with(|| {
                let number = if endnote {
                    *en_count += 1;
                    *en_count
                } else {
                    *fn_count += 1;
                    *fn_count
                };
                Note {
                    number,
                    endnote,
                    sidenote,
                    stream,
                    ..Note::default()
                }
            })
        }

        let mut list: HashMap<String, Note> = HashMap::new();
        let mut fn_count = 0usize;
        let mut en_count = 0usize;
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
                let entry = allocate(&mut list, &mut fn_count, &mut en_count, label);
                entry.ref_count += 1;
            }
        }
        for (event, _) in events {
            if let Event::Start(Tag::FootnoteDefinition(label)) = event {
                let _ = allocate(&mut list, &mut fn_count, &mut en_count, label);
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
        notes.sort_unstable_by_key(|note| (note.endnote, note.number));
        let mut ids = Vec::new();
        for note in notes {
            let (prefix, ref_prefix) = if note.endnote {
                (ENDNOTE_PREFIX, ENDNOTE_REF_PREFIX)
            } else {
                (NOTE_PREFIX, REFERENCE_PREFIX)
            };
            ids.push(format!("{prefix}{}", note.number));
            for r in 1..=note.ref_count {
                ids.push(format!("{ref_prefix}{}-{r}", note.number));
            }
        }
        ids
    }

    pub(crate) fn lookup_info(&self, label: &str) -> Option<(usize, String)> {
        let key = label.to_lowercase();
        let note = self.list.get(&key)?;
        let prefix = if note.endnote {
            ENDNOTE_PREFIX
        } else {
            NOTE_PREFIX
        };
        Some((note.number, format!("{prefix}{}", note.number)))
    }

    pub(crate) fn reference(&mut self, label: &str) -> Event<'static> {
        let note = self
            .list
            .get_mut(&label.to_lowercase())
            .expect("indexed reference");
        note.emitted += 1;
        let number = note.number;
        let emitted = note.emitted;
        let endnote = note.endnote;
        if endnote {
            return html(format!(
                "<sup class=\"endnote-reference\"><a href=\"#{ENDNOTE_PREFIX}{number}\" id=\"{ENDNOTE_REF_PREFIX}{number}-{emitted}\" role=\"doc-noteref\">{number}</a></sup>"
            ));
        }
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
        let endnote = note.endnote;
        let sidenote = note.sidenote;
        let stream = note.stream.clone();
        if note.defined {
            let number = note.number;
            self.definitions.push((None, endnote));
            if self.paged_inline {
                let tag = if endnote {
                    "sorane-endef-start"
                } else {
                    "sorane-fndef-start"
                };
                return (html(format!("<!--{tag}:{number}:dup-->")), true);
            }
            return (
                html("<div class=\"footnote-definition-duplicate\">\n".into()),
                true,
            );
        }
        note.defined = true;
        let number = note.number;
        self.definitions.push((Some(key), endnote));
        if endnote {
            if self.paged_inline {
                return (html(format!("<!--sorane-endef-start:{number}-->")), false);
            }
            return (
                html(format!(
                    "<div class=\"endnote-definition\" id=\"{ENDNOTE_PREFIX}{number}\" role=\"doc-endnote\"><sup class=\"endnote-definition-label\">{number}</sup>"
                )),
                false,
            );
        }
        if self.paged_inline {
            return (html(format!("<!--sorane-fndef-start:{number}-->")), false);
        }
        let extra_class = if sidenote { " sorane-sidenote-def" } else { "" };
        let stream_attr = stream
            .as_deref()
            .map(|s| format!(" data-footnote-stream=\"{s}\""))
            .unwrap_or_default();
        (
            html(format!(
                "<div class=\"footnote-definition{extra_class}\" id=\"{NOTE_PREFIX}{number}\" role=\"doc-footnote\"{stream_attr}><sup class=\"footnote-definition-label\">{number}</sup>"
            )),
            false,
        )
    }

    pub(crate) fn end_definition(&mut self, output_index: usize) -> Event<'static> {
        let (popped, endnote) = self.definitions.pop().expect("balanced footnotes");
        if self.paged_inline {
            let marker = if endnote {
                "<!--sorane-endef-end-->"
            } else {
                "<!--sorane-fndef-end-->"
            };
            return html(marker.into());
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
                number,
                emitted,
                endnote,
                ..
            } = self.list[key];
            let ref_prefix = if endnote {
                ENDNOTE_REF_PREFIX
            } else {
                REFERENCE_PREFIX
            };
            let mut closing = String::new();
            for reference in 1..=emitted {
                write!(closing, "<a class=\"footnote-backref\" href=\"#{ref_prefix}{number}-{reference}\" aria-label=\"Back to reference {number}.{reference}\">↩</a>").expect("write to String");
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

        // Pass 1: extract inner events between paired footnote/endnote definition markers.
        let mut def_html: HashMap<usize, String> = HashMap::new();
        let mut endnote_defs: Vec<(usize, String)> = Vec::new();
        let mut kept: Vec<Event<'_>> = Vec::with_capacity(output.len());
        let mut active: Option<(usize, bool, bool, Vec<Event<'_>>)> = None;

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
                    active = Some((num, dup, false, Vec::new()));
                    continue;
                }
                if let Some(rest) = raw
                    .strip_prefix("<!--sorane-endef-start:")
                    .and_then(|s| s.strip_suffix(SUFFIX))
                {
                    let mut parts = rest.split(':');
                    let num = parts
                        .next()
                        .and_then(|s| s.parse::<usize>().ok())
                        .unwrap_or(0);
                    let dup = parts.next() == Some("dup");
                    active = Some((num, dup, true, Vec::new()));
                    continue;
                }
                if raw.as_ref() == "<!--sorane-fndef-end-->"
                    || raw.as_ref() == "<!--sorane-endef-end-->"
                {
                    if let Some((num, dup, endnote, inner)) = active.take()
                        && !dup
                    {
                        let mut rendered = String::new();
                        pulldown_cmark::html::push_html(&mut rendered, inner.into_iter());
                        if endnote {
                            endnote_defs.push((num, rendered));
                        } else {
                            let inline_body = flatten_footnote_to_phrasing(&rendered);
                            def_html.insert(num, inline_body);
                        }
                    }
                    continue;
                }
            }
            if let Some((_, _, _, ref mut buf)) = active {
                buf.push(ev);
            } else {
                kept.push(ev);
            }
        }
        if let Some((num, dup, endnote, inner)) = active.take()
            && !dup
        {
            let mut rendered = String::new();
            pulldown_cmark::html::push_html(&mut rendered, inner.into_iter());
            if endnote {
                endnote_defs.push((num, rendered));
            } else {
                def_html.insert(num, flatten_footnote_to_phrasing(&rendered));
            }
        }

        // Pass 2: substitute inline footnote references.
        let note_meta: HashMap<usize, (bool, Option<&str>)> = self
            .list
            .values()
            .filter(|n| !n.endnote)
            .map(|n| (n.number, (n.sidenote, n.stream.as_deref())))
            .collect();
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
                    let (is_sidenote, stream) =
                        note_meta.get(&number).copied().unwrap_or((false, None));
                    let class = if is_sidenote {
                        "sorane-sidenote"
                    } else {
                        "footnote"
                    };
                    let stream_attr = stream
                        .map(|s| format!(" data-footnote-stream=\"{s}\""))
                        .unwrap_or_default();
                    if emitted == 1 {
                        *ev = html(format!(
                            "<span class=\"{class}\" id=\"{NOTE_PREFIX}{number}\" role=\"doc-footnote\"{stream_attr}>{body}</span>"
                        ));
                    } else {
                        *ev = html(format!(
                            "<span class=\"{class}\" role=\"doc-footnote\"{stream_attr}>{body}</span>"
                        ));
                    }
                } else {
                    *ev = html(format!(
                        "<sup class=\"footnote-reference\"><a href=\"#{NOTE_PREFIX}{number}\" id=\"{REFERENCE_PREFIX}{number}-{emitted}\" role=\"doc-noteref\">{number}</a></sup>"
                    ));
                }
            }
        }

        if !endnote_defs.is_empty() {
            endnote_defs.sort_unstable_by_key(|(num, _)| *num);
            let emitted_by_num: HashMap<usize, usize> = self
                .list
                .values()
                .filter(|note| note.endnote)
                .map(|note| (note.number, note.emitted))
                .collect();
            let mut section =
                String::from("<section class=\"sorane-endnotes\" role=\"doc-endnotes\">\n");
            for (number, body) in endnote_defs {
                write!(
                    section,
                    "<div class=\"endnote-definition\" id=\"{ENDNOTE_PREFIX}{number}\" role=\"doc-endnote\"><sup class=\"endnote-definition-label\">{number}</sup>\n{body}"
                )
                .expect("write to String");
                let emitted = emitted_by_num.get(&number).copied().unwrap_or(0);
                for reference in 1..=emitted {
                    write!(
                        section,
                        "<a class=\"footnote-backref\" href=\"#{ENDNOTE_REF_PREFIX}{number}-{reference}\" aria-label=\"Back to reference {number}.{reference}\">↩</a>"
                    )
                    .expect("write to String");
                    if reference != emitted {
                        section.push(' ');
                    }
                }
                section.push_str("</div>\n");
            }
            section.push_str("</section>\n");
            kept.push(html(section));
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

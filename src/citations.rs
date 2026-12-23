// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{HashMap, HashSet};

use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};

use crate::{
    Diagnostic, DiagnosticKind, Metadata, RenderOptions, bibliography,
    inline::{Span, SpannedEvent, TextRun, escape},
};

#[derive(Clone, Copy, Default, PartialEq)]
enum Style {
    #[default]
    Numeric,
    AuthorYear,
    Sist,
}

pub(crate) struct Input {
    pub(crate) offset: usize,
    pub(crate) event_start: Option<usize>,
    pub(crate) info: String,
    pub(crate) source: String,
    external: bool,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) inputs: Vec<Input>,
    style: Style,
    pub(crate) cited: Vec<String>,
    preview: bool,
    missing_external: bool,
}

impl Plan {
    // Both native rendering and the split Wasm loader use the selected event
    // stream. Raw examples and hidden editions must never trigger a module load.
    pub(crate) fn new(
        events: &[SpannedEvent<'_>],
        source: &str,
        metadata: Option<&Metadata>,
        options: &RenderOptions,
        original: impl Fn(usize) -> usize,
    ) -> Self {
        let field = |key| metadata?.values.get(key)?.as_str();
        let style = match field("citation_style")
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "apa" => Style::AuthorYear,
            "sist02" | "sist-02" | "sist" => Style::Sist,
            _ => Style::Numeric,
        };
        let mut plan = Self {
            style,
            ..Self::default()
        };
        if source.contains("[@") {
            plan.cited = cited_keys(events, source);
        }
        for (index, (event, range)) in events.iter().enumerate() {
            let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event else {
                continue;
            };
            let mut words = info.split_whitespace();
            let lang = words.next().unwrap_or_default();
            if lang == bibliography::LEGACY && source[..range.start].trim().is_empty() {
                return Self::default();
            }
            if !bibliography::is_academic_fence(lang) {
                continue;
            }
            let info = match words.next() {
                Some("preview") if lang != "bib" && source[..range.start].trim().is_empty() => {
                    plan.preview = true;
                    info.to_string()
                }
                None if !plan.cited.is_empty() => preview_info(lang),
                _ => continue,
            };
            let mut content = String::new();
            for (event, _) in &events[index + 1..] {
                match event {
                    Event::Text(text) => content.push_str(text),
                    Event::End(TagEnd::CodeBlock) => break,
                    _ => {}
                }
            }
            plan.inputs.push(Input {
                offset: original(range.start),
                event_start: Some(range.start),
                info,
                source: content,
                external: false,
            });
            if plan.preview {
                break;
            }
        }
        if !plan.preview
            && !plan.cited.is_empty()
            && let Some(path) = field("bibliography")
        {
            let language = match path
                .rsplit('.')
                .next()
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("bib" | "bibtex") => Some("bibtex"),
                Some("json") => Some("csl-json"),
                _ => None,
            };
            if let (Some(lang), Some(text)) = (language, options.bibliographies.get(path)) {
                // Front matter precedes all real fences. Offset zero belongs to
                // the declaration and is never an offset in the host's file.
                plan.inputs.insert(
                    0,
                    Input {
                        offset: 0,
                        event_start: None,
                        info: preview_info(lang),
                        source: text.clone(),
                        external: true,
                    },
                );
            } else {
                plan.missing_external = true;
            }
        }
        if style == Style::AuthorYear {
            for input in &mut plan.inputs {
                input.info.push_str(" citation=apa");
            }
        }
        plan
    }

    pub(crate) fn load(
        self,
        mut render: impl FnMut(&Input) -> Option<Result<String, crate::FenceError>>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Citations {
        let mut result = Citations {
            style: self.style,
            declared: self.missing_external || !self.inputs.is_empty(),
            auto_heading: !self.preview,
            ..Citations::default()
        };
        if self.missing_external {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::InvalidBibliography,
                offset: 0,
                message: Some(
                    "referenced bibliography file is missing from RenderOptions.bibliographies"
                        .into(),
                ),
            });
        }
        let mut records = HashMap::new();
        let mut order = self.cited;
        for input in self.inputs {
            let rendered = match render(&input) {
                Some(Ok(html)) => bibliography::read_rendered(&html),
                Some(Err(err)) => {
                    diagnostics.push(Diagnostic {
                        kind: if input.external {
                            DiagnosticKind::InvalidBibliography
                        } else {
                            DiagnosticKind::InvalidFence
                        },
                        offset: input.offset,
                        message: Some(err.to_string()),
                    });
                    continue;
                }
                None => None,
            };
            let Some(entries) = rendered else {
                diagnostics.push(Diagnostic {
                    kind: if input.external {
                        DiagnosticKind::InvalidBibliography
                    } else {
                        DiagnosticKind::InvalidFence
                    },
                    offset: input.offset,
                    message: Some("bibliography source produced no entries".into()),
                });
                continue;
            };
            if let Some(pos) = input.event_start {
                result.consumed.insert(pos);
            }
            if self.preview {
                order = entries.iter().map(|entry| entry.id.clone()).collect();
            }
            for entry in entries {
                let id = entry.id.clone();
                if records.insert(id.clone(), Some(entry)).is_some() {
                    records.insert(id.clone(), None);
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::InvalidBibliography,
                        offset: input.offset,
                        message: Some(format!("duplicate bibliography entry {id:?}")),
                    });
                }
            }
        }
        for id in order {
            let Some(Some(entry)) = records.remove(&id) else {
                continue;
            };
            let n = result.entries.len() + 1;
            let label = match self.style {
                Style::Numeric => n.to_string(),
                Style::Sist => format!("{n})"),
                Style::AuthorYear => entry.author_year.unwrap_or_else(|| format!("{id}, n.d.")),
            };
            result.labels.insert(id.clone(), label);
            result.entries.push((id, entry.description));
        }
        result
    }
}

fn preview_info(language: &str) -> String {
    if language == "csl-json" {
        "csl-json preview"
    } else {
        "bibtex preview"
    }
    .into()
}

fn cited_keys(mut events: &[SpannedEvent<'_>], source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let mut literal = 0usize;
    while let Some(((event, _), rest)) = events.split_first() {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. } | Tag::Link { .. }) => literal += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image | TagEnd::Link) => literal -= 1,
            Event::Text(_) if literal == 0 => {
                let (run, count) = TextRun::read(events, source);
                for span in run.spans() {
                    if let Span::Citation(raw, _) = span {
                        keys.extend(items(raw).map(|(key, _)| key.to_owned()));
                    }
                }
                events = &events[count..];
                continue;
            }
            _ => {}
        }
        events = rest;
    }
    keys
}

// Only called with the bracketed groups recognized by inline::TextRun.
fn items(raw: &str) -> impl Iterator<Item = (&str, &str)> {
    raw[1..raw.len() - 1].split(';').map(|part| {
        let part = &part.trim()[1..];
        part.split_at(part.find(',').unwrap_or(part.len()))
    })
}

pub(crate) fn citation_keys(raw: &str) -> Vec<String> {
    items(raw).map(|(key, _)| key.to_owned()).collect()
}

#[derive(Default)]
pub(crate) struct Citations {
    style: Style,
    labels: HashMap<String, String>,
    pub(crate) declared: bool,
    pub(crate) entries: Vec<(String, String)>,
    pub(crate) consumed: HashSet<usize>,
    pub(crate) auto_heading: bool,
}

impl Citations {
    pub(crate) fn format(&self, raw: &str, links: bool) -> (String, bool) {
        let mut unresolved = false;
        let mut matched = false;
        let parts: Vec<_> = items(raw)
            .map(|(key, locator)| {
                let Some(label) = self.labels.get(key) else {
                    unresolved = true;
                    let literal = format!("@{key}{locator}");
                    return if links { escape(&literal) } else { literal };
                };
                matched = true;
                let text = format!("{label}{locator}");
                if links {
                    format!("<a href=\"#sorane-bib-{key}\">{}</a>", escape(&text))
                } else {
                    text
                }
            })
            .collect();
        if !matched {
            return (if links { escape(raw) } else { raw.to_owned() }, true);
        }
        let text = match self.style {
            Style::Numeric => format!("[{}]", parts.join(", ")),
            Style::AuthorYear => format!("({})", parts.join("; ")),
            Style::Sist => parts.join(", "),
        };
        (text, unresolved)
    }
}

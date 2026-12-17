// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use math_core::{LatexToMathML, MathCoreConfig, MathDisplay};
use pulldown_cmark::{Event, Tag, TagEnd};

use crate::{
    Diagnostic, DiagnosticKind, SelectedBody,
    inline::{SpannedEvent, escape, html, safe_url},
    publication::Review,
};

use super::{Renderer, anchors::Term, document_at_depth, parser};

impl Renderer<'_, '_, '_> {
    pub(super) fn nested_table(&mut self, source: &str, offset: usize) -> Option<String> {
        let events: Vec<_> = parser(source).collect();
        if !matches!(
            events.as_slice(),
            [Event::Start(Tag::Table(_)), .., Event::End(TagEnd::Table)]
        ) || events
            .iter()
            .filter(|event| **event == Event::End(TagEnd::Table))
            .count()
            != 1
        {
            return None;
        }
        let document = document_at_depth(
            &SelectedBody::literal(source, 0),
            None,
            self.options,
            self.fences,
            self.table_depth + 1,
            Review::default(),
        );
        for diagnostic in document.diagnostics {
            self.diagnostic_propagated(diagnostic.kind, offset, diagnostic.message);
        }
        Some(document.html)
    }

    pub(super) fn myst(&mut self, language: &str, content: &str, offset: usize) -> Option<String> {
        let options = crate::myst::Options::read(content);
        let id = if let Some(label) = options.label {
            let id = self.anchors.next(Some(label), label);
            self.directive_labels
                .entry(label.into())
                .and_modify(|entry| *entry = None)
                .or_insert(Some(id.clone()));
            format!(" id=\"{}\"", escape(&id))
        } else {
            String::new()
        };
        if language == crate::myst::MATH {
            let math = self.math(options.body, MathDisplay::Block, offset);
            return Some(format!("<div class=\"myst-math\"{id}>{math}</div>\n"));
        }
        let src = options.src?;
        let src = match self.options.image_links.get(src) {
            Some(url) if crate::inline::safe_url(url, true) => url.as_str(),
            Some(_) => {
                self.diagnostic_with_message(
                    DiagnosticKind::UnsafeUrl,
                    offset,
                    "unsafe URL scheme stripped",
                );
                src
            }
            None => src,
        };
        let class = options.align.map_or_else(String::new, |align| {
            format!(" class=\"myst-align-{align}\"")
        });
        let width = options
            .width
            .map_or_else(String::new, |value| format!(" width=\"{value}\""));
        let height = options
            .height
            .map_or_else(String::new, |value| format!(" height=\"{value}\""));
        let caption = if options.body.is_empty() {
            String::new()
        } else {
            // A caption is a paragraph with inline Markdown.
            let events: Vec<_> = parser(options.body).collect();
            let paragraph = matches!(
                events.as_slice(),
                [
                    Event::Start(Tag::Paragraph),
                    ..,
                    Event::End(TagEnd::Paragraph)
                ]
            ) && events
                .iter()
                .filter(|event| **event == Event::End(TagEnd::Paragraph))
                .count()
                == 1;
            let rendered = if paragraph {
                let document = document_at_depth(
                    &SelectedBody::literal(options.body, 0),
                    None,
                    self.options,
                    self.fences,
                    self.table_depth,
                    Review::default(),
                );
                for diagnostic in document.diagnostics {
                    self.diagnostic_propagated(diagnostic.kind, offset, diagnostic.message);
                }
                document.html
            } else {
                escape(options.body)
            };
            format!("<figcaption>{rendered}</figcaption>")
        };
        Some(format!(
            "<figure{id}{class}><img src=\"{}\" alt=\"{}\"{width}{height}>{caption}</figure>\n",
            escape(src),
            escape(options.alt)
        ))
    }

    pub(super) fn math(&mut self, source: &str, display: MathDisplay, offset: usize) -> String {
        let converter = self.math.get_or_insert_with(|| {
            LatexToMathML::new(MathCoreConfig::default(), Vec::new())
                .expect("default math configuration")
        });
        match converter.convert_with_local_state(source.trim(), display) {
            Ok(converted) => converted.mathml,
            Err(err) => {
                self.diagnostic_with_message(DiagnosticKind::InvalidMath, offset, err.to_string());
                let delimiter = if display == MathDisplay::Inline {
                    "$"
                } else {
                    "$$"
                };
                format!(
                    "<code class=\"math-source\">{delimiter}{}{delimiter}</code>",
                    escape(source.trim())
                )
            }
        }
    }

    pub(super) fn term(&mut self, term: Term<'_>, offset: usize) -> Event<'static> {
        let label = escape(term.label);
        let term_id = escape(term.id);
        match term.entry {
            Some(entry) if safe_url(&entry.href, false) => html(format!(
                "<a class=\"glossary-term-link\" data-sorane-term=\"{term_id}\" href=\"{}\" title=\"{}\">{label}</a>",
                escape(&entry.href),
                escape(entry.description.as_deref().unwrap_or(&entry.title)),
            )),
            entry => {
                if entry.is_some() {
                    self.diagnostic_with_message(
                        DiagnosticKind::UnsafeUrl,
                        offset,
                        "unsafe URL scheme stripped",
                    );
                } else {
                    self.diagnostic_with_message(
                        DiagnosticKind::UnknownTerm,
                        offset,
                        format!("unknown glossary term {:?}", term.id),
                    );
                }
                html(format!(
                    "<span class=\"glossary-term-unresolved\" data-sorane-term=\"{term_id}\">{label}</span>"
                ))
            }
        }
    }

    pub(super) fn diagnostic_with_message(
        &mut self,
        kind: DiagnosticKind,
        offset: usize,
        message: impl Into<String>,
    ) {
        self.diagnostic_propagated(kind, offset, Some(message.into()));
    }

    pub(super) fn diagnostic_propagated(
        &mut self,
        kind: DiagnosticKind,
        offset: usize,
        message: Option<String>,
    ) {
        self.document.diagnostics.push(Diagnostic {
            kind,
            offset: self.original(offset),
            message,
        });
    }
}

pub(super) fn parse_toc_directive(trimmed: &str) -> Option<u8> {
    if trimmed.contains(['\n', '\r']) {
        return None;
    }
    if matches!(trimmed, "[TOC]" | "::: toc") {
        return Some(6);
    }
    let rest = if let Some(rest) = trimmed.strip_prefix("::: toc") {
        rest
    } else {
        let rest = trimmed
            .strip_prefix("[TOC")
            .and_then(|s| s.strip_suffix(']'))?;
        if rest.contains(['[', ']']) {
            return None;
        }
        rest
    };
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let mut depth = None;
    for tok in rest.split_whitespace() {
        let val = tok.strip_prefix("depth=")?;
        let d = val.parse::<u8>().ok()?;
        if !(1..=6).contains(&d) || depth.is_some() {
            return None;
        }
        depth = Some(d);
    }
    Some(depth.unwrap_or(6))
}

pub(crate) fn collect_policy_titles(events: &[SpannedEvent<'_>]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    crate::policy::for_each_policy_fence(events, |items, _| {
        for item in items {
            map.entry(item.id).or_insert(item.title);
        }
    });
    map
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use math_core::{LatexToMathML, MathCoreConfig, MathDisplay};
use pulldown_cmark::{Event, Tag, TagEnd};

use crate::{
    Diagnostic, DiagnosticKind, SelectedBody,
    inline::{escape, html, safe_url},
    ir::PreparedSource,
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
        let nested_source =
            PreparedSource::from_body(SelectedBody::literal(source, 0), None, Review::default());
        let document = document_at_depth(
            &nested_source,
            self.options,
            self.fences,
            self.table_depth + 1,
        );
        for diagnostic in document.diagnostics {
            self.diagnostic_propagated(diagnostic.kind, offset, diagnostic.message);
        }
        Some(document.html)
    }

    pub(super) fn myst(&mut self, language: &str, content: &str, offset: usize) -> Option<String> {
        let options = crate::myst::Options::read(content);
        let id = if let Some(label) = options.label {
            let id = crate::ir::lookup_directive(&self.directives_ir, offset)
                .expect("resolved directive in IR")
                .id
                .clone();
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
            if let Some(label) = options.label
                && label.starts_with("eq:")
            {
                let _ = self.crossrefs.register_directive_label("eq", label, None);
                if let Some(n) = self.crossrefs.kind_number("eq", label) {
                    return Some(format!(
                        "<div class=\"sorane-equation myst-math\"{id}><div class=\"sorane-equation-body\">{math}</div><span class=\"sorane-equation-number\">({n})</span></div>\n"
                    ));
                }
            }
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
        let mut classes = Vec::new();
        if let Some(align) = options.align {
            classes.push(format!("myst-align-{align}"));
        }
        if let Some(float) = options.float {
            classes.push(format!("sorane-float-{float}"));
        }
        let class = if classes.is_empty() {
            String::new()
        } else {
            format!(" class=\"{}\"", classes.join(" "))
        };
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
                let nested_source = PreparedSource::from_body(
                    SelectedBody::literal(options.body, 0),
                    None,
                    Review::default(),
                );
                let document =
                    document_at_depth(&nested_source, self.options, self.fences, self.table_depth);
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
        if self.math.is_none() {
            let mut macros: Vec<(String, String)> = Vec::new();
            let mut macro_diags: Vec<String> = Vec::new();
            if let Some(obj) = self
                .document
                .metadata
                .as_ref()
                .and_then(|meta| meta.values.get("math_macros"))
                .and_then(serde_json::Value::as_object)
            {
                const MAX_MATH_MACROS: usize = 128;
                const MAX_MACRO_VALUE_BYTES: usize = 512;
                for (raw_key, raw_val) in obj {
                    if macros.len() >= MAX_MATH_MACROS {
                        macro_diags.push(format!(
                            "math_macros exceeds {MAX_MATH_MACROS} entries; remaining ignored"
                        ));
                        break;
                    }
                    let key = raw_key.trim().strip_prefix('\\').unwrap_or(raw_key.trim());
                    if key.is_empty()
                        || key.len() > 64
                        || !key.bytes().all(|b| b.is_ascii_alphabetic())
                    {
                        macro_diags.push(format!("invalid math_macros name {raw_key:?}"));
                        continue;
                    }
                    let Some(val) = raw_val.as_str() else {
                        macro_diags.push(format!("math_macros entry {raw_key:?} must be a string"));
                        continue;
                    };
                    if val.len() > MAX_MACRO_VALUE_BYTES {
                        macro_diags.push(format!(
                            "math_macros entry {raw_key:?} exceeds {MAX_MACRO_VALUE_BYTES} bytes"
                        ));
                        continue;
                    }
                    macros.push((key.to_owned(), val.to_owned()));
                }
            }
            for msg in macro_diags {
                self.document.diagnostics.push(Diagnostic {
                    kind: DiagnosticKind::InvalidMath,
                    offset: 0,
                    message: Some(msg),
                });
            }
            let converter = match LatexToMathML::new(MathCoreConfig::default(), macros) {
                Ok(conv) => conv,
                Err((err, _idx, def)) => {
                    self.document.diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::InvalidMath,
                        offset: 0,
                        message: Some(format!("invalid math_macros definition {def:?}: {err}")),
                    });
                    LatexToMathML::new(MathCoreConfig::default(), Vec::new())
                        .expect("default math configuration")
                }
            };
            self.math = Some(converter);
        }
        let converter = self.math.as_mut().expect("math converter initialized");
        match converter.convert_with_global_state(source.trim(), display) {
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

pub(crate) fn parse_toc_directive(trimmed: &str) -> Option<u8> {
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

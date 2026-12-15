// SPDX-License-Identifier: MIT OR Apache-2.0

//! Select the document edition before collecting definitions, headings or fence requests.
//! Never render a private subtree and try to remove it from the HTML afterwards.

mod critic;
mod vars;

pub use critic::CriticMarkup;
pub(crate) use critic::Review;

use std::{borrow::Cow, ops::Range};

use pulldown_cmark::{CodeBlockKind, Event, Tag};
use serde::{Deserialize, Serialize};

use crate::{Metadata, MetadataError, MetadataFormat, RenderOptions, metadata, render};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    External,
    Internal,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ManualProfile {
    Student,
    Instructor,
}

/// A verbatim run of bytes in the selected Markdown and the input file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceSpan {
    /// First byte in the selected body.
    pub start: usize,
    /// Exclusive end in the selected body.
    pub end: usize,
    /// Corresponding input byte, counting any BOM and front matter.
    pub source_start: usize,
}

/// A selected body without front matter. Only verbatim text has a source span.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SelectedBody<'a> {
    pub text: Cow<'a, str>,
    pub spans: Vec<SourceSpan>,
}

impl<'a> SelectedBody<'a> {
    pub(crate) fn literal(text: &'a str, source_start: usize) -> Self {
        let mut spans = Vec::new();
        if !text.is_empty() {
            spans.push(SourceSpan {
                start: 0,
                end: text.len(),
                source_start,
            });
        }
        Self {
            text: Cow::Borrowed(text),
            spans,
        }
    }

    /// Map a UTF-8 byte to the input, or None for generated content and out-of-range offsets.
    pub fn source_offset(&self, offset: usize) -> Option<usize> {
        let index = self.spans.partition_point(|span| span.end <= offset);
        let span = self.spans.get(index)?;
        (span.start <= offset).then(|| span.source_start + (offset - span.start))
    }

    pub(crate) fn original(&self, offset: usize) -> usize {
        // Diagnostics on synthetic text (e.g. a redaction marker) point to
        // the end of the preceding run rather than inside a removed section.
        self.source_offset(offset).unwrap_or_else(|| {
            let i = self.spans.partition_point(|span| span.end <= offset);
            self.spans[..i]
                .last()
                .map_or(0, |s| s.source_start + (s.end - s.start))
        })
    }
}

/// Select Markdown for indexing or further parsing without rendering any fences.
/// Uses exactly the same front matter and visibility rules as document rendering.
pub fn select_body<'a>(
    source: &'a str,
    options: &RenderOptions,
) -> Result<SelectedBody<'a>, MetadataError> {
    prepare(source, options, false).map(|(_, body, _)| body)
}

#[derive(Clone, Copy)]
struct Edition<'a> {
    parent: Option<&'a SelectedBody<'a>>,
    audience: Option<Audience>,
    profile: Option<ManualProfile>,
    slides: bool,
    format: MetadataFormat,
    start: usize,
}

impl Edition<'_> {
    fn new(metadata: Option<&Metadata>, options: &RenderOptions, start: usize) -> Self {
        let field = |key: &str| metadata?.values.get(key);
        let label =
            |key| field(key).map(|v| v.as_str().unwrap_or_default().trim().to_ascii_lowercase());
        // Unrelated audience metadata is common. Only reject an unknown value if
        // it is actually needed to decide whether to include a section.
        let audience = options
            .audience
            .or_else(|| match label("audience").as_deref() {
                None | Some("external" | "public" | "client" | "customer" | "社外" | "公開") => {
                    Some(Audience::External)
                }
                Some("internal" | "社内") => Some(Audience::Internal),
                _ => None,
            });
        let profile = options
            .manual_profile
            .or_else(|| match label("manual_profile").as_deref() {
                None | Some("student" | "learner") => Some(ManualProfile::Student),
                Some("instructor") => Some(ManualProfile::Instructor),
                _ => None,
            });
        let deck = |name: &str| matches!(name, "presentation" | "slides" | "pptx");
        let slides = match label("x-ibis-format") {
            Some(format) => deck(&format),
            None => {
                ["marp", "slides"]
                    .iter()
                    .any(|k| field(k).and_then(|v| v.as_bool()) == Some(true))
                    || label("type").as_deref().is_some_and(deck)
            }
        };
        Self {
            parent: None,
            audience,
            profile,
            slides,
            format: metadata.map_or(MetadataFormat::Yaml, |m| m.format),
            start,
        }
    }

    fn error(&self, at: usize, message: &str) -> MetadataError {
        let byte = self
            .parent
            .map_or(self.start + at, |body| body.original(at));
        MetadataError {
            format: self.format,
            message: format!("publication at byte {byte}: {message}"),
        }
    }

    fn external(&self, at: usize) -> Result<bool, MetadataError> {
        self.audience
            .map(|a| a == Audience::External)
            .ok_or_else(|| self.error(at, "unknown audience for restricted content"))
    }

    fn student(&self, at: usize) -> Result<bool, MetadataError> {
        self.profile
            .map(|p| p == ManualProfile::Student)
            .ok_or_else(|| self.error(at, "unknown manual_profile for training content"))
    }
}

const MASK: &str = r"\[REDACTED\]";
const REDACT: &str = "[redacted:";

#[derive(Default)]
struct Edits<'a> {
    text: String,
    cursor: usize,
    spans: Vec<SourceSpan>,
    start: usize,
    source: &'a str,
}

impl Edits<'_> {
    fn copy_to(&mut self, end: usize) {
        if end > self.cursor {
            let start = self.text.len();
            self.text.push_str(&self.source[self.cursor..end]);
            self.spans.push(SourceSpan {
                start,
                end: self.text.len(),
                source_start: self.start + self.cursor,
            });
        }
    }

    fn replace(&mut self, range: Range<usize>, replacement: &str) {
        self.copy_to(range.start);
        self.text.push_str(replacement);
        self.cursor = range.end;
    }

    fn inline(
        &mut self,
        line: &str,
        offset: usize,
        literals: &[Range<usize>],
        edition: &Edition,
    ) -> Result<(), MetadataError> {
        let mut pos = 0;
        while let Some(index) = line[pos..].find(REDACT) {
            let begin = pos + index;
            let at = offset + begin;
            pos = begin + REDACT.len();
            if literal(literals, at) {
                continue;
            }
            // Match the complete field, including nested Markdown brackets.
            let mut depth = 1;
            let mut escaped = false;
            let end = line[pos..]
                .bytes()
                .position(|b| {
                    if !escaped {
                        match b {
                            b'[' => depth += 1,
                            b']' => depth -= 1,
                            _ => {}
                        }
                    }
                    escaped = !escaped && b == b'\\';
                    depth == 0
                })
                .ok_or_else(|| edition.error(at, "unclosed inline redaction"))?
                + pos;
            if edition.external(at)? {
                self.replace(at..offset + end + 1, MASK);
            } else {
                let inner = &line[pos..end];
                let leading = inner.len() - inner.trim_start().len();
                let start = offset + pos + leading;
                self.replace(at..start, "");
                self.replace(start + inner.trim().len()..offset + end + 1, "");
            }
            pos = end + 1;
        }
        Ok(())
    }
}

pub(crate) fn literal(ranges: &[Range<usize>], offset: usize) -> bool {
    let i = ranges.partition_point(|range| range.end <= offset);
    ranges.get(i).is_some_and(|r| r.contains(&offset))
}

pub(crate) fn code_ranges(source: &str) -> Vec<Range<usize>> {
    render::parser(source)
        .into_offset_iter()
        .filter_map(|(event, range)| match event {
            // MyST bodies are reinterpreted by the renderer, so visibility still applies.
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) if info.starts_with('{') => {
                None
            }
            Event::Start(Tag::CodeBlock(_)) | Event::Code(_) => Some(range),
            _ => None,
        })
        .collect()
}

enum Action {
    Keep,
    Unwrap,
    Replace(&'static str),
}

struct Container {
    width: usize,
    begin: usize,
    action: Action,
}

// Balance even unfamiliar nested containers, but leave single-line
// directives out of both the publication and admonition stacks.
pub(crate) fn container_name(info: &str) -> Option<String> {
    let name = info.split_whitespace().next()?.to_ascii_lowercase();
    match name.as_str() {
        "toc" | "bibliography" | "pagebreak" | "columnbreak" => None,
        _ => Some(name),
    }
}

impl Edition<'_> {
    fn action(&self, info: &str, at: usize, nested: bool) -> Result<Option<Action>, MetadataError> {
        use Action::*;
        let Some(name) = container_name(info) else {
            return Ok(None);
        };
        Ok(Some(match name.as_str() {
            "notes" | "speaker-notes" => Replace(""),
            "handout" | "doc-only" => Unwrap,
            "internal-only" if self.external(at)? => Replace(""),
            "redacted" if self.external(at)? => Replace(MASK),
            "instructor-only" if self.student(at)? => Replace(""),
            "answer" if self.student(at)? => Replace(r"\[ 解答欄 \]"),
            "internal-only" | "redacted" | "answer" | "instructor-only" => Unwrap,
            // A nested admonition's terminator must not close a private section.
            _ if nested => Keep,
            _ => return Ok(None),
        }))
    }
}

fn marker(line: &str) -> &str {
    let mut text = line.trim_start();
    loop {
        if let Some(rest) = text.strip_prefix('>') {
            text = rest.trim_start();
        } else if let Some(rest) = text.strip_prefix(['-', '*', '+']).or_else(|| {
            text.trim_start_matches(|c: char| c.is_ascii_digit())
                .strip_prefix(['.', ')'])
        }) && rest.starts_with([' ', '\t'])
        {
            text = rest.trim_start();
        } else {
            return text;
        }
    }
}

fn select<'a>(source: &'a str, edition: &Edition) -> Result<SelectedBody<'a>, MetadataError> {
    let slides = edition.slides && source.contains("<!--");
    if !slides && !source.contains(":::") && !source.contains(REDACT) {
        return Ok(SelectedBody::literal(source, edition.start));
    }
    let literals = code_ranges(source);
    let mut edits = Edits {
        source,
        start: edition.start,
        ..Edits::default()
    };
    let mut stack = Vec::<Container>::new();
    let mut hidden = false;
    let mut comment_end = 0;
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let begin = offset;
        offset += line.len();
        if begin < comment_end {
            continue;
        }
        let text = marker(line);
        let at = offset - text.len();
        let is_code = literal(&literals, at);
        if slides && !is_code && text.starts_with("<!--") {
            let end = source[at..]
                .find("-->")
                .ok_or_else(|| edition.error(at, "unclosed slide note"))?;
            let after = at + end + 3;
            comment_end = source[after..]
                .find('\n')
                .map_or(source.len(), |i| after + i + 1);
            if !hidden {
                edits.replace(begin..comment_end, "\n");
            }
            continue;
        }
        let width = text.bytes().take_while(|&b| b == b':').count();
        if width >= 3 && !is_code {
            let info = text[width..].trim();
            if info.is_empty() && stack.last().is_some_and(|c| width >= c.width) {
                let container = stack.pop().unwrap();
                match container.action {
                    Action::Replace(content) => {
                        edits.replace(container.begin..offset, &format!("\n{content}\n"));
                        hidden = false;
                    }
                    Action::Unwrap => edits.replace(begin..offset, "\n"),
                    Action::Keep => {}
                }
                continue;
            }
            if let Some(action) = edition.action(info, at, !stack.is_empty())? {
                let action = if hidden { Action::Keep } else { action };
                match action {
                    Action::Replace(_) => hidden = true,
                    Action::Unwrap => edits.replace(begin..offset, "\n"),
                    Action::Keep if !hidden => edits.inline(line, begin, &literals, edition)?,
                    Action::Keep => {}
                }
                stack.push(Container {
                    width,
                    begin,
                    action,
                });
                continue;
            }
        }
        if !hidden {
            edits.inline(line, begin, &literals, edition)?;
        }
    }
    if let Some(open) = stack.first() {
        return Err(edition.error(open.begin, "unclosed publication container"));
    }
    if edits.cursor == 0 {
        return Ok(SelectedBody::literal(source, edition.start));
    }
    edits.copy_to(source.len());
    Ok(SelectedBody {
        text: Cow::Owned(edits.text),
        spans: edits.spans,
    })
}

pub(crate) fn front_matter_end(source: &str) -> Result<usize, MetadataError> {
    metadata::front_matter(source).map(|(_, start)| start)
}

pub(crate) fn effective_edition(
    metadata: Option<&Metadata>,
    options: &RenderOptions,
) -> (Option<Audience>, Option<ManualProfile>) {
    let edition = Edition::new(metadata, options, 0);
    (edition.audience, edition.profile)
}

pub(crate) fn prepare<'a>(
    source: &'a str,
    options: &RenderOptions,
    rendering: bool,
) -> Result<(Option<Metadata>, SelectedBody<'a>, Review), MetadataError> {
    let (metadata, start) = metadata::front_matter(source)?;
    let edition = Edition::new(metadata.as_ref(), options, start);
    let body = select(&source[start..], &edition)?;
    let (body, review) = critic::apply(body, options.critic_markup, edition, rendering)?;
    let (body, review) = vars::expand(body, review, metadata.as_ref(), edition)?;
    Ok((metadata, body, review))
}

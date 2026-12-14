// SPDX-License-Identifier: MIT OR Apache-2.0

//! Select the document edition before collecting definitions, headings or fence requests.
//! Never render a private subtree and try to remove it from the HTML afterwards.

use std::{borrow::Cow, ops::Range};

use pulldown_cmark::{CodeBlockKind, Event, Tag};
use serde::Deserialize;

use crate::{Metadata, MetadataError, MetadataFormat, RenderOptions, metadata, render};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Audience {
    External,
    Internal,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ManualProfile {
    Student,
    Instructor,
}

/// Each edit records where copying resumed in the output and in the original file.
/// Unchanged documents only borrow the Markdown body.
pub(crate) struct Body<'a> {
    pub text: Cow<'a, str>,
    start: usize,
    resumes: Vec<(usize, usize)>,
}

impl<'a> Body<'a> {
    pub fn literal(text: &'a str) -> Self {
        Self {
            text: Cow::Borrowed(text),
            start: 0,
            resumes: Vec::new(),
        }
    }

    pub fn original(&self, offset: usize) -> usize {
        let index = self.resumes.partition_point(|&(end, _)| end <= offset);
        if index == 0 {
            return self.start + offset;
        }
        let (rendered, original) = self.resumes[index - 1];
        original + (offset - rendered)
    }
}

struct Edition {
    audience: Option<Audience>,
    profile: Option<ManualProfile>,
    slides: bool,
    format: MetadataFormat,
    start: usize,
}

impl Edition {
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
            audience,
            profile,
            slides,
            format: metadata.map_or(MetadataFormat::Yaml, |m| m.format),
            start,
        }
    }

    fn error(&self, at: usize, message: &str) -> MetadataError {
        MetadataError {
            format: self.format,
            message: format!("publication at byte {}: {message}", self.start + at),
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
    resumes: Vec<(usize, usize)>,
    source: &'a str,
}

impl Edits<'_> {
    fn replace(&mut self, range: Range<usize>, replacement: &str) {
        self.text.push_str(&self.source[self.cursor..range.start]);
        self.text.push_str(replacement);
        self.cursor = range.end;
        self.resumes.push((self.text.len(), range.end));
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
                self.replace(at..offset + end + 1, line[pos..end].trim());
            }
            pos = end + 1;
        }
        Ok(())
    }
}

fn literal(ranges: &[Range<usize>], offset: usize) -> bool {
    let i = ranges.partition_point(|range| range.end <= offset);
    ranges.get(i).is_some_and(|r| r.contains(&offset))
}

fn code_ranges(source: &str) -> Vec<Range<usize>> {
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

impl Edition {
    fn action(&self, info: &str, at: usize, nested: bool) -> Result<Option<Action>, MetadataError> {
        use Action::*;
        let name = info
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        Ok(Some(match name.as_str() {
            "notes" | "speaker-notes" => Replace(""),
            "handout" | "doc-only" => Unwrap,
            "internal-only" if self.external(at)? => Replace(""),
            "redacted" if self.external(at)? => Replace(MASK),
            "instructor-only" if self.student(at)? => Replace(""),
            "answer" if self.student(at)? => Replace(r"\[ 解答欄 \]"),
            "internal-only" | "redacted" | "answer" | "instructor-only" => Unwrap,
            // Single-line directives do not own a closing delimiter.
            "" | "toc" | "bibliography" | "pagebreak" | "columnbreak" => return Ok(None),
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

fn select<'a>(source: &'a str, edition: &Edition) -> Result<Body<'a>, MetadataError> {
    let mut body = Body {
        start: edition.start,
        ..Body::literal(source)
    };
    let slides = edition.slides && source.contains("<!--");
    if !slides && !source.contains(":::") && !source.contains(REDACT) {
        return Ok(body);
    }
    let literals = code_ranges(source);
    let mut edits = Edits {
        source,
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
    if !edits.resumes.is_empty() {
        edits.text.push_str(&source[edits.cursor..]);
        body.text = Cow::Owned(edits.text);
        body.resumes = edits
            .resumes
            .into_iter()
            .map(|(pos, origin)| (pos, edition.start + origin))
            .collect();
    }
    Ok(body)
}

pub(crate) fn prepare<'a>(
    source: &'a str,
    options: &RenderOptions,
) -> Result<(Option<Metadata>, Body<'a>), MetadataError> {
    let (metadata, start) = metadata::front_matter(source)?;
    let edition = Edition::new(metadata.as_ref(), options, start);
    let body = select(&source[start..], &edition)?;
    Ok((metadata, body))
}

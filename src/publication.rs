// SPDX-License-Identifier: MIT OR Apache-2.0

//! Select the document edition before collecting definitions, headings or fence requests.
//! Never render a private subtree and try to remove it from the HTML afterwards.

mod critic;
mod vars;

pub(crate) use critic::Review;
pub use critic::{CriticChange, CriticChangeKind, CriticMarkup, extract_critic_markup};
pub(crate) use vars::{expand_front_matter_text, merge_vars};

use std::{borrow::Cow, ops::Range, sync::LazyLock};

use pulldown_cmark::{CodeBlockKind, Event, Tag};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::{
    Metadata, MetadataError, MetadataFormat, RenderOptions, inline::escaped, metadata, render,
};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Audience {
    External,
    Internal,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum ManualProfile {
    Student,
    Instructor,
}

/// How visible edition containers (`:::internal-only`, `:::redacted`, `:::answer`, `:::instructor-only`)
/// are emitted by [`select_body`] and [`crate::resolve_markdown`].
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum EditionContainerMode {
    /// Unwrap visible edition containers to their inner body (default).
    #[default]
    Unwrap,
    /// Preserve visible edition container fences for downstream authoring pipelines (e.g. `soraneDocs`).
    /// Hidden containers (e.g. `:::internal-only` under `External`) are still omitted/redacted.
    PreserveAuthoring,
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

    pub(crate) fn original_end(&self, start: usize, end: usize) -> usize {
        let orig_start = self.original(start);
        if end <= start {
            return orig_start;
        }
        let idx = self.spans.partition_point(|span| span.start < end);
        if idx == 0 {
            return orig_start;
        }
        let span = &self.spans[idx - 1];
        let mapped = if end <= span.end {
            span.source_start + (end - span.start)
        } else {
            span.source_start + (span.end - span.start)
        };
        mapped.max(orig_start)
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
    targets: &'a [String],
    preserve_speaker_notes: bool,
    edition_containers: EditionContainerMode,
    slides: bool,
    format: MetadataFormat,
    start: usize,
}

impl<'a> Edition<'a> {
    fn new(
        metadata: Option<&Metadata>,
        options: &RenderOptions,
        start: usize,
        targets: &'a [String],
    ) -> Self {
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
            targets,
            preserve_speaker_notes: options.preserve_speaker_notes,
            edition_containers: options.edition_containers,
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

    fn replace_tracked(&mut self, range: Range<usize>, replacement: &str) -> Range<usize> {
        self.copy_to(range.start);
        let start = self.text.len();
        self.text.push_str(replacement);
        let end = self.text.len();
        self.cursor = range.end;
        start..end
    }

    fn inline(
        &mut self,
        line: &str,
        offset: usize,
        literals: &[Range<usize>],
        edition: &Edition,
        protected: &[Range<usize>],
    ) -> Result<(), MetadataError> {
        let mut pos = 0;
        while let Some(index) = line[pos..].find(REDACT) {
            let begin = pos + index;
            let at = offset + begin;
            pos = begin + REDACT.len();
            if literal(literals, at) || literal(protected, at) {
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
    let trimmed = info.trim();
    if let Some((kind, _)) = parse_target_directive(trimmed) {
        return Some(
            match kind {
                TargetDirective::Only => "only",
                TargetDirective::Exclude => "exclude",
            }
            .to_owned(),
        );
    }
    if trimmed.starts_with('{') && crate::render::safe_html::parse_brace_attrs(trimmed).is_some() {
        return Some("div".to_owned());
    }
    let name = trimmed
        .split(|c: char| c.is_whitespace() || c == '{')
        .next()?
        .to_ascii_lowercase();
    match name.as_str() {
        ""
        | "toc"
        | "bibliography"
        | "pagebreak"
        | "columnbreak"
        | "include"
        | "section"
        | "index"
        | "list-of-figures"
        | "list-of-tables"
        | "list-of-requirements"
        | "list-of-issues" => None,
        _ => Some(name),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TargetDirective {
    Only,
    Exclude,
}

fn parse_target_directive(info: &str) -> Option<(TargetDirective, Vec<String>)> {
    let trimmed = info.trim();
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "slide-only" | "slides-only") {
        return Some((TargetDirective::Only, vec!["slides".into(), "pptx".into()]));
    }
    if lower == "summary-only" {
        return Some((TargetDirective::Only, vec!["summary".into()]));
    }
    if lower == "rag-only" {
        return Some((TargetDirective::Only, vec!["rag".into()]));
    }

    let (kind, rest) = if let Some(r) = strip_ci_prefix(trimmed, "only") {
        (TargetDirective::Only, r)
    } else if let Some(r) = strip_ci_prefix(trimmed, "target") {
        (TargetDirective::Only, r)
    } else {
        let r = strip_ci_prefix(trimmed, "exclude")?;
        (TargetDirective::Exclude, r)
    };

    let rest = rest.trim_start();
    let inner = if let Some(bracketed) = rest.strip_prefix('[') {
        let close = bracketed.find(']')?;
        if !bracketed[close + 1..].trim().is_empty() {
            return None;
        }
        &bracketed[..close]
    } else if rest.is_empty() {
        return None;
    } else {
        rest
    };

    let items: Vec<String> = inner
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    (!items.is_empty()).then_some((kind, items))
}

fn strip_ci_prefix<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = &input[prefix.len()..];
    if rest.is_empty() || rest.starts_with('[') || rest.starts_with(char::is_whitespace) {
        Some(rest)
    } else {
        None
    }
}

impl Edition<'_> {
    fn matches_targets(&self, list: &[String]) -> bool {
        if list.iter().any(|item| item == "all") {
            return true;
        }
        if self.targets.is_empty() {
            list.iter().any(|item| item == "default")
        } else {
            self.targets
                .iter()
                .any(|active| active == "all" || list.contains(active))
        }
    }

    fn action(&self, info: &str, at: usize, nested: bool) -> Result<Option<Action>, MetadataError> {
        use Action::*;
        if let Some((kind, targets)) = parse_target_directive(info) {
            return Ok(Some(match kind {
                TargetDirective::Only => {
                    if self.matches_targets(&targets) {
                        Unwrap
                    } else {
                        Replace("")
                    }
                }
                TargetDirective::Exclude => {
                    if targets.iter().any(|item| item == "all")
                        || (!self.targets.is_empty()
                            && self
                                .targets
                                .iter()
                                .any(|active| active == "all" || targets.contains(active)))
                    {
                        Replace("")
                    } else {
                        Unwrap
                    }
                }
            }));
        }
        let Some(name) = container_name(info) else {
            return Ok(None);
        };
        Ok(Some(match name.as_str() {
            "notes" | "speaker-notes" => {
                if self.preserve_speaker_notes {
                    Keep
                } else {
                    Replace("")
                }
            }
            "handout" | "doc-only" => {
                let slides_only = self
                    .targets
                    .iter()
                    .any(|t| matches!(t.as_str(), "slides" | "pptx"))
                    && !self
                        .targets
                        .iter()
                        .any(|t| matches!(t.as_str(), "doc" | "handout" | "full" | "list"));
                if slides_only { Replace("") } else { Unwrap }
            }
            "internal-only" if self.external(at)? => Replace(""),
            "redacted" if self.external(at)? => Replace(MASK),
            "instructor-only" if self.student(at)? => Replace(""),
            "answer" if self.student(at)? => Replace(r"\[ 解答欄 \]"),
            "internal-only" | "redacted" | "answer" | "instructor-only" => {
                if self.edition_containers == EditionContainerMode::PreserveAuthoring {
                    Keep
                } else {
                    Unwrap
                }
            }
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
    select_with_protected(source, edition, &[])
}

fn select_with_protected<'a>(
    source: &'a str,
    edition: &Edition,
    protected: &[Range<usize>],
) -> Result<SelectedBody<'a>, MetadataError> {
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
        let in_include = literal(protected, at);
        if slides && !hidden && !is_code && !in_include && text.starts_with("<!--") {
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
        if width >= 3 && !is_code && !in_include {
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
                    Action::Keep if !hidden => {
                        edits.inline(line, begin, &literals, edition, protected)?;
                    }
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
            edits.inline(line, begin, &literals, edition, protected)?;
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
    let targets = resolve_targets(metadata, options);
    let edition = Edition::new(metadata, options, 0, &targets);
    (edition.audience, edition.profile)
}

fn resolve_targets(metadata: Option<&Metadata>, options: &RenderOptions) -> Vec<String> {
    let mut out = Vec::new();
    let push_item = |raw: &str, out: &mut Vec<String>| {
        for part in raw.split(',') {
            let norm = part.trim().to_ascii_lowercase();
            if !norm.is_empty() && !out.contains(&norm) {
                out.push(norm);
            }
        }
    };
    if !options.targets.is_empty() {
        for item in &options.targets {
            push_item(item, &mut out);
        }
        return out;
    }
    if let Some(meta) = metadata {
        for key in ["targets", "target"] {
            if let Some(val) = meta.values.get(key) {
                match val {
                    serde_json::Value::String(s) => push_item(s, &mut out),
                    serde_json::Value::Array(items) => {
                        for item in items {
                            if let Some(s) = item.as_str() {
                                push_item(s, &mut out);
                            }
                        }
                    }
                    _ => {}
                }
                if !out.is_empty() {
                    break;
                }
            }
        }
    }
    out
}

const MAX_INCLUDE_DEPTH: usize = 8;
const MAX_INCLUDE_BYTES: usize = 4 * 1024 * 1024;
const MAX_INCLUDE_CALLS: usize = 256;

static INCLUDE_INLINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\{[ \t]*include:([^\s{}]+)[ \t]*\}\}").expect("include placeholder pattern")
});

#[derive(Default)]
struct IncludeState {
    stack: Vec<String>,
    total_bytes: usize,
    calls: usize,
    fm_cache: std::collections::HashMap<String, usize>,
}

struct ExpandedIncludes<'a> {
    text: Cow<'a, str>,
    spans: Vec<SourceSpan>,
    protected: Vec<Range<usize>>,
}

pub(crate) fn parse_include_directive_line(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let after_colons = trimmed.strip_prefix(":::")?;
    let after_space = after_colons.trim_start();
    let rest = strip_ci_prefix(after_space, "include")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let path = rest.trim().trim_matches(['"', '\'']).trim();
    (!path.is_empty()).then_some(path)
}

fn normalize_include_key(path: &str) -> &str {
    let mut trimmed = path.trim();
    while let Some(rest) = trimmed.strip_prefix("./") {
        trimmed = rest;
    }
    trimmed
}

fn lookup_include<'a>(
    includes: &'a std::collections::BTreeMap<String, String>,
    path: &str,
) -> Option<(&'a str, &'a str)> {
    let trimmed = path.trim();
    if let Some((key, val)) = includes.get_key_value(trimmed) {
        return Some((normalize_include_key(key), val.as_str()));
    }
    let norm = normalize_include_key(trimmed);
    if norm != trimmed
        && let Some((key, val)) = includes.get_key_value(norm)
    {
        return Some((normalize_include_key(key), val.as_str()));
    }
    let prefixed = format!("./{norm}");
    includes
        .get_key_value(&prefixed)
        .map(|(key, val)| (normalize_include_key(key), val.as_str()))
}

pub(crate) enum IncludeKind {
    Block,
    Inline,
}

pub(crate) struct IncludeRef<'a> {
    pub(crate) kind: IncludeKind,
    pub(crate) path: &'a str,
    pub(crate) range: Range<usize>,
    pub(crate) line_ends_with_newline: bool,
}

pub(crate) fn for_each_include_ref<'a, E>(
    source: &'a str,
    mut visit: impl FnMut(IncludeRef<'a>) -> Result<bool, E>,
) -> Result<(), E> {
    if !source.contains(":::") && !source.contains("include:") {
        return Ok(());
    }
    let literals = code_ranges(source);
    let mut offset = 0usize;
    for line in source.split_inclusive('\n') {
        let begin = offset;
        offset += line.len();
        let trimmed_start = begin + (line.len() - line.trim_start().len());
        if !literal(&literals, trimmed_start)
            && let Some(path) = parse_include_directive_line(line)
            && visit(IncludeRef {
                kind: IncludeKind::Block,
                path,
                range: begin..offset,
                line_ends_with_newline: line.ends_with('\n'),
            })?
        {
            continue;
        }
        if line.contains("include:") {
            for captures in INCLUDE_INLINE.captures_iter(line) {
                let whole = captures.get(0).expect("whole include");
                let at = begin + whole.start();
                if literal(&literals, at) || escaped(source, at) {
                    continue;
                }
                let path = captures.get(1).expect("include path").as_str().trim();
                let _ = visit(IncludeRef {
                    kind: IncludeKind::Inline,
                    path,
                    range: at..begin + whole.end(),
                    line_ends_with_newline: false,
                })?;
            }
        }
    }
    Ok(())
}

const MAX_FENCE_SRC_BYTES: usize = 512 * 1024;

fn parse_fence_open_line(line: &str) -> Option<(u8, usize, &str)> {
    let stripped = line.trim_start_matches(' ');
    let indent = line.len() - stripped.len();
    if indent > 3 {
        return None;
    }
    let marker = *stripped.as_bytes().first()?;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let width = stripped.bytes().take_while(|&b| b == marker).count();
    if width < 3 {
        return None;
    }
    let info = stripped[width..].trim_end_matches(['\r', '\n']).trim();
    if marker == b'`' && info.contains('`') {
        return None;
    }
    Some((marker, width, info))
}

fn is_fence_close_line(line: &str, marker: u8, min_width: usize) -> bool {
    let stripped = line.trim_start_matches(' ');
    if line.len() - stripped.len() > 3 {
        return false;
    }
    let width = stripped.bytes().take_while(|&b| b == marker).count();
    width >= min_width && stripped[width..].trim().is_empty()
}

fn fence_src_attr(info: &str) -> Option<String> {
    let lang = info
        .split(|c: char| c.is_whitespace() || c == '{')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    // PlantUML explicitly rejects external src= attributes for security parity.
    if matches!(lang.as_str(), "plantuml" | "puml") {
        return None;
    }
    let attrs = info.get(lang.len()..).unwrap_or("");
    let src = crate::fence::attribute(attrs, "src")?;
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return None;
    }
    crate::assets::is_safe_relative_asset_path(trimmed)
}

pub(crate) fn scan_fence_src_paths(source: &str) -> Vec<String> {
    if !source.contains("src=") {
        return Vec::new();
    }
    let mut paths = Vec::new();
    let mut lines = source.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let Some((marker, width, info)) = parse_fence_open_line(line) else {
            continue;
        };
        let src_opt = fence_src_attr(info);
        let mut body_non_empty = false;
        let mut closed = false;
        for inner in lines.by_ref() {
            if is_fence_close_line(inner, marker, width) {
                closed = true;
                break;
            }
            if !inner.trim().is_empty() {
                body_non_empty = true;
            }
        }
        if closed
            && !body_non_empty
            && let Some(src) = src_opt
        {
            paths.push(src);
        }
    }
    paths
}

fn expand_fence_src<'a>(
    source: &'a str,
    options: &RenderOptions,
    edition_start: usize,
) -> (Cow<'a, str>, Vec<SourceSpan>) {
    if options.includes.is_empty() || !source.contains("src=") {
        return (Cow::Borrowed(source), Vec::new());
    }
    let mut edits = Edits {
        source,
        start: edition_start,
        ..Edits::default()
    };
    let mut total_bytes = 0usize;
    let mut cursor = 0usize;
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let mut idx = 0usize;
    while idx < lines.len() {
        let open_line = lines[idx];
        let open_start = cursor;
        cursor += open_line.len();
        idx += 1;
        let Some((marker, width, info)) = parse_fence_open_line(open_line) else {
            continue;
        };
        let src_opt = fence_src_attr(info);
        let mut body_non_empty = false;
        let mut close_end = None;
        while idx < lines.len() {
            let inner = lines[idx];
            cursor += inner.len();
            idx += 1;
            if is_fence_close_line(inner, marker, width) {
                close_end = Some(cursor);
                break;
            }
            if !inner.trim().is_empty() {
                body_non_empty = true;
            }
        }
        let Some(end) = close_end else {
            continue;
        };
        if body_non_empty {
            continue;
        }
        let Some(src_path) = src_opt else {
            continue;
        };
        let Some((_, content)) = lookup_include(&options.includes, &src_path) else {
            continue;
        };
        if content.len() > MAX_FENCE_SRC_BYTES {
            continue;
        }
        total_bytes = total_bytes.saturating_add(content.len());
        if total_bytes > MAX_INCLUDE_BYTES {
            break;
        }
        // Widen fence delimiter if embedded content contains equal/longer runs of the marker char.
        let mut max_run = 0usize;
        let mut cur_run = 0usize;
        for &b in content.as_bytes() {
            if b == marker {
                cur_run += 1;
                max_run = max_run.max(cur_run);
            } else {
                cur_run = 0;
            }
        }
        let effective_width = width.max(max_run + 1);
        let fence_str: String = std::iter::repeat_n(marker as char, effective_width).collect();
        let leading_spaces = open_line.len() - open_line.trim_start_matches(' ').len();
        let indent = &open_line[..leading_spaces];
        let rewritten_info = strip_fence_src_attr(info);
        let mut replacement = format!("{indent}{fence_str}{rewritten_info}\n");
        replacement.push_str(content);
        if !content.ends_with('\n') {
            replacement.push('\n');
        }
        replacement.push_str(&format!("{indent}{fence_str}\n"));
        edits.replace(open_start..end, &replacement);
    }
    if edits.cursor == 0 {
        return (Cow::Borrowed(source), Vec::new());
    }
    edits.copy_to(source.len());
    (Cow::Owned(edits.text), edits.spans)
}

fn strip_fence_src_attr(info: &str) -> String {
    let trimmed = info.trim_end_matches(['\r', '\n']);
    let Some(lang_end) = trimmed.find(char::is_whitespace) else {
        return trimmed.to_owned();
    };
    let lang = &trimmed[..lang_end];
    let attrs = &trimmed[lang_end..];
    let bytes = attrs.as_bytes();
    let mut out = String::with_capacity(trimmed.len());
    out.push_str(lang);
    let mut i = 0usize;
    while i < bytes.len() {
        let ws_start = i;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let tok_start = i;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = quote {
                i += 1;
                if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
                i += 1;
            } else if b.is_ascii_whitespace() {
                break;
            } else {
                i += 1;
            }
        }
        let token = &attrs[tok_start..i];
        let is_src = token
            .split_once('=')
            .is_some_and(|(k, _)| k.eq_ignore_ascii_case("src"));
        if !is_src {
            out.push_str(&attrs[ws_start..i]);
        }
    }
    out
}

fn expand_includes<'a>(
    source: &'a str,
    options: &RenderOptions,
    edition: &Edition<'_>,
    edition_start: usize,
) -> Result<ExpandedIncludes<'a>, MetadataError> {
    if options.includes.is_empty() {
        return Ok(ExpandedIncludes {
            text: Cow::Borrowed(source),
            spans: Vec::new(),
            protected: Vec::new(),
        });
    }
    let has_inc = source.contains(":::") || source.contains("include:");
    let mut state = IncludeState::default();
    let expanded = if has_inc {
        expand_includes_segment(source, options, edition, edition_start, &mut state)?
    } else {
        ExpandedIncludes {
            text: Cow::Borrowed(source),
            spans: Vec::new(),
            protected: Vec::new(),
        }
    };
    if !expanded.text.contains("src=") {
        return Ok(expanded);
    }
    match expanded.text {
        Cow::Borrowed(text) => {
            let (out, spans) = expand_fence_src(text, options, edition_start);
            Ok(ExpandedIncludes {
                text: out,
                spans,
                protected: expanded.protected,
            })
        }
        Cow::Owned(text) => {
            let (out, spans) = expand_fence_src(&text, options, 0);
            match out {
                Cow::Borrowed(_) => Ok(ExpandedIncludes {
                    text: Cow::Owned(text),
                    spans: expanded.spans,
                    protected: expanded.protected,
                }),
                Cow::Owned(final_text) => Ok(ExpandedIncludes {
                    text: Cow::Owned(final_text),
                    spans: critic::compose(&expanded.spans, spans),
                    protected: expanded.protected,
                }),
            }
        }
    }
}

fn expand_includes_segment<'a>(
    source: &'a str,
    options: &RenderOptions,
    edition: &Edition<'_>,
    edition_start: usize,
    state: &mut IncludeState,
) -> Result<ExpandedIncludes<'a>, MetadataError> {
    if !source.contains(":::") && !source.contains("include:") {
        return Ok(ExpandedIncludes {
            text: Cow::Borrowed(source),
            spans: Vec::new(),
            protected: Vec::new(),
        });
    }
    let mut edits = Edits {
        source,
        start: edition_start,
        ..Edits::default()
    };
    let mut protected = Vec::new();
    for_each_include_ref(source, |inc| match inc.kind {
        IncludeKind::Block => {
            let Some((norm_path, raw_fragment)) = lookup_include(&options.includes, inc.path)
            else {
                return Ok(false);
            };
            let mut spliced = resolve_include_fragment(
                norm_path,
                raw_fragment,
                options,
                edition,
                inc.range.start + edition_start,
                state,
            )?;
            if !spliced.is_empty() && !spliced.ends_with('\n') && inc.line_ends_with_newline {
                spliced.push('\n');
            }
            let rep_range = edits.replace_tracked(inc.range, &spliced);
            if !rep_range.is_empty() {
                protected.push(rep_range);
            }
            Ok(true)
        }
        IncludeKind::Inline => {
            let Some((norm_path, raw_fragment)) = lookup_include(&options.includes, inc.path)
            else {
                return Ok(false);
            };
            let replacement = resolve_include_fragment(
                norm_path,
                raw_fragment,
                options,
                edition,
                inc.range.start + edition_start,
                state,
            )?;
            let rep_range = edits.replace_tracked(inc.range, &replacement);
            if !rep_range.is_empty() {
                protected.push(rep_range);
            }
            Ok(true)
        }
    })?;
    if edits.cursor == 0 {
        return Ok(ExpandedIncludes {
            text: Cow::Borrowed(source),
            spans: Vec::new(),
            protected: Vec::new(),
        });
    }
    edits.copy_to(source.len());
    Ok(ExpandedIncludes {
        text: Cow::Owned(edits.text),
        spans: edits.spans,
        protected,
    })
}

fn resolve_include_fragment(
    path: &str,
    raw_fragment: &str,
    options: &RenderOptions,
    edition: &Edition<'_>,
    at_byte: usize,
    state: &mut IncludeState,
) -> Result<String, MetadataError> {
    state.calls += 1;
    if state.calls > MAX_INCLUDE_CALLS {
        return Err(MetadataError {
            format: edition.format,
            message: format!(
                "publication at byte {at_byte}: includes exceed {MAX_INCLUDE_CALLS} expansions"
            ),
        });
    }
    if state.stack.iter().any(|existing| existing == path) {
        return Err(MetadataError {
            format: edition.format,
            message: format!("publication at byte {at_byte}: cyclic include {path:?}"),
        });
    }
    if state.stack.len() >= MAX_INCLUDE_DEPTH {
        return Err(MetadataError {
            format: edition.format,
            message: format!(
                "publication at byte {at_byte}: include nesting exceeds {MAX_INCLUDE_DEPTH} levels"
            ),
        });
    }
    state.total_bytes = state.total_bytes.saturating_add(raw_fragment.len());
    if state.total_bytes > MAX_INCLUDE_BYTES {
        return Err(MetadataError {
            format: edition.format,
            message: format!("publication at byte {at_byte}: expanded includes exceed 4 MiB"),
        });
    }
    let body_start = if let Some(&cached) = state.fm_cache.get(path) {
        cached
    } else {
        let (_, start) = metadata::front_matter(raw_fragment)?;
        state.fm_cache.insert(path.to_owned(), start);
        start
    };
    let stripped = &raw_fragment[body_start..];
    state.stack.push(path.to_owned());
    let expanded_res = expand_includes_segment(stripped, options, edition, 0, state);
    state.stack.pop();
    let expanded = expanded_res?;
    let frag_edition = Edition {
        parent: None,
        start: 0,
        ..*edition
    };
    let selected = select_with_protected(&expanded.text, &frag_edition, &expanded.protected)
        .map_err(|err| MetadataError {
            format: err.format,
            message: format!("in included {path:?} at byte {at_byte}: {}", err.message),
        })?;
    Ok(selected.text.into_owned())
}

pub(crate) fn prepare<'a>(
    source: &'a str,
    options: &RenderOptions,
    rendering: bool,
) -> Result<(Option<Metadata>, SelectedBody<'a>, Review), MetadataError> {
    let (metadata, start) = metadata::front_matter(source)?;
    let targets = resolve_targets(metadata.as_ref(), options);
    let edition = Edition::new(metadata.as_ref(), options, start, &targets);
    let included = expand_includes(&source[start..], options, &edition, start)?;
    let body = match included.text {
        Cow::Borrowed(text) => select(text, &edition)?,
        Cow::Owned(text) => {
            let base = SelectedBody {
                text: Cow::Owned(text),
                spans: included.spans,
            };
            let selected = select_with_protected(
                &base.text,
                &Edition {
                    parent: Some(&base),
                    start: 0,
                    ..edition
                },
                &included.protected,
            )?;
            match selected.text {
                Cow::Borrowed(_) => base,
                Cow::Owned(selected_text) => SelectedBody {
                    text: Cow::Owned(selected_text),
                    spans: critic::compose(&base.spans, selected.spans),
                },
            }
        }
    };
    let (body, review) = critic::apply(body, options.critic_markup, edition, rendering)?;
    let (mut body, review) = vars::expand(body, review, metadata.as_ref(), &options.vars, edition)?;
    let effective_dialect = if options.dialect != crate::dialect::InputDialect::Canonical {
        options.dialect
    } else {
        metadata
            .as_ref()
            .and_then(|m| m.values.get("dialect"))
            .and_then(|v| v.as_str())
            .and_then(crate::dialect::InputDialect::parse)
            .unwrap_or(crate::dialect::InputDialect::Canonical)
    };
    if effective_dialect != crate::dialect::InputDialect::Canonical {
        let (translated, changed) =
            crate::dialect::translate_body(&body.text, effective_dialect, Some(options));
        if changed {
            body = SelectedBody {
                text: Cow::Owned(translated.into_owned()),
                spans: vec![SourceSpan {
                    start: 0,
                    end: 0,
                    source_start: start,
                }],
            };
        }
    }
    Ok((metadata, body, review))
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Resolve revisions on the visible Markdown before collecting any definitions.
//! Review annotations are inert text, including any links or fences in them.

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashSet},
    ops::Range,
    sync::LazyLock,
};

use pulldown_cmark::{CodeBlockKind, Event, Tag};
use regex::Regex;
use serde::Deserialize;

use super::{Edition, Edits, SelectedBody, SourceSpan, literal};
use crate::{
    MetadataError, MetadataFormat,
    inline::{SpannedEvent, escape, escaped},
    myst::Normalized,
};

/// How the host wants to read CriticMarkup changes.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CriticMarkup {
    /// Publish the revised text, omitting deletions and comments.
    #[default]
    Accept,
    /// Recover the earlier text, omitting insertions and comments.
    Reject,
    /// Show changes and comments. Use this only for a review audience.
    Review,
    /// Keep CriticMarkup syntax intact without applying or annotating changes.
    Preserve,
}

static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\+\+|\{--|\{~~|\{>>|\{==|\+\+\}|--\}|~~\}|<<\}|==\}|~>").unwrap()
});

struct Change {
    start: usize,
    end: usize,
    close: &'static str,
    split: Option<usize>,
    children: Vec<Change>,
}

fn changes(body: &SelectedBody<'_>, format: MetadataFormat) -> Result<Vec<Change>, MetadataError> {
    let text = body.text.as_ref();
    if !text.contains('{') || !TOKEN.is_match(text) {
        return Ok(Vec::new());
    }
    let normalized = crate::myst::normalize(text);
    let literals: Vec<_> = crate::render::parser(&normalized.text)
        .into_offset_iter()
        .filter_map(|(event, span)| match event {
            // MyST figure captions are Markdown, whereas math is literal.
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if info.as_ref() == crate::myst::FIGURE
                    && normalized.is_generated_fence(span.start) =>
            {
                None
            }
            Event::Start(Tag::CodeBlock(_))
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_) => {
                Some(normalized.original(span.start)..normalized.original(span.end - 1) + 1)
            }
            _ => None,
        })
        .collect();
    let error = |at, reason| MetadataError {
        format,
        message: format!("publication at byte {}: {reason}", body.original(at)),
    };
    let mut result = Vec::new();
    let mut stack = Vec::<Change>::new();
    for token in TOKEN.find_iter(text) {
        let at = token.start();
        if escaped(text, at) || literal(&literals, at) {
            continue;
        }
        if stack.last().is_some_and(|open| open.close == "<<}") && token.as_str() != "<<}" {
            continue;
        }
        let close = match token.as_str() {
            "{++" => "++}",
            "{--" => "--}",
            "{~~" => "~~}",
            "{>>" => "<<}",
            "{==" => "==}",
            _ => {
                let Some(open) = stack.last_mut() else {
                    continue;
                };
                if token.as_str() == "~>" && open.close == "~~}" {
                    if open.split.replace(at).is_some() {
                        return Err(error(at, "ambiguous CriticMarkup substitution"));
                    }
                } else if token.as_str() == open.close {
                    let mut change = stack.pop().unwrap();
                    if change.close == "~~}" && change.split.is_none() {
                        return Err(error(change.start, "CriticMarkup substitution needs ~>"));
                    }
                    change.end = token.end();
                    match stack.last_mut() {
                        Some(parent) => parent.children.push(change),
                        None => result.push(change),
                    }
                }
                continue;
            }
        };
        if stack.len() == 32 {
            return Err(error(at, "CriticMarkup nesting exceeds 32 levels"));
        }
        stack.push(Change {
            start: at,
            end: 0,
            close,
            split: None,
            children: Vec::new(),
        });
    }
    if let Some(open) = stack.first() {
        return Err(error(open.start, "unclosed CriticMarkup change"));
    }
    Ok(result)
}

impl Change {
    fn content(&self, text: &str) -> (Option<Range<usize>>, Range<usize>) {
        let range = self.start + 3..self.end - 3;
        // Require a separator after a short author name to preserve times,
        // URLs, citation labels and Markdown links containing a colon.
        if matches!(self.close, "++}" | "--}" | "<<}")
            && let Some((name, rest)) = text[range.clone()].split_once(':')
            && rest.starts_with([' ', '\t'])
            && !name.trim().is_empty()
            && name.chars().count() <= 32
            && !name.contains(['\n', '\r', '[', ']', '{', '}', '/', '`', '*'])
        {
            let author = range.start..range.start + name.len();
            let start = range.end - rest.trim_start_matches([' ', '\t']).len();
            return (Some(author), start..range.end);
        }
        (None, range)
    }

    fn keep(&self, text: &str, accept: bool) -> Range<usize> {
        let (_, content) = self.content(text);
        match self.close {
            "++}" if !accept => content.end..content.end,
            "--}" if accept => content.end..content.end,
            "<<}" => content.end..content.end,
            "~~}" if accept => self.split.unwrap() + 2..content.end,
            "~~}" => content.start..self.split.unwrap(),
            _ => content,
        }
    }

    fn select(&self, edits: &mut Edits<'_>, accept: bool) {
        let keep = self.keep(edits.source, accept);
        edits.replace(self.start..keep.start, "");
        for child in &self.children {
            if child.start >= keep.start && child.end <= keep.end {
                child.select(edits, accept);
            }
        }
        edits.replace(keep.end..self.end, "");
    }

    fn markup(&self, source: &str) -> String {
        let (author, range) = self.content(source);
        let author = author.map(|r| escape(source[r].trim()));
        let title = author
            .as_ref()
            .map_or_else(String::new, |a| format!(" title=\"{a}\""));
        let contents = |range: Range<usize>| {
            let mut html = String::new();
            let mut cursor = range.start;
            for child in &self.children {
                if child.start >= range.start && child.end <= range.end {
                    html.push_str(&escape(&source[cursor..child.start]));
                    html.push_str(&child.markup(source));
                    cursor = child.end;
                }
            }
            html.push_str(&escape(&source[cursor..range.end]));
            html
        };
        match self.close {
            "++}" => format!("<ins class=\"critic\"{title}>{}</ins>", contents(range)),
            "--}" => format!("<del class=\"critic\"{title}>{}</del>", contents(range)),
            "==}" => format!("<mark>{}</mark>", contents(range)),
            "<<}" => {
                let text = escape(&source[range]);
                let prefix = author.map_or_else(String::new, |a| format!("{a}: "));
                format!("<span class=\"critic-comment\" role=\"note\">{prefix}{text}</span>")
            }
            _ => {
                let old = contents(self.keep(source, false));
                let new = contents(self.keep(source, true));
                format!("<del class=\"critic\">{old}</del><ins class=\"critic\">{new}</ins>")
            }
        }
    }

    fn annotation(&self, body: &SelectedBody<'_>) -> Annotation {
        let mut edits = Edits {
            source: &body.text,
            cursor: self.start,
            ..Edits::default()
        };
        self.select(&mut edits, true);
        Annotation {
            html: self.markup(&body.text),
            offset: body.original(self.start),
            label: edits.text,
        }
    }
}

struct Annotation {
    offset: usize,
    html: String,
    label: String,
}

// An entity gives pulldown-cmark a separate text event, even next to another
// edit. Only generated positions have annotations. Literal entities in user
// Markdown cannot inject markup.
const OBJECT: &str = "&#xfffc;";

#[derive(Default)]
pub(crate) struct Review(BTreeMap<usize, Annotation>);

impl Review {
    pub(super) fn remap(&mut self, copied: &[SourceSpan]) {
        self.0 = std::mem::take(&mut self.0)
            .into_iter()
            .filter_map(|(at, note)| {
                let index =
                    copied.partition_point(|run| run.source_start + (run.end - run.start) <= at);
                let run = copied.get(index)?;
                (at >= run.source_start).then(|| (run.start + (at - run.source_start), note))
            })
            .collect();
    }

    pub(crate) fn mark_events(
        &self,
        events: &mut [SpannedEvent<'_>],
        normalized: &Normalized<'_>,
    ) -> Result<(), usize> {
        if self.0.is_empty() {
            return Ok(());
        }
        let mut remaining: HashSet<_> = self.0.keys().copied().collect();
        for (event, range) in events {
            if matches!(event, Event::Text(_))
                && &normalized.text[range.clone()] == OBJECT
                && let Some(note) = self.0.get(&normalized.original(range.start))
            {
                // Treat the label as opaque inline text for headings and alt
                // text. The renderer supplies the annotated HTML in prose.
                remaining.remove(&normalized.original(range.start));
                *event = Event::Code(note.label.clone().into());
            }
        }
        // An edit inside a URL, directive argument or other non-text position
        // cannot carry an HTML annotation. Never emit a placeholder there.
        if let Some(at) = remaining.into_iter().min() {
            return Err(self.0[&at].offset);
        }
        Ok(())
    }

    pub(crate) fn source_html(&self, text: &str) -> String {
        let mut html = String::from("<pre class=\"critic-source\">");
        let mut cursor = 0;
        for (&at, note) in &self.0 {
            html.push_str(&escape(&text[cursor..at]));
            html.push_str(&note.html);
            cursor = at + OBJECT.len();
        }
        html.push_str(&escape(&text[cursor..]));
        html.push_str("</pre>\n");
        html
    }

    pub(crate) fn html(&self, offset: usize) -> Option<&str> {
        self.0.get(&offset).map(|note| note.html.as_str())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn expand_vars(
        &mut self,
        mut replace_fn: impl FnMut(&str, bool) -> Result<Option<String>, MetadataError>,
    ) -> Result<(), MetadataError> {
        for note in self.0.values_mut() {
            if note.html.contains("{{")
                && let Some(updated) = replace_fn(&note.html, true)?
            {
                note.html = updated;
            }
            if note.label.contains("{{")
                && let Some(updated) = replace_fn(&note.label, false)?
            {
                note.label = updated;
            }
        }
        Ok(())
    }
}

pub(super) fn apply<'a>(
    body: SelectedBody<'a>,
    mode: CriticMarkup,
    edition: Edition<'_>,
    rendering: bool,
) -> Result<(SelectedBody<'a>, Review), MetadataError> {
    if mode == CriticMarkup::Preserve {
        return Ok((body, Review::default()));
    }
    let changes = changes(&body, edition.format)?;
    let mut review = Review::default();
    if changes.is_empty() || (mode == CriticMarkup::Review && !rendering) {
        return Ok((body, review));
    }
    let mut edits = Edits {
        source: &body.text,
        ..Edits::default()
    };
    for change in changes {
        if mode == CriticMarkup::Review {
            edits.replace(change.start..change.end, OBJECT);
            review
                .0
                .insert(edits.text.len() - OBJECT.len(), change.annotation(&body));
        } else {
            change.select(&mut edits, mode == CriticMarkup::Accept);
        }
    }
    edits.copy_to(body.text.len());
    let revised = SelectedBody {
        text: Cow::Owned(edits.text),
        spans: compose(&body.spans, edits.spans),
    };
    // Removing text can expose a new publication control at the start of
    // a line, or join the two halves of an inline redaction.
    if mode != CriticMarkup::Review {
        let next = Edition {
            parent: Some(&revised),
            start: 0,
            ..edition
        };
        let checked = super::select(&revised.text, &next)?;
        if let Cow::Owned(text) = checked.text {
            return Ok((
                SelectedBody {
                    text: Cow::Owned(text),
                    spans: compose(&revised.spans, checked.spans),
                },
                review,
            ));
        }
    }
    Ok((revised, review))
}

// Intersect the copied revision runs with the earlier audience-selection
// runs. Synthetic redaction markers and review objects keep no source span.
pub(super) fn compose(parent: &[SourceSpan], edits: Vec<SourceSpan>) -> Vec<SourceSpan> {
    let mut spans = Vec::new();
    for edit in edits {
        let stop = edit.source_start + (edit.end - edit.start);
        let first = parent.partition_point(|s| s.end <= edit.source_start);
        for span in parent[first..].iter().take_while(|s| s.start < stop) {
            let begin = edit.source_start.max(span.start);
            spans.push(SourceSpan {
                start: edit.start + (begin - edit.source_start),
                end: edit.start + (stop.min(span.end) - edit.source_start),
                source_start: span.source_start + (begin - span.start),
            });
        }
    }
    spans
}

/// Kind of CriticMarkup tracked change or annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CriticChangeKind {
    Insertion,
    Deletion,
    Substitution,
    Comment,
    Highlight,
}

/// A structured CriticMarkup change extracted with original source coordinates.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CriticChange {
    pub kind: CriticChangeKind,
    pub author: Option<String>,
    pub span: crate::TextSpan,
    pub old_text: Option<String>,
    pub new_text: Option<String>,
    pub children: Vec<CriticChange>,
}

/// Extract structured CriticMarkup changes from the selected edition of `source`.
///
/// Hidden edition blocks (e.g. `:::internal-only` under `External`) are filtered before
/// extracting revisions so private tracked changes are never exposed.
pub fn extract_critic_markup(
    source: &str,
    options: &crate::RenderOptions,
) -> Result<Vec<CriticChange>, MetadataError> {
    let mut preserve = options.clone();
    preserve.critic_markup = CriticMarkup::Preserve;
    let (metadata, body, _) = super::prepare(source, &preserve, false)?;
    let format = metadata.map_or(MetadataFormat::Yaml, |m| m.format);
    let raw_changes = changes(&body, format)?;
    let line_index = crate::analysis::analyze::LineIndex::new(source);
    Ok(raw_changes
        .iter()
        .map(|c| build_critic_change(c, &body, &line_index))
        .collect())
}

fn build_critic_change(
    change: &Change,
    body: &SelectedBody<'_>,
    line_index: &crate::analysis::analyze::LineIndex<'_>,
) -> CriticChange {
    let text = body.text.as_ref();
    let kind = match change.close {
        "++}" => CriticChangeKind::Insertion,
        "--}" => CriticChangeKind::Deletion,
        "~~}" => CriticChangeKind::Substitution,
        "<<}" => CriticChangeKind::Comment,
        _ => CriticChangeKind::Highlight,
    };
    let (author_range, content_range) = change.content(text);
    let author = author_range.map(|r| text[r].trim().to_owned());
    let (old_text, new_text) = match kind {
        CriticChangeKind::Insertion | CriticChangeKind::Comment | CriticChangeKind::Highlight => {
            (None, Some(text[content_range].to_owned()))
        }
        CriticChangeKind::Deletion => (Some(text[content_range].to_owned()), None),
        CriticChangeKind::Substitution => {
            let split = change.split.unwrap_or(content_range.end);
            (
                Some(text[content_range.start..split].to_owned()),
                Some(text[(split + 2).min(content_range.end)..content_range.end].to_owned()),
            )
        }
    };
    let orig_start = body.original(change.start);
    let orig_end = body.original_end(change.start, change.end);
    let span = line_index.span_of(orig_start, orig_end);
    let children = change
        .children
        .iter()
        .map(|child| build_critic_change(child, body, line_index))
        .collect();
    CriticChange {
        kind,
        author,
        span,
        old_text,
        new_text,
        children,
    }
}

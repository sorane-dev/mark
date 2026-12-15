// SPDX-License-Identifier: MIT OR Apache-2.0

//! Edition-safe structured chunking for search indexing and RAG pipelines.

use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd};
use serde::{Deserialize, Serialize};

use crate::{
    Audience, ManualProfile, Metadata, MetadataError, RenderOptions, TextSpan,
    analyze::analyze_internal,
    inline::{Span, TextRun},
    local_links::Target,
    render::{document_events, parser},
};

/// Options controlling how [`chunk`] splits a Markdown document.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ChunkOptions {
    /// Maximum plain-text character count per chunk (`None` or `0` disables size splitting).
    pub max_chars: Option<usize>,
    /// Deepest heading level (`1..=6`) that starts a new section chunk.
    pub max_heading_level: u8,
    /// Include code blocks and inline code in the plain-text `text` field.
    pub include_code_in_text: bool,
}

impl Default for ChunkOptions {
    fn default() -> Self {
        Self {
            max_chars: None,
            max_heading_level: 6,
            include_code_in_text: true,
        }
    }
}

/// A single edition-filtered chunk suitable for search or vector indexing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentChunk {
    pub id: String,
    pub index: usize,
    pub heading_path: Vec<String>,
    pub heading_id: Option<String>,
    pub level: Option<u8>,
    pub span: TextSpan,
    pub markdown: String,
    pub text: String,
    pub char_count: usize,
}

/// Chunked output for a selected document edition.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentChunks {
    pub metadata: Option<Metadata>,
    pub audience: Option<Audience>,
    pub manual_profile: Option<ManualProfile>,
    pub chunks: Vec<DocumentChunk>,
}

struct Section {
    base_id: String,
    heading_path: Vec<String>,
    heading_id: Option<String>,
    level: Option<u8>,
    range: Range<usize>,
}

/// Split the selected document edition into section-aware, size-bounded chunks.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{ChunkOptions, RenderOptions, chunk};
///
/// let doc_chunks = chunk("# Title {#title}\n\nBody.", &RenderOptions::default(), &ChunkOptions::default())?;
/// assert_eq!(doc_chunks.chunks.len(), 1);
/// assert_eq!(doc_chunks.chunks[0].id, "title");
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn chunk(
    source: &str,
    options: &RenderOptions,
    chunk_options: &ChunkOptions,
) -> Result<DocumentChunks, MetadataError> {
    let ctx = analyze_internal(source, options)?;
    let body_text = ctx.body.text.as_ref();
    let max_level = chunk_options.max_heading_level.clamp(1, 6);
    let max_chars = chunk_options.max_chars.filter(|&n| n > 0);

    let mut splitting = Vec::new();
    let mut prev_start = 0usize;
    for (heading, &raw_start) in ctx
        .analysis
        .headings
        .iter()
        .zip(ctx.heading_body_starts.iter())
    {
        if heading.level <= max_level {
            let start = clamp_char_boundary(body_text, raw_start.max(prev_start));
            prev_start = start;
            splitting.push((heading, start));
        }
    }

    let mut sections = Vec::new();
    if splitting.is_empty() {
        if !body_text.trim().is_empty() {
            sections.push(Section {
                base_id: "preamble".into(),
                heading_path: Vec::new(),
                heading_id: None,
                level: None,
                range: 0..body_text.len(),
            });
        }
    } else {
        let first_start = splitting[0].1;
        if !body_text[..first_start].trim().is_empty() {
            sections.push(Section {
                base_id: "preamble".into(),
                heading_path: Vec::new(),
                heading_id: None,
                level: None,
                range: 0..first_start,
            });
        }
        let mut stack: Vec<(u8, String)> = Vec::new();
        for (i, &(heading, start)) in splitting.iter().enumerate() {
            while stack.last().is_some_and(|(lvl, _)| *lvl >= heading.level) {
                stack.pop();
            }
            let mut path: Vec<String> = stack.iter().map(|(_, title)| title.clone()).collect();
            path.push(heading.text.clone());
            stack.push((heading.level, heading.text.clone()));

            let end = splitting
                .get(i + 1)
                .map_or(body_text.len(), |&(_, next_start)| next_start);
            sections.push(Section {
                base_id: heading.id.clone(),
                heading_path: path,
                heading_id: Some(heading.id.clone()),
                level: Some(heading.level),
                range: start..end.max(start),
            });
        }
    }

    let mut chunks = Vec::new();
    for section in sections {
        let Some((trim_start, trim_end)) = trimmed_subrange(body_text, section.range) else {
            continue;
        };
        let slice = &body_text[trim_start..trim_end];
        let full_text = plain_text(slice, options, chunk_options.include_code_in_text);
        let full_chars = full_text.chars().count();

        let subranges: Vec<Range<usize>> = match max_chars {
            Some(limit) if full_chars > limit => split_section_ranges(
                slice,
                trim_start,
                limit,
                options,
                chunk_options.include_code_in_text,
            ),
            _ => vec![Range {
                start: trim_start,
                end: trim_end,
            }],
        };

        let multi = subranges.len() > 1;
        for (part, subrange) in subranges.into_iter().enumerate() {
            let Some((seg_start, seg_end)) = trimmed_subrange(body_text, subrange) else {
                continue;
            };
            let markdown = body_text[seg_start..seg_end].to_owned();
            let text = plain_text(&markdown, options, chunk_options.include_code_in_text);
            let char_count = text.chars().count();
            let orig_start = ctx.body.original(seg_start);
            let orig_end = ctx.body.original(seg_end).max(orig_start);
            let span = ctx.line_index.span_of(orig_start, orig_end);
            let id = if multi {
                format!("{}#{}", section.base_id, part + 1)
            } else {
                section.base_id.clone()
            };
            chunks.push(DocumentChunk {
                id,
                index: chunks.len(),
                heading_path: section.heading_path.clone(),
                heading_id: section.heading_id.clone(),
                level: section.level,
                span,
                markdown,
                text,
                char_count,
            });
        }
    }

    Ok(DocumentChunks {
        metadata: ctx.analysis.metadata,
        audience: ctx.analysis.audience,
        manual_profile: ctx.analysis.manual_profile,
        chunks,
    })
}

fn split_section_ranges(
    slice: &str,
    base_offset: usize,
    limit: usize,
    options: &RenderOptions,
    include_code: bool,
) -> Vec<Range<usize>> {
    let block_ranges = top_level_blocks(slice);
    let mut atomic_blocks: Vec<(Range<usize>, bool)> = Vec::new();

    for (range, is_code) in block_ranges {
        let block = &slice[range.clone()];
        let count = plain_text(block, options, include_code).chars().count();
        if !is_code && count > limit {
            for sub in split_oversized_block(block, limit, options, include_code) {
                atomic_blocks.push((range.start + sub.start..range.start + sub.end, false));
            }
        } else {
            atomic_blocks.push((range, is_code));
        }
    }

    if atomic_blocks.is_empty() {
        return vec![Range {
            start: base_offset,
            end: base_offset + slice.len(),
        }];
    }

    let mut groups: Vec<Range<usize>> = Vec::new();
    let mut group_start = atomic_blocks[0].0.start;
    let mut group_end = atomic_blocks[0].0.end;

    for (range, _) in atomic_blocks.into_iter().skip(1) {
        let candidate = &slice[group_start..range.end];
        let count = plain_text(candidate, options, include_code).chars().count();
        if count <= limit {
            group_end = range.end;
        } else {
            groups.push(base_offset + group_start..base_offset + group_end);
            group_start = range.start;
            group_end = range.end;
        }
    }
    groups.push(base_offset + group_start..base_offset + group_end);
    groups
}

fn top_level_blocks(slice: &str) -> Vec<(Range<usize>, bool)> {
    let mut blocks = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut is_code = false;

    for (event, range) in parser(slice).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0 {
                    start = clamp_char_boundary(slice, range.start);
                    is_code = matches!(tag, Tag::CodeBlock(_));
                }
                depth += 1;
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let end = clamp_char_boundary(slice, range.end.max(start));
                    if end > start {
                        blocks.push((start..end, is_code));
                    }
                    is_code = false;
                }
            }
            Event::Rule | Event::Html(_) if depth == 0 => {
                let s = clamp_char_boundary(slice, range.start);
                let e = clamp_char_boundary(slice, range.end.max(s));
                if e > s {
                    blocks.push((s..e, false));
                }
            }
            _ => {}
        }
    }

    if blocks.is_empty() && !slice.trim().is_empty() {
        blocks.push((0..slice.len(), false));
    }
    blocks
}

fn split_oversized_block(
    block: &str,
    limit: usize,
    options: &RenderOptions,
    include_code: bool,
) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut cur_start = 0usize;
    let mut cur_end = 0usize;

    for line in block.split_inclusive('\n') {
        let line_start = cur_end;
        let line_end = line_start + line.len();
        let line_chars = plain_text(line, options, include_code).chars().count();
        if line_chars > limit {
            if cur_end > cur_start {
                out.push(cur_start..cur_end);
            }
            let mut pos = line_start;
            while pos < line_end {
                let next = block[pos..line_end]
                    .char_indices()
                    .nth(limit)
                    .map_or(line_end, |(rel, _)| pos + rel);
                out.push(pos..next);
                pos = next;
            }
            cur_start = line_end;
            cur_end = line_end;
            continue;
        }

        if cur_end > cur_start {
            let candidate_chars = plain_text(&block[cur_start..line_end], options, include_code)
                .chars()
                .count();
            if candidate_chars > limit {
                out.push(cur_start..cur_end);
                cur_start = line_start;
            }
        }
        cur_end = line_end;
    }

    if cur_end > cur_start {
        out.push(cur_start..cur_end);
    }
    if out.is_empty() && !block.is_empty() {
        out.push(0..block.len());
    }
    out
}

pub(crate) fn plain_text(slice: &str, options: &RenderOptions, include_code: bool) -> String {
    let events = document_events(slice);
    let mut out = String::new();
    let mut code_block = false;
    let mut image_depth = 0usize;
    let mut index = 0usize;

    while index < events.len() {
        let (event, _) = &events[index];
        match event {
            Event::Start(Tag::CodeBlock(_)) => {
                code_block = true;
                index += 1;
            }
            Event::End(TagEnd::CodeBlock) => {
                if include_code {
                    push_block_break(&mut out);
                }
                code_block = false;
                index += 1;
            }
            Event::Start(Tag::Image { .. }) => {
                image_depth += 1;
                index += 1;
            }
            Event::End(TagEnd::Image) => {
                image_depth = image_depth.saturating_sub(1);
                index += 1;
            }
            Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::BlockQuote(_)
                | TagEnd::Item
                | TagEnd::Table
                | TagEnd::TableHead
                | TagEnd::TableRow,
            ) => {
                push_block_break(&mut out);
                index += 1;
            }
            Event::End(TagEnd::TableCell) => {
                if !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
                index += 1;
            }
            Event::SoftBreak | Event::HardBreak if !code_block => {
                if !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
                index += 1;
            }
            Event::Code(code) if include_code => {
                out.push_str(code);
                index += 1;
            }
            Event::InlineMath(math) | Event::DisplayMath(math) if image_depth == 0 => {
                out.push_str(math);
                index += 1;
            }
            Event::Text(text) if code_block => {
                if include_code {
                    out.push_str(text);
                }
                index += 1;
            }
            Event::Text(_) if !code_block && image_depth == 0 => {
                let (run, count) = TextRun::read(&events[index..], slice);
                for span in run.spans() {
                    match span {
                        Span::Term(raw, _) => {
                            if let Some(label) = term_label(raw, options) {
                                out.push_str(label);
                            } else {
                                out.push_str(raw);
                            }
                        }
                        Span::Wiki(raw, _) => {
                            if raw.starts_with("![[") {
                                continue;
                            }
                            if let Some(target) = Target::wiki(raw) {
                                out.push_str(target.label);
                            } else {
                                out.push_str(raw);
                            }
                        }
                        _ => out.push_str(span.text()),
                    }
                }
                index += count;
            }
            _ => {
                index += 1;
            }
        }
    }

    normalize_plain_text(&out)
}

fn push_block_break(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn term_label<'a>(raw: &'a str, options: &'a RenderOptions) -> Option<&'a str> {
    let inner = raw.strip_prefix("[[term:")?.strip_suffix("]]")?;
    let (id, label) = inner
        .split_once('|')
        .map_or((inner, None), |(id, label)| (id, Some(label)));
    let id = id.trim();
    if id.is_empty() {
        return None;
    }
    Some(
        label
            .filter(|l| !l.is_empty())
            .or_else(|| options.glossary.get(id).map(|entry| entry.title.as_str()))
            .unwrap_or(id),
    )
}

fn normalize_plain_text(raw: &str) -> String {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if lines.last().is_some_and(|prev: &String| !prev.is_empty()) {
                lines.push(String::new());
            }
        } else {
            lines.push(trimmed.to_owned());
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

fn trimmed_subrange(source: &str, range: Range<usize>) -> Option<(usize, usize)> {
    let slice = source.get(range.clone())?;
    let trimmed = slice.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lead = slice.len() - slice.trim_start().len();
    let start = range.start + lead;
    let end = start + trimmed.len();
    Some((start, end))
}

fn clamp_char_boundary(source: &str, mut offset: usize) -> usize {
    if offset > source.len() {
        offset = source.len();
    }
    while offset > 0 && !source.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

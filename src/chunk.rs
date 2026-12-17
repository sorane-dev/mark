// SPDX-License-Identifier: MIT OR Apache-2.0

//! Edition-safe structured chunking for search indexing and RAG pipelines.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    ops::Range,
};

use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Audience, ManualProfile, Metadata, MetadataError, RenderOptions, TextSpan,
    analyze::analyze_internal,
    inline::{Span, TextRun},
    local_links::Target,
    metadata::parse_yaml,
    policy::{format_policies_plain_text, parse_policy_fence, parse_policy_refs_entries},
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
    /// Number of trailing characters from the previous sub-chunk to prepend as overlap when splitting.
    pub overlap_chars: usize,
    /// Attach definitions of footnotes referenced inside each chunk to `footnotes` and `text`.
    pub attach_referenced_footnotes: bool,
    /// Repeat GFM pipe table header rows when a large table is split across chunks.
    pub repeat_table_headers: bool,
    /// Expand structured fences (`policy`, `policy-list`, `policy-refs`, `roadmap`, `arch`, etc.) into readable text.
    pub expand_structured_fences: bool,
    /// Optional document identifier propagated onto each chunk.
    pub doc_id: Option<String>,
}

impl Default for ChunkOptions {
    fn default() -> Self {
        Self {
            max_chars: None,
            max_heading_level: 6,
            include_code_in_text: true,
            overlap_chars: 0,
            attach_referenced_footnotes: false,
            repeat_table_headers: false,
            expand_structured_fences: false,
            doc_id: None,
        }
    }
}

/// A footnote definition referenced within a chunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChunkFootnote {
    pub label: String,
    pub text: String,
}

/// A single edition-filtered chunk suitable for search or vector indexing.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentChunk {
    pub id: String,
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<String>,
    pub heading_path: Vec<String>,
    pub heading_id: Option<String>,
    pub level: Option<u8>,
    pub span: TextSpan,
    pub markdown: String,
    pub text: String,
    pub char_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub footnotes: Vec<ChunkFootnote>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, Value>,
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

#[derive(Clone)]
struct SubChunkRange {
    range: Range<usize>,
    table_header: Option<String>,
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
    let (footnote_defs, footnote_refs) = if chunk_options.attach_referenced_footnotes {
        collect_footnotes(
            body_text,
            options,
            chunk_options.include_code_in_text,
            chunk_options.expand_structured_fences,
            &ctx.policy_titles,
        )
    } else {
        (HashMap::new(), Vec::new())
    };
    let doc_meta = extract_doc_metadata(ctx.analysis.metadata.as_ref());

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
        let full_text = plain_text_with_options(
            slice,
            options,
            chunk_options.include_code_in_text,
            chunk_options.expand_structured_fences,
            &ctx.policy_titles,
        );
        let full_chars = full_text.chars().count();

        let mut single_chunk_text = None;
        let subranges: Vec<SubChunkRange> = match max_chars {
            Some(limit) if full_chars > limit => split_section_ranges(
                slice,
                trim_start,
                limit,
                options,
                chunk_options,
                &ctx.policy_titles,
            ),
            _ => {
                single_chunk_text = Some(full_text);
                vec![SubChunkRange {
                    range: Range {
                        start: trim_start,
                        end: trim_end,
                    },
                    table_header: None,
                }]
            }
        };

        let multi = subranges.len() > 1;
        let mut prev_primary_text: Option<String> = None;
        for (part, sub) in subranges.into_iter().enumerate() {
            let Some((seg_start, seg_end)) = trimmed_subrange(body_text, sub.range) else {
                continue;
            };
            let raw_markdown = &body_text[seg_start..seg_end];
            let markdown = match &sub.table_header {
                Some(header) if !raw_markdown.starts_with(header.trim_end()) => {
                    format!("{header}{raw_markdown}")
                }
                _ => raw_markdown.to_owned(),
            };
            let primary_text = if let Some(cached) = single_chunk_text.take()
                && sub.table_header.is_none()
                && seg_start == trim_start
                && seg_end == trim_end
            {
                cached
            } else {
                plain_text_with_options(
                    &markdown,
                    options,
                    chunk_options.include_code_in_text,
                    chunk_options.expand_structured_fences,
                    &ctx.policy_titles,
                )
            };
            let mut text = if part > 0 && chunk_options.overlap_chars > 0 {
                if let Some(prev) = &prev_primary_text {
                    let overlap = tail_overlap(prev, chunk_options.overlap_chars);
                    if overlap.is_empty() {
                        primary_text.clone()
                    } else {
                        format!("{overlap}\n{primary_text}")
                    }
                } else {
                    primary_text.clone()
                }
            } else {
                primary_text.clone()
            };
            prev_primary_text = Some(primary_text);

            let footnotes = if chunk_options.attach_referenced_footnotes {
                collect_chunk_footnotes(seg_start..seg_end, &footnote_refs, &footnote_defs)
            } else {
                Vec::new()
            };
            if chunk_options.attach_referenced_footnotes && !footnotes.is_empty() {
                text.push_str("\n\n[脚注]");
                for note in &footnotes {
                    let _ = write!(text, "\n- [{}]: {}", note.label, note.text);
                }
            }

            let char_count = text.chars().count();
            let orig_start = ctx.body.original(seg_start);
            let orig_end = ctx.body.original_end(seg_start, seg_end);
            let span = ctx.line_index.span_of(orig_start, orig_end);
            let id = if multi {
                format!("{}#{}", section.base_id, part + 1)
            } else {
                section.base_id.clone()
            };
            let metadata = build_chunk_metadata(&doc_meta, raw_markdown, options);

            chunks.push(DocumentChunk {
                id,
                index: chunks.len(),
                doc_id: chunk_options.doc_id.clone(),
                heading_path: section.heading_path.clone(),
                heading_id: section.heading_id.clone(),
                level: section.level,
                span,
                markdown,
                text,
                char_count,
                footnotes,
                metadata,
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
    chunk_options: &ChunkOptions,
    policy_titles: &BTreeMap<String, String>,
) -> Vec<SubChunkRange> {
    let block_ranges = top_level_blocks(slice);
    let mut atomic_blocks: Vec<(Range<usize>, bool, Option<String>, usize)> = Vec::new();

    for (range, is_code) in block_ranges {
        let block = &slice[range.clone()];
        let count = plain_text_with_options(
            block,
            options,
            chunk_options.include_code_in_text,
            chunk_options.expand_structured_fences,
            policy_titles,
        )
        .chars()
        .count();
        if !is_code && count > limit {
            let table_header = chunk_options
                .repeat_table_headers
                .then(|| pipe_table_header_prefix(block))
                .flatten();
            let subs = split_oversized_block(
                block,
                limit,
                options,
                chunk_options,
                policy_titles,
                table_header.as_deref(),
            );
            for (sub_idx, (sub, sub_chars)) in subs.into_iter().enumerate() {
                let hdr = if sub_idx > 0 {
                    table_header.clone()
                } else {
                    None
                };
                atomic_blocks.push((
                    range.start + sub.start..range.start + sub.end,
                    false,
                    hdr,
                    sub_chars,
                ));
            }
        } else {
            atomic_blocks.push((range, is_code, None, count));
        }
    }

    if atomic_blocks.is_empty() {
        return vec![SubChunkRange {
            range: Range {
                start: base_offset,
                end: base_offset + slice.len(),
            },
            table_header: None,
        }];
    }

    let mut groups: Vec<SubChunkRange> = Vec::new();
    let mut group_start = atomic_blocks[0].0.start;
    let mut group_end = atomic_blocks[0].0.end;
    let mut group_hdr = atomic_blocks[0].2.clone();
    let mut group_chars = atomic_blocks[0].3;

    for (range, _, hdr, block_chars) in atomic_blocks.into_iter().skip(1) {
        let sep = if group_chars > 0 && block_chars > 0 {
            2
        } else {
            0
        };
        let candidate_chars = group_chars + sep + block_chars;
        if candidate_chars <= limit && hdr.is_none() {
            group_end = range.end;
            group_chars = candidate_chars;
        } else {
            groups.push(SubChunkRange {
                range: base_offset + group_start..base_offset + group_end,
                table_header: group_hdr,
            });
            group_start = range.start;
            group_end = range.end;
            group_hdr = hdr;
            group_chars = block_chars;
        }
    }
    groups.push(SubChunkRange {
        range: base_offset + group_start..base_offset + group_end,
        table_header: group_hdr,
    });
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
    chunk_options: &ChunkOptions,
    policy_titles: &BTreeMap<String, String>,
    table_header: Option<&str>,
) -> Vec<(Range<usize>, usize)> {
    let mut out = Vec::new();
    let mut cur_start = 0usize;
    let mut cur_end = 0usize;
    let header_len = table_header.map_or(0, str::len);
    let header_chars = table_header.map_or(0, |h| {
        plain_text_with_options(
            h,
            options,
            chunk_options.include_code_in_text,
            chunk_options.expand_structured_fences,
            policy_titles,
        )
        .chars()
        .count()
    });
    let mut cur_chars = if table_header.is_some() {
        header_chars
    } else {
        0
    };

    for line in block.split_inclusive('\n') {
        let line_start = cur_end;
        let line_end = line_start + line.len();
        if table_header.is_some() && line_end <= header_len {
            cur_end = line_end;
            continue;
        }
        let line_chars = plain_text_with_options(
            line,
            options,
            chunk_options.include_code_in_text,
            chunk_options.expand_structured_fences,
            policy_titles,
        )
        .chars()
        .count();
        let has_repeated_header = table_header.is_some() && !out.is_empty();
        let effective_limit = if has_repeated_header {
            limit.saturating_sub(header_chars).max(16)
        } else {
            limit
        };
        if line_chars > effective_limit {
            if cur_end > cur_start {
                let total_chars = if has_repeated_header {
                    header_chars
                        + if header_chars > 0 && cur_chars > 0 {
                            2
                        } else {
                            0
                        }
                        + cur_chars
                } else {
                    cur_chars
                };
                out.push((cur_start..cur_end, total_chars));
            }
            for sub in split_long_line_at_sentence(line, effective_limit) {
                let sub_chars = line[sub.start..sub.end].chars().count();
                let sub_has_repeated = table_header.is_some() && !out.is_empty();
                let total_chars = if sub_has_repeated {
                    header_chars
                        + if header_chars > 0 && sub_chars > 0 {
                            2
                        } else {
                            0
                        }
                        + sub_chars
                } else {
                    sub_chars
                };
                out.push((line_start + sub.start..line_start + sub.end, total_chars));
            }
            cur_start = line_end;
            cur_end = line_end;
            cur_chars = 0;
            continue;
        }

        if cur_end > cur_start {
            let sep = if cur_chars > 0 && line_chars > 0 {
                if table_header.is_some() { 2 } else { 1 }
            } else {
                0
            };
            if cur_chars + sep + line_chars > effective_limit {
                let total_chars = if has_repeated_header {
                    header_chars
                        + if header_chars > 0 && cur_chars > 0 {
                            2
                        } else {
                            0
                        }
                        + cur_chars
                } else {
                    cur_chars
                };
                out.push((cur_start..cur_end, total_chars));
                cur_start = line_start;
                cur_chars = line_chars;
            } else {
                cur_chars += sep + line_chars;
            }
        } else {
            cur_chars = line_chars;
        }
        cur_end = line_end;
    }

    if cur_end > cur_start {
        let has_repeated_header = table_header.is_some() && !out.is_empty();
        let total_chars = if has_repeated_header {
            header_chars
                + if header_chars > 0 && cur_chars > 0 {
                    2
                } else {
                    0
                }
                + cur_chars
        } else {
            cur_chars
        };
        out.push((cur_start..cur_end, total_chars));
    }
    if out.is_empty() && !block.is_empty() {
        let block_chars = plain_text_with_options(
            block,
            options,
            chunk_options.include_code_in_text,
            chunk_options.expand_structured_fences,
            policy_titles,
        )
        .chars()
        .count();
        out.push((0..block.len(), block_chars));
    }
    out
}

fn split_long_line_at_sentence(line: &str, limit: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let min_break_chars = (limit / 2).max(1);
    while pos < line.len() {
        let rest = &line[pos..];
        let mut count = 0usize;
        let mut hard_end = rest.len();
        let mut strong_break = None;
        let mut weak_break = None;

        for (byte_idx, ch) in rest.char_indices() {
            count += 1;
            let after = byte_idx + ch.len_utf8();
            if count >= min_break_chars && count <= limit {
                if matches!(ch, '。' | '！' | '？')
                    || (matches!(ch, '.' | '!' | '?')
                        && rest[after..].starts_with(|c: char| c.is_whitespace()))
                {
                    strong_break = Some(after);
                } else if ch == '、' {
                    weak_break = Some(after);
                }
            }
            if count == limit {
                hard_end = after;
                break;
            }
        }

        let rel_end = if count < limit {
            rest.len()
        } else {
            strong_break.or(weak_break).unwrap_or(hard_end)
        };
        let min_end = pos + rest.chars().next().map_or(0, char::len_utf8);
        let end = (pos + rel_end).max(min_end).min(line.len());
        out.push(pos..end);
        pos = end;
    }
    out
}

fn pipe_table_header_prefix(block: &str) -> Option<String> {
    let mut lines = block.split_inclusive('\n');
    let first = lines.next()?;
    let second = lines.next()?;
    let t1 = first.trim();
    let t2 = second.trim();
    if !t1.contains('|') || !t2.contains('|') {
        return None;
    }
    let is_delim = t2.trim_matches('|').split('|').all(|cell| {
        let c = cell.trim();
        !c.is_empty() && c.bytes().all(|b| matches!(b, b'-' | b':' | b' ')) && c.contains('-')
    });
    is_delim.then(|| format!("{first}{second}"))
}

fn tail_overlap(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total == 0 || max_chars == 0 {
        return String::new();
    }
    let skip = total.saturating_sub(max_chars);
    let byte_start = text.char_indices().nth(skip).map_or(0, |(idx, _)| idx);
    let candidate = &text[byte_start..];
    if let Some(pos) = candidate.find('\n')
        && pos + 1 < candidate.len()
    {
        return candidate[pos + 1..].trim_start().to_owned();
    }
    for delim in ['。', '！', '？'] {
        if let Some(pos) = candidate.find(delim) {
            let after = pos + delim.len_utf8();
            if after < candidate.len() {
                return candidate[after..].trim_start().to_owned();
            }
        }
    }
    candidate.trim().to_owned()
}

fn plain_text_with_options(
    slice: &str,
    options: &RenderOptions,
    include_code: bool,
    expand_fences: bool,
    policy_titles: &BTreeMap<String, String>,
) -> String {
    let normalized = crate::myst::normalize(slice);
    let events = document_events(&normalized.text);
    plain_text_from_events(
        &events,
        normalized.text.as_ref(),
        Some(&normalized),
        options,
        include_code,
        expand_fences,
        policy_titles,
    )
}

fn plain_text_from_events(
    events: &[(Event<'_>, Range<usize>)],
    slice: &str,
    normalized: Option<&crate::myst::Normalized<'_>>,
    options: &RenderOptions,
    include_code: bool,
    expand_fences: bool,
    policy_titles: &BTreeMap<String, String>,
) -> String {
    let mut out = String::new();
    let mut code_block = false;
    let mut code_lang: Option<String> = None;
    let mut code_buf = String::new();
    let mut image_depth = 0usize;
    let mut index = 0usize;

    while index < events.len() {
        let (event, range) = &events[index];
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                code_block = true;
                code_buf.clear();
                code_lang = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .map(|s| s.to_ascii_lowercase()),
                    CodeBlockKind::Indented => None,
                };
                index += 1;
            }
            Event::End(TagEnd::CodeBlock) => {
                let expanded = if expand_fences {
                    code_lang
                        .as_deref()
                        .and_then(|lang| expand_fence_text(lang, &code_buf, policy_titles))
                } else {
                    None
                };
                if let Some(text) = expanded {
                    if !text.is_empty() {
                        push_block_break(&mut out);
                        out.push_str(&text);
                        push_block_break(&mut out);
                    }
                } else if include_code {
                    out.push_str(&code_buf);
                    push_block_break(&mut out);
                }
                code_buf.clear();
                code_lang = None;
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
            Event::Html(_) => {
                if let Some(marker) = normalized.and_then(|n| n.layout_marker(range.start))
                    && let Some(label) = &marker.plain_label
                {
                    push_block_break(&mut out);
                    out.push_str(label);
                    push_block_break(&mut out);
                }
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
                code_buf.push_str(text);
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
                        Span::CrossRef(raw, _) => {
                            if let Some(pid) = raw.strip_prefix("@policy:")
                                && let Some(title) = policy_titles.get(pid)
                            {
                                let _ = write!(out, "{pid} {title}");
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

fn expand_fence_text(
    lang: &str,
    source: &str,
    policy_titles: &BTreeMap<String, String>,
) -> Option<String> {
    match lang {
        "policy" | "policy-list" => {
            let items = parse_policy_fence(source).ok()?;
            Some(format_policies_plain_text(&items))
        }
        "policy-refs" => {
            let entries = parse_policy_refs_entries(source).ok()?;
            let mut out = String::from("【施策例】");
            for entry in entries {
                let title = entry
                    .title
                    .as_deref()
                    .or_else(|| policy_titles.get(&entry.id).map(String::as_str));
                match title {
                    Some(t) if !t.is_empty() => {
                        let _ = write!(out, "\n・ {} {}", entry.id, t);
                    }
                    _ => {
                        let _ = write!(out, "\n・ {}", entry.id);
                    }
                }
            }
            Some(out)
        }
        "roadmap" | "gantt" => format_roadmap_plain_text(source),
        "arch" | "c4" => format_arch_plain_text(source),
        "sheet" | "overview-sheet" | "policy-sheet" => {
            let spec = crate::sheet::parse_sheet_fence(source).ok()?;
            Some(crate::sheet::format_sheet_plain_text(&spec))
        }
        "era-timeline" | "policy-timeline" => {
            let spec = crate::visuals::parse_era_timeline_fence(source).ok()?;
            Some(crate::visuals::format_era_timeline_plain_text(&spec))
        }
        "annotated-image" | "callout-image" => {
            let spec = crate::visuals::parse_annotated_image_fence(source).ok()?;
            Some(crate::visuals::format_annotated_image_plain_text(&spec))
        }
        _ => None,
    }
}

fn format_roadmap_plain_text(source: &str) -> Option<String> {
    let val: Value = parse_yaml(source).ok()?;
    let obj = val.as_object()?;
    let periods: Vec<String> = obj
        .get("periods")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(scalar_as_string).collect())
        .unwrap_or_default();
    let lanes = obj.get("lanes")?.as_array()?;
    let mut out = String::from("[工程表]");
    if !periods.is_empty() {
        let _ = write!(out, "\n期間: {}", periods.join(" / "));
    }
    for lane in lanes {
        let lane_label = lane
            .get("label")
            .and_then(scalar_as_string)
            .unwrap_or_default();
        if let Some(items) = lane.get("items").and_then(Value::as_array) {
            for item in items {
                let label = item
                    .get("label")
                    .and_then(scalar_as_string)
                    .unwrap_or_default();
                if label.is_empty() {
                    continue;
                }
                let start = item
                    .get("start")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .clamp(1, u64::from(u32::MAX)) as usize;
                let span = item
                    .get("span")
                    .and_then(Value::as_u64)
                    .unwrap_or(1)
                    .min(u64::from(u32::MAX)) as usize;
                let milestone = item
                    .get("milestone")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let span_end = start.saturating_add(span.saturating_sub(1));
                let period_desc = if !periods.is_empty() && start >= 1 && start <= periods.len() {
                    let end = span_end.min(periods.len()).max(start);
                    if start == end {
                        periods[start - 1].clone()
                    } else {
                        format!("{}〜{}", periods[start - 1], periods[end - 1])
                    }
                } else {
                    format!("{start}..{span_end}")
                };
                let mark = if milestone {
                    " [マイルストーン]"
                } else {
                    ""
                };
                if lane_label.is_empty() {
                    let _ = write!(out, "\n・ {label}（{period_desc}）{mark}");
                } else {
                    let _ = write!(out, "\n・ [{lane_label}] {label}（{period_desc}）{mark}");
                }
            }
        }
    }
    Some(out)
}

fn format_arch_plain_text(source: &str) -> Option<String> {
    let val: Value = parse_yaml(source).ok()?;
    let obj = val.as_object()?;
    let mut out = String::from("[構成図]");
    if let Some(nodes) = obj.get("nodes").and_then(Value::as_array) {
        let labels: Vec<String> = nodes
            .iter()
            .filter_map(|n| {
                let id = n.get("id").and_then(scalar_as_string)?;
                let label = n.get("label").and_then(scalar_as_string);
                Some(match label {
                    Some(l) if l != id => format!("{l}({id})"),
                    _ => id,
                })
            })
            .collect();
        if !labels.is_empty() {
            let _ = write!(out, "\n構成要素: {}", labels.join("、"));
        }
    }
    if let Some(edges) = obj.get("edges").and_then(Value::as_array) {
        for edge in edges {
            if let Some(s) = edge.as_str() {
                let _ = write!(out, "\n・ {s}");
            } else if let Some(m) = edge.as_object() {
                let from = m.get("from").and_then(scalar_as_string).unwrap_or_default();
                let to = m.get("to").and_then(scalar_as_string).unwrap_or_default();
                let label = m.get("label").and_then(scalar_as_string);
                if !from.is_empty() && !to.is_empty() {
                    match label {
                        Some(l) => {
                            let _ = write!(out, "\n・ {from} -> {to}: {l}");
                        }
                        None => {
                            let _ = write!(out, "\n・ {from} -> {to}");
                        }
                    }
                }
            }
        }
    }
    Some(out)
}

fn scalar_as_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_owned())
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

struct FootnoteRefOccurrence {
    range: Range<usize>,
    key: String,
}

fn collect_footnotes(
    body_text: &str,
    options: &RenderOptions,
    include_code: bool,
    expand_fences: bool,
    policy_titles: &BTreeMap<String, String>,
) -> (
    HashMap<String, (String, String)>,
    Vec<FootnoteRefOccurrence>,
) {
    let mut defs = HashMap::new();
    let mut refs = Vec::new();
    let events = document_events(body_text);
    let mut image_depth = 0usize;
    let mut i = 0usize;
    while i < events.len() {
        match &events[i].0 {
            Event::Start(Tag::Image { .. }) => {
                image_depth += 1;
                i += 1;
            }
            Event::End(TagEnd::Image) => {
                image_depth = image_depth.saturating_sub(1);
                i += 1;
            }
            Event::FootnoteReference(label) if image_depth == 0 => {
                refs.push(FootnoteRefOccurrence {
                    range: events[i].1.clone(),
                    key: label.to_lowercase(),
                });
                i += 1;
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                let mut depth = 1usize;
                let mut end = i + 1;
                while end < events.len() {
                    match &events[end].0 {
                        Event::Start(Tag::FootnoteDefinition(_)) => depth += 1,
                        Event::End(TagEnd::FootnoteDefinition) => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    end += 1;
                }
                let inner = &events[i + 1..end];
                let text = plain_text_from_events(
                    inner,
                    body_text,
                    None,
                    options,
                    include_code,
                    expand_fences,
                    policy_titles,
                );
                let key = label.to_lowercase();
                defs.entry(key).or_insert_with(|| (label.to_string(), text));
                i = end + 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    (defs, refs)
}

fn collect_chunk_footnotes(
    range: Range<usize>,
    footnote_refs: &[FootnoteRefOccurrence],
    footnote_defs: &HashMap<String, (String, String)>,
) -> Vec<ChunkFootnote> {
    if footnote_defs.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for occ in footnote_refs {
        if occ.range.start >= range.start
            && occ.range.end <= range.end
            && !seen.contains(&occ.key)
            && let Some((orig_label, text)) = footnote_defs.get(&occ.key)
        {
            seen.push(occ.key.clone());
            out.push(ChunkFootnote {
                label: orig_label.clone(),
                text: text.clone(),
            });
        }
    }
    out
}

fn extract_doc_metadata(metadata: Option<&Metadata>) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let Some(meta) = metadata else {
        return out;
    };
    for key in [
        "title",
        "subtitle",
        "doc_part",
        "fiscal_year",
        "pillar",
        "category",
        "tags",
        "date",
        "organization",
    ] {
        if let Some(v) = meta.values.get(key) {
            out.insert(key.to_owned(), v.clone());
        }
    }
    out
}

fn build_chunk_metadata(
    doc_meta: &BTreeMap<String, Value>,
    raw_markdown: &str,
    options: &RenderOptions,
) -> BTreeMap<String, Value> {
    let mut meta = doc_meta.clone();
    let mut policy_ids: Vec<String> = Vec::new();
    let mut lead_ministries: Vec<String> = Vec::new();
    let mut related_ministries: Vec<String> = Vec::new();
    let mut deadlines: Vec<String> = Vec::new();
    let mut pillars: Vec<String> = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    let mut policy_refs: Vec<String> = Vec::new();
    let mut glossary_map: serde_json::Map<String, Value> = serde_json::Map::new();

    let push_unique = |vec: &mut Vec<String>, val: String| {
        if !val.is_empty() && !vec.contains(&val) {
            vec.push(val);
        }
    };

    let events = document_events(raw_markdown);
    let mut i = 0usize;
    let mut code_block = false;
    while i < events.len() {
        match &events[i].0 {
            Event::Start(Tag::CodeBlock(kind)) => {
                code_block = true;
                if let CodeBlockKind::Fenced(info) = kind {
                    let lang = info.split_whitespace().next().unwrap_or_default();
                    if matches!(lang, "policy" | "policy-list" | "policy-refs") {
                        let mut content = String::new();
                        let mut j = i + 1;
                        while j < events.len() {
                            match &events[j].0 {
                                Event::Text(t) => content.push_str(t),
                                Event::End(TagEnd::CodeBlock) => break,
                                _ => {}
                            }
                            j += 1;
                        }
                        if matches!(lang, "policy" | "policy-list")
                            && let Ok(items) = parse_policy_fence(&content)
                        {
                            for item in items {
                                push_unique(&mut policy_ids, item.id);
                                if let Some(lead) = item.lead_ministry {
                                    push_unique(&mut lead_ministries, lead);
                                }
                                for rel in item.related_ministries {
                                    push_unique(&mut related_ministries, rel);
                                }
                                if let Some(dl) = item.deadline {
                                    push_unique(&mut deadlines, dl);
                                }
                                if let Some(p) = item.pillar {
                                    push_unique(&mut pillars, p);
                                }
                                for t in item.tags {
                                    push_unique(&mut tags, t);
                                }
                                for r in item.refs {
                                    push_unique(&mut policy_refs, r);
                                }
                            }
                        } else if lang == "policy-refs"
                            && let Ok(entries) = parse_policy_refs_entries(&content)
                        {
                            for entry in entries {
                                push_unique(&mut policy_refs, entry.id);
                            }
                        }
                        code_block = false;
                        i = j + 1;
                        continue;
                    }
                }
                i += 1;
            }
            Event::End(TagEnd::CodeBlock) => {
                code_block = false;
                i += 1;
            }
            Event::Text(_) if !code_block => {
                let (run, count) = TextRun::read(&events[i..], raw_markdown);
                for span in run.spans() {
                    match span {
                        Span::CrossRef(raw, _) => {
                            if let Some(pid) = raw.strip_prefix("@policy:") {
                                push_unique(&mut policy_refs, pid.to_owned());
                            }
                        }
                        Span::Term(raw, _) => {
                            if let Some(inner) = raw
                                .strip_prefix("[[term:")
                                .and_then(|s| s.strip_suffix("]]"))
                            {
                                let id = inner.split_once('|').map_or(inner, |(id, _)| id).trim();
                                if let Some(entry) = options.glossary.get(id) {
                                    let desc = entry.description.as_deref().unwrap_or(&entry.title);
                                    glossary_map
                                        .insert(id.to_owned(), Value::String(desc.to_owned()));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                i += count;
            }
            _ => {
                i += 1;
            }
        }
    }

    let insert_vec = |map: &mut BTreeMap<String, Value>, key: &str, items: Vec<String>| {
        if !items.is_empty() {
            map.insert(
                key.to_owned(),
                Value::Array(items.into_iter().map(Value::String).collect()),
            );
        }
    };
    insert_vec(&mut meta, "policy_ids", policy_ids);
    insert_vec(&mut meta, "lead_ministries", lead_ministries);
    insert_vec(&mut meta, "related_ministries", related_ministries);
    insert_vec(&mut meta, "deadlines", deadlines);
    insert_vec(&mut meta, "pillars", pillars);
    insert_vec(&mut meta, "policy_tags", tags);
    insert_vec(&mut meta, "policy_refs", policy_refs);
    if !glossary_map.is_empty() {
        meta.insert("glossary".to_owned(), Value::Object(glossary_map));
    }
    meta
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

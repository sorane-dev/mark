// SPDX-License-Identifier: MIT OR Apache-2.0

//! Edition-safe structured chunking for search indexing and RAG pipelines.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    ops::Range,
};

mod metadata;
mod split;
mod text;

pub(crate) use text::expand_fence_text;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Audience, ManualProfile, Metadata, MetadataError, RenderOptions, TextSpan,
    analysis::analyze::analyze_internal,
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
pub(super) struct SubChunkRange {
    pub(super) range: Range<usize>,
    pub(super) table_header: Option<String>,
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
        metadata::collect_footnotes(
            body_text,
            options,
            chunk_options.include_code_in_text,
            chunk_options.expand_structured_fences,
            &ctx.policy_titles,
        )
    } else {
        (HashMap::new(), Vec::new())
    };
    let doc_meta = metadata::extract_doc_metadata(ctx.analysis.metadata.as_ref());

    let mut splitting = Vec::new();
    let mut prev_start = 0usize;
    for (heading, &raw_start) in ctx
        .analysis
        .headings
        .iter()
        .zip(ctx.heading_body_starts.iter())
    {
        if heading.level <= max_level {
            let start = body_text.floor_char_boundary(raw_start.max(prev_start));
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
        let full_text = text::plain_text_with_options(
            slice,
            options,
            chunk_options.include_code_in_text,
            chunk_options.expand_structured_fences,
            &ctx.policy_titles,
        );
        let full_chars = full_text.chars().count();

        let mut single_chunk_text = None;
        let subranges: Vec<SubChunkRange> = match max_chars {
            Some(limit) if full_chars > limit => split::split_section_ranges(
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
                text::plain_text_with_options(
                    &markdown,
                    options,
                    chunk_options.include_code_in_text,
                    chunk_options.expand_structured_fences,
                    &ctx.policy_titles,
                )
            };
            let mut text = if part > 0 && chunk_options.overlap_chars > 0 {
                if let Some(prev) = &prev_primary_text {
                    let overlap = split::tail_overlap(prev, chunk_options.overlap_chars);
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
                metadata::collect_chunk_footnotes(
                    seg_start..seg_end,
                    &footnote_refs,
                    &footnote_defs,
                )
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
            let metadata = metadata::build_chunk_metadata(&doc_meta, raw_markdown, options);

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

pub(super) fn trimmed_subrange(source: &str, range: Range<usize>) -> Option<(usize, usize)> {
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

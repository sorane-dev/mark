// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, ops::Range};

use pulldown_cmark::{Event, Tag};

use crate::{RenderOptions, render::parser};

use super::{ChunkOptions, SubChunkRange, text::plain_text_with_options};

pub(super) fn split_section_ranges(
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
                    start = slice.floor_char_boundary(range.start);
                    is_code = matches!(tag, Tag::CodeBlock(_));
                }
                depth += 1;
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let end = slice.floor_char_boundary(range.end.max(start));
                    if end > start {
                        blocks.push((start..end, is_code));
                    }
                    is_code = false;
                }
            }
            Event::Rule | Event::Html(_) if depth == 0 => {
                let s = slice.floor_char_boundary(range.start);
                let e = slice.floor_char_boundary(range.end.max(s));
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

pub(super) fn tail_overlap(text: &str, max_chars: usize) -> String {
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

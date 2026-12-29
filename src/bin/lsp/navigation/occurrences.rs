// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{DocumentAnalysis, LinkKind};

use super::{
    super::{
        helpers::{
            find_var_definition_span, front_matter_end, parse_code_fence_opener, placeholder_at,
        },
        workspace::WorkspaceIndex,
    },
    scan::{CROSSREF_TOKEN, VAR_TOKEN, in_ranges, inline_code_ranges},
};

pub(in super::super) fn collect_policy_occurrences(
    text: &str,
) -> Vec<(String, usize, usize, bool)> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize, &str)> = None;
    let mut offset = 0usize;

    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start();

        if let Some((fc, width, lang)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
                continue;
            }
            if matches!(lang, "policy" | "policy-list")
                && let Some((id, start, end)) = parse_policy_def_id_line(line, line_start)
            {
                out.push((id, start, end, true));
            } else if lang == "policy-refs"
                && let Some((id, start, end)) = parse_policy_refs_line(line, line_start)
            {
                out.push((id, start, end, false));
            }
            continue;
        }

        if let Some((fc, width, lang)) = parse_code_fence_opener(trimmed) {
            fence = Some((fc, width, lang));
            continue;
        }

        let code_ranges = inline_code_ranges(line);
        for caps in CROSSREF_TOKEN.captures_iter(line) {
            let Some(m) = caps.get(1) else {
                continue;
            };
            if in_ranges(&code_ranges, m.start()) {
                continue;
            }
            if let Some(pid) = m.as_str().strip_prefix("policy:") {
                let start = line_start + m.start() + "policy:".len();
                let end = line_start + m.end();
                out.push((pid.to_owned(), start, end, false));
            }
        }
    }

    out
}

fn parse_policy_def_id_line(line: &str, line_start: usize) -> Option<(String, usize, usize)> {
    let trimmed_start = line.trim_start();
    let mut rel = line.len() - trimmed_start.len();
    let slice = if let Some(after) = trimmed_start.strip_prefix("- ") {
        let ws = after.len() - after.trim_start().len();
        rel += 2 + ws;
        after.trim_start()
    } else {
        trimmed_start
    };
    let after_key = slice.strip_prefix("id:")?;
    let ws = after_key.len() - after_key.trim_start().len();
    let val_start = rel + "id:".len() + ws;
    let rest = &line[val_start..];
    if rest.is_empty() || rest.starts_with('#') {
        return None;
    }
    let quote = rest.as_bytes()[0];
    let (tok_start, tok_end) = if quote == b'"' || quote == b'\'' {
        let close = rest[1..].find(quote as char)?;
        (val_start + 1, val_start + 1 + close)
    } else {
        let end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '#')
            .unwrap_or(rest.len());
        (val_start, val_start + end)
    };
    (tok_start < tok_end).then(|| {
        (
            line[tok_start..tok_end].to_owned(),
            line_start + tok_start,
            line_start + tok_end,
        )
    })
}

pub(super) fn parse_policy_refs_line(
    line: &str,
    line_start: usize,
) -> Option<(String, usize, usize)> {
    let trimmed_start = line.trim_start();
    let mut rel = line.len() - trimmed_start.len();
    if line[rel..].starts_with('-') {
        let after_dash = &line[rel + 1..];
        if after_dash.is_empty() || after_dash.starts_with(char::is_whitespace) {
            rel += 1;
            rel += after_dash.len() - after_dash.trim_start().len();
        }
    }
    let slice = &line[rel..];
    if slice.is_empty() || slice.starts_with('#') || slice.starts_with("refs:") {
        return None;
    }
    let mut tok_base = rel;
    let slice = if let Some(after_id) = slice.strip_prefix("id:") {
        let ws = after_id.len() - after_id.trim_start().len();
        tok_base += 3 + ws;
        after_id.trim_start()
    } else {
        slice
    };
    if slice.is_empty() || slice.starts_with('#') {
        return None;
    }
    let quote = slice.as_bytes()[0];
    let (tok_start, tok_end) = if quote == b'"' || quote == b'\'' {
        let close = slice[1..].find(quote as char)?;
        (tok_base + 1, tok_base + 1 + close)
    } else {
        let end = slice
            .find(|c: char| c.is_ascii_whitespace() || c == '#')
            .unwrap_or(slice.len());
        (tok_base, tok_base + end)
    };
    if tok_start >= tok_end {
        return None;
    }
    let candidate = &line[tok_start..tok_end];
    if candidate.ends_with(':') {
        return None;
    }
    Some((
        candidate.to_owned(),
        line_start + tok_start,
        line_start + tok_end,
    ))
}

pub(super) fn collect_anchor_def_occurrences(text: &str) -> Vec<(String, usize, usize, bool)> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0usize;
    let fm_end = front_matter_end(text).unwrap_or(0);

    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        if line_start < fm_end {
            continue;
        }
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start();
        if let Some((fc, width)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some((fc, width, _)) = parse_code_fence_opener(trimmed) {
            fence = Some((fc, width));
            continue;
        }
        if let Some(after) = trimmed.strip_prefix('(')
            && let Some(label) = after.strip_suffix(")=")
            && !label.is_empty()
            && !label.chars().any(char::is_whitespace)
        {
            let start = line_start + (line.len() - trimmed.len()) + 1;
            out.push((label.to_owned(), start, start + label.len(), true));
            continue;
        }
        if line.trim_end().ends_with('}')
            && let Some(open) = line.rfind("{#")
            && !in_ranges(&inline_code_ranges(line), open)
        {
            let after_hash = &line[open + 2..];
            if let Some(rel_close) = after_hash.find('}') {
                let id_part = &after_hash[..rel_close];
                let id = id_part.split_whitespace().next().unwrap_or("");
                if !id.is_empty() {
                    let start = line_start + open + 2;
                    out.push((id.to_owned(), start, start + id.len(), true));
                }
            }
        }
    }
    out
}

pub(super) fn collect_same_file_anchor_refs(text: &str, id: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0usize;

    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start();
        if let Some((fc, width)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some((fc, width, _)) = parse_code_fence_opener(trimmed) {
            fence = Some((fc, width));
            continue;
        }

        let code_ranges = inline_code_ranges(line);

        // Cross-refs @sec:id / @fig:id / etc.
        let mut scan = 0usize;
        let pat_at = format!("@{id}");
        while let Some(rel) = line[scan..].find(&pat_at) {
            let idx = scan + rel;
            let after_idx = idx + pat_at.len();
            let valid_prev = idx == 0
                || !line[..idx]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c == '[' || c.is_alphanumeric());
            let valid_next = after_idx == line.len()
                || !line.as_bytes()[after_idx].is_ascii_alphanumeric()
                    && !matches!(line.as_bytes()[after_idx], b'_' | b'-' | b':');
            if valid_prev && valid_next && !in_ranges(&code_ranges, idx) {
                out.push((line_start + idx + 1, line_start + after_idx));
            }
            scan = after_idx;
        }

        // Markdown fragment links ](#id)
        let pat_md = format!("](#{id}");
        scan = 0;
        while let Some(rel) = line[scan..].find(&pat_md) {
            let id_start = scan + rel + 3;
            let id_end = id_start + id.len();
            if matches!(line.as_bytes().get(id_end), Some(b')' | b' '))
                && !in_ranges(&code_ranges, id_start)
            {
                out.push((line_start + id_start, line_start + id_end));
            }
            scan = id_end;
        }

        // Wiki heading links [[#id]] or [[#id|...]]
        let pat_wiki = format!("[[#{id}");
        scan = 0;
        while let Some(rel) = line[scan..].find(&pat_wiki) {
            let id_start = scan + rel + 3;
            let id_end = id_start + id.len();
            if (line[id_end..].starts_with("]]") || line.as_bytes().get(id_end) == Some(&b'|'))
                && !in_ranges(&code_ranges, id_start)
            {
                out.push((line_start + id_start, line_start + id_end));
            }
            scan = id_end;
        }

        // MyST {ref}`...`
        scan = 0;
        while let Some(rel) = line[scan..].find("{ref}`") {
            let open = scan + rel;
            let arg_start = open + "{ref}`".len();
            if let Some(rel_close) = line[arg_start..].find('`') {
                if !in_ranges(&code_ranges, open) {
                    let arg = &line[arg_start..arg_start + rel_close];
                    if arg == id {
                        out.push((line_start + arg_start, line_start + arg_start + rel_close));
                    } else if let Some(lt) = arg.rfind('<')
                        && arg.ends_with('>')
                        && &arg[lt + 1..arg.len() - 1] == id
                    {
                        let id_start = arg_start + lt + 1;
                        out.push((line_start + id_start, line_start + id_start + id.len()));
                    }
                }
                scan = arg_start + rel_close + 1;
            } else {
                break;
            }
        }
    }
    out
}

pub(super) fn collect_cross_file_anchor_refs(
    doc_uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    workspace: &WorkspaceIndex,
    def_uri: &str,
    id: &str,
) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let Some(analysis) = analysis else {
        return out;
    };
    for link in &analysis.links {
        if link.kind == LinkKind::CrossRef && link.target == id {
            let slice = &text[link.span.start..link.span.end];
            if let Some(pos) = slice.find(id) {
                let start = link.span.start + pos;
                out.push((start, start + id.len()));
            }
            continue;
        }
        let (target_doc, frag) = match link.kind {
            LinkKind::Markdown if !link.target.starts_with('#') => {
                let Some((path_part, frag)) = link.target.split_once('#') else {
                    continue;
                };
                (workspace.resolve_relative_link(doc_uri, path_part), frag)
            }
            LinkKind::WikiNote => {
                let Some((note, frag)) = link.target.split_once('#') else {
                    continue;
                };
                (workspace.resolve_wikilink(doc_uri, note), frag)
            }
            _ => continue,
        };
        let Some(target_doc) = target_doc else {
            continue;
        };
        if target_doc.uri != def_uri || frag != id {
            continue;
        }
        let slice = &text[link.span.start..link.span.end];
        let needle = format!("#{id}");
        if let Some(pos) = slice.rfind(&needle) {
            let start = link.span.start + pos + 1;
            out.push((start, start + id.len()));
        }
    }
    out
}

pub(super) fn collect_var_occurrences(
    text: &str,
    name: &str,
    key_token_only: bool,
) -> Vec<(usize, usize, bool)> {
    let mut out = Vec::new();
    let (def_start, def_end) = find_var_definition_span(text, name);
    if def_end > def_start && &text[def_start..def_end] == name {
        out.push((def_start, def_end, true));
    }

    let fm_end = front_matter_end(text).unwrap_or(0);
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0usize;
    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        if line_start < fm_end {
            continue;
        }
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start();
        if let Some((fc, width)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some((fc, width, _)) = parse_code_fence_opener(trimmed) {
            fence = Some((fc, width));
            continue;
        }
        let code_ranges = inline_code_ranges(line);
        for caps in VAR_TOKEN.captures_iter(line) {
            let Some(whole) = caps.get(0) else {
                continue;
            };
            if in_ranges(&code_ranges, whole.start()) {
                continue;
            }
            let bs = line.as_bytes()[..whole.start()]
                .iter()
                .rev()
                .take_while(|&&b| b == b'\\')
                .count();
            if bs % 2 == 1 {
                continue;
            }
            let Some(key_m) = caps.get(1) else {
                continue;
            };
            let raw_key = key_m.as_str();
            if raw_key == name {
                if key_token_only {
                    out.push((line_start + key_m.start(), line_start + key_m.end(), false));
                } else {
                    out.push((line_start + whole.start(), line_start + whole.end(), false));
                }
            } else if raw_key.strip_prefix("vars.") == Some(name) {
                if key_token_only {
                    out.push((
                        line_start + key_m.start() + "vars.".len(),
                        line_start + key_m.end(),
                        false,
                    ));
                } else {
                    out.push((line_start + whole.start(), line_start + whole.end(), false));
                }
            }
        }
    }
    let _ = placeholder_at;
    out
}

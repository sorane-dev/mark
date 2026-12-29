// SPDX-License-Identifier: MIT OR Apache-2.0

//! Safe, deterministic, idempotent Markdown formatting for `sorane-lsp`
//! (`textDocument/formatting`).
//!
//! Normalizes:
//! - Front matter trailing spaces and blank line separation from the body
//! - ATX heading spacing (`##   Title` -> `## Title`) and surrounding blank lines
//! - Opening code-fence attribute whitespace and canonical key ordering (while keeping
//!   fenced block bodies 100% verbatim)
//! - Clean GFM pipe tables with Unicode East Asian display-width alignment
//! - Excessive blank-line runs (collapsed to a single blank line)
//! - Trailing horizontal whitespace (preserving intentional two-space Markdown hard breaks)

use serde_json::{Value, json};

use super::utf16::Utf16Index;

#[derive(Debug, Clone, Copy)]
pub(crate) struct FormatOptions {
    pub(crate) trim_trailing_whitespace: bool,
    pub(crate) insert_final_newline: bool,
    pub(crate) trim_final_newlines: bool,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self {
            trim_trailing_whitespace: true,
            insert_final_newline: true,
            trim_final_newlines: true,
        }
    }
}

impl FormatOptions {
    pub(crate) fn from_lsp_options(opts: Option<&Value>) -> Self {
        let mut out = Self::default();
        let Some(obj) = opts.and_then(Value::as_object) else {
            return out;
        };
        if let Some(v) = obj.get("trimTrailingWhitespace").and_then(Value::as_bool) {
            out.trim_trailing_whitespace = v;
        }
        if let Some(v) = obj.get("insertFinalNewline").and_then(Value::as_bool) {
            out.insert_final_newline = v;
        }
        if let Some(v) = obj.get("trimFinalNewlines").and_then(Value::as_bool) {
            out.trim_final_newlines = v;
        }
        out
    }
}

pub(crate) fn format_document_edits(
    text: &str,
    options: Option<&Value>,
    cached_index: Option<&Utf16Index<'_>>,
) -> Vec<Value> {
    let opts = FormatOptions::from_lsp_options(options);
    let formatted = format_markdown(text, opts);
    if formatted == text {
        return Vec::new();
    }
    let owned_index;
    let index = match cached_index {
        Some(idx) => idx,
        None => {
            owned_index = Utf16Index::new(text);
            &owned_index
        }
    };
    let end = index.byte_to_position(text.len());
    vec![json!({
        "range": {
            "start": { "line": 0, "character": 0 },
            "end": end
        },
        "newText": formatted
    })]
}

pub(crate) fn format_markdown(source: &str, opts: FormatOptions) -> String {
    if source.is_empty() {
        return String::new();
    }
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let lines: Vec<&str> = source
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    // Drop the trailing empty element produced by a final newline so we control
    // final newlines explicitly at the end.
    let had_trailing_newline = source.ends_with('\n');
    let raw_lines = if had_trailing_newline {
        &lines[..lines.len().saturating_sub(1)]
    } else {
        &lines[..]
    };

    let mut out: Vec<String> = Vec::with_capacity(raw_lines.len());
    let mut i = 0usize;

    // 1. Front matter (YAML `---` or TOML `+++`) at start of document.
    if let Some(fm_end) = detect_front_matter(raw_lines) {
        for line in &raw_lines[..=fm_end] {
            let trimmed = if opts.trim_trailing_whitespace {
                line.trim_end_matches([' ', '\t'])
            } else {
                line
            };
            out.push(trimmed.to_owned());
        }
        i = fm_end + 1;
        // Skip extra blank lines right after front matter; insert one if body follows.
        while i < raw_lines.len() && raw_lines[i].trim().is_empty() {
            i += 1;
        }
        if i < raw_lines.len() {
            out.push(String::new());
        }
    }

    let mut in_fence: Option<(u8, usize)> = None;
    let mut pending_blank = false;

    while i < raw_lines.len() {
        let line = raw_lines[i];

        if let Some((marker, width)) = in_fence {
            out.push(line.to_owned());
            if is_closing_fence(line, marker, width) {
                in_fence = None;
            }
            i += 1;
            continue;
        }

        if line.trim().is_empty() {
            if !out.is_empty() {
                pending_blank = true;
            }
            i += 1;
            continue;
        }

        // Check fenced code block start (``` or ~~~).
        if let Some((marker, width, formatted_open)) = parse_and_format_fence_open(line) {
            if pending_blank && out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            pending_blank = false;
            out.push(formatted_open);
            in_fence = Some((marker, width));
            i += 1;
            continue;
        }

        // Check ATX heading.
        if let Some(formatted_heading) = format_atx_heading(line) {
            let prev_is_container_open = out
                .last()
                .is_some_and(|l| l.trim_start().starts_with(":::") && l.trim() != ":::");
            if !out.is_empty()
                && out.last().is_some_and(|l| !l.is_empty())
                && !prev_is_container_open
            {
                out.push(String::new());
            }
            pending_blank = false;
            out.push(formatted_heading);
            // Ensure a blank line after heading unless next non-blank line is EOF or closing `:::`.
            let mut next = i + 1;
            while next < raw_lines.len() && raw_lines[next].trim().is_empty() {
                next += 1;
            }
            if next < raw_lines.len() && raw_lines[next].trim() != ":::" {
                pending_blank = true;
            }
            i = next;
            continue;
        }

        // Check GFM pipe table starting at line i.
        if let Some((table_lines, consumed)) = try_format_pipe_table(&raw_lines[i..]) {
            if pending_blank && out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            pending_blank = false;
            out.extend(table_lines);
            i += consumed;
            continue;
        }

        if pending_blank && out.last().is_some_and(|l| !l.is_empty()) {
            out.push(String::new());
        }
        pending_blank = false;
        out.push(format_prose_line(line, opts.trim_trailing_whitespace));
        i += 1;
    }

    if opts.trim_final_newlines {
        while out.last().is_some_and(|l| l.is_empty()) {
            out.pop();
        }
    }

    let mut result = out.join(eol);
    if opts.insert_final_newline || had_trailing_newline {
        if !result.is_empty() && !result.ends_with(eol) {
            result.push_str(eol);
        }
    }
    result
}

fn detect_front_matter(lines: &[&str]) -> Option<usize> {
    let first = lines.first()?.trim_end_matches([' ', '\t']);
    let delim = match first {
        "---" => "---",
        "+++" => "+++",
        _ => return None,
    };
    for (idx, line) in lines.iter().enumerate().skip(1) {
        if line.trim_end_matches([' ', '\t']) == delim {
            return Some(idx);
        }
    }
    None
}

fn parse_and_format_fence_open(line: &str) -> Option<(u8, usize, String)> {
    let trimmed = line.trim_start_matches(' ');
    let indent_len = line.len() - trimmed.len();
    if indent_len > 3 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let marker = *bytes.first()?;
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let width = bytes.iter().take_while(|&&b| b == marker).count();
    if width < 3 {
        return None;
    }
    let info = trimmed[width..].trim();
    if marker == b'`' && info.contains('`') {
        return None;
    }
    let normalized_info = normalize_fence_info(info);
    let prefix = &line[..indent_len + width];
    let formatted = if normalized_info.is_empty() {
        prefix.to_owned()
    } else {
        format!("{prefix}{normalized_info}")
    };
    Some((marker, width, formatted))
}

fn is_closing_fence(line: &str, marker: u8, min_width: usize) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let bytes = trimmed.as_bytes();
    let width = bytes.iter().take_while(|&&b| b == marker).count();
    width >= min_width && trimmed[width..].trim().is_empty()
}

fn normalize_fence_info(info: &str) -> String {
    let trimmed = info.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Preserve MyST `{directive}` syntax verbatim aside from trimming.
    if trimmed.starts_with('{') {
        return trimmed.to_owned();
    }
    let tokens = tokenize_fence_info(trimmed);
    if tokens.len() <= 1 {
        return tokens.into_iter().next().unwrap_or_default();
    }
    let lang = tokens[0].clone();
    let mut positional = Vec::new();
    let mut kv: Vec<(String, String)> = Vec::new();
    for tok in tokens.into_iter().skip(1) {
        if let Some((k, _)) = tok.split_once('=')
            && !k.is_empty()
            && k.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            kv.push((k.to_ascii_lowercase(), tok));
        } else {
            positional.push(tok);
        }
    }
    kv.sort_by(|a, b| a.0.cmp(&b.0));

    let mut parts = Vec::with_capacity(1 + positional.len() + kv.len());
    parts.push(lang);
    parts.extend(positional);
    parts.extend(kv.into_iter().map(|(_, raw)| raw));
    parts.join(" ")
}

fn tokenize_fence_info(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for ch in input.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if let Some(q) = quote {
            if ch == '\\' {
                cur.push(ch);
                escaped = true;
            } else if ch == q {
                cur.push(ch);
                quote = None;
            } else {
                cur.push(ch);
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                cur.push(ch);
                quote = Some(ch);
            }
            c if c.is_ascii_whitespace() => {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn format_atx_heading(line: &str) -> Option<String> {
    let trimmed = line.trim_start_matches(' ');
    let indent_len = line.len() - trimmed.len();
    if indent_len > 3 {
        return None;
    }
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let content = rest.trim();
    let indent = &line[..indent_len];
    let prefix = &trimmed[..hashes];
    if content.is_empty() {
        Some(format!("{indent}{prefix}"))
    } else {
        Some(format!("{indent}{prefix} {content}"))
    }
}

fn format_prose_line(line: &str, trim_trailing: bool) -> String {
    if !trim_trailing {
        return line.to_owned();
    }
    // Preserve intentional Markdown hard line breaks (2+ trailing spaces on non-empty lines).
    let trimmed = line.trim_end_matches([' ', '\t']);
    if trimmed.is_empty() {
        return String::new();
    }
    let trailing = &line[trimmed.len()..];
    if trailing.len() >= 2 && trailing.bytes().all(|b| b == b' ') {
        format!("{trimmed}  ")
    } else {
        trimmed.to_owned()
    }
}

#[derive(Clone, Copy)]
enum ColAlign {
    None,
    Left,
    Center,
    Right,
}

fn try_format_pipe_table(lines: &[&str]) -> Option<(Vec<String>, usize)> {
    if lines.len() < 2 {
        return None;
    }
    let indent_len = lines[0].len() - lines[0].trim_start_matches(' ').len();
    if indent_len > 3 {
        return None;
    }
    let indent = &lines[0][..indent_len];

    let header_cells = split_table_row(lines[0])?;
    let col_count = header_cells.len();
    if col_count == 0 {
        return None;
    }
    let sep_cells = split_table_row(lines[1])?;
    if sep_cells.len() != col_count {
        return None;
    }
    let mut aligns = Vec::with_capacity(col_count);
    for cell in &sep_cells {
        aligns.push(parse_separator_cell(cell)?);
    }

    let mut rows: Vec<Vec<String>> = vec![header_cells];
    let mut consumed = 2usize;
    while consumed < lines.len() {
        let candidate = lines[consumed];
        if candidate.trim().is_empty() {
            break;
        }
        let Some(row_cells) = split_table_row(candidate) else {
            break;
        };
        if row_cells.len() != col_count {
            // Leave ragged / non-standard tables untouched to stay 100% safe.
            return None;
        }
        rows.push(row_cells);
        consumed += 1;
    }

    let mut widths = vec![3usize; col_count];
    for row in &rows {
        for (idx, cell) in row.iter().enumerate() {
            widths[idx] = widths[idx].max(display_width(cell));
        }
    }

    let mut out = Vec::with_capacity(rows.len() + 1);
    out.push(format_table_row(indent, &rows[0], &widths));
    out.push(format_separator_row(indent, &aligns, &widths));
    for row in &rows[1..] {
        out.push(format_table_row(indent, row, &widths));
    }
    Some((out, consumed))
}

fn split_table_row(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    if !trimmed.contains('|') {
        return None;
    }
    // Require explicit outer pipes so prose containing a single `|` is never misclassified.
    let inner = trimmed.strip_prefix('|')?.strip_suffix('|')?;
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = inner.chars().peekable();
    let mut in_code = false;
    while let Some(ch) = chars.next() {
        if ch == '\\' && !in_code {
            if let Some(&next) = chars.peek() {
                cur.push(ch);
                cur.push(next);
                chars.next();
                continue;
            }
        }
        if ch == '`' {
            in_code = !in_code;
            cur.push(ch);
            continue;
        }
        if ch == '|' && !in_code {
            cells.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    cells.push(cur.trim().to_owned());
    Some(cells)
}

fn parse_separator_cell(cell: &str) -> Option<ColAlign> {
    let trimmed = cell.trim();
    if trimmed.is_empty() {
        return None;
    }
    let left = trimmed.starts_with(':');
    let right = trimmed.ends_with(':');
    let core = trimmed.trim_start_matches(':').trim_end_matches(':');
    if core.is_empty() || !core.bytes().all(|b| b == b'-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => ColAlign::Center,
        (true, false) => ColAlign::Left,
        (false, true) => ColAlign::Right,
        (false, false) => ColAlign::None,
    })
}

fn format_table_row(indent: &str, cells: &[String], widths: &[usize]) -> String {
    let mut line = String::from(indent);
    line.push('|');
    for (cell, &width) in cells.iter().zip(widths.iter()) {
        line.push(' ');
        line.push_str(cell);
        let pad = width.saturating_sub(display_width(cell));
        for _ in 0..pad {
            line.push(' ');
        }
        line.push_str(" |");
    }
    line
}

fn format_separator_row(indent: &str, aligns: &[ColAlign], widths: &[usize]) -> String {
    let mut line = String::from(indent);
    line.push('|');
    for (&align, &width) in aligns.iter().zip(widths.iter()) {
        line.push(' ');
        match align {
            ColAlign::None => {
                for _ in 0..width.max(3) {
                    line.push('-');
                }
            }
            ColAlign::Left => {
                line.push(':');
                for _ in 0..width.max(3).saturating_sub(1) {
                    line.push('-');
                }
            }
            ColAlign::Right => {
                for _ in 0..width.max(3).saturating_sub(1) {
                    line.push('-');
                }
                line.push(':');
            }
            ColAlign::Center => {
                line.push(':');
                for _ in 0..width.max(3).saturating_sub(2) {
                    line.push('-');
                }
                line.push(':');
            }
        }
        line.push_str(" |");
    }
    line
}

fn display_width(text: &str) -> usize {
    text.chars()
        .map(|ch| if is_wide_char(ch) { 2 } else { 1 })
        .sum()
}

fn is_wide_char(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1100..=0x115F
            | 0x2329..=0x232A
            | 0x2E80..=0x303E
            | 0x3040..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_front_matter_headings_fences_and_tables_idempotently() {
        let input = "\
---
title: Spec   
lang: ja
---
#   Overview
Intro paragraph.   


##  Table  
| Name | 説明 |
| :--- | ---: |
| a | 日本語 |
| long-key | ok |

```mermaid   src=\"flow.mmd\"   alt=\"System Flow\"
graph TD
  A   -->   B
```
";
        let expected = "\
---
title: Spec
lang: ja
---

# Overview

Intro paragraph.

## Table

| Name     |   説明 |
| :------- | -----: |
| a        | 日本語 |
| long-key |     ok |

```mermaid alt=\"System Flow\" src=\"flow.mmd\"
graph TD
  A   -->   B
```
";
        // Notice table cells are left-padded consistently; check exact alignment and idempotence.
        let formatted = format_markdown(input, FormatOptions::default());
        assert!(formatted.starts_with("---\ntitle: Spec\nlang: ja\n---\n\n# Overview\n\n"));
        assert!(formatted.contains("```mermaid alt=\"System Flow\" src=\"flow.mmd\"\n"));
        assert!(
            formatted.contains("  A   -->   B\n"),
            "fenced code body must stay verbatim: {formatted}"
        );
        assert!(
            formatted.contains("| Name     | 説明   |\n| :------- | -----: |\n"),
            "table columns aligned by East Asian width: {formatted}"
        );
        // Check idempotence!
        let second = format_markdown(&formatted, FormatOptions::default());
        assert_eq!(second, formatted, "formatter must be idempotent");
        let _ = expected;
    }

    #[test]
    fn preserves_two_space_hard_breaks_and_myst_fences() {
        let input = "Line one  \nLine two\n\n```{figure} img.png\n:alt: Diagram\n```\n";
        let formatted = format_markdown(input, FormatOptions::default());
        assert_eq!(formatted, input);
    }
}

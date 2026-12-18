// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

pub(super) fn push_escaped(out: &mut String, text: &str) {
    let mut last = 0;
    for (idx, b) in text.bytes().enumerate() {
        let replacement = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            b'\'' => "&#39;",
            _ => continue,
        };
        out.push_str(&text[last..idx]);
        out.push_str(replacement);
        last = idx + 1;
    }
    out.push_str(&text[last..]);
}

pub(super) fn push_span(out: &mut String, class: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    let _ = write!(out, "<span class=\"{class}\">");
    push_escaped(out, text);
    out.push_str("</span>");
}

pub(super) struct Emitter<'a> {
    src: &'a str,
    out: &'a mut String,
    plain_start: usize,
}

impl<'a> Emitter<'a> {
    pub(super) fn new(src: &'a str, out: &'a mut String) -> Self {
        Self {
            src,
            out,
            plain_start: 0,
        }
    }

    pub(super) fn flush_to(&mut self, pos: usize) {
        if self.plain_start < pos {
            push_escaped(self.out, &self.src[self.plain_start..pos]);
            self.plain_start = pos;
        }
    }

    pub(super) fn span(&mut self, class: &str, start: usize, end: usize) {
        self.flush_to(start);
        push_span(self.out, class, &self.src[start..end]);
        self.plain_start = end;
    }

    pub(super) fn finish(mut self) {
        self.flush_to(self.src.len());
    }
}

pub(super) fn for_each_line(src: &str, mut f: impl FnMut(&str, &str, &str)) {
    let mut rest = src;
    while !rest.is_empty() {
        let (line, nl, next_rest) = match rest.find('\n') {
            Some(pos) => (&rest[..pos], "\n", &rest[pos + 1..]),
            None => (rest, "", ""),
        };
        let (body, cr) = match line.strip_suffix('\r') {
            Some(b) => (b, "\r"),
            None => (line, ""),
        };
        f(body, cr, nl);
        rest = next_rest;
    }
}

pub(super) fn contains_sorted(list: &[&str], needle: &str) -> bool {
    list.binary_search(&needle).is_ok()
}

pub(super) fn contains_sorted_ignore_ascii_case(list: &[&str], needle: &str) -> bool {
    let needle_bytes = needle.as_bytes();
    list.binary_search_by(|entry| {
        let mut a = entry.bytes();
        let mut b = needle_bytes.iter().copied();
        loop {
            match (a.next(), b.next()) {
                (Some(x), Some(y)) => {
                    let ord = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                    if ord != std::cmp::Ordering::Equal {
                        return ord;
                    }
                }
                (Some(_), None) => return std::cmp::Ordering::Greater,
                (None, Some(_)) => return std::cmp::Ordering::Less,
                (None, None) => return std::cmp::Ordering::Equal,
            }
        }
    })
    .is_ok()
}

pub(super) fn skip_escaped_char(src: &str, backslash_idx: usize) -> usize {
    let after = backslash_idx + 1;
    let Some(ch) = src[after..].chars().next() else {
        return src.len();
    };
    after + ch.len_utf8()
}

pub(super) fn scan_line_end(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

pub(super) fn scan_block_comment(bytes: &[u8], start: usize, nested: bool) -> usize {
    let mut i = start + 2;
    let mut depth = 1usize;
    while i < bytes.len() {
        if nested && bytes[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if bytes[i..].starts_with(b"*/") {
            i += 2;
            depth -= 1;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    bytes.len()
}

pub(super) fn scan_quoted(src: &str, start: usize, quote: u8) -> usize {
    let bytes = src.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i = skip_escaped_char(src, i);
        } else if b == quote {
            return i + 1;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

pub(super) fn scan_raw_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

pub(super) fn scan_doubled_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == quote {
            if bytes.get(i + 1) == Some(&quote) {
                i += 2;
                continue;
            }
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

pub(super) fn scan_triple_quoted(src: &str, start: usize, delim: &[u8; 3], escapes: bool) -> usize {
    let bytes = src.as_bytes();
    let mut i = start + 3;
    while i < bytes.len() {
        if escapes && bytes[i] == b'\\' {
            i = skip_escaped_char(src, i);
        } else if bytes[i..].starts_with(delim) {
            return i + 3;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

pub(super) fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

pub(super) fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub(super) fn scan_ident(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() && is_ident_cont(bytes[i]) {
        i += 1;
    }
    i
}

pub(super) fn scan_number(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    if bytes[i] == b'0'
        && matches!(
            bytes.get(i + 1).copied(),
            Some(b'x' | b'X' | b'b' | b'B' | b'o' | b'O')
        )
    {
        i += 2;
        while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
            i += 1;
        }
    } else {
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
            i += 1;
        }
        if bytes.get(i) == Some(&b'.')
            && bytes.get(i + 1) != Some(&b'.')
            && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
        {
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                i += 1;
            }
        }
        if matches!(bytes.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(bytes.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if bytes.get(j).is_some_and(u8::is_ascii_digit) {
                i = j + 1;
                while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    i += 1;
                }
            }
        }
    }
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
        i += 1;
    }
    i
}

pub(super) fn next_non_ws(bytes: &[u8], mut i: usize) -> Option<u8> {
    while i < bytes.len() {
        if !matches!(bytes[i], b' ' | b'\t') {
            return Some(bytes[i]);
        }
        i += 1;
    }
    None
}

pub(super) fn scan_rust_raw_string(bytes: &[u8], start: usize) -> Option<usize> {
    let prefix_len = match bytes[start..] {
        [b'b', b'r', ..] | [b'c', b'r', ..] => 2,
        [b'r', ..] => 1,
        _ => return None,
    };
    let mut hashes = 0usize;
    let mut j = start + prefix_len;
    while j < bytes.len() && bytes[j] == b'#' {
        hashes += 1;
        j += 1;
    }
    if bytes.get(j) != Some(&b'"') {
        return None;
    }
    j += 1;
    while j < bytes.len() {
        if bytes[j] == b'"' {
            let mut k = 0;
            while k < hashes && bytes.get(j + 1 + k) == Some(&b'#') {
                k += 1;
            }
            if k == hashes {
                return Some(j + 1 + hashes);
            }
        }
        j += 1;
    }
    Some(bytes.len())
}

pub(super) fn scan_rust_char_literal(src: &str, start: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    if bytes.get(start) != Some(&b'\'') {
        return None;
    }
    let after = start + 1;
    let first = *bytes.get(after)?;
    if first == b'\\' {
        let i = if bytes.get(after + 1) == Some(&b'u') && bytes.get(after + 2) == Some(&b'{') {
            let mut j = after + 3;
            while j < bytes.len()
                && (bytes[j].is_ascii_hexdigit() || bytes[j] == b'_')
                && j - after < 24
            {
                j += 1;
            }
            if bytes.get(j) != Some(&b'}') {
                return None;
            }
            j + 1
        } else if bytes.get(after + 1) == Some(&b'x') {
            if !bytes.get(after + 2).is_some_and(u8::is_ascii_hexdigit)
                || !bytes.get(after + 3).is_some_and(u8::is_ascii_hexdigit)
            {
                return None;
            }
            after + 4
        } else {
            skip_escaped_char(src, after)
        };
        return (bytes.get(i) == Some(&b'\'')).then_some(i + 1);
    }
    if matches!(first, b'\n' | b'\r' | b'\'') {
        return None;
    }
    let ch = src[after..].chars().next()?;
    let end = after + ch.len_utf8();
    (bytes.get(end) == Some(&b'\'')).then_some(end + 1)
}

pub(super) fn scan_bracket_group(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut i = start;
    let mut depth = 0usize;
    let mut started = false;
    while i < bytes.len() {
        let b = bytes[i];
        if bytes[i..].starts_with(b"//") {
            i = scan_line_end(bytes, i + 2);
            continue;
        }
        if bytes[i..].starts_with(b"/*") {
            i = scan_block_comment(bytes, i, true);
            continue;
        }
        if (i == 0 || !is_ident_cont(bytes[i - 1]))
            && let Some(end) = scan_rust_raw_string(bytes, i)
        {
            i = end;
            continue;
        }
        if b == b'"' {
            i = scan_quoted(src, i, b'"');
            continue;
        }
        if b == b'\''
            && let Some(end) = scan_rust_char_literal(src, i)
        {
            i = end;
            continue;
        }
        if b == b'[' {
            depth += 1;
            started = true;
        } else if b == b']' {
            depth = depth.saturating_sub(1);
            if started && depth == 0 {
                return i + 1;
            }
        }
        i += 1;
    }
    bytes.len()
}

pub(super) fn is_line_start(bytes: &[u8], idx: usize) -> bool {
    let mut i = idx;
    while i > 0 {
        i -= 1;
        if bytes[i] == b'\n' {
            return true;
        }
        if !matches!(bytes[i], b' ' | b'\t') {
            return false;
        }
    }
    true
}

pub(super) fn scan_dollar_var(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start + 1) == Some(&b'{') {
        let mut i = start + 2;
        while i < bytes.len() && bytes[i] != b'}' && bytes[i] != b'\n' {
            i += 1;
        }
        return (bytes.get(i) == Some(&b'}')).then_some(i + 1);
    }
    match bytes.get(start + 1).copied() {
        Some(b) if is_ident_start(b) => Some(scan_ident(bytes, start + 1)),
        Some(b) if b.is_ascii_digit() => Some(start + 2),
        _ => None,
    }
}

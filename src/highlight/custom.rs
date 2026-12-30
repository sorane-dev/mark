// SPDX-License-Identifier: MIT OR Apache-2.0

use super::scan::*;

pub(super) const DOCKERFILE_INSTRUCTIONS: &[&str] = &[
    "add",
    "arg",
    "cmd",
    "copy",
    "entrypoint",
    "env",
    "expose",
    "from",
    "healthcheck",
    "label",
    "maintainer",
    "onbuild",
    "run",
    "shell",
    "stopsignal",
    "user",
    "volume",
    "workdir",
];

pub(super) fn highlight_yaml(src: &str, out: &mut String) {
    let mut block_scalar_indent: Option<usize> = None;
    for_each_line(src, |body, cr, nl| {
        if let Some(min_indent) = block_scalar_indent {
            if body.trim().is_empty() {
                push_escaped(out, body);
                out.push_str(cr);
                out.push_str(nl);
                return;
            }
            let indent = body
                .bytes()
                .position(|b| !matches!(b, b' ' | b'\t'))
                .unwrap_or(body.len());
            if indent > min_indent {
                push_escaped(out, &body[..indent]);
                push_span(out, "hl-str", &body[indent..]);
                out.push_str(cr);
                out.push_str(nl);
                return;
            }
            block_scalar_indent = None;
        }
        highlight_yaml_line(body, out, &mut block_scalar_indent);
        out.push_str(cr);
        out.push_str(nl);
    });
}

fn is_yaml_block_header(bytes: &[u8], start: usize) -> Option<usize> {
    if !matches!(bytes.get(start), Some(b'|' | b'>')) {
        return None;
    }
    let mut j = start + 1;
    while j < bytes.len() && (matches!(bytes[j], b'+' | b'-') || bytes[j].is_ascii_digit()) {
        j += 1;
    }
    let mut k = j;
    while k < bytes.len() && matches!(bytes[k], b' ' | b'\t') {
        k += 1;
    }
    (k == bytes.len() || bytes[k] == b'#').then_some(j)
}

fn highlight_yaml_line(line: &str, out: &mut String, block_scalar_indent: &mut Option<usize>) {
    let bytes = line.as_bytes();
    let trimmed_start = bytes
        .iter()
        .position(|&b| !matches!(b, b' ' | b'\t'))
        .unwrap_or(bytes.len());
    let mut em = Emitter::new(line, out);
    let mut i = trimmed_start;
    if bytes.get(i) == Some(&b'#') {
        em.span("hl-cm", i, bytes.len());
        em.finish();
        return;
    }
    if trimmed_start == 0
        && (bytes == b"---"
            || bytes == b"..."
            || bytes.starts_with(b"--- ")
            || bytes.starts_with(b"...\t")
            || bytes.starts_with(b"---#")
            || bytes.starts_with(b"...#")
            || bytes.starts_with(b"---\t")
            || bytes.starts_with(b"... "))
    {
        em.span("hl-kw", 0, 3);
        i = 3;
    }
    while bytes[i..].starts_with(b"- ") || bytes[i..].starts_with(b"-\t") || bytes[i..] == *b"-" {
        i += 1;
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
    }
    let after_prefix = i;
    if i < bytes.len() {
        if matches!(bytes[i], b'"' | b'\'') {
            let q_end = if bytes[i] == b'"' {
                scan_quoted(line, i, b'"')
            } else {
                scan_doubled_quoted(bytes, i, b'\'')
            };
            let mut look = q_end;
            while look < bytes.len() && matches!(bytes[look], b' ' | b'\t') {
                look += 1;
            }
            if bytes.get(look) == Some(&b':')
                && matches!(bytes.get(look + 1), None | Some(b' ' | b'\t'))
            {
                em.span("hl-attr", i, q_end);
                i = look + 1;
            }
        } else if bytes[i] != b'#' {
            let mut rel = 0;
            while i + rel < bytes.len() {
                let b = bytes[i + rel];
                if b == b'#' && (rel == 0 || matches!(bytes[i + rel - 1], b' ' | b'\t')) {
                    break;
                }
                if b == b':' && matches!(bytes.get(i + rel + 1), None | Some(b' ' | b'\t')) {
                    let key = line[i..i + rel].trim_end_matches([' ', '\t']);
                    if !key.is_empty() {
                        em.span("hl-attr", i, i + key.len());
                        i = i + rel + 1;
                    }
                    break;
                }
                rel += 1;
            }
        }
    }
    let mut val_start = i;
    while val_start < bytes.len() && matches!(bytes[val_start], b' ' | b'\t') {
        val_start += 1;
    }
    if (i > after_prefix || after_prefix > trimmed_start)
        && let Some(block_end) = is_yaml_block_header(bytes, val_start)
    {
        em.span("hl-kw", val_start, block_end);
        *block_scalar_indent = Some(trimmed_start);
        i = block_end;
    }
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            i += 1;
            while i < bytes.len() && bytes[i] >= 0x80 {
                i += 1;
            }
        } else if b == b'#' && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t')) {
            em.span("hl-cm", i, bytes.len());
            break;
        } else if b == b'"' {
            let end = scan_quoted(line, i, b'"');
            em.span("hl-str", i, end);
            i = end;
        } else if b == b'\'' {
            let end = scan_doubled_quoted(bytes, i, b'\'');
            em.span("hl-str", i, end);
            i = end;
        } else if (b == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
            || b.is_ascii_digit())
            && (i == 0 || (!is_ident_cont(bytes[i - 1]) && bytes[i - 1] != b'-'))
        {
            let num_start = if b == b'-' { i + 1 } else { i };
            let end = scan_number(bytes, num_start);
            if end == bytes.len() || matches!(bytes[end], b' ' | b'\t' | b',' | b']' | b'}' | b'#')
            {
                em.span("hl-num", i, end);
            }
            i = end;
        } else if is_ident_start(b) {
            let mut end = i + 1;
            while end < bytes.len()
                && (is_ident_cont(bytes[end]) || matches!(bytes[end], b'-' | b'.'))
            {
                end += 1;
            }
            let word = &line[i..end];
            let valid_start =
                i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b'[' | b'{' | b',' | b':');
            let valid_end = end == bytes.len()
                || matches!(bytes[end], b' ' | b'\t' | b',' | b']' | b'}' | b'#');
            if valid_start && valid_end && matches!(word, "true" | "false" | "null" | "yes" | "no")
            {
                em.span("hl-kw", i, end);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    em.finish();
}

fn scan_toml_triple_close(
    src: &str,
    mut i: usize,
    delim: &[u8; 3],
    escapes: bool,
) -> Option<usize> {
    let bytes = src.as_bytes();
    let q = delim[0];
    while i < bytes.len() {
        if escapes && bytes[i] == b'\\' {
            i = skip_escaped_char(src, i);
        } else if bytes[i..].starts_with(delim) {
            let mut end = i + 3;
            let mut extra = 0usize;
            while extra < 2 && bytes.get(end) == Some(&q) {
                end += 1;
                extra += 1;
            }
            return Some(end);
        } else {
            i += 1;
        }
    }
    None
}

fn scan_toml_table_header(line: &str, start: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let double = bytes[start..].starts_with(b"[[");
    let mut j = start + if double { 2 } else { 1 };
    while j < bytes.len() {
        match bytes[j] {
            b'"' => j = scan_quoted(line, j, b'"'),
            b'\'' => j = scan_raw_quoted(bytes, j, b'\''),
            b'#' | b'[' | b',' => return None,
            b']' => {
                let end = if double {
                    if bytes.get(j + 1) != Some(&b']') {
                        return None;
                    }
                    j + 2
                } else {
                    j + 1
                };
                let mut k = end;
                while k < bytes.len() && matches!(bytes[k], b' ' | b'\t') {
                    k += 1;
                }
                return (k == bytes.len() || bytes[k] == b'#').then_some(end);
            }
            _ => j += 1,
        }
    }
    None
}

fn find_toml_assign(line: &str, start: usize) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    let mut j = start;
    while j < bytes.len() {
        match bytes[j] {
            b'#' => return None,
            b'"' => j = scan_quoted(line, j, b'"'),
            b'\'' => j = scan_raw_quoted(bytes, j, b'\''),
            b'=' => {
                let key_end = line[start..j].trim_end_matches([' ', '\t']).len();
                return (key_end > 0).then_some((start + key_end, j));
            }
            _ => j += 1,
        }
    }
    None
}

pub(super) fn highlight_toml(src: &str, out: &mut String) {
    let mut multiline: Option<(&'static [u8; 3], bool)> = None;
    let mut array_depth = 0usize;
    for_each_line(src, |body, cr, nl| {
        let bytes = body.as_bytes();
        let mut em = Emitter::new(body, out);
        let mut i;
        if let Some((delim, escapes)) = multiline {
            if let Some(end) = scan_toml_triple_close(body, 0, delim, escapes) {
                em.span("hl-str", 0, end);
                multiline = None;
                i = end;
            } else {
                em.span("hl-str", 0, bytes.len());
                em.finish();
                out.push_str(cr);
                out.push_str(nl);
                return;
            }
        } else {
            let trimmed_start = bytes
                .iter()
                .position(|&b| !matches!(b, b' ' | b'\t'))
                .unwrap_or(bytes.len());
            i = trimmed_start;
            if bytes.get(i) == Some(&b'#') {
                em.span("hl-cm", i, bytes.len());
                em.finish();
                out.push_str(cr);
                out.push_str(nl);
                return;
            }
            if array_depth == 0
                && bytes.get(i) == Some(&b'[')
                && let Some(header_end) = scan_toml_table_header(body, i)
            {
                em.span("hl-tag", i, header_end);
                i = header_end;
            } else if array_depth == 0
                && let Some((key_end, eq_pos)) = find_toml_assign(body, i)
            {
                em.span("hl-attr", i, key_end);
                i = eq_pos + 1;
            }
        }
        while i < bytes.len() {
            let b = bytes[i];
            if b >= 0x80 {
                i += 1;
                while i < bytes.len() && bytes[i] >= 0x80 {
                    i += 1;
                }
            } else if b == b'#' {
                em.span("hl-cm", i, bytes.len());
                break;
            } else if bytes[i..].starts_with(b"\"\"\"") {
                if let Some(end) = scan_toml_triple_close(body, i + 3, b"\"\"\"", true) {
                    em.span("hl-str", i, end);
                    i = end;
                } else {
                    em.span("hl-str", i, bytes.len());
                    multiline = Some((b"\"\"\"", true));
                    break;
                }
            } else if bytes[i..].starts_with(b"'''") {
                if let Some(end) = scan_toml_triple_close(body, i + 3, b"'''", false) {
                    em.span("hl-str", i, end);
                    i = end;
                } else {
                    em.span("hl-str", i, bytes.len());
                    multiline = Some((b"'''", false));
                    break;
                }
            } else if b == b'"' {
                let end = scan_quoted(body, i, b'"');
                em.span("hl-str", i, end);
                i = end;
            } else if b == b'\'' {
                let end = scan_raw_quoted(bytes, i, b'\'');
                em.span("hl-str", i, end);
                i = end;
            } else if b == b'[' {
                array_depth += 1;
                i += 1;
            } else if b == b']' {
                array_depth = array_depth.saturating_sub(1);
                i += 1;
            } else if (matches!(b, b'+' | b'-') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
                || b.is_ascii_digit())
                && (i == 0 || !is_ident_cont(bytes[i - 1]))
            {
                let num_start = if matches!(b, b'+' | b'-') { i + 1 } else { i };
                let end = scan_number(bytes, num_start);
                em.span("hl-num", i, end);
                i = end;
            } else if is_ident_start(b) {
                let end = scan_ident(bytes, i);
                let word = &body[i..end];
                if matches!(word, "true" | "false") {
                    em.span("hl-kw", i, end);
                }
                i = end;
            } else {
                i += 1;
            }
        }
        em.finish();
        out.push_str(cr);
        out.push_str(nl);
    });
}

pub(super) fn highlight_css(src: &str, line_comments: bool, out: &mut String) {
    let bytes = src.as_bytes();
    let mut em = Emitter::new(src, out);
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            i += 1;
            while i < bytes.len() && bytes[i] >= 0x80 {
                i += 1;
            }
        } else if line_comments && bytes[i..].starts_with(b"//") {
            let end = scan_line_end(bytes, i + 2);
            em.span("hl-cm", i, end);
            i = end;
        } else if bytes[i..].starts_with(b"/*") {
            let end = scan_block_comment(bytes, i, false);
            em.span("hl-cm", i, end);
            i = end;
        } else if matches!(b, b'"' | b'\'') {
            let end = scan_quoted(src, i, b);
            em.span("hl-str", i, end);
            i = end;
        } else if b == b'@' && bytes.get(i + 1).copied().is_some_and(is_ident_start) {
            let mut end = i + 2;
            while end < bytes.len() && (is_ident_cont(bytes[end]) || bytes[end] == b'-') {
                end += 1;
            }
            em.span("hl-kw", i, end);
            i = end;
        } else if bytes[i..].starts_with(b"--")
            && bytes.get(i + 2).copied().is_some_and(is_ident_start)
        {
            let mut end = i + 3;
            while end < bytes.len() && (is_ident_cont(bytes[end]) || bytes[end] == b'-') {
                end += 1;
            }
            em.span("hl-attr", i, end);
            i = end;
        } else if b == b'#'
            && bytes
                .get(i + 1)
                .is_some_and(|&c| is_ident_cont(c) || c == b'-')
        {
            let mut end = i + 2;
            while end < bytes.len() && (is_ident_cont(bytes[end]) || bytes[end] == b'-') {
                end += 1;
            }
            let hex = &bytes[i + 1..end];
            if matches!(hex.len(), 3 | 4 | 6 | 8) && hex.iter().all(u8::is_ascii_hexdigit) {
                em.span("hl-num", i, end);
            }
            i = end;
        } else if is_ident_start(b) {
            i += 1;
            while i < bytes.len() && (is_ident_cont(bytes[i]) || bytes[i] == b'-') {
                i += 1;
            }
        } else if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            em.span("hl-num", i, end);
            i = end;
        } else {
            i += 1;
        }
    }
    em.finish();
}

pub(super) fn highlight_markup(src: &str, out: &mut String) {
    let bytes = src.as_bytes();
    let mut em = Emitter::new(src, out);
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            i += 1;
            while i < bytes.len() && bytes[i] >= 0x80 {
                i += 1;
            }
        } else if bytes[i..].starts_with(b"<!--") {
            let mut end = i + 4;
            while end < bytes.len() && !bytes[end..].starts_with(b"-->") {
                end += 1;
            }
            end = (end + 3).min(bytes.len());
            em.span("hl-cm", i, end);
            i = end;
        } else if bytes[i..].starts_with(b"<![CDATA[") {
            let mut end = i + 9;
            while end < bytes.len() && !bytes[end..].starts_with(b"]]>") {
                end += 1;
            }
            end = (end + 3).min(bytes.len());
            em.span("hl-str", i, end);
            i = end;
        } else if bytes[i..].starts_with(b"<!") {
            let mut end = i + 2;
            while end < bytes.len() && bytes[end] != b'>' {
                end += 1;
            }
            if end < bytes.len() {
                end += 1;
            }
            em.span("hl-kw", i, end);
            i = end;
        } else if b == b'<' {
            let prefix_len = match (bytes.get(i + 1).copied(), bytes.get(i + 2).copied()) {
                (Some(b'/' | b'?'), Some(c)) if c.is_ascii_alphabetic() => 2,
                (Some(c), _) if c.is_ascii_alphabetic() => 1,
                _ => 0,
            };
            if prefix_len == 0 {
                i += 1;
                continue;
            }
            i += prefix_len;
            let mut name_end = i;
            while name_end < bytes.len()
                && (is_ident_cont(bytes[name_end]) || matches!(bytes[name_end], b'-' | b':'))
            {
                name_end += 1;
            }
            em.span("hl-tag", i, name_end);
            i = name_end;
            let mut after_eq = false;
            while i < bytes.len() {
                let tb = bytes[i];
                if tb >= 0x80 {
                    i += 1;
                    while i < bytes.len() && bytes[i] >= 0x80 {
                        i += 1;
                    }
                } else if tb == b'>' {
                    i += 1;
                    break;
                } else if tb == b'=' {
                    after_eq = true;
                    i += 1;
                } else if matches!(tb, b'"' | b'\'') {
                    let end = scan_raw_quoted(bytes, i, tb);
                    em.span("hl-str", i, end);
                    after_eq = false;
                    i = end;
                } else if after_eq && !tb.is_ascii_whitespace() {
                    let mut end = i;
                    while end < bytes.len()
                        && !bytes[end].is_ascii_whitespace()
                        && !matches!(bytes[end], b'>' | b'<' | b'"' | b'\'' | b'`')
                        && !bytes[end..].starts_with(b"/>")
                    {
                        end += 1;
                    }
                    if end > i {
                        em.span("hl-str", i, end);
                        i = end;
                    } else {
                        i += 1;
                    }
                    after_eq = false;
                } else if is_ident_start(tb) {
                    let mut end = i + 1;
                    while end < bytes.len()
                        && (is_ident_cont(bytes[end]) || matches!(bytes[end], b'-' | b':'))
                    {
                        end += 1;
                    }
                    em.span("hl-attr", i, end);
                    after_eq = false;
                    i = end;
                } else {
                    i += 1;
                }
            }
        } else {
            i += 1;
        }
    }
    em.finish();
}

pub(super) fn highlight_diff(src: &str, out: &mut String) {
    for_each_line(src, |body, cr, nl| {
        if body.starts_with("@@")
            || body.starts_with("diff ")
            || body.starts_with("index ")
            || body.starts_with("--- ")
            || body.starts_with("+++ ")
        {
            push_span(out, "hl-hdr", body);
        } else if body.starts_with('+') {
            push_span(out, "hl-add", body);
        } else if body.starts_with('-') {
            push_span(out, "hl-del", body);
        } else {
            push_escaped(out, body);
        }
        out.push_str(cr);
        out.push_str(nl);
    });
}

pub(super) fn highlight_markdown(src: &str, out: &mut String) {
    let mut fence = crate::util::MarkdownFenceScanner::default();
    for_each_line(src, |body, cr, nl| {
        let trimmed = body.trim_start();
        match fence.step(body) {
            crate::util::FenceState::Opened | crate::util::FenceState::Closed => {
                push_span(out, "hl-kw", body);
                out.push_str(cr);
                out.push_str(nl);
                return;
            }
            crate::util::FenceState::Inside => {
                push_span(out, "hl-str", body);
                out.push_str(cr);
                out.push_str(nl);
                return;
            }
            crate::util::FenceState::Outside => {}
        }
        if trimmed.starts_with('#')
            && trimmed.bytes().take_while(|&b| b == b'#').count() <= 6
            && trimmed
                .as_bytes()
                .get(trimmed.bytes().take_while(|&b| b == b'#').count())
                .is_none_or(|&b| b == b' ' || b == b'\t')
        {
            push_span(out, "hl-hdr", body);
        } else if trimmed.starts_with(":::") {
            push_span(out, "hl-attr", body);
        } else {
            let indent_len = body.len() - trimmed.len();
            push_escaped(out, &body[..indent_len]);
            let mut inline = trimmed;
            if let Some(after) = trimmed.strip_prefix('>') {
                let marker_len = trimmed.len() - after.trim_start().len();
                push_span(out, "hl-kw", &trimmed[..marker_len]);
                inline = &trimmed[marker_len..];
            } else if let Some(after) = trimmed.strip_prefix(['-', '*', '+'])
                && after.starts_with([' ', '\t'])
            {
                push_span(out, "hl-kw", &trimmed[..1]);
                inline = after;
            } else {
                let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
                if (1..=9).contains(&digits)
                    && let Some(after) = trimmed[digits..].strip_prefix(['.', ')'])
                    && after.starts_with([' ', '\t'])
                {
                    push_span(out, "hl-kw", &trimmed[..digits + 1]);
                    inline = after;
                }
            }
            highlight_markdown_inline(inline, out);
        }
        out.push_str(cr);
        out.push_str(nl);
    });
}

fn highlight_markdown_inline(line: &str, out: &mut String) {
    let bytes = line.as_bytes();
    let mut cached_br: Option<usize> = None;
    let mut no_more_br = false;
    let mut cached_par: Option<usize> = None;
    let mut no_more_par = false;
    let mut em = Emitter::new(line, out);
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            i += 1;
            while i < bytes.len() && bytes[i] >= 0x80 {
                i += 1;
            }
        } else if b == b'`' {
            let end = scan_raw_quoted(bytes, i, b'`');
            em.span("hl-str", i, end);
            i = end;
        } else if b == b'[' {
            let close_br_abs = if no_more_br {
                None
            } else if let Some(pos) = cached_br.filter(|&pos| pos > i) {
                Some(pos)
            } else {
                let found = line[i + 1..].find(']').map(|rel| i + 1 + rel);
                if found.is_none() {
                    no_more_br = true;
                }
                cached_br = found;
                found
            };
            let close_par_abs = close_br_abs.and_then(|br| {
                if bytes.get(br + 1) != Some(&b'(') || no_more_par {
                    return None;
                }
                if let Some(pos) = cached_par.filter(|&pos| pos >= br + 2) {
                    Some(pos)
                } else {
                    let found = line[br + 2..].find(')').map(|rel| br + 2 + rel);
                    if found.is_none() {
                        no_more_par = true;
                    }
                    cached_par = found;
                    found
                }
            });
            if let (Some(br), Some(par)) = (close_br_abs, close_par_abs) {
                let text_end = br + 1;
                let url_end = par + 1;
                em.span("hl-tag", i, text_end);
                em.span("hl-attr", text_end, url_end);
                i = url_end;
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    em.finish();
}

pub(super) fn highlight_dockerfile(src: &str, out: &mut String) {
    let mut expect_instruction = true;
    let mut in_from = false;
    let mut after_healthcheck = false;
    for_each_line(src, |body, cr, nl| {
        let bytes = body.as_bytes();
        let trimmed_start = bytes
            .iter()
            .position(|&b| !matches!(b, b' ' | b'\t'))
            .unwrap_or(bytes.len());
        let mut em = Emitter::new(body, out);
        let mut i = trimmed_start;
        if bytes.get(i) == Some(&b'#') {
            em.span("hl-cm", i, bytes.len());
            em.finish();
            out.push_str(cr);
            out.push_str(nl);
            return;
        }
        let mut at_cmd_start = expect_instruction;
        while i < bytes.len() {
            let b = bytes[i];
            if b >= 0x80 {
                i += 1;
                while i < bytes.len() && bytes[i] >= 0x80 {
                    i += 1;
                }
            } else if b == b'"' {
                let end = scan_quoted(body, i, b'"');
                em.span("hl-str", i, end);
                i = end;
            } else if b == b'\'' {
                let end = scan_raw_quoted(bytes, i, b'\'');
                em.span("hl-str", i, end);
                i = end;
            } else if b == b'$' {
                if let Some(end) = scan_dollar_var(bytes, i) {
                    em.span("hl-attr", i, end);
                    i = end;
                } else {
                    i += 1;
                }
            } else if bytes[i..].starts_with(b"--")
                && bytes.get(i + 2).copied().is_some_and(is_ident_start)
            {
                let mut end = i + 3;
                while end < bytes.len() && (is_ident_cont(bytes[end]) || bytes[end] == b'-') {
                    end += 1;
                }
                em.span("hl-attr", i, end);
                i = end;
            } else if is_ident_start(b) {
                let end = scan_ident(bytes, i);
                let word = &body[i..end];
                if at_cmd_start && contains_sorted_ignore_ascii_case(DOCKERFILE_INSTRUCTIONS, word)
                {
                    em.span("hl-kw", i, end);
                    at_cmd_start = word.eq_ignore_ascii_case("onbuild");
                    in_from = word.eq_ignore_ascii_case("from");
                    after_healthcheck = word.eq_ignore_ascii_case("healthcheck");
                } else if in_from && word.eq_ignore_ascii_case("as") {
                    em.span("hl-kw", i, end);
                    in_from = false;
                } else if after_healthcheck
                    && (word.eq_ignore_ascii_case("cmd") || word.eq_ignore_ascii_case("none"))
                {
                    em.span("hl-kw", i, end);
                    after_healthcheck = false;
                } else {
                    at_cmd_start = false;
                }
                i = end;
            } else {
                i += 1;
            }
        }
        em.finish();
        if body.trim_end_matches([' ', '\t']).ends_with('\\') {
            expect_instruction = at_cmd_start;
        } else {
            expect_instruction = true;
            in_from = false;
            after_healthcheck = false;
        }
        out.push_str(cr);
        out.push_str(nl);
    });
}

fn is_shell_sep(b: u8) -> bool {
    matches!(
        b,
        b' ' | b'\t' | b';' | b'|' | b'&' | b'(' | b')' | b'<' | b'>'
    )
}

fn is_shell_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b'+' | b':')
}

fn is_shell_prefix_cmd(word: &str) -> bool {
    matches!(
        word,
        "sudo" | "env" | "time" | "exec" | "command" | "nohup" | "builtin" | "xargs"
    )
}

pub(super) fn highlight_shell(src: &str, out: &mut String) {
    let mut expect_command = true;
    for_each_line(src, |body, cr, nl| {
        let bytes = body.as_bytes();
        let mut em = Emitter::new(body, out);
        let mut i = 0;
        let mut at_cmd = expect_command;
        let mut comment_start: Option<usize> = None;

        while i < bytes.len() {
            let b = bytes[i];
            if b >= 0x80 {
                i += 1;
                while i < bytes.len() && bytes[i] >= 0x80 {
                    i += 1;
                }
                at_cmd = false;
            } else if matches!(b, b' ' | b'\t') {
                i += 1;
            } else if b == b'#'
                && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b';' | b'|' | b'&' | b'('))
            {
                comment_start = Some(i);
                em.span("hl-cm", i, bytes.len());
                i = bytes.len();
            } else if bytes[i..].starts_with(b"$(") {
                i += 2;
                at_cmd = true;
            } else if matches!(b, b';' | b'|' | b'&' | b'(') {
                i += 1;
                at_cmd = true;
            } else if b == b'\\' {
                i = skip_escaped_char(body, i);
            } else if b == b'"' {
                let end = scan_quoted(body, i, b'"');
                em.span("hl-str", i, end);
                i = end;
                at_cmd = false;
            } else if b == b'\'' {
                let end = scan_raw_quoted(bytes, i, b'\'');
                em.span("hl-str", i, end);
                i = end;
                at_cmd = false;
            } else if b == b'`' {
                let end = scan_quoted(body, i, b'`');
                em.span("hl-str", i, end);
                i = end;
                at_cmd = false;
            } else if b == b'$' {
                if let Some(end) = scan_dollar_var(bytes, i) {
                    em.span("hl-attr", i, end);
                    i = end;
                    at_cmd = false;
                } else {
                    i += 1;
                }
            } else if b == b'-' && (i == 0 || is_shell_sep(bytes[i - 1])) {
                if bytes[i..].starts_with(b"--")
                    && bytes.get(i + 2).is_some_and(u8::is_ascii_alphanumeric)
                {
                    let mut end = i + 3;
                    while end < bytes.len() && (is_ident_cont(bytes[end]) || bytes[end] == b'-') {
                        end += 1;
                    }
                    em.span("hl-attr", i, end);
                    i = end;
                    at_cmd = false;
                } else if bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic) {
                    let mut end = i + 2;
                    while end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
                        end += 1;
                    }
                    if end == bytes.len() || is_shell_sep(bytes[end]) || bytes[end] == b'=' {
                        em.span("hl-attr", i, end);
                        i = end;
                        at_cmd = false;
                    } else {
                        while end < bytes.len() && is_shell_word_char(bytes[end]) {
                            end += 1;
                        }
                        i = end;
                        at_cmd = false;
                    }
                } else {
                    i += 1;
                    while i < bytes.len() && bytes[i] == b'-' {
                        i += 1;
                    }
                    at_cmd = false;
                }
            } else if b.is_ascii_digit()
                && (i == 0 || is_shell_sep(bytes[i - 1]) || bytes[i - 1] == b'=')
            {
                let end = scan_number(bytes, i);
                if end == bytes.len() || is_shell_sep(bytes[end]) {
                    em.span("hl-num", i, end);
                    i = end;
                } else {
                    let mut wend = end;
                    while wend < bytes.len() && is_shell_word_char(bytes[wend]) {
                        wend += 1;
                    }
                    i = wend;
                }
                at_cmd = false;
            } else if is_ident_start(b) || (at_cmd && matches!(b, b'.' | b'/')) {
                let mut end = i + 1;
                while end < bytes.len() && is_shell_word_char(bytes[end]) {
                    end += 1;
                }
                let word = &body[i..end];
                if at_cmd
                    && bytes.get(end) == Some(&b'=')
                    && is_ident_start(b)
                    && word.bytes().all(is_ident_cont)
                {
                    em.span("hl-attr", i, end);
                    i = end + 1;
                    if bytes.get(i) == Some(&b'"') {
                        let qend = scan_quoted(body, i, b'"');
                        em.span("hl-str", i, qend);
                        i = qend;
                    } else if bytes.get(i) == Some(&b'\'') {
                        let qend = scan_raw_quoted(bytes, i, b'\'');
                        em.span("hl-str", i, qend);
                        i = qend;
                    } else if bytes.get(i).is_some_and(u8::is_ascii_digit) {
                        let nend = scan_number(bytes, i);
                        if nend == bytes.len() || is_shell_sep(bytes[nend]) {
                            em.span("hl-num", i, nend);
                            i = nend;
                        } else {
                            while i < bytes.len() && !is_shell_sep(bytes[i]) {
                                i += 1;
                            }
                        }
                    } else {
                        while i < bytes.len() && !is_shell_sep(bytes[i]) {
                            i += 1;
                        }
                    }
                } else if contains_sorted(super::lang::SHELL_KWS, word)
                    && (at_cmd
                        || matches!(
                            word,
                            "in" | "do"
                                | "done"
                                | "then"
                                | "else"
                                | "elif"
                                | "fi"
                                | "esac"
                                | "true"
                                | "false"
                        ))
                {
                    em.span("hl-kw", i, end);
                    at_cmd = matches!(
                        word,
                        "do" | "then"
                            | "else"
                            | "elif"
                            | "if"
                            | "while"
                            | "until"
                            | "export"
                            | "local"
                            | "readonly"
                    );
                    i = end;
                } else if at_cmd {
                    em.span("hl-fn", i, end);
                    at_cmd = is_shell_prefix_cmd(word);
                    i = end;
                } else {
                    i = end;
                }
            } else {
                i += 1;
            }
        }
        em.finish();

        let code_part = match comment_start {
            Some(pos) => &body[..pos],
            None => body,
        };
        let trimmed = code_part.trim_end_matches([' ', '\t']);
        let trailing_bs = trimmed.bytes().rev().take_while(|&b| b == b'\\').count();
        if trailing_bs % 2 == 1 {
            expect_command = at_cmd;
        } else {
            expect_command = true;
        }
        out.push_str(cr);
        out.push_str(nl);
    });
}

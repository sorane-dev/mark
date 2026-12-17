// SPDX-License-Identifier: MIT OR Apache-2.0

//! Zero-dependency, opt-in syntax highlighter emitting semantic `<span class="hl-*">` tokens.

use std::fmt::Write as _;

const MAX_HIGHLIGHT_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy)]
enum Lang {
    Spec(&'static LangSpec),
    Yaml,
    Toml,
    Css { line_comments: bool },
    Markup,
    Diff,
    Markdown,
    Dockerfile,
}

impl Lang {
    fn from_name(name: &str) -> Option<Self> {
        let bytes = name.as_bytes();
        if bytes.len() > 24 || !bytes.is_ascii() {
            return None;
        }
        let mut buf = [0u8; 24];
        for (dst, &src) in buf.iter_mut().zip(bytes) {
            *dst = src.to_ascii_lowercase();
        }
        let lower = std::str::from_utf8(&buf[..bytes.len()]).ok()?;
        Some(match lower {
            "rust" | "rs" => Self::Spec(&RUST_SPEC),
            "javascript" | "js" | "mjs" | "cjs" | "jsx" => Self::Spec(&JS_SPEC),
            "typescript" | "ts" | "mts" | "cts" | "tsx" => Self::Spec(&TS_SPEC),
            "python" | "py" => Self::Spec(&PYTHON_SPEC),
            "go" | "golang" => Self::Spec(&GO_SPEC),
            "c" | "h" | "cpp" | "c++" | "cc" | "cxx" | "hpp" | "java" | "csharp" | "cs"
            | "kotlin" | "kt" | "swift" => Self::Spec(&CLIKE_SPEC),
            "sh" | "bash" | "zsh" | "shell" => Self::Spec(&SHELL_SPEC),
            "json" => Self::Spec(&JSON_SPEC),
            "jsonc" => Self::Spec(&JSONC_SPEC),
            "yaml" | "yml" => Self::Yaml,
            "toml" => Self::Toml,
            "css" => Self::Css {
                line_comments: false,
            },
            "scss" => Self::Css {
                line_comments: true,
            },
            "html" | "xml" | "svg" => Self::Markup,
            "sql" => Self::Spec(&SQL_SPEC),
            "diff" | "patch" => Self::Diff,
            "markdown" | "md" => Self::Markdown,
            "dockerfile" | "containerfile" => Self::Dockerfile,
            "hcl" | "terraform" | "tf" => Self::Spec(&HCL_SPEC),
            "graphql" | "gql" => Self::Spec(&GRAPHQL_SPEC),
            "protobuf" | "proto" => Self::Spec(&PROTOBUF_SPEC),
            "ruby" | "rb" => Self::Spec(&RUBY_SPEC),
            _ => return None,
        })
    }
}

const MAX_HL_INTERVALS: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodeFenceMeta {
    pub(crate) lang: String,
    pub(crate) title: Option<String>,
    pub(crate) hl: Vec<(usize, usize)>,
    pub(crate) linenos: bool,
    pub(crate) start_line: usize,
}

impl CodeFenceMeta {
    pub(crate) fn parse(language_token: &str, attrs: &str) -> Self {
        let mut hl = Vec::new();
        let lang = if let Some((base, ranges)) = split_lang_brace_ranges(language_token) {
            hl.extend(ranges.into_iter().take(MAX_HL_INTERVALS));
            base.to_owned()
        } else {
            language_token.to_owned()
        };

        let title = crate::fence::nonempty_attr(attrs, "title")
            .or_else(|| crate::fence::nonempty_attr(attrs, "filename"));

        if let Some(raw_hl) = crate::fence::attribute(attrs, "hl")
            && let Some(ranges) = parse_hl_ranges(raw_hl.trim())
        {
            for r in ranges {
                if hl.len() >= MAX_HL_INTERVALS {
                    break;
                }
                hl.push(r);
            }
        }

        let mut linenos = false;
        let mut start_line = 1usize;

        for token in split_info_tokens(attrs) {
            if token.eq_ignore_ascii_case("linenos")
                || token.eq_ignore_ascii_case("showlinenumbers")
            {
                linenos = true;
            } else if let Some(inner) = token.strip_prefix('{').and_then(|s| s.strip_suffix('}'))
                && let Some(ranges) = parse_hl_ranges(inner)
            {
                for r in ranges {
                    if hl.len() >= MAX_HL_INTERVALS {
                        break;
                    }
                    hl.push(r);
                }
            }
        }

        if let Some(val) = crate::fence::attribute(attrs, "linenos") {
            let trimmed = val.trim();
            if trimmed.eq_ignore_ascii_case("true") {
                linenos = true;
            } else if let Ok(n) = trimmed.parse::<usize>()
                && n >= 1
            {
                linenos = true;
                start_line = n;
            }
        }

        if let Some(val) = crate::fence::attribute(attrs, "start")
            && let Ok(n) = val.trim().parse::<usize>()
            && n >= 1
        {
            linenos = true;
            start_line = n;
        }

        hl.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(hl.len());
        for (start, end) in hl {
            if let Some(last) = merged.last_mut()
                && start <= last.1.saturating_add(1)
            {
                last.1 = last.1.max(end);
            } else {
                merged.push((start, end));
            }
        }

        Self {
            lang,
            title,
            hl: merged,
            linenos,
            start_line,
        }
    }

    fn is_line_highlighted(&self, line_no: usize) -> bool {
        let idx = self.hl.partition_point(|&(start, _)| start <= line_no);
        idx > 0 && self.hl[idx - 1].1 >= line_no
    }
}

pub(crate) fn code_fence_language(language_token: &str) -> &str {
    split_lang_brace_ranges(language_token).map_or(language_token, |(base, _)| base)
}

fn split_lang_brace_ranges(token: &str) -> Option<(&str, Vec<(usize, usize)>)> {
    if token.starts_with('{') {
        return None;
    }
    let brace = token.find('{')?;
    let rest = &token[brace..];
    let inner = rest.strip_prefix('{')?.strip_suffix('}')?;
    let ranges = parse_hl_ranges(inner)?;
    Some((&token[..brace], ranges))
}

fn parse_hl_ranges(raw: &str) -> Option<Vec<(usize, usize)>> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(trimmed)
        .trim();
    if inner.is_empty() {
        return None;
    }
    let mut ranges = Vec::new();
    for item in inner.split(',') {
        let part = item.trim();
        if part.is_empty() {
            return None;
        }
        if let Some((a, b)) = part.split_once('-') {
            let start = a.trim().parse::<usize>().ok()?;
            let end = b.trim().parse::<usize>().ok()?;
            if start >= 1 && end >= 1 && ranges.len() < MAX_HL_INTERVALS {
                ranges.push((start.min(end), start.max(end)));
            }
        } else {
            let line = part.parse::<usize>().ok()?;
            if line >= 1 && ranges.len() < MAX_HL_INTERVALS {
                ranges.push((line, line));
            }
        }
    }
    Some(ranges)
}

fn split_info_tokens(attrs: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = quote {
                if b == b'\\' {
                    i = skip_escaped_char(attrs, i);
                    continue;
                }
                if b == q {
                    quote = None;
                }
                i += 1;
            } else if b.is_ascii_whitespace() {
                break;
            } else if matches!(b, b'"' | b'\'') {
                quote = Some(b);
                i += 1;
            } else {
                i += 1;
            }
        }
        tokens.push(&attrs[start..i]);
    }
    tokens
}

pub(crate) fn split_highlighted_lines(html: &str) -> Vec<String> {
    if html.is_empty() {
        return Vec::new();
    }
    let body = html.strip_suffix('\n').unwrap_or(html);
    let mut lines = Vec::new();
    let mut open_spans: Vec<&str> = Vec::new();

    for seg in body.split('\n') {
        let raw_line = seg.strip_suffix('\r').unwrap_or(seg);
        let mut out = String::with_capacity(raw_line.len() + open_spans.len() * 24);
        for open in &open_spans {
            out.push_str(open);
        }
        out.push_str(raw_line);

        let mut scan = 0usize;
        while let Some(rel) = raw_line[scan..].find('<') {
            let lt = scan + rel;
            let rest = &raw_line[lt..];
            if rest.starts_with("<span")
                && rest
                    .as_bytes()
                    .get(5)
                    .is_some_and(|&b| b == b' ' || b == b'>')
                && let Some(gt_rel) = rest.find('>')
            {
                let tag = &rest[..=gt_rel];
                open_spans.push(tag);
                scan = lt + gt_rel + 1;
            } else if rest.starts_with("</span>") {
                open_spans.pop();
                scan = lt + "</span>".len();
            } else {
                scan = lt + 1;
            }
        }

        for _ in 0..open_spans.len() {
            out.push_str("</span>");
        }
        lines.push(out);
    }
    lines
}

pub(crate) fn render_code_block(
    language: &str,
    attrs: &str,
    content: &str,
    highlight_enabled: bool,
) -> Option<String> {
    let meta = CodeFenceMeta::parse(language, attrs);
    let highlighted = if highlight_enabled && !meta.lang.is_empty() {
        highlight_code(&meta.lang, content)
    } else {
        None
    };

    if meta.title.is_none() && meta.hl.is_empty() && !meta.linenos && highlighted.is_none() {
        return None;
    }

    let lang_class = if meta.lang.is_empty() {
        String::new()
    } else {
        format!(" class=\"language-{}\"", crate::inline::escape(&meta.lang))
    };

    let line_markup = (!meta.hl.is_empty() || meta.linenos)
        && content.len() <= MAX_HIGHLIGHT_BYTES
        && content.lines().nth(8_000).is_none();
    let pre = if line_markup {
        let body_html = highlighted.unwrap_or_else(|| crate::inline::escape(content));
        let lines = split_highlighted_lines(&body_html);
        let mut inner = String::with_capacity(body_html.len() + lines.len() * 40);
        for (idx, line_html) in lines.into_iter().enumerate() {
            let line_no = meta.start_line.saturating_add(idx);
            let hl_cls = if meta.is_line_highlighted(line_no) {
                " sorane-code-line-hl"
            } else {
                ""
            };
            if meta.linenos {
                let _ = writeln!(
                    inner,
                    "<span class=\"sorane-code-line{hl_cls}\" data-line=\"{line_no}\">{line_html}</span>"
                );
            } else {
                let _ = writeln!(
                    inner,
                    "<span class=\"sorane-code-line{hl_cls}\">{line_html}</span>"
                );
            }
        }
        let linenos_attr = if meta.linenos {
            " data-linenos=\"true\""
        } else {
            ""
        };
        format!("<pre class=\"sorane-code\"{linenos_attr}><code{lang_class}>{inner}</code></pre>\n")
    } else {
        let body_html = highlighted.unwrap_or_else(|| crate::inline::escape(content));
        format!("<pre class=\"sorane-code\"><code{lang_class}>{body_html}</code></pre>\n")
    };

    Some(match meta.title {
        Some(title) => format!(
            "<figure class=\"sorane-code-block\"><figcaption class=\"sorane-code-title\">{}</figcaption>\n{pre}</figure>\n",
            crate::inline::escape(&title)
        ),
        None => pre,
    })
}

/// Highlight a code fence body for a recognized language into HTML with `<span class="hl-*">`.
///
/// Returns `None` for unrecognized languages or payloads larger than 256 KiB.
pub(crate) fn highlight_code(language: &str, source: &str) -> Option<String> {
    if source.len() > MAX_HIGHLIGHT_BYTES {
        return None;
    }
    let lang = Lang::from_name(language)?;
    let mut out = String::with_capacity(source.len().saturating_mul(2));
    match lang {
        Lang::Spec(spec) => highlight_with_spec(source, spec, &mut out),
        Lang::Yaml => highlight_yaml(source, &mut out),
        Lang::Toml => highlight_toml(source, &mut out),
        Lang::Css { line_comments } => highlight_css(source, line_comments, &mut out),
        Lang::Markup => highlight_markup(source, &mut out),
        Lang::Diff => highlight_diff(source, &mut out),
        Lang::Markdown => highlight_markdown(source, &mut out),
        Lang::Dockerfile => highlight_dockerfile(source, &mut out),
    }
    Some(out)
}

fn push_escaped(out: &mut String, text: &str) {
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

fn push_span(out: &mut String, class: &str, text: &str) {
    if text.is_empty() {
        return;
    }
    let _ = write!(out, "<span class=\"{class}\">");
    push_escaped(out, text);
    out.push_str("</span>");
}

struct Emitter<'a> {
    src: &'a str,
    out: &'a mut String,
    plain_start: usize,
}

impl<'a> Emitter<'a> {
    fn new(src: &'a str, out: &'a mut String) -> Self {
        Self {
            src,
            out,
            plain_start: 0,
        }
    }

    fn flush_to(&mut self, pos: usize) {
        if self.plain_start < pos {
            push_escaped(self.out, &self.src[self.plain_start..pos]);
            self.plain_start = pos;
        }
    }

    fn span(&mut self, class: &str, start: usize, end: usize) {
        self.flush_to(start);
        push_span(self.out, class, &self.src[start..end]);
        self.plain_start = end;
    }

    fn finish(mut self) {
        self.flush_to(self.src.len());
    }
}

fn for_each_line(src: &str, mut f: impl FnMut(&str, &str, &str)) {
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

fn contains_sorted(list: &[&str], needle: &str) -> bool {
    list.binary_search(&needle).is_ok()
}

fn contains_sorted_ignore_ascii_case(list: &[&str], needle: &str) -> bool {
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

fn skip_escaped_char(src: &str, backslash_idx: usize) -> usize {
    let after = backslash_idx + 1;
    let Some(ch) = src[after..].chars().next() else {
        return src.len();
    };
    after + ch.len_utf8()
}

fn scan_line_end(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

fn scan_block_comment(bytes: &[u8], start: usize, nested: bool) -> usize {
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

fn scan_quoted(src: &str, start: usize, quote: u8) -> usize {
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

fn scan_raw_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == quote {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn scan_doubled_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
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

fn scan_triple_quoted(src: &str, start: usize, delim: &[u8; 3], escapes: bool) -> usize {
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

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn scan_ident(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() && is_ident_cont(bytes[i]) {
        i += 1;
    }
    i
}

fn scan_number(bytes: &[u8], start: usize) -> usize {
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

fn next_non_ws(bytes: &[u8], mut i: usize) -> Option<u8> {
    while i < bytes.len() {
        if !matches!(bytes[i], b' ' | b'\t') {
            return Some(bytes[i]);
        }
        i += 1;
    }
    None
}

fn scan_rust_raw_string(bytes: &[u8], start: usize) -> Option<usize> {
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

fn scan_rust_char_literal(src: &str, start: usize) -> Option<usize> {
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

fn scan_bracket_group(src: &str, start: usize) -> usize {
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

fn is_line_start(bytes: &[u8], idx: usize) -> bool {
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

fn scan_dollar_var(bytes: &[u8], start: usize) -> Option<usize> {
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

const DOCKERFILE_INSTRUCTIONS: &[&str] = &[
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

fn highlight_yaml(src: &str, out: &mut String) {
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

fn highlight_toml(src: &str, out: &mut String) {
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

fn highlight_css(src: &str, line_comments: bool, out: &mut String) {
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

fn highlight_markup(src: &str, out: &mut String) {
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

fn highlight_diff(src: &str, out: &mut String) {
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

fn highlight_markdown(src: &str, out: &mut String) {
    let mut fence: Option<(u8, usize)> = None;
    for_each_line(src, |body, cr, nl| {
        let trimmed = body.trim_start();
        if let Some((fc, width)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                push_span(out, "hl-kw", body);
                fence = None;
            } else {
                push_span(out, "hl-str", body);
            }
        } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fc = trimmed.as_bytes()[0];
            let width = trimmed.bytes().take_while(|&b| b == fc).count();
            fence = Some((fc, width));
            push_span(out, "hl-kw", body);
        } else if trimmed.starts_with('#')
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

fn highlight_dockerfile(src: &str, out: &mut String) {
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

#[derive(Clone, Copy)]
enum HashComment {
    None,
    Anywhere,
    Boundary,
}

#[derive(Clone, Copy)]
enum BlockComment {
    None,
    Flat,
    Nested,
}

#[derive(Clone, Copy)]
enum TripleQuote {
    None,
    DoubleOnly,
    DoubleAndSingle,
}

#[derive(Clone, Copy)]
enum DoubleQuote {
    EscapedString,
    JsonKeyOrString,
    DoubledIdent,
}

#[derive(Clone, Copy)]
enum SingleQuote {
    None,
    EscapedString,
    RawString,
    DoubledString,
    RustCharOrLifetime,
}

#[derive(Clone, Copy)]
enum Backtick {
    None,
    Escaped,
    Raw,
}

#[derive(Clone, Copy)]
enum FnCallMode {
    None,
    Paren,
    ParenOrBang,
}

#[derive(Clone, Copy)]
enum AtSigil {
    None,
    LineStartAttr,
    InlineAttr,
}

#[derive(Clone, Copy)]
enum DollarSigil {
    None,
    ShellVarAttr,
    IdentFn,
}

struct LangSpec {
    keywords: &'static [&'static str],
    extra_keywords: &'static [&'static str],
    keywords_case_insensitive: bool,
    types: &'static [&'static str],
    pascal_case_types: bool,
    fn_call: FnCallMode,
    slash_line_comment: bool,
    hash_comment: HashComment,
    dash_line_comment: bool,
    block_comment: BlockComment,
    leading_minus_number: bool,
    triple_quote: TripleQuote,
    double_quote: DoubleQuote,
    single_quote: SingleQuote,
    backtick: Backtick,
    rust_literals: bool,
    c_preprocessor: bool,
    at_sigil: AtSigil,
    dollar_sigil: DollarSigil,
    ruby_symbol: bool,
}

impl LangSpec {
    const fn base(keywords: &'static [&'static str], types: &'static [&'static str]) -> Self {
        Self {
            keywords,
            extra_keywords: &[],
            keywords_case_insensitive: false,
            types,
            pascal_case_types: false,
            fn_call: FnCallMode::None,
            slash_line_comment: false,
            hash_comment: HashComment::None,
            dash_line_comment: false,
            block_comment: BlockComment::None,
            leading_minus_number: false,
            triple_quote: TripleQuote::None,
            double_quote: DoubleQuote::EscapedString,
            single_quote: SingleQuote::None,
            backtick: Backtick::None,
            rust_literals: false,
            c_preprocessor: false,
            at_sigil: AtSigil::None,
            dollar_sigil: DollarSigil::None,
            ruby_symbol: false,
        }
    }
}

const RUST_KWS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use",
    "where", "while",
];
const RUST_TYS: &[&str] = &[
    "Arc", "Box", "Option", "Rc", "Result", "Self", "String", "Vec", "bool", "char", "f32", "f64",
    "i128", "i16", "i32", "i64", "i8", "isize", "str", "u128", "u16", "u32", "u64", "u8", "usize",
];
const RUST_SPEC: LangSpec = LangSpec {
    pascal_case_types: true,
    fn_call: FnCallMode::ParenOrBang,
    slash_line_comment: true,
    block_comment: BlockComment::Nested,
    single_quote: SingleQuote::RustCharOrLifetime,
    rust_literals: true,
    ..LangSpec::base(RUST_KWS, RUST_TYS)
};

const JS_KWS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "of",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "with",
    "yield",
];
const TS_EXTRA_KWS: &[&str] = &[
    "abstract",
    "as",
    "declare",
    "enum",
    "implements",
    "interface",
    "keyof",
    "namespace",
    "override",
    "private",
    "protected",
    "public",
    "readonly",
    "satisfies",
    "type",
];
const JS_TS_TYS: &[&str] = &[
    "Array", "Boolean", "Date", "Error", "Function", "Map", "Math", "Number", "Object", "Promise",
    "RegExp", "Set", "String", "Symbol", "any", "bigint", "boolean", "never", "number", "object",
    "string", "unknown",
];
const JS_SPEC: LangSpec = LangSpec {
    pascal_case_types: true,
    fn_call: FnCallMode::Paren,
    slash_line_comment: true,
    block_comment: BlockComment::Flat,
    single_quote: SingleQuote::EscapedString,
    backtick: Backtick::Escaped,
    ..LangSpec::base(JS_KWS, JS_TS_TYS)
};
const TS_SPEC: LangSpec = LangSpec {
    extra_keywords: TS_EXTRA_KWS,
    ..JS_SPEC
};

const PYTHON_KWS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise", "return", "try",
    "while", "with", "yield",
];
const PYTHON_TYS: &[&str] = &[
    "Any",
    "Exception",
    "Optional",
    "Self",
    "bool",
    "bytes",
    "dict",
    "float",
    "int",
    "list",
    "object",
    "set",
    "str",
    "tuple",
    "type",
];
const PYTHON_SPEC: LangSpec = LangSpec {
    pascal_case_types: true,
    fn_call: FnCallMode::Paren,
    hash_comment: HashComment::Anywhere,
    triple_quote: TripleQuote::DoubleAndSingle,
    single_quote: SingleQuote::EscapedString,
    at_sigil: AtSigil::LineStartAttr,
    ..LangSpec::base(PYTHON_KWS, PYTHON_TYS)
};

const GO_KWS: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "false",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "iota",
    "map",
    "nil",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "true",
    "type",
    "var",
];
const GO_TYS: &[&str] = &[
    "any",
    "bool",
    "byte",
    "comparable",
    "complex128",
    "complex64",
    "error",
    "float32",
    "float64",
    "int",
    "int16",
    "int32",
    "int64",
    "int8",
    "rune",
    "string",
    "uint",
    "uint16",
    "uint32",
    "uint64",
    "uint8",
    "uintptr",
];
const GO_SPEC: LangSpec = LangSpec {
    pascal_case_types: true,
    fn_call: FnCallMode::Paren,
    slash_line_comment: true,
    block_comment: BlockComment::Flat,
    single_quote: SingleQuote::EscapedString,
    backtick: Backtick::Raw,
    ..LangSpec::base(GO_KWS, GO_TYS)
};

const CLIKE_KWS: &[&str] = &[
    "abstract",
    "as",
    "async",
    "auto",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "companion",
    "const",
    "constexpr",
    "continue",
    "data",
    "default",
    "defer",
    "delete",
    "do",
    "else",
    "enum",
    "explicit",
    "extends",
    "extension",
    "false",
    "fileprivate",
    "final",
    "finally",
    "for",
    "friend",
    "fun",
    "func",
    "goto",
    "guard",
    "if",
    "implements",
    "import",
    "in",
    "init",
    "inline",
    "instanceof",
    "interface",
    "internal",
    "is",
    "let",
    "mutating",
    "namespace",
    "new",
    "noexcept",
    "null",
    "nullptr",
    "object",
    "open",
    "operator",
    "out",
    "override",
    "package",
    "private",
    "protected",
    "protocol",
    "public",
    "record",
    "return",
    "sealed",
    "sizeof",
    "static",
    "struct",
    "super",
    "switch",
    "template",
    "this",
    "throw",
    "throws",
    "true",
    "try",
    "typealias",
    "typedef",
    "typename",
    "union",
    "using",
    "val",
    "var",
    "virtual",
    "volatile",
    "when",
    "while",
];
const CLIKE_TYS: &[&str] = &[
    "String", "bool", "boolean", "byte", "char", "double", "float", "int", "int16_t", "int32_t",
    "int64_t", "int8_t", "long", "short", "signed", "size_t", "uint16_t", "uint32_t", "uint64_t",
    "uint8_t", "unsigned", "void",
];
const CLIKE_SPEC: LangSpec = LangSpec {
    pascal_case_types: true,
    fn_call: FnCallMode::Paren,
    slash_line_comment: true,
    block_comment: BlockComment::Flat,
    single_quote: SingleQuote::EscapedString,
    c_preprocessor: true,
    ..LangSpec::base(CLIKE_KWS, CLIKE_TYS)
};

const SHELL_KWS: &[&str] = &[
    "case", "do", "done", "elif", "else", "esac", "export", "false", "fi", "for", "function", "if",
    "in", "local", "readonly", "return", "set", "then", "true", "unset", "until", "while",
];
const SHELL_SPEC: LangSpec = LangSpec {
    hash_comment: HashComment::Boundary,
    single_quote: SingleQuote::RawString,
    dollar_sigil: DollarSigil::ShellVarAttr,
    ..LangSpec::base(SHELL_KWS, &[])
};

const JSON_KWS: &[&str] = &["false", "null", "true"];
const JSON_SPEC: LangSpec = LangSpec {
    leading_minus_number: true,
    double_quote: DoubleQuote::JsonKeyOrString,
    ..LangSpec::base(JSON_KWS, &[])
};
const JSONC_SPEC: LangSpec = LangSpec {
    slash_line_comment: true,
    block_comment: BlockComment::Flat,
    ..JSON_SPEC
};

const SQL_KWS: &[&str] = &[
    "add",
    "all",
    "alter",
    "and",
    "as",
    "asc",
    "between",
    "by",
    "case",
    "cast",
    "create",
    "cross",
    "default",
    "delete",
    "desc",
    "distinct",
    "drop",
    "else",
    "end",
    "exists",
    "false",
    "from",
    "full",
    "group",
    "having",
    "in",
    "index",
    "inner",
    "insert",
    "into",
    "is",
    "join",
    "key",
    "left",
    "like",
    "limit",
    "not",
    "null",
    "offset",
    "on",
    "or",
    "order",
    "outer",
    "primary",
    "returning",
    "right",
    "select",
    "set",
    "table",
    "then",
    "true",
    "union",
    "unique",
    "update",
    "using",
    "values",
    "view",
    "when",
    "where",
    "with",
];
const SQL_SPEC: LangSpec = LangSpec {
    keywords_case_insensitive: true,
    dash_line_comment: true,
    block_comment: BlockComment::Flat,
    double_quote: DoubleQuote::DoubledIdent,
    single_quote: SingleQuote::DoubledString,
    ..LangSpec::base(SQL_KWS, &[])
};

const HCL_KWS: &[&str] = &[
    "count",
    "data",
    "depends_on",
    "dynamic",
    "each",
    "false",
    "for",
    "for_each",
    "if",
    "in",
    "lifecycle",
    "locals",
    "module",
    "null",
    "output",
    "provider",
    "required_providers",
    "required_version",
    "resource",
    "terraform",
    "true",
    "var",
    "variable",
];
const HCL_TYS: &[&str] = &[
    "any", "bool", "list", "map", "number", "object", "set", "string", "tuple",
];
const HCL_SPEC: LangSpec = LangSpec {
    fn_call: FnCallMode::Paren,
    slash_line_comment: true,
    hash_comment: HashComment::Anywhere,
    block_comment: BlockComment::Flat,
    ..LangSpec::base(HCL_KWS, HCL_TYS)
};

const GRAPHQL_KWS: &[&str] = &[
    "directive",
    "enum",
    "extend",
    "false",
    "fragment",
    "implements",
    "input",
    "interface",
    "mutation",
    "null",
    "on",
    "query",
    "repeatable",
    "scalar",
    "schema",
    "subscription",
    "true",
    "type",
    "union",
];
const GRAPHQL_TYS: &[&str] = &["Boolean", "Float", "ID", "Int", "String"];
const GRAPHQL_SPEC: LangSpec = LangSpec {
    pascal_case_types: true,
    hash_comment: HashComment::Anywhere,
    triple_quote: TripleQuote::DoubleOnly,
    at_sigil: AtSigil::InlineAttr,
    dollar_sigil: DollarSigil::IdentFn,
    ..LangSpec::base(GRAPHQL_KWS, GRAPHQL_TYS)
};

const PROTOBUF_KWS: &[&str] = &[
    "edition",
    "enum",
    "extend",
    "extensions",
    "false",
    "import",
    "map",
    "max",
    "message",
    "oneof",
    "option",
    "optional",
    "package",
    "public",
    "repeated",
    "required",
    "reserved",
    "returns",
    "rpc",
    "service",
    "stream",
    "syntax",
    "to",
    "true",
    "weak",
];
const PROTOBUF_TYS: &[&str] = &[
    "bool", "bytes", "double", "fixed32", "fixed64", "float", "int32", "int64", "sfixed32",
    "sfixed64", "sint32", "sint64", "string", "uint32", "uint64",
];
const PROTOBUF_SPEC: LangSpec = LangSpec {
    pascal_case_types: true,
    slash_line_comment: true,
    block_comment: BlockComment::Flat,
    single_quote: SingleQuote::EscapedString,
    ..LangSpec::base(PROTOBUF_KWS, PROTOBUF_TYS)
};

const RUBY_KWS: &[&str] = &[
    "and",
    "attr_accessor",
    "attr_reader",
    "attr_writer",
    "begin",
    "break",
    "case",
    "class",
    "def",
    "do",
    "else",
    "elsif",
    "end",
    "ensure",
    "extend",
    "false",
    "for",
    "if",
    "in",
    "include",
    "lambda",
    "module",
    "next",
    "nil",
    "not",
    "or",
    "private",
    "proc",
    "protected",
    "public",
    "raise",
    "redo",
    "require",
    "require_relative",
    "rescue",
    "retry",
    "return",
    "self",
    "super",
    "then",
    "true",
    "unless",
    "until",
    "when",
    "while",
    "yield",
];
const RUBY_SPEC: LangSpec = LangSpec {
    pascal_case_types: true,
    hash_comment: HashComment::Anywhere,
    single_quote: SingleQuote::EscapedString,
    ruby_symbol: true,
    ..LangSpec::base(RUBY_KWS, &[])
};

fn highlight_with_spec(src: &str, spec: &LangSpec, out: &mut String) {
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
        } else if (spec.slash_line_comment && bytes[i..].starts_with(b"//"))
            || (spec.dash_line_comment && bytes[i..].starts_with(b"--"))
        {
            let end = scan_line_end(bytes, i + 2);
            em.span("hl-cm", i, end);
            i = end;
        } else if match spec.hash_comment {
            HashComment::None => false,
            HashComment::Anywhere => b == b'#',
            HashComment::Boundary => {
                b == b'#' && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b'\n' | b';'))
            }
        } {
            let end = scan_line_end(bytes, i + 1);
            em.span("hl-cm", i, end);
            i = end;
        } else if !matches!(spec.block_comment, BlockComment::None) && bytes[i..].starts_with(b"/*")
        {
            let nested = matches!(spec.block_comment, BlockComment::Nested);
            let end = scan_block_comment(bytes, i, nested);
            em.span("hl-cm", i, end);
            i = end;
        } else if spec.c_preprocessor && b == b'#' && is_line_start(bytes, i) {
            let end = bytes
                .get(i + 1)
                .copied()
                .filter(|&c| is_ident_start(c))
                .map_or(i + 1, |_| scan_ident(bytes, i + 1));
            em.span("hl-kw", i, end);
            i = end;
        } else if spec.rust_literals
            && (bytes[i..].starts_with(b"#[") || bytes[i..].starts_with(b"#!["))
            && is_line_start(bytes, i)
        {
            let end = scan_bracket_group(src, i);
            em.span("hl-attr", i, end);
            i = end;
        } else if !matches!(spec.triple_quote, TripleQuote::None)
            && bytes[i..].starts_with(b"\"\"\"")
        {
            let end = scan_triple_quoted(src, i, b"\"\"\"", true);
            em.span("hl-str", i, end);
            i = end;
        } else if matches!(spec.triple_quote, TripleQuote::DoubleAndSingle)
            && bytes[i..].starts_with(b"'''")
        {
            let end = scan_triple_quoted(src, i, b"'''", true);
            em.span("hl-str", i, end);
            i = end;
        } else if spec.rust_literals
            && (i == 0 || !is_ident_cont(bytes[i - 1]))
            && let Some(end) = scan_rust_raw_string(bytes, i)
        {
            em.span("hl-str", i, end);
            i = end;
        } else if spec.rust_literals
            && (bytes[i..].starts_with(b"b\"") || bytes[i..].starts_with(b"c\""))
            && (i == 0 || !is_ident_cont(bytes[i - 1]))
        {
            let end = scan_quoted(src, i + 1, b'"');
            em.span("hl-str", i, end);
            i = end;
        } else if b == b'"' {
            match spec.double_quote {
                DoubleQuote::EscapedString => {
                    let end = scan_quoted(src, i, b'"');
                    em.span("hl-str", i, end);
                    i = end;
                }
                DoubleQuote::JsonKeyOrString => {
                    let end = scan_quoted(src, i, b'"');
                    let mut look = end;
                    while look < bytes.len() && bytes[look].is_ascii_whitespace() {
                        look += 1;
                    }
                    let class = if bytes.get(look) == Some(&b':') {
                        "hl-attr"
                    } else {
                        "hl-str"
                    };
                    em.span(class, i, end);
                    i = end;
                }
                DoubleQuote::DoubledIdent => {
                    i = scan_doubled_quoted(bytes, i, b'"');
                }
            }
        } else if spec.rust_literals
            && bytes[i..].starts_with(b"b'")
            && (i == 0 || !is_ident_cont(bytes[i - 1]))
            && let Some(end) = scan_rust_char_literal(src, i + 1)
        {
            em.span("hl-str", i, end);
            i = end;
        } else if b == b'\'' && !matches!(spec.single_quote, SingleQuote::None) {
            match spec.single_quote {
                SingleQuote::None => unreachable!(),
                SingleQuote::EscapedString => {
                    let end = scan_quoted(src, i, b'\'');
                    em.span("hl-str", i, end);
                    i = end;
                }
                SingleQuote::RawString => {
                    let end = scan_raw_quoted(bytes, i, b'\'');
                    em.span("hl-str", i, end);
                    i = end;
                }
                SingleQuote::DoubledString => {
                    let end = scan_doubled_quoted(bytes, i, b'\'');
                    em.span("hl-str", i, end);
                    i = end;
                }
                SingleQuote::RustCharOrLifetime => {
                    if let Some(end) = scan_rust_char_literal(src, i) {
                        em.span("hl-str", i, end);
                        i = end;
                    } else if bytes.get(i + 1).copied().is_some_and(is_ident_start) {
                        let end = scan_ident(bytes, i + 1);
                        em.span("hl-attr", i, end);
                        i = end;
                    } else {
                        i += 1;
                    }
                }
            }
        } else if b == b'`' && !matches!(spec.backtick, Backtick::None) {
            let end = match spec.backtick {
                Backtick::None => unreachable!(),
                Backtick::Escaped => scan_quoted(src, i, b'`'),
                Backtick::Raw => scan_raw_quoted(bytes, i, b'`'),
            };
            em.span("hl-str", i, end);
            i = end;
        } else if match spec.at_sigil {
            AtSigil::None => false,
            AtSigil::LineStartAttr => b == b'@' && is_line_start(bytes, i),
            AtSigil::InlineAttr => {
                b == b'@' && bytes.get(i + 1).copied().is_some_and(is_ident_start)
            }
        } {
            let end = bytes
                .get(i + 1)
                .copied()
                .filter(|&c| is_ident_start(c))
                .map_or(i + 1, |_| scan_ident(bytes, i + 1));
            em.span("hl-attr", i, end);
            i = end;
        } else if b == b'$' && !matches!(spec.dollar_sigil, DollarSigil::None) {
            match spec.dollar_sigil {
                DollarSigil::None => unreachable!(),
                DollarSigil::ShellVarAttr => {
                    if let Some(end) = scan_dollar_var(bytes, i) {
                        em.span("hl-attr", i, end);
                        i = end;
                    } else {
                        i += 1;
                    }
                }
                DollarSigil::IdentFn => {
                    if bytes.get(i + 1).copied().is_some_and(is_ident_start) {
                        let end = scan_ident(bytes, i + 1);
                        em.span("hl-fn", i, end);
                        i = end;
                    } else {
                        i += 1;
                    }
                }
            }
        } else if spec.ruby_symbol
            && b == b':'
            && bytes.get(i + 1).copied().is_some_and(is_ident_start)
            && (i == 0 || (!is_ident_cont(bytes[i - 1]) && bytes[i - 1] != b':'))
        {
            let end = scan_ident(bytes, i + 1);
            em.span("hl-attr", i, end);
            i = end;
        } else if (spec.leading_minus_number
            && b == b'-'
            && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
            || b.is_ascii_digit())
            && (i == 0 || !is_ident_cont(bytes[i - 1]))
        {
            let num_start = if b == b'-' { i + 1 } else { i };
            let end = scan_number(bytes, num_start);
            em.span("hl-num", i, end);
            i = end;
        } else if spec.rust_literals
            && bytes[i..].starts_with(b"r#")
            && (i == 0 || !is_ident_cont(bytes[i - 1]))
            && bytes.get(i + 2).copied().is_some_and(is_ident_start)
        {
            i = scan_ident(bytes, i + 2);
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &src[i..end];
            let is_kw = if spec.keywords_case_insensitive {
                contains_sorted_ignore_ascii_case(spec.keywords, word)
            } else {
                contains_sorted(spec.keywords, word) || contains_sorted(spec.extra_keywords, word)
            };
            if is_kw {
                em.span("hl-kw", i, end);
            } else if contains_sorted(spec.types, word)
                || (spec.pascal_case_types && word.as_bytes()[0].is_ascii_uppercase())
            {
                em.span("hl-ty", i, end);
            } else if match spec.fn_call {
                FnCallMode::None => false,
                FnCallMode::Paren => next_non_ws(bytes, end) == Some(b'('),
                FnCallMode::ParenOrBang => {
                    matches!(next_non_ws(bytes, end), Some(b'(' | b'!'))
                }
            } {
                em.span("hl-fn", i, end);
            }
            i = end;
        } else {
            i += 1;
        }
    }
    em.finish();
}

#[cfg(test)]
mod tests {
    use super::{highlight_code, render_code_block, split_highlighted_lines};

    #[test]
    fn rust_lifetimes_and_raw_strings_highlight_accurately() {
        let html = highlight_code(
            "rust",
            "// note\nfn peek<'a>(s: &'a str) -> r#\"ok\"# {\n    let ch = '\\n';\n    42\n}\n",
        )
        .unwrap();
        assert!(html.contains(r#"<span class="hl-cm">// note</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">fn</span>"#));
        assert!(html.contains(r#"<span class="hl-ty">str</span>"#));
        assert!(html.contains(r#"<span class="hl-str">r#&quot;ok&quot;#</span>"#));
        assert!(html.contains(r#"<span class="hl-str">&#39;\n&#39;</span>"#));
        assert!(html.contains(r#"<span class="hl-num">42</span>"#));
        assert!(html.contains("&#39;a"));
        assert!(!html.contains(r#"<span class="hl-str">&#39;a"#));
    }

    #[test]
    fn json_keys_strings_and_xss_escaping_are_safe() {
        let json_html = highlight_code(
            "json",
            r#"{"key": "<script>&'\"</script>", "n": 12, "ok": true}"#,
        )
        .unwrap();
        assert!(json_html.contains(r#"<span class="hl-attr">&quot;key&quot;</span>"#));
        assert!(json_html.contains(
            r#"<span class="hl-str">&quot;&lt;script&gt;&amp;&#39;\&quot;&lt;/script&gt;&quot;</span>"#
        ));
        assert!(json_html.contains(r#"<span class="hl-num">12</span>"#));
        assert!(json_html.contains(r#"<span class="hl-kw">true</span>"#));

        let html = highlight_code("html", "<div data-x=\"<>&'\">日本語</div>").unwrap();
        assert!(!html.contains("<div"));
        assert!(html.contains(r#"<span class="hl-tag">div</span>"#));
        assert!(html.contains(r#"<span class="hl-attr">data-x</span>"#));
        assert!(html.contains("日本語"));
    }

    #[test]
    fn diff_and_limits_work() {
        let diff_html = highlight_code("diff", "--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n").unwrap();
        assert!(diff_html.contains(r#"<span class="hl-hdr">--- a</span>"#));
        assert!(diff_html.contains(r#"<span class="hl-hdr">@@ -1 +1 @@</span>"#));
        assert!(diff_html.contains(r#"<span class="hl-del">-old</span>"#));
        assert!(diff_html.contains(r#"<span class="hl-add">+new</span>"#));

        assert!(highlight_code("unknown-lang", "hello").is_none());
        let big = "a".repeat(256 * 1024 + 1);
        assert!(highlight_code("rust", &big).is_none());
    }

    #[test]
    fn split_highlighted_lines_balances_multiline_spans() {
        let highlighted = highlight_code("rust", "/* line 1\nline 2 */\nlet x = 1;\n").unwrap();
        let lines = split_highlighted_lines(&highlighted);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "<span class=\"hl-cm\">/* line 1</span>");
        assert_eq!(lines[1], "<span class=\"hl-cm\">line 2 */</span>");
        assert!(lines[2].contains("<span class=\"hl-kw\">let</span>"));
    }

    #[test]
    fn render_code_block_handles_attributes_shorthand_and_dos_limits() {
        assert!(render_code_block("rust", "", "let x = 1;\n", false).is_none());

        let html = render_code_block(
            "rust{2,10}",
            "title=\"<script>\" linenos start=10",
            "fn a() {}\n/* c\n */\n",
            true,
        )
        .unwrap();
        assert!(html.contains("<figure class=\"sorane-code-block\">"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(!html.contains("style="));
        assert!(html.contains("data-linenos=\"true\""));
        assert!(html.contains("class=\"sorane-code-line sorane-code-line-hl\" data-line=\"10\""));
        assert!(html.contains("class=\"sorane-code-line\" data-line=\"11\""));

        // Huge line range does not expand into a giant set or OOM.
        let huge = render_code_block("txt", "hl=\"1-1000000000\"", "only line 1\n", false).unwrap();
        assert!(huge.contains("sorane-code-line-hl"));
    }

    #[test]
    fn expanded_highlight_languages_emit_expected_tokens() {
        for (lang, sample, expected_span) in [
            (
                "markdown",
                "# 案内\n\n`code`\n",
                "<span class=\"hl-hdr\"># 案内</span>",
            ),
            (
                "dockerfile",
                "FROM rust:1.96\nRUN cargo build --release\n",
                "<span class=\"hl-kw\">FROM</span>",
            ),
            (
                "hcl",
                "resource \"aws_s3_bucket\" \"b\" { count = 1 }\n",
                "<span class=\"hl-kw\">resource</span>",
            ),
            (
                "graphql",
                "query Q($id: ID!) { user @skip(if: false) }\n",
                "<span class=\"hl-attr\">@skip</span>",
            ),
            (
                "protobuf",
                "message Item { string id = 1; }\n",
                "<span class=\"hl-ty\">string</span>",
            ),
            (
                "ruby",
                "def greet(name = :world)\n  puts name\nend\n",
                "<span class=\"hl-attr\">:world</span>",
            ),
            (
                "kotlin",
                "fun greet(val name: String) {}\n",
                "<span class=\"hl-kw\">fun</span>",
            ),
            (
                "swift",
                "protocol Runner { func run() }\n",
                "<span class=\"hl-kw\">protocol</span>",
            ),
            (
                "csharp",
                "namespace Demo { public record Item(int Id); }\n",
                "<span class=\"hl-kw\">record</span>",
            ),
        ] {
            let out = highlight_code(lang, sample)
                .unwrap_or_else(|| panic!("missing highlighter for {lang}"));
            assert!(out.contains(expected_span), "{lang}: {out}");
        }
    }

    #[test]
    fn lang_spec_tables_are_sorted_and_unique() {
        let tables: &[(&str, &[&str])] = &[
            ("RUST_KWS", super::RUST_KWS),
            ("RUST_TYS", super::RUST_TYS),
            ("JS_KWS", super::JS_KWS),
            ("TS_EXTRA_KWS", super::TS_EXTRA_KWS),
            ("JS_TS_TYS", super::JS_TS_TYS),
            ("PYTHON_KWS", super::PYTHON_KWS),
            ("PYTHON_TYS", super::PYTHON_TYS),
            ("GO_KWS", super::GO_KWS),
            ("GO_TYS", super::GO_TYS),
            ("CLIKE_KWS", super::CLIKE_KWS),
            ("CLIKE_TYS", super::CLIKE_TYS),
            ("SHELL_KWS", super::SHELL_KWS),
            ("JSON_KWS", super::JSON_KWS),
            ("SQL_KWS", super::SQL_KWS),
            ("HCL_KWS", super::HCL_KWS),
            ("HCL_TYS", super::HCL_TYS),
            ("GRAPHQL_KWS", super::GRAPHQL_KWS),
            ("GRAPHQL_TYS", super::GRAPHQL_TYS),
            ("PROTOBUF_KWS", super::PROTOBUF_KWS),
            ("PROTOBUF_TYS", super::PROTOBUF_TYS),
            ("RUBY_KWS", super::RUBY_KWS),
            ("DOCKERFILE_INSTRUCTIONS", super::DOCKERFILE_INSTRUCTIONS),
        ];
        for (name, slice) in tables {
            for win in slice.windows(2) {
                assert!(
                    win[0] < win[1],
                    "{name} is not strictly ASCII-sorted: {:?} >= {:?}",
                    win[0],
                    win[1]
                );
            }
        }
        for (name, slice) in [
            ("SQL_KWS", super::SQL_KWS),
            ("DOCKERFILE_INSTRUCTIONS", super::DOCKERFILE_INSTRUCTIONS),
        ] {
            for word in slice {
                assert!(
                    word.bytes().all(|b| !b.is_ascii_uppercase()),
                    "{name} entry {word:?} must be lowercase for case-insensitive binary search"
                );
            }
        }
    }

    #[test]
    fn sql_handles_doubled_quotes_and_quoted_identifiers() {
        let html = highlight_code(
            "sql",
            "SELECT 'O''Reilly', \"select\", \"my\"\"col\" FROM users;",
        )
        .unwrap();
        assert!(html.contains(r#"<span class="hl-kw">SELECT</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">FROM</span>"#));
        assert!(html.contains(r#"<span class="hl-str">&#39;O&#39;&#39;Reilly&#39;</span>"#));
        assert!(!html.contains(r#"<span class="hl-kw">select</span>"#));
        assert!(html.contains("&quot;select&quot;"));
        assert!(html.contains("&quot;my&quot;&quot;col&quot;"));
    }

    #[test]
    fn yaml_handles_block_scalars_doc_markers_quoted_keys_and_kebab_case() {
        let src = concat!(
            "---\n",
            "\"foo:bar\": 'it''s \\'\n",
            "mode: my-true-value\n",
            "cache: no-cache\n",
            "script: |-\n",
            "  echo true\n",
            "  nested: 42\n",
            "next: false\n",
            "- - item\n",
            "...\n",
        );
        let html = highlight_code("yaml", src).unwrap();
        assert!(html.contains(r#"<span class="hl-kw">---</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">...</span>"#));
        assert!(html.contains(r#"<span class="hl-attr">&quot;foo:bar&quot;</span>"#));
        assert!(html.contains(r#"<span class="hl-str">&#39;it&#39;&#39;s \&#39;</span>"#));
        assert!(html.contains("my-true-value"));
        assert!(html.contains("no-cache"));
        assert!(!html.contains(r#"<span class="hl-kw">true</span>"#));
        assert!(!html.contains(r#"<span class="hl-kw">no</span>"#));
        assert!(html.contains(r#"<span class="hl-str">echo true</span>"#));
        assert!(html.contains(r#"<span class="hl-str">nested: 42</span>"#));
        assert!(!html.contains(r#"<span class="hl-attr">nested</span>"#));
        assert!(html.contains(r#"<span class="hl-attr">next</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">false</span>"#));
    }

    #[test]
    fn toml_handles_multiline_strings_arrays_and_quoted_keys() {
        let src = concat!(
            "[package]\n",
            "\"a.b\" = -42\n",
            "raw = '''C:\\'''\n",
            "bio = \"\"\"\n",
            "line 1\n",
            "\"quoted\"\n",
            "\"\"\" # tail\n",
            "arr = [\n",
            "  [\"a#b\"],\n",
            "]\n",
            "ok = true\n",
        );
        let html = highlight_code("toml", src).unwrap();
        assert!(html.contains(r#"<span class="hl-tag">[package]</span>"#));
        assert!(html.contains(r#"<span class="hl-attr">&quot;a.b&quot;</span>"#));
        assert!(html.contains(r#"<span class="hl-num">-42</span>"#));
        assert!(html.contains(r#"<span class="hl-str">&#39;&#39;&#39;C:\&#39;&#39;&#39;</span>"#));
        assert!(html.contains(r#"<span class="hl-str">line 1</span>"#));
        assert!(html.contains(r#"<span class="hl-str">&quot;quoted&quot;</span>"#));
        assert!(html.contains(r#"<span class="hl-cm"># tail</span>"#));
        assert!(!html.contains(r#"<span class="hl-tag">[&quot;a#b&quot;]</span>"#));
        assert!(html.contains(r#"<span class="hl-str">&quot;a#b&quot;</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">true</span>"#));
    }

    #[test]
    fn markup_handles_cdata_invalid_tags_raw_quotes_and_unquoted_attrs() {
        let src = concat!(
            "<![CDATA[ 1 > 0 && <tag> ]]>",
            "1 </ 2 <? ?>",
            "<input title=\"C:\\\" data-x=val>",
        );
        let html = highlight_code("xml", src).unwrap();
        assert!(html.contains(
            r#"<span class="hl-str">&lt;![CDATA[ 1 &gt; 0 &amp;&amp; &lt;tag&gt; ]]&gt;</span>"#
        ));
        assert!(html.contains("1 &lt;/ 2 &lt;? ?&gt;"));
        assert!(html.contains(r#"<span class="hl-tag">input</span>"#));
        assert!(html.contains(r#"<span class="hl-attr">title</span>"#));
        assert!(html.contains(r#"<span class="hl-str">&quot;C:\&quot;</span>"#));
        assert!(html.contains(r#"<span class="hl-attr">data-x</span>"#));
        assert!(!html.contains(r#"<span class="hl-attr">val</span>"#));
        assert!(html.contains(r#"<span class="hl-str">val</span>"#));
    }

    #[test]
    fn dockerfile_tracks_instruction_position_and_hash_in_env() {
        let src = concat!(
            "FROM rust:1.96 AS builder\n",
            "ONBUILD COPY . .\n",
            "RUN echo FROM AS user && \\\n",
            "  echo add copy\n",
            "HEALTHCHECK --interval=30s CMD true || NONE\n",
            "ENV COLOR=#ff0000\n",
        );
        let html = highlight_code("dockerfile", src).unwrap();
        assert!(html.contains(r#"<span class="hl-kw">FROM</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">AS</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">ONBUILD</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">COPY</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">RUN</span> echo FROM AS user"#));
        assert!(html.contains("  echo add copy\n"));
        assert!(html.contains(r#"<span class="hl-kw">HEALTHCHECK</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">CMD</span>"#));
        assert!(html.contains(r#"<span class="hl-kw">ENV</span>"#));
        assert!(!html.contains(r#"<span class="hl-cm">#ff0000"#));
    }

    #[test]
    fn rust_lifetimes_char_escapes_and_attributes_with_brackets() {
        let src = "#[attr(']')]\nfn f<'static>(s: &'static str) -> char { '\\u{1F_600}' }\n";
        let html = highlight_code("rust", src).unwrap();
        assert!(html.contains(r#"<span class="hl-attr">#[attr(&#39;]&#39;)]</span>"#));
        assert!(html.contains(r#"<span class="hl-attr">&#39;static</span>"#));
        assert!(!html.contains(r#"<span class="hl-kw">static</span>"#));
        assert!(html.contains(r#"<span class="hl-str">&#39;\u{1F_600}&#39;</span>"#));
    }

    #[test]
    fn ruby_namespace_and_css_id_selector() {
        let rb = highlight_code("ruby", "Foo::Bar::Baz.call(:sym)\n").unwrap();
        assert!(rb.contains(r#"<span class="hl-ty">Foo</span>::<span class="hl-ty">Bar</span>::<span class="hl-ty">Baz</span>"#));
        assert!(!rb.contains(":Bar"));
        assert!(rb.contains(r#"<span class="hl-attr">:sym</span>"#));

        let css = highlight_code("css", "#abc-header { color: #1a2b3c; }").unwrap();
        assert!(css.contains("#abc-header"));
        assert!(!css.contains(r#"<span class="hl-num">#abc</span>"#));
        assert!(css.contains(r#"<span class="hl-num">#1a2b3c</span>"#));
    }

    #[test]
    fn utf8_backslash_and_split_info_tokens_do_not_panic() {
        let rs = highlight_code("rust", "\"\\あ\"\n'\\あ'\n\"\\").unwrap();
        assert!(rs.contains("&quot;\\あ&quot;"));
        assert!(rs.contains("\\"));

        let block =
            render_code_block("rust", "title=\"abc\\あ\" linenos", "let x = 1;\n", false).unwrap();
        assert!(block.contains("abc\\あ"));

        let huge_lang = "rust".repeat(16);
        assert!(highlight_code(&huge_lang, "let x = 1;").is_none());
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Zero-dependency, opt-in syntax highlighter emitting semantic `<span class="hl-*">` tokens.

use std::fmt::Write as _;

const MAX_HIGHLIGHT_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy)]
enum Lang {
    Rust,
    JsTs { typescript: bool },
    Python,
    Go,
    CLike,
    Shell,
    Json { comments: bool },
    Yaml,
    Toml,
    Css { line_comments: bool },
    Markup,
    Sql,
    Diff,
}

impl Lang {
    fn from_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        Some(match lower.as_str() {
            "rust" | "rs" => Self::Rust,
            "javascript" | "js" | "mjs" | "cjs" | "jsx" => Self::JsTs { typescript: false },
            "typescript" | "ts" | "mts" | "cts" | "tsx" => Self::JsTs { typescript: true },
            "python" | "py" => Self::Python,
            "go" | "golang" => Self::Go,
            "c" | "h" | "cpp" | "c++" | "cc" | "cxx" | "hpp" | "java" => Self::CLike,
            "sh" | "bash" | "zsh" | "shell" => Self::Shell,
            "json" => Self::Json { comments: false },
            "jsonc" => Self::Json { comments: true },
            "yaml" | "yml" => Self::Yaml,
            "toml" => Self::Toml,
            "css" => Self::Css {
                line_comments: false,
            },
            "scss" => Self::Css {
                line_comments: true,
            },
            "html" | "xml" | "svg" => Self::Markup,
            "sql" => Self::Sql,
            "diff" | "patch" => Self::Diff,
            _ => return None,
        })
    }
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
        Lang::Rust => highlight_rust(source, &mut out),
        Lang::JsTs { typescript } => highlight_js(source, typescript, &mut out),
        Lang::Python => highlight_python(source, &mut out),
        Lang::Go => highlight_go(source, &mut out),
        Lang::CLike => highlight_clike(source, &mut out),
        Lang::Shell => highlight_shell(source, &mut out),
        Lang::Json { comments } => highlight_json(source, comments, &mut out),
        Lang::Yaml => highlight_yaml(source, &mut out),
        Lang::Toml => highlight_toml(source, &mut out),
        Lang::Css { line_comments } => highlight_css(source, line_comments, &mut out),
        Lang::Markup => highlight_markup(source, &mut out),
        Lang::Sql => highlight_sql(source, &mut out),
        Lang::Diff => highlight_diff(source, &mut out),
    }
    Some(out)
}

fn push_escaped(out: &mut String, text: &str) {
    let mut last = 0;
    for (idx, ch) in text.char_indices() {
        let replacement = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&#39;",
            _ => continue,
        };
        out.push_str(&text[last..idx]);
        out.push_str(replacement);
        last = idx + ch.len_utf8();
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

fn scan_non_ascii(src: &str, start: usize) -> usize {
    let bytes = src.as_bytes();
    let mut i = start;
    while i < bytes.len() && bytes[i] >= 0x80 {
        i += 1;
    }
    i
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

fn scan_quoted(bytes: &[u8], start: usize, quote: u8) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\\' {
            i = (i + 2).min(bytes.len());
        } else if b == quote {
            return i + 1;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

fn scan_raw_backtick(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'`' {
            return i + 1;
        }
        i += 1;
    }
    bytes.len()
}

fn scan_triple_quoted(bytes: &[u8], start: usize, delim: &[u8; 3]) -> usize {
    let mut i = start + 3;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i = (i + 2).min(bytes.len());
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
        let mut i = after + 2;
        if i > bytes.len() {
            return None;
        }
        if first == b'\\'
            && bytes.get(after + 1) == Some(&b'u')
            && bytes.get(after + 2) == Some(&b'{')
        {
            i = after + 3;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() && i - after < 16 {
                i += 1;
            }
            if bytes.get(i) == Some(&b'}') {
                i += 1;
            } else {
                return None;
            }
        } else if bytes.get(after + 1) == Some(&b'x') {
            i = after + 4;
        }
        return (bytes.get(i) == Some(&b'\'')).then_some(i + 1);
    }
    if matches!(first, b'\n' | b'\r' | b'\'') {
        return None;
    }
    let ch = src[after..].chars().next()?;
    let end = after + ch.len_utf8();
    (bytes.get(end) == Some(&b'\'')).then_some(end + 1)
}

fn highlight_rust(src: &str, out: &mut String) {
    const KWS: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "static", "struct", "super", "trait", "true",
        "type", "unsafe", "use", "where", "while",
    ];
    const TYS: &[&str] = &[
        "Self", "bool", "char", "f32", "f64", "i8", "i16", "i32", "i64", "i128", "isize", "str",
        "u8", "u16", "u32", "u64", "u128", "usize", "String", "Vec", "Option", "Result", "Box",
        "Arc", "Rc",
    ];

    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"//") {
            let end = scan_line_end(bytes, i + 2);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"/*") {
            let end = scan_block_comment(bytes, i, true);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if (bytes[i..].starts_with(b"#[") || bytes[i..].starts_with(b"#!["))
            && is_line_start(bytes, i)
        {
            let end = scan_bracket_group(bytes, i);
            push_span(out, "hl-attr", &src[i..end]);
            i = end;
        } else if let Some(end) = scan_rust_raw_string(bytes, i) {
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if (bytes[i..].starts_with(b"b\"") || bytes[i..].starts_with(b"c\""))
            && (i == 0 || !is_ident_cont(bytes[i - 1]))
        {
            let end = scan_quoted(bytes, i + 1, b'"');
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b == b'"' {
            let end = scan_quoted(bytes, i, b'"');
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"b'")
            && (i == 0 || !is_ident_cont(bytes[i - 1]))
            && let Some(end) = scan_rust_char_literal(src, i + 1)
        {
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b == b'\'' {
            if let Some(end) = scan_rust_char_literal(src, i) {
                push_span(out, "hl-str", &src[i..end]);
                i = end;
            } else {
                out.push_str("&#39;");
                i += 1;
            }
        } else if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"r#")
            && bytes.get(i + 2).copied().is_some_and(is_ident_start)
        {
            let end = scan_ident(bytes, i + 2);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &src[i..end];
            if KWS.contains(&word) {
                push_span(out, "hl-kw", word);
            } else if TYS.contains(&word) || word.starts_with(|c: char| c.is_ascii_uppercase()) {
                push_span(out, "hl-ty", word);
            } else if matches!(next_non_ws(bytes, end), Some(b'(' | b'!')) {
                push_span(out, "hl-fn", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn scan_bracket_group(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    let mut depth = 0usize;
    let mut started = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            i = scan_quoted(bytes, i, b'"');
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

fn highlight_js(src: &str, typescript: bool, out: &mut String) {
    const KWS: &[&str] = &[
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
    const TS_KWS: &[&str] = &[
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
    const TYS: &[&str] = &[
        "Array", "Boolean", "Date", "Error", "Function", "Map", "Math", "Number", "Object",
        "Promise", "RegExp", "Set", "String", "Symbol", "any", "bigint", "boolean", "never",
        "number", "object", "string", "unknown",
    ];

    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"//") {
            let end = scan_line_end(bytes, i + 2);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"/*") {
            let end = scan_block_comment(bytes, i, false);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if matches!(b, b'"' | b'\'') {
            let end = scan_quoted(bytes, i, b);
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b == b'`' {
            let end = scan_quoted(bytes, i, b'`');
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &src[i..end];
            if KWS.contains(&word) || (typescript && TS_KWS.contains(&word)) {
                push_span(out, "hl-kw", word);
            } else if TYS.contains(&word) || word.starts_with(|c: char| c.is_ascii_uppercase()) {
                push_span(out, "hl-ty", word);
            } else if next_non_ws(bytes, end) == Some(b'(') {
                push_span(out, "hl-fn", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn highlight_python(src: &str, out: &mut String) {
    const KWS: &[&str] = &[
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
        "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global",
        "if", "import", "in", "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise",
        "return", "try", "while", "with", "yield",
    ];
    const TYS: &[&str] = &[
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
        "Exception",
        "Any",
        "Optional",
        "Self",
    ];

    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if b == b'#' {
            let end = scan_line_end(bytes, i + 1);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if b == b'@' && is_line_start(bytes, i) {
            let end = bytes
                .get(i + 1)
                .copied()
                .filter(|&c| is_ident_start(c))
                .map_or(i + 1, |_| scan_ident(bytes, i + 1));
            push_span(out, "hl-attr", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"\"\"\"") {
            let end = scan_triple_quoted(bytes, i, b"\"\"\"");
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"'''") {
            let end = scan_triple_quoted(bytes, i, b"'''");
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if matches!(b, b'"' | b'\'') {
            let end = scan_quoted(bytes, i, b);
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &src[i..end];
            if KWS.contains(&word) {
                push_span(out, "hl-kw", word);
            } else if TYS.contains(&word) || word.starts_with(|c: char| c.is_ascii_uppercase()) {
                push_span(out, "hl-ty", word);
            } else if next_non_ws(bytes, end) == Some(b'(') {
                push_span(out, "hl-fn", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn highlight_go(src: &str, out: &mut String) {
    const KWS: &[&str] = &[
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
    const TYS: &[&str] = &[
        "any",
        "bool",
        "byte",
        "comparable",
        "complex64",
        "complex128",
        "error",
        "float32",
        "float64",
        "int",
        "int8",
        "int16",
        "int32",
        "int64",
        "rune",
        "string",
        "uint",
        "uint8",
        "uint16",
        "uint32",
        "uint64",
        "uintptr",
    ];

    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"//") {
            let end = scan_line_end(bytes, i + 2);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"/*") {
            let end = scan_block_comment(bytes, i, false);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if b == b'`' {
            let end = scan_raw_backtick(bytes, i);
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if matches!(b, b'"' | b'\'') {
            let end = scan_quoted(bytes, i, b);
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &src[i..end];
            if KWS.contains(&word) {
                push_span(out, "hl-kw", word);
            } else if TYS.contains(&word) || word.starts_with(|c: char| c.is_ascii_uppercase()) {
                push_span(out, "hl-ty", word);
            } else if next_non_ws(bytes, end) == Some(b'(') {
                push_span(out, "hl-fn", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn highlight_clike(src: &str, out: &mut String) {
    const KWS: &[&str] = &[
        "abstract",
        "auto",
        "break",
        "case",
        "catch",
        "class",
        "const",
        "constexpr",
        "continue",
        "default",
        "delete",
        "do",
        "else",
        "enum",
        "explicit",
        "extends",
        "false",
        "final",
        "finally",
        "for",
        "friend",
        "goto",
        "if",
        "implements",
        "import",
        "inline",
        "instanceof",
        "interface",
        "namespace",
        "new",
        "noexcept",
        "null",
        "nullptr",
        "operator",
        "override",
        "package",
        "private",
        "protected",
        "public",
        "return",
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
        "typedef",
        "typename",
        "union",
        "using",
        "virtual",
        "volatile",
        "while",
    ];
    const TYS: &[&str] = &[
        "bool", "boolean", "byte", "char", "double", "float", "int", "int8_t", "int16_t",
        "int32_t", "int64_t", "long", "short", "signed", "size_t", "uint8_t", "uint16_t",
        "uint32_t", "uint64_t", "unsigned", "void", "String",
    ];

    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"//") {
            let end = scan_line_end(bytes, i + 2);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"/*") {
            let end = scan_block_comment(bytes, i, false);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if b == b'#' && is_line_start(bytes, i) {
            let end = bytes
                .get(i + 1)
                .copied()
                .filter(|&c| is_ident_start(c))
                .map_or(i + 1, |_| scan_ident(bytes, i + 1));
            push_span(out, "hl-kw", &src[i..end]);
            i = end;
        } else if matches!(b, b'"' | b'\'') {
            let end = scan_quoted(bytes, i, b);
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &src[i..end];
            if KWS.contains(&word) {
                push_span(out, "hl-kw", word);
            } else if TYS.contains(&word) || word.starts_with(|c: char| c.is_ascii_uppercase()) {
                push_span(out, "hl-ty", word);
            } else if next_non_ws(bytes, end) == Some(b'(') {
                push_span(out, "hl-fn", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn highlight_shell(src: &str, out: &mut String) {
    const KWS: &[&str] = &[
        "case", "do", "done", "elif", "else", "esac", "export", "false", "fi", "for", "function",
        "if", "in", "local", "readonly", "return", "set", "then", "true", "unset", "until",
        "while",
    ];

    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if b == b'#' && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b'\n' | b';')) {
            let end = scan_line_end(bytes, i + 1);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if b == b'"' {
            let end = scan_quoted(bytes, i, b'"');
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b == b'\'' {
            let mut end = i + 1;
            while end < bytes.len() && bytes[end] != b'\'' {
                end += 1;
            }
            if end < bytes.len() {
                end += 1;
            }
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b == b'$' {
            let end = if bytes.get(i + 1) == Some(&b'{') {
                let mut j = i + 2;
                while j < bytes.len() && bytes[j] != b'}' && bytes[j] != b'\n' {
                    j += 1;
                }
                if bytes.get(j) == Some(&b'}') {
                    j + 1
                } else {
                    i + 1
                }
            } else if bytes.get(i + 1).copied().is_some_and(is_ident_start) {
                scan_ident(bytes, i + 1)
            } else {
                i + 1
            };
            push_span(out, "hl-attr", &src[i..end]);
            i = end;
        } else if b.is_ascii_digit() && (i == 0 || !is_ident_cont(bytes[i - 1])) {
            let end = scan_number(bytes, i);
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &src[i..end];
            if KWS.contains(&word) {
                push_span(out, "hl-kw", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn highlight_json(src: &str, comments: bool, out: &mut String) {
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if comments && bytes[i..].starts_with(b"//") {
            let end = scan_line_end(bytes, i + 2);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if comments && bytes[i..].starts_with(b"/*") {
            let end = scan_block_comment(bytes, i, false);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if b == b'"' {
            let end = scan_quoted(bytes, i, b'"');
            let mut look = end;
            while look < bytes.len() && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            let class = if bytes.get(look) == Some(&b':') {
                "hl-attr"
            } else {
                "hl-str"
            };
            push_span(out, class, &src[i..end]);
            i = end;
        } else if b == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
            || b.is_ascii_digit()
        {
            let num_start = if b == b'-' { i + 1 } else { i };
            let end = scan_number(bytes, num_start);
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &src[i..end];
            if matches!(word, "true" | "false" | "null") {
                push_span(out, "hl-kw", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn highlight_yaml(src: &str, out: &mut String) {
    let mut rest = src;
    while !rest.is_empty() {
        let (line, nl, next_rest) = match rest.find('\n') {
            Some(pos) => (&rest[..pos], "\n", &rest[pos + 1..]),
            None => (rest, "", ""),
        };
        highlight_yaml_line(line, out);
        out.push_str(nl);
        rest = next_rest;
    }
}

fn highlight_yaml_line(line: &str, out: &mut String) {
    let bytes = line.as_bytes();
    let trimmed_start = bytes
        .iter()
        .position(|&b| !matches!(b, b' ' | b'\t'))
        .unwrap_or(bytes.len());
    push_escaped(out, &line[..trimmed_start]);
    let mut i = trimmed_start;
    if bytes.get(i) == Some(&b'#') {
        push_span(out, "hl-cm", &line[i..]);
        return;
    }
    if bytes[i..].starts_with(b"- ") || bytes[i..] == *b"-" {
        push_escaped(out, "-");
        i += 1;
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    if i < bytes.len() && !matches!(bytes[i], b'"' | b'\'' | b'#') {
        let rest_bytes = &bytes[i..];
        for (rel, &b) in rest_bytes.iter().enumerate() {
            if b == b':' && matches!(rest_bytes.get(rel + 1), None | Some(b' ' | b'\t')) {
                let key = line[i..i + rel].trim_end();
                if !key.is_empty() && !key.contains('#') {
                    push_span(out, "hl-attr", key);
                    push_escaped(out, &line[i + key.len()..i + rel + 1]);
                    i += rel + 1;
                }
                break;
            }
        }
    }
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(line, i);
            push_escaped(out, &line[i..end]);
            i = end;
        } else if b == b'#' && (i == 0 || matches!(bytes[i - 1], b' ' | b'\t')) {
            push_span(out, "hl-cm", &line[i..]);
            return;
        } else if matches!(b, b'"' | b'\'') {
            let end = scan_quoted(bytes, i, b);
            push_span(out, "hl-str", &line[i..end]);
            i = end;
        } else if (b == b'-' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
            || b.is_ascii_digit())
            && (i == 0 || !is_ident_cont(bytes[i - 1]))
        {
            let num_start = if b == b'-' { i + 1 } else { i };
            let end = scan_number(bytes, num_start);
            if end == bytes.len() || matches!(bytes[end], b' ' | b'\t' | b',' | b']' | b'}') {
                push_span(out, "hl-num", &line[i..end]);
            } else {
                push_escaped(out, &line[i..end]);
            }
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &line[i..end];
            if matches!(word, "true" | "false" | "null" | "yes" | "no") {
                push_span(out, "hl-kw", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &line[i..next]);
            i = next;
        }
    }
}

fn highlight_toml(src: &str, out: &mut String) {
    let mut rest = src;
    while !rest.is_empty() {
        let (line, nl, next_rest) = match rest.find('\n') {
            Some(pos) => (&rest[..pos], "\n", &rest[pos + 1..]),
            None => (rest, "", ""),
        };
        highlight_toml_line(line, out);
        out.push_str(nl);
        rest = next_rest;
    }
}

fn highlight_toml_line(line: &str, out: &mut String) {
    let bytes = line.as_bytes();
    let trimmed_start = bytes
        .iter()
        .position(|&b| !matches!(b, b' ' | b'\t'))
        .unwrap_or(bytes.len());
    push_escaped(out, &line[..trimmed_start]);
    let mut i = trimmed_start;
    if bytes.get(i) == Some(&b'[') {
        let mut close = i + 1;
        while close < bytes.len() && bytes[close] != b'#' {
            close += 1;
        }
        push_span(out, "hl-tag", line[i..close].trim_end());
        let after = i + line[i..close].trim_end().len();
        push_escaped(out, &line[after..close]);
        if close < bytes.len() {
            push_span(out, "hl-cm", &line[close..]);
        }
        return;
    }
    if let Some(eq_rel) = bytes[i..].iter().position(|&b| b == b'=') {
        let before_eq = &line[i..i + eq_rel];
        if !before_eq.contains(['#', '"', '\'']) {
            let key = before_eq.trim_end();
            if !key.is_empty() {
                push_span(out, "hl-attr", key);
                push_escaped(out, &line[i + key.len()..=i + eq_rel]);
                i += eq_rel + 1;
            }
        }
    }
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(line, i);
            push_escaped(out, &line[i..end]);
            i = end;
        } else if b == b'#' {
            push_span(out, "hl-cm", &line[i..]);
            return;
        } else if matches!(b, b'"' | b'\'') {
            let end = scan_quoted(bytes, i, b);
            push_span(out, "hl-str", &line[i..end]);
            i = end;
        } else if b.is_ascii_digit() && (i == 0 || !is_ident_cont(bytes[i - 1])) {
            let end = scan_number(bytes, i);
            push_span(out, "hl-num", &line[i..end]);
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &line[i..end];
            if matches!(word, "true" | "false") {
                push_span(out, "hl-kw", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &line[i..next]);
            i = next;
        }
    }
}

fn highlight_css(src: &str, line_comments: bool, out: &mut String) {
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if line_comments && bytes[i..].starts_with(b"//") {
            let end = scan_line_end(bytes, i + 2);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"/*") {
            let end = scan_block_comment(bytes, i, false);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if matches!(b, b'"' | b'\'') {
            let end = scan_quoted(bytes, i, b);
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b == b'@' && bytes.get(i + 1).copied().is_some_and(is_ident_start) {
            let mut end = i + 2;
            while end < bytes.len() && (is_ident_cont(bytes[end]) || bytes[end] == b'-') {
                end += 1;
            }
            push_span(out, "hl-kw", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"--")
            && bytes.get(i + 2).copied().is_some_and(is_ident_start)
        {
            let mut end = i + 3;
            while end < bytes.len() && (is_ident_cont(bytes[end]) || bytes[end] == b'-') {
                end += 1;
            }
            push_span(out, "hl-attr", &src[i..end]);
            i = end;
        } else if b == b'#' && bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit) {
            let mut end = i + 2;
            while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
                end += 1;
            }
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn highlight_markup(src: &str, out: &mut String) {
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"<!--") {
            let mut end = i + 4;
            while end < bytes.len() && !bytes[end..].starts_with(b"-->") {
                end += 1;
            }
            end = (end + 3).min(bytes.len());
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"<!") {
            let mut end = i + 2;
            while end < bytes.len() && bytes[end] != b'>' {
                end += 1;
            }
            if end < bytes.len() {
                end += 1;
            }
            push_span(out, "hl-kw", &src[i..end]);
            i = end;
        } else if b == b'<'
            && bytes
                .get(i + 1)
                .is_some_and(|&c| c.is_ascii_alphabetic() || matches!(c, b'/' | b'?'))
        {
            let prefix_end = if matches!(bytes.get(i + 1), Some(b'/' | b'?')) {
                i + 2
            } else {
                i + 1
            };
            push_escaped(out, &src[i..prefix_end]);
            i = prefix_end;
            let mut name_end = i;
            while name_end < bytes.len()
                && (is_ident_cont(bytes[name_end]) || matches!(bytes[name_end], b'-' | b':'))
            {
                name_end += 1;
            }
            push_span(out, "hl-tag", &src[i..name_end]);
            i = name_end;
            while i < bytes.len() {
                let tb = bytes[i];
                if tb >= 0x80 {
                    let end = scan_non_ascii(src, i);
                    push_escaped(out, &src[i..end]);
                    i = end;
                } else if tb == b'>' {
                    push_escaped(out, ">");
                    i += 1;
                    break;
                } else if matches!(tb, b'"' | b'\'') {
                    let end = scan_quoted(bytes, i, tb);
                    push_span(out, "hl-str", &src[i..end]);
                    i = end;
                } else if is_ident_start(tb) {
                    let mut end = i + 1;
                    while end < bytes.len()
                        && (is_ident_cont(bytes[end]) || matches!(bytes[end], b'-' | b':'))
                    {
                        end += 1;
                    }
                    push_span(out, "hl-attr", &src[i..end]);
                    i = end;
                } else {
                    let next = i + 1;
                    push_escaped(out, &src[i..next]);
                    i = next;
                }
            }
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn highlight_sql(src: &str, out: &mut String) {
    const KWS: &[&str] = &[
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

    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b >= 0x80 {
            let end = scan_non_ascii(src, i);
            push_escaped(out, &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"--") {
            let end = scan_line_end(bytes, i + 2);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if bytes[i..].starts_with(b"/*") {
            let end = scan_block_comment(bytes, i, false);
            push_span(out, "hl-cm", &src[i..end]);
            i = end;
        } else if b == b'\'' {
            let end = scan_quoted(bytes, i, b'\'');
            push_span(out, "hl-str", &src[i..end]);
            i = end;
        } else if b.is_ascii_digit() {
            let end = scan_number(bytes, i);
            push_span(out, "hl-num", &src[i..end]);
            i = end;
        } else if is_ident_start(b) {
            let end = scan_ident(bytes, i);
            let word = &src[i..end];
            if KWS.contains(&word.to_ascii_lowercase().as_str()) {
                push_span(out, "hl-kw", word);
            } else {
                push_escaped(out, word);
            }
            i = end;
        } else {
            let next = i + 1;
            push_escaped(out, &src[i..next]);
            i = next;
        }
    }
}

fn highlight_diff(src: &str, out: &mut String) {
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
        rest = next_rest;
    }
}

#[cfg(test)]
mod tests {
    use super::highlight_code;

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
}

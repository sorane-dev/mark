// SPDX-License-Identifier: MIT OR Apache-2.0

use super::scan::*;

#[derive(Clone, Copy)]
pub(super) enum HashComment {
    None,
    Anywhere,
    Boundary,
}

#[derive(Clone, Copy)]
pub(super) enum BlockComment {
    None,
    Flat,
    Nested,
}

#[derive(Clone, Copy)]
pub(super) enum TripleQuote {
    None,
    DoubleOnly,
    DoubleAndSingle,
}

#[derive(Clone, Copy)]
pub(super) enum DoubleQuote {
    EscapedString,
    JsonKeyOrString,
    DoubledIdent,
}

#[derive(Clone, Copy)]
pub(super) enum SingleQuote {
    None,
    EscapedString,
    RawString,
    DoubledString,
    RustCharOrLifetime,
}

#[derive(Clone, Copy)]
pub(super) enum Backtick {
    None,
    Escaped,
    Raw,
}

#[derive(Clone, Copy)]
pub(super) enum FnCallMode {
    None,
    Paren,
    ParenOrBang,
}

#[derive(Clone, Copy)]
pub(super) enum AtSigil {
    None,
    LineStartAttr,
    InlineAttr,
}

#[derive(Clone, Copy)]
pub(super) enum DollarSigil {
    None,
    ShellVarAttr,
    IdentFn,
}

pub(super) struct LangSpec {
    pub(super) keywords: &'static [&'static str],
    pub(super) extra_keywords: &'static [&'static str],
    pub(super) keywords_case_insensitive: bool,
    pub(super) types: &'static [&'static str],
    pub(super) pascal_case_types: bool,
    pub(super) fn_call: FnCallMode,
    pub(super) slash_line_comment: bool,
    pub(super) hash_comment: HashComment,
    pub(super) dash_line_comment: bool,
    pub(super) block_comment: BlockComment,
    pub(super) leading_minus_number: bool,
    pub(super) triple_quote: TripleQuote,
    pub(super) double_quote: DoubleQuote,
    pub(super) single_quote: SingleQuote,
    pub(super) backtick: Backtick,
    pub(super) rust_literals: bool,
    pub(super) c_preprocessor: bool,
    pub(super) at_sigil: AtSigil,
    pub(super) dollar_sigil: DollarSigil,
    pub(super) ruby_symbol: bool,
}

impl LangSpec {
    pub(super) const fn base(
        keywords: &'static [&'static str],
        types: &'static [&'static str],
    ) -> Self {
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

pub(super) fn highlight_with_spec(src: &str, spec: &LangSpec, out: &mut String) {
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

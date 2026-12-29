// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;
use serde_json::{Value, json};
use sorane_mark::{RenderOptions, analyze};

use super::{
    helpers::{front_matter_end, parse_code_fence_opener},
    navigation::{
        cached_doc_for, in_ranges, inline_code_ranges, is_omitted_directive, resolve_active_edition,
    },
    utf16::Utf16Index,
    workspace::{WorkspaceDoc, WorkspaceIndex},
};

const TOKEN_TYPES: &[&str] = &[
    "keyword",
    "variable",
    "property",
    "string",
    "type",
    "namespace",
    "comment",
    "decorator",
    "macro",
];

const TOKEN_MODIFIERS: &[&str] = &["declaration", "readonly", "deprecated", "documentation"];

const TY_KEYWORD: u32 = 0;
const TY_VARIABLE: u32 = 1;
const TY_PROPERTY: u32 = 2;
const TY_STRING: u32 = 3;
const TY_TYPE: u32 = 4;
const TY_NAMESPACE: u32 = 5;
const TY_COMMENT: u32 = 6;
const TY_DECORATOR: u32 = 7;
const TY_MACRO: u32 = 8;

const MOD_DECLARATION: u32 = 1 << 0;
const MOD_DEPRECATED: u32 = 1 << 2;

static ATTR_PAIR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"([A-Za-z_][A-Za-z0-9_-]*)=("[^"]*"|'[^']*'|[^\s\}]+)"#).expect("attr pair")
});
static INCLUDE_MACRO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{\s*include:[^}\r\n]+\}\}").expect("include macro"));
static VAR_MACRO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{\s*[A-Za-z_][A-Za-z0-9_.-]*\s*\}\}").expect("var macro"));
static CITATION_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[@[A-Za-z0-9_.:-]+[^\]]*\]").expect("citation token"));
static CROSSREF_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"@(?:policy|fig|tbl|eq|sec|lst|algo|def|ex):[A-Za-z0-9_.:-]+")
        .expect("crossref token")
});
static ENTITY_OR_WIKI_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\[[^\]\r\n]+\]\]").expect("entity/wiki token"));
static RUBY_BRACE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{[^{}|\r\n]+\|[^{}|\r\n]+\}").expect("ruby brace"));
static EMPHASIS_DOTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"《《[^》\r\n]+》》").expect("emphasis dots"));
static JP_SPAN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[[^\[\]\r\n]+\]\{\.(?:tcy|warichu|emphasis|em|sidenote|index)(?:\s+[^}\r\n]*)?\}")
        .expect("jp span")
});
static NAMED_FOOTNOTE_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[\^[A-Za-z0-9_-]+:[A-Za-z0-9_.-]+\]").expect("named footnote token")
});
static CRITIC_SPAN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\{\+\+[^\r\n]*?\+\+\}|\{--[^\r\n]*?--\}|\{~~[^\r\n]*?~~\}|\{>>[^\r\n]*?<<\}|\{==[^\r\n]*?==\}")
        .expect("critic span")
});
static EXPLICIT_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{#[A-Za-z0-9_.:-]+\}").expect("explicit id"));

#[derive(Clone, Copy)]
struct RawToken {
    line: u32,
    start: u32,
    length: u32,
    token_type: u32,
    modifiers: u32,
}

pub(crate) fn legend() -> Value {
    json!({
        "tokenTypes": TOKEN_TYPES,
        "tokenModifiers": TOKEN_MODIFIERS
    })
}

pub(crate) fn semantic_tokens_full(
    open_docs: &HashMap<String, String>,
    workspace: &WorkspaceIndex,
    uri: &str,
    render_options: &RenderOptions,
) -> Value {
    let Some(text) = open_docs.get(uri) else {
        return json!({ "data": [] });
    };
    let cached = cached_doc_for(workspace, uri, text);
    let index = cached.map_or_else(|| Utf16Index::new(text), WorkspaceDoc::utf16_index);
    let owned_analysis;
    let analysis = match cached {
        Some(doc) => doc.analysis.as_ref(),
        None => {
            owned_analysis = analyze(text, render_options).ok();
            owned_analysis.as_ref()
        }
    };
    let edition = resolve_active_edition(analysis, render_options);
    let fm_end = front_matter_end(text).unwrap_or(0);

    let mut raw_tokens: Vec<RawToken> = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut container_stack: Vec<(usize, bool)> = Vec::new();
    let mut omitted_depth = 0usize;
    let mut offset = 0usize;

    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);

        if line_start < fm_end {
            continue;
        }

        let trimmed = line.trim_start();
        let lead = line.len() - trimmed.len();

        if let Some((fc, width)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
                if omitted_depth > 0 {
                    push_byte_token(
                        &mut raw_tokens,
                        &index,
                        line_start,
                        line_start + line.len(),
                        TY_COMMENT,
                        MOD_DEPRECATED,
                    );
                }
                continue;
            }
            if omitted_depth > 0 && !trimmed.is_empty() {
                push_byte_token(
                    &mut raw_tokens,
                    &index,
                    line_start + lead,
                    line_start + line.len(),
                    TY_COMMENT,
                    MOD_DEPRECATED,
                );
            }
            continue;
        }

        if let Some((fc, width, lang)) = parse_code_fence_opener(trimmed) {
            fence = Some((fc, width));
            if omitted_depth > 0 {
                push_byte_token(
                    &mut raw_tokens,
                    &index,
                    line_start + lead,
                    line_start + line.len(),
                    TY_COMMENT,
                    MOD_DEPRECATED,
                );
            } else {
                emit_fence_opener_tokens(
                    &mut raw_tokens,
                    &index,
                    line,
                    line_start,
                    lead + width,
                    lang,
                );
            }
            continue;
        }

        if trimmed.starts_with(":::") {
            let colon_count = trimmed.bytes().take_while(|&b| b == b':').count();
            let rest = trimmed[colon_count..].trim();
            if rest.is_empty() {
                let was_omitted = omitted_depth > 0;
                if let Some((_, is_om)) = container_stack.pop()
                    && is_om
                {
                    omitted_depth = omitted_depth.saturating_sub(1);
                }
                if was_omitted {
                    push_byte_token(
                        &mut raw_tokens,
                        &index,
                        line_start + lead,
                        line_start + line.len(),
                        TY_COMMENT,
                        MOD_DEPRECATED,
                    );
                } else {
                    push_byte_token(
                        &mut raw_tokens,
                        &index,
                        line_start + lead,
                        line_start + lead + colon_count,
                        TY_KEYWORD,
                        0,
                    );
                }
                continue;
            }
            let dir_name = rest
                .split(|c: char| c.is_whitespace() || c == '{' || c == '[')
                .next()
                .unwrap_or("");
            let is_single_line = matches!(
                dir_name.to_ascii_lowercase().as_str(),
                "toc"
                    | "bibliography"
                    | "pagebreak"
                    | "columnbreak"
                    | "include"
                    | "section"
                    | "index"
                    | "list-of-figures"
                    | "list-of-tables"
                    | "list-of-requirements"
                    | "list-of-issues"
            );
            let this_omitted =
                is_omitted_directive(rest, &edition.targets, edition.audience, render_options);
            if !is_single_line {
                container_stack.push((colon_count, this_omitted));
                if this_omitted {
                    omitted_depth += 1;
                }
            }
            if omitted_depth > 0 || this_omitted {
                push_byte_token(
                    &mut raw_tokens,
                    &index,
                    line_start + lead,
                    line_start + line.len(),
                    TY_COMMENT,
                    MOD_DEPRECATED,
                );
            } else {
                emit_directive_tokens(
                    &mut raw_tokens,
                    &index,
                    line,
                    line_start,
                    lead + colon_count,
                );
            }
            continue;
        }

        if omitted_depth > 0 {
            if !trimmed.is_empty() {
                push_byte_token(
                    &mut raw_tokens,
                    &index,
                    line_start + lead,
                    line_start + line.len(),
                    TY_COMMENT,
                    MOD_DEPRECATED,
                );
            }
            continue;
        }

        emit_inline_tokens(&mut raw_tokens, &index, line, line_start);
    }

    encode_tokens(raw_tokens)
}

fn emit_fence_opener_tokens(
    out: &mut Vec<RawToken>,
    index: &Utf16Index<'_>,
    line: &str,
    line_start: usize,
    after_marker: usize,
    lang: &str,
) {
    let tail = &line[after_marker..];
    let ws = tail.len() - tail.trim_start().len();
    let lang_start = after_marker + ws;
    if !lang.is_empty() && line[lang_start..].starts_with(lang) {
        push_byte_token(
            out,
            index,
            line_start + lang_start,
            line_start + lang_start + lang.len(),
            TY_KEYWORD,
            0,
        );
    }
    let attr_base = lang_start + lang.len();
    if attr_base < line.len() {
        let rest = &line[attr_base..];
        for caps in ATTR_PAIR.captures_iter(rest) {
            if let Some(k) = caps.get(1) {
                push_byte_token(
                    out,
                    index,
                    line_start + attr_base + k.start(),
                    line_start + attr_base + k.end(),
                    TY_PROPERTY,
                    0,
                );
            }
            if let Some(v) = caps.get(2) {
                push_byte_token(
                    out,
                    index,
                    line_start + attr_base + v.start(),
                    line_start + attr_base + v.end(),
                    TY_STRING,
                    0,
                );
            }
        }
    }
}

fn emit_directive_tokens(
    out: &mut Vec<RawToken>,
    index: &Utf16Index<'_>,
    line: &str,
    line_start: usize,
    after_colons: usize,
) {
    let start_colons = line[..after_colons]
        .rfind(|c: char| c != ':')
        .map_or(0, |p| p + 1);
    let tail = &line[after_colons..];
    let ws = tail.len() - tail.trim_start().len();
    let name_start = after_colons + ws;
    let name_len = line[name_start..]
        .find(|c: char| c.is_whitespace() || c == '{' || c == '[')
        .unwrap_or(line.len() - name_start);
    push_byte_token(
        out,
        index,
        line_start + start_colons,
        line_start + name_start + name_len,
        TY_KEYWORD,
        0,
    );
    let rest_base = name_start + name_len;
    if rest_base < line.len() {
        let rest = &line[rest_base..];
        for caps in ATTR_PAIR.captures_iter(rest) {
            if let Some(k) = caps.get(1) {
                push_byte_token(
                    out,
                    index,
                    line_start + rest_base + k.start(),
                    line_start + rest_base + k.end(),
                    TY_PROPERTY,
                    0,
                );
            }
            if let Some(v) = caps.get(2) {
                push_byte_token(
                    out,
                    index,
                    line_start + rest_base + v.start(),
                    line_start + rest_base + v.end(),
                    TY_STRING,
                    0,
                );
            }
        }
    }
}

fn emit_inline_tokens(
    out: &mut Vec<RawToken>,
    index: &Utf16Index<'_>,
    line: &str,
    line_start: usize,
) {
    let code_ranges = inline_code_ranges(line);
    let patterns: &[(&Regex, u32, u32)] = &[
        (&INCLUDE_MACRO, TY_MACRO, 0),
        (&VAR_MACRO, TY_VARIABLE, 0),
        (&CITATION_TOKEN, TY_NAMESPACE, 0),
        (&CROSSREF_TOKEN, TY_NAMESPACE, 0),
        (&ENTITY_OR_WIKI_TOKEN, TY_TYPE, 0),
        (&CRITIC_SPAN, TY_MACRO, 0),
        (&JP_SPAN, TY_DECORATOR, 0),
        (&NAMED_FOOTNOTE_TOKEN, TY_DECORATOR, 0),
        (&EMPHASIS_DOTS, TY_DECORATOR, 0),
        (&RUBY_BRACE, TY_DECORATOR, 0),
        (&EXPLICIT_ID, TY_PROPERTY, MOD_DECLARATION),
    ];
    for &(re, ty, mods) in patterns {
        for m in re.find_iter(line) {
            if in_ranges(&code_ranges, m.start()) {
                continue;
            }
            if m.start() > 0 && line.as_bytes()[m.start() - 1] == b'\\' {
                continue;
            }
            push_byte_token(
                out,
                index,
                line_start + m.start(),
                line_start + m.end(),
                ty,
                mods,
            );
        }
    }
}

fn push_byte_token(
    out: &mut Vec<RawToken>,
    index: &Utf16Index<'_>,
    start_byte: usize,
    end_byte: usize,
    token_type: u32,
    modifiers: u32,
) {
    if end_byte <= start_byte {
        return;
    }
    let start_pos = index.byte_to_position(start_byte);
    let end_pos = index.byte_to_position(end_byte);
    if start_pos.line != end_pos.line || end_pos.character <= start_pos.character {
        return;
    }
    out.push(RawToken {
        line: start_pos.line,
        start: start_pos.character,
        length: end_pos.character - start_pos.character,
        token_type,
        modifiers,
    });
}

fn encode_tokens(mut tokens: Vec<RawToken>) -> Value {
    tokens.sort_by_key(|t| (t.line, t.start, std::cmp::Reverse(t.length)));
    let mut data: Vec<u32> = Vec::with_capacity(tokens.len() * 5);
    let mut prev_line = 0u32;
    let mut prev_start = 0u32;
    let mut last_end: Option<(u32, u32)> = None;

    for tok in tokens {
        if let Some((ll, le)) = last_end
            && ll == tok.line
            && tok.start < le
        {
            continue;
        }
        let delta_line = tok.line - prev_line;
        let delta_start = if delta_line == 0 {
            tok.start - prev_start
        } else {
            tok.start
        };
        data.push(delta_line);
        data.push(delta_start);
        data.push(tok.length);
        data.push(tok.token_type);
        data.push(tok.modifiers);
        prev_line = tok.line;
        prev_start = tok.start;
        last_end = Some((tok.line, tok.start + tok.length));
    }

    json!({ "data": data })
}

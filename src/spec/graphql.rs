// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::{MAX_SPEC_ROWS, Rendered, attribute, nonempty_attr, render_disclosure_view};

#[derive(Clone, PartialEq, Eq)]
enum Token {
    Name(String),
    Punct(char),
    Spread,
    StringLit(String),
    NumberLit(String),
}

struct GqlEntry {
    kind: &'static str,
    name: String,
    relations: String,
    members: Vec<(String, String, String)>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Tree, false)?;
    let include_source = parse_include_source(attrs)?;
    let type_filter = attribute(attrs, "type");
    let kind_filter = attribute(attrs, "kind");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "GraphQL specification".into());

    let tokens = tokenize_graphql(source)?;
    if tokens.is_empty() {
        return Err("expected at least one GraphQL schema or operation definition".into());
    }
    let defs = parse_graphql_definitions(&tokens)?;
    if defs.is_empty() {
        return Err("expected a valid GraphQL definition".into());
    }

    let def_count = defs.len().to_string();
    let mut summary_entries = Vec::with_capacity(defs.len());
    let mut member_entries = Vec::new();

    for def in defs {
        if let Some(ref want_kind) = kind_filter
            && !matches_kind_filter(def.kind, want_kind)
        {
            continue;
        }
        if let Some(ref want_type) = type_filter
            && !def.name.eq_ignore_ascii_case(want_type)
        {
            continue;
        }
        let member_count = def.members.len().to_string();
        for (field_name, sig, detail) in def.members {
            if member_entries.len() >= MAX_SPEC_ROWS {
                return Err("GraphQL specification exceeds 1024 fields/members".into());
            }
            member_entries.push(Entry {
                name: format!("{}.{}", def.name, field_name),
                cells: vec![
                    Cell::Text(def.kind.to_owned()),
                    Cell::Text(sig),
                    Cell::Text(detail),
                ],
            });
        }
        summary_entries.push(Entry {
            name: def.name,
            cells: vec![
                Cell::Text(def.kind.to_owned()),
                Cell::Text(def.relations),
                Cell::Text(member_count),
            ],
        });
    }

    let mut sections = Vec::new();
    if !summary_entries.is_empty() {
        sections.push(Section {
            title: "Definitions".into(),
            columns: vec![
                "Name".into(),
                "Kind".into(),
                "Details / Directives".into(),
                "Members".into(),
            ],
            entries: summary_entries,
        });
    }
    if !member_entries.is_empty() {
        sections.push(Section {
            title: "Fields & members".into(),
            columns: vec![
                "Member".into(),
                "Parent kind".into(),
                "Type / Signature".into(),
                "Arguments / Variables".into(),
            ],
            entries: member_entries,
        });
    }

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "graphql",
        source_label: source_label_for_lang("graphql"),
        include_source,
    };

    let overview = [("Definitions", def_count.as_str())];
    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

fn matches_kind_filter(kind: &str, filter: &str) -> bool {
    if filter.eq_ignore_ascii_case("operation") || filter.eq_ignore_ascii_case("operations") {
        matches!(kind, "query" | "mutation" | "subscription")
    } else {
        kind.eq_ignore_ascii_case(filter)
    }
}

fn tokenize_graphql(source: &str) -> Result<Vec<Token>, String> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut tokens = Vec::new();

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() || b == b',' {
            i += 1;
            continue;
        }
        if b == b'#' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if source[i..].starts_with("\"\"\"") {
            i += 3;
            let mut raw = String::new();
            let mut closed = false;
            while i < len {
                if source[i..].starts_with("\\\"\"\"") {
                    raw.push_str("\"\"\"");
                    i += 4;
                } else if source[i..].starts_with("\"\"\"") {
                    i += 3;
                    closed = true;
                    break;
                } else {
                    let ch = source[i..].chars().next().unwrap_or('\0');
                    raw.push(ch);
                    i += ch.len_utf8();
                }
            }
            if !closed {
                return Err("unterminated GraphQL block string literal".into());
            }
            tokens.push(Token::StringLit(normalize_description(&raw)));
            continue;
        }
        if b == b'"' {
            i += 1;
            let mut value = String::new();
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' {
                    i += 1;
                    if i >= len {
                        return Err("unterminated escape in GraphQL string literal".into());
                    }
                    match bytes[i] {
                        b'b' => {
                            value.push('\u{0008}');
                            i += 1;
                        }
                        b'f' => {
                            value.push('\u{000C}');
                            i += 1;
                        }
                        b'n' => {
                            value.push('\n');
                            i += 1;
                        }
                        b'r' => {
                            value.push('\r');
                            i += 1;
                        }
                        b't' => {
                            value.push('\t');
                            i += 1;
                        }
                        b'"' => {
                            value.push('"');
                            i += 1;
                        }
                        b'\\' => {
                            value.push('\\');
                            i += 1;
                        }
                        b'/' => {
                            value.push('/');
                            i += 1;
                        }
                        b'u' => {
                            i += 1;
                            if bytes.get(i) == Some(&b'{') {
                                let start_hex = i + 1;
                                let Some(rel_end) =
                                    bytes[start_hex..].iter().position(|&b| b == b'}')
                                else {
                                    return Err(
                                        "unclosed '\\u{' escape in GraphQL string literal".into()
                                    );
                                };
                                let hex = &source[start_hex..start_hex + rel_end];
                                if hex.is_empty()
                                    || hex.len() > 6
                                    || !hex.bytes().all(|b| b.is_ascii_hexdigit())
                                {
                                    return Err(
                                        "invalid '\\u{...}' escape in GraphQL string literal"
                                            .into(),
                                    );
                                }
                                let cp = u32::from_str_radix(hex, 16).map_err(
                                    |_| "invalid '\\u{...}' escape in GraphQL string literal",
                                )?;
                                let ch = char::from_u32(cp).ok_or_else(|| {
                                    "invalid Unicode scalar in GraphQL '\\u{...}' escape".to_owned()
                                })?;
                                value.push(ch);
                                i = start_hex + rel_end + 1;
                            } else {
                                let hex = source
                                    .get(i..i + 4)
                                    .filter(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
                                    .ok_or_else(|| {
                                        "invalid '\\uXXXX' escape in GraphQL string literal"
                                            .to_owned()
                                    })?;
                                let code = u16::from_str_radix(hex, 16).map_err(
                                    |_| "invalid '\\uXXXX' escape in GraphQL string literal",
                                )?;
                                i += 4;
                                if (0xD800..=0xDBFF).contains(&code) {
                                    let lo_hex = source
                                        .get(i..i + 2)
                                        .filter(|p| *p == "\\u")
                                        .and_then(|_| source.get(i + 2..i + 6))
                                        .filter(|s| s.bytes().all(|b| b.is_ascii_hexdigit()))
                                        .ok_or_else(|| {
                                            "unpaired UTF-16 surrogate in GraphQL string literal"
                                                .to_owned()
                                        })?;
                                    let lo = u16::from_str_radix(lo_hex, 16).map_err(
                                        |_| "invalid UTF-16 surrogate in GraphQL string literal",
                                    )?;
                                    if !(0xDC00..=0xDFFF).contains(&lo) {
                                        return Err(
                                            "unpaired UTF-16 surrogate in GraphQL string literal"
                                                .into(),
                                        );
                                    }
                                    let cp = 0x10000
                                        + (((u32::from(code) - 0xD800) << 10)
                                            | (u32::from(lo) - 0xDC00));
                                    value.push(
                                        char::from_u32(cp).expect("valid combined surrogate"),
                                    );
                                    i += 6;
                                } else if (0xDC00..=0xDFFF).contains(&code) {
                                    return Err(
                                        "unpaired UTF-16 surrogate in GraphQL string literal"
                                            .into(),
                                    );
                                } else {
                                    value
                                        .push(char::from_u32(u32::from(code)).expect("BMP scalar"));
                                }
                            }
                        }
                        _ => {
                            let ch = source[i..].chars().next().unwrap_or('\0');
                            value.push(ch);
                            i += ch.len_utf8();
                        }
                    }
                } else if bytes[i] == b'"' {
                    i += 1;
                    closed = true;
                    break;
                } else if bytes[i] == b'\n' || bytes[i] == b'\r' {
                    return Err("unterminated single-line GraphQL string".into());
                } else {
                    let ch = source[i..].chars().next().unwrap_or('\0');
                    value.push(ch);
                    i += ch.len_utf8();
                }
            }
            if !closed {
                return Err("unterminated GraphQL string literal".into());
            }
            tokens.push(Token::StringLit(value));
            continue;
        }
        if source[i..].starts_with("...") {
            i += 3;
            tokens.push(Token::Spread);
            continue;
        }
        if matches!(
            b,
            b'!' | b'$'
                | b'&'
                | b'('
                | b')'
                | b':'
                | b'='
                | b'@'
                | b'['
                | b']'
                | b'{'
                | b'|'
                | b'}'
        ) {
            tokens.push(Token::Punct(b as char));
            i += 1;
            continue;
        }
        if b == b'-' || b.is_ascii_digit() {
            let start = i;
            if b == b'-' {
                i += 1;
                if i >= len || !bytes[i].is_ascii_digit() {
                    return Err(format!("unexpected '-' in GraphQL at offset {start}"));
                }
            }
            if bytes[i] == b'0' {
                i += 1;
            } else {
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
                i += 1;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if matches!(bytes.get(i), Some(b'e' | b'E')) {
                let mut exp = i + 1;
                if matches!(bytes.get(exp), Some(b'+' | b'-')) {
                    exp += 1;
                }
                if bytes.get(exp).is_some_and(u8::is_ascii_digit) {
                    i = exp;
                    while i < len && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            tokens.push(Token::NumberLit(source[start..i].to_owned()));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens.push(Token::Name(source[start..i].to_owned()));
            continue;
        }
        return Err(format!(
            "unexpected character '{}' in GraphQL source",
            source[i..].chars().next().unwrap_or('?')
        ));
    }
    Ok(tokens)
}

fn build_delimiter_matches(tokens: &[Token]) -> Vec<Option<usize>> {
    let mut matches = vec![None; tokens.len()];
    let mut brace_stack = Vec::new();
    let mut paren_stack = Vec::new();
    let mut bracket_stack = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        match tok {
            Token::Punct('{') => brace_stack.push(idx),
            Token::Punct('}') => {
                if let Some(open_idx) = brace_stack.pop() {
                    matches[open_idx] = Some(idx);
                }
            }
            Token::Punct('(') => paren_stack.push(idx),
            Token::Punct(')') => {
                if let Some(open_idx) = paren_stack.pop() {
                    matches[open_idx] = Some(idx);
                }
            }
            Token::Punct('[') => bracket_stack.push(idx),
            Token::Punct(']') => {
                if let Some(open_idx) = bracket_stack.pop() {
                    matches[open_idx] = Some(idx);
                }
            }
            _ => {}
        }
    }
    matches
}

fn parse_graphql_definitions(tokens: &[Token]) -> Result<Vec<GqlEntry>, String> {
    let matches = build_delimiter_matches(tokens);
    let mut pos = 0usize;
    let mut defs = Vec::new();

    while pos < tokens.len() {
        if defs.len() >= MAX_SPEC_ROWS {
            return Err("GraphQL document exceeds 1024 definitions".into());
        }
        let mut desc = None;
        while let Some(Token::StringLit(text)) = tokens.get(pos) {
            let clean = normalize_description(text);
            if !clean.is_empty() {
                desc = Some(clean);
            }
            pos += 1;
        }
        if pos >= tokens.len() {
            break;
        }

        if matches!(tokens.get(pos), Some(Token::Punct('{'))) {
            let end = matching_delim(&matches, pos, tokens.len(), '{')?;
            let fields = collect_selection_fields(&tokens[..end], &matches, pos + 1);
            let mut relations = "selection set".to_owned();
            append_clean_description(&mut relations, desc.as_deref());
            defs.push(GqlEntry {
                kind: "query",
                name: format!("(anonymous #{})", defs.len() + 1),
                relations,
                members: fields,
            });
            pos = end + 1;
            continue;
        }

        let Token::Name(kw) = &tokens[pos] else {
            return Err("expected GraphQL definition keyword or selection set".into());
        };
        let (extended, kw_str) = if kw == "extend" {
            pos += 1;
            let Some(Token::Name(next_kw)) = tokens.get(pos) else {
                return Err("expected type keyword after 'extend'".into());
            };
            (true, next_kw.as_str())
        } else {
            (false, kw.as_str())
        };

        match kw_str {
            "schema" => {
                pos += 1;
                skip_directives(tokens, &matches, &mut pos)?;
                let mut relations = if extended {
                    "extend schema".into()
                } else {
                    "root".into()
                };
                let mut members = Vec::new();
                if matches!(tokens.get(pos), Some(Token::Punct('{'))) {
                    let end = matching_delim(&matches, pos, tokens.len(), '{')?;
                    let body = &tokens[..end];
                    let mut p = pos + 1;
                    while p < end {
                        if let (
                            Some(Token::Name(role)),
                            Some(Token::Punct(':')),
                            Some(Token::Name(ty)),
                        ) = (body.get(p), body.get(p + 1), body.get(p + 2))
                        {
                            members.push((role.clone(), ty.clone(), String::new()));
                            p += 3;
                        } else {
                            return Err("invalid entry in GraphQL schema definition".into());
                        }
                    }
                    pos = end + 1;
                } else {
                    relations = "directive-extended".into();
                }
                append_clean_description(&mut relations, desc.as_deref());
                defs.push(GqlEntry {
                    kind: "schema",
                    name: "schema".into(),
                    relations,
                    members,
                });
            }
            "type" | "interface" | "input" => {
                let kind: &'static str = match kw_str {
                    "type" => "type",
                    "interface" => "interface",
                    _ => "input",
                };
                pos += 1;
                let name = expect_name(tokens, &mut pos, kind)?;
                let mut impls = Vec::new();
                if matches!(tokens.get(pos), Some(Token::Name(w)) if w == "implements") {
                    pos += 1;
                    if matches!(tokens.get(pos), Some(Token::Punct('&'))) {
                        pos += 1;
                    }
                    while let Some(Token::Name(iface)) = tokens.get(pos) {
                        impls.push(iface.clone());
                        pos += 1;
                        if matches!(tokens.get(pos), Some(Token::Punct('&'))) {
                            pos += 1;
                        } else {
                            break;
                        }
                    }
                }
                let dirs = skip_directives(tokens, &matches, &mut pos)?;
                let members = if matches!(tokens.get(pos), Some(Token::Punct('{'))) {
                    let end = matching_delim(&matches, pos, tokens.len(), '{')?;
                    let m = parse_field_definitions(&tokens[..end], &matches, pos + 1)?;
                    pos = end + 1;
                    m
                } else if extended && (!dirs.is_empty() || !impls.is_empty()) {
                    Vec::new()
                } else {
                    return Err(format!("expected '{{' body for GraphQL {kind} {name}"));
                };
                let mut rel_parts = Vec::new();
                if extended {
                    rel_parts.push("extend".to_owned());
                }
                if !impls.is_empty() {
                    rel_parts.push(format!("implements {}", impls.join(", ")));
                }
                if !dirs.is_empty() {
                    rel_parts.push(dirs.join(" "));
                }
                let mut relations = rel_parts.join(" · ");
                append_clean_description(&mut relations, desc.as_deref());
                defs.push(GqlEntry {
                    kind,
                    name,
                    relations,
                    members,
                });
            }
            "enum" => {
                pos += 1;
                let name = expect_name(tokens, &mut pos, "enum")?;
                let dirs = skip_directives(tokens, &matches, &mut pos)?;
                let members = if matches!(tokens.get(pos), Some(Token::Punct('{'))) {
                    let end = matching_delim(&matches, pos, tokens.len(), '{')?;
                    let m = parse_enum_values(&tokens[..end], &matches, pos + 1)?;
                    pos = end + 1;
                    m
                } else if extended && !dirs.is_empty() {
                    Vec::new()
                } else {
                    return Err(format!("expected '{{' body for GraphQL enum {name}"));
                };
                let mut relations = if extended {
                    if dirs.is_empty() {
                        "extend".into()
                    } else {
                        format!("extend · {}", dirs.join(" "))
                    }
                } else {
                    dirs.join(" ")
                };
                append_clean_description(&mut relations, desc.as_deref());
                defs.push(GqlEntry {
                    kind: "enum",
                    name,
                    relations,
                    members,
                });
            }
            "union" => {
                pos += 1;
                let name = expect_name(tokens, &mut pos, "union")?;
                let dirs = skip_directives(tokens, &matches, &mut pos)?;
                let mut members = Vec::new();
                if matches!(tokens.get(pos), Some(Token::Punct('='))) {
                    pos += 1;
                    if matches!(tokens.get(pos), Some(Token::Punct('|'))) {
                        pos += 1;
                    }
                    while let Some(Token::Name(m)) = tokens.get(pos) {
                        members.push((m.clone(), "member".into(), String::new()));
                        pos += 1;
                        if matches!(tokens.get(pos), Some(Token::Punct('|'))) {
                            pos += 1;
                        } else {
                            break;
                        }
                    }
                }
                if members.is_empty() && !extended {
                    return Err(format!("GraphQL union {name} requires '=' member types"));
                }
                let union_summary = members
                    .iter()
                    .map(|(m, _, _)| m.as_str())
                    .collect::<Vec<_>>()
                    .join(" | ");
                let mut relations = if dirs.is_empty() {
                    union_summary
                } else {
                    format!("{union_summary} ({})", dirs.join(" "))
                };
                append_clean_description(&mut relations, desc.as_deref());
                defs.push(GqlEntry {
                    kind: "union",
                    name,
                    relations,
                    members,
                });
            }
            "scalar" => {
                pos += 1;
                let name = expect_name(tokens, &mut pos, "scalar")?;
                let dirs = skip_directives(tokens, &matches, &mut pos)?;
                let mut relations = dirs.join(" ");
                append_clean_description(&mut relations, desc.as_deref());
                defs.push(GqlEntry {
                    kind: "scalar",
                    name,
                    relations,
                    members: Vec::new(),
                });
            }
            "directive" => {
                pos += 1;
                if !matches!(tokens.get(pos), Some(Token::Punct('@'))) {
                    return Err("GraphQL directive must start with '@'".into());
                }
                pos += 1;
                let name = expect_name(tokens, &mut pos, "directive")?;
                let args = if matches!(tokens.get(pos), Some(Token::Punct('('))) {
                    let end = matching_delim(&matches, pos, tokens.len(), '(')?;
                    let a = format_token_slice(&tokens[pos + 1..end]);
                    pos = end + 1;
                    a
                } else {
                    String::new()
                };
                if matches!(tokens.get(pos), Some(Token::Name(w)) if w == "repeatable") {
                    pos += 1;
                }
                if !matches!(tokens.get(pos), Some(Token::Name(w)) if w == "on") {
                    return Err(format!("GraphQL directive @{name} missing 'on' locations"));
                }
                pos += 1;
                if matches!(tokens.get(pos), Some(Token::Punct('|'))) {
                    pos += 1;
                }
                let mut locs = Vec::new();
                while let Some(Token::Name(loc)) = tokens.get(pos) {
                    locs.push(loc.clone());
                    pos += 1;
                    if matches!(tokens.get(pos), Some(Token::Punct('|'))) {
                        pos += 1;
                    } else {
                        break;
                    }
                }
                if locs.is_empty() {
                    return Err(format!(
                        "GraphQL directive @{name} requires target locations"
                    ));
                }
                let mut relations = format!("on {}", locs.join(" | "));
                append_clean_description(&mut relations, desc.as_deref());
                defs.push(GqlEntry {
                    kind: "directive",
                    name: format!("@{name}"),
                    relations,
                    members: if args.is_empty() {
                        Vec::new()
                    } else {
                        vec![("arguments".into(), args, String::new())]
                    },
                });
            }
            "query" | "mutation" | "subscription" if !extended => {
                let kind: &'static str = match kw_str {
                    "query" => "query",
                    "mutation" => "mutation",
                    _ => "subscription",
                };
                pos += 1;
                let name = if let Some(Token::Name(n)) = tokens.get(pos) {
                    pos += 1;
                    n.clone()
                } else {
                    format!("(anonymous {})", defs.len() + 1)
                };
                let vars = if matches!(tokens.get(pos), Some(Token::Punct('('))) {
                    let end = matching_delim(&matches, pos, tokens.len(), '(')?;
                    let v = format_token_slice(&tokens[pos + 1..end]);
                    pos = end + 1;
                    v
                } else {
                    String::new()
                };
                let dirs = skip_directives(tokens, &matches, &mut pos)?;
                let Some(Token::Punct('{')) = tokens.get(pos) else {
                    return Err(format!("expected '{{' selection set for {kind} {name}"));
                };
                let end = matching_delim(&matches, pos, tokens.len(), '{')?;
                let fields = collect_selection_fields(&tokens[..end], &matches, pos + 1);
                pos = end + 1;
                let mut rel = vars;
                if !dirs.is_empty() {
                    if !rel.is_empty() {
                        rel.push_str(" · ");
                    }
                    rel.push_str(&dirs.join(" "));
                }
                append_clean_description(&mut rel, desc.as_deref());
                defs.push(GqlEntry {
                    kind,
                    name,
                    relations: rel,
                    members: fields,
                });
            }
            "fragment" if !extended => {
                pos += 1;
                let name = expect_name(tokens, &mut pos, "fragment")?;
                if !matches!(tokens.get(pos), Some(Token::Name(w)) if w == "on") {
                    return Err(format!("fragment {name} expected 'on <Type>'"));
                }
                pos += 1;
                let on_type = expect_name(tokens, &mut pos, "fragment target type")?;
                let _dirs = skip_directives(tokens, &matches, &mut pos)?;
                let Some(Token::Punct('{')) = tokens.get(pos) else {
                    return Err(format!("expected '{{' selection set for fragment {name}"));
                };
                let end = matching_delim(&matches, pos, tokens.len(), '{')?;
                let fields = collect_selection_fields(&tokens[..end], &matches, pos + 1);
                pos = end + 1;
                let mut relations = format!("on {on_type}");
                append_clean_description(&mut relations, desc.as_deref());
                defs.push(GqlEntry {
                    kind: "fragment",
                    name,
                    relations,
                    members: fields,
                });
            }
            other => return Err(format!("unsupported or unexpected GraphQL token '{other}'")),
        }
    }
    Ok(defs)
}

fn expect_name(tokens: &[Token], pos: &mut usize, ctx: &str) -> Result<String, String> {
    match tokens.get(*pos) {
        Some(Token::Name(name)) => {
            *pos += 1;
            Ok(name.clone())
        }
        _ => Err(format!("expected identifier for GraphQL {ctx}")),
    }
}

fn matching_delim(
    matches: &[Option<usize>],
    open_pos: usize,
    limit: usize,
    open: char,
) -> Result<usize, String> {
    matches
        .get(open_pos)
        .copied()
        .flatten()
        .filter(|&idx| idx < limit)
        .ok_or_else(|| format!("unclosed '{open}' in GraphQL specification"))
}

fn skip_directives(
    tokens: &[Token],
    matches: &[Option<usize>],
    pos: &mut usize,
) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    while matches!(tokens.get(*pos), Some(Token::Punct('@'))) {
        *pos += 1;
        let name = expect_name(tokens, pos, "directive")?;
        if matches!(tokens.get(*pos), Some(Token::Punct('('))) {
            let end = matching_delim(matches, *pos, tokens.len(), '(')?;
            *pos = end + 1;
        }
        out.push(format!("@{name}"));
    }
    Ok(out)
}

fn parse_field_definitions(
    tokens: &[Token],
    matches: &[Option<usize>],
    mut pos: usize,
) -> Result<Vec<(String, String, String)>, String> {
    let mut fields = Vec::new();
    while pos < tokens.len() {
        let mut desc = None;
        while let Some(Token::StringLit(text)) = tokens.get(pos) {
            let clean = normalize_description(text);
            if !clean.is_empty() {
                desc = Some(clean);
            }
            pos += 1;
        }
        if pos >= tokens.len() {
            break;
        }
        let field_name = expect_name(tokens, &mut pos, "field")?;
        let args = if matches!(tokens.get(pos), Some(Token::Punct('('))) {
            let end = matching_delim(matches, pos, tokens.len(), '(')?;
            let arg_text = format_token_slice(&tokens[pos + 1..end]);
            pos = end + 1;
            arg_text
        } else {
            String::new()
        };
        if !matches!(tokens.get(pos), Some(Token::Punct(':'))) {
            return Err(format!("expected ':' after field '{field_name}'"));
        }
        pos += 1;
        let return_ty = parse_type_ref(tokens, &mut pos)?;
        let default_val = if matches!(tokens.get(pos), Some(Token::Punct('='))) {
            pos += 1;
            let start = pos;
            skip_value_literal(tokens, matches, &mut pos)?;
            format_token_slice(&tokens[start..pos])
        } else {
            String::new()
        };
        let dirs = skip_directives(tokens, matches, &mut pos)?;
        let mut detail = if dirs.is_empty() {
            args
        } else if args.is_empty() {
            dirs.join(" ")
        } else {
            format!("{args} ({})", dirs.join(" "))
        };
        if !default_val.is_empty() {
            let clean_default = normalize_description(&format!("= {default_val}"));
            append_clean_description(&mut detail, Some(&clean_default));
        }
        append_clean_description(&mut detail, desc.as_deref());
        fields.push((field_name, return_ty, detail));
    }
    Ok(fields)
}

fn parse_enum_values(
    tokens: &[Token],
    matches: &[Option<usize>],
    mut pos: usize,
) -> Result<Vec<(String, String, String)>, String> {
    let mut values = Vec::new();
    while pos < tokens.len() {
        let mut desc = None;
        while let Some(Token::StringLit(text)) = tokens.get(pos) {
            let clean = normalize_description(text);
            if !clean.is_empty() {
                desc = Some(clean);
            }
            pos += 1;
        }
        if pos >= tokens.len() {
            break;
        }
        let val = expect_name(tokens, &mut pos, "enum value")?;
        let dirs = skip_directives(tokens, matches, &mut pos)?;
        let mut detail = dirs.join(" ");
        append_clean_description(&mut detail, desc.as_deref());
        values.push((val, "enum value".into(), detail));
    }
    Ok(values)
}

fn parse_type_ref(tokens: &[Token], pos: &mut usize) -> Result<String, String> {
    const MAX_TYPE_DEPTH: usize = 32;
    let mut depth = 0usize;
    while matches!(tokens.get(*pos), Some(Token::Punct('['))) {
        depth += 1;
        if depth > MAX_TYPE_DEPTH {
            return Err("GraphQL list type nesting exceeds 32 levels".into());
        }
        *pos += 1;
    }
    let name = match tokens.get(*pos) {
        Some(Token::Name(name)) => {
            *pos += 1;
            name.as_str()
        }
        _ => return Err("expected GraphQL type name".into()),
    };
    let mut out = String::with_capacity(depth * 2 + name.len() + 2);
    for _ in 0..depth {
        out.push('[');
    }
    out.push_str(name);
    if matches!(tokens.get(*pos), Some(Token::Punct('!'))) {
        *pos += 1;
        out.push('!');
    }
    for _ in 0..depth {
        if !matches!(tokens.get(*pos), Some(Token::Punct(']'))) {
            return Err("unclosed '[' in GraphQL type reference".into());
        }
        *pos += 1;
        out.push(']');
        if matches!(tokens.get(*pos), Some(Token::Punct('!'))) {
            *pos += 1;
            out.push('!');
        }
    }
    Ok(out)
}

fn skip_value_literal(
    tokens: &[Token],
    matches: &[Option<usize>],
    pos: &mut usize,
) -> Result<(), String> {
    match tokens.get(*pos) {
        Some(Token::Punct('[')) => {
            let end = matching_delim(matches, *pos, tokens.len(), '[')?;
            *pos = end + 1;
            Ok(())
        }
        Some(Token::Punct('{')) => {
            let end = matching_delim(matches, *pos, tokens.len(), '{')?;
            *pos = end + 1;
            Ok(())
        }
        Some(Token::Name(_)) | Some(Token::StringLit(_)) | Some(Token::NumberLit(_)) => {
            *pos += 1;
            Ok(())
        }
        _ => Err("expected GraphQL default value".into()),
    }
}

fn collect_selection_fields(
    tokens: &[Token],
    matches: &[Option<usize>],
    mut pos: usize,
) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    while pos < tokens.len() {
        match &tokens[pos] {
            Token::Spread => {
                pos += 1;
                if matches!(tokens.get(pos), Some(Token::Name(w)) if w == "on") {
                    pos += 1;
                    if let Some(Token::Name(ty)) = tokens.get(pos) {
                        out.push((
                            format!("...on {ty}"),
                            "inline fragment".into(),
                            String::new(),
                        ));
                        pos += 1;
                    }
                } else if let Some(Token::Name(frag)) = tokens.get(pos) {
                    out.push((
                        format!("...{frag}"),
                        "fragment spread".into(),
                        String::new(),
                    ));
                    pos += 1;
                } else {
                    out.push(("...".into(), "inline fragment".into(), String::new()));
                }
                let _ = skip_directives(tokens, matches, &mut pos);
                if matches!(tokens.get(pos), Some(Token::Punct('{')))
                    && let Ok(end) = matching_delim(matches, pos, tokens.len(), '{')
                {
                    pos = end + 1;
                }
            }
            Token::Name(first) => {
                let mut name = first.clone();
                pos += 1;
                if matches!(tokens.get(pos), Some(Token::Punct(':')))
                    && let Some(Token::Name(real)) = tokens.get(pos + 1)
                {
                    name = format!("{name}: {real}");
                    pos += 2;
                }
                let args = if matches!(tokens.get(pos), Some(Token::Punct('(')))
                    && let Ok(end) = matching_delim(matches, pos, tokens.len(), '(')
                {
                    let text = format_token_slice(&tokens[pos + 1..end]);
                    pos = end + 1;
                    text
                } else {
                    String::new()
                };
                let _ = skip_directives(tokens, matches, &mut pos);
                out.push((name, "selection".into(), args));
                if matches!(tokens.get(pos), Some(Token::Punct('{')))
                    && let Ok(end) = matching_delim(matches, pos, tokens.len(), '{')
                {
                    pos = end + 1;
                }
            }
            _ => pos += 1,
        }
    }
    out
}

fn format_token_slice(tokens: &[Token]) -> String {
    let mut out = String::new();
    for tok in tokens {
        match tok {
            Token::Name(n) => {
                if !out.is_empty() && !out.ends_with(['(', '[', '$', '@', ':', ' ']) {
                    out.push(' ');
                }
                out.push_str(n);
            }
            Token::Punct(ch) => {
                if *ch == ':' || *ch == '=' {
                    if *ch == '=' && !out.is_empty() && !out.ends_with(' ') {
                        out.push(' ');
                    }
                    out.push(*ch);
                    out.push(' ');
                } else {
                    if (*ch == '$' || *ch == '@')
                        && !out.is_empty()
                        && !out.ends_with(['(', '[', ':', '=', ' '])
                    {
                        out.push(' ');
                    }
                    out.push(*ch);
                }
            }
            Token::Spread => out.push_str("..."),
            Token::StringLit(text) => {
                if !out.is_empty() && !out.ends_with(['(', '[', ':', '=', ' ']) {
                    out.push(' ');
                }
                out.push_str(&format_string_literal(text));
            }
            Token::NumberLit(num) => {
                if !out.is_empty() && !out.ends_with(['(', '[', ':', '=', ' ']) {
                    out.push(' ');
                }
                out.push_str(num);
            }
        }
    }
    out.trim().to_owned()
}

fn normalize_description(raw: &str) -> String {
    let mut out = String::new();
    for word in raw.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn append_clean_description(target: &mut String, desc: Option<&str>) {
    if let Some(clean) = desc
        && !clean.is_empty()
    {
        if !target.is_empty() {
            target.push_str(" · ");
        }
        target.push_str(clean);
    }
}

fn format_string_literal(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"...\"".into())
}

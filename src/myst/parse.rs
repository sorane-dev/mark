// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::publication::container_name;

pub(super) struct Line<'a> {
    pub(super) offset: usize,
    pub(super) text: &'a str,
    pub(super) in_code: bool,
}

impl Line<'_> {
    pub(super) fn marker(&self) -> Option<Fence<'_>> {
        if self.in_code { None } else { fence(self.text) }
    }
}

pub(super) struct Fence<'a> {
    pub(super) marker: u8,
    pub(super) width: usize,
    pub(super) info: &'a str,
}

pub(super) fn fence(line: &str) -> Option<Fence<'_>> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let marker = *trimmed.as_bytes().first()?;
    if !matches!(marker, b'`' | b'~' | b':') {
        return None;
    }
    let width = trimmed.bytes().take_while(|&byte| byte == marker).count();
    let info = trimmed[width..].trim();
    (width >= 3 && (marker != b'`' || !info.contains('`'))).then_some(Fence {
        marker,
        width,
        info,
    })
}

fn split_name_tail(info: &str) -> Option<(&str, &str)> {
    let name = info
        .split(|c: char| c.is_whitespace() || matches!(c, '[' | '{'))
        .next()?;
    let tail = info.get(name.len()..).unwrap_or("");
    Some((name, tail))
}

pub(super) fn parse_bracket_or_plain_title(tail: &str) -> Option<&str> {
    let trimmed = tail.trim();
    if let Some(bracket) = trimmed.strip_prefix('[') {
        bracket.strip_suffix(']').map(str::trim)
    } else {
        Some(trimmed)
    }
}

fn strip_opt_quotes(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| value.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(value)
}

// Canonicalize only colon containers. A code fence named "tip" is a
// source example, and MyST {caution} has its own, distinct severity.
pub(super) fn directive<'a>(open: &Fence<'a>) -> Option<(&'a str, &'a str)> {
    if let Some(info) = open.info.strip_prefix('{') {
        let (kind, argument) = info.split_once('}')?;
        return (kind != "details").then_some((kind, argument.trim()));
    }
    if open.marker != b':' {
        return None;
    }
    let (name, tail) = split_name_tail(open.info)?;
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "columns" => return Some(("columns", tail.trim())),
        "cards" => return Some(("cards", tail.trim())),
        "align" => return Some(("align", tail.trim())),
        "page" => return Some(("page", tail.trim())),
        "requirement" => return Some(("requirement", tail.trim())),
        "tabs" if tail.trim().is_empty() => return Some(("tabs", "")),
        "lead" if tail.trim().is_empty() => return Some(("lead", "")),
        "center" if tail.trim().is_empty() => return Some(("center", "")),
        "tabs" | "lead" | "center" => return None,
        _ => {}
    }
    let title = parse_bracket_or_plain_title(tail)?;
    let kind = match lower.as_str() {
        "message" if tail.trim().eq_ignore_ascii_case("alert") => return Some(("caution", "")),
        "message" | "info" | "note" => "note",
        "tip" => "tip",
        "warning" | "caution" => "warning",
        "danger" => "caution",
        "details" => "details",
        "steps" => "steps",
        _ => return None,
    };
    Some((kind, title))
}

pub(super) fn closing(lines: &[Line<'_>], fence_style: &Fence<'_>) -> Option<usize> {
    if fence_style.marker != b':' {
        return lines.iter().position(|line| {
            line.marker().is_some_and(|marker| {
                marker.marker == fence_style.marker
                    && marker.width >= fence_style.width
                    && marker.info.is_empty()
            })
        });
    }
    let mut code = None::<(u8, usize)>;
    let mut colons = vec![fence_style.width];
    for (index, line) in lines.iter().enumerate() {
        let Some(marker) = line.marker() else {
            continue;
        };
        if let Some((kind, width)) = code {
            if marker.marker == kind && marker.width >= width && marker.info.is_empty() {
                code = None;
            }
        } else if marker.marker != b':' {
            code = Some((marker.marker, marker.width));
        } else if container_name(marker.info).is_some() {
            colons.push(marker.width);
        } else if marker.info.is_empty()
            && colons.last().is_some_and(|&width| marker.width >= width)
        {
            colons.pop();
            if colons.is_empty() {
                return Some(index);
            }
        }
    }
    None
}

pub(super) fn parse_colon_children<'a>(
    mut lines: &'a [Line<'a>],
    child_kind: &str,
) -> Option<Vec<(&'a str, &'a [Line<'a>])>> {
    let mut children = Vec::new();
    while let Some((line, rest)) = lines.split_first() {
        if line.text.trim().is_empty() {
            lines = rest;
            continue;
        }
        let open = line.marker()?;
        if open.marker != b':' {
            return None;
        }
        let (name, tail) = split_name_tail(open.info)?;
        if !name.eq_ignore_ascii_case(child_kind) {
            return None;
        }
        let end = closing(rest, &open)?;
        children.push((tail.trim(), &rest[..end]));
        lines = &rest[end + 1..];
    }
    (!children.is_empty()).then_some(children)
}

pub(super) fn parse_tab_header(tail: &str) -> Option<(String, bool)> {
    let trimmed = tail.trim();
    if let Some(after_open) = trimmed.strip_prefix('[') {
        let (label, suffix) = after_open.split_once(']')?;
        let active = match suffix.trim().to_ascii_lowercase().as_str() {
            "" => false,
            "active" | "default" => true,
            _ => return None,
        };
        Some((label.trim().to_owned(), active))
    } else {
        Some((trimmed.to_owned(), false))
    }
}

pub(super) fn split_columnbreaks<'a>(body: &'a [Line<'a>]) -> Option<Vec<&'a [Line<'a>]>> {
    let mut cols = Vec::new();
    let mut start = 0usize;
    let mut code = None::<(u8, usize)>;
    let mut colons = Vec::<usize>::new();
    let mut saw_break = false;
    for (idx, line) in body.iter().enumerate() {
        let Some(marker) = line.marker() else {
            continue;
        };
        if let Some((kind, width)) = code {
            if marker.marker == kind && marker.width >= width && marker.info.is_empty() {
                code = None;
            }
        } else if marker.marker != b':' {
            code = Some((marker.marker, marker.width));
        } else if colons.is_empty() && marker.info.eq_ignore_ascii_case("columnbreak") {
            cols.push(&body[start..idx]);
            start = idx + 1;
            saw_break = true;
        } else if container_name(marker.info).is_some() {
            colons.push(marker.width);
        } else if marker.info.is_empty()
            && colons.last().is_some_and(|&width| marker.width >= width)
        {
            colons.pop();
        }
    }
    if !saw_break {
        return None;
    }
    cols.push(&body[start..]);
    Some(cols)
}

fn parse_cols_value(raw: &str) -> Option<usize> {
    match strip_opt_quotes(raw) {
        "2" => Some(2),
        "3" => Some(3),
        "4" => Some(4),
        _ => None,
    }
}

pub(super) fn parse_columns_attrs(
    arg: &str,
) -> Option<(Option<usize>, Option<&'static str>, Option<&'static str>)> {
    let mut cols = None;
    let mut ratio = None;
    let mut align = None;
    for token in arg.split_whitespace() {
        if let Some(val) = token.strip_prefix("cols=") {
            cols = Some(parse_cols_value(val)?);
        } else if let Some(val) = token.strip_prefix("ratio=") {
            ratio = Some(match strip_opt_quotes(val) {
                "2:1" => "2:1",
                "1:2" => "1:2",
                "3:2" => "3:2",
                "2:3" => "2:3",
                "3:1" => "3:1",
                "1:3" => "1:3",
                "1:2:1" => "1:2:1",
                _ => return None,
            });
        } else if let Some(val) = token.strip_prefix("align=") {
            align = Some(match strip_opt_quotes(val).to_ascii_lowercase().as_str() {
                "start" => "start",
                "center" => "center",
                "stretch" => "stretch",
                _ => return None,
            });
        } else {
            cols = Some(parse_cols_value(token)?);
        }
    }
    Some((cols, ratio, align))
}

pub(super) fn parse_cards_attrs(arg: &str) -> Option<Option<usize>> {
    let mut cols = None;
    for token in arg.split_whitespace() {
        if let Some(val) = token.strip_prefix("cols=") {
            cols = Some(parse_cols_value(val)?);
        } else {
            cols = Some(parse_cols_value(token)?);
        }
    }
    Some(cols)
}

#[derive(Clone, Debug)]
pub(crate) struct RequirementAttrs {
    pub(crate) id: String,
    pub(crate) level: String,
    pub(crate) basis: Vec<String>,
    pub(crate) owner: Option<String>,
    pub(crate) status: Option<String>,
    pub(crate) title: Option<String>,
}

fn split_attr_tokens(input: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;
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
                if b == q {
                    quote = None;
                }
            } else if b == b'"' || b == b'\'' {
                quote = Some(b);
            } else if b.is_ascii_whitespace() {
                break;
            }
            i += 1;
        }
        tokens.push(&input[start..i]);
    }
    tokens
}

pub(crate) fn normalize_req_level(raw: &str) -> String {
    let norm = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let upper = norm.to_ascii_uppercase();
    match upper.as_str() {
        "" => "MUST".to_owned(),
        "MUST" | "MUST NOT" | "SHOULD" | "SHOULD NOT" | "MAY" | "SHALL" | "SHALL NOT"
        | "REQUIRED" | "RECOMMENDED" | "OPTIONAL" => upper,
        _ => upper,
    }
}

pub(crate) fn parse_requirement_attrs(arg: &str, fallback_seq: usize) -> RequirementAttrs {
    let trimmed = arg.trim();
    let (attr_block, trailing_title) = if let Some(inner) = trimmed.strip_prefix('{') {
        if let Some((inside, after)) = inner.split_once('}') {
            (inside.trim(), after.trim())
        } else {
            (inner.trim(), "")
        }
    } else if trimmed.contains('=') {
        (trimmed, "")
    } else {
        ("", trimmed)
    };

    let mut id = String::new();
    let mut level = String::from("MUST");
    let mut basis = Vec::new();
    let mut owner = None;
    let mut status = None;
    let mut title = None;

    for token in split_attr_tokens(attr_block) {
        let Some((raw_key, raw_val)) = token.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = strip_opt_quotes(raw_val.trim()).trim();
        match key.as_str() {
            "id" if !val.is_empty() => id = val.to_owned(),
            "level" | "rfc" if !val.is_empty() => level = normalize_req_level(val),
            "basis" | "refs" | "ref" => {
                for item in val.split(|c: char| c == ',' || c.is_whitespace()) {
                    let t = item.trim();
                    if !t.is_empty() {
                        basis.push(t.to_owned());
                    }
                }
            }
            "owner" if !val.is_empty() => owner = Some(val.to_owned()),
            "status" if !val.is_empty() => status = Some(val.to_owned()),
            "title" | "label" if !val.is_empty() => title = Some(val.to_owned()),
            _ => {}
        }
    }

    if title.is_none() && !trailing_title.is_empty() {
        let plain = strip_opt_quotes(trailing_title).trim();
        if !plain.is_empty() {
            title = Some(plain.to_owned());
        }
    }
    if id.is_empty() {
        id = format!("REQ-{}", fallback_seq + 1);
    }

    RequirementAttrs {
        id,
        level,
        basis,
        owner,
        status,
        title,
    }
}

pub(super) enum PageBreakVariant {
    Auto,
    Right,
    Left,
}

pub(super) fn parse_pagebreak(info: &str) -> Option<PageBreakVariant> {
    let trimmed = info.trim();
    let (name, tail) = split_name_tail(trimmed)?;
    if !name.eq_ignore_ascii_case("pagebreak") {
        return None;
    }
    match tail.trim().to_ascii_lowercase().as_str() {
        "" => Some(PageBreakVariant::Auto),
        "right" | "recto" => Some(PageBreakVariant::Right),
        "left" | "verso" => Some(PageBreakVariant::Left),
        _ => None,
    }
}

pub(super) fn parse_page_name(argument: &str) -> Option<String> {
    let name = argument.trim().to_ascii_lowercase();
    if name.is_empty()
        || name.len() > 32
        || !name.as_bytes()[0].is_ascii_lowercase()
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    Some(name)
}

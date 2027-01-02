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

// Canonicalize only colon containers. External dialects (MyST `{kind}`, Zenn
// aliases) are handled upstream by `sorane_mark::dialect`.
pub(super) fn directive<'a>(open: &Fence<'a>) -> Option<(&'a str, &'a str)> {
    if open.marker != b':' {
        return None;
    }
    if open.info.starts_with('{')
        && crate::render::safe_html::parse_brace_attrs(open.info).is_some()
    {
        return Some(("div", open.info));
    }
    let (name, tail) = split_name_tail(open.info)?;
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "figure" => return Some(("figure", tail.trim())),
        "math" => return Some(("math", tail.trim())),
        "columns" => return Some(("columns", tail.trim())),
        "cards" => return Some(("cards", tail.trim())),
        "align" => return Some(("align", tail.trim())),
        "page" => return Some(("page", tail.trim())),
        "requirement" => return Some(("requirement", tail.trim())),
        "informative" | "non-normative" => return Some(("informative", tail.trim())),
        "normative" => return Some(("normative", tail.trim())),
        "example" => return Some(("example", tail.trim())),
        "theorem" => return Some(("theorem", tail.trim())),
        "lemma" => return Some(("lemma", tail.trim())),
        "proposition" => return Some(("proposition", tail.trim())),
        "corollary" => return Some(("corollary", tail.trim())),
        "proof" => return Some(("proof", tail.trim())),
        "epigraph" => return Some(("epigraph", tail.trim())),
        "frontmatter" => return Some(("frontmatter", tail.trim())),
        "mainmatter" => return Some(("mainmatter", tail.trim())),
        "appendix" => return Some(("appendix", tail.trim())),
        "backmatter" => return Some(("backmatter", tail.trim())),
        "issue" => return Some(("issue", tail.trim())),
        "sidenote" => return Some(("sidenote", tail.trim())),
        "algorithm" => return Some(("algorithm", tail.trim())),
        "finding-summary" | "finding_summary" => return Some(("finding-summary", tail.trim())),
        "ioc" => return Some(("ioc", tail.trim())),
        "timeline" => return Some(("timeline", tail.trim())),
        "tabs" if tail.trim().is_empty() => return Some(("tabs", "")),
        "lead" if tail.trim().is_empty() => return Some(("lead", "")),
        "center" if tail.trim().is_empty() => return Some(("center", "")),
        "tabs" | "lead" | "center" => return None,
        _ => {}
    }
    let title = parse_bracket_or_plain_title(tail)?;
    let kind = match lower.as_str() {
        "note" => "note",
        "note+" => "note+",
        "note-" => "note-",
        "tip" => "tip",
        "tip+" => "tip+",
        "tip-" => "tip-",
        "important" => "important",
        "important+" => "important+",
        "important-" => "important-",
        "warning" => "warning",
        "warning+" => "warning+",
        "warning-" => "warning-",
        "caution" => "caution",
        "caution+" => "caution+",
        "caution-" => "caution-",
        "details" => "details",
        "details+" => "details+",
        "details-" => "details-",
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
    pub(crate) since: Option<String>,
    pub(crate) deprecated: Option<String>,
    pub(crate) removed: Option<String>,
    pub(crate) component: Option<String>,
    pub(crate) profile: Option<String>,
    pub(crate) verify: Vec<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct IssueAttrs {
    pub(crate) id: String,
    pub(crate) owner: Option<String>,
    pub(crate) status: String,
    pub(crate) title: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct ExampleAttrs {
    pub(crate) id: String,
    pub(crate) title: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct AlgorithmAttrs {
    pub(crate) id: String,
    pub(crate) title: Option<String>,
    pub(crate) inputs: Vec<String>,
    pub(crate) outputs: Vec<String>,
    pub(crate) invariants: Vec<String>,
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

fn split_brace_attrs_and_title(arg: &str) -> (&str, &str) {
    let trimmed = arg.trim();
    if let Some(inner) = trimmed.strip_prefix('{') {
        if let Some((inside, after)) = inner.split_once('}') {
            (inside.trim(), after.trim())
        } else {
            (inner.trim(), "")
        }
    } else if trimmed.contains('=') {
        (trimmed, "")
    } else {
        ("", trimmed)
    }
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
    let (attr_block, trailing_title) = split_brace_attrs_and_title(arg);

    let mut id = String::new();
    let mut level = String::from("MUST");
    let mut basis = Vec::new();
    let mut owner = None;
    let mut status = None;
    let mut title = None;
    let mut since = None;
    let mut deprecated = None;
    let mut removed = None;
    let mut component = None;
    let mut profile = None;
    let mut verify = Vec::new();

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
            "since" if !val.is_empty() => since = Some(val.to_owned()),
            "deprecated" if !val.is_empty() => deprecated = Some(val.to_owned()),
            "removed" if !val.is_empty() => removed = Some(val.to_owned()),
            "component" | "crate" if !val.is_empty() => component = Some(val.to_owned()),
            "profile" if !val.is_empty() => profile = Some(val.to_owned()),
            "verify" | "test" | "tests" => {
                for item in val.split(|c: char| c == ',' || c.is_whitespace()) {
                    let t = item.trim();
                    if !t.is_empty() {
                        verify.push(t.to_owned());
                    }
                }
            }
            _ => {}
        }
    }

    if title.is_none() && !trailing_title.is_empty() {
        let plain = parse_bracket_or_plain_title(trailing_title)
            .map(strip_opt_quotes)
            .unwrap_or(trailing_title)
            .trim();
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
        since,
        deprecated,
        removed,
        component,
        profile,
        verify,
    }
}

pub(crate) fn parse_issue_attrs(arg: &str, fallback_seq: usize) -> IssueAttrs {
    let (attr_block, trailing_title) = split_brace_attrs_and_title(arg);
    let mut id = String::new();
    let mut owner = None;
    let mut status = String::from("open");
    let mut title = None;

    for token in split_attr_tokens(attr_block) {
        let Some((raw_key, raw_val)) = token.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = strip_opt_quotes(raw_val.trim()).trim();
        match key.as_str() {
            "id" if !val.is_empty() => id = val.to_owned(),
            "owner" | "assignee" if !val.is_empty() => owner = Some(val.to_owned()),
            "status" if !val.is_empty() => status = val.to_ascii_lowercase(),
            "title" | "label" if !val.is_empty() => title = Some(val.to_owned()),
            _ => {}
        }
    }
    if title.is_none() && !trailing_title.is_empty() {
        let plain = parse_bracket_or_plain_title(trailing_title)
            .map(strip_opt_quotes)
            .unwrap_or(trailing_title)
            .trim();
        if !plain.is_empty() {
            title = Some(plain.to_owned());
        }
    }
    if id.is_empty() {
        id = format!("ISS-{}", fallback_seq + 1);
    }
    IssueAttrs {
        id,
        owner,
        status,
        title,
    }
}

pub(crate) fn parse_example_attrs(arg: &str, fallback_seq: usize) -> ExampleAttrs {
    let (attr_block, trailing_title) = split_brace_attrs_and_title(arg);
    let mut id = String::new();
    let mut title = None;
    for token in split_attr_tokens(attr_block) {
        let Some((raw_key, raw_val)) = token.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = strip_opt_quotes(raw_val.trim()).trim();
        match key.as_str() {
            "id" if !val.is_empty() => id = val.to_owned(),
            "title" | "label" if !val.is_empty() => title = Some(val.to_owned()),
            _ => {}
        }
    }
    if title.is_none() && !trailing_title.is_empty() {
        let plain = parse_bracket_or_plain_title(trailing_title)
            .map(strip_opt_quotes)
            .unwrap_or(trailing_title)
            .trim();
        if !plain.is_empty() {
            title = Some(plain.to_owned());
        }
    }
    if id.is_empty() {
        id = format!("ex-{}", fallback_seq + 1);
    }
    ExampleAttrs { id, title }
}

pub(crate) fn parse_algorithm_attrs(arg: &str, fallback_seq: usize) -> AlgorithmAttrs {
    let (attr_block, trailing_title) = split_brace_attrs_and_title(arg);
    let mut id = String::new();
    let mut title = None;
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    let mut invariants = Vec::new();
    for token in split_attr_tokens(attr_block) {
        let Some((raw_key, raw_val)) = token.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = strip_opt_quotes(raw_val.trim()).trim();
        match key.as_str() {
            "id" if !val.is_empty() => id = val.to_owned(),
            "title" | "name" | "label" if !val.is_empty() => title = Some(val.to_owned()),
            "input" | "inputs" => {
                for item in val.split([',', ';']) {
                    let t = item.trim();
                    if !t.is_empty() {
                        inputs.push(t.to_owned());
                    }
                }
            }
            "output" | "outputs" => {
                for item in val.split([',', ';']) {
                    let t = item.trim();
                    if !t.is_empty() {
                        outputs.push(t.to_owned());
                    }
                }
            }
            "invariant" | "invariants" => {
                for item in val.split(';') {
                    let t = item.trim();
                    if !t.is_empty() {
                        invariants.push(t.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    if title.is_none() && !trailing_title.is_empty() {
        let plain = parse_bracket_or_plain_title(trailing_title)
            .map(strip_opt_quotes)
            .unwrap_or(trailing_title)
            .trim();
        if !plain.is_empty() {
            title = Some(plain.to_owned());
        }
    }
    if id.is_empty() {
        id = format!("algo-{}", fallback_seq + 1);
    }
    AlgorithmAttrs {
        id,
        title,
        inputs,
        outputs,
        invariants,
    }
}

pub(super) fn parse_index_directive(info: &str) -> Option<Option<String>> {
    let trimmed = info.trim();
    let (name, tail) = split_name_tail(trimmed)?;
    if !name.eq_ignore_ascii_case("index") {
        return None;
    }
    let title = parse_bracket_or_plain_title(tail)
        .map(strip_opt_quotes)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some(title)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AutoListKind {
    Figures,
    Tables,
    Requirements,
    Issues,
}

impl AutoListKind {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Figures => "figures",
            Self::Tables => "tables",
            Self::Requirements => "requirements",
            Self::Issues => "issues",
        }
    }
}

pub(super) fn parse_auto_list_directive(info: &str) -> Option<(AutoListKind, Option<String>)> {
    let trimmed = info.trim();
    let (name, tail) = split_name_tail(trimmed)?;
    let kind = match name.to_ascii_lowercase().as_str() {
        "list-of-figures" => AutoListKind::Figures,
        "list-of-tables" => AutoListKind::Tables,
        "list-of-requirements" => AutoListKind::Requirements,
        "list-of-issues" => AutoListKind::Issues,
        _ => return None,
    };
    let title = parse_bracket_or_plain_title(tail)
        .map(strip_opt_quotes)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some((kind, title))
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

pub(super) fn is_columnbreak(info: &str) -> bool {
    let Some((name, tail)) = split_name_tail(info.trim()) else {
        return false;
    };
    name.eq_ignore_ascii_case("columnbreak") && tail.trim().is_empty()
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SectionBreak {
    NextPage,
    OddPage,
    EvenPage,
    Continuous,
    NextColumn,
}

impl SectionBreak {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::NextPage => "next-page",
            Self::OddPage => "odd-page",
            Self::EvenPage => "even-page",
            Self::Continuous => "continuous",
            Self::NextColumn => "next-column",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SectionAttrs {
    pub(super) break_kind: Option<SectionBreak>,
    pub(super) size: Option<String>,
    pub(super) orientation: Option<&'static str>,
    pub(super) margin: Option<String>,
    pub(super) columns: Option<u8>,
    pub(super) column_separator: bool,
    pub(super) page_number: Option<u32>,
    pub(super) header: Option<String>,
    pub(super) footer: Option<String>,
}

pub(super) enum SectionDirective {
    Start(SectionAttrs),
    End,
}

fn parse_section_break_value(raw: &str) -> Option<SectionBreak> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "next-page" | "nextpage" | "page" => Some(SectionBreak::NextPage),
        "odd-page" | "oddpage" | "right" | "recto" => Some(SectionBreak::OddPage),
        "even-page" | "evenpage" | "left" | "verso" => Some(SectionBreak::EvenPage),
        "continuous" => Some(SectionBreak::Continuous),
        "next-column" | "nextcolumn" | "column" => Some(SectionBreak::NextColumn),
        _ => None,
    }
}

pub(super) fn parse_section_directive(info: &str) -> Option<SectionDirective> {
    let trimmed = info.trim();
    let (name, tail) = split_name_tail(trimmed)?;
    if !name.eq_ignore_ascii_case("section") {
        return None;
    }
    let tokens = split_attr_tokens(tail.trim());
    if tokens.is_empty() {
        return None;
    }
    if tokens.len() == 1 && tokens[0].eq_ignore_ascii_case("end") {
        return Some(SectionDirective::End);
    }

    let mut attrs = SectionAttrs::default();
    let mut recognized = false;
    for token in tokens {
        if let Some((raw_key, raw_val)) = token.split_once('=') {
            let key = raw_key.trim().to_ascii_lowercase();
            let val = strip_opt_quotes(raw_val.trim()).trim();
            match key.as_str() {
                "break" => {
                    if let Some(brk) = parse_section_break_value(val) {
                        attrs.break_kind = Some(brk);
                        recognized = true;
                    }
                }
                "size" | "paper" => {
                    if let Some(clean) = crate::export::output::sanitize_css_page_value(val) {
                        attrs.size = Some(clean);
                        recognized = true;
                    }
                }
                "orientation" => match val.to_ascii_lowercase().as_str() {
                    "landscape" => {
                        attrs.orientation = Some("landscape");
                        recognized = true;
                    }
                    "portrait" => {
                        attrs.orientation = Some("portrait");
                        recognized = true;
                    }
                    _ => {}
                },
                "margin" | "margins" => {
                    if let Some(clean) = crate::export::output::sanitize_css_page_value(val) {
                        attrs.margin = Some(clean);
                        recognized = true;
                    }
                }
                "columns" | "cols" => {
                    if let Ok(n) = val.parse::<u8>()
                        && (1..=6).contains(&n)
                    {
                        attrs.columns = Some(n);
                        recognized = true;
                    }
                }
                "column_separator" | "column-separator" | "column_rule" | "column-rule" => {
                    match val.to_ascii_lowercase().as_str() {
                        "true" | "1" | "yes" | "on" => {
                            attrs.column_separator = true;
                            recognized = true;
                        }
                        "false" | "0" | "no" | "off" => {
                            attrs.column_separator = false;
                            recognized = true;
                        }
                        _ => {}
                    }
                }
                "page_number" | "page-number" => {
                    if let Ok(n) = val.parse::<u32>()
                        && n >= 1
                    {
                        attrs.page_number = Some(n);
                        recognized = true;
                    }
                }
                "header" if !val.is_empty() => {
                    attrs.header = Some(val.to_owned());
                    recognized = true;
                }
                "footer" if !val.is_empty() => {
                    attrs.footer = Some(val.to_owned());
                    recognized = true;
                }
                _ => {}
            }
        } else if attrs.break_kind.is_none()
            && let Some(brk) = parse_section_break_value(token)
        {
            attrs.break_kind = Some(brk);
            recognized = true;
        }
    }

    recognized.then_some(SectionDirective::Start(attrs))
}

pub(super) fn find_section_end<'a>(
    rest: &'a [Line<'a>],
    open: &Fence<'_>,
) -> (&'a [Line<'a>], usize) {
    let mut code = None::<(u8, usize)>;
    let mut colons = Vec::<usize>::new();

    for (idx, line) in rest.iter().enumerate() {
        let Some(marker) = line.marker() else {
            continue;
        };
        if let Some((kind, width)) = code {
            if marker.marker == kind && marker.width >= width && marker.info.is_empty() {
                code = None;
            }
        } else if marker.marker != b':' {
            code = Some((marker.marker, marker.width));
        } else if colons.is_empty() {
            if marker.info.is_empty() && marker.width >= open.width {
                return (&rest[..idx], idx + 1);
            }
            match parse_section_directive(marker.info) {
                Some(SectionDirective::End) => return (&rest[..idx], idx + 1),
                Some(SectionDirective::Start(_)) => return (&rest[..idx], idx),
                None => {
                    if container_name(marker.info).is_some() {
                        colons.push(marker.width);
                    }
                }
            }
        } else if container_name(marker.info).is_some() {
            colons.push(marker.width);
        } else if marker.info.is_empty()
            && colons.last().is_some_and(|&width| marker.width >= width)
        {
            colons.pop();
        }
    }

    (rest, rest.len())
}

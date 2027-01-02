// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{ops::Range, sync::LazyLock};

use pulldown_cmark::{CowStr, Event};
use regex::Regex;

const DELIMITERS: [char; 12] = ['@', '{', '}', '《', '》', '=', '+', '^', '~', '[', ']', '!'];

pub(crate) type SpannedEvent<'a> = (Event<'a>, Range<usize>);

// Fold only complete, attribute-free inline pairs around plain text. Code
// events keep the key label opaque to extension matching, citations and links.
pub(crate) fn keycaps<'a>(events: impl Iterator<Item = SpannedEvent<'a>>) -> Vec<SpannedEvent<'a>> {
    let mut output: Vec<SpannedEvent<'a>> = Vec::new();
    let mut open = None;
    for (event, range) in events {
        match &event {
            Event::InlineHtml(tag) if tag.eq_ignore_ascii_case("<kbd>") => {
                open = Some(output.len())
            }
            Event::InlineHtml(tag) if tag.eq_ignore_ascii_case("</kbd>") => {
                if let Some(index) = open.take() {
                    let mut key = String::new();
                    for (item, _) in &output[index + 1..] {
                        if let Event::Text(value) = item {
                            key.push_str(value);
                        }
                    }
                    let key = key.trim();
                    if !key.is_empty() {
                        let start = output[index].1.start;
                        output.truncate(index);
                        output.push((Event::Code(format!("[{key}]").into()), start..range.end));
                        continue;
                    }
                }
            }
            Event::Text(_) => {}
            _ => open = None,
        }
        output.push((event, range));
    }
    output
}

static EXTENSIONS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?P<citation>\[(?:[A-Za-z0-9.,: \t\p{Han}\p{Hiragana}\p{Katakana}-]{1,40}[ \t]+)?-?@[A-Za-z0-9_.-]+(?:,[^;\[\]\r\n]+)?(?:;[ \t]*(?:[A-Za-z0-9.,: \t\p{Han}\p{Hiragana}\p{Katakana}-]{1,40}[ \t]+)?-?@[A-Za-z0-9_.-]+(?:,[^;\[\]\r\n]+)?)*\])|",
        r"(?P<crossref>@(?:(?:fig|tbl|eq|sec|lst|algo|def|ex|thm|lem|prop|cor):[a-zA-Z0-9_-]+|policy:[a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+)*))|",
        r"(?P<narrative_citation>@[A-Za-z0-9_-](?:[A-Za-z0-9_.-]*[A-Za-z0-9_-])?)|",
        r"(?P<term>\[\[term:[^\[\]|\r\n]+(?:\|[^\[\]\r\n]*)?\]\])|",
        r"(?P<entityref>\[\[(?:law|req|policy|ctrl|op|wf|rule|decision|adr|test|screen|threat|model|dataset|tool|skill|slo|event|ref|err|algo|issue|glyph):[^\[\]|\r\n]+(?:\|[^\[\]\r\n]*)?\]\])|",
        r"(?P<wiki>!?\[\[[^\[\]\r\n]+\]\])|",
        r"\{(?P<base>[^{}|\r\n]+)\|(?P<ruby>[^{}|\r\n]+)(?:\|(?P<ruby_under>[^{}|\r\n]+))?\}",
        r"|《《(?P<dots>[^《》\r\n]+)》》",
        r"|\[(?P<index_text>[^\[\]\r\n]+)\]\{\.index(?P<index_attrs>(?:[ \t]+[^\}\r\n]+)?)\}",
        r"|\[(?P<sidenote_text>[^\[\]\r\n]+)\]\{\.sidenote\}",
        r"|\[(?P<japanese>[^\[\]\r\n]+)\]\{\.(?P<style>tcy|warichu|emphasis|em|kaeriten|okurigana|tateten|nobr|horizontal|smallcaps|dropcap)\}",
        r"|\[(?P<generic_span_text>[^\[\]\r\n]+)\]\{(?P<generic_span_attrs>[#\.][^\}\r\n]{1,160})\}",
        r"|(?:｜(?P<explicit>[^｜《》\r\n]+)|(?P<han>[\p{Han}\u{e0100}-\u{e01ef}]+))《(?P<reading>[^《》\r\n]+)》",
        r"|==(?P<mark>[^=\r\n]+)==|\+\+(?P<underline>[^+\r\n]+)\+\+",
        r"|\^(?P<sup>[^\^\s]+)\^|~(?P<sub>[^~\s]+)~",
    )).expect("fixed inline syntax")
});

pub(crate) fn escaped(source: &str, offset: usize) -> bool {
    source.as_bytes()[..offset]
        .iter()
        .rev()
        .take_while(|&&b| b == b'\\')
        .count()
        % 2
        == 1
}

pub(crate) struct TextRun {
    text: String,
    literal: Vec<usize>,
    offsets: Vec<(usize, usize)>,
}

impl TextRun {
    pub(crate) fn read(events: &[SpannedEvent<'_>], source: &str) -> (Self, usize) {
        let mut run = Self {
            text: String::new(),
            literal: Vec::new(),
            offsets: Vec::new(),
        };
        let mut consumed = 0;
        for (event, range) in events {
            let Event::Text(text) = event else { break };
            if text.starts_with(DELIMITERS) {
                let raw = &source[range.clone()];
                if escaped(source, range.start) || (raw.starts_with('&') && raw != text.as_ref()) {
                    run.literal.push(run.text.len());
                }
            }
            run.offsets.push((run.text.len(), range.start));
            run.text.push_str(text);
            consumed += 1;
        }
        (run, consumed)
    }

    pub(crate) fn spans(&self) -> impl Iterator<Item = Span<'_>> {
        let text = self.text.as_str();
        let mut cursor = 0;
        let mut matches = EXTENSIONS.captures_iter(text);
        let mut pending = None;
        std::iter::from_fn(move || {
            if let Some(span) = pending.take() {
                return Some(span);
            }
            for captures in matches.by_ref() {
                let whole = captures.get(0).expect("whole match");
                let get = |name| captures.name(name).map(|capture| capture.as_str());
                let source_offset = || {
                    let part = self
                        .offsets
                        .partition_point(|&(start, _)| start <= whole.start());
                    let (start, source_start) = self.offsets[part - 1];
                    source_start + whole.start() - start
                };
                let span = if let Some(citation) = get("citation") {
                    Span::Citation(citation, source_offset())
                } else if let Some(reference) = get("crossref") {
                    if text.as_bytes()[..whole.start()]
                        .last()
                        .is_some_and(u8::is_ascii_alphanumeric)
                    {
                        continue;
                    }
                    Span::CrossRef(reference, source_offset())
                } else if let Some(narrative) = get("narrative_citation") {
                    if text.as_bytes()[..whole.start()].last().is_some_and(|&b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+')
                    }) {
                        continue;
                    }
                    Span::NarrativeCitation(narrative)
                } else if let Some(term) = get("term") {
                    Span::Term(term, source_offset())
                } else if let Some(entityref) = get("entityref") {
                    Span::EntityRef(entityref, source_offset())
                } else if let Some(wiki) = get("wiki") {
                    Span::Wiki(wiki, source_offset())
                } else if let (Some(base), Some(reading)) = (get("base"), get("ruby")) {
                    Span::Ruby(base, reading, get("ruby_under"))
                } else if let Some(reading) = get("reading") {
                    let base = get("explicit").or_else(|| get("han")).expect("ruby base");
                    Span::Ruby(base, reading, None)
                } else if let Some(value) = get("dots") {
                    Span::Japanese("sorane-emphasis", value)
                } else if let Some(value) = get("index_text") {
                    Span::IndexTerm(value, get("index_attrs").unwrap_or(""))
                } else if let Some(value) = get("sidenote_text") {
                    Span::Sidenote(value)
                } else if let Some(value) = get("japanese") {
                    let class = match get("style") {
                        Some("tcy") => "sorane-tcy",
                        Some("warichu") => "sorane-warichu",
                        Some("kaeriten") => "sorane-kaeriten",
                        Some("okurigana") => "sorane-okurigana",
                        Some("tateten") => "sorane-tateten",
                        Some("nobr") => "sorane-nobr",
                        Some("horizontal") => "sorane-horizontal",
                        Some("smallcaps") => "sorane-smallcaps",
                        Some("dropcap") => "sorane-dropcap",
                        _ => "sorane-emphasis",
                    };
                    Span::Japanese(class, value)
                } else if let Some(value) = get("generic_span_text") {
                    let raw_attrs = get("generic_span_attrs").unwrap_or("");
                    if crate::render::safe_html::parse_brace_attrs(&format!("{{{raw_attrs}}}"))
                        .is_none()
                    {
                        continue;
                    }
                    Span::Attrs(value, raw_attrs)
                } else if let Some(value) = get("mark") {
                    Span::Styled("mark", value)
                } else if let Some(value) = get("underline") {
                    Span::Styled("u", value)
                } else if let Some(value) = get("sup") {
                    Span::Styled("sup", value)
                } else {
                    Span::Styled("sub", get("sub").expect("subscript"))
                };
                let contains_literal_delimiter = self
                    .literal
                    .iter()
                    .skip(self.literal.partition_point(|&p| p < whole.start()))
                    .take_while(|&&p| p < whole.end())
                    .next()
                    .is_some();
                let touches_tilde = matches!(span, Span::Styled("sub", _))
                    && (text[..whole.start()].ends_with('~')
                        || text[whole.end()..].starts_with('~'));
                let escaped_change = matches!(span, Span::Styled("u" | "mark", _))
                    && text[..whole.start()].ends_with('{')
                    && text[whole.end()..].starts_with('}')
                    && self.literal.binary_search(&(whole.start() - 1)).is_ok();
                if contains_literal_delimiter || touches_tilde || escaped_change {
                    continue;
                }
                let before = &text[cursor..whole.start()];
                cursor = whole.end();
                return if before.is_empty() {
                    Some(span)
                } else {
                    pending = Some(span);
                    Some(Span::Text(before))
                };
            }
            let rest = &text[cursor..];
            cursor = text.len();
            (!rest.is_empty()).then_some(Span::Text(rest))
        })
    }
}

pub(crate) enum Span<'a> {
    Text(&'a str),
    Ruby(&'a str, &'a str, Option<&'a str>),
    Citation(&'a str, usize),
    NarrativeCitation(&'a str),
    CrossRef(&'a str, usize),
    Term(&'a str, usize),
    EntityRef(&'a str, usize),
    Wiki(&'a str, usize),
    Styled(&'static str, &'a str),
    Japanese(&'static str, &'a str),
    Attrs(&'a str, &'a str),
    IndexTerm(&'a str, &'a str),
    Sidenote(&'a str),
}

pub(crate) fn parse_index_term_attrs(
    text: &str,
    raw_attrs: &str,
) -> (String, Option<String>, Option<String>) {
    let mut term = text.trim().to_owned();
    let mut sub: Option<String> = None;
    let mut sort: Option<String> = None;

    let bytes = raw_attrs.as_bytes();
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
        let token = &raw_attrs[start..i];
        if let Some((raw_k, raw_v)) = token.split_once('=') {
            let key = raw_k.trim().to_ascii_lowercase();
            let val = raw_v
                .trim()
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| {
                    raw_v
                        .trim()
                        .strip_prefix('\'')
                        .and_then(|s| s.strip_suffix('\''))
                })
                .unwrap_or(raw_v.trim())
                .trim();
            if val.is_empty() {
                continue;
            }
            match key.as_str() {
                "term" | "index" | "key" => term = val.to_owned(),
                "sub" | "subentry" => sub = Some(val.to_owned()),
                "sort" | "yomi" | "reading" => sort = Some(val.to_owned()),
                _ => {}
            }
        }
    }
    (term, sub, sort)
}

pub(crate) fn render_index_term_html_with_id(
    text: &str,
    term: &str,
    sub: Option<&str>,
    sort: Option<&str>,
    id: Option<&str>,
) -> String {
    let mut out = String::from("<span class=\"sorane-index-term\"");
    if let Some(id) = id {
        out.push_str(&format!(" id=\"{}\"", escape(id)));
    }
    out.push_str(&format!(" data-index=\"{}\"", escape(term)));
    if let Some(s) = sub {
        out.push_str(&format!(" data-index-sub=\"{}\"", escape(s)));
    }
    if let Some(s) = sort {
        out.push_str(&format!(" data-index-sort=\"{}\"", escape(s)));
    }
    out.push('>');
    escape_into(&mut out, text);
    out.push_str("</span>");
    out
}

fn render_index_term_html(text: &str, raw_attrs: &str) -> String {
    let (term, sub, sort) = parse_index_term_attrs(text, raw_attrs);
    render_index_term_html_with_id(text, &term, sub.as_deref(), sort.as_deref(), None)
}

impl<'a> Span<'a> {
    pub(crate) fn text(&self) -> &'a str {
        match *self {
            Self::Text(text)
            | Self::Citation(text, _)
            | Self::NarrativeCitation(text)
            | Self::CrossRef(text, _)
            | Self::Term(text, _)
            | Self::EntityRef(text, _)
            | Self::Wiki(text, _)
            | Self::Ruby(text, _, _)
            | Self::Styled(_, text)
            | Self::Japanese(_, text)
            | Self::Attrs(text, _)
            | Self::IndexTerm(text, _)
            | Self::Sidenote(text) => text,
        }
    }

    pub(crate) fn event(self) -> Event<'static> {
        match self {
            Self::Text(text)
            | Self::Citation(text, _)
            | Self::NarrativeCitation(text)
            | Self::CrossRef(text, _)
            | Self::Term(text, _)
            | Self::EntityRef(text, _)
            | Self::Wiki(text, _) => Event::Text(text.to_owned().into()),
            Self::Ruby(base, reading, None) => html(format!(
                "<ruby>{}<rt>{}</rt></ruby>",
                escape(base),
                escape(reading)
            )),
            Self::Ruby(base, reading, Some(under)) => html(format!(
                "<ruby>{}<rt>{}</rt><rtc>{}</rtc></ruby>",
                escape(base),
                escape(reading),
                escape(under)
            )),
            Self::Japanese(class, text) => {
                html(format!("<span class=\"{class}\">{}</span>", escape(text)))
            }
            Self::Attrs(text, raw_attrs) => {
                let mut open = String::from("<span");
                if let Some(attrs) =
                    crate::render::safe_html::parse_brace_attrs(&format!("{{{raw_attrs}}}"))
                {
                    if let Some(ref id) = attrs.id {
                        open.push_str(&format!(" id=\"{}\"", escape(id)));
                    }
                    if !attrs.classes.is_empty() {
                        open.push_str(&format!(
                            " class=\"{}\"",
                            attrs
                                .classes
                                .iter()
                                .map(|c| escape(c))
                                .collect::<Vec<_>>()
                                .join(" ")
                        ));
                    }
                }
                open.push('>');
                html(format!("{open}{}</span>", escape(text)))
            }
            Self::IndexTerm(text, attrs) => html(render_index_term_html(text, attrs)),
            Self::Sidenote(text) => html(format!(
                "<span class=\"sorane-sidenote\" role=\"doc-footnote\">{}</span>",
                escape(text)
            )),
            Self::Styled(tag, text) => html(format!("<{tag}>{}</{tag}>", escape(text))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EntityRef<'a> {
    pub(crate) prefix: &'a str,
    pub(crate) id: &'a str,
    pub(crate) label: Option<&'a str>,
}

impl<'a> EntityRef<'a> {
    pub(crate) fn parse(raw: &'a str) -> Option<Self> {
        let inner = raw.strip_prefix("[[")?.strip_suffix("]]")?;
        let (target, label) = match inner.split_once('|') {
            Some((t, l)) => {
                let trimmed = l.trim();
                (t, (!trimmed.is_empty()).then_some(trimmed))
            }
            None => (inner, None),
        };
        let (prefix, id) = target.split_once(':')?;
        let prefix = prefix.trim();
        let id = id.trim();
        if id.is_empty() || !crate::analysis::spec_extract::ENTITY_REF_PREFIXES.contains(&prefix) {
            return None;
        }
        Some(Self { prefix, id, label })
    }
}

pub(crate) fn html(value: String) -> Event<'static> {
    Event::InlineHtml(value.into())
}

pub(crate) fn escape_into(output: &mut String, value: &str) {
    let mut last = 0usize;
    for (idx, ch) in value.char_indices() {
        let replacement = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\0' => "\u{fffd}",
            _ => continue,
        };
        if idx > last {
            output.push_str(&value[last..idx]);
        }
        output.push_str(replacement);
        last = idx + ch.len_utf8();
    }
    if last < value.len() {
        output.push_str(&value[last..]);
    }
}

pub(crate) fn escape(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    escape_into(&mut output, value);
    output
}

pub(crate) fn safe_url(url: &str, image: bool) -> bool {
    if url.chars().any(|ch| ch.is_ascii_control() || ch == '\\') {
        return false;
    }
    let first_component = url.trim().split(['/', '?', '#']).next().unwrap_or_default();
    match first_component.split_once(':') {
        None => true,
        Some((scheme, _)) => {
            scheme.eq_ignore_ascii_case("https")
                || scheme.eq_ignore_ascii_case("http")
                || (!image
                    && (scheme.eq_ignore_ascii_case("mailto")
                        || scheme.eq_ignore_ascii_case("tel")))
        }
    }
}

pub(crate) fn web_url(url: CowStr<'_>) -> CowStr<'_> {
    let path_end = url.find(['?', '#']).unwrap_or(url.len());
    let (path, suffix) = url.split_at(path_end);
    if path.contains(':') || path.starts_with("//") || path.len() <= 3 {
        return url;
    }
    let Some(extension) = path.get(path.len() - 3..) else {
        return url;
    };
    if extension.eq_ignore_ascii_case(".md") {
        let stem = &path[..path.len() - 3];
        if !stem.is_empty() && !stem.ends_with('/') {
            return format!("{stem}.html{suffix}").into();
        }
    }
    url
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Strict, XSS-safe allowlist sanitizer for opt-in raw HTML (`allow_safe_html`)
//! and parser for Pandoc/VFM brace attributes (`{#id .class1 .class2}`).

use pulldown_cmark::CowStr;

use crate::inline::{escape_into, safe_url, web_url};

const ALLOWED_HTML_TAGS: &[&str] = &[
    "a",
    "abbr",
    "article",
    "aside",
    "b",
    "blockquote",
    "br",
    "caption",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "details",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "i",
    "img",
    "ins",
    "li",
    "main",
    "mark",
    "nav",
    "nobr",
    "ol",
    "p",
    "pre",
    "q",
    "rb",
    "rp",
    "rt",
    "rtc",
    "ruby",
    "s",
    "section",
    "small",
    "span",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "u",
    "ul",
];

const VOID_HTML_TAGS: &[&str] = &["br", "col", "hr", "img"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BraceAttrs {
    pub(crate) id: Option<String>,
    pub(crate) classes: Vec<String>,
}

/// Validates an ASCII CSS class identifier (`[A-Za-z_-][A-Za-z0-9_-]*`, length `1..=128`).
pub(crate) fn is_valid_css_class(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.is_empty() || bytes.len() > 128 {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_alphabetic() || first == b'_' || first == b'-') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Parses Pandoc/VFM brace attributes strictly containing `#id` and/or `.class` tokens.
pub(crate) fn parse_brace_attrs(raw: &str) -> Option<BraceAttrs> {
    let inner = raw.trim().strip_prefix('{')?.strip_suffix('}')?.trim();
    if inner.is_empty() || inner.contains(['|', '=', '"', '\'', '<', '>']) {
        return None;
    }
    let mut id: Option<String> = None;
    let mut classes: Vec<String> = Vec::new();
    for token in inner.split_whitespace() {
        if let Some(rest) = token.strip_prefix('#') {
            if !super::valid_id(rest) {
                return None;
            }
            id = Some(rest.to_owned());
        } else {
            let rest = token.strip_prefix('.')?;
            if !is_valid_css_class(rest) {
                return None;
            }
            if !classes.iter().any(|existing| existing == rest) {
                classes.push(rest.to_owned());
            }
        }
    }
    if id.is_none() && classes.is_empty() {
        return None;
    }
    Some(BraceAttrs { id, classes })
}

/// Sanitizes a raw HTML block or inline fragment using a strict tag and attribute allowlist.
///
/// Comments (including internal `<!--sorane-sl:N-->` markers), doctypes, processing
/// instructions, malformed tags, prose placeholders like `<issuer のホスト>`, and
/// disallowed tags (`<script>`, `<style>`, `<iframe>`, `<svg>`, etc.) are escaped.
pub(crate) fn sanitize_raw_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let Some(rel_lt) = raw[i..].find('<') else {
            escape_text_chunk(&mut out, &raw[i..]);
            break;
        };
        let lt = i + rel_lt;
        if lt > i {
            escape_text_chunk(&mut out, &raw[i..lt]);
        }

        // Escape comments so user HTML cannot spoof internal markers like <!--sorane-sl:N-->.
        if raw[lt..].starts_with("<!--") {
            let end = raw[lt + 4..]
                .find("-->")
                .map(|rel| lt + 4 + rel + 3)
                .unwrap_or(bytes.len());
            escape_into(&mut out, &raw[lt..end]);
            i = end;
            continue;
        }

        // Escape doctypes, CDATA, and processing instructions.
        if bytes.get(lt + 1).is_some_and(|&b| b == b'!' || b == b'?') {
            let end = find_tag_end(raw, lt)
                .map(|pos| pos + 1)
                .unwrap_or(bytes.len());
            escape_into(&mut out, &raw[lt..end]);
            i = end;
            continue;
        }

        let Some(gt) = find_tag_end(raw, lt) else {
            escape_into(&mut out, &raw[lt..]);
            break;
        };
        let token = &raw[lt..=gt];
        if let Some(sanitized) = sanitize_single_tag(token) {
            out.push_str(&sanitized);
        } else {
            escape_into(&mut out, token);
        }
        i = gt + 1;
    }

    out
}

fn escape_text_chunk(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\0' => out.push('\u{fffd}'),
            _ => out.push(ch),
        }
    }
}

fn find_tag_end(raw: &str, start: usize) -> Option<usize> {
    crate::util::find_html_tag_end(raw.as_bytes(), start)
}

fn sanitize_single_tag(token: &str) -> Option<String> {
    let inner = token.strip_prefix('<')?.strip_suffix('>')?;
    if inner.is_empty() {
        return None;
    }

    // Closing tag: </tag>
    if let Some(rest) = inner.strip_prefix('/') {
        let name = rest.trim_end();
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric())
            || !name.as_bytes()[0].is_ascii_alphabetic()
        {
            return None;
        }
        let lower = name.to_ascii_lowercase();
        if !ALLOWED_HTML_TAGS.contains(&lower.as_str()) || VOID_HTML_TAGS.contains(&lower.as_str())
        {
            return None;
        }
        return Some(format!("</{lower}>"));
    }

    // Opening or self-closing tag: <tag attrs... /?>
    let bytes = inner.as_bytes();
    if !bytes[0].is_ascii_alphabetic() {
        return None;
    }
    let mut name_end = 1;
    while name_end < bytes.len() && bytes[name_end].is_ascii_alphanumeric() {
        name_end += 1;
    }
    let lower = inner[..name_end].to_ascii_lowercase();
    if !ALLOWED_HTML_TAGS.contains(&lower.as_str()) {
        return None;
    }
    let mut rest = &inner[name_end..];
    if let Some(first) = rest.chars().next()
        && !(first.is_ascii_whitespace() || first == '/')
    {
        return None;
    }

    // Parse attributes strictly; abort (and escape entire tag) if malformed.
    rest = rest.trim_start();
    if let Some(stripped) = rest.strip_suffix('/') {
        rest = stripped.trim_end();
    }
    let attrs = parse_raw_attributes(rest)?;

    let mut out = String::with_capacity(lower.len() + 2 + attrs.len() * 16);
    out.push('<');
    out.push_str(&lower);

    for (attr_name, attr_val) in attrs {
        match attr_name.as_str() {
            "id" => {
                let v = decode_basic_entities(&attr_val);
                if is_valid_html_id(v.trim()) {
                    push_attr(&mut out, "id", v.trim());
                }
            }
            "class" => {
                let v = decode_basic_entities(&attr_val);
                let valid: Vec<&str> = v
                    .split_whitespace()
                    .filter(|tok| is_valid_css_class(tok))
                    .collect();
                if !valid.is_empty() {
                    push_attr(&mut out, "class", &valid.join(" "));
                }
            }
            "role" => {
                let v = decode_basic_entities(&attr_val);
                let trimmed = v.trim();
                if !trimmed.is_empty()
                    && trimmed.len() <= 64
                    && trimmed
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                {
                    push_attr(&mut out, "role", trimmed);
                }
            }
            "lang" => {
                let v = decode_basic_entities(&attr_val);
                let trimmed = v.trim();
                if !trimmed.is_empty()
                    && trimmed.len() <= 32
                    && trimmed
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                {
                    push_attr(&mut out, "lang", trimmed);
                }
            }
            "dir" => {
                let v = decode_basic_entities(&attr_val);
                let trimmed = v.trim().to_ascii_lowercase();
                if matches!(trimmed.as_str(), "ltr" | "rtl" | "auto") {
                    push_attr(&mut out, "dir", &trimmed);
                }
            }
            "title" => {
                let v = decode_basic_entities(&attr_val);
                push_attr(&mut out, "title", &v);
            }
            "aria-label" => {
                let v = decode_basic_entities(&attr_val);
                push_attr(&mut out, "aria-label", &v);
            }
            "aria-hidden" => {
                let v = decode_basic_entities(&attr_val);
                let trimmed = v.trim().to_ascii_lowercase();
                if matches!(trimmed.as_str(), "true" | "false") {
                    push_attr(&mut out, "aria-hidden", &trimmed);
                }
            }
            "href" if lower == "a" => {
                let decoded = decode_basic_entities(&attr_val);
                let trimmed = decoded.trim();
                if safe_url(trimmed, false) {
                    let rewritten = web_url(CowStr::Borrowed(trimmed));
                    push_attr(&mut out, "href", rewritten.as_ref());
                }
            }
            "src" if lower == "img" => {
                let decoded = decode_basic_entities(&attr_val);
                let trimmed = decoded.trim();
                if safe_url(trimmed, true) {
                    push_attr(&mut out, "src", trimmed);
                }
            }
            "alt" if lower == "img" => {
                let v = decode_basic_entities(&attr_val);
                push_attr(&mut out, "alt", &v);
            }
            "width" | "height" if lower == "img" => {
                let v = decode_basic_entities(&attr_val);
                let trimmed = v.trim();
                if is_valid_dimension(trimmed) {
                    push_attr(&mut out, &attr_name, trimmed);
                }
            }
            "colspan" | "rowspan" if matches!(lower.as_str(), "td" | "th") => {
                let v = decode_basic_entities(&attr_val);
                if let Ok(n) = v.trim().parse::<u16>()
                    && (1..=100).contains(&n)
                {
                    push_attr(&mut out, &attr_name, &n.to_string());
                }
            }
            "span" if matches!(lower.as_str(), "col" | "colgroup") => {
                let v = decode_basic_entities(&attr_val);
                if let Ok(n) = v.trim().parse::<u16>()
                    && (1..=1000).contains(&n)
                {
                    push_attr(&mut out, "span", &n.to_string());
                }
            }
            "align" if matches!(lower.as_str(), "td" | "th") => {
                let v = decode_basic_entities(&attr_val);
                let trimmed = v.trim().to_ascii_lowercase();
                if matches!(trimmed.as_str(), "left" | "center" | "right") {
                    push_attr(&mut out, "align", &trimmed);
                }
            }
            "start" if lower == "ol" => {
                let v = decode_basic_entities(&attr_val);
                if let Ok(n) = v.trim().parse::<u32>()
                    && n <= 100_000
                {
                    push_attr(&mut out, "start", &n.to_string());
                }
            }
            "type" if lower == "ol" => {
                let v = decode_basic_entities(&attr_val);
                let trimmed = v.trim();
                if matches!(trimmed, "1" | "a" | "A" | "i" | "I") {
                    push_attr(&mut out, "type", trimmed);
                }
            }
            "open" if lower == "details" => {
                out.push_str(" open");
            }
            _ => {
                // Drop disallowed attributes (on*, style, srcdoc, formaction, etc.).
            }
        }
    }

    out.push('>');
    Some(out)
}

fn push_attr(out: &mut String, name: &str, value: &str) {
    out.push(' ');
    out.push_str(name);
    out.push_str("=\"");
    escape_into(out, value);
    out.push('"');
}

fn is_valid_html_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && !id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\''))
}

fn is_valid_dimension(raw: &str) -> bool {
    let digits = raw
        .strip_suffix("px")
        .or_else(|| raw.strip_suffix('%'))
        .unwrap_or(raw);
    !digits.is_empty() && digits.len() <= 8 && digits.bytes().all(|b| b.is_ascii_digit())
}

fn parse_raw_attributes(raw: &str) -> Option<Vec<(String, String)>> {
    let mut attrs = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'=' | b'/' | b'<' | b'>' | b'"' | b'\'')
        {
            i += 1;
        }
        if i == name_start {
            return None;
        }
        let name = raw[name_start..i].to_ascii_lowercase();
        if !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return None;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            attrs.push((name, String::new()));
            continue;
        }
        i += 1; // skip '='
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let value = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            if i >= bytes.len() {
                return None;
            }
            let v = raw[val_start..i].to_owned();
            i += 1; // skip closing quote
            v
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                if matches!(bytes[i], b'"' | b'\'' | b'<' | b'>' | b'`') {
                    return None;
                }
                i += 1;
            }
            raw[val_start..i].to_owned()
        };
        attrs.push((name, value));
    }

    Some(attrs)
}

fn decode_basic_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        let Some(rel_amp) = input[cursor..].find('&') else {
            out.push_str(&input[cursor..]);
            break;
        };
        let amp = cursor + rel_amp;
        out.push_str(&input[cursor..amp]);
        let rest = &input[amp + 1..];
        let Some(semi_rel) = rest.find(';').filter(|&idx| idx <= 12) else {
            out.push('&');
            cursor = amp + 1;
            continue;
        };
        let entity = &rest[..semi_rel];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "colon" => Some(':'),
            "newline" => Some('\n'),
            "tab" => Some('\t'),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(ch) = decoded {
            out.push(ch);
            cursor = amp + 1 + semi_rel + 1;
        } else {
            out.push('&');
            cursor = amp + 1;
        }
    }
    out
}

pub(crate) fn format_figure_html_with_caption(
    dest_url: &str,
    alt: &str,
    title: &str,
    attrs: &BraceAttrs,
    caption_html: Option<&str>,
) -> String {
    let mut out = String::from("<figure");
    if let Some(ref id) = attrs.id {
        out.push_str(" id=\"");
        escape_into(&mut out, id);
        out.push('"');
    }
    if !attrs.classes.is_empty() {
        out.push_str(" class=\"");
        for (idx, cls) in attrs.classes.iter().enumerate() {
            if idx > 0 {
                out.push(' ');
            }
            escape_into(&mut out, cls);
        }
        out.push('"');
    }
    out.push_str("><img src=\"");
    escape_into(&mut out, dest_url);
    out.push_str("\" alt=\"");
    escape_into(&mut out, alt);
    out.push('"');
    if !title.is_empty() {
        out.push_str(" title=\"");
        escape_into(&mut out, title);
        out.push('"');
    }
    out.push_str(" />");
    if let Some(caption) = caption_html
        && !caption.trim().is_empty()
    {
        out.push_str("<figcaption>");
        out.push_str(caption.trim());
        out.push_str("</figcaption>");
    }
    out.push_str("</figure>\n");
    out
}

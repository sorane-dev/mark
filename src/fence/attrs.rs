// SPDX-License-Identifier: MIT OR Apache-2.0

use std::borrow::Cow;

#[cfg(any(
    feature = "diagrams",
    feature = "specifications",
    feature = "rdf",
    feature = "canvases"
))]
use crate::inline::escape_into;

pub(crate) fn attribute_cow<'a>(attrs: &'a str, name: &str) -> Option<Cow<'a, str>> {
    if attrs.is_empty() || name.is_empty() || !attrs.as_bytes().contains(&b'=') {
        return None;
    }
    let bytes = attrs.as_bytes();
    let mut pos = 0usize;
    let mut prev_ws = true;

    while pos < bytes.len() {
        if !prev_ws {
            match attrs[pos..]
                .char_indices()
                .find(|&(_, c)| c.is_whitespace())
            {
                Some((rel, ch)) => {
                    pos += rel + ch.len_utf8();
                }
                None => break,
            }
        }
        while pos < bytes.len() {
            let Some(ch) = attrs[pos..].chars().next() else {
                break;
            };
            if ch.is_whitespace() {
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        if pos >= bytes.len() {
            break;
        }
        if !bytes[pos].is_ascii_lowercase() {
            if let Some(ch) = attrs[pos..].chars().next() {
                pos += ch.len_utf8();
            }
            prev_ws = false;
            continue;
        }

        let key_start = pos;
        let mut key_end = pos + 1;
        while key_end < bytes.len()
            && matches!(
                bytes[key_end],
                b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'
            )
        {
            key_end += 1;
        }
        if bytes.get(key_end) != Some(&b'=') {
            pos = key_end;
            prev_ws = false;
            continue;
        }

        let key = &attrs[key_start..key_end];
        let val_start = key_end + 1;
        if val_start >= bytes.len() {
            break;
        }

        let first_val_byte = bytes[val_start];
        if first_val_byte == b'"' || first_val_byte == b'\'' {
            let mut i = val_start + 1;
            let mut closed = false;
            while i < bytes.len() {
                let b = bytes[i];
                if b == first_val_byte {
                    closed = true;
                    break;
                }
                if b == b'\\' {
                    let Some(next_ch) = attrs[i + 1..].chars().next() else {
                        break;
                    };
                    if next_ch == '\n' {
                        break;
                    }
                    i += 1 + next_ch.len_utf8();
                    continue;
                }
                i += 1;
            }
            if !closed {
                pos = val_start + 1;
                prev_ws = false;
                continue;
            }
            if key == name {
                return Some(unescape_attr_cow(
                    &attrs[val_start + 1..i],
                    first_val_byte as char,
                ));
            }
            pos = i + 1;
            prev_ws = false;
            continue;
        }

        let Some(first_ch) = attrs[val_start..].chars().next() else {
            break;
        };
        if first_ch.is_whitespace() {
            pos = val_start + first_ch.len_utf8();
            prev_ws = true;
            continue;
        }

        let rel_end = attrs[val_start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            .unwrap_or(bytes.len() - val_start);
        let val_end = val_start + rel_end;
        if key == name {
            return Some(Cow::Borrowed(&attrs[val_start..val_end]));
        }
        pos = val_end;
        prev_ws = false;
    }

    None
}

pub(crate) fn attribute(attrs: &str, name: &str) -> Option<String> {
    attribute_cow(attrs, name).map(Cow::into_owned)
}

fn unescape_attr_cow<'a>(raw: &'a str, quote: char) -> Cow<'a, str> {
    if !raw.as_bytes().contains(&b'\\') {
        return Cow::Borrowed(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some(next) if next == quote => out.push(quote),
                Some(next) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    Cow::Owned(out)
}

pub(crate) fn nonempty_attr(attrs: &str, name: &str) -> Option<String> {
    attribute_cow(attrs, name)
        .filter(|value| !value.trim().is_empty())
        .map(Cow::into_owned)
}

fn parse_optional_uint_token(attrs: &str, name: &str) -> Result<Option<u32>, ()> {
    match attribute_cow(attrs, name) {
        Some(value) => value
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| value.parse::<u32>().ok())
            .flatten()
            .map(Some)
            .ok_or(()),
        None => Ok(None),
    }
}

#[allow(dead_code)]
pub(crate) fn optional_uint_attr(
    attrs: &str,
    name: &str,
    message: impl FnOnce() -> String,
) -> Result<Option<u32>, String> {
    parse_optional_uint_token(attrs, name).map_err(|()| message())
}

#[allow(dead_code)]
pub(crate) fn uint_attr(
    attrs: &str,
    name: &str,
    default: u32,
    min: u32,
    max: u32,
    message: impl FnOnce() -> String,
) -> Result<u32, String> {
    match parse_optional_uint_token(attrs, name) {
        Ok(None) => Ok(default),
        Ok(Some(value)) if (min..=max).contains(&value) => Ok(value),
        Ok(Some(_)) | Err(()) => Err(message()),
    }
}

pub(crate) fn catalog_title(language: &str) -> Option<&'static str> {
    Some(match language {
        "ui-spec" | "screen-spec" => "Screen specification",
        "rev-history" | "revision-history" => "Revision history",
        "raci" => "Responsibility matrix",
        "slo" | "sla" => "Service objectives",
        "stride" | "threat-model" => "Threat model",
        "adr" => "Architecture decision",
        "roadmap" | "gantt" => "Roadmap",
        "incident" | "postmortem" => "Incident report",
        "api" | "http" => "API specification",
        "arch" => "Architecture",
        "state-table" => "State transitions",
        "asyncapi" => "AsyncAPI",
        "test-vectors" => "Test vectors",
        "finding" | "vuln" => "Finding",
        "fw-rule" | "network-matrix" => "Network requirements",
        "iam-matrix" => "Access requirements",
        "terms" | "glossary" => "Terms",
        "references" | "normative-refs" => "References",
        "itu-header" => "ITU document information",
        "iana" => "IANA considerations",
        "conformance" | "ics" | "pics" => "Conformance",
        _ => return None,
    })
}

#[cfg(any(
    feature = "diagrams",
    feature = "specifications",
    feature = "rdf",
    feature = "canvases"
))]
pub(crate) fn table(
    caption: &str,
    headers: &[&str],
    rows: impl IntoIterator<Item = Vec<String>>,
) -> String {
    let mut out = String::with_capacity(128 + caption.len() + headers.len() * 32);
    out.push_str("<table class=\"sorane-spec\"><caption>");
    escape_into(&mut out, caption);
    out.push_str("</caption><thead><tr>");
    for header in headers {
        out.push_str("<th scope=\"col\">");
        escape_into(&mut out, header);
        out.push_str("</th>");
    }
    out.push_str("</tr></thead><tbody>\n");
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            out.push_str("<td>");
            escape_into(&mut out, &cell);
            out.push_str("</td>");
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attribute_cow_matches_regex_edge_cases() {
        assert_eq!(attribute_cow("", "title"), None);
        assert_eq!(attribute_cow("preview diagram", "preview"), None);
        assert_eq!(
            attribute_cow(r#"title="a\"b\\c\x" count=42"#, "title"),
            Some(Cow::Owned(r#"a"b\c\x"#.to_owned()))
        );
        assert_eq!(
            attribute_cow(r#"layout='tree' note='it\'s ok'"#, "note"),
            Some(Cow::Owned("it's ok".to_owned()))
        );
        assert_eq!(
            attribute_cow("layout=table\u{3000}source=true", "source"),
            Some(Cow::Borrowed("true"))
        );
        assert_eq!(
            attribute_cow(r#"foo="unclosed bar=1"#, "bar"),
            Some(Cow::Borrowed("1"))
        );
        assert_eq!(attribute_cow(r#"title="x=1""#, "x"), None);
        assert_eq!(attribute_cow(r#"foo="bar"baz=1"#, "baz"), None);
        assert_eq!(
            attribute_cow(r#"foo=a"b bar=1"#, "foo"),
            Some(Cow::Borrowed("a"))
        );
        assert_eq!(
            attribute_cow(r#"foo=a"b bar=1"#, "bar"),
            Some(Cow::Borrowed("1"))
        );
        assert_eq!(attribute_cow("foo=\"a\\\nb\" bar=1", "foo"), None);
        assert_eq!(
            attribute_cow("foo=\"a\\\nb\" bar=1", "bar"),
            Some(Cow::Borrowed("1"))
        );
    }
}

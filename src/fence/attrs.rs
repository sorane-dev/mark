// SPDX-License-Identifier: MIT OR Apache-2.0

use std::sync::LazyLock;

use regex::Regex;

#[cfg(any(
    feature = "diagrams",
    feature = "specifications",
    feature = "rdf",
    feature = "canvases"
))]
use crate::inline::escape;

static ATTR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:^|\s)([a-z][a-z0-9_-]*)=(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|([^\s"']+))"#,
    )
    .expect("fence attribute pattern")
});

pub(crate) fn attribute(attrs: &str, name: &str) -> Option<String> {
    ATTR.captures_iter(attrs).find_map(|fields| {
        if &fields[1] != name {
            return None;
        }
        if let Some(double) = fields.get(2) {
            Some(unescape_attr(double.as_str(), '"'))
        } else if let Some(single) = fields.get(3) {
            Some(unescape_attr(single.as_str(), '\''))
        } else {
            fields.get(4).map(|plain| plain.as_str().to_owned())
        }
    })
}

fn unescape_attr(raw: &str, quote: char) -> String {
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
    out
}

pub(crate) fn nonempty_attr(attrs: &str, name: &str) -> Option<String> {
    attribute(attrs, name).filter(|value| !value.trim().is_empty())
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
    match attribute(attrs, name) {
        Some(value) => value
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| value.parse::<u32>().ok())
            .flatten()
            .filter(|value| (min..=max).contains(value))
            .ok_or_else(message),
        None => Ok(default),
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
    let mut out = format!(
        "<table class=\"sorane-spec\"><caption>{}</caption><thead><tr>",
        escape(caption)
    );
    for header in headers {
        out.push_str(&format!("<th scope=\"col\">{}</th>", escape(header)));
    }
    out.push_str("</tr></thead><tbody>\n");
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            out.push_str(&format!("<td>{}</td>", escape(&cell)));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table>\n");
    out
}

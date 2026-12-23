// SPDX-License-Identifier: MIT OR Apache-2.0

use pulldown_cmark::{Event, Tag, TagEnd};

use crate::inline::{SpannedEvent, escape};

pub(crate) struct Callout<'a> {
    pub(crate) kind: String,
    pub(crate) tone: &'static str,
    pub(crate) title: &'a str,
    pub(crate) fold: Option<bool>,
}

impl<'a> Callout<'a> {
    pub(crate) fn parse(line: &'a str, definitions: Option<&'a serde_json::Value>) -> Option<Self> {
        let data = line
            .trim_start()
            .strip_prefix('>')?
            .trim_start()
            .strip_prefix("[!")?;
        let (kind, rest) = data.split_once(']')?;
        if !kind.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || !kind
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_'))
        {
            return None;
        }
        let (fold, rest) = if let Some(title) = rest.strip_prefix('+') {
            (Some(true), title)
        } else if let Some(title) = rest.strip_prefix('-') {
            (Some(false), title)
        } else {
            (None, rest)
        };
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let kind_lower = kind.to_ascii_lowercase();
        let rule = definitions.and_then(|rules| rules.get(&kind_lower));
        let tone_override = rule
            .and_then(|rule| rule.get("tone"))
            .and_then(serde_json::Value::as_str);
        let tone = match tone_override
            .unwrap_or(&kind_lower)
            .to_ascii_lowercase()
            .as_str()
        {
            "tip" | "hint" => "tip",
            "important" => "important",
            "warning" | "attention" => "warning",
            "caution" => "caution",
            _ => "note",
        };
        let title = if rest.trim().is_empty() {
            rule.and_then(|rule| rule.get("title"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or(kind)
        } else {
            rest.trim()
        };
        Some(Self {
            kind: kind_lower,
            tone,
            title,
            fold,
        })
    }

    pub(super) fn html(&self) -> (String, &'static str) {
        let attrs = format!(
            "class=\"callout callout-{}\" data-callout=\"{}\"",
            self.tone, self.kind
        );
        let title = escape(self.title);
        if let Some(open) = self.fold {
            let open = if open { " open" } else { "" };
            (
                format!("<details {attrs}{open}>\n<summary>{title}</summary>\n"),
                "</details>\n",
            )
        } else {
            (
                format!("<aside {attrs}>\n<p class=\"callout-title\">{title}</p>\n"),
                "</aside>\n",
            )
        }
    }
}

pub(crate) fn callout_title(events: &[SpannedEvent<'_>], line_end: usize) -> Option<(usize, bool)> {
    let (Event::Start(Tag::Paragraph), paragraph) = events.first()? else {
        return None;
    };
    if paragraph.start >= line_end {
        return None;
    }
    for (index, (event, span)) in events.iter().enumerate().skip(1) {
        match event {
            Event::SoftBreak | Event::HardBreak if span.start <= line_end => {
                return Some((index + 1, true));
            }
            Event::End(TagEnd::Paragraph) if span.end <= line_end + 2 => {
                return Some((index + 1, false));
            }
            _ if span.end > line_end => return None,
            _ => {}
        }
    }
    None
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{fmt::Write as _, sync::LazyLock};

use regex::Regex;

use crate::inline::escape;

static CUE_TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<[^<>\n]+>|&(?:#[xX][0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);|\n")
        .expect("cue text pattern")
});

pub(crate) fn render(source: &str, webvtt: bool, title: Option<&str>) -> Result<String, String> {
    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<_> = normalized.lines().collect();
    let mut index = 0;
    if webvtt {
        if !lines.first().is_some_and(|line| {
            line.strip_prefix("WEBVTT")
                .is_some_and(|tail| tail.is_empty() || tail.starts_with([' ', '\t']))
        }) || !lines.get(1).is_some_and(|line| line.trim().is_empty())
        {
            return Err("expected a WEBVTT header and blank line".into());
        }
        index = 2;
    }

    let mut html = String::from("<figure class=\"transcript\">");
    if let Some(title) = title {
        write!(html, "<figcaption>{}</figcaption>", escape(title)).unwrap();
    }
    html.push_str("<dl>");
    let mut last_start = None;
    let mut ids = std::collections::HashSet::new();
    while index < lines.len() {
        if lines[index].trim().is_empty() {
            index += 1;
            continue;
        }
        let start_line = index + 1;
        let len = lines[index..]
            .iter()
            .take_while(|line| !line.trim().is_empty())
            .count();
        let block = &lines[index..index + len];
        index += len;
        if webvtt && vtt_annotation(block[0], last_start.is_none()) {
            continue;
        }
        let (id, timing, body) = match block {
            [timing, body @ ..] if webvtt && timing.contains("-->") => (None, timing, body),
            [id, timing, body @ ..]
                if webvtt || id.trim().bytes().all(|ch| ch.is_ascii_digit()) =>
            {
                (Some(*id), timing, body)
            }
            _ => return Err(format!("line {start_line}: expected a subtitle cue")),
        };
        if webvtt && id.is_some_and(|id| !ids.insert(id)) {
            return Err(format!("line {start_line}: duplicate cue identifier"));
        }
        let Some((start, end)) = times(timing, webvtt) else {
            return Err(format!("line {start_line}: invalid cue timing"));
        };
        if webvtt && last_start.is_some_and(|previous| start < previous) {
            return Err(format!(
                "line {start_line}: cue starts before the previous cue"
            ));
        }
        if body.is_empty() {
            return Err(format!("line {start_line}: expected cue text"));
        }
        last_start = Some(start);
        html.push_str("<dt>");
        render_time(&mut html, start);
        html.push_str(" – ");
        render_time(&mut html, end);
        html.push_str("</dt><dd>");
        cue_html(&body.join("\n"), webvtt, &mut html);
        html.push_str("</dd>");
    }
    if last_start.is_none() {
        return Err("no subtitle cues found".into());
    }
    html.push_str("</dl></figure>\n");
    Ok(html)
}

fn vtt_annotation(line: &str, before_cues: bool) -> bool {
    line.strip_prefix("NOTE")
        .is_some_and(|tail| tail.is_empty() || tail.starts_with([' ', '\t']))
        || (before_cues && matches!(line.trim_end(), "STYLE" | "REGION"))
}

fn times(timing: &str, webvtt: bool) -> Option<(u64, u64)> {
    let mut fields = timing.split_ascii_whitespace();
    let start = timestamp(fields.next()?, webvtt)?;
    if fields.next()? != "-->" {
        return None;
    }
    let end = timestamp(fields.next()?, webvtt)?;
    (end > start && (webvtt || fields.next().is_none())).then_some((start, end))
}

fn timestamp(value: &str, webvtt: bool) -> Option<u64> {
    let (time, milliseconds) = value.split_once(if webvtt { '.' } else { ',' })?;
    let milliseconds = digits(milliseconds, 3, 3)?;
    let (clock, seconds) = time.rsplit_once(':')?;
    let (hours, minutes) = match clock.split_once(':') {
        Some((hours, minutes)) => (digits(hours, 2, 12)?, minutes),
        None if webvtt => (0, clock),
        None => return None,
    };
    let minutes = digits(minutes, 2, 2)?;
    let seconds = digits(seconds, 2, 2)?;
    (minutes < 60 && seconds < 60)
        .then_some((hours * 3600 + minutes * 60 + seconds) * 1000 + milliseconds)
}

fn digits(value: &str, minimum: usize, maximum: usize) -> Option<u64> {
    if (minimum..=maximum).contains(&value.len()) && value.bytes().all(|ch| ch.is_ascii_digit()) {
        value.parse().ok()
    } else {
        None
    }
}

fn render_time(html: &mut String, milliseconds: u64) {
    let seconds = milliseconds / 1000;
    let fraction = milliseconds % 1000;
    write!(
        html,
        "<time datetime=\"PT{seconds}.{fraction:03}S\">{:02}:{:02}:{:02}.{fraction:03}</time>",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
    )
    .unwrap();
}

fn cue_element(name: &str, webvtt: bool) -> Option<&'static str> {
    match name {
        "b" => Some("b"),
        "i" => Some("i"),
        "u" => Some("u"),
        "ruby" if webvtt => Some("ruby"),
        "rt" if webvtt => Some("rt"),
        "v" | "c" | "lang" if webvtt => Some("span"),
        "font" if !webvtt => Some("span"),
        _ => None,
    }
}

fn cue_html(cue: &str, webvtt: bool, html: &mut String) {
    let mut cursor = 0;
    let mut stack: Vec<(&str, &str)> = Vec::new();
    for token in CUE_TOKENS.find_iter(cue) {
        html.push_str(&escape(&cue[cursor..token.start()]));
        cursor = token.end();
        let value = token.as_str();
        if value == "\n" {
            html.push_str("<br>");
        } else if value.starts_with('&') {
            if let Some(character) = entity(value) {
                html.push_str(&escape(character.encode_utf8(&mut [0; 4])));
            } else {
                html.push_str(&escape(value));
            }
        } else {
            let tag = &value[1..value.len() - 1];
            if let Some(close) = tag.strip_prefix('/') {
                if let Some(pos) = stack
                    .iter()
                    .rposition(|&(source, _)| close.eq_ignore_ascii_case(source))
                {
                    while stack.len() > pos {
                        let (_, element) = stack.pop().unwrap();
                        write!(html, "</{element}>").unwrap();
                    }
                    continue;
                }
                if cue_element(&close.to_ascii_lowercase(), webvtt).is_some() {
                    continue;
                }
                html.push_str(&escape(value));
                continue;
            }
            let end_name = tag.find(['.', ' ', '\t']).unwrap_or(tag.len());
            let name = &tag[..end_name];
            let lower = name.to_ascii_lowercase();
            let annotation = tag
                .split_once([' ', '\t'])
                .map_or("", |(_, text)| text.trim());
            let Some(element) = cue_element(&lower, webvtt) else {
                if webvtt && timestamp(tag, true).is_some() {
                    continue;
                }
                html.push_str(&escape(value));
                continue;
            };
            if lower == "v" && !annotation.is_empty() {
                write!(
                    html,
                    "<span class=\"transcript-speaker\">{}:</span> ",
                    escape(annotation)
                )
                .unwrap();
            }
            if lower == "lang"
                && !annotation.is_empty()
                && annotation
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
            {
                write!(html, "<span lang=\"{annotation}\">").unwrap();
            } else {
                write!(html, "<{element}>").unwrap();
            }
            stack.push((name, element));
        }
    }
    html.push_str(&escape(&cue[cursor..]));
    for (_, element) in stack.into_iter().rev() {
        write!(html, "</{element}>").unwrap();
    }
}

fn entity(value: &str) -> Option<char> {
    Some(match value {
        "&amp;" => '&',
        "&lt;" => '<',
        "&gt;" => '>',
        "&quot;" => '"',
        "&apos;" => '\'',
        "&nbsp;" => '\u{a0}',
        "&lrm;" => '\u{200e}',
        "&rlm;" => '\u{200f}',
        _ => {
            let number = value.strip_prefix("&#")?.strip_suffix(';')?;
            let decoded = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(decoded).filter(|character| !character.is_control())?
        }
    })
}

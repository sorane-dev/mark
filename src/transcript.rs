// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{fmt::Write as _, sync::LazyLock};

use regex::Regex;

use crate::{
    disclosure::{
        Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
        parse_layout, render_source_only, render_tree, source_label_for_lang,
    },
    fence::{attribute, nonempty_attr},
    inline::escape,
};

static CUE_TOKENS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<[^<>\n]+>|&(?:#[xX][0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);|\n")
        .expect("cue text pattern")
});

struct Cue {
    id: Option<String>,
    start: u64,
    end: u64,
    html: String,
    plain: String,
    speakers: Vec<String>,
}

pub(crate) fn render(source: &str, webvtt: bool, attrs: &str) -> Result<String, String> {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let title_attr = nonempty_attr(attrs, "title");
    let speaker_filter = nonempty_attr(attrs, "speaker");
    let show_ids = attribute(attrs, "ids").as_deref() == Some("true")
        || attribute(attrs, "chapters").as_deref() == Some("true");

    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<_> = normalized.lines().collect();
    let mut index = 0;
    let mut header_title = None;
    if webvtt {
        if !lines.first().is_some_and(|line| {
            line.strip_prefix("WEBVTT")
                .is_some_and(|tail| tail.is_empty() || tail.starts_with([' ', '\t']))
        }) || !lines.get(1).is_some_and(|line| line.trim().is_empty())
        {
            return Err("expected a WEBVTT header and blank line".into());
        }
        header_title = lines[0]
            .strip_prefix("WEBVTT")
            .map(str::trim)
            .map(|tail| tail.strip_prefix('-').map(str::trim).unwrap_or(tail))
            .filter(|tail| !tail.is_empty())
            .map(str::to_owned);
        index = 2;
    }

    let mut cues = Vec::new();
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
        if webvtt && id.is_some_and(|id| !ids.insert(id.trim())) {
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
        let mut cue_markup = String::new();
        let mut plain = String::new();
        let mut speakers = Vec::new();
        cue_html(
            &body.join("\n"),
            webvtt,
            &mut cue_markup,
            &mut plain,
            &mut speakers,
        );
        cues.push(Cue {
            id: id.map(|value| value.trim().to_owned()),
            start,
            end,
            html: cue_markup,
            plain: plain.trim().to_owned(),
            speakers,
        });
    }
    if cues.is_empty() {
        return Err("no subtitle cues found".into());
    }

    let filtered: Vec<Cue> = if let Some(wanted) = speaker_filter.as_deref() {
        let wanted = wanted.trim();
        let kept: Vec<Cue> = cues
            .into_iter()
            .filter(|cue| {
                cue.speakers
                    .iter()
                    .any(|speaker| speaker.eq_ignore_ascii_case(wanted))
            })
            .collect();
        if kept.is_empty() {
            return Err("no matching speaker cues".into());
        }
        kept
    } else {
        cues
    };

    let title = title_attr.or(header_title);
    let src_lang = if webvtt { "vtt" } else { "srt" };
    let default_title = if webvtt {
        "WebVTT transcript"
    } else {
        "SRT transcript"
    };
    let config = RenderConfig {
        prefix: "spec",
        title: title.as_deref().unwrap_or(default_title),
        source,
        source_lang: src_lang,
        source_label: source_label_for_lang(src_lang),
        include_source,
    };

    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut html = String::from("<figure class=\"transcript\">");
            if let Some(title) = title.as_deref() {
                write!(html, "<figcaption>{}</figcaption>", escape(title)).unwrap();
            }
            html.push_str("<dl>");
            for cue in filtered {
                html.push_str("<dt>");
                if show_ids && let Some(id) = cue.id.as_deref().filter(|id| !id.is_empty()) {
                    write!(
                        html,
                        "<span class=\"transcript-cue-id\">{}</span> ",
                        escape(id)
                    )
                    .unwrap();
                }
                render_time(&mut html, cue.start);
                html.push_str(" – ");
                render_time(&mut html, cue.end);
                write!(html, "</dt><dd>{}</dd>", cue.html).unwrap();
            }
            html.push_str("</dl>");
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            html.push_str("</figure>\n");
            Ok(html)
        }
        Layout::Tree => {
            let cue_count = filtered.len().to_string();
            let max_end = filtered.iter().map(|cue| cue.end).max().unwrap_or(0);
            let duration = format_clock(max_end);
            let mut all_speakers = Vec::new();
            for cue in &filtered {
                for speaker in &cue.speakers {
                    if !all_speakers.iter().any(|existing| existing == speaker) {
                        all_speakers.push(speaker.clone());
                    }
                }
            }
            let speakers_joined = all_speakers.join(", ");
            let filter_str = speaker_filter.unwrap_or_default();
            let overview = [
                ("Format", if webvtt { "WebVTT" } else { "SRT" }),
                ("Cues", cue_count.as_str()),
                ("Duration", duration.as_str()),
                ("Speakers", speakers_joined.as_str()),
                ("Filter", filter_str.as_str()),
            ];
            let entries = filtered
                .into_iter()
                .map(|cue| {
                    let span = format!("{} – {}", format_clock(cue.start), format_clock(cue.end));
                    let id = cue.id.unwrap_or_default();
                    let name = if !id.is_empty() && !id.bytes().all(|b| b.is_ascii_digit()) {
                        format!("{id} ({span})")
                    } else {
                        span
                    };
                    Entry {
                        name,
                        cells: vec![
                            Cell::Text(id),
                            Cell::Text(cue.speakers.join(", ")),
                            Cell::Text(cue.plain),
                        ],
                    }
                })
                .collect();
            let sections = [Section {
                title: "Cues".into(),
                columns: vec!["Cue".into(), "ID".into(), "Speakers".into(), "Text".into()],
                entries,
                id: None,
                entry_ids: Vec::new(),
            }];
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn vtt_annotation(line: &str, before_cues: bool) -> bool {
    line.strip_prefix("NOTE")
        .is_some_and(|tail| tail.is_empty() || tail.starts_with([' ', '\t']))
        || (before_cues && matches!(line.trim_end(), "STYLE" | "REGION"))
}

fn times(timing: &str, webvtt: bool) -> Option<(u64, u64)> {
    let (left, right) = timing.split_once("-->")?;
    if right.contains("-->") {
        return None;
    }
    let start = timestamp(left.trim(), webvtt)?;
    let mut tail = right.split_ascii_whitespace();
    let end = timestamp(tail.next()?, webvtt)?;
    (end > start && (webvtt || tail.next().is_none())).then_some((start, end))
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

fn format_clock(milliseconds: u64) -> String {
    let seconds = milliseconds / 1000;
    let fraction = milliseconds % 1000;
    format!(
        "{:02}:{:02}:{:02}.{fraction:03}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
    )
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

fn cue_html(
    cue: &str,
    webvtt: bool,
    html: &mut String,
    plain: &mut String,
    speakers: &mut Vec<String>,
) {
    let mut cursor = 0;
    let mut stack: Vec<(&str, &str)> = Vec::new();
    for token in CUE_TOKENS.find_iter(cue) {
        let segment = &cue[cursor..token.start()];
        html.push_str(&escape(segment));
        plain.push_str(segment);
        cursor = token.end();
        let value = token.as_str();
        if value == "\n" {
            html.push_str("<br>");
            plain.push(' ');
        } else if value.starts_with('&') {
            if let Some(character) = entity(value) {
                let mut buf = [0; 4];
                let ch_str = character.encode_utf8(&mut buf);
                html.push_str(&escape(ch_str));
                plain.push_str(ch_str);
            } else {
                html.push_str(&escape(value));
                plain.push_str(value);
            }
        } else {
            let tag = &value[1..value.len() - 1];
            if let Some(close) = tag.strip_prefix('/') {
                let close = close.trim_end();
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
                plain.push_str(value);
                continue;
            }
            let tag_head = tag.split([' ', '\t']).next().unwrap_or(tag);
            let (name, class_tail) = if webvtt {
                tag_head.split_once('.').unwrap_or((tag_head, ""))
            } else {
                (tag_head, "")
            };
            let lower = name.to_ascii_lowercase();
            let annotation = tag
                .split_once([' ', '\t'])
                .map_or("", |(_, text)| text.trim());
            let Some(element) = cue_element(&lower, webvtt) else {
                if webvtt && timestamp(tag, true).is_some() {
                    continue;
                }
                html.push_str(&escape(value));
                plain.push_str(value);
                continue;
            };
            if lower == "v" && !annotation.is_empty() {
                let speaker = decode_cue_entities(annotation);
                write!(
                    html,
                    "<span class=\"transcript-speaker\">{}:</span> ",
                    escape(&speaker)
                )
                .unwrap();
                if !speakers.iter().any(|existing| existing == &speaker) {
                    speakers.push(speaker);
                }
            }
            if lower == "lang"
                && !annotation.is_empty()
                && annotation
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
            {
                write!(html, "<span lang=\"{annotation}\">").unwrap();
            } else if lower == "c" && webvtt && !class_tail.is_empty() {
                let classes: Vec<String> = class_tail
                    .split('.')
                    .filter(|cls| {
                        !cls.is_empty()
                            && cls
                                .bytes()
                                .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-' || ch == b'_')
                    })
                    .map(|cls| format!("transcript-cue-{cls}"))
                    .collect();
                if classes.is_empty() {
                    write!(html, "<{element}>").unwrap();
                } else {
                    write!(html, "<span class=\"{}\">", classes.join(" ")).unwrap();
                }
            } else {
                write!(html, "<{element}>").unwrap();
            }
            stack.push((name, element));
        }
    }
    let tail = &cue[cursor..];
    html.push_str(&escape(tail));
    plain.push_str(tail);
    for (_, element) in stack.into_iter().rev() {
        write!(html, "</{element}>").unwrap();
    }
}

fn decode_cue_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel) = input[cursor..].find('&') {
        let start = cursor + rel;
        out.push_str(&input[cursor..start]);
        if let Some(semi) = input[start + 1..].find(';') {
            let candidate = &input[start..start + 1 + semi + 1];
            if let Some(ch) = entity(candidate) {
                out.push(ch);
                cursor = start + 1 + semi + 1;
                continue;
            }
        }
        out.push('&');
        cursor = start + 1;
    }
    out.push_str(&input[cursor..]);
    out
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

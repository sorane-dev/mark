// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

use crate::inline::{escape, safe_url};
use crate::local_links::valid_label;
use crate::publication::{code_ranges, container_name, literal};

pub(crate) const FIGURE: &str = "sorane-myst-figure";
pub(crate) const MATH: &str = "sorane-myst-math";

pub(crate) enum LayoutMarkerKind {
    Html(String),
    DtNextParagraph,
}

pub(crate) struct LayoutMarker {
    pub(crate) kind: LayoutMarkerKind,
    pub(crate) plain_label: Option<String>,
}

struct Line<'a> {
    offset: usize,
    text: &'a str,
    in_code: bool,
}

impl Line<'_> {
    fn marker(&self) -> Option<Fence<'_>> {
        if self.in_code { None } else { fence(self.text) }
    }
}

struct Fence<'a> {
    marker: u8,
    width: usize,
    info: &'a str,
}

fn fence(line: &str) -> Option<Fence<'_>> {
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
    let name = info.split(|c: char| c.is_whitespace() || c == '[').next()?;
    let tail = info.get(name.len()..).unwrap_or("");
    Some((name, tail))
}

fn parse_bracket_or_plain_title(tail: &str) -> Option<&str> {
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
fn directive<'a>(open: &Fence<'a>) -> Option<(&'a str, &'a str)> {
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

fn closing(lines: &[Line<'_>], fence_style: &Fence<'_>) -> Option<usize> {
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

fn parse_colon_children<'a>(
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

fn parse_tab_header(tail: &str) -> Option<(String, bool)> {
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

fn split_columnbreaks<'a>(body: &'a [Line<'a>]) -> Option<Vec<&'a [Line<'a>]>> {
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

fn parse_columns_attrs(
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

fn parse_cards_attrs(arg: &str) -> Option<Option<usize>> {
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

#[derive(Default)]
struct Output {
    text: String,
    offsets: Vec<(usize, usize, bool)>,
    generated_fences: HashSet<usize>,
    layout_markers: HashMap<usize, LayoutMarker>,
    tab_group_seq: usize,
    has_def_marker: bool,
    changed: bool,
}

impl Output {
    fn push(&mut self, value: &str, offset: usize, source: bool) {
        if !value.is_empty() {
            self.offsets.push((self.text.len(), offset, source));
            self.text.push_str(value);
        }
    }

    fn ensure_marker_newline(&mut self, prefix: &str, offset: usize) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.push("\n", offset, false);
        }
        self.push(&format!("{prefix}\n{prefix}"), offset, false);
    }

    fn push_layout_marker(
        &mut self,
        prefix: &str,
        offset: usize,
        html: String,
        plain_label: Option<String>,
    ) {
        self.ensure_marker_newline(prefix, offset);
        let pos = self.text.len();
        self.layout_markers.insert(
            pos,
            LayoutMarker {
                kind: LayoutMarkerKind::Html(html),
                plain_label,
            },
        );
        self.push("<!--sorane-layout-->\n", offset, false);
        self.push(&format!("{prefix}\n"), offset, false);
    }

    fn push_dt_marker(&mut self, prefix: &str, offset: usize) {
        self.ensure_marker_newline(prefix, offset);
        let pos = self.text.len();
        self.layout_markers.insert(
            pos,
            LayoutMarker {
                kind: LayoutMarkerKind::DtNextParagraph,
                plain_label: None,
            },
        );
        self.push("<!--sorane-layout-->\n", offset, false);
    }

    fn lines(&mut self, mut lines: &[Line<'_>], prefix: &str, depth: usize) {
        while let Some((line, rest)) = lines.split_first() {
            let Some(open) = line.marker() else {
                if self.has_def_marker && depth < 8 {
                    match probe_definition_list(lines) {
                        DefListProbe::Matched(groups, consumed) => {
                            self.changed = true;
                            self.push_layout_marker(
                                prefix,
                                line.offset,
                                "<dl class=\"sorane-dl\">\n".to_owned(),
                                None,
                            );
                            for group in groups {
                                for term in group.terms {
                                    self.push_dt_marker(prefix, term.offset);
                                    self.push(prefix, term.offset, false);
                                    self.push(term.text, term.offset, true);
                                    if !term.text.ends_with('\n') {
                                        self.push("\n", term.offset, false);
                                    }
                                    self.push(&format!("{prefix}\n"), term.offset, false);
                                }
                                for dd_lines in group.defs {
                                    let dd_start =
                                        dd_lines.first().map_or(line.offset, |l| l.offset);
                                    let dd_end = dd_lines.last().map_or(dd_start, |l| l.offset);
                                    self.push_layout_marker(
                                        prefix,
                                        dd_start,
                                        "<dd>\n".to_owned(),
                                        None,
                                    );
                                    self.lines(&dd_lines, prefix, depth + 1);
                                    self.push_layout_marker(
                                        prefix,
                                        dd_end,
                                        "</dd>\n".to_owned(),
                                        None,
                                    );
                                }
                            }
                            self.push_layout_marker(
                                prefix,
                                line.offset,
                                "</dl>\n".to_owned(),
                                None,
                            );
                            lines = &lines[consumed..];
                            continue;
                        }
                        DefListProbe::NoMatch(skip) => {
                            for plain in &lines[..skip] {
                                self.push(prefix, plain.offset, false);
                                self.push(plain.text, plain.offset, true);
                            }
                            lines = &lines[skip..];
                            continue;
                        }
                    }
                }
                self.push(prefix, line.offset, false);
                self.push(line.text, line.offset, true);
                lines = rest;
                continue;
            };
            let parsed = directive(&open);
            if open.marker == b':' && parsed.is_none() {
                self.push(prefix, line.offset, false);
                self.push(line.text, line.offset, true);
                lines = rest;
                continue;
            }
            let close = closing(rest, &open);
            let block_len = close.map_or(rest.len(), |end| end + 1);
            if let Some((kind, argument)) = parsed
                && let Some(end) = close
                && depth < 8
            {
                let body = &rest[..end];
                let last = rest[end].offset;
                match kind {
                    "note" | "tip" | "important" | "warning" | "caution" | "hint" | "attention"
                    | "details" => {
                        self.changed = true;
                        let fold = if kind == "details" { "-" } else { "" };
                        let in_header = open.info.starts_with('{') || kind == "details";
                        let header = if in_header { argument } else { "" };
                        self.push(
                            &format!(
                                "{prefix}\n{prefix}> [!{}]{fold} {header}\n{prefix}>\n",
                                kind.to_ascii_uppercase()
                            ),
                            line.offset,
                            false,
                        );
                        // Docs shows the alert kind followed by the optional
                        // bold title, which can itself contain inline Markdown.
                        if !in_header && !argument.is_empty() {
                            self.push(&format!("{prefix}> **"), line.offset, false);
                            self.push(
                                argument,
                                line.offset + line.text.rfind(argument).unwrap(),
                                true,
                            );
                            self.push("**\n", line.offset, false);
                        }
                        self.lines(body, &format!("{prefix}> "), depth + 1);
                        self.push(&format!("{prefix}\n"), last, false);
                        lines = &rest[block_len..];
                        continue;
                    }
                    "tabs" => {
                        if let Some(raw_tabs) = parse_colon_children(body, "tab") {
                            let mut parsed_tabs = Vec::with_capacity(raw_tabs.len());
                            let mut valid = true;
                            for (idx, (tail, tab_body)) in raw_tabs.into_iter().enumerate() {
                                let Some((raw_label, active)) = parse_tab_header(tail) else {
                                    valid = false;
                                    break;
                                };
                                let label = if raw_label.is_empty() {
                                    format!("Tab {}", idx + 1)
                                } else {
                                    raw_label
                                };
                                parsed_tabs.push((label, active, tab_body));
                            }
                            if valid {
                                self.changed = true;
                                let active_idx = parsed_tabs
                                    .iter()
                                    .position(|(_, active, _)| *active)
                                    .unwrap_or(0);
                                let mut hash = 0x811c_9dc5_u32;
                                let mut feed = |bytes: &[u8]| {
                                    for &b in bytes {
                                        hash ^= u32::from(b);
                                        hash = hash.wrapping_mul(0x0100_0193);
                                    }
                                };
                                feed(&parsed_tabs.len().to_le_bytes());
                                for (label, _, _) in &parsed_tabs {
                                    feed(label.as_bytes());
                                    feed(&[0xff]);
                                }
                                self.tab_group_seq += 1;
                                let group =
                                    format!("sorane-tabs-{}-{hash:08x}", self.tab_group_seq);
                                self.push_layout_marker(
                                    prefix,
                                    line.offset,
                                    "<div class=\"sorane-tabs\">\n".to_owned(),
                                    None,
                                );
                                for (idx, (label, _, tab_body)) in
                                    parsed_tabs.into_iter().enumerate()
                                {
                                    let checked = if idx == active_idx { " checked" } else { "" };
                                    let esc_label = escape(&label);
                                    let open_html = format!(
                                        "<input class=\"sorane-tab-input\" type=\"radio\" name=\"{group}\" id=\"{group}-{idx}\"{checked}>\n<label class=\"sorane-tab-label\" for=\"{group}-{idx}\">{esc_label}</label>\n<div class=\"sorane-tab-panel\">\n<p class=\"sorane-tab-print-title\" aria-hidden=\"true\">{esc_label}</p>\n"
                                    );
                                    self.push_layout_marker(
                                        prefix,
                                        line.offset,
                                        open_html,
                                        Some(label),
                                    );
                                    self.lines(tab_body, prefix, depth + 1);
                                    self.push_layout_marker(
                                        prefix,
                                        last,
                                        "</div>\n".to_owned(),
                                        None,
                                    );
                                }
                                self.push_layout_marker(prefix, last, "</div>\n".to_owned(), None);
                                lines = &rest[block_len..];
                                continue;
                            }
                        }
                    }
                    "steps" => {
                        self.changed = true;
                        let (open_html, plain_label) = if argument.is_empty() {
                            ("<div class=\"sorane-steps\">\n".to_owned(), None)
                        } else {
                            (
                                format!(
                                    "<div class=\"sorane-steps\">\n<p class=\"sorane-steps-title\">{}</p>\n",
                                    escape(argument)
                                ),
                                Some(argument.to_owned()),
                            )
                        };
                        self.push_layout_marker(prefix, line.offset, open_html, plain_label);
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(prefix, last, "</div>\n".to_owned(), None);
                        lines = &rest[block_len..];
                        continue;
                    }
                    "columns" => {
                        if let Some((explicit_cols, ratio, align)) = parse_columns_attrs(argument) {
                            let columns = parse_colon_children(body, "column")
                                .filter(|children| children.iter().all(|(tail, _)| tail.is_empty()))
                                .map(|children| {
                                    children.into_iter().map(|(_, col)| col).collect::<Vec<_>>()
                                })
                                .or_else(|| split_columnbreaks(body));
                            if let Some(columns) = columns {
                                self.changed = true;
                                let count =
                                    explicit_cols.unwrap_or_else(|| columns.len().clamp(2, 4));
                                let ratio_attr = ratio
                                    .map_or_else(String::new, |r| format!(" data-ratio=\"{r}\""));
                                let align_attr = align
                                    .map_or_else(String::new, |a| format!(" data-align=\"{a}\""));
                                self.push_layout_marker(
                                    prefix,
                                    line.offset,
                                    format!(
                                        "<div class=\"sorane-columns\" data-columns=\"{count}\"{ratio_attr}{align_attr}>\n"
                                    ),
                                    None,
                                );
                                for col_body in columns {
                                    self.push_layout_marker(
                                        prefix,
                                        line.offset,
                                        "<div class=\"sorane-column\">\n".to_owned(),
                                        None,
                                    );
                                    self.lines(col_body, prefix, depth + 1);
                                    self.push_layout_marker(
                                        prefix,
                                        last,
                                        "</div>\n".to_owned(),
                                        None,
                                    );
                                }
                                self.push_layout_marker(prefix, last, "</div>\n".to_owned(), None);
                                lines = &rest[block_len..];
                                continue;
                            }
                        }
                    }
                    "cards" => {
                        if let Some(explicit_cols) = parse_cards_attrs(argument)
                            && let Some(raw_cards) = parse_colon_children(body, "card")
                        {
                            let mut parsed_cards = Vec::with_capacity(raw_cards.len());
                            let mut valid = true;
                            for (tail, card_body) in raw_cards {
                                let Some(title) = parse_bracket_or_plain_title(tail) else {
                                    valid = false;
                                    break;
                                };
                                parsed_cards.push((title, card_body));
                            }
                            if valid {
                                self.changed = true;
                                let cols_attr = explicit_cols
                                    .map_or_else(String::new, |n| format!(" data-columns=\"{n}\""));
                                self.push_layout_marker(
                                    prefix,
                                    line.offset,
                                    format!("<div class=\"sorane-cards\"{cols_attr}>\n"),
                                    None,
                                );
                                for (title, card_body) in parsed_cards {
                                    let (open_html, plain_label) = if title.is_empty() {
                                        ("<article class=\"sorane-card\">\n".to_owned(), None)
                                    } else {
                                        (
                                            format!(
                                                "<article class=\"sorane-card\">\n<p class=\"sorane-card-title\">{}</p>\n",
                                                escape(title)
                                            ),
                                            Some(title.to_owned()),
                                        )
                                    };
                                    self.push_layout_marker(
                                        prefix,
                                        line.offset,
                                        open_html,
                                        plain_label,
                                    );
                                    self.lines(card_body, prefix, depth + 1);
                                    self.push_layout_marker(
                                        prefix,
                                        last,
                                        "</article>\n".to_owned(),
                                        None,
                                    );
                                }
                                self.push_layout_marker(prefix, last, "</div>\n".to_owned(), None);
                                lines = &rest[block_len..];
                                continue;
                            }
                        }
                    }
                    "lead" => {
                        self.changed = true;
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            "<div class=\"sorane-lead\">\n".to_owned(),
                            None,
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(prefix, last, "</div>\n".to_owned(), None);
                        lines = &rest[block_len..];
                        continue;
                    }
                    "center" => {
                        self.changed = true;
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            "<div class=\"sorane-align sorane-align-center\">\n".to_owned(),
                            None,
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(prefix, last, "</div>\n".to_owned(), None);
                        lines = &rest[block_len..];
                        continue;
                    }
                    "align" => {
                        let align = match argument.to_ascii_lowercase().as_str() {
                            "left" => Some("left"),
                            "center" => Some("center"),
                            "right" => Some("right"),
                            _ => None,
                        };
                        if let Some(align) = align {
                            self.changed = true;
                            self.push_layout_marker(
                                prefix,
                                line.offset,
                                format!("<div class=\"sorane-align sorane-align-{align}\">\n"),
                                None,
                            );
                            self.lines(body, prefix, depth + 1);
                            self.push_layout_marker(prefix, last, "</div>\n".to_owned(), None);
                            lines = &rest[block_len..];
                            continue;
                        }
                    }
                    "figure" | "math"
                        if (kind == "figure" && image_url(argument))
                            || (kind == "math" && argument.is_empty()) =>
                    {
                        self.changed = true;
                        let fence_size = body
                            .iter()
                            .filter_map(|line| fence(line.text))
                            .filter(|fence| fence.marker == b'~')
                            .map(|fence| fence.width)
                            .max()
                            .unwrap_or(2)
                            + 1;
                        let delimiter = "~".repeat(fence_size);
                        let language = if kind == "figure" { FIGURE } else { MATH };
                        self.push(&format!("{prefix}\n{prefix}"), line.offset, false);
                        self.generated_fences.insert(self.text.len());
                        self.push(&format!("{delimiter}{language}\n"), line.offset, false);
                        if kind == "figure" {
                            self.push(&format!("{prefix}:src: {argument}\n"), line.offset, false);
                        }
                        for line in body {
                            self.push(prefix, line.offset, false);
                            self.push(line.text, line.offset, true);
                        }
                        self.push(&format!("{prefix}{delimiter}\n{prefix}\n"), last, false);
                        lines = &rest[block_len..];
                        continue;
                    }
                    _ => {}
                }
            }
            // Ordinary fences and unknown directives keep their contents literal.
            for line in &lines[..=block_len] {
                self.push(prefix, line.offset, false);
                self.push(line.text, line.offset, true);
            }
            lines = &rest[block_len..];
        }
    }
}

pub(crate) struct Normalized<'a> {
    pub(crate) text: Cow<'a, str>,
    offsets: Vec<(usize, usize, bool)>,
    generated_fences: HashSet<usize>,
    layout_markers: HashMap<usize, LayoutMarker>,
}

impl Normalized<'_> {
    pub(crate) fn original(&self, offset: usize) -> usize {
        let index = self
            .offsets
            .partition_point(|&(start, _, _)| start <= offset);
        if index == 0 {
            return offset;
        }
        let (start, original, copied) = self.offsets[index - 1];
        original + if copied { offset - start } else { 0 }
    }

    pub(crate) fn original_end(&self, start: usize, end: usize) -> usize {
        let orig_start = self.original(start);
        if end <= start {
            return orig_start;
        }
        if self.offsets.is_empty() {
            return end.max(orig_start);
        }
        let index = self
            .offsets
            .partition_point(|&(entry_start, _, _)| entry_start < end);
        if index == 0 {
            return end.max(orig_start);
        }
        let (entry_start, original, copied) = self.offsets[index - 1];
        let mapped = original + if copied { end - entry_start } else { 0 };
        mapped.max(orig_start)
    }

    pub(crate) fn is_generated_fence(&self, offset: usize) -> bool {
        self.generated_fences.contains(&offset)
    }

    pub(crate) fn layout_marker(&self, offset: usize) -> Option<&LayoutMarker> {
        self.layout_markers.get(&offset)
    }
}

struct DefGroup<'a> {
    terms: Vec<&'a Line<'a>>,
    defs: Vec<Vec<Line<'a>>>,
}

fn is_thematic_or_setext(trimmed: &str) -> bool {
    if trimmed.is_empty() {
        return false;
    }
    for ch in *b"-*_" {
        if trimmed.bytes().all(|b| b == ch || b == b' ')
            && trimmed.bytes().filter(|&b| b == ch).count() >= 3
        {
            return true;
        }
    }
    trimmed.bytes().all(|b| b == b'=') && !trimmed.is_empty()
}

fn is_list_marker_line(trimmed: &str) -> bool {
    if let Some(rest) = trimmed.strip_prefix(['-', '*', '+']) {
        return rest.is_empty() || rest.starts_with([' ', '\t']);
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits)
        && let Some(after) = trimmed[digits..].strip_prefix(['.', ')'])
    {
        return after.is_empty() || after.starts_with([' ', '\t']);
    }
    false
}

fn is_def_structural_boundary(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty()
        || trimmed.starts_with(['#', '>', '|', ':'])
        || trimmed.starts_with("[^")
        || trimmed.starts_with("<!--")
        || is_thematic_or_setext(trimmed)
        || is_list_marker_line(trimmed)
}

fn is_def_term_line(line: &Line<'_>) -> bool {
    if line.in_code || line.marker().is_some() {
        return false;
    }
    let after_spaces = line.text.trim_start_matches(' ');
    if line.text.len() - after_spaces.len() > 3 || after_spaces.starts_with('\t') {
        return false;
    }
    let trimmed = after_spaces.trim();
    if trimmed.is_empty() || is_def_structural_boundary(trimmed) {
        return false;
    }
    if trimmed.starts_with('(') && trimmed.ends_with(")=") {
        return false;
    }
    true
}

fn strip_def_marker<'a>(line: &Line<'a>) -> Option<Line<'a>> {
    if line.in_code {
        return None;
    }
    let after_leading = line.text.trim_start_matches(' ');
    let leading = line.text.len() - after_leading.len();
    if leading > 3 {
        return None;
    }
    let after_colon = after_leading.strip_prefix(':')?;
    if !after_colon.starts_with([' ', '\t']) {
        return None;
    }
    let ws = if after_colon.starts_with('\t') {
        1
    } else {
        after_colon
            .bytes()
            .take(4)
            .take_while(|&b| b == b' ')
            .count()
    };
    let rel = leading + 1 + ws;
    Some(Line {
        offset: line.offset + rel,
        text: &line.text[rel..],
        in_code: false,
    })
}

fn strip_def_indent<'a>(line: &Line<'a>) -> Option<Line<'a>> {
    if let Some(rest) = line.text.strip_prefix('\t') {
        return Some(Line {
            offset: line.offset + 1,
            text: rest,
            in_code: line.in_code,
        });
    }
    let after_spaces = line.text.trim_start_matches(' ');
    let spaces = line.text.len() - after_spaces.len();
    if spaces >= 2 {
        let strip = spaces.min(4);
        return Some(Line {
            offset: line.offset + strip,
            text: &line.text[strip..],
            in_code: line.in_code,
        });
    }
    None
}

fn update_dd_fence(dd_fence: &mut Option<(u8, usize)>, stripped: &mut Line<'_>) {
    if let Some((kind, width)) = *dd_fence {
        if let Some(f) = fence(stripped.text)
            && f.marker == kind
            && f.width >= width
            && f.info.is_empty()
        {
            *dd_fence = None;
            stripped.in_code = false;
        } else {
            stripped.in_code = true;
        }
    } else if let Some(f) = fence(stripped.text)
        && f.marker != b':'
    {
        *dd_fence = Some((f.marker, f.width));
        stripped.in_code = false;
    } else {
        stripped.in_code = false;
    }
}

enum DefListProbe<'a> {
    Matched(Vec<DefGroup<'a>>, usize),
    NoMatch(usize),
}

fn probe_definition_list<'a>(lines: &'a [Line<'a>]) -> DefListProbe<'a> {
    let mut groups = Vec::new();
    let mut pos = 0usize;
    let mut committed = 0usize;
    let mut no_match_skip = 1usize;

    while pos < lines.len() {
        let mut cursor = pos;
        let mut terms = Vec::new();
        while cursor < lines.len() && is_def_term_line(&lines[cursor]) {
            terms.push(&lines[cursor]);
            cursor += 1;
        }
        if terms.is_empty() {
            if groups.is_empty() {
                no_match_skip = 1;
            }
            break;
        }
        if cursor < lines.len() && lines[cursor].text.trim().is_empty() {
            cursor += 1;
        }
        if cursor >= lines.len() || strip_def_marker(&lines[cursor]).is_none() {
            if groups.is_empty() {
                no_match_skip = cursor.max(1);
            }
            break;
        }

        let mut defs = Vec::new();
        while cursor < lines.len()
            && let Some(mut first) = strip_def_marker(&lines[cursor])
        {
            cursor += 1;
            let mut dd_fence = None;
            update_dd_fence(&mut dd_fence, &mut first);
            let mut last_was_blank = first.text.trim().is_empty();
            let mut dd_lines = vec![first];

            while cursor < lines.len() {
                if lines[cursor].text.trim().is_empty() {
                    let mut next = cursor + 1;
                    while next < lines.len() && lines[next].text.trim().is_empty() {
                        next += 1;
                    }
                    if next < lines.len()
                        && (strip_def_indent(&lines[next]).is_some() || dd_fence.is_some())
                    {
                        for blank in &lines[cursor..next] {
                            dd_lines.push(Line {
                                offset: blank.offset,
                                text: blank.text,
                                in_code: dd_fence.is_some(),
                            });
                        }
                        cursor = next;
                        last_was_blank = true;
                        continue;
                    }
                    if next < lines.len() && strip_def_marker(&lines[next]).is_some() {
                        cursor = next;
                    }
                    break;
                }
                if let Some(mut stripped) = strip_def_indent(&lines[cursor]) {
                    update_dd_fence(&mut dd_fence, &mut stripped);
                    dd_lines.push(stripped);
                    cursor += 1;
                    last_was_blank = false;
                } else if dd_fence.is_some() {
                    let mut cont = Line {
                        offset: lines[cursor].offset,
                        text: lines[cursor].text,
                        in_code: true,
                    };
                    update_dd_fence(&mut dd_fence, &mut cont);
                    dd_lines.push(cont);
                    cursor += 1;
                    last_was_blank = false;
                } else if strip_def_marker(&lines[cursor]).is_some() {
                    break;
                } else if !last_was_blank
                    && !lines[cursor].in_code
                    && lines[cursor].marker().is_none()
                    && !is_def_structural_boundary(lines[cursor].text)
                {
                    dd_lines.push(Line {
                        offset: lines[cursor].offset,
                        text: lines[cursor].text,
                        in_code: false,
                    });
                    cursor += 1;
                } else {
                    break;
                }
            }
            defs.push(dd_lines);
        }

        if defs.is_empty() {
            break;
        }
        groups.push(DefGroup { terms, defs });
        committed = cursor;
        pos = cursor;
        while pos < lines.len() && lines[pos].text.trim().is_empty() {
            pos += 1;
        }
    }

    if groups.is_empty() {
        DefListProbe::NoMatch(no_match_skip)
    } else {
        DefListProbe::Matched(groups, committed)
    }
}

fn has_definition_list_line(source: &str) -> bool {
    source.contains(':')
        && source.lines().any(|line| {
            let trimmed = line.trim_start_matches(' ');
            line.len() - trimmed.len() <= 3
                && trimmed
                    .strip_prefix(':')
                    .is_some_and(|rest| rest.starts_with([' ', '\t']))
        })
}

pub(crate) fn normalize(source: &str) -> Normalized<'_> {
    let myst_fence = source.contains('{') && (source.contains("```") || source.contains("~~~"));
    if !myst_fence && !source.contains(":::") && !has_definition_list_line(source) {
        return Normalized {
            text: Cow::Borrowed(source),
            offsets: Vec::new(),
            generated_fences: HashSet::new(),
            layout_markers: HashMap::new(),
        };
    }
    // In a list, the opening code fence can follow a bullet while the
    // closing fence and example directives start at the left margin.
    let code = if source.contains(['`', '~']) {
        code_ranges(source)
    } else {
        Vec::new()
    };
    let mut offset = 0;
    let lines = source
        .split_inclusive('\n')
        .map(|text| {
            let at = offset + text.len() - text.trim_start_matches(' ').len();
            let line = Line {
                offset,
                text,
                in_code: literal(&code, at),
            };
            offset += text.len();
            line
        })
        .collect::<Vec<_>>();
    let mut output = Output {
        has_def_marker: lines.iter().any(|line| strip_def_marker(line).is_some()),
        ..Default::default()
    };
    output.lines(&lines, "", 0);
    if output.changed {
        Normalized {
            text: Cow::Owned(output.text),
            offsets: output.offsets,
            generated_fences: output.generated_fences,
            layout_markers: output.layout_markers,
        }
    } else {
        Normalized {
            text: Cow::Borrowed(source),
            offsets: Vec::new(),
            generated_fences: HashSet::new(),
            layout_markers: HashMap::new(),
        }
    }
}

fn image_url(url: &str) -> bool {
    !url.is_empty()
        && safe_url(url, true)
        && !url
            .chars()
            .any(|ch| ch.is_whitespace() || matches!(ch, '<' | '>' | '"' | '\''))
}

pub(crate) struct Options<'a> {
    pub(crate) label: Option<&'a str>,
    pub(crate) src: Option<&'a str>,
    pub(crate) alt: &'a str,
    pub(crate) align: Option<&'a str>,
    pub(crate) width: Option<u32>,
    pub(crate) height: Option<u32>,
    pub(crate) body: &'a str,
}

impl<'a> Options<'a> {
    pub(crate) fn read(mut source: &'a str) -> Self {
        let mut options = Self {
            label: None,
            src: None,
            alt: "",
            align: None,
            width: None,
            height: None,
            body: "",
        };
        while let Some(line) = source.lines().next() {
            let Some((key, value)) = line
                .trim()
                .strip_prefix(':')
                .and_then(|line| line.split_once(':'))
            else {
                break;
            };
            let value = value.trim();
            match key {
                "label" | "name" if valid_label(value) => options.label = Some(value),
                "src" if options.src.is_none() && image_url(value) => options.src = Some(value),
                "alt" => options.alt = value,
                "align" if matches!(value, "left" | "center" | "right") => {
                    options.align = Some(value)
                }
                "width" => options.width = dimension(value),
                "height" => options.height = dimension(value),
                _ => {}
            }
            source = source.split_once('\n').map_or("", |(_, tail)| tail);
        }
        options.body = source.trim();
        options
    }
}

fn dimension(value: &str) -> Option<u32> {
    let split = value
        .find(|ch: char| !ch.is_ascii_digit() && ch != '.')
        .unwrap_or(value.len());
    let number: f64 = value[..split].parse().ok()?;
    let unit = match &value[split..] {
        "" | "px" => 1.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "pt" => 96.0 / 72.0,
        _ => return None,
    };
    let pixels = (number * unit).round();
    (1.0..=10_000.0).contains(&pixels).then_some(pixels as u32)
}

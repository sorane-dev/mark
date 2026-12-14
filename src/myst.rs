// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{borrow::Cow, collections::HashSet};

use crate::inline::safe_url;
use crate::local_links::valid_label;
use crate::publication::{code_ranges, container_name, literal};

pub(crate) const FIGURE: &str = "sorane-myst-figure";
pub(crate) const MATH: &str = "sorane-myst-math";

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
    let name = open
        .info
        .split(|c: char| c.is_whitespace() || c == '[')
        .next()?;
    let tail = &open.info[name.len()..];
    let title = if let Some(bracket) = tail.strip_prefix('[') {
        bracket.strip_suffix(']')?.trim()
    } else {
        tail.trim()
    };
    let kind = match name.to_ascii_lowercase().as_str() {
        "message" if tail.trim().eq_ignore_ascii_case("alert") => return Some(("caution", "")),
        "message" | "info" | "note" => "note",
        "tip" => "tip",
        "warning" | "caution" => "warning",
        "danger" => "caution",
        "details" => "details",
        _ => return None,
    };
    Some((kind, title))
}

fn closing(lines: &[Line<'_>], fence_style: &Fence<'_>) -> Option<usize> {
    let mut code = None::<(u8, usize)>;
    let mut colons = vec![fence_style.width];
    for (index, line) in lines.iter().enumerate() {
        let Some(marker) = line.marker() else {
            continue;
        };
        if fence_style.marker != b':' {
            if marker.marker == fence_style.marker
                && marker.width >= fence_style.width
                && marker.info.is_empty()
            {
                return Some(index);
            }
            continue;
        }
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

#[derive(Default)]
struct Output {
    text: String,
    offsets: Vec<(usize, usize, bool)>,
    generated_fences: HashSet<usize>,
    changed: bool,
}

impl Output {
    fn push(&mut self, value: &str, offset: usize, source: bool) {
        if !value.is_empty() {
            self.offsets.push((self.text.len(), offset, source));
            self.text.push_str(value);
        }
    }

    fn lines(&mut self, mut lines: &[Line<'_>], prefix: &str, depth: usize) {
        while let Some((line, rest)) = lines.split_first() {
            let Some(open) = line.marker() else {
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

    pub(crate) fn is_generated_fence(&self, offset: usize) -> bool {
        self.generated_fences.contains(&offset)
    }
}

pub(crate) fn normalize(source: &str) -> Normalized<'_> {
    let myst_fence = source.contains('{') && (source.contains("```") || source.contains("~~~"));
    if !myst_fence && !source.contains(":::") {
        return Normalized {
            text: Cow::Borrowed(source),
            offsets: Vec::new(),
            generated_fences: HashSet::new(),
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
    let mut output = Output::default();
    output.lines(&lines, "", 0);
    if output.changed {
        Normalized {
            text: Cow::Owned(output.text),
            offsets: output.offsets,
            generated_fences: output.generated_fences,
        }
    } else {
        Normalized {
            text: Cow::Borrowed(source),
            offsets: Vec::new(),
            generated_fences: HashSet::new(),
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

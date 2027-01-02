// SPDX-License-Identifier: MIT OR Apache-2.0

mod deflist;
mod emit;
mod parse;

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
};

use self::{
    deflist::{has_definition_list_line, strip_def_marker},
    emit::Output,
    parse::Line,
};
use crate::{
    inline::safe_url,
    local_links::valid_label,
    publication::{code_ranges, literal},
};

pub(crate) const FIGURE: &str = "sorane-myst-figure";
pub(crate) const MATH: &str = "sorane-myst-math";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LayoutStructure {
    OpenContainer {
        kind: &'static str,
        attrs: BTreeMap<String, String>,
    },
    CloseContainer,
    OpenDefList,
    CloseDefList,
    OpenDefEntry,
    CloseDefEntry,
    LeafHtml,
}

impl LayoutStructure {
    pub(crate) fn open(kind: &'static str) -> Self {
        Self::OpenContainer {
            kind,
            attrs: BTreeMap::new(),
        }
    }

    pub(crate) fn open_with(kind: &'static str, attrs: BTreeMap<String, String>) -> Self {
        Self::OpenContainer { kind, attrs }
    }
}

pub(crate) enum LayoutMarkerKind {
    Html {
        html: String,
        structure: LayoutStructure,
    },
    DtNextParagraph,
    CalloutTitleNextParagraph {
        is_summary: bool,
    },
}

pub(crate) struct LayoutMarker {
    pub(crate) kind: LayoutMarkerKind,
    pub(crate) plain_label: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScannedRequirement {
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
    pub(crate) body: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScannedIssue {
    pub(crate) id: String,
    pub(crate) owner: Option<String>,
    pub(crate) status: String,
    pub(crate) title: Option<String>,
    pub(crate) body: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScannedAlgorithm {
    pub(crate) id: String,
    pub(crate) title: Option<String>,
    pub(crate) inputs: Vec<String>,
    pub(crate) outputs: Vec<String>,
    pub(crate) invariants: Vec<String>,
    pub(crate) body: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScannedExample {
    pub(crate) id: String,
    pub(crate) title: Option<String>,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScannedTheorem {
    pub(crate) kind: &'static str,
    pub(crate) id: String,
    pub(crate) title: Option<String>,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

pub(crate) struct Normalized<'a> {
    pub(crate) text: Cow<'a, str>,
    offsets: Vec<(usize, usize, bool)>,
    generated_fences: HashSet<usize>,
    layout_markers: HashMap<usize, LayoutMarker>,
    pub(crate) requirements: Vec<ScannedRequirement>,
    pub(crate) issues: Vec<ScannedIssue>,
    pub(crate) algorithms: Vec<ScannedAlgorithm>,
    pub(crate) examples: Vec<ScannedExample>,
    pub(crate) theorems: Vec<ScannedTheorem>,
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

pub(crate) fn scan_requirement_directives(source: &str) -> Vec<ScannedRequirement> {
    if !source.contains(":::") {
        return Vec::new();
    }
    let code = if source.contains(['`', '~']) {
        code_ranges(source)
    } else {
        Vec::new()
    };
    let mut offset = 0usize;
    let lines: Vec<Line<'_>> = source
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
        .collect();

    let mut out = Vec::new();
    let mut slice = lines.as_slice();
    while let Some((line, rest)) = slice.split_first() {
        let Some(open) = line.marker() else {
            slice = rest;
            continue;
        };
        if open.marker == b':'
            && let Some(("requirement", arg)) = parse::directive(&open)
            && let Some(end_idx) = parse::closing(rest, &open)
        {
            let attrs = parse::parse_requirement_attrs(arg, out.len());
            let mut body = String::new();
            for b_line in &rest[..end_idx] {
                body.push_str(b_line.text);
            }
            let end_offset = rest[end_idx].offset + rest[end_idx].text.len();
            out.push(ScannedRequirement {
                id: attrs.id,
                level: attrs.level,
                basis: attrs.basis,
                owner: attrs.owner,
                status: attrs.status,
                title: attrs.title,
                since: attrs.since,
                deprecated: attrs.deprecated,
                removed: attrs.removed,
                component: attrs.component,
                profile: attrs.profile,
                verify: attrs.verify,
                body,
                start: line.offset,
                end: end_offset,
            });
            slice = &rest[end_idx + 1..];
            continue;
        }
        slice = rest;
    }
    out
}

pub(crate) fn scan_issue_and_algorithm_directives(
    source: &str,
) -> (Vec<ScannedIssue>, Vec<ScannedAlgorithm>) {
    if !source.contains(":::") {
        return (Vec::new(), Vec::new());
    }
    let code = if source.contains(['`', '~']) {
        code_ranges(source)
    } else {
        Vec::new()
    };
    let mut offset = 0usize;
    let lines: Vec<Line<'_>> = source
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
        .collect();

    let mut issues = Vec::new();
    let mut algorithms = Vec::new();
    let mut slice = lines.as_slice();
    while let Some((line, rest)) = slice.split_first() {
        let Some(open) = line.marker() else {
            slice = rest;
            continue;
        };
        if open.marker == b':'
            && let Some((kind, arg)) = parse::directive(&open)
            && matches!(kind, "issue" | "algorithm")
            && let Some(end_idx) = parse::closing(rest, &open)
        {
            let mut body = String::new();
            for b_line in &rest[..end_idx] {
                body.push_str(b_line.text);
            }
            let end_offset = rest[end_idx].offset + rest[end_idx].text.len();
            if kind == "issue" {
                let attrs = parse::parse_issue_attrs(arg, issues.len());
                issues.push(ScannedIssue {
                    id: attrs.id,
                    owner: attrs.owner,
                    status: attrs.status,
                    title: attrs.title,
                    body,
                    start: line.offset,
                    end: end_offset,
                });
            } else {
                let attrs = parse::parse_algorithm_attrs(arg, algorithms.len());
                algorithms.push(ScannedAlgorithm {
                    id: attrs.id,
                    title: attrs.title,
                    inputs: attrs.inputs,
                    outputs: attrs.outputs,
                    invariants: attrs.invariants,
                    body,
                    start: line.offset,
                    end: end_offset,
                });
            }
            slice = &rest[end_idx + 1..];
            continue;
        }
        slice = rest;
    }
    (issues, algorithms)
}

#[derive(Debug, Clone)]
pub(crate) struct ScannedInformative {
    pub(crate) body: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

pub(crate) fn scan_informative_directives(source: &str) -> Vec<ScannedInformative> {
    if !source.contains(":::") {
        return Vec::new();
    }
    let code = if source.contains(['`', '~']) {
        code_ranges(source)
    } else {
        Vec::new()
    };
    let mut offset = 0usize;
    let lines: Vec<Line<'_>> = source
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
        .collect();

    let mut out = Vec::new();
    let mut slice = lines.as_slice();
    while let Some((line, rest)) = slice.split_first() {
        let Some(open) = line.marker() else {
            slice = rest;
            continue;
        };
        if open.marker == b':'
            && let Some((kind, _)) = parse::directive(&open)
            && matches!(kind, "informative" | "non-normative")
            && let Some(end_idx) = parse::closing(rest, &open)
        {
            let mut body = String::new();
            for b_line in &rest[..end_idx] {
                body.push_str(b_line.text);
            }
            let end_offset = rest[end_idx].offset + rest[end_idx].text.len();
            out.push(ScannedInformative {
                body,
                start: line.offset,
                end: end_offset,
            });
            slice = &rest[end_idx + 1..];
            continue;
        }
        slice = rest;
    }
    out
}

pub(crate) fn normalize(source: &str) -> Normalized<'_> {
    let myst_fence = source.contains('{') && (source.contains("```") || source.contains("~~~"));
    if !myst_fence
        && !source.contains(":::")
        && !source.contains("^[")
        && !has_definition_list_line(source)
    {
        return Normalized {
            text: Cow::Borrowed(source),
            offsets: Vec::new(),
            generated_fences: HashSet::new(),
            layout_markers: HashMap::new(),
            requirements: Vec::new(),
            issues: Vec::new(),
            algorithms: Vec::new(),
            examples: Vec::new(),
            theorems: Vec::new(),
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
    let findings = if source.contains("finding-summary") {
        crate::analysis::security::collect_document_findings(source)
    } else {
        Vec::new()
    };
    let mut output = Output {
        has_def_marker: lines.iter().any(|line| strip_def_marker(line).is_some()),
        findings,
        ..Default::default()
    };
    output.lines(&lines, "", 0);
    output.flush_inline_footnotes(source.len());
    if output.changed {
        Normalized {
            text: Cow::Owned(output.text),
            offsets: output.offsets,
            generated_fences: output.generated_fences,
            layout_markers: output.layout_markers,
            requirements: output.requirements,
            issues: output.issues,
            algorithms: output.algorithms,
            examples: output.examples,
            theorems: output.theorems,
        }
    } else {
        Normalized {
            text: Cow::Borrowed(source),
            offsets: Vec::new(),
            generated_fences: HashSet::new(),
            layout_markers: HashMap::new(),
            requirements: Vec::new(),
            issues: Vec::new(),
            algorithms: Vec::new(),
            examples: Vec::new(),
            theorems: Vec::new(),
        }
    }
}

pub(crate) fn normalize_for_ai(source: &str) -> String {
    let myst_fence = source.contains('{') && (source.contains("```") || source.contains("~~~"));
    if !myst_fence && !source.contains(":::") {
        return source.to_owned();
    }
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
        has_def_marker: false,
        ai_mode: true,
        ..Default::default()
    };
    output.lines(&lines, "", 0);
    if !output.changed {
        return source.to_owned();
    }
    if output.layout_markers.is_empty() {
        return output.text;
    }

    const LAYOUT_TOKEN: &str = "<!--sorane-layout-->\n";
    let mut markers: Vec<(usize, LayoutMarker)> = output.layout_markers.into_iter().collect();
    markers.sort_unstable_by_key(|(pos, _)| *pos);

    let mut resolved = String::with_capacity(output.text.len());
    let mut cursor = 0usize;
    for (pos, marker) in markers {
        if pos < cursor || pos > output.text.len() {
            continue;
        }
        if !output.text[pos..].starts_with(LAYOUT_TOKEN) {
            continue;
        }
        resolved.push_str(&output.text[cursor..pos]);
        if let Some(label) = marker.plain_label
            && !label.trim().is_empty()
        {
            resolved.push_str("**");
            resolved.push_str(label.trim());
            resolved.push_str("**\n");
        } else if !resolved.is_empty() && !resolved.ends_with('\n') {
            resolved.push('\n');
        }
        cursor = pos + LAYOUT_TOKEN.len();
    }
    resolved.push_str(&output.text[cursor..]);
    resolved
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
    pub(crate) float: Option<&'a str>,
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
            float: None,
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
                "label" | "name" if is_valid_myst_label(value) => options.label = Some(value),
                "src" if options.src.is_none() && image_url(value) => options.src = Some(value),
                "alt" => options.alt = value,
                "align" if matches!(value, "left" | "center" | "right") => {
                    options.align = Some(value)
                }
                "float" => match value {
                    "top" => options.float = Some("top"),
                    "bottom" => options.float = Some("bottom"),
                    "block-start" => options.float = Some("block-start"),
                    "block-end" => options.float = Some("block-end"),
                    "snap-block" | "snap" => options.float = Some("snap-block"),
                    _ => {}
                },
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

fn is_valid_myst_label(value: &str) -> bool {
    if valid_label(value) {
        return true;
    }
    value.len() <= 64
        && value.strip_prefix("eq:").is_some_and(|key| {
            !key.is_empty()
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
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

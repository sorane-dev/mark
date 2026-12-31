// SPDX-License-Identifier: MIT OR Apache-2.0

//! Keep labels visible and recover common unquoted or Unicode label spellings
//! without modifying the manuscript or its source offsets.

use std::{borrow::Cow, collections::BTreeMap, fmt::Write};

use oxmaid::RenderOptions;

/// Preserve author-supplied labels on flowchart symbol shapes that Mermaid draws
/// without visible text (`sm-circ`, `f-circ`, `framed-circle`, `fork`, `hourglass`, `bolt`).
pub(super) fn preserve_symbol_labels(source: &str) -> Cow<'_, str> {
    let (front_matter, body) = split_front_matter(source);
    let Some(header) = first_non_comment_line(body) else {
        return Cow::Borrowed(source);
    };
    let kind = header.split_whitespace().next().unwrap_or("");
    if !matches!(
        kind,
        "flowchart" | "graph" | "flowchart-elk" | "swimlane" | "swimlane-beta"
    ) {
        return Cow::Borrowed(source);
    }
    if !body.contains("@{") {
        return Cow::Borrowed(source);
    }

    let mut out = String::with_capacity(source.len());
    out.push_str(front_matter);
    let mut changed = false;

    for segment in body.split_inclusive('\n') {
        if let Some(rewritten) = rewrite_symbol_shape_line(segment) {
            out.push_str(&rewritten);
            changed = true;
        } else {
            out.push_str(segment);
        }
    }

    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(source)
    }
}

fn rewrite_symbol_shape_line(line: &str) -> Option<String> {
    let at_pos = line.find("@{")?;
    let brace_start = at_pos + 2;
    let close_rel = line[brace_start..].find('}')?;
    let meta = &line[brace_start..brace_start + close_rel];

    // Only rewrite when an explicit non-empty label is supplied.
    let label = extract_meta_value(meta, "label")?;
    let label_unquoted = label.trim().trim_matches('"').trim();
    if label_unquoted.is_empty() {
        return None;
    }

    // Check whether the node ID equals the label (in which case keep the symbol as-is).
    let node_id = line[..at_pos]
        .trim_end()
        .rsplit(|c: char| c.is_ascii_whitespace() || c == ';')
        .next()
        .unwrap_or("");
    if node_id == label_unquoted {
        return None;
    }

    let (shape_span_start, shape_span_end, shape_val) = find_meta_value_span(meta, "shape")?;
    let raw_shape = shape_val.trim().trim_matches('"').trim_matches('\'');
    let replacement = match raw_shape {
        "sm-circ" | "small-circle" | "start" | "f-circ" | "filled-circle" | "junction"
        | "framed-circle" | "fr-circ" | "stop" => "circle",
        "fork" | "join" | "hourglass" | "collate" | "bolt" | "com-link" | "lightning-bolt" => {
            "rect"
        }
        _ => return None,
    };

    let abs_start = brace_start + shape_span_start;
    let abs_end = brace_start + shape_span_end;
    let mut updated = String::with_capacity(line.len());
    updated.push_str(&line[..abs_start]);
    updated.push_str(replacement);
    updated.push_str(&line[abs_end..]);
    Some(updated)
}

fn extract_meta_value<'a>(meta: &'a str, key: &str) -> Option<&'a str> {
    let (_, _, val) = find_meta_value_span(meta, key)?;
    Some(val)
}

fn find_meta_value_span<'a>(meta: &'a str, key: &str) -> Option<(usize, usize, &'a str)> {
    let bytes = meta.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'-'))
        {
            i += 1;
        }
        let found_key = &meta[k_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) != Some(&b':') {
            while i < bytes.len() && bytes[i] != b',' {
                i += 1;
            }
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let v_start = i;
        let v_end = if matches!(bytes.get(i), Some(b'"' | b'\'')) {
            let q = bytes[i];
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == q {
                    i += 1;
                    break;
                }
                i += 1;
            }
            i
        } else {
            while i < bytes.len() && bytes[i] != b',' {
                i += 1;
            }
            let mut end = i;
            while end > v_start && bytes[end - 1].is_ascii_whitespace() {
                end -= 1;
            }
            end
        };
        if found_key == key {
            return Some((v_start, v_end, &meta[v_start..v_end]));
        }
    }
    None
}

/// Retry rendering with safe quoting or ASCII placeholder substitution for diagrams
/// where Mermaid/oxmaid rejects bare Unicode tokens (Sankey CSV, XYChart x-axis, Requirement).
pub(super) fn retry(source: &str, options: &RenderOptions) -> Option<String> {
    let (front_matter, body_all) = split_front_matter(source);
    let trimmed_body = body_all.trim();
    let (header, rest) = trimmed_body.split_once('\n')?;
    let kind = header.split_whitespace().next()?;
    match kind {
        "sankey" | "sankey-beta" if header.trim() == kind => {
            return sankey(front_matter, rest, options);
        }
        "xychart" | "xychart-beta" | "requirementDiagram" => {}
        _ => return None,
    }

    let mut fixed = String::with_capacity(source.len() + 32);
    fixed.push_str(front_matter);
    writeln!(fixed, "{header}").ok()?;
    let mut changed = false;
    for line in rest.lines() {
        let trimmed = line.trim();
        if kind == "requirementDiagram" {
            if let Some((name, value)) = trimmed.split_once(':')
                && matches!(name.trim(), "id" | "text")
                && !value.trim().starts_with('"')
            {
                writeln!(fixed, "{}: {}", name.trim(), quoted(value)?).ok()?;
                changed = true;
                continue;
            }
        } else if let Some(axis) = trimmed.strip_prefix("x-axis")
            && let Some((title, labels)) = axis.split_once('[')
            && let Some(labels) = labels.strip_suffix(']')
        {
            let labels = labels.split(',').map(quoted).collect::<Option<Vec<_>>>()?;
            writeln!(fixed, "x-axis{title}[{}]", labels.join(", ")).ok()?;
            changed = true;
            continue;
        }
        writeln!(fixed, "{line}").ok()?;
    }
    if !changed {
        return None;
    }
    oxmaid::render_with(&fixed, options).ok()
}

fn quoted(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.contains("%%") || value.contains(['{', '}', '[', ']', '\\']) {
        return None;
    }
    if let Some(inner) = value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        return (!inner.contains('"')).then(|| value.to_owned());
    }
    (!value.contains('"')).then(|| format!("\"{value}\""))
}

// Mermaid / oxmaid Sankey CSV accepts only printable ASCII in node names.
// Substitute deterministic ASCII placeholders for parsing and layout, then restore
// the XML-escaped original Unicode names in the emitted SVG.
fn sankey(front_matter: &str, body: &str, options: &RenderOptions) -> Option<String> {
    if body.is_ascii() || body.contains("%%") {
        return None;
    }
    let mut rows = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .from_reader(body.as_bytes());
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut ordered: Vec<(String, String)> = Vec::new();
    let mut fixed = String::with_capacity(front_matter.len() + body.len() + 64);
    fixed.push_str(front_matter);
    fixed.push_str("sankey\n");

    for row in rows.records() {
        let row = row.ok()?;
        if row.len() != 3 {
            return None;
        }
        for name in [&row[0], &row[1]] {
            if name.is_empty() || name.contains(['<', '>']) || name.contains(char::is_control) {
                return None;
            }
            let token = if let Some(existing) = names.get(name) {
                existing.clone()
            } else {
                let id = names.len();
                let tok = format!("SRNSANKNODE{id:04}END");
                names.insert(name.to_owned(), tok.clone());
                ordered.push((tok.clone(), name.to_owned()));
                tok
            };
            write!(fixed, "{token},").ok()?;
        }
        let weight = row[2].parse::<f64>().ok()?;
        if !weight.is_finite() || weight < 0.0 {
            return None;
        }
        writeln!(fixed, "{}", &row[2]).ok()?;
    }

    let mut svg = oxmaid::render_with(&fixed, options).ok()?;
    for (token, original) in ordered {
        let escaped = crate::chart::cjk_svg::xml_escape_text(&original);
        svg = svg.replace(&token, &escaped);
    }
    Some(svg)
}

pub(super) fn split_front_matter(source: &str) -> (&str, &str) {
    let trimmed_bom = source.strip_prefix('\u{feff}').unwrap_or(source);
    let bom_len = source.len() - trimmed_bom.len();
    let first_line_end = trimmed_bom.find('\n').unwrap_or(trimmed_bom.len());
    let first_line = trimmed_bom[..first_line_end].trim_end_matches('\r');
    if first_line.trim() != "---" || first_line_end >= trimmed_bom.len() {
        return ("", source);
    }
    let mut offset = first_line_end + 1;
    while offset < trimmed_bom.len() {
        let next_nl = trimmed_bom[offset..]
            .find('\n')
            .map_or(trimmed_bom.len(), |r| offset + r);
        let line = trimmed_bom[offset..next_nl].trim_end_matches('\r');
        if line.trim() == "---" {
            let fm_end = if next_nl < trimmed_bom.len() {
                bom_len + next_nl + 1
            } else {
                bom_len + next_nl
            };
            return (&source[..fm_end], &source[fm_end..]);
        }
        offset = if next_nl < trimmed_bom.len() {
            next_nl + 1
        } else {
            trimmed_bom.len()
        };
    }
    ("", source)
}

pub(super) fn first_non_comment_line(body: &str) -> Option<&str> {
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }
        return Some(trimmed);
    }
    None
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Keep labels visible without changing the manuscript or its source offsets.

use std::{collections::BTreeMap, fmt::Write};

use oxmaid::flowchart::{Flowchart, NodeShape};
use oxmaid::{Diagram, RenderOptions};

// oxmaid 0.5 draws these symbols without any label. Keep the former
// label-bearing shapes when the author supplied text distinct from the ID.
pub(super) fn preserve_node_labels(chart: &mut Flowchart) {
    use NodeShape::*;
    for node in &mut chart.nodes {
        if node.label == node.id || node.label.trim().is_empty() {
            continue;
        }
        node.shape = match node.shape {
            SmallCircle | FramedCircle | FilledCircle => Circle,
            Fork | Hourglass | Bolt => Rect,
            _ => continue,
        };
    }
}

pub(super) fn retry(source: &str, options: &RenderOptions) -> Option<Diagram> {
    let (header, body) = source.trim().split_once('\n')?;
    let kind = header.split_whitespace().next()?;
    match kind {
        "sankey" | "sankey-beta" if header.trim() == kind => return sankey(body, options),
        "xychart" | "xychart-beta" | "requirementDiagram" => {}
        _ => return None,
    }
    let mut fixed = format!("{header}\n");
    let mut changed = false;
    for line in body.lines() {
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
    oxmaid::parse_with(&fixed, options).ok()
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

// oxmaid accepts only printable ASCII in Sankey CSV fields. Use stable numeric
// node names for parsing and graph validation, then restore the plain text
// before layout so label measurement uses the reader's actual text.
fn sankey(body: &str, options: &RenderOptions) -> Option<Diagram> {
    if body.is_ascii() || body.contains("%%") {
        return None;
    }
    let mut rows = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .from_reader(body.as_bytes());
    let mut names = BTreeMap::new();
    let mut fixed = String::from("sankey\n");
    for row in rows.records() {
        let row = row.ok()?;
        if row.len() != 3 {
            return None;
        }
        for name in [&row[0], &row[1]] {
            if name.is_empty() || name.contains(['<', '>']) || name.contains(char::is_control) {
                return None;
            }
            let next = names.len();
            let id = names.entry(name.to_owned()).or_insert(next);
            write!(fixed, "{id},").ok()?;
        }
        let weight = row[2].parse::<f64>().ok()?;
        if !weight.is_finite() || weight < 0.0 {
            return None;
        }
        writeln!(fixed, "{}", &row[2]).ok()?;
    }
    let Diagram::Sankey(mut diagram) = oxmaid::parse_with(&fixed, options).ok()? else {
        return None;
    };
    for (name, id) in names {
        let node = diagram.nodes.get_mut(id)?;
        if *node != id.to_string() {
            return None;
        }
        *node = name;
    }
    Some(Diagram::Sankey(diagram))
}

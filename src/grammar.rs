// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use abnf::types::{Kind, Node, Repeat, TerminalValues};
use railroad::{
    Choice, Comment, Diagram, Empty, End, LabeledBox, Node as Track, NonTerminal, Optional,
    Sequence, Start, Terminal, VerticalGrid,
};

use crate::{
    fence::{DiagramImage, attribute, render_image},
    inline::escape,
};

struct Rule {
    name: String,
    base: Option<Node>,
    extensions: Vec<Node>,
}

pub(crate) fn render(source: &str, attrs: &str) -> Result<String, String> {
    check_nesting(source)?;
    let source = source.trim_start_matches('\u{feff}');
    let mut input = source.to_owned();
    if !input.ends_with('\n') {
        input.push('\n');
    }
    let parsed = abnf::rulelist(&input).map_err(|error| format!("invalid ABNF: {error}"))?;
    let mut index = HashMap::new();
    let mut rules = Vec::new();
    for rule in parsed {
        let key = rule.name().to_ascii_lowercase();
        let position = *index.entry(key).or_insert_with(|| {
            let position = rules.len();
            rules.push(Rule {
                name: rule.name().into(),
                base: None,
                extensions: Vec::new(),
            });
            position
        });
        let definition = &mut rules[position];
        match rule.kind() {
            Kind::Basic => {
                if definition.base.is_some() {
                    return Err(format!("duplicate ABNF definition for {}", rule.name()));
                }
                definition.base = Some(rule.node().clone());
            }
            Kind::Incremental => definition.extensions.push(rule.node().clone()),
        }
    }
    let selection = attribute(attrs, "rule");
    let mut diagrams = Vec::new();
    let mut budget = 1_024;
    for rule in rules.into_iter().filter(|rule| {
        selection
            .as_ref()
            .is_none_or(|selected| rule.name.eq_ignore_ascii_case(selected))
    }) {
        let label = if rule.base.is_some() {
            rule.name
        } else {
            format!("{} (incremental alternatives)", rule.name)
        };
        let mut tracks = Vec::new();
        for node in rule.base.iter().chain(&rule.extensions) {
            match node {
                Node::Alternatives(alternatives) => {
                    for alternative in alternatives {
                        tracks.push(track(alternative, &mut budget)?);
                    }
                }
                node => tracks.push(track(node, &mut budget)?),
            }
        }
        let body = if tracks.len() == 1 {
            tracks.pop().expect("one track")
        } else {
            Box::new(Choice::new(tracks))
        };
        let line = Sequence::<Box<dyn Track>>::new(vec![Box::new(Start), body, Box::new(End)]);
        diagrams.push(LabeledBox::new(line, Comment::new(label)));
    }
    if diagrams.is_empty() {
        return Err("no matching ABNF rule".into());
    }
    let grid = VerticalGrid::new(diagrams);
    if grid.width() > 2400 || grid.height() > 6000 {
        return Err("ABNF diagram is too large; select a rule with rule=".into());
    }
    let mut diagram = Diagram::with_default_css(grid);
    diagram.add_css("svg.railroad { background: transparent; }");
    let svg = diagram.to_string();
    let figure = render_image(source, "abnf", attrs, DiagramImage::Svg(svg))?;
    Ok(format!(
        "{figure}<details class=\"grammar-source\"><summary>ABNF source</summary><pre><code class=\"language-abnf\">{}</code></pre></details>\n",
        escape(source)
    ))
}

fn track(node: &Node, budget: &mut usize) -> Result<Box<dyn Track>, String> {
    *budget = budget
        .checked_sub(1)
        .ok_or("ABNF diagram exceeds 1024 grammar nodes")?;
    Ok(match node {
        Node::Alternatives(nodes) => Box::new(Choice::new(
            nodes
                .iter()
                .map(|node| track(node, budget))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        Node::Concatenation(nodes) => Box::new(Sequence::new(
            nodes
                .iter()
                .map(|node| track(node, budget))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        Node::Group(node) => track(node, budget)?,
        Node::Optional(node) => Box::new(Optional::new(track(node, budget)?)),
        Node::Repetition { repeat, node } => repetition(repeat, track(node, budget)?)?,
        Node::Rulename(name) => Box::new(NonTerminal::new(name.clone())),
        Node::String(value) => {
            let case = if value.is_case_sensitive() { 's' } else { 'i' };
            Box::new(Terminal::new(format!("%{case}\"{}\"", value.as_str())))
        }
        Node::TerminalValues(TerminalValues::Range(start, end)) if start > end => {
            return Err("ABNF numeric range is reversed".into());
        }
        Node::TerminalValues(_) => Box::new(Terminal::new(node.to_string())),
        Node::Prose(prose) => Box::new(Comment::new(format!("<{prose}>"))),
    })
}

fn repetition(repeat: &Repeat, node: Box<dyn Track>) -> Result<Box<dyn Track>, String> {
    let min = repeat.min().unwrap_or(0);
    let max = repeat.max();
    if u32::try_from(min).is_err() || max.is_some_and(|max| u32::try_from(max).is_err()) {
        return Err("ABNF repetition bounds exceed 32 bits".into());
    }
    if max.is_some_and(|max| max < min) {
        return Err("ABNF repetition bounds are reversed".into());
    }
    let repeated: Box<dyn Track> = match max {
        Some(0) => return Ok(Box::new(Empty)),
        Some(1) if min == 1 => return Ok(node),
        Some(1) => node,
        _ => {
            let count = match max {
                Some(max) if min == max => format!("exactly {min}"),
                Some(max) => format!("{min}–{max} total"),
                None => format!("at least {min}"),
            };
            Box::new(railroad::Repeat::new(node, Comment::new(count)))
        }
    };
    Ok(if min == 0 {
        Box::new(Optional::new(repeated))
    } else {
        repeated
    })
}

fn check_nesting(source: &str) -> Result<(), String> {
    let mut depth = 0usize;
    let mut quoted_until = None;
    for byte in source.bytes() {
        if let Some(end) = quoted_until {
            if byte == end {
                quoted_until = None;
            }
            continue;
        }
        match byte {
            b'"' => quoted_until = Some(b'"'),
            b'<' => quoted_until = Some(b'>'),
            b';' => quoted_until = Some(b'\n'),
            b'(' | b'[' => {
                depth += 1;
                if depth > 32 {
                    return Err("ABNF groups and options exceed 32 levels".into());
                }
            }
            b')' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    Ok(())
}

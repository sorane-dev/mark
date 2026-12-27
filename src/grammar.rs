// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "grammars")]
use std::collections::HashMap;
use std::fmt::Write as _;

#[cfg(feature = "grammars")]
use abnf::types::{Kind, Node, Repeat, TerminalValues};
#[cfg(feature = "grammars")]
use railroad::{
    Choice, Comment, Empty, End, LabeledBox, NonTerminal, Optional, Sequence, Start, Terminal,
};
use railroad::{Diagram, Node as Track, VerticalGrid};

mod ebnf;
mod regex;

#[cfg(feature = "grammars")]
use crate::{
    disclosure::{RenderConfig, render_source_only, source_label_for_lang},
    fence::{DiagramImage, attribute, nonempty_attr, render_image},
    inline::escape,
};

pub(super) const MAX_NESTING_DEPTH: usize = 32;
pub(super) const MAX_RAILROAD_NODES: usize = 1_024;

#[cfg(feature = "grammars")]
pub(super) struct GrammarOptions {
    pub(super) layout_source: bool,
    pub(super) show_source: bool,
}

#[cfg(feature = "grammars")]
pub(super) fn parse_grammar_options(attrs: &str) -> Result<GrammarOptions, String> {
    let layout_source = match attribute(attrs, "layout").as_deref() {
        None | Some("diagram") => false,
        Some("source") => true,
        Some(_) => return Err("expected layout=diagram or source".into()),
    };
    let show_source = match attribute(attrs, "source").as_deref() {
        None | Some("full") => true,
        Some("none") => false,
        Some(_) => return Err("expected source=full or none".into()),
    };
    Ok(GrammarOptions {
        layout_source,
        show_source,
    })
}

#[cfg(feature = "grammars")]
pub(super) fn render_grammar_source(
    source: &str,
    attrs: &str,
    lang: &'static str,
    default_title: &'static str,
) -> String {
    let title = nonempty_attr(attrs, "alt");
    let config = RenderConfig {
        prefix: "spec",
        title: title.as_deref().unwrap_or(default_title),
        source,
        source_lang: lang,
        source_label: source_label_for_lang(lang),
        include_source: true,
    };
    render_source_only(&config)
}

pub(crate) fn finalize_railroad_svg<N: Track>(
    grid: VerticalGrid<N>,
    too_large_error: &'static str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    if grid.width() > 2400 || grid.height() > 6000 {
        return Err(too_large_error.into());
    }
    let mut diagram = Diagram::new(grid);
    diagram.add_css(&railroad_theme_css(theme));
    Ok(diagram.to_string())
}

#[cfg(feature = "plantuml")]
pub(crate) fn render_regex_svg(
    source: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    regex::render_svg_core(source, theme)
}

#[cfg(feature = "grammars")]
#[allow(clippy::too_many_arguments)]
pub(super) fn finalize_railroad<N: Track>(
    grid: VerticalGrid<N>,
    too_large_error: &'static str,
    source: &str,
    lang: &'static str,
    source_summary: &'static str,
    attrs: &str,
    theme: Option<&crate::Theme>,
    show_source: bool,
    svg_only: bool,
) -> Result<String, String> {
    let svg = finalize_railroad_svg(grid, too_large_error, theme)?;
    if svg_only {
        return Ok(svg);
    }
    let figure = render_image(source, lang, attrs, DiagramImage::Svg(svg))?;
    if show_source {
        Ok(format!(
            "{figure}<details class=\"grammar-source\"><summary>{source_summary}</summary><pre tabindex=\"0\"><code class=\"language-{lang}\">{}</code></pre></details>\n",
            escape(source)
        ))
    } else {
        Ok(figure)
    }
}

#[cfg(feature = "grammars")]
struct Rule {
    name: String,
    base: Option<Node>,
    extensions: Vec<Node>,
}

#[cfg(feature = "grammars")]
pub(crate) fn render(
    source: &str,
    language: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    if language == "regex" {
        return regex::render(source, attrs, theme, false);
    }
    if language == "ebnf" {
        return ebnf::render(source, attrs, theme, false);
    }
    render_inner(source, attrs, theme, false)
}

#[cfg(feature = "grammars")]
pub(crate) fn render_svg_only(
    source: &str,
    language: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<Option<String>, String> {
    if attribute(attrs, "layout").as_deref() == Some("source") {
        return Ok(None);
    }
    if language == "regex" {
        return regex::render(source, attrs, theme, true).map(Some);
    }
    if language == "ebnf" {
        return ebnf::render(source, attrs, theme, true).map(Some);
    }
    render_inner(source, attrs, theme, true).map(Some)
}

#[cfg(feature = "grammars")]
fn render_inner(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
    svg_only: bool,
) -> Result<String, String> {
    let options = parse_grammar_options(attrs)?;
    check_nesting(source)?;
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
    let selections: Option<Vec<String>> = attribute(attrs, "rule").map(|raw| {
        raw.split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()
    });
    if selections.as_ref().is_some_and(Vec::is_empty) {
        return Err("no matching ABNF rule".into());
    }
    let mut diagrams = Vec::new();
    let mut budget = MAX_RAILROAD_NODES;
    for rule in rules.into_iter().filter(|rule| {
        selections.as_ref().is_none_or(|selected| {
            selected
                .iter()
                .any(|wanted| rule.name.eq_ignore_ascii_case(wanted))
        })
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
    if options.layout_source {
        return Ok(render_grammar_source(source, attrs, "abnf", "ABNF grammar"));
    }
    finalize_railroad(
        VerticalGrid::new(diagrams),
        "ABNF diagram is too large; select a rule with rule=",
        source,
        "abnf",
        "ABNF source",
        attrs,
        theme,
        options.show_source,
        svg_only,
    )
}

#[cfg(feature = "grammars")]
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

#[cfg(feature = "grammars")]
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

#[cfg(feature = "grammars")]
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
                if depth > MAX_NESTING_DEPTH {
                    return Err("ABNF groups and options exceed 32 levels".into());
                }
            }
            b')' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    Ok(())
}

// `railroad` 0.4 scopes `DEFAULT_CSS` to `.railroad-themed` and bundles opaque
// theme backgrounds and grid gradients. Emit only the transparent base rules
// scoped to `svg.railroad` so diagrams stay styled and transparent.
const RAILROAD_BASE_CSS: &str = "\
svg.railroad { background: transparent; }
svg.railroad path { stroke-width: 3px; stroke: black; fill: none; }
svg.railroad .continuation circle, svg.railroad .continuation-start circle, svg.railroad .continuation-end circle { fill: black; stroke: none; }
svg.railroad .debug { stroke-width: 1px; stroke: red; }
svg.railroad text { font: 14px monospace; text-anchor: middle; }
svg.railroad .nonterminal text { font-weight: bold; }
svg.railroad text.comment { font: italic 12px monospace; }
svg.railroad rect, svg.railroad .annotation > path.annotation-marker { stroke-width: 3px; stroke: black; fill: hsl(-290, 70%, 90%); }
svg.railroad g.labeledbox > rect, svg.railroad .annotation > path.annotation-connector { stroke-width: 1px; stroke: grey; stroke-dasharray: 5px; fill: rgb(90, 90, 150); fill-opacity: .1; }
svg.railroad .annotation > path.annotation-connector { fill: none; }
svg.railroad .annotation > path.annotation-direction { stroke-width: 2px; stroke: black; }
svg.railroad rect.railroad_canvas { stroke-width: 0px; stroke: none; fill: none; }";

pub(super) fn railroad_theme_css(theme: Option<&crate::Theme>) -> String {
    let mut css = String::from(RAILROAD_BASE_CSS);
    if let Some(theme) = theme {
        let text_color = theme.color("text");
        let accent = theme
            .color("primary")
            .or_else(|| theme.chart_colors().first().map(String::as_str))
            .or(text_color);
        let surface_subtle = theme.color("surface_subtle");
        if let Some(color) = accent {
            write!(
                css,
                "\nsvg.railroad path, svg.railroad .annotation > path.annotation-direction {{ stroke: {color}; }}\
                 svg.railroad rect, svg.railroad .annotation > path.annotation-marker, svg.railroad g.labeledbox > rect {{ stroke: {color}; }}\
                 svg.railroad .continuation circle, svg.railroad .continuation-start circle, svg.railroad .continuation-end circle {{ fill: {color}; }}\
                 svg.railroad text.comment {{ fill: {color}; }}"
            )
            .unwrap();
        }
        if let Some(fill) = surface_subtle {
            write!(
                css,
                "\nsvg.railroad rect, svg.railroad .annotation > path.annotation-marker {{ fill: {fill}; }}"
            )
            .unwrap();
        }
        if let Some(text) = text_color {
            write!(css, "\nsvg.railroad text {{ fill: {text}; }}").unwrap();
        }
        css.push_str(
            "\nsvg.railroad rect.railroad_canvas { stroke-width: 0px; stroke: none; fill: none; }",
        );
    }
    css
}

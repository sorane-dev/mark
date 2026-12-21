// SPDX-License-Identifier: MIT OR Apache-2.0

//! CSS cascade resolution, specificity/layer ordering, and logical property normalization.

use std::collections::BTreeMap;

use crate::{
    css::{
        RawDeclaration, Stylesheet, parse_inline_style,
        selector::{PseudoElement, Specificity, matches_selector},
        values::{
            eval_calc_pt, parse_box_shorthand_2, parse_box_shorthand_4, parse_content_value,
            parse_counter_ops, parse_length_percentage, parse_string_set, resolve_vars,
        },
    },
    dom::{Dom, NodeId},
};

use super::{
    types::{
        AlignItemsStyle, BoxDecorationBreak, BreakInside, BreakValue, ColumnSpan, ComputedStyle,
        Display, FlexDirectionStyle, FlexWrapStyle, FloatValue, FootnoteDisplay, FootnotePolicy,
        HangingPunctuation, JustifyContentStyle, LineBreak, LogicalEdges, PhysicalEdges,
        PositionValue, PseudoStyles, RubyAlign, RubyPosition, StyledTree, TextAlign, TextAlignLast,
        TextCombineUpright, TextOrientation, WritingMode,
    },
    ua_print_stylesheet,
};

#[derive(Clone, Copy)]
struct DeclPriority {
    important_origin: u8,
    layer_rank: usize,
    specificity: Specificity,
    source_order: usize,
}

impl DeclPriority {
    fn key(self) -> (u8, usize, Specificity, usize) {
        (
            self.important_origin,
            self.layer_rank,
            self.specificity,
            self.source_order,
        )
    }
}

struct MatchedDecl<'a> {
    decl: &'a RawDeclaration,
    priority: DeclPriority,
}

/// Run CSS cascade and logical-axis normalization over `dom` using UA + author `stylesheet`.
pub fn compute_styles(dom: &Dom, author: &Stylesheet) -> StyledTree {
    let ua = ua_print_stylesheet();
    let count = dom.nodes.len();
    let mut styles = vec![ComputedStyle::default(); count];
    let mut pseudos = vec![PseudoStyles::default(); count];

    if let Some(html_id) = dom.document_element() {
        let base = ComputedStyle::default();
        compute_subtree(
            dom,
            html_id,
            &base,
            12.0,
            &ua,
            author,
            &mut styles,
            &mut pseudos,
        );
    }

    StyledTree { styles, pseudos }
}

fn layer_rank(sheet: &Stylesheet, layer: Option<&str>, important: bool) -> usize {
    let max_layers = sheet.layer_order.len();
    let base_rank = match layer {
        Some(name) => sheet
            .layer_order
            .iter()
            .position(|l| l == name)
            .unwrap_or(max_layers),
        None => max_layers + 1,
    };
    if important {
        // Important layered declarations invert layer priority relative to normal order.
        (max_layers + 2).saturating_sub(base_rank)
    } else {
        base_rank
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_subtree(
    dom: &Dom,
    node_id: NodeId,
    parent_style: &ComputedStyle,
    root_font_size_pt: f32,
    ua: &Stylesheet,
    author: &Stylesheet,
    styles: &mut [ComputedStyle],
    pseudos: &mut [PseudoStyles],
) {
    if dom.element(node_id).is_none() {
        return;
    }
    let is_root = dom.document_element() == Some(node_id);

    let style = resolve_element_style(
        dom,
        node_id,
        parent_style,
        root_font_size_pt,
        ua,
        author,
        None,
    );
    let next_root_fs = if is_root {
        style.font_size_pt
    } else {
        root_font_size_pt
    };

    let pseudo_set = PseudoStyles {
        before: resolve_pseudo_if_matched(
            dom,
            node_id,
            &style,
            next_root_fs,
            ua,
            author,
            PseudoElement::Before,
        ),
        after: resolve_pseudo_if_matched(
            dom,
            node_id,
            &style,
            next_root_fs,
            ua,
            author,
            PseudoElement::After,
        ),
        footnote_call: resolve_pseudo_if_matched(
            dom,
            node_id,
            &style,
            next_root_fs,
            ua,
            author,
            PseudoElement::FootnoteCall,
        ),
        footnote_marker: resolve_pseudo_if_matched(
            dom,
            node_id,
            &style,
            next_root_fs,
            ua,
            author,
            PseudoElement::FootnoteMarker,
        ),
    };

    styles[node_id.0] = style.clone();
    pseudos[node_id.0] = pseudo_set;

    for &child in &dom.node(node_id).children {
        compute_subtree(
            dom,
            child,
            &style,
            next_root_fs,
            ua,
            author,
            styles,
            pseudos,
        );
    }
}

fn collect_matching_decls<'a>(
    dom: &Dom,
    node_id: NodeId,
    ua: &'a Stylesheet,
    author: &'a Stylesheet,
    inline_decls: &'a [RawDeclaration],
    pseudo: Option<PseudoElement>,
) -> Vec<MatchedDecl<'a>> {
    let mut matched = Vec::new();

    for rule in &ua.style_rules {
        for sel in &rule.selectors.0 {
            if sel.pseudo_element == pseudo && matches_selector(dom, node_id, sel) {
                for decl in &rule.declarations {
                    matched.push(MatchedDecl {
                        decl,
                        priority: DeclPriority {
                            important_origin: if decl.important { 3 } else { 0 },
                            layer_rank: 0,
                            specificity: sel.specificity,
                            source_order: rule.source_order,
                        },
                    });
                }
            }
        }
    }

    for rule in &author.style_rules {
        for sel in &rule.selectors.0 {
            if sel.pseudo_element == pseudo && matches_selector(dom, node_id, sel) {
                for decl in &rule.declarations {
                    matched.push(MatchedDecl {
                        decl,
                        priority: DeclPriority {
                            important_origin: if decl.important { 2 } else { 1 },
                            layer_rank: layer_rank(author, rule.layer.as_deref(), decl.important),
                            specificity: sel.specificity,
                            source_order: rule.source_order,
                        },
                    });
                }
            }
        }
    }

    if pseudo.is_none() {
        for (idx, decl) in inline_decls.iter().enumerate() {
            matched.push(MatchedDecl {
                decl,
                priority: DeclPriority {
                    important_origin: if decl.important { 2 } else { 1 },
                    layer_rank: author.layer_order.len() + 3,
                    specificity: Specificity(u16::MAX, 0, 0),
                    source_order: author.style_rules.len() + idx,
                },
            });
        }
    }

    matched.sort_by_key(|m| m.priority.key());
    matched
}

fn resolve_pseudo_if_matched(
    dom: &Dom,
    node_id: NodeId,
    parent_style: &ComputedStyle,
    root_font_size_pt: f32,
    ua: &Stylesheet,
    author: &Stylesheet,
    pseudo: PseudoElement,
) -> Option<ComputedStyle> {
    let matched = collect_matching_decls(dom, node_id, ua, author, &[], Some(pseudo));
    if matched.is_empty() {
        return None;
    }
    Some(apply_matched_decls(
        parent_style,
        root_font_size_pt,
        &matched,
    ))
}

fn resolve_element_style(
    dom: &Dom,
    node_id: NodeId,
    parent_style: &ComputedStyle,
    root_font_size_pt: f32,
    ua: &Stylesheet,
    author: &Stylesheet,
    pseudo: Option<PseudoElement>,
) -> ComputedStyle {
    let inline_decls = if pseudo.is_none() {
        dom.attr(node_id, "style")
            .map(parse_inline_style)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let matched = collect_matching_decls(dom, node_id, ua, author, &inline_decls, pseudo);
    apply_matched_decls(parent_style, root_font_size_pt, &matched)
}

fn apply_matched_decls(
    parent_style: &ComputedStyle,
    root_font_size_pt: f32,
    matched: &[MatchedDecl<'_>],
) -> ComputedStyle {
    let mut style = ComputedStyle::inherit_from(parent_style);
    let mut winners: BTreeMap<&str, &str> = BTreeMap::new();

    // Collapse to winning declaration per property name in ascending cascade priority order.
    for m in matched {
        if m.decl.name.starts_with("--") {
            style
                .custom_properties
                .insert(m.decl.name.clone(), m.decl.value.clone());
        } else {
            winners.insert(m.decl.name.as_str(), m.decl.value.as_str());
        }
    }

    // Pass 1: resolve font-size and writing-mode before dependent/physical-to-logical mappings.
    if let Some(&raw_fs) = winners.get("font-size") {
        let resolved = resolve_vars(raw_fs, &style.custom_properties);
        if let Some(pt) =
            resolve_font_size_pt(&resolved, parent_style.font_size_pt, root_font_size_pt)
        {
            style.font_size_pt = pt;
        }
    }
    if let Some(&raw_wm) = winners.get("writing-mode") {
        let resolved = resolve_vars(raw_wm, &style.custom_properties);
        style.writing_mode = parse_writing_mode(&resolved, style.writing_mode);
    }

    let wm = style.writing_mode;
    let fs = style.font_size_pt;

    // Physical and logical margins can target the same edge. Apply these in
    // cascade order so the UA paragraph block gap cannot override margin: 0.
    let is_margin = |name: &str| name == "margin" || name.starts_with("margin-");
    for m in matched.iter().filter(|m| is_margin(&m.decl.name)) {
        let val = resolve_vars(&m.decl.value, &style.custom_properties);
        apply_property(&mut style, &m.decl.name, &val, wm, fs, root_font_size_pt);
    }

    // Pass 2: apply all remaining declarations in deterministic BTreeMap key order,
    // except apply shorthands before longhands by checking shorthands first.
    let mut deferred_longhands: Vec<(&str, &str)> = Vec::new();
    for (&name, &raw_val) in &winners {
        if is_margin(name) || matches!(name, "font-size" | "writing-mode") {
            continue;
        }
        if is_shorthand(name) {
            let val = resolve_vars(raw_val, &style.custom_properties);
            apply_property(&mut style, name, &val, wm, fs, root_font_size_pt);
        } else {
            deferred_longhands.push((name, raw_val));
        }
    }
    for (name, raw_val) in deferred_longhands {
        let val = resolve_vars(raw_val, &style.custom_properties);
        apply_property(&mut style, name, &val, wm, fs, root_font_size_pt);
    }

    style
}

fn is_shorthand(name: &str) -> bool {
    matches!(
        name,
        "margin"
            | "padding"
            | "margin-block"
            | "margin-inline"
            | "padding-block"
            | "padding-inline"
            | "border"
            | "border-width"
            | "border-color"
            | "border-top"
            | "border-right"
            | "border-bottom"
            | "border-left"
            | "border-block-start"
            | "border-block-end"
            | "border-inline-start"
            | "border-inline-end"
            | "text-emphasis"
            | "-webkit-text-emphasis"
            | "gap"
            | "flex"
    )
}

fn resolve_font_size_pt(raw: &str, parent_pt: f32, root_pt: f32) -> Option<f32> {
    let t = raw.trim().to_ascii_lowercase();
    match t.as_str() {
        "xx-small" => Some(7.0),
        "x-small" => Some(8.0),
        "small" => Some(10.0),
        "medium" => Some(12.0),
        "large" => Some(14.0),
        "x-large" => Some(18.0),
        "xx-large" => Some(24.0),
        "smaller" => Some(parent_pt * 0.833),
        "larger" => Some(parent_pt * 1.2),
        _ if t.starts_with("calc(") => eval_calc_pt(&t, parent_pt, root_pt),
        _ => parse_length_percentage(&t)?.to_pt(parent_pt, root_pt, Some(parent_pt)),
    }
}

fn parse_writing_mode(raw: &str, fallback: WritingMode) -> WritingMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "horizontal-tb" => WritingMode::HorizontalTb,
        "vertical-rl" => WritingMode::VerticalRl,
        "vertical-lr" => WritingMode::VerticalLr,
        _ => fallback,
    }
}

fn map_physical_edges_to_logical<T: Copy>(
    wm: WritingMode,
    phys: PhysicalEdges<T>,
) -> LogicalEdges<T> {
    match wm {
        WritingMode::HorizontalTb => LogicalEdges {
            block_start: phys.top,
            block_end: phys.bottom,
            inline_start: phys.left,
            inline_end: phys.right,
        },
        WritingMode::VerticalRl => LogicalEdges {
            block_start: phys.right,
            block_end: phys.left,
            inline_start: phys.top,
            inline_end: phys.bottom,
        },
        WritingMode::VerticalLr => LogicalEdges {
            block_start: phys.left,
            block_end: phys.right,
            inline_start: phys.top,
            inline_end: phys.bottom,
        },
    }
}

fn set_physical_edge<T: Copy>(wm: WritingMode, edges: &mut LogicalEdges<T>, side: &str, val: T) {
    match (wm, side) {
        (WritingMode::HorizontalTb, "top")
        | (WritingMode::VerticalRl, "right")
        | (WritingMode::VerticalLr, "left") => edges.block_start = val,
        (WritingMode::HorizontalTb, "bottom")
        | (WritingMode::VerticalRl, "left")
        | (WritingMode::VerticalLr, "right") => edges.block_end = val,
        (WritingMode::HorizontalTb, "left")
        | (WritingMode::VerticalRl | WritingMode::VerticalLr, "top") => edges.inline_start = val,
        (WritingMode::HorizontalTb, "right")
        | (WritingMode::VerticalRl | WritingMode::VerticalLr, "bottom") => edges.inline_end = val,
        _ => {}
    }
}

pub(super) fn parse_border_width_pt(raw: &str, fs: f32, root_fs: f32) -> Option<f32> {
    for tok in raw.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        match lower.as_str() {
            "none" | "hidden" => return Some(0.0),
            "thin" => return Some(0.75),
            "medium" => return Some(1.5),
            "thick" => return Some(2.25),
            _ => {
                if let Some(pt) =
                    parse_length_percentage(&lower).and_then(|l| l.to_pt(fs, root_fs, None))
                {
                    return Some(pt);
                }
            }
        }
    }
    None
}

fn parse_break_value(raw: &str) -> BreakValue {
    match raw.trim().to_ascii_lowercase().as_str() {
        "page" | "always" => BreakValue::Page,
        "right" | "recto" => BreakValue::Right,
        "left" | "verso" => BreakValue::Left,
        "column" => BreakValue::Column,
        "avoid" | "avoid-page" | "avoid-column" => BreakValue::Avoid,
        _ => BreakValue::Auto,
    }
}

fn apply_property(
    style: &mut ComputedStyle,
    name: &str,
    val: &str,
    wm: WritingMode,
    fs: f32,
    root_fs: f32,
) {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return;
    }
    match name {
        "display" => {
            style.display = match trimmed.to_ascii_lowercase().as_str() {
                "block" => Display::Block,
                "inline" => Display::Inline,
                "inline-block" => Display::InlineBlock,
                "list-item" => Display::ListItem,
                "table" => Display::Table,
                "table-header-group" => Display::TableHeaderGroup,
                "table-row-group" => Display::TableRowGroup,
                "table-footer-group" => Display::TableFooterGroup,
                "table-row" => Display::TableRow,
                "table-cell" => Display::TableCell,
                "table-caption" => Display::TableCaption,
                "flex" | "inline-flex" => Display::Flex,
                "grid" | "inline-grid" => Display::Grid,
                "ruby" => Display::Ruby,
                "ruby-base" => Display::RubyBase,
                "ruby-text" => Display::RubyText,
                "none" => Display::None,
                _ => style.display,
            };
        }
        "text-orientation" => {
            style.text_orientation = match trimmed.to_ascii_lowercase().as_str() {
                "upright" => TextOrientation::Upright,
                "sideways" => TextOrientation::Sideways,
                _ => TextOrientation::Mixed,
            };
        }
        "text-combine-upright" => {
            let lower = trimmed.to_ascii_lowercase();
            let mut parts = lower.split_ascii_whitespace();
            style.text_combine_upright = match (parts.next(), parts.next(), parts.next()) {
                (Some("all"), None, None) => TextCombineUpright::All,
                (Some("none"), None, None) => TextCombineUpright::None,
                (Some("digits"), limit, None) => match limit.unwrap_or("2").parse::<u8>() {
                    Ok(n @ 2..=4) => TextCombineUpright::Digits(n),
                    _ => style.text_combine_upright,
                },
                _ => style.text_combine_upright,
            };
        }
        "text-emphasis" | "-webkit-text-emphasis" => {
            style.text_emphasis = Some(trimmed.to_owned());
        }
        "text-spacing-trim" => {
            if trimmed.eq_ignore_ascii_case("space-all") {
                style.space_all = true;
            } else if trimmed.eq_ignore_ascii_case("normal") {
                style.space_all = false;
            }
        }
        "line-break" => {
            style.line_break = match trimmed.to_ascii_lowercase().as_str() {
                "loose" => LineBreak::Loose,
                "normal" => LineBreak::Normal,
                "strict" => LineBreak::Strict,
                "anywhere" => LineBreak::Anywhere,
                _ => LineBreak::Auto,
            };
        }
        "hanging-punctuation" => {
            style.hanging_punctuation = match trimmed.to_ascii_lowercase().as_str() {
                "allow-end" => HangingPunctuation::AllowEnd,
                "first" => HangingPunctuation::First,
                "last" => HangingPunctuation::Last,
                "force-end" => HangingPunctuation::ForceEnd,
                _ => HangingPunctuation::None,
            };
        }
        "ruby-position" => {
            style.ruby_position = match trimmed.to_ascii_lowercase().as_str() {
                "under" => RubyPosition::Under,
                _ => RubyPosition::Over,
            };
        }
        "ruby-align" => {
            style.ruby_align = match trimmed.to_ascii_lowercase().as_str() {
                "start" => RubyAlign::Start,
                "center" => RubyAlign::Center,
                "space-between" => RubyAlign::SpaceBetween,
                _ => RubyAlign::SpaceAround,
            };
        }
        "font-weight" => {
            let lower = trimmed.to_ascii_lowercase();
            style.font_weight = match lower.as_str() {
                "normal" => 400,
                "bold" => 700,
                _ => lower.parse::<u16>().unwrap_or(style.font_weight),
            };
        }
        "font-style" => style.font_style = trimmed.to_ascii_lowercase(),
        "font-family" => style.font_family = Some(trimmed.to_owned()),
        "line-height" => style.line_height = Some(trimmed.to_owned()),
        "text-align" => {
            style.text_align = match trimmed.to_ascii_lowercase().as_str() {
                "start" => TextAlign::Start,
                "end" => TextAlign::End,
                "left" => TextAlign::Left,
                "right" => TextAlign::Right,
                "center" => TextAlign::Center,
                "justify" => TextAlign::Justify,
                _ => style.text_align,
            };
        }
        "text-align-last" => {
            style.text_align_last = match trimmed.to_ascii_lowercase().as_str() {
                "start" => TextAlignLast::Start,
                "end" => TextAlignLast::End,
                "left" => TextAlignLast::Left,
                "right" => TextAlignLast::Right,
                "center" => TextAlignLast::Center,
                "justify" => TextAlignLast::Justify,
                _ => TextAlignLast::Auto,
            };
        }
        "text-decoration" | "text-decoration-line" => {
            let mut underline = false;
            let mut line_through = false;
            let mut reset = false;
            for tok in trimmed.split_ascii_whitespace() {
                match tok.to_ascii_lowercase().as_str() {
                    "none" => {
                        reset = true;
                        underline = false;
                        line_through = false;
                    }
                    "underline" => underline = true,
                    "line-through" => line_through = true,
                    _ => {}
                }
            }
            if reset {
                style.text_decoration_underline = false;
                style.text_decoration_line_through = false;
            } else {
                if underline {
                    style.text_decoration_underline = true;
                }
                if line_through {
                    style.text_decoration_line_through = true;
                }
            }
        }
        "text-indent" => style.text_indent = parse_length_percentage(trimmed),
        "letter-spacing" => {
            if trimmed.eq_ignore_ascii_case("normal") {
                style.letter_spacing_pt = 0.0;
            } else if let Some(pt) =
                parse_length_percentage(trimmed).and_then(|l| l.to_pt(fs, root_fs, None))
            {
                style.letter_spacing_pt = pt.clamp(-fs * 0.25, fs * 2.0);
            }
        }
        "white-space" => style.white_space = trimmed.to_ascii_lowercase(),
        "color" => style.color = Some(trimmed.to_owned()),

        // Logical & physical sizing normalized to logical axes using resolved `wm`
        "inline-size" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.inline_size = v;
            }
        }
        "block-size" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.block_size = v;
            }
        }
        "width" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.block_size = v;
                } else {
                    style.inline_size = v;
                }
            }
        }
        "height" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.inline_size = v;
                } else {
                    style.block_size = v;
                }
            }
        }
        "min-inline-size" => style.min_inline_size = parse_length_percentage(trimmed),
        "max-inline-size" => style.max_inline_size = parse_length_percentage(trimmed),
        "min-block-size" => style.min_block_size = parse_length_percentage(trimmed),
        "max-block-size" => style.max_block_size = parse_length_percentage(trimmed),
        "min-width" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.min_block_size = Some(v);
                } else {
                    style.min_inline_size = Some(v);
                }
            }
        }
        "max-width" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.max_block_size = Some(v);
                } else {
                    style.max_inline_size = Some(v);
                }
            }
        }
        "min-height" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.min_inline_size = Some(v);
                } else {
                    style.min_block_size = Some(v);
                }
            }
        }
        "max-height" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.max_inline_size = Some(v);
                } else {
                    style.max_block_size = Some(v);
                }
            }
        }

        // Logical & physical margins
        "margin" => {
            if let Some([t, r, b, l]) = parse_box_shorthand_4(trimmed) {
                style.margin = map_physical_edges_to_logical(
                    wm,
                    PhysicalEdges {
                        top: t,
                        right: r,
                        bottom: b,
                        left: l,
                    },
                );
            }
        }
        "margin-block" => {
            if let Some([s, e]) = parse_box_shorthand_2(trimmed) {
                style.margin.block_start = s;
                style.margin.block_end = e;
            }
        }
        "margin-inline" => {
            if let Some([s, e]) = parse_box_shorthand_2(trimmed) {
                style.margin.inline_start = s;
                style.margin.inline_end = e;
            }
        }
        "margin-block-start" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.margin.block_start = v;
            }
        }
        "margin-block-end" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.margin.block_end = v;
            }
        }
        "margin-inline-start" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.margin.inline_start = v;
            }
        }
        "margin-inline-end" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.margin.inline_end = v;
            }
        }
        "margin-top" | "margin-right" | "margin-bottom" | "margin-left" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                set_physical_edge(wm, &mut style.margin, &name["margin-".len()..], v);
            }
        }

        // Logical & physical padding
        "padding" => {
            if let Some([t, r, b, l]) = parse_box_shorthand_4(trimmed) {
                style.padding = map_physical_edges_to_logical(
                    wm,
                    PhysicalEdges {
                        top: t,
                        right: r,
                        bottom: b,
                        left: l,
                    },
                );
            }
        }
        "padding-block" => {
            if let Some([s, e]) = parse_box_shorthand_2(trimmed) {
                style.padding.block_start = s;
                style.padding.block_end = e;
            }
        }
        "padding-inline" => {
            if let Some([s, e]) = parse_box_shorthand_2(trimmed) {
                style.padding.inline_start = s;
                style.padding.inline_end = e;
            }
        }
        "padding-block-start" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.padding.block_start = v;
            }
        }
        "padding-block-end" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.padding.block_end = v;
            }
        }
        "padding-inline-start" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.padding.inline_start = v;
            }
        }
        "padding-inline-end" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.padding.inline_end = v;
            }
        }
        "padding-top" | "padding-right" | "padding-bottom" | "padding-left" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                set_physical_edge(wm, &mut style.padding, &name["padding-".len()..], v);
            }
        }

        // Border widths, radius, and colors
        "border" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width = LogicalEdges::uniform(pt);
            }
            if let Some(col) = extract_color_token(trimmed) {
                style.border_color = Some(col);
            }
        }
        "border-radius" => {
            if let Some(first) = trimmed.split_ascii_whitespace().next()
                && let Some(pt) =
                    parse_length_percentage(first).and_then(|l| l.to_pt(fs, root_fs, None))
            {
                style.border_radius_pt = pt.max(0.0);
            }
        }
        "border-color" => {
            style.border_color = Some(trimmed.to_owned());
        }
        "border-inline-start-color" => {
            let col = trimmed.to_owned();
            if style.border_color.is_none() {
                style.border_color = Some(col.clone());
            }
            style.border_inline_start_color = Some(col);
        }
        "border-left-color" => {
            let col = trimmed.to_owned();
            if !wm.is_vertical() {
                if style.border_color.is_none() {
                    style.border_color = Some(col.clone());
                }
                style.border_inline_start_color = Some(col);
            } else {
                style.border_color = Some(col);
            }
        }
        "border-top-color" => {
            let col = trimmed.to_owned();
            if wm.is_vertical() {
                if style.border_color.is_none() {
                    style.border_color = Some(col.clone());
                }
                style.border_inline_start_color = Some(col);
            } else {
                style.border_color = Some(col);
            }
        }
        "border-right-color"
        | "border-bottom-color"
        | "border-block-start-color"
        | "border-block-end-color"
        | "border-inline-end-color" => {
            style.border_color = Some(trimmed.to_owned());
        }
        "background-color" => {
            let lower = trimmed.to_ascii_lowercase();
            style.background_color =
                (!matches!(lower.as_str(), "none" | "transparent")).then(|| trimmed.to_owned());
        }
        "background" => {
            let lower = trimmed.to_ascii_lowercase();
            if matches!(lower.as_str(), "none" | "transparent") {
                style.background_color = None;
            } else if let Some(col) = extract_color_token(trimmed) {
                style.background_color = Some(col);
            }
        }
        "border-width" => {
            if let Some([t, r, b, l]) = parse_box_shorthand_4(trimmed) {
                style.border_width = map_physical_edges_to_logical(
                    wm,
                    PhysicalEdges {
                        top: t.to_pt(fs, root_fs, None).unwrap_or(0.0),
                        right: r.to_pt(fs, root_fs, None).unwrap_or(0.0),
                        bottom: b.to_pt(fs, root_fs, None).unwrap_or(0.0),
                        left: l.to_pt(fs, root_fs, None).unwrap_or(0.0),
                    },
                );
            }
        }
        "border-block-start" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width.block_start = pt;
            }
            if let Some(col) = extract_color_token(trimmed) {
                style.border_color = Some(col);
            }
        }
        "border-block-end" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width.block_end = pt;
            }
            if let Some(col) = extract_color_token(trimmed) {
                style.border_color = Some(col);
            }
        }
        "border-inline-start" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width.inline_start = pt;
            }
            if let Some(col) = extract_color_token(trimmed) {
                if style.border_color.is_none() {
                    style.border_color = Some(col.clone());
                }
                style.border_inline_start_color = Some(col);
            }
        }
        "border-inline-end" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width.inline_end = pt;
            }
            if let Some(col) = extract_color_token(trimmed) {
                style.border_color = Some(col);
            }
        }
        "border-top" | "border-right" | "border-bottom" | "border-left" => {
            let side = &name["border-".len()..];
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                set_physical_edge(wm, &mut style.border_width, side, pt);
            }
            if let Some(col) = extract_color_token(trimmed) {
                let is_inline_start =
                    (!wm.is_vertical() && side == "left") || (wm.is_vertical() && side == "top");
                if is_inline_start {
                    if style.border_color.is_none() {
                        style.border_color = Some(col.clone());
                    }
                    style.border_inline_start_color = Some(col);
                } else {
                    style.border_color = Some(col);
                }
            }
        }

        // Fragmentation, Paged Media, GCPM, multi-column
        "page" => {
            let p = trimmed.to_ascii_lowercase();
            style.page = (p != "auto" && !p.is_empty()).then_some(trimmed.to_owned());
        }
        "break-before" | "page-break-before" => style.break_before = parse_break_value(trimmed),
        "break-after" | "page-break-after" => style.break_after = parse_break_value(trimmed),
        "break-inside" | "page-break-inside" => {
            style.break_inside = match trimmed.to_ascii_lowercase().as_str() {
                "avoid" | "avoid-page" | "avoid-column" => BreakInside::Avoid,
                _ => BreakInside::Auto,
            };
        }
        "box-decoration-break" | "-webkit-box-decoration-break" => {
            style.box_decoration_break = match trimmed.to_ascii_lowercase().as_str() {
                "clone" => BoxDecorationBreak::Clone,
                _ => BoxDecorationBreak::Slice,
            };
        }
        "orphans" => {
            if let Ok(n) = trimmed.parse::<u16>() {
                style.orphans = n.max(1);
            }
        }
        "widows" => {
            if let Ok(n) = trimmed.parse::<u16>() {
                style.widows = n.max(1);
            }
        }
        "float" => {
            style.float = match trimmed.to_ascii_lowercase().as_str() {
                "left" => FloatValue::Left,
                "right" => FloatValue::Right,
                "top" => FloatValue::Top,
                "bottom" => FloatValue::Bottom,
                "footnote" => FloatValue::Footnote,
                "block-start" => FloatValue::BlockStart,
                "block-end" => FloatValue::BlockEnd,
                "inline-start" => FloatValue::InlineStart,
                "inline-end" => FloatValue::InlineEnd,
                _ => FloatValue::None,
            };
        }
        "position" => {
            let lower = trimmed.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix("running(")
                && let Some(end) = rest.find(')')
            {
                let start = "running(".len();
                let raw_ident = trimmed[start..start + end].trim();
                if !raw_ident.is_empty() {
                    style.position = PositionValue::Running(raw_ident.to_owned());
                }
            } else {
                style.position = match lower.as_str() {
                    "relative" => PositionValue::Relative,
                    "absolute" => PositionValue::Absolute,
                    "fixed" => PositionValue::Fixed,
                    "sticky" => PositionValue::Sticky,
                    _ => PositionValue::Static,
                };
            }
        }
        "string-set" => style.string_set = parse_string_set(trimmed),
        "counter-reset" => style.counter_reset = parse_counter_ops(trimmed, 0),
        "counter-set" => style.counter_set = parse_counter_ops(trimmed, 0),
        "counter-increment" => style.counter_increment = parse_counter_ops(trimmed, 1),
        "list-style" | "list-style-type" => {
            let mut found_none = false;
            let mut found_type: Option<String> = None;
            for tok in trimmed.split_whitespace() {
                let lower = tok.to_ascii_lowercase();
                if matches!(lower.as_str(), "inside" | "outside") {
                    continue;
                }
                if lower == "none" {
                    found_none = true;
                    found_type = None;
                    break;
                }
                if found_type.is_none() {
                    found_type = Some(lower);
                }
            }
            style.list_style_none = found_none;
            style.list_style_type = found_type;
        }
        "content" => style.content = parse_content_value(trimmed),
        "column-count" => {
            let lower = trimmed.to_ascii_lowercase();
            style.column_count = if lower == "auto" {
                None
            } else {
                lower.parse::<u8>().ok().filter(|&n| n >= 1)
            };
        }
        "column-gap" => {
            style.column_gap_pt =
                parse_length_percentage(trimmed).and_then(|l| l.to_pt(fs, root_fs, None));
        }
        "column-rule" => {
            style.column_rule = (!trimmed.eq_ignore_ascii_case("none")).then(|| trimmed.to_owned());
        }
        "column-span" => {
            style.column_span = match trimmed.to_ascii_lowercase().as_str() {
                "all" => ColumnSpan::All,
                _ => ColumnSpan::None,
            };
        }
        "footnote-display" => {
            style.footnote_display = match trimmed.to_ascii_lowercase().as_str() {
                "inline" => FootnoteDisplay::Inline,
                "compact" => FootnoteDisplay::Compact,
                _ => FootnoteDisplay::Block,
            };
        }
        "footnote-policy" => {
            style.footnote_policy = match trimmed.to_ascii_lowercase().as_str() {
                "line" => FootnotePolicy::Line,
                "block" => FootnotePolicy::Block,
                _ => FootnotePolicy::Auto,
            };
        }
        "flex-direction" => {
            style.flex_direction = match trimmed.to_ascii_lowercase().as_str() {
                "row-reverse" => FlexDirectionStyle::RowReverse,
                "column" => FlexDirectionStyle::Column,
                "column-reverse" => FlexDirectionStyle::ColumnReverse,
                _ => FlexDirectionStyle::Row,
            };
        }
        "flex-wrap" => {
            style.flex_wrap = match trimmed.to_ascii_lowercase().as_str() {
                "wrap" => FlexWrapStyle::Wrap,
                "wrap-reverse" => FlexWrapStyle::WrapReverse,
                _ => FlexWrapStyle::NoWrap,
            };
        }
        "flex-grow" => {
            if let Ok(n) = trimmed.parse::<f32>()
                && n >= 0.0
            {
                style.flex_grow = n;
            }
        }
        "flex-shrink" => {
            if let Ok(n) = trimmed.parse::<f32>()
                && n >= 0.0
            {
                style.flex_shrink = n;
            }
        }
        "flex" => {
            let lower = trimmed.to_ascii_lowercase();
            match lower.as_str() {
                "none" => {
                    style.flex_grow = 0.0;
                    style.flex_shrink = 0.0;
                }
                "auto" => {
                    style.flex_grow = 1.0;
                    style.flex_shrink = 1.0;
                }
                _ => {
                    let nums: Vec<f32> = lower
                        .split_whitespace()
                        .filter_map(|t| t.parse::<f32>().ok())
                        .collect();
                    if let Some(&g) = nums.first()
                        && g >= 0.0
                    {
                        style.flex_grow = g;
                        style.flex_shrink = nums.get(1).copied().unwrap_or(1.0).max(0.0);
                    }
                }
            }
        }
        "gap" => {
            if let Some([row_g, col_g]) = parse_box_shorthand_2(trimmed) {
                style.row_gap_pt = row_g.to_pt(fs, root_fs, None);
                style.column_gap_pt = col_g.to_pt(fs, root_fs, None);
            }
        }
        "row-gap" => {
            style.row_gap_pt =
                parse_length_percentage(trimmed).and_then(|l| l.to_pt(fs, root_fs, None));
        }
        "grid-template-columns" => {
            let lower = trimmed.to_ascii_lowercase();
            style.grid_template_columns = (lower != "none").then(|| trimmed.to_owned());
        }
        "align-items" => {
            style.align_items = match trimmed.to_ascii_lowercase().as_str() {
                "start" | "flex-start" => AlignItemsStyle::Start,
                "end" | "flex-end" => AlignItemsStyle::End,
                "center" => AlignItemsStyle::Center,
                _ => AlignItemsStyle::Stretch,
            };
        }
        "justify-content" => {
            style.justify_content = match trimmed.to_ascii_lowercase().as_str() {
                "end" | "flex-end" => JustifyContentStyle::End,
                "center" => JustifyContentStyle::Center,
                "space-between" => JustifyContentStyle::SpaceBetween,
                "space-around" => JustifyContentStyle::SpaceAround,
                "space-evenly" => JustifyContentStyle::SpaceEvenly,
                _ => JustifyContentStyle::Start,
            };
        }
        // Screen-only and currently unmodeled properties are safely ignored per spec.
        _ => {}
    }
}

pub(super) fn extract_color_token(raw: &str) -> Option<String> {
    for tok in raw.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        if lower.starts_with('#')
            || lower.starts_with("rgb(")
            || lower.starts_with("rgba(")
            || matches!(
                lower.as_str(),
                "black" | "white" | "red" | "gray" | "grey" | "blue" | "green"
            )
        {
            return Some(tok.to_owned());
        }
    }
    None
}

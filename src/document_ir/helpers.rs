// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, ops::Range};

use pulldown_cmark::{Alignment, Event, Tag};

use crate::{FenceTableAlign, Metadata, inline::SpannedEvent, ir::NormalizedSource};

use super::{
    builder::OpenLayout,
    types::{ByteRange, DocumentBlock, DocumentInline},
};

pub(super) fn compute_expanded_vars(
    host_vars: &BTreeMap<String, serde_json::Value>,
    metadata: Option<&Metadata>,
) -> BTreeMap<String, serde_json::Value> {
    let fm_vars = metadata
        .and_then(|m| m.values.get("vars"))
        .filter(|v| v.is_object());
    match crate::publication::merge_vars(host_vars, fm_vars) {
        Some(serde_json::Value::Object(map)) => map.into_iter().collect(),
        _ => BTreeMap::new(),
    }
}

pub(super) fn to_byte_range(
    normalized: &NormalizedSource<'_, '_>,
    range: &Range<usize>,
) -> ByteRange {
    let (start, end) = normalized.original_range(range);
    ByteRange { start, end }
}

pub(super) fn map_alignment(align: Alignment) -> Option<FenceTableAlign> {
    match align {
        Alignment::Left => Some(FenceTableAlign::Left),
        Alignment::Center => Some(FenceTableAlign::Center),
        Alignment::Right => Some(FenceTableAlign::Right),
        Alignment::None => None,
    }
}

pub(super) fn finalize_layout(
    open: OpenLayout,
    normalized: &NormalizedSource<'_, '_>,
    end: usize,
    callout_defs: Option<&serde_json::Value>,
) -> DocumentBlock {
    match open {
        OpenLayout::Container {
            kind,
            title,
            attrs,
            start,
            blocks,
        } if kind == "callout" => {
            let (ckind, tone, resolved_title, fold) =
                crate::render::resolve_callout_meta(&attrs, title.as_deref(), callout_defs);
            DocumentBlock::Callout {
                kind: ckind,
                tone,
                title: (!resolved_title.trim().is_empty()).then_some(resolved_title),
                fold,
                blocks,
                span: to_byte_range(normalized, &(start..end)),
            }
        }
        OpenLayout::Container {
            kind,
            title,
            attrs,
            start,
            blocks,
        } => DocumentBlock::Container {
            kind,
            title,
            attrs,
            blocks,
            span: to_byte_range(normalized, &(start..end)),
        },
        OpenLayout::DefinitionList { start, items, .. } => DocumentBlock::DefinitionList {
            items,
            span: to_byte_range(normalized, &(start..end)),
        },
        OpenLayout::DefinitionEntry { start, blocks, .. } => DocumentBlock::Container {
            kind: "dd".to_owned(),
            title: None,
            attrs: BTreeMap::new(),
            blocks,
            span: to_byte_range(normalized, &(start..end)),
        },
    }
}

pub(super) fn parse_critic_inlines(critic_html: &str, fallback_label: &str) -> Vec<DocumentInline> {
    let mut out = Vec::new();
    let mut rest = critic_html;
    while !rest.is_empty() {
        let next_del = rest.strip_prefix("<del class=\"critic\"");
        let next_ins = rest.strip_prefix("<ins class=\"critic\"");
        let next_comment = rest.strip_prefix("<span class=\"critic-comment\"");
        let next_mark = rest.strip_prefix("<mark>");

        if let Some(after_prefix) = next_del
            && let Some((inner, tail)) = take_tag_inner(after_prefix, "</del>")
        {
            out.push(DocumentInline::CriticDel {
                children: vec![DocumentInline::Text {
                    text: unescape_html_basic(inner),
                }],
            });
            rest = tail;
            continue;
        }
        if let Some(after_prefix) = next_ins
            && let Some((inner, tail)) = take_tag_inner(after_prefix, "</ins>")
        {
            out.push(DocumentInline::CriticIns {
                children: vec![DocumentInline::Text {
                    text: unescape_html_basic(inner),
                }],
            });
            rest = tail;
            continue;
        }
        if let Some(after_prefix) = next_comment
            && let Some((inner, tail)) = take_tag_inner(after_prefix, "</span>")
        {
            out.push(DocumentInline::CriticComment {
                text: unescape_html_basic(inner),
            });
            rest = tail;
            continue;
        }
        if let Some(after_open) = next_mark
            && let Some((inner, tail)) = after_open.split_once("</mark>")
        {
            out.push(DocumentInline::CriticHighlight {
                children: vec![DocumentInline::Text {
                    text: unescape_html_basic(inner),
                }],
            });
            rest = tail;
            continue;
        }
        break;
    }
    if out.is_empty() {
        out.push(DocumentInline::Text {
            text: fallback_label.to_owned(),
        });
    }
    out
}

fn take_tag_inner<'a>(after_tag_prefix: &'a str, close_tag: &str) -> Option<(&'a str, &'a str)> {
    let (_, body) = after_tag_prefix.split_once('>')?;
    body.split_once(close_tag)
}

pub(super) fn unescape_html_basic(raw: &str) -> String {
    raw.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

pub(super) fn find_matching_end(
    events: &[SpannedEvent<'_>],
    start: usize,
    is_end: impl Fn(&Event<'_>) -> bool,
) -> usize {
    let mut depth = 1usize;
    let is_start = match start.checked_sub(1).map(|i| &events[i].0) {
        Some(Event::Start(Tag::List(_))) => |e: &Event<'_>| matches!(e, Event::Start(Tag::List(_))),
        Some(Event::Start(Tag::Item)) => |e: &Event<'_>| matches!(e, Event::Start(Tag::Item)),
        Some(Event::Start(Tag::BlockQuote(_))) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::BlockQuote(_)))
        }
        Some(Event::Start(Tag::Strong)) => |e: &Event<'_>| matches!(e, Event::Start(Tag::Strong)),
        Some(Event::Start(Tag::Emphasis)) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::Emphasis))
        }
        Some(Event::Start(Tag::Strikethrough)) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::Strikethrough))
        }
        Some(Event::Start(Tag::Link { .. })) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::Link { .. }))
        }
        Some(Event::Start(Tag::Image { .. })) => {
            |e: &Event<'_>| matches!(e, Event::Start(Tag::Image { .. }))
        }
        _ => |_: &Event<'_>| false,
    };
    for (idx, (ev, _)) in events.iter().enumerate().skip(start) {
        if is_start(ev) {
            depth += 1;
        } else if is_end(ev) {
            depth -= 1;
            if depth == 0 {
                return idx;
            }
        }
    }
    events.len().saturating_sub(1)
}

pub(super) fn block_span(block: &DocumentBlock) -> ByteRange {
    match block {
        DocumentBlock::Heading { span, .. }
        | DocumentBlock::Paragraph { span, .. }
        | DocumentBlock::Table { span, .. }
        | DocumentBlock::List { span, .. }
        | DocumentBlock::BlockQuote { span, .. }
        | DocumentBlock::Callout { span, .. }
        | DocumentBlock::Container { span, .. }
        | DocumentBlock::CodeFence { span, .. }
        | DocumentBlock::MathBlock { span, .. }
        | DocumentBlock::Figure { span, .. }
        | DocumentBlock::DefinitionList { span, .. }
        | DocumentBlock::ThematicBreak { span }
        | DocumentBlock::Toc { span }
        | DocumentBlock::Bibliography { span }
        | DocumentBlock::AutoList { span, .. }
        | DocumentBlock::RawHtml { span, .. } => *span,
    }
}

pub(super) fn inlines_plain_text(inlines: &[DocumentInline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            DocumentInline::Text { text }
            | DocumentInline::Code { text }
            | DocumentInline::JapaneseStyle { text, .. }
            | DocumentInline::CriticComment { text }
            | DocumentInline::IndexTerm { text, .. }
            | DocumentInline::Sidenote { text } => out.push_str(text),
            DocumentInline::Math { tex, .. } => out.push_str(tex),
            DocumentInline::Ruby { base, .. } => out.push_str(base),
            DocumentInline::CrossRef { label, raw, .. } => {
                out.push_str(label.as_deref().unwrap_or(raw));
            }
            DocumentInline::Citation { formatted, raw, .. } => {
                out.push_str(formatted.as_deref().unwrap_or(raw));
            }
            DocumentInline::TermRef { display, .. }
            | DocumentInline::EntityRef { display, .. }
            | DocumentInline::WikiLink { display, .. } => out.push_str(display),
            DocumentInline::Image { alt, .. } => out.push_str(alt),
            DocumentInline::FootnoteRef { label, .. } => out.push_str(label),
            DocumentInline::Strong { children }
            | DocumentInline::Emphasis { children }
            | DocumentInline::Strikethrough { children }
            | DocumentInline::Underline { children }
            | DocumentInline::Highlight { children }
            | DocumentInline::Superscript { children }
            | DocumentInline::Subscript { children }
            | DocumentInline::Link { children, .. }
            | DocumentInline::CriticIns { children }
            | DocumentInline::CriticDel { children }
            | DocumentInline::CriticHighlight { children } => {
                out.push_str(&inlines_plain_text(children));
            }
            DocumentInline::SoftBreak | DocumentInline::HardBreak => out.push('\n'),
            DocumentInline::RawHtml { .. } => {}
        }
    }
    out
}

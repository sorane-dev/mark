// SPDX-License-Identifier: MIT OR Apache-2.0

//! Marp-compatible slide deck intermediate representation (`SlideDeckIr`).
//!
//! Splits Markdown decks on `---` outside code fences, colon containers, and HTML comments;
//! tracks sticky global and `_`-prefixed local Marp directives; extracts `![bg ...](url)`
//! backgrounds and speaker notes (`<!-- ... -->` and `:::notes`); parses each slide's body
//! through [`parse_document`] / [`parse_document_with_extensions`]; and normalizes visual
//! presentation blocks (`cards`, `columns`, `steps`, `kpi`, `roadmap`, `timeline`, `compare`,
//! `sheet`) so host PPTX/OOXML renderers can focus purely on layout geometry and AutoShapes.

use std::collections::BTreeMap;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::{
    ByteRange, DocumentBlock, Metadata, MetadataError, RenderExtensions, RenderOptions, SheetSpec,
    metadata::parse_json_or_yaml_value, parse_document, parse_document_with_extensions,
    parse_sheet_fence,
};

/// Resolved Marp directives for a deck or individual slide.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SlideDirectives {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paginate: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background_position: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, String>,
}

/// Background image directive parsed from Marp `![bg ...](url)` syntax.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlideBackgroundImage {
    pub src: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub split_percent: Option<u8>,
    pub vertical: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit: Option<String>,
}

/// High-level inferred slide layout category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideLayoutKind {
    Title,
    Section,
    Content,
    TwoColumn,
    Cards,
    Kpi,
    Roadmap,
    Timeline,
    Compare,
    Sheet,
    Blank,
}

/// Card entry extracted from a `:::cards` slide block.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlideCardItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub blocks: Vec<DocumentBlock>,
}

/// KPI metric entry extracted from a `kpi` / `metrics` fence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SlideKpiItem {
    pub label: String,
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Timeline or roadmap entry extracted from a `timeline` / `roadmap` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SlideTimelineItem {
    pub label: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

/// Structured visual slide block normalized for PPTX / AutoShape renderers.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SlideVisualBlock {
    Cards {
        #[serde(skip_serializing_if = "Option::is_none")]
        columns: Option<usize>,
        items: Vec<SlideCardItem>,
    },
    Columns {
        count: usize,
        columns: Vec<Vec<DocumentBlock>>,
    },
    Steps {
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        blocks: Vec<DocumentBlock>,
    },
    Kpi {
        items: Vec<SlideKpiItem>,
    },
    Roadmap {
        items: Vec<SlideTimelineItem>,
    },
    Timeline {
        items: Vec<SlideTimelineItem>,
    },
    Compare {
        left_title: String,
        left_items: Vec<String>,
        right_title: String,
        right_items: Vec<String>,
    },
    Sheet(Box<SheetSpec>),
}

/// Single parsed slide within a [`SlideDeckIr`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlideIr {
    pub index: usize,
    pub layout: SlideLayoutKind,
    pub directives: SlideDirectives,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub backgrounds: Vec<SlideBackgroundImage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub speaker_notes: Vec<String>,
    pub blocks: Vec<DocumentBlock>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub visual_blocks: Vec<SlideVisualBlock>,
    pub span: ByteRange,
}

/// Full parsed Marp-compatible presentation deck intermediate representation.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SlideDeckIr {
    pub marp: bool,
    pub metadata: Option<Metadata>,
    pub global_directives: SlideDirectives,
    pub slides: Vec<SlideIr>,
}

/// Parse a Marp-compatible Markdown deck into a structured [`SlideDeckIr`].
pub fn parse_slide_deck(
    source: &str,
    options: &RenderOptions,
) -> Result<SlideDeckIr, MetadataError> {
    parse_slide_deck_inner(source, options, None)
}

/// Parse a Marp-compatible Markdown deck with host [`RenderExtensions`].
pub fn parse_slide_deck_with_extensions(
    source: &str,
    options: &RenderOptions,
    extensions: &mut RenderExtensions<'_>,
) -> Result<SlideDeckIr, MetadataError> {
    parse_slide_deck_inner(source, options, Some(extensions))
}

fn parse_slide_deck_inner(
    source: &str,
    options: &RenderOptions,
    mut extensions: Option<&mut RenderExtensions<'_>>,
) -> Result<SlideDeckIr, MetadataError> {
    let (metadata, fm_end) = crate::metadata::front_matter(source)?;
    let marp = metadata
        .as_ref()
        .and_then(|m| m.values.get("marp"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut global_directives = SlideDirectives::default();
    if let Some(ref meta) = metadata {
        apply_metadata_directives(meta, &mut global_directives);
    }

    let body = &source[fm_end..];
    let slices = split_slides(body, fm_end);

    let mut sticky = global_directives.clone();
    let mut slides = Vec::with_capacity(slices.len());

    // Build shared options carrying front matter vars so {{var}} expansion works inside every slide.
    let mut slide_options = options.clone();
    if let Some(Value::Object(fm_vars)) = metadata.as_ref().and_then(|m| m.values.get("vars")) {
        for (k, v) in fm_vars {
            slide_options
                .vars
                .entry(k.clone())
                .or_insert_with(|| v.clone());
        }
    }

    for (idx, (raw_slide, byte_start, byte_end)) in slices.into_iter().enumerate() {
        let mut local = SlideDirectives::default();
        let mut speaker_notes = Vec::new();
        let mut backgrounds = Vec::new();

        let without_notes = extract_notes_directives(&raw_slide, &mut speaker_notes);
        let without_comments =
            extract_html_comments(&without_notes, &mut sticky, &mut local, &mut speaker_notes);
        let cleaned_body = extract_background_images(&without_comments, &mut backgrounds);

        let effective = merge_directives(&sticky, &local);
        let doc_ir = match extensions.as_deref_mut() {
            Some(ext) => parse_document_with_extensions(&cleaned_body, &slide_options, ext)?,
            None => parse_document(&cleaned_body, &slide_options)?,
        };
        let mut blocks = doc_ir.blocks;
        shift_block_spans(&mut blocks, byte_start);

        let title = blocks.iter().find_map(|b| match b {
            DocumentBlock::Heading { text, .. } => Some(text.clone()),
            _ => None,
        });
        let visual_blocks = extract_visual_blocks(&blocks);
        let layout = infer_layout(
            &effective,
            &backgrounds,
            &blocks,
            &visual_blocks,
            cleaned_body.trim().is_empty(),
        );

        slides.push(SlideIr {
            index: idx,
            layout,
            directives: effective,
            title,
            backgrounds,
            speaker_notes,
            blocks,
            visual_blocks,
            span: ByteRange {
                start: byte_start,
                end: byte_end,
            },
        });
    }

    Ok(SlideDeckIr {
        marp,
        metadata,
        global_directives,
        slides,
    })
}

fn apply_metadata_directives(meta: &Metadata, target: &mut SlideDirectives) {
    for (k, v) in &meta.values {
        let val_str = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            _ => continue,
        };
        set_directive(target, k, &val_str);
    }
}

fn set_directive(target: &mut SlideDirectives, key: &str, value: &str) {
    let val = value.trim();
    match key {
        "theme" => target.theme = Some(val.to_owned()),
        "size" => target.size = Some(val.to_owned()),
        "paginate" => {
            target.paginate = match val.to_ascii_lowercase().as_str() {
                "true" | "yes" | "1" => Some(true),
                "false" | "no" | "0" => Some(false),
                _ => target.paginate,
            };
        }
        "header" => target.header = Some(val.to_owned()),
        "footer" => target.footer = Some(val.to_owned()),
        "class" => target.class = Some(val.to_owned()),
        "color" => target.color = Some(val.to_owned()),
        "backgroundColor" | "background_color" => target.background_color = Some(val.to_owned()),
        "backgroundImage" | "background_image" => target.background_image = Some(val.to_owned()),
        "backgroundSize" | "background_size" => target.background_size = Some(val.to_owned()),
        "backgroundPosition" | "background_position" => {
            target.background_position = Some(val.to_owned());
        }
        _ => {
            target.extra.insert(key.to_owned(), val.to_owned());
        }
    }
}

fn merge_directives(sticky: &SlideDirectives, local: &SlideDirectives) -> SlideDirectives {
    let mut extra = sticky.extra.clone();
    extra.extend(local.extra.clone());
    SlideDirectives {
        theme: local.theme.clone().or_else(|| sticky.theme.clone()),
        size: local.size.clone().or_else(|| sticky.size.clone()),
        paginate: local.paginate.or(sticky.paginate),
        header: local.header.clone().or_else(|| sticky.header.clone()),
        footer: local.footer.clone().or_else(|| sticky.footer.clone()),
        class: local.class.clone().or_else(|| sticky.class.clone()),
        color: local.color.clone().or_else(|| sticky.color.clone()),
        background_color: local
            .background_color
            .clone()
            .or_else(|| sticky.background_color.clone()),
        background_image: local
            .background_image
            .clone()
            .or_else(|| sticky.background_image.clone()),
        background_size: local
            .background_size
            .clone()
            .or_else(|| sticky.background_size.clone()),
        background_position: local
            .background_position
            .clone()
            .or_else(|| sticky.background_position.clone()),
        extra,
    }
}

fn split_slides(body: &str, base_offset: usize) -> Vec<(String, usize, usize)> {
    let mut slides = Vec::new();
    let mut current_start = 0usize;
    let mut cursor = 0usize;
    let mut fence: Option<(char, usize)> = None;
    let mut colon_depth = 0usize;
    let mut in_comment = false;

    for line in body.split_inclusive('\n') {
        let line_start = cursor;
        cursor += line.len();
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let lead = trimmed.trim_start_matches(' ');

        if in_comment {
            if line.contains("-->") {
                in_comment = false;
            }
            continue;
        }
        if let Some((ch, len)) = fence {
            let count = lead.chars().take_while(|&c| c == ch).count();
            if count >= len && lead[count..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some(ch @ ('`' | '~')) = lead.chars().next() {
            let count = lead.chars().take_while(|&c| c == ch).count();
            if count >= 3 {
                fence = Some((ch, count));
                continue;
            }
        }
        if lead.starts_with(":::") {
            let after = lead.trim_start_matches(':').trim();
            if after.is_empty() {
                colon_depth = colon_depth.saturating_sub(1);
            } else {
                colon_depth += 1;
            }
            continue;
        }
        if line.contains("<!--") && !line.contains("-->") {
            in_comment = true;
            continue;
        }

        if colon_depth == 0 && trimmed.trim() == "---" {
            let slice = &body[current_start..line_start];
            slides.push((
                slice.to_owned(),
                base_offset + current_start,
                base_offset + line_start,
            ));
            current_start = cursor;
        }
    }

    let tail = &body[current_start..];
    if !tail.trim().is_empty() || slides.is_empty() {
        slides.push((
            tail.to_owned(),
            base_offset + current_start,
            base_offset + body.len(),
        ));
    }
    slides
}

fn extract_notes_directives(raw: &str, notes: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_notes = false;
    let mut current = String::new();
    let mut fence: Option<(char, usize)> = None;

    for line in raw.split_inclusive('\n') {
        let stripped = line.trim_end_matches(['\r', '\n']);
        let lead = stripped.trim_start_matches(' ');
        if let Some((ch, len)) = fence {
            let count = lead.chars().take_while(|&c| c == ch).count();
            if count >= len && lead[count..].trim().is_empty() {
                fence = None;
            }
            if in_notes {
                current.push_str(line);
            } else {
                out.push_str(line);
            }
            continue;
        }
        if let Some(ch @ ('`' | '~')) = lead.chars().next() {
            let count = lead.chars().take_while(|&c| c == ch).count();
            if count >= 3 {
                fence = Some((ch, count));
            }
            if in_notes {
                current.push_str(line);
            } else {
                out.push_str(line);
            }
            continue;
        }
        if !in_notes && lead.starts_with(":::") {
            let rest = lead.trim_start_matches(':').trim().to_ascii_lowercase();
            if matches!(rest.as_str(), "notes" | "speaker-notes") {
                in_notes = true;
                current.clear();
                continue;
            }
        } else if in_notes
            && lead.trim_start_matches(':').trim().is_empty()
            && lead.starts_with(":::")
        {
            in_notes = false;
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                notes.push(trimmed.to_owned());
            }
            current.clear();
            continue;
        }
        if in_notes {
            current.push_str(line);
        } else {
            out.push_str(line);
        }
    }
    if in_notes && !current.trim().is_empty() {
        notes.push(current.trim().to_owned());
    }
    out
}

fn extract_html_comments(
    raw: &str,
    sticky: &mut SlideDirectives,
    local: &mut SlideDirectives,
    notes: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut fence: Option<(char, usize)> = None;
    let mut i = 0usize;
    let bytes = raw.as_bytes();

    while i < bytes.len() {
        // Track code fences at line start so HTML comments inside code examples are preserved.
        if i == 0 || bytes[i - 1] == b'\n' {
            let line_end = raw[i..].find('\n').map_or(raw.len(), |p| i + p + 1);
            let line = &raw[i..line_end];
            let lead = line.trim_end_matches(['\r', '\n']).trim_start_matches(' ');
            if let Some((ch, len)) = fence {
                let count = lead.chars().take_while(|&c| c == ch).count();
                if count >= len && lead[count..].trim().is_empty() {
                    fence = None;
                }
                out.push_str(line);
                i = line_end;
                continue;
            }
            if let Some(ch @ ('`' | '~')) = lead.chars().next() {
                let count = lead.chars().take_while(|&c| c == ch).count();
                if count >= 3 {
                    fence = Some((ch, count));
                    out.push_str(line);
                    i = line_end;
                    continue;
                }
            }
        }
        if fence.is_none()
            && raw[i..].starts_with("<!--")
            && let Some(end_rel) = raw[i + 4..].find("-->")
        {
            let inner = raw[i + 4..i + 4 + end_rel].trim();
            let full = &raw[i..i + 4 + end_rel + 3];
            if is_reserved_table_comment(inner) {
                out.push_str(full);
            } else if inner == "scoped" {
                // Ignore Marp scoped-style marker
            } else if !try_parse_marp_directives(inner, sticky, local) && !inner.is_empty() {
                notes.push(inner.to_owned());
            }
            i += 4 + end_rel + 3;
            continue;
        }
        let ch = raw[i..].chars().next().expect("valid utf8");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_reserved_table_comment(inner: &str) -> bool {
    inner.starts_with("colspan:")
        || inner == "vmerge:start"
        || inner == "vmerge:continue"
        || inner.starts_with("nested-table:")
}

fn try_parse_marp_directives(
    inner: &str,
    sticky: &mut SlideDirectives,
    local: &mut SlideDirectives,
) -> bool {
    let mut pairs = Vec::new();
    for line in inner.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((key, val)) = trimmed.split_once(':') else {
            return false;
        };
        let key = key.trim();
        if !is_known_marp_directive(key.trim_start_matches('_')) {
            return false;
        }
        pairs.push((key, val.trim()));
    }
    if pairs.is_empty() {
        return false;
    }
    for (key, val) in pairs {
        if let Some(stripped) = key.strip_prefix('_') {
            set_directive(local, stripped, val);
        } else {
            set_directive(sticky, key, val);
        }
    }
    true
}

fn is_known_marp_directive(name: &str) -> bool {
    matches!(
        name,
        "marp"
            | "theme"
            | "size"
            | "paginate"
            | "header"
            | "footer"
            | "class"
            | "color"
            | "backgroundColor"
            | "background_color"
            | "backgroundImage"
            | "background_image"
            | "backgroundSize"
            | "background_size"
            | "backgroundPosition"
            | "background_position"
            | "style"
    )
}

fn extract_background_images(raw: &str, out: &mut Vec<SlideBackgroundImage>) -> String {
    let re = Regex::new(r"!\[bg(?:\s+([^\]]*))?\]\(([^)\s]+)\)").expect("valid bg regex");
    let mut cleaned = String::with_capacity(raw.len());
    let mut cursor = 0usize;
    for caps in re.captures_iter(raw) {
        let whole = caps.get(0).expect("match");
        cleaned.push_str(&raw[cursor..whole.start()]);
        let opts = caps.get(1).map_or("", |m| m.as_str());
        let src = caps[2].trim().to_owned();
        let mut placement = None;
        let mut split_percent = None;
        let mut vertical = false;
        let mut opacity = None;
        let mut fit = None;

        for tok in opts.split_whitespace() {
            if let Some(rest) = tok.strip_prefix("left:") {
                placement = Some("left".to_owned());
                split_percent = rest.trim_end_matches('%').parse::<u8>().ok();
            } else if let Some(rest) = tok.strip_prefix("right:") {
                placement = Some("right".to_owned());
                split_percent = rest.trim_end_matches('%').parse::<u8>().ok();
            } else if let Some(rest) = tok.strip_prefix("opacity:") {
                opacity = rest.parse::<f32>().ok();
            } else if tok == "left" || tok == "right" {
                placement = Some(tok.to_owned());
            } else if tok == "vertical" {
                vertical = true;
            } else if matches!(tok, "fit" | "contain" | "cover" | "auto") {
                fit = Some(tok.to_owned());
            } else if let Some(pct) = tok.strip_suffix('%') {
                split_percent = pct.parse::<u8>().ok();
            }
        }
        out.push(SlideBackgroundImage {
            src,
            placement,
            split_percent,
            vertical,
            opacity,
            fit,
        });
        cursor = whole.end();
    }
    cleaned.push_str(&raw[cursor..]);
    cleaned
}

fn shift_block_spans(blocks: &mut [DocumentBlock], offset: usize) {
    let shift = |s: &mut ByteRange| {
        s.start = s.start.saturating_add(offset);
        s.end = s.end.saturating_add(offset);
    };
    for block in blocks {
        match block {
            DocumentBlock::Heading { span, .. }
            | DocumentBlock::Paragraph { span, .. }
            | DocumentBlock::MathBlock { span, .. }
            | DocumentBlock::Figure { span, .. }
            | DocumentBlock::CodeFence { span, .. }
            | DocumentBlock::ThematicBreak { span }
            | DocumentBlock::Toc { span }
            | DocumentBlock::Bibliography { span }
            | DocumentBlock::RawHtml { span, .. } => shift(span),
            DocumentBlock::Table {
                headers,
                rows,
                span,
                ..
            } => {
                shift(span);
                for row in headers.iter_mut().chain(rows.iter_mut()) {
                    shift(&mut row.span);
                }
            }
            DocumentBlock::List { items, span, .. } => {
                shift(span);
                for item in items {
                    shift(&mut item.span);
                    shift_block_spans(&mut item.blocks, offset);
                }
            }
            DocumentBlock::BlockQuote { blocks, span }
            | DocumentBlock::Callout { blocks, span, .. }
            | DocumentBlock::Container { blocks, span, .. } => {
                shift(span);
                shift_block_spans(blocks, offset);
            }
            DocumentBlock::DefinitionList { items, span } => {
                shift(span);
                for item in items {
                    shift(&mut item.span);
                    for def in &mut item.definitions {
                        shift_block_spans(def, offset);
                    }
                }
            }
        }
    }
}

fn extract_visual_blocks(blocks: &[DocumentBlock]) -> Vec<SlideVisualBlock> {
    let mut visuals = Vec::new();
    for block in blocks {
        match block {
            DocumentBlock::Container {
                kind,
                title,
                attrs,
                blocks: inner,
                ..
            } => match kind.as_str() {
                "cards" => {
                    let columns = attrs.get("columns").and_then(|c| c.parse::<usize>().ok());
                    let items = inner
                        .iter()
                        .filter_map(|child| {
                            if let DocumentBlock::Container {
                                kind: ck,
                                title: ct,
                                blocks: cb,
                                ..
                            } = child
                                && ck == "card"
                            {
                                Some(SlideCardItem {
                                    title: ct.clone(),
                                    blocks: cb.clone(),
                                })
                            } else {
                                None
                            }
                        })
                        .collect();
                    visuals.push(SlideVisualBlock::Cards { columns, items });
                }
                "columns" => {
                    let columns: Vec<Vec<DocumentBlock>> = inner
                        .iter()
                        .filter_map(|child| {
                            if let DocumentBlock::Container {
                                kind: ck,
                                blocks: cb,
                                ..
                            } = child
                                && ck == "column"
                            {
                                Some(cb.clone())
                            } else {
                                None
                            }
                        })
                        .collect();
                    let count = attrs
                        .get("columns")
                        .and_then(|c| c.parse::<usize>().ok())
                        .unwrap_or(columns.len());
                    visuals.push(SlideVisualBlock::Columns { count, columns });
                }
                "steps" => {
                    visuals.push(SlideVisualBlock::Steps {
                        title: title.clone(),
                        blocks: inner.clone(),
                    });
                }
                "timeline" => {
                    let items = inner
                        .iter()
                        .filter_map(|b| match b {
                            DocumentBlock::Paragraph { text, .. } => Some(SlideTimelineItem {
                                label: String::new(),
                                title: text.clone(),
                                detail: None,
                                status: None,
                            }),
                            _ => None,
                        })
                        .collect();
                    visuals.push(SlideVisualBlock::Timeline { items });
                }
                _ => {}
            },
            DocumentBlock::CodeFence {
                language, source, ..
            } => {
                let lang = language.to_ascii_lowercase();
                match lang.as_str() {
                    "kpi" | "metrics" => {
                        if let Some(items) = parse_kpi_items(source) {
                            visuals.push(SlideVisualBlock::Kpi { items });
                        }
                    }
                    "roadmap" | "gantt" => {
                        if let Some(items) = parse_timeline_items(source) {
                            visuals.push(SlideVisualBlock::Roadmap { items });
                        }
                    }
                    "timeline" => {
                        if let Some(items) = parse_timeline_items(source) {
                            visuals.push(SlideVisualBlock::Timeline { items });
                        }
                    }
                    "compare" => {
                        if let Some(block) = parse_compare_block(source) {
                            visuals.push(block);
                        }
                    }
                    "sheet" => {
                        if let Ok(sheet) = parse_sheet_fence(source) {
                            visuals.push(SlideVisualBlock::Sheet(Box::new(sheet)));
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    visuals
}

fn parse_kpi_items(raw: &str) -> Option<Vec<SlideKpiItem>> {
    let (val, _) = parse_json_or_yaml_value(raw, true).ok()?;
    let arr = match val {
        Value::Array(a) => a,
        Value::Object(m) => m
            .get("items")
            .or_else(|| m.get("kpis"))
            .or_else(|| m.get("metrics"))
            .and_then(Value::as_array)?
            .clone(),
        _ => return None,
    };
    let items: Vec<SlideKpiItem> = arr
        .into_iter()
        .filter_map(|v| {
            let obj = v.as_object()?;
            let str_of = |keys: &[&str]| {
                keys.iter().find_map(|k| {
                    obj.get(*k).and_then(|x| match x {
                        Value::String(s) => Some(s.trim().to_owned()),
                        Value::Number(n) => Some(n.to_string()),
                        _ => None,
                    })
                })
            };
            Some(SlideKpiItem {
                label: str_of(&["label", "name", "title"])?,
                value: str_of(&["value", "metric"])?,
                delta: str_of(&["delta", "change"]),
                note: str_of(&["note", "description"]),
            })
        })
        .collect();
    (!items.is_empty()).then_some(items)
}

fn parse_timeline_items(raw: &str) -> Option<Vec<SlideTimelineItem>> {
    let (val, _) = parse_json_or_yaml_value(raw, true).ok()?;
    let arr = match val {
        Value::Array(a) => a,
        Value::Object(m) => m
            .get("items")
            .or_else(|| m.get("milestones"))
            .or_else(|| m.get("phases"))
            .or_else(|| m.get("events"))
            .and_then(Value::as_array)?
            .clone(),
        _ => return None,
    };
    let items: Vec<SlideTimelineItem> = arr
        .into_iter()
        .filter_map(|v| {
            let obj = v.as_object()?;
            let str_of = |keys: &[&str]| {
                keys.iter().find_map(|k| {
                    obj.get(*k)
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_owned())
                })
            };
            let title = str_of(&["title", "name", "event", "summary"])?;
            let label = str_of(&["date", "when", "phase", "quarter", "time"]).unwrap_or_default();
            Some(SlideTimelineItem {
                label,
                title,
                detail: str_of(&["detail", "description", "note"]),
                status: str_of(&["status", "state"]),
            })
        })
        .collect();
    (!items.is_empty()).then_some(items)
}

fn parse_compare_block(raw: &str) -> Option<SlideVisualBlock> {
    let (val, _) = parse_json_or_yaml_value(raw, false).ok()?;
    let obj = val.as_object()?;
    let extract_side = |key: &str, fallback: &str| -> (String, Vec<String>) {
        let Some(side) = obj.get(key).and_then(Value::as_object) else {
            return (fallback.to_owned(), Vec::new());
        };
        let title = side
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(fallback)
            .to_owned();
        let items = side
            .get("items")
            .or_else(|| side.get("points"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        (title, items)
    };
    let (left_title, left_items) = extract_side("left", "Before");
    let (right_title, right_items) = extract_side("right", "After");
    Some(SlideVisualBlock::Compare {
        left_title,
        left_items,
        right_title,
        right_items,
    })
}

fn infer_layout(
    directives: &SlideDirectives,
    backgrounds: &[SlideBackgroundImage],
    blocks: &[DocumentBlock],
    visuals: &[SlideVisualBlock],
    body_empty: bool,
) -> SlideLayoutKind {
    if let Some(ref cls) = directives.class {
        let tokens: Vec<String> = cls
            .split_whitespace()
            .map(|s| s.to_ascii_lowercase())
            .collect();
        if tokens
            .iter()
            .any(|t| matches!(t.as_str(), "lead" | "title" | "cover"))
        {
            return SlideLayoutKind::Title;
        }
        if tokens
            .iter()
            .any(|t| matches!(t.as_str(), "section" | "divider"))
        {
            return SlideLayoutKind::Section;
        }
    }
    if let Some(first_visual) = visuals.first() {
        return match first_visual {
            SlideVisualBlock::Cards { .. } => SlideLayoutKind::Cards,
            SlideVisualBlock::Columns { count, .. } if *count == 2 => SlideLayoutKind::TwoColumn,
            SlideVisualBlock::Kpi { .. } => SlideLayoutKind::Kpi,
            SlideVisualBlock::Roadmap { .. } => SlideLayoutKind::Roadmap,
            SlideVisualBlock::Timeline { .. } => SlideLayoutKind::Timeline,
            SlideVisualBlock::Compare { .. } => SlideLayoutKind::Compare,
            SlideVisualBlock::Sheet(_) => SlideLayoutKind::Sheet,
            _ => SlideLayoutKind::Content,
        };
    }
    if backgrounds
        .iter()
        .any(|b| matches!(b.placement.as_deref(), Some("left" | "right")))
    {
        return SlideLayoutKind::TwoColumn;
    }
    if body_empty && blocks.is_empty() {
        SlideLayoutKind::Blank
    } else {
        SlideLayoutKind::Content
    }
}

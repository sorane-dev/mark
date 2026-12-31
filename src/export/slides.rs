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
    /// Heading levels (`1..=6`) that automatically begin a new slide (`headingDivider`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub heading_divider: Vec<u8>,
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
#[non_exhaustive]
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
#[non_exhaustive]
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
    /// Handout-only notes extracted from `:::handout` containers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub handout_notes: Vec<String>,
    pub blocks: Vec<DocumentBlock>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub visual_blocks: Vec<SlideVisualBlock>,
    pub span: ByteRange,
    /// Original Markdown byte range of the thematic-break separator line (`---`, `***`, `___`)
    /// immediately preceding this slide, if any, enabling lossless Markdown round-trip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<ByteRange>,
}

/// Lightweight slide body and separator byte ranges returned by [`split_slides`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SlideSpan {
    /// Byte range of the slide body within the input `body` string.
    pub span: ByteRange,
    /// Byte range of the thematic-break separator line (`---`, `***`, `___`) immediately
    /// preceding this slide, if any, enabling lossless Markdown round-trip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub separator: Option<ByteRange>,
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
    let slices = split_slides(body, &global_directives.heading_divider);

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

    for (idx, slice) in slices.into_iter().enumerate() {
        let raw = &body[slice.span.start..slice.span.end];
        let abs_start = fm_end + slice.span.start;
        let abs_end = fm_end + slice.span.end;
        let abs_separator = slice.separator.map(|sep| ByteRange {
            start: fm_end + sep.start,
            end: fm_end + sep.end,
        });

        let mut local = SlideDirectives::default();
        let mut speaker_notes = Vec::new();
        let mut handout_notes = Vec::new();
        let mut backgrounds = Vec::new();

        let without_notes = extract_notes_directives(raw, &mut speaker_notes, &mut handout_notes);
        let without_comments =
            extract_html_comments(&without_notes, &mut sticky, &mut local, &mut speaker_notes);
        let cleaned_body = extract_background_images(&without_comments, &mut backgrounds);

        let effective = merge_directives(&sticky, &local);
        let doc_ir = match extensions.as_deref_mut() {
            Some(ext) => parse_document_with_extensions(&cleaned_body, &slide_options, ext)?,
            None => parse_document(&cleaned_body, &slide_options)?,
        };
        let mut blocks = doc_ir.blocks;
        shift_block_spans(&mut blocks, abs_start);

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
            handout_notes,
            blocks,
            visual_blocks,
            span: ByteRange {
                start: abs_start,
                end: abs_end,
            },
            separator: abs_separator,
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
        if matches!(k.as_str(), "headingDivider" | "heading_divider") {
            target.heading_divider = parse_heading_divider_value(v);
            continue;
        }
        let val_str = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            _ => continue,
        };
        set_directive(target, k, &val_str);
    }
}

fn parse_heading_divider_value(value: &Value) -> Vec<u8> {
    match value {
        Value::Bool(false) => Vec::new(),
        Value::Bool(true) => vec![1],
        Value::Number(n) => n
            .as_u64()
            .map(|lvl| {
                let capped = lvl.min(6) as u8;
                if capped == 0 {
                    Vec::new()
                } else {
                    (1..=capped).collect()
                }
            })
            .unwrap_or_default(),
        Value::String(s) => parse_heading_divider_str(s),
        Value::Array(arr) => {
            let mut levels: Vec<u8> = arr
                .iter()
                .filter_map(|v| {
                    v.as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
                })
                .filter(|&n| (1..=6).contains(&n))
                .map(|n| n as u8)
                .collect();
            levels.sort_unstable();
            levels.dedup();
            levels
        }
        _ => Vec::new(),
    }
}

fn parse_heading_divider_str(raw: &str) -> Vec<u8> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("false") || trimmed == "0" {
        return Vec::new();
    }
    if trimmed.eq_ignore_ascii_case("true") {
        return vec![1];
    }
    if let Ok(n) = trimmed.parse::<u8>() {
        return if (1..=6).contains(&n) {
            (1..=n).collect()
        } else {
            Vec::new()
        };
    }
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let mut levels: Vec<u8> = inner
            .split(',')
            .filter_map(|t| t.trim().parse::<u8>().ok())
            .filter(|&n| (1..=6).contains(&n))
            .collect();
        levels.sort_unstable();
        levels.dedup();
        return levels;
    }
    Vec::new()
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
        "headingDivider" | "heading_divider" => {
            target.heading_divider = parse_heading_divider_str(val);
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
        heading_divider: if local.heading_divider.is_empty() {
            sticky.heading_divider.clone()
        } else {
            local.heading_divider.clone()
        },
        extra,
    }
}

fn leading_space_count(line: &str) -> usize {
    line.bytes().take_while(|&b| b == b' ').count()
}

fn is_thematic_break(trimmed: &str) -> bool {
    let spaces = leading_space_count(trimmed);
    if spaces > 3 {
        return false;
    }
    let rest = &trimmed[spaces..];
    let Some(marker @ ('-' | '*' | '_')) = rest.chars().next() else {
        return false;
    };
    let mut count = 0usize;
    for ch in rest.chars() {
        if ch == marker {
            count += 1;
        } else if ch != ' ' && ch != '\t' {
            return false;
        }
    }
    count >= 3
}

fn parse_setext_underline(trimmed: &str) -> Option<u8> {
    let spaces = leading_space_count(trimmed);
    if spaces > 3 {
        return None;
    }
    let rest = trimmed[spaces..].trim_end_matches([' ', '\t']);
    if rest.is_empty() {
        return None;
    }
    if rest.bytes().all(|b| b == b'=') {
        Some(1)
    } else if rest.bytes().all(|b| b == b'-') {
        Some(2)
    } else {
        None
    }
}

fn parse_atx_heading_level(trimmed: &str) -> Option<u8> {
    let spaces = leading_space_count(trimmed);
    if spaces > 3 {
        return None;
    }
    let rest = &trimmed[spaces..];
    let hashes = rest.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let after = &rest[hashes..];
    if after.is_empty() || after.starts_with([' ', '\t']) {
        Some(hashes as u8)
    } else {
        None
    }
}

fn is_setext_paragraph_candidate(trimmed: &str) -> bool {
    if trimmed.starts_with('\t') {
        return false;
    }
    let spaces = leading_space_count(trimmed);
    if spaces > 3 {
        return false;
    }
    let rest = &trimmed[spaces..];
    if rest.is_empty()
        || rest.starts_with('>')
        || rest.starts_with("<!--")
        || rest.starts_with(":::")
        || rest.starts_with("```")
        || rest.starts_with("~~~")
    {
        return false;
    }
    // Unordered list item markers
    if let Some(after) = rest
        .strip_prefix('-')
        .or_else(|| rest.strip_prefix('*'))
        .or_else(|| rest.strip_prefix('+'))
        && (after.is_empty() || after.starts_with([' ', '\t']))
    {
        return false;
    }
    // Ordered list item markers (1. or 1))
    let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if (1..=9).contains(&digits) {
        let after_digits = &rest[digits..];
        if let Some(after_delim) = after_digits
            .strip_prefix('.')
            .or_else(|| after_digits.strip_prefix(')'))
            && (after_delim.is_empty() || after_delim.starts_with([' ', '\t']))
        {
            return false;
        }
    }
    true
}

fn apply_inline_heading_divider_comment(
    comment_inner: &str,
    sticky: &mut Vec<u8>,
    local: &mut Option<Vec<u8>>,
) {
    for line in comment_inner.lines() {
        let trimmed = line.trim();
        let Some((key, val)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        if matches!(key, "headingDivider" | "heading_divider") {
            *sticky = parse_heading_divider_str(val);
        } else if matches!(key, "_headingDivider" | "_heading_divider") {
            *local = Some(parse_heading_divider_str(val));
        }
    }
}

/// Split a Markdown slide deck body (without front matter) into lightweight [`SlideSpan`] byte
/// ranges (`span`) and optional preceding separator line ranges (`separator`).
///
/// Respects fenced code blocks, `:::` colon containers, HTML comments (including inline
/// `<!-- headingDivider: N -->` / `<!-- _headingDivider: N -->` directives), Setext heading
/// underlines (`===` / `---`), thematic-break separators (`---`, `***`, `___`), and ATX/Setext
/// heading dividers without parsing YAML front matter or slide Markdown ASTs.
pub fn split_slides(body: &str, heading_divider: &[u8]) -> Vec<SlideSpan> {
    let mut slides = Vec::new();
    let mut current_start = 0usize;
    let mut pending_separator: Option<ByteRange> = None;
    let mut cursor = 0usize;
    let mut fence: Option<(char, usize)> = None;
    let mut colon_depth = 0usize;
    let mut in_comment = false;
    let mut heading_divider = heading_divider.to_vec();
    let mut local_heading_divider: Option<Vec<u8>> = None;
    let mut prev_paragraph_line_start: Option<usize> = None;
    let mut slide_has_content = false;
    let mut slide_has_content_before_prev = false;

    for line in body.split_inclusive('\n') {
        let line_start = cursor;
        cursor += line.len();
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let lead = trimmed.trim_start_matches(' ');

        if in_comment {
            if line.contains("-->") {
                in_comment = false;
            }
            prev_paragraph_line_start = None;
            continue;
        }
        if let Some((ch, len)) = fence {
            let count = lead.chars().take_while(|&c| c == ch).count();
            if count >= len && lead[count..].trim().is_empty() {
                fence = None;
            }
            prev_paragraph_line_start = None;
            slide_has_content = true;
            continue;
        }
        if let Some(ch @ ('`' | '~')) = lead.chars().next() {
            let count = lead.chars().take_while(|&c| c == ch).count();
            if count >= 3 {
                fence = Some((ch, count));
                prev_paragraph_line_start = None;
                slide_has_content = true;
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
            prev_paragraph_line_start = None;
            slide_has_content = true;
            continue;
        }
        if colon_depth > 0 {
            prev_paragraph_line_start = None;
            slide_has_content = true;
            continue;
        }
        if let Some(after_open) = lead.strip_prefix("<!--") {
            if let Some(end_pos) = after_open.find("-->") {
                let inner = &after_open[..end_pos];
                apply_inline_heading_divider_comment(
                    inner,
                    &mut heading_divider,
                    &mut local_heading_divider,
                );
            } else {
                in_comment = true;
            }
            prev_paragraph_line_start = None;
            continue;
        }
        if line.contains("<!--") && !line.contains("-->") {
            in_comment = true;
            prev_paragraph_line_start = None;
            slide_has_content = true;
            continue;
        }
        if trimmed.trim().is_empty() {
            prev_paragraph_line_start = None;
            continue;
        }

        // Check Setext heading underline (=== or ---) immediately after a paragraph line.
        if let Some(para_start) = prev_paragraph_line_start
            && let Some(level) = parse_setext_underline(trimmed)
        {
            let active = local_heading_divider.as_deref().unwrap_or(&heading_divider);
            if active.contains(&level) && slide_has_content_before_prev {
                slides.push(SlideSpan {
                    span: ByteRange {
                        start: current_start,
                        end: para_start,
                    },
                    separator: pending_separator.take(),
                });
                current_start = para_start;
                local_heading_divider = None;
            }
            prev_paragraph_line_start = None;
            slide_has_content = true;
            continue;
        }

        // Thematic break (`---`, `***`, `___`) splits slides.
        if is_thematic_break(trimmed) {
            slides.push(SlideSpan {
                span: ByteRange {
                    start: current_start,
                    end: line_start,
                },
                separator: pending_separator.take(),
            });
            pending_separator = Some(ByteRange {
                start: line_start,
                end: cursor,
            });
            current_start = cursor;
            local_heading_divider = None;
            prev_paragraph_line_start = None;
            slide_has_content = false;
            slide_has_content_before_prev = false;
            continue;
        }

        // ATX heading (`# ...`) splits slides when matched by active `headingDivider`.
        if let Some(level) = parse_atx_heading_level(trimmed) {
            let active = local_heading_divider.as_deref().unwrap_or(&heading_divider);
            if active.contains(&level) && slide_has_content {
                slides.push(SlideSpan {
                    span: ByteRange {
                        start: current_start,
                        end: line_start,
                    },
                    separator: pending_separator.take(),
                });
                current_start = line_start;
                local_heading_divider = None;
            }
            prev_paragraph_line_start = None;
            slide_has_content = true;
            continue;
        }

        slide_has_content_before_prev = slide_has_content;
        prev_paragraph_line_start = is_setext_paragraph_candidate(trimmed).then_some(line_start);
        slide_has_content = true;
    }

    let tail = &body[current_start..];
    if !tail.trim().is_empty() || slides.is_empty() {
        slides.push(SlideSpan {
            span: ByteRange {
                start: current_start,
                end: body.len(),
            },
            separator: pending_separator.take(),
        });
    }
    slides
}

fn extract_notes_directives(
    raw: &str,
    notes: &mut Vec<String>,
    handouts: &mut Vec<String>,
) -> String {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ActiveBlock {
        Notes,
        Handout,
    }

    let mut out = String::with_capacity(raw.len());
    let mut active: Option<ActiveBlock> = None;
    let mut nested_depth = 0usize;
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
            if active.is_some() {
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
            if active.is_some() {
                current.push_str(line);
            } else {
                out.push_str(line);
            }
            continue;
        }
        if lead.starts_with(":::") {
            let rest = lead.trim_start_matches(':').trim();
            let rest_lower = rest.to_ascii_lowercase();
            match active {
                None => {
                    if matches!(rest_lower.as_str(), "notes" | "speaker-notes") {
                        active = Some(ActiveBlock::Notes);
                        nested_depth = 0;
                        current.clear();
                        continue;
                    } else if rest_lower == "handout"
                        || rest_lower.starts_with("handout ")
                        || rest_lower.starts_with("handout{")
                    {
                        active = Some(ActiveBlock::Handout);
                        nested_depth = 0;
                        current.clear();
                        continue;
                    }
                }
                Some(kind) => {
                    if rest.is_empty() {
                        if nested_depth == 0 {
                            let trimmed = current.trim();
                            if !trimmed.is_empty() {
                                match kind {
                                    ActiveBlock::Notes => notes.push(trimmed.to_owned()),
                                    ActiveBlock::Handout => handouts.push(trimmed.to_owned()),
                                }
                            }
                            active = None;
                            current.clear();
                            continue;
                        }
                        nested_depth -= 1;
                    } else {
                        nested_depth += 1;
                    }
                }
            }
        }
        if active.is_some() {
            current.push_str(line);
        } else {
            out.push_str(line);
        }
    }
    if let Some(kind) = active {
        let trimmed = current.trim();
        if !trimmed.is_empty() {
            match kind {
                ActiveBlock::Notes => notes.push(trimmed.to_owned()),
                ActiveBlock::Handout => handouts.push(trimmed.to_owned()),
            }
        }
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
            | "headingDivider"
            | "heading_divider"
            | "style"
            | "layout"
            | "chart"
            | "kicker"
            | "takeaway"
            | "classification"
            | "draft"
    )
}

fn extract_background_images(raw: &str, out: &mut Vec<SlideBackgroundImage>) -> String {
    static BG_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"!\[bg(?:\s+([^\]]*))?\]\(([^)\s]+)\)").expect("valid bg regex")
    });
    let mut cleaned = String::with_capacity(raw.len());
    let mut cursor = 0usize;
    for caps in BG_RE.captures_iter(raw) {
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
            | DocumentBlock::AutoList { span, .. }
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
    if let Some(layout) = directives.extra.get("layout") {
        match layout.trim().to_ascii_lowercase().as_str() {
            "cover" | "title" | "lead" => return SlideLayoutKind::Title,
            "section" | "divider" => return SlideLayoutKind::Section,
            "compare" => return SlideLayoutKind::Compare,
            "timeline" => return SlideLayoutKind::Timeline,
            "cards" => return SlideLayoutKind::Cards,
            "two-column" | "two_column" => return SlideLayoutKind::TwoColumn,
            _ => {}
        }
    }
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

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Transitional dialect translator converting legacy/external Markdown dialects
//! (Aozora, Zenn, MyST, GitHub/Obsidian callouts, Obsidian wiki links, VFM / v1)
//! into strictly canonical soraneMark v2 syntax.
//!
//! All transformations emit pure Markdown (never raw HTML), preserve YAML/TOML
//! front matter verbatim, skip fenced code blocks (except MyST `{figure}` /
//! `{math}`), and skip inline escapes, code spans, and math spans.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::{RenderOptions, inline::safe_url};

const MAX_INLINE_LEN: usize = 16_384;
const MAX_BLOCK_NESTING: usize = 16;

/// Input Markdown dialect selected for transitional pre-translation into
/// canonical soraneMark v2 syntax.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InputDialect {
    /// Strict canonical soraneMark v2 syntax only (zero translation overhead).
    #[default]
    Canonical,
    /// Enable all transitional dialect translators (`vfm`, `zenn`, `myst`,
    /// `obsidian`, `aozora`, `gfm-alerts`).
    Auto,
    /// Enable all soraneMark v1 legacy compatibility rules.
    LegacyV1,
    /// Vivliostyle Flavored Markdown / Aozora ruby & bouten / legacy `[TOC]`.
    Vfm,
    /// Zenn / Docusaurus callout aliases (`:::message`, `:::info`, `:::danger`).
    Zenn,
    /// MyST directives (` ```{figure} `, `:::{note}`), `(label)=`, `{ref}`.
    Myst,
    /// Obsidian wiki links (`[[Note]]`), embeds (`![[img.png]]`), and callouts.
    Obsidian,
    /// Aozora Bunko ruby (`漢字《かんじ》`, `｜親《よみ》`) and bouten (`《《語》》`).
    Aozora,
    /// GitHub/Obsidian blockquote alerts (`> [!NOTE]`, `> [!WARNING]+`).
    GfmAlerts,
}

impl InputDialect {
    /// Parse a dialect name from CLI flags, config files, or front matter.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "canonical" | "v2" => Some(Self::Canonical),
            "auto" => Some(Self::Auto),
            "legacy-v1" | "legacy_v1" | "v1" => Some(Self::LegacyV1),
            "vfm" => Some(Self::Vfm),
            "zenn" | "docusaurus" => Some(Self::Zenn),
            "myst" => Some(Self::Myst),
            "obsidian" => Some(Self::Obsidian),
            "aozora" => Some(Self::Aozora),
            "gfm-alerts" | "gfm_alerts" | "gfm" => Some(Self::GfmAlerts),
            _ => None,
        }
    }

    /// Canonical kebab-case name of this dialect.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Canonical => "canonical",
            Self::Auto => "auto",
            Self::LegacyV1 => "legacy-v1",
            Self::Vfm => "vfm",
            Self::Zenn => "zenn",
            Self::Myst => "myst",
            Self::Obsidian => "obsidian",
            Self::Aozora => "aozora",
            Self::GfmAlerts => "gfm-alerts",
        }
    }

    fn enables_aozora(self) -> bool {
        matches!(self, Self::Aozora | Self::Vfm | Self::Auto | Self::LegacyV1)
    }

    fn enables_zenn(self) -> bool {
        matches!(self, Self::Zenn | Self::Auto | Self::LegacyV1)
    }

    fn enables_myst(self) -> bool {
        matches!(self, Self::Myst | Self::Auto | Self::LegacyV1)
    }

    fn enables_gfm_alerts(self) -> bool {
        matches!(
            self,
            Self::GfmAlerts | Self::Obsidian | Self::Auto | Self::LegacyV1
        )
    }

    fn enables_obsidian(self) -> bool {
        matches!(self, Self::Obsidian | Self::Auto | Self::LegacyV1)
    }

    fn enables_vfm_legacy(self) -> bool {
        matches!(self, Self::Vfm | Self::Auto | Self::LegacyV1)
    }
}

/// Result of running [`translate_dialect`] or [`translate_dialect_with_options`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialectTranslation<'a> {
    /// Canonical soraneMark v2 Markdown text (borrowed when unchanged).
    pub text: Cow<'a, str>,
    /// Whether any rule modified the input.
    pub changed: bool,
    /// Sorted, deduplicated identifiers of the translation rules that fired.
    pub applied: Vec<&'static str>,
}

/// Translate `source` from `dialect` into canonical soraneMark v2 Markdown.
pub fn translate_dialect<'a>(source: &'a str, dialect: InputDialect) -> DialectTranslation<'a> {
    translate_dialect_with_options(source, dialect, None)
}

/// Translate `source` from `dialect` into canonical soraneMark v2 Markdown,
/// optionally consulting `options.note_links` and `options.image_links` when
/// resolving Obsidian wiki links and embeds.
pub fn translate_dialect_with_options<'a>(
    source: &'a str,
    dialect: InputDialect,
    options: Option<&RenderOptions>,
) -> DialectTranslation<'a> {
    if dialect == InputDialect::Canonical || source.is_empty() {
        return DialectTranslation {
            text: Cow::Borrowed(source),
            changed: false,
            applied: Vec::new(),
        };
    }

    let fm_end = split_front_matter(source);
    let prefix = &source[..fm_end];
    let body = &source[fm_end..];
    let (translated, changed, mut applied) = translate_body_inner(body, dialect, options);
    applied.sort_unstable();
    applied.dedup();
    if !changed {
        return DialectTranslation {
            text: Cow::Borrowed(source),
            changed: false,
            applied,
        };
    }
    let mut out = String::with_capacity(prefix.len() + translated.len());
    out.push_str(prefix);
    out.push_str(&translated);
    DialectTranslation {
        text: Cow::Owned(out),
        changed: true,
        applied,
    }
}

/// Translate an already front-matter-stripped body slice (used by `publication::prepare`).
pub(crate) fn translate_body<'a>(
    body: &'a str,
    dialect: InputDialect,
    options: Option<&RenderOptions>,
) -> (Cow<'a, str>, bool) {
    if dialect == InputDialect::Canonical || body.is_empty() {
        return (Cow::Borrowed(body), false);
    }
    let (text, changed, _) = translate_body_inner(body, dialect, options);
    (text, changed)
}

fn split_front_matter(source: &str) -> usize {
    let bytes = source.as_bytes();
    let delim = if bytes.starts_with(b"---\n") || bytes.starts_with(b"---\r\n") {
        b'-'
    } else if bytes.starts_with(b"+++\n") || bytes.starts_with(b"+++\r\n") {
        b'+'
    } else {
        return 0;
    };
    let mut pos = source.find('\n').map_or(source.len(), |i| i + 1);
    while pos < source.len() {
        let next = source[pos..]
            .find('\n')
            .map_or(source.len(), |i| pos + i + 1);
        let line = source[pos..next].trim_end_matches(['\r', '\n']);
        if (delim == b'-' && (line == "---" || line == "...")) || (delim == b'+' && line == "+++") {
            return next;
        }
        pos = next;
    }
    0
}

fn split_lines_keep_eol(input: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    for (idx, b) in input.bytes().enumerate() {
        if b == b'\n' {
            lines.push(&input[start..=idx]);
            start = idx + 1;
        }
    }
    if start < input.len() {
        lines.push(&input[start..]);
    }
    lines
}

fn strip_eol(line: &str) -> (&str, &str) {
    if let Some(s) = line.strip_suffix("\r\n") {
        (s, "\r\n")
    } else if let Some(s) = line.strip_suffix('\n') {
        (s, "\n")
    } else {
        (line, "")
    }
}

#[derive(Clone, Copy)]
struct FenceHeader<'a> {
    marker: u8,
    width: usize,
    indent: &'a str,
    info: &'a str,
}

fn parse_fence_header(line: &str) -> Option<FenceHeader<'_>> {
    let no_indent = line.trim_start_matches(' ');
    let indent_len = line.len() - no_indent.len();
    if indent_len > 3 {
        return None;
    }
    let marker = *no_indent.as_bytes().first()?;
    if !matches!(marker, b'`' | b'~' | b':') {
        return None;
    }
    let width = no_indent.bytes().take_while(|&b| b == marker).count();
    let info = no_indent[width..].trim();
    if width < 3 || (marker == b'`' && info.contains('`')) {
        return None;
    }
    Some(FenceHeader {
        marker,
        width,
        indent: &line[..indent_len],
        info,
    })
}

fn record_rule(applied: &mut Vec<&'static str>, rule: &'static str) {
    if !applied.contains(&rule) {
        applied.push(rule);
    }
}

fn translate_body_inner<'a>(
    body: &'a str,
    dialect: InputDialect,
    options: Option<&RenderOptions>,
) -> (Cow<'a, str>, bool, Vec<&'static str>) {
    let lines = split_lines_keep_eol(body);
    let mut out = String::with_capacity(body.len());
    let mut changed = false;
    let mut applied = Vec::new();
    let mut code_fence: Option<(u8, usize)> = None;
    // Stack of closing fence conversions: (orig_marker, orig_width, emitted_colon_width)
    let mut myst_close_stack: Vec<(u8, usize, usize)> = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let full = lines[i];
        let (content, eol) = strip_eol(full);

        // Inside an ordinary fenced code block: leave verbatim until closed.
        if let Some((marker, width)) = code_fence {
            if let Some(f) = parse_fence_header(content)
                && f.marker == marker
                && f.width >= width
                && f.info.is_empty()
            {
                code_fence = None;
            }
            out.push_str(full);
            i += 1;
            continue;
        }

        // Check closing fence for an open converted MyST block.
        if let Some(&(orig_marker, orig_width, emit_width)) = myst_close_stack.last()
            && let Some(f) = parse_fence_header(content)
            && f.marker == orig_marker
            && f.width >= orig_width
            && f.info.is_empty()
        {
            myst_close_stack.pop();
            if orig_marker != b':' || f.width != emit_width {
                changed = true;
                out.push_str(f.indent);
                for _ in 0..emit_width {
                    out.push(':');
                }
                out.push_str(eol);
            } else {
                out.push_str(full);
            }
            i += 1;
            continue;
        }

        // Check fence openers (backtick / tilde / colon).
        if let Some(f) = parse_fence_header(content) {
            // MyST `{directive}` blocks on ```, ~~~, or :::.
            if dialect.enables_myst()
                && myst_close_stack.len() < MAX_BLOCK_NESTING
                && let Some((canonical_head, emit_width)) =
                    translate_myst_directive_opener(&f, &lines[i + 1..])
            {
                changed = true;
                record_rule(&mut applied, "myst-directive");
                out.push_str(f.indent);
                for _ in 0..emit_width {
                    out.push(':');
                }
                out.push_str(&canonical_head);
                out.push_str(eol);
                myst_close_stack.push((f.marker, f.width, emit_width));
                i += 1;
                continue;
            }

            // Ordinary code fence: enter verbatim mode.
            if f.marker != b':' {
                code_fence = Some((f.marker, f.width));
                out.push_str(full);
                i += 1;
                continue;
            }

            // Zenn / Docusaurus callout aliases on `:::`.
            if dialect.enables_zenn()
                && let Some(rewritten) = translate_zenn_opener(f.info)
            {
                changed = true;
                record_rule(&mut applied, "zenn-callout");
                out.push_str(f.indent);
                for _ in 0..f.width {
                    out.push(':');
                }
                out.push_str(&rewritten);
                out.push_str(eol);
                i += 1;
                continue;
            }

            // Colon fence opener/closer or canonical directive line stays intact.
            out.push_str(full);
            i += 1;
            continue;
        }

        // MyST standalone `(label)=` immediately preceding an ATX heading.
        if dialect.enables_myst()
            && let Some(label) = parse_myst_heading_label(content)
        {
            let heading_idx = if i + 1 < lines.len() && strip_eol(lines[i + 1]).0.starts_with('#') {
                Some(i + 1)
            } else if i + 2 < lines.len()
                && strip_eol(lines[i + 1]).0.trim().is_empty()
                && strip_eol(lines[i + 2]).0.starts_with('#')
            {
                Some(i + 2)
            } else {
                None
            };
            if let Some(h_idx) = heading_idx {
                let (h_content, h_eol) = strip_eol(lines[h_idx]);
                if is_atx_heading(h_content) && !h_content.trim_end().ends_with('}') {
                    changed = true;
                    record_rule(&mut applied, "myst-heading-label");
                    let inline_h = translate_inline(h_content, dialect, options, &mut applied);
                    if let Cow::Owned(_) = inline_h {
                        changed = true;
                    }
                    out.push_str(inline_h.trim_end());
                    out.push_str(" {#");
                    out.push_str(label);
                    out.push('}');
                    out.push_str(h_eol);
                    i = h_idx + 1;
                    continue;
                }
            }
        }

        // GitHub / Obsidian blockquote alert: `> [!KIND][+-]? Title`.
        if dialect.enables_gfm_alerts()
            && let Some((kind, fold, title)) = parse_gfm_alert_header(content)
        {
            let mut end = i + 1;
            while end < lines.len() {
                let (c, _) = strip_eol(lines[end]);
                if c.trim_start().starts_with('>') {
                    end += 1;
                } else {
                    break;
                }
            }
            let body_lines: Vec<String> = lines[i + 1..end]
                .iter()
                .map(|l| {
                    let (c, leol) = strip_eol(l);
                    let stripped = strip_one_blockquote_marker(c);
                    let inner = translate_inline(stripped, dialect, options, &mut applied);
                    format!("{inner}{leol}")
                })
                .collect();
            let max_nested_colons = body_lines
                .iter()
                .filter_map(|l| parse_fence_header(strip_eol(l).0))
                .filter(|fh| fh.marker == b':')
                .map(|fh| fh.width)
                .max()
                .unwrap_or(2);
            let colons = ":".repeat(max_nested_colons + 1);
            let fold_str = match fold {
                Some(true) => "+",
                Some(false) => "-",
                None => "",
            };
            changed = true;
            record_rule(&mut applied, "gfm-alert");
            out.push_str(&colons);
            out.push_str(kind);
            out.push_str(fold_str);
            if !title.is_empty() {
                out.push('[');
                out.push_str(title);
                out.push(']');
            }
            out.push_str(eol);
            let mut trimmed_body = body_lines.as_slice();
            if let Some(first) = trimmed_body.first()
                && strip_eol(first).0.trim().is_empty()
            {
                trimmed_body = &trimmed_body[1..];
            }
            for bl in trimmed_body {
                out.push_str(bl);
            }
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&colons);
            out.push_str(if eol.is_empty() { "\n" } else { eol });
            i = end;
            continue;
        }

        // VFM / legacy standalone line directives: `[TOC]`, `[[bibliography]]`,
        // `{{bibliography}}`, `![alt](src) {#fig:id}`.
        if dialect.enables_vfm_legacy() {
            if let Some(toc_out) = translate_legacy_toc(content) {
                changed = true;
                record_rule(&mut applied, "legacy-toc");
                out.push_str(&toc_out);
                out.push_str(eol);
                i += 1;
                continue;
            }
            let trimmed = content.trim();
            if trimmed == "[[bibliography]]" || trimmed == "{{bibliography}}" {
                changed = true;
                record_rule(&mut applied, "legacy-bibliography");
                let indent_len = content.len() - content.trim_start().len();
                out.push_str(&content[..indent_len]);
                out.push_str(":::bibliography");
                out.push_str(eol);
                i += 1;
                continue;
            }
            if let Some(fig_out) = translate_legacy_figure_caption(content) {
                changed = true;
                record_rule(&mut applied, "legacy-figure-caption");
                let inline_fig = translate_inline(&fig_out, dialect, options, &mut applied);
                out.push_str(&inline_fig);
                out.push_str(eol);
                i += 1;
                continue;
            }
        }

        // Ordinary prose line: run inline dialect translations.
        let inline_line = translate_inline(content, dialect, options, &mut applied);
        if let Cow::Owned(updated) = inline_line {
            changed = true;
            out.push_str(&updated);
            out.push_str(eol);
        } else {
            out.push_str(full);
        }
        i += 1;
    }

    if !changed {
        (Cow::Borrowed(body), false, applied)
    } else {
        (Cow::Owned(out), true, applied)
    }
}

fn translate_myst_directive_opener(f: &FenceHeader<'_>, rest: &[&str]) -> Option<(String, usize)> {
    let after_open = f.info.strip_prefix('{')?;
    let (raw_kind, raw_arg) = after_open.split_once('}')?;
    let kind = raw_kind.trim().to_ascii_lowercase();
    let arg = raw_arg.trim();
    let head = match kind.as_str() {
        "figure" => {
            if arg.is_empty() {
                "figure".to_owned()
            } else {
                format!("figure {arg}")
            }
        }
        "math" => "math".to_owned(),
        "note" | "tip" | "important" | "warning" | "caution" | "details" => {
            if arg.is_empty() {
                kind
            } else {
                format!("{kind}[{arg}]")
            }
        }
        "hint" => {
            if arg.is_empty() {
                "tip".to_owned()
            } else {
                format!("tip[{arg}]")
            }
        }
        "attention" => {
            if arg.is_empty() {
                "warning".to_owned()
            } else {
                format!("warning[{arg}]")
            }
        }
        "admonition" => {
            if arg.is_empty() {
                "note".to_owned()
            } else {
                format!("note[{arg}]")
            }
        }
        _ => return None,
    };
    let mut max_nested = 2usize;
    for l in rest {
        let (c, _) = strip_eol(l);
        if let Some(nf) = parse_fence_header(c) {
            if nf.marker == f.marker && nf.width >= f.width && nf.info.is_empty() {
                break;
            }
            if nf.marker == b':' {
                max_nested = max_nested.max(nf.width);
            }
        }
    }
    let emit_width = if f.marker == b':' {
        f.width.max(max_nested + 1)
    } else {
        max_nested + 1
    };
    Some((head, emit_width))
}

fn translate_zenn_opener(info: &str) -> Option<String> {
    let trimmed = info.trim();
    let name_end = trimmed
        .find(|c: char| c.is_whitespace() || matches!(c, '[' | '{'))
        .unwrap_or(trimmed.len());
    let name = &trimmed[..name_end];
    let tail = trimmed[name_end..].trim();
    let lower = name.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "message" if tail.eq_ignore_ascii_case("alert") => return Some("caution".to_owned()),
        "message" | "info" => "note",
        "danger" => "caution",
        "hint" => "tip",
        "attention" => "warning",
        _ => return None,
    };
    if tail.is_empty() {
        Some(mapped.to_owned())
    } else if tail.starts_with('[') || tail.starts_with('{') {
        Some(format!("{mapped}{tail}"))
    } else {
        Some(format!("{mapped} {tail}"))
    }
}

fn parse_myst_heading_label(line: &str) -> Option<&str> {
    let label = line.trim().strip_prefix('(')?.strip_suffix(")=")?;
    if label.is_empty() || label.len() > 40 {
        return None;
    }
    let bytes = label.as_bytes();
    if !bytes[0].is_ascii_alphabetic() {
        return None;
    }
    if !bytes[1..]
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    Some(label)
}

fn is_atx_heading(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    let hashes = trimmed.bytes().take_while(|&b| b == b'#').count();
    (1..=6).contains(&hashes)
        && trimmed
            .as_bytes()
            .get(hashes)
            .is_some_and(|b| b.is_ascii_whitespace())
}

fn parse_gfm_alert_header(line: &str) -> Option<(&'static str, Option<bool>, &str)> {
    let rest = line
        .trim_start()
        .strip_prefix('>')?
        .trim_start()
        .strip_prefix("[!")?;
    let (raw_kind, after) = rest.split_once(']')?;
    if raw_kind.is_empty()
        || !raw_kind.as_bytes()[0].is_ascii_alphabetic()
        || !raw_kind
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    let (fold, after_fold) = if let Some(s) = after.strip_prefix('+') {
        (Some(true), s)
    } else if let Some(s) = after.strip_prefix('-') {
        (Some(false), s)
    } else {
        (None, after)
    };
    if !after_fold.is_empty() && !after_fold.starts_with(char::is_whitespace) {
        return None;
    }
    let canonical = match raw_kind.to_ascii_lowercase().as_str() {
        "note" => "note",
        "tip" | "hint" => "tip",
        "important" => "important",
        "warning" | "attention" => "warning",
        "caution" | "danger" => "caution",
        _ => "note",
    };
    Some((canonical, fold, after_fold.trim()))
}

fn strip_one_blockquote_marker(line: &str) -> &str {
    let trimmed = line.trim_start_matches(' ');
    let Some(after_gt) = trimmed.strip_prefix('>') else {
        return line;
    };
    after_gt.strip_prefix(' ').unwrap_or(after_gt)
}

fn translate_legacy_toc(line: &str) -> Option<String> {
    let indent_len = line.len() - line.trim_start().len();
    let trimmed = line[indent_len..].trim_end();
    if trimmed == "[TOC]" {
        return Some(format!("{}:::toc", &line[..indent_len]));
    }
    let inner = trimmed.strip_prefix("[TOC")?.strip_suffix(']')?;
    if !inner.starts_with(char::is_whitespace) || inner.contains(['[', ']']) {
        return None;
    }
    let mut depth = None;
    for tok in inner.split_whitespace() {
        let d = tok.strip_prefix("depth=")?.parse::<u8>().ok()?;
        if !(1..=6).contains(&d) || depth.is_some() {
            return None;
        }
        depth = Some(d);
    }
    let d = depth?;
    Some(format!("{}:::toc depth={d}", &line[..indent_len]))
}

fn translate_legacy_figure_caption(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if !trimmed.starts_with("![") || !trimmed.ends_with('}') {
        return None;
    }
    let brace_start = trimmed.rfind("{#")?;
    let before_brace = &trimmed[..brace_start];
    let after_trim = before_brace.trim_end();
    if after_trim.len() == before_brace.len() || !after_trim.ends_with(')') {
        return None;
    }
    let attrs = &trimmed[brace_start..];
    crate::render::safe_html::parse_brace_attrs(attrs)?;
    let indent_len = line.len() - line.trim_start().len();
    Some(format!("{}{after_trim}{attrs}", &line[..indent_len]))
}

fn translate_inline<'a>(
    line: &'a str,
    dialect: InputDialect,
    options: Option<&RenderOptions>,
    applied: &mut Vec<&'static str>,
) -> Cow<'a, str> {
    let maybe_hit = (dialect.enables_aozora() && (line.contains('《') || line.contains('》')))
        || (dialect.enables_myst() && line.contains("{ref}`"))
        || (dialect.enables_obsidian() && line.contains("[["));
    if !maybe_hit {
        return Cow::Borrowed(line);
    }

    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut cursor = 0usize;
    let mut out: Option<String> = None;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            if line[i + 1..].starts_with("![[") {
                i += 3;
                continue;
            }
            let next_len = line[i + 1..].chars().next().map_or(1, char::len_utf8);
            i += 1 + next_len;
            continue;
        }
        // Skip inline code spans (`...`).
        if bytes[i] == b'`' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            let tick_len = i - start;
            let mut found = false;
            while i < bytes.len() {
                if bytes[i] == b'`' {
                    let close_start = i;
                    while i < bytes.len() && bytes[i] == b'`' {
                        i += 1;
                    }
                    if i - close_start == tick_len {
                        found = true;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if !found {
                i = start + tick_len;
            }
            continue;
        }
        // Skip inline/display math spans ($...$ / $$...$$).
        if bytes[i] == b'$' {
            let start = i;
            let delim_len = if bytes.get(i + 1) == Some(&b'$') {
                2
            } else {
                1
            };
            i += delim_len;
            let mut found = false;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    let next_len = line[i + 1..].chars().next().map_or(1, char::len_utf8);
                    i += 1 + next_len;
                    continue;
                }
                if bytes[i] == b'$' && (delim_len == 1 || bytes.get(i + 1) == Some(&b'$')) {
                    i += delim_len;
                    found = true;
                    break;
                }
                i += 1;
            }
            if !found {
                i = start + delim_len;
            }
            continue;
        }

        // MyST `{ref}` role: `{ref}`Label <target>`` or `{ref}`target``.
        if dialect.enables_myst()
            && line[i..].starts_with("{ref}`")
            && let Some(end_rel) = line[i + 6..].find('`')
            && end_rel <= MAX_INLINE_LEN
        {
            let inner = line[i + 6..i + 6 + end_rel].trim();
            if let Some((label, target)) = parse_myst_ref(inner) {
                let buf = out.get_or_insert_with(|| String::with_capacity(line.len()));
                buf.push_str(&line[cursor..i]);
                buf.push('[');
                buf.push_str(label);
                buf.push_str("](#");
                buf.push_str(target);
                buf.push(')');
                record_rule(applied, "myst-ref-role");
                i = i + 6 + end_rel + 1;
                cursor = i;
                continue;
            }
        }

        // Obsidian embed `![[...]]` and wiki link `[[...]]`.
        if dialect.enables_obsidian() {
            let is_embed = line[i..].starts_with("![[");
            if is_embed || line[i..].starts_with("[[") {
                let open_len = if is_embed { 3 } else { 2 };
                if let Some(close_rel) = line[i + open_len..].find("]]")
                    && close_rel <= MAX_INLINE_LEN
                {
                    let inner = &line[i + open_len..i + open_len + close_rel];
                    if !inner.contains(['\r', '\n', '['])
                        && (is_embed || !is_sorane_typed_ref(inner))
                    {
                        if let Some(replacement) = translate_obsidian_link(inner, is_embed, options)
                        {
                            let buf = out.get_or_insert_with(|| String::with_capacity(line.len()));
                            buf.push_str(&line[cursor..i]);
                            buf.push_str(&replacement);
                            record_rule(
                                applied,
                                if is_embed {
                                    "obsidian-embed"
                                } else {
                                    "obsidian-wikilink"
                                },
                            );
                            i = i + open_len + close_rel + 2;
                            cursor = i;
                            continue;
                        }
                        if is_embed {
                            i = i + open_len + close_rel + 2;
                            continue;
                        }
                    }
                }
            }
        }

        // Aozora bouten `《《text》》` and ruby `｜base《rt》` / `漢《rt》`.
        if dialect.enables_aozora() {
            if line[i..].starts_with("《《")
                && let Some(close_rel) = line[i + "《《".len()..].find("》》")
                && close_rel > 0
                && close_rel <= MAX_INLINE_LEN
            {
                let inner = &line[i + "《《".len()..i + "《《".len() + close_rel];
                if !inner.contains(['《', '》', '\r', '\n']) {
                    let buf = out.get_or_insert_with(|| String::with_capacity(line.len()));
                    buf.push_str(&line[cursor..i]);
                    buf.push('[');
                    buf.push_str(inner);
                    buf.push_str("]{.em}");
                    record_rule(applied, "aozora-bouten");
                    i = i + "《《".len() + close_rel + "》》".len();
                    cursor = i;
                    continue;
                }
            }
            if line[i..].starts_with('｜')
                && let Some((base, reading, total_len)) =
                    parse_explicit_aozora_ruby(&line[i + '｜'.len_utf8()..])
            {
                let buf = out.get_or_insert_with(|| String::with_capacity(line.len()));
                buf.push_str(&line[cursor..i]);
                buf.push('{');
                buf.push_str(base);
                buf.push('|');
                buf.push_str(reading);
                buf.push('}');
                record_rule(applied, "aozora-ruby");
                i += '｜'.len_utf8() + total_len;
                cursor = i;
                continue;
            }
            if let Some((base_end_rel, reading, total_len)) = parse_han_aozora_ruby(&line[i..]) {
                let base = &line[i..i + base_end_rel];
                let buf = out.get_or_insert_with(|| String::with_capacity(line.len()));
                buf.push_str(&line[cursor..i]);
                buf.push('{');
                buf.push_str(base);
                buf.push('|');
                buf.push_str(reading);
                buf.push('}');
                record_rule(applied, "aozora-ruby");
                i += total_len;
                cursor = i;
                continue;
            }
        }

        let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&line[cursor..]);
            Cow::Owned(buf)
        }
        None => Cow::Borrowed(line),
    }
}

fn parse_myst_ref(inner: &str) -> Option<(&str, &str)> {
    if let Some((label, rest)) = inner.rsplit_once('<')
        && let Some(target) = rest.strip_suffix('>')
    {
        let label = label.trim();
        let target = target.trim();
        if !label.is_empty() && !target.is_empty() && crate::local_links::valid_label(target) {
            return Some((label, target));
        }
        return None;
    }
    if crate::local_links::valid_label(inner) {
        return Some((inner, inner));
    }
    None
}

fn is_sorane_typed_ref(inner: &str) -> bool {
    let Some((prefix, _)) = inner.split_once(':') else {
        return false;
    };
    prefix == "term" || crate::analysis::spec_extract::ENTITY_REF_PREFIXES.contains(&prefix.trim())
}

fn translate_obsidian_link(
    inner: &str,
    is_embed: bool,
    options: Option<&RenderOptions>,
) -> Option<String> {
    let (raw_target, raw_display) = match inner.split_once('|') {
        Some((t, d)) => (t.trim(), Some(d.trim())),
        None => (inner.trim(), None),
    };
    if raw_target.is_empty() {
        return None;
    }
    if is_embed {
        let resolved = options
            .and_then(|o| o.image_links.get(raw_target))
            .map(String::as_str)
            .unwrap_or(raw_target);
        if !safe_url(resolved, true) {
            return None;
        }
        let alt = match raw_display {
            Some(d) if is_obsidian_size_hint(d) => "",
            Some(d) => d,
            None => "",
        };
        return Some(format!("![{alt}]({resolved})"));
    }

    if let Some(heading) = raw_target.strip_prefix('#') {
        let heading = heading.trim();
        if heading.is_empty() {
            return None;
        }
        let display = raw_display.filter(|s| !s.is_empty()).unwrap_or(heading);
        let slug = simple_slug(heading);
        return Some(format!("[{display}](#{slug})"));
    }

    let (note, section) = match raw_target.split_once('#') {
        Some((n, s)) => (n.trim(), Some(s.trim()).filter(|s| !s.is_empty())),
        None => (raw_target, None),
    };
    if note.is_empty() {
        return None;
    }
    let display = raw_display.filter(|s| !s.is_empty()).unwrap_or(note);
    let note_key = strip_md_suffix(note);
    if let Some(opts) = options
        && let Some(link) = opts.note_links.get(note).or_else(|| {
            opts.note_links.get(note_key).or_else(|| {
                opts.note_links
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(note_key))
                    .map(|(_, v)| v)
            })
        })
    {
        if !safe_url(&link.href, false) {
            return None;
        }
        let href = match section {
            Some(sec) => {
                let anchor = link
                    .headings
                    .get(sec)
                    .or_else(|| {
                        link.headings
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case(sec))
                            .map(|(_, v)| v)
                    })
                    .map(String::as_str)
                    .unwrap_or(sec);
                let base = link.href.split('#').next().unwrap_or(&link.href);
                format!("{base}#{anchor}")
            }
            None => link.href.clone(),
        };
        return Some(format!("[{display}]({href})"));
    }
    let has_md_ext = {
        let bytes = note.as_bytes();
        bytes.len() >= 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".md")
    };
    let target_file = if has_md_ext || note.contains("://") {
        note.to_owned()
    } else {
        format!("{note}.md")
    };
    let href = match section {
        Some(sec) => format!("{target_file}#{}", simple_slug(sec)),
        None => target_file,
    };
    if !safe_url(&href, false) {
        return None;
    }
    Some(format!("[{display}]({href})"))
}

fn strip_md_suffix(note: &str) -> &str {
    let bytes = note.as_bytes();
    if bytes.len() > 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".md") {
        &note[..bytes.len() - 3]
    } else {
        note
    }
}

fn is_obsidian_size_hint(raw: &str) -> bool {
    if raw.is_empty() {
        return false;
    }
    if let Some((w, h)) = raw.split_once('x') {
        !w.is_empty()
            && !h.is_empty()
            && w.bytes().all(|b| b.is_ascii_digit())
            && h.bytes().all(|b| b.is_ascii_digit())
    } else {
        raw.bytes().all(|b| b.is_ascii_digit())
    }
}

fn simple_slug(heading: &str) -> String {
    let mut out = String::with_capacity(heading.len());
    let mut prev_dash = false;
    for ch in heading.trim().chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    if out.ends_with('-') {
        out.pop();
    }
    out
}

fn is_han_or_ivs(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2A6DF
            | 0x2A700..=0x2B73F
            | 0x2B740..=0x2B81F
            | 0x2B820..=0x2CEAF
            | 0x2CEB0..=0x2EBEF
            | 0x30000..=0x3134F
            | 0xE0100..=0xE01EF
            | 0x3005
    )
}

fn parse_explicit_aozora_ruby(after_bar: &str) -> Option<(&str, &str, usize)> {
    let open = after_bar.find('《')?;
    let base = &after_bar[..open];
    if base.is_empty() || base.contains(['｜', '《', '》', '\r', '\n', '{', '}', '|']) {
        return None;
    }
    let rest = &after_bar[open + '《'.len_utf8()..];
    let close = rest.find('》')?;
    let reading = &rest[..close];
    if reading.is_empty() || reading.contains(['《', '》', '\r', '\n', '{', '}', '|']) {
        return None;
    }
    Some((
        base,
        reading,
        open + '《'.len_utf8() + close + '》'.len_utf8(),
    ))
}

fn parse_han_aozora_ruby(slice: &str) -> Option<(usize, &str, usize)> {
    let mut base_end = 0usize;
    let mut saw_han = false;
    for (idx, ch) in slice.char_indices() {
        if is_han_or_ivs(ch) {
            saw_han = true;
            base_end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if !saw_han || !slice[base_end..].starts_with('《') {
        return None;
    }
    let after_open = &slice[base_end + '《'.len_utf8()..];
    let close = after_open.find('》')?;
    let reading = &after_open[..close];
    if reading.is_empty() || reading.contains(['《', '》', '\r', '\n', '{', '}', '|']) {
        return None;
    }
    let total = base_end + '《'.len_utf8() + close + '》'.len_utf8();
    Some((base_end, reading, total))
}

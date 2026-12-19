// SPDX-License-Identifier: MIT OR Apache-2.0

//! Resolved Markdown and standalone printable HTML export targets.

use serde::Deserialize;

use crate::{
    BASE_CSS, Document, Heading, Metadata, MetadataError, RenderOptions, Renderer, Theme,
    ThemeStylesheet, inline::escape, publication, select_body,
};

const STANDALONE_LAYOUT_CSS: &str = "\
body { margin: 0; background: #fff; color: #1a1a1a; font-family: system-ui, -apple-system, sans-serif; }
.sorane-skip-link { position: absolute; left: -9999px; top: 0; z-index: 1000; padding: .5rem 1rem; background: #0b57d0; color: #fff; text-decoration: none; border-radius: 0 0 .375rem 0; }
.sorane-skip-link:focus { position: fixed; left: 0; top: 0; }
.sorane-document { box-sizing: border-box; max-inline-size: 52rem; margin: 0 auto; padding: 2rem 1.25rem; line-height: 1.7; }
";

const STANDALONE_PRINT_CSS: &str = "\
@media print {
  @page {
    margin: 18mm 16mm;
    @top-left { content: string(doc-title); font-size: 9pt; color: #555; }
    @bottom-center { content: counter(page) \" / \" counter(pages); font-size: 9pt; color: #555; }
  }
  @page :first {
    @top-left { content: none; }
  }
  body { background: #fff; color: #000; }
  .sorane-skip-link { display: none; }
  .sorane-document { max-inline-size: none; padding: 0; margin: 0; }
  h1 { string-set: doc-title content(text); }
  h1, h2, h3, h4, h5, h6 { break-after: avoid; page-break-after: avoid; }
  p, li { orphans: 3; widows: 3; }
  figure, pre, blockquote, table, aside.callout, details.callout, .sorane-link-card, .sorane-card, .sorane-code-block, .sorane-tab-panel, .sorane-columns { break-inside: avoid; page-break-inside: avoid; }
  .sorane-requirement, .sorane-policy-card, .spec-preview { break-inside: avoid; page-break-inside: avoid; }
  thead { display: table-header-group; }
  tr, img { break-inside: avoid; page-break-inside: avoid; }
  a[href^=\"http\"]:not(.sorane-link-card)::after { content: \" (\" attr(href) \")\"; font-size: 85%; color: #444; word-break: break-all; }
  .sorane-tabs { display: block; border: 0; }
  .sorane-tab-label { display: none; }
  .sorane-tab-panel { display: block; border: 1px solid var(--sorane-rule); border-radius: var(--sorane-radius); margin-block-end: .65rem; }
  .sorane-tab-print-title { display: block; }
}
";

/// Options for [`resolve_markdown`].
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ResolveOptions {
    /// Prepend the original YAML or TOML front matter block before the resolved body.
    pub include_front_matter: bool,
    /// Collapse runs of extra blank lines outside fenced code blocks.
    pub normalize_blank_lines: bool,
    /// Expand `{{vars.*}}` placeholders inside prepended front matter (excluding `vars:` / `[vars]` definitions).
    pub expand_front_matter_vars: bool,
}

impl Default for ResolveOptions {
    fn default() -> Self {
        Self {
            include_front_matter: false,
            normalize_blank_lines: true,
            expand_front_matter_vars: false,
        }
    }
}

/// Export the edition-selected, CriticMarkup-applied, variable-expanded Markdown.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{RenderOptions, ResolveOptions, resolve_markdown};
///
/// let md = resolve_markdown(
///     "---\nvars:\n  product: soraneMark\n---\n\nHello {{vars.product}}.\n",
///     &RenderOptions::default(),
///     &ResolveOptions::default(),
/// )?;
/// assert_eq!(md.trim(), "Hello soraneMark.");
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn resolve_markdown(
    source: &str,
    options: &RenderOptions,
    resolve_options: &ResolveOptions,
) -> Result<String, MetadataError> {
    let selected = select_body(source, options)?;
    let body = if resolve_options.normalize_blank_lines {
        normalize_blank_lines(&selected.text)
    } else {
        selected.text.into_owned()
    };

    if !resolve_options.include_front_matter {
        return Ok(body);
    }

    if !resolve_options.expand_front_matter_vars {
        return prepend_front_matter(source, body);
    }

    let fm_end = publication::front_matter_end(source)?;
    if fm_end == 0 {
        return Ok(body);
    }
    let fm = source[..fm_end]
        .strip_prefix('\u{feff}')
        .unwrap_or(&source[..fm_end]);
    let (metadata, _) = crate::metadata::front_matter(source)?;
    let expanded = publication::expand_front_matter_text(fm, metadata.as_ref(), &options.vars);
    Ok(join_front_matter(&expanded, body))
}

pub(crate) fn prepend_front_matter(source: &str, body: String) -> Result<String, MetadataError> {
    let fm_end = publication::front_matter_end(source)?;
    if fm_end == 0 {
        return Ok(body);
    }
    let fm = source[..fm_end]
        .strip_prefix('\u{feff}')
        .unwrap_or(&source[..fm_end]);
    Ok(join_front_matter(fm, body))
}

fn join_front_matter(fm: &str, body: String) -> String {
    if body.is_empty() {
        return fm.to_owned();
    }
    let mut out = String::with_capacity(fm.len() + body.len() + 2);
    out.push_str(fm);
    if !fm.ends_with('\n') {
        out.push('\n');
    }
    if !fm.ends_with("\n\n") && !fm.ends_with("\r\n\r\n") {
        out.push('\n');
    }
    out.push_str(&body);
    out
}

pub(crate) fn normalize_blank_lines(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut fence = crate::util::MarkdownFenceScanner::default();
    let mut pending_blank = false;
    let mut saw_content = false;

    for line in input.split_inclusive('\n') {
        let stripped = line.trim_end_matches(['\r', '\n']);
        match fence.step(stripped) {
            crate::util::FenceState::Inside | crate::util::FenceState::Closed => {
                out.push_str(line);
                saw_content = true;
                pending_blank = false;
            }
            crate::util::FenceState::Opened => {
                if saw_content && pending_blank {
                    out.push('\n');
                }
                pending_blank = false;
                saw_content = true;
                out.push_str(line);
            }
            crate::util::FenceState::Outside => {
                if stripped.trim().is_empty() {
                    if saw_content {
                        pending_blank = true;
                    }
                    continue;
                }
                if saw_content && pending_blank {
                    out.push('\n');
                }
                pending_blank = false;
                saw_content = true;
                out.push_str(line);
            }
        }
    }

    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn default_true() -> bool {
    true
}

/// Writing direction for standalone HTML and publication exports.
#[derive(Clone, Copy, Debug, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum WritingMode {
    /// Standard left-to-right horizontal layout (default).
    #[default]
    Horizontal,
    /// Japanese vertical right-to-left layout (`writing-mode: vertical-rl`).
    Vertical,
}

/// Strictly validate a CSS `@page` dimension/margin token against CSS injection.
pub(crate) fn sanitize_css_page_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'.' | b'-' | b'%'))
    {
        return None;
    }
    Some(trimmed.to_owned())
}

/// Build `@media print` / CSS Paged Media rules for standalone HTML or shared publication stylesheets.
pub fn build_paged_media_css(
    standalone: &StandaloneOptions,
    lang: &str,
    has_inline_footnotes: bool,
) -> String {
    let is_default = standalone.page_size.is_none()
        && standalone.page_margin.is_none()
        && !standalone.spread
        && standalone.print_link_urls
        && !standalone.target_counter_pages
        && !standalone.paged_footnotes_css
        && !has_inline_footnotes;
    if is_default {
        return STANDALONE_PRINT_CSS.to_owned();
    }

    let size_decl = standalone
        .page_size
        .as_deref()
        .and_then(sanitize_css_page_value)
        .map(|s| format!("    size: {s};\n"))
        .unwrap_or_default();
    let margin_val = standalone
        .page_margin
        .as_deref()
        .and_then(sanitize_css_page_value)
        .unwrap_or_else(|| "18mm 16mm".to_owned());

    let mut css = String::from("@media print {\n  @page {\n");
    css.push_str(&size_decl);
    css.push_str(&format!("    margin: {margin_val};\n"));
    css.push_str("    @top-left { content: string(doc-title); font-size: 9pt; color: #555; }\n");
    css.push_str("    @bottom-center { content: counter(page) \" / \" counter(pages); font-size: 9pt; color: #555; }\n");
    if standalone.paged_footnotes_css || has_inline_footnotes {
        css.push_str(
            "    @footnote { border-top: 0.5pt solid #888; padding-top: 4pt; margin-top: 8pt; }\n",
        );
    }
    css.push_str("  }\n");
    css.push_str("  @page :first {\n    @top-left { content: none; }\n  }\n");
    css.push_str("  @page landscape { size: landscape; }\n");
    css.push_str("  @page portrait { size: portrait; }\n");
    if standalone.spread {
        css.push_str("  @page :left {\n    @top-left { content: string(doc-title); }\n    @top-right { content: none; }\n    @bottom-left { content: counter(page); font-size: 9pt; color: #555; }\n    @bottom-center { content: none; }\n  }\n");
        css.push_str("  @page :right {\n    @top-left { content: none; }\n    @top-right { content: string(doc-title); }\n    @bottom-right { content: counter(page); font-size: 9pt; color: #555; }\n    @bottom-center { content: none; }\n  }\n");
    }
    css.push_str("  body { background: #fff; color: #000; }\n");
    css.push_str("  .sorane-skip-link { display: none; }\n");
    css.push_str("  .sorane-document { max-inline-size: none; padding: 0; margin: 0; }\n");
    css.push_str("  h1 { string-set: doc-title content(text); }\n");
    css.push_str("  h1, h2, h3, h4, h5, h6 { break-after: avoid; page-break-after: avoid; }\n");
    css.push_str("  p, li { orphans: 3; widows: 3; }\n");
    css.push_str("  figure, pre, blockquote, table, aside.callout, details.callout, .sorane-link-card, .sorane-card, .sorane-code-block, .sorane-tab-panel, .sorane-columns { break-inside: avoid; page-break-inside: avoid; }\n");
    css.push_str("  .sorane-requirement, .sorane-policy-card, .spec-preview { break-inside: avoid; page-break-inside: avoid; }\n");
    css.push_str("  thead { display: table-header-group; }\n");
    css.push_str("  tr, img { break-inside: avoid; page-break-inside: avoid; }\n");
    if standalone.print_link_urls {
        css.push_str("  a[href^=\"http\"]:not(.sorane-link-card)::after { content: \" (\" attr(href) \")\"; font-size: 85%; color: #444; word-break: break-all; }\n");
    }
    if standalone.paged_footnotes_css || has_inline_footnotes {
        css.push_str("  .footnote { float: footnote; font-size: 85%; line-height: 1.45; }\n");
        css.push_str("  ::footnote-call { content: counter(footnote); font-size: 75%; vertical-align: super; line-height: none; }\n");
        css.push_str(
            "  ::footnote-marker { content: counter(footnote) \". \"; font-size: 85%; }\n",
        );
    }
    if standalone.target_counter_pages {
        css.push_str("  .table-of-contents a::after, nav[role=\"doc-toc\"] a::after { content: leader('.') target-counter(attr(href url), page); }\n");
        let xref_fmt = if lang.to_ascii_lowercase().starts_with("ja") {
            "\"（p.\" target-counter(attr(href url), page) \"）\""
        } else {
            "\" (p. \" target-counter(attr(href url), page) \")\""
        };
        css.push_str(&format!(
            "  a.sorane-xref::after {{ content: {xref_fmt}; font-size: 90%; }}\n"
        ));
    }
    css.push_str("  .sorane-tabs { display: block; border: 0; }\n");
    css.push_str("  .sorane-tab-label { display: none; }\n");
    css.push_str("  .sorane-tab-panel { display: block; border: 1px solid var(--sorane-rule); border-radius: var(--sorane-radius); margin-block-end: .65rem; }\n");
    css.push_str("  .sorane-tab-print-title { display: block; }\n");
    css.push_str("}\n");
    css
}

/// Options for [`render_standalone`] and [`standalone_html_from_document`].
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StandaloneOptions {
    /// Override `<title>` (defaults to front matter `title`, first heading, or `"Document"`).
    pub title: Option<String>,
    /// Override `<html lang="...">` (defaults to front matter `lang` or auto-detected `"ja"` / `"en"`).
    pub lang: Option<String>,
    /// Include `@media print` pagination rules in the embedded stylesheet.
    #[serde(default = "default_true")]
    pub print_styles: bool,
    /// Embed Schema.org and active `json-ld` `<script type="application/ld+json">` metadata in `<head>`.
    #[serde(default = "default_true")]
    pub embed_json_ld: bool,
    /// Optional CSS `@page` size (e.g. `"A4"`, `"JIS-B5"`, `"A4 landscape"`).
    pub page_size: Option<String>,
    /// Optional CSS `@page` margin (e.g. `"18mm 16mm"`).
    pub page_margin: Option<String>,
    /// Horizontal (default) or vertical Japanese writing mode (`html.sorane-vertical`).
    pub writing_mode: WritingMode,
    /// Emit `@page :left` / `@page :right` running header and folio rules for spread layouts.
    pub spread: bool,
    /// Append external link URLs in print CSS (`a[href^="http"]::after`).
    #[serde(default = "default_true")]
    pub print_link_urls: bool,
    /// Emit CSS Paged Media `target-counter(attr(href url), page)` page numbers for TOC and `.sorane-xref`.
    pub target_counter_pages: bool,
    /// Include `STANDALONE_LAYOUT_CSS` (`body` / `.sorane-document` defaults). Disable for Vivliostyle themes.
    #[serde(default = "default_true")]
    pub layout_styles: bool,
    /// Embed `BASE_CSS` inline inside `<style>`. Disable when linking an external `sorane-mark.css`.
    #[serde(default = "default_true")]
    pub embed_base_css: bool,
    /// Wrap embedded `BASE_CSS` in `@layer sorane-base { ... }` so external typesetting themes override cleanly.
    pub css_layer: bool,
    /// External stylesheet URLs emitted as `<link rel="stylesheet" href="...">` in `<head>`.
    pub stylesheets: Vec<String>,
    /// Prepend a `<section class="sorane-titlepage" role="doc-titlepage">` built from front matter metadata.
    pub include_title_page: bool,
    /// Always emit CSS Paged Media `@footnote` / `float: footnote` rules even if no inline footnotes are detected.
    pub paged_footnotes_css: bool,
}

impl Default for StandaloneOptions {
    fn default() -> Self {
        Self {
            title: None,
            lang: None,
            print_styles: true,
            embed_json_ld: true,
            page_size: None,
            page_margin: None,
            writing_mode: WritingMode::Horizontal,
            spread: false,
            print_link_urls: true,
            target_counter_pages: false,
            layout_styles: true,
            embed_base_css: true,
            css_layer: false,
            stylesheets: Vec::new(),
            include_title_page: false,
            paged_footnotes_css: false,
        }
    }
}

pub(crate) fn extract_string_from_metadata(metadata: &Metadata, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = metadata
            .values
            .get(*key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(val.to_owned());
        }
    }
    None
}

pub(crate) fn extract_page_size_from_metadata(metadata: &Metadata) -> Option<String> {
    let base = extract_string_from_metadata(metadata, &["size", "paper", "page"])?;
    let orientation = extract_string_from_metadata(metadata, &["orientation"]);
    let combined = match orientation
        .as_deref()
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some(orient @ ("landscape" | "portrait"))
            if !base.to_ascii_lowercase().contains("landscape")
                && !base.to_ascii_lowercase().contains("portrait") =>
        {
            format!("{base} {orient}")
        }
        _ => base,
    };
    sanitize_css_page_value(&combined)
}

pub(crate) fn extract_page_margin_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["margins", "margin"] {
        let Some(value) = metadata.values.get(key) else {
            continue;
        };
        if let Some(s) = value.as_str()
            && let Some(clean) = sanitize_css_page_value(s)
        {
            return Some(clean);
        }
        if let Some(obj) = value.as_object() {
            let pick = |side: &str, fallback: &str| -> Option<String> {
                match obj.get(side) {
                    Some(v) => v.as_str().and_then(sanitize_css_page_value),
                    None => Some(fallback.to_owned()),
                }
            };
            let has_any = ["top", "right", "bottom", "left"]
                .iter()
                .any(|side| obj.contains_key(*side));
            if has_any
                && let (Some(t), Some(r), Some(b), Some(l)) = (
                    pick("top", "18mm"),
                    pick("right", "16mm"),
                    pick("bottom", "18mm"),
                    pick("left", "16mm"),
                )
            {
                let combined = format!("{t} {r} {b} {l}");
                return sanitize_css_page_value(&combined);
            }
        }
    }
    None
}

pub(crate) fn extract_writing_mode_from_metadata(metadata: &Metadata) -> Option<WritingMode> {
    let raw = extract_string_from_metadata(
        metadata,
        &[
            "writing_mode",
            "writing-mode",
            "direction",
            "text_direction",
        ],
    )?;
    match raw.to_ascii_lowercase().as_str() {
        "vertical" | "vertical-rl" | "tategaki" | "rl" | "tb-rl" => Some(WritingMode::Vertical),
        "horizontal" | "horizontal-tb" | "yokogaki" | "lr" | "lr-tb" => {
            Some(WritingMode::Horizontal)
        }
        _ => None,
    }
}

impl StandaloneOptions {
    /// Build [`StandaloneOptions`] initialized from front matter [`Metadata`].
    pub fn from_metadata(metadata: &Metadata) -> Self {
        let mut options = Self::default();
        options.apply_metadata(metadata);
        options
    }

    /// Populate unset or default fields from document front matter [`Metadata`].
    ///
    /// Explicit values already set on `self` take precedence over front matter.
    pub fn apply_metadata(&mut self, metadata: &Metadata) {
        if self.title.is_none() {
            self.title = extract_string_from_metadata(metadata, &["title"]);
        }
        if self.lang.is_none() {
            self.lang = extract_string_from_metadata(metadata, &["lang"]);
        }
        if self.page_size.is_none() {
            self.page_size = extract_page_size_from_metadata(metadata);
        }
        if self.page_margin.is_none() {
            self.page_margin = extract_page_margin_from_metadata(metadata);
        }
        if self.writing_mode == WritingMode::Horizontal
            && let Some(mode) = extract_writing_mode_from_metadata(metadata)
        {
            self.writing_mode = mode;
        }
    }
}

/// Render a Markdown document into a complete standalone HTML5 document with embedded CSS.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{RenderOptions, StandaloneOptions, render_standalone};
///
/// let html = render_standalone(
///     "# Release Notes\n\nBody text.\n",
///     &RenderOptions::default(),
///     None,
///     &StandaloneOptions::default(),
/// )?;
/// assert!(html.starts_with("<!DOCTYPE html>"));
/// assert!(html.contains("<title>Release Notes</title>"));
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn render_standalone(
    source: &str,
    options: &RenderOptions,
    theme: Option<&Theme>,
    standalone: &StandaloneOptions,
) -> Result<String, MetadataError> {
    Renderer::with_options(options)
        .theme_opt(theme)
        .render_standalone(source, standalone)
}

/// Wrap an already rendered [`Document`] (and optional [`ThemeStylesheet`]) into a standalone HTML5 page.
pub fn standalone_html_from_document(
    document: &Document,
    stylesheet: Option<&ThemeStylesheet>,
    standalone: &StandaloneOptions,
) -> String {
    standalone_html_parts(
        &document.html,
        document.metadata.as_ref(),
        &document.headings,
        &document.fences,
        stylesheet.map(|s| s.css.as_str()),
        standalone,
    )
}

pub(crate) fn standalone_html_parts(
    html: &str,
    metadata: Option<&Metadata>,
    headings: &[Heading],
    fences: &[crate::Fence],
    theme_css: Option<&str>,
    standalone: &StandaloneOptions,
) -> String {
    let explicit_title = standalone
        .title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            metadata
                .and_then(|m| m.values.get("title"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        });
    let has_explicit_title = explicit_title.is_some();
    let title = explicit_title
        .or_else(|| {
            headings
                .first()
                .map(|h| h.text.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("Document");

    let lang = standalone
        .lang
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            metadata
                .and_then(|m| m.values.get("lang"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| {
            if crate::util::has_japanese(title) || crate::util::has_japanese(html) {
                "ja"
            } else {
                "en"
            }
        });

    let body_override = theme_css.and_then(|css_text| {
        if let Some((light_part, dark_part)) =
            css_text.split_once("@media (prefers-color-scheme: dark)")
        {
            let mut css = String::new();
            let light_decls = body_color_decls(light_part);
            if light_decls.is_empty() {
                css.push_str("body { color-scheme: light dark; }\n");
            } else {
                css.push_str("body { color-scheme: light dark; ");
                css.push_str(&light_decls);
                css.push_str("}\n");
            }
            let dark_decls = body_color_decls(dark_part);
            if !dark_decls.is_empty() {
                css.push_str("@media (prefers-color-scheme: dark) {\n  html:not([data-theme=\"light\"]) body:not([data-theme=\"light\"]) { ");
                css.push_str(&dark_decls);
                css.push_str("}\n}\n");
                css.push_str("html[data-theme=\"dark\"] body:not([data-theme=\"light\"]), body[data-theme=\"dark\"] { ");
                css.push_str(&dark_decls);
                css.push_str("}\n");
            }
            Some(css)
        } else {
            let decls = body_color_decls(css_text);
            (!decls.is_empty()).then(|| format!("body {{ {decls}}}\n"))
        }
    });

    let has_inline_footnotes = html.contains("class=\"footnote\"");
    let print_css = if standalone.print_styles {
        build_paged_media_css(standalone, lang, has_inline_footnotes)
    } else {
        String::new()
    };

    let mut css = String::with_capacity(
        if standalone.embed_base_css {
            BASE_CSS.len() + 32
        } else {
            0
        } + if standalone.layout_styles {
            STANDALONE_LAYOUT_CSS.len()
        } else {
            0
        } + print_css.len()
            + theme_css.map_or(0, str::len)
            + body_override.as_ref().map_or(0, String::len)
            + 16,
    );
    if standalone.embed_base_css {
        if standalone.css_layer {
            css.push_str("@layer sorane-base {\n");
            css.push_str(BASE_CSS);
            if !css.ends_with('\n') {
                css.push('\n');
            }
            css.push_str("}\n");
        } else {
            css.push_str(BASE_CSS);
            if !css.ends_with('\n') {
                css.push('\n');
            }
        }
    }
    if standalone.layout_styles {
        css.push_str(STANDALONE_LAYOUT_CSS);
    }
    if let Some(theme_css) = theme_css {
        // Escape </style sequences so caller-provided CSS cannot close the enclosing <style> element.
        let bytes = theme_css.as_bytes();
        let mut cursor = 0;
        while let Some(rel) = bytes[cursor..]
            .windows(7)
            .position(|window| window.eq_ignore_ascii_case(b"</style"))
        {
            let hit = cursor + rel;
            css.push_str(&theme_css[cursor..hit]);
            css.push_str("\\3c ");
            cursor = hit + 1;
        }
        css.push_str(&theme_css[cursor..]);
        if !css.ends_with('\n') {
            css.push('\n');
        }
    }
    if standalone.layout_styles
        && let Some(body_css) = body_override
    {
        css.push_str(&body_css);
    }
    if !print_css.is_empty() {
        css.push_str(&print_css);
    }

    let json_ld_scripts = if standalone.embed_json_ld {
        crate::json_ld_embed::build_standalone_json_ld_scripts(
            title,
            lang,
            metadata,
            headings,
            fences,
            has_explicit_title,
        )
    } else {
        String::new()
    };

    let mut meta_tags = format!(
        "<meta name=\"dcterms.language\" content=\"{}\">\n",
        escape(lang)
    );
    if let Some(meta) = metadata {
        for (src_key, meta_name) in [
            ("description", "description"),
            ("summary", "description"),
            ("author", "author"),
            ("date", "dcterms.issued"),
            ("issued", "dcterms.issued"),
            ("updated", "dcterms.modified"),
            ("modified", "dcterms.modified"),
        ] {
            if let Some(val) = meta
                .values
                .get(src_key)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let marker = format!("name=\"{meta_name}\"");
                if !meta_tags.contains(&marker) {
                    meta_tags.push_str(&format!(
                        "<meta name=\"{meta_name}\" content=\"{}\">\n",
                        escape(val)
                    ));
                }
            }
        }
    }
    let mut link_tags = String::new();
    for href in &standalone.stylesheets {
        let trimmed = href.trim();
        if !trimmed.is_empty() && crate::inline::safe_url(trimmed, false) {
            link_tags.push_str(&format!(
                "<link rel=\"stylesheet\" href=\"{}\">\n",
                escape(trimmed)
            ));
        }
    }
    let style_block = if css.is_empty() {
        String::new()
    } else {
        format!("<style>\n{css}</style>\n")
    };
    let html_class = match standalone.writing_mode {
        WritingMode::Horizontal => "",
        WritingMode::Vertical => " class=\"sorane-vertical\"",
    };
    let title_page_html = if standalone.include_title_page {
        build_title_page_html(title, metadata)
    } else {
        String::new()
    };
    let skip_label = if lang.to_ascii_lowercase().starts_with("ja") {
        "本文へスキップ"
    } else {
        "Skip to main content"
    };

    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\"{html_class}>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n{}<title>{}</title>\n{}{}{}</head>\n<body>\n<a class=\"sorane-skip-link\" href=\"#sorane-main-content\">{}</a>\n<main class=\"sorane-document\">\n<div id=\"sorane-main-content\" tabindex=\"-1\"></div>\n{}{}</main>\n</body>\n</html>\n",
        escape(lang),
        meta_tags,
        escape(title),
        json_ld_scripts,
        link_tags,
        style_block,
        skip_label,
        title_page_html,
        html
    )
}

fn build_title_page_html(title: &str, metadata: Option<&Metadata>) -> String {
    let mut out = String::from("<section class=\"sorane-titlepage\" role=\"doc-titlepage\">\n");
    out.push_str(&format!("<h1>{}</h1>\n", escape(title)));
    if let Some(meta) = metadata {
        if let Some(subtitle) = meta
            .values
            .get("subtitle")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            out.push_str(&format!(
                "<p class=\"sorane-titlepage-subtitle\">{}</p>\n",
                escape(subtitle)
            ));
        }
        let mut meta_lines = Vec::new();
        for key in ["author", "date", "issued", "version"] {
            if let Some(val) = meta
                .values
                .get(key)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if key == "issued" && meta.values.contains_key("date") {
                    continue;
                }
                meta_lines.push(format!("<p>{}</p>", escape(val)));
            }
        }
        if !meta_lines.is_empty() {
            out.push_str("<div class=\"sorane-titlepage-meta\">\n");
            for line in meta_lines {
                out.push_str(&line);
                out.push('\n');
            }
            out.push_str("</div>\n");
        }
    }
    out.push_str("</section>\n");
    out
}

fn body_color_decls(theme_css: &str) -> String {
    let surface =
        extract_theme_var(theme_css, "--sm-surface").and_then(crate::theme::color_literal);
    let text = extract_theme_var(theme_css, "--sm-text").and_then(crate::theme::color_literal);
    let mut decls = String::new();
    if let Some(bg) = surface {
        decls.push_str("background: ");
        decls.push_str(&bg);
        decls.push_str("; ");
    }
    if let Some(fg) = text {
        decls.push_str("color: ");
        decls.push_str(&fg);
        decls.push_str("; ");
    }
    decls
}

fn extract_theme_var<'a>(theme_css: &'a str, name: &str) -> Option<&'a str> {
    theme_css.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(name)?.trim_start();
        let value = rest.strip_prefix(':')?.trim();
        Some(value.trim_end_matches(';').trim()).filter(|v| !v.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_html_parts_neutralizes_style_breakout() {
        let html = standalone_html_parts(
            "<p>ok</p>",
            None,
            &[],
            &[],
            Some("body{color:red}</style><script>alert(1)</script></STYLE >"),
            &StandaloneOptions::default(),
        );
        let lower = html.to_ascii_lowercase();
        assert_eq!(lower.matches("</style").count(), 1, "{html}");
        assert!(html.contains("\\3c /style"), "{html}");
        let after_style = lower.split_once("</style>").unwrap().1;
        assert!(!after_style.contains("<script"), "{html}");
    }
}

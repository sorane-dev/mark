// SPDX-License-Identifier: MIT OR Apache-2.0

//! Resolved Markdown and standalone printable HTML export targets.

mod metadata;
mod paged_css;
mod standalone;

use serde::Deserialize;

use crate::{
    Document, Metadata, MetadataError, RenderOptions, Renderer, Theme, ThemeStylesheet,
    publication, select_body,
};

pub(crate) use self::metadata::*;
pub use self::paged_css::build_paged_media_css;
pub(crate) use self::paged_css::{build_section_paged_media_css, sanitize_css_page_value};
pub(crate) use self::standalone::standalone_html_parts;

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
    let expanded = publication::expand_front_matter_text(fm, metadata.as_ref(), &options.vars)?;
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

use crate::util::default_true;

fn default_heading_number_depth() -> u8 {
    3
}

/// Chapter-level publication metadata extracted from front matter (`matter`, `numbered`, `toc`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, serde::Serialize)]
pub struct ChapterPublicationMeta {
    /// Book division (`"front"`, `"main"`, `"appendix"`, `"back"`).
    pub matter: Option<String>,
    /// Whether headings in this chapter are numbered (`None` = inherit from `matter`).
    pub numbered: Option<bool>,
    /// Whether this chapter appears in generated TOCs (`None` = default `true`, except covers/colophons).
    pub toc: Option<bool>,
}

fn parse_bool_meta_value(value: &serde_json::Value) -> Option<bool> {
    if let Some(b) = value.as_bool() {
        return Some(b);
    }
    match value
        .as_str()
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
    {
        Some("true" | "yes" | "1") => Some(true),
        Some("false" | "no" | "0") => Some(false),
        _ => None,
    }
}

/// Extract sanitized chapter-level publication metadata (`matter`, `numbered`, `toc`) from front matter.
pub fn extract_chapter_publication_meta(metadata: &Metadata) -> ChapterPublicationMeta {
    let matter = metadata
        .values
        .get("matter")
        .and_then(|v| v.as_str())
        .and_then(|raw| match raw.trim().to_ascii_lowercase().as_str() {
            "front" => Some("front".to_owned()),
            "main" => Some("main".to_owned()),
            "appendix" => Some("appendix".to_owned()),
            "back" => Some("back".to_owned()),
            _ => None,
        });
    let numbered = metadata
        .values
        .get("numbered")
        .and_then(parse_bool_meta_value);
    let toc = metadata.values.get("toc").and_then(parse_bool_meta_value);
    ChapterPublicationMeta {
        matter,
        numbered,
        toc,
    }
}

/// Writing direction for standalone HTML and publication exports.
#[derive(Clone, Copy, Debug, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum WritingMode {
    /// Standard left-to-right horizontal layout (default).
    #[serde(alias = "horizontal-tb")]
    #[default]
    Horizontal,
    /// Japanese vertical right-to-left layout (`writing-mode: vertical-rl`).
    #[serde(alias = "vertical-rl")]
    Vertical,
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
    /// Multi-column layout count (`2..=6` emits `column-count` on `.sorane-document` in `@media print`).
    pub columns: Option<u8>,
    /// Emit `column-rule: 0.5pt solid #888;` when `columns >= 2`.
    pub column_separator: bool,
    /// Custom running header text for `@top-left` (and `@top-right` in spread mode).
    pub header: Option<String>,
    /// Custom running footer text (supports `{page}` / `{pages}` placeholders, or plain text with page counter).
    pub footer: Option<String>,
    /// Page watermark text rendered as a Base64 Data URI SVG on `@page` `background-image`.
    pub watermark: Option<String>,
    /// Sensitivity / classification label (`機密区分` / `sensitivity` / `tlp`).
    pub classification: Option<String>,
    /// Primary body font family (`font` / `font_family`).
    pub font_family: Option<String>,
    /// East Asian / CJK fallback font family (`east_asian_font`).
    pub east_asian_font: Option<String>,
    /// Base body font size (e.g. `"10.5pt"`).
    pub font_size: Option<String>,
    /// Body line height / line pitch (e.g. `"1.65"` or `"18pt"`).
    pub line_height: Option<String>,
    /// Optional page grid preset or label (`page_grid`).
    pub page_grid: Option<String>,
    /// Optional Japanese composition profile.
    pub typesetting: Option<crate::typesetting::Settings>,
    /// Paragraph first-line indentation (`indent_paragraphs`, e.g. `"1em"`).
    pub indent_paragraphs: Option<String>,
    /// Paragraph hanging indentation (`hanging_indent`, e.g. `"1.5em"`).
    pub hanging_indent: Option<String>,
    /// Assign `.sorane-titlepage` to a dedicated `@page cover` with TLP markings when configured.
    pub cover_page: bool,
    /// Optional design system preset identifier (`design_system`).
    pub design_system: Option<String>,
    /// Emit automatic CSS Counters heading numbering rules inside `@layer sorane-base`.
    #[serde(default)]
    pub heading_numbers: bool,
    /// Maximum heading level (`0..=6`) numbered when `heading_numbers = true` (default `3`).
    #[serde(default = "default_heading_number_depth")]
    pub heading_number_depth: u8,
    /// Heading numbering preset (`auto`, `chapter-ja`, `chapter-ja-kanji`, `chapter-en`, `decimal`, `decimal-dot`).
    pub heading_number_style: Option<String>,
    /// CSS Counter Style name used for chapter (`h1`) numbers.
    pub chapter_counter_style: Option<String>,
    /// CSS Counter Style name used for appendix chapter numbers (default `upper-alpha`).
    pub appendix_counter_style: Option<String>,
    /// Number `front` matter pages in `lower-roman` and reset `page` to `1` at `main` matter start.
    #[serde(default)]
    pub frontmatter_roman_pages: bool,
    /// Optional prepress, bleed/marks, and imposition configuration aligned with `sorane-typeset`.
    #[serde(default)]
    pub prepress: Option<crate::PrepressConfig>,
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
            columns: None,
            column_separator: false,
            header: None,
            footer: None,
            watermark: None,
            classification: None,
            font_family: None,
            east_asian_font: None,
            font_size: None,
            line_height: None,
            page_grid: None,
            typesetting: None,
            indent_paragraphs: None,
            hanging_indent: None,
            cover_page: false,
            design_system: None,
            heading_numbers: false,
            heading_number_depth: default_heading_number_depth(),
            heading_number_style: None,
            chapter_counter_style: None,
            appendix_counter_style: None,
            frontmatter_roman_pages: false,
            prepress: None,
        }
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
        if self.columns.is_none() {
            self.columns = extract_columns_from_metadata(metadata);
        }
        if !self.column_separator
            && let Some(sep) = extract_column_separator_from_metadata(metadata)
        {
            self.column_separator = sep;
        }
        if self.header.is_none() {
            self.header = extract_header_from_metadata(metadata);
        }
        if self.footer.is_none() {
            self.footer = extract_footer_from_metadata(metadata);
        }
        if self.watermark.is_none() {
            self.watermark = extract_watermark_from_metadata(metadata);
        }
        if self.classification.is_none() {
            self.classification = extract_classification_from_metadata(metadata);
        }
        if !self.spread
            && let Some(spread) = extract_spread_from_metadata(metadata)
        {
            self.spread = spread;
        }
        if self.design_system.is_none() {
            self.design_system = extract_design_system_from_metadata(metadata);
        }
        if self.font_family.is_none() {
            self.font_family = extract_font_family_from_metadata(metadata);
        }
        if self.east_asian_font.is_none() {
            self.east_asian_font = extract_east_asian_font_from_metadata(metadata);
        }
        if self.font_size.is_none() {
            self.font_size = extract_font_size_from_metadata(metadata);
        }
        if self.page_grid.is_none()
            && let Some((label, _)) = extract_page_grid_from_metadata(metadata)
        {
            self.page_grid = Some(label);
        }
        if self.line_height.is_none() {
            self.line_height = extract_line_height_from_metadata(metadata);
        }
        if self.indent_paragraphs.is_none() {
            self.indent_paragraphs = extract_indent_paragraphs_from_metadata(metadata);
        }
        if self.hanging_indent.is_none() {
            self.hanging_indent = extract_hanging_indent_from_metadata(metadata);
        }
        if !self.cover_page && extract_cover_from_metadata(metadata) == Some(true) {
            self.include_title_page = true;
            self.cover_page = true;
        }
        if self.typesetting.is_none() {
            self.typesetting = crate::typesetting::Settings::from_metadata(metadata)
                .ok()
                .flatten();
        }
        if !self.heading_numbers
            && let Some(val) = metadata
                .values
                .get("heading_numbers")
                .and_then(parse_bool_meta_value)
        {
            self.heading_numbers = val;
        }
        if self.heading_number_depth == default_heading_number_depth()
            && let Some(depth) = metadata
                .values
                .get("heading_number_depth")
                .and_then(|v| v.as_u64())
                .filter(|&n| n <= 6)
        {
            self.heading_number_depth = depth as u8;
        }
        if self.heading_number_style.is_none() {
            self.heading_number_style =
                extract_string_from_metadata(metadata, &["heading_number_style"]);
        }
        if self.chapter_counter_style.is_none() {
            self.chapter_counter_style =
                extract_string_from_metadata(metadata, &["chapter_counter_style"]);
        }
        if self.appendix_counter_style.is_none() {
            self.appendix_counter_style =
                extract_string_from_metadata(metadata, &["appendix_counter_style"]);
        }
        if !self.frontmatter_roman_pages
            && let Some(val) = metadata
                .values
                .get("frontmatter_roman_pages")
                .and_then(parse_bool_meta_value)
        {
            self.frontmatter_roman_pages = val;
        }
        if self.prepress.is_none() {
            if let Some(val) = metadata.values.get("prepress")
                && let Ok(parsed) = serde_json::from_value::<crate::PrepressConfig>(val.clone())
            {
                self.prepress = Some(parsed);
            } else {
                let bleed = extract_string_from_metadata(metadata, &["bleed"]);
                let marks = extract_string_from_metadata(metadata, &["marks"]);
                if bleed.is_some() || marks.is_some() {
                    self.prepress = Some(crate::PrepressConfig {
                        bleed,
                        marks,
                        ..crate::PrepressConfig::default()
                    });
                }
            }
        }
        self.apply_design_system_defaults();
    }

    fn apply_design_system_defaults(&mut self) {
        let Some(ds) = self.design_system.as_deref() else {
            return;
        };
        let lower = ds.to_ascii_lowercase();
        let (margin, fs, lh, indent) = match lower.as_str() {
            "gov" | "government" | "digital-agency" => {
                (Some("25mm 20mm"), Some("10.5pt"), Some("1.6"), None)
            }
            "academic" | "paper" => (None, Some("10pt"), Some("1.5"), Some("1em")),
            "book" | "novel" | "bunko" => (None, Some("10.5pt"), Some("1.75"), Some("1em")),
            "common" | "modern" | "minimal" => (None, Some("10.5pt"), Some("1.65"), None),
            _ => return,
        };
        if self.page_margin.is_none()
            && let Some(m) = margin
        {
            self.page_margin = Some(m.to_owned());
        }
        if self.font_size.is_none()
            && let Some(f) = fs
        {
            self.font_size = Some(f.to_owned());
        }
        if self.line_height.is_none()
            && let Some(l) = lh
        {
            self.line_height = Some(l.to_owned());
        }
        if self.indent_paragraphs.is_none()
            && self.hanging_indent.is_none()
            && let Some(i) = indent
        {
            self.indent_paragraphs = Some(i.to_owned());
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

    #[test]
    fn paged_media_css_keeps_document_transparent_for_watermark() {
        let opts = StandaloneOptions {
            watermark: Some("DRAFT".to_owned()),
            ..StandaloneOptions::default()
        };
        let css = build_paged_media_css(&opts, "ja", false);
        assert!(
            css.contains("background: transparent; color: #000;"),
            "{css}"
        );
        assert!(
            css.contains(
                ".sorane-document, .sorane-document > div { background-color: transparent; }"
            ),
            "{css}"
        );
    }
}

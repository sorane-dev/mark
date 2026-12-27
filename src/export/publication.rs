// SPDX-License-Identifier: MIT OR Apache-2.0

//! Vivliostyle and W3C Web Publication Manifest export helpers.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{BASE_CSS, StandaloneOptions, WritingMode, build_paged_media_css, inline::escape};

fn default_true() -> bool {
    true
}

/// Configuration for `[publication]` in `sorane-mark.toml` and Vivliostyle / WebPub exports.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct PublicationConfig {
    /// Publication title.
    pub title: Option<String>,
    /// Author or issuing organization.
    pub author: Option<String>,
    /// BCP 47 language tag (e.g. `"ja"`, `"en"`).
    pub lang: Option<String>,
    /// CSS `@page` size (e.g. `"A4"`, `"B5"`, `"A5"`).
    pub size: Option<String>,
    /// CSS `@page` margin (e.g. `"18mm 16mm"`, `"20mm"`).
    pub margin: Option<String>,
    /// Reading/writing direction (`"horizontal"` or `"vertical"`).
    pub writing_mode: WritingMode,
    /// Optional theme YAML path or Vivliostyle theme package name.
    pub theme: Option<String>,
    /// Ordered list of chapter/source paths relative to the project root.
    pub entries: Vec<String>,
    /// Generate a standalone `toc.html` navigation document for multi-entry publications.
    #[serde(default = "default_true")]
    pub toc: bool,
    /// Heading label for the generated `toc.html`.
    pub toc_title: Option<String>,
    /// Output filename (e.g. `"book.pdf"`) written to `vivliostyle.config.js`.
    pub output: Option<String>,
    /// Emit asymmetric `:left` / `:right` spread page margin boxes.
    pub spread: bool,
    /// Render footnotes inline as CSS Paged Media footnotes (`float: footnote`).
    #[serde(default = "default_true")]
    pub inline_footnotes: bool,
    /// Wrap headings in nested `<section>` elements with DPUB-ARIA roles.
    #[serde(default = "default_true")]
    pub sectionize: bool,
    /// Allow a strict, XSS-safe subset of raw HTML tags and attributes in chapter Markdown.
    #[serde(default)]
    pub allow_safe_html: bool,
    /// Emit `target-counter(attr(href url), page)` rules for TOC and cross-references.
    #[serde(default = "default_true")]
    pub target_counter_pages: bool,
}

impl Default for PublicationConfig {
    fn default() -> Self {
        Self {
            title: None,
            author: None,
            lang: None,
            size: None,
            margin: None,
            writing_mode: WritingMode::Horizontal,
            theme: None,
            entries: Vec::new(),
            toc: true,
            toc_title: None,
            output: None,
            spread: false,
            inline_footnotes: true,
            sectionize: true,
            allow_safe_html: false,
            target_counter_pages: true,
        }
    }
}

impl PublicationConfig {
    /// Populate unset or default publication fields from document front matter [`crate::Metadata`].
    ///
    /// Explicit values already configured on `self` take precedence over front matter.
    pub fn apply_metadata(&mut self, metadata: &crate::Metadata) {
        if self.title.is_none() {
            self.title = crate::export::output::extract_string_from_metadata(metadata, &["title"]);
        }
        if self.author.is_none() {
            self.author =
                crate::export::output::extract_string_from_metadata(metadata, &["author"]);
        }
        if self.lang.is_none() {
            self.lang = crate::export::output::extract_string_from_metadata(metadata, &["lang"]);
        }
        if self.size.is_none() {
            self.size = crate::export::output::extract_page_size_from_metadata(metadata);
        }
        if self.margin.is_none() {
            self.margin = crate::export::output::extract_page_margin_from_metadata(metadata);
        }
        if self.writing_mode == WritingMode::Horizontal
            && let Some(mode) = crate::export::output::extract_writing_mode_from_metadata(metadata)
        {
            self.writing_mode = mode;
        }
    }
}

/// One ordered HTML reading-order entry in a generated publication.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct PublicationEntry {
    /// Relative URL/path of the rendered HTML file inside the output directory.
    pub url: String,
    /// Display title for the entry.
    pub title: String,
    /// Optional Web Publication link relation (e.g. `"contents"`).
    pub rel: Option<String>,
}

/// Build a W3C / Vivliostyle Web Publication Manifest (`publication.json`).
pub fn generate_webpub_manifest(
    config: &PublicationConfig,
    entries: &[PublicationEntry],
    resources: &[String],
) -> Value {
    let mut map = Map::new();
    map.insert(
        "@context".to_owned(),
        json!(["https://schema.org", "https://www.w3.org/ns/pub-context"]),
    );
    map.insert("type".to_owned(), json!("Book"));
    map.insert(
        "conformsTo".to_owned(),
        json!("https://github.com/vivliostyle/vivliostyle-cli"),
    );
    if let Some(title) = config
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("name".to_owned(), json!(title));
    }
    if let Some(author) = config
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("author".to_owned(), json!(author));
    }
    if let Some(lang) = config
        .lang
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        map.insert("inLanguage".to_owned(), json!(lang));
    }
    let progression = match config.writing_mode {
        WritingMode::Horizontal => "ltr",
        WritingMode::Vertical => "rtl",
    };
    map.insert("readingProgression".to_owned(), json!(progression));

    let reading_order: Vec<Value> = entries
        .iter()
        .map(|entry| {
            let mut item = Map::new();
            item.insert("url".to_owned(), json!(entry.url));
            item.insert("name".to_owned(), json!(entry.title));
            if let Some(rel) = entry.rel.as_deref().filter(|s| !s.is_empty()) {
                item.insert("rel".to_owned(), json!(rel));
            }
            Value::Object(item)
        })
        .collect();
    map.insert("readingOrder".to_owned(), Value::Array(reading_order));

    let res: Vec<Value> = resources.iter().map(|url| json!({ "url": url })).collect();
    map.insert("resources".to_owned(), Value::Array(res));

    Value::Object(map)
}

/// Build a `vivliostyle.config.js` module string matching the exported publication files.
pub fn generate_vivliostyle_config(
    config: &PublicationConfig,
    entries: &[PublicationEntry],
    shared_css: Option<&str>,
) -> String {
    let mut cfg = Map::new();
    if let Some(title) = config
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.insert("title".to_owned(), json!(title));
    }
    if let Some(author) = config
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.insert("author".to_owned(), json!(author));
    }
    if let Some(lang) = config
        .lang
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.insert("language".to_owned(), json!(lang));
    }
    if let Some(size) = config
        .size
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.insert("size".to_owned(), json!(size));
    }
    if let Some(css) = shared_css.map(str::trim).filter(|s| !s.is_empty()) {
        cfg.insert("theme".to_owned(), json!(css));
    }
    let entry_items: Vec<Value> = entries
        .iter()
        .map(|entry| {
            if let Some(rel) = entry.rel.as_deref().filter(|s| !s.is_empty()) {
                json!({
                    "path": entry.url,
                    "title": entry.title,
                    "rel": rel,
                })
            } else {
                json!({
                    "path": entry.url,
                    "title": entry.title,
                })
            }
        })
        .collect();
    cfg.insert("entry".to_owned(), Value::Array(entry_items));
    if let Some(output) = config
        .output
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.insert("output".to_owned(), json!(output));
    }
    if config.toc && !entries.iter().any(|e| e.rel.as_deref() == Some("contents")) {
        cfg.insert("toc".to_owned(), json!(true));
    }
    let serialized =
        serde_json::to_string_pretty(&Value::Object(cfg)).unwrap_or_else(|_| "{}".to_owned());
    format!("// Generated by sorane-render\nmodule.exports = {serialized};\n")
}

/// Build a standalone HTML5 navigation document (`toc.html`) with `role="doc-toc"`.
pub fn generate_toc_html(
    title: &str,
    lang: &str,
    entries: &[PublicationEntry],
    stylesheets: &[String],
    writing_mode: WritingMode,
) -> String {
    let html_class = match writing_mode {
        WritingMode::Horizontal => "",
        WritingMode::Vertical => " class=\"sorane-vertical\"",
    };
    let mut links = String::new();
    for href in stylesheets {
        let trimmed = href.trim();
        if !trimmed.is_empty() && crate::inline::safe_url(trimmed, false) {
            links.push_str(&format!(
                "<link rel=\"stylesheet\" href=\"{}\">\n",
                escape(trimmed)
            ));
        }
    }
    let mut items = String::new();
    for entry in entries {
        if entry.rel.as_deref() == Some("contents") {
            continue;
        }
        let href = entry.url.trim();
        if !crate::inline::safe_url(href, false) {
            continue;
        }
        items.push_str(&format!(
            "<li><a href=\"{}\">{}</a></li>\n",
            escape(href),
            escape(&entry.title)
        ));
    }
    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\"{html_class}>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n{links}</head>\n<body>\n<main class=\"sorane-document\">\n<nav id=\"toc\" role=\"doc-toc\">\n<h1>{}</h1>\n<ol>\n{items}</ol>\n</nav>\n</main>\n</body>\n</html>\n",
        escape(lang),
        escape(title),
        escape(title),
    )
}

/// Build a shared stylesheet (`sorane-mark.css`) for multi-chapter publications.
///
/// Wraps `BASE_CSS` inside `@layer sorane-base` so downstream Vivliostyle themes
/// can override defaults cleanly, then appends optional theme CSS and paged-media rules.
pub fn build_shared_publication_css(
    theme_css: Option<&str>,
    standalone: &StandaloneOptions,
    lang: &str,
) -> String {
    let mut css = String::with_capacity(BASE_CSS.len() + theme_css.map_or(0, str::len) + 2048);
    css.push_str("@layer sorane-base {\n");
    css.push_str(BASE_CSS);
    if !css.ends_with('\n') {
        css.push('\n');
    }
    css.push_str("}\n");
    if let Some(theme) = theme_css {
        css.push_str(theme);
        if !css.ends_with('\n') {
            css.push('\n');
        }
    }
    let print_css = build_paged_media_css(standalone, lang, standalone.paged_footnotes_css);
    css.push_str(&print_css);
    if !css.ends_with('\n') {
        css.push('\n');
    }
    css
}

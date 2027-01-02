// SPDX-License-Identifier: MIT OR Apache-2.0

//! Vivliostyle and W3C Web Publication Manifest export helpers.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{BASE_CSS, StandaloneOptions, WritingMode, build_paged_media_css, inline::escape};

use crate::util::default_true;

fn default_toc_depth() -> u8 {
    2
}

fn default_heading_number_depth() -> u8 {
    3
}

/// Prepress, PDF/X-4 / PDF/A, and imposition settings aligned with `sorane-typeset`.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct PrepressConfig {
    /// CSS `@page` bleed width (e.g. `"3mm"`, `"8.5pt"`).
    pub bleed: Option<String>,
    /// CSS `@page` printer marks (e.g. `"crop"`, `"cross"`, `"crop cross"`, `"none"`).
    pub marks: Option<String>,
    /// Print mark convention (`"western"` or `"japanese"`).
    pub marks_style: Option<String>,
    /// Sheetfed imposition mode (`"none"`, `"spread"`, `"booklet"`).
    pub imposition: Option<String>,
    /// Physical binding edge (`"left"` or `"right"`).
    pub binding: Option<String>,
    /// Pages per signature for booklet imposition (折り丁).
    pub signature_pages: Option<u16>,
    /// Emit stepped spine collation marks (背丁).
    #[serde(default)]
    pub collation_marks: bool,
    /// Emit print color bars.
    #[serde(default)]
    pub color_bars: bool,
    /// Emit page slug/info lines outside trim box.
    #[serde(default)]
    pub page_info: bool,
    /// Target PDF standard (`"pdfa-2b"`, `"pdfa-3b"`, `"pdfa-4"`, `"pdfx-4"`, `"pdfx-6"`, `"pdfua-1"`).
    pub pdf_standard: Option<String>,
    /// Path or identifier of CMYK ICC OutputIntent profile.
    pub cmyk_profile: Option<String>,
    /// Human-readable OutputIntent condition name.
    pub output_intent_name: Option<String>,
    /// Convert RGB paints to CMYK during prepress export.
    #[serde(default)]
    pub convert_rgb_to_cmyk: bool,
    /// Overprint black body text in PDF/X workflows.
    #[serde(default)]
    pub overprint_black_text: bool,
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
    /// Maximum heading level (`1..=6`) included in the generated `toc.html` (default `2`).
    #[serde(default = "default_toc_depth")]
    pub toc_depth: u8,
    /// Enable automatic CSS Counters heading numbering rules inside `@layer sorane-base`.
    #[serde(default)]
    pub heading_numbers: bool,
    /// Maximum heading level (`0..=6`) numbered when `heading_numbers = true` (default `3`).
    #[serde(default = "default_heading_number_depth")]
    pub heading_number_depth: u8,
    /// Heading numbering preset (`auto`, `chapter-ja`, `chapter-ja-kanji`, `chapter-en`, `decimal`, `decimal-dot`).
    pub heading_number_style: Option<String>,
    /// CSS Counter Style name used for chapter (`h1`) numbers (e.g. `decimal`, `japanese-informal`).
    pub chapter_counter_style: Option<String>,
    /// CSS Counter Style name used for appendix chapter numbers (default `upper-alpha`).
    pub appendix_counter_style: Option<String>,
    /// Number `front` matter pages in `lower-roman` and reset `page` to `1` at `main` matter start.
    #[serde(default)]
    pub frontmatter_roman_pages: bool,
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
    /// Optional prepress, bleed/marks, and imposition configuration aligned with `sorane-typeset`.
    #[serde(default)]
    pub prepress: Option<PrepressConfig>,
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
            toc_depth: default_toc_depth(),
            heading_numbers: false,
            heading_number_depth: default_heading_number_depth(),
            heading_number_style: None,
            chapter_counter_style: None,
            appendix_counter_style: None,
            frontmatter_roman_pages: false,
            output: None,
            spread: false,
            inline_footnotes: true,
            sectionize: true,
            allow_safe_html: false,
            target_counter_pages: true,
            prepress: None,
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
    if let Some(ref prepress) = config.prepress
        && let Ok(val) = serde_json::to_value(prepress)
    {
        map.insert("sorane:prepress".to_owned(), val);
    }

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

/// Special placeholder entry name in `[publication].entries` controlling TOC insertion position.
pub const TOC_ENTRY_PLACEHOLDER: &str = ":toc";

/// One heading included in a multi-level publication table of contents.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct PublicationTocHeading {
    /// Heading level (`1..=6`).
    pub level: u8,
    /// Resolved HTML anchor ID inside the chapter.
    pub id: String,
    /// Plain heading text.
    pub text: String,
}

/// One chapter with its extracted TOC headings and optional matter metadata.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct PublicationTocChapter {
    /// Relative URL/path of the chapter file.
    pub url: String,
    /// Display title fallback when no headings are extracted.
    pub title: String,
    /// Optional WebPub link relation (e.g. `"contents"`).
    pub rel: Option<String>,
    /// Optional book division (`"front"`, `"main"`, `"appendix"`, `"back"`).
    pub matter: Option<String>,
    /// Whether this chapter is included in the TOC (`true` unless explicitly excluded).
    pub include_in_toc: bool,
    /// Document-order headings eligible for the TOC.
    pub headings: Vec<PublicationTocHeading>,
}

fn find_attr_value_ci<'a>(tag_src: &'a str, name: &str) -> Option<(Option<&'a str>, bool)> {
    let bytes = tag_src.as_bytes();
    let mut i = 1;
    while i < bytes.len()
        && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b':')
    {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || matches!(bytes[i], b'>' | b'/') {
            break;
        }
        let ns = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'=' | b'>' | b'/')
        {
            i += 1;
        }
        let attr = &tag_src[ns..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let val = if bytes[i] == b'"' || bytes[i] == b'\'' {
                let q = bytes[i];
                i += 1;
                let vs = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let s = &tag_src[vs..i];
                if i < bytes.len() {
                    i += 1;
                }
                s
            } else {
                let vs = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                &tag_src[vs..i]
            };
            if attr.eq_ignore_ascii_case(name) {
                return Some((Some(val), true));
            }
        } else if attr.eq_ignore_ascii_case(name) {
            return Some((None, true));
        }
    }
    None
}

fn tag_has_class(tag_src: &str, cls: &str) -> bool {
    find_attr_value_ci(tag_src, "class")
        .and_then(|(v, _)| v)
        .is_some_and(|raw| raw.split_whitespace().any(|t| t == cls))
}

fn tag_has_excluded_toc_role(tag_src: &str) -> bool {
    find_attr_value_ci(tag_src, "role")
        .and_then(|(v, _)| v)
        .is_some_and(|r| {
            let low = r.trim().to_ascii_lowercase();
            matches!(low.as_str(), "doc-cover" | "doc-colophon" | "doc-toc")
        })
}

fn is_html_void_tag(tag_lower: &str) -> bool {
    matches!(
        tag_lower,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn find_tag_end_bytes(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

/// Filter rendered chapter headings to those eligible for a table of contents.
///
/// Excludes headings carrying `hidden`, class `no-toc` or `cover`, or enclosed inside
/// `role="doc-cover" | "doc-colophon" | "doc-toc"`.
pub fn extract_toc_headings(html: &str, headings: &[crate::Heading]) -> Vec<PublicationTocHeading> {
    let mut excluded_ids = std::collections::HashSet::new();
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut stack: Vec<(String, bool)> = Vec::new();
    let mut excluded_depth = 0usize;

    while i < bytes.len() {
        let Some(lt_rel) = bytes[i..].iter().position(|&b| b == b'<') else {
            break;
        };
        let lt = i + lt_rel;
        if html[lt..].starts_with("<!--") {
            i = html[lt..].find("-->").map_or(html.len(), |p| lt + p + 3);
            continue;
        }
        let Some(tag_end) = find_tag_end_bytes(bytes, lt) else {
            break;
        };
        let tag_src = &html[lt..tag_end];
        if let Some(rest) = tag_src.strip_prefix("</") {
            let name_end = rest
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != ':')
                .unwrap_or(rest.len());
            let close_name = rest[..name_end].to_ascii_lowercase();
            while let Some((open_name, was_excl)) = stack.pop() {
                if was_excl {
                    excluded_depth = excluded_depth.saturating_sub(1);
                }
                if open_name == close_name {
                    break;
                }
            }
            i = tag_end;
            continue;
        }
        if bytes.get(lt + 1).is_some_and(u8::is_ascii_alphabetic) {
            let name_end = tag_src[1..]
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != ':')
                .map_or(tag_src.len(), |p| 1 + p);
            let tag_lower = tag_src[1..name_end].to_ascii_lowercase();
            let self_closing = tag_src.ends_with("/>") || is_html_void_tag(&tag_lower);
            let is_heading = matches!(tag_lower.as_str(), "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
            if is_heading {
                let is_excl = excluded_depth > 0
                    || find_attr_value_ci(tag_src, "hidden").is_some()
                    || tag_has_class(tag_src, "no-toc")
                    || tag_has_class(tag_src, "cover")
                    || tag_has_excluded_toc_role(tag_src);
                if is_excl && let Some((Some(id_val), _)) = find_attr_value_ci(tag_src, "id") {
                    excluded_ids.insert(id_val.to_owned());
                }
            }
            if !self_closing {
                let excl_container = tag_has_excluded_toc_role(tag_src);
                if excl_container {
                    excluded_depth += 1;
                }
                stack.push((tag_lower, excl_container));
            }
        }
        i = tag_end;
    }

    headings
        .iter()
        .filter(|h| !excluded_ids.contains(&h.id))
        .map(|h| PublicationTocHeading {
            level: h.level,
            id: h.id.clone(),
            text: h.text.clone(),
        })
        .collect()
}

fn scan_html_has_role_or_cover(html: &str, role_target: &str, check_cover_class: bool) -> bool {
    let bytes = html.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(lt_rel) = bytes[i..].iter().position(|&b| b == b'<') else {
            break;
        };
        let lt = i + lt_rel;
        if html[lt..].starts_with("<!--") {
            i = html[lt..].find("-->").map_or(html.len(), |p| lt + p + 3);
            continue;
        }
        let Some(tag_end) = find_tag_end_bytes(bytes, lt) else {
            break;
        };
        let tag_src = &html[lt..tag_end];
        if bytes.get(lt + 1).is_some_and(u8::is_ascii_alphabetic) {
            if let Some((Some(role), _)) = find_attr_value_ci(tag_src, "role")
                && role.trim().eq_ignore_ascii_case(role_target)
            {
                return true;
            }
            if check_cover_class {
                let name_end = tag_src[1..]
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != ':')
                    .map_or(tag_src.len(), |p| 1 + p);
                let tag_lower = tag_src[1..name_end].to_ascii_lowercase();
                if matches!(tag_lower.as_str(), "h1" | "div" | "section")
                    && tag_has_class(tag_src, "cover")
                {
                    return true;
                }
            }
        }
        i = tag_end;
    }
    false
}

/// Return whether a chapter represents a book cover page.
pub fn is_cover_chapter(
    url: &str,
    html: &str,
    meta: &crate::export::output::ChapterPublicationMeta,
) -> bool {
    if scan_html_has_role_or_cover(html, "doc-cover", true) {
        return true;
    }
    if meta.toc != Some(true) {
        let file_name = url.rsplit('/').next().unwrap_or(url);
        let stem = file_name
            .rsplit_once('.')
            .map_or(file_name, |(s, _)| s)
            .to_ascii_lowercase();
        if stem == "cover" {
            return true;
        }
    }
    false
}

/// Return whether a chapter represents a colophon (`role="doc-colophon"`).
pub fn is_colophon_chapter(html: &str) -> bool {
    scan_html_has_role_or_cover(html, "doc-colophon", false)
}

/// Decide whether a chapter should appear in generated multi-chapter TOCs.
pub fn should_include_chapter_in_toc(
    url: &str,
    html: &str,
    meta: &crate::export::output::ChapterPublicationMeta,
) -> bool {
    if let Some(explicit) = meta.toc {
        return explicit;
    }
    !is_cover_chapter(url, html, meta) && !is_colophon_chapter(html)
}

/// Compute the default insertion index for an auto-generated TOC when `":toc"` is absent.
///
/// Places the TOC immediately after any leading excluded chapters (such as a cover page),
/// or at index `0` when all leading chapters are TOC-included.
pub fn find_auto_toc_insert_index(chapters: &[PublicationTocChapter]) -> usize {
    let mut idx = 0;
    while idx < chapters.len() && !chapters[idx].include_in_toc {
        idx += 1;
    }
    if idx == chapters.len() { 0 } else { idx }
}

/// Build a standalone multi-level HTML5 navigation document (`toc.html`) with `role="doc-toc"`.
pub fn generate_publication_toc_html(
    title: &str,
    lang: &str,
    chapters: &[PublicationTocChapter],
    stylesheets: &[String],
    writing_mode: WritingMode,
    toc_depth: u8,
) -> String {
    let depth = toc_depth.clamp(1, 6);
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

    let mut list_html = String::new();
    let mut open_levels: Vec<u8> = Vec::new();
    let mut has_open_li = false;

    for ch in chapters {
        if ch.rel.as_deref() == Some("contents") || !ch.include_in_toc {
            continue;
        }
        let href = ch.url.trim();
        if !crate::inline::safe_url(href, false) {
            continue;
        }
        let matter_attr = ch
            .matter
            .as_deref()
            .filter(|m| matches!(*m, "front" | "main" | "appendix" | "back"))
            .map(|m| format!(" data-matter=\"{m}\""))
            .unwrap_or_default();

        let filtered: Vec<&PublicationTocHeading> =
            ch.headings.iter().filter(|h| h.level <= depth).collect();
        if filtered.is_empty() {
            while let Some(&top) = open_levels.last() {
                if top > 1 {
                    if has_open_li {
                        list_html.push_str("</li>\n");
                        has_open_li = false;
                    }
                    list_html.push_str("</ol>\n");
                    open_levels.pop();
                } else {
                    break;
                }
            }
            if has_open_li {
                list_html.push_str("</li>\n");
            }
            if open_levels.is_empty() {
                open_levels.push(1);
            }
            list_html.push_str(&format!(
                "<li class=\"toc-level-1\"{matter_attr}><a href=\"{}\">{}</a>",
                escape(href),
                escape(&ch.title)
            ));
            has_open_li = true;
            continue;
        }

        for h in filtered {
            let lvl = h.level.clamp(1, 6);
            let target_href = format!("{href}#{}", h.id);
            let li_matter = if lvl == 1 { matter_attr.as_str() } else { "" };

            if let Some(&top) = open_levels.last() {
                if lvl > top {
                    list_html.push_str("\n<ol>\n");
                    open_levels.push(lvl);
                } else {
                    while let Some(&cur) = open_levels.last() {
                        if cur > lvl {
                            if has_open_li {
                                list_html.push_str("</li>\n");
                                has_open_li = false;
                            }
                            list_html.push_str("</ol>\n");
                            open_levels.pop();
                        } else {
                            break;
                        }
                    }
                    if has_open_li {
                        list_html.push_str("</li>\n");
                    }
                    if open_levels.is_empty() || *open_levels.last().unwrap() < lvl {
                        open_levels.push(lvl);
                    }
                }
            } else {
                open_levels.push(lvl);
            }

            list_html.push_str(&format!(
                "<li class=\"toc-level-{lvl}\"{li_matter}><a href=\"{}\">{}</a>",
                escape(&target_href),
                escape(&h.text)
            ));
            has_open_li = true;
        }
    }

    if has_open_li {
        list_html.push_str("</li>\n");
    }
    while open_levels.len() > 1 {
        list_html.push_str("</ol>\n</li>\n");
        open_levels.pop();
    }

    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\"{html_class}>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n{links}</head>\n<body>\n<main class=\"sorane-document\">\n<nav id=\"toc\" role=\"doc-toc\" aria-label=\"{}\">\n<h1 class=\"no-number no-toc\">{}</h1>\n<ol class=\"sorane-toc-list\">\n{list_html}</ol>\n</nav>\n</main>\n</body>\n</html>\n",
        escape(lang),
        escape(title),
        escape(title),
        escape(title),
    )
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

/// A single ordered chapter input for [`render_publication_chapters`].
#[derive(Debug, Clone)]
pub struct PublicationChapter<'a> {
    /// Relative output URL/path for this chapter (e.g. `"ch01.html"`).
    pub url: &'a str,
    /// Markdown source text of this chapter.
    pub source: &'a str,
}

/// Rendered chapter output produced by [`render_publication_chapters`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct RenderedChapter {
    /// Relative output URL/path of this chapter.
    pub url: String,
    /// 1-based chapter index in reading order.
    pub chapter_number: usize,
    /// Rendered HTML with chapter-prefixed labels and cross-chapter links resolved.
    pub html: String,
    /// Map of cross-reference IDs (`fig:...`, `tbl:...`, `algo:...`, etc.) defined in this chapter
    /// to their chapter-prefixed display label (`Figure 2.1`, `図 2.1`, etc.).
    pub crossrefs: std::collections::BTreeMap<String, String>,
    /// Remaining diagnostics after cross-chapter resolution.
    pub diagnostics: Vec<crate::Diagnostic>,
}

fn chapter_prefixed_label(chapter_num: usize, raw_label: &str) -> String {
    // Turn "Figure 1" -> "Figure 2.1", "図 1" -> "図 2.1", "Eq. (1)" -> "Eq. (2.1)", "第1節" -> "第2.1節".
    if let Some(pos) = raw_label.find(|c: char| c.is_ascii_digit()) {
        let mut out = String::with_capacity(raw_label.len() + 4);
        out.push_str(&raw_label[..pos]);
        out.push_str(&chapter_num.to_string());
        out.push('.');
        out.push_str(&raw_label[pos..]);
        out
    } else {
        raw_label.to_owned()
    }
}

/// Resolve chapter-prefixed numbering (`Figure 2.1`, `図 2.1`) and cross-chapter
/// `@fig:`/`@tbl:`/`@eq:`/`@sec:`/`@lst:`/`@algo:`/`@def:`/`@ex:` and `[[prefix:id]]` references
/// in-place across an already-rendered list of publication chapter [`crate::Document`]s.
///
/// `chapters` supplies `(url, markdown_source, render_options)` in reading order and must have the
/// same length as `docs`. Returns each chapter's map of cross-reference IDs to chapter-prefixed
/// labels.
pub fn resolve_publication_documents(
    chapters: &[(&str, &str, &crate::RenderOptions)],
    docs: &mut [crate::Document],
) -> Result<Vec<std::collections::BTreeMap<String, String>>, crate::MetadataError> {
    use std::collections::BTreeMap;
    use std::sync::LazyLock;

    use regex::Regex;

    debug_assert_eq!(chapters.len(), docs.len());

    static XREF_TOKEN_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"@((?:fig|tbl|eq|sec|lst|algo|def|ex):[a-zA-Z0-9_-]+)").expect("xref regex")
    });
    static UNRESOLVED_ENTITY_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"<span class="sorane-entity-ref sorane-entity-ref-unresolved" data-sorane-entity="([a-z]+):([^"]+)">([^<]*)</span>"#,
        )
        .expect("unresolved entity regex")
    });

    struct GlobalXref {
        chapter_idx: usize,
        url: String,
        label: String,
    }
    struct GlobalEntity {
        chapter_idx: usize,
        url: String,
        anchor: String,
        label: Option<String>,
    }

    let mut global_xrefs: BTreeMap<String, GlobalXref> = BTreeMap::new();
    let mut global_entities: BTreeMap<(String, String), GlobalEntity> = BTreeMap::new();
    let mut chapter_local_rewrites: Vec<Vec<(String, String, String)>> =
        Vec::with_capacity(chapters.len());
    let mut chapter_xref_maps: Vec<BTreeMap<String, String>> = Vec::with_capacity(chapters.len());

    struct PubListXref {
        chapter_idx: usize,
        url: String,
        id: String,
        label: String,
        caption: String,
    }
    struct PubReqEntry {
        chapter_idx: usize,
        url: String,
        id: String,
        level: String,
        title: Option<String>,
        status: Option<String>,
        profile: Option<String>,
        since: Option<String>,
    }
    struct PubIssueEntry {
        chapter_idx: usize,
        url: String,
        id: String,
        status: String,
        owner: Option<String>,
        title: Option<String>,
    }
    struct PubIndexEntry {
        chapter_idx: usize,
        url: String,
        id: String,
        term: String,
        sub: Option<String>,
        sort: Option<String>,
    }

    let mut all_figures: Vec<PubListXref> = Vec::new();
    let mut all_tables: Vec<PubListXref> = Vec::new();
    let mut all_requirements: Vec<PubReqEntry> = Vec::new();
    let mut all_issues: Vec<PubIssueEntry> = Vec::new();
    let mut all_index_entries: Vec<PubIndexEntry> = Vec::new();

    static INDEX_SPAN_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"<span class="sorane-index-term" id="([^"]+)"([^>]*)>"#).expect("index regex")
    });

    // Pass 1: collect cross-references, entities, auto-list items, and index terms in reading order.
    for (idx, (url, source, options)) in chapters.iter().enumerate() {
        let chap_num = idx + 1;
        let ir = crate::parse_document(source, options)?;
        let mut local_map = BTreeMap::new();
        let mut rewrites = Vec::new();
        for (id, target) in &ir.crossrefs {
            let prefixed = chapter_prefixed_label(chap_num, &target.label);
            local_map.insert(id.clone(), prefixed.clone());
            rewrites.push((id.clone(), target.label.clone(), prefixed.clone()));
            if target.kind == "fig" {
                all_figures.push(PubListXref {
                    chapter_idx: idx,
                    url: (*url).to_owned(),
                    id: id.clone(),
                    label: prefixed.clone(),
                    caption: target.text.clone().unwrap_or_default(),
                });
            } else if target.kind == "tbl" {
                all_tables.push(PubListXref {
                    chapter_idx: idx,
                    url: (*url).to_owned(),
                    id: id.clone(),
                    label: prefixed.clone(),
                    caption: target.text.clone().unwrap_or_default(),
                });
            }
            global_xrefs
                .entry(id.clone())
                .or_insert_with(|| GlobalXref {
                    chapter_idx: idx,
                    url: (*url).to_owned(),
                    label: prefixed,
                });
        }
        chapter_local_rewrites.push(rewrites);
        chapter_xref_maps.push(local_map);

        let analysis = crate::analyze(source, options)?;
        let selected = crate::select_body(source, options)?;
        for req in crate::myst::scan_requirement_directives(&selected.text) {
            all_requirements.push(PubReqEntry {
                chapter_idx: idx,
                url: (*url).to_owned(),
                id: req.id,
                level: req.level,
                title: req.title,
                status: req.status,
                profile: req.profile,
                since: req.since,
            });
        }
        let (issues, _) = crate::myst::scan_issue_and_algorithm_directives(&selected.text);
        for issue in issues {
            all_issues.push(PubIssueEntry {
                chapter_idx: idx,
                url: (*url).to_owned(),
                id: issue.id,
                status: issue.status,
                owner: issue.owner,
                title: issue.title,
            });
        }
        for (entity, _) in
            crate::analysis::spec_extract::scan_source_entities(&selected.text, &analysis.fences)
        {
            let prefix = crate::analysis::spec_extract::entity_prefix_for_kind(&entity.kind);
            let anchor = entity.anchor.unwrap_or_else(|| {
                crate::analysis::spec_extract::entity_anchor_id(&entity.kind, &entity.id)
            });
            global_entities
                .entry((prefix.to_owned(), entity.id.clone()))
                .or_insert_with(|| GlobalEntity {
                    chapter_idx: idx,
                    url: (*url).to_owned(),
                    anchor,
                    label: entity.label,
                });
        }

        // Disambiguate per-chapter index term IDs (`sorane-idx-N` -> `sorane-chK-idx-N`) so
        // combined multi-chapter PDFs have globally unique anchor IDs, and record them for :::index.
        if docs[idx].html.contains("sorane-index-term") {
            let prefix = format!("sorane-ch{chap_num}-idx-");
            let updated = docs[idx]
                .html
                .replace("id=\"sorane-idx-", &format!("id=\"{prefix}"))
                .replace("href=\"#sorane-idx-", &format!("href=\"#{prefix}"));
            docs[idx].html = updated;
            for caps in INDEX_SPAN_RE.captures_iter(&docs[idx].html) {
                let id = caps[1].to_owned();
                let attrs = &caps[2];
                if let Some(term) = extract_html_attr(attrs, "data-index") {
                    all_index_entries.push(PubIndexEntry {
                        chapter_idx: idx,
                        url: (*url).to_owned(),
                        id,
                        term,
                        sub: extract_html_attr(attrs, "data-index-sub"),
                        sort: extract_html_attr(attrs, "data-index-sort"),
                    });
                }
            }
        }
    }

    // Compute a clean relative href from one publication chapter URL to another
    // (e.g. `comp-a/01.html` -> `comp-b/02.html` yields `../comp-b/02.html`).
    let relative_chapter_url = |from_url: &str, to_url: &str| -> String {
        let from_norm = from_url.replace('\\', "/");
        let to_norm = to_url.replace('\\', "/");
        let from_dir: Vec<&str> = from_norm
            .rsplit_once('/')
            .map(|(dir, _)| {
                dir.split('/')
                    .filter(|s| !s.is_empty() && *s != ".")
                    .collect()
            })
            .unwrap_or_default();
        let to_parts: Vec<&str> = to_norm
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .collect();
        let to_dir_len = to_parts.len().saturating_sub(1);
        let common = from_dir
            .iter()
            .zip(to_parts.iter().take(to_dir_len))
            .take_while(|(a, b)| a == b)
            .count();
        let mut out = String::new();
        for _ in common..from_dir.len() {
            out.push_str("../");
        }
        out.push_str(&to_parts[common..].join("/"));
        out
    };

    // Pass 2: rewrite each chapter's HTML & diagnostics in place.
    for (idx, doc) in docs.iter_mut().enumerate() {
        let current_url = chapters[idx].0;
        let mut html = std::mem::take(&mut doc.html);
        let mut resolved_cross_tokens: std::collections::HashSet<String> =
            std::collections::HashSet::new();

        // 2a. Upgrade local caption, list-of-*, and local xref labels to chapter-prefixed numbering.
        for (id, old_label, new_label) in &chapter_local_rewrites[idx] {
            if old_label == new_label {
                continue;
            }
            let old_cap = format!("<p id=\"{id}\"><strong>{old_label}</strong>:");
            let new_cap = format!("<p id=\"{id}\"><strong>{new_label}</strong>:");
            if html.contains(&old_cap) {
                html = html.replace(&old_cap, &new_cap);
            }
            let old_lof = format!("<a href=\"#{id}\"><strong>{old_label}</strong>");
            let new_lof = format!("<a href=\"#{id}\"><strong>{new_label}</strong>");
            if html.contains(&old_lof) {
                html = html.replace(&old_lof, &new_lof);
            }
            for cls in [" class=\"sorane-xref\"", ""] {
                let old_a = format!("<a href=\"#{id}\"{cls}>{old_label}</a>");
                let new_a = format!("<a href=\"#{id}\"{cls}>{new_label}</a>");
                if html.contains(&old_a) {
                    html = html.replace(&old_a, &new_a);
                }
            }
        }

        // 2b. Resolve cross-chapter @kind:id references outside HTML tags.
        if html.contains('@') {
            let mut out = String::with_capacity(html.len());
            let mut in_tag = false;
            let mut seg_start = 0usize;
            for (pos, ch) in html.char_indices() {
                if ch == '<' && !in_tag {
                    let text_seg = &html[seg_start..pos];
                    let replaced =
                        XREF_TOKEN_RE.replace_all(text_seg, |caps: &regex::Captures<'_>| {
                            let id = &caps[1];
                            if let Some(target) = global_xrefs.get(id)
                                && target.chapter_idx != idx
                            {
                                resolved_cross_tokens.insert(format!("@{id}"));
                                let rel = relative_chapter_url(current_url, &target.url);
                                let href = format!("{rel}#{id}");
                                format!(
                                    "<a href=\"{}\" class=\"sorane-xref\">{}</a>",
                                    escape(&href),
                                    escape(&target.label)
                                )
                            } else {
                                caps[0].to_owned()
                            }
                        });
                    out.push_str(&replaced);
                    seg_start = pos;
                    in_tag = true;
                } else if ch == '>' && in_tag {
                    out.push_str(&html[seg_start..=pos]);
                    seg_start = pos + 1;
                    in_tag = false;
                }
            }
            if seg_start < html.len() {
                let tail = &html[seg_start..];
                if in_tag {
                    out.push_str(tail);
                } else {
                    let replaced = XREF_TOKEN_RE.replace_all(tail, |caps: &regex::Captures<'_>| {
                        let id = &caps[1];
                        if let Some(target) = global_xrefs.get(id)
                            && target.chapter_idx != idx
                        {
                            resolved_cross_tokens.insert(format!("@{id}"));
                            let rel = relative_chapter_url(current_url, &target.url);
                            let href = format!("{rel}#{id}");
                            format!(
                                "<a href=\"{}\" class=\"sorane-xref\">{}</a>",
                                escape(&href),
                                escape(&target.label)
                            )
                        } else {
                            caps[0].to_owned()
                        }
                    });
                    out.push_str(&replaced);
                }
            }
            html = out;
        }

        // 2c. Resolve cross-chapter [[prefix:id]] entity references.
        if html.contains("sorane-entity-ref-unresolved") {
            html = UNRESOLVED_ENTITY_RE
                .replace_all(&html, |caps: &regex::Captures<'_>| {
                    let prefix = &caps[1];
                    let id = &caps[2];
                    let fallback_display = &caps[3];
                    let key = (prefix.to_owned(), id.to_owned());
                    if let Some(target) = global_entities.get(&key)
                        && target.chapter_idx != idx
                    {
                        resolved_cross_tokens.insert(format!("[[{prefix}:{id}]]"));
                        let rel = relative_chapter_url(current_url, &target.url);
                        let href = format!("{rel}#{}", target.anchor);
                        let display = if fallback_display != id {
                            fallback_display.to_owned()
                        } else {
                            target
                                .label
                                .as_deref()
                                .map(escape)
                                .unwrap_or_else(|| fallback_display.to_owned())
                        };
                        format!(
                            "<a class=\"sorane-entity-ref sorane-entity-ref-{prefix}\" data-sorane-entity=\"{prefix}:{id}\" href=\"{}\">{display}</a>",
                            escape(&href)
                        )
                    } else {
                        caps[0].to_owned()
                    }
                })
                .into_owned();
        }

        // 2d. Upgrade auto-generated lists and book index to publication-wide cross-chapter scope.
        let chapter_href = |target_idx: usize, url: &str, anchor: &str| -> String {
            if target_idx == idx {
                format!("#{anchor}")
            } else {
                let rel = relative_chapter_url(current_url, url);
                format!("{rel}#{anchor}")
            }
        };
        if !all_figures.is_empty() && html.contains("class=\"sorane-lof\"") {
            let mut body = String::from("<ul>\n");
            for item in &all_figures {
                let href = chapter_href(item.chapter_idx, &item.url, &item.id);
                body.push_str(&format!(
                    "<li><a href=\"{}\"><span class=\"sorane-list-label\">{}</span>",
                    escape(&href),
                    escape(&item.label)
                ));
                if !item.caption.is_empty() {
                    body.push_str(&format!(": {}", escape(&item.caption)));
                }
                body.push_str("</a></li>\n");
            }
            body.push_str("</ul>\n");
            html = replace_auto_list_body(&html, "<nav class=\"sorane-lof\"", "</nav>", &body);
        }
        if !all_tables.is_empty() && html.contains("class=\"sorane-lot\"") {
            let mut body = String::from("<ul>\n");
            for item in &all_tables {
                let href = chapter_href(item.chapter_idx, &item.url, &item.id);
                body.push_str(&format!(
                    "<li><a href=\"{}\"><span class=\"sorane-list-label\">{}</span>",
                    escape(&href),
                    escape(&item.label)
                ));
                if !item.caption.is_empty() {
                    body.push_str(&format!(": {}", escape(&item.caption)));
                }
                body.push_str("</a></li>\n");
            }
            body.push_str("</ul>\n");
            html = replace_auto_list_body(&html, "<nav class=\"sorane-lot\"", "</nav>", &body);
        }
        if !all_requirements.is_empty()
            && html.contains("data-sorane-block=\"list-of-requirements\"")
        {
            let mut body = String::from(
                "<table><thead><tr><th>ID</th><th>Level</th><th>Title</th><th>Status</th><th>Profile</th><th>Since</th></tr></thead><tbody>\n",
            );
            for req in &all_requirements {
                let anchor =
                    crate::analysis::spec_extract::entity_anchor_id("requirement", &req.id);
                let href = chapter_href(req.chapter_idx, &req.url, &anchor);
                body.push_str(&format!(
                    "<tr><td><a href=\"{}\"><code>{}</code></a></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                    escape(&href),
                    escape(&req.id),
                    escape(&req.level),
                    escape(req.title.as_deref().unwrap_or("")),
                    escape(req.status.as_deref().unwrap_or("")),
                    escape(req.profile.as_deref().unwrap_or("")),
                    escape(req.since.as_deref().unwrap_or("")),
                ));
            }
            body.push_str("</tbody></table>\n");
            html = replace_auto_list_body(
                &html,
                "<section class=\"sorane-lor\" data-sorane-block=\"list-of-requirements\">",
                "</section>",
                &body,
            );
        }
        if !all_issues.is_empty() && html.contains("data-sorane-block=\"list-of-issues\"") {
            let mut body = String::from(
                "<table><thead><tr><th>ID</th><th>Status</th><th>Owner</th><th>Title</th></tr></thead><tbody>\n",
            );
            for issue in &all_issues {
                let anchor = crate::analysis::spec_extract::entity_anchor_id("issue", &issue.id);
                let href = chapter_href(issue.chapter_idx, &issue.url, &anchor);
                body.push_str(&format!(
                    "<tr><td><a href=\"{}\"><code>{}</code></a></td><td>{}</td><td>{}</td><td>{}</td></tr>\n",
                    escape(&href),
                    escape(&issue.id),
                    escape(&issue.status),
                    escape(issue.owner.as_deref().unwrap_or("")),
                    escape(issue.title.as_deref().unwrap_or("")),
                ));
            }
            body.push_str("</tbody></table>\n");
            html = replace_auto_list_body(
                &html,
                "<section class=\"sorane-loi\" data-sorane-block=\"list-of-issues\">",
                "</section>",
                &body,
            );
        }
        if !all_index_entries.is_empty() && html.contains("data-sorane-block=\"index\"") {
            type PubIndexBucket = (Vec<String>, BTreeMap<String, Vec<String>>);
            let mut grouped: BTreeMap<(String, String), PubIndexBucket> = BTreeMap::new();
            for entry in &all_index_entries {
                let sort_key = entry.sort.as_deref().unwrap_or(&entry.term).to_lowercase();
                let href = chapter_href(entry.chapter_idx, &entry.url, &entry.id);
                let bucket = grouped
                    .entry((sort_key, entry.term.clone()))
                    .or_insert_with(|| (Vec::new(), BTreeMap::new()));
                if let Some(ref sub) = entry.sub {
                    bucket.1.entry(sub.clone()).or_default().push(href);
                } else {
                    bucket.0.push(href);
                }
            }
            let mut body = String::from("<ul class=\"sorane-index-list\">\n");
            for ((_, term), (direct_hrefs, subs)) in grouped {
                body.push_str(&format!(
                    "<li class=\"sorane-index-entry\"><span class=\"sorane-index-term-label\">{}</span>",
                    escape(&term)
                ));
                for (i, href) in direct_hrefs.iter().enumerate() {
                    if i > 0 {
                        body.push(',');
                    }
                    body.push_str(&format!(
                        "<a class=\"sorane-index-ref\" href=\"{}\">[{}]</a>",
                        escape(href),
                        i + 1
                    ));
                }
                if !subs.is_empty() {
                    body.push_str("\n<ul class=\"sorane-index-sublist\">\n");
                    for (sub_label, hrefs) in subs {
                        body.push_str(&format!(
                            "<li><span class=\"sorane-index-sub-label\">{}</span>",
                            escape(&sub_label)
                        ));
                        for (i, href) in hrefs.iter().enumerate() {
                            if i > 0 {
                                body.push(',');
                            }
                            body.push_str(&format!(
                                "<a class=\"sorane-index-ref\" href=\"{}\">[{}]</a>",
                                escape(href),
                                i + 1
                            ));
                        }
                        body.push_str("</li>\n");
                    }
                    body.push_str("</ul>\n");
                }
                body.push_str("</li>\n");
            }
            body.push_str("</ul>\n");
            html = replace_auto_list_body(
                &html,
                "<section class=\"sorane-index\" role=\"doc-index\" data-sorane-block=\"index\">",
                "</section>",
                &body,
            );
        }

        doc.html = html;
        doc.diagnostics.retain(|d| {
            if d.kind != crate::DiagnosticKind::UnresolvedReference {
                return true;
            }
            let Some(ref msg) = d.message else {
                return true;
            };
            !resolved_cross_tokens.iter().any(|tok| msg.contains(tok))
        });
    }

    Ok(chapter_xref_maps)
}

fn extract_html_attr(attrs: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = attrs.find(&needle)? + needle.len();
    let end = attrs[start..].find('"')? + start;
    Some(
        attrs[start..end]
            .replace("&quot;", "\"")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

fn replace_auto_list_body(
    html: &str,
    open_marker: &str,
    close_tag: &str,
    new_body: &str,
) -> String {
    let mut out = String::with_capacity(html.len() + new_body.len());
    let mut cursor = 0usize;
    while let Some(rel_start) = html[cursor..].find(open_marker) {
        let block_start = cursor + rel_start;
        let Some(h2_end_rel) = html[block_start..].find("</h2>\n") else {
            break;
        };
        let body_start = block_start + h2_end_rel + "</h2>\n".len();
        let Some(close_rel) = html[body_start..].find(close_tag) else {
            break;
        };
        let body_end = body_start + close_rel;
        out.push_str(&html[cursor..body_start]);
        out.push_str(new_body);
        cursor = body_end;
    }
    out.push_str(&html[cursor..]);
    out
}

/// Render an ordered multi-chapter publication with chapter-prefixed numbering
/// (`Figure 2.1`, `図 2.1`) and cross-chapter resolution of `@fig:`/`@tbl:`/`@eq:`/`@sec:`/`@lst:`/`@algo:`/`@def:`/`@ex:`
/// and typed entity references (`[[req:...]]`, `[[err:...]]`, `[[algo:...]]`, `[[issue:...]]`, etc.).
pub fn render_publication_chapters(
    chapters: &[PublicationChapter<'_>],
    options: &crate::RenderOptions,
) -> Result<Vec<RenderedChapter>, crate::MetadataError> {
    let mut docs = Vec::with_capacity(chapters.len());
    for chapter in chapters {
        docs.push(crate::render(chapter.source, options)?);
    }
    let chapter_specs: Vec<(&str, &str, &crate::RenderOptions)> = chapters
        .iter()
        .map(|c| (c.url, c.source, options))
        .collect();
    let mut xref_maps = resolve_publication_documents(&chapter_specs, &mut docs)?;

    let mut rendered_chapters = Vec::with_capacity(chapters.len());
    for (idx, (chapter, doc)) in chapters.iter().zip(docs).enumerate() {
        rendered_chapters.push(RenderedChapter {
            url: chapter.url.to_owned(),
            chapter_number: idx + 1,
            html: doc.html,
            crossrefs: std::mem::take(&mut xref_maps[idx]),
            diagnostics: doc.diagnostics,
        });
    }

    Ok(rendered_chapters)
}

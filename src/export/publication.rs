// SPDX-License-Identifier: MIT OR Apache-2.0

//! Vivliostyle and W3C Web Publication Manifest export helpers.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{BASE_CSS, StandaloneOptions, WritingMode, build_paged_media_css, inline::escape};

use crate::util::default_true;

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

    // Pass 1: collect cross-references and entities across all chapters in reading order.
    for (idx, (url, source, options)) in chapters.iter().enumerate() {
        let chap_num = idx + 1;
        let ir = crate::parse_document(source, options)?;
        let mut local_map = BTreeMap::new();
        let mut rewrites = Vec::new();
        for (id, target) in &ir.crossrefs {
            let prefixed = chapter_prefixed_label(chap_num, &target.label);
            local_map.insert(id.clone(), prefixed.clone());
            rewrites.push((id.clone(), target.label.clone(), prefixed.clone()));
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
    }

    // Pass 2: rewrite each chapter's HTML & diagnostics in place.
    for (idx, doc) in docs.iter_mut().enumerate() {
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
                                let href = format!("{}#{id}", target.url);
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
                            let href = format!("{}#{id}", target.url);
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
                        let href = format!("{}#{}", target.url, target.anchor);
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

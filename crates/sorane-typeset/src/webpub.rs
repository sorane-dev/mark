// SPDX-License-Identifier: MIT OR Apache-2.0

//! Multi-chapter W3C / Vivliostyle Web Publication Manifest (`publication.json`) concatenation.
//!
//! Combines multiple chapter HTML files listed in `readingOrder` together with shared CSS
//! resources into a single unified [`FragmentTree`] and PDF with continuous page numbering,
//! cross-chapter anchors, unified outlines, and per-chapter named pages.

use std::{
    collections::BTreeMap,
    path::{Component, Path},
};

use serde::{Deserialize, Deserializer, Serialize};

use crate::{
    TypesetError,
    dom::parse_html,
    font::FontBundle,
    layout::{FragmentTree, paginate_document},
    pdf::{PdfOptions, render_pdf},
    prepare_document,
};

fn deserialize_rel<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RelField {
        Null,
        One(String),
        Many(Vec<String>),
    }

    match Option::<RelField>::deserialize(deserializer)? {
        None | Some(RelField::Null) => Ok(Vec::new()),
        Some(RelField::One(s)) => Ok(vec![s]),
        Some(RelField::Many(v)) => Ok(v),
    }
}

/// Link entry inside a W3C / Vivliostyle Web Publication Manifest (`publication.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPubLink {
    /// Relative resource or chapter URL.
    pub url: String,
    /// Optional display title (`name` in W3C WebPub / Schema.org).
    #[serde(default)]
    pub name: Option<String>,
    /// Optional link relation(s), normalized from either a JSON string or string array.
    #[serde(default, deserialize_with = "deserialize_rel")]
    pub rel: Vec<String>,
}

/// Parsed W3C / Vivliostyle Web Publication Manifest (`publication.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebPubManifest {
    /// Publication title (`name`).
    #[serde(default)]
    pub name: Option<String>,
    /// BCP 47 language tag (`inLanguage`).
    #[serde(default, rename = "inLanguage")]
    pub in_language: Option<String>,
    /// Reading progression (`"ltr"` or `"rtl"`, `readingProgression`).
    #[serde(default, rename = "readingProgression")]
    pub reading_progression: Option<String>,
    /// Ordered chapter spine (`readingOrder`).
    #[serde(default, rename = "readingOrder")]
    pub reading_order: Vec<WebPubLink>,
    /// Shared auxiliary resources such as CSS stylesheets (`resources`).
    #[serde(default)]
    pub resources: Vec<WebPubLink>,
}

/// Parse a `publication.json` Web Publication Manifest string into a [`WebPubManifest`].
pub fn parse_webpub_manifest(json_str: &str) -> Result<WebPubManifest, TypesetError> {
    serde_json::from_str(json_str)
        .map_err(|e| TypesetError::WebPub(format!("failed to parse publication.json: {e}")))
}

fn escape_html_attr(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn extract_body_inner_html(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    let Some(body_open) = lower.find("<body") else {
        return html;
    };
    let Some(open_end_rel) = lower[body_open..].find('>') else {
        return html;
    };
    let content_start = body_open + open_end_rel + 1;
    let content_end = lower[content_start..]
        .rfind("</body>")
        .map(|rel| content_start + rel)
        .unwrap_or(html.len());
    &html[content_start..content_end]
}

fn rewrite_chapter_hrefs(body: &str, url_to_anchor: &BTreeMap<String, String>) -> String {
    if url_to_anchor.is_empty() || !body.contains("href=") {
        return body.to_owned();
    }
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(pos) = rest.find("href=\"") {
        let prefix_end = pos + "href=\"".len();
        out.push_str(&rest[..prefix_end]);
        let after_quote = &rest[prefix_end..];
        let Some(end_quote) = after_quote.find('"') else {
            out.push_str(after_quote);
            return out;
        };
        let raw_href = &after_quote[..end_quote];
        let rewritten = rewrite_single_href(raw_href, url_to_anchor);
        out.push_str(&rewritten);
        out.push('"');
        rest = &after_quote[end_quote + 1..];
    }
    out.push_str(rest);
    out
}

fn rewrite_single_href(raw_href: &str, url_to_anchor: &BTreeMap<String, String>) -> String {
    if raw_href.starts_with('#')
        || raw_href.starts_with("http://")
        || raw_href.starts_with("https://")
        || raw_href.starts_with("mailto:")
        || raw_href.starts_with("data:")
    {
        return raw_href.to_owned();
    }
    let trimmed = raw_href.strip_prefix("./").unwrap_or(raw_href);
    let (file_part, frag_part) = match trimmed.split_once('#') {
        Some((f, frag)) => (f, Some(frag)),
        None => (trimmed, None),
    };
    if let Some(chapter_anchor) = url_to_anchor.get(file_part) {
        if let Some(frag) = frag_part
            && !frag.is_empty()
        {
            return format!("#{frag}");
        }
        return format!("#{chapter_anchor}");
    }
    raw_href.to_owned()
}

fn push_unique_css(out: &mut Vec<String>, css: &str) {
    let trimmed = css.trim();
    if trimmed.is_empty() {
        return;
    }
    if !out.iter().any(|existing| existing.trim() == trimmed) {
        out.push(trimmed.to_owned());
    }
}

/// Pure in-memory, WASM-compatible chapter concatenation returning `(combined_html, merged_css)`.
///
/// Each chapter is wrapped in `<section class="sorane-webpub-chapter" id="webpub-chapter-{idx}">`
/// with `style="break-before: page;"` starting from chapter `1`. Deduplicated chapter `<style>`
/// blocks follow `resource_css`. Cross-chapter `href` links targeting entries in `chapters` are
/// rewritten to internal `#fragment` or `#webpub-chapter-{idx}` anchors.
pub fn combine_webpub_chapters(
    manifest: &WebPubManifest,
    chapters: &[(String, String)],
    resource_css: &[&str],
) -> (String, Vec<String>) {
    let mut url_to_anchor: BTreeMap<String, String> = BTreeMap::new();
    for (idx, (url, _)) in chapters.iter().enumerate() {
        let normalized = url.strip_prefix("./").unwrap_or(url.as_str()).to_owned();
        url_to_anchor.insert(normalized, format!("webpub-chapter-{idx}"));
    }

    let mut merged_css: Vec<String> = Vec::new();
    for css in resource_css {
        push_unique_css(&mut merged_css, css);
    }

    let mut first_lang: Option<String> = None;
    let mut sections_html = String::new();
    for (idx, (url, html)) in chapters.iter().enumerate() {
        let parsed = parse_html(html);
        if first_lang.is_none() {
            first_lang = parsed.lang().map(str::to_owned);
        }
        for css_text in parsed.extract_style_texts() {
            push_unique_css(&mut merged_css, &css_text);
        }
        let body = extract_body_inner_html(html);
        let rewritten = rewrite_chapter_hrefs(body, &url_to_anchor);
        let escaped_url = escape_html_attr(url);
        let break_attr = if idx > 0 {
            " style=\"break-before: page;\""
        } else {
            ""
        };
        sections_html.push_str(&format!(
            "<section class=\"sorane-webpub-chapter\" id=\"webpub-chapter-{idx}\" data-chapter-url=\"{escaped_url}\"{break_attr}>\n{rewritten}\n</section>\n"
        ));
    }

    if manifest
        .reading_progression
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case("rtl"))
        && !merged_css
            .iter()
            .any(|c| c.to_ascii_lowercase().contains("writing-mode"))
    {
        merged_css.push("html { writing-mode: vertical-rl; }".to_owned());
    }

    let lang = manifest
        .in_language
        .as_deref()
        .or(first_lang.as_deref())
        .filter(|l| !l.trim().is_empty());
    let lang_attr = match lang {
        Some(l) => format!(" lang=\"{}\"", escape_html_attr(l)),
        None => String::new(),
    };
    let title_tag = manifest
        .name
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .map(|t| format!("<title>{}</title>", escape_html_attr(t)))
        .unwrap_or_default();

    let combined_html = format!(
        "<!DOCTYPE html>\n<html{lang_attr}>\n<head><meta charset=\"utf-8\">{title_tag}</head>\n<body>\n{sections_html}</body>\n</html>\n"
    );
    (combined_html, merged_css)
}

/// Concatenate in-memory WebPub chapters and render them into a single unified PDF.
pub fn render_webpub_chapters_to_pdf(
    manifest: &WebPubManifest,
    chapters: &[(String, String)],
    resource_css: &[&str],
    fonts: &FontBundle,
    pdf_options: &PdfOptions,
) -> Result<(FragmentTree, Vec<u8>), TypesetError> {
    if chapters.is_empty() {
        return Err(TypesetError::WebPub(
            "publication readingOrder contains no chapters".to_owned(),
        ));
    }
    let (combined_html, merged_css) = combine_webpub_chapters(manifest, chapters, resource_css);
    let css_refs: Vec<&str> = merged_css.iter().map(String::as_str).collect();
    let doc = prepare_document(&combined_html, &css_refs);
    let augmented;
    let effective_fonts = if doc.stylesheet.font_faces.is_empty() {
        fonts
    } else {
        augmented = fonts.with_stylesheet_font_faces(&doc.stylesheet);
        &augmented
    };
    let tree = paginate_document(&doc, effective_fonts)?;

    let mut effective_opts = pdf_options.clone();
    if effective_opts.title.is_none() {
        effective_opts.title = manifest.name.clone();
    }
    if effective_opts.lang.is_none() {
        effective_opts.lang = manifest.in_language.clone().or_else(|| doc.lang.clone());
    }
    let pdf_bytes = render_pdf(&tree, effective_fonts, &effective_opts)?;
    Ok((tree, pdf_bytes))
}

fn validate_relative_resource_url(url: &str) -> Result<&Path, TypesetError> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(TypesetError::WebPub("empty resource URL".to_owned()));
    }
    let rel = trimmed.strip_prefix("./").unwrap_or(trimmed);
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(TypesetError::WebPub(format!(
            "resource URL must be relative: {url}"
        )));
    }
    for comp in p.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(TypesetError::WebPub(format!(
                "resource URL contains disallowed path traversal: {url}"
            )));
        }
    }
    Ok(p)
}

fn resolve_contained_file(
    canon_dir: &Path,
    dir: &Path,
    url: &str,
    label: &str,
) -> Result<std::path::PathBuf, TypesetError> {
    let rel = validate_relative_resource_url(url)?;
    let candidate = dir.join(rel);
    let canon = std::fs::canonicalize(&candidate).map_err(|e| {
        TypesetError::WebPub(format!(
            "failed to resolve {label} {}: {e}",
            candidate.display()
        ))
    })?;
    if !canon.starts_with(canon_dir) {
        return Err(TypesetError::WebPub(format!(
            "{label} escapes publication directory via symlink: {url}"
        )));
    }
    if !canon.is_file() {
        return Err(TypesetError::WebPub(format!(
            "{label} is not a regular file: {url}"
        )));
    }
    Ok(canon)
}

/// Load `publication.json`, shared CSS resources, and ordered HTML chapters from `dir`,
/// then paginate and render them into a single unified PDF.
pub fn render_webpub_directory_to_pdf(
    dir: &Path,
    extra_css: &[&str],
    fonts: &FontBundle,
    pdf_options: &PdfOptions,
) -> Result<(FragmentTree, Vec<u8>), TypesetError> {
    let canon_dir = std::fs::canonicalize(dir).map_err(|e| {
        TypesetError::WebPub(format!(
            "failed to resolve publication directory {}: {e}",
            dir.display()
        ))
    })?;
    let manifest_path = resolve_contained_file(&canon_dir, dir, "publication.json", "manifest")?;
    let manifest_text = std::fs::read_to_string(&manifest_path).map_err(|e| {
        TypesetError::WebPub(format!("failed to read {}: {e}", manifest_path.display()))
    })?;
    let manifest = parse_webpub_manifest(&manifest_text)?;

    let mut owned_css: Vec<String> = Vec::new();
    for res in &manifest.resources {
        if !res.url.to_ascii_lowercase().ends_with(".css") {
            continue;
        }
        let css_path = resolve_contained_file(&canon_dir, dir, &res.url, "CSS resource")?;
        let css_text = std::fs::read_to_string(&css_path).map_err(|e| {
            TypesetError::WebPub(format!(
                "failed to read CSS resource {}: {e}",
                css_path.display()
            ))
        })?;
        owned_css.push(css_text);
    }

    let mut chapters: Vec<(String, String)> = Vec::with_capacity(manifest.reading_order.len());
    for item in &manifest.reading_order {
        let chapter_path = resolve_contained_file(&canon_dir, dir, &item.url, "chapter")?;
        let html = std::fs::read_to_string(&chapter_path).map_err(|e| {
            TypesetError::WebPub(format!(
                "failed to read chapter {}: {e}",
                chapter_path.display()
            ))
        })?;
        chapters.push((item.url.clone(), html));
    }

    let mut css_refs: Vec<&str> = owned_css.iter().map(String::as_str).collect();
    css_refs.extend_from_slice(extra_css);
    render_webpub_chapters_to_pdf(&manifest, &chapters, &css_refs, fonts, pdf_options)
}

#[cfg(all(test, unix))]
mod security_tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn resolve_contained_file_rejects_symlink_escape() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base =
            std::env::temp_dir().join(format!("sorane-webpub-sec-{}-{unique}", std::process::id()));
        let pub_dir = base.join("pub");
        std::fs::create_dir_all(&pub_dir).unwrap();
        let outside = base.join("secret.txt");
        std::fs::write(&outside, "secret").unwrap();
        let inside = pub_dir.join("chapter1.html");
        std::fs::write(&inside, "<p>ok</p>").unwrap();
        let escape_link = pub_dir.join("escape.html");
        symlink(&outside, &escape_link).unwrap();

        let canon_dir = std::fs::canonicalize(&pub_dir).unwrap();
        assert!(resolve_contained_file(&canon_dir, &pub_dir, "chapter1.html", "chapter").is_ok());
        assert!(resolve_contained_file(&canon_dir, &pub_dir, "escape.html", "chapter").is_err());

        let _ = std::fs::remove_dir_all(&base);
    }
}

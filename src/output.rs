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
}

impl Default for ResolveOptions {
    fn default() -> Self {
        Self {
            include_front_matter: false,
            normalize_blank_lines: true,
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

    prepend_front_matter(source, body)
}

pub(crate) fn prepend_front_matter(source: &str, body: String) -> Result<String, MetadataError> {
    let fm_end = publication::front_matter_end(source)?;
    if fm_end == 0 {
        return Ok(body);
    }
    let fm = source[..fm_end]
        .strip_prefix('\u{feff}')
        .unwrap_or(&source[..fm_end]);
    if body.is_empty() {
        return Ok(fm.to_owned());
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
    Ok(out)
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

/// Options for [`render_standalone`] and [`standalone_html_from_document`].
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StandaloneOptions {
    /// Override `<title>` (defaults to front matter `title`, first heading, or `"Document"`).
    pub title: Option<String>,
    /// Override `<html lang="...">` (defaults to front matter `lang` or auto-detected `"ja"` / `"en"`).
    pub lang: Option<String>,
    /// Include `@media print` pagination rules in the embedded stylesheet.
    pub print_styles: bool,
    /// Embed Schema.org and active `json-ld` `<script type="application/ld+json">` metadata in `<head>`.
    pub embed_json_ld: bool,
}

impl Default for StandaloneOptions {
    fn default() -> Self {
        Self {
            title: None,
            lang: None,
            print_styles: true,
            embed_json_ld: true,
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

    let mut css = String::with_capacity(
        BASE_CSS.len()
            + STANDALONE_LAYOUT_CSS.len()
            + if standalone.print_styles {
                STANDALONE_PRINT_CSS.len()
            } else {
                0
            }
            + theme_css.map_or(0, str::len)
            + body_override.as_ref().map_or(0, String::len)
            + 16,
    );
    css.push_str(BASE_CSS);
    if !css.ends_with('\n') {
        css.push('\n');
    }
    css.push_str(STANDALONE_LAYOUT_CSS);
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
    if let Some(body_css) = body_override {
        css.push_str(&body_css);
    }
    if standalone.print_styles {
        css.push_str(STANDALONE_PRINT_CSS);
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
    let skip_label = if lang.to_ascii_lowercase().starts_with("ja") {
        "本文へスキップ"
    } else {
        "Skip to main content"
    };

    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n{}<title>{}</title>\n{}<style>\n{}</style>\n</head>\n<body>\n<a class=\"sorane-skip-link\" href=\"#sorane-main-content\">{}</a>\n<main class=\"sorane-document\">\n<div id=\"sorane-main-content\" tabindex=\"-1\"></div>\n{}</main>\n</body>\n</html>\n",
        escape(lang),
        meta_tags,
        escape(title),
        json_ld_scripts,
        css,
        skip_label,
        html
    )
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

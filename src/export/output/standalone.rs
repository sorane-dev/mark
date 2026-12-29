// SPDX-License-Identifier: MIT OR Apache-2.0

use super::metadata::{
    extract_classification_from_metadata, extract_design_system_from_metadata,
    extract_page_grid_from_metadata, extract_writing_mode_from_metadata,
};
use super::paged_css::{
    sanitize_css_length_or_number, sanitize_css_page_value, sanitize_design_system,
    sanitize_page_grid_label,
};
use super::{StandaloneOptions, WritingMode, build_paged_media_css, build_section_paged_media_css};
use crate::{BASE_CSS, Heading, Metadata, inline::escape};

const STANDALONE_LAYOUT_CSS: &str = "\
body { margin: 0; background: #fff; color: #1a1a1a; font-family: system-ui, -apple-system, sans-serif; }
.sorane-skip-link { position: absolute; left: -9999px; top: 0; z-index: 1000; padding: .5rem 1rem; background: #0b57d0; color: #fff; text-decoration: none; border-radius: 0 0 .375rem 0; }
.sorane-skip-link:focus { position: fixed; left: 0; top: 0; }
.sorane-document { box-sizing: border-box; max-inline-size: 52rem; margin: 0 auto; padding: 2rem 1.25rem; line-height: 1.7; }
";

pub(super) const STANDALONE_PRINT_CSS: &str = "\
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
  .sorane-requirement, .sorane-policy-card, .sorane-finding-summary, .sorane-ioc, .sorane-timeline, .spec-preview { break-inside: avoid; page-break-inside: avoid; }
  thead { display: table-header-group; }
  tr, img { break-inside: avoid; page-break-inside: avoid; }
  a[href^=\"http\"]:not(.sorane-link-card)::after { content: \" (\" attr(href) \")\"; font-size: 85%; color: #444; word-break: break-all; }
  .sorane-tabs { display: block; border: 0; }
  .sorane-tab-label { display: none; }
  .sorane-tab-panel { display: block; border: 1px solid var(--sorane-rule); border-radius: var(--sorane-radius); margin-block-end: .65rem; }
  .sorane-tab-print-title { display: block; }
}
";

pub(crate) fn standalone_html_parts(
    html: &str,
    metadata: Option<&Metadata>,
    headings: &[Heading],
    fences: &[crate::Fence],
    theme_css: Option<&str>,
    standalone: &StandaloneOptions,
) -> String {
    let mut settings = standalone.typesetting.or_else(|| {
        metadata.and_then(|m| {
            crate::typesetting::Settings::from_metadata(m)
                .ok()
                .flatten()
        })
    });
    if let Some(s) = &mut settings
        && s.writing_mode.is_none()
    {
        s.writing_mode = if standalone.writing_mode == WritingMode::Vertical {
            Some(WritingMode::Vertical)
        } else {
            metadata.and_then(extract_writing_mode_from_metadata)
        };
    }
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

    let effective_classification = standalone
        .classification
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| metadata.and_then(extract_classification_from_metadata));

    let has_inline_footnotes = html.contains("class=\"footnote\"");
    let mut print_css = if standalone.print_styles {
        let print_options = StandaloneOptions {
            classification: effective_classification.clone(),
            ..standalone.clone()
        };
        build_paged_media_css(&print_options, lang, has_inline_footnotes)
    } else {
        String::new()
    };
    if standalone.print_styles {
        print_css.push_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/sorane-mark-stix-print.css"
        )));
        let section_css = build_section_paged_media_css(html);
        if !section_css.is_empty() {
            print_css.push_str(&section_css);
        }
    }

    let effective_design_system = standalone
        .design_system
        .as_deref()
        .and_then(sanitize_design_system)
        .or_else(|| metadata.and_then(extract_design_system_from_metadata));
    let effective_page_grid = standalone
        .page_grid
        .as_deref()
        .and_then(sanitize_page_grid_label)
        .or_else(|| {
            metadata
                .and_then(extract_page_grid_from_metadata)
                .map(|(l, _)| l)
        });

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
    let mut grid_css = String::new();
    if let Some((chars, lines)) = effective_page_grid
        .as_deref()
        .and_then(|v| v.split_once('x'))
        && let (Ok(c), Ok(l)) = (chars.parse::<u16>(), lines.parse::<u16>())
        && (1..=200).contains(&c)
        && (1..=200).contains(&l)
    {
        grid_css.push_str(&format!(
            "body {{ --sorane-characters-per-line: {c}; --sorane-lines-per-column: {l}; }}\n"
        ));
    }
    if settings.is_none() {
        css.push_str(&grid_css);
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

    if let Some(s) = settings {
        css.push_str(&s.css());
        if standalone.print_styles {
            for (key, value) in [
                ("size", &standalone.page_size),
                ("margin", &standalone.page_margin),
            ] {
                if let Some(value) = value.as_deref().and_then(sanitize_css_page_value) {
                    css.push_str(&format!("@page {{ {key}: {value}; }}\n"));
                }
            }
            for (key, value, number) in [
                ("font-size", &standalone.font_size, false),
                ("line-height", &standalone.line_height, true),
            ] {
                if let Some(value) = value
                    .as_deref()
                    .and_then(|s| sanitize_css_length_or_number(s, number))
                {
                    css.push_str(&format!("body {{ {key}: {value}; }}\n"));
                }
            }
        }
    }
    if settings.is_some() {
        css.push_str(&grid_css);
    }
    let json_ld_scripts = if standalone.embed_json_ld {
        crate::export::json_ld::build_standalone_json_ld_scripts(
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
        "<meta name=\"dcterms.language\" content=\"{}\">\n<meta name=\"generator\" content=\"sorane-mark\">\n",
        escape(lang)
    );
    if let Some(s) = settings {
        meta_tags.push_str(&format!(
            "<meta name=\"sorane.typesetting\" content=\"{}\">\n",
            s.profile.name()
        ));
    }
    if let Some(ref classif) = effective_classification {
        meta_tags.push_str(&format!(
            "<meta name=\"sorane.classification\" content=\"{}\">\n",
            escape(classif)
        ));
    }
    if let Some(ref ds) = effective_design_system {
        meta_tags.push_str(&format!(
            "<meta name=\"sorane.design-system\" content=\"{}\">\n",
            escape(ds)
        ));
    }
    if let Some(ref grid) = effective_page_grid {
        meta_tags.push_str(&format!(
            "<meta name=\"sorane.page-grid\" content=\"{}\">\n",
            escape(grid)
        ));
    }
    if let Some(meta) = metadata {
        let ch_meta = crate::export::output::extract_chapter_publication_meta(meta);
        if let Some(ref matter) = ch_meta.matter {
            meta_tags.push_str(&format!(
                "<meta name=\"sorane.matter\" content=\"{}\">\n",
                escape(matter)
            ));
        }
        if let Some(numbered) = ch_meta.numbered {
            meta_tags.push_str(&format!(
                "<meta name=\"sorane.numbered\" content=\"{numbered}\">\n"
            ));
        }
        if let Some(toc) = ch_meta.toc {
            meta_tags.push_str(&format!("<meta name=\"sorane.toc\" content=\"{toc}\">\n"));
        }
        let meta_string_or_list = |key: &str| -> Option<String> {
            match meta.values.get(key)? {
                serde_json::Value::String(s) => {
                    let t = s.trim();
                    (!t.is_empty()).then(|| t.to_owned())
                }
                serde_json::Value::Array(arr) => {
                    let items: Vec<&str> = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                        .collect();
                    (!items.is_empty()).then(|| items.join(", "))
                }
                _ => None,
            }
        };
        for (src_key, meta_name) in [
            ("description", "description"),
            ("summary", "description"),
            ("author", "author"),
            ("authors", "author"),
            ("editors", "author"),
            ("keywords", "keywords"),
            ("tags", "keywords"),
            ("date", "dcterms.issued"),
            ("issued", "dcterms.issued"),
            ("updated", "dcterms.modified"),
            ("modified", "dcterms.modified"),
            ("doc_id", "document-id"),
            ("doc_id", "dcterms.identifier"),
            ("doc_status", "sorane.doc-status"),
            ("status", "sorane.doc-status"),
            ("version", "sorane.version"),
            ("editors", "sorane.editors"),
            ("supersedes", "sorane.supersedes"),
            ("errata_url", "sorane.errata-url"),
        ] {
            if let Some(val) = meta_string_or_list(src_key) {
                let marker = format!("name=\"{meta_name}\"");
                if !meta_tags.contains(&marker) {
                    meta_tags.push_str(&format!(
                        "<meta name=\"{meta_name}\" content=\"{}\">\n",
                        escape(&val)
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
    let html_class = match settings.map_or(standalone.writing_mode, |s| s.mode()) {
        WritingMode::Horizontal => "",
        WritingMode::Vertical => " class=\"sorane-vertical\"",
    };
    let title_page_html = if standalone.include_title_page || standalone.cover_page {
        build_title_page_html(title, metadata, effective_classification.as_deref())
    } else {
        String::new()
    };
    let main_ds_attr = effective_design_system
        .as_deref()
        .map(|ds| format!(" data-design-system=\"{}\"", escape(ds)))
        .unwrap_or_default();
    let skip_label = if lang.to_ascii_lowercase().starts_with("ja") {
        "本文へスキップ"
    } else {
        "Skip to main content"
    };

    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\"{html_class}>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n{}<title>{}</title>\n{}{}{}</head>\n<body>\n<a class=\"sorane-skip-link\" href=\"#sorane-main-content\">{}</a>\n<main class=\"sorane-document\"{main_ds_attr}>\n<div id=\"sorane-main-content\" tabindex=\"-1\"></div>\n{}{}</main>\n</body>\n</html>\n",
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

fn build_title_page_html(
    title: &str,
    metadata: Option<&Metadata>,
    classification: Option<&str>,
) -> String {
    let cover_obj = metadata
        .and_then(|m| m.values.get("cover"))
        .and_then(|v| v.as_object());
    let cover_str = |key: &str| -> Option<&str> {
        cover_obj
            .and_then(|obj| obj.get(key))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let meta_str_or_list = |key: &str| -> Option<String> {
        match metadata?.values.get(key)? {
            serde_json::Value::String(s) => {
                let t = s.trim();
                (!t.is_empty()).then(|| t.to_owned())
            }
            serde_json::Value::Array(arr) => {
                let items: Vec<&str> = arr
                    .iter()
                    .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                    .collect();
                (!items.is_empty()).then(|| items.join(", "))
            }
            _ => None,
        }
    };
    let effective_title = cover_str("title").unwrap_or(title);
    let mut out = String::from("<section class=\"sorane-titlepage\" role=\"doc-titlepage\">\n");
    if let Some(classif) = classification {
        out.push_str(&format!(
            "<p class=\"sorane-titlepage-classification\">{}</p>\n",
            escape(classif)
        ));
    }
    if let Some(badge) = cover_str("badge") {
        out.push_str(&format!(
            "<p class=\"sorane-titlepage-badge\">{}</p>\n",
            escape(badge)
        ));
    }
    let doc_id = meta_str_or_list("doc_id");
    let doc_status = meta_str_or_list("doc_status");
    if doc_id.is_some() || doc_status.is_some() {
        out.push_str("<p class=\"sorane-titlepage-spec-id\">");
        if let Some(ref id) = doc_id {
            out.push_str(&format!("<strong>{}</strong>", escape(id)));
        }
        if let Some(ref st) = doc_status {
            if doc_id.is_some() {
                out.push_str(" · ");
            }
            out.push_str(&format!(
                "<span class=\"sorane-spec-status\">{}</span>",
                escape(st)
            ));
        }
        out.push_str("</p>\n");
    }
    out.push_str(&format!("<h1>{}</h1>\n", escape(effective_title)));
    let subtitle = cover_str("subtitle").or_else(|| {
        metadata
            .and_then(|m| m.values.get("subtitle"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    });
    if let Some(subtitle) = subtitle {
        out.push_str(&format!(
            "<p class=\"sorane-titlepage-subtitle\">{}</p>\n",
            escape(subtitle)
        ));
    }
    let mut meta_lines = Vec::new();
    if let Some(org) = cover_str("organization") {
        meta_lines.push(format!("<p>{}</p>", escape(org)));
    }
    if let Some(author) = cover_str("author")
        .map(str::to_owned)
        .or_else(|| meta_str_or_list("author"))
        .or_else(|| meta_str_or_list("authors"))
    {
        meta_lines.push(format!("<p>{}</p>", escape(&author)));
    }
    if let Some(editors) = meta_str_or_list("editors") {
        meta_lines.push(format!("<p>Editors: {}</p>", escape(&editors)));
    }
    if let Some(date) = cover_str("date").or_else(|| {
        metadata.and_then(|m| {
            m.values
                .get("date")
                .or_else(|| m.values.get("issued"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
    }) {
        meta_lines.push(format!("<p>{}</p>", escape(date)));
    }
    if let Some(version) = meta_str_or_list("version") {
        meta_lines.push(format!("<p>{}</p>", escape(&version)));
    }
    if let Some(supersedes) = meta_str_or_list("supersedes") {
        meta_lines.push(format!("<p>Supersedes: {}</p>", escape(&supersedes)));
    }
    if let Some(errata) = meta_str_or_list("errata_url")
        && crate::inline::safe_url(&errata, false)
    {
        meta_lines.push(format!(
            "<p>Errata: <a href=\"{}\">{}</a></p>",
            escape(&errata),
            escape(&errata)
        ));
    }
    if !meta_lines.is_empty() {
        out.push_str("<div class=\"sorane-titlepage-meta\">\n");
        for line in meta_lines {
            out.push_str(&line);
            out.push('\n');
        }
        out.push_str("</div>\n");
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

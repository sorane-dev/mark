// SPDX-License-Identifier: MIT OR Apache-2.0

//! Strict-CSP 16:9 interactive HTML slide deck renderer built on [`SlideDeckIr`].
//!
//! Emits a standalone HTML shell paired with external `slides.css` and `slides.js` assets
//! with zero inline `<style>` tags, zero `style="..."` attributes, zero executable inline
//! `<script>` blocks, and zero inline event handlers (`on*=`).

use std::fmt::Write as _;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::{
    DocumentBlock, DocumentInline, DocumentTableRow, FenceTableAlign, RenderOptions, SlideDeckIr,
    SlideIr, SlideLayoutKind, Theme, parse_slide_deck,
};

const DADS_THEME_YAML: &str = r##"
colors:
  primary: "#0017c1"
  secondary: "#00118f"
  surface: "#ffffff"
  surface_subtle: "#e8f1fe"
  text: "#1a1a1a"
  text_muted: "#4d4d4d"
  link: "#00118f"
  info: "#0017c1"
  success: "#008247"
  warning: "#d97706"
  danger: "#ec0000"
  chart:
    - "#0017c1"
    - "#0066cc"
    - "#008247"
    - "#d97706"
    - "#7c3aed"
    - "#ec0000"
"##;

mod blocks;

use blocks::*;

/// Configuration for [`render_slide_deck_html`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideDeckHtmlOptions {
    pub css_href: String,
    pub js_href: String,
    pub extra_stylesheets: Vec<String>,
    pub lang: Option<String>,
    pub title_override: Option<String>,
    pub brand: Option<String>,
    pub doc_id: Option<String>,
    pub classification: Option<String>,
    pub status: Option<String>,
    pub draft: bool,
    pub home_href: Option<String>,
    pub home_label: Option<String>,
    pub document_href: Option<String>,
    pub document_label: Option<String>,
    pub edit_href: Option<String>,
    pub edit_label: Option<String>,
    pub pdf_href: Option<String>,
    pub pdf_label: Option<String>,
    pub footer_override: Option<String>,
}

impl Default for SlideDeckHtmlOptions {
    fn default() -> Self {
        Self {
            css_href: "slides.css".to_owned(),
            js_href: "slides.js".to_owned(),
            extra_stylesheets: Vec::new(),
            lang: None,
            title_override: None,
            brand: None,
            doc_id: None,
            classification: None,
            status: None,
            draft: false,
            home_href: None,
            home_label: None,
            document_href: None,
            document_label: None,
            edit_href: None,
            edit_label: None,
            pdf_href: None,
            pdf_label: None,
            footer_override: None,
        }
    }
}

/// Rendered Strict-CSP interactive slide deck bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RenderedSlideDeck {
    pub title: String,
    pub lang: String,
    pub slide_count: usize,
    pub html: String,
    pub css: String,
    pub js: String,
}

/// Render a Marp-compatible Markdown slide deck into a Strict-CSP 16:9 interactive HTML bundle.
pub fn render_slide_deck_html(
    source: &str,
    options: &RenderOptions,
    deck_options: &SlideDeckHtmlOptions,
    theme: Option<&Theme>,
) -> Result<RenderedSlideDeck, String> {
    let deck = parse_slide_deck(source, options).map_err(|e| e.to_string())?;
    let meta_str = |key: &str| -> Option<String> {
        deck.metadata
            .as_ref()
            .and_then(|m| m.values.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };

    let lang = deck_options
        .lang
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| meta_str("lang"))
        .unwrap_or_else(|| "ja".to_owned());
    let is_ja = lang.to_ascii_lowercase().starts_with("ja");

    let title = deck_options
        .title_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| meta_str("title"))
        .or_else(|| deck.slides.first().and_then(|s| s.title.clone()))
        .unwrap_or_else(|| {
            if is_ja {
                "スライド".to_owned()
            } else {
                "Slides".to_owned()
            }
        });
    let subtitle = meta_str("subtitle");

    let theme_name = deck
        .global_directives
        .theme
        .as_deref()
        .or_else(|| {
            deck.metadata
                .as_ref()
                .and_then(|m| m.values.get("theme"))
                .and_then(Value::as_str)
        })
        .map(|s| s.trim().to_ascii_lowercase());
    let is_dads = theme_name.as_deref() == Some("dads");
    let builtin_dads = if theme.is_none() && is_dads {
        Some(Theme::from_yaml(DADS_THEME_YAML).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let active_theme = theme.or(builtin_dads.as_ref());

    let draft = deck_options.draft
        || deck
            .metadata
            .as_ref()
            .and_then(|m| m.values.get("draft"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
        || deck.global_directives.extra.get("draft").is_some_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "1")
        });

    let classification = deck_options
        .classification
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            deck.global_directives
                .extra
                .get("classification")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .or_else(|| meta_str("classification"));

    let default_footer = deck_options
        .footer_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| deck.global_directives.footer.clone());

    let mut body_classes = Vec::new();
    if is_dads {
        body_classes.push("theme-dads");
    }
    if draft {
        body_classes.push("is-draft");
    }

    let slide_count = deck.slides.len();
    let mut html = String::with_capacity(source.len().saturating_mul(4).max(4096));
    let _ = writeln!(html, "<!DOCTYPE html>");
    let _ = writeln!(html, "<html lang=\"{}\">", escape_attr(&lang));
    html.push_str("<head>\n");
    html.push_str("<meta charset=\"utf-8\">\n");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(html, "<title>{}</title>", escape_html(&title));
    for href in &deck_options.extra_stylesheets {
        let trimmed = href.trim();
        if !trimmed.is_empty() && is_safe_href(trimmed) {
            let _ = writeln!(
                html,
                "<link rel=\"stylesheet\" href=\"{}\">",
                escape_attr(trimmed)
            );
        }
    }
    if is_safe_href(&deck_options.css_href) {
        let _ = writeln!(
            html,
            "<link rel=\"stylesheet\" href=\"{}\">",
            escape_attr(&deck_options.css_href)
        );
    }
    html.push_str("</head>\n");
    if body_classes.is_empty() {
        html.push_str("<body>\n");
    } else {
        let _ = writeln!(html, "<body class=\"{}\">", body_classes.join(" "));
    }

    render_toolbar(
        &mut html,
        &title,
        slide_count,
        is_ja,
        draft,
        classification.as_deref(),
        deck_options,
    );

    let _ = writeln!(
        html,
        "<main class=\"deck-stage\" id=\"deck-stage\" aria-label=\"{}\">",
        escape_attr(if is_ja {
            "スライド一覧"
        } else {
            "Slide deck"
        })
    );

    let ctx = RenderSlideCtx {
        deck: &deck,
        active_theme,
        deck_options,
        subtitle: subtitle.as_deref(),
        classification: classification.as_deref(),
        default_footer: default_footer.as_deref(),
        draft,
        total_slides: slide_count,
    };
    for slide in &deck.slides {
        render_slide(&mut html, slide, &ctx)?;
    }

    html.push_str("</main>\n");
    let _ = writeln!(
        html,
        "<progress id=\"deck-progress\" class=\"deck-progress\" value=\"1\" max=\"{}\" aria-label=\"{}\"></progress>",
        slide_count.max(1),
        escape_attr(if is_ja { "進捗" } else { "Progress" })
    );
    if is_safe_href(&deck_options.js_href) {
        let _ = writeln!(
            html,
            "<script defer src=\"{}\"></script>",
            escape_attr(&deck_options.js_href)
        );
    }
    html.push_str("</body>\n</html>\n");

    let sanitized_html = enforce_strict_csp(&html);

    Ok(RenderedSlideDeck {
        title,
        lang,
        slide_count,
        html: sanitized_html,
        css: SLIDES_CSS.to_owned(),
        js: SLIDES_JS.to_owned(),
    })
}

struct RenderSlideCtx<'a> {
    deck: &'a SlideDeckIr,
    active_theme: Option<&'a Theme>,
    deck_options: &'a SlideDeckHtmlOptions,
    subtitle: Option<&'a str>,
    classification: Option<&'a str>,
    default_footer: Option<&'a str>,
    draft: bool,
    total_slides: usize,
}

fn render_toolbar(
    out: &mut String,
    title: &str,
    slide_count: usize,
    is_ja: bool,
    draft: bool,
    classification: Option<&str>,
    opts: &SlideDeckHtmlOptions,
) {
    out.push_str("<header class=\"deck-toolbar\">\n");
    out.push_str("  <div class=\"deck-brand\">\n");
    if let Some(brand) = opts
        .brand
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(
            out,
            "    <span class=\"deck-brand-badge\">{}</span>",
            escape_html(brand)
        );
    }
    if let Some(doc_id) = opts
        .doc_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(
            out,
            "    <span class=\"deck-doc-id\">{}</span>",
            escape_html(doc_id)
        );
    }
    if let Some(cls) = classification {
        let _ = writeln!(
            out,
            "    <span class=\"deck-tlp\">{}</span>",
            escape_html(cls)
        );
    }
    if let Some(status) = opts
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(
            out,
            "    <span class=\"deck-status\">{}</span>",
            escape_html(status)
        );
    } else if draft {
        out.push_str("    <span class=\"deck-status\">DRAFT</span>\n");
    }
    let _ = writeln!(
        out,
        "    <span class=\"deck-title-short\">{}</span>",
        escape_html(title)
    );
    out.push_str("  </div>\n");

    let _ = writeln!(
        out,
        "  <nav class=\"deck-controls\" aria-label=\"{}\">",
        escape_attr(if is_ja {
            "スライド操作"
        } else {
            "Slide controls"
        })
    );

    let push_link = |out: &mut String,
                     href: &Option<String>,
                     label: &Option<String>,
                     fallback: &str,
                     cls: &str| {
        if let Some(h) = href
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && is_safe_href(s))
        {
            let lbl = label
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(fallback);
            let _ = writeln!(
                out,
                "    <a class=\"deck-link {cls}\" href=\"{}\">{}</a>",
                escape_attr(h),
                escape_html(lbl)
            );
        }
    };

    push_link(
        out,
        &opts.home_href,
        &opts.home_label,
        if is_ja { "トップ" } else { "Home" },
        "deck-link-secondary",
    );
    push_link(
        out,
        &opts.document_href,
        &opts.document_label,
        if is_ja { "本文" } else { "Document" },
        "deck-link-secondary",
    );
    push_link(
        out,
        &opts.edit_href,
        &opts.edit_label,
        if is_ja { "編集" } else { "Edit" },
        "deck-link-secondary",
    );
    push_link(
        out,
        &opts.pdf_href,
        &opts.pdf_label,
        "PDF",
        "deck-link-secondary",
    );

    let _ = writeln!(
        out,
        "    <button type=\"button\" class=\"deck-btn\" id=\"btn-prev\" aria-label=\"{}\">&larr;</button>",
        escape_attr(if is_ja {
            "前のスライド"
        } else {
            "Previous slide"
        })
    );
    let _ = writeln!(
        out,
        "    <span class=\"deck-counter\" id=\"deck-counter\" aria-live=\"polite\">1 / {}</span>",
        slide_count.max(1)
    );
    let _ = writeln!(
        out,
        "    <button type=\"button\" class=\"deck-btn\" id=\"btn-next\" aria-label=\"{}\">&rarr;</button>",
        escape_attr(if is_ja {
            "次のスライド"
        } else {
            "Next slide"
        })
    );
    let overview_label = if is_ja { "一覧 (G)" } else { "Grid (G)" };
    let slide_view_label = if is_ja {
        "スライド表示"
    } else {
        "Slide view"
    };
    let _ = writeln!(
        out,
        "    <button type=\"button\" class=\"deck-btn\" id=\"btn-overview\" aria-pressed=\"false\" data-label-overview=\"{}\" data-label-slide=\"{}\">{}</button>",
        escape_attr(overview_label),
        escape_attr(slide_view_label),
        escape_html(overview_label)
    );
    let _ = writeln!(
        out,
        "    <button type=\"button\" class=\"deck-btn deck-link-secondary\" id=\"btn-print\">{}</button>",
        escape_html(if is_ja { "印刷 / PDF" } else { "Print / PDF" })
    );
    let _ = writeln!(
        out,
        "    <button type=\"button\" class=\"deck-btn deck-link-secondary\" id=\"btn-fullscreen\">{}</button>",
        escape_html(if is_ja {
            "全画面 (F)"
        } else {
            "Fullscreen (F)"
        })
    );
    out.push_str("  </nav>\n");
    out.push_str("</header>\n");
}

fn resolve_layout_name(slide: &SlideIr) -> String {
    if let Some(raw) = slide.directives.extra.get("layout") {
        let normalized = raw.trim().to_ascii_lowercase().replace('_', "-");
        if !normalized.is_empty() {
            return normalized;
        }
    }
    match slide.layout {
        SlideLayoutKind::Title => "cover".to_owned(),
        SlideLayoutKind::Section => "section".to_owned(),
        SlideLayoutKind::Compare => "compare".to_owned(),
        SlideLayoutKind::Timeline | SlideLayoutKind::Roadmap => "timeline".to_owned(),
        SlideLayoutKind::Cards => "cards".to_owned(),
        SlideLayoutKind::TwoColumn => "two-column".to_owned(),
        SlideLayoutKind::Blank => "blank".to_owned(),
        _ => {
            if slide.index == 0
                && !slide.blocks.is_empty()
                && slide.blocks.iter().all(|b| {
                    matches!(
                        b,
                        DocumentBlock::Heading { level: 1, .. } | DocumentBlock::Paragraph { .. }
                    )
                })
            {
                "cover".to_owned()
            } else {
                "content".to_owned()
            }
        }
    }
}

fn render_slide(out: &mut String, slide: &SlideIr, ctx: &RenderSlideCtx<'_>) -> Result<(), String> {
    let layout = resolve_layout_name(slide);
    let slide_num = slide.index + 1;
    let layout_class = match layout.as_str() {
        "cover" | "title" | "lead" => "slide-cover",
        "section" | "divider" => "slide-section",
        "layers" => "slide-layout-layers",
        "matrix" => "slide-layout-matrix",
        "timeline" => "slide-layout-timeline",
        "cards" => "slide-layout-cards",
        "compare" => "slide-layout-compare",
        "visual-top" => "slide-layout-visual-top",
        "two-column" => "slide-layout-two-column",
        "blank" => "slide-layout-blank",
        _ => "slide-layout-content",
    };

    let mut classes = vec!["slide", layout_class];
    if slide.index == 0 {
        classes.push("is-active");
    }
    let _ = writeln!(
        out,
        "<section class=\"{}\" id=\"slide-{slide_num}\" data-slide=\"{slide_num}\" data-layout=\"{}\" aria-label=\"{}\">",
        classes.join(" "),
        escape_attr(&layout),
        escape_attr(
            &slide
                .title
                .as_deref()
                .map(|t| format!("Slide {slide_num}: {t}"))
                .unwrap_or_else(|| format!("Slide {slide_num}"))
        )
    );

    // Optional chart directive converted from the first table in the slide.
    let mut consumed_table_idx: Option<usize> = None;
    let mut chart_html: Option<String> = None;
    if let Some(chart_spec) = slide.directives.extra.get("chart")
        && let Some((tbl_idx, tbl_block)) = slide
            .blocks
            .iter()
            .enumerate()
            .find(|(_, b)| matches!(b, DocumentBlock::Table { .. }))
        && let Some(rendered) = render_chart_directive(chart_spec, tbl_block, ctx.active_theme)?
    {
        consumed_table_idx = Some(tbl_idx);
        chart_html = Some(rendered);
    }

    // Extract primary slide heading (first H1 or H2).
    let title_idx = slide
        .blocks
        .iter()
        .position(|b| matches!(b, DocumentBlock::Heading { level: 1 | 2, .. }));

    let remaining: Vec<&DocumentBlock> = slide
        .blocks
        .iter()
        .enumerate()
        .filter(|(idx, _)| Some(*idx) != title_idx && Some(*idx) != consumed_table_idx)
        .map(|(_, b)| b)
        .collect();

    if matches!(layout.as_str(), "cover" | "title" | "lead") {
        render_cover_slide(out, slide, title_idx, &remaining, ctx);
    } else if matches!(layout.as_str(), "section" | "divider") {
        render_section_slide(out, slide, title_idx, &remaining, ctx);
    } else {
        render_content_slide(
            out,
            slide,
            &layout,
            title_idx,
            chart_html.as_deref(),
            &remaining,
            ctx,
        );
    }

    // Slide footer
    let paginate = slide.directives.paginate.unwrap_or(true);
    let footer_text = slide.directives.footer.as_deref().or(ctx.default_footer);
    if footer_text.is_some() || paginate || ctx.classification.is_some() {
        out.push_str("  <footer class=\"slide-footer\">\n");
        out.push_str("    <span class=\"slide-footer-left\">");
        if let Some(cls) = ctx.classification {
            let _ = write!(
                out,
                "<span class=\"slide-footer-tlp\">{}</span> ",
                escape_html(cls)
            );
        }
        if let Some(text) = footer_text {
            out.push_str(&escape_html(text));
        }
        out.push_str("</span>\n");
        if paginate {
            let _ = writeln!(
                out,
                "    <span class=\"slide-footer-num\">{slide_num} / {}</span>",
                ctx.total_slides
            );
        }
        out.push_str("  </footer>\n");
    }

    out.push_str("</section>\n");
    Ok(())
}

fn render_cover_slide(
    out: &mut String,
    slide: &SlideIr,
    title_idx: Option<usize>,
    remaining: &[&DocumentBlock],
    ctx: &RenderSlideCtx<'_>,
) {
    out.push_str("  <div class=\"slide-cover-inner\">\n");
    let has_pills = ctx.deck_options.brand.is_some()
        || ctx.deck_options.doc_id.is_some()
        || ctx.classification.is_some()
        || ctx.deck_options.status.is_some()
        || ctx.draft;
    if has_pills {
        out.push_str("    <div class=\"slide-cover-meta\">\n");
        if let Some(brand) = ctx
            .deck_options
            .brand
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            let _ = writeln!(
                out,
                "      <span class=\"cover-pill cover-pill-brand\">{}</span>",
                escape_html(brand)
            );
        }
        if let Some(id) = ctx
            .deck_options
            .doc_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            let _ = writeln!(
                out,
                "      <span class=\"cover-pill cover-pill-id\">{}</span>",
                escape_html(id)
            );
        }
        if let Some(status) = ctx
            .deck_options
            .status
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            let _ = writeln!(
                out,
                "      <span class=\"cover-pill cover-pill-status\">{}</span>",
                escape_html(status)
            );
        } else if ctx.draft {
            out.push_str("      <span class=\"cover-pill cover-pill-status\">DRAFT</span>\n");
        }
        if let Some(cls) = ctx.classification {
            let _ = writeln!(
                out,
                "      <span class=\"cover-pill cover-pill-tlp\">{}</span>",
                escape_html(cls)
            );
        }
        out.push_str("    </div>\n");
    }

    if let Some(idx) = title_idx
        && let DocumentBlock::Heading { inlines, .. } = &slide.blocks[idx]
    {
        out.push_str("    <h1 class=\"slide-cover-title\">");
        render_inlines(out, inlines);
        out.push_str("</h1>\n");
    } else if let Some(title) = ctx
        .deck
        .metadata
        .as_ref()
        .and_then(|m| m.values.get("title"))
        .and_then(Value::as_str)
    {
        let _ = writeln!(
            out,
            "    <h1 class=\"slide-cover-title\">{}</h1>",
            escape_html(title)
        );
    }

    if let Some(sub) = ctx.subtitle {
        let _ = writeln!(
            out,
            "    <p class=\"slide-cover-subtitle\">{}</p>",
            escape_html(sub)
        );
    }

    let mut lead_rendered = false;
    let mut rest_html = String::new();
    for block in remaining {
        if !lead_rendered && let DocumentBlock::Paragraph { inlines, .. } = block {
            out.push_str("    <p class=\"slide-cover-lead\">");
            render_inlines(out, inlines);
            out.push_str("</p>\n");
            lead_rendered = true;
            continue;
        }
        render_block(&mut rest_html, block, ctx.active_theme);
    }
    if !rest_html.is_empty() {
        out.push_str("    <div class=\"slide-cover-body\">\n");
        out.push_str(&rest_html);
        out.push_str("    </div>\n");
    }
    out.push_str("  </div>\n");
}

fn render_section_slide(
    out: &mut String,
    slide: &SlideIr,
    title_idx: Option<usize>,
    remaining: &[&DocumentBlock],
    ctx: &RenderSlideCtx<'_>,
) {
    out.push_str("  <div class=\"slide-section-inner\">\n");
    if let Some(kicker) = slide.directives.extra.get("kicker") {
        let _ = writeln!(
            out,
            "    <div class=\"slide-kicker\">{}</div>",
            escape_html(kicker)
        );
    }
    if let Some(idx) = title_idx
        && let DocumentBlock::Heading { inlines, .. } = &slide.blocks[idx]
    {
        out.push_str("    <h2 class=\"slide-section-title\">");
        render_inlines(out, inlines);
        out.push_str("</h2>\n");
    }
    for block in remaining {
        render_block(out, block, ctx.active_theme);
    }
    out.push_str("  </div>\n");
}

fn render_content_slide(
    out: &mut String,
    slide: &SlideIr,
    layout: &str,
    title_idx: Option<usize>,
    chart_html: Option<&str>,
    remaining: &[&DocumentBlock],
    ctx: &RenderSlideCtx<'_>,
) {
    let kicker = slide.directives.extra.get("kicker").map(String::as_str);
    let takeaway = slide.directives.extra.get("takeaway").map(String::as_str);

    if title_idx.is_some() || kicker.is_some() || takeaway.is_some() {
        out.push_str("  <header class=\"slide-header\">\n");
        if let Some(k) = kicker {
            let _ = writeln!(
                out,
                "    <div class=\"slide-kicker\">{}</div>",
                escape_html(k)
            );
        }
        if let Some(idx) = title_idx
            && let DocumentBlock::Heading { inlines, .. } = &slide.blocks[idx]
        {
            out.push_str("    <h2 class=\"slide-title\">");
            render_inlines(out, inlines);
            out.push_str("</h2>\n");
        }
        if let Some(t) = takeaway {
            let _ = writeln!(
                out,
                "    <p class=\"slide-takeaway\">{}</p>",
                escape_html(t)
            );
        }
        out.push_str("  </header>\n");
    }

    match layout {
        "visual-top" => {
            let mut visuals = String::new();
            let mut narrative = String::new();
            if let Some(ch) = chart_html {
                visuals.push_str(ch);
            }
            for block in remaining {
                if is_visual_block(block) {
                    render_block(&mut visuals, block, ctx.active_theme);
                } else {
                    render_block(&mut narrative, block, ctx.active_theme);
                }
            }
            if !visuals.is_empty() {
                out.push_str("  <div class=\"slide-visual-area\">\n");
                out.push_str(&visuals);
                out.push_str("  </div>\n");
            }
            if !narrative.is_empty() {
                out.push_str("  <div class=\"slide-points\">\n");
                out.push_str(&narrative);
                out.push_str("  </div>\n");
            }
        }
        "layers" | "matrix" | "timeline" | "cards" | "compare" => {
            let (preamble, sections) = split_h3_sections(remaining);
            if !preamble.is_empty() {
                out.push_str("  <div class=\"slide-preamble\">\n");
                for block in preamble {
                    render_block(out, block, ctx.active_theme);
                }
                out.push_str("  </div>\n");
            }
            if let Some(ch) = chart_html {
                out.push_str("  <div class=\"slide-visual-area\">\n");
                out.push_str(ch);
                out.push_str("  </div>\n");
            }
            if !sections.is_empty() {
                match layout {
                    "layers" => {
                        out.push_str("  <div class=\"slide-layers\">\n");
                        for (heading, blocks) in sections {
                            out.push_str("    <section class=\"slide-layer\">\n");
                            out.push_str("      <h3 class=\"slide-layer-title\">");
                            render_inlines(out, heading);
                            out.push_str("</h3>\n");
                            out.push_str("      <div class=\"slide-layer-body\">\n");
                            for b in blocks {
                                render_block(out, b, ctx.active_theme);
                            }
                            out.push_str("      </div>\n");
                            out.push_str("    </section>\n");
                        }
                        out.push_str("  </div>\n");
                    }
                    "matrix" => {
                        out.push_str("  <div class=\"slide-matrix\">\n");
                        for (heading, blocks) in sections {
                            out.push_str("    <section class=\"slide-card slide-matrix-cell\">\n");
                            out.push_str("      <h3 class=\"slide-card-title\">");
                            render_inlines(out, heading);
                            out.push_str("</h3>\n");
                            for b in blocks {
                                render_block(out, b, ctx.active_theme);
                            }
                            out.push_str("    </section>\n");
                        }
                        out.push_str("  </div>\n");
                    }
                    "timeline" => {
                        let _ = writeln!(
                            out,
                            "  <ol class=\"slide-timeline\" data-count=\"{}\">",
                            sections.len()
                        );
                        for (i, (heading, blocks)) in sections.into_iter().enumerate() {
                            out.push_str("    <li class=\"slide-timeline-step\">\n");
                            let _ = writeln!(
                                out,
                                "      <span class=\"slide-step-num\" aria-hidden=\"true\">{}</span>",
                                i + 1
                            );
                            out.push_str("      <h3 class=\"slide-step-title\">");
                            render_inlines(out, heading);
                            out.push_str("</h3>\n");
                            out.push_str("      <div class=\"slide-step-body\">\n");
                            for b in blocks {
                                render_block(out, b, ctx.active_theme);
                            }
                            out.push_str("      </div>\n");
                            out.push_str("    </li>\n");
                        }
                        out.push_str("  </ol>\n");
                    }
                    "cards" => {
                        let _ = writeln!(
                            out,
                            "  <div class=\"slide-cards\" data-count=\"{}\">",
                            sections.len()
                        );
                        for (heading, blocks) in sections {
                            out.push_str("    <section class=\"slide-card\">\n");
                            out.push_str("      <h3 class=\"slide-card-title\">");
                            render_inlines(out, heading);
                            out.push_str("</h3>\n");
                            for b in blocks {
                                render_block(out, b, ctx.active_theme);
                            }
                            out.push_str("    </section>\n");
                        }
                        out.push_str("  </div>\n");
                    }
                    "compare" => {
                        out.push_str("  <div class=\"slide-compare\">\n");
                        for (i, (heading, blocks)) in sections.into_iter().enumerate() {
                            let side_cls = if i == 0 {
                                "slide-compare-panel is-left"
                            } else {
                                "slide-compare-panel is-right"
                            };
                            let _ = writeln!(out, "    <section class=\"{side_cls}\">");
                            out.push_str("      <h3 class=\"slide-compare-title\">");
                            render_inlines(out, heading);
                            out.push_str("</h3>\n");
                            for b in blocks {
                                render_block(out, b, ctx.active_theme);
                            }
                            out.push_str("    </section>\n");
                        }
                        out.push_str("  </div>\n");
                    }
                    _ => {}
                }
            }
        }
        "two-column" => {
            let (preamble, sections) = split_h3_sections(remaining);
            if !preamble.is_empty() {
                out.push_str("  <div class=\"slide-preamble\">\n");
                for block in preamble {
                    render_block(out, block, ctx.active_theme);
                }
                out.push_str("  </div>\n");
            }
            out.push_str("  <div class=\"slide-two-col\">\n");
            if let Some(ch) = chart_html {
                out.push_str("    <div class=\"slide-col slide-col-visual\">");
                out.push_str(ch);
                out.push_str("</div>\n");
            }
            if !sections.is_empty() {
                for (heading, blocks) in sections {
                    out.push_str("    <div class=\"slide-col\"><h3>");
                    render_inlines(out, heading);
                    out.push_str("</h3>");
                    for b in blocks {
                        render_block(out, b, ctx.active_theme);
                    }
                    out.push_str("</div>\n");
                }
            } else {
                out.push_str("    <div class=\"slide-col\">");
                for b in remaining {
                    render_block(out, b, ctx.active_theme);
                }
                out.push_str("</div>\n");
            }
            out.push_str("  </div>\n");
        }
        _ => {
            out.push_str("  <div class=\"slide-body\">\n");
            if let Some(ch) = chart_html {
                out.push_str(ch);
            }
            for block in remaining {
                render_block(out, block, ctx.active_theme);
            }
            out.push_str("  </div>\n");
        }
    }
}

pub(crate) const SLIDES_CSS: &str = include_str!("../assets/slides_deck.css");

pub(crate) const SLIDES_JS: &str = include_str!("../assets/slides_deck.js");

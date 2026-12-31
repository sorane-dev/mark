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

fn is_visual_block(block: &DocumentBlock) -> bool {
    match block {
        DocumentBlock::Figure { .. } => true,
        DocumentBlock::CodeFence { language, .. } => {
            crate::is_registered_fence_language(&language.to_ascii_lowercase())
        }
        _ => false,
    }
}

type H3Section<'a> = (&'a [DocumentInline], Vec<&'a DocumentBlock>);

fn split_h3_sections<'a>(
    blocks: &'a [&'a DocumentBlock],
) -> (Vec<&'a DocumentBlock>, Vec<H3Section<'a>>) {
    let mut preamble = Vec::new();
    let mut sections: Vec<H3Section<'a>> = Vec::new();
    for &block in blocks {
        if let DocumentBlock::Heading {
            level: 3, inlines, ..
        } = block
        {
            sections.push((inlines.as_slice(), Vec::new()));
        } else if let Some((_, items)) = sections.last_mut() {
            items.push(block);
        } else {
            preamble.push(block);
        }
    }
    (preamble, sections)
}

#[cfg(feature = "diagrams")]
fn parse_chart_directive(raw: &str) -> Option<(String, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let kind = parts.next()?.trim().to_ascii_lowercase();
    if kind.is_empty() {
        return None;
    }
    let title = parts
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|rest| {
            if (rest.starts_with('"') && rest.ends_with('"') && rest.len() >= 2)
                || (rest.starts_with('\'') && rest.ends_with('\'') && rest.len() >= 2)
            {
                rest[1..rest.len() - 1].to_owned()
            } else {
                rest.to_owned()
            }
        });
    Some((kind, title))
}

#[cfg(feature = "diagrams")]
fn parse_numeric_cell(raw: &str) -> Option<(f64, bool)> {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        match ch {
            '０'..='９' => cleaned.push((b'0' + (ch as u32 - '０' as u32) as u8) as char),
            '．' => cleaned.push('.'),
            '，' | ',' | ' ' | '\u{3000}' | '_' => {}
            '－' | '−' => cleaned.push('-'),
            '％' => cleaned.push('%'),
            _ => cleaned.push(ch),
        }
    }
    let is_pct = cleaned.ends_with('%');
    let num_str = cleaned.strip_suffix('%').unwrap_or(&cleaned);
    let val = num_str.parse::<f64>().ok()?;
    val.is_finite().then_some((val, is_pct))
}

#[cfg(feature = "diagrams")]
fn render_chart_directive(
    directive: &str,
    table: &DocumentBlock,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    let DocumentBlock::Table { headers, rows, .. } = table else {
        return Ok(None);
    };
    let Some((kind, title)) = parse_chart_directive(directive) else {
        return Ok(None);
    };
    if rows.is_empty() {
        return Ok(None);
    }
    let header_row = headers.first();
    let num_cols = header_row
        .map(|h| h.cells.len())
        .or_else(|| rows.first().map(|r| r.cells.len()))
        .unwrap_or(0);
    if num_cols < 2 {
        return Ok(None);
    }

    let mut categories = Vec::with_capacity(rows.len());
    for row in rows {
        categories.push(
            row.cells
                .first()
                .map(|c| c.text.trim().to_owned())
                .unwrap_or_default(),
        );
    }

    let mut all_pct = true;
    let mut series_entries = Vec::new();
    let mut alt_pairs = Vec::new();
    for col in 1..num_cols {
        let name = header_row
            .and_then(|h| h.cells.get(col))
            .map(|c| c.text.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Series {col}"));
        let mut values = Vec::with_capacity(rows.len());
        for (row_idx, row) in rows.iter().enumerate() {
            let cell_text = row.cells.get(col).map(|c| c.text.as_str()).unwrap_or("");
            let Some((val, is_pct)) = parse_numeric_cell(cell_text) else {
                return Ok(None);
            };
            if !is_pct {
                all_pct = false;
            }
            values.push(val);
            if col == 1
                && let Some(cat) = categories.get(row_idx)
            {
                alt_pairs.push(format!("{cat}: {cell_text}"));
            }
        }
        series_entries.push((name, values));
    }

    let mut yaml = String::new();
    let _ = writeln!(yaml, "type: {}", yaml_quote(&kind));
    if let Some(ref t) = title {
        let _ = writeln!(yaml, "title: {}", yaml_quote(t));
    }
    yaml.push_str("width: 960\nheight: 360\nshow_values: true\n");
    if all_pct {
        yaml.push_str("unit: \"%\"\n");
    }
    yaml.push_str("categories:\n");
    for cat in &categories {
        let _ = writeln!(yaml, "  - {}", yaml_quote(cat));
    }
    yaml.push_str("series:\n");
    for (name, values) in &series_entries {
        let _ = writeln!(yaml, "  - name: {}", yaml_quote(name));
        yaml.push_str("    values:\n");
        for v in values {
            let _ = writeln!(yaml, "      - {v}");
        }
    }

    let rendered = match theme {
        Some(t) => crate::render_fence_svg_with_theme(&yaml, "chart", t),
        None => crate::render_fence_svg(&yaml, "chart"),
    };
    let Some(res) = rendered else {
        return Ok(None);
    };
    let fence_svg = res.map_err(|e| format!("slide chart render failed: {e}"))?;
    let encoded = BASE64_STANDARD.encode(fence_svg.svg.as_bytes());
    let alt = match &title {
        Some(t) if !alt_pairs.is_empty() => format!("{t} ({})", alt_pairs.join(", ")),
        Some(t) => t.clone(),
        None => alt_pairs.join(", "),
    };
    let mut out = String::new();
    out.push_str("<figure class=\"slide-figure\">\n");
    let _ = writeln!(
        out,
        "  <img class=\"slide-chart-img\" src=\"data:image/svg+xml;base64,{encoded}\" alt=\"{}\">",
        escape_attr(&alt)
    );
    out.push_str("</figure>\n");
    Ok(Some(out))
}

#[cfg(not(feature = "diagrams"))]
fn render_chart_directive(
    _directive: &str,
    _table: &DocumentBlock,
    _theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(feature = "diagrams")]
fn yaml_quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{}\"", s.replace('"', "\\\"")))
}

fn render_block(out: &mut String, block: &DocumentBlock, theme: Option<&Theme>) {
    match block {
        DocumentBlock::Heading { level, inlines, .. } => {
            let lvl = (*level).clamp(1, 6);
            let _ = write!(out, "<h{lvl}>");
            render_inlines(out, inlines);
            let _ = writeln!(out, "</h{lvl}>");
        }
        DocumentBlock::Paragraph { inlines, .. } => {
            out.push_str("<p>");
            render_inlines(out, inlines);
            out.push_str("</p>\n");
        }
        DocumentBlock::List {
            ordered,
            start,
            items,
            ..
        } => {
            if *ordered {
                if *start != 1 {
                    let _ = writeln!(out, "<ol start=\"{start}\">");
                } else {
                    out.push_str("<ol>\n");
                }
            } else {
                out.push_str("<ul>\n");
            }
            for item in items {
                out.push_str("<li>");
                if let Some(checked) = item.checked {
                    let checked_attr = if checked { " checked" } else { "" };
                    let _ = write!(out, "<input type=\"checkbox\" disabled{checked_attr}> ");
                }
                if item.blocks.len() == 1
                    && let DocumentBlock::Paragraph { inlines, .. } = &item.blocks[0]
                {
                    render_inlines(out, inlines);
                } else {
                    for b in &item.blocks {
                        render_block(out, b, theme);
                    }
                }
                out.push_str("</li>\n");
            }
            out.push_str(if *ordered { "</ol>\n" } else { "</ul>\n" });
        }
        DocumentBlock::Table {
            caption,
            alignments,
            headers,
            rows,
            ..
        } => {
            out.push_str("<div class=\"slide-table-wrap\"><table class=\"slide-table\">\n");
            if let Some(cap) = caption {
                let _ = writeln!(out, "<caption>{}</caption>", escape_html(cap));
            }
            if !headers.is_empty() {
                out.push_str("<thead>\n");
                for row in headers {
                    render_table_row(out, row, alignments, true);
                }
                out.push_str("</thead>\n");
            }
            if !rows.is_empty() {
                out.push_str("<tbody>\n");
                for row in rows {
                    render_table_row(out, row, alignments, false);
                }
                out.push_str("</tbody>\n");
            }
            out.push_str("</table></div>\n");
        }
        DocumentBlock::BlockQuote { blocks, .. } => {
            out.push_str("<blockquote class=\"slide-quote\">\n");
            for b in blocks {
                render_block(out, b, theme);
            }
            out.push_str("</blockquote>\n");
        }
        DocumentBlock::Callout {
            tone,
            title,
            blocks,
            ..
        } => {
            let _ = writeln!(
                out,
                "<aside class=\"slide-callout slide-callout-{}\">",
                escape_attr(tone)
            );
            if let Some(t) = title {
                let _ = writeln!(
                    out,
                    "<div class=\"slide-callout-title\">{}</div>",
                    escape_html(t)
                );
            }
            for b in blocks {
                render_block(out, b, theme);
            }
            out.push_str("</aside>\n");
        }
        DocumentBlock::Container {
            kind,
            title,
            blocks,
            ..
        } => {
            let _ = writeln!(
                out,
                "<div class=\"slide-container slide-container-{}\">",
                escape_attr(kind)
            );
            if let Some(t) = title {
                let _ = writeln!(
                    out,
                    "<div class=\"slide-container-title\">{}</div>",
                    escape_html(t)
                );
            }
            for b in blocks {
                render_block(out, b, theme);
            }
            out.push_str("</div>\n");
        }
        DocumentBlock::CodeFence {
            language,
            info,
            source,
            ..
        } => {
            let rendered_svg = match theme {
                Some(t) => crate::render_fence_svg_with_theme(source, info, t),
                None => crate::render_fence_svg(source, info),
            };
            if let Some(Ok(fence_svg)) = rendered_svg {
                let encoded = BASE64_STANDARD.encode(fence_svg.svg.as_bytes());
                let alt = if fence_svg.alt.is_empty() {
                    language.as_str()
                } else {
                    fence_svg.alt.as_str()
                };
                let _ = writeln!(
                    out,
                    "<figure class=\"slide-figure\"><img class=\"slide-svg-img\" src=\"data:image/svg+xml;base64,{encoded}\" alt=\"{}\"></figure>",
                    escape_attr(alt)
                );
            } else {
                let rendered_fence = match theme {
                    Some(t) => crate::render_fence_with_theme(source, info, t),
                    None => crate::render_fence(source, info),
                };
                if let Some(Ok(fragment)) = rendered_fence {
                    out.push_str(&enforce_strict_csp(&fragment));
                    out.push('\n');
                } else {
                    let lang_clean = language.trim();
                    let highlighted = crate::highlight::highlight_code(lang_clean, source);
                    let cls = if lang_clean.is_empty() {
                        "slide-code".to_owned()
                    } else {
                        format!("slide-code language-{}", escape_attr(lang_clean))
                    };
                    let _ = write!(out, "<pre class=\"slide-pre\"><code class=\"{cls}\">");
                    if let Some(h) = highlighted {
                        out.push_str(&h);
                    } else {
                        out.push_str(&escape_html(source));
                    }
                    out.push_str("</code></pre>\n");
                }
            }
        }
        DocumentBlock::MathBlock { tex, .. } => {
            let _ = writeln!(out, "<pre class=\"slide-math\">{}</pre>", escape_html(tex));
        }
        DocumentBlock::Figure {
            src, alt, caption, ..
        } => {
            if is_safe_img_src(src) {
                out.push_str("<figure class=\"slide-figure\">");
                let _ = write!(
                    out,
                    "<img src=\"{}\" alt=\"{}\">",
                    escape_attr(src),
                    escape_attr(alt)
                );
                if !caption.is_empty() {
                    out.push_str("<figcaption class=\"slide-figcaption\">");
                    render_inlines(out, caption);
                    out.push_str("</figcaption>");
                }
                out.push_str("</figure>\n");
            }
        }
        DocumentBlock::DefinitionList { items, .. } => {
            out.push_str("<dl class=\"slide-dl\">\n");
            for item in items {
                out.push_str("<dt>");
                render_inlines(out, &item.term);
                out.push_str("</dt>\n");
                for def in &item.definitions {
                    out.push_str("<dd>");
                    for b in def {
                        render_block(out, b, theme);
                    }
                    out.push_str("</dd>\n");
                }
            }
            out.push_str("</dl>\n");
        }
        DocumentBlock::ThematicBreak { .. } => {
            out.push_str("<hr>\n");
        }
        DocumentBlock::Toc { .. }
        | DocumentBlock::Bibliography { .. }
        | DocumentBlock::AutoList { .. } => {}
        DocumentBlock::RawHtml { html, .. } => {
            let lower = html.to_ascii_lowercase();
            if lower.contains("<style") || lower.contains("<script") {
                return;
            }
            out.push_str(&enforce_strict_csp(html));
            out.push('\n');
        }
    }
}

fn render_table_row(
    out: &mut String,
    row: &DocumentTableRow,
    alignments: &[Option<FenceTableAlign>],
    is_header: bool,
) {
    out.push_str("<tr>");
    let tag = if is_header { "th" } else { "td" };
    for (idx, cell) in row.cells.iter().enumerate() {
        let align = cell
            .align
            .or_else(|| alignments.get(idx).copied().flatten());
        let align_cls = match align {
            Some(FenceTableAlign::Right) => " class=\"align-right\"",
            Some(FenceTableAlign::Center) => " class=\"align-center\"",
            Some(FenceTableAlign::Left) => " class=\"align-left\"",
            None => "",
        };
        let _ = write!(out, "<{tag}{align_cls}");
        if is_header {
            out.push_str(" scope=\"col\"");
        }
        if cell.colspan > 1 {
            let _ = write!(out, " colspan=\"{}\"", cell.colspan);
        }
        if cell.rowspan > 1 {
            let _ = write!(out, " rowspan=\"{}\"", cell.rowspan);
        }
        out.push('>');
        render_inlines(out, &cell.inlines);
        let _ = write!(out, "</{tag}>");
    }
    out.push_str("</tr>\n");
}

fn render_inlines(out: &mut String, inlines: &[DocumentInline]) {
    for inline in inlines {
        match inline {
            DocumentInline::Text { text } => out.push_str(&escape_html(text)),
            DocumentInline::Strong { children } => {
                out.push_str("<strong>");
                render_inlines(out, children);
                out.push_str("</strong>");
            }
            DocumentInline::Emphasis { children } => {
                out.push_str("<em>");
                render_inlines(out, children);
                out.push_str("</em>");
            }
            DocumentInline::Strikethrough { children } => {
                out.push_str("<del>");
                render_inlines(out, children);
                out.push_str("</del>");
            }
            DocumentInline::Underline { children } => {
                out.push_str("<u>");
                render_inlines(out, children);
                out.push_str("</u>");
            }
            DocumentInline::Highlight { children }
            | DocumentInline::CriticHighlight { children } => {
                out.push_str("<mark>");
                render_inlines(out, children);
                out.push_str("</mark>");
            }
            DocumentInline::Superscript { children } => {
                out.push_str("<sup>");
                render_inlines(out, children);
                out.push_str("</sup>");
            }
            DocumentInline::Subscript { children } => {
                out.push_str("<sub>");
                render_inlines(out, children);
                out.push_str("</sub>");
            }
            DocumentInline::Code { text } => {
                out.push_str("<code>");
                out.push_str(&escape_html(text));
                out.push_str("</code>");
            }
            DocumentInline::Math { tex, .. } => {
                out.push_str("<code class=\"slide-math-inline\">");
                out.push_str(&escape_html(tex));
                out.push_str("</code>");
            }
            DocumentInline::Ruby { base, ruby } => {
                let _ = write!(
                    out,
                    "<ruby>{}<rp>(</rp><rt>{}</rt><rp>)</rp></ruby>",
                    escape_html(base),
                    escape_html(ruby)
                );
            }
            DocumentInline::JapaneseStyle { text, .. } => out.push_str(&escape_html(text)),
            DocumentInline::Link {
                href,
                title,
                children,
            } => {
                if is_safe_href(href) {
                    let _ = write!(out, "<a href=\"{}\"", escape_attr(href));
                    if let Some(t) = title {
                        let _ = write!(out, " title=\"{}\"", escape_attr(t));
                    }
                    out.push('>');
                    render_inlines(out, children);
                    out.push_str("</a>");
                } else {
                    render_inlines(out, children);
                }
            }
            DocumentInline::Image { src, alt, title } => {
                if is_safe_img_src(src) {
                    let _ = write!(
                        out,
                        "<img src=\"{}\" alt=\"{}\"",
                        escape_attr(src),
                        escape_attr(alt)
                    );
                    if let Some(t) = title {
                        let _ = write!(out, " title=\"{}\"", escape_attr(t));
                    }
                    out.push('>');
                }
            }
            DocumentInline::CrossRef { raw, label, .. } => {
                out.push_str(&escape_html(label.as_deref().unwrap_or(raw)));
            }
            DocumentInline::Citation { raw, formatted, .. } => {
                out.push_str(&escape_html(formatted.as_deref().unwrap_or(raw)));
            }
            DocumentInline::FootnoteRef { label, number, .. } => {
                let text = number
                    .map(|n| format!("[{n}]"))
                    .unwrap_or_else(|| format!("[{label}]"));
                let _ = write!(out, "<sup>{}</sup>", escape_html(&text));
            }
            DocumentInline::TermRef { display, .. }
            | DocumentInline::EntityRef { display, .. }
            | DocumentInline::WikiLink { display, .. } => out.push_str(&escape_html(display)),
            DocumentInline::CriticIns { children } => {
                out.push_str("<ins>");
                render_inlines(out, children);
                out.push_str("</ins>");
            }
            DocumentInline::CriticDel { children } => {
                out.push_str("<del>");
                render_inlines(out, children);
                out.push_str("</del>");
            }
            DocumentInline::CriticComment { .. } => {}
            DocumentInline::IndexTerm { text, .. } => out.push_str(&escape_html(text)),
            DocumentInline::Sidenote { text } => {
                let _ = write!(
                    out,
                    " <span class=\"slide-sidenote\">{}</span>",
                    escape_html(text)
                );
            }
            DocumentInline::SoftBreak => out.push('\n'),
            DocumentInline::HardBreak => out.push_str("<br>"),
            DocumentInline::RawHtml { html } => out.push_str(&escape_html(html)),
        }
    }
}

fn is_safe_href(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty()
        || s.starts_with("//")
        || s.chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\'))
    {
        return false;
    }
    if let Some((scheme, _)) = s.split_once(':') {
        let is_scheme = !scheme.is_empty()
            && scheme.as_bytes()[0].is_ascii_alphabetic()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
        if is_scheme {
            let lower = scheme.to_ascii_lowercase();
            return matches!(lower.as_str(), "https" | "http" | "mailto");
        }
    }
    true
}

fn is_safe_img_src(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty()
        || s.starts_with("//")
        || s.chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\'))
    {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("data:") {
        return lower.starts_with("data:image/png;base64,")
            || lower.starts_with("data:image/jpeg;base64,")
            || lower.starts_with("data:image/webp;base64,")
            || lower.starts_with("data:image/svg+xml;base64,");
    }
    is_safe_href(s)
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Remove any stray `<style>...</style>` blocks, `style="..."` attributes, and inline `on*=`
/// event handlers so the emitted HTML passes Strict-CSP (`style-src 'self'; script-src 'self'`).
fn enforce_strict_csp(html: &str) -> String {
    static STYLE_TAG_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?is)<style\b[^>]*>.*?</style>").expect("valid style tag regex")
    });
    static STYLE_ATTR_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"(?i)\s+style\s*=\s*(?:"[^"]*"|'[^']*')"#).expect("valid style attr regex")
    });
    static ON_ATTR_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r#"(?i)\s+on[a-z]+\s*=\s*(?:"[^"]*"|'[^']*')"#).expect("valid on* attr regex")
    });
    let no_style_tag = STYLE_TAG_RE.replace_all(html, "");
    let no_style_attr = STYLE_ATTR_RE.replace_all(&no_style_tag, "");
    ON_ATTR_RE.replace_all(&no_style_attr, "").into_owned()
}

pub(crate) const SLIDES_CSS: &str = r#"/* Strict-CSP compliant interactive 16:9 Slide Deck stylesheet (DADS v2.1) */
*, *::before, *::after {
  box-sizing: border-box;
}

html, body {
  margin: 0;
  padding: 0;
  height: 100%;
  font-family: "Noto Sans JP", "Noto Sans CJK JP", system-ui, -apple-system, sans-serif;
  background: #e9eef7;
  color: var(--color-neutral-solid-gray-900, #1a1a1a);
  -webkit-font-smoothing: antialiased;
}

/* Top chrome bar */
.deck-toolbar {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  z-index: 100;
  height: 48px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 0 16px;
  background: #00118f;
  color: #ffffff;
  font-size: 13px;
  box-shadow: 0 2px 6px rgba(0, 17, 143, 0.2);
}

.deck-brand {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.deck-brand-badge {
  font-weight: 700;
  font-size: 12px;
  background: #ffffff;
  color: #00118f;
  border-radius: 4px;
  padding: 2px 8px;
  white-space: nowrap;
}

.deck-doc-id {
  font-family: "Noto Sans Mono", ui-monospace, monospace;
  font-weight: 700;
  font-size: 12px;
  background: #0017c1;
  border: 1px solid rgba(255, 255, 255, 0.35);
  border-radius: 4px;
  padding: 2px 7px;
  white-space: nowrap;
}

.deck-tlp {
  font-family: "Noto Sans Mono", ui-monospace, monospace;
  font-weight: 700;
  font-size: 11px;
  background: #000000;
  color: #ffffff;
  border-radius: 3px;
  padding: 2px 6px;
  white-space: nowrap;
}

.deck-status {
  font-weight: 700;
  font-size: 11px;
  background: #fff3e6;
  color: #c74700;
  border-radius: 3px;
  padding: 2px 6px;
  white-space: nowrap;
}

.deck-title-short {
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.deck-controls {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.deck-btn,
.deck-link {
  appearance: none;
  border: 1px solid rgba(255, 255, 255, 0.35);
  background: rgba(255, 255, 255, 0.12);
  color: #ffffff;
  text-decoration: none;
  font: inherit;
  font-size: 12px;
  font-weight: 600;
  padding: 4px 10px;
  border-radius: 4px;
  cursor: pointer;
  white-space: nowrap;
}

.deck-btn:hover,
.deck-link:hover,
.deck-btn:focus-visible,
.deck-link:focus-visible {
  background: rgba(255, 255, 255, 0.26);
  outline: 2px solid #ffffff;
  outline-offset: 1px;
}

.deck-btn:disabled {
  opacity: 0.4;
  cursor: default;
}

.deck-counter {
  font-family: "Noto Sans Mono", ui-monospace, monospace;
  font-size: 12px;
  font-weight: 700;
  padding: 0 6px;
  min-width: 58px;
  text-align: center;
}

/* Main stage */
.deck-stage {
  padding: 64px 20px 28px 20px;
  min-height: 100vh;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
}

body.is-interactive .slide {
  display: none;
}

body.is-interactive .slide.is-active {
  display: flex;
}

/* Grid overview mode */
body.is-overview .deck-stage {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(360px, 1fr));
  gap: 20px;
  align-items: stretch;
  justify-content: center;
  max-width: 1520px;
  margin: 0 auto;
}

body.is-overview .slide {
  display: flex;
  cursor: pointer;
  aspect-ratio: 16 / 9;
  width: 100%;
  max-width: none;
  padding: 16px 20px;
  font-size: 0.62em;
  overflow: hidden;
  transition: transform 0.12s ease, box-shadow 0.12s ease;
}

body.is-overview .slide:hover {
  transform: translateY(-2px);
  box-shadow: 0 8px 24px rgba(0, 23, 193, 0.22);
}

body.is-overview .slide.is-active {
  outline: 3px solid #0017c1;
}

/* Slide card (16:9 responsive stage) */
.slide {
  position: relative;
  width: min(1240px, calc(100vw - 40px));
  aspect-ratio: 16 / 9;
  background: #ffffff;
  border-top: 6px solid #0017c1;
  border-radius: 6px;
  box-shadow: 0 10px 30px rgba(0, 17, 143, 0.14);
  padding: 24px 36px 18px 36px;
  margin-bottom: 24px;
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: 10px;
  overflow: hidden;
}

body.is-interactive .slide {
  margin-bottom: 0;
  max-height: calc(100vh - 88px);
}

body.is-draft .slide::after {
  content: "DRAFT";
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 120px;
  font-weight: 800;
  letter-spacing: 0.12em;
  color: rgba(0, 23, 193, 0.045);
  transform: rotate(-24deg);
  pointer-events: none;
  z-index: 0;
}

.slide > * {
  position: relative;
  z-index: 1;
}

/* Header inside slide */
.slide-header {
  display: flex;
  flex-direction: column;
  gap: 4px;
  border-bottom: 2px solid #d9e6ff;
  padding-bottom: 8px;
  flex-shrink: 0;
}

.slide-kicker {
  font-size: 12px;
  font-weight: 700;
  color: #0017c1;
  letter-spacing: 0.04em;
}

.slide-title {
  margin: 0;
  font-size: clamp(20px, 2.2vw, 28px);
  line-height: 1.25;
  color: #00118f;
}

.slide-takeaway {
  margin: 4px 0 0 0;
  font-size: clamp(12px, 1.15vw, 14.5px);
  line-height: 1.45;
  color: #1a1a1a;
  background: #e8f1fe;
  border-left: 4px solid #0017c1;
  padding: 5px 10px;
  border-radius: 0 4px 4px 0;
}

/* Cover slide */
.slide-cover {
  background: linear-gradient(135deg, #ffffff 0%, #f4f8ff 72%, #e8f1fe 100%);
  border-top: 10px solid #0017c1;
  padding: 40px 52px 24px 52px;
}

.slide-cover-inner {
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 12px;
}

.slide-cover-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
  margin-bottom: 6px;
}

.cover-pill {
  font-family: "Noto Sans Mono", ui-monospace, monospace;
  font-size: 12px;
  font-weight: 700;
  padding: 3px 9px;
  border-radius: 4px;
}

.cover-pill-brand {
  background: #e8f1fe;
  color: #00118f;
  border: 1px solid #0017c1;
}

.cover-pill-id {
  background: #0017c1;
  color: #ffffff;
}

.cover-pill-status {
  background: #fff3e6;
  color: #c74700;
  border: 1px solid #c74700;
}

.cover-pill-tlp {
  background: #1a1a1a;
  color: #ffffff;
}

.slide-cover-title {
  margin: 0;
  font-size: clamp(28px, 3.4vw, 44px);
  line-height: 1.25;
  color: #00118f;
  border-bottom: 3px solid #0017c1;
  padding-bottom: 14px;
}

.slide-cover-subtitle {
  margin: 0;
  font-size: clamp(14px, 1.5vw, 20px);
  font-weight: 600;
  color: #4d4d4d;
}

.slide-cover-lead {
  margin: 4px 0;
  font-size: clamp(15px, 1.45vw, 20px);
  line-height: 1.6;
  background: #e8f1fe;
  border-left: 5px solid #0017c1;
  padding: 12px 18px;
  border-radius: 0 6px 6px 0;
  color: #1a1a1a;
}

.slide-cover-body p {
  margin: 6px 0;
  font-size: clamp(13px, 1.2vw, 16px);
  color: #333333;
}

.slide-cover-body a {
  color: #0017c1;
  font-weight: 600;
}

/* Section divider slide */
.slide-section {
  background: linear-gradient(135deg, #00118f 0%, #0017c1 100%);
  color: #ffffff;
  border-top: 0;
}

.slide-section-inner {
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
  justify-content: center;
  padding: 0 24px;
}

.slide-section .slide-kicker {
  color: #c5d7fb;
}

.slide-section-title {
  margin: 0;
  font-size: clamp(28px, 3.2vw, 42px);
  line-height: 1.25;
  color: #ffffff;
}

.slide-section .slide-footer {
  border-top-color: rgba(255, 255, 255, 0.25);
  color: #e8f1fe;
}

.slide-section .slide-footer-num {
  color: #ffffff;
}

/* Standard body & preamble */
.slide-body,
.slide-preamble {
  font-size: clamp(13px, 1.2vw, 16px);
  line-height: 1.6;
  color: #1a1a1a;
}

.slide-body {
  flex: 1 1 auto;
  min-height: 0;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 8px;
}

.slide-body p,
.slide-preamble p {
  margin: 0 0 8px 0;
}

.slide-body ul,
.slide-body ol {
  margin: 0;
  padding-left: 22px;
}

.slide-body li {
  margin-bottom: 6px;
}

/* Visual-top layout */
.slide-visual-area {
  flex: 1 1 auto;
  min-height: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}

.slide-figure {
  margin: 0;
  width: 100%;
  height: 100%;
  min-height: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  overflow: hidden;
}

.slide-figure img {
  max-width: 100%;
  max-height: 100%;
  width: auto;
  height: auto;
  object-fit: contain;
}

.slide-figcaption {
  font-size: 11px;
  color: #4d4d4d;
  margin-top: 4px;
  flex-shrink: 0;
}

.slide-points {
  flex-shrink: 0;
  background: #f4f8ff;
  border-left: 4px solid #0017c1;
  border-radius: 0 6px 6px 0;
  padding: 10px 18px;
  font-size: clamp(12.5px, 1.15vw, 15px);
  line-height: 1.5;
  color: #1a1a1a;
}

.slide-points ul,
.slide-points ol {
  margin: 0;
  padding-left: 20px;
}

.slide-points li {
  margin-bottom: 4px;
}

.slide-points li:last-child {
  margin-bottom: 0;
}

/* Layers layout */
.slide-layers {
  flex: 1 1 auto;
  min-height: 0;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: 12px;
}

.slide-layer {
  background: #f4f8ff;
  border-left: 6px solid #0017c1;
  border-radius: 0 8px 8px 0;
  padding: 14px 22px;
  display: grid;
  grid-template-columns: minmax(200px, 32%) 1fr;
  gap: 16px;
  align-items: center;
}

.slide-layer-title {
  margin: 0;
  font-size: clamp(15px, 1.45vw, 20px);
  line-height: 1.3;
  color: #00118f;
}

.slide-layer-body {
  font-size: clamp(13px, 1.2vw, 16px);
  line-height: 1.5;
  color: #1a1a1a;
}

.slide-layer-body p {
  margin: 0;
}

/* Matrix layout (2x2 grid) */
.slide-matrix {
  flex: 1 1 auto;
  min-height: 0;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
  align-content: center;
}

.slide-card {
  background: #f8faff;
  border: 1px solid #c5d7fb;
  border-top: 4px solid #0017c1;
  border-radius: 6px;
  padding: 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.slide-card-title {
  margin: 0;
  font-size: clamp(15px, 1.45vw, 20px);
  line-height: 1.3;
  color: #00118f;
}

.slide-card p {
  margin: 0;
  font-size: clamp(13px, 1.18vw, 15.5px);
  line-height: 1.55;
  color: #262626;
}

.slide-card ul,
.slide-card ol {
  margin: 0;
  padding-left: 18px;
  font-size: clamp(12.5px, 1.15vw, 15px);
  line-height: 1.5;
}

/* Cards layout (auto 2/3 columns) */
.slide-cards {
  flex: 1 1 auto;
  min-height: 0;
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 16px;
  align-content: center;
}

.slide-cards[data-count="2"] {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}

.slide-cards[data-count="4"] {
  grid-template-columns: repeat(2, minmax(0, 1fr));
}

.slide-cards .slide-card {
  padding: 20px 22px;
  justify-content: flex-start;
}

.slide-cards .slide-card-title {
  font-size: clamp(18px, 1.9vw, 26px);
  color: #0017c1;
  padding-bottom: 6px;
  border-bottom: 2px solid #d9e6ff;
}

/* Timeline layout */
.slide-timeline {
  flex: 1 1 auto;
  min-height: 0;
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
  gap: 14px;
  align-content: center;
}

.slide-timeline-step {
  position: relative;
  background: #f8faff;
  border: 1px solid #c5d7fb;
  border-top: 5px solid #0017c1;
  border-radius: 6px;
  padding: 16px 16px 18px 16px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.slide-step-num {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: 50%;
  background: #0017c1;
  color: #ffffff;
  font-family: "Noto Sans Mono", ui-monospace, monospace;
  font-size: 13px;
  font-weight: 700;
}

.slide-step-title {
  margin: 0;
  font-size: clamp(15px, 1.4vw, 18px);
  color: #00118f;
  line-height: 1.3;
}

.slide-step-body {
  font-size: clamp(12.5px, 1.15vw, 15px);
  line-height: 1.55;
  color: #262626;
}

.slide-step-body p {
  margin: 0;
}

/* Compare layout */
.slide-compare {
  flex: 1 1 auto;
  min-height: 0;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 18px;
  align-content: center;
}

.slide-compare-panel {
  border-radius: 8px;
  padding: 20px 24px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.slide-compare-panel.is-left {
  background: #f4f8ff;
  border: 1px solid #c5d7fb;
  border-top: 5px solid #0017c1;
}

.slide-compare-panel.is-right {
  background: #f0fdf4;
  border: 1px solid #b7e4c7;
  border-top: 5px solid #008247;
}

.slide-compare-title {
  margin: 0;
  font-size: clamp(16px, 1.5vw, 21px);
  line-height: 1.3;
  color: #00118f;
  padding-bottom: 6px;
  border-bottom: 2px solid rgba(0, 17, 143, 0.12);
}

.slide-compare-panel.is-right .slide-compare-title {
  color: #005b32;
}

.slide-compare-panel ul,
.slide-compare-panel ol {
  margin: 0;
  padding-left: 20px;
  font-size: clamp(13px, 1.2vw, 15.5px);
  line-height: 1.58;
}

.slide-compare-panel li {
  margin-bottom: 8px;
}

/* Two-column layout */
.slide-two-col {
  flex: 1 1 auto;
  min-height: 0;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 18px;
  align-items: center;
}

/* Tables & code */
.slide-table-wrap {
  overflow: auto;
}

.slide-table {
  width: 100%;
  border-collapse: collapse;
  font-size: clamp(12px, 1.05vw, 14px);
}

.slide-table th,
.slide-table td {
  border-bottom: 1px solid #d9e6ff;
  padding: 6px 10px;
  text-align: left;
}

.slide-table th {
  background: #e8f1fe;
  color: #00118f;
  font-weight: 700;
}

.slide-table .align-right {
  text-align: right;
  font-variant-numeric: tabular-nums;
}

.slide-table .align-center {
  text-align: center;
}

.slide-pre {
  background: #f4f6fa;
  border: 1px solid #d0d7e2;
  border-radius: 6px;
  padding: 12px 16px;
  font-family: "Noto Sans Mono", ui-monospace, monospace;
  font-size: clamp(11px, 0.98vw, 13px);
  line-height: 1.48;
  overflow: hidden;
  margin: 0;
}

.hl-kw { color: #0017c1; font-weight: 700; }
.hl-str { color: #006633; }
.hl-cm { color: #5c6670; font-style: italic; }
.hl-num { color: #b45309; }
.hl-fn { color: #0055a4; font-weight: 600; }
.hl-attr { color: #7c3aed; }
.hl-type { color: #0f766e; }

.slide-quote {
  margin: 0;
  border-left: 4px solid #0017c1;
  background: #f4f8ff;
  padding: 10px 16px;
  border-radius: 0 6px 6px 0;
}

.slide-callout {
  border-left: 4px solid #0017c1;
  background: #e8f1fe;
  padding: 10px 14px;
  border-radius: 0 6px 6px 0;
}

.slide-callout-title {
  font-weight: 700;
  color: #00118f;
  margin-bottom: 4px;
}

/* Footer inside slide */
.slide-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  border-top: 1px solid #d9e6ff;
  padding-top: 6px;
  font-size: 10.5px;
  color: #4d4d4d;
  flex-shrink: 0;
}

.slide-footer-tlp {
  font-family: "Noto Sans Mono", ui-monospace, monospace;
  font-weight: 700;
  background: #1a1a1a;
  color: #ffffff;
  padding: 1px 6px;
  border-radius: 2px;
  font-size: 10px;
}

.slide-footer-num {
  font-family: "Noto Sans Mono", ui-monospace, monospace;
  font-weight: 700;
  color: #0017c1;
  white-space: nowrap;
}

/* Native Strict-CSP progress bar */
.deck-progress {
  position: fixed;
  bottom: 0;
  left: 0;
  right: 0;
  width: 100%;
  height: 4px;
  border: 0;
  appearance: none;
  background: #d9e6ff;
  z-index: 100;
}

.deck-progress::-webkit-progress-bar {
  background: #d9e6ff;
}

.deck-progress::-webkit-progress-value {
  background: #0017c1;
  transition: width 0.15s ease;
}

.deck-progress::-moz-progress-bar {
  background: #0017c1;
}

/* Print support directly from browser (16:9 PDF) */
@media print {
  @page {
    size: 297mm 167.0625mm;
    margin: 0;
  }
  .deck-toolbar,
  .deck-progress {
    display: none;
  }
  html, body {
    background: #ffffff;
  }
  .deck-stage {
    padding: 0;
    display: block;
  }
  body.is-interactive .slide,
  body.is-overview .slide,
  .slide {
    display: flex;
    width: 297mm;
    height: 167.0625mm;
    max-width: none;
    max-height: none;
    margin: 0;
    border-radius: 0;
    box-shadow: none;
    page-break-after: always;
    break-after: page;
  }
}

@media (max-width: 768px) {
  .deck-title-short,
  .deck-link-secondary {
    display: none;
  }
  .slide {
    aspect-ratio: auto;
    min-height: 75vh;
    padding: 16px 18px;
  }
  .slide-layer,
  .slide-matrix,
  .slide-cards,
  .slide-compare,
  .slide-two-col {
    grid-template-columns: 1fr;
  }
}
"#;

pub(crate) const SLIDES_JS: &str = r#"/* Strict-CSP compliant slide deck controller (zero inline scripts/styles) */
(() => {
  const slides = Array.from(document.querySelectorAll(".slide"));
  if (slides.length === 0) return;

  const btnPrev = document.getElementById("btn-prev");
  const btnNext = document.getElementById("btn-next");
  const btnOverview = document.getElementById("btn-overview");
  const btnPrint = document.getElementById("btn-print");
  const btnFullscreen = document.getElementById("btn-fullscreen");
  const counterEl = document.getElementById("deck-counter");
  const progressEl = document.getElementById("deck-progress");

  const overviewLabel = btnOverview?.dataset.labelOverview || "Grid (G)";
  const slideLabel = btnOverview?.dataset.labelSlide || "Slide view";

  let current = 0;
  let overview = false;

  function parseHash() {
    const m = window.location.hash.match(/^#slide-(\d+)$/);
    if (!m) return 0;
    const idx = parseInt(m[1], 10) - 1;
    if (Number.isNaN(idx)) return 0;
    return Math.max(0, Math.min(slides.length - 1, idx));
  }

  function render(updateHash = true) {
    slides.forEach((el, idx) => {
      el.classList.toggle("is-active", idx === current);
      el.setAttribute("aria-hidden", overview || idx === current ? "false" : "true");
    });
    if (counterEl) {
      counterEl.textContent = `${current + 1} / ${slides.length}`;
    }
    if (btnPrev) btnPrev.disabled = current === 0;
    if (btnNext) btnNext.disabled = current === slides.length - 1;
    if (btnOverview) {
      btnOverview.setAttribute("aria-pressed", overview ? "true" : "false");
      btnOverview.textContent = overview ? slideLabel : overviewLabel;
    }
    if (progressEl) {
      progressEl.value = current + 1;
      progressEl.max = slides.length;
    }
    document.body.classList.toggle("is-overview", overview);
    if (updateHash) {
      const target = `#slide-${current + 1}`;
      if (window.location.hash !== target) {
        window.history.replaceState(null, "", target);
      }
    }
  }

  function goTo(idx) {
    current = Math.max(0, Math.min(slides.length - 1, idx));
    overview = false;
    render(true);
    window.scrollTo({ top: 0, behavior: "instant" });
  }

  function toggleOverview() {
    overview = !overview;
    render(false);
    if (overview) {
      slides[current].scrollIntoView({ block: "center" });
    } else {
      window.scrollTo({ top: 0, behavior: "instant" });
    }
  }

  document.body.classList.add("is-interactive");
  current = parseHash();
  render(false);

  if (btnPrev) btnPrev.addEventListener("click", () => goTo(current - 1));
  if (btnNext) btnNext.addEventListener("click", () => goTo(current + 1));
  if (btnOverview) btnOverview.addEventListener("click", toggleOverview);
  if (btnPrint) btnPrint.addEventListener("click", () => window.print());
  if (btnFullscreen) {
    btnFullscreen.addEventListener("click", () => {
      if (!document.fullscreenElement) {
        document.documentElement.requestFullscreen?.().catch(() => {});
      } else {
        document.exitFullscreen?.().catch(() => {});
      }
    });
  }

  slides.forEach((slide, idx) => {
    slide.addEventListener("click", () => {
      if (overview) goTo(idx);
    });
  });

  window.addEventListener("hashchange", () => {
    current = parseHash();
    render(false);
  });

  window.addEventListener("keydown", (ev) => {
    if (ev.metaKey || ev.ctrlKey || ev.altKey) return;
    const tag = ev.target?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    switch (ev.key) {
      case "ArrowRight":
      case "PageDown":
      case " ":
      case "j":
        if (!overview) {
          ev.preventDefault();
          goTo(current + 1);
        }
        break;
      case "ArrowLeft":
      case "PageUp":
      case "Backspace":
      case "k":
        if (!overview) {
          ev.preventDefault();
          goTo(current - 1);
        }
        break;
      case "Home":
        ev.preventDefault();
        goTo(0);
        break;
      case "End":
        ev.preventDefault();
        goTo(slides.length - 1);
        break;
      case "g":
      case "G":
      case "Escape":
        if (ev.key === "Escape" && !overview) return;
        ev.preventDefault();
        toggleOverview();
        break;
      case "f":
      case "F":
        ev.preventDefault();
        btnFullscreen?.click();
        break;
      default:
        break;
    }
  });

  let touchStartX = null;
  window.addEventListener(
    "touchstart",
    (ev) => {
      if (ev.changedTouches.length === 1) touchStartX = ev.changedTouches[0].clientX;
    },
    { passive: true },
  );
  window.addEventListener(
    "touchend",
    (ev) => {
      if (touchStartX === null || overview || ev.changedTouches.length !== 1) return;
      const dx = ev.changedTouches[0].clientX - touchStartX;
      touchStartX = null;
      if (Math.abs(dx) > 48) {
        goTo(dx < 0 ? current + 1 : current - 1);
      }
    },
    { passive: true },
  );
})();
"#;

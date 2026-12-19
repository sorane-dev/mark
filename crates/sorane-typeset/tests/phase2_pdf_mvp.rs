// SPDX-License-Identifier: MIT OR Apache-2.0

//! End-to-end Phase 2 PDF MVP verification using `krilla`, `krilla-svg`, and `hayro`.

use std::{fs, path::Path, sync::Arc};

use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_mark::{
    FootnoteMode, HeadingIds, RenderOptions, Renderer, StandaloneOptions, WritingMode,
    render_standalone,
};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    layout::DrawItem,
    pdf::PdfOptions,
    render_html_to_pdf,
};

fn fixture_path(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/typesetting")
        .join(name)
}

fn load_test_fonts() -> FontBundle {
    let mut bundle = FontBundle::new();
    for (role, path) in [
        (
            FontRole::Regular,
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ),
        (
            FontRole::Bold,
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ),
        (
            FontRole::Mono,
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ),
        (
            FontRole::CjkFallback,
            "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
        ),
    ] {
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("failed reading font {path}: {e}"));
        bundle.add_font(role, bytes, 0).unwrap();
    }
    bundle
}

fn count_non_white_pixels(pixmap: &hayro::vello_cpu::Pixmap) -> usize {
    pixmap
        .data()
        .iter()
        .filter(|px| px.r < 250 || px.g < 250 || px.b < 250)
        .count()
}

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 2.0
}

#[test]
fn phase2_horizontal_book_produces_deterministic_valid_pdf_with_pages_svg_and_outlines() {
    let fonts = load_test_fonts();
    let source = fs::read_to_string(fixture_path("01-horizontal-book.md")).unwrap();
    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        sectionize: true,
        highlight_code: true,
        ..RenderOptions::default()
    };
    let standalone_opts = StandaloneOptions {
        page_size: Some("A4".to_owned()),
        page_margin: Some("18mm 16mm".to_owned()),
        writing_mode: WritingMode::Horizontal,
        spread: true,
        target_counter_pages: true,
        paged_footnotes_css: true,
        include_title_page: true,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(&source, &render_opts, None, &standalone_opts).unwrap();
    let pdf_opts = PdfOptions {
        title: Some("Horizontal Book MVP".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        ..Default::default()
    };

    let (tree_a, pdf_a) = render_html_to_pdf(&html, &[], &fonts, &pdf_opts).unwrap();
    let (_tree_b, pdf_b) = render_html_to_pdf(&html, &[], &fonts, &pdf_opts).unwrap();

    // 1. Byte-identical determinism and PDF header/structure markers.
    assert_eq!(pdf_a, pdf_b, "PDF bytes must be deterministic across runs");
    assert!(pdf_a.starts_with(b"%PDF-"), "missing PDF header");
    let raw_lossy = String::from_utf8_lossy(&pdf_a);
    assert!(
        raw_lossy.contains("/StructTreeRoot"),
        "expected Tagged PDF /StructTreeRoot"
    );
    assert!(
        raw_lossy.contains("/Outlines"),
        "expected PDF bookmarks /Outlines"
    );

    // 2. Parse with hayro and verify page count and A4 portrait/landscape MediaBoxes.
    let parsed = Pdf::new(Arc::new(pdf_a)).expect("hayro must parse generated PDF");
    let pages = parsed.pages();
    assert_eq!(pages.len(), tree_a.pages.len());
    assert!(pages.len() >= 3, "expected >= 3 pages, got {}", pages.len());

    let (p1_w, p1_h) = pages[0].render_dimensions();
    assert!(
        approx_eq(p1_w, 595.28) && approx_eq(p1_h, 841.89),
        "expected A4 portrait page 1, got {p1_w}x{p1_h}"
    );

    let landscape_idx = tree_a
        .pages
        .iter()
        .position(|p| p.page_name.as_deref() == Some("landscape"))
        .expect("expected a landscape named page");
    let (ls_w, ls_h) = pages[landscape_idx].render_dimensions();
    assert!(
        approx_eq(ls_w, 841.89) && approx_eq(ls_h, 595.28),
        "expected A4 landscape named page, got {ls_w}x{ls_h}"
    );

    // 3. Verify vector SVG presence and outline entries.
    let svg_page_idx = tree_a
        .pages
        .iter()
        .position(|p| {
            p.items
                .iter()
                .any(|ti| matches!(ti.item, DrawItem::Svg { .. }))
        })
        .expect("expected at least one page containing a vector SVG");
    assert!(!tree_a.outlines.is_empty(), "expected PDF outline entries");

    // 4. Rasterize page 1 and the SVG page via hayro and verify visible pixels.
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let rs = RenderSettings {
        x_scale: 0.5,
        y_scale: 0.5,
        bg_color: WHITE,
        ..Default::default()
    };
    let pix_p1 = render(&pages[0], &cache, &interp, &rs);
    let pix_svg = render(&pages[svg_page_idx], &cache, &interp, &rs);
    assert!(
        count_non_white_pixels(&pix_p1) > 500,
        "page 1 appears blank after hayro rasterization"
    );
    assert!(
        count_non_white_pixels(&pix_svg) > 500,
        "SVG page appears blank after hayro rasterization"
    );
}

#[test]
fn phase2_soranedocs_compat_pdf_renders_watermark_classification_and_section_landscape() {
    let fonts = load_test_fonts();
    let source = fs::read_to_string(fixture_path("03-soranedocs-compat.md")).unwrap();
    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        sectionize: true,
        highlight_code: false,
        ..RenderOptions::default()
    };
    let meta = Renderer::with_options(&render_opts)
        .render(&source)
        .unwrap()
        .document
        .metadata
        .unwrap();
    let mut standalone_opts = StandaloneOptions {
        page_size: Some("A4".to_owned()),
        page_margin: Some("18mm 16mm".to_owned()),
        writing_mode: WritingMode::Horizontal,
        target_counter_pages: true,
        ..StandaloneOptions::default()
    };
    standalone_opts.apply_metadata(&meta);
    let html = render_standalone(&source, &render_opts, None, &standalone_opts).unwrap();
    let pdf_opts = PdfOptions {
        title: Some("soraneDocs Compat PDF".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        ..Default::default()
    };

    let (tree_a, pdf_a) = render_html_to_pdf(&html, &[], &fonts, &pdf_opts).unwrap();
    let (_tree_b, pdf_b) = render_html_to_pdf(&html, &[], &fonts, &pdf_opts).unwrap();
    assert_eq!(pdf_a, pdf_b, "soraneDocs compat PDF must be deterministic");

    let parsed = Pdf::new(Arc::new(pdf_a)).expect("hayro must parse soraneDocs PDF");
    let pages = parsed.pages();
    assert_eq!(pages.len(), tree_a.pages.len());
    assert!(pages.len() >= 2, "expected >= 2 pages, got {}", pages.len());

    // Dynamic `sorane-sec-1` section page must be A4 landscape.
    let sec_idx = tree_a
        .pages
        .iter()
        .position(|p| p.page_name.as_deref() == Some("sorane-sec-1"))
        .expect("expected sorane-sec-1 landscape page");
    let (sw, sh) = pages[sec_idx].render_dimensions();
    assert!(
        approx_eq(sw, 841.89) && approx_eq(sh, 595.28),
        "expected A4 landscape for sorane-sec-1, got {sw}x{sh}"
    );

    // Watermark SVG and classification label must appear on rendered pages.
    let has_watermark = tree_a.pages.iter().any(|p| {
        p.items
            .iter()
            .any(|ti| matches!(ti.item, DrawItem::Svg { .. }))
    });
    assert!(has_watermark, "expected watermark SVG DrawItem");

    let has_classification = tree_a.pages.iter().any(|p| {
        p.items
            .iter()
            .any(|ti| matches!(&ti.item, DrawItem::TextRun { text, .. } if text.contains("社外秘")))
    });
    assert!(
        has_classification,
        "expected 社外秘 classification text run"
    );

    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let rs = RenderSettings {
        x_scale: 0.5,
        y_scale: 0.5,
        bg_color: WHITE,
        ..Default::default()
    };
    let pix = render(&pages[0], &cache, &interp, &rs);
    assert!(
        count_non_white_pixels(&pix) > 500,
        "soraneDocs PDF page 1 appears blank"
    );
}

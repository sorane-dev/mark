// SPDX-License-Identifier: MIT OR Apache-2.0

//! End-to-end Phase 1b conformance tests feeding `sorane-mark` Phase 0+1a fixtures
//! into `sorane-typeset` (DOM -> CSS Paged Media parser -> cascade -> logical box tree).

use std::{fs, path::Path};

use sorane_mark::{
    FootnoteMode, HeadingIds, RenderOptions, Renderer, StandaloneOptions,
    WritingMode as MarkWritingMode, render_standalone,
};
use sorane_typeset::{
    box_tree::{BoxKind, ReplacedKind, TableSectionKind},
    css::{
        MarginBoxType,
        selector::PseudoElement,
        values::{ContentItem, ContentValue, LengthPercentage, PageSize},
    },
    prepare_document,
    style::{
        BreakValue, HangingPunctuation, LineBreak, TextAlign, TextCombineUpright, WritingMode,
    },
};

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.25
}

fn fixture_path(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/typesetting")
        .join(name)
}

#[test]
fn phase1b_horizontal_book_cascade_page_masters_and_box_tree() {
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
        writing_mode: MarkWritingMode::Horizontal,
        spread: true,
        target_counter_pages: true,
        paged_footnotes_css: true,
        include_title_page: true,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(&source, &render_opts, None, &standalone_opts).unwrap();

    let doc_a = prepare_document(&html, &[]);
    let doc_b = prepare_document(&html, &[]);

    // 1. Byte-identical determinism for logical box tree and page masters.
    let json_a = serde_json::to_string(&(&doc_a.box_tree, &doc_a.page_masters)).unwrap();
    let json_b = serde_json::to_string(&(&doc_b.box_tree, &doc_b.page_masters)).unwrap();
    assert_eq!(json_a, json_b, "non-deterministic typeset IR detected");

    assert_eq!(doc_a.reading_progression, WritingMode::HorizontalTb);

    // 2. Page master resolution (A4, :first, :left, :right, named landscape, @footnote).
    let p1 = doc_a.page_masters.resolve(None, 1, false, false);
    assert!(approx_eq(p1.size.width_pt, PageSize::A4.width_pt));
    assert!(approx_eq(p1.size.height_pt, PageSize::A4.height_pt));
    assert!(approx_eq(p1.margin_pt.top, 18.0 * 72.0 / 25.4));
    assert!(approx_eq(p1.margin_pt.left, 16.0 * 72.0 / 25.4));
    assert_eq!(
        p1.margin_boxes
            .get(&MarginBoxType::TopLeft)
            .unwrap()
            .content,
        ContentValue::None,
        ":first must suppress @top-left"
    );
    assert!(
        p1.footnote_area.is_some(),
        "expected @footnote area declarations on page 1"
    );

    let p2 = doc_a.page_masters.resolve(None, 2, false, false);
    assert_eq!(
        p2.margin_boxes
            .get(&MarginBoxType::TopLeft)
            .unwrap()
            .content,
        ContentValue::Items(vec![ContentItem::StringRef {
            name: "doc-title".to_owned(),
            policy: "first".to_owned(),
        }])
    );
    assert!(
        p2.margin_boxes
            .get(&MarginBoxType::BottomLeft)
            .is_some_and(|mb| matches!(mb.content, ContentValue::Items(_)))
    );

    let p3 = doc_a.page_masters.resolve(None, 3, false, false);
    assert!(
        p3.margin_boxes
            .get(&MarginBoxType::TopRight)
            .is_some_and(|mb| matches!(mb.content, ContentValue::Items(_)))
    );
    assert!(
        p3.margin_boxes
            .get(&MarginBoxType::BottomRight)
            .is_some_and(|mb| matches!(mb.content, ContentValue::Items(_)))
    );

    let landscape = doc_a
        .page_masters
        .resolve(Some("landscape"), 4, false, false);
    assert!(approx_eq(landscape.size.width_pt, PageSize::A4.height_pt));
    assert!(approx_eq(landscape.size.height_pt, PageSize::A4.width_pt));

    // 3. Box tree structure checks.
    let stats = doc_a.box_tree.stats();
    assert!(stats.footnotes >= 1, "expected Footnote boxes: {stats:?}");
    assert!(stats.tables >= 1, "expected Table boxes: {stats:?}");
    assert!(stats.generated >= 1, "expected Generated boxes: {stats:?}");
    assert!(
        stats.replaced >= 2,
        "expected SVG + MathML Replaced boxes: {stats:?}"
    );

    let has_toc_target_counter = doc_a.box_tree.iter().any(|b| match &b.kind {
        BoxKind::Generated {
            pseudo: PseudoElement::After,
            content: ContentValue::Items(items),
        } => items
            .iter()
            .any(|i| matches!(i, ContentItem::Leader { .. }))
            && items.iter().any(
                |i| matches!(i, ContentItem::TargetCounter { counter, .. } if counter == "page"),
            ),
        _ => false,
    });
    assert!(
        has_toc_target_counter,
        "expected Generated(::after) box with leader() + target-counter(page)"
    );

    let has_thead = doc_a
        .box_tree
        .iter()
        .any(|b| matches!(b.kind, BoxKind::TableSection(TableSectionKind::Header)));
    assert!(has_thead, "expected TableSection(Header)");

    let has_colspan_2 = doc_a
        .box_tree
        .iter()
        .any(|b| matches!(b.kind, BoxKind::TableCell { colspan: 2, .. }));
    let has_rowspan_2 = doc_a
        .box_tree
        .iter()
        .any(|b| matches!(b.kind, BoxKind::TableCell { rowspan: 2, .. }));
    assert!(has_colspan_2, "expected TableCell with colspan=2");
    assert!(has_rowspan_2, "expected TableCell with rowspan=2");

    let has_svg_img = doc_a.box_tree.iter().any(|b| {
        matches!(
            &b.kind,
            BoxKind::Replaced(ReplacedKind::Image { src, .. })
                if src.starts_with("data:image/svg+xml;base64,")
        )
    });
    assert!(has_svg_img, "expected Replaced(Image) with SVG data URI");

    let has_math = doc_a
        .box_tree
        .iter()
        .any(|b| matches!(&b.kind, BoxKind::Replaced(ReplacedKind::MathMl { .. })));
    assert!(has_math, "expected Replaced(MathMl)");

    assert!(
        doc_a
            .box_tree
            .iter()
            .any(|b| b.style.page.as_deref() == Some("landscape")),
        "expected box assigned to named page `landscape`"
    );
    assert!(
        doc_a
            .box_tree
            .iter()
            .any(|b| b.style.page.as_deref() == Some("colophon")),
        "expected box assigned to named page `colophon`"
    );
    assert!(
        doc_a.box_tree.iter().any(|b| {
            b.tag.as_deref() == Some("h1")
                && b.style
                    .string_set
                    .iter()
                    .any(|entry| entry.name == "doc-title")
        }),
        "expected h1 with string-set: doc-title"
    );
}

#[test]
fn phase1b_vertical_ja_book_logical_axes_ruby_tcy_and_ivs() {
    let source = fs::read_to_string(fixture_path("02-vertical-ja-book.md")).unwrap();
    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        sectionize: true,
        highlight_code: false,
        ..RenderOptions::default()
    };
    let standalone_opts = StandaloneOptions {
        page_size: Some("JIS-B5".to_owned()),
        page_margin: Some("20mm 18mm".to_owned()),
        writing_mode: MarkWritingMode::Vertical,
        spread: true,
        target_counter_pages: false,
        paged_footnotes_css: true,
        include_title_page: false,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(&source, &render_opts, None, &standalone_opts).unwrap();
    let doc = prepare_document(&html, &[]);

    assert_eq!(doc.reading_progression, WritingMode::VerticalRl);
    assert_eq!(doc.lang.as_deref(), Some("ja"));

    // JIS-B5 dimensions and RTL parity (odd page = :left, even page = :right).
    let p1 = doc.page_masters.resolve(None, 1, false, true);
    assert!(approx_eq(p1.size.width_pt, 182.0 * 72.0 / 25.4));
    assert!(approx_eq(p1.size.height_pt, 257.0 * 72.0 / 25.4));
    assert!(approx_eq(p1.margin_pt.top, 20.0 * 72.0 / 25.4));
    assert!(approx_eq(p1.margin_pt.left, 18.0 * 72.0 / 25.4));
    assert_eq!(
        p1.margin_boxes
            .get(&MarginBoxType::TopLeft)
            .unwrap()
            .content,
        ContentValue::None,
        "RTL page 1 is :left + :first, so @top-left is suppressed by :first"
    );

    let p2 = doc.page_masters.resolve(None, 2, false, true);
    assert!(
        p2.margin_boxes
            .get(&MarginBoxType::TopRight)
            .is_some_and(|mb| matches!(mb.content, ContentValue::Items(_))),
        "RTL page 2 is :right, expected @top-right header"
    );

    // Ruby, tate-chu-yoko, emphasis, JLREQ inheritance, and horizontal islands.
    let stats = doc.box_tree.stats();
    assert!(stats.ruby >= 2, "expected Ruby boxes: {stats:?}");
    assert!(
        doc.box_tree
            .iter()
            .any(|b| matches!(b.kind, BoxKind::RubyText)),
        "expected RubyText boxes"
    );
    assert!(
        doc.box_tree
            .iter()
            .any(|b| b.style.text_combine_upright == TextCombineUpright::All),
        "expected .sorane-tcy with text-combine-upright: all"
    );
    assert!(
        doc.box_tree.iter().any(|b| b.style.text_emphasis.is_some()),
        "expected .sorane-emphasis with text-emphasis"
    );
    assert!(
        doc.box_tree.iter().any(|b| {
            b.style.line_break == LineBreak::Strict
                && b.style.hanging_punctuation == HangingPunctuation::AllowEnd
        }),
        "expected inherited JLREQ line-break: strict and hanging-punctuation: allow-end"
    );
    assert!(
        doc.box_tree.iter().any(|b| b.tag.as_deref() == Some("pre")
            && b.style.writing_mode == WritingMode::HorizontalTb),
        "expected horizontal island <pre> reset to horizontal-tb"
    );
    assert!(
        doc.box_tree
            .iter()
            .any(|b| b.tag.as_deref() == Some("table")
                && b.style.writing_mode == WritingMode::HorizontalTb),
        "expected horizontal island <table> reset to horizontal-tb"
    );

    // Exact IVS preservation.
    let full_text = doc.box_tree.collect_text();
    for needle in ["葛\u{E0100}飾区", "葛\u{E0101}城市", "渡邉\u{E0100}"] {
        assert!(
            full_text.contains(needle),
            "box tree text lost IVS sequence {needle:?}"
        );
    }

    // Physical-to-logical normalization under vertical-rl.
    let norm_html = r#"<!DOCTYPE html><html class="v"><head><style>
      html.v { writing-mode: vertical-rl; }
      .box { width: 100mm; height: 50mm; margin-right: 12mm; margin-top: 8mm; }
    </style></head><body><div class="box">縦</div></body></html>"#;
    let norm_doc = prepare_document(norm_html, &[]);
    let box_el = norm_doc
        .box_tree
        .iter()
        .find(|b| b.tag.as_deref() == Some("div"))
        .unwrap();
    assert_eq!(box_el.style.writing_mode, WritingMode::VerticalRl);
    assert_eq!(box_el.style.block_size, LengthPercentage::Mm(100.0));
    assert_eq!(box_el.style.inline_size, LengthPercentage::Mm(50.0));
    assert_eq!(box_el.style.margin.block_start, LengthPercentage::Mm(12.0));
    assert_eq!(box_el.style.margin.inline_start, LengthPercentage::Mm(8.0));
}

#[test]
fn phase1b_soranedocs_compat_wave2_watermark_classification_columns_and_sections() {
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
        writing_mode: MarkWritingMode::Horizontal,
        target_counter_pages: true,
        ..StandaloneOptions::default()
    };
    standalone_opts.apply_metadata(&meta);

    let html = render_standalone(&source, &render_opts, None, &standalone_opts).unwrap();
    let doc = prepare_document(&html, &[]);

    // Default @page watermark, running header, classification, footer, and spread parity.
    let p2 = doc.page_masters.resolve(None, 2, false, false);
    assert!(
        p2.background_image
            .as_deref()
            .is_some_and(|bg| bg.contains("data:image/svg+xml;base64,")),
        "expected watermark background-image on @page: {:?}",
        p2.background_image
    );
    assert_eq!(
        p2.margin_boxes
            .get(&MarginBoxType::TopLeft)
            .unwrap()
            .content,
        ContentValue::Items(vec![ContentItem::Text("極秘資料".to_owned())])
    );
    assert_eq!(
        p2.margin_boxes
            .get(&MarginBoxType::TopCenter)
            .unwrap()
            .content,
        ContentValue::Items(vec![ContentItem::Text("社外秘".to_owned())])
    );
    let p3 = doc.page_masters.resolve(None, 3, false, false);
    assert_eq!(
        p3.margin_boxes
            .get(&MarginBoxType::TopRight)
            .unwrap()
            .content,
        ContentValue::Items(vec![ContentItem::Text("極秘資料".to_owned())])
    );
    assert_eq!(
        p3.margin_boxes
            .get(&MarginBoxType::BottomLeft)
            .unwrap()
            .content,
        ContentValue::Items(vec![ContentItem::Text("Page".to_owned())])
    );

    // Dynamic @page sorane-sec-1 resolves A4 landscape.
    let sec_page = doc
        .page_masters
        .resolve(Some("sorane-sec-1"), 4, false, false);
    assert!(approx_eq(sec_page.size.width_pt, PageSize::A4.height_pt));
    assert!(approx_eq(sec_page.size.height_pt, PageSize::A4.width_pt));

    // .sorane-document columns & separator rule.
    let doc_box = doc
        .box_tree
        .iter()
        .find(|b| b.tag.as_deref() == Some("main"))
        .unwrap();
    assert_eq!(doc_box.style.column_count, Some(2));
    assert!(doc_box.style.column_rule.is_some());

    // .sorane-section-1 box.
    let sec_box = doc
        .box_tree
        .iter()
        .find(|b| b.style.page.as_deref() == Some("sorane-sec-1"))
        .expect("expected .sorane-section-1 box");
    assert_eq!(sec_box.style.break_before, BreakValue::Page);
    assert_eq!(sec_box.style.column_count, Some(2));
    assert!(
        sec_box
            .style
            .counter_reset
            .iter()
            .any(|op| op.name == "page" && op.value == 1),
        "expected counter-reset: page 1 on section box: {:?}",
        sec_box.style.counter_reset
    );

    // .sorane-columnbreak and #p-centered.
    assert!(
        doc.box_tree
            .iter()
            .any(|b| b.tag.as_deref() == Some("hr") && b.style.break_before == BreakValue::Column),
        "expected .sorane-columnbreak with break-before: column"
    );
    let centered = doc
        .box_tree
        .iter()
        .find(|b| b.html_id.as_deref() == Some("p-centered"))
        .expect("expected #p-centered box");
    assert_eq!(centered.style.text_align, TextAlign::Center);
}

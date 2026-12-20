// SPDX-License-Identifier: MIT OR Apache-2.0

//! End-to-end Phase 4 verification:
//! - OpenType `vert` GSUB vertical shaping & Format 14 IVS glyph selection
//! - `vertical-rl` pagination with JIS-B5 pages, RTL `:left`/`:right` parity, and horizontal islands
//! - Ruby (`<ruby><rt>`), tate-chu-yoko (`text-combine-upright: all`), emphasis marks (圏点), and UAX #50 rotation
//! - JLREQ kinsoku shori (line-start/line-end/inseparable pairs) and hanging punctuation

use std::{fs, path::Path, sync::Arc};

use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_mark::{
    FootnoteMode, HeadingIds, RenderOptions, StandaloneOptions, WritingMode, render_standalone,
};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    inline::ColorRgba,
    ja::{is_kinsoku_no_end, is_kinsoku_no_start},
    layout::{DrawItem, PageFragment, SemanticTag},
    pdf::PdfOptions,
    render_html_to_pdf,
    style::{HangingPunctuation, LineBreak, TextOrientation},
    vertical::{VerticalInlineItem, layout_vertical_items},
};

fn fixture_path(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/typesetting")
        .join(name)
}

fn load_ja_test_fonts() -> FontBundle {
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

fn find_run<'a>(page: &'a PageFragment, needle: &str) -> Option<(f32, f32, f32, f32, &'a str)> {
    page.items.iter().find_map(|ti| match &ti.item {
        DrawItem::TextRun {
            x,
            baseline_y,
            font_size_pt,
            rotation_deg,
            text,
            ..
        } if text.contains(needle) => {
            Some((*x, *baseline_y, *font_size_pt, *rotation_deg, text.as_str()))
        }
        _ => None,
    })
}

fn page_text(page: &PageFragment) -> String {
    page.items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("")
}

#[test]
fn phase4_ivs_format14_and_vert_gsub_shaping() {
    let fonts = load_ja_test_fonts();
    let cjk_id = fonts
        .select_font_for_char('葛', false, false)
        .expect("CJK fallback font must cover 葛");

    // 1. Verify OpenType `vert` GSUB changes glyph IDs for vertical punctuation.
    let sample = "「」、。ー";
    let horiz = fonts.shape_run(cjk_id, sample, 12.0);
    let vert = fonts.shape_run_vertical(cjk_id, sample, 12.0);
    assert_eq!(horiz.glyphs.len(), vert.glyphs.len());
    assert!(
        vert.advance_pt > 0.0,
        "vertical advance_pt must be positive"
    );
    assert!(
        vert.glyphs.iter().all(|g| g.y_advance_pt < 0.0),
        "vertical glyphs must advance downward (negative y_advance_pt)"
    );
    let diff_count = horiz
        .glyphs
        .iter()
        .zip(vert.glyphs.iter())
        .filter(|(h, v)| h.glyph_id != v.glyph_id)
        .count();
    assert!(
        diff_count >= 3,
        "expected OpenType `vert` GSUB to substitute >= 3 glyphs in {sample:?}, got {diff_count}"
    );

    // 2. Verify Format 14 IVS glyph selection differentiates 葛\u{E0100} and 葛\u{E0101}.
    let ivs_id_a = fonts
        .select_font_for_cluster('葛', Some('\u{E0100}'), false, false)
        .unwrap();
    let ivs_id_b = fonts
        .select_font_for_cluster('葛', Some('\u{E0101}'), false, false)
        .unwrap();
    let has_ipag_ivs = fonts.face_covers_ivs(ivs_id_a.0, '葛', '\u{E0100}')
        && fonts.face_covers_ivs(ivs_id_b.0, '葛', '\u{E0101}');

    let active_fonts = if has_ipag_ivs {
        fonts
    } else {
        // Fall back to NotoSerifCJK-Regular.ttc (face 0) if ipag lacks Format 14 for this pair.
        let mut alt = FontBundle::new();
        let bytes = fs::read("/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc")
            .expect("NotoSerifCJK-Regular.ttc available on VM");
        alt.add_font(FontRole::CjkFallback, bytes, 0).unwrap();
        alt
    };
    let fa = active_fonts
        .select_font_for_cluster('葛', Some('\u{E0100}'), false, false)
        .unwrap();
    let fb = active_fonts
        .select_font_for_cluster('葛', Some('\u{E0101}'), false, false)
        .unwrap();
    assert!(
        active_fonts.face_covers_ivs(fa.0, '葛', '\u{E0100}'),
        "expected Format 14 IVS mapping for U+E0100"
    );
    assert!(
        active_fonts.face_covers_ivs(fb.0, '葛', '\u{E0101}'),
        "expected Format 14 IVS mapping for U+E0101"
    );
    let ga = active_fonts.shape_run_vertical(fa, "葛\u{E0100}", 12.0);
    let gb = active_fonts.shape_run_vertical(fb, "葛\u{E0101}", 12.0);
    assert_eq!(ga.glyphs.len(), 1);
    assert_eq!(gb.glyphs.len(), 1);
    assert_ne!(
        ga.glyphs[0].glyph_id, gb.glyphs[0].glyph_id,
        "IVS U+E0100 and U+E0101 must shape to distinct glyphs"
    );
}

#[test]
fn phase4_vertical_ja_book_end_to_end_pdf_and_rtl_spread() {
    let fonts = load_ja_test_fonts();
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
        writing_mode: WritingMode::Vertical,
        spread: true,
        target_counter_pages: false,
        paged_footnotes_css: true,
        include_title_page: false,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(&source, &render_opts, None, &standalone_opts).unwrap();
    let pdf_opts = PdfOptions {
        title: Some("Vertical JA Book".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        ..Default::default()
    };

    let (tree_a, pdf_a) = render_html_to_pdf(&html, &[], &fonts, &pdf_opts).unwrap();
    let (_tree_b, pdf_b) = render_html_to_pdf(&html, &[], &fonts, &pdf_opts).unwrap();
    assert_eq!(pdf_a, pdf_b, "vertical PDF must be byte-identical");
    assert!(pdf_a.starts_with(b"%PDF-"));
    let raw_lossy = String::from_utf8_lossy(&pdf_a);
    assert!(raw_lossy.contains("/StructTreeRoot"));
    assert!(raw_lossy.contains("/Outlines"));

    let parsed = Pdf::new(Arc::new(pdf_a)).expect("hayro must parse vertical PDF");
    let pages = parsed.pages();
    assert_eq!(pages.len(), tree_a.pages.len());
    assert!(
        tree_a.pages.len() >= 3,
        "expected >= 3 pages (left/right/left), got {}",
        tree_a.pages.len()
    );

    // Every page must match JIS-B5 (182mm x 257mm ~= 515.91pt x 728.50pt).
    for (idx, p) in pages.iter().enumerate() {
        let (w, h) = p.render_dimensions();
        assert!(
            approx_eq(w, 515.91) && approx_eq(h, 728.50),
            "page {} expected JIS-B5 515.91x728.50, got {w}x{h}",
            idx + 1
        );
    }

    // RTL spread parity:
    // - Page 1 (odd = :left in RTL): title + body + IVS + footnote
    // - Page 2 (even = :right in RTL): `:::pagebreak right` -> 右ページ開始と横書きアイランド
    // - Page 3 (odd = :left in RTL): `:::pagebreak left` -> 左ページ開始の結び段落
    let p1 = &tree_a.pages[0];
    let p1_text = page_text(p1);
    assert!(p1_text.contains("縦書き組版テスト"));
    assert!(
        p1_text.contains("葛\u{E0100}飾区") && p1_text.contains("葛\u{E0101}城市"),
        "IVS sequences must be preserved verbatim in TextRuns"
    );

    let right_idx = tree_a
        .pages
        .iter()
        .position(|p| page_text(p).contains("右ページ開始と横書きアイランド"))
        .expect("missing 右ページ開始と横書きアイランド");
    assert_eq!(
        (right_idx + 1) % 2,
        0,
        "in RTL vertical-rl, break-before: right must land on an even page, got page {}",
        right_idx + 1
    );

    let left_idx = tree_a
        .pages
        .iter()
        .position(|p| page_text(p).contains("左ページ開始の結び段落"))
        .expect("missing 左ページ開始の結び段落");
    assert_eq!(
        (left_idx + 1) % 2,
        1,
        "in RTL vertical-rl, break-before: left must land on an odd page, got page {}",
        left_idx + 1
    );

    // Block progression on page 1 must move RIGHT-TO-LEFT.
    let (h1_x, _, _, _, _) = find_run(p1, "縦書き組版テスト").unwrap();
    let (p_ruby_x, _, _, _, _) = find_run(p1, "ルビ記法").unwrap();
    let (p_tcy_x, _, _, _, _) = find_run(p1, "縦中横記法").unwrap();
    assert!(
        h1_x > p_ruby_x && p_ruby_x > p_tcy_x,
        "expected RTL column progression: h1_x={h1_x} > ruby_x={p_ruby_x} > tcy_x={p_tcy_x}"
    );

    // Footnote must appear on page 1 with SemanticTag::Footnote.
    let fn_text: String = p1
        .items
        .iter()
        .filter(|ti| ti.tag == SemanticTag::Footnote)
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        fn_text.contains("縦書き本文の脚注テキスト"),
        "expected vertical footnote text, got {fn_text:?}"
    );

    // Horizontal islands on page 2: <pre>, <table>, <svg>.
    let p_right = &tree_a.pages[right_idx];
    let (code_x, _, _, code_rot, _) =
        find_run(p_right, "vertical-rl").expect("missing code island");
    assert!(
        code_rot.abs() < 0.01,
        "code block island must remain horizontal"
    );
    let (th1_x, th1_y, _, th1_rot, _) = find_run(p_right, "項目").expect("missing table th 項目");
    let (th2_x, th2_y, _, th2_rot, _) = find_run(p_right, "値").expect("missing table th 値");
    assert!(th1_rot.abs() < 0.01 && th2_rot.abs() < 0.01);
    assert!(
        (th1_y - th2_y).abs() < 2.0 && th2_x > th1_x + 40.0,
        "table island headers must render horizontally side-by-side"
    );
    assert!(code_x > 0.0);
    assert!(
        p_right
            .items
            .iter()
            .any(|ti| matches!(ti.item, DrawItem::Svg { .. })),
        "expected SVG island on right page"
    );

    // Rasterize first 3 pages with hayro and ensure none are blank.
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let rs = RenderSettings {
        x_scale: 0.8,
        y_scale: 0.8,
        bg_color: WHITE,
        ..Default::default()
    };
    for p_idx in [0, right_idx, left_idx] {
        let pix = render(&pages[p_idx], &cache, &interp, &rs);
        let non_white = count_non_white_pixels(&pix);
        assert!(
            non_white > 200,
            "page {} appears blank after hayro rasterization (non_white={non_white})",
            p_idx + 1
        );
    }
}

#[test]
fn phase4_ruby_tate_chu_yoko_and_emphasis_geometry() {
    let fonts = load_ja_test_fonts();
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
        writing_mode: WritingMode::Vertical,
        spread: true,
        paged_footnotes_css: true,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(&source, &render_opts, None, &standalone_opts).unwrap();
    let (tree, _pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let p1 = &tree.pages[0];

    // 1. Ruby: とうきょうえき must sit to the RIGHT of 東京駅 at smaller font size.
    let (bx, by, bfs, brot, _) = find_run(p1, "東京駅").expect("missing ruby base 東京駅");
    let (rx, ry, rfs, rrot, _) =
        find_run(p1, "とうきょうえき").expect("missing ruby text とうきょうえき");
    assert!(brot.abs() < 0.01 && rrot.abs() < 0.01);
    assert!(
        rx > bx + 4.0,
        "ruby must sit to the RIGHT of base in vertical-rl: bx={bx}, rx={rx}"
    );
    assert!(
        rfs < bfs * 0.7,
        "ruby font size ({rfs}) must be smaller than base ({bfs})"
    );
    assert!(
        (ry - by).abs() < 40.0,
        "ruby must align vertically near base"
    );

    // 2. Tate-chu-yoko: `25` upright (rotation_deg == 0.0) near column centerline.
    let (tx, _ty, tfs, trot, _) = find_run(p1, "25").expect("missing TCY 25");
    assert!(
        trot.abs() < 0.01,
        "TCY `25` must stay upright (rotation_deg == 0.0), got {trot}"
    );
    assert!(tfs > 0.0 && tx > 0.0);

    // 3. Emphasis marks (圏点): smaller mark run positioned to the RIGHT of `重要`.
    let (ex, ey, efs, _, _) = find_run(p1, "重要").expect("missing emphasized 重要");
    let has_emph_mark = p1.items.iter().any(|ti| match &ti.item {
        DrawItem::TextRun {
            x,
            baseline_y,
            font_size_pt,
            text,
            ..
        } => {
            *x > ex + 4.0
                && (*baseline_y - ey).abs() < 20.0
                && *font_size_pt < efs * 0.7
                && text.chars().count() == 1
        }
        _ => false,
    });
    assert!(
        has_emph_mark,
        "expected emphasis mark run to the right of `重要` (ex={ex}, ey={ey})"
    );

    // 4. Sideways rotated Latin inside vertical-rl body.
    let v_html = r#"<!DOCTYPE html>
<html lang="ja" class="sorane-vertical">
<head><style>
@page { size: 300pt 240pt; margin: 20pt; }
html { writing-mode: vertical-rl; text-orientation: mixed; }
</style></head>
<body><p>縦書き中のHelloWorldテスト。</p></body>
</html>"#;
    let (v_tree, _) = render_html_to_pdf(v_html, &[], &fonts, &PdfOptions::default()).unwrap();
    let (_, _, _, lat_rot, _) =
        find_run(&v_tree.pages[0], "HelloWorld").expect("missing HelloWorld");
    assert!(
        (lat_rot - 90.0).abs() < 0.1,
        "ASCII Latin inside vertical-rl must rotate 90deg clockwise, got {lat_rot}"
    );
}

#[test]
fn phase4_jlreq_kinsoku_and_hanging_punctuation() {
    let fonts = load_ja_test_fonts();
    let items = vec![VerticalInlineItem::Text {
        text:
            "あいうえおかきくけこ。さしすせそ「たちつてと」……なにぬねの――はひふへほっ、まみむめも。"
                .to_owned(),
        font_size_pt: 12.0,
        bold: false,
        mono: false,
        font_family: None,
        color: ColorRgba::BLACK,
        orientation: TextOrientation::Mixed,
        emphasis: None,
        href: None,
        footnote_call: None,
        underline: false,
        line_through: false,
        inline_bg: None,
        letter_spacing_pt: 0.0,
    }];

    // Force narrow vertical line height (120pt = 10em) with strict kinsoku + hanging punctuation.
    let lines = layout_vertical_items(
        &items,
        120.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    assert!(lines.len() >= 3, "expected multiple wrapped vertical lines");

    let line_texts: Vec<String> = lines
        .iter()
        .map(|l| l.runs.iter().map(|r| r.text.as_str()).collect::<String>())
        .collect();

    for (idx, text) in line_texts.iter().enumerate() {
        let first = text.chars().next().unwrap();
        let last = text.chars().last().unwrap();
        assert!(
            !is_kinsoku_no_start(first, LineBreak::Strict),
            "line {idx} ({text:?}) illegally starts with kinsoku char {first:?}"
        );
        assert!(
            !is_kinsoku_no_end(last),
            "line {idx} ({text:?}) illegally ends with opening bracket {last:?}"
        );
        // Verify inseparable pairs `……` and `――` are never split across line boundaries.
        if idx + 1 < line_texts.len() {
            let next_first = line_texts[idx + 1].chars().next().unwrap();
            assert!(
                !matches!((last, next_first), ('…', '…') | ('―', '―')),
                "inseparable pair split across line {idx} ({text:?}) and line {} ({:?})",
                idx + 1,
                line_texts[idx + 1]
            );
        }
    }

    // Verify hanging punctuation allows trailing `。` to fit at end of line 1 (`あいうえおかきくけこ。`).
    assert!(
        line_texts[0].ends_with('。'),
        "expected hanging `。` to remain at end of line 0, got {:?}",
        line_texts
    );
}

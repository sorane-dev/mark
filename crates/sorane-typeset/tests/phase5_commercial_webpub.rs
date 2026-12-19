// SPDX-License-Identifier: MIT OR Apache-2.0

//! End-to-end Phase 5 commercial print & WebPub integration tests.

use std::{fs, path::Path, sync::Arc};

use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_mark::{
    BASE_CSS, FootnoteMode, HeadingIds, PublicationConfig, PublicationEntry, RenderOptions,
    Renderer, StandaloneOptions, WritingMode, build_paged_media_css, generate_webpub_manifest,
    render_standalone,
};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    layout::DrawItem,
    pdf::{PdfOptions, PdfStandard},
    render_html_to_pdf,
    style::PageMarks,
    webpub::render_webpub_directory_to_pdf,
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

fn pdf_contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|w| w == needle)
}

fn rasterize_page(pdf_bytes: &[u8], page_index: usize, scale: f32) -> hayro::vello_cpu::Pixmap {
    let pdf = Pdf::new(Arc::new(pdf_bytes.to_vec())).expect("hayro should parse PDF");
    let pages = pdf.pages();
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let rs = RenderSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
        ..Default::default()
    };
    render(&pages[page_index], &cache, &interp, &rs)
}

#[test]
fn commercial_print_bleed_and_marks_emit_pdf_boxes_and_rasterize() {
    let fonts = load_test_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<style>
  @page {
    size: A5;
    margin: 15mm;
    bleed: 3mm;
    marks: crop cross;
  }
  body { font-size: 11pt; }
</style>
</head>
<body>
  <h1>商業印刷トンボ・塗り足し検証</h1>
  <p>A5 仕上がりサイズに 3mm の塗り足し（BleedBox）とトンボ（crop / cross）を付与します。</p>
</body>
</html>"#;

    let opts = PdfOptions {
        title: Some("Bleed and Marks".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        ..Default::default()
    };
    let (tree, pdf_bytes) = render_html_to_pdf(html, &[], &fonts, &opts).unwrap();
    assert_eq!(tree.pages.len(), 1);
    let page = &tree.pages[0];
    let expected_bleed = 3.0_f32 * 72.0 / 25.4;
    assert!(
        (page.bleed_pt - expected_bleed).abs() < 0.1,
        "expected bleed_pt ~{expected_bleed}, got {}",
        page.bleed_pt
    );
    assert_eq!(
        page.marks,
        PageMarks {
            crop: true,
            cross: true
        }
    );

    assert!(pdf_contains(&pdf_bytes, b"/MediaBox"), "missing /MediaBox");
    assert!(pdf_contains(&pdf_bytes, b"/TrimBox"), "missing /TrimBox");
    assert!(pdf_contains(&pdf_bytes, b"/BleedBox"), "missing /BleedBox");

    let pixmap = rasterize_page(&pdf_bytes, 0, 1.0);
    // A5 trim is ~420x595pt; MediaBox includes 2 * (8.5pt bleed + 18pt marks pad) ≈ +53pt per axis.
    assert!(
        pixmap.width() > (page.size.width_pt + 40.0) as u16,
        "raster width {} should exceed trim width {}",
        pixmap.width(),
        page.size.width_pt
    );
    assert!(
        pixmap.height() > (page.size.height_pt + 40.0) as u16,
        "raster height {} should exceed trim height {}",
        pixmap.height(),
        page.size.height_pt
    );
    assert!(
        count_non_white_pixels(&pixmap) > 500,
        "expected visible content + marks"
    );
}

#[test]
fn cmyk_spot_colors_pdfa2b_pdfua1_and_clickable_links() {
    let fonts = load_test_fonts();

    // Sub-test A: CMYK & Spot/Separation colors.
    let color_html = r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<style>
  @page { size: A5; margin: 15mm; }
  .cmyk-text { color: device-cmyk(0, 1, 1, 0); background-color: device-cmyk(0.1, 0, 0, 0); }
  .spot-text { color: color(--spot "Pantone 186 C" 100% #c8102e); }
</style>
</head>
<body>
  <h1>色空間検証</h1>
  <p class="cmyk-text">CMYK カラーテキストと背景。</p>
  <p class="spot-text">特色 Separation インキのテキスト。</p>
</body>
</html>"#;

    let color_opts = PdfOptions {
        title: Some("CMYK and Spot".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        standard: PdfStandard::Default,
        ..Default::default()
    };
    let (tree_c, pdf_c) = render_html_to_pdf(color_html, &[], &fonts, &color_opts).unwrap();
    let has_cmyk_text = tree_c.pages[0].items.iter().any(|ti| {
        matches!(
            &ti.item,
            DrawItem::TextRun {
                color: sorane_typeset::inline::PaintColor::Cmyk {
                    c: 0,
                    m: 255,
                    y: 255,
                    k: 0,
                    a: 255,
                },
                ..
            }
        )
    });
    assert!(has_cmyk_text, "expected PaintColor::Cmyk text run");
    let has_cmyk_bg = tree_c.pages[0].items.iter().any(|ti| {
        matches!(
            &ti.item,
            DrawItem::Rect {
                fill: Some(sorane_typeset::inline::PaintColor::Cmyk {
                    c: 26,
                    m: 0,
                    y: 0,
                    k: 0,
                    a: 255,
                }),
                ..
            }
        )
    });
    assert!(has_cmyk_bg, "expected PaintColor::Cmyk background rect");
    let has_spot_text = tree_c.pages[0].items.iter().any(|ti| {
        matches!(
            &ti.item,
            DrawItem::TextRun {
                color: sorane_typeset::inline::PaintColor::Spot {
                    name,
                    tint: 255,
                    ..
                },
                ..
            } if name == "Pantone 186 C"
        )
    });
    assert!(has_spot_text, "expected PaintColor::Spot text run");

    let parsed_c = Pdf::new(Arc::new(pdf_c.clone())).expect("hayro should parse CMYK PDF");
    let stream_c = String::from_utf8_lossy(
        parsed_c.pages()[0]
            .page_stream()
            .expect("expected decoded page stream"),
    )
    .into_owned();
    assert!(
        stream_c.contains("0 1 1 0 k"),
        "expected ISO 32000 DeviceCMYK fill operator `0 1 1 0 k` in page stream, got:\n{stream_c}"
    );
    assert!(
        pdf_contains(&pdf_c, b"/Separation"),
        "expected /Separation spot color space in PDF"
    );
    assert!(
        pdf_contains(&pdf_c, b"Pantone"),
        "expected Pantone colorant name in PDF"
    );
    let pixmap_c = rasterize_page(&pdf_c, 0, 0.8);
    assert!(count_non_white_pixels(&pixmap_c) > 400);

    // Sub-test B: Dual PDF/A-2b + PDF/UA-1 conformance + internal & external clickable links.
    let svg_uri = "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI4MCIgaGVpZ2h0PSIzMCI+PHJlY3Qgd2lkdGg9IjgwIiBoZWlnaHQ9IjMwIiBmaWxsPSIjMmI2Y2IwIi8+PC9zdmc+";
    let pdfa_html = format!(
        r##"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<style>
  @page {{ size: A5; margin: 15mm; }}
  .break {{ break-before: page; }}
</style>
</head>
<body>
  <h1 id="sec-1">第1節 概要</h1>
  <p>内部リンク: <a href="#sec-2">第2節へ移動</a></p>
  <p>外部リンク: <a href="https://example.com">Example Site</a></p>
  <figure><img src="{svg_uri}" alt="サンプル図形"></figure>
  <h2 id="sec-2" class="break">第2節 詳細</h2>
  <p>PDF/A-2b と PDF/UA-1 の両方を通過する検証本文。</p>
</body>
</html>"##
    );

    let pdfa_opts = PdfOptions {
        title: Some("PDF/A-UA Test".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        standard: PdfStandard::PdfA2bUa1,
        enable_links: true,
        cmyk_profile: None,
    };
    let (_tree_a, pdf_a) = render_html_to_pdf(&pdfa_html, &[], &fonts, &pdfa_opts).unwrap();
    let (_tree_b, pdf_b) = render_html_to_pdf(&pdfa_html, &[], &fonts, &pdfa_opts).unwrap();
    assert_eq!(pdf_a, pdf_b, "PDF/A-2b+UA-1 output must be deterministic");
    assert!(pdf_contains(&pdf_a, b"/StructTreeRoot"));
    assert!(pdf_contains(&pdf_a, b"/Annots"));
    assert!(pdf_contains(&pdf_a, b"/Link"));
    assert!(pdf_contains(&pdf_a, b"/URI"));
    assert!(pdf_contains(&pdf_a, b"example.com"));
}

#[test]
fn multicolumn_pagination_rules_span_and_soranedocs_compat() {
    let fonts = load_test_fonts();

    // Sub-test A: 2-column layout with column-span: all, break-before: column, column-rule, multi-page.
    let mut filler = String::new();
    for i in 1..=26 {
        filler.push_str(&format!(
            "<p>段落{i}: 2段組のページまたぎと段間罫線を検証するための本文テキストです。長い文章を複数段へ流し込みます。</p>\n"
        ));
    }
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<style>
  @page {{ size: A5; margin: 14mm; }}
  .cols {{
    column-count: 2;
    column-gap: 16pt;
    column-rule: 0.75pt solid #666;
  }}
  .span-all {{
    column-span: all;
  }}
  .col-break {{
    break-before: column;
  }}
</style>
</head>
<body>
  <div class="cols">
    <h1 class="span-all">全段ぶち抜き見出し</h1>
    <p>左段の最初の段落。</p>
    <hr class="col-break">
    <p>強制段区切り後の右段段落。</p>
    {filler}
  </div>
</body>
</html>"#
    );

    let opts = PdfOptions {
        title: Some("Multi-column Test".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        ..Default::default()
    };
    let (tree, _pdf) = render_html_to_pdf(&html, &[], &fonts, &opts).unwrap();
    assert!(
        tree.pages.len() >= 2,
        "expected multi-column content to span >= 2 pages, got {}",
        tree.pages.len()
    );
    let p0 = &tree.pages[0];
    let mid_x = p0.size.width_pt * 0.5;
    let has_left = p0.items.iter().any(|ti| {
        matches!(&ti.item, DrawItem::TextRun { x, text, .. } if *x < mid_x && text.contains("左段"))
    });
    let has_right = p0.items.iter().any(|ti| {
        matches!(&ti.item, DrawItem::TextRun { x, text, .. } if *x > mid_x && text.contains("右段"))
    });
    assert!(has_left, "expected left-column text on page 1");
    assert!(has_right, "expected right-column text on page 1");

    let span_heading_y = p0.items.iter().find_map(|ti| match &ti.item {
        DrawItem::TextRun {
            x,
            baseline_y,
            text,
            ..
        } if text.contains("全段ぶち抜き") => Some((*x, *baseline_y)),
        _ => None,
    });
    let (hx, hy) = span_heading_y.expect("expected column-span: all heading on page 1");
    assert!(
        hx <= p0.margin_pt.left + 2.0,
        "heading should start at left margin, got {hx}"
    );

    let col_rule = p0.items.iter().find_map(|ti| match &ti.item {
        DrawItem::Line { x1, y1, x2, y2, .. }
            if (x1 - x2).abs() < 0.1 && (y2 - y1) > 20.0 && (*x1 - mid_x).abs() < 12.0 =>
        {
            Some(*y1)
        }
        _ => None,
    });
    let rule_y1 = col_rule.expect("expected vertical column-rule line near page center");
    assert!(
        rule_y1 > hy,
        "column rule ({rule_y1}) should start below spanning heading ({hy})"
    );

    // Sub-test B: 03-soranedocs-compat.md renders cleanly in 2 columns.
    let source = fs::read_to_string(fixture_path("03-soranedocs-compat.md")).unwrap();
    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        sectionize: true,
        highlight_code: true,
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
        page_margin: Some("20mm 15mm".to_owned()),
        writing_mode: WritingMode::Horizontal,
        spread: true,
        target_counter_pages: true,
        paged_footnotes_css: true,
        ..StandaloneOptions::default()
    };
    standalone_opts.apply_metadata(&meta);
    let compat_html = render_standalone(&source, &render_opts, None, &standalone_opts).unwrap();
    let (compat_tree, compat_pdf) = render_html_to_pdf(&compat_html, &[], &fonts, &opts).unwrap();
    let cp0 = &compat_tree.pages[0];
    let c_mid = cp0.size.width_pt * 0.5;
    let has_c_left = cp0.items.iter().any(|ti| {
        matches!(&ti.item, DrawItem::TextRun { x, baseline_y, .. } if *x < c_mid && *baseline_y > cp0.margin_pt.top && *baseline_y < cp0.size.height_pt - cp0.margin_pt.bottom)
    });
    let has_c_right = cp0.items.iter().any(|ti| {
        matches!(&ti.item, DrawItem::TextRun { x, baseline_y, .. } if *x > c_mid && *baseline_y > cp0.margin_pt.top && *baseline_y < cp0.size.height_pt - cp0.margin_pt.bottom)
    });
    assert!(
        has_c_left && has_c_right,
        "expected 03-soranedocs-compat body runs in both columns"
    );
    let compat_pix = rasterize_page(&compat_pdf, 0, 0.6);
    assert!(count_non_white_pixels(&compat_pix) > 500);
}

#[test]
fn page_floats_top_and_bottom_reserve_space_without_overlap() {
    let fonts = load_test_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<style>
  @page {
    size: A5;
    margin: 15mm;
    @footnote {
      border-top: 0.5pt solid #888;
      margin-top: 6pt;
      padding-top: 4pt;
    }
  }
  .float-top {
    float: top;
    background-color: #eef4fb;
    border: 0.5pt solid #aac4e2;
  }
  .float-bottom {
    float: bottom;
    background-color: #f7f1e8;
    border: 0.5pt solid #d8c2a0;
  }
  .fn {
    float: footnote;
    footnote-policy: line;
  }
</style>
</head>
<body>
  <figure class="float-top"><p>上部ページフロート図表</p></figure>
  <figure class="float-bottom"><p>下部ページフロート図表</p></figure>
  <p>本文の開始段落。<span class="fn">ページ最下部の脚注本文。</span></p>
  <p>本文の2番目の段落。上下フロートと重ならないことを確認します。</p>
</body>
</html>"#;

    let opts = PdfOptions {
        title: Some("Page Floats Test".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        ..Default::default()
    };
    let (tree, _pdf) = render_html_to_pdf(html, &[], &fonts, &opts).unwrap();
    assert_eq!(tree.pages.len(), 1);
    let p = &tree.pages[0];

    let find_y = |needle: &str| -> f32 {
        p.items
            .iter()
            .find_map(|ti| match &ti.item {
                DrawItem::TextRun {
                    baseline_y, text, ..
                } if text.contains(needle) => Some(*baseline_y),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing text containing {needle:?}"))
    };

    let top_y = find_y("上部ページフロート");
    let body_y = find_y("本文の開始段落");
    let bot_y = find_y("下部ページフロート");
    let fn_y = find_y("ページ最下部の脚注");

    assert!(
        top_y < body_y,
        "top float ({top_y}) should sit above body ({body_y})"
    );
    assert!(
        body_y < bot_y,
        "body ({body_y}) should sit above bottom float ({bot_y})"
    );
    assert!(
        bot_y < fn_y,
        "bottom float ({bot_y}) should sit above footnotes ({fn_y})"
    );

    let fn_rule_y = p
        .items
        .iter()
        .find_map(|ti| match &ti.item {
            DrawItem::Line { y1, y2, .. } if (y1 - y2).abs() < 0.1 && *y1 > bot_y => Some(*y1),
            _ => None,
        })
        .expect("expected footnote separator rule below bottom float");
    assert!(
        fn_rule_y < fn_y,
        "footnote rule ({fn_rule_y}) should sit above footnote text ({fn_y})"
    );
}

#[test]
fn webpub_multi_chapter_fixture_end_to_end() {
    let fonts = load_test_fonts();
    let src_dir = fixture_path("05-webpub-multi");
    let tmp_dir = std::env::temp_dir().join("sorane-typeset-phase5-webpub-test");
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).unwrap();

    let chapter_files = ["01-ch1.md", "02-ch2.md", "03-colophon.md"];
    let mut entries = Vec::new();
    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        sectionize: true,
        ..RenderOptions::default()
    };
    let standalone_opts = StandaloneOptions {
        page_size: Some("A5".to_owned()),
        page_margin: Some("16mm 14mm".to_owned()),
        writing_mode: WritingMode::Horizontal,
        spread: false,
        target_counter_pages: true,
        paged_footnotes_css: true,
        ..StandaloneOptions::default()
    };

    for md_name in chapter_files {
        let md = fs::read_to_string(src_dir.join(md_name)).unwrap();
        let title = Renderer::with_options(&render_opts)
            .render(&md)
            .unwrap()
            .document
            .metadata
            .and_then(|m| {
                m.values
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| md_name.to_owned());
        let html_name = md_name.replace(".md", ".html");
        let html = render_standalone(&md, &render_opts, None, &standalone_opts).unwrap();
        fs::write(tmp_dir.join(&html_name), html).unwrap();
        entries.push(PublicationEntry {
            url: html_name,
            title,
            rel: None,
        });
    }

    let mut css = BASE_CSS.to_owned();
    css.push('\n');
    css.push_str(&build_paged_media_css(&standalone_opts, "ja", true));
    fs::write(tmp_dir.join("sorane-mark.css"), css).unwrap();

    let config = PublicationConfig {
        title: Some("複数章 WebPub 検証書".to_owned()),
        lang: Some("ja".to_owned()),
        size: Some("A5".to_owned()),
        margin: Some("16mm 14mm".to_owned()),
        writing_mode: WritingMode::Horizontal,
        ..Default::default()
    };
    let manifest_json =
        generate_webpub_manifest(&config, &entries, &["sorane-mark.css".to_owned()]);
    fs::write(
        tmp_dir.join("publication.json"),
        serde_json::to_string_pretty(&manifest_json).unwrap(),
    )
    .unwrap();

    let opts = PdfOptions {
        tagged: true,
        ..Default::default()
    };
    let (tree_a, pdf_a) = render_webpub_directory_to_pdf(&tmp_dir, &[], &fonts, &opts).unwrap();
    let (_tree_b, pdf_b) = render_webpub_directory_to_pdf(&tmp_dir, &[], &fonts, &opts).unwrap();
    let _ = fs::remove_dir_all(&tmp_dir);

    assert_eq!(pdf_a, pdf_b, "WebPub PDF must be byte-identical");
    assert!(
        tree_a.pages.len() >= 3,
        "expected >= 3 pages across 3 chapters, got {}",
        tree_a.pages.len()
    );
    for (idx, p) in tree_a.pages.iter().enumerate() {
        assert_eq!(
            p.display_page_number,
            idx + 1,
            "expected continuous page numbering"
        );
    }

    let colophon_page = tree_a
        .pages
        .iter()
        .find(|p| p.page_name.as_deref() == Some("colophon"))
        .expect("expected a page with page_name == Some(\"colophon\")");
    assert!(
        colophon_page.items.iter().any(
            |ti| matches!(&ti.item, DrawItem::TextRun { text, .. } if text.contains("soraneMark Project"))
        ),
        "expected colophon text on colophon page"
    );

    let ch1_outline = tree_a
        .outlines
        .iter()
        .find(|o| o.title.contains("第1章 序論"))
        .expect("missing ch1 outline");
    let ch2_outline = tree_a
        .outlines
        .iter()
        .find(|o| o.title.contains("第2章 レイアウト"))
        .expect("missing ch2 outline");
    assert!(
        ch2_outline.page_index > ch1_outline.page_index,
        "expected ch2 outline on a later page than ch1"
    );

    for idx in 0..tree_a.pages.len() {
        let pix = rasterize_page(&pdf_a, idx, 0.7);
        assert!(
            count_non_white_pixels(&pix) > 150,
            "page {idx} should render visible content"
        );
    }
}

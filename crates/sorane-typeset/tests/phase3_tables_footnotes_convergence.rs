// SPDX-License-Identifier: MIT OR Apache-2.0

//! End-to-end Phase 3 verification:
//! - Full table grid (`colspan`/`rowspan`) & multi-page `thead` repeat
//! - Dynamic footnotes (`float: footnote` + `@footnote` shrinking + `footnote-policy: line`)
//! - Multi-pass convergence (`target-counter()`, `leader('.')`, `counter(pages)`)
//! - Local `taffy` sub-layout delegation for unfragmented Flex/Grid containers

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
    layout::{DrawItem, PageFragment, SemanticTag, TableCellTag},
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
    let root = std::env::var_os("SORANE_TYPESET_TEST_FONTS")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "/usr/share/fonts".into());
    for (role, path) in [
        (FontRole::Regular, "truetype/dejavu/DejaVuSans.ttf"),
        (FontRole::Bold, "truetype/dejavu/DejaVuSans-Bold.ttf"),
        (FontRole::Mono, "truetype/dejavu/DejaVuSansMono.ttf"),
        (FontRole::CjkFallback, "opentype/ipafont-gothic/ipag.ttf"),
    ] {
        let path = root.join(path);
        let bytes = fs::read(&path)
            .unwrap_or_else(|error| panic!("failed reading font {}: {error}", path.display()));
        bundle.add_font(role, bytes, 0).unwrap();
    }
    bundle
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

fn find_text_pos(page: &PageFragment, needle: &str) -> Option<(f32, f32, f32)> {
    page.items.iter().find_map(|ti| match &ti.item {
        DrawItem::TextRun {
            x,
            baseline_y,
            advance_pt,
            text,
            ..
        } if text.contains(needle) => Some((*x, *baseline_y, *advance_pt)),
        _ => None,
    })
}

fn find_enclosing_rect(page: &PageFragment, x: f32, y: f32) -> Option<(f32, f32, f32, f32)> {
    page.items.iter().find_map(|ti| match &ti.item {
        DrawItem::Rect { rect, .. }
            if x >= rect.x - 1.0
                && x <= rect.x + rect.w + 1.0
                && y >= rect.y - 1.0
                && y <= rect.y + rect.h + 1.0 =>
        {
            Some((rect.x, rect.y, rect.w, rect.h))
        }
        _ => None,
    })
}

fn count_non_white_pixels(pixmap: &hayro::vello_cpu::Pixmap) -> usize {
    pixmap
        .data()
        .iter()
        .filter(|px| px.r < 250 || px.g < 250 || px.b < 250)
        .count()
}

#[test]
fn phase3_table_colspan_rowspan_and_multipage_thead_repeat() {
    let fonts = load_test_fonts();
    let mut rows_html = String::new();
    rows_html.push_str(
        "<tr><td>SPAN_COL</td><td colspan=\"2\">MergedTwoCols</td></tr>\n\
         <tr><td rowspan=\"2\">MergedTwoRows</td><td>RowA_Col2</td><td>RowA_Col3</td></tr>\n\
         <tr><td>RowB_Col2</td><td>RowB_Col3</td></tr>\n",
    );
    for i in 1..=45 {
        rows_html.push_str(&format!(
            "<tr id=\"evidence-{i:02}\"><td>Item-{i:02}</td><td>Spec detail for row {i:02} with wrapping text</td><td>Note-{i:02}</td></tr>\n"
        ));
    }

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="ja">
<head>
<style>
@page {{ size: A4; margin: 18mm 16mm; }}
thead {{ display: table-header-group; }}
table {{ break-inside: avoid; }}
</style>
</head>
<body>
<table>
<thead><tr><th>項目</th><th>仕様</th><th>備考</th></tr></thead>
<tbody>
{rows_html}
</tbody>
</table>
</body>
</html>"#
    );

    let opts = PdfOptions {
        title: Some("Phase 3 Table Test".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        ..Default::default()
    };
    let (tree_a, pdf_a) = render_html_to_pdf(&html, &[], &fonts, &opts).unwrap();
    let (_tree_b, pdf_b) = render_html_to_pdf(&html, &[], &fonts, &opts).unwrap();
    assert_eq!(pdf_a, pdf_b, "table PDF must be byte-identical");
    assert!(
        tree_a.pages.len() >= 2,
        "expected table to span >= 2 pages, got {}",
        tree_a.pages.len()
    );

    assert_eq!(tree_a.anchors["evidence-01"].page_index, 0);
    assert!(tree_a.anchors["evidence-45"].page_index > 0);
    for p_idx in [0usize, 1usize] {
        assert!(tree_a.pages[p_idx].items.iter().any(|ti| matches!(
            ti.tag,
            SemanticTag::StructuredTableCell(TableCellTag { header: true, repeated, .. })
                if repeated == (p_idx != 0)
        )));
    }

    // 1. thead must repeat on both page 1 and page 2.
    for p_idx in [0usize, 1usize] {
        let hdr_text: String = tree_a.pages[p_idx]
            .items
            .iter()
            .filter(|ti| {
                matches!(
                    ti.tag,
                    SemanticTag::StructuredTableCell(TableCellTag { header: true, .. })
                )
            })
            .filter_map(|ti| match &ti.item {
                DrawItem::TextRun { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            hdr_text.contains("項目") && hdr_text.contains("仕様") && hdr_text.contains("備考"),
            "expected repeated thead on page {}, got: {hdr_text:?}",
            p_idx + 1
        );
    }

    // 2. Verify colspan=2 rect width ~= width(col 1) + width(col 2) under content-driven widths.
    let p1 = &tree_a.pages[0];
    let (hdr0_x, hdr0_y, _) = find_text_pos(p1, "項目").expect("missing 項目 header");
    let (_, _, _, single_hdr_h) =
        find_enclosing_rect(p1, hdr0_x, hdr0_y).expect("missing th0 rect");
    let (hdr1_x, hdr1_y, _) = find_text_pos(p1, "仕様").expect("missing 仕様 header");
    let (_, _, col1_w, _) = find_enclosing_rect(p1, hdr1_x, hdr1_y).expect("missing th1 rect");
    let (hdr2_x, hdr2_y, _) = find_text_pos(p1, "備考").expect("missing 備考 header");
    let (_, _, col2_w, _) = find_enclosing_rect(p1, hdr2_x, hdr2_y).expect("missing th2 rect");
    let (cs_x, cs_y, _) = find_text_pos(p1, "MergedTwoCols").expect("missing colspan cell");
    let (_, _, cs_w, _) = find_enclosing_rect(p1, cs_x, cs_y).expect("missing colspan rect");
    let expected_cs_w = col1_w + col2_w;
    assert!(
        (cs_w - expected_cs_w).abs() < 2.0,
        "expected colspan=2 width ~= {expected_cs_w}, got {cs_w}"
    );

    // 3. Verify rowspan=2 rect height > single row height and both spanned rows stay on page 1.
    let (rs_x, rs_y, _) = find_text_pos(p1, "MergedTwoRows").expect("missing rowspan cell");
    let (_, _, _, rs_h) = find_enclosing_rect(p1, rs_x, rs_y).expect("missing rowspan rect");
    assert!(
        rs_h > single_hdr_h * 1.6,
        "expected rowspan=2 height ({rs_h}) to span two rows (> {})",
        single_hdr_h * 1.6
    );
    assert!(
        find_text_pos(p1, "RowA_Col2").is_some() && find_text_pos(p1, "RowB_Col2").is_some(),
        "expected both rows of rowspan=2 group on the same page"
    );

    let parsed = Pdf::new(Arc::new(pdf_a)).expect("hayro must parse table PDF");
    assert_eq!(parsed.pages().len(), tree_a.pages.len());
}

#[test]
fn phase3_dynamic_footnotes_area_shrinking_and_line_policy_deferral() {
    let fonts = load_test_fonts();

    // Sub-case A: footnote-policy: line keeps referring line and footnote together on page 2.
    let mut filler = String::new();
    // Use an explicit compact page height (260pt) so filling ~85% is deterministic and fast.
    for i in 1..=9 {
        filler.push_str(&format!("<p>Filler line paragraph number {i}.</p>\n"));
    }
    let html_line_policy = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
@page {{
  size: 400pt 260pt;
  margin: 20pt 20pt;
  @footnote {{
    border-top: 0.75pt solid #666;
    padding-top: 4pt;
    margin-top: 6pt;
  }}
}}
p {{ margin: 0; font-size: 10pt; }}
.footnote {{
  float: footnote;
  footnote-policy: line;
  font-size: 8.5pt;
}}
::footnote-call {{ content: counter(footnote); }}
::footnote-marker {{ content: counter(footnote) ". "; }}
</style>
</head>
<body>
{filler}
<p>CallLineToken here<span class="footnote">DeferredFootnoteLineOne and more words to ensure the footnote needs multiple lines to wrap nicely inside the bottom footnote area of the page.</span>.</p>
</body>
</html>"#
    );
    let opts = PdfOptions::default();
    let (tree_a, pdf_a) = render_html_to_pdf(&html_line_policy, &[], &fonts, &opts).unwrap();
    assert!(
        tree_a.pages.len() >= 2,
        "expected footnote-policy: line to push referring line to page 2, got {} page(s)",
        tree_a.pages.len()
    );
    let p1_text = page_text(&tree_a.pages[0]);
    let p2_text = page_text(&tree_a.pages[1]);
    assert!(
        !p1_text.contains("CallLineToken") && !p1_text.contains("DeferredFootnoteLineOne"),
        "call and footnote must not remain on page 1"
    );
    assert!(
        p2_text.contains("CallLineToken") && p2_text.contains("DeferredFootnoteLineOne"),
        "call and footnote must move together to page 2, got p2={p2_text:?}"
    );
    let has_fn_tag = tree_a.pages[1]
        .items
        .iter()
        .any(|ti| ti.tag == SemanticTag::Footnote);
    assert!(has_fn_tag, "expected SemanticTag::Footnote on page 2");
    let has_rule = tree_a.pages[1].items.iter().any(|ti| {
        matches!(
            ti.item,
            DrawItem::Line { y1, y2, .. } if (y1 - y2).abs() < 0.1 && y1 > 120.0
        )
    });
    assert!(has_rule, "expected @footnote separator rule on page 2");
    let parsed_a = Pdf::new(Arc::new(pdf_a)).expect("hayro must parse footnote policy PDF");
    assert_eq!(parsed_a.pages().len(), tree_a.pages.len());

    // Sub-case B: @footnote area dynamically shrinks remaining_h() so body never overlaps rule.
    let mut body_after = String::new();
    for i in 1..=25 {
        body_after.push_str(&format!("<p>BodyParagraph-{i:02} fills page.</p>\n"));
    }
    let html_shrink = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
@page {{
  size: 400pt 260pt;
  margin: 20pt 20pt;
  @footnote {{
    border-top: 0.75pt solid #888;
    padding-top: 4pt;
    margin-top: 8pt;
  }}
}}
p {{ margin: 0; font-size: 10pt; }}
.footnote {{ float: footnote; footnote-policy: line; font-size: 8.5pt; }}
</style>
</head>
<body>
<p>First<span class="footnote">Note one body text.</span> and second<span class="footnote">Note two body text.</span> and third<span class="footnote">Note three body text.</span>.</p>
{body_after}
</body>
</html>"#
    );
    let (tree_b, _pdf_b) = render_html_to_pdf(&html_shrink, &[], &fonts, &opts).unwrap();
    assert!(tree_b.pages.len() >= 2, "expected overflow onto page 2");
    let p1 = &tree_b.pages[0];
    let rule_y = p1
        .items
        .iter()
        .find_map(|ti| match ti.item {
            DrawItem::Line { y1, y2, .. } if (y1 - y2).abs() < 0.1 => Some(y1),
            _ => None,
        })
        .expect("expected @footnote separator line on page 1");
    let max_body_y = p1
        .items
        .iter()
        .filter(|ti| ti.tag == SemanticTag::Paragraph)
        .filter_map(|ti| match ti.item {
            DrawItem::TextRun { baseline_y, .. } => Some(baseline_y),
            _ => None,
        })
        .fold(0.0_f32, f32::max);
    assert!(
        max_body_y < rule_y,
        "body baseline ({max_body_y}) must remain above @footnote separator rule ({rule_y})"
    );
}

#[test]
fn phase3_multipass_convergence_toc_leaders_and_xref_target_counter() {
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
        title: Some("Phase 3 Convergence Book".to_owned()),
        lang: Some("ja".to_owned()),
        tagged: true,
        ..Default::default()
    };

    let (tree_a, pdf_a) = render_html_to_pdf(&html, &[], &fonts, &pdf_opts).unwrap();
    let (_tree_b, pdf_b) = render_html_to_pdf(&html, &[], &fonts, &pdf_opts).unwrap();
    assert_eq!(pdf_a, pdf_b, "converged PDF must be byte-identical");
    assert!(
        tree_a.convergence.converged,
        "expected convergence within pass limit, got {:?}",
        tree_a.convergence
    );
    assert!(
        tree_a.convergence.passes >= 2,
        "expected >= 2 passes for target-counter() resolution, got {:?}",
        tree_a.convergence
    );

    // Verify TOC entries have leader dots and exact target page numbers.
    let toc_page = tree_a
        .pages
        .iter()
        .find(|p| {
            p.items.iter().any(
                |ti| matches!(&ti.item, DrawItem::TextRun { text, .. } if text.contains(". .")),
            )
        })
        .expect("expected a page with TOC dotted leaders");
    assert!(
        toc_page
            .items
            .iter()
            .any(|ti| matches!(&ti.item, DrawItem::TextRun { text, .. } if text.contains(". ."))),
        "expected dotted leader text run in TOC"
    );

    // Verify .sorane-xref resolves to （p.N） matching anchor display_page_number.
    let all_text: String = tree_a.pages.iter().map(page_text).collect();
    if let Some(fig_anchor) = tree_a.anchors.get("fig:arch") {
        let expected_fig = format!("（p.{}）", fig_anchor.display_page_number);
        assert!(
            all_text.contains(&expected_fig),
            "expected xref '{expected_fig}' for #fig:arch"
        );
    }
    if let Some(tbl_anchor) = tree_a.anchors.get("tbl:spec") {
        let expected_tbl = format!("（p.{}）", tbl_anchor.display_page_number);
        assert!(
            all_text.contains(&expected_tbl),
            "expected xref '{expected_tbl}' for #tbl:spec"
        );
    }

    // Verify inline multi-paragraph footnote [^fn1] renders in @footnote area.
    let fn_text: String = tree_a
        .pages
        .iter()
        .flat_map(|p| p.items.iter())
        .filter(|ti| ti.tag == SemanticTag::Footnote)
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        fn_text.contains("脚注の第1段落") && fn_text.contains("脚注の第2段落"),
        "expected multi-paragraph footnote content, got: {fn_text:?}"
    );
    assert!(
        fn_text.replace(' ', "").contains("E=mc"),
        "expected inline math inside footnote, got: {fn_text:?}"
    );

    let parsed = Pdf::new(Arc::new(pdf_a)).expect("hayro must parse converged PDF");
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let rs = RenderSettings {
        x_scale: 0.5,
        y_scale: 0.5,
        bg_color: WHITE,
        ..Default::default()
    };
    let pix = render(&parsed.pages()[0], &cache, &interp, &rs);
    assert!(count_non_white_pixels(&pix) > 500);
}

fn find_contiguous_phrase_pos(page: &PageFragment, phrase: &str) -> Option<(f32, f32)> {
    let mut runs: Vec<(f32, f32, f32, &str)> = page
        .items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun {
                x,
                baseline_y,
                advance_pt,
                text,
                ..
            } => Some((*x, *baseline_y, *advance_pt, text.as_str())),
            _ => None,
        })
        .collect();
    runs.sort_by(|a, b| {
        let ya = (a.1 / 2.0).round() as i32;
        let yb = (b.1 / 2.0).round() as i32;
        ya.cmp(&yb).then_with(|| a.0.total_cmp(&b.0))
    });
    for i in 0..runs.len() {
        let (sx, sy, adv0, s0) = runs[i];
        let mut end_x = sx + adv0;
        let mut buf = String::from(s0);
        if buf.contains(phrase) {
            return Some((sx, sy));
        }
        for &(nx, ny, nadv, ns) in &runs[i + 1..] {
            if (ny - sy).abs() > 2.0 || (nx - end_x).abs() > 8.0 {
                break;
            }
            buf.push_str(ns);
            end_x = nx + nadv;
            if buf.contains(phrase) {
                return Some((sx, sy));
            }
        }
    }
    None
}

#[test]
fn phase3_taffy_grid_and_flex_side_by_side_layout() {
    let fonts = load_test_fonts();
    let source = fs::read_to_string(fixture_path("01-horizontal-book.md")).unwrap();
    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        sectionize: true,
        highlight_code: false,
        ..RenderOptions::default()
    };
    let standalone_opts = StandaloneOptions {
        page_size: Some("A4".to_owned()),
        page_margin: Some("18mm 16mm".to_owned()),
        writing_mode: WritingMode::Horizontal,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(&source, &render_opts, None, &standalone_opts).unwrap();
    let (tree, pdf_bytes) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let parsed = Pdf::new(Arc::new(pdf_bytes)).expect("hayro must parse taffy PDF");
    assert_eq!(parsed.pages().len(), tree.pages.len());

    // 1. Check :::columns 2 side-by-side placement.
    let col_page = tree
        .pages
        .iter()
        .find(|p| find_text_pos(p, "左段の本文").is_some())
        .expect("missing 左段の本文");
    let (lx, ly, _) = find_text_pos(col_page, "左段の本文").unwrap();
    let (rx, ry, _) = find_text_pos(col_page, "右段の本文").expect("missing 右段の本文");
    assert!(
        (ly - ry).abs() < 10.0,
        "columns must align horizontally: ly={ly}, ry={ry}"
    );
    assert!(
        rx > lx + 100.0,
        "right column must sit right of left column: lx={lx}, rx={rx}"
    );

    // 2. Check :::cards 2 side-by-side placement (note CJK+ASCII splits across fonts).
    let card_page = tree
        .pages
        .iter()
        .find(|p| find_contiguous_phrase_pos(p, "カードA").is_some())
        .expect("missing カードA");
    let (ax, ay) = find_contiguous_phrase_pos(card_page, "カードA").unwrap();
    let (bx, by) = find_contiguous_phrase_pos(card_page, "カードB").expect("missing カードB");
    assert!(
        (ay - by).abs() < 10.0,
        "cards must align horizontally: ay={ay}, by={by}"
    );
    assert!(
        bx > ax + 100.0,
        "card B must sit right of card A: ax={ax}, bx={bx}"
    );

    // 3. Synthetic 2fr 1fr grid + flex row delegation.
    let syn_html = r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
@page { size: A4; margin: 20pt; }
.g { display: grid; grid-template-columns: 2fr 1fr; gap: 12pt; }
.g > div { border: 1pt solid #999; padding: 6pt; }
.f { display: flex; flex-direction: row; gap: 10pt; margin-top: 12pt; }
.f > div { flex: 1; border: 1pt solid #aaa; padding: 6pt; }
</style>
</head>
<body>
<div class="g">
  <div>WideTwoFr</div>
  <div>NarrowOneFr</div>
</div>
<div class="f">
  <div>FlexLeft</div>
  <div>FlexRight</div>
</div>
</body>
</html>"#;
    let (syn_tree, _) = render_html_to_pdf(syn_html, &[], &fonts, &PdfOptions::default()).unwrap();
    let p = &syn_tree.pages[0];
    let (gx1, gy1, _) = find_text_pos(p, "WideTwoFr").unwrap();
    let (gx2, gy2, _) = find_text_pos(p, "NarrowOneFr").unwrap();
    let (_, _, w1, _) = find_enclosing_rect(p, gx1, gy1).expect("missing grid item 1 rect");
    let (_, _, w2, _) = find_enclosing_rect(p, gx2, gy2).expect("missing grid item 2 rect");
    assert!((gy1 - gy2).abs() < 6.0);
    let ratio = w1 / w2;
    assert!(
        (ratio - 2.0).abs() < 0.15,
        "expected 2fr:1fr ratio ~= 2.0, got {ratio} (w1={w1}, w2={w2})"
    );
    let (fx1, fy1, _) = find_text_pos(p, "FlexLeft").unwrap();
    let (fx2, fy2, _) = find_text_pos(p, "FlexRight").unwrap();
    assert!((fy1 - fy2).abs() < 6.0 && fx2 > fx1 + 100.0);
}

#[test]
fn page_label_paints_a_background_behind_both_margin_boxes() {
    let fonts = load_test_fonts();
    let html = r#"<!DOCTYPE html><html><head><style>
    @page {
        @top-center { content: "TLP:CLEAR"; color: white; background-color: black; }
        @bottom-center { content: "TLP:CLEAR"; color: white; background-color: black; }
    }
    </style></head><body><p>Incident report</p></body></html>"#;
    let (layout, _) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let page = &layout.pages[0];
    let labels: Vec<_> = page
        .items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| match &item.item {
            DrawItem::TextRun {
                text,
                x,
                baseline_y,
                ..
            } if text == "TLP:CLEAR" => Some((index, *x, *baseline_y)),
            _ => None,
        })
        .collect();
    assert_eq!(labels.len(), 2);
    for (index, x, baseline) in labels {
        assert!(matches!(page.items[index - 1].item,
            DrawItem::Rect { rect, fill: Some(_), .. }
            if rect.x < x && rect.y < baseline && baseline < rect.y + rect.h));
        assert_eq!(page.items[index - 1].tag, SemanticTag::Artifact);
    }
}

#[cfg(feature = "svg")]
#[test]
fn svg_uses_a_registered_font_when_its_named_face_is_missing() {
    let opts = usvg::Options {
        fontdb: load_test_fonts().build_usvg_fontdb(),
        ..Default::default()
    };
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="50">
        <text x="5" y="25" font-family="Missing Diagram Font">Graph 観測</text>
    </svg>"#;
    let tree = usvg::Tree::from_str(svg, &opts).unwrap();
    let [usvg::Node::Text(text)] = tree.root().children() else {
        panic!("expected the SVG text to be shaped");
    };
    assert!(
        text.bounding_box().width() > 40.0,
        "expected Latin and Japanese glyphs"
    );
}

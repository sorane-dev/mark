// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 9 integration tests:
//! - Multi-page split container chrome (`.callout`, `<pre>`, `box-decoration-break: clone`)
//! - Multi-page `vertical-rl` `<blockquote>` background + right-edge accent bar continuity
//! - Block, image, and table `width` / `max-width` / `margin: auto` horizontal centering
//! - Exact snapshot-and-retry `break-inside: avoid` push-down for cards and `<figure>` blocks

use std::{fs, sync::Arc};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    inline::PaintColor,
    layout::DrawItem,
    pdf::PdfOptions,
    render_html_to_pdf,
};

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
            FontRole::Italic,
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Oblique.ttf",
        ),
        (
            FontRole::BoldItalic,
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-BoldOblique.ttf",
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

fn rasterize_all_pages(pdf_bytes: &[u8]) {
    let pdf = Pdf::new(Arc::new(pdf_bytes.to_vec())).expect("hayro should parse PDF");
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let rs = RenderSettings {
        x_scale: 1.0,
        y_scale: 1.0,
        bg_color: WHITE,
        ..Default::default()
    };
    for (idx, page) in pdf.pages().iter().enumerate() {
        let pm = render(page, &cache, &interp, &rs);
        assert!(
            count_non_white_pixels(&pm) > 200,
            "page {} should contain visible rendered content",
            idx + 1
        );
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for &b in bytes {
        s1 = (s1 + u32::from(b)) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    (s2 << 16) | s1
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(chunk_type);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn make_solid_rgb_png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut png = Vec::from([137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    push_png_chunk(&mut png, b"IHDR", &ihdr);

    let row_len = 1 + (width as usize) * 3;
    let mut raw = Vec::with_capacity(row_len * height as usize);
    let mut row = Vec::with_capacity(row_len);
    row.push(0);
    for _ in 0..width {
        row.extend_from_slice(&rgb);
    }
    for _ in 0..height {
        raw.extend_from_slice(&row);
    }
    let mut zlib = Vec::with_capacity(raw.len() + 16);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0usize;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65535);
        let is_last = u8::from(offset + chunk_len == raw.len());
        zlib.push(is_last);
        zlib.extend_from_slice(&(chunk_len as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(chunk_len as u16)).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    push_png_chunk(&mut png, b"IDAT", &zlib);
    push_png_chunk(&mut png, b"IEND", &[]);
    png
}

#[test]
fn multipage_chrome_and_pre_preserve_decorations_on_every_page() {
    let fonts = load_test_fonts();
    let callout_paras: String = (1..=12)
        .map(|i| {
            format!("<p>CALLOUT_LINE_{i}: Long styled block content flowing across pages.</p>")
        })
        .collect();
    let pre_lines: String = (1..=26)
        .map(|i| format!("CODE_LINE_{i:02}: let val_{i} = {i};"))
        .collect::<Vec<_>>()
        .join("\n");

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
@page {{ size: 360pt 260pt; margin: 24pt; }}
body {{ font-size: 9.5pt; margin: 0; }}
.callout {{
  background-color: #eff6ff;
  border-left: 4pt solid #1d4ed8;
  border-radius: 6pt;
  padding: 10pt;
  box-decoration-break: clone;
}}
pre {{
  background-color: #f1f5f9;
  border: 1pt solid #94a3b8;
  border-radius: 4pt;
  padding: 8pt;
  box-decoration-break: clone;
}}
</style>
</head>
<body>
  <div class="callout">{callout_paras}</div>
  <pre><code>{pre_lines}</code></pre>
</body>
</html>"#
    );

    let (tree, pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let callout_pages: Vec<usize> = tree
        .pages
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            p.items.iter().any(|ti| {
                matches!(&ti.item, DrawItem::TextRun { text, .. } if text.contains("CALLOUT_LINE_"))
            })
        })
        .map(|(i, _)| i)
        .collect();
    assert!(
        callout_pages.len() >= 2,
        "expected .callout to span >= 2 pages, got {callout_pages:?}"
    );

    for p_idx in &callout_pages {
        let items = &tree.pages[*p_idx].items;
        let has_bg = items.iter().any(|ti| {
            matches!(
                &ti.item,
                DrawItem::RoundedRect {
                    fill: Some(fill),
                    radius_pt,
                    ..
                } if *fill == PaintColor::rgb(0xef, 0xf6, 0xff) && (*radius_pt - 6.0).abs() < 0.2
            )
        });
        let has_bar = items.iter().any(|ti| {
            matches!(
                &ti.item,
                DrawItem::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    color,
                    width_pt,
                } if *color == PaintColor::rgb(0x1d, 0x4e, 0xd8)
                    && (x1 - x2).abs() < 0.1
                    && (y2 - y1) > 10.0
                    && (*width_pt - 4.0).abs() < 0.5
            )
        });
        assert!(
            has_bg && has_bar,
            "page {} of split .callout missing cloned bg={has_bg} or bar={has_bar}",
            p_idx + 1
        );
    }

    let code_pages: Vec<usize> = tree
        .pages
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            p.items.iter().any(|ti| {
                matches!(&ti.item, DrawItem::TextRun { text, .. } if text.contains("CODE_LINE_"))
            })
        })
        .map(|(i, _)| i)
        .collect();
    assert!(
        code_pages.len() >= 2,
        "expected <pre> to span >= 2 pages, got {code_pages:?}"
    );
    for p_idx in &code_pages {
        let items = &tree.pages[*p_idx].items;
        let has_pre_bg = items.iter().any(|ti| {
            matches!(
                &ti.item,
                DrawItem::RoundedRect {
                    fill: Some(fill),
                    ..
                } if *fill == PaintColor::rgb(0xf1, 0xf5, 0xf9)
            )
        });
        assert!(
            has_pre_bg,
            "page {} of split <pre> missing background rect",
            p_idx + 1
        );
    }

    rasterize_all_pages(&pdf);
}

#[test]
fn vertical_rl_multipage_blockquote_preserves_right_accent_bar() {
    let fonts = load_test_fonts();
    let long_quote = "縦書きの長い引用文が複数のページにまたがる場合でも、背景矩形と右端のアクセント線が各ページに欠落なく描画されることを確認するための十分な長さの日本語文章です。さらに文章を追加して二ページ目以降へ確実に分割します。".repeat(3);
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="ja">
<head>
<style>
@page {{ size: 240pt 260pt; margin: 24pt; }}
html, body {{
  writing-mode: vertical-rl;
  font-size: 11pt;
  margin: 0;
}}
blockquote {{
  background-color: #eff6ff;
  border-inline-start-color: #1d4ed8;
}}
</style>
</head>
<body>
  <blockquote><p>{long_quote}</p></blockquote>
</body>
</html>"#
    );

    let (tree, pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    assert!(
        tree.pages.len() >= 2,
        "expected vertical blockquote to span >= 2 pages, got {}",
        tree.pages.len()
    );

    for (idx, page) in tree.pages.iter().enumerate() {
        let has_bg = page.items.iter().any(|ti| {
            matches!(
                &ti.item,
                DrawItem::Rect { fill: Some(fill), .. }
                    | DrawItem::RoundedRect { fill: Some(fill), .. }
                    if *fill == PaintColor::rgb(0xef, 0xf6, 0xff)
            )
        });
        let has_bar = page.items.iter().any(|ti| {
            matches!(
                &ti.item,
                DrawItem::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    color,
                    ..
                } if *color == PaintColor::rgb(0x1d, 0x4e, 0xd8)
                    && (x1 - x2).abs() < 0.1
                    && (y2 - y1) > 20.0
            )
        });
        assert!(
            has_bg && has_bar,
            "vertical page {} missing quote bg={has_bg} or right accent bar={has_bar}",
            idx + 1
        );
    }

    rasterize_all_pages(&pdf);
}

#[test]
fn block_image_and_table_width_max_width_and_margin_auto_centering() {
    let fonts = load_test_fonts();
    let png_b64 = BASE64_STANDARD.encode(make_solid_rgb_png(200, 100, [37, 99, 235]));
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
@page {{ size: A4; margin: 40pt; }}
body {{ font-size: 10pt; margin: 0; }}
.narrow {{
  max-width: 240pt;
  margin: 0 auto 12pt auto;
  padding: 10pt;
  background-color: #f8fafc;
  border: 1pt solid #94a3b8;
}}
img.centered {{
  width: 140pt;
  margin: 8pt auto;
}}
table.centered {{
  width: 260pt;
  margin: 8pt auto;
}}
</style>
</head>
<body>
  <div class="narrow">
    <p>CENTERED_CARD text that wraps inside the constrained 240pt card width.</p>
  </div>
  <img class="centered" src="data:image/png;base64,{png_b64}" alt="aspect test">
  <table class="centered">
    <thead><tr><th>Col A</th><th>Col B</th></tr></thead>
    <tbody><tr><td>Cell 1</td><td>Cell 2</td></tr></tbody>
  </table>
</body>
</html>"#
    );

    let (tree, pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let page = &tree.pages[0];
    let page_center_x = page.size.width_pt * 0.5;

    let card_rect = page
        .items
        .iter()
        .find_map(|ti| match &ti.item {
            DrawItem::Rect {
                rect,
                fill: Some(fill),
                ..
            } if *fill == PaintColor::rgb(0xf8, 0xfa, 0xfc) => Some(*rect),
            _ => None,
        })
        .expect("expected centered .narrow card rect");
    assert!(
        (card_rect.w - 240.0).abs() < 1.5,
        "expected card width ~= 240pt, got {}",
        card_rect.w
    );
    assert!(
        ((card_rect.x + card_rect.w * 0.5) - page_center_x).abs() < 1.5,
        "expected card centered around {page_center_x}, got {}",
        card_rect.x + card_rect.w * 0.5
    );

    // Ensure child text wraps cleanly inside the card right padding.
    for ti in &page.items {
        if let DrawItem::TextRun {
            x,
            advance_pt,
            text,
            ..
        } = &ti.item
            && text.contains("CENTERED_CARD")
        {
            assert!(
                x + advance_pt <= card_rect.x + card_rect.w - 4.0,
                "card text overflowed right edge ({} > {})",
                x + advance_pt,
                card_rect.x + card_rect.w
            );
        }
    }

    let img_rect = page
        .items
        .iter()
        .find_map(|ti| match &ti.item {
            DrawItem::RasterImage { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("expected centered RasterImage");
    assert!(
        (img_rect.w - 140.0).abs() < 1.5 && (img_rect.h - 70.0).abs() < 1.5,
        "expected 2:1 image sized to 140x70pt, got {}x{}",
        img_rect.w,
        img_rect.h
    );
    assert!(
        ((img_rect.x + img_rect.w * 0.5) - page_center_x).abs() < 1.5,
        "expected image centered around {page_center_x}, got {}",
        img_rect.x + img_rect.w * 0.5
    );

    // Collect table cell border rects (header/body cells).
    let mut tbl_min_x = f32::INFINITY;
    let mut tbl_max_x = f32::NEG_INFINITY;
    for ti in &page.items {
        if let DrawItem::Rect {
            rect,
            stroke: Some(_),
            ..
        } = &ti.item
            && rect.y > img_rect.y + img_rect.h
        {
            tbl_min_x = tbl_min_x.min(rect.x);
            tbl_max_x = tbl_max_x.max(rect.x + rect.w);
        }
    }
    let tbl_w = tbl_max_x - tbl_min_x;
    let tbl_center = (tbl_min_x + tbl_max_x) * 0.5;
    assert!(
        (tbl_w - 260.0).abs() < 2.0,
        "expected table width ~= 260pt, got {tbl_w}"
    );
    assert!(
        (tbl_center - page_center_x).abs() < 2.0,
        "expected table centered around {page_center_x}, got {tbl_center}"
    );

    rasterize_all_pages(&pdf);
}

#[test]
fn break_inside_avoid_pushes_whole_card_and_figure_to_next_page() {
    let fonts = load_test_fonts();
    let png_b64 = BASE64_STANDARD.encode(make_solid_rgb_png(240, 120, [16, 185, 129]));
    let filler: String = (1..=8)
        .map(|i| format!("<p>FILLER_{i}: Occupying top portion of page one.</p>"))
        .collect();
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
@page {{ size: 360pt 280pt; margin: 24pt; }}
body {{ font-size: 9.5pt; margin: 0; }}
p {{ margin: 0 0 8pt 0; }}
.card {{
  break-inside: avoid;
  background-color: #fef3c7;
  border: 1pt solid #d97706;
  border-radius: 6pt;
  padding: 10pt;
  margin: 0 0 12pt 0;
}}
figure {{
  break-inside: avoid;
  margin: 12pt 0 0 0;
}}
</style>
</head>
<body>
  {filler}
  <div class="card">
    <p><strong>KEEP_CARD_HEAD</strong></p>
    <p>KEEP_CARD_BODY_1: First line inside unbreakable card.</p>
    <p>KEEP_CARD_BODY_2: Second line inside unbreakable card.</p>
    <p>KEEP_CARD_BODY_3: Third line inside unbreakable card.</p>
  </div>
  <figure>
    <img src="data:image/png;base64,{png_b64}" alt="keep figure">
    <figcaption>KEEP_FIG_CAPTION</figcaption>
  </figure>
</body>
</html>"#
    );

    let (tree, pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let find_pages = |needle: &str| -> Vec<usize> {
        tree.pages
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.items.iter().any(|ti| {
                    matches!(&ti.item, DrawItem::TextRun { text, .. } if text.contains(needle))
                })
            })
            .map(|(i, _)| i)
            .collect()
    };

    let head_pages = find_pages("KEEP_CARD_HEAD");
    let body3_pages = find_pages("KEEP_CARD_BODY_3");
    assert_eq!(head_pages.len(), 1);
    assert_eq!(body3_pages.len(), 1);
    assert_eq!(
        head_pages[0], body3_pages[0],
        "entire break-inside: avoid card must stay together on one page"
    );
    assert!(
        head_pages[0] >= 1,
        "expected card pushed cleanly onto page 2+, got page {}",
        head_pages[0] + 1
    );

    // Ensure no card background rect was left behind on page 1.
    let card_bg_on_p0 = tree.pages[0].items.iter().any(|ti| {
        matches!(
            &ti.item,
            DrawItem::RoundedRect { fill: Some(fill), .. }
                if *fill == PaintColor::rgb(0xfe, 0xf3, 0xc7)
        )
    });
    assert!(
        !card_bg_on_p0,
        "snapshot-and-retry must discard abandoned card rect on page 1"
    );

    let fig_img_pages: Vec<usize> = tree
        .pages
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            p.items
                .iter()
                .any(|ti| matches!(&ti.item, DrawItem::RasterImage { .. }))
        })
        .map(|(i, _)| i)
        .collect();
    let fig_cap_pages = find_pages("KEEP_FIG_CAPTION");
    assert_eq!(fig_img_pages.len(), 1);
    assert_eq!(fig_cap_pages.len(), 1);
    assert_eq!(
        fig_img_pages[0], fig_cap_pages[0],
        "figure image and figcaption must stay together on the same page"
    );

    rasterize_all_pages(&pdf);
}

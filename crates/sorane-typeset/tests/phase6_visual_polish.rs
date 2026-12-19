// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 6 visual polish integration tests:
//! - Italic & bold-italic font role selection, CSS text-decoration, inline chips, subscript/superscript
//! - Latin & CJK text-align: justify and text-align-last handling
//! - Content-driven table column widths and per-cell styling
//! - True raster image aspect ratio preservation (PNG header parsing)

use std::{collections::BTreeMap, fs, sync::Arc};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_typeset::{
    font::{FontBundle, FontId, FontRole},
    inline::PaintColor,
    layout::DrawItem,
    pdf::PdfOptions,
    render_html_to_pdf,
};

fn load_polish_fonts() -> (FontBundle, FontId, FontId) {
    let mut bundle = FontBundle::new();
    let mut italic_id = None;
    let mut bold_italic_id = None;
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
        let id = bundle.add_font(role, bytes, 0).unwrap();
        if role == FontRole::Italic {
            italic_id = Some(id);
        } else if role == FontRole::BoldItalic {
            bold_italic_id = Some(id);
        }
    }
    (bundle, italic_id.unwrap(), bold_italic_id.unwrap())
}

fn count_non_white_pixels(pixmap: &hayro::vello_cpu::Pixmap) -> usize {
    pixmap
        .data()
        .iter()
        .filter(|px| px.r < 250 || px.g < 250 || px.b < 250)
        .count()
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

/// Build a valid uncompressed RGB PNG image of exact dimensions `(width, height)`.
fn make_solid_rgb_png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((height as usize) * (1 + (width as usize) * 3));
    for y in 0..height {
        raw.push(0); // filter type None
        for x in 0..width {
            if (x / 10 + y / 10) % 2 == 0 {
                raw.extend_from_slice(&rgb);
            } else {
                raw.extend_from_slice(&[240, 244, 248]);
            }
        }
    }
    assert!(raw.len() <= u16::MAX as usize);
    let len = raw.len() as u16;
    let mut zlib = Vec::with_capacity(raw.len() + 11);
    zlib.extend_from_slice(&[0x78, 0x01]); // zlib header (no compression)
    zlib.push(0x01); // BFINAL=1, BTYPE=00 (stored block)
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::new();
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB, no interlace
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &zlib);
    push_png_chunk(&mut png, b"IEND", &[]);
    png
}

#[test]
fn inline_decorations_italic_subscript_and_chips() {
    let (fonts, italic_id, bold_italic_id) = load_polish_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<style>
  @page { size: A5; margin: 15mm; }
  body { font-size: 11pt; }
</style>
</head>
<body>
  <p>Base <em>italic</em> and <strong><em>bolditalic</em></strong> text.</p>
  <p><mark>highlighted</mark> <u>underlined</u> <ins>inserted</ins> <del>deleted</del> <s>struck</s></p>
  <p>Inline <code>inline_code()</code> and <kbd>Ctrl+K</kbd> chips.</p>
  <p>Formula H<sub>2</sub>O and E=mc<sup>2</sup> check.</p>
</body>
</html>"#;

    let (tree, pdf) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let page = &tree.pages[0];

    let text_runs: Vec<_> = page
        .items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun {
                x,
                baseline_y,
                font_id,
                font_size_pt,
                text,
                advance_pt,
                ..
            } => Some((
                *x,
                *baseline_y,
                *font_id,
                *font_size_pt,
                text.as_str(),
                *advance_pt,
            )),
            _ => None,
        })
        .collect();

    let rects: Vec<_> = page
        .items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::Rect { rect, fill, stroke }
            | DrawItem::RoundedRect {
                rect, fill, stroke, ..
            } => Some((rect, fill, stroke)),
            _ => None,
        })
        .collect();

    let lines: Vec<_> = page
        .items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::Line {
                x1,
                y1,
                x2,
                y2,
                width_pt,
                ..
            } => Some((*x1, *y1, *x2, *y2, *width_pt)),
            _ => None,
        })
        .collect();

    let find_run = |needle: &str| {
        text_runs
            .iter()
            .find(|r| r.4.contains(needle))
            .unwrap_or_else(|| panic!("missing text run containing {needle:?}: {text_runs:?}"))
    };

    assert_eq!(
        find_run("italic").2,
        italic_id,
        "<em> should select FontRole::Italic"
    );
    assert_eq!(
        find_run("bolditalic").2,
        bold_italic_id,
        "<strong><em> should select FontRole::BoldItalic"
    );

    // Chip rects behind <mark>, <ins>, <code>, <kbd>.
    for (label, expected_fill) in [
        ("highlighted", Some(PaintColor::rgb(255, 243, 163))),
        ("inserted", Some(PaintColor::rgb(230, 246, 230))),
    ] {
        let r = find_run(label);
        assert!(
            rects.iter().any(|(rect, fill, _)| {
                fill.as_ref() == expected_fill.as_ref()
                    && rect.x <= r.0
                    && rect.x + rect.w >= r.0 + r.5
                    && rect.y <= r.1
                    && rect.y + rect.h >= r.1
            }),
            "expected background chip rect behind {label:?}"
        );
    }
    for label in ["inline_code()", "Ctrl+K"] {
        let r = find_run(label);
        assert!(
            rects.iter().any(|(rect, fill, stroke)| {
                (fill.is_some() || stroke.is_some())
                    && rect.x <= r.0
                    && rect.x + rect.w >= r.0 + r.5
                    && rect.y <= r.1
                    && rect.y + rect.h >= r.1
            }),
            "expected inline chip rect behind {label:?}"
        );
    }

    // Underline lines below <u> and <ins>.
    for label in ["underlined", "inserted"] {
        let r = find_run(label);
        assert!(
            lines.iter().any(|(x1, y1, x2, y2, _)| {
                (y1 - y2).abs() < 0.01 && *y1 > r.1 && *x1 <= r.0 + 0.5 && *x2 >= r.0 + r.5 - 0.5
            }),
            "expected underline below {label:?}"
        );
    }

    // Line-through lines across <del> and <s>.
    for label in ["deleted", "struck"] {
        let r = find_run(label);
        assert!(
            lines.iter().any(|(x1, y1, x2, y2, _)| {
                (y1 - y2).abs() < 0.01 && *y1 < r.1 && *x1 <= r.0 + 0.5 && *x2 >= r.0 + r.5 - 0.5
            }),
            "expected line-through across {label:?}"
        );
    }

    // Subscript shifts baseline downward, superscript shifts baseline upward.
    let base_h = text_runs.iter().find(|r| r.4.ends_with('H')).unwrap();
    let sub_2 = text_runs
        .iter()
        .find(|r| r.4.trim() == "2" && (r.1 - base_h.1).abs() < 6.0)
        .unwrap();
    assert!(
        sub_2.1 > base_h.1 + 0.8,
        "subscript 2 baseline ({}) should be below H baseline ({})",
        sub_2.1,
        base_h.1
    );
    let base_e = text_runs.iter().find(|r| r.4.contains("E=mc")).unwrap();
    let sup_2 = text_runs
        .iter()
        .find(|r| r.4.trim() == "2" && r.0 > base_e.0)
        .unwrap();
    assert!(
        sup_2.1 < base_e.1 - 0.8,
        "superscript 2 baseline ({}) should be above E=mc baseline ({})",
        sup_2.1,
        base_e.1
    );

    let pix = rasterize_page(&pdf, 0, 1.5);
    assert!(count_non_white_pixels(&pix) > 500);
}

#[test]
fn text_align_justify_latin_and_cjk_respects_last_line() {
    let (fonts, _, _) = load_polish_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<style>
  @page { size: A5; margin: 20mm; }
  body { font-size: 10pt; }
  .j-lat { text-align: justify; }
  .j-cjk { text-align: justify; }
  .j-last { text-align: justify; text-align-last: justify; }
</style>
</head>
<body>
  <p class="j-lat">Typography in pure Rust enables deterministic pagination across desktop servers and WebAssembly environments without spawning any browser engine or external layout process. Short end.</p>
  <p class="j-cjk">純粋なRustで実装された組版エンジンはブラウザに依存せず再現性の高いページ分割と日本語禁則処理を両立し電子書籍や技術文書の美しい印刷物生成を実現します。末尾行。</p>
  <p class="j-last">Explicit last line justification ensures every line including the final short line spans cleanly across both margins right here today.</p>
</body>
</html>"#;

    let (tree, pdf) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let page = &tree.pages[0];
    let content_x = page.margin_pt.left;
    let content_w = page.size.width_pt - page.margin_pt.left - page.margin_pt.right;

    // Group TextRuns by baseline_y (rounded to 0.5pt) to inspect line widths.
    let mut rows: BTreeMap<i32, (f32, f32, String)> = BTreeMap::new();
    for ti in &page.items {
        if let DrawItem::TextRun {
            x,
            baseline_y,
            text,
            advance_pt,
            ..
        } = &ti.item
        {
            let key = (*baseline_y * 2.0).round() as i32;
            let entry = rows
                .entry(key)
                .or_insert((*x, *x + *advance_pt, String::new()));
            entry.0 = entry.0.min(*x);
            entry.1 = entry.1.max(*x + *advance_pt);
            entry.2.push_str(text);
        }
    }
    let lines: Vec<_> = rows.into_values().collect();
    assert!(
        lines.len() >= 6,
        "expected multiple wrapped lines: {lines:?}"
    );

    // Split into the 3 paragraphs by locating the ending markers.
    let p1_end = lines
        .iter()
        .position(|l| l.2.contains("Short end."))
        .expect("Latin paragraph end");
    let p2_end = lines
        .iter()
        .position(|l| l.2.contains("末尾行"))
        .expect("CJK paragraph end");
    let p3_end = lines.len() - 1;

    // Non-last lines of Latin paragraph must reach content_w within 2.5pt.
    assert!(p1_end >= 1, "Latin paragraph should wrap");
    for (x0, x1, txt) in &lines[0..p1_end] {
        let w = x1 - x0;
        assert!(
            (x0 - content_x).abs() <= 1.0 && (content_w - w).abs() <= 2.5,
            "Latin justified line {txt:?} width={w} expected ~{content_w}"
        );
    }
    assert!(
        lines[p1_end].1 - lines[p1_end].0 < content_w - 20.0,
        "Latin last line should stay start-aligned: {:?}",
        lines[p1_end]
    );

    // Non-last lines of CJK paragraph must reach content_w within 2.5pt.
    assert!(p2_end > p1_end + 1, "CJK paragraph should wrap");
    for (x0, x1, txt) in &lines[(p1_end + 1)..p2_end] {
        let w = x1 - x0;
        assert!(
            (x0 - content_x).abs() <= 1.0 && (content_w - w).abs() <= 2.5,
            "CJK justified line {txt:?} width={w} expected ~{content_w}"
        );
    }
    assert!(
        lines[p2_end].1 - lines[p2_end].0 < content_w - 20.0,
        "CJK last line should stay start-aligned: {:?}",
        lines[p2_end]
    );

    // text-align-last: justify must stretch the final line of paragraph 3 to content_w.
    assert!(p3_end > p2_end + 1, "last-justify paragraph should wrap");
    let (lx0, lx1, ltxt) = &lines[p3_end];
    let lw = lx1 - lx0;
    assert!(
        (content_w - lw).abs() <= 2.5,
        "text-align-last: justify final line {ltxt:?} width={lw} expected ~{content_w}"
    );

    let pix = rasterize_page(&pdf, 0, 1.5);
    assert!(count_non_white_pixels(&pix) > 500);
}

#[test]
fn table_content_driven_column_widths_and_cell_styles() {
    let (fonts, _, _) = load_polish_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<style>
  @page { size: A5; margin: 15mm; }
  body { font-size: 9.5pt; }
  table { border-collapse: collapse; width: 100%; }
  .accent { background-color: #ffe8cc; text-align: right; }
</style>
</head>
<body>
  <table>
    <thead>
      <tr><th>No.</th><th>Description</th><th>備考</th></tr>
    </thead>
    <tbody>
      <tr>
        <td>1</td>
        <td>Content-driven column width allocation prevents narrow index columns from stealing space from prose cells.</td>
        <td class="accent">OK</td>
      </tr>
    </tbody>
  </table>
</body>
</html>"#;

    let (tree, pdf) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let page = &tree.pages[0];

    let cell_rects: Vec<_> = page
        .items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::Rect {
                rect,
                fill,
                stroke: Some(_),
            } => Some((rect, fill)),
            _ => None,
        })
        .collect();
    assert!(
        cell_rects.len() >= 6,
        "expected 6 table cell rects, got {}",
        cell_rects.len()
    );

    // First row (header) gives column widths ordered by x.
    let min_y = cell_rects.iter().map(|(r, _)| r.y).fold(f32::MAX, f32::min);
    let mut header_cells: Vec<_> = cell_rects
        .iter()
        .filter(|(r, _)| (r.y - min_y).abs() < 0.5)
        .collect();
    header_cells.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
    assert_eq!(header_cells.len(), 3);
    let w0 = header_cells[0].0.w;
    let w1 = header_cells[1].0.w;
    let w2 = header_cells[2].0.w;
    assert!(
        w1 > w0 && w1 > w2,
        "description column ({w1}) should be strictly wider than No. ({w0}) and 備考 ({w2})"
    );

    // Styled body cell has custom background #ffe8cc (255, 232, 204).
    let accent_fill = PaintColor::rgb(255, 232, 204);
    let (accent_rect, _) = cell_rects
        .iter()
        .find(|(_, fill)| fill.as_ref() == Some(&accent_fill))
        .expect("expected custom background-color cell rect");

    // Right-aligned "OK" text run should sit in the right half of the accent cell.
    let ok_run = page
        .items
        .iter()
        .find_map(|ti| match &ti.item {
            DrawItem::TextRun {
                x,
                text,
                advance_pt,
                ..
            } if text.trim() == "OK" => Some((*x, *advance_pt)),
            _ => None,
        })
        .expect("expected OK text run");
    let cell_right = accent_rect.x + accent_rect.w;
    assert!(
        (cell_right - (ok_run.0 + ok_run.1)) <= 8.0,
        "right-aligned OK should be near right edge of cell (x={}, adv={}, cell_right={cell_right})",
        ok_run.0,
        ok_run.1
    );

    let pix = rasterize_page(&pdf, 0, 1.5);
    assert!(count_non_white_pixels(&pix) > 500);
}

#[test]
fn raster_image_preserves_true_png_aspect_ratio() {
    let (fonts, _, _) = load_polish_fonts();
    let png = make_solid_rgb_png(120, 30, [42, 102, 168]);
    let data_uri = format!("data:image/png;base64,{}", STANDARD.encode(&png));
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><style>@page {{ size: A5; margin: 15mm; }}</style></head>
<body>
  <p>Wide banner image:</p>
  <img src="{data_uri}" alt="wide banner">
</body>
</html>"#
    );

    let (tree, pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let img_rect = tree.pages[0]
        .items
        .iter()
        .find_map(|ti| match &ti.item {
            DrawItem::RasterImage { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("expected RasterImage draw item");
    let aspect = img_rect.w / img_rect.h;
    assert!(
        (aspect - 4.0).abs() < 0.05,
        "expected 4:1 aspect ratio for 120x30 PNG, got {aspect} ({}x{})",
        img_rect.w,
        img_rect.h
    );

    let pix = rasterize_page(&pdf, 0, 1.5);
    assert!(count_non_white_pixels(&pix) > 500);
}

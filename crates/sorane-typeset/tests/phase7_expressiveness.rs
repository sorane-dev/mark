// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 7 typesetting expressiveness integration tests:
//! - CSS custom properties (`var()` / case-insensitive `VAR()`), `border-radius`,
//!   styled block padding, and per-side accent borders (`border-left` / `border-inline-start-color`)
//! - Paragraph typography controls (`text-indent`, `line-height`, `letter-spacing`)
//! - Vertical writing (`vertical-rl`) `text-indent`, right-side 傍線 (`<u>`),
//!   `line-through` (`<del>`), `<mark>` highlight, and right-edge `blockquote` accent bar
//! - Taffy flex cards and `<pre>` blocks honoring `border-radius`

use std::{fs, sync::Arc};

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

fn load_expressiveness_fonts() -> FontBundle {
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
fn css_custom_properties_rounded_box_padding_and_accent_border() {
    let fonts = load_expressiveness_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
:root {
  --brand: #1d4ed8;
  --surface: #eff6ff;
  --radius: 6pt;
  --pad: 12pt;
}
@page { size: A4; margin: 40pt; }
body { font-size: 10pt; margin: 0; }
.card {
  background-color: var(--surface);
  border-radius: var(--radius);
  padding: var(--pad);
  border-left: 4pt solid VAR(--brand);
}
</style>
</head>
<body>
  <div class="card">
    <p>Styled card body inside rounded container.</p>
  </div>
</body>
</html>"#;

    let (tree, pdf) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    assert!(!tree.pages.is_empty());
    let items = &tree.pages[0].items;

    let rounded_card = items.iter().find_map(|ti| match &ti.item {
        DrawItem::RoundedRect {
            rect,
            radius_pt,
            fill,
            ..
        } if *fill == Some(PaintColor::rgb(0xef, 0xf6, 0xff)) => Some((*rect, *radius_pt)),
        _ => None,
    });
    let (card_rect, radius) = rounded_card.expect("expected RoundedRect filled with #eff6ff");
    assert!(
        (radius - 6.0).abs() < 0.2,
        "expected radius_pt ~= 6.0, got {radius}"
    );

    let accent_bar = items.iter().any(|ti| match &ti.item {
        DrawItem::Line {
            x1,
            y1,
            x2,
            y2,
            color,
            width_pt,
        } => {
            *color == PaintColor::rgb(0x1d, 0x4e, 0xd8)
                && (x1 - x2).abs() < 0.1
                && (y2 - y1) > 10.0
                && (*width_pt - 4.0).abs() < 0.5
        }
        DrawItem::Rect { rect, fill, .. } => {
            *fill == Some(PaintColor::rgb(0x1d, 0x4e, 0xd8)) && rect.w <= 6.0 && rect.h > 10.0
        }
        _ => false,
    });
    assert!(
        accent_bar,
        "expected left accent bar using #1d4ed8 (from VAR(--brand))"
    );

    let body_run_x = items
        .iter()
        .find_map(|ti| match &ti.item {
            DrawItem::TextRun { x, text, .. } if text.contains("Styled card body") => Some(*x),
            _ => None,
        })
        .expect("expected inner card text run");
    assert!(
        body_run_x - card_rect.x >= 10.0,
        "expected inner text indented by >= 10pt from card left edge ({} vs {})",
        body_run_x,
        card_rect.x
    );

    let pm = rasterize_page(&pdf, 0, 1.0);
    assert!(count_non_white_pixels(&pm) > 500);
}

#[test]
fn typography_text_indent_line_height_and_letter_spacing() {
    let fonts = load_expressiveness_fonts();
    let sample = "Typography spacing verification text designed to wrap cleanly across more than a single line inside the narrow column width.";
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
@page {{ size: 320pt 480pt; margin: 30pt; }}
body {{ font-size: 10pt; margin: 0; }}
.indented {{
  text-indent: 2em;
  line-height: 2.0;
  text-align: justify;
}}
.plain {{
  line-height: 1.2;
}}
.tracked {{
  letter-spacing: 2pt;
}}
</style>
</head>
<body>
  <p class="indented">INDENTED_START {sample}</p>
  <p class="plain">PLAIN_START {sample}</p>
  <p class="tracked">TRACKING_SAMPLE</p>
  <p class="plain">TRACKING_SAMPLE</p>
</body>
</html>"#
    );

    let (tree, pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let items = &tree.pages[0].items;
    let runs: Vec<(f32, f32, f32, &str)> = items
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

    let (ind_x0, ind_y0, _, _) = runs
        .iter()
        .copied()
        .find(|r| r.3.contains("INDENTED_START"))
        .expect("expected INDENTED_START run");
    let ind_line1 = runs
        .iter()
        .copied()
        .find(|r| r.1 > ind_y0 + 5.0 && r.1 < ind_y0 + 40.0)
        .expect("expected wrapped second line of indented paragraph");
    assert!(
        (ind_x0 - ind_line1.0 - 20.0).abs() < 2.0,
        "expected line 0 indented by ~2em (20pt) relative to line 1 (x0={ind_x0}, x1={})",
        ind_line1.0
    );

    let ind_pitch = ind_line1.1 - ind_y0;
    let (_, plain_y0, _, _) = runs
        .iter()
        .copied()
        .find(|r| r.3.contains("PLAIN_START"))
        .expect("expected PLAIN_START run");
    let plain_line1 = runs
        .iter()
        .copied()
        .find(|r| r.1 > plain_y0 + 5.0 && r.1 < plain_y0 + 30.0)
        .expect("expected wrapped second line of plain paragraph");
    let plain_pitch = plain_line1.1 - plain_y0;
    assert!(
        (ind_pitch - 20.0).abs() < 1.5,
        "expected indented line pitch ~= 2.0 * 10pt = 20pt, got {ind_pitch}"
    );
    assert!(
        ind_pitch > plain_pitch + 5.0,
        "expected line-height 2.0 ({ind_pitch}) strictly greater than 1.2 ({plain_pitch})"
    );

    let tracked_runs: Vec<(f32, f32)> = runs
        .iter()
        .filter(|r| r.3.contains("TRACKING_SAMPLE"))
        .map(|r| (r.1, r.2))
        .collect();
    assert_eq!(
        tracked_runs.len(),
        2,
        "expected both tracked and plain TRACKING_SAMPLE runs, got {tracked_runs:?}"
    );
    assert!(
        tracked_runs[0].1 > tracked_runs[1].1 + 15.0,
        "expected letter-spacing: 2pt advance ({}) strictly wider than plain ({})",
        tracked_runs[0].1,
        tracked_runs[1].1
    );

    let pm = rasterize_page(&pdf, 0, 1.0);
    assert!(count_non_white_pixels(&pm) > 500);
}

#[test]
fn vertical_rl_text_indent_bousen_mark_and_blockquote() {
    let fonts = load_expressiveness_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="ja">
<head>
<style>
@page { size: 420pt 320pt; margin: 30pt; }
html, body {
  writing-mode: vertical-rl;
  font-size: 12pt;
  margin: 0;
}
p {
  text-indent: 1em;
  line-height: 2.0;
}
</style>
</head>
<body>
  <p>縦書きの段落で<u>傍線</u>と<del>取消</del>と<mark>強調</mark>を含み、十分な長さを確保して二行目へ折り返すための文章です。さらに文章を続けて必ず複数行にします。</p>
  <blockquote><p>引用文です。</p></blockquote>
</body>
</html>"#;

    let (tree, pdf) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let items = &tree.pages[0].items;

    let text_runs: Vec<(f32, f32, &str)> = items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun {
                x,
                baseline_y,
                text,
                ..
            } => Some((*x, *baseline_y, text.as_str())),
            _ => None,
        })
        .collect();

    // Collect distinct columns (rounded X) for body paragraph (leftmost columns are blockquote).
    let mut cols: Vec<f32> = Vec::new();
    for &(x, _, t) in &text_runs {
        if (t.contains("縦書") || t.contains("文章") || t.contains("折返") || t.contains("続"))
            && !cols.iter().any(|&c| (c - x).abs() < 4.0)
        {
            cols.push(x);
        }
    }
    cols.sort_by(|a, b| b.partial_cmp(a).unwrap()); // rightmost (line 0) first
    assert!(
        cols.len() >= 2,
        "expected >= 2 vertical columns in body paragraph, got {cols:?} from {text_runs:?}"
    );
    let col0_min_y = text_runs
        .iter()
        .filter(|r| (r.0 - cols[0]).abs() < 4.0)
        .map(|r| r.1)
        .fold(f32::INFINITY, f32::min);
    let col1_min_y = text_runs
        .iter()
        .filter(|r| (r.0 - cols[1]).abs() < 4.0)
        .map(|r| r.1)
        .fold(f32::INFINITY, f32::min);
    assert!(
        col0_min_y - col1_min_y > 8.0,
        "expected vertical line 0 indented downward (~1em) vs line 1 (y0={col0_min_y}, y1={col1_min_y})"
    );

    // Find vertical 傍線 (right of run center) and <del> strike-through (at run center).
    let u_x = text_runs
        .iter()
        .find(|r| r.2.contains("傍線"))
        .map(|r| r.0)
        .expect("expected 傍線 run");
    let has_bousen = items.iter().any(|ti| match &ti.item {
        DrawItem::Line { x1, y1, x2, y2, .. } => {
            (x1 - x2).abs() < 0.1 && (y2 - y1) > 8.0 && *x1 > u_x + 4.0
        }
        _ => false,
    });
    assert!(
        has_bousen,
        "expected right-side vertical 傍線 DrawItem::Line right of x={u_x}"
    );

    let del_x = text_runs
        .iter()
        .find(|r| r.2.contains("取消"))
        .map(|r| r.0)
        .expect("expected 取消 run");
    let has_del_line = items.iter().any(|ti| match &ti.item {
        DrawItem::Line { x1, y1, x2, y2, .. } => {
            (x1 - x2).abs() < 0.1 && (y2 - y1) > 8.0 && (*x1 - del_x).abs() < 1.5
        }
        _ => false,
    });
    assert!(
        has_del_line,
        "expected centered vertical <del> DrawItem::Line near x={del_x}"
    );

    // Vertical <mark> highlight background.
    let has_mark_bg = items.iter().any(|ti| match &ti.item {
        DrawItem::Rect { rect, fill, .. } => {
            *fill == Some(PaintColor::rgb(255, 243, 163)) && rect.h > 10.0 && rect.w > 8.0
        }
        _ => false,
    });
    assert!(
        has_mark_bg,
        "expected vertical <mark> highlight DrawItem::Rect"
    );

    // Vertical blockquote background rect + right-edge vertical accent bar.
    let quote_bg = items.iter().find_map(|ti| match &ti.item {
        DrawItem::Rect { rect, fill, .. } if *fill == Some(PaintColor::rgb(250, 250, 252)) => {
            Some(*rect)
        }
        _ => None,
    });
    let quote_rect = quote_bg.expect("expected vertical blockquote background rect");
    let quote_bar = items.iter().any(|ti| match &ti.item {
        DrawItem::Line {
            x1,
            y1,
            x2,
            y2,
            width_pt,
            ..
        } => {
            (x1 - x2).abs() < 0.1
                && (y2 - y1) > 20.0
                && (*x1 - (quote_rect.x + quote_rect.w)).abs() < 4.0
                && *width_pt >= 2.0
        }
        _ => false,
    });
    assert!(
        quote_bar,
        "expected vertical blockquote right-edge accent bar near x={}",
        quote_rect.x + quote_rect.w
    );

    let pm = rasterize_page(&pdf, 0, 1.0);
    assert!(count_non_white_pixels(&pm) > 500);
}

#[test]
fn taffy_cards_and_pre_honor_border_radius() {
    let fonts = load_expressiveness_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
@page { size: A4; margin: 36pt; }
body { font-size: 10pt; margin: 0; }
.row {
  display: flex;
  gap: 12pt;
  margin-bottom: 12pt;
}
.card {
  flex: 1;
  background-color: #f8fafc;
  border: 1pt solid #cbd5e1;
  border-radius: 8pt;
  padding: 10pt;
}
pre {
  border-radius: 5pt;
  padding: 8pt;
}
</style>
</head>
<body>
  <div class="row">
    <div class="card"><p>Left flex card</p></div>
    <div class="card"><p>Right flex card</p></div>
  </div>
  <pre style="border-radius: 5pt">fn main() { println!("hello"); }</pre>
</body>
</html>"#;

    let (tree, pdf) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let items = &tree.pages[0].items;

    let card_r8_count = items
        .iter()
        .filter(|ti| matches!(&ti.item, DrawItem::RoundedRect { radius_pt, .. } if (*radius_pt - 8.0).abs() < 0.2))
        .count();
    assert!(
        card_r8_count >= 2,
        "expected >= 2 flex card RoundedRect items with radius 8pt, got {card_r8_count}"
    );

    let pre_r5 = items.iter().any(|ti| {
        matches!(&ti.item, DrawItem::RoundedRect { radius_pt, .. } if (*radius_pt - 5.0).abs() < 0.2)
    });
    assert!(pre_r5, "expected <pre> RoundedRect item with radius 5pt");

    let pm = rasterize_page(&pdf, 0, 1.0);
    assert!(count_non_white_pixels(&pm) > 500);
}

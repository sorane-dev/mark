// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 8 integration tests:
//! - Named font families (`add_named_font`), mixed-script fallback, and weight/italic matching
//! - Inline `@font-face` rules (`data:font/ttf;base64,...` and `local(...)` aliases)
//! - Syntax-highlighted `<pre><code>` blocks from `sorane-mark` (`.hl-*` tokens & diff highlights)
//! - Vertical (`vertical-rl`) named font families and highlighted horizontal `<pre>` islands

use std::{fs, sync::Arc};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_mark::{FootnoteMode, HeadingIds, RenderOptions, StandaloneOptions, render_standalone};
use sorane_typeset::{
    font::{FontBundle, FontId, FontRole},
    inline::PaintColor,
    layout::{DrawItem, SemanticTag},
    pdf::PdfOptions,
    render_html_to_pdf,
};

const DEJAVU_SANS: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf";
const DEJAVU_SANS_BOLD: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf";
const DEJAVU_SERIF: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf";
const DEJAVU_SERIF_BOLD: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf";
const DEJAVU_MONO: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf";
const DEJAVU_MONO_BOLD: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf";
const DEJAVU_MONO_OBLIQUE: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Oblique.ttf";
const IPA_GOTHIC: &str = "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf";
const NOTO_SERIF_CJK: &str = "/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc";

fn read_font(path: &str) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|e| panic!("failed reading font {path}: {e}"))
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
fn named_font_families_and_mixed_script_fallback() {
    let mut fonts = FontBundle::new();
    let book_serif = fonts
        .add_named_font("BookSerif", 400, false, read_font(DEJAVU_SERIF), 0)
        .unwrap();
    let book_serif_bold = fonts
        .add_named_font("BookSerif", 700, false, read_font(DEJAVU_SERIF_BOLD), 0)
        .unwrap();
    let heading_sans = fonts
        .add_named_font("HeadingSans", 700, false, read_font(DEJAVU_SANS_BOLD), 0)
        .unwrap();
    let ja_mincho = fonts
        .add_named_font("JaMincho", 400, false, read_font(NOTO_SERIF_CJK), 0)
        .unwrap();
    let ja_gothic = fonts
        .add_named_font("JaGothic", 400, false, read_font(IPA_GOTHIC), 0)
        .unwrap();

    let html = r#"<!DOCTYPE html>
<html lang="ja">
<head>
<style>
@page { size: A4; margin: 36pt; }
h1 { font-family: "HeadingSans", "JaGothic", sans-serif; font-size: 18pt; }
p { font-family: "BookSerif", "JaMincho", serif; font-size: 11pt; }
</style>
</head>
<body>
  <h1>Chapter 見出し</h1>
  <p>Body <strong>Strong</strong> 本文組版</p>
</body>
</html>"#;

    let (tree, pdf) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let items = &tree.pages[0].items;

    let find_run_font = |needle: &str| -> FontId {
        items
            .iter()
            .find_map(|ti| match &ti.item {
                DrawItem::TextRun { font_id, text, .. } if text.contains(needle) => Some(*font_id),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected TextRun containing {needle:?}"))
    };

    assert_eq!(find_run_font("Chapter"), heading_sans);
    assert_eq!(find_run_font("見出し"), ja_gothic);
    assert_eq!(find_run_font("Body"), book_serif);
    assert_eq!(find_run_font("Strong"), book_serif_bold);
    assert_eq!(find_run_font("本文組版"), ja_mincho);

    let pm = rasterize_page(&pdf, 0, 1.0);
    assert!(count_non_white_pixels(&pm) > 500);
}

#[test]
fn inline_data_uri_and_local_font_face_rules() {
    let mut fonts = FontBundle::new();
    let _base_sans = fonts
        .add_font(FontRole::Regular, read_font(DEJAVU_SANS), 0)
        .unwrap();
    let _base_mono = fonts
        .add_font(FontRole::Mono, read_font(DEJAVU_MONO), 0)
        .unwrap();

    let serif_b64 = BASE64_STANDARD.encode(read_font(DEJAVU_SERIF));
    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<style>
@font-face {{
  font-family: "EmbeddedSerif";
  font-weight: 400;
  font-style: normal;
  src: url("data:font/ttf;base64,{serif_b64}") format("truetype");
}}
@font-face {{
  font-family: "AliasMono";
  font-weight: 400;
  font-style: normal;
  src: local("DejaVu Sans Mono");
}}
@page {{ size: A4; margin: 36pt; }}
.emb {{ font-family: "EmbeddedSerif", sans-serif; }}
.ali {{ font-family: "AliasMono", sans-serif; }}
.def {{ font-size: 11pt; }}
</style>
</head>
<body>
  <p class="def">DEFAULT_SANS</p>
  <p class="emb">EMBEDDED_SERIF</p>
  <p class="ali">ALIASED_MONO</p>
</body>
</html>"#
    );

    let (tree, pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let items = &tree.pages[0].items;
    let find_run_font = |needle: &str| -> FontId {
        items
            .iter()
            .find_map(|ti| match &ti.item {
                DrawItem::TextRun { font_id, text, .. } if text.contains(needle) => Some(*font_id),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected TextRun containing {needle:?}"))
    };

    assert_eq!(find_run_font("DEFAULT_SANS"), FontId(0));
    assert_eq!(
        find_run_font("EMBEDDED_SERIF"),
        FontId(2),
        "data URI @font-face should append EmbeddedSerif as FontId(2)"
    );
    assert_eq!(
        find_run_font("ALIASED_MONO"),
        FontId(3),
        "local(...) @font-face alias should append AliasMono as FontId(3)"
    );

    let pm = rasterize_page(&pdf, 0, 1.0);
    assert!(count_non_white_pixels(&pm) > 500);
}

#[test]
fn syntax_highlighted_pre_code_preserves_colors_styles_and_diff_bg() {
    let mut fonts = FontBundle::new();
    fonts
        .add_font(FontRole::Regular, read_font(DEJAVU_SANS), 0)
        .unwrap();
    fonts
        .add_font(FontRole::Bold, read_font(DEJAVU_SANS_BOLD), 0)
        .unwrap();
    fonts
        .add_font(FontRole::Mono, read_font(DEJAVU_MONO), 0)
        .unwrap();
    fonts
        .add_font(FontRole::Italic, read_font(DEJAVU_MONO_OBLIQUE), 0)
        .unwrap();
    let mono_bold_id = fonts
        .add_named_font(
            "DejaVu Sans Mono",
            700,
            false,
            read_font(DEJAVU_MONO_BOLD),
            0,
        )
        .unwrap();
    let _ = mono_bold_id;

    let markdown = r#"# Highlight Check

```rust
// sample comment
fn greet(count: i32) -> &'static str {
    let msg = "hello";
    msg
}
```

```diff
-let old = 1;
+let new = 2;
```
"#;
    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::Endnotes,
        highlight_code: true,
        ..RenderOptions::default()
    };
    let standalone_opts = StandaloneOptions {
        print_styles: true,
        page_size: Some("A4".to_owned()),
        page_margin: Some("18mm".to_owned()),
        ..StandaloneOptions::default()
    };
    let html = render_standalone(markdown, &render_opts, None, &standalone_opts).unwrap();
    let (tree, pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let items = &tree.pages[0].items;

    let code_runs: Vec<(f32, f32, &PaintColor, &str)> = items
        .iter()
        .filter_map(|ti| match (&ti.tag, &ti.item) {
            (
                SemanticTag::Code,
                DrawItem::TextRun {
                    x,
                    baseline_y,
                    color,
                    text,
                    ..
                },
            ) => Some((*x, *baseline_y, color, text.as_str())),
            _ => None,
        })
        .collect();

    let find_code_color = |needle: &str| -> PaintColor {
        code_runs
            .iter()
            .find(|r| r.3.contains(needle))
            .map(|r| r.2.clone())
            .unwrap_or_else(|| panic!("expected code run containing {needle:?} in {code_runs:?}"))
    };

    assert_eq!(find_code_color("fn"), PaintColor::rgb(0x93, 0x33, 0xea));
    assert_eq!(
        find_code_color("\"hello\""),
        PaintColor::rgb(0x15, 0x80, 0x3d)
    );
    assert_eq!(
        find_code_color("// sample comment"),
        PaintColor::rgb(0x64, 0x74, 0x8b)
    );
    assert_eq!(find_code_color("greet"), PaintColor::rgb(0x1d, 0x4e, 0xd8));

    // Verify multi-line layout and preserved indentation on `let msg = "hello";`.
    let fn_pos = code_runs
        .iter()
        .find(|r| r.3.trim() == "fn")
        .expect("expected fn run");
    let let_pos = code_runs
        .iter()
        .find(|r| r.3.trim() == "let")
        .expect("expected indented let run");
    assert!(
        let_pos.1 > fn_pos.1 + 10.0,
        "expected code lines stacked vertically (fn_y={}, let_y={})",
        fn_pos.1,
        let_pos.1
    );
    assert!(
        let_pos.0 > fn_pos.0 + 10.0,
        "expected 4-space indentation preserved (fn_x={}, let_x={})",
        fn_pos.0,
        let_pos.0
    );

    // Ensure no transparent (alpha == 0) background rects leaked from `pre.sorane-code code`.
    let has_alpha_zero_rect = items.iter().any(|ti| match &ti.item {
        DrawItem::Rect {
            fill: Some(fill), ..
        }
        | DrawItem::RoundedRect {
            fill: Some(fill), ..
        } => fill.alpha() == 0,
        _ => false,
    });
    assert!(
        !has_alpha_zero_rect,
        "transparent background-color must not emit alpha-0 Rect"
    );

    // Ensure diff `.hl-add` / `.hl-del` emitted semi-transparent highlight rects.
    let has_add_bg = items.iter().any(|ti| match &ti.item {
        DrawItem::Rect {
            fill: Some(PaintColor::Rgba(c)),
            ..
        } => c.r == 22 && c.g == 163 && c.b == 74 && c.a > 0 && c.a < 200,
        _ => false,
    });
    let has_del_bg = items.iter().any(|ti| match &ti.item {
        DrawItem::Rect {
            fill: Some(PaintColor::Rgba(c)),
            ..
        } => c.r == 220 && c.g == 38 && c.b == 38 && c.a > 0 && c.a < 200,
        _ => false,
    });
    assert!(has_add_bg, "expected semi-transparent green diff add bg");
    assert!(has_del_bg, "expected semi-transparent red diff del bg");

    let pm = rasterize_page(&pdf, 0, 1.0);
    assert!(count_non_white_pixels(&pm) > 500);
}

#[test]
fn vertical_rl_named_font_family_and_highlighted_pre_island() {
    let mut fonts = FontBundle::new();
    let ja_gothic = fonts
        .add_named_font("JaGothic", 400, false, read_font(IPA_GOTHIC), 0)
        .unwrap();
    let ja_mincho = fonts
        .add_named_font("JaMincho", 400, false, read_font(NOTO_SERIF_CJK), 0)
        .unwrap();
    fonts
        .add_font(FontRole::Mono, read_font(DEJAVU_MONO), 0)
        .unwrap();

    let html = r#"<!DOCTYPE html>
<html lang="ja">
<head>
<style>
@page { size: 420pt 320pt; margin: 28pt; }
html, body {
  writing-mode: vertical-rl;
  font-size: 11pt;
  margin: 0;
}
h1 { font-family: "JaGothic", sans-serif; }
p { font-family: "JaMincho", serif; }
pre {
  writing-mode: horizontal-tb;
  border-radius: 5pt;
}
.hl-kw { color: #9333ea; font-weight: 600; }
.hl-num { color: #b45309; }
</style>
</head>
<body>
  <h1>縦書見出</h1>
  <p>本文の明朝組版。</p>
  <pre><code><span class="hl-kw">let</span> x = <span class="hl-num">42</span>;</code></pre>
</body>
</html>"#;

    let (tree, pdf) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let items = &tree.pages[0].items;

    let find_font = |needle: &str| -> FontId {
        items
            .iter()
            .find_map(|ti| match &ti.item {
                DrawItem::TextRun { font_id, text, .. } if text.contains(needle) => Some(*font_id),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected TextRun containing {needle:?}"))
    };

    assert_eq!(find_font("縦書見出"), ja_gothic);
    assert_eq!(find_font("本文の明朝"), ja_mincho);

    let has_kw = items.iter().any(|ti| {
        matches!(
            (&ti.tag, &ti.item),
            (
                SemanticTag::Code,
                DrawItem::TextRun { color, text, .. }
            ) if text.contains("let") && *color == PaintColor::rgb(0x93, 0x33, 0xea)
        )
    });
    let has_num = items.iter().any(|ti| {
        matches!(
            (&ti.tag, &ti.item),
            (
                SemanticTag::Code,
                DrawItem::TextRun { color, text, .. }
            ) if text.contains("42") && *color == PaintColor::rgb(0xb4, 0x53, 0x09)
        )
    });
    assert!(
        has_kw,
        "expected highlighted keyword inside vertical <pre> island"
    );
    assert!(
        has_num,
        "expected highlighted number inside vertical <pre> island"
    );

    let has_rounded_pre = items.iter().any(|ti| {
        matches!(&ti.item, DrawItem::RoundedRect { radius_pt, .. } if (*radius_pt - 5.0).abs() < 0.2)
    });
    assert!(
        has_rounded_pre,
        "expected rounded <pre> island in vertical-rl"
    );

    let pm = rasterize_page(&pdf, 0, 1.0);
    assert!(count_non_white_pixels(&pm) > 500);
}

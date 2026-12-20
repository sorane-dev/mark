// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 10 integration tests: Pure Rust MathML 2D typesetting engine.
//!
//! Covers:
//! - Display fractions, radicals (`<msqrt>`, `<mroot>`), scripts (`<msup>`, `<msubsup>`), and
//!   `<munderover>` limit placement (`display` stacked vs `inline` side-by-side `movablelimits`).
//! - `<mtable>` matrix column/row alignment, stretchy delimiters (`()` / `[]` vector paths),
//!   binomial `<mfrac linethickness="0">`, overbar accents, and `<menclose notation="box">`.
//! - End-to-end `sorane-mark` Markdown math (inline, `$$...$$`, `:::{math}`, `\mathbf`/`\mathbb`,
//!   table cell math, and footnote math) with byte-identical determinism and PDF rasterization.
//! - `vertical-rl` horizontal display math islands and oversized equation downscaling.

use std::{fs, sync::Arc};

use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_mark::{FootnoteMode, HeadingIds, RenderOptions, StandaloneOptions, render_standalone};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    layout::{DrawItem, PathCommand, SemanticTag, TaggedDrawItem},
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

fn path_bounds(commands: &[PathCommand]) -> (f32, f32, f32, f32) {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut visit = |x: f32, y: f32| {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    };
    for cmd in commands {
        match *cmd {
            PathCommand::MoveTo { x, y } | PathCommand::LineTo { x, y } => visit(x, y),
            PathCommand::CubicTo {
                cx1,
                cy1,
                cx2,
                cy2,
                x,
                y,
            } => {
                visit(cx1, cy1);
                visit(cx2, cy2);
                visit(x, y);
            }
            PathCommand::Close => {}
        }
    }
    (min_x, max_x, min_y, max_y)
}

fn find_text_runs<'a>(items: &'a [TaggedDrawItem], needle: &str) -> Vec<(f32, f32, f32, &'a str)> {
    items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun {
                x,
                baseline_y,
                advance_pt,
                text,
                ..
            } if text.trim() == needle => Some((*x, *baseline_y, *advance_pt, text.as_str())),
            _ => None,
        })
        .collect()
}

#[test]
fn display_fractions_radicals_scripts_and_limits_2d_geometry() {
    let fonts = load_test_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="en"><head><style>
@page { size: A4; margin: 18mm; }
body { font-size: 11pt; }
</style></head><body>
<math display="block">
  <mi>Q</mi><mo>=</mo>
  <mfrac>
    <mrow><mi>N</mi><mo>+</mo><msqrt><mi>D</mi></msqrt></mrow>
    <mrow><mi>W</mi></mrow>
  </mfrac>
</math>
<math display="block">
  <mroot><mi>R</mi><mn>3</mn></mroot>
</math>
<math display="block">
  <msubsup><mi>Z</mi><mi>i</mi><mn>2</mn></msubsup>
</math>
<math display="block">
  <munderover><mo>∑</mo><mi>k</mi><mi>M</mi></munderover><mi>a</mi>
</math>
<p>Inline sum <math><munderover><mo>∑</mo><mi>p</mi><mi>q</mi></munderover><mi>u</mi></math> text.</p>
</body></html>"#;

    let (tree, pdf_bytes) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default())
        .expect("MathML 2D layout should succeed");
    rasterize_all_pages(&pdf_bytes);
    let items = &tree.pages[0].items;

    // 1. Fraction: numerator N above horizontal fraction line above denominator W.
    let n_pos = find_text_runs(items, "N")[0];
    let w_pos = find_text_runs(items, "W")[0];
    let frac_line_y = items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::Line { x1, y1, x2, y2, .. }
                if (y1 - y2).abs() < 0.05
                    && (*x2 - *x1) > 10.0
                    && *y1 > n_pos.1
                    && *y1 < w_pos.1 =>
            {
                Some(*y1)
            }
            _ => None,
        })
        .next()
        .expect("expected horizontal fraction bar between N and W");
    assert!(
        n_pos.1 < frac_line_y && frac_line_y < w_pos.1,
        "expected N ({}) < bar ({frac_line_y}) < W ({})",
        n_pos.1,
        w_pos.1
    );

    // 2. Radicals: at least 2 DrawItem::Path primitives (sqrt + mroot).
    let path_count = items
        .iter()
        .filter(|ti| matches!(ti.item, DrawItem::Path { .. }))
        .count();
    assert!(
        path_count >= 2,
        "expected radical vector paths for msqrt & mroot, got {path_count}"
    );

    // 3. mroot: index '3' lies left of radicand 'R' and strictly above R's baseline.
    let r_pos = find_text_runs(items, "R")[0];
    let idx3_pos = find_text_runs(items, "3")[0];
    assert!(
        idx3_pos.0 < r_pos.0 && idx3_pos.1 < r_pos.1,
        "expected root index '3' ({idx3_pos:?}) left of & above 'R' ({r_pos:?})"
    );

    // 4. msubsup: superscript '2' above base 'Z' above subscript 'i'.
    let z_pos = find_text_runs(items, "Z")[0];
    let sup2_pos = find_text_runs(items, "2")[0];
    let subi_pos = find_text_runs(items, "i")[0];
    assert!(
        sup2_pos.1 < z_pos.1 && z_pos.1 < subi_pos.1,
        "expected sup ({}) < Z ({}) < sub ({})",
        sup2_pos.1,
        z_pos.1,
        subi_pos.1
    );

    // 5. Display vs inline ∑ limits (`movablelimits`).
    let sums = find_text_runs(items, "∑");
    assert_eq!(sums.len(), 2, "expected 2 summation symbols, got {sums:?}");
    let disp_sum = sums[0];
    let inl_sum = sums[1];
    let disp_sum_mid_x = disp_sum.0 + disp_sum.2 * 0.5;

    let m_pos = find_text_runs(items, "M")[0];
    let k_pos = find_text_runs(items, "k")[0];
    assert!(
        m_pos.1 < disp_sum.1 && k_pos.1 > disp_sum.1,
        "display limits M ({}) and k ({}) must sit above & below ∑ ({})",
        m_pos.1,
        k_pos.1,
        disp_sum.1
    );
    assert!(
        ((m_pos.0 + m_pos.2 * 0.5) - disp_sum_mid_x).abs() < 6.0
            && ((k_pos.0 + k_pos.2 * 0.5) - disp_sum_mid_x).abs() < 6.0,
        "display limits should be horizontally centered on ∑"
    );

    let q_pos = find_text_runs(items, "q")[0];
    let p_pos = find_text_runs(items, "p")[0];
    assert!(
        q_pos.0 >= inl_sum.0 + inl_sum.2 - 1.0 && p_pos.0 >= inl_sum.0 + inl_sum.2 - 1.0,
        "inline limits q ({q_pos:?}) and p ({p_pos:?}) should be placed to the right of ∑ ({inl_sum:?})"
    );
}

#[test]
fn matrix_mtable_grid_alignment_and_stretchy_delimiters() {
    let fonts = load_test_fonts();
    let html = r#"<!DOCTYPE html>
<html lang="en"><head><style>
@page { size: A4; margin: 18mm; }
body { font-size: 11pt; }
</style></head><body>
<math display="block">
  <mrow>
    <mo>(</mo>
    <mtable>
      <mtr><mtd><mi>a</mi></mtd><mtd><mi>b</mi></mtd></mtr>
      <mtr><mtd><mi>c</mi></mtd><mtd><mi>d</mi></mtd></mtr>
    </mtable>
    <mo>)</mo>
  </mrow>
</math>
<math display="block">
  <mrow>
    <mo>[</mo>
    <mtable>
      <mtr><mtd><mn>1</mn></mtd><mtd><mn>2</mn></mtd><mtd><mn>3</mn></mtd></mtr>
      <mtr><mtd><mn>4</mn></mtd><mtd><mn>5</mn></mtd><mtd><mn>6</mn></mtd></mtr>
      <mtr><mtd><mn>7</mn></mtd><mtd><mn>8</mn></mtd><mtd><mn>9</mn></mtd></mtr>
    </mtable>
    <mo>]</mo>
  </mrow>
</math>
<math display="block">
  <mrow>
    <mo>(</mo>
    <mfrac linethickness="0"><mi>n</mi><mi>k</mi></mfrac>
    <mo>)</mo>
  </mrow>
</math>
<math display="block">
  <mover><mi>X</mi><mo>‾</mo></mover>
  <mspace width="1em"/>
  <menclose notation="box"><mi>Y</mi></menclose>
</math>
</body></html>"#;

    let (tree, pdf_bytes) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default())
        .expect("matrix/delimiter layout should succeed");
    rasterize_all_pages(&pdf_bytes);
    let items = &tree.pages[0].items;

    // 2x2 matrix grid alignment.
    let a = find_text_runs(items, "a")[0];
    let b = find_text_runs(items, "b")[0];
    let c = find_text_runs(items, "c")[0];
    let d = find_text_runs(items, "d")[0];
    assert!(
        ((a.0 + a.2 * 0.5) - (c.0 + c.2 * 0.5)).abs() < 1.5
            && ((b.0 + b.2 * 0.5) - (d.0 + d.2 * 0.5)).abs() < 1.5,
        "2x2 matrix columns should align vertically: a={a:?} b={b:?} c={c:?} d={d:?}"
    );
    assert!(
        (a.1 - b.1).abs() < 0.5 && (c.1 - d.1).abs() < 0.5 && a.1 < c.1,
        "2x2 matrix rows should align horizontally with row 1 above row 2"
    );

    // 3x3 matrix vertical ordering.
    let r1 = find_text_runs(items, "1")[0];
    let r4 = find_text_runs(items, "4")[0];
    let r7 = find_text_runs(items, "7")[0];
    assert!(r1.1 < r4.1 && r4.1 < r7.1, "3x3 matrix rows must descend");

    // Stretchy delimiters must be drawn as tall vector paths (> 20pt).
    let tall_paths: Vec<f32> = items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::Path { commands, .. } => {
                let (_, _, y0, y1) = path_bounds(commands);
                let h = y1 - y0;
                (h > 20.0).then_some(h)
            }
            _ => None,
        })
        .collect();
    assert!(
        tall_paths.len() >= 4,
        "expected >= 4 tall stretchy delimiter paths for () and [] matrices, got {tall_paths:?}"
    );

    // Binomial `linethickness="0"` must NOT draw a horizontal bar between n and k.
    let n = find_text_runs(items, "n")[0];
    let k = find_text_runs(items, "k")[0];
    assert!(n.1 < k.1, "binomial n must sit above k");
    let has_binom_bar = items.iter().any(|ti| match &ti.item {
        DrawItem::Line { x1, y1, x2, y2, .. } => {
            (y1 - y2).abs() < 0.05 && *y1 > n.1 && *y1 < k.1 && *x1 < n.0 + n.2 && *x2 > n.0
        }
        _ => false,
    });
    assert!(!has_binom_bar, "linethickness='0' must omit fraction rule");

    // <mover> overline above X and <menclose notation="box"> rect around Y.
    let x_pos = find_text_runs(items, "X")[0];
    let y_pos = find_text_runs(items, "Y")[0];
    let has_overbar = items.iter().any(|ti| match &ti.item {
        DrawItem::Line { x1, y1, x2, y2, .. } => {
            (y1 - y2).abs() < 0.05
                && *y1 < x_pos.1
                && *x1 <= x_pos.0 + 1.0
                && *x2 >= x_pos.0 + x_pos.2 - 1.0
        }
        _ => false,
    });
    assert!(has_overbar, "expected overline bar above X");

    let has_box = items.iter().any(|ti| match &ti.item {
        DrawItem::Rect {
            rect,
            stroke: Some(_),
            ..
        } => {
            rect.x < y_pos.0
                && rect.x + rect.w > y_pos.0 + y_pos.2
                && rect.y < y_pos.1
                && rect.y + rect.h > y_pos.1
        }
        _ => false,
    });
    assert!(
        has_box,
        "expected stroked <menclose notation='box'> around Y"
    );
}

#[test]
fn sorane_mark_markdown_inline_display_table_and_footnote_math() {
    let fonts = load_test_fonts();
    let md = r#"# 数式組版テスト

本文中のインライン数式 $E = mc^2$ と分数 $\frac{a+b}{2}$、ベクトル $\mathbf{x} \in \mathbb{R}^n$ の確認です[^fn_math]。

$$
\sum_{n=1}^{\infty} \frac{1}{n^2} = \frac{\pi^2}{6}
$$

:::{math}
\begin{pmatrix} a & b \\ c & d \end{pmatrix}
:::

| 項目 | 式 |
| --- | --- |
| 平均 | $\frac{u+v}{2}$ |
| 平方根 | $\sqrt{2}$ |

[^fn_math]: 脚注内の数式 $E = mc^2$。
"#;

    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        ..RenderOptions::default()
    };
    let standalone_opts = StandaloneOptions {
        page_size: Some("A4".to_owned()),
        page_margin: Some("18mm".to_owned()),
        paged_footnotes_css: true,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(md, &render_opts, None, &standalone_opts)
        .expect("sorane-mark render_standalone should succeed");
    let opts = PdfOptions::default();

    let (tree_a, pdf_a) = render_html_to_pdf(&html, &[], &fonts, &opts).expect("pass A failed");
    let (_, pdf_b) = render_html_to_pdf(&html, &[], &fonts, &opts).expect("pass B failed");
    assert_eq!(pdf_a, pdf_b, "MathML PDF rendering must be byte-identical");
    rasterize_all_pages(&pdf_a);

    let items = &tree_a.pages[0].items;
    let page_mid_x = tree_a.pages[0].size.width_pt * 0.5;

    // Display equation wrapped by sorane-mark in <p><math display="block"> should be centered near page midpoint.
    let eq_signs = find_text_runs(items, "=");
    let has_centered_eq = eq_signs
        .iter()
        .any(|(x, _, adv, _)| ((*x + *adv * 0.5) - page_mid_x).abs() < 45.0);
    assert!(
        has_centered_eq,
        "expected centered display equation near x={page_mid_x}, found '=' at {eq_signs:?}"
    );

    // Zero .notdef glyph IDs inside math tokens (verify Plane-1 \mathbf{x} fallback worked).
    let notdef_count = items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun { glyphs, .. } => {
                Some(glyphs.iter().filter(|g| g.glyph_id == 0).count())
            }
            _ => None,
        })
        .sum::<usize>();
    assert_eq!(
        notdef_count, 0,
        "expected zero .notdef glyphs (Plane-1 alphanumeric fallback must cover \\mathbf{{x}})"
    );

    // Footnote math text remains tagged SemanticTag::Footnote.
    let fn_text: String = items
        .iter()
        .filter(|ti| ti.tag == SemanticTag::Footnote)
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        fn_text.replace(' ', "").contains("E=mc2"),
        "expected inline 2D math inside footnote tagged Footnote, got {fn_text:?}"
    );

    // Table cell inline math rendered cleanly.
    let has_table_sqrt_path = items
        .iter()
        .any(|ti| matches!(ti.item, DrawItem::Path { .. }));
    assert!(
        has_table_sqrt_path,
        "expected radical path from table/matrix math"
    );
}

#[test]
fn vertical_rl_display_math_island_and_oversized_scaling() {
    let fonts = load_test_fonts();

    // 1. Vertical-rl display math island with 2D fraction + sqrt.
    let vert_html = r#"<!DOCTYPE html>
<html lang="ja"><head><style>
@page { size: A5; margin: 15mm; }
html, body { writing-mode: vertical-rl; font-size: 10pt; }
</style></head><body>
<p>縦組み本文の途中に独立数式ブロックを配置します。</p>
<math display="block">
  <mi>x</mi><mo>=</mo>
  <mfrac>
    <msqrt><mrow><msup><mi>a</mi><mn>2</mn></msup><mo>+</mo><msup><mi>b</mi><mn>2</mn></msup></mrow></msqrt>
    <mn>2</mn>
  </mfrac>
</math>
<p>数式ブロックの後に続く縦組み本文です。</p>
</body></html>"#;

    let (vtree, vpdf) = render_html_to_pdf(vert_html, &[], &fonts, &PdfOptions::default())
        .expect("vertical-rl MathML island should succeed");
    rasterize_all_pages(&vpdf);
    let vitems = &vtree.pages[0].items;
    assert!(
        vitems
            .iter()
            .any(|ti| matches!(ti.item, DrawItem::Path { .. })),
        "vertical-rl display math island should emit radical vector path"
    );
    assert!(
        vitems
            .iter()
            .any(|ti| matches!(ti.item, DrawItem::Line { .. })),
        "vertical-rl display math island should emit fraction rule line"
    );

    // 2. Oversized horizontal equation must scale down cleanly inside page content bounds.
    let wide_terms: String = (1..=18)
        .map(|i| format!("<mfrac><msub><mi>x</mi><mn>{i}</mn></msub><mi>y</mi></mfrac><mo>+</mo>"))
        .collect();
    let wide_html = format!(
        r#"<!DOCTYPE html><html lang="en"><head><style>
@page {{ size: A5; margin: 18mm; }}
body {{ font-size: 11pt; }}
</style></head><body>
<math display="block">{wide_terms}<mn>1</mn></math>
</body></html>"#
    );
    let (wtree, wpdf) = render_html_to_pdf(&wide_html, &[], &fonts, &PdfOptions::default())
        .expect("oversized display math should scale and succeed");
    rasterize_all_pages(&wpdf);
    let page = &wtree.pages[0];
    let min_allowed_x = page.margin_pt.left - 1.0;
    let max_allowed_x = page.size.width_pt - page.margin_pt.right + 1.0;
    for ti in &page.items {
        match &ti.item {
            DrawItem::TextRun { x, advance_pt, .. } => {
                assert!(
                    *x >= min_allowed_x && *x + *advance_pt <= max_allowed_x,
                    "scaled math text out of bounds: x={x}, end={}, allowed=[{min_allowed_x}, {max_allowed_x}]",
                    x + advance_pt
                );
            }
            DrawItem::Line { x1, x2, .. } => {
                assert!(
                    (*x1).min(*x2) >= min_allowed_x && (*x1).max(*x2) <= max_allowed_x,
                    "scaled math line out of bounds: x1={x1}, x2={x2}, allowed=[{min_allowed_x}, {max_allowed_x}]"
                );
            }
            _ => {}
        }
    }
}

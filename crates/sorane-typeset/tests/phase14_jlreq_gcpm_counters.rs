// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 14 integration tests:
//! - JLREQ §3.1.5 line-start opening bracket half-width kerning (行頭始め括弧半角起こし)
//!   in both vertical (`vertical-rl`) and horizontal (`horizontal-tb`) flows
//! - JLREQ §3.3 jukugo/group ruby overhang rules (kana 1 ruby-em, kanji 0.5 ruby-em,
//!   zero overhang on punctuation/line edges, shared-kana collision prevention)
//! - GCPM `position: running(<ident>)` + `content: element(<ident> [, policy])` and
//!   `string-set` / `string(name, first|start|last|first-except)` policies
//! - General CSS Counters (`counter-reset`, `counter-set`, `counter-increment`, `counter()`,
//!   `counters()`, CSS counter styles, `break-inside: avoid` retry safety, vertical headings)

use std::{fs, path::PathBuf, sync::Arc};

use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    inline::{ColorRgba, InlineSpan, layout_inline_spans},
    layout::{DrawItem, PageFragment},
    pdf::PdfOptions,
    render_html_to_pdf,
    style::{HangingPunctuation, LineBreak, RubyAlign, RubyPosition, TextAlign, TextOrientation},
    vertical::{VerticalInlineItem, layout_vertical_items},
};

fn load_ja_fonts() -> FontBundle {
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

fn plain_v_text(text: &str, font_size_pt: f32) -> VerticalInlineItem {
    VerticalInlineItem::Text {
        text: text.to_owned(),
        font_size_pt,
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
    }
}

fn v_ruby(base: &str, ruby_text: &str, font_size_pt: f32) -> VerticalInlineItem {
    VerticalInlineItem::Ruby {
        base: base.to_owned(),
        ruby_text: ruby_text.to_owned(),
        font_size_pt,
        bold: false,
        color: ColorRgba::BLACK,
        ruby_position: RubyPosition::Over,
        ruby_align: RubyAlign::SpaceAround,
        href: None,
    }
}

fn page_all_text(page: &PageFragment) -> String {
    page.items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("")
}

fn count_non_white_pixels(pixmap: &hayro::vello_cpu::Pixmap) -> usize {
    pixmap
        .data()
        .iter()
        .filter(|px| px.r < 250 || px.g < 250 || px.b < 250)
        .count()
}

fn rasterize_and_optionally_dump(pdf_bytes: &[u8], prefix: &str) {
    let pdf = Pdf::new(Arc::new(pdf_bytes.to_vec())).expect("hayro should parse PDF");
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let rs = RenderSettings {
        x_scale: 1.5,
        y_scale: 1.5,
        bg_color: WHITE,
        ..Default::default()
    };
    let dump_dir = std::env::var("SORANE_DUMP_PNG_DIR").ok().map(PathBuf::from);
    if let Some(ref dir) = dump_dir {
        fs::create_dir_all(dir).expect("create dump dir");
    }
    for (idx, page) in pdf.pages().iter().enumerate() {
        let pm = render(page, &cache, &interp, &rs);
        assert!(
            count_non_white_pixels(&pm) > 150,
            "{prefix} page {} should have visible rendered pixels",
            idx + 1
        );
        if let Some(ref dir) = dump_dir {
            let png = pm.into_png().expect("encode png");
            fs::write(dir.join(format!("{prefix}_p{}.png", idx + 1)), png).expect("write png");
        }
    }
}

#[test]
fn jlreq_line_start_opening_bracket_kerning_vertical_and_horizontal() {
    let fonts = load_ja_fonts();
    let fs = 12.0_f32;

    // 1. Vertical: single leading opening bracket trims 0.5em and moves glyph top-flush.
    let v_open = layout_vertical_items(
        &[plain_v_text("「あいう」", fs)],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    let v_base = layout_vertical_items(
        &[plain_v_text("ああいう」", fs)],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    assert_eq!(v_open.len(), 1);
    assert_eq!(v_base.len(), 1);
    let v_delta = v_base[0].inline_size_pt - v_open[0].inline_size_pt;
    assert!(
        (v_delta - fs * 0.5).abs() < 0.5,
        "vertical single opening bracket should trim ~0.5em ({}pt), got delta={v_delta}pt (open={}, base={})",
        fs * 0.5,
        v_open[0].inline_size_pt,
        v_base[0].inline_size_pt
    );
    let g0 = &v_open[0].runs[0].glyphs[0];
    let base_y_off = v_base[0].runs[0].glyphs[0].y_offset_pt;
    assert!(
        ((g0.y_offset_pt - base_y_off) - fs * 0.5).abs() < 0.5
            && (g0.y_advance_pt + fs * 0.5).abs() < 0.5,
        "vertical gyoto bracket glyph 0 should shift up by ~0.5em relative to normal glyph (base_y_off={base_y_off}) and advance -0.5em: {g0:?}"
    );

    // Vertical: double leading opening brackets trim ~1.0em total.
    let v_dbl = layout_vertical_items(
        &[plain_v_text("「『あ』」", fs)],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    let v_dbl_base = layout_vertical_items(
        &[plain_v_text("あああ』」", fs)],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    let v_dbl_delta = v_dbl_base[0].inline_size_pt - v_dbl[0].inline_size_pt;
    assert!(
        (v_dbl_delta - fs).abs() < 0.6,
        "vertical double opening brackets should trim ~1.0em ({fs}pt), got delta={v_dbl_delta}pt"
    );

    // 2. Horizontal: wrapped prose trims ~0.5em and shifts glyph left by ~0.5em.
    let h_open = layout_inline_spans(
        &[InlineSpan::plain(
            "「あいう」".to_owned(),
            fs,
            false,
            false,
            ColorRgba::BLACK,
        )],
        400.0,
        TextAlign::Left,
        Some(1.4),
        &fonts,
    );
    let h_base = layout_inline_spans(
        &[InlineSpan::plain(
            "ああいう」".to_owned(),
            fs,
            false,
            false,
            ColorRgba::BLACK,
        )],
        400.0,
        TextAlign::Left,
        Some(1.4),
        &fonts,
    );
    let h_delta = h_base[0].inline_size_pt - h_open[0].inline_size_pt;
    assert!(
        (h_delta - fs * 0.5).abs() < 0.5,
        "horizontal gyoto bracket should trim ~0.5em ({}pt), got delta={h_delta}pt",
        fs * 0.5
    );
    let hg0 = &h_open[0].runs[0].glyphs[0];
    assert!(
        (hg0.x_offset_pt + fs * 0.5).abs() < 0.5,
        "horizontal gyoto bracket glyph 0 should shift left by ~0.5em: {hg0:?}"
    );

    // Horizontal <pre> (preserve_whitespace = true) must NOT trim leading opening brackets.
    let mut pre_span =
        InlineSpan::plain("「あいう」".to_owned(), fs, false, true, ColorRgba::BLACK);
    pre_span.preserve_whitespace = true;
    let h_pre = layout_inline_spans(&[pre_span], 400.0, TextAlign::Left, Some(1.4), &fonts);
    assert!(
        h_pre[0].runs[0].glyphs[0].x_offset_pt.abs() < 0.01,
        "preserve_whitespace (<pre>) must not apply gyoto bracket kerning: {:?}",
        h_pre[0].runs[0].glyphs[0]
    );
}

#[test]
fn jlreq_vertical_jukugo_ruby_overhang_rules() {
    let fonts = load_ja_fonts();
    let fs = 12.0_f32;
    let ruby_fs = fs * 0.5;

    let isolated = layout_vertical_items(
        &[v_ruby("漢", "かんじよみ", fs)],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    let iso_ruby = isolated[0]
        .runs
        .iter()
        .find(|r| r.text == "かんじよみ")
        .unwrap();
    let ruby_h = iso_ruby.advance_pt;
    assert!(
        iso_ruby.inline_offset_pt >= -0.01,
        "isolated ruby at line start must not overhang past 0: {:?}",
        iso_ruby
    );

    // Flanked by hiragana: overhangs 1 ruby-em (0.5 base-em) on EACH side => saves 2 * ruby_fs.
    let kana_flank = layout_vertical_items(
        &[
            plain_v_text("あ", fs),
            v_ruby("漢", "かんじよみ", fs),
            plain_v_text("い", fs),
        ],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    let no_overhang_sum = fs + ruby_h + fs;
    let kana_saved = no_overhang_sum - kana_flank[0].inline_size_pt;
    assert!(
        (kana_saved - 2.0 * ruby_fs).abs() < 0.6,
        "hiragana-flanked ruby should save ~2*ruby_fs ({}pt), got {kana_saved}pt (total={}, raw_sum={no_overhang_sum})",
        2.0 * ruby_fs,
        kana_flank[0].inline_size_pt
    );
    let kf_base = kana_flank[0].runs.iter().find(|r| r.text == "漢").unwrap();
    let kf_ruby = kana_flank[0]
        .runs
        .iter()
        .find(|r| r.text == "かんじよみ")
        .unwrap();
    assert!(
        kf_ruby.inline_offset_pt < kf_base.inline_offset_pt - 1.0,
        "ruby should overhang above its base kanji: ruby_y={} base_y={}",
        kf_ruby.inline_offset_pt,
        kf_base.inline_offset_pt
    );

    // Flanked by kanji: overhangs at most 0.5 ruby-em per side => saves ~1 * ruby_fs.
    let kanji_flank = layout_vertical_items(
        &[
            plain_v_text("国", fs),
            v_ruby("漢", "かんじよみ", fs),
            plain_v_text("字", fs),
        ],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    let kanji_saved = no_overhang_sum - kanji_flank[0].inline_size_pt;
    assert!(
        (kanji_saved - ruby_fs).abs() < 0.6 && kanji_saved < kana_saved - 2.0,
        "kanji-flanked ruby should save ~1*ruby_fs ({ruby_fs}pt), got {kanji_saved}pt (kana_saved={kana_saved}pt)"
    );

    // Flanked by punctuation (`「`/`」`): zero overhang.
    let punct_flank = layout_vertical_items(
        &[
            plain_v_text("「", fs),
            v_ruby("漢", "かんじよみ", fs),
            plain_v_text("」", fs),
        ],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    let pf_ruby = punct_flank[0]
        .runs
        .iter()
        .find(|r| r.text == "かんじよみ")
        .unwrap();
    let pf_open = punct_flank[0].runs.iter().find(|r| r.text == "「").unwrap();
    assert!(
        pf_ruby.inline_offset_pt >= pf_open.inline_offset_pt + pf_open.advance_pt - 0.1,
        "ruby must not overhang onto opening bracket: ruby_y={} open_end={}",
        pf_ruby.inline_offset_pt,
        pf_open.inline_offset_pt + pf_open.advance_pt
    );

    // Two rubies sharing a single middle kana must never overlap.
    let shared = layout_vertical_items(
        &[
            v_ruby("漢", "かんじよみ", fs),
            plain_v_text("あ", fs),
            v_ruby("字", "じのよみみ", fs),
        ],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    let r1 = shared[0]
        .runs
        .iter()
        .find(|r| r.text == "かんじよみ")
        .unwrap();
    let r2 = shared[0]
        .runs
        .iter()
        .find(|r| r.text == "じのよみみ")
        .unwrap();
    let r1_end = r1.inline_offset_pt + r1.advance_pt;
    assert!(
        r1_end <= r2.inline_offset_pt + 0.01,
        "two rubies sharing one kana must not collide: r1_end={r1_end} r2_start={}",
        r2.inline_offset_pt
    );
}

#[test]
fn gcpm_running_elements_and_policies() {
    let fonts = load_ja_fonts();
    let html = r#"<!doctype html>
<html lang="en">
<head>
<style>
@page {
  size: A5;
  margin: 22mm 16mm 20mm 16mm;
  @top-left { content: element(doc-hdr, first); }
  @top-right { content: element(doc-hdr, last); }
  @top-center { content: string(sec, first-except); }
  @bottom-center { content: "Page " counter(page, lower-roman) " / " counter(pages, upper-roman); }
}
body { font-size: 10pt; line-height: 1.45; }
div.run-hdr { position: running(doc-hdr); font-size: 8.5pt; color: #334155; }
div.run-hdr strong { color: #b91c1c; }
h2.sec { string-set: sec content(text); }
.page-break { break-before: page; }
</style>
</head>
<body>
  <div class="run-hdr"><strong>RUN-HDR-FIRST</strong> Alpha</div>
  <h2 class="sec">Intro Section</h2>
  <p>Page one body content verifying running elements never appear inside normal flow.</p>
  <div class="run-hdr"><strong>RUN-HDR-LAST</strong> Beta</div>

  <div class="page-break">
    <p>Page two has no new assignment, so start/first/last carry Beta and first-except shows Intro Section.</p>
  </div>

  <div class="page-break">
    <h2 class="sec">Finale Section</h2>
    <div class="run-hdr"><strong>RUN-HDR-THREE</strong> Gamma</div>
    <p>Page three updates sec and running header; first-except hides center string on assignment page.</p>
  </div>
</body>
</html>"#;

    let opts = PdfOptions::default();
    let (tree, pdf1) = render_html_to_pdf(html, &[], &fonts, &opts).unwrap();
    let (_, pdf2) = render_html_to_pdf(html, &[], &fonts, &opts).unwrap();
    assert_eq!(
        pdf1, pdf2,
        "GCPM running element PDF must be byte-identical"
    );
    assert_eq!(tree.pages.len(), 3, "expected 3 pages");

    // Check running elements are NOT drawn in body Y region (margin_pt.top..height-margin_pt.bottom).
    for (pi, page) in tree.pages.iter().enumerate() {
        let body_top = page.margin_pt.top - 2.0;
        let body_bottom = page.size.height_pt - page.margin_pt.bottom + 2.0;
        for ti in &page.items {
            if let DrawItem::TextRun {
                baseline_y, text, ..
            } = &ti.item
                && text.contains("RUN-HDR")
            {
                assert!(
                    *baseline_y < body_top || *baseline_y > body_bottom,
                    "running element {text:?} leaked into body flow on page {}: y={baseline_y} body=[{body_top}..{body_bottom}]",
                    pi + 1
                );
            }
        }
    }

    let p1 = page_all_text(&tree.pages[0]);
    let p2 = page_all_text(&tree.pages[1]);
    let p3 = page_all_text(&tree.pages[2]);

    assert!(
        p1.contains("RUN-HDR-FIRST") && p1.contains("RUN-HDR-LAST"),
        "p1={p1}"
    );
    assert!(
        p1.contains("Page i / III"),
        "expected Roman page counter on p1: {p1}"
    );
    assert!(
        !p1.contains("Intro SectionIntro Section"),
        "first-except should hide sec on p1: {p1}"
    );

    assert!(
        p2.contains("RUN-HDR-LAST") && p2.contains("Intro Section"),
        "p2 should carry Beta and show Intro Section via first-except: {p2}"
    );
    assert!(
        p2.contains("Page ii / III"),
        "expected Roman page counter on p2: {p2}"
    );

    assert!(p3.contains("RUN-HDR-THREE"), "p3={p3}");
    assert!(
        p3.contains("Page iii / III"),
        "expected Roman page counter on p3: {p3}"
    );
    // On page 3, `Finale Section` appears once in the heading, NOT repeated in @top-center.
    assert_eq!(
        p3.matches("Finale Section").count(),
        1,
        "first-except should suppress @top-center on page 3: {p3}"
    );

    rasterize_and_optionally_dump(&pdf1, "phase14_gcpm_running");
}

#[test]
fn css_counters_nested_scoping_styles_and_vertical_headings() {
    let fonts = load_ja_fonts();

    // Horizontal counters: flat sibling reset, nested counters() with list-style: none,
    // counter styles, counter-set, and break-inside: avoid non-double-increment safety.
    let horiz_html = r#"<!doctype html>
<html lang="en">
<head>
<style>
@page {
  size: A5;
  margin: 18mm 16mm;
  @top-right { content: "Ch. " counter(h2, upper-roman); }
  @bottom-center { content: "p." counter(page, decimal-leading-zero); }
}
body { font-size: 10pt; line-height: 1.45; counter-reset: h2 fig; }
h2 { counter-reset: h3; counter-increment: h2; }
h2::before { content: counter(h2) ". "; }
h3 { counter-increment: h3; }
h3::before { content: counter(h2) "." counter(h3) " "; }
ol { counter-reset: item; list-style: none; }
li { counter-increment: item; }
li::before { content: counters(item, ".") " "; }
.alpha-reset { counter-reset: alpha; }
.alpha-item { counter-increment: alpha; }
.alpha-item::before { content: "[" counter(alpha, lower-alpha) "] "; }
.fig-box {
  break-inside: avoid;
  counter-increment: fig;
  border: 1pt solid #94a3b8;
  padding: 6pt;
  margin: 6pt 0;
}
.fig-cap::before { content: "Fig. " counter(fig, decimal-leading-zero) " "; }
</style>
</head>
<body>
  <h2>「Alpha」Chapter</h2>
  <h3>Sub One</h3>
  <h3>Sub Two</h3>
  <ol>
    <li>Root A
      <ol>
        <li>Child A1</li>
        <li>Child A2</li>
      </ol>
    </li>
    <li>Root B</li>
  </ol>
  <div class="alpha-reset">
    <p class="alpha-item">First alpha</p>
    <p class="alpha-item">Second alpha</p>
  </div>
  <h2>Beta Chapter</h2>
  <h3>Sub Beta</h3>
  <p>Filler paragraph 1 to push the avoid-break figure card right to the bottom of page one so pagination retries it cleanly onto page two.</p>
  <p>Filler paragraph 2 to push the avoid-break figure card right to the bottom of page one so pagination retries it cleanly onto page two.</p>
  <p>Filler paragraph 3 to push the avoid-break figure card right to the bottom of page one so pagination retries it cleanly onto page two.</p>
  <p>Filler paragraph 4 to push the avoid-break figure card right to the bottom of page one so pagination retries it cleanly onto page two.</p>
  <p>Filler paragraph 5 to push the avoid-break figure card right to the bottom of page one so pagination retries it cleanly onto page two.</p>
  <div class="fig-box">
    <p class="fig-cap">Avoid-break figure card pushed to page 2 without double-incrementing fig counter.</p>
    <p>Second line inside card.</p>
    <p>Third line inside card.</p>
  </div>
</body>
</html>"#;

    let (h_tree, h_pdf) =
        render_html_to_pdf(horiz_html, &[], &fonts, &PdfOptions::default()).unwrap();
    let all_h_text: String = h_tree
        .pages
        .iter()
        .map(page_all_text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        all_h_text.contains("1. 「Alpha」Chapter"),
        "missing h2=1: {all_h_text}"
    );
    assert!(
        all_h_text.contains("1.1 Sub One"),
        "missing h3=1.1: {all_h_text}"
    );
    assert!(
        all_h_text.contains("1.2 Sub Two"),
        "missing h3=1.2: {all_h_text}"
    );
    assert!(
        all_h_text.contains("2. Beta Chapter"),
        "missing h2=2: {all_h_text}"
    );
    assert!(
        all_h_text.contains("2.1 Sub Beta"),
        "missing h3=2.1: {all_h_text}"
    );
    assert!(
        all_h_text.contains("1 Root A"),
        "missing ol 1: {all_h_text}"
    );
    assert!(
        all_h_text.contains("1.1 Child A1"),
        "missing ol 1.1: {all_h_text}"
    );
    assert!(
        all_h_text.contains("1.2 Child A2"),
        "missing ol 1.2: {all_h_text}"
    );
    assert!(
        all_h_text.contains("2 Root B"),
        "missing ol 2: {all_h_text}"
    );
    assert!(
        all_h_text.contains("[a] First alpha"),
        "missing [a]: {all_h_text}"
    );
    assert!(
        all_h_text.contains("[b] Second alpha"),
        "missing [b]: {all_h_text}"
    );
    assert!(
        h_tree.pages.len() >= 2,
        "expected avoid-break spacer to push fig-box to page 2"
    );
    let p2_text = page_all_text(&h_tree.pages[1]);
    assert!(
        p2_text.contains("Fig. 01") && !p2_text.contains("Fig. 02"),
        "break-inside: avoid must not double-increment fig counter: {p2_text}"
    );
    assert!(
        all_h_text.contains("p.01"),
        "missing decimal-leading-zero page counter: {all_h_text}"
    );
    assert!(
        all_h_text.contains("Ch. "),
        "missing custom counter in margin box: {all_h_text}"
    );
    rasterize_and_optionally_dump(&h_pdf, "phase14_counters_h");

    // Vertical Japanese headings with `japanese-informal` counter style + gyoto brackets + ruby overhang.
    let vert_html = r#"<!doctype html>
<html lang="ja">
<head>
<style>
@page { size: A5; margin: 18mm; }
html, body { writing-mode: vertical-rl; font-size: 11pt; line-height: 1.75; counter-reset: ep; }
h2 { counter-increment: ep; }
h2::before { content: "「第" counter(ep, japanese-informal) "話」"; }
</style>
</head>
<body>
  <h2>はじまり</h2>
  <p>「朝になると、あ<ruby>漢<rt>かんじよみ</rt></ruby>いの世界が広がっていた。」</p>
  <h2>つづき</h2>
  <p>「『次の章』でも、国<ruby>漢<rt>かんじよみ</rt></ruby>字の組版が整います。」</p>
</body>
</html>"#;

    let (v_tree, v_pdf) =
        render_html_to_pdf(vert_html, &[], &fonts, &PdfOptions::default()).unwrap();
    let v_text: String = v_tree
        .pages
        .iter()
        .map(page_all_text)
        .collect::<Vec<_>>()
        .join("");
    assert!(
        v_text.contains("「第一話」はじまり"),
        "missing vertical japanese-informal heading 1: {v_text}"
    );
    assert!(
        v_text.contains("「第二話」つづき"),
        "missing vertical japanese-informal heading 2: {v_text}"
    );
    rasterize_and_optionally_dump(&v_pdf, "phase14_vertical_jlreq_counters");
}

#[test]
fn frontmatter_typography_hanging_indent_and_cover_pdf() {
    use sorane_mark::{RenderOptions, Renderer, StandaloneOptions};

    let fonts = load_ja_fonts();
    let md = r#"---
title: Front Matter Typography Spec
lang: ja
size: A5
design_system: gov
font_family: DejaVu Sans
east_asian_font: IPAGothic
font_size: 11pt
page_line_pitch: 1.7
hanging_indent: 1.5em
page_grid:
  chars_per_line: 36
  lines_per_page: 28
cover:
  badge: OFFICIAL
  organization: sorane-dev
  subtitle: Pure Rust Paged Media
---

# 第1章 概要

これはぶら下げインデントの検証段落です。1行目は左余白から始まり、2行目以降は1.5emだけ右に字下げされて整列されることを確認します。
"#;

    let rendered = Renderer::with_options(&RenderOptions::default())
        .render(md)
        .unwrap();
    let meta = rendered.document.metadata.as_ref().unwrap();
    let standalone_opts = StandaloneOptions::from_metadata(meta);
    assert!(standalone_opts.cover_page);
    assert!(standalone_opts.include_title_page);
    assert_eq!(standalone_opts.page_margin.as_deref(), Some("25mm 20mm"));
    let html = rendered.standalone_html(&standalone_opts);

    let (tree, pdf1) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    let (_, pdf2) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    assert_eq!(
        pdf1, pdf2,
        "front matter typography PDF must be deterministic"
    );
    assert!(
        tree.pages.len() >= 2,
        "cover page should force break before body: {} pages",
        tree.pages.len()
    );

    // Page 1 is the cover page with header/footer suppressed.
    let p1_text = page_all_text(&tree.pages[0]);
    assert!(
        p1_text.contains("OFFICIAL")
            && p1_text.contains("sorane-dev")
            && p1_text.contains("Pure Rust Paged Media"),
        "cover metadata missing on page 1: {p1_text}"
    );
    assert!(
        !p1_text.contains("1 / "),
        "cover page should suppress folio footer: {p1_text}"
    );

    // On page 2, verify hanging indent: line 1 starts left of wrapped line 2.
    let body_runs: Vec<(f32, f32, String)> = tree.pages[1]
        .items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun {
                x,
                baseline_y,
                text,
                ..
            } if text.contains("ぶら下げ") || text.contains("2行目") || text.contains("整列") => {
                Some((*x, *baseline_y, text.clone()))
            }
            _ => None,
        })
        .collect();
    assert!(
        body_runs.len() >= 2,
        "expected wrapped hanging-indent paragraph lines on page 2: {body_runs:?}"
    );
    let min_y = body_runs.iter().map(|r| r.1).fold(f32::INFINITY, f32::min);
    let line1_x = body_runs
        .iter()
        .find(|r| (r.1 - min_y).abs() < 1.0)
        .unwrap()
        .0;
    let line2_x = body_runs
        .iter()
        .filter(|r| r.1 > min_y + 4.0)
        .map(|r| r.0)
        .fold(f32::INFINITY, f32::min);
    assert!(
        line2_x > line1_x + 12.0,
        "hanging indent should indent continuation lines right of line 1: line1_x={line1_x}, line2_x={line2_x}, runs={body_runs:?}"
    );
    rasterize_and_optionally_dump(&pdf1, "phase14_frontmatter_cover");
}

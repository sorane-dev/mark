// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 15 integration tests:
//! - CSS Counter Styles Level 3 (`@counter-style`): `cyclic`, `fixed`, `symbolic`,
//!   `alphabetic`, `numeric`, `additive`, `extends`, `range`, `pad`, `negative`, `fallback`,
//!   Japanese built-ins (`hiragana`, `katakana`, `hiragana-iroha`, `katakana-iroha`),
//!   `list-style-type`, `counter()`, `counters()`, `@page` margin boxes, and `string-set`.
//! - `target-text(target [, content | before | after | first-letter])` multi-pass
//!   cross-reference resolution (forward & backward) combined with `target-counter()`.
//! - Horizontal 2-tier ruby (`<ruby><rb>...</rb><rt>...</rt></ruby>`):
//!   `ruby-position: over | under`, `ruby-align: start | center | space-around | space-between`,
//!   `<rp>` suppression, mono-ruby pairs, and zero `(rt)` fallback parentheses.
//! - End-to-end showcase PDF with optional `SORANE_DUMP_PNG_DIR` raster rendering.

use std::{fs, path::PathBuf, sync::Arc};

use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_typeset::{
    counter_style::CounterStyleRegistry,
    css::parse_stylesheet,
    font::{FontBundle, FontRole},
    inline::{ColorRgba, InlineRuby, InlineSpan, layout_horizontal_ruby},
    layout::{DrawItem, PageFragment},
    pdf::PdfOptions,
    render_html_to_pdf,
    style::{RubyAlign, RubyPosition},
};

fn load_fonts() -> FontBundle {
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
    if let Ok(serif) = fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf") {
        bundle
            .add_named_font("DejaVu Serif", 400, false, serif, 0)
            .unwrap();
    }
    bundle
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

fn page_text_runs(page: &PageFragment) -> Vec<(&str, f32, f32, f32)> {
    page.items
        .iter()
        .filter_map(|ti| match &ti.item {
            DrawItem::TextRun {
                text,
                x,
                baseline_y,
                font_size_pt,
                ..
            } => Some((text.as_str(), *x, *baseline_y, *font_size_pt)),
            _ => None,
        })
        .collect()
}

fn count_non_white_pixels(pixmap: &hayro::vello_cpu::Pixmap) -> usize {
    pixmap
        .data()
        .iter()
        .filter(|px| px.r < 250 || px.g < 250 || px.b < 250)
        .count()
}

fn dump_pdf_pngs(stem: &str, pdf_bytes: &[u8]) {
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
        fs::create_dir_all(dir).expect("create SORANE_DUMP_PNG_DIR");
    }
    for (idx, page) in pdf.pages().iter().enumerate() {
        let pm = render(page, &cache, &interp, &rs);
        assert!(
            count_non_white_pixels(&pm) > 150,
            "{stem} page {} should have visible rendered pixels",
            idx + 1
        );
        if let Some(ref dir) = dump_dir {
            let png = pm.into_png().expect("encode png");
            fs::write(dir.join(format!("{stem}_p{}.png", idx + 1)), png).expect("write png");
        }
    }
}

#[test]
fn counter_style_all_systems_and_custom_list_markers() {
    let css = r#"
        @counter-style stars {
            system: cyclic;
            symbols: "★" "☆";
            suffix: " ";
        }
        @counter-style circled-fixed {
            system: fixed 1;
            symbols: "①" "②" "③";
            fallback: decimal;
            suffix: " ";
        }
        @counter-style sym-mark {
            system: symbolic;
            symbols: "*" "†";
            suffix: " ";
        }
        @counter-style alpha-abc {
            system: alphabetic;
            symbols: "A" "B";
            suffix: ". ";
        }
        @counter-style base-four {
            system: numeric;
            symbols: "0" "1" "2" "3";
            negative: "(" ")";
            pad: 3 "0";
        }
        @counter-style roman-add {
            system: additive;
            additive-symbols: 10 "X", 5 "V", 1 "I";
            range: 1 39;
        }
        @counter-style paren-roman {
            system: extends roman-add;
            prefix: "(";
            suffix: ") ";
        }
        @counter-style article-num {
            system: numeric;
            symbols: "0" "1" "2" "3" "4" "5" "6" "7" "8" "9";
            prefix: "第";
            suffix: "条 ";
        }
    "#;
    let sheet = parse_stylesheet(css);
    let reg = CounterStyleRegistry::from_rules(&sheet.counter_styles);

    assert_eq!(reg.format_representation(1, Some("stars")), "★");
    assert_eq!(reg.format_representation(3, Some("stars")), "★");
    assert_eq!(reg.format_representation(2, Some("stars")), "☆");

    assert_eq!(reg.format_representation(1, Some("circled-fixed")), "①");
    assert_eq!(reg.format_representation(3, Some("circled-fixed")), "③");
    assert_eq!(reg.format_representation(4, Some("circled-fixed")), "4");

    assert_eq!(reg.format_representation(1, Some("sym-mark")), "*");
    assert_eq!(reg.format_representation(3, Some("sym-mark")), "**");
    assert_eq!(reg.format_representation(4, Some("sym-mark")), "††");

    assert_eq!(reg.format_representation(1, Some("alpha-abc")), "A");
    assert_eq!(reg.format_representation(2, Some("alpha-abc")), "B");
    assert_eq!(reg.format_representation(3, Some("alpha-abc")), "AA");

    assert_eq!(reg.format_representation(5, Some("base-four")), "011");
    assert_eq!(reg.format_representation(-5, Some("base-four")), "(11)");

    assert_eq!(reg.format_representation(16, Some("roman-add")), "XVI");
    assert_eq!(reg.format_representation(40, Some("roman-add")), "40");
    assert_eq!(reg.format_marker(6, Some("paren-roman")), "(VI) ");

    // Built-in Japanese counter styles.
    assert_eq!(reg.format_representation(1, Some("hiragana")), "あ");
    assert_eq!(reg.format_representation(2, Some("hiragana")), "い");
    assert_eq!(reg.format_representation(1, Some("katakana")), "ア");
    assert_eq!(reg.format_representation(1, Some("hiragana-iroha")), "い");
    assert_eq!(reg.format_representation(2, Some("hiragana-iroha")), "ろ");
    assert_eq!(reg.format_representation(1, Some("katakana-iroha")), "イ");

    // End-to-end HTML exercising list-style-type, counter(), counters(), @page margin box, and string-set.
    let fonts = load_fonts();
    let html = format!(
        r#"<!doctype html><html lang="ja"><head><meta charset="utf-8"><style>
        {css}
        @page {{
            size: A5;
            margin: 18mm;
            @top-center {{ content: string(chap); }}
            @bottom-right {{ content: "p." counter(page, hiragana); }}
        }}
        h2 {{
            counter-increment: sec;
            counter-reset: sub;
            string-set: chap "章 " counter(sec, circled-fixed) " " content(text);
        }}
        h2::before {{ content: counter(sec, circled-fixed) " "; }}
        h3 {{ counter-increment: sub; }}
        h3::before {{ content: counters(sub, "-", katakana-iroha) " "; }}
        ol.articles li {{ list-style-type: article-num; }}
        ol.iroha li {{ list-style-type: hiragana-iroha; }}
        </style></head><body>
        <h2>総則</h2>
        <h3>目的</h3>
        <ol class="articles">
            <li>本規程は組版エンジンの品質基準を定める。</li>
            <li>すべての出力は決定的でなければならない。</li>
        </ol>
        <ol class="iroha">
            <li>最初の項目</li>
            <li>二番目の項目</li>
        </ol>
        </body></html>"#
    );

    let (tree, pdf) = render_html_to_pdf(&html, &[], &fonts, &PdfOptions::default()).unwrap();
    assert!(!pdf.is_empty());
    let text = page_all_text(&tree.pages[0]);
    assert!(
        text.contains("章 ① 総則"),
        "expected string-set header, got: {text}"
    );
    assert!(
        text.contains("p.あ"),
        "expected hiragana page number, got: {text}"
    );
    assert!(
        text.contains("第1条"),
        "expected custom article-num marker, got: {text}"
    );
    assert!(
        text.contains("第2条"),
        "expected custom article-num marker #2, got: {text}"
    );
    assert!(
        text.contains("い."),
        "expected hiragana-iroha marker #1, got: {text}"
    );
    assert!(
        text.contains("ろ."),
        "expected hiragana-iroha marker #2, got: {text}"
    );
    assert!(
        text.contains("イ "),
        "expected katakana-iroha counters(), got: {text}"
    );
}

#[test]
fn target_text_forward_and_backward_cross_references() {
    let fonts = load_fonts();
    let html = r##"<!doctype html><html lang="ja"><head><meta charset="utf-8"><style>
        @counter-style jp-page {
            system: numeric;
            symbols: "0" "1" "2" "3" "4" "5" "6" "7" "8" "9";
            pad: 2 "0";
            prefix: "P.";
        }
        @page { size: A5; margin: 16mm; }
        .page-break { break-before: page; }
        h2#intro::before { content: "[序] "; }
        h2#intro::after { content: " (完)"; }
        a.ref-content::after {
            content: "「" target-text(attr(href url), content) "」(P." target-counter(attr(href url), page, jp-page) ")";
        }
        a.ref-before::after {
            content: target-text(attr(href url), before);
        }
        a.ref-after::after {
            content: target-text(attr(href url), after);
        }
        a.ref-first::after {
            content: target-text(attr(href url), first-letter);
        }
    </style></head><body>
        <h1>目次</h1>
        <p><a class="ref-content" href="#appendix">前方参照: </a></p>
        <p><a class="ref-first" href="#appendix">先頭文字: </a></p>
        <div class="page-break"></div>
        <h2 id="intro">はじめに</h2>
        <p>本文の解説。</p>
        <div class="page-break"></div>
        <h2 id="appendix">付録アルファ</h2>
        <p><a class="ref-content" href="#intro">後方参照: </a></p>
        <p><a class="ref-before" href="#intro">前付: </a></p>
        <p><a class="ref-after" href="#intro">後付: </a></p>
    </body></html>"##;

    let (tree1, pdf1) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let (tree2, pdf2) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();

    assert_eq!(pdf1, pdf2, "target-text output must be byte-identical");
    assert_eq!(tree1.pages.len(), 3);
    assert!(tree1.convergence.converged, "must converge");
    assert!(
        tree1.convergence.passes >= 2,
        "forward target-text requires >= 2 passes, got {}",
        tree1.convergence.passes
    );
    assert_eq!(tree1.convergence.passes, tree2.convergence.passes);

    let p1 = page_all_text(&tree1.pages[0]);
    let p3 = page_all_text(&tree1.pages[2]);
    assert!(
        p1.contains("「付録アルファ」(P.03)"),
        "expected forward target-text + custom target-counter on p1, got: {p1}"
    );
    assert!(
        p1.contains("先頭文字: 付"),
        "expected first-letter target-text on p1, got: {p1}"
    );
    assert!(
        p3.contains("「はじめに」(P.02)"),
        "expected backward target-text + custom target-counter on p3, got: {p3}"
    );
    assert!(
        p3.contains("[序]"),
        "expected before target-text on p3, got: {p3}"
    );
    assert!(
        p3.contains("(完)"),
        "expected after target-text on p3, got: {p3}"
    );
}

#[test]
fn horizontal_two_tier_ruby_over_under_and_alignment() {
    let fonts = load_fonts();

    // Unit-level alignment distribution checks with wide base vs short ruby.
    let make_box = |align: RubyAlign, pos: RubyPosition| {
        let span = InlineSpan::plain(
            "国際連合憲章".to_owned(),
            14.0,
            false,
            false,
            ColorRgba::BLACK,
        );
        let ruby = InlineRuby {
            base_text: "国際連合憲章".to_owned(),
            ruby_text: "UN".to_owned(),
            position: pos,
            align,
            ruby_color: ColorRgba::rgb(40, 80, 160),
            ruby_paint: None,
        };
        layout_horizontal_ruby(&ruby, &span, &fonts)
    };
    let b_start = make_box(RubyAlign::Start, RubyPosition::Over);
    let b_center = make_box(RubyAlign::Center, RubyPosition::Over);
    let b_around = make_box(RubyAlign::SpaceAround, RubyPosition::Over);
    let b_between = make_box(RubyAlign::SpaceBetween, RubyPosition::Over);
    let b_under = make_box(RubyAlign::Center, RubyPosition::Under);

    assert!(b_start.ruby_start_x_pt < 0.01);
    assert!(b_center.ruby_start_x_pt > b_start.ruby_start_x_pt + 10.0);
    assert!(
        (b_around.ruby_start_x_pt - 0.0).abs() > 1.0,
        "space-around should indent from left edge"
    );
    assert!(
        b_between.ruby_start_x_pt < 0.01 && b_between.ruby_width_pt > b_start.ruby_width_pt + 20.0,
        "space-between should span full base width"
    );
    assert!(
        b_start.ruby_runs[0].y_offset_pt < 0.0,
        "over ruby must sit above baseline"
    );
    assert!(
        b_under.ruby_runs[0].y_offset_pt > 0.0,
        "under ruby must sit below baseline"
    );

    // Full HTML integration: verify over/under baseline_y, <rp> suppression, no `(rt)` fallback, mono-ruby.
    let html = r##"<!doctype html><html lang="ja"><head><meta charset="utf-8"><style>
        @page { size: A5; margin: 16mm; }
        p { font-size: 14pt; line-height: 1.9; }
        ruby.over { ruby-position: over; }
        ruby.under { ruby-position: under; ruby-align: center; }
        rt { color: #1e40af; }
    </style></head><body>
        <p><ruby class="over">漢字<rp>(</rp><rt>かんじ</rt><rp>)</rp></ruby></p>
        <p><ruby class="under">東京<rt>とうきょう</rt></ruby></p>
        <p><ruby>漢<rt>かん</rt>字<rt>じ</rt></ruby></p>
    </body></html>"##;

    let (tree, pdf) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    assert!(!pdf.is_empty());
    let text = page_all_text(&tree.pages[0]);
    assert!(
        !text.contains("(かんじ)") && !text.contains("(とうきょう)"),
        "horizontal ruby must not fall back to (rt) parens: {text}"
    );
    assert!(
        !text.contains('(') && !text.contains(')'),
        "<rp> fallback parens must be suppressed: {text}"
    );

    let runs = page_text_runs(&tree.pages[0]);
    let kanji_base = runs.iter().find(|r| r.0 == "漢字").expect("漢字 base run");
    let kanji_rt = runs
        .iter()
        .find(|r| r.0 == "かんじ")
        .expect("かんじ ruby run");
    assert!(
        kanji_rt.2 < kanji_base.2,
        "ruby-position: over must place rt above base (rt={}, base={})",
        kanji_rt.2,
        kanji_base.2
    );
    assert!(
        kanji_rt.3 < kanji_base.3,
        "rt font must be smaller than base"
    );

    let tokyo_base = runs.iter().find(|r| r.0 == "東京").expect("東京 base run");
    let tokyo_rt = runs
        .iter()
        .find(|r| r.0 == "とうきょう")
        .expect("とうきょう ruby run");
    assert!(
        tokyo_rt.2 > tokyo_base.2,
        "ruby-position: under must place rt below base (rt={}, base={})",
        tokyo_rt.2,
        tokyo_base.2
    );

    // Mono-ruby produces separate `漢`/`かん` and `字`/`じ` runs.
    let mono_k = runs.iter().find(|r| r.0 == "漢").expect("mono-ruby 漢");
    let mono_j = runs.iter().find(|r| r.0 == "字").expect("mono-ruby 字");
    assert!(mono_j.1 > mono_k.1, "mono-ruby 漢 must precede 字");
}

#[test]
fn phase15_end_to_end_showcase_pdf_and_visual_check() {
    let fonts = load_fonts();
    let html = r##"<!doctype html><html lang="ja"><head><meta charset="utf-8"><style>
        @counter-style jp-article {
            system: numeric;
            symbols: "0" "1" "2" "3" "4" "5" "6" "7" "8" "9";
            prefix: "第";
            suffix: "条 ";
        }
        @counter-style jp-circled {
            system: fixed 1;
            symbols: "①" "②" "③" "④" "⑤";
            fallback: decimal;
            suffix: " ";
        }
        @page {
            size: A5;
            margin: 16mm 15mm 16mm 15mm;
            @top-left { content: "CSS Paged Media Showcase"; font-size: 8pt; color: #64748b; }
            @top-right { content: string(sec-title); font-size: 8pt; color: #334155; }
            @bottom-center { content: "— " counter(page, hiragana) " —"; font-size: 8.5pt; color: #475569; }
        }
        body { font-family: "DejaVu Serif", sans-serif; font-size: 10.5pt; line-height: 1.7; }
        h1 { font-size: 16pt; margin-bottom: 6pt; color: #0f172a; }
        h2 {
            font-size: 12.5pt;
            margin-top: 12pt;
            margin-bottom: 4pt;
            counter-increment: sec;
            string-set: sec-title counter(sec, jp-circled) " " content(text);
            border-bottom: 0.75pt solid #cbd5e1;
            padding-bottom: 2pt;
        }
        h2::before { content: counter(sec, jp-circled) " "; color: #1d4ed8; }
        ol.articles li { list-style-type: jp-article; margin-bottom: 3pt; }
        ol.iroha li { list-style-type: hiragana-iroha; margin-bottom: 3pt; }
        a.xref::after {
            content: "「" target-text(attr(href url), content) "」（" target-counter(attr(href url), page) "頁）";
            color: #1d4ed8;
        }
        .ruby-over { ruby-position: over; }
        .ruby-under { ruby-position: under; }
        .ruby-start { ruby-align: start; }
        .ruby-center { ruby-align: center; }
        .ruby-around { ruby-align: space-around; }
        .ruby-between { ruby-align: space-between; }
        rt { color: #2563eb; }
        .page-break { break-before: page; }
        .card { border: 0.6pt solid #94a3b8; border-radius: 3pt; padding: 8pt 10pt; margin: 8pt 0; background: #f8fafc; }
    </style></head><body>
        <h1>第3段階 機能ショーケース</h1>
        <div class="card">
            <p>本資料では <code>@counter-style</code>、<code>target-text()</code>、および横書き2段ルビの組版結果を確認します。</p>
            <p>詳細規定は <a class="xref" href="#ruby-sec"></a> および <a class="xref" href="#ref-sec"></a> を参照してください。</p>
        </div>

        <h2 id="cs-sec">カスタムカウンタスタイル</h2>
        <ol class="articles">
            <li>本エンジンは純粋 Rust により決定的な PDF バイト列を生成する。</li>
            <li>すべてのカウンタ表記は CSS Counter Styles Level 3 に準拠する。</li>
            <li>余白ボックスおよび柱にも独自スタイルが適用される。</li>
        </ol>
        <ol class="iroha">
            <li>い・ろ・は・に・ほ の順による日本語箇条書き。</li>
            <li>長いマーカー幅にも本文インデントが自動追従する。</li>
        </ol>

        <div class="page-break"></div>

        <h2 id="ruby-sec">横書き2段ルビ</h2>
        <p style="line-height: 2.1;">
            標準配置（over）: <ruby class="ruby-over">漢字<rp>(</rp><rt>かんじ</rt><rp>)</rp></ruby>・
            <ruby class="ruby-over">組版<rt>くみはん</rt></ruby>・
            モノルビ: <ruby class="ruby-over">東<rt>とう</rt>京<rt>きょう</rt></ruby>
        </p>
        <p style="line-height: 2.1;">
            下付き配置（under）: <ruby class="ruby-under">日本語組版<rt>JLREQ</rt></ruby>
        </p>
        <p style="line-height: 2.1;">
            align 比較:
            <ruby class="ruby-start">国際連合<rt>UN</rt></ruby> /
            <ruby class="ruby-center">国際連合<rt>UN</rt></ruby> /
            <ruby class="ruby-around">国際連合<rt>UN</rt></ruby> /
            <ruby class="ruby-between">国際連合<rt>UN</rt></ruby>
        </p>

        <h2 id="ref-sec">相互参照の収束</h2>
        <p>前章 <a class="xref" href="#cs-sec"></a> で定義したスタイルと、本節の参照テキストはマルチパスで収束します。</p>
    </body></html>"##;

    let (tree1, pdf1) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let (_tree2, pdf2) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();

    assert_eq!(pdf1, pdf2, "showcase PDF must be byte-identical");
    assert_eq!(tree1.pages.len(), 2);
    assert!(tree1.convergence.converged);
    assert!(pdf1.starts_with(b"%PDF-"));

    dump_pdf_pngs("phase15_showcase", &pdf1);
}

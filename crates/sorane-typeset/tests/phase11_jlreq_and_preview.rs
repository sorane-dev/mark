// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 11 integration tests:
//! - JLREQ vertical consecutive punctuation compression (約物詰め) & CJK-Latin spacing (和欧間アキ)
//! - JLREQ vertical ruby alignment (`start`, `center`, `space-around`, `space-between`)
//! - Vertical `text-align: justify` aligning non-final column bottoms while keeping final lines natural
//! - End-to-end `sorane-preview` subprocess contract: piping standalone HTML to `sorane-typeset --from html - -o -`

use std::{fs, sync::Arc};

use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    inline::ColorRgba,
    pdf::PdfOptions,
    render_html_to_pdf,
    style::{HangingPunctuation, LineBreak, RubyAlign, RubyPosition, TextOrientation},
    vertical::{
        VerticalInlineItem, VerticalLayoutOptions, layout_vertical_items,
        layout_vertical_items_with_options,
    },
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

#[test]
fn jlreq_vertical_yakumono_compression_and_cjk_latin_spacing() {
    let fonts = load_ja_fonts();
    let fs = 12.0_f32;

    // 1. Consecutive punctuation pairs (`」「`, `」。`, `。「`, `「『`) compress downward advance.
    let compressed = layout_vertical_items(
        &[plain_v_text("「『あ』」「い」。「う」", fs)],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    let plain_same_len = layout_vertical_items(
        &[plain_v_text("あああああああああああ", fs)],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    assert_eq!(compressed.len(), 1);
    assert_eq!(plain_same_len.len(), 1);
    assert!(
        compressed[0].inline_size_pt < plain_same_len[0].inline_size_pt - fs * 1.2,
        "expected yakumono compression to save > 1.2em: compressed={} vs plain={}",
        compressed[0].inline_size_pt,
        plain_same_len[0].inline_size_pt
    );

    // 2. CJK-Latin boundaries (`日本語Rust組版`) insert positive 和欧間 spacing.
    let mixed = layout_vertical_items(
        &[plain_v_text("日本語Rust組版", fs)],
        400.0,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        &fonts,
    );
    assert_eq!(mixed.len(), 1);
    let runs = &mixed[0].runs;
    let ja_lead = runs.iter().find(|r| r.text == "日本語").unwrap();
    let latin = runs.iter().find(|r| r.text == "Rust").unwrap();
    let ja_trail = runs.iter().find(|r| r.text == "組版").unwrap();
    let gap_before = latin.inline_offset_pt - (ja_lead.inline_offset_pt + ja_lead.advance_pt);
    let gap_after = ja_trail.inline_offset_pt - (latin.inline_offset_pt + latin.advance_pt);
    assert!(
        gap_before >= fs * 0.15 && gap_after >= fs * 0.15,
        "expected positive 和欧間 spacing around 'Rust': before={gap_before}, after={gap_after}"
    );
}

#[test]
fn jlreq_vertical_ruby_space_around_and_space_between() {
    let fonts = load_ja_fonts();
    let make_ruby = |align: RubyAlign| {
        layout_vertical_items(
            &[VerticalInlineItem::Ruby {
                base: "東京都".to_owned(),
                ruby_text: "とう".to_owned(),
                font_size_pt: 12.0,
                bold: false,
                color: ColorRgba::BLACK,
                ruby_position: RubyPosition::Over,
                ruby_align: align,
                href: None,
            }],
            300.0,
            LineBreak::Strict,
            HangingPunctuation::AllowEnd,
            1.75,
            &fonts,
        )
    };
    let get_ruby_run = |lines: &[sorane_typeset::vertical::VerticalShapedLine]| {
        lines[0]
            .runs
            .iter()
            .find(|r| r.text == "とう")
            .expect("missing ruby run とう")
            .clone()
    };

    let r_start = get_ruby_run(&make_ruby(RubyAlign::Start));
    let r_center = get_ruby_run(&make_ruby(RubyAlign::Center));
    let r_around = get_ruby_run(&make_ruby(RubyAlign::SpaceAround));
    let r_between = get_ruby_run(&make_ruby(RubyAlign::SpaceBetween));

    assert!(r_start.inline_offset_pt < 0.01);
    assert!(
        r_between.inline_offset_pt < 0.01 && r_between.advance_pt > r_center.advance_pt + 10.0,
        "SpaceBetween should start at base top and stretch: between={r_between:?} center={r_center:?}"
    );
    assert!(
        r_around.inline_offset_pt < r_center.inline_offset_pt - 1.0
            && r_around.inline_offset_pt > 0.5
            && r_around.advance_pt > r_center.advance_pt + 4.0,
        "SpaceAround (1-2-1) should inset slightly from top and stretch: around={r_around:?} center={r_center:?}"
    );
}

#[test]
fn jlreq_vertical_justify_aligns_column_bottoms() {
    let fonts = load_ja_fonts();
    let sample = "あいうえおかきくけこ。「さしすせそ」たちつてとなにぬねのはひふへほ。「まみむめも」やゆよ。";
    let max_h = 120.0_f32;
    let lines = layout_vertical_items_with_options(
        &[plain_v_text(sample, 12.0)],
        max_h,
        LineBreak::Strict,
        HangingPunctuation::AllowEnd,
        1.75,
        VerticalLayoutOptions {
            first_line_indent_pt: 0.0,
            justify: true,
        },
        &fonts,
    );
    assert!(
        lines.len() >= 3,
        "expected >= 3 wrapped lines, got {}",
        lines.len()
    );
    for (idx, line) in lines[..lines.len() - 1].iter().enumerate() {
        assert!(
            line.inline_size_pt >= max_h - 4.0 && line.inline_size_pt <= max_h + 14.0,
            "justified non-final line {idx} should align near max_h={max_h}, got {}",
            line.inline_size_pt
        );
    }

    // End-to-end HTML/CSS vertical-rl justify renders valid PDF.
    let html = r#"<!doctype html><html lang="ja"><head><style>
@page { size: A5; margin: 18mm; }
html, body { writing-mode: vertical-rl; font-size: 11pt; }
p { text-align: justify; line-break: strict; hanging-punctuation: allow-end; }
</style></head><body>
<p>これは縦組み両端揃えと連続約物詰めの統合テストです。「こんにちは」。「さようなら」、和欧混在としてRustやPDFの組版品質を確認します。最後の行は短く残ります。</p>
</body></html>"#;
    let (_, pdf_bytes) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    rasterize_all_pages(&pdf_bytes);
}

#[cfg(feature = "cli")]
#[test]
fn sorane_typeset_cli_exports_preview_standalone_html_via_stdin_stdout() {
    use std::{
        io::Write,
        path::PathBuf,
        process::{Command, Stdio},
    };

    use sorane_mark::{
        FootnoteMode, HeadingIds, RenderOptions, StandaloneOptions, WritingMode, render_standalone,
    };

    let bin = PathBuf::from(env!("CARGO_BIN_EXE_sorane-typeset"));
    let md = "# Preview PDF 連携テスト\n\n{日本語|にほんご}と $E = mc^2$ の出力検証。";
    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        ..RenderOptions::default()
    };
    let standalone_opts = StandaloneOptions {
        page_size: Some("JIS-B5".to_owned()),
        writing_mode: WritingMode::Vertical,
        paged_footnotes_css: true,
        print_styles: true,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(md, &render_opts, None, &standalone_opts).unwrap();

    let run_cli = |input_html: &str| {
        let mut child = Command::new(&bin)
            .args([
                "--from",
                "html",
                "-",
                "-o",
                "-",
                "--font-regular",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "--font-bold",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "--font-mono",
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                "--font-cjk",
                "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
                "--title",
                "preview-export",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn sorane-typeset");
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(input_html.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "sorane-typeset failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stdout.starts_with(b"%PDF-"));
        output.stdout
    };

    let pdf_a = run_cli(&html);
    let pdf_b = run_cli(&html);
    assert_eq!(pdf_a, pdf_b, "stdin/stdout CLI PDF must be deterministic");
    rasterize_all_pages(&pdf_a);
}

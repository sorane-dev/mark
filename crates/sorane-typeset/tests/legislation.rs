// SPDX-License-Identifier: MIT OR Apache-2.0
use sorane_typeset::{
    font::{FontBundle, FontRole},
    inline::{ColorRgba, InlineLayoutOptions, InlineSpan, layout_inline_spans_with_break},
    ja::{is_inseparable_pair, is_kinsoku_no_end, is_kinsoku_no_start},
    style::{HangingPunctuation, LineBreak, TextOrientation},
    vertical::{VerticalInlineItem, VerticalLayoutOptions, layout_vertical_items_with_options},
};

fn fonts() -> FontBundle {
    let mut bundle = FontBundle::new();
    let bytes = [
        "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
        "/System/Library/Fonts/ヒラギノ明朝 ProN.ttc",
    ]
    .into_iter()
    .find_map(|p| std::fs::read(p).ok())
    .expect("IPA Gothic or Hiragino Mincho");
    bundle.add_font(FontRole::Regular, bytes, 0).unwrap();
    bundle
}

#[test]
fn amendment_underline_does_not_create_a_break() {
    let fonts = fonts();
    let plain = |s: &str| InlineSpan::plain(s.to_owned(), 12., false, false, ColorRgba::BLACK);
    let mut change = plain("日");
    change.underline = true;
    let spans = [plain("六十"), change, plain("。次")];
    let layout = |mode| {
        layout_inline_spans_with_break(&spans, 36.1, InlineLayoutOptions::default(), mode, &fonts)
    };
    let strict = layout(LineBreak::Strict);
    let text = |line: &sorane_typeset::inline::ShapedLine| {
        line.runs
            .iter()
            .map(|r| r.text.as_str())
            .collect::<String>()
    };
    assert_eq!(text(&strict[0]), "六十");
    assert_eq!(text(&strict[1]), "日。次");
    assert!(strict[1].runs[0].underline);
    assert!(!strict[1].runs[1].underline);
    assert_eq!(text(&layout(LineBreak::Anywhere)[0]), "六十日");
}

#[test]
fn article_label_occupies_first_line_margin_in_both_directions() {
    let fonts = fonts();
    let text = "第一条　甲乙丙丁戊己庚辛";
    let span = InlineSpan::plain(text.into(), 12., false, false, ColorRgba::BLACK);
    let lines = layout_inline_spans_with_break(
        &[span],
        48.1,
        InlineLayoutOptions {
            first_line_indent_pt: -48.,
            ..Default::default()
        },
        LineBreak::Strict,
        &fonts,
    );
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].runs[0].inline_offset_pt, -48.);
    assert_eq!(lines[1].runs[0].inline_offset_pt, 0.);
    let lines = layout_vertical_items_with_options(
        &[vertical(text)],
        48.1,
        LineBreak::Strict,
        HangingPunctuation::None,
        1.5,
        VerticalLayoutOptions {
            first_line_indent_pt: -48.,
            justify: false,
        },
        &fonts,
    );
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].runs[0].text, "第一条　甲乙丙丁");
    assert_eq!(lines[0].runs[0].inline_offset_pt, -48.);
    assert_eq!(lines[1].runs[0].inline_offset_pt, 0.);
}

fn vertical(text: &str) -> VerticalInlineItem {
    VerticalInlineItem::Text {
        text: text.into(),
        font_size_pt: 12.,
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
        letter_spacing_pt: 0.,
    }
}

#[test]
fn vertical_prohibited_boundaries() {
    assert!(is_kinsoku_no_start('ㇰ', LineBreak::Strict));
    assert!(!is_kinsoku_no_start('ㇰ', LineBreak::Normal));
    assert!(is_kinsoku_no_start('】', LineBreak::Loose));
    assert!(is_kinsoku_no_end('“'));
    assert!(is_inseparable_pair('１', '２'));
    let fonts = fonts();
    for (input, first) in [
        ("法律第１２号", "法律第"),
        ("甲乙丙丁。）次", "甲乙丙"),
        ("１２３４５６７８９", "１２３４"),
    ] {
        let lines = layout_vertical_items_with_options(
            &[vertical(input)],
            48.1,
            LineBreak::Strict,
            HangingPunctuation::AllowEnd,
            1.5,
            Default::default(),
            &fonts,
        );
        assert_eq!(lines[0].runs[0].text, first);
        assert!(lines.iter().all(|l| l.inline_size_pt <= 48.1));
        assert_eq!(
            lines
                .iter()
                .flat_map(|l| &l.runs)
                .map(|r| r.text.as_str())
                .collect::<String>(),
            input
        );
    }
}

#[test]
fn justification_preserves_punctuation_and_number_spacing() {
    use sorane_typeset::style::TextAlignLast;
    let fonts = fonts();
    let text = "第１２号。次";
    let spans = [InlineSpan::plain(
        text.into(),
        12.,
        false,
        false,
        ColorRgba::BLACK,
    )];
    let lines = layout_inline_spans_with_break(
        &spans,
        78.,
        InlineLayoutOptions {
            align_last: TextAlignLast::Justify,
            ..Default::default()
        },
        LineBreak::Strict,
        &fonts,
    );
    let widths: Vec<_> = lines[0]
        .runs
        .iter()
        .flat_map(|r| &r.glyphs)
        .map(|g| g.x_advance_pt)
        .collect();
    assert_eq!(widths, [14., 12., 14., 12., 14., 12.]);
    let columns = layout_vertical_items_with_options(
        &[vertical("第１２号。次条")],
        78.,
        LineBreak::Strict,
        HangingPunctuation::None,
        1.5,
        VerticalLayoutOptions {
            justify: true,
            ..Default::default()
        },
        &fonts,
    );
    let heights: Vec<_> = columns[0]
        .runs
        .iter()
        .flat_map(|r| &r.glyphs)
        .map(|g| -g.y_advance_pt)
        .collect();
    assert_eq!(heights, widths);
}

#[test]
fn vertical_comparison_pairs_and_continues_without_losing_text() {
    use sorane_typeset::{
        layout::{DrawItem, SemanticTag},
        render_html_to_pdf,
    };
    let fonts = fonts();
    let sample = include_str!("../../../examples/legislation/comparison.html");
    let render = |html: &str| {
        render_html_to_pdf(html, &[], &fonts, &Default::default())
            .unwrap()
            .0
    };
    let tree = render(sample);
    assert_eq!(tree.pages.len(), 1);
    let headers: Vec<_> = tree.pages[0]
        .items
        .iter()
        .filter_map(|item| match &item.item {
            DrawItem::TextRun {
                x,
                baseline_y,
                text,
                ..
            } if item.tag == SemanticTag::TableHeaderCell => Some((*x, *baseline_y, text.as_str())),
            _ => None,
        })
        .collect();
    assert_eq!(headers.len(), 2);
    assert_eq!((headers[0].2, headers[1].2), ("改正後", "改正前"));
    assert_eq!(headers[0].0, headers[1].0);
    assert!(headers[1].1 > headers[0].1 + 200.);
    let long = sample.replace("六時", &"甲".repeat(1100));
    let tree = render(&long);
    assert!(tree.pages.len() > 1);
    let text: String = tree
        .pages
        .iter()
        .flat_map(|page| &page.items)
        .filter_map(|item| match &item.item {
            DrawItem::TextRun { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(text.matches('甲').count(), 1100);
    assert_eq!(text.matches("五時").count(), 1);
    assert_eq!(text.matches("〔新設〕").count(), 1);
}

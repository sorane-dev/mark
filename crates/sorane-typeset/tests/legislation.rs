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
            } if matches!(
                item.tag,
                SemanticTag::StructuredTableCell(sorane_typeset::layout::TableCellTag {
                    header: true,
                    ..
                })
            ) =>
            {
                Some((*x, *baseline_y, text.as_str()))
            }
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
    for page in &tree.pages {
        if page.items.iter().any(|i| {
            matches!(
                i.tag,
                SemanticTag::StructuredTableCell(sorane_typeset::layout::TableCellTag {
                    header: false,
                    ..
                })
            )
        }) {
            assert_eq!(
                page.items
                    .iter()
                    .filter(|i| matches!(
                        i.tag,
                        SemanticTag::StructuredTableCell(sorane_typeset::layout::TableCellTag {
                            header: true,
                            ..
                        })
                    ))
                    .count(),
                2
            );
        }
    }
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

#[test]
fn strict_spacing_fits_before_wrapping() {
    let fonts = fonts();
    let layout = |s: &str, width| {
        layout_inline_spans_with_break(
            &[InlineSpan::plain(
                s.into(),
                12.,
                false,
                false,
                ColorRgba::BLACK,
            )],
            width,
            InlineLayoutOptions::default(),
            LineBreak::Strict,
            &fonts,
        )
    };
    let mixed = layout("和A文", 100.);
    let plain = layout("A", 100.);
    let base = 24. + plain[0].inline_size_pt;
    assert!((mixed[0].inline_size_pt - base - 6.).abs() < 0.01);
    let narrow = layout("和A文", base + 1.);
    assert_eq!(narrow.len(), 1);
    assert!((narrow[0].inline_size_pt - base - 1.).abs() < 0.01);
    let v = layout_vertical_items_with_options(
        &[vertical("日本。次")],
        30.,
        LineBreak::Strict,
        HangingPunctuation::None,
        1.5,
        Default::default(),
        &fonts,
    );
    assert_eq!(v[0].runs[0].text, "日本。");
    assert_eq!(v[0].inline_size_pt, 30.);
    assert_eq!(v[0].runs[0].glyphs.last().unwrap().y_advance_pt, -6.);
    assert_eq!(layout("日本。", 30.)[0].inline_size_pt, 30.);
    assert_eq!(layout("日本。", 29.).len(), 2);
    assert_eq!(layout("「甲」「乙」", 60.).len(), 1);
}

const SOURCE: &str = include_str!("../../../examples/legislation/amendment.law.json");

#[test]
fn manuscript_checks_replacements_and_escapes_literal_text() {
    use sorane_mark::{WritingMode::Vertical, legislation::render};
    let bill = render(SOURCE, Some("bill"), Vertical).unwrap();
    assert!(bill.contains("第十条第二項中「五時」を「六時」に改める。"));
    assert!(!bill.contains("<table"));
    let refs = render(SOURCE, Some("references"), Vertical).unwrap();
    assert!(refs.contains("三十日") && !refs.contains("六十日"));
    let marked = render(SOURCE, Some("comparison"), Vertical).unwrap();
    assert!(marked.contains("<u>六十日</u>") && marked.contains("<u>三十日</u>"));
    let escaped = render(&SOURCE.replace("資料公開法", "<script>"), None, Vertical).unwrap();
    assert!(!escaped.contains("<script>") && escaped.contains("&lt;script&gt;"));
    for bad in [
        SOURCE.replace("三十日", "六十日"),
        SOURCE.replace("午前九時", "午前五時"),
        SOURCE.replace("五時", ""),
        SOURCE.replace("第十条", "第九条"),
    ] {
        assert!(render(&bad, None, Vertical).is_err());
    }
}

#[test]
fn five_papers_have_distinct_pages_in_each_direction() {
    use sorane_mark::{WritingMode, legislation::render};
    use sorane_typeset::{
        layout::{DrawItem, SemanticTag, TableCellTag, paginate_document},
        prepare_document,
    };
    let fonts = fonts();
    for mode in [WritingMode::Horizontal, WritingMode::Vertical] {
        let html = render(SOURCE, None, mode).unwrap();
        let tree = paginate_document(&prepare_document(&html, &[]), &fonts).unwrap();
        assert_eq!(tree.pages.len(), 5);
        for (page, name) in
            tree.pages
                .iter()
                .zip(["要綱", "法律案", "理由", "新旧対照表", "参照条文"])
        {
            assert!(page.items.iter().any(|it|matches!(&it.item,DrawItem::TextRun{text,..} if it.tag==SemanticTag::Heading(1) && text.contains(name))),"{mode:?} {name}");
        }
        let page = &tree.pages[3];
        assert!(
            page.items.iter().any(|item| matches!(
                item.tag,
                SemanticTag::StructuredTableCell(TableCellTag { header: true, .. })
            )),
            "{mode:?} comparison table header"
        );
        let coords = |word: &str| {
            page.items
                .iter()
                .find_map(|it| match &it.item {
                    DrawItem::TextRun {
                        x,
                        baseline_y,
                        text,
                        ..
                    } if text.contains(word) => Some((*x, *baseline_y)),
                    _ => None,
                })
                .unwrap()
        };
        let a = coords("（公開期間）");
        let b = coords("資料の公開期間");
        match mode {
            WritingMode::Vertical => assert!(a.0 > b.0),
            WritingMode::Horizontal => assert!(a.1 < b.1),
        }
    }
}

#[test]
fn vertical_grid_advances_automatically_then_restarts_on_the_next_page() {
    use sorane_typeset::{
        layout::{DrawItem, paginate_document},
        prepare_document,
    };
    let html = format!(
        r#"<style>@page{{size:240pt 360pt;margin:20pt}}
        html{{writing-mode:vertical-rl}}
        body{{font-size:10pt;line-height:1.4;column-count:2;column-gap:20pt;column-rule:1pt solid black;
            --sorane-characters-per-line:8;--sorane-lines-per-column:10;orphans:1;widows:1;}}
        </style><p>{}</p>"#,
        "字".repeat(168)
    );
    let tree = paginate_document(&prepare_document(&html, &[]), &fonts()).unwrap();
    assert_eq!(tree.pages.len(), 2);
    let runs = |i: usize| {
        tree.pages[i]
            .items
            .iter()
            .filter_map(|it| match &it.item {
                DrawItem::TextRun {
                    x,
                    baseline_y,
                    text,
                    ..
                } => Some((*x, *baseline_y, text.chars().count())),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let first = runs(0);
    assert_eq!(first.len(), 20);
    assert!(first.iter().all(|v| v.2 == 8));
    assert_eq!(first[0], (210., 20., 8));
    assert_eq!(first[9], (30., 20., 8));
    assert_eq!(first[10], (210., 190., 8));
    assert_eq!(runs(1), vec![first[0]]);
    assert!(tree.pages[0].items.iter().any(|it| matches!(
        it.item,
        DrawItem::Line {
            y1: 180.,
            y2: 180.,
            ..
        }
    )));
}

#[test]
fn markdown_page_grid_drives_vertical_composition() {
    use sorane_mark::{StandaloneOptions, WritingMode, render_standalone};
    use sorane_typeset::{
        layout::{DrawItem, paginate_document},
        prepare_document,
    };
    let opts = StandaloneOptions {
        writing_mode: WritingMode::Vertical,
        columns: Some(2),
        column_separator: true,
        print_styles: true,
        include_title_page: false,
        ..Default::default()
    };
    let source = format!(
        "---\npage_grid:\n  chars_per_line: 8\n  lines_per_page: 10\n---\n\n{}",
        "文".repeat(128)
    );
    let html = render_standalone(&source, &Default::default(), None, &opts).unwrap();
    assert!(html.contains("--sorane-characters-per-line: 8;"));
    let doc = prepare_document(&html, &[]);
    let tree = paginate_document(&doc, &fonts()).unwrap();
    assert_eq!(tree.pages.len(), 1);
    let body: Vec<_> = tree.pages[0]
        .items
        .iter()
        .filter_map(|it| match &it.item {
            DrawItem::TextRun {
                baseline_y, text, ..
            } if text.contains('文') => Some((*baseline_y, text.chars().count())),
            _ => None,
        })
        .collect();
    assert_eq!(body.len(), 16, "{body:?}");
    assert!(body[10].0 > body[9].0 + 200.);
}

#[test]
fn vertical_numbers_keep_their_slot_and_amendment_line() {
    use sorane_typeset::{
        layout::{DrawItem, paginate_document},
        prepare_document,
    };
    let html = r#"<style>@page{size:300pt 500pt;margin:20pt}
    html{writing-mode:vertical-rl}
    body{font-size:12pt;text-combine-upright:digits}
    .long{text-combine-upright:DIGITS 4}
    .invalid{text-combine-upright:digits 5}
    .off{text-combine-upright:none}
    </style><p>第<u>12</u>条第3項第123号<span class="long">2026</span>年<span class="invalid">21</span>日<span class="off">25</span></p>"#;
    let tree = paginate_document(&prepare_document(html, &[]), &fonts()).unwrap();
    let items = &tree.pages[0].items;
    let runs = items
        .iter()
        .filter_map(|it| match &it.item {
            DrawItem::TextRun {
                text,
                rotation_deg,
                baseline_y,
                advance_pt,
                ..
            } => Some((text.as_str(), *rotation_deg, *baseline_y, *advance_pt)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        runs.iter().map(|r| r.0).collect::<String>(),
        "第12条第3項第123号2026年21日25"
    );
    assert!((runs[2].2 - runs[0].2 - 24.).abs() < 0.01, "{runs:?}");
    let numbers = runs
        .iter()
        .filter(|r| r.0.as_bytes()[0].is_ascii_digit())
        .collect::<Vec<_>>();
    assert_eq!(
        numbers.iter().map(|r| (r.0, r.1 == 0.)).collect::<Vec<_>>(),
        [
            ("12", true),
            ("3", true),
            ("123", false),
            ("2026", true),
            ("21", true),
            ("25", false)
        ]
    );
    assert!(numbers.iter().filter(|r| r.1 == 0.).all(|r| r.3 <= 12.01));
    assert!(items.iter().any(|it|matches!(it.item,DrawItem::Line{y1,y2,..} if (y1-32.).abs()<0.01 && (y2-44.).abs()<0.01)));
}

#[test]
fn vertical_paragraph_minima_apply_across_bands_and_pages() {
    use sorane_typeset::{
        layout::{DrawItem, paginate_document},
        prepare_document,
    };
    let fonts = fonts();
    let counts = |prefix: usize, lines: usize, css: &str| {
        let html = format!(
            r#"<style>@page{{size:240pt 360pt;margin:20pt}}
        html{{writing-mode:vertical-rl}}
        body{{font-size:10pt;column-count:2;column-gap:20pt;--sorane-characters-per-line:8;--sorane-lines-per-column:10;{css}}}
        </style>{}<p>{}</p>"#,
            "<p>前</p>".repeat(prefix),
            "字".repeat(lines * 8)
        );
        let tree = paginate_document(&prepare_document(&html, &[]), &fonts).unwrap();
        let mut bands = vec![0; tree.pages.len() * 2];
        for (i, page) in tree.pages.iter().enumerate() {
            for it in &page.items {
                if let DrawItem::TextRun {
                    text, baseline_y, ..
                } = &it.item
                    && text.contains('字')
                {
                    bands[2 * i + usize::from(*baseline_y > 180.)] += 1;
                }
            }
        }
        bands
    };
    assert_eq!(counts(0, 21, ""), [10, 9, 2, 0]);
    assert_eq!(counts(9, 4, ""), [0, 4]);
    assert_eq!(counts(9, 4, "orphans:1;widows:1;"), [1, 3]);
    assert_eq!(counts(0, 11, "widows:4;"), [7, 4]);
    assert_eq!(counts(0, 11, "orphans:15;widows:15;"), [10, 1]);
}

#[test]
fn vertical_spacing_recovers_quarter_spaces_before_wrapping() {
    use sorane_typeset::ja::vertical_yakumono_kerning_em as kern;
    for pair in [('。', '」'), ('、', '）'), ('」', '・'), ('・', '「')] {
        assert_eq!(kern(pair.0, pair.1), -0.5);
    }
    assert_eq!(kern('・', '」'), 0.);
    let fonts = fonts();
    let layout = |height| {
        layout_vertical_items_with_options(
            &[vertical("和A文")],
            height,
            LineBreak::Strict,
            HangingPunctuation::None,
            1.6,
            Default::default(),
            &fonts,
        )
    };
    let wide = layout(100.);
    let h = wide[0].inline_size_pt - 4.;
    let compact = layout(h);
    assert_eq!(compact.len(), 1);
    assert!((compact[0].inline_size_pt - h).abs() < 0.01);
    for pair in compact[0].runs.windows(2) {
        assert!(
            (pair[1].inline_offset_pt - pair[0].inline_offset_pt - pair[0].advance_pt - 1.).abs()
                < 0.01
        );
    }
    assert_eq!(layout(h - 3.).len(), 2);
}

#[test]
fn inline_notes_balance_without_splitting_ivs_or_losing_text() {
    let fonts = fonts();
    let note = |text: &str, h| {
        layout_vertical_items_with_options(
            &[VerticalInlineItem::Warichu {
                text: text.into(),
                font_size_pt: 12.,
                bold: false,
                color: ColorRgba::BLACK,
                href: None,
            }],
            h,
            LineBreak::Strict,
            HangingPunctuation::None,
            1.6,
            Default::default(),
            &fonts,
        )
    };
    let lines = note("葛\u{E0100}飾区民", 100.);
    assert_eq!(lines[0].runs[0].text, "葛\u{E0100}飾");
    assert_eq!(lines[0].runs[1].text, "区民");
    assert!(lines[0].runs[0].cross_offset_pt > 0. && lines[0].runs[1].cross_offset_pt < 0.);
    let lines = note("日本語。本文", 100.);
    assert_ne!(lines[0].runs[1].text.chars().next(), Some('。'));
    let long = "申出書".repeat(21);
    let lines = note(&long, 24.);
    assert!(lines.len() > 1 && lines.iter().all(|l| l.inline_size_pt <= 24.01));
    assert_eq!(
        lines
            .iter()
            .flat_map(|l| l.runs.iter())
            .map(|r| r.text.as_str())
            .collect::<String>(),
        long
    );
}

#[test]
fn annotations_and_merged_cells_keep_correspondence() {
    use sorane_typeset::{
        layout::{DrawItem, paginate_document},
        prepare_document,
    };
    let html = include_str!("../../../examples/legislation/annotations.html");
    let fonts = fonts();
    let tree = paginate_document(&prepare_document(html, &[]), &fonts).unwrap();
    let runs = tree.pages[0]
        .items
        .iter()
        .filter_map(|it| match &it.item {
            DrawItem::TextRun {
                text,
                x,
                baseline_y,
                font_size_pt,
                ..
            } => Some((text.as_str(), *x, *baseline_y, *font_size_pt)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let pos = |s: &str| runs.iter().find(|r| r.0 == s).unwrap();
    assert!(pos("えつ").2 < pos("らん").2);
    assert_eq!(
        runs.iter()
            .filter(|r| r.3 == 6. && r.0.chars().count() == 1)
            .count(),
        7
    );
    let rects = tree.pages[0]
        .items
        .iter()
        .filter_map(|it| match &it.item {
            DrawItem::Rect {
                rect,
                stroke: Some(_),
                ..
            } => Some(rect),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(rects.len(), 7);
    assert_eq!(rects[2].h, rects[0].h * 2.);
    assert_eq!(rects[3].w, rects[4].w);
    let long = html.replace("書面は窓口に提出する。", &"申".repeat(1400));
    let tree = paginate_document(&prepare_document(&long, &[]), &fonts).unwrap();
    assert!(tree.pages.len() > 1);
    let text = tree
        .pages
        .iter()
        .flat_map(|p| p.items.iter())
        .filter_map(|it| match &it.item {
            DrawItem::TextRun { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>();
    assert_eq!(text.matches('申').count(), 1402);
    assert_eq!(text.matches("第二条").count(), 2);
    assert_eq!(text.matches("改正案").count(), tree.pages.len());
}

#[test]
fn continuous_comparison_omits_internal_row_rules() {
    use sorane_typeset::{
        layout::{DrawItem, paginate_document},
        prepare_document,
    };
    let html = include_str!("../../../examples/legislation/continuous.html");
    let tree = paginate_document(&prepare_document(html, &[]), &fonts()).unwrap();
    let items = &tree.pages[0].items;
    assert_eq!(
        items
            .iter()
            .filter(|it| matches!(
                it.item,
                DrawItem::Rect {
                    stroke: Some(_),
                    ..
                }
            ))
            .count(),
        2
    );
    assert!(
        items
            .iter()
            .filter(|it| matches!(it.item,DrawItem::Line{y1,y2,..} if y1==y2))
            .count()
            >= 9
    );
}

#[test]
fn space_all_keeps_fullwidth_cells_across_spans_and_preserves_kinsoku() {
    use sorane_typeset::{
        layout::{DrawItem, paginate_document},
        prepare_document,
    };
    let fonts = fonts();
    let lines = |body: &str| {
        let html = format!(
            r#"<style>@page{{size:300pt 300pt;margin:20pt}}
            html{{writing-mode:vertical-rl;text-spacing-trim:space-all}}
            body{{font-size:12pt;line-break:strict;--sorane-characters-per-line:4}}
            .reset{{text-spacing-trim:normal}}
            </style>{body}"#
        );
        let tree = paginate_document(&prepare_document(&html, &[]), &fonts).unwrap();
        tree.pages[0]
            .items
            .iter()
            .filter_map(|it| match &it.item {
                DrawItem::TextRun {
                    text,
                    baseline_y,
                    advance_pt,
                    ..
                } => Some((text.clone(), *baseline_y, *advance_pt)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let full = lines("<p>（甲。）</p><p>（甲。<u>）</u></p>");
    assert_eq!(full[0].2, 48.);
    assert_eq!(full[2].1, 56.);
    let reset = lines("<p class='reset'>（甲。）</p>");
    assert_eq!(reset[0].2, 36.);
    let wrapped = lines("<p>第一条文。</p>");
    assert_eq!(wrapped[0].0, "第一条");
    assert_eq!(wrapped[1].0, "文。");
}

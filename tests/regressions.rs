// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, HashSet};

use serde_json::json;
use sorane_mark::{
    DiagnosticKind, Document, GlossaryTerm, InputDialect, MetadataFormat, RenderOptions,
    parse_metadata, render,
};

fn docs(source: &str) -> Document {
    render(source, &RenderOptions::default()).unwrap()
}

fn docs_with_dialect(source: &str, dialect: InputDialect) -> Document {
    render(
        source,
        &RenderOptions {
            dialect,
            ..RenderOptions::default()
        },
    )
    .unwrap()
}

fn markup(source: &str, expected: &[&str], forbidden: &[&str]) {
    let actual = docs(source).html;
    for text in expected {
        assert!(
            actual.contains(text),
            "missing {text:?}\nsource: {source:?}\nactual: {actual}"
        );
    }
    for text in forbidden {
        assert!(
            !actual.contains(text),
            "unexpected {text:?}\nsource: {source:?}\nactual: {actual}"
        );
    }
}

macro_rules! cases {
    ($($name:ident: $source:expr => $present:expr, $absent:expr;)*) => { $(
        #[test]
        fn $name() { markup($source, $present, $absent); }
    )* };
}

cases! {
    reference_links_keep_display_and_title: "[窓口][desk]\n\n[desk]: help.md#連絡 \"案内\"" =>
        &["href=\"help.html#%E9%80%A3%E7%B5%A1\" title=\"案内\">窓口</a>"], &[];
    relative_links_rewrite_before_query_and_fragment: "[手順](../how.md?mode=read#step) [先](#part.md)" =>
        &["href=\"../how.html?mode=read#step\"", "href=\"#part.md\""], &[];
    external_document_links_preserve_source_extension: "[x](https://example.com/a.md) [y](//example.com/b.md)" =>
        &["https://example.com/a.md", "//example.com/b.md"], &[];
    non_ascii_short_links_keep_utf8: "[x](語) [y](文字語) [z](𠮷.md)" =>
        &["href=\"%E8%AA%9E\"", "href=\"%E6%96%87%E5%AD%97%E8%AA%9E\"", "%F0%A0%AE%B7.html"], &[];
    image_preserves_alt_and_title: "![案内 **画像**](images/info.png \"参考\")" =>
        &["src=\"images/info.png\" alt=\"案内 画像\" title=\"参考\""], &[];
    task_list_keeps_check_state_and_nesting: "- [x] 受付\n  - [ ] 審査\n- 通常\n" =>
        &["<input disabled=\"\" type=\"checkbox\" checked=\"\"/>", "<input disabled=\"\" type=\"checkbox\"/>", "<li>通常</li>"], &[];
    aligned_table_escapes_and_formats_cells: "| 左 | 中央 | 右 |\n|:---|:---:|---:|\n| A | **B** | A & B |\n" =>
        &["<table>", "align=\"left\"", "align=\"center\"", "align=\"right\"", "<strong>B</strong>", "A &amp; B"], &[];
    table_cell_with_ruby_uses_escaped_pipe: "| 日本語 | 検索 |\n|---|---|\n| {窓口\\|まどぐち} | 普通 |\n" =>
        &["<ruby>窓口<rt>まどぐち</rt></ruby>"], &[];
    footnotes_keep_nested_blocks: "文書[^review]。\n\n[^review]: 第一段落。\n\n    第二段落。\n\n    - 条件 A\n    - 条件 B\n" =>
        &["href=\"#sorane-fn-1\"", "id=\"sorane-fn-1\"", "第一段落。", "<p>第二段落。</p>", "<li>条件 A</li>"], &[];
    named_case_and_repeated_footnotes: "同じ[^a]ともう一度[^A]。\n\n[^A]: 根拠。\n" =>
        &["href=\"#sorane-fn-1\"", "id=\"sorane-fn-1\"", "根拠。"], &["sorane-fn-2"];
    undefined_footnote_keeps_source: "参照[^missing]。" => &["参照[^missing]。"], &["footnote-reference"];
    japanese_ruby_inline: "{手続|てつづき}と{オンライン申請|おんらいんしんせい}。" =>
        &["<ruby>手続<rt>てつづき</rt></ruby>", "<ruby>オンライン申請<rt>おんらいんしんせい</rt></ruby>"], &[];
    implicit_ruby_preserves_surrounding_kana: "この{公的機関|こうてききかん}から。" =>
        &["この<ruby>公的機関<rt>こうてききかん</rt></ruby>から。"], &[];
    high_plane_kanji_and_ivs_are_part_of_ruby_base: "{𠮷󠄀野|よしの}" =>
        &["<ruby>𠮷󠄀野<rt>よしの</rt></ruby>"], &[];
    empty_ruby_does_not_eat_source: "{|読み} {漢字|} 漢字《》" => &["{|読み} {漢字|} 漢字《》"], &["<ruby>"];
    escaped_ruby_openers_stay_plain: "\\{漢字|かな} &#123;文字|もじ} 漢字《》" =>
        &["{漢字|かな} {文字|もじ} 漢字《》"], &["<ruby>"];
    literal_inline_code: "`{紙|かみ} [[term:a]] $x$ ==色==`" =>
        &["<code>{紙|かみ} [[term:a]] $x$ ==色==</code>"], &["<ruby>", "<math", "<mark>"];
    japanese_typography_with_ruby_and_code: "受付[重要]{.em}、[25]{.tcy}日、[必須]{.em}、{受付|うけつけ}。`[25]{.tcy}`" =>
        &["受付<span class=\"sorane-emphasis\">重要</span>", "<span class=\"sorane-tcy\">25</span>日", "<span class=\"sorane-emphasis\">必須</span>", "<ruby>受付<rt>うけつけ</rt></ruby>", "<code>[25]{.tcy}</code>"], &[];
    warichu_preserves_plain_and_code_spans: "資料（[図を含む]{.warichu}）と `[例]{.warichu}`" =>
        &["資料（<span class=\"sorane-warichu\">図を含む</span>）", "<code>[例]{.warichu}</code>"], &[];
    escaped_japanese_brackets_stay_plain: r"\[25]{.tcy} / &#91;24]{.tcy}" =>
        &["[25]{.tcy}", "[24]{.tcy}"], &["sorane-tcy"];
    inline_styles_and_double_tilde: "++下線++ と ==強調== と x^2^ と H~2~O と ~~旧~~。" =>
        &["<u>下線</u>", "<mark>強調</mark>", "x<sup>2</sup>", "H<sub>2</sub>O", "<del>旧</del>"], &[];
    escaped_inline_styles_stay_plain: "\\==色== x\\^2^ H\\~2~O \\~~消さない~~" =>
        &["==色==", "x^2^", "H~2~O", "~~消さない~~"], &["<mark>", "<sup>", "<sub>", "<del>"];
    canonical_warning_with_rich_body: ":::warning[提出前に確認]\n**締切**があります。\n\n- 事前に書類を用意する\n:::\n" =>
        &["<aside class=\"callout callout-warning\"", "<p class=\"callout-title\">提出前に確認</p>", "<strong>締切</strong>", "<li>事前に書類を用意する</li>"], &[];
    callout_without_custom_title: ":::note\n内容。\n:::\n" =>
        &["data-callout=\"note\"", ">Note</p>", "<p>内容。</p>"], &[];
    folded_tip_and_warning: ":::tip+[補足]\n詳細。\n:::\n\n:::warning-[非表示]\n詳細。\n:::\n" =>
        &["<details class=\"callout callout-tip\" data-callout=\"tip\" open>", "<summary>補足</summary>", "<details class=\"callout callout-warning\" data-callout=\"warning\">"], &[];
    normal_quote_is_unchanged: "> 普通の引用。\n\n> 本文の [!NOTE] はタイトルではない。\n" =>
        &["<blockquote>", "本文の [!NOTE]"], &["<aside", "<details"];
    callout_marker_does_not_cross_an_inline_span: "> [!NOTE] **題名\n> 続き**\n" =>
        &["<blockquote>", "<strong>題名\n続き</strong>"], &["<aside"];
    inline_and_block_math_render_mathml: "式は $x^2+1$。\n\n$$\n\\frac{1}{2}\n$$\n" =>
        &["<math", "<msup>", "display=\"block\"", "<mfrac>"], &["math-source"];
    formula_fences_accept_aliases: "```math\nx^2\n```\n\n```latex\n\\sqrt{2}\n```\n\n```tex\n\\frac{1}{3}\n```\n" =>
        &["<msup>", "<msqrt>", "<mfrac>"], &["language-math", "language-latex", "language-tex"];
    invalid_formula_keeps_source: "Bad $\\unknownCommand{x}$ and valid $x^2$." =>
        &["class=\"math-source\"", "\\unknownCommand{x}", "<msup>"], &[];
    unknown_and_invalid_fences_remain_inert: "```unknown-diagram\n<h1>見本</h1>\n```\n\n```bpmn-yaml\nprocess: demo\n```\n" =>
        &["language-unknown-diagram", "&lt;h1&gt;見本&lt;/h1&gt;", "language-bpmn-yaml", "process: demo"], &["<h1>見本"];
    raw_html_block_and_inline_are_escaped: "<div><script>hello()</script></div>\n\nA <img src=x onerror=alert(1)> B" =>
        &["&lt;script&gt;", "&lt;img"], &["<script>", "<img "];
    unsafe_link_and_image_keep_labels: "[入口](javascript:alert(1)) ![表示](data:text/html,x) [宛先](mailto:desk@example.org)" =>
        &["<span>入口</span>", "<span>表示</span>", "href=\"mailto:desk@example.org\""], &["href=\"javascript:", "<img "];
    unsafe_link_scheme_cannot_use_entities_or_case: "[入口](JaVaScRiPt&#58;alert(1)) [復号](java&#x09;script&#58;alert(1))" =>
        &["<span>入口</span>", "<span>復号</span>"], &["href="];
    arbitrary_heading_attributes_are_dropped: "## 題 {#ok .theme onclick=bad style=hide}" =>
        &["<h2 id=\"ok\">題</h2>"], &["onclick", "style=", "class="];
    unrelated_wikilinks_are_preserved_as_source: "別資料 [[手順#詳細|表示名]] を見る。" =>
        &["[[手順#詳細|表示名]]"], &["href="];
}

#[test]
fn heading_ids_remain_unique_with_repeated_and_explicit_ids() {
    let document = docs(
        "# 手順 {#手順}\n\n## 手順\n\n## 手順\n\n## 手順-2 {#手順-2}\n\n### {手順|てじゅん} A\n\n## 手順 {#手順}\n\n## 🍎\n\n## ###\n",
    );
    let ids: Vec<_> = document
        .headings
        .iter()
        .map(|heading| heading.id.as_str())
        .collect();
    assert_eq!(
        ids,
        [
            "手順",
            "手順-3",
            "手順-4",
            "手順-2",
            "手順-a",
            "手順-5",
            "section",
            "section-2"
        ]
    );
    assert_eq!(document.headings[4].text, "手順 A");
    for id in ids {
        assert_eq!(document.html.matches(&format!("id=\"{id}\"")).count(), 1);
    }
}

#[test]
fn footnote_namespace_does_not_collide_with_headings() {
    let document = docs("## Footnote {#sorane-fn-1}\n\n## Sorane fn 1\n\n元[^x]。\n\n[^x]: 注釈\n");
    assert_ne!(document.headings[0].id, "sorane-fn-1");
    assert_ne!(document.headings[1].id, "sorane-fn-1");
    assert_eq!(document.html.matches("id=\"sorane-fn-1\"").count(), 1);
}

fn glossary() -> RenderOptions {
    RenderOptions {
        glossary: BTreeMap::from([
            (
                "desk".into(),
                GlossaryTerm {
                    title: "受付窓口".into(),
                    href: "help.html#desk".into(),
                    description: Some("窓口の案内 & 注意".into()),
                },
            ),
            (
                "bad".into(),
                GlossaryTerm {
                    title: "注意".into(),
                    href: "javascript:alert(1)".into(),
                    description: None,
                },
            ),
        ]),
        ..RenderOptions::default()
    }
}

#[test]
fn glossary_resolves_labels_and_reports_unknown_terms_in_order() {
    let input = "## [[term:desk]]\n\n[[term:desk|案内]] [[term:missing|未登録]] [[term:bad]]。";
    let document = render(input, &glossary()).unwrap();
    assert_eq!(document.headings[0].text, "受付窓口");
    assert!(
        document
            .html
            .contains("href=\"help.html#desk\" title=\"窓口の案内 &amp; 注意\">案内</a>")
    );
    assert!(
        document
            .html
            .contains("data-sorane-term=\"missing\">未登録</span>")
    );
    assert!(!document.html.contains("javascript:"));
    assert_eq!(
        document
            .diagnostics
            .iter()
            .map(|item| (item.kind, item.offset))
            .collect::<Vec<_>>(),
        [
            (
                DiagnosticKind::UnknownTerm,
                input.find("[[term:missing").unwrap()
            ),
            (DiagnosticKind::UnsafeUrl, input.find("[[term:bad").unwrap()),
        ]
    );
}

#[test]
fn table_glossary_pothole_is_supported() {
    let document = render("| 項目 |\n| --- |\n| [[term:desk\\|案内]] |", &glossary()).unwrap();
    assert!(document.html.contains("data-sorane-term=\"desk\""));
    assert!(document.html.contains(">案内</a>"));
}

#[test]
fn source_offsets_include_bom_crlf_and_metadata() {
    let source = "\u{feff}---\r\ntitle: 日本語\r\n---\r\n\r\n[[term:unknown]] $\\unknown{x}$";
    let document = docs(source);
    assert_eq!(document.metadata.unwrap().values["title"], "日本語");
    assert_eq!(
        document.diagnostics[0].offset,
        source.find("[[term").unwrap()
    );
    assert_eq!(document.diagnostics[1].offset, source.find('$').unwrap());
}

#[test]
fn diagram_and_code_fences_retain_source() {
    let source = "```mermaid alt=\"受付\"\nflowchart LR\n  A --> B\n```\n\n~~~yaml\ntitle: '{紙|かみ}'\n~~~\n\n```toml\ntitle = '資料'\n```\n\n    {紙|かみ}\n";
    let document = docs(source);
    assert_eq!(document.fences.len(), 3);
    assert_eq!(document.fences[0].language, "mermaid");
    assert_eq!(document.fences[0].info, "mermaid alt=\"受付\"");
    assert_eq!(document.fences[0].source, "flowchart LR\n  A --> B\n");
    assert_eq!(document.fences[1].source, "title: '{紙|かみ}'\n");
    assert_eq!(document.fences[2].language, "toml");
    assert!(!document.html.contains("<ruby>"));
}

#[test]
fn yaml_and_toml_agree_on_shared_types() {
    let yaml = "title: 様式\nenabled: true\ntags: [国, 自治体]\nlimits:\n  max: 12\n  ratio: 0.5\n";
    let toml = "title = '様式'\nenabled = true\ntags = ['国', '自治体']\n[limits]\nmax = 12\nratio = 0.5\n";
    let yaml = parse_metadata(yaml, MetadataFormat::Yaml).unwrap();
    let toml = parse_metadata(toml, MetadataFormat::Toml).unwrap();
    assert_eq!(yaml.values, toml.values);
    assert_eq!(yaml.values["limits"], json!({"max": 12, "ratio": 0.5}));
}

#[test]
fn toml_dates_arrays_and_multiline_strings_are_structured() {
    let source = "+++\ntitle = '''申請\nの案内'''\npublished = 2026-12-12\n[[rows]]\nid = 1\n[[rows]]\nid = 2\n+++\n\n本文。";
    let document = docs(source);
    let metadata = document.metadata.unwrap();
    assert_eq!(metadata.format, MetadataFormat::Toml);
    assert_eq!(metadata.values["published"], "2026-12-12");
    assert_eq!(metadata.values["title"], "申請\nの案内");
    assert_eq!(metadata.values["rows"], json!([{ "id": 1 }, { "id": 2 }]));
    assert_eq!(document.html, "<p>本文。</p>\n");
}

#[test]
fn malformed_and_ambiguous_metadata_fails_without_rendering_body() {
    let forbidden_yaml = [
        "same: 1\nsame: 2",
        "a: &anchor [a]\nb: *anchor",
        "a: !custom [secret]",
        "<<: {id: 1}",
        "[a, b]",
        "a: [",
        "a: 1\n---\nb: 2",
    ];
    for source in forbidden_yaml {
        assert!(
            parse_metadata(source, MetadataFormat::Yaml).is_err(),
            "accepted {source:?}"
        );
    }
    for source in ["x = 1\nx = 2", "x = inf", "x = nan", "x = ["] {
        assert!(
            parse_metadata(source, MetadataFormat::Toml).is_err(),
            "accepted {source:?}"
        );
    }
    assert!(render("+++\nwrong syntax\n+++\n\n本文", &RenderOptions::default()).is_err());
}

#[test]
fn empty_or_unclosed_metadata_does_not_consume_document() {
    assert_eq!(docs("---\n---").metadata.unwrap().values.len(), 0);
    assert_eq!(docs("+++\n+++").metadata.unwrap().values.len(), 0);
    let document = docs("---\n\n## 見出し\n\n+++\n");
    assert!(document.metadata.is_none());
    assert!(document.html.contains("<hr />"));
    assert!(document.html.contains("+++"));
    assert_eq!(docs("").html, "");
}

#[test]
fn generated_mixed_inputs_render_deterministically_with_unique_heading_ids() {
    let atoms = [
        "A",
        "𠮷",
        "\n",
        "\r\n",
        "\0",
        " ",
        "- ",
        "````\n",
        "# ",
        " [!TIP]- ",
        " > ",
        " $x$ ",
        "{紙|し}",
        "[[term:desk]]",
        "**",
        "~~",
        "[",
        "]",
        " **",
        " &lt; ",
        "\\",
        "<script>",
        "{#dup}",
        "[^a]",
        "|",
    ];
    let mut seed = 754_762_u32;
    for _ in 0..1_024 {
        let mut input = String::new();
        for _ in 0..64 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            input.push_str(atoms[(seed >> 16) as usize % atoms.len()]);
        }
        let result = render(&input, &glossary());
        assert_eq!(result, render(&input, &glossary()), "input: {input:?}");
        if let Ok(document) = result {
            assert_eq!(
                document.headings.len(),
                document
                    .headings
                    .iter()
                    .map(|heading| &heading.id)
                    .collect::<HashSet<_>>()
                    .len()
            );
            assert!(!document.html.contains("<script>"));
        }
    }
}

#[test]
fn custom_callout_definitions_work_from_both_metadata_formats() {
    let body = "\n:::note\n対象。\n:::\n\n:::note-[個別の題名]\n内容。\n:::\n";
    let yaml = "---\nx-ibis-blocks:\n  note: {title: 資料を参照, tone: important}\n---\n";
    let toml = "+++\n[x-ibis-blocks.note]\ntitle = '資料を参照'\ntone = 'important'\n+++\n";
    let expected = [
        "class=\"callout callout-important\" data-callout=\"note\"",
        ">資料を参照</p>",
        "<summary>個別の題名</summary>",
    ];
    markup(&format!("{yaml}{body}"), &expected, &[]);
    markup(&format!("{toml}{body}"), &expected, &[]);
}

#[test]
fn aozora_and_gfm_alerts_dialects_translate_to_canonical_v2() {
    let aozora = docs_with_dialect(
        "この公的機関《こうてききかん》の𠮷󠄀野《よしの》と｜オンライン申請《おんらいんしんせい》は受付《《重要》》。",
        InputDialect::Aozora,
    );
    for expected in [
        "<ruby>公的機関<rt>こうてききかん</rt></ruby>",
        "<ruby>𠮷󠄀野<rt>よしの</rt></ruby>",
        "<ruby>オンライン申請<rt>おんらいんしんせい</rt></ruby>",
        "<span class=\"sorane-emphasis\">重要</span>",
    ] {
        assert!(
            aozora.html.contains(expected),
            "missing {expected:?}\n{}",
            aozora.html
        );
    }

    let gfm = docs_with_dialect(
        "> [!WARNING] 提出前に確認\n> **締切**があります。\n\n> [!NOTE]\n> 内容。\n\n> [!hint]+ 補足\n> 詳細。\n\n> [!attention]- 非表示\n> 詳細。\n\n> [!LOCAL] 窓口案内\n> 受付時間。\n",
        InputDialect::GfmAlerts,
    );
    for expected in [
        "<aside class=\"callout callout-warning\"",
        "<p class=\"callout-title\">提出前に確認</p>",
        "<strong>締切</strong>",
        "data-callout=\"note\"",
        "<details class=\"callout callout-tip\" data-callout=\"tip\" open>",
        "<summary>補足</summary>",
        "<details class=\"callout callout-warning\" data-callout=\"warning\">",
        "<p class=\"callout-title\">窓口案内</p>",
    ] {
        assert!(
            gfm.html.contains(expected),
            "missing {expected:?}\n{}",
            gfm.html
        );
    }
}

#[test]
fn glossary_cannot_create_a_nested_anchor() {
    let document = render(
        "[公開先 [[term:desk]]](another.md) \\[[term:desk]]",
        &glossary(),
    )
    .unwrap();
    assert_eq!(document.html.matches("<a ").count(), 1);
    assert_eq!(document.html.matches("[[term:desk]]").count(), 2);
}

#[test]
fn math_urls_cannot_bypass_the_link_policy() {
    let document = docs(r"$\text{\href{javascript:alert(1)}{bad}}$ and $x^2$.");
    assert!(document.html.contains("<msup>"));
    assert!(!document.html.contains("href=\"javascript:"));
}

#[test]
fn footnotes_number_by_first_use_and_link_back_to_each_reference() {
    let document = docs(
        "[^defined-first]: 二つ目の注記。\n\n[^a]: 最初の注記。\n\n利用[^a] と[^defined-first]、再掲[^A]。\n",
    );
    let html = document.html;
    for (number, reference) in [(1, 1), (1, 2), (2, 1)] {
        let id = format!("sorane-fnref-{number}-{reference}");
        assert!(
            html.contains(&format!(
                "href=\"#sorane-fn-{number}\" id=\"{id}\" role=\"doc-noteref\">{number}</a>"
            )),
            "{id}\n{html}"
        );
        assert!(
            html.contains(&format!("class=\"footnote-backref\" href=\"#{id}\"")),
            "missing backlink for {id}\n{html}"
        );
    }
    assert_eq!(html.matches("role=\"doc-footnote\"").count(), 2);
}

#[test]
fn duplicate_footnote_definitions_preserve_text_without_duplicating_targets() {
    let source = "参照[^p]。\n\n[^p]: 最初の出典。\n\n[^P]: 重複した出典。\n";
    let document = docs(source);
    assert_eq!(document.html.matches("id=\"sorane-fn-1\"").count(), 1);
    assert_eq!(
        document.html.matches("class=\"footnote-backref\"").count(),
        1
    );
    assert!(document.html.contains("重複した出典。"));
    assert_eq!(
        document.diagnostics[0].kind,
        DiagnosticKind::DuplicateFootnote
    );
    assert_eq!(
        document.diagnostics[0].offset,
        source.find("[^P]:").unwrap()
    );
}

#[test]
fn long_escape_runs_do_not_lose_following_ruby() {
    let source = format!("{}{{紙|かみ}}", "\\".repeat(65_536));
    let output = docs(&source).html;
    assert!((output.len() - 32_768) < 100);
    assert!(output.ends_with("<ruby>紙<rt>かみ</rt></ruby></p>\n"));
}

#[test]
fn footnotes_link_back_to_every_rendered_reference_including_callout_title() {
    let source =
        "[^n]: 出典。\n\n:::note[注記[^n]付きの題]\n普通の本文。\n:::\n\n文中の参照[^n]。\n";
    let html = docs(source).html;
    assert_eq!(html.matches("id=\"sorane-fnref-1-1\"").count(), 1);
    assert_eq!(html.matches("href=\"#sorane-fnref-1-1\"").count(), 1);
    assert_eq!(html.matches("id=\"sorane-fnref-1-2\"").count(), 1);
    assert_eq!(html.matches("href=\"#sorane-fnref-1-2\"").count(), 1);
}

#[test]
fn yaml_core_scalars_match_sites_metadata() {
    let source = include_str!("fixtures/sites-core.yaml");
    let metadata = parse_metadata(source, MetadataFormat::Yaml).unwrap();
    assert_eq!(
        metadata.values["build"]["blog"],
        json!({
            "archives": true, "tags": false, "featured_mode": "off", "index_archive_limit": 3
        })
    );
    assert_eq!(
        metadata.values["publication"],
        json!({
            "declared": "yes", "pending": "no", "default_switch": "ON", "changed": "2026-12-12"
        })
    );
    let document = docs(&format!("---\n{source}---\n## 本文\n"));
    assert_eq!(document.metadata.unwrap(), metadata);
    assert!(document.html.contains("<h2 id=\"本文\">本文</h2>"));
}

#[test]
fn invalid_indentation_is_rejected_before_rendering_body() {
    for yaml in [
        "flow: [a,\nb, c]\n",
        "value: 'first\n  second\nthird'\n",
        "note: 'first\n\tsecond'\n",
    ] {
        assert!(
            parse_metadata(yaml, MetadataFormat::Yaml).is_err(),
            "accepted {yaml:?}"
        );
        assert!(
            render(
                &format!("---\n{yaml}---\n## Body"),
                &RenderOptions::default()
            )
            .is_err()
        );
    }
}

#[test]
fn toml_delimiter_inside_multiline_values_is_literal() {
    let source = include_str!("fixtures/toml-multiline.md");
    let basic = "最初の行\n+++\n引用符 \"\"\" と最後の行\n";
    let literal = "原文そのまま\n+++\n末尾\n";
    for (input, eol) in [
        (source.to_owned(), "\n"),
        (format!("\u{feff}{}", source.replace('\n', "\r\n")), "\r\n"),
    ] {
        let document = docs(&input);
        let meta = document.metadata.unwrap();
        assert_eq!(meta.values["basic"], basic.replace('\n', eol));
        assert_eq!(meta.values["literal"], literal.replace('\n', eol));
        assert_eq!(meta.values["updated"], "2026-12-12");
        assert_eq!(document.headings[0].id, "body");
        assert!(!document.html.contains("原文そのまま"));
    }
}

#[test]
fn unterminated_toml_multiline_metadata_never_becomes_body() {
    let draft = "+++\ntitle = \"\"\"This value is unfinished\n+++\n## Article\n";
    let error = render(draft, &RenderOptions::default()).unwrap_err();
    assert_eq!(error.format, MetadataFormat::Toml);
    assert_eq!(
        error.message,
        "expected a closing delimiter outside the multiline value"
    );
}

#[test]
fn toc_placeholder_text_is_never_substituted_and_escaped_wiki_image_stays_literal() {
    let mut options = RenderOptions::default();
    options
        .image_links
        .insert("images/chart.png".into(), "/chart.png".into());
    let source = concat!(
        ":::toc\n\n# 見出し\n\n本文 <!--SORANE-TOC-0--> `<!--SORANE-TOC-0-->`\n\n",
        "\\![[images/chart.png]]\n\n",
        "```sorane-myst-figure\n:src: img.png\n```\n\n",
        "```sorane-myst-math\nx^2\n```\n",
    );
    let doc = render(source, &options).unwrap();
    assert_eq!(
        doc.html
            .matches(r#"<nav class="table-of-contents""#)
            .count(),
        1
    );
    assert!(doc.html.contains("&lt;!--SORANE-TOC-0--&gt;"));
    assert!(doc.html.contains("![[images/chart.png]]"));
    assert!(!doc.html.contains("<img"));
    assert!(
        doc.html
            .contains(r#"<pre><code class="language-sorane-myst-figure">"#)
    );
    assert!(
        doc.html
            .contains(r#"<pre><code class="language-sorane-myst-math">"#)
    );
}

#[test]
fn leading_legacy_bibliography_never_exposes_raw_metadata() {
    let bib_source = concat!(
        "\n\n```word-bibliography\n",
        "<b:Sources xmlns:b=\"http://schemas.openxmlformats.org/officeDocument/2006/bibliography\">",
        "<b:Source><b:Tag>Ref1</b:Tag><b:Title>書名</b:Title></b:Source></b:Sources>\n",
        "```\n\n引用 {{cite:Ref1}}\n",
    );
    let bib = docs(bib_source);
    assert!(!bib.html.contains("language-word-bibliography"));
    assert!(!bib.html.contains("b:Sources"));
    assert!(bib.fences[0].source.contains("書名"));
    if cfg!(feature = "legacy-word-bibliography") {
        assert!(bib.diagnostics.is_empty());
        assert!(bib.html.contains(r##"href="#sorane-bib-Ref1">1</a>"##));
        assert!(bib.html.contains(r#"id="sorane-bib-Ref1">書名</li>"#));
    } else {
        assert_eq!(bib.diagnostics.len(), 1);
        assert_eq!(bib.diagnostics[0].kind, DiagnosticKind::InvalidBibliography);
        assert_eq!(bib.diagnostics[0].offset, 2);
        assert!(!bib.html.contains("書名"));
        assert!(bib.html.contains("{{cite:Ref1}}"));
    }
}

#[test]
fn unsafe_note_links_wiki_images_and_figures_are_blocked() {
    let mut options = RenderOptions::default();
    options.note_links.insert(
        "bad".into(),
        sorane_mark::NoteLink {
            href: "javascript:alert(1)".into(),
            headings: BTreeMap::new(),
        },
    );
    options
        .image_links
        .insert("bad.png".into(), "javascript:alert(1)".into());
    options
        .image_links
        .insert("fig.png".into(), "javascript:alert(1)".into());

    let mut auto_options = options.clone();
    auto_options.dialect = InputDialect::Auto;

    let note_src = "Link [[bad]]";
    let note_doc = render(note_src, &auto_options).unwrap();
    assert!(!note_doc.html.contains("javascript:"));
    assert!(!note_doc.html.contains(r#"href="bad.html""#));

    let img_src = "Img ![[bad.png]]";
    let img_doc = render(img_src, &auto_options).unwrap();
    assert!(!img_doc.html.contains("javascript:"));
    assert!(!img_doc.html.contains("<img"));

    let fig_src = ":::figure fig.png\n:::\n";
    let fig_doc = render(fig_src, &options).unwrap();
    assert_eq!(fig_doc.diagnostics.len(), 1);
    assert_eq!(fig_doc.diagnostics[0].kind, DiagnosticKind::UnsafeUrl);
    assert!(fig_doc.html.contains(r#"src="fig.png""#));
    assert!(!fig_doc.html.contains("javascript:"));
}

#[test]
fn references_and_citations_preserve_nested_links_and_text_events_and_reject_reserved_ids() {
    let source = concat!(
        "```csl-json preview\n",
        r#"[{"id":"Ref1","type":"book","title":"参考資料"}]"#,
        "\n",
        "```\n\n",
        "## 見出し {#intro}\n\n",
        "図 {{seq:figure}} {#intro}\n\n",
        "図 {{seq:figure}} {#fig1}\n\n",
        "本文 {{ref:intro}} と {{ref:fig1}} と {{cite:Ref1}} と [![alt](https://example.org/a.png)](https://example.org) {{ref:fig1}}\n",
    );
    let doc = docs(source);
    assert!(
        doc.html
            .contains(r#"<span class="unresolved-reference">{{ref:intro}}</span>"#),
        "{}",
        doc.html
    );
    assert_eq!(
        doc.html.matches(r##"<a href="#fig1">2</a>"##).count(),
        2,
        "{}",
        doc.html
    );
    if cfg!(feature = "references") {
        assert!(
            doc.html.contains(r##"<a href="#sorane-bib-Ref1">1</a>"##),
            "{}",
            doc.html
        );
    } else {
        assert!(doc.html.contains("{{cite:Ref1}}"));
    }
    assert!(
        doc.html.contains(r#"<a href="https://example.org"><img"#),
        "{}",
        doc.html
    );
}

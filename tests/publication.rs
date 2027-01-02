// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{DiagnosticKind, InputDialect, RenderOptions, render};

#[test]
fn publication_links_and_table_merges_preserve_content_and_targets() {
    let document = render(
        include_str!("fixtures/compatibility/publication.md"),
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(document.diagnostics.is_empty());
    assert_eq!(
        document
            .headings
            .iter()
            .map(|heading| heading.id.as_str())
            .collect::<Vec<_>>(),
        ["review-2", "review", "explicit", "duplicate", "duplicate-2"],
    );
    let html = document.html;
    for expected in [
        r##"<a href="#review">手続の案内</a>"##,
        r##"<a href="#review">手順</a>"##,
        r##"<a href="#explicit">明示 ID</a>"##,
        "{ref}<code>保留 &lt;missing&gt;</code>",
        "[[#存在しない]]",
        "[[#申請の 流れ]]、![[#申請の 流れ]]、<code>[[#申請の 流れ]]</code>",
        r#"<th align="left" colspan="2">申請区分"#,
        r#"<td align="left" colspan="2" rowspan="3">国内"#,
        r#"<td align="left">セルの値は保持</td>"#,
        r#"<td align="left">空でない"#,
        "&lt;!-- colspan:2 --&gt;",
    ] {
        assert!(html.contains(expected), "missing {expected:?}\n{html}");
    }
    assert_eq!(html.matches("rowspan=").count(), 1);
    assert_eq!(html.matches("colspan=").count(), 2);
}

#[test]
fn directives_notebook_links_and_nested_tables_preserve_publication_semantics() {
    let options = serde_json::from_str(include_str!("fixtures/options.json")).unwrap();
    let document = render(
        include_str!("fixtures/compatibility/extended-publication.md"),
        &options,
    )
    .unwrap();
    assert!(
        document.diagnostics.is_empty(),
        "{:?}",
        document.diagnostics
    );
    let figure = document
        .fences
        .iter()
        .find(|fence| fence.language == "{figure}")
        .unwrap();
    assert_eq!(figure.info, "{figure} images/chart.png");
    assert!(figure.source.starts_with(":alt: 媒体別の内訳\n"));
    let html = document.html;
    for expected in [
        r##"<a href="#fig_total">集計図</a>"##,
        r##"<a href="#eq_total">合計の式</a>"##,
        r#"<a href="/notes/review/#review">詳細を開く</a>"#,
        r#"<a href="/notes/review/#review">表から参照</a>"#,
        r#"<a href="/notes/review/">旧名で開く</a>"#,
        r#"<img src="/assets/chart.png" alt="chart.png" />"#,
        r#"<figure id="fig_total" class="myst-align-center">"#,
        r#"alt="媒体別の内訳" width="302"><figcaption><p>媒体別の<strong>内訳</strong>。"#,
        r#"id="eq_total"><math display="block"><msup>"#,
        r#"data-callout="note""#,
        r#"data-callout="tip""#,
        r#"<p class="callout-title">提出前に確認</p>"#,
        "<li>受付番号</li>",
        r#"<code class="language-text">![[images/chart.png]]"#,
        "紙と電子<br><table>",
        "<th>媒体</th>",
        "<th>中間</th>",
        "<th>内側</th>",
        "<td>最深部</td>",
        "<br>計12件</td>",
        "&lt;!-- nested-table: 表ではない --&gt;",
        r#"<table><tbody><tr><th scope="col" rowspan="3">区分"#,
    ] {
        assert!(html.contains(expected), "missing {expected:?}\n{html}");
    }
    assert_eq!(html.matches("<table>").count(), 6);
}

#[test]
fn legacy_v1_dialect_translates_retired_publication_syntax_to_pure_markdown() {
    let mut options: RenderOptions =
        serde_json::from_str(include_str!("fixtures/options.json")).unwrap();
    options.dialect = InputDialect::LegacyV1;
    let source = concat!(
        "[TOC]\n\n",
        "{ref}`集計図 <fig_total>`、[[資料/手順#確認手順|詳細を開く]]、[[旧手順|旧名で開く]]。\n\n",
        "![[images/chart.png|120x80]] \\![[images/chart.png]]\n\n",
        "(sec_one)=\n## 見出し\n\n",
        ":::{figure} images/chart.png\n:alt: 内訳\n:label: fig_total\n\n説明\n:::\n\n",
        "```{math}\n:label: eq_one\n\nx^2\n```\n",
    );
    let doc = render(source, &options).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    let html = doc.html;
    for expected in [
        r#"<nav class="table-of-contents""#,
        r##"<a href="#fig_total">集計図</a>"##,
        r#"<a href="/notes/review/#review">詳細を開く</a>"#,
        r#"<a href="/notes/review/">旧名で開く</a>"#,
        r#"<img src="/assets/chart.png" alt="" />"#,
        "![[images/chart.png]]",
        r#"id="sec_one""#,
        r#"<figure id="fig_total""#,
        r#"id="eq_one"><math display="block"><msup>"#,
    ] {
        assert!(html.contains(expected), "missing {expected:?}\n{html}");
    }
    // Pure Markdown pre-translation never injects raw HTML width/height attributes for Obsidian embeds.
    assert!(!html.contains(r#"width="120""#), "{html}");
    assert!(!html.contains(r#"height="80""#), "{html}");
}

#[test]
fn normalization_keeps_original_error_offsets_and_duplicate_labels_inert() {
    let source = concat!(
        "\u{feff}---\r\ntitle: 表示\r\n---\r\n\r\n",
        "{ref}`重複 <same>`\r\n\r\n",
        ":::note[日本語]\r\n\r\n",
        "```mermaid\r\nnot a diagram\r\n```\r\n",
        ":::\r\n\r\n",
        "## 見出し {#same}\r\n\r\n",
        ":::math\r\n:label: same\r\n\r\nx^2\r\n:::\r\n",
        "\r\n````text\r\n:::math\r\nx^2\r\n:::\r\n````\r\n",
    );
    let document = render(source, &RenderOptions::default()).unwrap();
    assert!(
        document
            .html
            .contains("{ref}<code>重複 &lt;same&gt;</code>")
    );
    assert!(document.html.contains("id=\"same-2\""));
    assert!(document.html.contains(":::math\nx^2\n:::"));
    if cfg!(feature = "diagrams") {
        assert_eq!(document.diagnostics.len(), 1);
        assert_eq!(document.diagnostics[0].kind, DiagnosticKind::InvalidFence);
        assert_eq!(
            document.diagnostics[0].offset,
            source.find("```mermaid").unwrap()
        );
    }
}

#[test]
fn nested_table_limit_preserves_the_unexpanded_marker() {
    let mut source = "| 見出し |\n| --- |\n| 最深部 |".to_owned();
    for _ in 0..9 {
        let inner = source
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('|', "\\|")
            .replace('\n', "<br>");
        source = format!("| 見出し |\n| --- |\n| <!-- nested-table: {inner} --> |");
    }
    let document = render(&source, &RenderOptions::default()).unwrap();
    assert_eq!(document.html.matches("<table>").count(), 9);
    assert!(document.html.contains("&lt;!-- nested-table:"));
    assert!(document.html.contains("最深部"));
}

#[test]
fn nested_table_and_figure_caption_propagate_diagnostics() {
    let nested = "| 見出し |\n| --- |\n| <!-- nested-table: \\| 内側 \\|<br>\\| --- \\|<br>\\| [x](javascript:alert(1)) \\| --> |\n";
    let nested_doc = render(nested, &RenderOptions::default()).unwrap();
    assert!(
        nested_doc
            .diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::UnsafeUrl),
        "{:?}",
        nested_doc.diagnostics
    );
    assert!(!nested_doc.html.contains("javascript:"));

    let figure = ":::figure fig.png\n[x](javascript:alert(1))\n:::\n";
    let figure_doc = render(figure, &RenderOptions::default()).unwrap();
    assert!(
        figure_doc
            .diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::UnsafeUrl),
        "{:?}",
        figure_doc.diagnostics
    );
    assert!(!figure_doc.html.contains("javascript:"));
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{DiagnosticKind, RenderOptions, render};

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
        r##"<a href="#review">申請の 流れ</a>"##,
        r##"<a href="#explicit">明示 ID</a>"##,
        "{ref}`保留 &lt;missing&gt;`",
        "{ref}`重複 &lt;duplicate&gt;`",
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
    assert!(!html.contains("(review)="));
    assert!(!html.contains("href=\"#duplicate\">重複"));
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
        r#"<img src="/assets/chart.png" alt="chart.png" width="120" height="80">"#,
        r#"<img src="/assets/chart.png" alt="chart.png" width="48">"#,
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
        "![[images/chart.png|120x0]] ![[images/missing.png]] ![[../../../secret.png]]",
    ] {
        assert!(html.contains(expected), "missing {expected:?}\n{html}");
    }
    assert_eq!(html.matches("<table>").count(), 6);
}

#[test]
fn normalization_keeps_original_error_offsets_and_duplicate_labels_inert() {
    let source = concat!(
        "\u{feff}---\r\ntitle: 表示\r\n---\r\n\r\n",
        "{ref}`重複 <same>`\r\n\r\n",
        ":::{note} 日本語\r\n\r\n",
        "```mermaid\r\nnot a diagram\r\n```\r\n",
        ":::\r\n\r\n",
        "(same)=\r\n## 見出し\r\n\r\n",
        ":::{math}\r\n:label: same\r\n\r\nx^2\r\n:::\r\n",
        "\r\n````text\r\n:::{math}\r\nx^2\r\n:::\r\n````\r\n",
    );
    let document = render(source, &RenderOptions::default()).unwrap();
    assert!(document.html.contains("{ref}`重複 &lt;same&gt;`"));
    assert!(document.html.contains("id=\"same-2\""));
    assert!(document.html.contains(":::{math}\nx^2\n:::"));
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
fn nested_table_and_myst_caption_propagate_diagnostics() {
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

    let figure = ":::{figure} fig.png\n[x](javascript:alert(1))\n:::\n";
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

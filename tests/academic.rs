// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{DiagnosticKind, RenderOptions, render};

#[test]
fn captions_and_heading_targets_are_numbered_per_kind_after_selection() {
    let source = r#"---
audience: external
...
[TOC]

:::internal-only
非公開 {#fig:private}
:::

# 方法 {#sec:method}

@fig:arch、@tbl:perf、@eq:mass、@sec:method と @fig:next を参照。

**構成**図 {#fig:arch}

処理時間 {#tbl:perf}

$$
E=mc^2
$$ {#eq:mass}

![概念図](chart.png) {#fig:next}

## @fig:next の補足 {#sec:notes}

@sec:notes
"#;
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert_eq!(doc.diagnostics, []);
    for expected in [
        r##"<a href="#fig:arch">図 1</a>"##,
        r##"<a href="#tbl:perf">表 1</a>"##,
        r##"<a href="#eq:mass">式 (1)</a>"##,
        r##"<a href="#sec:method">第1節</a>"##,
        r##"<a href="#sec:notes">第2節</a>"##,
        r#"<p id="fig:arch"><strong>図 1</strong>: <strong>構成</strong>図</p>"#,
        r#"<p id="tbl:perf"><strong>表 1</strong>: 処理時間</p>"#,
        r#"<p id="eq:mass"><strong>式 (1)</strong>: <math"#,
        r#"<p id="fig:next"><strong>図 2</strong>: <img"#,
        r##"<a href="#sec:notes">図 2 の補足</a>"##,
    ] {
        assert!(doc.html.contains(expected), "{expected}\n{}", doc.html);
    }
    assert!(!doc.html.contains("private"));
    assert_eq!(doc.headings[1].text, "図 2 の補足");
}

#[test]
fn cross_references_respect_literal_contexts_and_explicit_language() {
    let source = r#"---
lang: en-US
---
説明 {#fig:one}

\@fig:one x@fig:one [@fig:one](file) ![@fig:one](fig.png) `@fig:one`

```text
@fig:one {#fig:ignored}
```

escaped \{#fig:one}

@fig:one.
"#;
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert_eq!(doc.diagnostics, []);
    assert_eq!(
        doc.html.matches("href=\"#fig:one\"").count(),
        1,
        "{}",
        doc.html
    );
    assert!(doc.html.contains(">Figure 1</a>."));
    assert!(doc.html.contains("escaped {#fig:one}"));
    assert!(doc.html.contains("alt=\"@fig:one\""));
    assert!(doc.html.contains(">@fig:one</a>"));
}

#[test]
fn missing_and_ambiguous_targets_stay_literal_with_original_offsets() {
    let source = "---\naudience: external\n---\n:::internal-only\n非公開\n:::\n\n本文 @fig:a と @tbl:b\n\n図 {#fig:a}\n\n# 同名 {#fig:a}\n";
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.html.contains("本文 @fig:a と @tbl:b"));
    assert_eq!(doc.html.matches("id=\"fig:a\"").count(), 1);
    assert_eq!(
        doc.diagnostics
            .iter()
            .map(|d| (d.kind, d.offset))
            .collect::<Vec<_>>(),
        [
            (
                DiagnosticKind::UnresolvedReference,
                source.find("@fig:").unwrap()
            ),
            (
                DiagnosticKind::UnresolvedReference,
                source.find("@tbl:").unwrap()
            ),
            (
                DiagnosticKind::DuplicateLabel,
                source.find("{#fig:").unwrap()
            ),
            (
                DiagnosticKind::DuplicateLabel,
                source.find("# 同名").unwrap()
            ),
        ]
    );
}

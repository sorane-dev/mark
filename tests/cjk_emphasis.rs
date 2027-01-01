// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{RenderOptions, parse_document, render};

fn render_html(md: &str) -> String {
    render(md, &RenderOptions::default())
        .expect("render succeeds")
        .html
}

#[test]
fn cjk_bold_adjacent_to_fullwidth_punctuation_and_particles() {
    assert_eq!(
        render_html("**EU Cyber Resilience Act（CRA: Reg. 2024/2847）**は稼働中。"),
        "<p><strong>EU Cyber Resilience Act（CRA: Reg. 2024/2847）</strong>は稼働中。</p>\n"
    );
    assert_eq!(
        render_html("**Mode 1（Zero-Backend PWA）**はオフライン。"),
        "<p><strong>Mode 1（Zero-Backend PWA）</strong>はオフライン。</p>\n"
    );
    assert_eq!(
        render_html("これは**「重要」**です。"),
        "<p>これは<strong>「重要」</strong>です。</p>\n"
    );
    assert_eq!(
        render_html("これは**`TLS 1.3`（必須）**です。"),
        "<p>これは<strong><code>TLS 1.3</code>（必須）</strong>です。</p>\n"
    );
    assert_eq!(
        render_html("これは**[公式（日本語）](https://sorane.dev)**です。"),
        "<p>これは<strong><a href=\"https://sorane.dev\">公式（日本語）</a></strong>です。</p>\n"
    );
    assert_eq!(
        render_html("**C++**言語と**foo()**を実行。"),
        "<p><strong>C++</strong>言語と<strong>foo()</strong>を実行。</p>\n"
    );
}

#[test]
fn cjk_nested_single_and_triple_emphasis() {
    assert_eq!(
        render_html("*「注記」*です。"),
        "<p><em>「注記」</em>です。</p>\n"
    );
    assert_eq!(
        render_html("**（A）*斜体*（C）**です。"),
        "<p><strong>（A）<em>斜体</em>（C）</strong>です。</p>\n"
    );
    let triple = render_html("***太字斜体（注）***です。");
    assert_eq!(
        triple,
        "<p><em><strong>太字斜体（注）</strong></em>です。</p>\n"
    );
}

#[test]
fn cjk_emphasis_works_in_tables_headings_and_callouts() {
    let md = "\
## 見出し**（仮）**です

:::tip[ポイント]
**手順（A）**を確認してください。
:::

| 項目 | 値 |
| --- | --- |
| **項目（注）**は | 値 |
";
    let html = render_html(md);
    assert!(
        html.contains("見出し<strong>（仮）</strong>です</h2>"),
        "unexpected heading html: {html}"
    );
    assert!(
        html.contains("<strong>手順（A）</strong>を確認してください。"),
        "unexpected callout html: {html}"
    );
    assert!(
        html.contains("<td><strong>項目（注）</strong>は</td>"),
        "unexpected table html: {html}"
    );
}

#[test]
fn cjk_emphasis_preserves_escapes_entities_code_math_and_ascii() {
    // Escaped delimiters stay literal
    let escaped_single = render_html(r"\*（テスト）\*です。");
    assert!(!escaped_single.contains("<em>"));
    let escaped_double = render_html(r"\*\*（テスト）\*\*です。");
    assert!(!escaped_double.contains("<strong>"));

    // HTML entity asterisks stay literal
    let entity = render_html("&ast;&ast;（テスト）&ast;&ast;です。");
    assert!(!entity.contains("<strong>"));
    assert!(entity.contains("**（テスト）**"));

    // Inline code and fenced code blocks untouched
    assert_eq!(
        render_html("`**（テスト）**は`"),
        "<p><code>**（テスト）**は</code></p>\n"
    );
    let fenced = render_html("```\n**（テスト）**は\n```\n");
    assert!(!fenced.contains("<strong>"));
    assert!(fenced.contains("**（テスト）**は"));

    // Inline math untouched
    let math = render_html("日本語 $a * b * c$ です。");
    assert!(!math.contains("<em>"));

    // Spaced asterisks stay literal
    let spaced = render_html("日本語 a * b * c です。");
    assert!(!spaced.contains("<em>"));

    // Pure ASCII unmatched delimiters left untouched by CJK guard
    let ascii = render_html("日本語 foo(bar)*baz*qux です。");
    assert!(ascii.contains("<em>baz</em>") || ascii.contains("*baz*"));
}

#[test]
fn cjk_emphasis_does_not_leak_raw_stars_into_document_ir() {
    let md = "# 規約\n\n**EU Cyber Resilience Act（CRA: Reg. 2024/2847）**は重要です。\n";
    let ir = parse_document(md, &RenderOptions::default()).expect("parse_document succeeds");
    let json = serde_json::to_string(&ir).expect("serialize IR");
    assert!(
        json.contains("\"strong\""),
        "IR should contain strong node: {json}"
    );
    assert!(
        !json.contains("**"),
        "IR should not contain literal **: {json}"
    );
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Integration tests for P1 VFM and academic parity features:
//! inline footnotes, table captions, rich figure captions, chapter-scoped
//! crossrefs, theorem/proof/epigraph directives, and safe generic attributes.

use sorane_mark::{FootnoteMode, RenderOptions, render};

#[test]
fn inline_footnotes_endnotes_and_inline_paged_modes() {
    let src = r#"Alpha^[First *inline* note with [link](https://example.org) and $x^2$.] beta.

Code `^[literal]` and escaped \^[not-a-note] stay untouched.
"#;

    let endnotes = render(src, &RenderOptions::default()).expect("render endnotes");
    assert!(
        endnotes.html.contains("class=\"footnote-reference\""),
        "html:\n{}",
        endnotes.html
    );
    assert!(
        endnotes.html.contains("<em>inline</em>"),
        "html:\n{}",
        endnotes.html
    );
    assert!(
        endnotes.html.contains("href=\"https://example.org\""),
        "html:\n{}",
        endnotes.html
    );
    assert!(endnotes.html.contains("<math"), "html:\n{}", endnotes.html);
    assert!(
        endnotes.html.contains("<code>^[literal]</code>"),
        "html:\n{}",
        endnotes.html
    );
    assert!(
        endnotes.html.contains("^[not-a-note]"),
        "html:\n{}",
        endnotes.html
    );

    let paged_opts = RenderOptions {
        footnotes: FootnoteMode::InlinePaged,
        ..RenderOptions::default()
    };
    let paged = render(src, &paged_opts).expect("render inline paged");
    assert!(
        paged.html.contains("class=\"footnote\""),
        "html:\n{}",
        paged.html
    );
    assert!(
        paged.html.contains("<em>inline</em>"),
        "html:\n{}",
        paged.html
    );
}

#[test]
fn semantic_table_captions_before_and_after_tables() {
    let src = r#"---
lang: en
---

See @tbl:before and @tbl:after.

Table: Metrics *before* table {#tbl:before}

| Name | Value |
| --- | --- |
| A | 1 |

| Name | Value |
| --- | --- |
| B | 2 |

Table: Metrics `after` table {#tbl:after}

表: ラベルなしキャプション

| 列 | 値 |
| --- | --- |
| X | 9 |
"#;

    let doc = render(src, &RenderOptions::default()).expect("render");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diags: {:?}",
        doc.diagnostics
    );
    assert!(
        doc.html
            .contains(r#"<table><caption id="tbl:before"><strong>Table 1</strong>: Metrics <em>before</em> table</caption>"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<table><caption id="tbl:after"><strong>Table 2</strong>: Metrics <code>after</code> table</caption>"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<table><caption>ラベルなしキャプション</caption>"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(r##"<a href="#tbl:before">Table 1</a>"##),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(r##"<a href="#tbl:after">Table 2</a>"##),
        "html:\n{}",
        doc.html
    );
}

#[test]
fn standalone_image_figure_emits_rich_caption_and_number() {
    let src = r#"---
lang: en
---

See @fig:plot.

![Trend *with* `code` and $y=x^2$](https://example.org/plot.png){#fig:plot .wide}
"#;

    let doc = render(src, &RenderOptions::default()).expect("render");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diags: {:?}",
        doc.diagnostics
    );
    assert!(
        doc.html.contains(
            r#"<figure id="fig:plot" class="wide"><img src="https://example.org/plot.png""#
        ),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<figcaption><strong>Figure 1</strong>: Trend <em>with</em> <code>code</code> and <math"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(r##"<a href="#fig:plot">Figure 1</a>"##),
        "html:\n{}",
        doc.html
    );
}

#[test]
fn chapter_scoped_crossrefs_reset_per_h1() {
    let src = r#"---
lang: en
crossref_numbering: chapter
---

# Chapter One

$$a = b$$ {#eq:one}

Table: First {#tbl:one}

| C |
| - |
| 1 |

# Chapter Two

$$c = d$$ {#eq:two}

Table: Second {#tbl:two}

| C |
| - |
| 2 |

Refs: @eq:one, @eq:two, @tbl:one, @tbl:two.
"#;

    let opts = RenderOptions {
        sectionize: true,
        ..RenderOptions::default()
    };
    let doc = render(src, &opts).expect("render");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diags: {:?}",
        doc.diagnostics
    );
    assert!(doc.html.contains("Eq. (1.1)"), "html:\n{}", doc.html);
    assert!(doc.html.contains("Eq. (2.1)"), "html:\n{}", doc.html);
    assert!(doc.html.contains("Table 1.1"), "html:\n{}", doc.html);
    assert!(doc.html.contains("Table 2.1"), "html:\n{}", doc.html);
    assert!(
        doc.html
            .contains(r#"<span class="sorane-equation-number">(1.1)</span>"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<span class="sorane-equation-number">(2.1)</span>"#),
        "html:\n{}",
        doc.html
    );
}

#[test]
fn theorem_lemma_proof_and_epigraph_with_forward_refs() {
    let src = r#"---
lang: en
---

By @thm:main and @lem:aux, we conclude the result.

:::epigraph[Donald Knuth]
Premature optimization is the root of all evil.
:::

:::theorem{id=main title="Main Result"}
Every bounded monotonic sequence converges.
:::

:::lemma{id=aux}
Auxiliary bound holds.
:::

:::proposition{id=p1}
Proposition body.
:::

:::corollary{id=c1}
Corollary body.
:::

:::proof[Proof of Main Result]
Standard argument.
:::
"#;

    let doc = render(src, &RenderOptions::default()).expect("render");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diags: {:?}",
        doc.diagnostics
    );
    assert!(
        doc.html.contains(r##"<a href="#thm:main">Theorem 1</a>"##),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(r##"<a href="#lem:aux">Lemma 1</a>"##),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"class="sorane-theorem sorane-theorem""#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"class="sorane-theorem sorane-lemma""#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"class="sorane-theorem sorane-proposition""#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"class="sorane-theorem sorane-corollary""#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<span class="sorane-qed" aria-hidden="true">□</span>"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"<figure class="sorane-epigraph">"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<figcaption>— Donald Knuth</figcaption>"#),
        "html:\n{}",
        doc.html
    );
}

#[test]
fn generic_span_and_div_brace_attrs_and_xss_rejection() {
    let src = r#"Hello [styled text]{#greeting .badge .highlight} and [bad]{onclick=alert(1)}.

::: {#box .callout-soft}
Inside generic div.
:::
"#;

    let doc = render(src, &RenderOptions::default()).expect("render");
    assert!(
        doc.html
            .contains(r#"<span id="greeting" class="badge highlight">styled text</span>"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains("[bad]{onclick=alert(1)}"),
        "hostile span attrs should stay literal text:\n{}",
        doc.html
    );
    assert!(
        !doc.html.contains("<span onclick") && !doc.html.contains("<div onclick"),
        "html must not emit onclick attr on element:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"<div id="box" class="callout-soft">"#),
        "html:\n{}",
        doc.html
    );
}

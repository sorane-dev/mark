// SPDX-License-Identifier: MIT OR Apache-2.0

//! Integration tests for P0 academic, math, and typesetting features.

use sorane_mark::{DiagnosticKind, RenderOptions, render, typesetting::Settings};

const RICH_CSL: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text" default-locale="en-US">
  <info>
    <title>Test Rich CSL</title>
    <id>https://sorane.dev/csl/test-rich</id>
    <updated>2027-01-01T00:00:00Z</updated>
  </info>
  <citation>
    <layout prefix="[" suffix="]" delimiter=", ">
      <text variable="citation-number"/>
    </layout>
  </citation>
  <bibliography>
    <layout>
      <group delimiter=". ">
        <names variable="author">
          <name delimiter=", " initialize="false" font-variant="small-caps"/>
        </names>
        <text variable="title" font-style="italic"/>
        <text variable="volume" font-weight="bold"/>
        <text variable="DOI" prefix="https://doi.org/"/>
        <text variable="URL"/>
      </group>
    </layout>
  </bibliography>
</style>"#;

#[test]
fn custom_csl_emits_safe_rich_html_and_escapes_xss() {
    let mut opts = RenderOptions::default();
    opts.csl_styles
        .insert("rich.csl".into(), RICH_CSL.to_owned());
    let src = r#"---
csl: rich.csl
---

See [@a; @b].

```bibtex
@article{a,
  author = {Knuth, Donald},
  title = {Literate <script>alert(1)</script> Programming},
  volume = {27},
  doi = {10.1093/comjnl/27.2.97}
}
@misc{b,
  author = {Evil, Eve},
  title = {Bad Link},
  url = {javascript:alert(1)}
}
```
"#;
    let doc = render(src, &opts).expect("render");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diags: {:?}",
        doc.diagnostics
    );
    assert!(
        doc.html
            .contains("<i>Literate &lt;script&gt;alert(1)&lt;/script&gt; Programming</i>"),
        "html:\n{}",
        doc.html
    );
    assert!(doc.html.contains("<b>27</b>"), "html:\n{}", doc.html);
    assert!(
        doc.html.contains(r#"<span class="sorane-smallcaps">"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<a href="https://doi.org/10.1093/comjnl/27.2.97">"#),
        "html:\n{}",
        doc.html
    );
    assert!(!doc.html.contains("<script>"), "html:\n{}", doc.html);
    assert!(
        !doc.html.contains("href=\"javascript:"),
        "html:\n{}",
        doc.html
    );
}

#[test]
fn missing_custom_csl_reports_invalid_bibliography() {
    let src = "---\ncsl: missing.csl\n---\n\nSee [@a].\n\n```bibtex\n@book{a, title={T}, author={A}, year={2020}}\n```\n";
    let doc = render(src, &RenderOptions::default()).expect("render");
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::InvalidBibliography),
        "diags: {:?}",
        doc.diagnostics
    );
}

#[test]
fn bibliography_supports_over_128_entries() {
    let mut bib = String::new();
    let mut cites = Vec::new();
    for i in 1..=150 {
        bib.push_str(&format!(
            "@book{{k{i}, title={{Book {i}}}, author={{Author{i}}}, year={{2020}}}}\n"
        ));
        cites.push(format!("@k{i}"));
    }
    let src = format!("Refs [{}].\n\n```bibtex\n{bib}```\n", cites.join("; "));
    let doc = render(&src, &RenderOptions::default()).expect("render");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diags: {:?}",
        doc.diagnostics
    );
    assert_eq!(doc.html.matches(r#"<li id="sorane-bib-"#).count(), 150);
    assert!(
        doc.html
            .contains("1</a>–<a href=\"#sorane-bib-k150\">150</a>"),
        "html:\n{}",
        doc.html
    );
}

#[test]
fn citation_forms_narrative_suppress_prefix_range_disambig_and_sort() {
    // 1. APA narrative, suppress-author, prefix, disambiguation, and author sort
    let src_apa = r#"---
citation_style: apa
bibliography_sort: author
---

@smith2024a and @smith2024b introduced it [see -@smith2024a, p. 5; cf. @adams2020].
Ping @alice or email user@example.com.

```bibtex
@book{smith2024a, author={Smith, Jane}, title={Alpha}, year={2024}}
@book{smith2024b, author={Smith, Jane}, title={Beta}, year={2024}}
@book{adams2020, author={Adams, Bob}, title={Gamma}, year={2020}}
```
"#;
    let doc = render(src_apa, &RenderOptions::default()).expect("render");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diags: {:?}",
        doc.diagnostics
    );
    assert!(
        doc.html
            .contains(r##"Smith (<a href="#sorane-bib-smith2024a">2024a</a>)"##),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r##"Smith (<a href="#sorane-bib-smith2024b">2024b</a>)"##),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r##"see <a href="#sorane-bib-smith2024a">2024a, p. 5</a>"##),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r##"cf. <a href="#sorane-bib-adams2020">Adams, 2020</a>"##),
        "html:\n{}",
        doc.html
    );
    assert!(doc.html.contains("@alice"), "html:\n{}", doc.html);
    assert!(doc.html.contains("user@example.com"), "html:\n{}", doc.html);
    let pos_adams = doc.html.find("id=\"sorane-bib-adams2020\"").expect("adams");
    let pos_smith = doc
        .html
        .find("id=\"sorane-bib-smith2024a\"")
        .expect("smith");
    assert!(pos_adams < pos_smith, "expected author sort order");

    // 2. Unrelated @mention does NOT consume plain bibtex example fence
    let src_mention = "Contact @alice for help.\n\n```bibtex\n@book{demo, title={Demo}, author={Bob}, year={2025}}\n```\n";
    let doc_mention = render(src_mention, &RenderOptions::default()).expect("render");
    assert!(doc_mention.diagnostics.is_empty());
    assert!(
        doc_mention
            .html
            .contains(r#"<code class="language-bibtex">"#),
        "html:\n{}",
        doc_mention.html
    );

    // 3. Numeric range compression (3+ -> range, 2 -> comma)
    let src_num = r#"Two [@a; @b] and three [@a; @b; @c].

```bibtex
@book{a, title={A}, author={A}, year={2021}}
@book{b, title={B}, author={B}, year={2022}}
@book{c, title={C}, author={C}, year={2023}}
```
"#;
    let doc_num = render(src_num, &RenderOptions::default()).expect("render");
    assert!(doc_num.diagnostics.is_empty());
    assert!(
        doc_num
            .html
            .contains(r##"[<a href="#sorane-bib-a">1</a>, <a href="#sorane-bib-b">2</a>]"##),
        "html:\n{}",
        doc_num.html
    );
    assert!(
        doc_num
            .html
            .contains(r##"[<a href="#sorane-bib-a">1</a>–<a href="#sorane-bib-c">3</a>]"##),
        "html:\n{}",
        doc_num.html
    );
}

#[test]
fn math_macros_global_counter_and_flush_right_equations() {
    let src = r#"---
lang: ja
math_macros:
  R: "\\mathbb{R}"
  norm: "\\lVert #1 \\rVert"
---

前方の @eq:euler も参照。

$$x \in \R, \norm{x} = 1$$ {#eq:unit}

:::{math}
:label: eq:euler
e^{i\pi} + 1 = 0
:::

$$\begin{equation} a = b \end{equation}$$

$$\begin{equation} c = d \end{equation}$$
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
    assert!(
        doc.html.contains("ℝ"),
        "expected macro expansion: {}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<div class="sorane-equation" id="eq:unit">"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<span class="sorane-equation-number">(1)</span>"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<div class="sorane-equation myst-math" id="eq:euler">"#),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r##"<a href="#eq:euler" class="sorane-xref">式 (2)</a>"##),
        "html:\n{}",
        doc.html
    );
}

#[test]
fn typeset_wiring_double_ruby_kanbun_safe_html_float_and_jlreq_settings() {
    let src = r#"---
typesetting:
  profile: jp-book
  gyodori_h1: 3
  gyodori_h2: 2
  warichu_brackets: true
  paragraph_start_bracket: half-width
  widow_chars: 3
---

{親文字|上ルビ|下ルビ}と[レ]{.kaeriten}[ク]{.okurigana}[―]{.tateten}[保持]{.nobr}[123]{.horizontal}[Sc]{.smallcaps}[頭]{.dropcap}

<ruby><rb>漢</rb><rt>かん</rt><rtc>Han</rtc></ruby> <q>引用</q> <table><colgroup span="2"><col span="1"></colgroup><tr><td>A</td><td>B</td></tr></table>

:::{figure} diagram.png
:alt: Diagram
:align: center
:float: snap
Caption text
:::
"#;
    let opts = RenderOptions {
        allow_safe_html: true,
        ..RenderOptions::default()
    };
    let doc = render(src, &opts).expect("render");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diags: {:?}",
        doc.diagnostics
    );
    assert!(
        doc.html
            .contains("<ruby>親文字<rt>上ルビ</rt><rtc>下ルビ</rtc></ruby>")
    );
    for cls in [
        "sorane-kaeriten",
        "sorane-okurigana",
        "sorane-tateten",
        "sorane-nobr",
        "sorane-horizontal",
        "sorane-smallcaps",
        "sorane-dropcap",
    ] {
        assert!(doc.html.contains(cls), "missing {cls} in:\n{}", doc.html);
    }
    assert!(
        doc.html
            .contains("<ruby><rb>漢</rb><rt>かん</rt><rtc>Han</rtc></ruby>")
    );
    assert!(doc.html.contains("<q>引用</q>"));
    assert!(
        doc.html
            .contains(r#"<colgroup span="2"><col span="1"></colgroup>"#)
    );
    assert!(
        doc.html
            .contains(r#"class="myst-align-center sorane-float-snap-block""#),
        "html:\n{}",
        doc.html
    );

    let meta = doc.metadata.as_ref().expect("some meta");
    let settings = Settings::from_metadata(meta)
        .expect("settings ok")
        .expect("some settings");
    let css = settings.css();
    assert!(css.contains("h1 { -sorane-gyodori: 3; }"), "css:\n{css}");
    assert!(css.contains("h2 { -sorane-gyodori: 2; }"), "css:\n{css}");
    assert!(
        css.contains(".sorane-warichu { -sorane-warichu-brackets: auto; }"),
        "css:\n{css}"
    );
    assert!(
        css.contains("body { -sorane-paragraph-start-bracket: half-width; }"),
        "css:\n{css}"
    );
    assert!(css.contains("p { -sorane-widow-chars: 3; }"), "css:\n{css}");
}

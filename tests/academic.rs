// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{DiagnosticKind, RenderOptions, render};

#[test]
fn captions_and_heading_targets_are_numbered_per_kind_after_selection() {
    let source = r#"---
audience: external
...
:::toc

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

![概念図](chart.png){#fig:next}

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
        r#"<figure id="fig:next"><img src="chart.png" alt="概念図" /><figcaption><strong>図 2</strong>: 概念図</figcaption></figure>"#,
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

#[test]
fn a_literal_citation_never_loads_a_bibliography() {
    let source = r#"---
bibliography: missing.bib
---
`[@key]` \[@key] [@key](here) ![@key](cover.png) $[@key]$

```text
[@key]
```

```bibtex
@book{key, title={Example}}
```
"#;
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert_eq!(doc.diagnostics, []);
    assert!(doc.html.contains("language-bibtex"));
    assert_eq!(doc.html.matches("[@key]").count(), 3, "{}", doc.html);
    assert!(doc.html.contains(r#"<a href="here">@key</a>"#));
    assert!(doc.html.contains(r#"alt="@key""#));
    assert!(!doc.html.contains("sorane-bib"));
}

#[test]
fn unavailable_host_data_preserves_citation_and_reports_its_location() {
    let source = "---\nbibliography: missing.bib\n---\n\n典拠 [@guide, p. 42]。\n";
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.html.contains("典拠 [@guide, p. 42]。"));
    assert_eq!(doc.diagnostics.len(), 2);
    assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::InvalidBibliography);
    assert_eq!(doc.diagnostics[0].offset, 0);
    assert_eq!(doc.diagnostics[1].kind, DiagnosticKind::UnresolvedCitation);
    assert_eq!(doc.diagnostics[1].offset, source.find("[@").unwrap());
    assert!(doc.fences.is_empty());
}

#[cfg(feature = "references")]
mod references {
    use super::*;

    const ARTICLE: &str = include_str!("fixtures/compatibility/academic.md");

    fn options() -> RenderOptions {
        serde_json::from_str(include_str!("fixtures/options.json")).unwrap()
    }

    #[test]
    fn local_and_supplied_entries_follow_first_citation_in_the_current_edition() {
        let doc = render(ARTICLE, &options()).unwrap();
        assert_eq!(doc.diagnostics, []);
        assert_eq!(doc.fences.len(), 1);
        assert_eq!(doc.fences[0].info, "bibtex");
        assert!(doc.fences[0].source.contains("Unused example"));
        for expected in [
            r##"[<a href="#sorane-bib-knuth1984">1, p. 99</a>, <a href="#sorane-bib-guide">2</a>]"##,
            r##"<a href="#sorane-bib-survey">3, pp. 7–9</a>"##,
            r##"<a href="#参考文献">参考文献</a>"##,
            r#"<h2 id="参考文献">参考文献</h2>"#,
        ] {
            assert!(doc.html.contains(expected), "{expected}\n{}", doc.html);
        }
        assert_eq!(doc.headings.last().unwrap().text, "参考文献");
        assert_eq!(
            doc.html.matches(r##"href="#sorane-bib-guide">2"##).count(),
            2
        );
        assert!(doc.html.find("The TeXbook") < doc.html.find("Reading guide"));
        assert!(doc.html.find("Reading guide") < doc.html.find("Reading survey"));
        assert_eq!(doc.html.matches("<li id=\"sorane-bib-").count(), 3);
        for unexpected in ["PRIVATE", "Unused", "language-bibtex"] {
            assert!(!doc.html.contains(unexpected));
        }
    }

    #[test]
    fn styles_and_manual_list_placement_cover_bibtex_and_csl_json() {
        let source = r#"---
citation_style: apa
bibliography: papers.json
---
# See [@article; @guide, ch. 2]

::: bibliography

After

```bib
@book{guide, title={Guide}, author={Knuth, Donald}, year={1984}}
```
"#;
        let mut options = RenderOptions::default();
        options.bibliographies.insert("papers.json".into(), r#"[{"id":"article","type":"article","author":[{"family":"Smith","given":"Kim"}],"issued":{"date-parts":[[2024]]},"title":"Paper <test>"}]"#.into());
        let doc = render(source, &options).unwrap();
        assert_eq!(doc.diagnostics, []);
        assert!(doc.html.contains(r##"(<a href="#sorane-bib-article">Smith, 2024</a>; <a href="#sorane-bib-guide">Knuth, 1984, ch. 2</a>)"##), "{}", doc.html);
        assert!(doc.html.contains("Paper &lt;test&gt;"));
        assert!(doc.html.find("<ol") < doc.html.find("<p>After"));
        assert_eq!(doc.headings.len(), 1);
        assert_eq!(
            doc.headings[0].text,
            "See (Smith, 2024; Knuth, 1984, ch. 2)"
        );
        let sist = render(&source.replace("apa", "sist02"), &options).unwrap();
        assert!(sist.html.contains(
            r##"href="#sorane-bib-article">1)</a>, <a href="#sorane-bib-guide">2), ch. 2</a>"##
        ));
    }

    #[test]
    fn ambiguous_and_unknown_keys_are_never_linked_and_locators_are_escaped() {
        let source = r#"---
bibliography: library.bib
---
資料 [@guide; @unknown; @ok, &lt;img src=x&gt;]。

```bib
@book{guide, title={Conflicting item}}
```

```csl-json
[{"id":"ok","type":"book","title":"Safe title"}]
```
"#;
        let doc = render(source, &options()).unwrap();
        assert_eq!(doc.diagnostics.len(), 2, "{:?}", doc.diagnostics);
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::UnresolvedCitation);
        assert_eq!(doc.diagnostics[0].offset, source.find("[@").unwrap());
        assert_eq!(doc.diagnostics[1].kind, DiagnosticKind::InvalidBibliography);
        assert_eq!(doc.diagnostics[1].offset, source.find("```bib").unwrap());
        assert!(!doc.html.contains("sorane-bib-guide"));
        assert!(
            doc.html
                .contains(r##"href="#sorane-bib-ok">1, &lt;img src=x&gt;</a>"##)
        );
        assert!(!doc.html.contains("<img"));
    }

    #[test]
    fn explicit_preview_keeps_the_old_order_and_a_later_fence_stays_an_example() {
        let source = r#"```bibtex preview
@book{unused, title={Never cited}}
@book{target, title={Cited}}
```

# Custom {#sorane-bib-target}

[@target] and {{cite:target#42}}.

```bibtex
@book{target, title={Source example}}
```
"#;
        let doc = render(source, &RenderOptions::default()).unwrap();
        assert_eq!(doc.diagnostics, []);
        assert!(doc.html.contains("Never cited"));
        assert_eq!(doc.html.matches("id=\"sorane-bib-target\"").count(), 1);
        assert_eq!(doc.html.matches("href=\"#sorane-bib-target\">2").count(), 2);
        assert!(doc.html.contains("language-bibtex"));
        assert!(doc.html.contains("Source example"));
    }
}

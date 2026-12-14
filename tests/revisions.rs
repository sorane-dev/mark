// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{CriticMarkup, DiagnosticKind, RenderOptions, render, select_body};

const SOURCE: &str = include_str!("fixtures/compatibility/revisions.md");

fn options(mode: CriticMarkup) -> RenderOptions {
    RenderOptions {
        critic_markup: mode,
        ..RenderOptions::default()
    }
}

#[test]
fn publish_the_accepted_version_before_building_the_outline_or_requesting_fences() {
    let opts = RenderOptions::default();
    let body = select_body(SOURCE, &opts).unwrap();
    let doc = render(SOURCE, &opts).unwrap();
    let output = serde_json::to_string(&doc).unwrap();
    for private in [
        "旧稿",
        "削除部分",
        "編集者",
        "コメント",
        "担当",
        "著者",
        "以前の",
        "社内限定",
        "plantuml",
        "previous",
    ] {
        assert!(!output.contains(private), "{private}");
        assert!(!body.text.contains(private), "{private}");
    }
    assert!(body.text.contains("**差し替え後**の文"));
    assert!(doc.html.contains("本文追記と。"));
    assert!(
        doc.html
            .contains("<strong>差し替え後</strong>の文。要確認。")
    );
    assert!(
        doc.html
            .contains("<code>{++literal++}</code> と <u>下線</u> と <mark>強調</mark>")
    );
    assert_eq!(doc.headings[0].id, "決定稿の手順");
    assert!(doc.html.contains("href=\"#決定稿の手順\""));
    assert_eq!(doc.headings[1].text, "新しい章");
    assert_eq!(
        doc.fences
            .iter()
            .map(|f| f.language.as_str())
            .collect::<Vec<_>>(),
        ["mermaid", "json"]
    );
}

#[test]
fn rejecting_restores_original_markdown_and_preserves_publication_controls() {
    let opts = options(CriticMarkup::Reject);
    let body = select_body(SOURCE, &opts).unwrap();
    let doc = render(SOURCE, &opts).unwrap();
    for hidden in [
        "社内限定",
        "編集者",
        "コメント",
        "担当",
        "著者",
        "追記",
        "決定稿",
        "差し替え後",
        "mermaid",
    ] {
        assert!(!body.text.contains(hidden), "{hidden}");
        assert!(!serde_json::to_string(&doc).unwrap().contains(hidden));
    }
    assert!(doc.html.contains("本文と削除部分。"));
    assert!(body.text.contains("以前の文。要確認。"));
    assert_eq!(doc.headings[0].text, "旧稿の手順");
    assert_eq!(doc.headings[1].text, "以前の章");
    assert_eq!(doc.fences[0].language, "plantuml");
    assert_eq!(doc.fences.len(), 2);
}

#[test]
fn review_is_opt_in_and_never_executes_revision_contents() {
    let opts = options(CriticMarkup::Review);
    let visible = select_body(SOURCE, &opts).unwrap();
    assert!(visible.text.contains("{>>編集者: コメントを確認<<}"));
    assert!(!visible.text.contains("社内限定"));
    let doc = render(SOURCE, &opts).unwrap();
    assert!(
        doc.html
            .contains(r#"<del class="critic">旧稿</del><ins class="critic">決定稿</ins>"#)
    );
    assert!(
        doc.html
            .contains(r#"<ins class="critic" title="担当">追記</ins>"#)
    );
    assert!(
        doc.html
            .contains(r#"<span class="critic-comment" role="note">編集者: コメントを確認</span>"#)
    );
    assert!(doc.html.contains("<mark>要確認</mark>"));
    assert!(doc.html.contains("```plantuml"));
    assert!(doc.html.contains("```mermaid"));
    assert!(!doc.html.contains("社内限定"));
    assert_eq!(doc.headings.len(), 1);
    assert_eq!(doc.headings[0].text, "決定稿の手順");
    assert_eq!(doc.fences.len(), 1);
    assert_eq!(doc.fences[0].language, "json");
    assert_eq!(doc.diagnostics, []);
}

#[test]
fn review_escapes_text_and_attributes_and_does_not_trust_user_placeholders() {
    let source = r#"&#xfffc;{++a" onclick="b: <script>x</script>++}{--[a](javascript:bad)--}{>>A: <img src=x> @fig:absent<<}&#xfffc;"#;
    let doc = render(source, &options(CriticMarkup::Review)).unwrap();
    assert!(
        doc.html.contains(r#"title="a&quot; onclick=&quot;b""#),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("&lt;script&gt;x&lt;/script&gt;"));
    assert!(doc.html.contains("&lt;img src=x&gt;"));
    assert!(
        !doc.html.contains("<script") && !doc.html.contains("<img") && !doc.html.contains("<a ")
    );
    assert_eq!(doc.html.matches("<ins ").count(), 1);
    assert_eq!(doc.html.matches('\u{fffc}').count(), 2);
    assert_eq!(doc.diagnostics, []);
}

#[test]
fn nested_revisions_keep_the_selected_branch_and_leave_examples_alone() {
    let source = r#"{~~before {--old--}~>after {++new++}{--removed--}~~}

{++[site](https://example.org/)++} {++10:30++} {++{申請|しんせい}++}

\{++literal++} \{==keep==} `{>>unclosed`

$\text{++math++}$

```md
{--unterminated
```
"#;
    for mode in [
        CriticMarkup::Accept,
        CriticMarkup::Reject,
        CriticMarkup::Review,
    ] {
        let doc = render(source, &options(mode)).unwrap();
        assert!(
            doc.html
                .contains("{++literal++} {==keep==} <code>{&gt;&gt;unclosed</code>"),
            "{}",
            doc.html
        );
        assert!(doc.html.contains("<mtext>++math++</mtext>"));
        assert!(doc.fences[0].source.contains("{--unterminated"));
        match mode {
            CriticMarkup::Accept => {
                assert!(doc.html.contains("after new"));
                assert!(!doc.html.contains("removed"));
                assert!(
                    doc.html
                        .contains(r#"<a href="https://example.org/">site</a> 10:30 <ruby>申請"#)
                );
            }
            CriticMarkup::Reject => assert!(doc.html.contains("before old")),
            CriticMarkup::Review => {
                assert!(doc.html.contains("after <ins class=\"critic\">new</ins>"))
            }
            CriticMarkup::Preserve => {
                assert!(doc.html.contains("{~~before"))
            }
        }
    }
}

#[test]
fn recheck_newly_exposed_controls_and_map_spans_through_all_passes() {
    let source = "\u{feff}---\r\naudience: external\r\n...\r\n:::internal-only\r\nSECRET\r\n:::\r\n{--削除--}:::internal-only\r\nSECRET2\r\n:::\r\n\r\n[red{--x--}acted: SECRET3] [redacted: SECRET4]\r\n\r\n{~~旧文~>新文 [[term:missing]]~~}\r\n\r\n```json preview\r\nbad\r\n```\r\n";
    let opts = RenderOptions::default();
    let body = select_body(source, &opts).unwrap();
    assert!(!body.text.contains("SECRET"), "{}", body.text);
    assert_eq!(body.text.matches("REDACTED").count(), 2);
    for span in &body.spans {
        let len = span.end - span.start;
        assert_eq!(
            &body.text[span.start..span.end],
            &source[span.source_start..span.source_start + len]
        );
    }
    assert_eq!(
        body.source_offset(body.text.find("新文").unwrap()),
        source.find("新文")
    );
    for (index, _) in body.text.match_indices("REDACTED") {
        assert_eq!(body.source_offset(index), None);
    }
    let doc = render(source, &opts).unwrap();
    assert!(!serde_json::to_string(&doc).unwrap().contains("SECRET"));
    assert_eq!(doc.diagnostics.len(), 2);
    for (diag, (kind, token)) in doc.diagnostics.iter().zip([
        (DiagnosticKind::UnknownTerm, "[[term:missing]]"),
        (DiagnosticKind::InvalidStructuredPreview, "```json"),
    ]) {
        assert_eq!(diag.kind, kind);
        assert_eq!(Some(diag.offset), source.find(token));
    }
}

#[test]
fn incomplete_changes_fail_without_disclosing_contents_or_partial_output() {
    for input in [
        "{--SECRET",
        "{>>SECRET",
        "{++SECRET",
        "{~~SECRET~~}",
        "{~~one~>two~>SECRET~~}",
        "{==SECRET",
    ] {
        let source = format!("---\nlang: ja\n---\n:::internal-only\nSECRET\n:::\n\n本文 {input}\n");
        for mode in [
            CriticMarkup::Accept,
            CriticMarkup::Reject,
            CriticMarkup::Review,
        ] {
            let opts = options(mode);
            let err = render(&source, &opts).unwrap_err();
            assert!(err.message.contains("CriticMarkup") && !err.message.contains("SECRET"));
            assert_eq!(err, select_body(&source, &opts).unwrap_err());
            if !input.contains("one") {
                assert!(
                    err.message
                        .contains(&format!("byte {}:", source.find(input).unwrap()))
                );
            }
        }
    }
    let source = "{--削除--}:::internal-only\nSECRET";
    let err = render(source, &RenderOptions::default()).unwrap_err();
    assert!(
        err.message
            .contains(&format!("byte {}:", source.find(":::").unwrap()))
    );
    assert!(serde_json::from_str::<RenderOptions>(r#"{"critic_markup":"show"}"#).is_err());
}

#[test]
fn structural_edits_compare_as_inert_source_and_math_stays_literal() {
    let source = r#"---
lang: ja
---
:::internal-only
SECRET
:::

[資料]({~~old.md~>new.md~~})

<script>alert(1)</script>

```mermaid
flowchart LR
  A --> B
```
"#;
    let review = render(source, &options(CriticMarkup::Review)).unwrap();
    assert!(
        review.html.starts_with("<pre class=\"critic-source\">"),
        "{}",
        review.html
    );
    assert!(review.html.contains(">old.md</del>"));
    assert!(review.html.contains(">new.md</ins>"));
    assert!(review.html.contains("&lt;script&gt;"));
    assert!(!review.html.contains("SECRET"));
    assert!(!review.html.contains("&#xfffc;"));
    assert!(review.fences.is_empty());
    assert_eq!(review.diagnostics.len(), 1);
    assert_eq!(review.diagnostics[0].kind, DiagnosticKind::ReviewSource);
    assert_eq!(review.diagnostics[0].offset, source.find("{~~").unwrap());
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.html.contains(r#"href="new.html""#));
    let math = r#":::{math}
\text{++x++}
:::

```{math}
\text{--y--}
```
"#;
    for mode in [
        CriticMarkup::Accept,
        CriticMarkup::Reject,
        CriticMarkup::Review,
    ] {
        let opts = options(mode);
        assert_eq!(select_body(math, &opts).unwrap().text, math);
        let doc = render(math, &opts).unwrap();
        assert!(doc.html.contains("<mtext>++x++</mtext>"), "{}", doc.html);
        assert!(doc.html.contains("<mtext>--y--</mtext>"));
    }
}

#[test]
fn notes_and_original_locations_survive_myst_and_multiple_edits() {
    let source = ":::internal-only\nPRIVATE\n:::\n:::{note}\n前{~~旧文~>新文~~}{++追加++} [[term:missing]]\n:::\n";
    for mode in [
        CriticMarkup::Accept,
        CriticMarkup::Reject,
        CriticMarkup::Review,
    ] {
        let doc = render(source, &options(mode)).unwrap();
        assert!(doc.html.contains("callout-note"));
        assert_eq!(doc.diagnostics.len(), 1, "{}", doc.html);
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::UnknownTerm);
        assert_eq!(Some(doc.diagnostics[0].offset), source.find("[[term:"));
        assert!(!doc.html.contains("PRIVATE"));
    }
}

#[cfg(feature = "references")]
#[test]
fn only_the_selected_branch_can_supply_reference_targets_and_citation_keys() {
    let source = r#"See @fig:plan [@{~~early~>final~~}].

{~~Draft {#fig:plan}~>Release {#fig:plan}~~}

```bib
@book{early, title={Preliminary results}}
@book{final, title={Published results}}
```
"#;
    for (mode, selected, other, caption) in [
        (
            CriticMarkup::Accept,
            "Published results",
            "Preliminary results",
            "Release",
        ),
        (
            CriticMarkup::Reject,
            "Preliminary results",
            "Published results",
            "Draft",
        ),
    ] {
        let doc = render(source, &options(mode)).unwrap();
        assert_eq!(doc.diagnostics, []);
        assert!(doc.html.contains(selected), "{}", doc.html);
        assert!(!doc.html.contains(other));
        assert!(
            doc.html
                .contains(&format!("Figure 1</strong>: {caption}</p>"))
        );
        assert_eq!(doc.html.matches("id=\"fig:plan\"").count(), 1);
    }
}

#[test]
fn preserve_keeps_critic_markup_intact_while_applying_edition_and_vars() {
    let source = "---\naudience: external\nvars:\n  product: soraneDocs\n  secret: TOP_SECRET\n---\n\nProduct: {{vars.product}}\n\n{++Added: {{vars.product}}++} {--Removed--} {~~old~>new~~} {>>Alice: Check<<} {==Note==}\n\n:::internal-only\n{{vars.secret}}\n:::\n\nHost: [redacted: 10.0.0.1]\n";
    let body = select_body(source, &options(CriticMarkup::Preserve)).unwrap();
    assert!(body.text.contains("Product: soraneDocs"), "{}", body.text);
    assert!(
        body.text.contains("{++Added: soraneDocs++}"),
        "{}",
        body.text
    );
    assert!(body.text.contains("{--Removed--}"), "{}", body.text);
    assert!(body.text.contains("{~~old~>new~~}"), "{}", body.text);
    assert!(body.text.contains("{>>Alice: Check<<}"), "{}", body.text);
    assert!(body.text.contains("{==Note==}"), "{}", body.text);
    assert!(!body.text.contains("TOP_SECRET"), "{}", body.text);
    assert!(!body.text.contains("10.0.0.1"), "{}", body.text);
    assert!(body.text.contains(r"\[REDACTED\]"), "{}", body.text);
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{CriticMarkup, DiagnosticKind, RenderOptions, render, select_body};

const SOURCE: &str = include_str!("fixtures/compatibility/dialects.md");

#[test]
fn public_manual_keeps_keyboard_labels_and_only_the_visible_diagram() {
    let options = RenderOptions::default();
    let body = select_body(SOURCE, &options).unwrap();
    assert!(body.text.contains(":::tip[保存]"));
    assert!(!body.text.contains("PRIVATE"));

    let doc = render(SOURCE, &options).unwrap();
    assert!(!serde_json::to_string(&doc).unwrap().contains("PRIVATE"));
    assert_eq!(doc.headings[0].text, "操作 [Ctrl]+[S]");
    assert!(
        doc.html
            .contains("href=\"#操作-ctrls\">操作 [Ctrl]+[S]</a>")
    );
    assert_eq!(
        doc.html.matches("<kbd>[Ctrl]</kbd>+<kbd>[S]</kbd>").count(),
        2
    );
    assert!(doc.html.contains("<strong>事前準備</strong>"));
    assert!(doc.html.contains("<a href=\"guide.html\">手順</a>"));
    assert!(doc.html.contains("<strong>保存</strong>"));
    assert!(doc.html.contains("<code>&lt;kbd&gt;Esc&lt;/kbd&gt;</code>"));
    assert!(!doc.html.contains(":::"));
    let details = doc
        .html
        .split_once("<summary>操作の詳細</summary>")
        .unwrap()
        .1;
    let (inside, _) = details.split_once("</details>").unwrap();
    assert!(inside.contains("data-callout=\"caution\""));
    assert!(inside.contains("[ 解答欄 ]"));
    assert_eq!(doc.fences.len(), 1);
    assert_eq!(doc.fences[0].language, "mermaid");
    assert_eq!(doc.fences[0].source, "flowchart LR\nA --> B\n");
}

#[test]
fn docs_alert_types_keep_their_labels_and_distinguish_myst_caution() {
    for (name, label) in [
        ("info", "NOTE"),
        ("NOTE", "NOTE"),
        ("message", "NOTE"),
        ("tip", "TIP"),
        ("warning", "WARNING"),
        ("caution", "WARNING"),
        ("danger", "CAUTION"),
    ] {
        let source = format!("::: {name}\tキー <kbd>F1</kbd>\n本文\n:::");
        let html = render(&source, &RenderOptions::default()).unwrap().html;
        let expected = format!(
            "class=\"callout-title\">{label}</p>\n<p><strong>キー <kbd>[F1]</kbd></strong>\n本文</p>"
        );
        assert!(html.contains(&expected), "{html}");
    }
    let source =
        ":::message ALERT\nA\n:::\n:::{caution} 注意\nB\n:::\n:::message alert level\nC\n:::\n";
    let html = render(source, &RenderOptions::default()).unwrap().html;
    assert_eq!(html.matches("data-callout=\"caution\"").count(), 2);
    assert!(html.contains(">CAUTION</p>\n<p>A</p>"));
    assert!(html.contains(">注意</p>\n<p>B</p>"));
    assert!(html.contains(">NOTE</p>\n<p><strong>alert level</strong>"));
}

#[test]
fn key_labels_are_escaped_and_do_not_resolve_terms_or_citations() {
    let source = r#"[<kbd> &amp; </kbd>](help.md) <kbd>&lt;img&gt;</kbd> <kbd>[[term:key]]</kbd> <kbd>[@cite]</kbd>

<kbd onclick="run()">Ctrl</kbd> <kbd>**bold**</kbd> <kbd> </kbd> <kbd><i>X</i></kbd>
<kbd>line
break</kbd> <kbd>unclosed"#;
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty());
    assert_eq!(doc.html.matches("<kbd>").count(), 4);
    assert!(
        doc.html
            .contains("<a href=\"help.html\"><kbd>[&amp;]</kbd></a>")
    );
    assert!(doc.html.contains("<kbd>[&lt;img&gt;]</kbd>"));
    assert!(
        doc.html
            .contains("<kbd>[[[term:key]]]</kbd> <kbd>[[@cite]]</kbd>")
    );
    assert!(doc.html.contains("&lt;kbd onclick="));
    assert!(doc.html.contains("&lt;kbd&gt;unclosed"));
}

#[test]
fn code_samples_unknown_containers_and_unclosed_blocks_stay_literal() {
    let source = r#"- ```md
  :::tip
  <kbd>Esc</kbd>
  :::
  ```

:::tipoff
別の記法
:::

:::warning[未完
警告
:::

:::note
:::custom
入れ子の例
:::
:::pagebreak
~~~tip
:::
:::message alert
<kbd>Tab</kbd>
~~~
続き
:::

:::danger
未完の本文
"#;
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert_eq!(doc.html.matches("<aside ").count(), 1);
    assert!(doc.html.contains("<p>続き</p>\n</aside>"));
    assert!(doc.html.contains(":::tipoff"));
    assert!(doc.html.contains(":::custom"));
    assert!(doc.html.contains(":::warning[未完"));
    assert!(doc.html.contains(":::danger\n未完の本文"));
    assert!(!doc.html.contains("<kbd>"));
    assert_eq!(doc.fences.len(), 2);
    assert_eq!(doc.fences[0].source, ":::tip\n<kbd>Esc</kbd>\n:::\n");
    assert_eq!(
        doc.fences[1].source,
        ":::\n:::message alert\n<kbd>Tab</kbd>\n"
    );
}

#[test]
fn title_and_body_diagnostics_map_to_the_original_manuscript() {
    let source = "\u{feff}---\naudience: external\n...\n:::internal-only\n内部\n:::\n::::details 手順\n:::note[題名 [[term:missing]]]\n{~~長い前文~>後~~} [危険](javascript:alert)\n```json preview\n{bad}\n```\n:::\n::::\n".replace('\n', "\r\n");
    let doc = render(&source, &RenderOptions::default()).unwrap();
    assert_eq!(doc.diagnostics.len(), 3);
    for (diagnostic, (kind, token)) in doc.diagnostics.iter().zip([
        (DiagnosticKind::UnknownTerm, "[[term:missing]]"),
        (DiagnosticKind::UnsafeUrl, "[危険]"),
        (DiagnosticKind::InvalidStructuredPreview, "```json"),
    ]) {
        assert_eq!(diagnostic.kind, kind);
        assert_eq!(diagnostic.offset, source.find(token).unwrap());
    }
}

#[test]
fn review_annotations_in_an_alert_title_and_body_remain_visible() {
    let options = RenderOptions {
        critic_markup: CriticMarkup::Review,
        ..Default::default()
    };
    let source = ":::tip {++追記++}\n{--旧--}<kbd>Enter</kbd>\n:::\n";
    let doc = render(source, &options).unwrap();
    assert!(doc.diagnostics.is_empty());
    assert!(
        doc.html
            .contains("<strong><ins class=\"critic\">追記</ins></strong>")
    );
    assert!(
        doc.html
            .contains("<del class=\"critic\">旧</del><kbd>[Enter]</kbd>")
    );
}

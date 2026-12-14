// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{
    Audience, DiagnosticKind, ManualProfile, RenderOptions, Theme, render, render_with_theme,
};

const SOURCE: &str = include_str!("fixtures/compatibility/editions.md");

#[test]
fn external_handout_filters_before_any_inventory_or_rendering() {
    let options = RenderOptions::default();
    let doc = render(SOURCE, &options).unwrap();
    let json = serde_json::to_string(&doc).unwrap();
    assert!(!json.contains("PRIVATE"), "{json}");
    assert_eq!(
        doc.headings.iter().map(|h| &*h.text).collect::<Vec<_>>(),
        ["受講案内", "配布資料"]
    );
    assert_eq!(doc.fences.len(), 1);
    assert_eq!(doc.fences[0].language, "mermaid");
    assert_eq!(doc.html.matches("[REDACTED]").count(), 2);
    assert!(doc.html.contains("[ 解答欄 ]"));
    assert!(doc.html.contains("[資料][hidden]"));
    assert!(!doc.html.contains(":::"));
    let theme = Theme::from_yaml("colors: { link: '#123456' }").unwrap();
    let themed = render_with_theme(SOURCE, &options, &theme).unwrap();
    assert!(!serde_json::to_string(&themed).unwrap().contains("PRIVATE"));
}

#[test]
fn explicit_profiles_and_host_overrides_are_independent() {
    let source = "---\naudience: internal\nmanual_profile: instructor\n---\n[redacted: 記録]\n\n:::internal-only\n社内用\n:::\n\n:::answer\n正解\n:::\n\n:::instructor-only\n指導案\n:::\n\n:::speaker-notes\n発表者\n:::\n";
    let internal = render(source, &RenderOptions::default()).unwrap().html;
    for visible in ["記録", "社内用", "正解", "指導案"] {
        assert!(internal.contains(visible));
    }
    assert!(!internal.contains("発表者"));
    let external = render(
        source,
        &RenderOptions {
            audience: Some(Audience::External),
            ..Default::default()
        },
    )
    .unwrap()
    .html;
    assert!(
        !external.contains("社内用") && !external.contains("記録") && external.contains("正解")
    );
    let student = render(
        source,
        &RenderOptions {
            manual_profile: Some(ManualProfile::Student),
            ..Default::default()
        },
    )
    .unwrap()
    .html;
    assert!(student.contains("社内用") && !student.contains("正解") && !student.contains("指導案"));
    let forced =
        serde_json::from_str(r#"{"audience":"external","manual_profile":"student"}"#).unwrap();
    let public = render(source, &forced).unwrap().html;
    assert_eq!(
        public,
        render(
            source.split("---\n").nth(2).unwrap(),
            &RenderOptions::default()
        )
        .unwrap()
        .html
    );
    assert!(!public.contains("社内用") && !public.contains("正解"));
}

#[test]
fn code_examples_stay_literal_and_do_not_close_hidden_blocks() {
    let source = r#"````md
:::internal-only
```
[redacted: literal]
:::
````

`[redacted: code]` [redacted: PRIVATE [nested] after] after

::::internal-only
~~~md
::::
~~~
:::answer
PRIVATE_ANSWER
:::
PRIVATE_TAIL
::::

> ::: internal-only
> PRIVATE_QUOTED
> :::

- :::instructor-only
  PRIVATE_LIST
  :::

:::{note}
公開 [redacted: PRIVATE_MYST]
:::
"#;
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(!serde_json::to_string(&doc).unwrap().contains("PRIVATE"));
    assert_eq!(doc.fences.len(), 1);
    assert!(doc.html.contains("[redacted: literal]"));
    assert!(
        doc.html
            .contains("<code>[redacted: code]</code> [REDACTED] after")
    );
    assert!(doc.html.contains("公開 [REDACTED]"));
}

#[test]
fn diagnostics_retain_original_utf8_offsets_across_both_transformations() {
    let source = "\u{feff}---\r\naudience: 公開\r\n...\r\n:::redacted\r\n内部資料\r\n:::\r\n\r\n:::{note}\r\n[redacted: 伏字] [[term:missing]]\r\n:::\r\n\r\n```json preview\r\nno\r\n```\r\n";
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert_eq!(doc.diagnostics.len(), 2);
    for (diag, (kind, token)) in doc.diagnostics.iter().zip([
        (DiagnosticKind::UnknownTerm, "[[term:missing]]"),
        (DiagnosticKind::InvalidStructuredPreview, "```json"),
    ]) {
        assert_eq!(diag.kind, kind);
        assert_eq!(diag.offset, source.find(token).unwrap());
    }
}

#[test]
fn ambiguous_or_incomplete_controls_do_not_emit_a_partial_document() {
    for source in [
        ":::internal-only\nPRIVATE",
        ":::handout\n:::notes\nPRIVATE\n:::\n",
        "前 [redacted: PRIVATE",
        "---\nmanual_profile: typo\n---\n:::answer\nPRIVATE\n:::",
        "---\naudience: [external]\n---\n:::redacted\nPRIVATE\n:::",
        "---\nmarp: true\n---\n<!-- PRIVATE",
    ] {
        let err = render(source, &RenderOptions::default())
            .unwrap_err()
            .to_string();
        assert!(err.contains("byte") && !err.contains("PRIVATE"), "{err}");
    }
    let doc = render(
        "---\naudience: 一般\n---\n公開記事",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(doc.html.contains("公開記事"));
}

#[test]
fn selected_body_has_exact_copied_spans_and_no_private_metadata() {
    use sorane_mark::select_body;
    let source = "\u{feff}---\r\ntitle: PRIVATE_META\r\n...\r\n最初 [redacted: PRIVATE] 末尾\r\n:::internal-only\r\nPRIVATE_BODY\r\n:::\r\n## 公開\r\n";
    let selected = select_body(source, &RenderOptions::default()).unwrap();
    assert!(
        !serde_json::to_string(&selected)
            .unwrap()
            .contains("PRIVATE")
    );
    for span in &selected.spans {
        let original = &source[span.source_start..span.source_start + (span.end - span.start)];
        assert_eq!(&selected.text[span.start..span.end], original);
    }
    for token in ["最初", "末尾", "## 公開"] {
        assert_eq!(
            selected.source_offset(selected.text.find(token).unwrap()),
            source.find(token)
        );
    }
    assert_eq!(
        selected.source_offset(selected.text.find("REDACTED").unwrap()),
        None
    );
    assert_eq!(selected.source_offset(selected.text.len()), None);
    let internal = RenderOptions {
        audience: Some(Audience::Internal),
        ..Default::default()
    };
    let inside = select_body(source, &internal).unwrap();
    assert_eq!(
        inside.source_offset(inside.text.find("PRIVATE").unwrap()),
        source.find("PRIVATE]")
    );
    let empty = select_body("[redacted:   ]", &internal).unwrap();
    assert!(empty.text.is_empty() && empty.spans.is_empty());
}

#[test]
fn selection_cli_matches_the_library_without_rendering_or_partial_output() {
    use sorane_mark::select_body;
    let path = "tests/fixtures/compatibility/editions.md";
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .arg("--select-json")
            .args(args)
            .arg(path)
            .output()
            .unwrap()
    };
    let output = run(&["--options", "tests/fixtures/docs-options.json"]);
    assert!(output.status.success());
    let json = String::from_utf8(output.stdout).unwrap();
    let body = select_body(SOURCE, &RenderOptions::default()).unwrap();
    assert_eq!(json.trim_end(), serde_json::to_string(&body).unwrap());
    assert!(body.text.contains("```mermaid"));
    assert!(!json.contains("PRIVATE"));
    for args in [&["--fences-json"][..], &["--json"], &["--format", "csv"]] {
        let result = run(args);
        assert!(!result.status.success() && result.stdout.is_empty());
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{CriticMarkup, DiagnosticKind, RenderOptions, render, select_body};

#[test]
fn front_matter_values_expand_in_the_selected_markdown() {
    let source = include_str!("fixtures/compatibility/variables.md");
    let options = RenderOptions::default();
    let body = select_body(source, &options).unwrap();
    let document = render(source, &options).unwrap();
    assert!(!body.text.contains("PRIVATE"));
    assert!(
        body.text
            .contains("回次は 7、公開準備は true。未知の {{missing}}。")
    );
    assert!(document.diagnostics.is_empty());
    assert_eq!(document.headings[0].text, "日本語版");
    assert!(document.html.contains("href=\"#日本語版\""));
    assert_eq!(
        document.fences[0].source,
        "{\"edition\": \"日本語版\", \"ready\": true}\n"
    );
    assert_eq!(
        body.source_offset(body.text.find("日本語版").unwrap()),
        None
    );
    for span in body.spans {
        assert_eq!(
            &body.text[span.start..span.end],
            &source[span.source_start..span.source_start + span.end - span.start]
        );
    }
}

#[test]
fn substitution_rechecks_visibility_and_keeps_review_positions() {
    let source = concat!(
        "\u{feff}---\r\nvars:\r\n  show: 公開\r\n  block: internal-only\r\n...",
        "\r\n# {{show}} {++追記++}\r\n\r\n:::{{block}}\r\n{++非公開++}\r\n:::\r\n",
        "\r\n{{show}} [[term:missing]]"
    );
    for critic_markup in [
        CriticMarkup::Accept,
        CriticMarkup::Reject,
        CriticMarkup::Review,
    ] {
        let doc = render(
            source,
            &RenderOptions {
                critic_markup,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!doc.html.contains("非公開"));
        assert_eq!(doc.diagnostics.len(), 1);
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::UnknownTerm);
        assert_eq!(
            doc.diagnostics[0].offset,
            source.find("[[term:missing]]").unwrap()
        );
        if critic_markup == CriticMarkup::Review {
            assert!(doc.html.contains("<ins class=\"critic\">追記</ins>"));
        }
    }
}

#[test]
fn expands_once_and_preserves_unsupported_or_escaped_placeholders() {
    let source = "---\nvars: {key: '{{other}}', other: second, seq: [1], unsafe: \"a\\nb\"}\n---\n{{key}} {{seq}} {{unsafe}} \\{{other}}";
    assert_eq!(
        select_body(source, &RenderOptions::default()).unwrap().text,
        "{{other}} {{seq}} {{unsafe}} \\{{other}}"
    );
}

#[test]
fn toml_variables_and_expansion_limit() {
    let source = "+++\n[vars.product]\nversion = '2.1'\n+++\n# {{product.version}}";
    let options = RenderOptions::default();
    assert_eq!(select_body(source, &options).unwrap().text, "# 2.1");
    let large = format!(
        "---\nvars:\n  key: {}\n---\n{}",
        "x".repeat(65536),
        "{{key}}".repeat(17)
    );
    let error = select_body(&large, &options).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("expanded variables exceed 1 MiB")
    );
}

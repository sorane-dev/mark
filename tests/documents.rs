// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

use serde_json::{Value, json};
#[cfg(feature = "diagrams")]
use sorane_mark::DiagnosticKind;
use sorane_mark::{Document, RenderOptions, render};

const REFERENCE: &str = include_str!("fixtures/reference-ja.md");
const PORTABLE: &str = include_str!("fixtures/portable.toml.md");
const OPTIONS: &str = include_str!("fixtures/options.json");

fn render_fixture(source: &str) -> Document {
    render(
        source,
        &serde_json::from_str::<RenderOptions>(OPTIONS).unwrap(),
    )
    .unwrap()
}

#[cfg(feature = "diagrams")]
#[test]
fn japanese_reference_document_has_stable_full_html_and_outline() {
    let document = render_fixture(REFERENCE);
    let image =
        regex::Regex::new(r#"data:(image/(?:svg\+xml|png));base64,[A-Za-z0-9+/=]+"#).unwrap();
    let normalized = image.replace_all(&document.html, "data:$1;base64,DIAGRAM");
    let expected = include_str!("fixtures/reference-ja.html");
    if cfg!(feature = "browser-mockups") {
        assert_eq!(normalized, expected);
        assert!(document.diagnostics.is_empty());
    } else {
        let mockup = expected
            .lines()
            .find(|line| line.starts_with("<figure class=\"diagram diagram--browser\">"))
            .unwrap();
        let source = concat!(
            "<pre><code class=\"language-browser\">&lt;main&gt;\n",
            "  &lt;h2&gt;施設利用の予約&lt;/h2&gt;\n",
            "  &lt;button disabled&gt;送信&lt;/button&gt;\n",
            "&lt;/main&gt;\n</code></pre>",
        );
        assert_eq!(normalized, expected.replace(mockup, source));
        assert_eq!(document.diagnostics.len(), 1);
        assert_eq!(document.diagnostics[0].kind, DiagnosticKind::InvalidFence);
    }
    assert_eq!(
        document
            .headings
            .iter()
            .map(|heading| heading.id.as_str())
            .collect::<Vec<_>>(),
        [
            "公共施設の利用案内",
            "start",
            "申請前に用意するもの",
            "desk",
            "受付番号",
            "審査",
            "審査の流れ",
            "受付時間の画面見本",
            "料金",
            "利用日",
            "延長",
            "設定例を引き継ぐ",
            "contact",
            "おわりに",
        ]
    );
    assert_eq!(
        document.metadata.unwrap().values["tags"],
        json!(["予約", "窓口"])
    );
    assert_eq!(
        document
            .fences
            .iter()
            .map(|fence| fence.language.as_str())
            .collect::<Vec<_>>(),
        ["mermaid", "bpmn-yaml", "browser", "math", "yaml", "toml"]
    );
    assert!(
        document
            .html
            .ends_with("この文章で利用案内の全項目を確認できました。</p>\n")
    );
}

#[test]
fn toml_portable_document_has_stable_full_html_and_metadata() {
    let document = render_fixture(PORTABLE);
    assert_eq!(document.html, include_str!("fixtures/portable.toml.html"));
    let metadata = document.metadata.unwrap();
    assert_eq!(
        metadata.values["sections"],
        json!([
            {"id": "arrival", "priority": 1}, {"id": "help", "priority": 2}
        ])
    );
    assert_eq!(metadata.values["updated"], "2026-12-12");
    assert!(document.diagnostics.is_empty());
}

#[test]
fn reference_html_survives_realistic_growth_to_24_documents() {
    let body = REFERENCE.splitn(3, "---").nth(2).unwrap();
    // Real bundles include repeated sections, explicit IDs and footnote names.
    let mut source = String::new();
    for index in 0..24 {
        let suffix = format!("-{index}");
        let chapter = body.replace("[^scope]", &format!("[^scope{suffix}]"));
        source.push_str(&chapter);
    }
    let document = render_fixture(&source);
    assert_eq!(document.headings.len(), 14 * 24);
    assert_eq!(document.fences.len(), 6 * 24);
    assert_eq!(
        document
            .html
            .matches("この文章で利用案内の全項目を確認できました。")
            .count(),
        24
    );
    assert_eq!(document.headings.last().unwrap().id, "おわりに-24");
    assert_eq!(
        document
            .html
            .matches("class=\"footnote-definition\"")
            .count(),
        24
    );
}

#[test]
fn cli_json_returns_the_same_document_as_the_library() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let output = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .arg("--json")
        .arg("--options")
        .arg(fixtures.join("options.json"))
        .arg(fixtures.join("reference-ja.md"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        json,
        serde_json::to_value(render_fixture(REFERENCE)).unwrap()
    );
}

#[test]
fn cli_reads_stdin_and_fails_without_partial_html_on_bad_metadata() {
    let run = |source: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(source.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let valid = run("## 問い合わせ {#contact}");
    assert!(valid.status.success());
    assert_eq!(
        String::from_utf8(valid.stdout).unwrap(),
        "<h2 id=\"contact\">問い合わせ</h2>\n"
    );
    let invalid = run("+++\ninvalid metadata\n+++\n\nHidden on failure.");
    assert!(!invalid.status.success());
    assert!(invalid.stdout.is_empty());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("TOML metadata"));
}

#[test]
fn cli_rejects_fences_json_combined_with_format_or_options() {
    let options_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/options.json");
    for extra in [
        vec!["--format", "json"],
        vec!["--options", options_path.to_str().unwrap()],
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .arg("--fences-json")
            .args(extra)
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"# test\n").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("--fences-json cannot be combined with --format or --options"),
            "{stderr}"
        );
    }
}

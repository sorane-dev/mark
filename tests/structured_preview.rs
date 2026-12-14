// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    io::Write,
    process::{Command, Stdio},
};

use sorane_mark::{DiagnosticKind, PreviewFormat, RenderOptions, preview, render};

#[test]
fn json_preserves_number_spelling_member_order_and_repeated_keys() {
    let input = r#"{"a/b~c":123456789012345678901234567890.001e+999,"nested":[{},[],true,null],"key":"漢字","key":"<img src=x>"}"#;
    let html = preview(input, PreviewFormat::Json).unwrap().html;
    assert!(html.contains("$/a~1b~0c"));
    assert!(html.contains("123456789012345678901234567890.001e+999"));
    for (index, value) in ["{}", "[]", "true", "null"].iter().enumerate() {
        assert!(html.contains(&format!("$/nested/{index}</code></th><td><code>{value}")));
    }
    assert_eq!(html.matches("$/key").count(), 2);
    assert!(html.find("漢字").unwrap() < html.find("&lt;img src=x&gt;").unwrap());
    assert!(!html.contains("<img"));
}

#[test]
fn json_rejects_trailing_data_and_invalid_string_escapes() {
    for input in [
        r#"{"a":1}{"b":2}"#,
        r#"["\q"]"#,
        r#"["\ud800"]"#,
        r#"{"a":1,}"#,
    ] {
        assert!(preview(input, PreviewFormat::Json).is_err(), "{input}");
    }
}

#[test]
fn json_lines_use_physical_line_numbers_and_do_not_merge_records() {
    let input = "\u{feff}{\"code\":\"001\"}\r\n\r\n{\"code\":2}\r\n";
    let html = preview(input, PreviewFormat::Jsonl).unwrap().html;
    assert!(html.contains("$/1/code</code></th><td><code>&quot;001&quot;"));
    assert!(html.contains("$/3/code</code></th><td><code>2"));
    assert!(!html.contains("$/2"));
    let error = preview("{}\r\n\r\n{invalid}\r\n", PreviewFormat::Jsonl).unwrap_err();
    assert!(error.message.starts_with("line 3:"), "{error}");
}

#[test]
fn yaml_uses_core_scalars_and_rejects_aliases_duplicate_keys_and_extra_documents() {
    let input = "- off\n- true\n- {key: yes}\n";
    let html = preview(input, PreviewFormat::Yaml).unwrap().html;
    assert!(html.contains("$/0</code></th><td><code>&quot;off&quot;"));
    assert!(html.contains("$/1</code></th><td><code>true"));
    assert!(html.contains("$/2/key</code></th><td><code>&quot;yes&quot;"));
    for invalid in [
        "a: &shared [one]\nb: *shared",
        "key: one\nkey: two\n",
        "---\na: 1\n---\nb: 2\n",
    ] {
        assert!(preview(invalid, PreviewFormat::Yaml).is_err(), "{invalid}");
    }
}

#[test]
fn toml_renders_dates_and_array_tables_with_metadata_rules() {
    let input = "[[events]]\nday = 2026-12-12\n[[events]]\nday = 2026-12-13\n";
    let html = preview(input, PreviewFormat::Toml).unwrap().html;
    assert!(html.contains("$/events/0/day</code></th><td><code>&quot;2026-12-12&quot;"));
    assert!(html.contains("$/events/1/day</code></th><td><code>&quot;2026-12-13&quot;"));
    assert!(preview("limit = inf", PreviewFormat::Toml).is_err());
}

#[test]
fn csv_and_tsv_keep_cell_text_and_quoted_delimiters() {
    let csv = "\u{feff}ID,備考\r\n001,\"first, item\r\nwith \"\"quotes\"\"\"\r\n002,=SUM(1)\r\n";
    let html = preview(csv, PreviewFormat::Csv).unwrap().html;
    assert!(html.contains("<th scope=\"col\"><code>備考</code></th>"));
    assert!(html.contains("<td><code>001</code></td>"));
    assert!(html.contains("first, item\r\nwith &quot;quotes&quot;"));
    assert!(html.contains("<td><code>=SUM(1)</code></td>"));
    let tsv = "ID\tURL\n09\t<script>boom</script>\n";
    let html = preview(tsv, PreviewFormat::Tsv).unwrap().html;
    assert!(html.contains("<td><code>09</code></td><td><code>&lt;script&gt;"));
    assert!(preview("a,b\n1,2,3\n", PreviewFormat::Csv).is_err());
}

#[test]
fn xml_distinguishes_namespaces_positions_and_attributes_and_escapes_text() {
    let input = r#"<r xmlns:p="urn:points" xmlns:q="urn:other"><p:n p:x="&quot;a">A&amp;B</p:n><p:n/><q:n><![CDATA[<script>]]></q:n></r>"#;
    let html = preview(input, PreviewFormat::Xml).unwrap().html;
    assert!(html.contains("/r[1]/{urn:points}n[1]/@{urn:points}x</code></th><td><code>&quot;a"));
    assert!(html.contains("/r[1]/{urn:points}n[1]/text()[1]</code></th><td><code>A&amp;B"));
    assert!(html.contains("/r[1]/{urn:points}n[2]"));
    assert!(html.contains("/r[1]/{urn:other}n[1]/text()[1]</code></th><td><code>&lt;script&gt;"));
    assert!(preview("<r><a></r>", PreviewFormat::Xml).is_err());
    assert!(
        preview(
            "<!DOCTYPE a [<!ENTITY value 'text'>]><a>&value;</a>",
            PreviewFormat::Xml
        )
        .is_err()
    );
}

#[test]
fn size_depth_field_and_rendered_size_limits_are_explicit() {
    let large = "x".repeat((1 << 20) + 1);
    assert!(
        preview(&large, PreviewFormat::Json)
            .unwrap_err()
            .message
            .contains("1 MiB")
    );
    let deep = format!("{}null{}", "[".repeat(32), "]".repeat(32));
    assert!(
        preview(&deep, PreviewFormat::Json)
            .unwrap_err()
            .message
            .contains("32 levels")
    );
    let deep = format!("{}{}", "<a>".repeat(33), "</a>".repeat(33));
    assert!(
        preview(&deep, PreviewFormat::Xml)
            .unwrap_err()
            .message
            .contains("32 levels")
    );
    let too_many = format!("[{}0]", "0,".repeat(1_000));
    assert!(
        preview(&too_many, PreviewFormat::Json)
            .unwrap_err()
            .message
            .contains("1,000 fields")
    );
    let too_many = format!("{}last\n", "field,".repeat(1_000));
    assert!(
        preview(&too_many, PreviewFormat::Csv)
            .unwrap_err()
            .message
            .contains("1,000 fields")
    );
    let escaped = format!(r#""{}""#, "&".repeat(450_000));
    assert!(
        preview(&escaped, PreviewFormat::Json)
            .unwrap_err()
            .message
            .contains("2 MiB")
    );
}

#[test]
fn markdown_uses_the_same_preview_and_falls_back_to_code_with_a_diagnostic() {
    let source = concat!(
        "## 本文\n\n",
        "```json\n{\"name\":\"案内\"}\n```\n\n",
        "```json preview\n{\"name\":\"案内\"}\n```\n\n",
        "```xml preview\n<broken>\n```",
    );
    let doc = render(source, &RenderOptions::default()).unwrap();
    let direct = preview("{\"name\":\"案内\"}", PreviewFormat::Json).unwrap();
    assert!(doc.html.contains(&direct.html));
    assert_eq!(doc.html.matches("sorane-data-preview").count(), 1);
    assert!(doc.html.contains("<pre><code class=\"language-json\">"));
    assert!(
        doc.html
            .contains("<pre><code class=\"language-xml\">&lt;broken&gt;")
    );
    assert_eq!(doc.fences[1].info, "json preview");
    assert_eq!(doc.diagnostics.len(), 1);
    assert_eq!(
        doc.diagnostics[0].kind,
        DiagnosticKind::InvalidStructuredPreview
    );
    assert_eq!(doc.diagnostics[0].offset, source.find("```xml").unwrap());
}

#[test]
fn cli_reads_explicit_format_from_stdin_as_html_or_json() {
    let input = "{\"code\":9007199254740993}\n";
    let expected = preview(input, PreviewFormat::Jsonl).unwrap();
    for (mode, output) in [
        (Vec::new(), expected.html.clone()),
        (
            vec!["--json"],
            format!("{}\n", serde_json::to_string(&expected).unwrap()),
        ),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .args(["--format", "ndjson", "-"])
            .args(mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(result.stdout, output.as_bytes());
    }
}

#[test]
#[ignore = "requires the pinned JSONTestSuite; run scripts/test-markup-corpora.sh"]
fn json_test_suite() {
    let test_dir = std::env::var_os("SORANE_JSON_TEST_SUITE").expect("JSONTestSuite directory");
    let mut passed = [0; 3];
    let mut failures = Vec::new();
    for entry in std::fs::read_dir(test_dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let accepted = std::str::from_utf8(&bytes)
            .is_ok_and(|source| preview(source, PreviewFormat::Json).is_ok());
        match name.as_bytes()[0] {
            b'y' if accepted => passed[0] += 1,
            b'n' if !accepted => passed[1] += 1,
            b'i' => passed[2] += 1,
            _ => failures.push(format!("{name}: acceptance was {accepted}")),
        }
    }
    failures.sort_unstable();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(passed, [95, 188, 35], "pinned corpus counts");
    println!(
        "JSONTestSuite: {} accepted, {} rejected, {} implementation-defined exercised",
        passed[0], passed[1], passed[2],
    );
}

#[test]
fn json_preview_handles_nested_empty_containers_escaped_keys_and_repeated_keys() {
    let input = r#"{"a/b~c":{},"arr":[],"dup":1,"dup":9007199254740993,"str":"line\n\"q\""}"#;
    let table = preview(input, PreviewFormat::Json).unwrap();
    assert!(table.html.contains("$/a~1b~0c"));
    assert!(table.html.contains("<code>{}</code>"));
    assert!(table.html.contains("<code>[]</code>"));
    assert_eq!(table.html.matches("$/dup").count(), 2);
    assert!(table.html.contains("<code>1</code>"));
    assert!(table.html.contains("<code>9007199254740993</code>"));
    assert!(table.html.contains(r"&quot;line\n\&quot;q\&quot;&quot;"));
    assert!(preview("<!DOCTYPE r [<!ENTITY a 'x'>]><r/>", PreviewFormat::Xml).is_err());
}

#[test]
fn structured_preview_fences_support_titles_and_disclosure_layouts() {
    let source = concat!(
        "```json preview title=\"Response\" layout=tree source=full\n",
        "{\"status\":\"ok\",\"items\":[{\"id\":1},{\"id\":2}]}\n",
        "```\n\n",
        "```jsonl preview layout=tree\n",
        "{\"seq\":1,\"name\":\"first\"}\n\n{\"seq\":2,\"name\":\"second\"}\n",
        "```\n\n",
        "```xml preview layout=tree\n",
        "<p:r xmlns:p=\"http://example.org/ns\" p:v=\"1\"><p:item>hello</p:item></p:r>\n",
        "```\n\n",
        "```csv title=\"Sales\" layout=tree source=full\n",
        "Account,Total\nAlice,120\nBob,95\n",
        "```\n\n",
        "```yaml preview layout=source\n",
        "env: prod\n",
        "```\n",
    );
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    for expected in [
        "<figure class=\"spec-preview\"><figcaption>Response</figcaption>",
        "<dt>Format</dt><dd>JSON</dd>",
        "<summary>$/items</summary>",
        "<dt>0/id</dt><dd>1</dd>",
        "<details class=\"spec-source\"><summary>Original JSON</summary>",
        "<code class=\"language-json\">",
        "<summary>Line 1</summary>",
        "<summary>Line 3</summary>",
        "<summary>/{http://example.org/ns}r[1]/{http://example.org/ns}item[1]</summary>",
        "<dt>text()[1]</dt><dd>hello</dd>",
        "<figcaption>Sales</figcaption>",
        "<summary>Row 1: Alice</summary>",
        "<code class=\"language-csv\">",
        "<code class=\"language-yaml\">env: prod",
    ] {
        assert!(
            doc.html.contains(expected),
            "missing {expected} in {}",
            doc.html
        );
    }

    let invalid = render(
        "```json preview layout=bogus\n{\"a\":1}\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert_eq!(invalid.diagnostics.len(), 1);
    assert_eq!(
        invalid.diagnostics[0].kind,
        DiagnosticKind::InvalidStructuredPreview
    );
    assert!(invalid.html.contains("<pre><code class=\"language-json\">"));
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{RenderOptions, render};

#[test]
fn emit_source_lines_disabled_by_default() {
    let md = "---\ntitle: Test\n---\n\n# Heading\n\nParagraph.\n";
    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(!doc.html.contains("data-source-line="), "{}", doc.html);
    assert!(!doc.html.contains("sorane-sl:"), "{}", doc.html);
}

#[test]
fn emit_source_lines_maps_blocks_past_front_matter() {
    let md = "\
---
title: Guide
---

# Title

:::toc

Intro paragraph.

- Item 1
- Item 2

| A | B |
| --- | --- |
| 1 | 2 |

> Quote text

```rust
fn main() {}
```

:::note Heads up
Callout body
:::

---

Ref[^1].

[^1]: Footnote body.
";
    let opts = RenderOptions {
        emit_source_lines: true,
        ..RenderOptions::default()
    };
    let doc = render(md, &opts).unwrap();
    assert!(
        !doc.html.contains("sorane-sl:"),
        "leaked marker: {}",
        doc.html
    );

    // Line 1: ---, Line 2: title: Guide, Line 3: ---, Line 4: blank
    assert!(
        doc.html
            .contains(r#"<h1 id="title" data-source-line="5">Title</h1>"#),
        "heading line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(
            r#"<nav class="table-of-contents" aria-label="Table of contents" data-source-line="7">"#
        ),
        "TOC line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<p data-source-line="9">Intro paragraph.</p>"#),
        "paragraph line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"<ul data-source-line="11">"#),
        "list line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<li data-source-line="11">Item 1</li>"#),
        "item 1 line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<li data-source-line="12">Item 2</li>"#),
        "item 2 line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"<table data-source-line="14">"#),
        "table line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"<blockquote data-source-line="18">"#),
        "blockquote line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"data-source-line="20""#),
        "code block line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(
            r#"<aside class="callout callout-note" data-callout="note" data-source-line="24">"#
        ),
        "callout line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"<hr data-source-line="28"/>"#),
        "hr line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"<p data-source-line="30">Ref"#),
        "ref paragraph line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"class="footnote-definition" id="sorane-fn-1" role="doc-footnote" data-source-line="32""#),
        "footnote line mismatch: {}",
        doc.html
    );
}

#[test]
fn emit_source_lines_preserves_table_spans_and_escapes_spoofed_comments() {
    let md = "\
| H1 | H2 |
| --- | --- |
| A <!-- colspan:2 --> | |

<!--sorane-sl:999-->

Real paragraph.
";
    let opts = RenderOptions {
        emit_source_lines: true,
        ..RenderOptions::default()
    };
    let doc = render(md, &opts).unwrap();
    assert!(
        doc.html.contains(r#"<table data-source-line="1">"#),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains("colspan=\"2\""),
        "table_spans broken: {}",
        doc.html
    );
    assert!(
        doc.html.contains("&lt;!--sorane-sl:999--&gt;"),
        "spoofed comment not escaped: {}",
        doc.html
    );
    assert!(
        !doc.html.contains(r#"data-source-line="999""#),
        "{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<p data-source-line="7">Real paragraph.</p>"#),
        "{}",
        doc.html
    );
}

#[test]
fn emit_source_lines_handles_layout_containers_and_fences() {
    let md = "\
:::columns cols=2
Left
:::columnbreak
Right
:::

```json preview
{\"k\": \"v\"}
```
";
    let opts = RenderOptions {
        emit_source_lines: true,
        ..RenderOptions::default()
    };
    let doc = render(md, &opts).unwrap();
    assert!(!doc.html.contains("sorane-sl:"), "{}", doc.html);
    assert!(
        doc.html.contains(r#"data-source-line="1""#),
        "columns line mismatch: {}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"data-source-line="7""#),
        "preview fence line mismatch: {}",
        doc.html
    );
}

#[cfg(feature = "lsp")]
mod lsp_tests {
    use std::{
        env, fs,
        io::{BufRead, BufReader, BufWriter, Write},
        process::{Command, Stdio},
        time::{SystemTime, UNIX_EPOCH},
    };

    use serde_json::{Value, json};

    fn send_msg(writer: &mut impl Write, value: &Value) {
        let body = serde_json::to_vec(value).unwrap();
        write!(writer, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        writer.write_all(&body).unwrap();
        writer.flush().unwrap();
    }

    fn read_msg(reader: &mut impl BufRead) -> Value {
        let mut content_length = None;
        let mut line = String::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line).unwrap();
            assert!(n > 0, "unexpected EOF from sorane-lsp");
            let trimmed = line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                break;
            }
            if let Some((name, val)) = trimmed.split_once(':')
                && name.trim().eq_ignore_ascii_case("content-length")
            {
                content_length = Some(val.trim().parse::<usize>().unwrap());
            }
        }
        let len = content_length.expect("Content-Length header");
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    }

    fn wait_response(reader: &mut impl BufRead, id: i64) -> Value {
        loop {
            let msg = read_msg(reader);
            if msg.get("id").and_then(Value::as_i64) == Some(id) {
                return msg;
            }
        }
    }

    #[test]
    fn lsp_semantic_tokens_codelens_fixall_watch_and_custom_requests() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let ws = env::temp_dir().join(format!("sorane-lsp-editor-{stamp}"));
        fs::create_dir_all(&ws).unwrap();
        let config_path = ws.join("sorane-mark.toml");
        fs::write(
            &config_path,
            "[options]\naudience = \"external\"\n\n[profiles.internal.options]\naudience = \"internal\"\n",
        )
        .unwrap();
        let doc_a = ws.join("a.md");
        let doc_b = ws.join("b.md");
        let text_a = "\
---
vars:
  ver: \"2.0\"
---

# Spec Title {#spec-top}

### Skipped heading

Version {{vars.ver}} with {漢字|かんじ} and @policy:POL-1 and [[req:REQ-1]].

:::internal-only
Secret text
:::

```policy
- id: POL-1
  title: Auth Policy
```

:::requirement{id=REQ-1 level=MUST}
System must verify tokens.
:::
";
        let text_b = "See @policy:POL-1 and [[req:REQ-1]].\n";
        fs::write(&doc_a, text_a).unwrap();
        fs::write(&doc_b, text_b).unwrap();

        let root_uri = format!("file://{}", ws.display());
        let uri_a = format!("file://{}", doc_a.display());
        let uri_b = format!("file://{}", doc_b.display());
        let config_uri = format!("file://{}", config_path.display());

        let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut writer = BufWriter::new(child.stdin.take().unwrap());
        let mut reader = BufReader::new(child.stdout.take().unwrap());

        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "rootUri": root_uri,
                    "capabilities": {}
                }
            }),
        );
        let init = wait_response(&mut reader, 1);
        assert!(
            init["result"]["capabilities"]["semanticTokensProvider"]["full"].as_bool()
                == Some(true)
        );
        assert!(init["result"]["capabilities"]["codeLensProvider"].is_object());
        assert!(init["result"]["capabilities"]["executeCommandProvider"]["commands"].is_array());

        send_msg(
            &mut writer,
            &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
        );
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "method": "textDocument/didOpen",
                "params": {
                    "textDocument": { "uri": uri_a, "languageId": "markdown", "version": 1, "text": text_a }
                }
            }),
        );
        let _ = read_msg(&mut reader); // publishDiagnostics

        // semanticTokens/full: verify non-empty tokens & deprecated modifier (bit 2 => 4) on :::internal-only
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "textDocument/semanticTokens/full",
                "params": { "textDocument": { "uri": uri_a } }
            }),
        );
        let sem = wait_response(&mut reader, 2);
        let data = sem["result"]["data"].as_array().expect("tokens array");
        assert!(!data.is_empty() && data.len().is_multiple_of(5));
        let has_deprecated = data
            .chunks(5)
            .any(|c| (c[4].as_u64().unwrap_or(0) & 4) != 0);
        assert!(
            has_deprecated,
            "expected deprecated modifier on :::internal-only block"
        );

        // codeLens: policy POL-1 and req REQ-1 should both see 2 refs (1 in a.md, 1 in b.md)
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "textDocument/codeLens",
                "params": { "textDocument": { "uri": uri_a } }
            }),
        );
        let lens = wait_response(&mut reader, 3);
        let lenses = lens["result"].as_array().expect("codelens array");
        assert!(
            lenses
                .iter()
                .any(|l| l["command"]["title"] == "2 references"),
            "expected '2 references' lens: {lenses:?}"
        );

        // codeAction source.fixAll.soraneMark fixes the skipped heading
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "textDocument/codeAction",
                "params": {
                    "textDocument": { "uri": uri_a },
                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 20, "character": 0 } },
                    "context": { "diagnostics": [], "only": ["source.fixAll.soraneMark"] }
                }
            }),
        );
        let actions = wait_response(&mut reader, 4);
        let arr = actions["result"].as_array().expect("actions array");
        assert!(
            arr.iter().any(|a| a["kind"] == "source.fixAll.soraneMark"),
            "expected source.fixAll.soraneMark action: {arr:?}"
        );

        // executeCommand sorane.fixAll
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "workspace/executeCommand",
                "params": { "command": "sorane.fixAll", "arguments": [uri_a] }
            }),
        );
        let fix_res = wait_response(&mut reader, 5);
        assert!(fix_res["result"]["applied"].as_u64().unwrap_or(0) >= 1);

        // sorane/listProfiles & sorane/setProfile
        send_msg(
            &mut writer,
            &json!({ "jsonrpc": "2.0", "id": 6, "method": "sorane/listProfiles", "params": {} }),
        );
        let profiles = wait_response(&mut reader, 6);
        assert_eq!(profiles["result"]["availableProfiles"], json!(["internal"]));

        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "sorane/setProfile",
                "params": { "profile": "internal" }
            }),
        );
        let set_prof = wait_response(&mut reader, 7);
        assert_eq!(set_prof["result"]["activeProfile"], "internal");
        assert_eq!(set_prof["result"]["audience"], "internal");

        // sorane/renderPreview includes data-source-line and internal-only text
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "sorane/renderPreview",
                "params": {
                    "textDocument": { "uri": uri_a },
                    "theme": "light",
                    "emitSourceLines": true
                }
            }),
        );
        let preview = wait_response(&mut reader, 8);
        let preview_html = preview["result"]["html"].as_str().expect("preview html");
        assert!(preview_html.contains("data-source-line="), "{preview_html}");
        assert!(preview_html.contains("Secret text"), "{preview_html}");

        // sorane/specGraph mermaid format
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "sorane/specGraph",
                "params": { "format": "mermaid" }
            }),
        );
        let graph = wait_response(&mut reader, 9);
        assert!(
            graph["result"]["content"]
                .as_str()
                .unwrap_or("")
                .contains("flowchart")
        );

        // didChangeWatchedFiles updates closed file b.md and reloads config
        fs::write(&doc_b, "Updated without refs.\n").unwrap();
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "method": "workspace/didChangeWatchedFiles",
                "params": {
                    "changes": [
                        { "uri": uri_b, "type": 2 },
                        { "uri": config_uri, "type": 2 }
                    ]
                }
            }),
        );
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 10,
                "method": "textDocument/codeLens",
                "params": { "textDocument": { "uri": uri_a } }
            }),
        );
        let lens2 = wait_response(&mut reader, 10);
        let lenses2 = lens2["result"].as_array().expect("codelens array");
        assert!(
            lenses2
                .iter()
                .any(|l| l["command"]["title"] == "1 reference"),
            "expected updated '1 reference' lens after watching b.md: {lenses2:?}"
        );

        send_msg(
            &mut writer,
            &json!({ "jsonrpc": "2.0", "id": 99, "method": "shutdown", "params": null }),
        );
        let _ = wait_response(&mut reader, 99);
        send_msg(
            &mut writer,
            &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
        );
        let status = child.wait().unwrap();
        assert!(status.success());

        let _ = fs::remove_dir_all(&ws);
    }
}

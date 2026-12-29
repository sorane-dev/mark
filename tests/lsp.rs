// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "lsp")]

use std::{
    io::{BufRead, BufReader, BufWriter, Write},
    process::{Command, Stdio},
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

fn find_pos(text: &str, needle: &str) -> Value {
    let offset = text.find(needle).expect("needle in test document");
    let before = &text[..offset];
    let line = before.bytes().filter(|&b| b == b'\n').count();
    let line_start = before.rfind('\n').map_or(0, |p| p + 1);
    let character: usize = text[line_start..offset].chars().map(char::len_utf16).sum();
    json!({ "line": line, "character": character })
}

fn find_pos_after(text: &str, needle: &str) -> Value {
    let offset = text.rfind(needle).expect("needle in test document") + needle.len();
    let before = &text[..offset];
    let line = before.bytes().filter(|&b| b == b'\n').count();
    let line_start = before.rfind('\n').map_or(0, |p| p + 1);
    let character: usize = text[line_start..offset].chars().map(char::len_utf16).sum();
    json!({ "line": line, "character": character })
}

#[test]
fn lsp_full_lifecycle_diagnostics_symbols_completions_definition_and_hover() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut writer = BufWriter::new(child.stdin.take().unwrap());
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    // 1. initialize + initialized
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "initializationOptions": {
                    "options": {
                        "bibliographies": {
                            "library.bib": "@book{knuth1984, title={The TeXbook}, author={Knuth, Donald}, year={1984}}"
                        },
                        "glossary": {
                            "receipt": {
                                "title": "受付票",
                                "href": "/glossary/receipt",
                                "description": "窓口で発行される番号札"
                            }
                        },
                        "note_links": {
                            "guide": {
                                "href": "/guide.html",
                                "headings": {}
                            }
                        }
                    }
                }
            }
        }),
    );
    let init_resp = read_msg(&mut reader);
    assert_eq!(init_resp["id"], 1);
    assert_eq!(
        init_resp["result"]["capabilities"]["positionEncoding"],
        "utf-16"
    );
    assert_eq!(
        init_resp["result"]["capabilities"]["documentSymbolProvider"],
        true
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "initialized",
            "params": {}
        }),
    );

    // 2. didOpen with Japanese Markdown, vars, crossref, glossary, footnote, and lint issues.
    let uri = "file:///doc/sample.md";
    let doc = concat!(
        "---\n",
        "title: 手続き案内\n",
        "bibliography: library.bib\n",
        "vars:\n",
        "  release:\n",
        "    version: \"2.1\"\n",
        "---\n\n",
        "# 全体概要\n\n",
        "## 手続 {#apply}\n\n",
        "版 {{vars.release.version}} の案内🦀です。[[term:receipt]] と [詳細](#apply) と [欠損](#missing) と @fig:flow と [@knuth1984] と [^n1]。\n\n",
        "構成図 {#fig:flow}\n\n",
        "![](no-alt.png)\n\n",
        "TODO: あとで消す\n\n",
        "[^n1]: 窓口の受付時間は平日9時です。\n\n",
        "補完1: [x](#\n",
        "補完2: @\n",
        "補完3: [[term:\n",
        "補完4: {{vars.\n",
        "補完5: [@\n",
        "補完6: [[\n",
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": doc
                }
            }
        }),
    );
    let diag_notif = read_msg(&mut reader);
    assert_eq!(diag_notif["method"], "textDocument/publishDiagnostics");
    assert_eq!(diag_notif["params"]["uri"], uri);
    let diags = diag_notif["params"]["diagnostics"].as_array().unwrap();
    let codes: Vec<&str> = diags.iter().filter_map(|d| d["code"].as_str()).collect();
    assert!(codes.contains(&"broken-fragment-link"), "{diags:?}");
    assert!(codes.contains(&"missing-image-alt"), "{diags:?}");
    assert!(codes.contains(&"draft-marker"), "{diags:?}");

    // Check UTF-16 range for draft-marker ("TODO").
    let todo_diag = diags.iter().find(|d| d["code"] == "draft-marker").unwrap();
    assert_eq!(todo_diag["range"]["start"], find_pos(doc, "TODO"));

    // 3. documentSymbol (nested h1 -> h2)
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/documentSymbol",
            "params": { "textDocument": { "uri": uri } }
        }),
    );
    let sym_resp = read_msg(&mut reader);
    assert_eq!(sym_resp["id"], 2);
    let symbols = sym_resp["result"].as_array().unwrap();
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0]["name"], "全体概要");
    assert_eq!(symbols[0]["detail"], "#全体概要");
    assert_eq!(symbols[0]["children"].as_array().unwrap().len(), 1);
    assert_eq!(symbols[0]["children"][0]["name"], "手続");
    assert_eq!(symbols[0]["children"][0]["detail"], "#apply");

    // 4. completions: fragment, crossref, term, vars, citation, wiki note
    for (req_id, trigger, expected_label) in [
        (3, "](#", "apply"),
        (4, "補完2: @", "fig:flow"),
        (5, "[[term:", "receipt"),
        (6, "{{vars.", "vars.release.version"),
        (7, "補完5: [@", "knuth1984"),
        (8, "補完6: [[", "guide"),
    ] {
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "textDocument/completion",
                "params": {
                    "textDocument": { "uri": uri },
                    "position": find_pos_after(doc, trigger)
                }
            }),
        );
        let resp = read_msg(&mut reader);
        assert_eq!(resp["id"], req_id);
        let labels: Vec<&str> = resp["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        assert!(
            labels.contains(&expected_label),
            "trigger {trigger:?} missing {expected_label:?} in {labels:?}"
        );
    }

    // 5. definition jumps: #apply, @fig:flow, [^n1], {{vars.release.version}}
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": uri },
                "position": find_pos(doc, "(#apply)")
            }
        }),
    );
    let def_apply = read_msg(&mut reader);
    assert_eq!(
        def_apply["result"]["range"]["start"],
        find_pos(doc, "## 手続 {#apply}")
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": uri },
                "position": find_pos(doc, "@fig:flow")
            }
        }),
    );
    let def_fig = read_msg(&mut reader);
    assert_eq!(
        def_fig["result"]["range"]["start"],
        find_pos(doc, "構成図 {#fig:flow}")
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": uri },
                "position": find_pos(doc, "[^n1]。")
            }
        }),
    );
    let def_fn = read_msg(&mut reader);
    assert_eq!(
        def_fn["result"]["range"]["start"],
        find_pos(doc, "[^n1]: 窓口")
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": uri },
                "position": find_pos(doc, "vars.release.version")
            }
        }),
    );
    let def_var = read_msg(&mut reader);
    assert_eq!(
        def_var["result"]["range"]["start"],
        find_pos(doc, "version: \"2.1\"")
    );

    // 6. hover: [[term:receipt]], {{vars.release.version}}, #apply
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": uri },
                "position": find_pos(doc, "[[term:receipt]]")
            }
        }),
    );
    let hover_term = read_msg(&mut reader);
    assert!(
        hover_term["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("受付票")
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": uri },
                "position": find_pos(doc, "vars.release.version")
            }
        }),
    );
    let hover_var = read_msg(&mut reader);
    assert!(
        hover_var["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("2.1")
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": uri },
                "position": find_pos(doc, "(#apply)")
            }
        }),
    );
    let hover_link = read_msg(&mut reader);
    assert!(
        hover_link["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("手続")
    );

    // 7. didChange clears fixed issues
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "text": "# 完了\n\n問題のない本文です。\n" }]
            }
        }),
    );
    let clean_diag = read_msg(&mut reader);
    assert_eq!(clean_diag["params"]["diagnostics"], json!([]));

    // 8. didClose emits empty diagnostics
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didClose",
            "params": { "textDocument": { "uri": uri } }
        }),
    );
    let close_diag = read_msg(&mut reader);
    assert_eq!(close_diag["params"]["diagnostics"], json!([]));

    // 9. shutdown + exit
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 16,
            "method": "shutdown",
            "params": null
        }),
    );
    let shutdown_resp = read_msg(&mut reader);
    assert_eq!(shutdown_resp["id"], 16);
    assert_eq!(shutdown_resp["result"], Value::Null);

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "exit",
            "params": null
        }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

struct LspTempDir(std::path::PathBuf);

impl Drop for LspTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn path_to_uri(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    if raw.starts_with('/') {
        format!("file://{raw}")
    } else {
        format!("file:///{raw}")
    }
}

#[test]
fn lsp_workspace_cross_file_navigation_symbols_and_code_actions() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sorane-lsp-ws-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::create_dir_all(dir.join("guides")).unwrap();
    let _guard = LspTempDir(dir.clone());

    std::fs::write(dir.join(".git/secret.md"), "# Secret Git Heading\n").unwrap();
    let index_path = dir.join("index.md");
    let guide_path = dir.join("guides/setup.md");

    let index_text = concat!(
        "# Portal Home {#home}\n\n",
        "Read [Guide](guides/setup.md#install) or [[guides/setup#verify]].\n\n",
        "C1: [[\n",
        "C2: [[guides/setup#\n",
        "C3: [g](\n",
        "C4: [g](guides/setup.md#\n",
    );
    let guide_text = concat!(
        "---\n",
        "title: Setup Guide\n",
        "---\n\n",
        "# Setup Guide\n\n",
        "## Install Steps {#install}\n\n",
        "## Verify {#verify}\n\n",
        "Architecture {#fig:arch}\n",
    );
    std::fs::write(&index_path, index_text).unwrap();
    std::fs::write(&guide_path, guide_text).unwrap();

    let index_uri = path_to_uri(&index_path);
    let guide_uri = path_to_uri(&guide_path);
    let root_uri = path_to_uri(&dir);

    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut writer = BufWriter::new(child.stdin.take().unwrap());
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    // 1. initialize with rootUri
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "rootUri": root_uri
            }
        }),
    );
    let init_resp = read_msg(&mut reader);
    assert_eq!(
        init_resp["result"]["capabilities"]["workspaceSymbolProvider"],
        true
    );
    assert_eq!(
        init_resp["result"]["capabilities"]["codeActionProvider"]["codeActionKinds"],
        json!(["quickfix", "source.fixAll", "source.fixAll.soraneMark"])
    );
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
    );

    // 2. workspace/symbol finds indexed headings/labels and excludes .git
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "workspace/symbol",
            "params": { "query": "" }
        }),
    );
    let ws_all = read_msg(&mut reader);
    let sym_names: Vec<&str> = ws_all["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["name"].as_str())
        .collect();
    assert!(sym_names.contains(&"Portal Home"), "{sym_names:?}");
    assert!(sym_names.contains(&"Install Steps"), "{sym_names:?}");
    assert!(sym_names.contains(&"fig:arch"), "{sym_names:?}");
    assert!(!sym_names.contains(&"Secret Git Heading"), "{sym_names:?}");

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "workspace/symbol",
            "params": { "query": "install" }
        }),
    );
    let ws_filtered = read_msg(&mut reader);
    let filtered = ws_filtered["result"].as_array().unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0]["location"]["uri"], guide_uri);

    // 3. Open index.md and test cross-file completions, definition, and hover
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": index_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": index_text
                }
            }
        }),
    );
    let _diag = read_msg(&mut reader);

    for (req_id, trigger, expected) in [
        (4, "C1: [[", "guides/setup"),
        (5, "C2: [[guides/setup#", "install"),
        (6, "C3: [g](", "guides/setup.md"),
        (7, "C4: [g](guides/setup.md#", "verify"),
    ] {
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "textDocument/completion",
                "params": {
                    "textDocument": { "uri": index_uri },
                    "position": find_pos_after(index_text, trigger)
                }
            }),
        );
        let resp = read_msg(&mut reader);
        let labels: Vec<&str> = resp["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        assert!(
            labels.contains(&expected),
            "trigger {trigger:?} missing {expected:?} in {labels:?}"
        );
    }

    // Cross-file definition for [Guide](guides/setup.md#install)
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": index_uri },
                "position": find_pos(index_text, "guides/setup.md#install")
            }
        }),
    );
    let def_md = read_msg(&mut reader);
    assert_eq!(def_md["result"]["uri"], guide_uri);
    assert_eq!(
        def_md["result"]["range"]["start"],
        find_pos(guide_text, "## Install Steps")
    );

    // Cross-file definition and hover for [[guides/setup#verify]]
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": index_uri },
                "position": find_pos(index_text, "guides/setup#verify")
            }
        }),
    );
    let def_wiki = read_msg(&mut reader);
    assert_eq!(def_wiki["result"]["uri"], guide_uri);
    assert_eq!(
        def_wiki["result"]["range"]["start"],
        find_pos(guide_text, "## Verify")
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": index_uri },
                "position": find_pos(index_text, "guides/setup#verify")
            }
        }),
    );
    let hover_wiki = read_msg(&mut reader);
    let hover_md = hover_wiki["result"]["contents"]["value"].as_str().unwrap();
    assert!(hover_md.contains("Setup Guide"), "{hover_md}");
    assert!(hover_md.contains("Verify"), "{hover_md}");

    // 4. Live unsaved didChange in guides/setup.md immediately reflects in cross-file completion
    let updated_guide = format!("{guide_text}\n## Live Unsaved {{#live-sec}}\n");
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": guide_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": guide_text
                }
            }
        }),
    );
    let _guide_diag1 = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": guide_uri, "version": 2 },
                "contentChanges": [{ "text": updated_guide }]
            }
        }),
    );
    let _guide_diag2 = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": index_uri },
                "position": find_pos_after(index_text, "C2: [[guides/setup#")
            }
        }),
    );
    let live_comp = read_msg(&mut reader);
    let live_labels: Vec<&str> = live_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert!(live_labels.contains(&"live-sec"), "{live_labels:?}");

    // 5. Code Actions / Quick Fixes across lint rules
    let fixable_uri = path_to_uri(&dir.join("fixme.md"));
    let fixable_doc = concat!(
        "# Top {#top}\n\n",
        "### Skipped\n\n",
        "![](hero-banner.png)\n\n",
        "```mermaid\nflowchart LR\n  A-->B\n```\n\n",
        "[](#top)\n\n",
        "[Bad](#topp)\n\n",
        "TODO: remove me\n\n",
        "token AKIAIOSFODNN7EXAMPLE\n\n",
        "[^unused]: dead footnote\n",
    );
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": fixable_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": fixable_doc
                }
            }
        }),
    );
    let _fix_diag = read_msg(&mut reader);

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": fixable_uri },
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 30, "character": 0 }
                },
                "context": {
                    "diagnostics": [],
                    "only": ["quickfix"]
                }
            }
        }),
    );
    let actions_resp = read_msg(&mut reader);
    let actions = actions_resp["result"].as_array().unwrap();
    let titles: Vec<&str> = actions.iter().filter_map(|a| a["title"].as_str()).collect();
    for expected in [
        "Change heading level to h2",
        "Add alt text \"hero banner\"",
        "Add alt attribute for `mermaid` fence",
        "Add link text \"Top\"",
        "Replace with \"#top\"",
        "Wrap line in :::internal-only container",
        "Remove draft marker",
        "Redact secret with [redacted: ...]",
        "Remove unused footnote definition",
    ] {
        assert!(
            titles.contains(&expected),
            "missing quickfix {expected:?} in {titles:?}"
        );
    }

    // Verify specific quickfix edits: heading-level-skip and secret redaction
    let skip_action = actions
        .iter()
        .find(|a| a["title"] == "Change heading level to h2")
        .unwrap();
    assert_eq!(skip_action["isPreferred"], true);
    let skip_edit = &skip_action["edit"]["changes"][&fixable_uri][0];
    assert_eq!(skip_edit["newText"], "##");
    assert_eq!(
        skip_edit["range"]["start"],
        find_pos(fixable_doc, "### Skipped")
    );

    let secret_action = actions
        .iter()
        .find(|a| a["title"] == "Redact secret with [redacted: ...]")
        .unwrap();
    let secret_edit = &secret_action["edit"]["changes"][&fixable_uri][0];
    assert_eq!(secret_edit["newText"], "[redacted: AKIAIOSFODNN7EXAMPLE]");

    // Single-line range filter returns only overlapping issue actions
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": fixable_uri },
                "range": {
                    "start": find_pos(fixable_doc, "### Skipped"),
                    "end": find_pos(fixable_doc, "### Skipped")
                }
            }
        }),
    );
    let scoped = read_msg(&mut reader);
    let scoped_titles: Vec<&str> = scoped["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["title"].as_str())
        .collect();
    assert_eq!(scoped_titles, vec!["Change heading level to h2"]);

    // shutdown + exit
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "shutdown",
            "params": null
        }),
    );
    let shutdown_resp = read_msg(&mut reader);
    assert_eq!(shutdown_resp["result"], Value::Null);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

#[test]
fn lsp_provides_fence_language_attribute_completions_and_hover() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("sorane-lsp-fence-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let _guard = LspTempDir(dir.clone());
    let doc_path = dir.join("ops.md");
    let initial = concat!(
        "# Operations Runbook\n\n",
        "```tf\n",
        "```\n\n",
        "```k8s preview \n",
        "```\n\n",
        "```nginx preview\n",
        "server { listen 80; }\n",
        "```\n",
    );
    std::fs::write(&doc_path, initial).unwrap();
    let doc_uri = path_to_uri(&doc_path);

    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
                "processId": null,
                "rootUri": path_to_uri(&dir),
                "capabilities": {}
            }
        }),
    );
    let init = read_msg(&mut reader);
    let triggers = init["result"]["capabilities"]["completionProvider"]["triggerCharacters"]
        .as_array()
        .unwrap();
    assert!(triggers.contains(&json!("`")));
    assert!(triggers.contains(&json!("=")));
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
                "textDocument": {
                    "uri": doc_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": initial
                }
            }
        }),
    );
    let _diag = read_msg(&mut reader);

    // 1. Typing ```tf completes tfplan preview
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": doc_uri },
                "position": { "line": 2, "character": 5 }
            }
        }),
    );
    let tf_comp = read_msg(&mut reader);
    let tf_labels: Vec<&str> = tf_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert!(tf_labels.contains(&"tfplan preview"), "{tf_labels:?}");

    // 2. Typing ```k8s preview  completes attribute options
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": doc_uri },
                "position": { "line": 5, "character": 15 }
            }
        }),
    );
    let k8s_comp = read_msg(&mut reader);
    let k8s_labels: Vec<&str> = k8s_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    for expected in [
        "kind=",
        "namespace=",
        "mask=false",
        "layout=tree",
        "source=full",
    ] {
        assert!(
            k8s_labels.contains(&expected),
            "missing {expected} in {k8s_labels:?}"
        );
    }

    // 3. Hovering on ```nginx preview returns fence docs
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": doc_uri },
                "position": find_pos(initial, "nginx preview")
            }
        }),
    );
    let hover = read_msg(&mut reader);
    let hover_val = hover["result"]["contents"]["value"].as_str().unwrap();
    assert!(hover_val.contains("Nginx"), "{hover_val}");
    assert!(hover_val.contains("server="), "{hover_val}");

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 5, "method": "shutdown", "params": null }),
    );
    let _shutdown = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

#[test]
fn lsp_single_source_policy_sheet_include_and_target_support() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sorane-lsp-ss-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(dir.join("snippets")).unwrap();
    let _guard = LspTempDir(dir.clone());

    let policies_path = dir.join("policies.md");
    let snippet_path = dir.join("snippets/tip.md");
    let main_path = dir.join("main.md");

    let policies_text = concat!(
        "# Policy Catalog\n\n",
        "```policy\n",
        "id: POL-1\n",
        "title: Cloud First\n",
        "brief: Use cloud-native services.\n",
        "```\n\n",
        "```policy-list\n",
        "- id: POL-2\n",
        "  title: Zero Trust\n",
        "```\n",
    );
    let snippet_text = "# Security Tip\n\nRotate API tokens monthly.\n";
    let main_text = concat!(
        "---\n",
        "targets:\n",
        "  - partner\n",
        "---\n\n",
        "# Architecture\n\n",
        "See @policy:POL-1.\n\n",
        "```policy-refs\n",
        "- POL-2\n",
        "- \n",
        "```\n\n",
        ":::include snippets/tip.md\n\n",
        "Inline {{include:snippets/tip.md}} note.\n\n",
        ":::only partner\n",
        "Partner detail.\n",
        ":::\n\n",
        ":::note 事項\n確認本文\n:::\n\n",
        "```sheet\n",
        "banner: Executive Summary\n",
        "```\n\n",
    );
    let typing_text = format!(
        "{main_text}{}",
        concat!(
            "```pol\n",
            "```\n\n",
            "```over\n",
            "```\n\n",
            "C_POL: @p\n",
            ":::include s\n",
            "C_INC2: {{include:s\n",
            ":::only s\n",
        )
    );

    std::fs::write(&policies_path, policies_text).unwrap();
    std::fs::write(&snippet_path, snippet_text).unwrap();
    std::fs::write(&main_path, main_text).unwrap();

    let policies_uri = path_to_uri(&policies_path);
    let snippet_uri = path_to_uri(&snippet_path);
    let main_uri = path_to_uri(&main_path);
    let root_uri = path_to_uri(&dir);

    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
            "params": { "rootUri": root_uri }
        }),
    );
    let init_resp = read_msg(&mut reader);
    let triggers = init_resp["result"]["capabilities"]["completionProvider"]["triggerCharacters"]
        .as_array()
        .unwrap();
    assert!(triggers.iter().any(|v| v == ","), "{triggers:?}");
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
    );

    // Open main.md and check clean workspace-aware diagnostics
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": main_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": main_text
                }
            }
        }),
    );
    let diag_notif = read_msg(&mut reader);
    assert_eq!(diag_notif["method"], "textDocument/publishDiagnostics");
    let codes: Vec<&str> = diag_notif["params"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["code"].as_str())
        .collect();
    assert!(!codes.contains(&"unresolved-policy-ref"), "{codes:?}");
    assert!(!codes.contains(&"unresolved-include"), "{codes:?}");
    assert!(!codes.contains(&"circular-include"), "{codes:?}");

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": main_uri, "version": 2 },
                "contentChanges": [{ "text": typing_text }]
            }
        }),
    );
    let _typing_diag = read_msg(&mut reader);

    // Fence completions: policy*, sheet*, overview-sheet
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": main_uri },
                "position": find_pos_after(&typing_text, "```pol")
            }
        }),
    );
    let pol_comp = read_msg(&mut reader);
    let pol_labels: Vec<&str> = pol_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    for expected in ["policy", "policy-list", "policy-refs", "policy-sheet"] {
        assert!(pol_labels.contains(&expected), "{pol_labels:?}");
    }

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": main_uri },
                "position": find_pos_after(&typing_text, "```over")
            }
        }),
    );
    let over_comp = read_msg(&mut reader);
    let over_labels: Vec<&str> = over_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(over_labels.contains(&"overview-sheet"), "{over_labels:?}");

    // Hover on ```sheet
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": main_uri },
                "position": find_pos(main_text, "sheet\n")
            }
        }),
    );
    let sheet_hover = read_msg(&mut reader);
    assert!(
        sheet_hover["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("sheet"),
        "{sheet_hover}"
    );

    // Completions: @policy:, policy-refs body, :::include, {{include:}}, :::only
    for (req_id, pos, expected) in [
        (5, find_pos_after(&typing_text, "C_POL: @p"), "policy:POL-1"),
        (
            6,
            find_pos_after(&typing_text, "```policy-refs\n- POL-2\n- "),
            "POL-1",
        ),
        (
            7,
            find_pos_after(&typing_text, ":::include s"),
            "snippets/tip.md",
        ),
        (
            8,
            find_pos_after(&typing_text, "C_INC2: {{include:s"),
            "snippets/tip.md",
        ),
        (9, find_pos_after(&typing_text, ":::only s"), "slides"),
    ] {
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "textDocument/completion",
                "params": {
                    "textDocument": { "uri": main_uri },
                    "position": pos
                }
            }),
        );
        let resp = read_msg(&mut reader);
        let labels: Vec<&str> = resp["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["label"].as_str())
            .collect();
        assert!(
            labels.contains(&expected),
            "req {req_id} missing {expected} in {labels:?}"
        );
    }

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": main_uri, "version": 3 },
                "contentChanges": [{ "text": main_text }]
            }
        }),
    );
    let _restored_diag = read_msg(&mut reader);

    // Cross-file definitions
    for (req_id, needle, expected_uri) in [
        (10, "@policy:POL-1", policies_uri.as_str()),
        (11, "POL-2", policies_uri.as_str()),
        (12, "snippets/tip.md\n\nInline", snippet_uri.as_str()),
        (13, "snippets/tip.md}} note", snippet_uri.as_str()),
    ] {
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "textDocument/definition",
                "params": {
                    "textDocument": { "uri": main_uri },
                    "position": find_pos(main_text, needle)
                }
            }),
        );
        let def = read_msg(&mut reader);
        assert_eq!(
            def["result"]["uri"].as_str(),
            Some(expected_uri),
            "req {req_id} definition: {def}"
        );
    }

    // Hovers: @policy:POL-1, policy-refs POL-2, include path, :::only
    for (req_id, needle, expected_sub) in [
        (14, "@policy:POL-1", "Cloud First"),
        (15, "POL-2", "Zero Trust"),
        (
            16,
            "snippets/tip.md\n\nInline",
            "Rotate API tokens monthly.",
        ),
        (17, ":::only partner", "Target conditional block"),
    ] {
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "textDocument/hover",
                "params": {
                    "textDocument": { "uri": main_uri },
                    "position": find_pos(main_text, needle)
                }
            }),
        );
        let hover = read_msg(&mut reader);
        let val = hover["result"]["contents"]["value"].as_str().unwrap_or("");
        assert!(
            val.contains(expected_sub),
            "req {req_id} hover mismatch: {hover}"
        );
    }

    // Workspace diagnostics detect unresolved @policy and circular-include via didChange
    let broken_text = concat!(
        "# Broken\n\n",
        "Missing @policy:UNKNOWN.\n\n",
        ":::include main.md\n",
    );
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": main_uri, "version": 2 },
                "contentChanges": [{ "text": broken_text }]
            }
        }),
    );
    let broken_diag = read_msg(&mut reader);
    let broken_codes: Vec<&str> = broken_diag["params"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["code"].as_str())
        .collect();
    assert!(
        broken_codes.contains(&"unresolved-policy-ref"),
        "{broken_codes:?}"
    );
    assert!(
        broken_codes.contains(&"circular-include"),
        "{broken_codes:?}"
    );

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 18, "method": "shutdown", "params": null }),
    );
    let _shutdown = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

#[test]
fn lsp_phase3_references_rename_inlay_links_folding_and_incremental_sync() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sorane-lsp-p3-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(dir.join("snippets")).unwrap();
    let _guard = LspTempDir(dir.clone());

    let snippet_path = dir.join("snippets/note.md");
    let policies_path = dir.join("policies.md");
    let guide_path = dir.join("guide.md");

    let snippet_text = "# 共通注記 {#common-note}\n\n注記本文\n";
    let policies_text = concat!(
        "# Policies\n\n",
        "```policy\n",
        "id: POL-10\n",
        "title: Zero Trust\n",
        "brief: Enforce auth.\n",
        "```\n\n",
        "[Guide Top](guide.md#guide-top)\n",
    );
    let guide_text = concat!(
        "---\n",
        "title: Phase 3 Guide\n",
        "target: doc\n",
        "vars:\n",
        "  owner: Platform Team\n",
        "---\n\n",
        "# ガイド {#guide-top}\n\n",
        "担当: {{owner}} 🚀 確認\n\n",
        "## 手順 {#steps}\n\n",
        "詳細仕様は @policy:POL-10 と [Top](#guide-top) を参照。[Policies](policies.md)\n\n",
        "```policy-refs\n",
        "- POL-10\n",
        "```\n\n",
        ":::include snippets/note.md\n\n",
        ":::only slides\n",
        "スライド限定メモ\n",
        ":::\n\n",
        "```rust\n",
        "fn main() {}\n",
        "```\n\n",
        ":::tabs\n",
        ":::tab[CLI]\n",
        "Body\n",
        ":::\n",
        ":::\n",
    );

    std::fs::write(&snippet_path, snippet_text).unwrap();
    std::fs::write(&policies_path, policies_text).unwrap();
    std::fs::write(&guide_path, guide_text).unwrap();

    let snippet_uri = path_to_uri(&snippet_path);
    let policies_uri = path_to_uri(&policies_path);
    let guide_uri = path_to_uri(&guide_path);

    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut writer = BufWriter::new(child.stdin.take().unwrap());
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    // 1. initialize checks Phase 3 server capabilities
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "processId": null,
                "rootUri": path_to_uri(&dir),
                "capabilities": {}
            }
        }),
    );
    let init = read_msg(&mut reader);
    let caps = &init["result"]["capabilities"];
    assert_eq!(caps["textDocumentSync"]["change"], json!(2), "{caps}");
    assert_eq!(caps["referencesProvider"], json!(true), "{caps}");
    assert_eq!(
        caps["renameProvider"]["prepareProvider"],
        json!(true),
        "{caps}"
    );
    assert_eq!(
        caps["documentLinkProvider"]["resolveProvider"],
        json!(false),
        "{caps}"
    );
    assert_eq!(caps["foldingRangeProvider"], json!(true), "{caps}");
    assert_eq!(caps["inlayHintProvider"], json!(true), "{caps}");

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
                "textDocument": {
                    "uri": guide_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": guide_text
                }
            }
        }),
    );
    let _diag = read_msg(&mut reader);

    // 2. references for policy ID, heading anchor, front-matter var, and include
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/references",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": find_pos(guide_text, "POL-10"),
                "context": { "includeDeclaration": true }
            }
        }),
    );
    let pol_refs = read_msg(&mut reader);
    let pol_uris: Vec<&str> = pol_refs["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|loc| loc["uri"].as_str())
        .collect();
    assert!(pol_uris.contains(&policies_uri.as_str()), "{pol_refs}");
    assert!(
        pol_uris.iter().filter(|&&u| u == guide_uri).count() >= 2,
        "{pol_refs}"
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/references",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": find_pos(guide_text, "guide-top"),
                "context": { "includeDeclaration": true }
            }
        }),
    );
    let anchor_refs = read_msg(&mut reader);
    let anchor_uris: Vec<&str> = anchor_refs["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|loc| loc["uri"].as_str())
        .collect();
    assert!(
        anchor_uris.contains(&policies_uri.as_str()),
        "{anchor_refs}"
    );
    assert!(
        anchor_uris.iter().filter(|&&u| u == guide_uri).count() >= 2,
        "{anchor_refs}"
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/references",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": find_pos(guide_text, "{{owner}}"),
                "context": { "includeDeclaration": true }
            }
        }),
    );
    let var_refs = read_msg(&mut reader);
    assert!(
        var_refs["result"].as_array().unwrap().len() >= 2,
        "{var_refs}"
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/references",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": find_pos(guide_text, "snippets/note.md"),
                "context": { "includeDeclaration": true }
            }
        }),
    );
    let inc_refs = read_msg(&mut reader);
    assert!(
        !inc_refs["result"].as_array().unwrap().is_empty(),
        "{inc_refs}"
    );

    // 3. prepareRename + rename (invalid newName error & cross-file anchor rename)
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "textDocument/prepareRename",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": find_pos(guide_text, "POL-10")
            }
        }),
    );
    let prep = read_msg(&mut reader);
    assert_eq!(prep["result"]["placeholder"], json!("POL-10"), "{prep}");

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": find_pos(guide_text, "POL-10"),
                "newName": "bad id"
            }
        }),
    );
    let bad_rename = read_msg(&mut reader);
    assert_eq!(bad_rename["error"]["code"], json!(-32602), "{bad_rename}");

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": find_pos(guide_text, "guide-top"),
                "newName": "guide-home"
            }
        }),
    );
    let ok_rename = read_msg(&mut reader);
    let changes = ok_rename["result"]["changes"].as_object().unwrap();
    assert!(changes.contains_key(&guide_uri), "{ok_rename}");
    assert!(changes.contains_key(&policies_uri), "{ok_rename}");

    // 4. inlayHint, documentLink, foldingRange, hover on :::tabs
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "textDocument/inlayHint",
            "params": {
                "textDocument": { "uri": guide_uri },
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 40, "character": 0 }
                }
            }
        }),
    );
    let hints = read_msg(&mut reader);
    let hint_labels: Vec<&str> = hints["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|h| h["label"].as_str())
        .collect();
    assert!(
        hint_labels.iter().any(|l| l.contains("Platform Team")),
        "{hint_labels:?}"
    );
    assert!(
        hint_labels.iter().any(|l| l.contains("Zero Trust")),
        "{hint_labels:?}"
    );
    assert!(
        hint_labels
            .iter()
            .any(|l| l.contains("omitted in active profile")),
        "{hint_labels:?}"
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "textDocument/documentLink",
            "params": { "textDocument": { "uri": guide_uri } }
        }),
    );
    let links = read_msg(&mut reader);
    let link_targets: Vec<&str> = links["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["target"].as_str())
        .collect();
    assert!(
        link_targets.contains(&snippet_uri.as_str()),
        "{link_targets:?}"
    );
    assert!(
        link_targets.contains(&policies_uri.as_str()),
        "{link_targets:?}"
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "textDocument/foldingRange",
            "params": { "textDocument": { "uri": guide_uri } }
        }),
    );
    let folds = read_msg(&mut reader);
    assert!(
        folds["result"].as_array().unwrap().len() >= 5,
        "expected frontmatter, headings, fences, and directive folds: {folds}"
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": find_pos(guide_text, ":::tabs")
            }
        }),
    );
    let hover = read_msg(&mut reader);
    let hover_text = hover["result"]["contents"]["value"].as_str().unwrap();
    assert!(
        hover_text.contains("tabs") && hover_text.contains("tab"),
        "{hover_text}"
    );

    // 5. Incremental didChange with UTF-16 surrogate pair emoji + ::: / fence attribute completions
    let emoji_edit_start = find_pos_after(guide_text, "🚀 ");
    let emoji_line = emoji_edit_start["line"].as_u64().unwrap();
    let emoji_char = emoji_edit_start["character"].as_u64().unwrap();
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": guide_uri, "version": 2 },
                "contentChanges": [
                    {
                        "range": {
                            "start": { "line": emoji_line, "character": emoji_char },
                            "end": { "line": emoji_line, "character": emoji_char + 2 }
                        },
                        "text": "テスト"
                    },
                    {
                        "range": {
                            "start": { "line": 31, "character": 0 },
                            "end": { "line": 31, "character": 0 }
                        },
                        "text": "\n:::ta\n\n```rust \n```\n"
                    }
                ]
            }
        }),
    );
    let _diag2 = read_msg(&mut reader);

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": { "line": 32, "character": 5 }
            }
        }),
    );
    let dir_comp = read_msg(&mut reader);
    let dir_labels: Vec<&str> = dir_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(dir_labels.contains(&"tabs"), "{dir_labels:?}");
    assert!(dir_labels.contains(&"tab"), "{dir_labels:?}");

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": guide_uri },
                "position": { "line": 34, "character": 8 }
            }
        }),
    );
    let attr_comp = read_msg(&mut reader);
    let attr_labels: Vec<&str> = attr_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(attr_labels.contains(&"title=\"\""), "{attr_labels:?}");
    assert!(attr_labels.contains(&"hl=\"\""), "{attr_labels:?}");
    assert!(attr_labels.contains(&"linenos"), "{attr_labels:?}");

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 15, "method": "shutdown", "params": null }),
    );
    let _shutdown = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

#[test]
fn lsp_loads_workspace_config_merges_settings_guards_didchange_and_skips_inline_code_and_closing_fences()
 {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base =
        std::env::temp_dir().join(format!("sorane-lsp-p123-{}-{unique}", std::process::id()));
    let cwd_dir = base.join("other-cwd");
    let ws_dir = base.join("workspace");
    std::fs::create_dir_all(&cwd_dir).unwrap();
    std::fs::create_dir_all(ws_dir.join("vars")).unwrap();
    let _guard = LspTempDir(base.clone());

    std::fs::write(
        ws_dir.join("sorane-mark.toml"),
        concat!(
            "vars_files = [\"vars/ws.yaml\"]\n\n",
            "[options.vars]\n",
            "from_file = \"OverrideMe\"\n",
            "keep_opt = \"KeepMe\"\n\n",
            "[lint.rules]\n",
            "broken-fragment-link = \"error\"\n",
        ),
    )
    .unwrap();
    std::fs::write(ws_dir.join("vars/ws.yaml"), "from_file: \"LoadedFromWs\"\n").unwrap();

    let doc_path = ws_dir.join("doc.md");
    let initial = concat!(
        "---\n",
        "vars:\n",
        "  title: \"Orig\"\n",
        "---\n\n",
        "# Top {#sec-a}\n\n",
        "Vars: {{vars.from_file}} {{vars.keep_opt}} {{vars.init_only}} {{vars.title}}\n",
        "Code: `{{vars.title}}` `@policy:P-1` `[x](#sec-a)`\n",
        "Real: @policy:P-1 [link](#sec-a) [broken](#missing)\n\n",
        "```policy\n",
        "id: P-1\n",
        "title: Rule One\n",
        "```\n\n",
        "```cs\n",
        "```\n\n",
        "```async\n",
        "```\n\n",
        "```ad\n",
        "```\n\n",
        "```db\n",
        "```\n\n",
        "```icalend\n",
        "```\n\n",
        "```rust\n",
        "fn main() {}\n",
        "```\n",
    );
    std::fs::write(&doc_path, initial).unwrap();
    let doc_uri = path_to_uri(&doc_path);

    // Spawn outside ws_dir so config must come from initialize rootUri.
    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .current_dir(&cwd_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
                "processId": null,
                "rootUri": path_to_uri(&ws_dir),
                "initializationOptions": {
                    "unknownTopLevelKey": { "ignored": true },
                    "options": {
                        "vars": { "init_only": "FromInit" }
                    }
                },
                "capabilities": {}
            }
        }),
    );
    let _init = read_msg(&mut reader);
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
                "textDocument": {
                    "uri": doc_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": initial
                }
            }
        }),
    );
    let open_diag = read_msg(&mut reader);
    let open_diags = open_diag["params"]["diagnostics"].as_array().unwrap();
    let broken_diag = open_diags
        .iter()
        .find(|d| d["code"] == "broken-fragment-link")
        .expect("workspace lint rule should apply on open");
    assert_eq!(broken_diag["severity"], 1);

    // Partial didChangeConfiguration preserves ws config vars & broken-fragment-link rule.
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "workspace/didChangeConfiguration",
            "params": {
                "settings": {
                    "options": { "vars": { "runtime": "Added" } },
                    "lint": { "rules": { "draft-marker": "error" } }
                }
            }
        }),
    );
    let cfg_diag = read_msg(&mut reader);
    let cfg_diags = cfg_diag["params"]["diagnostics"].as_array().unwrap();
    assert!(
        cfg_diags
            .iter()
            .any(|d| d["code"] == "broken-fragment-link" && d["severity"] == 1),
        "partial lint update wiped prior rule: {cfg_diags:?}"
    );

    // Check merged vars on hover: ws.yaml + options.vars + initializationOptions.
    for (needle, expected) in [
        ("vars.from_file", "LoadedFromWs"),
        ("vars.keep_opt", "KeepMe"),
        ("vars.init_only", "FromInit"),
    ] {
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 20,
                "method": "textDocument/hover",
                "params": {
                    "textDocument": { "uri": doc_uri },
                    "position": find_pos(initial, needle)
                }
            }),
        );
        let h = read_msg(&mut reader);
        let val = h["result"]["contents"]["value"].as_str().unwrap_or("");
        assert!(val.contains(expected), "hover for {needle}: {h}");
    }

    // Malformed didChange (inverted range & invalid range type) must NOT wipe document.
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": doc_uri, "version": 2 },
                "contentChanges": [{
                    "range": {
                        "start": { "line": 5, "character": 4 },
                        "end": { "line": 5, "character": 1 }
                    },
                    "text": "WIPED"
                }]
            }
        }),
    );
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": doc_uri, "version": 3 },
                "contentChanges": [{
                    "range": "not-an-object",
                    "text": "WIPED"
                }]
            }
        }),
    );
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 21,
            "method": "textDocument/documentSymbol",
            "params": { "textDocument": { "uri": doc_uri } }
        }),
    );
    let syms = read_msg(&mut reader);
    assert!(
        syms["result"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"].as_str().is_some_and(|n| n.contains("Top"))),
        "document corrupted by malformed didChange: {syms}"
    );

    // prepareRename must ignore tokens inside inline code spans.
    for code_needle in ["{{vars.title}}", "@policy:P-1", "#sec-a"] {
        let code_line_offset = initial.find("Code: ").unwrap();
        let rel = initial[code_line_offset..].find(code_needle).unwrap();
        let abs = code_line_offset + rel + 2;
        let before = &initial[..abs];
        let pos = json!({
            "line": before.bytes().filter(|&b| b == b'\n').count(),
            "character": initial[before.rfind('\n').map_or(0, |p| p + 1)..abs].chars().map(char::len_utf16).sum::<usize>()
        });
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 22,
                "method": "textDocument/prepareRename",
                "params": {
                    "textDocument": { "uri": doc_uri },
                    "position": pos
                }
            }),
        );
        let prep = read_msg(&mut reader);
        assert!(
            prep["result"].is_null(),
            "prepareRename unexpectedly accepted inline code for {code_needle}: {prep}"
        );
    }

    // Rename real @policy:P-1 -> edits real def & real ref, skips `@policy:P-1` in code.
    let real_policy_pos = {
        let off = initial.find("Real: @policy:P-1").unwrap() + "Real: @policy:P".len();
        let before = &initial[..off];
        json!({
            "line": before.bytes().filter(|&b| b == b'\n').count(),
            "character": initial[before.rfind('\n').map_or(0, |p| p + 1)..off].chars().map(char::len_utf16).sum::<usize>()
        })
    };
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 23,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": doc_uri },
                "position": real_policy_pos,
                "newName": "P-2"
            }
        }),
    );
    let pol_rename = read_msg(&mut reader);
    let pol_edits = pol_rename["result"]["changes"][&doc_uri]
        .as_array()
        .unwrap();
    assert_eq!(
        pol_edits.len(),
        2,
        "expected only real def+ref: {pol_rename}"
    );
    let code_line = initial[..initial.find("Code: ").unwrap()]
        .bytes()
        .filter(|&b| b == b'\n')
        .count() as u64;
    assert!(
        pol_edits
            .iter()
            .all(|e| e["range"]["start"]["line"].as_u64() != Some(code_line)),
        "inline code line touched by rename: {pol_edits:?}"
    );

    // Rename real #sec-a -> skips `[x](#sec-a)` in inline code.
    let real_anchor_pos = {
        let off = initial.find("# Top {#sec-a}").unwrap() + "# Top {#".len();
        let before = &initial[..off];
        json!({
            "line": before.bytes().filter(|&b| b == b'\n').count(),
            "character": initial[before.rfind('\n').map_or(0, |p| p + 1)..off].chars().map(char::len_utf16).sum::<usize>()
        })
    };
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 24,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": doc_uri },
                "position": real_anchor_pos,
                "newName": "sec-b"
            }
        }),
    );
    let anc_rename = read_msg(&mut reader);
    let anc_edits = anc_rename["result"]["changes"][&doc_uri]
        .as_array()
        .unwrap();
    assert_eq!(
        anc_edits.len(),
        2,
        "expected def+real link only: {anc_rename}"
    );
    assert!(
        anc_edits
            .iter()
            .all(|e| e["range"]["start"]["line"].as_u64() != Some(code_line)),
        "inline code anchor touched by rename: {anc_edits:?}"
    );

    // Rename real {{vars.title}} -> skips `{{vars.title}}` in inline code.
    let real_var_pos = {
        let off = initial.find("Vars: ").unwrap()
            + "Vars: {{vars.from_file}} {{vars.keep_opt}} {{vars.init_only}} {{vars.t".len();
        let before = &initial[..off];
        json!({
            "line": before.bytes().filter(|&b| b == b'\n').count(),
            "character": initial[before.rfind('\n').map_or(0, |p| p + 1)..off].chars().map(char::len_utf16).sum::<usize>()
        })
    };
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 29,
            "method": "textDocument/rename",
            "params": {
                "textDocument": { "uri": doc_uri },
                "position": real_var_pos,
                "newName": "heading_title"
            }
        }),
    );
    let var_rename = read_msg(&mut reader);
    let var_edits = var_rename["result"]["changes"][&doc_uri]
        .as_array()
        .unwrap();
    assert_eq!(
        var_edits.len(),
        2,
        "expected front matter def+real placeholder only: {var_rename}"
    );
    assert!(
        var_edits
            .iter()
            .all(|e| e["range"]["start"]["line"].as_u64() != Some(code_line)),
        "inline code var touched by rename: {var_edits:?}"
    );

    // Completions: csv, asyncapi, adr, dbml, icalendar preview, and nothing on closing fence.
    for (needle, want_label, forbid_label) in [
        ("```cs", "csv", Some("csv preview")),
        ("```async", "asyncapi", Some("asyncapi preview")),
        ("```ad", "adr", None),
        ("```db", "dbml", None),
        ("```icalend", "icalendar preview", None),
    ] {
        send_msg(
            &mut writer,
            &json!({
                "jsonrpc": "2.0",
                "id": 25,
                "method": "textDocument/completion",
                "params": {
                    "textDocument": { "uri": doc_uri },
                    "position": find_pos_after(initial, needle)
                }
            }),
        );
        let resp = read_msg(&mut reader);
        let labels: Vec<&str> = resp["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["label"].as_str())
            .collect();
        assert!(
            labels.contains(&want_label),
            "missing {want_label} in {labels:?}"
        );
        if let Some(bad) = forbid_label {
            assert!(!labels.contains(&bad), "unexpected {bad} in {labels:?}");
        }
    }

    // Closing ``` of the final ```rust block must NOT offer completions or hover.
    let closing_pos = find_pos_after(initial, "fn main() {}\n```");
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 26,
            "method": "textDocument/completion",
            "params": { "textDocument": { "uri": doc_uri }, "position": closing_pos }
        }),
    );
    let close_comp = read_msg(&mut reader);
    let close_arr = close_comp["result"].as_array().unwrap();
    assert!(
        !close_arr.iter().any(|i| i["label"] == "mermaid"),
        "closing fence offered fence completions: {close_arr:?}"
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 27,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": doc_uri }, "position": closing_pos }
        }),
    );
    let close_hover = read_msg(&mut reader);
    assert!(close_hover["result"].is_null(), "{close_hover}");

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 28, "method": "shutdown", "params": null }),
    );
    let _shutdown = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

struct LspTempWorkspace {
    dir: std::path::PathBuf,
}

impl LspTempWorkspace {
    fn new(prefix: &str) -> Self {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let pid = std::process::id();
        let raw = std::env::temp_dir().join(format!("sorane_lsp_{prefix}_{pid}_{seq}"));
        let _ = std::fs::remove_dir_all(&raw);
        std::fs::create_dir_all(&raw).unwrap();
        let dir = raw.canonicalize().unwrap_or(raw);
        Self { dir }
    }

    fn write(&self, rel: &str, content: &str) -> std::path::PathBuf {
        let path = self.dir.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, content).unwrap();
        path
    }

    fn uri_for(&self, rel: &str) -> String {
        format!("file://{}", self.dir.join(rel).display())
    }

    fn root_uri(&self) -> String {
        format!("file://{}", self.dir.display())
    }
}

impl Drop for LspTempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn read_publish_diagnostics(reader: &mut impl BufRead, expected_uri: &str) -> Vec<Value> {
    loop {
        let msg = read_msg(reader);
        if msg["method"] == "textDocument/publishDiagnostics"
            && msg["params"]["uri"] == expected_uri
        {
            return msg["params"]["diagnostics"]
                .as_array()
                .cloned()
                .unwrap_or_default();
        }
    }
}

#[test]
fn lsp_incremental_cross_file_diagnostics_cover_links_policies_and_includes() {
    let ws = LspTempWorkspace::new("inc_cross");
    ws.write(
        "defs.md",
        "# Definitions\n\n```policy\n- id: POL-EXT\n  title: External Policy\n```\n",
    );
    ws.write("other.md", "# Other Doc\n\n## Target Heading\n");
    ws.write("cycle.md", "# Cycle Target\n\n:::include entry.md\n:::\n");

    let clean_entry = concat!(
        "# Entry\n\n",
        "Reference @policy:POL-EXT.\n\n",
        "[Valid Link](other.md#target-heading)\n\n",
        "[[other#Target Heading]]\n\n",
        "```policy-refs\nPOL-EXT\n```\n\n",
        ":::include other.md\n:::\n",
    );
    ws.write("entry.md", clean_entry);

    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
                "rootUri": ws.root_uri(),
                "capabilities": {}
            }
        }),
    );
    let init_resp = read_msg(&mut reader);
    assert_eq!(init_resp["id"], 1);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
    );

    let entry_uri = ws.uri_for("entry.md");
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": entry_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": clean_entry
                }
            }
        }),
    );
    let clean_diags = read_publish_diagnostics(&mut reader, &entry_uri);
    assert!(
        clean_diags.is_empty(),
        "expected no diagnostics for clean workspace links/policies/includes, got: {clean_diags:?}"
    );

    // Introduce every cross-file diagnostic + local duplicate policy via didChange.
    let broken_entry = concat!(
        "# Entry\n\n",
        "[Broken Relative](missing.md)\n\n",
        "[Broken Fragment](other.md#missing-anchor)\n\n",
        "[[missing-note]]\n\n",
        "[[other#Missing Heading]]\n\n",
        "```policy\n- id: POL-EXT\n  title: Cross File Dup\n- id: POL-DUP\n  title: Local First\n- id: POL-DUP\n  title: Local Second\n```\n\n",
        "```policy-refs\nPOL-EXT\nPOL-MISSING\n```\n\n",
        ":::include missing-inc.md\n:::\n\n",
        ":::include cycle.md\n:::\n",
    );
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": entry_uri, "version": 2 },
                "contentChanges": [{ "text": broken_entry }]
            }
        }),
    );
    let diags = read_publish_diagnostics(&mut reader, &entry_uri);

    let has_code = |code: &str, needle: &str| {
        diags
            .iter()
            .any(|d| d["code"] == code && d["message"].as_str().is_some_and(|m| m.contains(needle)))
    };

    assert!(
        has_code("broken-relative-link", "missing.md"),
        "missing relative md link diag in {diags:?}"
    );
    assert!(
        has_code("broken-relative-link", "missing-note"),
        "missing wiki note diag in {diags:?}"
    );
    assert!(
        has_code("broken-fragment-link", "missing-anchor"),
        "missing cross-file md fragment diag in {diags:?}"
    );
    assert!(
        has_code("broken-fragment-link", "Missing Heading"),
        "missing cross-file wiki fragment diag in {diags:?}"
    );
    assert!(
        has_code("duplicate-policy-id", "POL-EXT") && has_code("duplicate-policy-id", "defs.md"),
        "missing cross-file duplicate policy diag in {diags:?}"
    );
    assert!(
        has_code("duplicate-policy-id", "POL-DUP"),
        "missing local duplicate policy diag in {diags:?}"
    );
    assert!(
        has_code("unresolved-policy-ref", "POL-MISSING"),
        "missing unresolved policy ref diag in {diags:?}"
    );
    assert!(
        !has_code("unresolved-policy-ref", "POL-EXT"),
        "POL-EXT should stay resolved in workspace: {diags:?}"
    );
    assert!(
        has_code("unresolved-include", "missing-inc.md"),
        "missing unresolved include diag in {diags:?}"
    );
    assert!(
        !has_code("unresolved-include", "cycle.md"),
        "cycle.md exists in workspace and should not be unresolved-include: {diags:?}"
    );
    assert!(
        has_code("circular-include", "cycle.md"),
        "missing circular include diag in {diags:?}"
    );

    // Fix entry incrementally (full range replacement) and confirm diagnostics clear.
    let end_line = broken_entry.bytes().filter(|&b| b == b'\n').count() as u32;
    let last_line_start = broken_entry.rfind('\n').map_or(0, |p| p + 1);
    let end_char: u32 = broken_entry[last_line_start..]
        .chars()
        .map(|c| c.len_utf16() as u32)
        .sum();
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": entry_uri, "version": 3 },
                "contentChanges": [{
                    "range": {
                        "start": { "line": 0, "character": 0 },
                        "end": { "line": end_line, "character": end_char }
                    },
                    "text": clean_entry
                }]
            }
        }),
    );
    let fixed_diags = read_publish_diagnostics(&mut reader, &entry_uri);
    assert!(
        fixed_diags.is_empty(),
        "expected diagnostics to clear after fixing entry, got: {fixed_diags:?}"
    );

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "shutdown", "params": null }),
    );
    let _shutdown = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

#[test]
fn lsp_incremental_diagnostics_work_beyond_200_workspace_files() {
    let ws = LspTempWorkspace::new("over_200");
    for i in 0..204 {
        ws.write(
            &format!("note-{i:03}.md"),
            &format!("# Note {i}\n\nBody for note {i}.\n"),
        );
    }
    ws.write(
        "note-204.md",
        "# Deep Target\n\n## Deep Heading\n\n```policy\n- id: POL-204\n  title: Policy Beyond 200\n```\n",
    );

    let entry_text = concat!(
        "# Entry\n\n",
        "Reference @policy:POL-204.\n\n",
        "[Valid Deep Link](note-204.md#deep-heading)\n\n",
        "[Broken Deep Link](does-not-exist.md)\n",
    );
    ws.write("entry.md", entry_text);

    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
                "rootUri": ws.root_uri(),
                "capabilities": {}
            }
        }),
    );
    let init_resp = read_msg(&mut reader);
    assert_eq!(init_resp["id"], 1);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
    );

    let entry_uri = ws.uri_for("entry.md");
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": entry_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": entry_text
                }
            }
        }),
    );
    let diags = read_publish_diagnostics(&mut reader, &entry_uri);
    assert_eq!(
        diags.len(),
        1,
        "expected only the single broken relative link in >200-file workspace, got: {diags:?}"
    );
    assert_eq!(diags[0]["code"], "broken-relative-link");

    // Incremental didChange adding a broken cross-file fragment in the 206-file workspace.
    let updated_entry = concat!(
        "# Entry\n\n",
        "Reference @policy:POL-204.\n\n",
        "[Valid Deep Link](note-204.md#deep-heading)\n\n",
        "[Broken Deep Frag](note-204.md#missing-anchor)\n",
    );
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": entry_uri, "version": 2 },
                "contentChanges": [{ "text": updated_entry }]
            }
        }),
    );
    let diags2 = read_publish_diagnostics(&mut reader, &entry_uri);
    assert_eq!(
        diags2.len(),
        1,
        "expected only broken-fragment-link after fixing relative link, got: {diags2:?}"
    );
    assert_eq!(diags2[0]["code"], "broken-fragment-link");

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "shutdown", "params": null }),
    );
    let _shutdown = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

#[test]
fn lsp_v11_spec_authoring_cross_chapter_xrefs_and_fence_src_support() {
    let ws = LspTempWorkspace::new("sorane-lsp-v11");
    let schema_path = ws.write(
        "schemas/error-codes.yaml",
        "codes:\n  - code: E100\n    message: Invalid token\n",
    );
    let ch1_text = concat!(
        "# Chapter 1 {#sec:intro}\n\n",
        ":::algorithm{id=algo:verify title=\"Verify Token\"}\n",
        "1. Parse header.\n",
        ":::\n\n",
        ":::example{id=ex:hello title=\"Hello\"}\n",
        "Sample.\n",
        ":::\n",
    );
    let ch2_text = concat!(
        "# Chapter 2\n\n",
        "See @algo:verify and @ex:hello and [term]{.index sub=\"spec\"} with [note]{.sidenote}[^note:n1].\n\n",
        "```error-codes src=\"schemas/error-codes.yaml\"\n",
        "```\n\n",
        "```yaml preview src=\"schemas/missing.yaml\"\n",
        "```\n\n",
        "```plantuml src=\"schemas/error-codes.yaml\"\n",
        "```\n\n",
        "[^note:n1]: Stream footnote.\n",
    );
    ws.write("ch1.md", ch1_text);
    ws.write("ch2.md", ch2_text);
    let ch1_uri = ws.uri_for("ch1.md");
    let ch2_uri = ws.uri_for("ch2.md");

    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn sorane-lsp");
    let mut writer = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "processId": null,
                "rootUri": ws.root_uri(),
                "capabilities": {}
            }
        }),
    );
    let _init = read_msg(&mut reader);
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
                "textDocument": {
                    "uri": ch2_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": ch2_text
                }
            }
        }),
    );
    let diags = read_publish_diagnostics(&mut reader, &ch2_uri);
    assert!(
        !diags.iter().any(|d| d["message"]
            .as_str()
            .is_some_and(|m| m.contains("unresolved cross-reference @algo:verify")
                || m.contains("unresolved cross-reference @ex:hello"))),
        "cross-chapter @xrefs should not produce false-positive diagnostics: {diags:?}"
    );
    let src_diags: Vec<&Value> = diags
        .iter()
        .filter(|d| d["code"] == "unresolved-fence-src")
        .collect();
    assert_eq!(
        src_diags.len(),
        2,
        "expected missing src= and blocked plantuml src= diagnostics, got: {diags:?}"
    );

    // Cross-chapter @algo:verify go-to-definition jumps to ch1.md
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": ch2_uri },
                "position": find_pos(ch2_text, "@algo:verify")
            }
        }),
    );
    let def_algo = read_msg(&mut reader);
    assert_eq!(
        def_algo["result"]["uri"], ch1_uri,
        "expected cross-chapter @algo:verify definition in ch1.md, got: {def_algo:?}"
    );

    // Cross-chapter @ex:hello hover shows ch1.md target
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": ch2_uri },
                "position": find_pos(ch2_text, "@ex:hello")
            }
        }),
    );
    let hover_ex = read_msg(&mut reader);
    assert!(
        hover_ex["result"]["contents"]["value"]
            .as_str()
            .is_some_and(|v| v.contains("ch1.md") && v.contains("ex:hello")),
        "expected cross-chapter hover for @ex:hello, got: {hover_ex:?}"
    );

    // Fence src= go-to-definition jumps to schemas/error-codes.yaml
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": ch2_uri },
                "position": find_pos(ch2_text, "schemas/error-codes.yaml")
            }
        }),
    );
    let def_src = read_msg(&mut reader);
    assert_eq!(
        def_src["result"]["uri"],
        path_to_uri(&schema_path.canonicalize().unwrap()),
        "expected fence src= definition to jump to schema file, got: {def_src:?}"
    );

    // Document links include valid fence src= target
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/documentLink",
            "params": { "textDocument": { "uri": ch2_uri } }
        }),
    );
    let links = read_msg(&mut reader);
    let expected_schema_uri = path_to_uri(&schema_path.canonicalize().unwrap());
    assert!(
        links["result"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|l| l["target"] == expected_schema_uri)),
        "expected documentLink for fence src=, got: {links:?}"
    );

    // Completions: v1.1.0 directives, cross-chapter @xrefs, and fence src= paths
    let comp_text = concat!(
        ":::list-of-\n",
        "Ref @algo:\n",
        "```error-codes src=\"schemas/\n",
        "```\n",
    );
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": ch2_uri, "version": 2 },
                "contentChanges": [{ "text": comp_text }]
            }
        }),
    );
    let _diags_v2 = read_publish_diagnostics(&mut reader, &ch2_uri);

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": ch2_uri },
                "position": find_pos_after(comp_text, ":::list-of-")
            }
        }),
    );
    let dir_comp = read_msg(&mut reader);
    let dir_labels: Vec<&str> = dir_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(
        dir_labels.contains(&"list-of-figures") && dir_labels.contains(&"list-of-issues"),
        "missing v1.1.0 list-of-* directive completions: {dir_labels:?}"
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": ch2_uri },
                "position": find_pos_after(comp_text, "Ref @algo:")
            }
        }),
    );
    let xref_comp = read_msg(&mut reader);
    let xref_labels: Vec<&str> = xref_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(
        xref_labels.contains(&"algo:verify") && xref_labels.contains(&"ex:hello"),
        "missing cross-chapter v1.1.0 @xref completions: {xref_labels:?}"
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": ch2_uri },
                "position": find_pos_after(comp_text, "src=\"schemas/")
            }
        }),
    );
    let src_comp = read_msg(&mut reader);
    let src_labels: Vec<&str> = src_comp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(
        src_labels.contains(&"schemas/error-codes.yaml"),
        "missing fence src= file path completions: {src_labels:?}"
    );

    // Semantic tokens highlight @algo:verify, [term]{.index ...}, [note]{.sidenote}, and [^note:n1]
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": ch2_uri, "version": 3 },
                "contentChanges": [{ "text": ch2_text }]
            }
        }),
    );
    let _diags_v3 = read_publish_diagnostics(&mut reader, &ch2_uri);
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "textDocument/semanticTokens/full",
            "params": { "textDocument": { "uri": ch2_uri } }
        }),
    );
    let sem = read_msg(&mut reader);
    let data = sem["result"]["data"].as_array().unwrap();
    assert!(
        data.len() >= 25,
        "expected semantic tokens for @algo:verify, @ex:hello, .index, .sidenote, and [^note:n1], got {} ints",
        data.len()
    );

    // Verify VS Code TextMate grammar covers v1.1.0 crossrefs, index/sidenote, and named footnotes
    let tm_raw = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("editors/vscode/syntaxes/sorane-mark.tmLanguage.json"),
    )
    .expect("read tmLanguage.json");
    let tm: Value = serde_json::from_str(&tm_raw).expect("valid tmLanguage JSON");
    let xref_pat = tm["repository"]["crossref"]["match"].as_str().unwrap();
    for prefix in ["lst", "algo", "def", "ex"] {
        assert!(
            xref_pat.contains(prefix),
            "tmLanguage crossref pattern missing {prefix}: {xref_pat}"
        );
    }
    let jp_pats = tm["repository"]["ruby-and-jp"]["patterns"]
        .as_array()
        .unwrap();
    assert!(
        jp_pats.iter().any(|p| p["match"]
            .as_str()
            .is_some_and(|m| m.contains("sidenote") && m.contains("index"))),
        "tmLanguage missing sidenote/index inline span pattern"
    );

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 10, "method": "shutdown", "params": null }),
    );
    let _shutdown = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

#[test]
fn lsp_document_formatting_and_standards_quick_fixes() {
    let ws = LspTempWorkspace::new("phase3-format-standards");
    let rfc_src = "\
---
title: Sample Protocol   
---
#   Sample Protocol
Implementations MUST validate inputs.   

:::requirement{id=REQ-1 level=MUST}
The server must reject oversized frames.
:::


##  Limits  
| Name | Value |
| :--- | ---: |
| depth | 64 |
| max_bytes | 1048576 |

```mermaid   src=\"flow.mmd\"   alt=\"Flow\"
graph TD
  A   -->   B
```
";
    let iso_src = "\
---
title: ISO Spec
sdo: iso
---

# Scope

:::requirement{id=REQ-ISO-1 level=SHALL}
The implementation must enforce UTF-8 encoding.
:::
";
    let rfc_path = ws.write("rfc.md", rfc_src);
    let iso_path = ws.write("iso.md", iso_src);
    let root_uri = path_to_uri(&ws.dir);
    let rfc_uri = path_to_uri(&rfc_path);
    let iso_uri = path_to_uri(&iso_path);

    // 1. Verify library fix_lint fixes rfc2119-boilerplate under LintProfile::Standards
    let std_lint = sorane_mark::LintOptions {
        profile: Some(sorane_mark::LintProfile::Standards),
        ..Default::default()
    };
    let fixed = sorane_mark::fix_lint(rfc_src, &sorane_mark::RenderOptions::default(), &std_lint)
        .expect("fix_lint standards");
    assert!(
        fixed
            .applied
            .iter()
            .any(|f| f.rule == "rfc2119-boilerplate"),
        "applied: {:?}",
        fixed.applied
    );
    assert!(
        fixed.source.contains("as described in BCP 14"),
        "{}",
        fixed.source
    );
    assert!(
        !fixed
            .remaining
            .issues
            .iter()
            .any(|i| i.rule == "rfc2119-boilerplate"),
        "remaining: {:?}",
        fixed.remaining.issues
    );

    // 2. Spawn sorane-lsp with --lint-profile standards
    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .args(["--no-config", "--lint-profile", "standards"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn sorane-lsp");
    let mut writer = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "rootUri": root_uri }
        }),
    );
    let init = read_msg(&mut reader);
    assert_eq!(
        init["result"]["capabilities"]["documentFormattingProvider"],
        json!(true)
    );
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
    );

    // Open rfc.md
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": rfc_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": rfc_src
                }
            }
        }),
    );
    let _diag1 = read_msg(&mut reader);

    // Request textDocument/formatting
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/formatting",
            "params": {
                "textDocument": { "uri": rfc_uri },
                "options": { "tabSize": 2, "insertSpaces": true }
            }
        }),
    );
    let fmt_resp = read_msg(&mut reader);
    let edits = fmt_resp["result"].as_array().expect("formatting edits");
    assert_eq!(edits.len(), 1, "expected formatting edit: {edits:?}");
    let formatted = edits[0]["newText"].as_str().unwrap().to_owned();
    assert!(
        formatted.starts_with("---\ntitle: Sample Protocol\n---\n\n# Sample Protocol\n\n"),
        "{formatted}"
    );
    assert!(
        formatted
            .contains("```mermaid alt=\"Flow\" src=\"flow.mmd\"\ngraph TD\n  A   -->   B\n```"),
        "{formatted}"
    );
    assert!(
        formatted.contains("| Name      | Value   |\n| :-------- | ------: |\n"),
        "{formatted}"
    );

    // Apply formatted text and confirm idempotence (second formatting returns [])
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": rfc_uri, "version": 2 },
                "contentChanges": [{ "text": formatted }]
            }
        }),
    );
    let _diag2 = read_msg(&mut reader);

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/formatting",
            "params": {
                "textDocument": { "uri": rfc_uri },
                "options": { "tabSize": 2, "insertSpaces": true }
            }
        }),
    );
    let fmt_resp2 = read_msg(&mut reader);
    assert_eq!(
        fmt_resp2["result"].as_array().unwrap().len(),
        0,
        "formatting must be idempotent"
    );

    // Request codeAction on rfc.md for BCP 14 boilerplate & rfc8174-lowercase quick fixes
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": rfc_uri },
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 20, "character": 0 }
                },
                "context": { "diagnostics": [] }
            }
        }),
    );
    let actions_resp = read_msg(&mut reader);
    let titles: Vec<&str> = actions_resp["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["title"].as_str())
        .collect();
    assert!(
        titles
            .iter()
            .any(|t| t.contains("Insert BCP 14 (RFC 2119 / RFC 8174) boilerplate")),
        "missing BCP 14 quick fix: {titles:?}"
    );
    assert!(
        titles
            .iter()
            .any(|t| t.contains("Uppercase RFC 8174 keyword `must` to `MUST`")),
        "missing RFC 8174 lowercase quick fix: {titles:?}"
    );

    // Open iso.md and check ISO Directives Part 2 quick fix
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": iso_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": iso_src
                }
            }
        }),
    );
    let _diag3 = read_msg(&mut reader);

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/codeAction",
            "params": {
                "textDocument": { "uri": iso_uri },
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 20, "character": 0 }
                },
                "context": { "diagnostics": [] }
            }
        }),
    );
    let iso_actions = read_msg(&mut reader);
    let iso_titles: Vec<&str> = iso_actions["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["title"].as_str())
        .collect();
    assert!(
        iso_titles
            .iter()
            .any(|t| t.contains("Replace `must` with `shall` (ISO/IEC Directives Part 2)")),
        "missing ISO verb quick fix: {iso_titles:?}"
    );

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 6, "method": "shutdown", "params": null }),
    );
    let _shutdown = read_msg(&mut reader);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success(), "sorane-lsp exited with {status}");
}

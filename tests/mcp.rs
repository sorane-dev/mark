// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(all(feature = "mcp", feature = "standard-fences"))]

use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

use serde_json::{Value, json};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("sorane-mcp-{prefix}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_mcp_session(args: &[&str], requests: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-mcp"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn sorane-mcp");

    {
        let stdin = child.stdin.as_mut().expect("stdin");
        for req in requests {
            writeln!(stdin, "{req}").expect("write request");
        }
    }

    let output = child.wait_with_output().expect("wait sorane-mcp");
    assert!(
        output.status.success(),
        "sorane-mcp exited non-zero: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<Value>(line).expect("valid json-rpc response"))
        .collect()
}

#[test]
fn initialize_list_tools_and_call_core_tools() {
    let sample_spec = r#"---
title: MCP Test Spec
lang: en
---

# MCP Test Spec

:::requirement{id=REQ-MCP-1 level=MUST}
Systems MUST verify inputs offline.
:::

```decision-table id=DT-MCP-1
id: DT-MCP-1
title: Gate
hit_policy: FIRST
inputs: [ok]
outputs: [res]
rules:
  - id: R1
    when: ["true"]
    then: [pass]
  - id: R2
    when: ["-"]
    then: [fail]
test_cases:
  - id: TC1
    inputs: { ok: true }
    expected: pass
```
"#;

    let responses = run_mcp_session(
        &[],
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": { "protocolVersion": "2024-11-05" }
            }),
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/list",
                "params": {}
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "sorane_extract_specs",
                    "arguments": { "source": sample_spec }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "sorane_verify_decisions",
                    "arguments": { "source": sample_spec }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "sorane_lint",
                    "arguments": { "source": sample_spec, "sarif": true }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": "sorane_fence_catalog",
                    "arguments": { "query": "mermaid" }
                }
            }),
        ],
    );

    // Notification produces no response -> 6 responses total.
    assert_eq!(responses.len(), 6);
    assert_eq!(responses[0]["result"]["serverInfo"]["name"], "sorane-mcp");

    let tools = responses[1]["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(tools.len(), 11);

    let extracted_text = responses[2]["result"]["content"][0]["text"]
        .as_str()
        .expect("extract text");
    assert!(extracted_text.contains("REQ-MCP-1"));

    let verified_text = responses[3]["result"]["content"][0]["text"]
        .as_str()
        .expect("verify text");
    let verified: Value = serde_json::from_str(verified_text).expect("verify json");
    assert_eq!(verified["ok"], true);
    assert_eq!(verified["tests_passed"], 1);

    let sarif_text = responses[4]["result"]["content"][0]["text"]
        .as_str()
        .expect("sarif text");
    let sarif: Value = serde_json::from_str(sarif_text).expect("sarif json");
    assert_eq!(sarif["version"], "2.1.0");

    let catalog = responses[5]["result"]["content"][0]["text"]
        .as_str()
        .expect("catalog text");
    assert!(catalog.to_ascii_lowercase().contains("mermaid"));
}

#[test]
fn forced_audience_and_root_confinement_enforce_security_boundaries() {
    let dir = TempDir::new("boundary");
    let doc_path = dir.path_buf().join("guide.md");
    fs::write(
        &doc_path,
        "---\ntitle: Guide\naudience: internal\n---\n\n# Public\n\nVisible [redacted: SECRET-999].\n\n:::internal-only\n## Top Secret\n\nHidden body.\n:::\n",
    )
    .expect("write guide");

    let root_str = dir.0.to_str().expect("utf8 root");
    let responses = run_mcp_session(
        &["--root", root_str, "--audience", "external"],
        &[
            // Even when caller asks for audience=internal, server --audience external MUST win.
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "sorane_chunk",
                    "arguments": { "path": "guide.md", "audience": "internal" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "sorane_ai_markdown",
                    "arguments": { "path": "guide.md", "audience": "internal" }
                }
            }),
            // Path traversal outside --root MUST be rejected.
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "sorane_render",
                    "arguments": { "path": "../Cargo.toml" }
                }
            }),
        ],
    );

    assert_eq!(responses.len(), 3);

    let chunk_text = responses[0]["result"]["content"][0]["text"]
        .as_str()
        .expect("chunks");
    assert_eq!(responses[0]["result"]["isError"], false);
    assert!(!chunk_text.contains("Top Secret"));
    assert!(!chunk_text.contains("SECRET-999"));
    assert!(chunk_text.contains("[REDACTED]"));

    let ai_text = responses[1]["result"]["content"][0]["text"]
        .as_str()
        .expect("ai markdown");
    assert_eq!(responses[1]["result"]["isError"], false);
    assert!(!ai_text.contains("Top Secret"));
    assert!(!ai_text.contains("SECRET-999"));

    assert_eq!(responses[2]["result"]["isError"], true);
    let err_msg = responses[2]["result"]["content"][0]["text"]
        .as_str()
        .expect("err text");
    assert!(err_msg.contains("escapes configured root"));
}

impl TempDir {
    fn path_buf(&self) -> &PathBuf {
        &self.0
    }
}

#[test]
fn workspace_list_and_cross_file_lint_tools_work_and_block_escapes() {
    let dir = TempDir::new("workspace");
    let docs = dir.0.join("docs");
    fs::create_dir_all(&docs).expect("create docs");
    fs::write(
        docs.join("index.md"),
        "---\ntitle: Index\n---\n\n# Index\n\nSee [Guide](guide.md#setup) and [Broken](missing.md).\n",
    )
    .expect("write index");
    fs::write(
        docs.join("guide.md"),
        "---\ntitle: Guide\n---\n\n# Guide\n\n## Setup {#setup}\n",
    )
    .expect("write guide");

    let root_str = dir.0.to_str().expect("utf8 root");
    let responses = run_mcp_session(
        &["--root", root_str],
        &[
            json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": "sorane_list_files",
                    "arguments": { "subdir": "docs" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "sorane_lint_workspace",
                    "arguments": { "subdir": "docs" }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "sorane_lint_workspace",
                    "arguments": { "subdir": "docs", "sarif": true }
                }
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "sorane_list_files",
                    "arguments": { "subdir": ".." }
                }
            }),
        ],
    );

    assert_eq!(responses.len(), 4);

    let listed: Value = serde_json::from_str(
        responses[0]["result"]["content"][0]["text"]
            .as_str()
            .expect("list text"),
    )
    .expect("list json");
    assert_eq!(listed["count"], 2);
    assert_eq!(listed["files"], json!(["docs/guide.md", "docs/index.md"]));

    let lint_report: Value = serde_json::from_str(
        responses[1]["result"]["content"][0]["text"]
            .as_str()
            .expect("lint text"),
    )
    .expect("lint json");
    let serialized = lint_report.to_string();
    assert!(
        serialized.contains("missing.md"),
        "expected broken link diagnostic for missing.md: {serialized}"
    );
    assert!(
        !serialized.contains("guide.md#setup"),
        "valid cross-file anchor should not be flagged: {serialized}"
    );

    let sarif: Value = serde_json::from_str(
        responses[2]["result"]["content"][0]["text"]
            .as_str()
            .expect("sarif text"),
    )
    .expect("sarif json");
    assert_eq!(sarif["version"], "2.1.0");

    assert_eq!(responses[3]["result"]["isError"], true);
    assert!(
        responses[3]["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .contains("escapes configured root")
    );
}

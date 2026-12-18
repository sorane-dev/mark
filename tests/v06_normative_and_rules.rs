// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "lsp")]
use std::io::{BufRead, BufReader, BufWriter, Write};
#[cfg(any(feature = "lsp", feature = "specifications"))]
use std::process::Command;
#[cfg(feature = "lsp")]
use std::process::Stdio;
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::json;
#[cfg(feature = "lsp")]
use sorane_mark::lsp_scan_source_entities;
use sorane_mark::{
    AiMarkdownOptions, LintOptions, LintProfile, LintSeverity, RenderOptions, analyze,
    build_spec_graph, export_ai_markdown, extract_specs, lint, lint_workspace, render,
};
#[cfg(feature = "specifications")]
use sorane_mark::{DECISION_VERIFY_SCHEMA_VERSION, render_fence, verify_decision_tables};

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sorane-mark-v06-prc-{prefix}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn requirement_directive_renders_resolves_extracts_graphs_and_exports_ai() {
    let source = concat!(
        "---\nlang: en\n---\n\n",
        "# Security Baseline\n\n",
        "```policy\n",
        "- id: SEC-01\n",
        "  title: Access Control Policy\n",
        "```\n\n",
        ":::requirement{id=REQ-AUTH-01 level=MUST basis=\"policy:SEC-01, law:APPI-24\" status=accepted owner=Security} Session Timeout\n",
        "The service MUST expire idle sessions within 15 minutes.\n",
        ":::\n\n",
        "See [[req:REQ-AUTH-01]] and policy [[policy:SEC-01]].\n",
    );

    let rendered = render(source, &RenderOptions::default()).unwrap();
    assert!(
        rendered
            .html
            .contains("class=\"sorane-requirement sorane-req-must\""),
        "{}",
        rendered.html
    );
    assert!(
        rendered.html.contains("id=\"req-REQ-AUTH-01\""),
        "{}",
        rendered.html
    );
    assert!(rendered.html.contains("data-sorane-req-id=\"REQ-AUTH-01\""));
    assert!(rendered.html.contains("data-sorane-req-level=\"MUST\""));
    assert!(rendered.html.contains("basis: policy:SEC-01, law:APPI-24"));
    assert!(
        rendered
            .html
            .contains("class=\"sorane-entity-ref sorane-entity-ref-req\"")
            && rendered.html.contains("href=\"#req-REQ-AUTH-01\""),
        "{}",
        rendered.html
    );
    assert!(
        rendered.diagnostics.is_empty(),
        "{:?}",
        rendered.diagnostics
    );

    let ai = export_ai_markdown(
        source,
        &RenderOptions::default(),
        &AiMarkdownOptions::default(),
    )
    .unwrap();
    assert!(
        ai.markdown
            .contains("[Requirement REQ-AUTH-01 | MUST] Session Timeout")
    );
    assert!(
        !ai.markdown
            .contains("<section class=\"sorane-requirement\"")
    );

    let specs = extract_specs(source, &RenderOptions::default()).unwrap();
    let req_spec = specs
        .specs
        .iter()
        .find(|s| s.kind == "requirement")
        .expect("extracted requirement");
    assert_eq!(req_spec.entities.len(), 1);
    assert_eq!(req_spec.entities[0].id, "REQ-AUTH-01");
    assert_eq!(
        req_spec.entities[0].references,
        vec!["policy:SEC-01".to_owned(), "law:APPI-24".to_owned()]
    );
    assert_eq!(req_spec.data.as_ref().unwrap()["level"], json!("MUST"));

    #[cfg(feature = "lsp")]
    {
        let analyzed = analyze(source, &RenderOptions::default()).unwrap();
        let scanned = lsp_scan_source_entities(source, &analyzed.fences);
        assert!(
            scanned
                .iter()
                .any(|(e, _)| e.kind == "requirement" && e.id == "REQ-AUTH-01")
        );
    }

    let graph = build_spec_graph(&[("spec.md", source)], &RenderOptions::default()).unwrap();
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.key == "req:REQ-AUTH-01" && n.defined),
        "{:?}",
        graph.nodes
    );
    assert!(
        graph.edges.iter().any(|e| {
            e.from == "req:REQ-AUTH-01" && e.to == "policy:SEC-01" && e.relation == "derived_from"
        }),
        "{:?}",
        graph.edges
    );
    assert!(
        graph.edges.iter().any(|e| {
            e.from == "req:REQ-AUTH-01" && e.to == "law:APPI-24" && e.relation == "derived_from"
        }),
        "{:?}",
        graph.edges
    );

    let ws_dir = TempDir::new("req-ws");
    let law_md = concat!(
        "---\nlang: en\n---\n\n",
        "# Law Reference\n\n",
        "```policy\n",
        "- id: APPI-24\n",
        "  title: Disclosure Basis\n",
        "```\n",
    );
    let spec_md = concat!(
        "---\nlang: en\n---\n\n",
        "# Requirements\n\n",
        ":::requirement{id=REQ-02 level=SHALL}\n",
        "Audit records SHALL remain immutable for 5 years.\n",
        ":::\n",
    );
    let consumer_md = "---\nlang: en\n---\n\n# Architecture\n\nImplements [[req:REQ-02]].\n";
    let p_a = ws_dir.path().join("law.md");
    let p_b = ws_dir.path().join("req.md");
    let p_c = ws_dir.path().join("arch.md");
    fs::write(&p_a, law_md).unwrap();
    fs::write(&p_b, spec_md).unwrap();
    fs::write(&p_c, consumer_md).unwrap();
    let ws_report = lint_workspace(
        &[
            ("law.md", law_md),
            ("req.md", spec_md),
            ("arch.md", consumer_md),
        ],
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        ws_report.files.iter().all(|f| f.report.issues.is_empty()),
        "{:#?}",
        ws_report.files
    );
}

#[test]
fn normative_ambiguity_lint_checks_en_ja_requirements_without_affecting_prose() {
    let source = concat!(
        "---\nlang: ja\n---\n\n",
        "# 規範検査\n\n",
        "通常本文では as appropriate や必要に応じてを記述しても誤検出されない。\n\n",
        ":::requirement{id=REQ-AMB-EN level=MUST}\n",
        "The system MUST rotate keys as appropriate and retain etc.\n",
        ":::\n\n",
        ":::requirement{id=REQ-AMB-JA level=MUST}\n",
        "事業者はログを必要に応じて保存しなければならない。\n",
        ":::\n\n",
        ":::requirement{id=REQ-NO-KW level=SHOULD}\n",
        "The gateway logs client requests.\n",
        ":::\n\n",
        ":::requirement{id=REQ-OK-EN level=MUST}\n",
        "The gateway MUST reject expired bearer tokens immediately upon validation.\n",
        ":::\n\n",
        ":::requirement{id=REQ-OK-JA level=MUST}\n",
        "システムは有効期限切れのトークンを直ちに拒否しなければならない。\n",
        ":::\n",
    );

    // Off by default when no profile is configured.
    let default_report = lint(source, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(
        !default_report
            .issues
            .iter()
            .any(|i| i.rule == "normative-ambiguity")
    );

    let gov_opts = LintOptions {
        profile: Some(LintProfile::GovAccessible),
        ..Default::default()
    };
    let gov_report = lint(source, &RenderOptions::default(), &gov_opts).unwrap();
    let norm_issues: Vec<_> = gov_report
        .issues
        .iter()
        .filter(|i| i.rule == "normative-ambiguity")
        .collect();
    assert_eq!(norm_issues.len(), 3, "{norm_issues:#?}");
    assert!(
        norm_issues
            .iter()
            .all(|i| i.severity == LintSeverity::Warning)
    );
    assert!(
        norm_issues
            .iter()
            .any(|i| i.message.contains("REQ-AMB-EN") && i.message.contains("as appropriate"))
    );
    assert!(
        norm_issues
            .iter()
            .any(|i| i.message.contains("REQ-AMB-JA") && i.message.contains("必要に応じて"))
    );
    assert!(norm_issues.iter().any(|i| i.message.contains("REQ-NO-KW")));
}

#[cfg(feature = "lsp")]
#[test]
fn lsp_handles_requirement_completion_definition_and_hover() {
    fn send_msg(writer: &mut impl Write, value: &serde_json::Value) {
        let body = serde_json::to_vec(value).unwrap();
        write!(writer, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        writer.write_all(&body).unwrap();
        writer.flush().unwrap();
    }
    fn read_msg(reader: &mut impl BufRead) -> serde_json::Value {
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
        let len = content_length.expect("Content-Length");
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    }
    fn read_id(reader: &mut impl BufRead, want_id: u64) -> serde_json::Value {
        loop {
            let msg = read_msg(reader);
            if msg.get("id").and_then(serde_json::Value::as_u64) == Some(want_id) {
                return msg;
            }
        }
    }
    fn pos_at(text: &str, needle: &str) -> serde_json::Value {
        let off = text.find(needle).unwrap();
        let before = &text[..off];
        let line = before.bytes().filter(|&b| b == b'\n').count();
        let ls = before.rfind('\n').map_or(0, |p| p + 1);
        let ch: usize = text[ls..off].chars().map(char::len_utf16).sum();
        json!({ "line": line, "character": ch })
    }
    fn pos_after(text: &str, needle: &str) -> serde_json::Value {
        let off = text.find(needle).unwrap() + needle.len();
        let before = &text[..off];
        let line = before.bytes().filter(|&b| b == b'\n').count();
        let ls = before.rfind('\n').map_or(0, |p| p + 1);
        let ch: usize = text[ls..off].chars().map(char::len_utf16).sum();
        json!({ "line": line, "character": ch })
    }

    let dir = TempDir::new("lsp-req");
    let req_path = dir.path().join("req.md");
    let spec_path = dir.path().join("spec.md");
    let req_text = concat!(
        "# Requirements\n\n",
        ":::requirement{id=REQ-LSP-1 level=SHALL} API Retention\n",
        "Audit records SHALL be retained for 365 days.\n",
        ":::\n",
    );
    let spec_text = concat!(
        "# Design\n\n",
        "Follow [[req:REQ-LSP-1]].\n\n",
        "Entity ref: [[req:\n\n",
        ":::req\n",
    );
    fs::write(&req_path, req_text).unwrap();
    fs::write(&spec_path, spec_text).unwrap();

    let root_uri = format!("file://{}", dir.path().to_string_lossy());
    let req_uri = format!("file://{}", req_path.to_string_lossy());
    let spec_uri = format!("file://{}", spec_path.to_string_lossy());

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
            "params": { "rootUri": root_uri, "capabilities": {} }
        }),
    );
    let _ = read_id(&mut reader, 1);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }),
    );
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": spec_uri, "languageId": "markdown", "version": 1, "text": spec_text } }
        }),
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": spec_uri },
                "position": pos_at(spec_text, "req:REQ-LSP-1")
            }
        }),
    );
    let def_resp = read_id(&mut reader, 2);
    assert_eq!(def_resp["result"]["uri"], req_uri);

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": spec_uri },
                "position": pos_at(spec_text, "req:REQ-LSP-1")
            }
        }),
    );
    let hover_resp = read_id(&mut reader, 3);
    assert!(
        hover_resp["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("REQ-LSP-1")
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": spec_uri },
                "position": pos_after(spec_text, "Entity ref: [[req:")
            }
        }),
    );
    let entity_comp = read_id(&mut reader, 4);
    assert!(
        entity_comp["result"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["label"] == "REQ-LSP-1")
    );

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": spec_uri },
                "position": pos_after(spec_text, ":::req")
            }
        }),
    );
    let dir_comp = read_id(&mut reader, 5);
    assert!(
        dir_comp["result"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["label"] == "requirement")
    );

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 6, "method": "shutdown", "params": null }),
    );
    let _ = read_id(&mut reader, 6);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    assert!(child.wait().unwrap().success());
}

#[cfg(feature = "specifications")]
#[test]
fn feel_decision_table_verification_static_and_dynamic() {
    // 1. Clean partition (< 10 and >= 10) keeps single table & passes all inline + external tests.
    let clean_doc = concat!(
        "# Eligibility\n\n",
        "```decision-table\n",
        "id: DT-ELIG\n",
        "title: Fee Decision\n",
        "hit_policy: UNIQUE\n",
        "inputs: [age, tier]\n",
        "outputs: [decision]\n",
        "rules:\n",
        "  - id: R-CHILD\n",
        "    when: [\"< 18\", \"-\"]\n",
        "    then: [exempt]\n",
        "  - id: R-VIP\n",
        "    when: [\">= 18\", \"\\\"VIP\\\", \\\"GOLD\\\"\"]\n",
        "    then: [reduced]\n",
        "  - id: R-STD\n",
        "    when: [\"[18..120]\", \"not(\\\"VIP\\\", \\\"GOLD\\\")\"]\n",
        "    then: [standard]\n",
        "test_cases:\n",
        "  - id: TC-1\n",
        "    inputs: [12, \"BASIC\"]\n",
        "    expected: [exempt]\n",
        "  - id: TC-2\n",
        "    inputs: { age: 30, tier: \"GOLD\" }\n",
        "    expected: reduced\n",
        "```\n\n",
        "```test-vectors decision=DT-ELIG\n",
        "vectors:\n",
        "  - id: TV-STD\n",
        "    inputs: [40, \"SILVER\"]\n",
        "    expected: [standard]\n",
        "```\n",
    );
    let report = verify_decision_tables(clean_doc, &RenderOptions::default()).unwrap();
    assert_eq!(report.schema_version, DECISION_VERIFY_SCHEMA_VERSION);
    assert!(report.ok, "{report:#?}");
    assert_eq!(report.total_tables, 1);
    assert_eq!(report.total_tests, 3);
    assert_eq!(report.tests_passed, 3);
    assert_eq!(report.error_count, 0);
    assert_eq!(report.warning_count, 0);

    // 2. HTML single table without test_cases / findings keeps exactly one <table class="sorane-spec">.
    let clean_table_only = concat!(
        "title: Age Tiers\n",
        "hit_policy: UNIQUE\n",
        "inputs: [age]\n",
        "outputs: [band]\n",
        "rules:\n",
        "  - when: [\"< 20\"]\n",
        "    then: [minor]\n",
        "  - when: [\">= 20\"]\n",
        "    then: [adult]\n",
    );
    let html_clean = render_fence(clean_table_only, "decision-table")
        .unwrap()
        .unwrap();
    assert_eq!(
        html_clean.matches("<table class=\"sorane-spec\">").count(),
        1,
        "{html_clean}"
    );

    // 3. Rendered decision-table with inline test_cases includes Test Cases table.
    let table_with_tests = concat!(
        "title: Band Check\n",
        "hit_policy: UNIQUE\n",
        "inputs: [score]\n",
        "outputs: [grade]\n",
        "rules:\n",
        "  - when: [\"]0..50[\"]\n",
        "    then: [C]\n",
        "  - when: [\"[50..80)\"]\n",
        "    then: [B]\n",
        "  - when: [\"[80..100]\"]\n",
        "    then: [A]\n",
        "test_cases:\n",
        "  - id: TC-A\n",
        "    inputs: [85]\n",
        "    expected: [A]\n",
        "  - id: TC-B\n",
        "    inputs: [50]\n",
        "    expected: [B]\n",
    );
    let html_tests = render_fence(table_with_tests, "decision-table")
        .unwrap()
        .unwrap();
    assert!(
        html_tests.contains("<caption>Test Cases</caption>"),
        "{html_tests}"
    );
    assert!(html_tests.contains("<td>PASS</td>"), "{html_tests}");

    // 4. Static bugs: UNIQUE overlap, FIRST unreachable/shadowed, 1D numeric gap, and COLLECT+ sum.
    let buggy_doc = concat!(
        "# Diagnostics\n\n",
        "```decision-table\n",
        "id: DT-OVERLAP\n",
        "title: Overlap Check\n",
        "hit_policy: UNIQUE\n",
        "inputs: [income]\n",
        "outputs: [eligible]\n",
        "rules:\n",
        "  - id: R-1\n",
        "    when: [\"<= 3000000\"]\n",
        "    then: [true]\n",
        "  - id: R-2\n",
        "    when: [\"[2000000..4000000]\"]\n",
        "    then: [false]\n",
        "```\n\n",
        "```decision-table\n",
        "id: DT-GAP\n",
        "title: Interior Gap\n",
        "hit_policy: UNIQUE\n",
        "inputs: [days]\n",
        "outputs: [status]\n",
        "rules:\n",
        "  - when: [\"< 10\"]\n",
        "    then: [ok]\n",
        "  - when: [\"> 10\"]\n",
        "    then: [late]\n",
        "```\n\n",
        "```decision-table\n",
        "id: DT-FIRST\n",
        "title: Shadowed Rule\n",
        "hit_policy: FIRST\n",
        "inputs: [score]\n",
        "outputs: [tier]\n",
        "rules:\n",
        "  - id: F-1\n",
        "    when: [\"[0..100]\"]\n",
        "    then: [gold]\n",
        "  - id: F-2\n",
        "    when: [\"[20..50]\"]\n",
        "    then: [silver]\n",
        "```\n\n",
        "```decision-table\n",
        "id: DT-COLLECT\n",
        "title: Bonus Sum\n",
        "hit_policy: C+\n",
        "inputs: [score]\n",
        "outputs: [bonus]\n",
        "rules:\n",
        "  - when: [\">= 50\"]\n",
        "    then: [10]\n",
        "  - when: [\">= 80\"]\n",
        "    then: [25]\n",
        "test_cases:\n",
        "  - id: SUM-85\n",
        "    inputs: [85]\n",
        "    expected: 35\n",
        "```\n",
    );
    let buggy = verify_decision_tables(buggy_doc, &RenderOptions::default()).unwrap();
    assert!(!buggy.ok);
    assert!(!buggy.tables[0].ok);
    assert!(
        buggy.tables[0]
            .findings
            .iter()
            .any(|f| f.severity == "error" && f.title.contains("Overlapping"))
    );
    assert!(
        buggy.tables[1]
            .findings
            .iter()
            .any(|f| f.severity == "warning" && f.detail.contains("= 10")),
        "{:#?}",
        buggy.tables[1].findings
    );
    assert!(
        buggy.tables[2]
            .findings
            .iter()
            .any(|f| f.severity == "warning" && f.title.contains("Unreachable")),
        "{:#?}",
        buggy.tables[2].findings
    );
    assert!(buggy.tables[3].ok, "{:#?}", buggy.tables[3]);
    assert_eq!(buggy.tables[3].tests_passed, 1);

    // 5. CLI --verify-decisions-json exits 0 on valid doc and non-zero on failing doc.
    let dir = TempDir::new("cli-verify");
    let ok_path = dir.path().join("ok.md");
    let bad_path = dir.path().join("bad.md");
    fs::write(&ok_path, clean_doc).unwrap();
    fs::write(&bad_path, buggy_doc).unwrap();

    let ok_out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--no-config", "--verify-decisions-json"])
        .arg(&ok_path)
        .output()
        .unwrap();
    assert!(
        ok_out.status.success(),
        "{}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    let parsed_ok: serde_json::Value = serde_json::from_slice(&ok_out.stdout).unwrap();
    assert_eq!(parsed_ok["ok"], json!(true));
    assert_eq!(parsed_ok["tests_passed"], json!(3));

    let bad_out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--no-config", "--verify-decisions-json"])
        .arg(&bad_path)
        .output()
        .unwrap();
    assert!(!bad_out.status.success());
    let parsed_bad: serde_json::Value = serde_json::from_slice(&bad_out.stdout).unwrap();
    assert_eq!(parsed_bad["ok"], json!(false));
}

#[cfg(feature = "specifications")]
#[test]
fn rego_and_cedar_preview_render_audit_extract_and_link() {
    let rego_bad = concat!(
        "package authz.api\n",
        "import rego.v1\n",
        "\n",
        "# Basis: req:REQ-RBAC-1\n",
        "allow := true\n",
        "deny contains msg if {\n",
        "  input.expired\n",
        "  msg := \"token expired\"\n",
        "}\n",
    );
    let rego_html = render_fence(rego_bad, "rego preview layout=table source=full")
        .unwrap()
        .unwrap();
    assert!(
        rego_html.contains("id=\"rule-authz.api.allow\""),
        "{rego_html}"
    );
    assert!(
        rego_html.contains("Missing default deny rule"),
        "{rego_html}"
    );
    assert!(
        rego_html.contains("Unconditional allow rule"),
        "{rego_html}"
    );
    assert!(rego_html.contains("Original Rego policy"), "{rego_html}");

    let rego_tree = render_fence(rego_bad, "opa preview layout=tree")
        .unwrap()
        .unwrap();
    assert!(
        rego_tree.contains("<figure class=\"spec-preview\">")
            && rego_tree.contains("<details class=\"spec-section\">"),
        "{rego_tree}"
    );

    // Without preview attribute, rego and cedar stay normal code fences.
    let plain_doc = concat!(
        "```rego\n",
        "package plain.only\n",
        "default allow := false\n",
        "```\n\n",
        "```cedar\n",
        "permit(principal == User::\"alice\", action, resource);\n",
        "```\n",
    );
    let plain_rendered = render(plain_doc, &RenderOptions::default()).unwrap();
    assert!(
        plain_rendered
            .html
            .contains("<code class=\"language-rego\">")
    );
    assert!(
        plain_rendered
            .html
            .contains("<code class=\"language-cedar\">")
    );
    assert!(!plain_rendered.html.contains("sorane-spec"));
    let plain_specs = extract_specs(plain_doc, &RenderOptions::default()).unwrap();
    assert_eq!(plain_specs.summary.total_specs, 0);

    let cedar_src = concat!(
        "// Derived from [[req:REQ-POL-2]]\n",
        "@id(\"POL-OPEN\")\n",
        "permit(principal, action, resource);\n\n",
        "@id(\"POL-OPEN\")\n",
        "forbid(principal in Group::\"blocked\", action, resource);\n",
    );
    let cedar_html = render_fence(cedar_src, "cedar preview").unwrap().unwrap();
    assert!(cedar_html.contains("id=\"rule-POL-OPEN\""), "{cedar_html}");
    assert!(
        cedar_html.contains("Unrestricted permit policy"),
        "{cedar_html}"
    );
    assert!(
        cedar_html.contains("Duplicate Cedar @id annotation"),
        "{cedar_html}"
    );

    // Preview API works via render() on both blocks.
    let preview_md = concat!(
        "# Access Rules\n\n",
        "```rego preview\n",
        "package authz.svc\n",
        "default allow := false\n",
        "# policy:SEC-2\n",
        "allow if {\n",
        "  input.role == \"admin\"\n",
        "}\n",
        "```\n\n",
        "```cedar preview\n",
        "// policy:SEC-2\n",
        "@id(\"POL-EDIT\")\n",
        "permit(principal in Group::\"editors\", action == Action::\"edit\", resource is Document)\n",
        "when { principal.active };\n",
        "```\n\n",
        "See [[rule:authz.svc.allow]] and [[rule:POL-EDIT]].\n",
    );
    let prev = render(preview_md, &RenderOptions::default()).unwrap();
    assert!(
        prev.html
            .contains("class=\"sorane-entity-ref sorane-entity-ref-rule\"")
            && prev.html.contains("href=\"#rule-authz.svc.allow\""),
        "{}",
        prev.html
    );
    assert!(
        prev.html.contains("href=\"#rule-POL-EDIT\""),
        "{}",
        prev.html
    );

    let ai = export_ai_markdown(
        preview_md,
        &RenderOptions::default(),
        &AiMarkdownOptions::default(),
    )
    .unwrap();
    assert!(ai.markdown.contains("[Rego Policy] package authz.svc"));
    assert!(ai.markdown.contains("[Cedar Policies]"));

    let extracted = extract_specs(preview_md, &RenderOptions::default()).unwrap();
    let rego_spec = extracted.specs.iter().find(|s| s.kind == "rego").unwrap();
    let cedar_spec = extracted.specs.iter().find(|s| s.kind == "cedar").unwrap();
    assert_eq!(rego_spec.entities[0].id, "authz.svc.allow");
    assert_eq!(rego_spec.entities[0].references, vec!["policy:SEC-2"]);
    assert_eq!(cedar_spec.entities[0].id, "POL-EDIT");
    assert_eq!(cedar_spec.entities[0].references, vec!["policy:SEC-2"]);

    let graph = build_spec_graph(&[("rules.md", preview_md)], &RenderOptions::default()).unwrap();
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.key == "rule:authz.svc.allow" && n.defined)
    );
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.key == "rule:POL-EDIT" && n.defined)
    );
}

#[test]
fn rego_and_cedar_core_scanner_parity() {
    let md = concat!(
        "```rego preview\n",
        "package demo.auth\n",
        "default allow := false\n",
        "# req:REQ-9\n",
        "allow if { input.ok }\n",
        "```\n\n",
        "```cedar preview\n",
        "// req:REQ-9\n",
        "@id(\"CEDAR-9\")\n",
        "permit(principal == User::\"bob\", action, resource);\n",
        "```\n",
    );
    let analyzed = analyze(md, &RenderOptions::default()).unwrap();
    assert_eq!(analyzed.fences.len(), 2);
    let graph = build_spec_graph(&[("rules.md", md)], &RenderOptions::default()).unwrap();
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.key == "rule:demo.auth.allow" && n.defined)
    );
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.key == "rule:CEDAR-9" && n.defined)
    );

    #[cfg(feature = "lsp")]
    {
        let scanned = lsp_scan_source_entities(md, &analyzed.fences);
        assert!(scanned.iter().any(|(e, _)| e.kind == "rule"
            && e.id == "demo.auth.allow"
            && e.references == vec!["req:REQ-9"]));
        assert!(scanned.iter().any(|(e, _)| e.kind == "rule"
            && e.id == "CEDAR-9"
            && e.references == vec!["req:REQ-9"]));
    }
}

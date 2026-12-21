// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "lsp")]
use std::process::Stdio;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;
#[cfg(feature = "lsp")]
use serde_json::json;
use sorane_mark::{
    ChunkOptions, DiagnosticKind, LintOptions, LintSeverity, RenderOptions,
    SPEC_GRAPH_SCHEMA_VERSION, build_spec_graph, chunk, lint_workspace, render,
    spec_graph_to_mermaid, spec_graph_to_svg,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sorane-mark-v06-prb-{prefix}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(all(feature = "lsp", feature = "specifications"))]
fn spec_fixture(name: &str) -> String {
    fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/specs")
            .join(name),
    )
    .unwrap()
}

#[test]
fn inline_typed_entity_refs_resolve_in_core_render_and_chunk_metadata() {
    let md = concat!(
        "# Service Specification\n\n",
        "Legal anchor: [[law:art-1|第1条]] and requirement [[req:REQ-001]] and missing [[req:REQ-404]].\n\n",
        "```egov-law preview\n",
        "title: テスト法令\n",
        "articles:\n",
        "  - eid: art-1\n",
        "    num: 第1条\n",
        "    caption: 目的\n",
        "    paragraphs:\n",
        "      - num: \"1\"\n",
        "        text: 本法はデジタル手続を定める。\n",
        "```\n\n",
        "```traceability\n",
        "requirements:\n",
        "  - id: REQ-001\n",
        "    title: Audit Trail\n",
        "    status: covered\n",
        "    refs: [\"#law-art-1\"]\n",
        "```\n",
    );

    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(
        doc.html.contains(
            r##"<a class="sorane-entity-ref sorane-entity-ref-law" data-sorane-entity="law:art-1" href="#law-art-1">第1条</a>"##
        ),
        "expected resolved [[law:art-1|第1条]] link, got:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(
            r##"<a class="sorane-entity-ref sorane-entity-ref-req" data-sorane-entity="req:REQ-001" href="#req-REQ-001">Audit Trail</a>"##
        ),
        "expected resolved [[req:REQ-001]] link, got:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(
            r#"<span class="sorane-entity-ref sorane-entity-ref-unresolved" data-sorane-entity="req:REQ-404">REQ-404</span>"#
        ),
        "expected unresolved [[req:REQ-404]] span, got:\n{}",
        doc.html
    );
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::UnresolvedReference
                && d.message
                    .as_deref()
                    .is_some_and(|m| m.contains("req:REQ-404"))),
        "expected UnresolvedReference diagnostic for req:REQ-404, got: {:?}",
        doc.diagnostics
    );

    let chunked = chunk(md, &RenderOptions::default(), &ChunkOptions::default()).unwrap();
    assert!(!chunked.chunks.is_empty());
    let first = &chunked.chunks[0];
    assert!(
        first.text.contains("第1条"),
        "expected label plain text in chunk, got:\n{}",
        first.text
    );
    let entity_refs = first
        .metadata
        .get("entity_refs")
        .and_then(Value::as_array)
        .expect("chunk metadata entity_refs array");
    let refs: BTreeSet<&str> = entity_refs.iter().filter_map(Value::as_str).collect();
    assert!(refs.contains("law:art-1"));
    assert!(refs.contains("req:REQ-001"));
    assert!(refs.contains("req:REQ-404"));
}

#[cfg(feature = "specifications")]
#[test]
fn specification_blocks_emit_deterministic_entity_html_anchors() {
    let md = concat!(
        "# Anchor Coverage\n\n",
        "```egov-law preview\n",
        "title: 検証法令\n",
        "articles:\n",
        "  - eid: art-10\n",
        "    num: 第10条\n",
        "    caption: 権限\n",
        "    paragraphs:\n",
        "      - num: \"1\"\n",
        "        text: 本文\n",
        "```\n\n",
        "```traceability\n",
        "requirements:\n",
        "  - id: REQ-99\n",
        "    title: Encryption\n",
        "    status: covered\n",
        "```\n\n",
        "```decision-table\n",
        "id: access-matrix\n",
        "title: Access Matrix\n",
        "hit_policy: FIRST\n",
        "inputs: [role]\n",
        "outputs: [allow]\n",
        "rules:\n",
        "  - id: R-ADMIN\n",
        "    when: [\"\\\"admin\\\"\"]\n",
        "    then: [\"true\"]\n",
        "```\n\n",
        "```openapi\n",
        "openapi: \"3.1.0\"\n",
        "info:\n",
        "  title: Orders API\n",
        "  version: \"1.0.0\"\n",
        "paths:\n",
        "  /orders:\n",
        "    post:\n",
        "      operationId: createOrder\n",
        "      summary: Create order\n",
        "      responses:\n",
        "        '201': { description: Created }\n",
        "```\n\n",
        "```adr\n",
        "id: ADR-007\n",
        "title: Use Core Anchors\n",
        "status: accepted\n",
        "```\n\n",
        "```gherkin\n",
        "Feature: Login\n",
        "  Scenario: valid-user\n",
        "    Given a valid account\n",
        "    Then login succeeds\n",
        "```\n\n",
        "```oscal preview\n",
        "catalog:\n",
        "  metadata:\n",
        "    title: Baseline Controls\n",
        "  controls:\n",
        "    - id: AC-2\n",
        "      title: Account Management\n",
        "```\n\n",
        "```csaf preview\n",
        "document:\n",
        "  title: Advisory\n",
        "  tracking:\n",
        "    id: CSAF-2026-1\n",
        "vulnerabilities:\n",
        "  - cve: CVE-2026-9999\n",
        "    title: Sample vuln\n",
        "```\n\n",
        "```slsa preview\n",
        "_type: https://in-toto.io/Statement/v1\n",
        "subject:\n",
        "  - name: app-bin.tar.gz\n",
        "predicateType: https://slsa.dev/provenance/v1\n",
        "predicate: {}\n",
        "```\n\n",
        "```arazzo preview\n",
        "arazzo: \"1.0.0\"\n",
        "info:\n",
        "  title: Onboarding\n",
        "  version: \"1.0.0\"\n",
        "sourceDescriptions:\n",
        "  - name: orders\n",
        "    url: ./orders.yaml\n",
        "    type: openapi\n",
        "workflows:\n",
        "  - workflowId: onboard-flow\n",
        "    steps:\n",
        "      - stepId: s1\n",
        "        operationId: createOrder\n",
        "```\n\n",
        "```csvw preview\n",
        "\"@context\": http://www.w3.org/ns/csvw\n",
        "url: citizens.csv\n",
        "\"dc:title\": Citizen Registry\n",
        "tableSchema:\n",
        "  columns:\n",
        "    - name: id\n",
        "      datatype: string\n",
        "```\n\n",
        "```json-ld preview\n",
        "{\n",
        "  \"@context\": \"https://schema.org\",\n",
        "  \"@id\": \"urn:service:portal\",\n",
        "  \"@type\": \"GovernmentService\",\n",
        "  \"name\": \"Portal\"\n",
        "}\n",
        "```\n\n",
        "```openslo preview\n",
        "apiVersion: openslo/v1\n",
        "kind: SLO\n",
        "metadata:\n",
        "  name: api-availability\n",
        "spec:\n",
        "  service: gateway\n",
        "```\n\n",
        "```cloudevents preview\n",
        "id: evt-created-1\n",
        "source: /orders\n",
        "specversion: \"1.0\"\n",
        "type: org.example.order.created\n",
        "```\n\n",
        "```a2a-card preview\n",
        "name: Planner\n",
        "skills:\n",
        "  - id: verify-law\n",
        "    name: Verify Law\n",
        "```\n\n",
        "```mcp-tools preview\n",
        "tools:\n",
        "  - name: fetch_statute\n",
        "    description: Fetch statute section\n",
        "```\n\n",
        "```aibom preview\n",
        "bomFormat: CycloneDX\n",
        "components:\n",
        "  - type: machine-learning-model\n",
        "    name: classifier-v1\n",
        "  - type: data\n",
        "    name: corpus-v1\n",
        "```\n",
    );

    let doc = render(md, &RenderOptions::default()).unwrap();
    for expected_id in [
        "id=\"law-art-10\"",
        "id=\"req-REQ-99\"",
        "id=\"decision-access-matrix\"",
        "id=\"rule-R-ADMIN\"",
        "id=\"op-createOrder\"",
        "id=\"adr-ADR-007\"",
        "id=\"tv-valid-user\"",
        "id=\"ctrl-AC-2\"",
        "id=\"threat-CVE-2026-9999\"",
        "id=\"ref-app-bin.tar.gz\"",
        "id=\"wf-onboard-flow\"",
        "id=\"dataset-citizens.csv\"",
        "id=\"ref-urn-service-portal\"",
        "id=\"slo-api-availability\"",
        "id=\"event-evt-created-1\"",
        "id=\"skill-verify-law\"",
        "id=\"tool-fetch_statute\"",
        "id=\"model-classifier-v1\"",
        "id=\"dataset-corpus-v1\"",
    ] {
        assert!(
            doc.html.contains(expected_id),
            "HTML missing deterministic anchor {expected_id}\n\nHTML:\n{}",
            doc.html
        );
    }
}

#[cfg(all(feature = "lsp", feature = "specifications"))]
#[test]
fn core_entity_scanner_matches_extract_specs_across_spec_fixtures() {
    let md = format!(
        concat!(
            "```policy\nid: POL-1\ntitle: Policy 1\n```\n\n",
            "```egov-law preview\n",
            "title: e-Gov 条例\narticles:\n  - eid: art-1\n    num: 第1条\n    text: 本文\n```\n\n",
            "```akoma-ntoso preview\n{akn}\n```\n\n",
            "```oscal preview\n{oscal}\n```\n\n",
            "```csaf preview\n{csaf}\n```\n\n",
            "```slsa preview\n{slsa}\n```\n\n",
            "```csvw preview\n{csvw}\n```\n\n",
            "```json-ld preview\n{jsonld}\n```\n\n",
            "```arazzo preview\n{arazzo}\n```\n\n",
            "```openslo preview\n{openslo}\n```\n\n",
            "```cloudevents preview\n{cloudevents}\n```\n\n",
            "```a2a-card preview\n{a2a}\n```\n\n",
            "```mcp-tools preview\n{mcp}\n```\n\n",
            "```aibom preview\n{aibom}\n```\n",
        ),
        akn = spec_fixture("akoma-ntoso-act.xml"),
        oscal = spec_fixture("oscal-catalog.yaml"),
        csaf = spec_fixture("csaf-vex.json"),
        slsa = spec_fixture("slsa-v1.json"),
        csvw = spec_fixture("csvw-tablegroup.json"),
        jsonld = spec_fixture("json-ld-dcat.json"),
        arazzo = spec_fixture("arazzo-checkout.yaml"),
        openslo = spec_fixture("openslo-checkout.yaml"),
        cloudevents = spec_fixture("cloudevents-batch.json"),
        a2a = spec_fixture("a2a-card-assistant.json"),
        mcp = spec_fixture("mcp-tools-docs.json"),
        aibom = spec_fixture("aibom-cyclonedx.json"),
    );

    let opts = RenderOptions::default();
    let extracted = sorane_mark::extract_specs(&md, &opts).unwrap();
    let analysis = sorane_mark::analyze(&md, &opts).unwrap();
    let core_entities = sorane_mark::lsp_scan_document_entities(&analysis.fences);

    let extracted_keys: BTreeSet<(String, String)> = extracted
        .specs
        .iter()
        .flat_map(|s| &s.entities)
        .filter(|e| e.kind != "policy-ref")
        .map(|e| {
            (
                sorane_mark::lsp_entity_prefix(&e.kind).to_owned(),
                e.id.clone(),
            )
        })
        .collect();
    let core_keys: BTreeSet<(String, String)> = core_entities
        .iter()
        .map(|(e, _)| {
            (
                sorane_mark::lsp_entity_prefix(&e.kind).to_owned(),
                e.id.clone(),
            )
        })
        .collect();

    assert!(!core_keys.is_empty());
    assert_eq!(core_keys, extracted_keys);
}

#[test]
fn cross_doc_workspace_lint_resolves_and_flags_typed_entity_refs() {
    let files = [
        (
            "law.md",
            concat!(
                "# Law\n\n",
                "```egov-law preview\n",
                "title: 条例\n",
                "articles:\n",
                "  - eid: art-1\n",
                "    num: 第1条\n",
                "    paragraphs:\n",
                "      - num: \"1\"\n",
                "        text: 条文\n",
                "```\n",
            ),
        ),
        (
            "req.md",
            concat!(
                "# Requirements\n\n",
                "See [[law:art-1|第1条]] and broken [[req:REQ-MISSING]].\n\n",
                "```traceability\n",
                "requirements:\n",
                "  - id: REQ-1\n",
                "    title: Comply with art-1\n",
                "    status: covered\n",
                "    refs: [\"law.md#law-art-1\"]\n",
                "```\n",
            ),
        ),
    ];

    let report =
        lint_workspace(&files, &RenderOptions::default(), &LintOptions::default()).unwrap();
    let req_issues = &report
        .files
        .iter()
        .find(|f| f.path == "req.md")
        .unwrap()
        .report
        .issues;
    assert!(
        !req_issues.iter().any(|i| i.message.contains("law:art-1")),
        "law:art-1 should resolve across files: {req_issues:?}"
    );
    let broken = req_issues
        .iter()
        .find(|i| i.rule == "unresolved-entity-ref" && i.message.contains("req:REQ-MISSING"));
    assert!(
        broken.is_some_and(|i| i.severity == LintSeverity::Warning),
        "expected unresolved-entity-ref warning for req:REQ-MISSING, got: {req_issues:?}"
    );
}

#[test]
fn spec_graph_impact_coverage_mermaid_svg_and_cli_work() {
    let files = [
        (
            "law.md",
            concat!(
                "# Statute\n\n",
                "```egov-law preview\n",
                "title: 法令\n",
                "articles:\n",
                "  - eid: art-1\n",
                "    num: 第1条\n",
                "    paragraphs:\n",
                "      - num: \"1\"\n",
                "        text: 内容\n",
                "```\n",
            ),
        ),
        (
            "spec.md",
            concat!(
                "# Spec\n\n",
                "Grounded in [[law:art-1|第1条]], enforced by [[req:REQ-01]], tested by [[test:TV-01]].\n\n",
                "```traceability\n",
                "requirements:\n",
                "  - id: REQ-01\n",
                "    title: Enforce Art 1\n",
                "    status: covered\n",
                "    decisions: [\"decision:access-rule\"]\n",
                "    tests: [\"test:TV-01\"]\n",
                "  - id: REQ-ORPHAN\n",
                "    title: Uncovered Requirement\n",
                "    status: draft\n",
                "```\n\n",
                "```decision-table\n",
                "id: access-rule\n",
                "title: Access\n",
                "hit_policy: FIRST\n",
                "inputs: [role]\n",
                "outputs: [ok]\n",
                "rules:\n",
                "  - id: R-1\n",
                "    when: [\"\\\"user\\\"\"]\n",
                "    then: [\"true\"]\n",
                "```\n\n",
                "```test-vectors\n",
                "- id: TV-01\n",
                "  title: Basic test\n",
                "  verifies: \"req:REQ-01\"\n",
                "```\n",
            ),
        ),
    ];

    let graph = build_spec_graph(&files, &RenderOptions::default()).unwrap();
    assert_eq!(graph.schema_version, SPEC_GRAPH_SCHEMA_VERSION);
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.key == "law:art-1" && n.defined)
    );
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.key == "req:REQ-01" && n.defined)
    );
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.key == "test:TV-01" && n.defined)
    );
    assert!(
        graph
            .coverage
            .orphan_requirements
            .contains(&"req:REQ-ORPHAN".to_owned())
    );
    assert!(
        !graph
            .coverage
            .orphan_requirements
            .contains(&"req:REQ-01".to_owned())
    );

    let impact = graph.impact_of("law:art-1");
    assert!(impact.found);
    assert!(impact.impacted_files.iter().any(|f| f == "spec.md"));

    let mermaid = spec_graph_to_mermaid(&graph);
    assert!(mermaid.starts_with("flowchart LR"));
    assert!(mermaid.contains("law:art-1"));

    let svg = spec_graph_to_svg(&graph);
    assert!(svg.starts_with("<svg ") && svg.contains("law:art-1"));

    let dir = TempDir::new("cli-graph");
    let law_path = dir.path().join("law.md");
    let spec_path = dir.path().join("spec.md");
    fs::write(&law_path, files[0].1).unwrap();
    fs::write(&spec_path, files[1].1).unwrap();

    for (flag, expect_substr) in [
        ("--spec-graph-json", SPEC_GRAPH_SCHEMA_VERSION),
        ("--spec-graph-mermaid", "flowchart LR"),
        ("--spec-graph-svg", "<svg "),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .args(["--no-config", flag])
            .arg(&law_path)
            .arg(&spec_path)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "CLI {flag} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(
            stdout.contains(expect_substr),
            "CLI {flag} missing {expect_substr}"
        );
    }
}

#[cfg(feature = "lsp")]
#[test]
fn lsp_supports_entity_definition_hover_references_completions_symbols_and_diagnostics() {
    use std::io::{BufRead, BufReader, BufWriter, Write};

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

    fn read_response_id(reader: &mut impl BufRead, id: i64) -> Value {
        loop {
            let msg = read_msg(reader);
            if msg.get("id").and_then(Value::as_i64) == Some(id) {
                return msg;
            }
        }
    }

    fn pos_of(text: &str, needle: &str) -> Value {
        let offset = text.find(needle).unwrap();
        let before = &text[..offset];
        let line = before.bytes().filter(|&b| b == b'\n').count();
        let line_start = before.rfind('\n').map_or(0, |p| p + 1);
        let character: usize = text[line_start..offset].chars().map(char::len_utf16).sum();
        json!({ "line": line, "character": character })
    }

    fn pos_after(text: &str, needle: &str) -> Value {
        let offset = text.rfind(needle).unwrap() + needle.len();
        let before = &text[..offset];
        let line = before.bytes().filter(|&b| b == b'\n').count();
        let line_start = before.rfind('\n').map_or(0, |p| p + 1);
        let character: usize = text[line_start..offset].chars().map(char::len_utf16).sum();
        json!({ "line": line, "character": character })
    }

    let dir = TempDir::new("lsp-entity");
    let law_path = dir.path().join("law.md");
    let spec_path = dir.path().join("spec.md");

    let law_text = concat!(
        "# Statute\n\n",
        "```egov-law preview\n",
        "title: 条例\n",
        "articles:\n",
        "  - eid: art-1\n",
        "    num: 第1条\n",
        "    caption: 目的\n",
        "    paragraphs:\n",
        "      - num: \"1\"\n",
        "        text: 条文\n",
        "```\n",
    );
    let spec_text = concat!(
        "# Architecture\n\n",
        "See [[law:art-1|第1条]] and [[law:missing-99]].\n\n",
        "Complete: [[law:\n",
    );
    fs::write(&law_path, law_text).unwrap();
    fs::write(&spec_path, spec_text).unwrap();

    let root_uri = format!("file://{}", dir.path().to_string_lossy());
    let law_uri = format!("file://{}", law_path.to_string_lossy());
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
            "params": {
                "rootUri": root_uri
            }
        }),
    );
    let _ = read_response_id(&mut reader, 1);

    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "initialized",
            "params": {}
        }),
    );
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": spec_uri,
                    "languageId": "markdown",
                    "version": 1,
                    "text": spec_text
                }
            }
        }),
    );

    // Wait for publishDiagnostics for spec_uri
    let diag_notif = loop {
        let msg = read_msg(&mut reader);
        if msg.get("method").and_then(Value::as_str) == Some("textDocument/publishDiagnostics")
            && msg["params"]["uri"] == spec_uri
        {
            break msg;
        }
    };
    let diags = diag_notif["params"]["diagnostics"].as_array().unwrap();
    assert!(
        !diags.iter().any(|d| d["message"]
            .as_str()
            .is_some_and(|m| m.contains("law:art-1"))),
        "resolved cross-file [[law:art-1]] should not diagnose: {diags:?}"
    );
    assert!(
        diags.iter().any(|d| d["code"] == "unresolved-entity-ref"
            && d["message"]
                .as_str()
                .is_some_and(|m| m.contains("law:missing-99"))),
        "expected unresolved-entity-ref diagnostic for law:missing-99, got: {diags:?}"
    );

    // Definition
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": spec_uri },
                "position": pos_of(spec_text, "law:art-1")
            }
        }),
    );
    let def_resp = read_response_id(&mut reader, 2);
    assert_eq!(def_resp["result"]["uri"], law_uri);

    // Hover
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": spec_uri },
                "position": pos_of(spec_text, "law:art-1")
            }
        }),
    );
    let hover_resp = read_response_id(&mut reader, 3);
    let hover_md = hover_resp["result"]["contents"]["value"].as_str().unwrap();
    assert!(hover_md.contains("law:art-1") && hover_md.contains("law.md"));

    // References
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "textDocument/references",
            "params": {
                "textDocument": { "uri": spec_uri },
                "position": pos_of(spec_text, "law:art-1"),
                "context": { "includeDeclaration": true }
            }
        }),
    );
    let refs_resp = read_response_id(&mut reader, 4);
    let refs = refs_resp["result"].as_array().unwrap();
    assert!(refs.iter().any(|r| r["uri"] == law_uri));
    assert!(refs.iter().any(|r| r["uri"] == spec_uri));

    // Completions
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": spec_uri },
                "position": pos_after(spec_text, "Complete: [[law:")
            }
        }),
    );
    let comp_resp = read_response_id(&mut reader, 5);
    let comp_items = comp_resp["result"].as_array().unwrap();
    assert!(
        comp_items.iter().any(|item| item["label"] == "art-1"),
        "expected art-1 completion for [[law:, got: {comp_items:?}"
    );

    // Workspace symbols
    send_msg(
        &mut writer,
        &json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "workspace/symbol",
            "params": { "query": "art-1" }
        }),
    );
    let sym_resp = read_response_id(&mut reader, 6);
    let syms = sym_resp["result"].as_array().unwrap();
    assert!(
        syms.iter()
            .any(|s| s["name"].as_str().is_some_and(|n| n.contains("law:art-1"))),
        "expected law:art-1 in workspace/symbol, got: {syms:?}"
    );

    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "id": 7, "method": "shutdown", "params": null }),
    );
    let _ = read_response_id(&mut reader, 7);
    send_msg(
        &mut writer,
        &json!({ "jsonrpc": "2.0", "method": "exit", "params": null }),
    );
    drop(writer);
    let status = child.wait().unwrap();
    assert!(status.success());
}

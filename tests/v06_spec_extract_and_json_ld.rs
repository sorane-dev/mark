// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "specifications")]
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::Value;
#[cfg(feature = "specifications")]
use sorane_mark::{AiMarkdownOptions, export_ai_markdown};
use sorane_mark::{
    Audience, RenderOptions, SPECS_SCHEMA_VERSION, StandaloneOptions, extract_specs,
    render_standalone,
};

#[cfg(feature = "specifications")]
struct TempDir(PathBuf);

#[cfg(feature = "specifications")]
impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sorane-mark-v06-{prefix}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(feature = "specifications")]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(feature = "specifications")]
fn spec_fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/specs")
        .join(name);
    fs::read_to_string(path).unwrap()
}

#[cfg(feature = "specifications")]
fn run_cli(args: &[&str], stdin: Option<&str>) -> std::process::Output {
    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let mut cmd = Command::new(bin);
    cmd.arg("--no-config").args(args);
    if stdin.is_some() {
        cmd.stdin(Stdio::piped());
    }
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    if let Some(input) = stdin {
        use std::io::Write as _;
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    child.wait_with_output().unwrap()
}

#[test]
fn core_spec_extract_covers_policy_sheet_and_visuals() {
    let md = concat!(
        "---\n",
        "title: Policy & Visual Package\n",
        "lang: ja\n",
        "---\n\n",
        "```policy\n",
        "id: POL-001\n",
        "title: 行政手続オンライン化\n",
        "pillar: DX\n",
        "refs: [POL-002]\n",
        "```\n\n",
        "```policy-list\n",
        "- id: POL-002\n",
        "  title: 添付書類の省略\n",
        "```\n\n",
        "```policy-refs\n",
        "POL-001\n",
        "```\n\n",
        "```sheet\n",
        "title: 業務改革概要\n",
        "rows:\n",
        "  - cols:\n",
        "      - title: 現状課題\n",
        "        items: [紙申請, 二重入力]\n",
        "```\n\n",
        "```era-timeline\n",
        "title: ロードマップ\n",
        "eras:\n",
        "  - title: Phase 1\n",
        "    period: '2026'\n",
        "    items: [API公開]\n",
        "```\n\n",
        "```annotated-image\n",
        "src: /assets/screen.png\n",
        "caption: 申請画面\n",
        "callouts:\n",
        "  - label: 本人確認ボタン\n",
        "    x: 20\n",
        "    y: 40\n",
        "```\n",
    );

    let extracted = extract_specs(md, &RenderOptions::default()).unwrap();
    assert_eq!(extracted.schema_version, SPECS_SCHEMA_VERSION);
    assert_eq!(extracted.title.as_deref(), Some("Policy & Visual Package"));
    assert_eq!(extracted.lang.as_deref(), Some("ja"));
    assert_eq!(extracted.summary.total_specs, 6);
    assert_eq!(extracted.summary.parsed_specs, 6);
    assert_eq!(extracted.summary.error_specs, 0);
    assert!(extracted.summary.entity_count >= 3);

    assert_eq!(extracted.specs[0].kind, "policy");
    assert_eq!(extracted.specs[0].entities[0].id, "POL-001");
    assert_eq!(
        extracted.specs[0].entities[0].anchor.as_deref(),
        Some("policy-POL-001")
    );
    assert_eq!(extracted.specs[0].entities[0].references, vec!["POL-002"]);

    assert_eq!(extracted.specs[1].kind, "policy-list");
    assert_eq!(extracted.specs[2].kind, "policy-refs");
    assert_eq!(extracted.specs[3].kind, "sheet");
    assert_eq!(extracted.specs[3].title.as_deref(), Some("業務改革概要"));
    assert_eq!(extracted.specs[4].kind, "era-timeline");
    assert_eq!(extracted.specs[5].kind, "annotated-image");
    assert_eq!(extracted.specs[5].title.as_deref(), Some("申請画面"));
}

#[test]
fn extract_specs_respects_editions_variables_and_non_aborting_errors() {
    let md = concat!(
        "---\n",
        "vars:\n",
        "  program: 給付支援\n",
        "---\n\n",
        ":::internal-only\n",
        "```policy\n",
        "id: POL-INT\n",
        "title: 内部メモ\n",
        "```\n",
        ":::\n\n",
        "```policy\n",
        "id: POL-PUB\n",
        "title: \"{{vars.program}}\"\n",
        "```\n\n",
        "```policy\n",
        "not_a_valid_policy: [unclosed\n",
        "```\n",
    );

    let external_opts = RenderOptions {
        audience: Some(Audience::External),
        ..Default::default()
    };
    let extracted = extract_specs(md, &external_opts).unwrap();
    assert_eq!(extracted.summary.total_specs, 2);
    assert_eq!(extracted.summary.parsed_specs, 1);
    assert_eq!(extracted.summary.error_specs, 1);
    assert_eq!(
        extracted.specs[0].entities[0].label.as_deref(),
        Some("給付支援")
    );
    assert!(extracted.specs[1].error.is_some());
    assert!(extracted.specs[1].data.is_none());
}

#[test]
fn standalone_html_embeds_schema_org_and_neutralizes_xss_breakouts() {
    let md = concat!(
        "---\n",
        "title: Tech Doc </script><script>alert(1)</script>\n",
        "description: Overview & API Spec\n",
        "author: \"Alice </SCRIPT>\"\n",
        "organization: Digital Agency\n",
        "date: 2026-12-18\n",
        "license: https://opensource.org/licenses/MIT\n",
        "url: https://example.org/specs/1\n",
        "tags: [api, specification]\n",
        "---\n\n",
        "# Heading\n\n",
        "```policy\n",
        "id: POL-10\n",
        "title: オンライン届出\n",
        "brief: 24時間電子申請\n",
        "lead_ministry: デジタル庁\n",
        "deadline: 2027-03\n",
        "```\n",
    );

    let html = render_standalone(
        md,
        &RenderOptions::default(),
        None,
        &StandaloneOptions::default(),
    )
    .unwrap();

    assert!(html.contains("<script type=\"application/ld+json\">"));
    let ld_start = html.find("<script type=\"application/ld+json\">").unwrap();
    let style_pos = html.find("<style>").unwrap();
    assert!(
        ld_start < style_pos,
        "JSON-LD script must appear before <style>"
    );

    // Ensure raw HTML breakout tags were escaped as \u003c / \u003e
    let after_ld_open = &html[ld_start + "<script type=\"application/ld+json\">\n".len()..];
    let ld_end = after_ld_open.find("\n</script>").unwrap();
    let json_raw = &after_ld_open[..ld_end];
    assert!(!json_raw.to_ascii_lowercase().contains("</script"));
    assert!(json_raw.contains("\\u003c/script\\u003e"));

    let parsed: Value = serde_json::from_str(json_raw).unwrap();
    assert_eq!(parsed["@context"], "https://schema.org");
    let graph = parsed["@graph"].as_array().unwrap();
    assert_eq!(graph[0]["@type"], "TechArticle");
    assert_eq!(graph[0]["publisher"]["name"], "Digital Agency");
    assert_eq!(graph[0]["license"], "https://opensource.org/licenses/MIT");
    assert_eq!(graph[1]["@type"], "GovernmentService");
    assert_eq!(graph[1]["identifier"], "POL-10");

    // Unsafe javascript: license/url are filtered out
    let unsafe_meta_md = "---\ntitle: Safe URI Check\nlicense: \"javascript:alert(1)\"\nurl: \"data:text/html,<script>\"\n---\n\n# Safe\n";
    let safe_html = render_standalone(
        unsafe_meta_md,
        &RenderOptions::default(),
        None,
        &StandaloneOptions::default(),
    )
    .unwrap();
    assert!(!safe_html.contains("javascript:alert(1)"));
    assert!(!safe_html.contains("data:text/html"));

    // Opt-out disables JSON-LD embedding
    let opted_out = render_standalone(
        md,
        &RenderOptions::default(),
        None,
        &StandaloneOptions {
            embed_json_ld: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!opted_out.contains("application/ld+json"));
}

#[cfg(feature = "specifications")]
#[test]
fn standalone_html_auto_detects_legislation_terms_and_custom_json_ld_losslessly() {
    let md = concat!(
        "---\n",
        "title: デジタル社会形成基本法案\n",
        "law_num: 令和八年法律第号\n",
        "---\n\n",
        "```egov-law preview\n",
        "title: デジタル社会形成基本法\n",
        "law_num: 令和三年法律第三十五号\n",
        "articles:\n",
        "  - num: '1'\n",
        "    title: 第一条\n",
        "    caption: 目的\n",
        "    text: デジタル社会の形成に関し基本理念を定める。\n",
        "```\n\n",
        "```terms\n",
        "- term: デジタル庁\n",
        "  definition: 行政のデジタル化を担う司令塔\n",
        "```\n\n",
        "```json-ld preview\n",
        "{\"@context\":{\"dcat\":\"http://www.w3.org/ns/dcat#\"},\"@id\":\"https://example.org/dataset\",\"@type\":\"dcat:Dataset\",\"title\":\"</script>Dataset\"}\n",
        "```\n\n",
        "```json-ld\n",
        "{\"@context\":\"https://schema.org\",\"@type\":\"Thing\",\"name\":\"CodeExampleOnlyWithoutPreview\"}\n",
        "```\n",
    );

    let html = render_standalone(
        md,
        &RenderOptions::default(),
        None,
        &StandaloneOptions::default(),
    )
    .unwrap();

    // Must contain two <script type="application/ld+json"> tags (auto Schema.org + active json-ld preview)
    // and must NOT embed the inactive ```json-ld block lacking `preview` inside JSON-LD scripts
    // (it remains rendered only as code in <body>).
    let marker = "<script type=\"application/ld+json\">\n";
    let mut script_payloads = Vec::new();
    let mut rest = html.as_str();
    while let Some(pos) = rest.find(marker) {
        let after = &rest[pos + marker.len()..];
        let end = after.find("\n</script>").unwrap();
        script_payloads.push(&after[..end]);
        rest = &after[end + "\n</script>".len()..];
    }
    assert_eq!(script_payloads.len(), 2, "{html}");
    let combined_scripts = script_payloads.join("\n");
    assert!(!combined_scripts.contains("CodeExampleOnlyWithoutPreview"));
    assert!(combined_scripts.contains("\"@type\":\"Legislation\""));
    assert!(combined_scripts.contains("\"@type\":\"DefinedTermSet\""));
    assert!(combined_scripts.contains("http://www.w3.org/ns/dcat#"));
    assert!(!combined_scripts.contains("</script>Dataset"));
    assert!(combined_scripts.contains("\\u003c/script\\u003eDataset"));
}

#[cfg(feature = "specifications")]
#[test]
fn extract_specs_covers_all_v05_and_core_spec_families() {
    let md = format!(
        concat!(
            "# Master Spec Suite\n\n",
            "## Compliance & Supply Chain\n\n",
            "```oscal preview\n{oscal}\n```\n\n",
            "```csaf preview\n{csaf}\n```\n\n",
            "```slsa preview\n{slsa}\n```\n\n",
            "## Legislation & Open Data\n\n",
            "```akoma-ntoso preview\n{akn}\n```\n\n",
            "```egov-law preview\n",
            "title: e-Gov 条例サンプル\n",
            "law_num: 第1号\n",
            "articles:\n",
            "  - num: '3_2'\n",
            "    title: 第三条の二\n",
            "    text: 電子申請を認める。\n",
            "```\n\n",
            "```amendment\n",
            "title: 改正案対照表\n",
            "items:\n",
            "  - article: 第三条\n",
            "    before: 書面で提出する。\n",
            "    after: 電子情報処理組織で提出する。\n",
            "```\n\n",
            "```csvw preview\n{csvw}\n```\n\n",
            "```json-ld preview\n{jsonld}\n```\n\n",
            "## API, Reliability & AI Agents\n\n",
            "```openapi\n",
            "openapi: '3.0.3'\n",
            "info:\n",
            "  title: Citizen API\n",
            "  version: '2.0.0'\n",
            "paths:\n",
            "  /applications:\n",
            "    post:\n",
            "      operationId: createApplication\n",
            "      summary: 申請登録\n",
            "      responses:\n",
            "        '201': {{ description: Created }}\n",
            "```\n\n",
            "```json-schema\n",
            "title: Applicant\n",
            "type: object\n",
            "properties:\n",
            "  full_name:\n",
            "    type: string\n",
            "```\n\n",
            "```arazzo preview\n{arazzo}\n```\n\n",
            "```openslo preview\n{openslo}\n```\n\n",
            "```cloudevents preview\n{cloudevents}\n```\n\n",
            "```a2a-card preview\n{a2a}\n```\n\n",
            "```mcp-tools preview\n{mcp}\n```\n\n",
            "```aibom preview\n{aibom}\n```\n\n",
            "## Design, Rules & Catalogs\n\n",
            "```decision-table\n",
            "id: DT-01\n",
            "title: 給付判定\n",
            "hit_policy: UNIQUE\n",
            "inputs: [income, resident]\n",
            "outputs: [eligible]\n",
            "rules:\n",
            "  - id: R-01\n",
            "    when: [\"<= 3000000\", true]\n",
            "    then: [true]\n",
            "```\n\n",
            "```traceability\n",
            "title: 追跡表\n",
            "requirements:\n",
            "  - id: REQ-100\n",
            "    title: 入力検証\n",
            "    decisions: [decisions.md#dt-01]\n",
            "    tests: [apply.feature#@req100]\n",
            "```\n\n",
            "```gherkin\n",
            "@req100\n",
            "Feature: Application Intake\n",
            "  Scenario: Accept valid submission\n",
            "    Given valid payload\n",
            "    Then accepted\n",
            "```\n\n",
            "```terms\n",
            "- term: 本人確認\n",
            "  definition: マイナンバーカードによる認証\n",
            "```\n\n",
            "```references\n",
            "- id: RFC-2119\n",
            "  title: Key words for use in RFCs\n",
            "```\n\n",
            "```conformance\n",
            "requirements:\n",
            "  - id: CONF-1\n",
            "    status: mandatory\n",
            "```\n\n",
            "```test-vectors\n",
            "vectors:\n",
            "  - id: TV-1\n",
            "    input: 2500000\n",
            "    expected: true\n",
            "```\n\n",
            "```adr\n",
            "id: ADR-001\n",
            "title: Use JSON-LD in HTML head\n",
            "status: accepted\n",
            "```\n\n",
            "```ui-spec\n",
            "elements:\n",
            "  - id: BTN-SUBMIT\n",
            "    label: 送信\n",
            "```\n\n",
            "```stride\n",
            "threats:\n",
            "  - id: TH-1\n",
            "    category: Spoofing\n",
            "```\n\n",
            "```iam-matrix\n",
            "roles:\n",
            "  - role: Reviewer\n",
            "    action: approve\n",
            "```\n\n",
            "```oscal\n",
            "{{\"ignored_without_preview\": true}}\n",
            "```\n",
        ),
        oscal = spec_fixture("oscal-catalog.yaml"),
        csaf = spec_fixture("csaf-vex.json"),
        slsa = spec_fixture("slsa-v1.json"),
        akn = spec_fixture("akoma-ntoso-act.xml"),
        csvw = spec_fixture("csvw-tablegroup.json"),
        jsonld = spec_fixture("json-ld-dcat.json"),
        arazzo = spec_fixture("arazzo-checkout.yaml"),
        openslo = spec_fixture("openslo-checkout.yaml"),
        cloudevents = spec_fixture("cloudevents-batch.json"),
        a2a = spec_fixture("a2a-card-assistant.json"),
        mcp = spec_fixture("mcp-tools-docs.json"),
        aibom = spec_fixture("aibom-cyclonedx.json"),
    );

    let extracted = extract_specs(&md, &RenderOptions::default()).unwrap();
    // Inactive ```oscal (without preview) MUST be skipped -> 27 extracted specs
    assert_eq!(extracted.summary.total_specs, 27);
    assert_eq!(extracted.summary.parsed_specs, 27);
    assert_eq!(extracted.summary.error_specs, 0);

    let kinds: BTreeMap<&str, &sorane_mark::ExtractedSpec> = extracted
        .specs
        .iter()
        .map(|s| (s.kind.as_str(), s))
        .collect();

    assert!(kinds["egov-law"].entities.iter().any(|e| e.id == "art-3_2"));
    assert!(
        kinds["akoma-ntoso"]
            .entities
            .iter()
            .any(|e| e.id == "art_1")
    );
    assert!(kinds["amendment"].data.as_ref().unwrap()["items"].is_array());
    assert!(
        kinds["openapi"]
            .entities
            .iter()
            .any(|e| e.kind == "operation" && e.id == "createApplication")
    );
    assert!(
        kinds["decision-table"]
            .entities
            .iter()
            .any(|e| e.kind == "decision" && e.id == "DT-01")
    );
    assert!(
        kinds["decision-table"]
            .entities
            .iter()
            .any(|e| e.kind == "rule" && e.id == "R-01")
    );
    assert_eq!(kinds["traceability"].entities[0].id, "REQ-100");
    assert_eq!(kinds["traceability"].entities[0].references.len(), 2);
    assert!(kinds["oscal"].entities.iter().any(|e| e.kind == "control"));
    assert!(
        kinds["csaf"]
            .entities
            .iter()
            .any(|e| e.kind == "vulnerability")
    );
    assert!(kinds["slsa"].entities.iter().any(|e| e.kind == "artifact"));
    assert!(
        kinds["arazzo"]
            .entities
            .iter()
            .any(|e| e.kind == "workflow")
    );
    assert!(kinds["openslo"].entities.iter().any(|e| e.kind == "slo"));
    assert!(
        kinds["cloudevents"]
            .entities
            .iter()
            .any(|e| e.kind == "event")
    );
    assert!(kinds["a2a-card"].entities.iter().any(|e| e.kind == "skill"));
    assert!(kinds["mcp-tools"].entities.iter().any(|e| e.kind == "tool"));
    assert!(kinds["aibom"].entities.iter().any(|e| e.kind == "model"));
    assert!(kinds["terms"].entities.iter().any(|e| e.id == "本人確認"));
    assert!(kinds["adr"].entities.iter().any(|e| e.id == "ADR-001"));
    assert!(
        kinds["test-vectors"]
            .entities
            .iter()
            .any(|e| e.id == "TV-1")
    );
    assert!(
        kinds["conformance"]
            .entities
            .iter()
            .any(|e| e.id == "CONF-1")
    );
}

#[cfg(feature = "specifications")]
#[test]
fn ai_export_expands_newly_wired_spec_blocks() {
    let md = concat!(
        "```egov-law preview\n",
        "title: テスト条例\n",
        "articles:\n",
        "  - num: '1'\n",
        "    title: 第一条\n",
        "    text: 総則を定める。\n",
        "```\n\n",
        "```amendment\n",
        "items:\n",
        "  - article: 第一条\n",
        "    before: 旧文言\n",
        "    after: 新文言\n",
        "```\n\n",
        "```decision-table\n",
        "title: Fee Waiver\n",
        "inputs: [income]\n",
        "outputs: [waived]\n",
        "rules:\n",
        "  - when: [\"< 200\"]\n",
        "    then: [true]\n",
        "```\n\n",
        "```traceability\n",
        "requirements:\n",
        "  - id: REQ-9\n",
        "    title: Check fee waiver\n",
        "```\n\n",
        "```openapi\n",
        "openapi: '3.0.0'\n",
        "info:\n",
        "  title: Fee API\n",
        "  version: '1.0'\n",
        "paths:\n",
        "  /waiver:\n",
        "    get:\n",
        "      operationId: getWaiver\n",
        "      summary: Query fee waiver status\n",
        "      responses:\n",
        "        '200': { description: OK }\n",
        "```\n",
    );

    let ai =
        export_ai_markdown(md, &RenderOptions::default(), &AiMarkdownOptions::default()).unwrap();
    assert!(ai.markdown.contains("[Legal Provisions] テスト条例"));
    assert!(ai.markdown.contains("[Amendment] 新旧対照表"));
    assert!(ai.markdown.contains("[Decision Table] Fee Waiver"));
    assert!(ai.markdown.contains("[Traceability] Traceability"));
    assert!(ai.markdown.contains("[OpenAPI 3.0.0] Fee API v1.0"));
    assert!(ai.markdown.contains("getWaiver"));
}

#[cfg(feature = "specifications")]
#[test]
fn cli_extract_specs_and_no_json_ld_work_across_single_stdin_batch_and_outdir() {
    let tmp = TempDir::new("cli");
    let src_dir = tmp.path().join("src");
    let a = src_dir.join("a.md");
    let b = src_dir.join("sub/b.md");
    let out_dir = tmp.path().join("out");
    fs::create_dir_all(b.parent().unwrap()).unwrap();

    let doc_a = "---\ntitle: Doc A\n---\n\n```policy\nid: PA\ntitle: Policy A\n```\n";
    let doc_b = "---\ntitle: Doc B\n---\n\n```traceability\nrequirements:\n  - id: RB\n    title: Req B\n```\n";
    fs::write(&a, doc_a).unwrap();
    fs::write(&b, doc_b).unwrap();

    // 1. Stdin
    let stdin_res = run_cli(&["--extract-specs-json", "-"], Some(doc_a));
    assert!(
        stdin_res.status.success(),
        "{}",
        String::from_utf8_lossy(&stdin_res.stderr)
    );
    let stdin_json: Value = serde_json::from_slice(&stdin_res.stdout).unwrap();
    assert_eq!(stdin_json["schema_version"], SPECS_SCHEMA_VERSION);
    assert_eq!(stdin_json["summary"]["total_specs"], 1);

    // 2. Multi-file stdout
    let batch_res = run_cli(
        &[
            "--extract-specs-json",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
        ],
        None,
    );
    assert!(
        batch_res.status.success(),
        "{}",
        String::from_utf8_lossy(&batch_res.stderr)
    );
    let batch_json: Value = serde_json::from_slice(&batch_res.stdout).unwrap();
    assert_eq!(batch_json["files"].as_array().unwrap().len(), 2);

    // 3. --out-dir emits .specs.json (directory input preserves subdirs)
    let outdir_res = run_cli(
        &[
            "--extract-specs-json",
            "--out-dir",
            out_dir.to_str().unwrap(),
            src_dir.to_str().unwrap(),
        ],
        None,
    );
    assert!(
        outdir_res.status.success(),
        "{}",
        String::from_utf8_lossy(&outdir_res.stderr)
    );
    let out_a: Value =
        serde_json::from_str(&fs::read_to_string(out_dir.join("a.specs.json")).unwrap()).unwrap();
    assert_eq!(out_a["specs"][0]["kind"], "policy");
    let out_b: Value =
        serde_json::from_str(&fs::read_to_string(out_dir.join("sub/b.specs.json")).unwrap())
            .unwrap();
    assert_eq!(out_b["specs"][0]["kind"], "traceability");

    // 4. --standalone with and without --no-json-ld
    let with_ld = run_cli(&["--standalone", "-"], Some(doc_a));
    assert!(with_ld.status.success());
    assert!(String::from_utf8_lossy(&with_ld.stdout).contains("application/ld+json"));

    let without_ld = run_cli(&["--standalone", "--no-json-ld", "-"], Some(doc_a));
    assert!(without_ld.status.success());
    assert!(!String::from_utf8_lossy(&without_ld.stdout).contains("application/ld+json"));

    // 5. Conflict checks
    let bad_no_ld = run_cli(&["--no-json-ld", "-"], Some(doc_a));
    assert!(!bad_no_ld.status.success());
    let bad_combo = run_cli(&["--extract-specs-json", "--standalone", "-"], Some(doc_a));
    assert!(!bad_combo.status.success());
}

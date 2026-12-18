// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "specifications")]

use std::{fmt::Write as _, fs, path::PathBuf};

use sorane_mark::{
    AiMarkdownOptions, ChunkOptions, RenderOptions, chunk, export_ai_markdown, render, render_fence,
};

fn spec_fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/specs")
        .join(name);
    fs::read_to_string(path).unwrap()
}

#[test]
fn oscal_supports_all_five_models_filters_layouts_and_audits() {
    let catalog = spec_fixture("oscal-catalog.yaml");
    assert!(render_fence(&catalog, "preview").is_none());

    let rendered_cat = render_fence(&catalog, "oscal preview").unwrap().unwrap();
    assert!(rendered_cat.contains("Government Security Baseline Catalog"));
    assert!(rendered_cat.contains("ac-1"));
    assert!(rendered_cat.contains("ac-2.1"));
    assert!(rendered_cat.contains("au-2"));
    assert!(!rendered_cat.contains("Audit Findings"));

    let filtered_cat = render_fence(&catalog, "oscal preview control=ac layout=tree")
        .unwrap()
        .unwrap();
    assert!(filtered_cat.contains("ac-1"));
    assert!(filtered_cat.contains("ac-2.1"));
    assert!(!filtered_cat.contains("au-2"));

    let with_source = render_fence(&catalog, "oscal preview control=ac source=full")
        .unwrap()
        .unwrap();
    assert!(with_source.contains("<details"));
    assert!(with_source.contains("language-yaml"));

    let src_only = render_fence(&catalog, "oscal preview layout=source")
        .unwrap()
        .unwrap();
    assert!(src_only.contains("language-yaml"));

    // Duplicate control IDs & missing metadata triggers audit findings.
    let audit_cat = r#"{
      "catalog": {
        "metadata": { "title": "Bad <script>alert(1)</script> Cat" },
        "controls": [
          { "id": "ac-1", "title": "First" },
          { "id": "AC-1", "title": "" }
        ]
      }
    }"#;
    let audit_html = render_fence(audit_cat, "oscal preview").unwrap().unwrap();
    assert!(!audit_html.contains("<script>"));
    assert!(audit_html.contains("&lt;script&gt;"));
    assert!(audit_html.contains("Missing OSCAL version"));
    assert!(audit_html.contains("Duplicate control ID"));
    assert!(audit_html.contains("Missing control title"));

    // Profile model (YAML)
    let profile = r#"
profile:
  metadata:
    title: Agency Tailored Profile
    version: "1.0"
    oscal-version: "1.1.2"
  imports:
    - href: "./catalog.json"
      include-controls:
        - with-ids: ["ac-1", "au-2"]
      exclude-controls:
        - with-ids: ["au-3"]
  modify:
    set-parameters:
      - param-id: ac-1_prm_1
        values: ["CISO"]
    alters:
      - control-id: ac-2
        adds:
          - position: ending
"#;
    let prof_html = render_fence(profile, "oscal preview control=ac")
        .unwrap()
        .unwrap();
    assert!(prof_html.contains("Agency Tailored Profile"));
    assert!(prof_html.contains("include-controls"));
    assert!(prof_html.contains("ac-1_prm_1"));

    // System Security Plan fixture (JSON)
    let ssp = spec_fixture("oscal-ssp.json");
    let ssp_html = render_fence(&ssp, "oscal preview").unwrap().unwrap();
    assert!(ssp_html.contains("Civic Portal Platform"));
    assert!(ssp_html.contains("OIDC Gateway"));
    assert!(ssp_html.contains("implemented"));
    assert!(ssp_html.contains("Non-complete control status"));

    let ssp_partial = render_fence(&ssp, "oscal preview status=partial")
        .unwrap()
        .unwrap();
    assert!(ssp_partial.contains("au-2"));
    assert!(!ssp_partial.contains(">ac-2<"));

    // Component Definition model (JSON)
    let comp_def = r#"{
      "component-definition": {
        "metadata": { "title": "Gateway Components", "oscal-version": "1.1.2" },
        "components": [
          {
            "uuid": "c1",
            "type": "software",
            "title": "Auth Proxy",
            "description": "Enforces mTLS",
            "control-implementations": [
              {
                "source": "sp800-53",
                "implemented-requirements": [
                  { "control-id": "sc-8", "description": "TLS 1.3 enforced" }
                ]
              }
            ]
          }
        ]
      }
    }"#;
    let cd_html = render_fence(comp_def, "oscal preview").unwrap().unwrap();
    assert!(cd_html.contains("Auth Proxy"));
    assert!(cd_html.contains("sc-8"));

    // Assessment Results fixture (YAML)
    let ar = spec_fixture("oscal-assessment.yaml");
    let ar_html = render_fence(&ar, "oscal preview status=not-satisfied")
        .unwrap()
        .unwrap();
    assert!(ar_html.contains("au-2"));
    assert!(ar_html.contains("Control objective not satisfied"));
    assert!(ar_html.contains("Open assessment risk"));

    // Invalid non-OSCAL & oversized catalog
    let invalid = render_fence("{\"not_oscal\": {}}", "oscal preview").unwrap();
    assert!(invalid.is_err());

    let mut huge = String::from(
        "{\"catalog\":{\"metadata\":{\"title\":\"Huge\",\"oscal-version\":\"1.1.2\"},\"controls\":[",
    );
    for i in 0..1025 {
        if i > 0 {
            huge.push(',');
        }
        let _ = write!(huge, "{{\"id\":\"c-{i}\",\"title\":\"Ctrl {i}\"}}");
    }
    huge.push_str("]}}");
    let err = render_fence(&huge, "oscal preview").unwrap().unwrap_err();
    assert!(err.message.contains("1024"));
}

#[test]
fn csaf_resolves_product_tree_cvss_filters_and_audits() {
    let csaf_doc = spec_fixture("csaf-vex.json");
    let full = render_fence(&csaf_doc, "csaf preview").unwrap().unwrap();
    assert!(full.contains("SORANE-CSAF-2026-0042"));
    assert!(full.contains("8.6 HIGH"));
    assert!(full.contains("CWE-444"));
    assert!(full.contains("Sorane Civic Gateway 2.4.0 (CSAFPID-0001)"));
    assert!(full.contains("vulnerable_code_not_in_execute_path"));
    assert!(full.contains("pkg:cargo/civic-gateway@2.4.1"));

    // csaf-vex alias + cve filter + status filter + tree layout
    let filtered = render_fence(
        &csaf_doc,
        "csaf-vex preview cve=CVE-2026-1001 status=known_affected layout=tree",
    )
    .unwrap()
    .unwrap();
    assert!(filtered.contains("CVE-2026-1001"));
    assert!(!filtered.contains("CVE-2026-1002"));

    // Invalid status filter errors cleanly
    let bad_filter = render_fence(&csaf_doc, "csaf preview status=unknown_bucket").unwrap();
    assert!(bad_filter.is_err());

    // Audit findings: wrong version, TLP:RED, affected without remediation, VEX not_affected without flag, dangling PID, XSS
    let bad_csaf = r#"{
      "document": {
        "category": "csaf_vex",
        "csaf_version": "1.2",
        "title": "Bad <b>XSS</b>",
        "distribution": { "tlp": { "label": "RED" } },
        "publisher": {},
        "tracking": {}
      },
      "vulnerabilities": [
        {
          "cve": "CVE-2026-9001",
          "product_status": {
            "known_affected": ["MISSING-PID"],
            "known_not_affected": ["MISSING-PID"]
          }
        }
      ]
    }"#;
    let bad_html = render_fence(bad_csaf, "csaf preview").unwrap().unwrap();
    assert!(!bad_html.contains("<b>XSS</b>"));
    assert!(bad_html.contains("&lt;b&gt;XSS&lt;/b&gt;"));
    assert!(bad_html.contains("Unexpected CSAF version"));
    assert!(bad_html.contains("Missing tracking ID"));
    assert!(bad_html.contains("Restricted TLP marking"));
    assert!(bad_html.contains("Affected vulnerability lacks remediation"));
    assert!(bad_html.contains("Missing VEX justification"));
    assert!(bad_html.contains("Unresolved product ID"));
}

#[test]
fn slsa_supports_v1_dsse_v02_vsa_and_audits() {
    let v1 = spec_fixture("slsa-v1.json");
    let v1_html = render_fence(&v1, "slsa preview layout=table source=full")
        .unwrap()
        .unwrap();
    assert!(v1_html.contains("in-toto Statement v1"));
    assert!(v1_html.contains("SLSA Provenance v1"));
    assert!(v1_html.contains("sha256:9f86d081884c…"));
    assert!(v1_html.contains("https://github.com/actions/runner/github-hosted"));
    assert!(v1_html.contains("sbom.cdx.json"));
    assert!(v1_html.contains("<details"));

    let dsse = spec_fixture("slsa-dsse.json");
    let dsse_html = render_fence(&dsse, "in-toto preview").unwrap().unwrap();
    assert!(dsse_html.contains("DSSE Envelope"));
    assert!(dsse_html.contains("SLSA Provenance v0.2"));
    assert!(dsse_html.contains("sigstore-oidc:actions@sorane.dev"));
    assert!(dsse_html.contains("gov-portal-cli-linux-amd64"));
    assert!(dsse_html.contains("run-99123"));

    // SLSA VSA & intoto alias
    let vsa = r#"{
      "_type": "https://in-toto.io/Statement/v1",
      "subject": [{ "name": "release.tar.gz", "digest": { "sha256": "abcd1234abcd1234abcd" } }],
      "predicateType": "https://slsa.dev/verification_summary/v1",
      "predicate": {
        "verifier": { "id": "https://verifier.example.gov" },
        "verificationResult": "PASSED",
        "verifiedLevels": ["SLSA_BUILD_LEVEL_3"],
        "timeVerified": "2026-12-18T00:00:00Z"
      }
    }"#;
    let vsa_html = render_fence(vsa, "intoto preview").unwrap().unwrap();
    assert!(vsa_html.contains("SLSA Verification Summary"));
    assert!(vsa_html.contains("SLSA_BUILD_LEVEL_3"));

    // Audit checks: weak hash, missing builder.id, unpinned dep, unsigned DSSE
    let weak_dsse = r#"{
      "payloadType": "application/vnd.in-toto+json",
      "payload": "eyJfdHlwZSI6Imh0dHBzOi8vaW4tdG90by5pby9TdGF0ZW1lbnQvdjEiLCJzdWJqZWN0IjpbeyJuYW1lIjoiPGltZz4iLCJkaWdlc3QiOnsic2hhMSI6ImFiY2QifX1dLCJwcmVkaWNhdGVUeXBlIjoiaHR0cHM6Ly9zbHNhLmRldi9wcm92ZW5hbmNlL3YxIiwicHJlZGljYXRlIjp7ImJ1aWxkRGVmaW5pdGlvbiI6eyJyZXNvbHZlZERlcGVuZGVuY2llcyI6W3sidXJpIjoiaHR0cHM6Ly9leGFtcGxlLm9yZyJ9XX19fQ==",
      "signatures": []
    }"#;
    let weak_html = render_fence(weak_dsse, "slsa preview").unwrap().unwrap();
    assert!(!weak_html.contains("<img>"));
    assert!(weak_html.contains("&lt;img&gt;"));
    assert!(weak_html.contains("Weak digest algorithm"));
    assert!(weak_html.contains("Missing builder ID"));
    assert!(weak_html.contains("Missing build type"));
    assert!(weak_html.contains("Unpinned dependency"));
    assert!(weak_html.contains("Unsigned DSSE envelope"));

    let bad_b64 = render_fence(
        r#"{"payloadType":"application/vnd.in-toto+json","payload":"!!!not-b64!!!"}"#,
        "slsa preview",
    )
    .unwrap();
    assert!(bad_b64.is_err());
}

#[test]
fn plain_fences_remain_code_while_ai_export_and_chunk_expand_previews() {
    let oscal = spec_fixture("oscal-ssp.json");
    let csaf = spec_fixture("csaf-vex.json");
    let slsa = spec_fixture("slsa-v1.json");

    let doc_src = format!(
        "# Compliance Overview\n\n\
        ```oscal\n{{\"catalog\":{{\"metadata\":{{\"title\":\"Code\"}}}}}}\n```\n\n\
        ```oscal preview\n{oscal}\n```\n\n\
        ```csaf preview\n{csaf}\n```\n\n\
        ```slsa preview\n{slsa}\n```\n"
    );

    let html_doc = render(&doc_src, &RenderOptions::default()).unwrap();
    assert!(html_doc.html.contains("language-oscal"));
    assert!(html_doc.html.contains("Civic Portal Platform"));
    assert!(html_doc.html.contains("SORANE-CSAF-2026-0042"));
    assert!(html_doc.html.contains("in-toto Statement v1"));

    // Plain fences without preview keep raw highlighted/pre code blocks
    assert!(render_fence("{}", "csaf").is_none());
    assert!(render_fence("{}", "slsa").is_none());

    // AI export and RAG chunking both expand oscal/csaf/slsa previews cleanly while keeping bare ```oscal code blocks intact
    let ai_doc = export_ai_markdown(
        &doc_src,
        &RenderOptions::default(),
        &AiMarkdownOptions::default(),
    )
    .unwrap();
    assert!(ai_doc.markdown.contains("```oscal\n{\"catalog\""));
    assert!(ai_doc.markdown.contains("[OSCAL System Security Plan]"));
    assert!(ai_doc.markdown.contains("[CSAF 2.0 csaf_vex]"));
    assert!(ai_doc.markdown.contains("[SLSA / in-toto]"));

    let chunks = chunk(
        &doc_src,
        &RenderOptions::default(),
        &ChunkOptions {
            expand_structured_fences: true,
            ..Default::default()
        },
    )
    .unwrap();
    let combined: String = chunks
        .chunks
        .iter()
        .map(|c| c.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(combined.contains("[OSCAL System Security Plan]"));
    assert!(combined.contains("[CSAF 2.0 csaf_vex]"));
    assert!(combined.contains("[SLSA / in-toto]"));
}

#[cfg(feature = "lsp")]
#[test]
fn lsp_specs_register_oscal_csaf_and_slsa_metadata() {
    use sorane_mark::lookup_fence_spec;

    let oscal = lookup_fence_spec("oscal").expect("oscal spec");
    assert_eq!(oscal.canonical, "oscal");
    assert!(oscal.requires_preview);
    assert!(oscal.attributes.iter().any(|(k, _)| *k == "control="));

    let csaf = lookup_fence_spec("csaf-vex").expect("csaf-vex alias");
    assert_eq!(csaf.canonical, "csaf");
    assert!(csaf.requires_preview);
    assert!(csaf.attributes.iter().any(|(k, _)| *k == "cve="));

    let in_toto = lookup_fence_spec("in-toto").expect("in-toto alias");
    assert_eq!(in_toto.canonical, "slsa");
    assert!(in_toto.requires_preview);
}

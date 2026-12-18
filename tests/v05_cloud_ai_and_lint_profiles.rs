// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "specifications")]
use std::fs;
use std::{
    collections::BTreeMap,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

use serde_json::Value;
#[cfg(not(feature = "specifications"))]
use sorane_mark::RenderOptions;
#[cfg(feature = "specifications")]
use sorane_mark::{
    AiMarkdownOptions, ChunkOptions, RenderOptions, chunk, export_ai_markdown, render, render_fence,
};
use sorane_mark::{LintOptions, LintProfile, LintSeverity, ProjectConfig, RuleLevel, lint};

#[cfg(feature = "specifications")]
fn spec_fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/specs")
        .join(name);
    fs::read_to_string(path).unwrap()
}

fn run_cli(args: &[&str], stdin_data: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin_data.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[cfg(feature = "specifications")]
#[test]
fn openslo_renders_filters_layouts_and_audits_multi_doc_specs() {
    let yaml = spec_fixture("openslo-checkout.yaml");
    assert!(render_fence(&yaml, "openslo").is_none());

    let html = render_fence(&yaml, "openslo preview").unwrap().unwrap();
    assert!(html.contains("OpenSLO: checkout-availability"));
    assert!(html.contains("Checkout API Service"));
    assert!(html.contains("checkout-api"));
    assert!(html.contains("99.90%"));
    assert!(html.contains("ref:checkout-success-ratio"));
    assert!(html.contains("checkout-burn-alert"));
    assert!(!html.contains("Audit Findings"));

    let only_slo = render_fence(&yaml, "openslo preview kind=SLO")
        .unwrap()
        .unwrap();
    assert!(only_slo.contains("checkout-availability"));
    assert!(!only_slo.contains("Fast Burn Alert"));

    let by_service = render_fence(&yaml, "openslo preview service=checkout-api")
        .unwrap()
        .unwrap();
    assert!(by_service.contains("checkout-availability"));

    let table_src = render_fence(&yaml, "openslo preview layout=table source=full")
        .unwrap()
        .unwrap();
    assert!(table_src.contains("checkout-success-ratio"));
    assert!(table_src.contains("Original OpenSLO manifest"));

    let tree_html = render_fence(&yaml, "openslo preview layout=tree")
        .unwrap()
        .unwrap();
    assert!(tree_html.contains("checkout-availability"));

    let src_only = render_fence(&yaml, "openslo preview layout=source")
        .unwrap()
        .unwrap();
    assert!(src_only.contains("language-yaml"));

    let bad = r#"apiVersion: openslo/v1
kind: SLO
metadata:
  name: broken-slo
spec:
  service: missing-svc
  indicatorRef: missing-sli
  objectives:
    - displayName: Bad Target
      target: 1.5
"#;
    let bad_html = render_fence(bad, "openslo preview").unwrap().unwrap();
    assert!(bad_html.contains("Audit Findings"));
}

#[cfg(feature = "specifications")]
#[test]
fn cloudevents_supports_batch_alias_filters_and_audits() {
    let json = spec_fixture("cloudevents-batch.json");
    assert!(render_fence(&json, "cloudevents").is_none());
    assert!(render_fence(&json, "cloudevent").is_none());

    let html = render_fence(&json, "cloudevents preview").unwrap().unwrap();
    assert!(html.contains("evt-2026-0001"));
    assert!(html.contains("evt-2026-0002"));
    assert!(html.contains("org.example.order.created"));
    assert!(html.contains("traceparent"));
    assert!(html.contains("partitionkey"));
    assert!(!html.contains("Audit Findings"));

    let filtered_type = render_fence(&json, "cloudevent preview type=org.example.payment.settled")
        .unwrap()
        .unwrap();
    assert!(filtered_type.contains("evt-2026-0002"));
    assert!(!filtered_type.contains("evt-2026-0001"));

    let filtered_subj = render_fence(&json, "cloudevents preview subject=ord-98412")
        .unwrap()
        .unwrap();
    assert!(filtered_subj.contains("evt-2026-0001"));
    assert!(!filtered_subj.contains("evt-2026-0002"));

    let src_full = render_fence(&json, "cloudevents preview layout=table source=full")
        .unwrap()
        .unwrap();
    assert!(src_full.contains("Original CloudEvents"));

    let tree_html = render_fence(&json, "cloudevents preview layout=tree")
        .unwrap()
        .unwrap();
    assert!(tree_html.contains("evt-2026-0001"));

    let src_only = render_fence(&json, "cloudevents preview layout=source")
        .unwrap()
        .unwrap();
    assert!(src_only.contains("language-json"));

    let bad = r#"[
      {"specversion":"0.3","id":"dup","source":"/a","type":"t.1","Bad-Ext":"x"},
      {"specversion":"1.0","id":"dup","source":"javascript:alert(1)","type":"t.2"}
    ]"#;
    let bad_html = render_fence(bad, "cloudevents preview").unwrap().unwrap();
    assert!(bad_html.contains("Audit Findings"));
}

#[cfg(feature = "specifications")]
#[test]
fn a2a_card_renders_capabilities_security_skills_and_audits() {
    let json = spec_fixture("a2a-card-assistant.json");
    assert!(render_fence(&json, "a2a-card").is_none());
    assert!(render_fence(&json, "agent-card").is_none());

    let html = render_fence(&json, "a2a-card preview").unwrap().unwrap();
    assert!(html.contains("Sorane Policy Assistant"));
    assert!(html.contains("streaming"));
    assert!(html.contains("oauth2"));
    assert!(html.contains("review-compliance"));
    assert!(html.contains("summarize-adr"));
    assert!(!html.contains("Audit Findings"));

    let filtered = render_fence(&json, "agent-card preview skill=review-compliance")
        .unwrap()
        .unwrap();
    assert!(filtered.contains("Review Compliance Spec"));
    assert!(!filtered.contains("Summarize MADR Decision"));

    let with_source = render_fence(&json, "a2a-card preview layout=table source=full")
        .unwrap()
        .unwrap();
    assert!(with_source.contains("Original A2A Agent Card"));

    let tree_html = render_fence(&json, "a2a-card preview layout=tree")
        .unwrap()
        .unwrap();
    assert!(tree_html.contains("Sorane Policy Assistant"));

    let bad = r#"{
      "name": "Insecure Agent",
      "url": "javascript:evil()",
      "version": "1.0",
      "authentication": {"schemes": ["bearer"], "credentials": "sk-secret-value"},
      "skills": [{"id": "s1", "name": "Task"}]
    }"#;
    let bad_html = render_fence(bad, "a2a-card preview").unwrap().unwrap();
    assert!(bad_html.contains("Embedded credentials"));
    assert!(bad_html.contains("Unsafe"));
}

#[cfg(feature = "specifications")]
#[test]
fn mcp_tools_renders_tools_resources_prompts_filters_and_audits() {
    let json = spec_fixture("mcp-tools-docs.json");
    assert!(render_fence(&json, "mcp-tools").is_none());
    assert!(render_fence(&json, "mcp").is_none());

    let html = render_fence(&json, "mcp-tools preview").unwrap().unwrap();
    assert!(html.contains("sorane-docs-mcp"));
    assert!(html.contains("search_docs"));
    assert!(html.contains("rebuild_search_index"));
    assert!(html.contains("docs://index/llms.txt"));
    assert!(html.contains("audit_accessibility"));
    assert!(html.contains("query"));
    assert!(!html.contains("Audit Findings"));

    let filtered = render_fence(&json, "mcp preview tool=search_docs")
        .unwrap()
        .unwrap();
    assert!(filtered.contains("search_docs"));
    assert!(!filtered.contains("rebuild_search_index"));

    let tree_html = render_fence(&json, "mcp-tools preview layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(tree_html.contains("sorane-docs-mcp"));
    assert!(tree_html.contains("Original MCP manifest"));

    let bad = r#"{
      "tools": [
        {"name": "unsafe_op", "inputSchema": {"type": "object"}}
      ],
      "resources": [
        {"name": "bad_res", "uri": "javascript:evil()"}
      ]
    }"#;
    let bad_html = render_fence(bad, "mcp-tools preview").unwrap().unwrap();
    assert!(bad_html.contains("Audit Findings"));
}

#[cfg(feature = "specifications")]
#[test]
fn aibom_supports_cyclonedx_spdx3_model_card_filters_and_audits() {
    let cdx = spec_fixture("aibom-cyclonedx.json");
    assert!(render_fence(&cdx, "aibom").is_none());
    assert!(render_fence(&cdx, "ml-bom").is_none());

    let html = render_fence(&cdx, "aibom preview").unwrap().unwrap();
    assert!(html.contains("sorane-doc-classifier"));
    assert!(html.contains("Apache-2.0"));
    assert!(html.contains("macro-f1"));
    assert!(html.contains("gov-spec-samples"));
    assert!(html.contains("Sorane Open Documentation Lab"));
    assert!(html.contains("Japanese technical specifications"));
    assert!(html.contains("Automated Routing Bias"));
    assert!(!html.contains("Audit Findings"));

    let dataset_only = render_fence(&cdx, "ml-bom preview kind=dataset")
        .unwrap()
        .unwrap();
    assert!(dataset_only.contains("gov-spec-samples"));
    assert!(!dataset_only.contains("Performance Metrics"));

    let tree_src = render_fence(&cdx, "aibom preview layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(tree_src.contains("sorane-doc-classifier"));
    assert!(tree_src.contains("Original AI BOM"));

    // SPDX 3.0 AI Profile + PII governance finding
    let spdx3 = r#"{
      "@context": "https://spdx.org/rdf/3.0.1/spdx-context.jsonld",
      "name": "Internal LLM BOM",
      "specVersion": "3.0.1",
      "@graph": [
        {
          "type": "ai_AIPackage",
          "spdxId": "urn:spdx:model-1",
          "name": "civic-llm",
          "software_packageVersion": "1.0",
          "ai_domain": "QA",
          "declaredLicense": "MIT"
        },
        {
          "type": "dataset_DatasetPackage",
          "spdxId": "urn:spdx:ds-1",
          "name": "citizen-tickets",
          "dataset_datasetType": "text",
          "dataset_hasSensitivePersonalInformation": "yes"
        }
      ]
    }"#;
    let spdx_html = render_fence(spdx3, "aibom preview").unwrap().unwrap();
    assert!(spdx_html.contains("SPDX 3.0 AI"));
    assert!(spdx_html.contains("civic-llm"));
    assert!(spdx_html.contains("Sensitive personal data without governance note"));
}

#[cfg(feature = "specifications")]
#[test]
fn ai_markdown_chunking_and_render_expand_pr_d_specs() {
    let openslo = spec_fixture("openslo-checkout.yaml");
    let cloudevents = spec_fixture("cloudevents-batch.json");
    let a2a = spec_fixture("a2a-card-assistant.json");
    let mcp = spec_fixture("mcp-tools-docs.json");
    let aibom = spec_fixture("aibom-cyclonedx.json");

    let md = format!(
        "# Cloud & AI Specs\n\n\
         ```openslo preview\n{openslo}\n```\n\n\
         ```cloudevents preview\n{cloudevents}\n```\n\n\
         ```a2a-card preview\n{a2a}\n```\n\n\
         ```mcp-tools preview\n{mcp}\n```\n\n\
         ```aibom preview\n{aibom}\n```\n\n\
         ```mcp-tools\n{{\"server\":{{\"name\":\"raw-only\"}},\"tools\":[]}}\n```\n"
    );

    let ai = export_ai_markdown(
        &md,
        &RenderOptions::default(),
        &AiMarkdownOptions::default(),
    )
    .unwrap();
    assert!(ai.markdown.contains("[OpenSLO]"));
    assert!(ai.markdown.contains("[CloudEvents "));
    assert!(ai.markdown.contains("[A2A Agent Card]"));
    assert!(ai.markdown.contains("[MCP]"));
    assert!(ai.markdown.contains("[AI BOM ("));
    assert!(ai.markdown.contains("raw-only"));

    let chunks = chunk(
        &md,
        &RenderOptions::default(),
        &ChunkOptions {
            expand_structured_fences: true,
            ..Default::default()
        },
    )
    .unwrap();
    let joined: String = chunks
        .chunks
        .iter()
        .map(|c| c.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(joined.contains("[OpenSLO]"));
    assert!(joined.contains("[CloudEvents "));
    assert!(joined.contains("[A2A Agent Card]"));
    assert!(joined.contains("[MCP]"));
    assert!(joined.contains("[AI BOM ("));

    let doc = render(&md, &RenderOptions::default()).unwrap();
    assert!(doc.html.contains("checkout-availability"));
    assert!(doc.html.contains("evt-2026-0001"));
    assert!(doc.html.contains("Sorane Policy Assistant"));
    assert!(doc.html.contains("search_docs"));
    assert!(doc.html.contains("sorane-doc-classifier"));
}

#[cfg(all(feature = "specifications", feature = "lsp"))]
#[test]
fn lsp_specs_register_pr_d_metadata_and_aliases() {
    use sorane_mark::lookup_fence_spec;

    let openslo = lookup_fence_spec("openslo").expect("openslo spec");
    assert_eq!(openslo.canonical, "openslo");
    assert!(openslo.requires_preview);
    assert!(openslo.attributes.iter().any(|(k, _)| *k == "kind="));
    assert!(openslo.attributes.iter().any(|(k, _)| *k == "service="));

    let ce = lookup_fence_spec("cloudevent").expect("cloudevent alias");
    assert_eq!(ce.canonical, "cloudevents");
    assert!(ce.requires_preview);
    assert!(ce.attributes.iter().any(|(k, _)| *k == "type="));
    assert!(ce.attributes.iter().any(|(k, _)| *k == "subject="));
    assert!(
        !ce.attributes.iter().any(|(k, _)| *k == "source="),
        "cloudevents must not shadow source=full disclosure attribute"
    );

    let a2a = lookup_fence_spec("agent-card").expect("agent-card alias");
    assert_eq!(a2a.canonical, "a2a-card");
    assert!(a2a.requires_preview);
    assert!(a2a.attributes.iter().any(|(k, _)| *k == "skill="));

    let mcp = lookup_fence_spec("mcp").expect("mcp alias");
    assert_eq!(mcp.canonical, "mcp-tools");
    assert!(mcp.requires_preview);
    assert!(mcp.attributes.iter().any(|(k, _)| *k == "tool="));

    let aibom = lookup_fence_spec("ml-bom").expect("ml-bom alias");
    assert_eq!(aibom.canonical, "aibom");
    assert!(aibom.requires_preview);
    assert!(aibom.attributes.iter().any(|(k, _)| *k == "kind="));
}

#[test]
fn lint_profile_parsing_and_unchanged_default_behavior() {
    assert_eq!(
        LintProfile::from_name("gov-accessible"),
        Some(LintProfile::GovAccessible)
    );
    assert_eq!(
        LintProfile::from_name("gov"),
        Some(LintProfile::GovAccessible)
    );
    assert_eq!(
        LintProfile::from_name("agent-skill"),
        Some(LintProfile::AgentSkill)
    );
    assert_eq!(
        LintProfile::from_name("skill"),
        Some(LintProfile::AgentSkill)
    );
    assert_eq!(LintProfile::from_name("madr"), Some(LintProfile::Madr));
    assert_eq!(LintProfile::from_name("adr"), Some(LintProfile::Madr));
    assert_eq!(LintProfile::from_name("unknown"), None);
    assert_eq!(LintProfile::GovAccessible.as_str(), "gov-accessible");
    assert_eq!(LintProfile::AgentSkill.to_string(), "agent-skill");
    assert_eq!(LintProfile::Madr.to_string(), "madr");

    // Without a profile, none of the profile-specific rules fire and internal secrets are ignored.
    let doc = "---\naudience: internal\n---\n\n## Subheading without H1\n\nhttps://example.com\n\n```\ncode\n```\n\ngh_token=ghp_0123456789abcdefghijklmnopqrstuvwxyz\n";
    let report = lint(doc, &RenderOptions::default(), &LintOptions::default()).unwrap();
    for rule in [
        "missing-h1",
        "missing-document-lang",
        "bare-url-link",
        "unlabeled-code-block",
        "skill-missing-front-matter",
        "madr-missing-h1",
        "potential-secret",
    ] {
        assert!(
            !report.issues.iter().any(|i| i.rule == rule),
            "default profile should not emit {rule}"
        );
    }
}

#[test]
fn lint_profile_gov_accessible_enforces_wcag_and_allows_overrides() {
    let bad = "## Subsection Only\n\n![](img.png)\n\nSee <https://example.org/spec> and [](https://example.org).\n\n```\nplain\n```\n";
    let opts = LintOptions {
        profile: Some(LintProfile::GovAccessible),
        ..LintOptions::default()
    };
    let report = lint(bad, &RenderOptions::default(), &opts).unwrap();

    let by_rule: BTreeMap<&str, LintSeverity> = report
        .issues
        .iter()
        .map(|i| (i.rule.as_str(), i.severity))
        .collect();
    assert_eq!(by_rule.get("missing-h1"), Some(&LintSeverity::Error));
    assert_eq!(
        by_rule.get("missing-document-lang"),
        Some(&LintSeverity::Warning)
    );
    assert_eq!(by_rule.get("bare-url-link"), Some(&LintSeverity::Warning));
    assert_eq!(
        by_rule.get("unlabeled-code-block"),
        Some(&LintSeverity::Warning)
    );
    assert_eq!(by_rule.get("missing-image-alt"), Some(&LintSeverity::Error));
    assert_eq!(by_rule.get("empty-link-text"), Some(&LintSeverity::Error));

    // Multiple H1 headings trigger Warning.
    let multi_h1 = "---\nlang: en\n---\n\n# First Title\n\n# Second Title\n";
    let multi_report = lint(multi_h1, &RenderOptions::default(), &opts).unwrap();
    assert!(
        multi_report
            .issues
            .iter()
            .any(|i| i.rule == "multiple-h1" && i.severity == LintSeverity::Warning)
    );

    // Explicit RuleLevel::Off overrides profile rules.
    let mut overridden = opts.clone();
    overridden
        .rules
        .insert("missing-document-lang".into(), RuleLevel::Off);
    let override_report = lint(
        "# Single H1\n\n[Accessible Guide](https://example.org)\n\n```rust\nfn ok() {}\n```\n",
        &RenderOptions::default(),
        &overridden,
    )
    .unwrap();
    assert_eq!(override_report.summary.errors, 0);
    assert_eq!(override_report.summary.warnings, 0);

    // Accessible document passes cleanly under GovAccessible.
    let good = "---\nlang: ja\n---\n\n# 行政手続ガイド\n\n詳細は [公式ガイドライン](https://example.org/guide) を参照してください。\n\n```bash\necho ok\n```\n";
    let good_report = lint(good, &RenderOptions::default(), &opts).unwrap();
    assert_eq!(good_report.summary.errors, 0);
    assert_eq!(good_report.summary.warnings, 0);
}

#[test]
fn lint_profile_agent_skill_checks_frontmatter_secrets_and_length() {
    let opts = LintOptions {
        profile: Some(LintProfile::AgentSkill),
        ..LintOptions::default()
    };

    // Missing front matter + missing heading + secret leaked even without audience: external.
    let no_fm = "Just plain instructions with secret token ghp_0123456789abcdefghijklmnopqrstuvwxyz\n\nTODO: finish later\n";
    let no_fm_report = lint(no_fm, &RenderOptions::default(), &opts).unwrap();
    assert!(
        no_fm_report
            .issues
            .iter()
            .any(|i| i.rule == "skill-missing-front-matter" && i.severity == LintSeverity::Error)
    );
    assert!(
        no_fm_report
            .issues
            .iter()
            .any(|i| i.rule == "skill-missing-heading" && i.severity == LintSeverity::Warning)
    );
    assert!(
        no_fm_report
            .issues
            .iter()
            .any(|i| i.rule == "potential-secret" && i.severity == LintSeverity::Error)
    );
    assert!(
        no_fm_report
            .issues
            .iter()
            .any(|i| i.rule == "draft-marker" && i.severity == LintSeverity::Warning)
    );

    // Missing name and description inside front matter + excessive length (>500 lines).
    let mut long_body = String::from("---\ntitle: Helper\n---\n\n# Helper\n");
    for n in 0..505 {
        long_body.push_str(&format!("Line {n}\n"));
    }
    let long_report = lint(&long_body, &RenderOptions::default(), &opts).unwrap();
    assert!(
        long_report
            .issues
            .iter()
            .any(|i| i.rule == "skill-missing-name" && i.severity == LintSeverity::Error)
    );
    assert!(
        long_report
            .issues
            .iter()
            .any(|i| i.rule == "skill-missing-description" && i.severity == LintSeverity::Error)
    );
    assert!(
        long_report
            .issues
            .iter()
            .any(|i| i.rule == "skill-excessive-length" && i.severity == LintSeverity::Warning)
    );

    // Valid concise skill passes with 0 issues.
    let valid = "---\nname: review-prs\ndescription: Review pull requests cleanly.\n---\n\n# Review PRs\n\nFollow the checklist.\n";
    let valid_report = lint(valid, &RenderOptions::default(), &opts).unwrap();
    assert_eq!(valid_report.summary.errors, 0);
    assert_eq!(valid_report.summary.warnings, 0);

    // Explicit audience: internal still checks secrets when AgentSkill profile is active.
    let internal_secret = "---\nname: internal-skill\ndescription: Uses internal instructions.\naudience: internal\n---\n\n# Internal Skill\n\ntoken=ghp_0123456789abcdefghijklmnopqrstuvwxyz\n";
    let internal_report = lint(internal_secret, &RenderOptions::default(), &opts).unwrap();
    assert!(
        internal_report
            .issues
            .iter()
            .any(|i| i.rule == "potential-secret" && i.severity == LintSeverity::Error)
    );
}

#[test]
fn lint_profile_madr_validates_sections_statuses_and_utf8_safety() {
    let opts = LintOptions {
        profile: Some(LintProfile::Madr),
        ..LintOptions::default()
    };

    // Empty MADR fails required structural rules.
    let empty_report = lint("No headings here.", &RenderOptions::default(), &opts).unwrap();
    assert!(
        empty_report
            .issues
            .iter()
            .any(|i| i.rule == "madr-missing-h1" && i.severity == LintSeverity::Error)
    );
    assert!(
        empty_report
            .issues
            .iter()
            .any(|i| i.rule == "madr-missing-status" && i.severity == LintSeverity::Error)
    );
    assert!(
        empty_report
            .issues
            .iter()
            .any(|i| i.rule == "madr-missing-context" && i.severity == LintSeverity::Error)
    );
    assert!(
        empty_report
            .issues
            .iter()
            .any(|i| i.rule == "madr-missing-decision" && i.severity == LintSeverity::Error)
    );
    assert!(
        empty_report
            .issues
            .iter()
            .any(|i| i.rule == "madr-missing-consequences" && i.severity == LintSeverity::Warning)
    );

    // Japanese UTF-8 regression: byte index 7 inside multi-byte Japanese chars must not panic,
    // and empty Status: fires madr-missing-status.
    let jp_empty_status = "# 決定記録\n\n- あいうえお\n- Status:   \n\n## Context\n\n背景\n\n## Decision\n\n決定\n\n## Consequences\n\n影響\n";
    let jp_report = lint(jp_empty_status, &RenderOptions::default(), &opts).unwrap();
    assert!(
        jp_report
            .issues
            .iter()
            .any(|i| i.rule == "madr-missing-status" && i.severity == LintSeverity::Error),
        "empty Status: should report madr-missing-status"
    );

    // Unrecognized status triggers madr-invalid-status.
    let invalid_status = "# ADR-002\n\n* Status: maybe\n\n## Context and Problem Statement\n\nNeed a queue.\n\n## Decision Outcome\n\nUse NATS.\n\n### Consequences\n\nOperational simplicity.\n";
    let invalid_report = lint(invalid_status, &RenderOptions::default(), &opts).unwrap();
    assert!(
        invalid_report
            .issues
            .iter()
            .any(|i| i.rule == "madr-invalid-status" && i.severity == LintSeverity::Warning)
    );
    assert_eq!(invalid_report.summary.errors, 0);

    // Valid MADR with bullet `Superseded by ...` passes cleanly.
    let valid_bullet = "# ADR-003 Use soraneMark\n\n* Status: superseded by ADR-004\n\n## Context and Problem Statement\n\nNeed machine-readable docs.\n\n## Decision Outcome\n\nAdopt soraneMark.\n\n### Consequences\n\nUnified HTML and AI Markdown export.\n";
    let valid_bullet_report = lint(valid_bullet, &RenderOptions::default(), &opts).unwrap();
    assert_eq!(valid_bullet_report.summary.errors, 0);
    assert_eq!(valid_bullet_report.summary.warnings, 0);

    // Valid MADR with front matter status passes cleanly.
    let valid_fm = "---\nstatus: accepted\n---\n\n# ADR-004\n\n## Context\n\nContext text.\n\n## Decision\n\nAccepted approach.\n\n## Consequences\n\nClear maintenance.\n";
    let valid_fm_report = lint(valid_fm, &RenderOptions::default(), &opts).unwrap();
    assert_eq!(valid_fm_report.summary.errors, 0);
    assert_eq!(valid_fm_report.summary.warnings, 0);

    // Valid MADR with `## Status` section passes cleanly.
    let valid_sec = "# ADR-005\n\n## Status\n\nAccepted\n\n## Context and Problem Statement\n\nNeed config validation.\n\n## Decision\n\nAdd profile presets.\n\n## Consequences\n\nConsistent checks.\n";
    let valid_sec_report = lint(valid_sec, &RenderOptions::default(), &opts).unwrap();
    assert_eq!(valid_sec_report.summary.errors, 0);
    assert_eq!(valid_sec_report.summary.warnings, 0);
}

#[test]
fn lint_profile_config_toml_json_and_cli_work() {
    // ProjectConfig TOML [lint] profile + profile overlay merging.
    let cfg = ProjectConfig::from_toml(
        r#"
[lint]
profile = "madr"

[profiles.gov.lint]
profile = "gov-accessible"
"#,
    )
    .unwrap();
    assert_eq!(cfg.lint.as_ref().unwrap().profile, Some(LintProfile::Madr));
    let gov_cfg = cfg.resolve_profile("gov").unwrap();
    assert_eq!(
        gov_cfg.lint.as_ref().unwrap().profile,
        Some(LintProfile::GovAccessible)
    );

    // JSON deserialization (used by --lint-config and Wasm lint_json).
    let parsed: LintOptions = serde_json::from_str(r#"{"profile":"gov-accessible"}"#).unwrap();
    assert_eq!(parsed.profile, Some(LintProfile::GovAccessible));

    // CLI --lint --lint-profile gov-accessible fails on missing H1 and missing lang.
    let cli_fail = run_cli(
        &[
            "--no-config",
            "--lint-json",
            "--lint-profile",
            "gov-accessible",
            "-",
        ],
        "## No H1\n",
    );
    assert!(!cli_fail.status.success());
    let report: Value = serde_json::from_slice(&cli_fail.stdout).unwrap();
    let rules: Vec<&str> = report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["rule"].as_str())
        .collect();
    assert!(rules.contains(&"missing-h1"));
    assert!(rules.contains(&"missing-document-lang"));

    // CLI --lint-profile madr succeeds on valid MADR.
    let valid_madr = "---\nstatus: accepted\n---\n\n# ADR\n\n## Context\n\nA.\n\n## Decision\n\nB.\n\n## Consequences\n\nC.\n";
    let cli_ok = run_cli(
        &["--no-config", "--lint-json", "--lint-profile", "madr", "-"],
        valid_madr,
    );
    assert!(
        cli_ok.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&cli_ok.stderr)
    );

    // --lint-profile without --lint is rejected.
    let no_lint = run_cli(&["--lint-profile", "madr", "-"], "# Ok\n");
    assert!(!no_lint.status.success());
    assert!(String::from_utf8_lossy(&no_lint.stderr).contains("require --lint or --lint-json"));

    // Unknown profile is rejected cleanly.
    let unknown = run_cli(&["--lint", "--lint-profile", "nonexistent", "-"], "# Ok\n");
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unknown --lint-profile"));
}

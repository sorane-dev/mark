// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

#[cfg(feature = "lsp")]
use sorane_mark::lsp_scan_source_entities;
#[cfg(feature = "specifications")]
use sorane_mark::{AiMarkdownOptions, export_ai_markdown, render_fence};
use sorane_mark::{
    LintOptions, LintProfile, LintSeverity, RenderOptions, RuleLevel, StandaloneOptions, analyze,
    build_spec_graph, extract_specs, lint, render, render_standalone,
};

#[cfg(feature = "specifications")]
#[test]
fn gov_blocks_render_audit_extract_export_and_link() {
    // 1. form-spec (and application-form alias)
    let bad_form = concat!(
        "id: FORM-BAD\n",
        "title: Permit Application\n",
        "fields:\n",
        "  - id: full_name\n",
        "    label: Full Name\n",
        "    type: text\n",
        "  - id: full_name\n",
        "    label: \"\"\n",
        "    type: select\n",
        "    required: true\n",
        "  - id: tax_id\n",
        "    label: Tax Identifier\n",
        "    type: my_number\n",
    );
    let form_html = render_fence(bad_form, "form-spec layout=table source=full")
        .unwrap()
        .unwrap();
    assert!(form_html.contains("id=\"screen-FORM-BAD\""), "{form_html}");
    assert!(form_html.contains("Duplicate form field ID"), "{form_html}");
    assert!(
        form_html.contains("PII field lacks retention or legal basis"),
        "{form_html}"
    );
    assert!(
        form_html.contains("Selection field missing options"),
        "{form_html}"
    );
    assert!(
        form_html.contains("Required field missing label"),
        "{form_html}"
    );
    assert!(form_html.contains("Original form specification"));

    let form_alias = render_fence(bad_form, "application-form layout=tree")
        .unwrap()
        .unwrap();
    assert!(form_alias.contains("<figure class=\"spec-preview\""));

    // 2. dcat (and dcat-ap alias)
    let bad_dcat = concat!(
        "id: catalog-main\n",
        "title: Open Data Catalog\n",
        "datasets:\n",
        "  - id: census-2025\n",
        "    title: Census Population\n",
        "    distributions:\n",
        "      - title: Bad Export\n",
        "        accessURL: javascript:alert(1)\n",
    );
    let dcat_html = render_fence(bad_dcat, "dcat-ap").unwrap().unwrap();
    assert!(
        dcat_html.contains("id=\"dataset-census-2025\""),
        "{dcat_html}"
    );
    assert!(dcat_html.contains("Missing dataset license"), "{dcat_html}");
    assert!(dcat_html.contains("Missing publisher"), "{dcat_html}");
    assert!(dcat_html.contains("Missing contactPoint"), "{dcat_html}");
    assert!(
        dcat_html.contains("Unsafe distribution URI scheme"),
        "{dcat_html}"
    );
    assert!(
        dcat_html.contains("Distribution missing mediaType/format"),
        "{dcat_html}"
    );

    // 3. dpia (and pia alias)
    let bad_dpia = concat!(
        "title: Citizen Portal PIA\n",
        "system: Portal\n",
        "data_categories:\n",
        "  - name: Health Records\n",
        "    sensitive: true\n",
        "risks:\n",
        "  - id: RISK-01\n",
        "    title: Unauthorized Access\n",
        "    impact: high\n",
        "controls:\n",
        "  - id: CTRL-DPIA-1\n",
        "    title: Audit Logging\n",
        "    status: active\n",
    );
    let dpia_html = render_fence(bad_dpia, "pia").unwrap().unwrap();
    assert!(dpia_html.contains("id=\"threat-RISK-01\""), "{dpia_html}");
    assert!(dpia_html.contains("id=\"ctrl-CTRL-DPIA-1\""), "{dpia_html}");
    assert!(
        dpia_html.contains("Missing legal basis for processing"),
        "{dpia_html}"
    );
    assert!(
        dpia_html.contains("High risk lacks mitigation"),
        "{dpia_html}"
    );
    assert!(
        dpia_html.contains("Sensitive data category lacks retention period"),
        "{dpia_html}"
    );
    assert!(dpia_html.contains("Missing DPO contact"), "{dpia_html}");

    // 4. ocds (and open-contracting alias)
    let bad_ocds = concat!(
        "releases:\n",
        "  - id: rel-1\n",
        "    tender:\n",
        "      id: T-1\n",
        "      title: Cloud Procurement\n",
        "      procurementMethod: direct\n",
        "      value: { amount: 1000, currency: JPY }\n",
        "    awards:\n",
        "      - id: A-1\n",
        "        value: { amount: 1500, currency: JPY }\n",
        "    contracts:\n",
        "      - id: C-1\n",
        "        awardID: A-MISSING\n",
        "        value: { amount: 1500, currency: JPY }\n",
    );
    let ocds_html = render_fence(bad_ocds, "open-contracting").unwrap().unwrap();
    assert!(ocds_html.contains("Missing OCID"), "{ocds_html}");
    assert!(
        ocds_html.contains("Non-competitive procurement lacks rationale"),
        "{ocds_html}"
    );
    assert!(
        ocds_html.contains("Contract references unknown awardID"),
        "{ocds_html}"
    );
    assert!(
        ocds_html.contains("exceeds tender estimate by &gt;20%"),
        "{ocds_html}"
    );

    // 5. Clean combined document: cross-refs, extract_specs, AI Markdown, and spec_graph
    let clean_doc = concat!(
        "---\nlang: en\n---\n\n",
        "# Governance Package\n\n",
        ":::requirement{id=REQ-GOV-1 level=MUST}\n",
        "Personal data MUST be minimized and cataloged.\n",
        ":::\n\n",
        "```form-spec\n",
        "id: FORM-REG\n",
        "title: Resident Registration\n",
        "basis: [\"req:REQ-GOV-1\"]\n",
        "fields:\n",
        "  - id: applicant\n",
        "    label: Applicant Name\n",
        "    type: text\n",
        "    required: true\n",
        "```\n\n",
        "```dcat\n",
        "title: Municipal Datasets\n",
        "publisher: Digital Agency\n",
        "license: https://creativecommons.org/licenses/by/4.0/\n",
        "contactPoint: data@example.go.jp\n",
        "datasets:\n",
        "  - id: DS-PERMITS\n",
        "    title: Permit Registry\n",
        "    conformsTo: [\"req:REQ-GOV-1\"]\n",
        "    distributions:\n",
        "      - title: CSV Dump\n",
        "        accessURL: https://example.go.jp/permits.csv\n",
        "        mediaType: text/csv\n",
        "```\n\n",
        "```dpia\n",
        "title: Registration DPIA\n",
        "legal_basis: Art. 6(1)(e)\n",
        "dpo: dpo@example.go.jp\n",
        "review_date: 2026-10-01\n",
        "risks:\n",
        "  - id: THREAT-LEAK\n",
        "    title: Data Leakage\n",
        "    impact: high\n",
        "    mitigation: Encryption at rest\n",
        "    refs: [\"req:REQ-GOV-1\"]\n",
        "controls:\n",
        "  - id: CTRL-ENC\n",
        "    title: KMS Encryption\n",
        "    status: active\n",
        "```\n\n",
        "```ocds\n",
        "ocid: ocds-demo-001\n",
        "buyer:\n",
        "  name: City Procurement Office\n",
        "tender:\n",
        "  id: T-10\n",
        "  title: Portal Build\n",
        "  status: complete\n",
        "  procurementMethod: open\n",
        "  value: { amount: 10000, currency: JPY }\n",
        "awards:\n",
        "  - id: AW-1\n",
        "    status: active\n",
        "    value: { amount: 9500, currency: JPY }\n",
        "    suppliers:\n",
        "      - name: Acme Corp\n",
        "contracts:\n",
        "  - id: CT-1\n",
        "    awardID: AW-1\n",
        "    status: active\n",
        "    value: { amount: 9500, currency: JPY }\n",
        "```\n\n",
        "Links: [[screen:FORM-REG]], [[dataset:DS-PERMITS]], [[threat:THREAT-LEAK]], [[ctrl:CTRL-ENC]], [[ref:ocds-demo-001]].\n",
    );

    let doc = render(clean_doc, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(
        doc.html.contains("href=\"#screen-FORM-REG\""),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains("href=\"#dataset-DS-PERMITS\""),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains("href=\"#threat-THREAT-LEAK\""),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("href=\"#ctrl-CTRL-ENC\""), "{}", doc.html);
    assert!(
        doc.html.contains("href=\"#ref-ocds-demo-001\""),
        "{}",
        doc.html
    );

    let ai = export_ai_markdown(
        clean_doc,
        &RenderOptions::default(),
        &AiMarkdownOptions::default(),
    )
    .unwrap();
    assert!(ai.markdown.contains("[Form Spec] Resident Registration"));
    assert!(ai.markdown.contains("[DCAT] Municipal Datasets"));
    assert!(ai.markdown.contains("[DPIA] Registration DPIA"));
    assert!(ai.markdown.contains("[OCDS] 1 releases"));

    let specs = extract_specs(clean_doc, &RenderOptions::default()).unwrap();
    for kind in ["form-spec", "dcat", "dpia", "ocds"] {
        let s = specs
            .specs
            .iter()
            .find(|s| s.kind == kind)
            .unwrap_or_else(|| panic!("missing spec kind {kind}"));
        assert!(s.findings.is_empty(), "{kind}: {:?}", s.findings);
    }

    let graph = build_spec_graph(&[("gov.md", clean_doc)], &RenderOptions::default()).unwrap();
    for key in [
        "screen:FORM-REG",
        "dataset:DS-PERMITS",
        "threat:THREAT-LEAK",
        "ctrl:CTRL-ENC",
        "ref:ocds-demo-001",
    ] {
        assert!(
            graph.nodes.iter().any(|n| n.key == key && n.defined),
            "missing defined graph node {key}: {:?}",
            graph.nodes
        );
    }
}

#[test]
fn gov_blocks_core_scanner_parity() {
    let md = concat!(
        "```form-spec\n",
        "id: FORM-CORE\n",
        "basis: [\"req:REQ-1\"]\n",
        "fields:\n  - id: f1\n",
        "```\n\n",
        "```dcat\n",
        "datasets:\n  - id: DS-CORE\n    conformsTo: [\"req:REQ-1\"]\n",
        "```\n\n",
        "```dpia\n",
        "risks:\n  - id: R-CORE\n    refs: [\"req:REQ-1\"]\n",
        "controls:\n  - id: C-CORE\n",
        "```\n\n",
        "```ocds\n",
        "ocid: ocds-core-1\n",
        "tender:\n  title: Core Tender\n",
        "```\n",
    );
    let graph = build_spec_graph(&[("core.md", md)], &RenderOptions::default()).unwrap();
    for key in [
        "screen:FORM-CORE",
        "dataset:DS-CORE",
        "threat:R-CORE",
        "ctrl:C-CORE",
        "ref:ocds-core-1",
    ] {
        assert!(
            graph.nodes.iter().any(|n| n.key == key && n.defined),
            "core graph missing {key}"
        );
    }

    #[cfg(feature = "lsp")]
    {
        let analyzed = analyze(md, &RenderOptions::default()).unwrap();
        let scanned = lsp_scan_source_entities(md, &analyzed.fences);
        assert!(
            scanned
                .iter()
                .any(|(e, _)| e.kind == "form" && e.id == "FORM-CORE")
        );
        assert!(
            scanned
                .iter()
                .any(|(e, _)| e.kind == "dataset" && e.id == "DS-CORE")
        );
        assert!(
            scanned
                .iter()
                .any(|(e, _)| e.kind == "threat" && e.id == "R-CORE")
        );
        assert!(
            scanned
                .iter()
                .any(|(e, _)| e.kind == "control" && e.id == "C-CORE")
        );
        assert!(
            scanned
                .iter()
                .any(|(e, _)| e.kind == "reference" && e.id == "ocds-core-1")
        );
    }
    let _ = analyze(md, &RenderOptions::default()).unwrap();
}

#[test]
fn standalone_html_print_pdfua_and_skip_link() {
    let ja_md = concat!(
        "---\n",
        "lang: ja\n",
        "title: デジタル手続仕様書\n",
        "description: 行政手続の公開仕様\n",
        "author: デジタル推進チーム\n",
        "date: 2026-12-01\n",
        "modified: 2026-12-18\n",
        "---\n\n",
        "# デジタル手続仕様書\n\n",
        "詳細は[公式ポータル](https://example.go.jp/)を参照。\n",
    );
    let ja_html = render_standalone(
        ja_md,
        &RenderOptions::default(),
        None,
        &StandaloneOptions::default(),
    )
    .unwrap();
    assert!(ja_html.contains("<html lang=\"ja\">"));
    assert!(ja_html.contains("<meta name=\"dcterms.language\" content=\"ja\">"));
    assert!(ja_html.contains("<meta name=\"description\" content=\"行政手続の公開仕様\">"));
    assert!(ja_html.contains("<meta name=\"author\" content=\"デジタル推進チーム\">"));
    assert!(ja_html.contains("<meta name=\"dcterms.issued\" content=\"2026-12-01\">"));
    assert!(ja_html.contains("<meta name=\"dcterms.modified\" content=\"2026-12-18\">"));
    assert!(ja_html.contains(
        "<a class=\"sorane-skip-link\" href=\"#sorane-main-content\">本文へスキップ</a>"
    ));
    assert!(ja_html.contains(
        "<main class=\"sorane-document\">\n<div id=\"sorane-main-content\" tabindex=\"-1\"></div>"
    ));
    assert!(ja_html.contains("@top-left { content: string(doc-title);"));
    assert!(ja_html.contains("content: counter(page) \" / \" counter(pages);"));
    assert!(ja_html.contains("orphans: 3; widows: 3;"));
    assert!(ja_html.contains("a[href^=\"http\"]:not(.sorane-link-card)::after"));

    let en_md = "---\nlang: en\n---\n\n# Public Spec\n\nBody.\n";
    let en_html = render_standalone(
        en_md,
        &RenderOptions::default(),
        None,
        &StandaloneOptions {
            print_styles: false,
            ..StandaloneOptions::default()
        },
    )
    .unwrap();
    assert!(en_html.contains("<meta name=\"dcterms.language\" content=\"en\">"));
    assert!(en_html.contains("Skip to main content"));
    assert!(!en_html.contains("@media print"));
}

#[test]
fn gov_accessible_new_lint_rules() {
    let md = concat!(
        "---\nlang: en\n---\n\n",
        "# Service Manual\n\n",
        "## Untitled\n\n",
        "## TBD\n\n",
        "## ...\n\n",
        "## Approval Workflow\n\n",
        "![image](diagram.png)\n\n",
        "![chart.png](chart.png)\n\n",
        "![System context diagram showing intake and validation stages](arch.png)\n\n",
        "| Col1 | Col2 |\n",
        "| --- | --- |\n",
        "| A | B |\n\n",
        "Table: Named summary\n",
        "| Col1 | Col2 |\n",
        "| --- | --- |\n",
        "| C | D |\n",
    );

    let gov_opts = LintOptions {
        profile: Some(LintProfile::GovAccessible),
        ..Default::default()
    };
    let report = lint(md, &RenderOptions::default(), &gov_opts).unwrap();
    let alt_issues: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.rule == "redundant-image-alt")
        .collect();
    assert_eq!(alt_issues.len(), 2, "{alt_issues:#?}");
    assert!(
        alt_issues
            .iter()
            .all(|i| i.severity == LintSeverity::Warning)
    );

    let heading_issues: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.rule == "non-descriptive-heading")
        .collect();
    assert_eq!(heading_issues.len(), 3, "{heading_issues:#?}");

    // missing-table-caption is off by default even in GovAccessible.
    assert!(
        !report
            .issues
            .iter()
            .any(|i| i.rule == "missing-table-caption")
    );

    let mut rules = BTreeMap::new();
    rules.insert("missing-table-caption".to_owned(), RuleLevel::Warning);
    let caption_report = lint(
        md,
        &RenderOptions::default(),
        &LintOptions {
            profile: Some(LintProfile::GovAccessible),
            rules,
            ..Default::default()
        },
    )
    .unwrap();
    let cap_issues: Vec<_> = caption_report
        .issues
        .iter()
        .filter(|i| i.rule == "missing-table-caption")
        .collect();
    assert_eq!(cap_issues.len(), 1, "{cap_issues:#?}");
}

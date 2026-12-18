// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "specifications")]
use std::process::Command;

use sorane_mark::{
    ChangeKind, DiffSeverity, RenderOptions, SPEC_DIFF_SCHEMA_VERSION, diff_specs,
    diff_specs_to_markdown,
};

#[cfg(feature = "specifications")]
use sorane_mark::{
    AiMarkdownOptions, LawXmlFormat, diff_laws_to_amendment, export_ai_markdown,
    export_law_akoma_ntoso_xml, export_law_egov_xml, export_law_xml, extract_specs, render_fence,
};

#[cfg(feature = "specifications")]
#[test]
fn bilingual_renders_layouts_audits_extracts_and_exports_ai() {
    let src = concat!(
        "title: Treaty Sample\n",
        "languages:\n",
        "  - code: ja\n",
        "    label: 日本語\n",
        "  - code: en\n",
        "    label: English\n",
        "segments:\n",
        "  - id: seg-1\n",
        "    heading: Article 1\n",
        "    ja: 個人情報は適切に保護されなければならない。\n",
        "    en: Personal data MUST be appropriately protected.\n",
        "    status: verified\n",
        "  - id: seg-1\n",
        "    heading: Article 2\n",
        "    ja: 保存期間を明記すること。\n",
        "    status: diverged\n",
        "    note: pending translation\n",
        "  - id: seg-3\n",
        "    heading: Article 3\n",
        "    en: Right to appeal.\n",
        "    status: needs-review\n",
    );

    let html = render_fence(src, "bilingual source=full").unwrap().unwrap();
    assert!(html.contains("<figure class=\"spec-preview sorane-bilingual\">"));
    assert!(html.contains("<table class=\"sorane-bilingual-table\">"));
    assert!(html.contains("lang=\"ja\""));
    assert!(html.contains("lang=\"en\""));
    assert!(html.contains("id=\"ref-seg-1\""));
    assert!(html.contains("Duplicate segment ID"), "{html}");
    assert!(html.contains("Missing target translation"), "{html}");
    assert!(html.contains("Missing source translation"), "{html}");
    assert!(html.contains("Translation requires attention"), "{html}");
    assert!(html.contains("Translation needs review"), "{html}");
    assert!(html.contains("Original bilingual text"), "{html}");

    let alias_table = render_fence(src, "parallel-text layout=table")
        .unwrap()
        .unwrap();
    assert!(alias_table.contains("Treaty Sample"), "{alias_table}");

    let alias_tree = render_fence(src, "parallel-text layout=tree")
        .unwrap()
        .unwrap();
    assert!(alias_tree.contains("<details"), "{alias_tree}");

    let alias_source = render_fence(src, "parallel-text layout=source")
        .unwrap()
        .unwrap();
    assert!(alias_source.contains("seg-1"), "{alias_source}");
    assert!(!alias_source.contains("<table class=\"sorane-bilingual-table\">"));

    let md = format!("# Doc\n\n```bilingual\n{src}```\n");
    let extracted = extract_specs(&md, &RenderOptions::default()).unwrap();
    assert_eq!(extracted.specs.len(), 1);
    let ids: Vec<&str> = extracted.specs[0]
        .entities
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(ids, vec!["seg-1", "seg-3"]);

    let ai = export_ai_markdown(
        &md,
        &RenderOptions::default(),
        &AiMarkdownOptions::default(),
    )
    .unwrap();
    assert!(ai.markdown.contains("Bilingual: Treaty Sample"));
    assert!(ai.markdown.contains("[ja]"));
    assert!(ai.markdown.contains("[en]"));
}

#[test]
fn bilingual_core_scanner_parity() {
    let md = concat!(
        "```bilingual\n",
        "title: Core Bilingual\n",
        "segments:\n",
        "  - id: clause-1\n",
        "    heading: Clause 1\n",
        "    left: 日本語テキスト\n",
        "    right: English text\n",
        "  - id: clause-2\n",
        "    heading: Clause 2\n",
        "    left: 追加条項\n",
        "    right: Additional clause\n",
        "```\n",
    );
    let graph =
        sorane_mark::build_spec_graph(&[("core.md", md)], &RenderOptions::default()).unwrap();
    for key in ["ref:clause-1", "ref:clause-2"] {
        assert!(
            graph.nodes.iter().any(|n| n.key == key && n.defined),
            "missing defined graph node {key}: {:?}",
            graph.nodes
        );
    }
}

#[test]
fn semantic_spec_diff_classifies_changes_and_identical_docs() {
    let opts = RenderOptions::default();
    let base = concat!(
        "# Spec\n\n",
        ":::requirement{id=REQ-1 level=SHOULD}\n",
        "Audit logs SHOULD be encrypted.\n",
        ":::\n\n",
        ":::requirement{id=REQ-2 level=MUST}\n",
        "MFA MUST be enabled.\n",
        ":::\n",
    );

    let same = diff_specs(base, base, &opts).unwrap();
    assert_eq!(same.schema_version, SPEC_DIFF_SCHEMA_VERSION);
    assert_eq!(same.summary.total_changes, 0);
    assert!(!same.has_breaking_changes);
    assert!(diff_specs_to_markdown(&same).contains("No semantic specification changes detected."));

    let added_doc = format!(
        "{base}\n:::requirement{{id=REQ-3 level=MAY}}\nTheme export MAY be enabled.\n:::\n"
    );
    let added = diff_specs(base, &added_doc, &opts).unwrap();
    assert!(!added.has_breaking_changes);
    assert!(added.entity_changes.iter().any(|c| {
        c.id == "REQ-3" && c.change == ChangeKind::Added && c.severity == DiffSeverity::NonBreaking
    }));

    let breaking_doc = concat!(
        "# Spec\n\n",
        ":::requirement{id=REQ-1 level=MUST}\n",
        "Audit logs MUST be encrypted.\n",
        ":::\n",
    );
    let breaking = diff_specs(base, breaking_doc, &opts).unwrap();
    assert!(breaking.has_breaking_changes);
    assert!(breaking.entity_changes.iter().any(|c| {
        c.id == "REQ-2" && c.change == ChangeKind::Removed && c.severity == DiffSeverity::Breaking
    }));
    let md = diff_specs_to_markdown(&breaking);
    assert!(md.contains("## Semantic Specification Diff"));
    assert!(md.contains("breaking"));
    assert!(md.contains("REQ-2"));
}

#[cfg(feature = "specifications")]
#[test]
fn law_xml_round_trip_cross_conversion_and_amendment_diff() {
    let before_yaml = concat!(
        "title: Model Digital Act\n",
        "law_num: Act No. 1 of 2026\n",
        "chapters:\n",
        "  - title: Chapter 1 General Provisions\n",
        "    articles:\n",
        "      - num: \"1\"\n",
        "        caption: (Purpose)\n",
        "        title: Article 1\n",
        "        paragraphs:\n",
        "          - num: \"1\"\n",
        "            text: This Act establishes rules for A & B <standards>.\n",
        "            items:\n",
        "              - title: \"(1)\"\n",
        "                text: Transparency\n",
        "      - num: \"2\"\n",
        "        caption: (Legacy)\n",
        "        title: Article 2\n",
        "        paragraphs:\n",
        "          - num: \"1\"\n",
        "            text: Legacy clause.\n",
    );
    let after_yaml = concat!(
        "title: Model Digital Act\n",
        "law_num: Act No. 1 of 2026\n",
        "chapters:\n",
        "  - title: Chapter 1 General Provisions\n",
        "    articles:\n",
        "      - num: \"1\"\n",
        "        caption: (Purpose)\n",
        "        title: Article 1\n",
        "        paragraphs:\n",
        "          - num: \"1\"\n",
        "            text: This Act establishes machine-readable rules for A & B <standards>.\n",
        "            items:\n",
        "              - title: \"(1)\"\n",
        "                text: Transparency and accessibility\n",
        "      - num: \"3\"\n",
        "        caption: (Effective Date)\n",
        "        title: Article 3\n",
        "        paragraphs:\n",
        "          - num: \"1\"\n",
        "            text: Enters into force upon promulgation.\n",
    );

    // YAML -> e-Gov XML -> render_fence
    let egov = export_law_egov_xml(before_yaml).unwrap();
    assert!(egov.contains("<Law>"));
    assert!(egov.contains("A &amp; B &lt;standards&gt;"));
    let egov_html = render_fence(&egov, "egov-law preview").unwrap().unwrap();
    assert!(egov_html.contains("Model Digital Act"), "{egov_html}");
    assert!(egov_html.contains("Transparency"), "{egov_html}");

    // YAML -> Akoma Ntoso XML -> render_fence
    let akn = export_law_akoma_ntoso_xml(before_yaml).unwrap();
    assert!(akn.contains("<akomaNtoso"));
    assert!(akn.contains("FRBRWork"));
    let akn_html = render_fence(&akn, "akoma-ntoso preview").unwrap().unwrap();
    assert!(akn_html.contains("Model Digital Act"), "{akn_html}");
    assert!(akn_html.contains("Transparency"), "{akn_html}");

    // Cross-conversion e-Gov -> Akoma Ntoso -> e-Gov
    let akn_from_egov = export_law_xml(&egov, LawXmlFormat::AkomaNtoso).unwrap();
    let egov_from_akn = export_law_xml(&akn_from_egov, LawXmlFormat::EGov).unwrap();
    assert!(egov_from_akn.contains("Model Digital Act"));
    assert!(egov_from_akn.contains("Legacy clause."));

    // Identical -> empty string
    let empty_diff = diff_laws_to_amendment(before_yaml, before_yaml).unwrap();
    assert!(empty_diff.is_empty(), "{empty_diff}");

    // Modified + removed + added -> valid amendment YAML
    let amend_yaml = diff_laws_to_amendment(before_yaml, after_yaml).unwrap();
    assert!(amend_yaml.contains("modified"), "{amend_yaml}");
    assert!(amend_yaml.contains("removed"), "{amend_yaml}");
    assert!(amend_yaml.contains("added"), "{amend_yaml}");
    let amend_html = render_fence(&amend_yaml, "amendment").unwrap().unwrap();
    assert!(amend_html.contains("Article 1"), "{amend_html}");
    assert!(amend_html.contains("Article 2"), "{amend_html}");
    assert!(amend_html.contains("Article 3"), "{amend_html}");
}

#[cfg(feature = "specifications")]
#[test]
fn cli_supports_diff_fail_on_breaking_export_law_xml_and_law_amendment() {
    let dir = std::env::temp_dir().join(format!("sorane_v06_pr_e_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    let before_md = dir.join("before.md");
    let non_break_md = dir.join("non_break.md");
    let break_md = dir.join("break.md");
    let law_a = dir.join("law_a.md");
    let law_b = dir.join("law_b.yaml");

    std::fs::write(
        &before_md,
        ":::requirement{id=REQ-10 level=MUST}\nEncrypt traffic.\n:::\n",
    )
    .unwrap();
    std::fs::write(
        &non_break_md,
        ":::requirement{id=REQ-10 level=MUST}\nEncrypt traffic.\n:::\n\n:::requirement{id=REQ-11 level=MAY}\nLog debug hints.\n:::\n",
    )
    .unwrap();
    std::fs::write(&break_md, "# Removed all requirements\n").unwrap();

    let law_yaml_a =
        "title: Sample Law\narticles:\n  - num: \"1\"\n    title: Article 1\n    text: Old text.\n";
    let law_yaml_b =
        "title: Sample Law\narticles:\n  - num: \"1\"\n    title: Article 1\n    text: New text.\n";
    std::fs::write(&law_a, format!("```egov-law\n{law_yaml_a}```\n")).unwrap();
    std::fs::write(&law_b, law_yaml_b).unwrap();

    let bin = env!("CARGO_BIN_EXE_sorane-render");

    // Non-breaking diff exits 0 with --fail-on-breaking
    let ok_out = Command::new(bin)
        .args([
            "--no-config",
            "--diff",
            "--fail-on-breaking",
            before_md.to_str().unwrap(),
            non_break_md.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        ok_out.status.success(),
        "{}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    let ok_json = String::from_utf8(ok_out.stdout).unwrap();
    assert!(ok_json.contains("\"has_breaking_changes\":false"));

    // Breaking diff exits non-zero with --fail-on-breaking and renders markdown
    let br_out = Command::new(bin)
        .args([
            "--no-config",
            "--diff-markdown",
            "--fail-on-breaking",
            before_md.to_str().unwrap(),
            break_md.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!br_out.status.success());
    let br_md = String::from_utf8(br_out.stdout).unwrap();
    assert!(br_md.contains("## Semantic Specification Diff"));
    assert!(br_md.contains("REQ-10"));

    // --export-law-xml extracts fence from Markdown
    let xml_out = Command::new(bin)
        .args([
            "--no-config",
            "--export-law-xml",
            "egov",
            law_a.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        xml_out.status.success(),
        "{}",
        String::from_utf8_lossy(&xml_out.stderr)
    );
    assert!(String::from_utf8(xml_out.stdout).unwrap().contains("<Law>"));

    let akn_out = Command::new(bin)
        .args([
            "--no-config",
            "--export-law-xml",
            "akoma-ntoso",
            law_b.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        akn_out.status.success(),
        "{}",
        String::from_utf8_lossy(&akn_out.stderr)
    );
    assert!(
        String::from_utf8(akn_out.stdout)
            .unwrap()
            .contains("<akomaNtoso")
    );

    // --law-amendment handles mixed Markdown + raw YAML
    let amend_out = Command::new(bin)
        .args([
            "--no-config",
            "--law-amendment",
            law_a.to_str().unwrap(),
            law_b.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        amend_out.status.success(),
        "{}",
        String::from_utf8_lossy(&amend_out.stderr)
    );
    let amend_stdout = String::from_utf8(amend_out.stdout).unwrap();
    assert!(amend_stdout.contains("Old text."), "{amend_stdout}");
    assert!(amend_stdout.contains("New text."), "{amend_stdout}");

    let _ = std::fs::remove_dir_all(&dir);
}

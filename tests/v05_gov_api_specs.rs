// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "specifications")]

use std::{fmt::Write as _, fs, path::PathBuf};

use sorane_mark::{
    AiMarkdownOptions, ChunkOptions, LintOptions, RenderOptions, Renderer, Theme, chunk,
    export_ai_markdown, lint, render, render_fence, render_fence_svg, render_fence_svg_with_theme,
    render_fence_with_theme,
};

fn spec_fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/specs")
        .join(name);
    fs::read_to_string(path).unwrap()
}

#[test]
fn akoma_ntoso_supports_frbr_metadata_provisions_uk_sections_filters_and_audits() {
    let act_xml = spec_fixture("akoma-ntoso-act.xml");
    assert!(render_fence(&act_xml, "akoma-ntoso").is_none());
    assert!(render_fence(&act_xml, "akn").is_none());

    let html = render_fence(&act_xml, "akoma-ntoso preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("Digital Services Interoperability Act 2026"));
    assert!(html.contains("2026 Chapter 14"));
    assert!(html.contains("FRBR Work URI"));
    assert!(html.contains("/akn/gb/act/2026/14"));
    assert!(html.contains("data-eid=\"art_1\""));
    assert!(html.contains("data-eid=\"art_2\""));
    assert!(html.contains("PART 1 Core Interoperability Obligations"));
    assert!(html.contains("clear schema documentation"));
    assert!(!html.contains("Audit Findings"));

    // Alias + article= filter (by numeric ID and by eId)
    let by_num = render_fence(&act_xml, "akn preview article=2")
        .unwrap()
        .unwrap();
    assert!(by_num.contains("Definitions"));
    assert!(!by_num.contains("Scope and objectives"));

    let by_eid = render_fence(&act_xml, "akn preview article=art_1")
        .unwrap()
        .unwrap();
    assert!(by_eid.contains("Scope and objectives"));
    assert!(!by_eid.contains("Definitions"));

    // Alternate layouts + source disclosure
    let table_html = render_fence(&act_xml, "akoma-ntoso preview layout=table source=full")
        .unwrap()
        .unwrap();
    assert!(table_html.contains("Scope and objectives"));
    assert!(table_html.contains("Original Akoma Ntoso XML"));

    let tree_html = render_fence(&act_xml, "akoma-ntoso preview layout=tree")
        .unwrap()
        .unwrap();
    assert!(tree_html.contains("FRBR Work URI"));
    assert!(tree_html.contains("(1)"));

    let src_only = render_fence(&act_xml, "akoma-ntoso preview layout=source")
        .unwrap()
        .unwrap();
    assert!(src_only.contains("language-xml"));

    // UK-style <section> provisions (where <section> holds <subsection>, not <article>)
    let uk_xml = r#"<akomaNtoso><act name="ukpga"><meta><identification><FRBRWork><FRBRuri value="/akn/uk/act/2026/2"/></FRBRWork></identification></meta><body><part eId="part_1"><num>PART 1</num><heading>Data Duties</heading><section eId="sec_1"><num>1</num><heading>Short title</heading><subsection eId="sec_1__subsec_1"><num>(1)</num><content><p>This Act may be cited as the Data Duties Act 2026.</p></content></subsection></section></part></body></act></akomaNtoso>"#;
    let uk_html = render_fence(uk_xml, "akn preview").unwrap().unwrap();
    assert!(uk_html.contains("Short title"));
    assert!(uk_html.contains("Data Duties Act 2026"));

    // Audits: duplicate eId, missing FRBR identification, unsafe href + XSS escaping
    let bad_akn = r#"<akomaNtoso><act><body><article eId="art_1"><num>Art 1</num><heading>&lt;script&gt;alert(1)&lt;/script&gt;</heading><paragraph eId="art_1"><content><p>See <ref href="javascript:evil()">link</ref></p></content></paragraph></article></body></act></akomaNtoso>"#;
    let bad_html = render_fence(bad_akn, "akoma-ntoso preview")
        .unwrap()
        .unwrap();
    assert!(!bad_html.contains("<script>"));
    assert!(bad_html.contains("Duplicate eId"));
    assert!(bad_html.contains("Missing FRBR identification"));
    assert!(bad_html.contains("Unsafe URI reference"));

    // DTD rejection & non-AKN XML error
    let with_dtd = "<!DOCTYPE akomaNtoso SYSTEM \"evil.dtd\"><akomaNtoso><act/></akomaNtoso>";
    assert!(
        render_fence(with_dtd, "akoma-ntoso preview")
            .unwrap()
            .is_err()
    );
    assert!(
        render_fence("<html/>", "akoma-ntoso preview")
            .unwrap()
            .is_err()
    );
}

#[test]
fn csvw_supports_tablegroup_single_table_filters_types_and_audits() {
    let csvw_json = spec_fixture("csvw-tablegroup.json");
    assert!(render_fence(&csvw_json, "csvw").is_none());

    let html = render_fence(&csvw_json, "csvw preview").unwrap().unwrap();
    assert!(html.contains("Municipal Budget Open Dataset"));
    assert!(html.contains("TableGroup"));
    assert!(html.contains("regions.csv"));
    assert!(html.contains("expenditure.csv"));
    assert!(html.contains("integer (minimum: 0)"));
    assert!(html.contains("region_code"));
    assert!(html.contains("Foreign key"));
    assert!(!html.contains("Audit Findings"));

    // Table substring filter
    let filtered = render_fence(&csvw_json, "csvw preview table=expenditure")
        .unwrap()
        .unwrap();
    assert!(filtered.contains("expenditure.csv"));
    assert!(filtered.contains("amount_jpy"));
    assert!(!filtered.contains("region_name"));

    // Tree layout + source disclosure
    let tree = render_fence(&csvw_json, "csvw preview layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(tree.contains("Original CSVW metadata"));
    assert!(tree.contains("Dialect &amp; Provenance"));

    let src = render_fence(&csvw_json, "csvw preview layout=source")
        .unwrap()
        .unwrap();
    assert!(src.contains("language-json"));

    // Single Table YAML metadata + audits (missing @context, duplicate col, unknown key col, unresolved fk, unsafe URI)
    let bad_yaml = r#"
url: javascript:alert(1)
tableSchema:
  columns:
    - name: id
      datatype: string
    - name: id
      datatype: string
    - datatype: string
  primaryKey: missing_pk
  foreignKeys:
    - columnReference: bad_fk_col
      reference:
        resource: unknown.csv
        columnReference: id
"#;
    let bad_html = render_fence(bad_yaml, "csvw preview").unwrap().unwrap();
    assert!(bad_html.contains("Missing CSVW @context"));
    assert!(bad_html.contains("Duplicate column name"));
    assert!(bad_html.contains("Unnamed column"));
    assert!(bad_html.contains("Unknown key column"));
    assert!(bad_html.contains("Unsafe URI"));

    // Oversized columns budget DoS bound (> 1024)
    let mut huge =
        String::from("{\"@context\":\"http://www.w3.org/ns/csvw\",\"tableSchema\":{\"columns\":[");
    for i in 0..1025 {
        if i > 0 {
            huge.push(',');
        }
        let _ = write!(huge, "{{\"name\":\"c{i}\",\"datatype\":\"string\"}}");
    }
    huge.push_str("]}}");
    let err = render_fence(&huge, "csvw preview").unwrap().unwrap_err();
    assert!(err.message.contains("1024"));

    // Reject unrelated JSON
    assert!(
        render_fence("{\"hello\":\"world\"}", "csvw preview")
            .unwrap()
            .is_err()
    );
}

#[test]
fn json_ld_supports_context_graph_reverse_filters_and_audits() {
    let jsonld_doc = spec_fixture("json-ld-dcat.json");
    assert!(render_fence(&jsonld_doc, "json-ld").is_none());
    assert!(render_fence(&jsonld_doc, "jsonld").is_none());

    let html = render_fence(&jsonld_doc, "json-ld preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("National Core Data Catalog"));
    assert!(html.contains("dcat:Catalog"));
    assert!(html.contains("dcat:Dataset"));
    assert!(html.contains("Digital Standards Agency"));
    assert!(html.contains("Public Transit Feed Archive"));
    assert!(!html.contains("Audit Findings"));

    // Alias + type= / id= filters + tree layout
    let by_type = render_fence(&jsonld_doc, "jsonld preview type=Dataset layout=tree")
        .unwrap()
        .unwrap();
    assert!(by_type.contains("Public Transit Feed Archive"));
    assert!(!by_type.contains("Digital Standards Agency"));

    let with_source = render_fence(&jsonld_doc, "jsonld preview source=full")
        .unwrap()
        .unwrap();
    assert!(with_source.contains("Original JSON-LD"));

    let by_id = render_fence(&jsonld_doc, "jsonld preview id=digital-agency")
        .unwrap()
        .unwrap();
    assert!(by_id.contains("Digital Standards Agency"));
    assert!(!by_id.contains("Public Transit Feed Archive"));

    // Top-level array + @reverse + audits (missing @context, undefined prefix, unsafe URI, untyped node)
    let bad_jsonld = r#"[
      {
        "@id": "javascript:alert(1)",
        "unknownns:field": "<img onerror=alert(1)>",
        "@reverse": {
          "dcterms:isPartOf": { "@id": "https://example.org/collection" }
        }
      }
    ]"#;
    let bad_html = render_fence(bad_jsonld, "json-ld preview")
        .unwrap()
        .unwrap();
    assert!(!bad_html.contains("<img "));
    assert!(bad_html.contains("&lt;img"));
    assert!(bad_html.contains("Missing @context"));
    assert!(bad_html.contains("Undefined prefix"));
    assert!(bad_html.contains("Unsafe URI"));
    assert!(bad_html.contains("Untyped node"));

    // Reject unrelated JSON
    assert!(
        render_fence("{\"not\":\"jsonld\"}", "json-ld preview")
            .unwrap()
            .is_err()
    );
}

#[test]
fn arazzo_supports_layouts_svg_theming_dual_picture_lint_and_audits() {
    let arazzo_yaml = spec_fixture("arazzo-checkout.yaml");
    assert!(render_fence(&arazzo_yaml, "arazzo").is_none());

    // Default table layout
    let table_html = render_fence(&arazzo_yaml, "arazzo preview")
        .unwrap()
        .unwrap();
    assert!(table_html.contains("Petstore Order Checkout Workflows"));
    assert!(table_html.contains("createSession"));
    assert!(table_html.contains("checkoutOrder"));
    assert!(table_html.contains("retry (limit=3 after=2s)"));
    assert!(!table_html.contains("Audit Findings"));

    // Workflow filter + tree layout + source
    let tree_html = render_fence(
        &arazzo_yaml,
        "arazzo preview workflow=checkoutOrder layout=tree",
    )
    .unwrap()
    .unwrap();
    assert!(tree_html.contains("authorizePayment"));
    assert!(!tree_html.contains("authUser"));

    let with_source = render_fence(&arazzo_yaml, "arazzo preview source=full")
        .unwrap()
        .unwrap();
    assert!(with_source.contains("Original Arazzo workflow"));

    // SVG / Diagram layout via render_fence and render_fence_svg(_with_theme)
    let diag_html = render_fence(
        &arazzo_yaml,
        "arazzo preview layout=diagram caption=\"Order Flow\"",
    )
    .unwrap()
    .unwrap();
    assert!(diag_html.contains("data:image/svg+xml;base64,"));
    assert!(diag_html.contains("Order Flow"));

    let diag_alias = render_fence(&arazzo_yaml, "arazzo preview layout=svg")
        .unwrap()
        .unwrap();
    assert!(diag_alias.contains("data:image/svg+xml;base64,"));

    assert!(render_fence_svg(&arazzo_yaml, "arazzo preview").is_none());
    let svg_plain = render_fence_svg(&arazzo_yaml, "arazzo preview layout=diagram")
        .unwrap()
        .unwrap();
    assert!(svg_plain.svg.starts_with("<svg "));
    assert!(svg_plain.svg.contains("createSession"));
    assert!(svg_plain.svg.contains("confirmOrder"));

    let custom_theme = Theme::from_yaml(
        "colors:\n  primary: '#135b90'\n  surface: '#ffffff'\n  surface_subtle: '#f1f5f9'\n  text: '#0f172a'\n",
    )
    .unwrap();
    let themed_svg =
        render_fence_svg_with_theme(&arazzo_yaml, "arazzo preview layout=diagram", &custom_theme)
            .unwrap()
            .unwrap();
    assert!(themed_svg.svg.contains("#135b90"));
    assert!(themed_svg.svg.contains("#0f172a"));

    let themed_html = render_fence_with_theme(
        &arazzo_yaml,
        "arazzo preview layout=diagram source=full",
        &custom_theme,
    )
    .unwrap()
    .unwrap();
    assert!(themed_html.contains("data:image/svg+xml;base64,"));
    assert!(themed_html.contains("Original Arazzo workflow"));

    // Dual-theme document rendering switches only diagram layout to <picture>
    let light = Theme::from_yaml(
        "colors:\n  surface: '#ffffff'\n  text: '#0f172a'\n  primary: '#135b90'\n",
    )
    .unwrap();
    let dark = Theme::from_yaml(
        "colors:\n  surface: '#0f172a'\n  text: '#f8fafc'\n  primary: '#38bdf8'\n",
    )
    .unwrap();
    let doc_md = format!(
        "# Checkout\n\n```arazzo preview layout=diagram alt=\"Workflow diagram\"\n{arazzo_yaml}```\n\n```arazzo preview\n{arazzo_yaml}```\n"
    );
    let rendered = Renderer::new()
        .theme_pair(&light, &dark)
        .render(&doc_md)
        .unwrap();
    assert!(rendered.document.html.contains("<picture"));

    // Lint checks: missing-diagram-alt triggers for layout=diagram without alt=, not for table preview
    let lint_diag_md = format!("```arazzo preview layout=diagram\n{arazzo_yaml}```\n");
    let report_diag = lint(
        &lint_diag_md,
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        report_diag
            .issues
            .iter()
            .any(|i| i.rule == "missing-diagram-alt"),
        "expected missing-diagram-alt for arazzo diagram without alt"
    );
    let lint_tbl_md = format!("```arazzo preview\n{arazzo_yaml}```\n");
    let report_tbl = lint(
        &lint_tbl_md,
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        !report_tbl
            .issues
            .iter()
            .any(|i| i.rule == "missing-diagram-alt")
    );

    // Audits: missing sourceDescriptions, duplicate workflowId/stepId, invalid target, broken goto, unknown dependsOn, unknown sourceDescription ref, unsafe URL
    let bad_arazzo = r#"
arazzo: "1.0.1"
info:
  title: "<script>bad</script>"
sourceDescriptions:
  - name: api
    url: javascript:alert(1)
  - name: api
    url: https://example.org/spec.yaml
workflows:
  - workflowId: wf1
    dependsOn:
      - missingWf
    steps:
      - stepId: s1
        operationId: $sourceDescriptions.missingSrc.getItem
        operationPath: /items
        onSuccess:
          - type: goto
            stepId: nonexistent
      - stepId: s1
        onFailure:
          - type: goto
            workflowId: unknownWf
  - workflowId: wf1
    steps:
      - stepId: s2
        operationId: api.ping
"#;
    let bad_html = render_fence(bad_arazzo, "arazzo preview").unwrap().unwrap();
    assert!(!bad_html.contains("<script>"));
    assert!(bad_html.contains("Duplicate sourceDescription name"));
    assert!(bad_html.contains("Unsafe sourceDescription URL"));
    assert!(bad_html.contains("Duplicate workflowId"));
    assert!(bad_html.contains("Unknown dependsOn workflow"));
    assert!(bad_html.contains("Duplicate stepId"));
    assert!(bad_html.contains("Invalid step target"));
    assert!(bad_html.contains("Broken goto target"));

    // Invalid non-Arazzo rejected cleanly
    assert!(
        render_fence("{\"openapi\":\"3.1.0\",\"paths\":{}}", "arazzo preview")
            .unwrap()
            .is_err()
    );
}

#[test]
fn plain_fences_remain_code_while_ai_export_and_chunk_expand_pr_c_previews() {
    let akn = spec_fixture("akoma-ntoso-act.xml");
    let csvw = spec_fixture("csvw-tablegroup.json");
    let jsonld = spec_fixture("json-ld-dcat.json");
    let arazzo = spec_fixture("arazzo-checkout.yaml");

    let md = format!(
        "# Interoperability Specs\n\n\
         ```akoma-ntoso preview\n{akn}\n```\n\n\
         ```csvw preview\n{csvw}\n```\n\n\
         ```json-ld preview\n{jsonld}\n```\n\n\
         ```arazzo preview\n{arazzo}\n```\n\n\
         ```json-ld\n{{\"@id\":\"urn:bare-example\"}}\n```\n"
    );

    let ai = export_ai_markdown(
        &md,
        &RenderOptions::default(),
        &AiMarkdownOptions::default(),
    )
    .unwrap();
    assert!(ai.markdown.contains("[Akoma Ntoso]"));
    assert!(
        ai.markdown
            .contains("Digital Services Interoperability Act 2026")
    );
    assert!(ai.markdown.contains("[CSVW TableGroup]"));
    assert!(ai.markdown.contains("[JSON-LD]"));
    assert!(ai.markdown.contains("[Arazzo 1.0.1]"));
    assert!(ai.markdown.contains("urn:bare-example"));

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
    assert!(joined.contains("[Akoma Ntoso]"));
    assert!(joined.contains("[CSVW TableGroup]"));
    assert!(joined.contains("[JSON-LD]"));
    assert!(joined.contains("[Arazzo 1.0.1]"));

    let doc = render(&md, &RenderOptions::default()).unwrap();
    assert!(doc.html.contains("data-eid=\"art_1\""));
    assert!(doc.html.contains("regions.csv"));
    assert!(doc.html.contains("dcat:Catalog"));
    assert!(doc.html.contains("createSession"));
}

#[cfg(feature = "lsp")]
#[test]
fn lsp_specs_register_akn_csvw_jsonld_and_arazzo_metadata() {
    use sorane_mark::lookup_fence_spec;

    let akn = lookup_fence_spec("akn").expect("akn alias");
    assert_eq!(akn.canonical, "akoma-ntoso");
    assert!(akn.requires_preview);

    let csvw = lookup_fence_spec("csvw").expect("csvw spec");
    assert_eq!(csvw.canonical, "csvw");
    assert!(csvw.requires_preview);
    assert!(csvw.attributes.iter().any(|(k, _)| *k == "table="));

    let jsonld = lookup_fence_spec("jsonld").expect("jsonld alias");
    assert_eq!(jsonld.canonical, "json-ld");
    assert!(jsonld.requires_preview);
    assert!(jsonld.attributes.iter().any(|(k, _)| *k == "type="));

    let arazzo = lookup_fence_spec("arazzo").expect("arazzo spec");
    assert_eq!(arazzo.canonical, "arazzo");
    assert!(arazzo.requires_preview);
    assert!(
        arazzo
            .attributes
            .iter()
            .any(|(k, _)| *k == "layout=diagram")
    );
}

#[test]
fn egov_law_regression_stays_clean_without_spurious_metadata_or_findings() {
    let egov_xml = r#"<Law><LawBody><LawTitle>テスト法</LawTitle><MainProvision><Article Num="1"><ArticleCaption>（目的）</ArticleCaption><ArticleTitle>第一条</ArticleTitle><Paragraph Num="1"><ParagraphNum/><ParagraphSentence><Sentence>この法律は、テストを目的とする。</Sentence></ParagraphSentence></Paragraph></Article></MainProvision></LawBody></Law>"#;
    let html = render_fence(egov_xml, "egov-law preview").unwrap().unwrap();
    assert!(html.contains("テスト法"));
    assert!(!html.contains("law-meta"));
    assert!(!html.contains("data-eid"));
    assert!(!html.contains("Audit Findings"));
}

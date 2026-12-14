// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "standard-fences")]

mod support;

use sorane_mark::{DiagnosticKind, RenderOptions, render, render_fence};

const SOURCE: &str = include_str!("fixtures/compatibility/semantic-publication.md");

#[test]
fn publishes_the_five_previews_in_a_shared_document() {
    let document = render(SOURCE, &RenderOptions::default()).unwrap();
    assert!(
        document.diagnostics.is_empty(),
        "{:?}",
        document.diagnostics
    );
    let html = document.html;
    for expected in [
        r#"<figure class="diagram diagram--abnf">"#,
        r#"alt="受付メッセージの構文図""#,
        r#"<summary>ABNF source</summary>"#,
        "unused =",
        "受付イベント · Operations",
        "<td>sendNotice</td><td>send</td><td>desks/{deskId}/notices</td>",
        "<td>DeskNotice</td><td>Payload</td><td>body</td><td>string</td><td>yes</td>",
        "開庁の案内",
        "窓口データ辞書",
        "<td>name</td><td>名称</td><td>any</td>",
        r#"<td>desk_id</td><td>窓口 ID</td><td>integer</td><td></td><td>yes</td>"#,
        "<td>Foreign key</td><td>area</td><td>areas</td><td>area_code</td>",
        "<summary>DeskLib</summary><dl class=\"cyclonedx-fields\">",
        "<dt>Version</dt><dd>1.1</dd>",
        "MIT OR Apache-2.0",
        "<summary>SHA-256</summary>",
        "<dt>Asset type</dt><dd>algorithm</dd>",
        "<summary>窓口アプリ 2 (app)</summary>",
        "<dt>Relation</dt><dd>dependsOn</dd></div><div><dt>Target</dt><dd>DeskLib 1.1 (lib)</dd>",
        "<dt>Relation</dt><dd>provides</dd></div><div><dt>Target</dt><dd>SHA-256 (hash)</dd>",
        "<td>公開窓口 (https://example.org/DeskShape)</td>",
        "&lt;https://example.org/name&gt;</td><td>1</td><td>1</td>",
        "(&lt;https://example.org/contact&gt; / (&lt;https://example.org/email&gt; | &lt;https://example.org/phone&gt;))",
        "sh:in [&quot;市役所&quot;, &quot;出張所&quot;]",
        "公開する名称 &lt;script&gt;例&lt;/script&gt;",
    ] {
        assert!(html.contains(expected), "missing {expected}");
    }
    assert!(!html.contains("<td>receiveNotice</td>"));
    assert!(!html.contains("<script>"));
    let svg = support::decode_svg(&html);
    let svg = roxmltree::Document::parse(&svg).unwrap();
    assert!(
        svg.root_element()
            .children()
            .rfind(|node| node.has_tag_name("style"))
            .and_then(|node| node.text())
            .unwrap()
            .contains("background: transparent")
    );
    let labels: Vec<_> = svg
        .descendants()
        .filter(|node| node.has_tag_name("text"))
        .filter_map(|node| node.text().map(str::trim))
        .collect();
    for expected in [
        "Desk-Message",
        "%s\"Desk\"",
        "%i\"archive\"",
        "2–4 total",
        "at least 1",
        "%x2F",
        "DIGIT",
    ] {
        assert!(
            labels.contains(&expected),
            "missing {expected} from {labels:?}"
        );
    }
    assert!(!labels.contains(&"unused"));
    assert_eq!(
        render(SOURCE, &RenderOptions::default()).unwrap().html,
        html
    );
}

#[test]
fn supports_legacy_asyncapi_tables_and_explicit_selectors() {
    let legacy = render_fence("title: Old API\naction: receive", "asyncapi")
        .unwrap()
        .unwrap();
    assert!(legacy.contains("<caption>Old API</caption>"));
    let source = r#"{"asyncapi":"3.0.0","channels":{"news":{"address":"public/news","messages":{"announcement":{"$ref":"https://example.org/message.json"}}}}}"#;
    let preview = render_fence(source, "asyncapi preview channel=public/news")
        .unwrap()
        .unwrap();
    assert!(preview.contains("<td>news</td><td>public/news</td>"));
    assert!(preview.contains("<td>https://example.org/message.json</td>"));
    assert!(
        render_fence(source, "asyncapi preview channel=missing")
            .unwrap()
            .is_err()
    );
}

#[test]
fn renders_only_crypto_in_cyclonedx_crypto_view() {
    let source = SOURCE
        .split_once("```cyclonedx preview\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0
        .replace("1.6", "1.7");
    let preview = render_fence(&source, "cyclonedx preview view=crypto")
        .unwrap()
        .unwrap();
    assert!(preview.contains("Cryptographic assets"));
    assert!(preview.contains("SHA-256"));
    assert!(!preview.contains("DeskLib"));
    assert!(!preview.contains("dependsOn"));
}

#[test]
fn table_schema_preserves_legacy_columns_and_current_self_references() {
    let source = r#"{"fields":[{"name":"id"},{"name":"parent","type":"date","format":"fmt:%Y-%m-%d"},{"name":"id"}],
        "foreignKeys":[{"fields":["parent"],"reference":{"fields":["id"]}}]}"#;
    let preview = render_fence(source, "table-schema preview")
        .unwrap()
        .unwrap();
    assert_eq!(
        preview.matches("<td>id</td><td></td><td>any</td>").count(),
        2
    );
    assert!(preview.contains("<td>date</td><td>%Y-%m-%d</td>"));
    assert!(preview.contains("<td>[&quot;&quot;]</td>"));
    assert!(preview.contains("<td>parent</td><td>(this resource)</td><td>id</td>"));
}

#[test]
fn malformed_previews_preserve_source_with_a_diagnostic() {
    for (info, source) in [
        ("abnf preview", "token = 4*2DIGIT"),
        ("abnf preview", "token = %x70-20"),
        ("abnf preview", "token = one\nToken = two"),
        ("abnf preview", "token = %s\"unfinished"),
        ("asyncapi preview", "asyncapi: '2.6.0'\nchannels: {}"),
        ("table-schema preview", r#"{"fields":[{"name":""}]}"#),
        (
            "cyclonedx preview",
            r#"{"bomFormat":"CycloneDX","specVersion":"1.5"}"#,
        ),
        (
            "turtle preview view=shacl",
            "@prefix sh: <http://www.w3.org/ns/shacl#> . <urn:shape> sh:property [] .",
        ),
        (
            "turtle preview view=shacl",
            "@prefix sh: <http://www.w3.org/ns/shacl#> . <urn:shape> sh:path _:cycle . _:cycle sh:inversePath _:cycle .",
        ),
    ] {
        let document = render(
            &format!("```{info}\n{source}\n```\n"),
            &RenderOptions::default(),
        )
        .unwrap();
        assert_eq!(document.diagnostics.len(), 1, "{info}: {source}");
        assert_eq!(document.diagnostics[0].kind, DiagnosticKind::InvalidFence);
        assert_eq!(document.fences[0].source, format!("{source}\n"));
        assert!(document.html.contains("<pre><code"));
    }
}

#[test]
fn grammar_bounds_nested_input_and_keeps_bare_fences_as_code() {
    let source = format!("value = {}DIGIT{}", "[".repeat(70), "]".repeat(70));
    let error = render_fence(&source, "abnf preview").unwrap().unwrap_err();
    assert!(error.message.contains("32 levels"));
    assert!(render_fence("rule = DIGIT", "abnf").is_none());
}

#[test]
fn asyncapi_enforces_message_and_row_limits_incrementally() {
    let mut channels = String::from("channels:\n");
    for i in 0..129 {
        channels.push_str(&format!(
            "  c{i}:\n    messages:\n      m{i}:\n        payload: {{type: object}}\n"
        ));
    }
    let too_many_msgs = format!("asyncapi: 3.0.0\ninfo: {{title: T, version: 1}}\n{channels}");
    let error = render_fence(&too_many_msgs, "asyncapi preview")
        .unwrap()
        .unwrap_err();
    assert!(error.message.contains("128 messages"));

    let mut props =
        String::from("        payload:\n          type: object\n          properties:\n");
    for i in 0..515 {
        props.push_str(&format!("            f{i}: {{type: string}}\n"));
    }
    let too_many_fields = format!(
        "asyncapi: 3.0.0\ninfo: {{title: T, version: 1}}\nchannels:\n  c0:\n    messages:\n      m0:\n{props}"
    );
    let error = render_fence(&too_many_fields, "asyncapi preview")
        .unwrap()
        .unwrap_err();
    assert!(error.message.contains("512"));
}

#[test]
fn asyncapi_table_schema_and_shacl_support_disclosure_layouts_and_nested_fields() {
    let asyncapi = concat!(
        "asyncapi: 3.1.0\n",
        "info:\n",
        "  title: Intake Events\n",
        "  version: 1.2.0\n",
        "channels:\n",
        "  notices:\n",
        "    address: intake/notices\n",
        "    messages:\n",
        "      notice:\n",
        "        contentType: application/json\n",
        "        payload:\n",
        "          type: object\n",
        "          required: [id, items]\n",
        "          properties:\n",
        "            id:\n",
        "              type: string\n",
        "              format: uuid\n",
        "            items:\n",
        "              type: array\n",
        "              items:\n",
        "                type: object\n",
        "                required: [code]\n",
        "                properties:\n",
        "                  code:\n",
        "                    type: string\n",
        "                    pattern: '^[A-Z]+$'\n",
    );
    let async_tree = render_fence(asyncapi, "asyncapi preview layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        async_tree.contains("<figure class=\"spec-preview\">"),
        "{async_tree}"
    );
    assert!(
        async_tree.contains("Messages <span class=\"spec-count\">(1)</span>"),
        "{async_tree}"
    );
    assert!(async_tree.contains("Payload: items[].code"), "{async_tree}");
    assert!(async_tree.contains("pattern: ^[A-Z]+$"), "{async_tree}");
    assert!(
        async_tree.contains("<code class=\"language-yaml\">"),
        "{async_tree}"
    );

    let async_table_source = render_fence(asyncapi, "asyncapi preview source=full")
        .unwrap()
        .unwrap();
    assert!(
        async_table_source.contains("<td>items[].code</td>"),
        "{async_table_source}"
    );
    assert!(
        async_table_source.contains("<details class=\"spec-source\">"),
        "{async_table_source}"
    );

    let table_schema = r#"{
  "title": "Applications",
  "missingValues": [""],
  "fields": [
    {
      "name": "app_id",
      "type": "string",
      "constraints": { "required": true, "minLength": 4 }
    }
  ],
  "primaryKey": "app_id"
}"#;
    let ts_tree = render_fence(table_schema, "table-schema preview layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        ts_tree.contains("<figure class=\"spec-preview\">"),
        "{ts_tree}"
    );
    assert!(
        ts_tree.contains("Fields <span class=\"spec-count\">(1)</span>"),
        "{ts_tree}"
    );
    assert!(
        ts_tree.contains("Keys <span class=\"spec-count\">(1)</span>"),
        "{ts_tree}"
    );
    assert!(
        ts_tree.contains("<code class=\"language-json\">"),
        "{ts_tree}"
    );

    let ts_source = render_fence(table_schema, "table-schema preview layout=source")
        .unwrap()
        .unwrap();
    assert!(
        ts_source.contains("<code class=\"language-json\">"),
        "{ts_source}"
    );
    assert!(!ts_source.contains("<table"), "{ts_source}");

    let shacl = concat!(
        "@prefix sh: <http://www.w3.org/ns/shacl#> .\n",
        "@prefix ex: <https://example.org/> .\n",
        "@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .\n",
        "ex:DeskShape a sh:NodeShape ;\n",
        "  rdfs:label \"Desk shape\"@en ;\n",
        "  sh:targetClass ex:Desk ;\n",
        "  sh:property ex:NameProp .\n",
        "ex:NameProp a sh:PropertyShape ;\n",
        "  rdfs:label \"Desk name\"@en ;\n",
        "  sh:path ex:name ;\n",
        "  sh:minCount 1 .\n",
    );
    let shacl_tree = render_fence(
        shacl,
        "turtle preview view=shacl lang=en layout=tree source=full",
    )
    .unwrap()
    .unwrap();
    assert!(
        shacl_tree.contains("<div class=\"rdf-preview\"><figure class=\"spec-preview\">"),
        "{shacl_tree}"
    );
    assert!(
        shacl_tree.contains("Node shapes <span class=\"spec-count\">(1)</span>"),
        "{shacl_tree}"
    );
    assert!(
        shacl_tree.contains("Property shapes <span class=\"spec-count\">(1)</span>"),
        "{shacl_tree}"
    );
    assert!(
        shacl_tree.contains("<code class=\"language-turtle\">"),
        "{shacl_tree}"
    );

    let shacl_source = render_fence(shacl, "turtle preview view=shacl layout=source")
        .unwrap()
        .unwrap();
    assert!(
        shacl_source.contains("<code class=\"language-turtle\">"),
        "{shacl_source}"
    );
    assert!(!shacl_source.contains("<table"), "{shacl_source}");
}

#[test]
fn abnf_supports_multiple_rules_layouts_and_theme_styles() {
    use sorane_mark::{Theme, render_fence_with_theme};

    let grammar = "alpha = %x61-7A\ndigit = %x30-39\nextra = %x5F\n";
    let subset = render_fence(grammar, "abnf preview rule=alpha,digit source=none")
        .unwrap()
        .unwrap();
    let svg = support::decode_svg(&subset);
    assert!(svg.contains("alpha") && svg.contains("digit"), "{svg}");
    assert!(!svg.contains("extra"), "{svg}");
    assert!(!subset.contains("grammar-source"), "{subset}");

    let source_view = render_fence(grammar, "abnf preview rule=digit layout=source")
        .unwrap()
        .unwrap();
    assert!(
        source_view.contains("<figure class=\"spec-preview\">"),
        "{source_view}"
    );
    assert!(
        source_view.contains("<code class=\"language-abnf\">"),
        "{source_view}"
    );
    assert!(!source_view.contains("<img"), "{source_view}");

    let theme = Theme::from_yaml(
        "colors:\n  primary: '#1d4ed8'\n  text: '#0f172a'\n  surface_subtle: '#f1f5f9'\n",
    )
    .unwrap();
    let themed = render_fence_with_theme(grammar, "abnf preview rule=alpha", &theme)
        .unwrap()
        .unwrap();
    let themed_svg = support::decode_svg(&themed);
    assert!(
        themed_svg.contains("background: transparent"),
        "{themed_svg}"
    );
    assert!(themed_svg.contains("stroke: #1d4ed8"), "{themed_svg}");
    assert!(themed_svg.contains("fill: #0f172a"), "{themed_svg}");
    assert!(themed_svg.contains("fill: #f1f5f9"), "{themed_svg}");
}

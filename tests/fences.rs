// SPDX-License-Identifier: MIT OR Apache-2.0

mod support;

use sorane_mark::{DiagnosticKind, RenderOptions, render, render_fence};

#[cfg(feature = "standard-fences")]
const FIXTURE: &str = include_str!("fixtures/native-fences.md");

#[cfg(feature = "standard-fences")]
#[test]
fn generated_diagrams_use_transparent_canvases_and_keep_explicit_fills() {
    let fixtures = render(FIXTURE, &RenderOptions::default()).unwrap();
    for fence in fixtures.fences.iter().filter(|fence| {
        matches!(
            fence.language.as_str(),
            "dot" | "d2" | "dbml" | "wavedrom" | "bpmn-yaml" | "structurizr" | "chart"
        )
    }) {
        let image =
            support::decode_svg(&render_fence(&fence.source, &fence.info).unwrap().unwrap());
        let document = roxmltree::Document::parse(&image).unwrap();
        let root = document.root_element();
        assert!(
            !root.children().any(|node| {
                node.has_tag_name("rect")
                    && node.attribute("width") == root.attribute("width")
                    && node.attribute("height") == root.attribute("height")
            }),
            "{}",
            fence.language
        );
    }

    let image = |source: &str, info: &str| {
        support::decode_svg(&render_fence(source, info).unwrap().unwrap())
    };
    assert!(
        image(r##"digraph { bgcolor="#e8ddba"; A -> B }"##, "dot").contains("fill=\"#E8DDBA\"")
    );
    let default_plantuml = image("@startuml\nAlice -> Bob: Hello\n@enduml", "plantuml");
    assert!(!default_plantuml.contains("<rect width=\"100%\" height=\"100%\""));
    assert!(default_plantuml.contains("fill=\"#f6f6f6\""));
    let explicit_plantuml = image(
        "@startuml\nskinparam backgroundColor #ffffff\nAlice -> Bob: Hello\n@enduml",
        "plantuml",
    );
    assert!(explicit_plantuml.contains("width=\"100%\" height=\"100%\" fill=\"#ffffff\""));
    let json = image("@startjson\n{\"hello\": \"world\"}\n@endjson", "plantuml");
    assert!(!json.contains("<rect width=\"100%\" height=\"100%\""));

    for (kind, body, class) in [
        (
            "wardley",
            "wardley-beta\nanchor User [0.95, 0.63]",
            "wardley-background",
        ),
        (
            "xyChart",
            "xychart-beta\n  x-axis [Jan, Feb]\n  bar [10, 30]",
            "background",
        ),
    ] {
        let explicit = format!(
            "---\nconfig:\n  themeVariables:\n    {kind}:\n      backgroundColor: '#e8ddba'\n---\n{body}"
        );
        for (source, expected) in [(body, "transparent"), (&explicit, "#e8ddba")] {
            let image = image(source, "mermaid");
            let doc = roxmltree::Document::parse(&image).unwrap();
            let background = doc
                .descendants()
                .find(|node| node.attribute("class") == Some(class));
            assert_eq!(
                background.and_then(|node| node.attribute("fill")),
                Some(expected)
            );
        }
    }
}

#[cfg(feature = "standard-fences")]
#[test]
fn mermaid_svg_preserves_links_and_html_label_layout_in_image_documents() {
    let source = include_str!("fixtures/compatibility/mermaid-svg-labels.md");
    let report = render(source, &RenderOptions::default()).unwrap();
    assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    let images = support::decode_svgs(&report.html);
    assert_eq!(images.len(), 3);
    let link = roxmltree::Document::parse(&images[0]).unwrap();
    assert!(link.descendants().any(|node| {
        node.attribute(("http://www.w3.org/1999/xlink", "href"))
            == Some("https://example.org/guide")
    }));
    let event = roxmltree::Document::parse(&images[1]).unwrap();
    assert!(
        event
            .descendants()
            .any(|node| node.text().is_some_and(|text| text.contains('\u{a0}')))
    );
    let map = roxmltree::Document::parse(&images[2]).unwrap();
    assert!(map.descendants().any(|node| node.tag_name().name() == "br"));
    assert!(
        render_fence(
            r#"<svg xmlns="http://www.w3.org/2000/svg"><text>A&nbsp;B</text></svg>"#,
            "svg"
        )
        .unwrap()
        .is_err()
    );
}

#[cfg(feature = "standard-fences")]
#[test]
fn native_fences_render_a_mixed_japanese_document_with_sources_retained() {
    let doc = render(FIXTURE, &RenderOptions::default()).unwrap();
    assert_eq!(
        doc.diagnostics.len(),
        usize::from(!cfg!(feature = "browser-mockups")),
        "{}",
        doc.html
            .lines()
            .filter(|line| !line.contains("base64,"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert_eq!(doc.html.matches("data:image/svg+xml;base64,").count(), 14);
    assert_eq!(
        doc.html.matches("<table class=\"sorane-spec\">").count(),
        12
    );
    assert_eq!(doc.fences.len(), 25);
    assert!(doc.html.contains("alt=\"受付の業務フロー\""));
    assert!(doc.html.contains("alt=\"受付のやりとり\""));
    assert!(
        doc.html
            .contains("<a href=\"https://example.org/intake\">申請窓口</a>")
    );
    assert!(doc.html.contains("受付を記録"));
    assert!(!doc.html.contains("非表示の操作"));
    assert!(doc.html.contains("string (#/$defs/status)"));
    assert!(doc.html.contains("受付番号を受け取る"));
    assert_eq!(
        doc.html.contains("data:image/png;base64,iVBOR"),
        cfg!(feature = "browser-mockups")
    );
    assert!(doc.html.contains("locale"));
    assert!(doc.html.contains("受付完了"));
    assert_eq!(
        doc.html
            .matches("object (#/components/schemas/Entry)")
            .count(),
        2
    );
    assert!(doc.html.contains("https://example.invalid/api.yaml#/error"));
    assert!(doc.html.contains("#/$defs/loop"));
    assert!(doc.html.contains("審査の状態"));
    assert!(doc.html.contains("ix_receipt"));
    assert!(!doc.html.contains("unrelated"));
    assert!(doc.html.contains("受付番号を発行する"));
    assert!(doc.html.contains("001"));
    for fence in &doc.fences {
        let standalone = render_fence(&fence.source, &fence.info).unwrap();
        if fence.language == "browser" && !cfg!(feature = "browser-mockups") {
            assert!(standalone.unwrap_err().message.contains("browser-mockups"));
            assert!(doc.html.contains("language-browser"));
        } else {
            assert!(doc.html.contains(&standalone.unwrap()));
        }
    }
    let mermaid = support::decode_svg(
        &render_fence(&doc.fences[0].source, &doc.fences[0].info)
            .unwrap()
            .unwrap(),
    );
    assert!(mermaid.contains("申請") && mermaid.contains("受付"));
    let plantuml = support::decode_svg(
        &render_fence(&doc.fences[1].source, &doc.fences[1].info)
            .unwrap()
            .unwrap(),
    );
    assert!(plantuml.contains("窓口") && plantuml.contains("受付番号"));
    let workflow = &doc.fences[3];
    let bpmn_yaml = support::decode_svg(
        &render_fence(&workflow.source, &workflow.info)
            .unwrap()
            .unwrap(),
    );
    assert!(bpmn_yaml.contains("missing &lt; 1"));
    assert!(bpmn_yaml.contains("取り直し (default)"));
    assert!(bpmn_yaml.contains("窓口"));
    let invalid = workflow
        .source
        .replace("default: retry", "default: missing");
    let error = render_fence(&invalid, &workflow.info).unwrap().unwrap_err();
    assert!(
        error
            .message
            .contains("default flow missing must leave gateway desk")
    );
    let bpmn = support::decode_svg(
        &render_fence(&doc.fences[4].source, &doc.fences[4].info)
            .unwrap()
            .unwrap(),
    );
    assert!(bpmn.contains("points=\"26,58 76,58\""));
}

#[test]
fn unsupported_and_invalid_fences_keep_their_source() {
    let input = concat!(
        "```mermaid\nunknown diagram\n```\n",
        "```plantuml\n@startuml\n!include example.puml\n@enduml\n```\n",
        "```decision-table\ninputs: [X]\noutputs: [Y]\nrules: [{when: [], then: [yes]}]\n```\n",
        "```openapi src=api.yaml\n\n```\n",
        "```link\njavascript:ignored\n```\n",
        "```rust\nfn main() {}\n```",
    );
    let doc = render(input, &RenderOptions::default()).unwrap();
    assert_eq!(doc.diagnostics.len(), 5);
    assert!(
        doc.diagnostics
            .iter()
            .all(|item| item.kind == DiagnosticKind::InvalidFence)
    );
    assert_eq!(doc.html.matches("<pre><code").count(), 6);
    assert_eq!(doc.fences.len(), 6);
    assert!(render_fence("fn main() {}", "rust").is_none());
}

#[test]
fn alt_text_and_generated_links_are_escaped() {
    let html = render_fence(
        r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#,
        r#"svg alt='A "< B' "#,
    )
    .unwrap()
    .unwrap();
    assert!(html.contains("alt=\"A &quot;&lt; B\""));
    let html = render_fence("https://example.org/?a=1&b=2", r#"link title='<A>'"#)
        .unwrap()
        .unwrap();
    assert_eq!(
        html,
        "<p class=\"sorane-link\"><a href=\"https://example.org/?a=1&amp;b=2\">&lt;A&gt;</a></p>\n"
    );
}

#[cfg(feature = "diagrams")]
#[test]
fn dbml_table_selection_displays_selected_schema_and_reports_missing_table() {
    let source = "Table public.applicants {\n  id bigint [pk]\n}\nTable public.submissions {\n  id bigint [pk]\n  applicant_id bigint [not null, ref: > public.applicants.id]\n}\n";
    let html = render_fence(source, "dbml table=public.submissions")
        .unwrap()
        .unwrap();
    assert!(html.contains("<caption>public.submissions</caption>"));
    assert!(html.contains("applicant_id"));
    assert!(html.contains("not null"));
    assert!(!html.contains("<caption>public.applicants</caption>"));
    assert!(render_fence(source, "dbml table=missing").unwrap().is_err());
}

#[cfg(feature = "maps")]
#[test]
fn geojson_and_topojson_render_geometries_and_reject_invalid_data() {
    let geo = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name":"避難所 <東>"},"geometry":{"type":"Point","coordinates":[139.7,35.6]}},{"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[139,35],[140,35],[140,36],[139,35]],[[139.2,35.1],[139.3,35.1],[139.3,35.2],[139.2,35.1]]]}}]}"#;
    let rendered = render_fence(geo, "geojson alt=地図").unwrap().unwrap();
    let image = support::decode_svg(&rendered);
    assert!(image.contains("避難所 &lt;東&gt;"));
    assert!(image.contains("fill-rule=\"evenodd\""));
    assert!(rendered.contains("alt=\"地図\""));
    let topology = r#"{"type":"Topology","transform":{"scale":[0.1,0.1],"translate":[139,35]},"arcs":[[[0,0],[10,0],[0,10],[-10,-10]]],"objects":{"area":{"type":"Polygon","arcs":[[0]],"properties":{"name":"区域"}},"reverse":{"type":"LineString","arcs":[-1]}}}"#;
    let image = support::decode_svg(&render_fence(topology, "topojson").unwrap().unwrap());
    assert!(image.contains("区域"));
    assert!(image.contains("<polyline"));
    assert!(
        render_fence(r#"{"type":"Point","coordinates":[200,0]}"#, "geojson")
            .unwrap()
            .is_err()
    );
    assert!(
        render_fence(
            r#"{"type":"Topology","arcs":[],"objects":{"x":{"type":"LineString","arcs":[1]}}}"#,
            "topojson"
        )
        .unwrap()
        .is_err()
    );
}

#[cfg(feature = "maps")]
#[test]
fn maps_fit_antimeridian_and_reject_disconnected_topology_arcs() {
    let data = r#"{"type":"LineString","coordinates":[[179,0],[-179,0]]}"#;
    let image = support::decode_svg(&render_fence(data, "geojson").unwrap().unwrap());
    assert!(image.contains("40.00,220.00 600.00,220.00"));
    let invalid = r#"{"type":"Topology","arcs":[[[0,0],[1,1]],[[2,2],[3,3]]],"objects":{"line":{"type":"LineString","arcs":[0,1]}}}"#;
    let error = render_fence(invalid, "topojson").unwrap().unwrap_err();
    assert!(error.message.contains("do not connect"));
}

#[cfg(feature = "maps")]
#[test]
fn geographic_fences_accept_inputs_larger_than_regular_code_fences() {
    let mut data = String::from(r#"{"type":"MultiPoint","coordinates":["#);
    for index in 0..6000 {
        if index > 0 {
            data.push(',');
        }
        data.push_str("[139.12345,35.12345]");
    }
    data.push_str("]}");
    assert!(data.len() > 64 * 1024);
    assert!(render_fence(&data, "geojson").unwrap().is_ok());
}

#[cfg(feature = "maps")]
#[test]
fn static_map_paints_context_first_and_renders_readable_labels_attribution_and_legend() {
    let document = render(
        include_str!("fixtures/compatibility/static-map.md"),
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(document.diagnostics.is_empty());
    assert!(document.html.contains("alt=\"避難経路\""));
    assert!(
        document
            .html
            .contains("<figcaption>模式図 &lt;調査班&gt;</figcaption>")
    );
    let image = support::decode_svg(&document.html);
    let xml = roxmltree::Document::parse(&image).unwrap();
    assert!(
        !xml.root_element()
            .children()
            .any(|node| node.has_tag_name("rect"))
    );
    let groups: Vec<_> = xml
        .root_element()
        .children()
        .filter_map(|node| node.attribute("class"))
        .collect();
    assert_eq!(
        groups,
        [
            "map-basemap",
            "map-data",
            "map-data",
            "map-data",
            "map-labels",
            "map-legend"
        ]
    );
    let labels: Vec<_> = xml
        .descendants()
        .filter(|node| {
            node.parent().and_then(|parent| parent.attribute("class")) == Some("map-labels")
        })
        .filter_map(|node| node.text())
        .collect();
    assert_eq!(labels, ["東避難所", "避難経路", "受付地区"]);
    let legend = xml
        .descendants()
        .find(|node| node.attribute("class") == Some("map-legend"))
        .unwrap();
    let labels: Vec<_> = legend.children().filter_map(|node| node.text()).collect();
    assert_eq!(labels, ["Points", "Lines", "Areas", "Basemap"]);
    let plain = render_fence(&document.fences[0].source, "geojson labels=false")
        .unwrap()
        .unwrap();
    let plain = support::decode_svg(&plain);
    assert!(!plain.contains("class=\"map-labels\""));
    assert!(!plain.contains("class=\"map-legend\""));
    assert!(plain.contains("<title>東避難所</title>"));
}

#[cfg(not(any(
    feature = "diagrams",
    feature = "maps",
    feature = "plantuml",
    feature = "specifications",
    feature = "browser-mockups",
    feature = "calendars",
    feature = "canvases",
    feature = "rdf",
    feature = "terminals",
    feature = "references",
    feature = "grammars",
)))]
#[test]
fn core_fences_render_with_renderer_modules_disabled() {
    let source = concat!(
        "```mermaid\nflowchart LR\nA --> B\n```\n",
        "```qr\nhttps://example.org\n```\n",
    );
    let document = render(source, &RenderOptions::default()).unwrap();
    assert_eq!(document.diagnostics.len(), 1);
    assert_eq!(document.diagnostics[0].offset, 0);
    assert!(document.html.contains("language-mermaid"));
    assert!(document.html.contains("diagram--qr"));
    assert!(
        render_fence("flowchart LR\nA --> B", "mermaid")
            .unwrap()
            .unwrap_err()
            .message
            .contains("diagrams")
    );
}

#[test]
fn svg_fence_rejects_active_content_external_refs_and_use_bombs() {
    let over_64_uses = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><defs><g id=\"d\"/></defs>{}</svg>",
        "<use href=\"#d\"/>".repeat(65)
    );
    let expansion_bomb = concat!(
        r##"<svg xmlns="http://www.w3.org/2000/svg"><defs>"##,
        r##"<g id="e"><circle r="1"/></g>"##,
        r##"<g id="d"><use href="#e"/><use href="#e"/><use href="#e"/><use href="#e"/></g>"##,
        r##"<g id="c"><use href="#d"/><use href="#d"/><use href="#d"/><use href="#d"/></g>"##,
        r##"<g id="b"><use href="#c"/><use href="#c"/><use href="#c"/><use href="#c"/></g>"##,
        r##"<g id="a"><use href="#b"/><use href="#b"/><use href="#b"/><use href="#b"/></g>"##,
        r##"</defs><use href="#a"/></svg>"##,
    );
    for bad in [
        r#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><foreignObject/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><iframe/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect onload="alert(1)"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><a href="https://example.org"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><style>@import url(https://example.org/a.css);</style></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect style="fill:url(https://example.org/x)"/></svg>"#,
        r#"<!DOCTYPE svg [<!ENTITY a "x">]><svg xmlns="http://www.w3.org/2000/svg"/>"#,
        &over_64_uses,
        r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g></defs><use href="#a"/></svg>"##,
        expansion_bomb,
    ] {
        assert!(render_fence(bad, "svg").unwrap().is_err(), "{bad}");
    }

    let safe = concat!(
        r#"<svg xmlns="http://www.w3.org/2000/svg"><defs>"#,
        r#"<linearGradient id="g"/><g id="d"><circle r="4"/></g>"#,
        r##"</defs><rect fill="url(#g)"/><use href="#d"/></svg>"##,
    );
    assert!(render_fence(safe, "svg").unwrap().is_ok());
}

#[test]
fn fence_attributes_unescape_backslashes_and_ignore_blank_titles_and_non_mermaid_alt() {
    let link = render_fence("https://example.org", r#"link title="A \"B\" \\ C""#)
        .unwrap()
        .unwrap();
    assert!(link.contains(r"A &quot;B&quot; \ C"), "{link}");

    let prompt = render_fence("hello", r#"prompt title="   ""#)
        .unwrap()
        .unwrap();
    assert!(
        prompt.contains("<figcaption>Prompt</figcaption>"),
        "{prompt}"
    );

    let svg_alt = render_fence(
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><!--\n%% alt: Fake\n--></svg>",
        "svg",
    )
    .unwrap()
    .unwrap();
    assert!(svg_alt.contains(r#"alt="svg diagram""#), "{svg_alt}");

    assert!(
        render_fence("\u{feff}https://example.org", "qr")
            .unwrap()
            .is_ok()
    );
}

#[cfg(feature = "diagrams")]
#[test]
fn bpmn_xml_centers_edge_labels_and_includes_long_labels_in_viewbox() {
    let label = "VeryLongSequenceFlowLabelForBoundsCheck";
    let xml = format!(
        concat!(
            r#"<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" "#,
            r#"xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" "#,
            r#"xmlns:dc="http://www.omg.org/spec/DD/20100524/DC" "#,
            r#"xmlns:di="http://www.omg.org/spec/DD/20100524/DI">"#,
            r#"<process id="p"><task id="a" name="A"/><task id="b" name="B"/>"#,
            r#"<sequenceFlow id="f1" sourceRef="a" targetRef="b" name="{label}"/></process>"#,
            r#"<bpmndi:BPMNDiagram><bpmndi:BPMNPlane bpmnElement="p">"#,
            r#"<bpmndi:BPMNShape bpmnElement="a"><dc:Bounds x="0" y="30" width="40" height="40"/></bpmndi:BPMNShape>"#,
            r#"<bpmndi:BPMNShape bpmnElement="b"><dc:Bounds x="180" y="30" width="40" height="40"/></bpmndi:BPMNShape>"#,
            r#"<bpmndi:BPMNEdge bpmnElement="f1"><di:waypoint x="0" y="50"/><di:waypoint x="200" y="50"/></bpmndi:BPMNEdge>"#,
            r#"</bpmndi:BPMNPlane></bpmndi:BPMNDiagram></definitions>"#,
        ),
        label = label
    );
    let html = render_fence(&xml, "bpmn").unwrap().unwrap();
    let svg = support::decode_svg(&html);
    assert!(svg.contains("<text x=\"100\" y=\"44\""));
    assert!(svg.contains(label));
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let vb: Vec<f64> = doc
        .root_element()
        .attribute("viewBox")
        .unwrap()
        .split_whitespace()
        .map(|n| n.parse::<f64>().unwrap())
        .collect();
    assert!(vb[0] < 0.0 && vb[0] + vb[2] > 220.0, "{vb:?}");

    let doctype = format!("<!DOCTYPE definitions [<!ENTITY x 'y'>]>{xml}");
    assert!(render_fence(&doctype, "bpmn").unwrap().is_err());
}

#[cfg(feature = "plantuml")]
#[test]
fn plantuml_strips_default_background_and_preserves_explicit_background() {
    let default_svg = support::decode_svg(
        &render_fence("@startuml\nAlice -> Bob: Hi\n@enduml", "plantuml")
            .unwrap()
            .unwrap(),
    );
    assert!(!default_svg.contains("<rect width=\"100%\" height=\"100%\""));

    let explicit_svg = support::decode_svg(
        &render_fence(
            "@startuml\nskinparam backgroundColor #fef3c7\nAlice -> Bob: Hi\n@enduml",
            "plantuml",
        )
        .unwrap()
        .unwrap(),
    );
    assert!(explicit_svg.contains("fill=\"#fef3c7\""));
    assert!(
        render_fence("@startuml\n!include secret.puml\n@enduml", "plantuml")
            .unwrap()
            .is_err()
    );
}

#[cfg(feature = "specifications")]
#[test]
fn specifications_bound_row_expansion_and_xml_dtd_and_support_flow_yaml() {
    let dmn = "<!DOCTYPE definitions [<!ENTITY x 'y'>]><definitions xmlns=\"https://www.omg.org/spec/DMN/20191111/MODEL/\"/>";
    assert!(render_fence(dmn, "dmn").unwrap().is_err());

    let props: String = (0..1025)
        .map(|i| format!(r#""p{i}":{{"type":"string"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let schema = format!(r#"{{"type":"object","properties":{{{props}}}}}"#);
    assert!(render_fence(&schema, "json-schema").unwrap().is_err());

    let cols: String = (0..1025)
        .map(|i| format!("c{i} INT"))
        .collect::<Vec<_>>()
        .join(", ");
    let ddl = format!("CREATE TABLE t ({cols});");
    assert!(render_fence(&ddl, "sql-ddl").unwrap().is_err());

    let mut feature = String::from("Feature: Large\n  Scenario: Many\n");
    for i in 0..1025 {
        feature.push_str(&format!("    Given step {i}\n"));
    }
    assert!(render_fence(&feature, "gherkin").unwrap().is_err());

    let flow_yaml = "{title: 案内, requirements: [{id: R1, title: 説明}]}";
    let trace_html = render_fence(flow_yaml, "traceability").unwrap().unwrap();
    assert!(trace_html.contains("<td>R1</td>"), "{trace_html}");

    let flow_schema = "{type: object, properties: {id: {type: string}}}";
    let schema_html = render_fence(flow_schema, "json-schema").unwrap().unwrap();
    assert!(schema_html.contains("<td>id</td>"), "{schema_html}");

    let openapi = concat!(
        "openapi: 3.1.0\n",
        "info: {title: Health API, version: 1}\n",
        "paths:\n",
        "  /health:\n",
        "    get:\n",
        "      operationId: getHealth\n",
        "      responses:\n",
        "        \"200\": {description: ok}\n",
    );
    let openapi_html = render_fence(openapi, "openapi operation=getHealth")
        .unwrap()
        .unwrap();
    assert!(!openapi_html.contains("<caption>Parameters</caption>"));
    assert!(!openapi_html.contains("<caption>Request</caption>"));
    assert!(openapi_html.contains("<caption>Responses</caption>"));
}

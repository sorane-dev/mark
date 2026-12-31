// SPDX-License-Identifier: MIT OR Apache-2.0

mod support;

use sorane_mark::{DiagnosticKind, RenderOptions, render, render_fence};
#[cfg(feature = "standard-fences")]
use sorane_mark::{Theme, render_fence_svg, render_fence_svg_with_theme};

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
        support::assert_transparent_svg_raw(&image, &fence.language);
    }

    let image = |source: &str, info: &str| {
        support::decode_svg(&render_fence(source, info).unwrap().unwrap())
    };
    assert!(
        image(r##"digraph { bgcolor="#e8ddba"; A -> B }"##, "dot").contains("fill=\"#E8DDBA\"")
    );
    let default_plantuml = image("@startuml\nAlice -> Bob: Hello\n@enduml", "plantuml");
    support::assert_transparent_svg_raw(&default_plantuml, "plantuml default");
    assert!(
        default_plantuml.contains("Alice")
            && default_plantuml.contains("Bob")
            && default_plantuml.contains("Hello"),
        "{default_plantuml}"
    );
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
        node.attribute("href") == Some("https://example.org/guide")
            || node.attribute(("http://www.w3.org/1999/xlink", "href"))
                == Some("https://example.org/guide")
    }));
    let event = roxmltree::Document::parse(&images[1]).unwrap();
    assert!(
        event
            .descendants()
            .any(|node| node.text().is_some_and(|text| text.contains('\u{a0}')))
    );
    let map = roxmltree::Document::parse(&images[2]).unwrap();
    let tspans: Vec<&str> = map
        .descendants()
        .filter(|node| node.tag_name().name() == "tspan")
        .filter_map(|node| node.text())
        .collect();
    assert!(
        tspans.contains(&"手順") && tspans.contains(&"注意"),
        "expected multiline pure-SVG <tspan> labels, got {tspans:?}"
    );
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

#[cfg(feature = "maps")]
#[test]
fn geojson_supports_simplestyle_scale_north_and_theme_palettes() {
    use sorane_mark::{Theme, render_fence_with_theme};

    let geo = r##"{
      "type": "FeatureCollection",
      "features": [
        {
          "type": "Feature",
          "properties": {
            "name": "Zone A",
            "fill": "#10b981",
            "fill-opacity": 0.4,
            "stroke": "#047857",
            "stroke-width": 2.5,
            "stroke-opacity": 0.8
          },
          "geometry": {
            "type": "Polygon",
            "coordinates": [[[139.70, 35.65], [139.80, 35.65], [139.80, 35.72], [139.70, 35.72], [139.70, 35.65]]]
          }
        },
        {
          "type": "Feature",
          "properties": {
            "name": "Point B",
            "marker-color": "#f59e0b",
            "marker-size": "large"
          },
          "geometry": { "type": "Point", "coordinates": [139.75, 35.68] }
        },
        {
          "type": "Feature",
          "properties": {
            "name": "Unsafe Color Ignored",
            "fill": "url(https://evil.invalid)",
            "marker-color": "not-a-color"
          },
          "geometry": { "type": "Point", "coordinates": [139.72, 35.66] }
        }
      ]
    }"##;
    let svg = support::decode_svg(
        &render_fence(geo, "geojson scale=true north=true legend=true")
            .unwrap()
            .unwrap(),
    );
    assert!(svg.contains(r##"fill="#10b981""##), "{svg}");
    assert!(svg.contains(r#"fill-opacity="0.40""#), "{svg}");
    assert!(svg.contains(r##"stroke="#047857""##), "{svg}");
    assert!(svg.contains(r#"stroke-width="2.50""#), "{svg}");
    assert!(svg.contains(r##"r="7.5" fill="#f59e0b""##), "{svg}");
    assert!(!svg.contains("evil.invalid"), "{svg}");
    assert!(svg.contains(r#"class="map-scale""#), "{svg}");
    assert!(svg.contains(r#"class="map-north""#), "{svg}");
    assert!(
        svg.contains(" km</text>") || svg.contains(" m</text>"),
        "{svg}"
    );

    let theme =
        Theme::from_yaml("colors:\n  chart: [\"#135b90\", \"#7c3aed\", \"#0f766e\"]\n").unwrap();
    let unstyled = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","geometry":{"type":"Point","coordinates":[139.7,35.6]}},
      {"type":"Feature","geometry":{"type":"LineString","coordinates":[[139.7,35.6],[139.8,35.7]]}}
    ]}"#;
    let themed_svg = support::decode_svg(
        &render_fence_with_theme(unstyled, "geojson legend=true", &theme)
            .unwrap()
            .unwrap(),
    );
    assert!(themed_svg.contains(r##"fill="#135b90""##), "{themed_svg}");
    assert!(themed_svg.contains(r##"stroke="#7c3aed""##), "{themed_svg}");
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

#[cfg(feature = "specifications")]
#[test]
fn openapi_disclosure_layout_and_rich_schema_types() {
    let spec = concat!(
        "openapi: 3.1.0\n",
        "info:\n",
        "  title: Orders API\n",
        "  version: 2.0.0\n",
        "paths:\n",
        "  /orders:\n",
        "    get:\n",
        "      operationId: listOrders\n",
        "      summary: List orders\n",
        "      deprecated: true\n",
        "      parameters:\n",
        "        - name: cursor\n",
        "          in: query\n",
        "          required: false\n",
        "          schema: {type: [\"string\", \"null\"], format: uuid}\n",
        "      responses:\n",
        "        \"200\":\n",
        "          description: Order page\n",
        "          content:\n",
        "            application/json:\n",
        "              schema:\n",
        "                type: array\n",
        "                items:\n",
        "                  $ref: '#/components/schemas/Order'\n",
        "    post:\n",
        "      operationId: createOrder\n",
        "      summary: Create order\n",
        "      requestBody:\n",
        "        required: true\n",
        "        content:\n",
        "          application/json:\n",
        "            schema:\n",
        "              oneOf:\n",
        "                - $ref: '#/components/schemas/Order'\n",
        "                - type: string\n",
        "                  format: uri\n",
        "      responses:\n",
        "        \"201\":\n",
        "          description: Created\n",
        "components:\n",
        "  schemas:\n",
        "    Order:\n",
        "      type: object\n",
        "      description: Purchase order\n",
        "      required: [id]\n",
        "      properties:\n",
        "        id:\n",
        "          type: string\n",
        "          format: uuid\n",
        "        meta:\n",
        "          type: object\n",
        "          properties:\n",
        "            source:\n",
        "              type: string\n",
        "              enum: [web, api]\n",
    );

    let table_html = render_fence(spec, "openapi operation=listOrders source=full")
        .unwrap()
        .unwrap();
    assert!(table_html.contains("[deprecated]"), "{table_html}");
    assert!(table_html.contains("string (uuid) | null"), "{table_html}");
    assert!(
        table_html.contains("array&lt;object (#/components/schemas/Order)&gt;"),
        "{table_html}"
    );
    assert!(
        table_html.contains("<details class=\"spec-source\">"),
        "{table_html}"
    );
    assert!(table_html.contains("language-yaml"), "{table_html}");

    let tree_html = render_fence(spec, "openapi layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        tree_html.contains("<figure class=\"spec-preview\">"),
        "{tree_html}"
    );
    assert!(
        tree_html.contains("Operations <span class=\"spec-count\">(2)</span>"),
        "{tree_html}"
    );
    assert!(
        tree_html.contains("Schemas <span class=\"spec-count\">(1)</span>"),
        "{tree_html}"
    );
    assert!(
        tree_html.contains("GET /orders [deprecated]"),
        "{tree_html}"
    );
    assert!(
        tree_html.contains("object (#/components/schemas/Order) | string (uri)"),
        "{tree_html}"
    );
    assert!(tree_html.contains("meta.source"), "{tree_html}");
    assert!(tree_html.contains("enum: web, api"), "{tree_html}");
    assert!(
        tree_html.contains("<details class=\"spec-source\">"),
        "{tree_html}"
    );

    let source_html = render_fence(spec, "openapi layout=source")
        .unwrap()
        .unwrap();
    assert!(
        source_html.contains("<figure class=\"spec-preview\">"),
        "{source_html}"
    );
    assert!(
        source_html.contains("<code class=\"language-yaml\">"),
        "{source_html}"
    );
    assert!(!source_html.contains("<table"), "{source_html}");
    assert!(
        !source_html.contains("<details class=\"spec-section\""),
        "{source_html}"
    );

    assert!(render_fence(spec, "openapi layout=bogus").unwrap().is_err());
    assert!(
        render_fence(spec, "openapi source=partial")
            .unwrap()
            .is_err()
    );
}

#[cfg(feature = "specifications")]
#[test]
fn json_schema_expands_nested_objects_allof_combinators_and_constraints() {
    let nested = r##"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "OrderPayload",
  "allOf": [
    { "$ref": "#/$defs/BaseRecord" },
    {
      "type": "object",
      "required": ["id", "customer", "items"],
      "properties": {
        "customer": {
          "type": "object",
          "required": ["address"],
          "properties": {
            "address": {
              "$ref": "#/$defs/Address"
            }
          }
        },
        "items": {
          "type": "array",
          "minItems": 1,
          "maxItems": 50,
          "uniqueItems": true,
          "items": {
            "type": "object",
            "required": ["sku"],
            "properties": {
              "sku": {
                "type": "string",
                "pattern": "^[A-Z0-9-]+$",
                "minLength": 3,
                "maxLength": 24
              }
            }
          }
        }
      }
    }
  ],
  "$defs": {
    "BaseRecord": {
      "type": "object",
      "properties": {
        "id": {
          "type": "string",
          "format": "uuid",
          "readOnly": true
        }
      }
    },
    "Address": {
      "type": "object",
      "required": ["postalCode"],
      "properties": {
        "postalCode": {
          "type": "string",
          "default": "100-0001"
        }
      }
    }
  }
}"##;

    let table_html = render_fence(nested, "json-schema source=full")
        .unwrap()
        .unwrap();
    assert!(table_html.contains(">Constraints</th>"), "{table_html}");
    assert!(
        table_html.contains("<td>id</td><td>string (uuid)</td><td>yes</td><td>readOnly</td>"),
        "{table_html}"
    );
    assert!(table_html.contains("<td>customer.address.postalCode</td><td>string</td><td>yes</td><td>default: 100-0001</td>"), "{table_html}");
    assert!(table_html.contains("<td>items[].sku</td><td>string</td><td>yes</td><td>pattern: ^[A-Z0-9-]+$; len: 3..24</td>"), "{table_html}");
    assert!(
        table_html.contains("items: 1..50; uniqueItems"),
        "{table_html}"
    );
    assert!(
        table_html.contains("<code class=\"language-json\">"),
        "{table_html}"
    );

    let tree_html = render_fence(nested, "json-schema layout=tree")
        .unwrap()
        .unwrap();
    assert!(
        tree_html.contains("<figure class=\"spec-preview\">"),
        "{tree_html}"
    );
    assert!(tree_html.contains("<dt>Dialect</dt>"), "{tree_html}");
    assert!(
        tree_html.contains("object (#/$defs/BaseRecord) &amp; object"),
        "{tree_html}"
    );

    // Cyclic schema expansion must terminate safely and combinator-only schemas must still expand.
    let cyclic_and_union = r##"{
  "title": "Choice",
  "oneOf": [
    {
      "title": "TreeNode",
      "$ref": "#/$defs/Node"
    },
    {
      "title": "ScalarId",
      "const": "anonymous"
    }
  ],
  "$defs": {
    "Node": {
      "type": "object",
      "properties": {
        "name": { "type": "string" },
        "next": { "$ref": "#/$defs/Node" }
      }
    }
  }
}"##;
    let union_html = render_fence(cyclic_and_union, "json-schema")
        .unwrap()
        .unwrap();
    assert!(union_html.contains("<td>TreeNode</td>"), "{union_html}");
    assert!(
        union_html.contains("<td>TreeNode.name</td>"),
        "{union_html}"
    );
    assert!(
        union_html.contains("<td>TreeNode.next</td><td>object (#/$defs/Node)</td>"),
        "{union_html}"
    );
    assert!(
        union_html.contains("<td>ScalarId</td><td>const anonymous</td>"),
        "{union_html}"
    );
}

#[cfg(feature = "specifications")]
#[test]
fn sql_ddl_and_dmn_support_disclosure_and_source_layouts() {
    let sql = "\
CREATE TABLE orders (
  id BIGINT PRIMARY KEY,
  customer_id BIGINT NOT NULL,
  CONSTRAINT fk_customer FOREIGN KEY (customer_id) REFERENCES customers (id)
);
CREATE INDEX ix_orders_customer ON orders (customer_id);
";
    let sql_tree = render_fence(sql, "sql-ddl layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        sql_tree.contains("<figure class=\"spec-preview\">"),
        "{sql_tree}"
    );
    assert!(
        sql_tree.contains("Tables <span class=\"spec-count\">(1)</span>"),
        "{sql_tree}"
    );
    assert!(
        sql_tree.contains("Indexes <span class=\"spec-count\">(1)</span>"),
        "{sql_tree}"
    );
    assert!(sql_tree.contains("<dt>Constraint 1</dt>"), "{sql_tree}");
    assert!(
        sql_tree.contains("<code class=\"language-sql\">"),
        "{sql_tree}"
    );

    let sql_source = render_fence(sql, "sql-ddl table=orders layout=source")
        .unwrap()
        .unwrap();
    assert!(
        sql_source.contains("<figcaption>SQL DDL</figcaption>"),
        "{sql_source}"
    );
    assert!(
        sql_source.contains("<code class=\"language-sql\">"),
        "{sql_source}"
    );

    let sql_only_table_source = render_fence(
        "CREATE TABLE items (id INT);",
        "sql-ddl table=items layout=source",
    )
    .unwrap()
    .unwrap();
    assert!(
        sql_only_table_source.contains("<figcaption>items</figcaption>"),
        "{sql_only_table_source}"
    );

    let dmn = concat!(
        r#"<definitions xmlns="https://www.omg.org/spec/DMN/20191111/MODEL/">"#,
        r#"<decision id="d1" name="Eligibility">"#,
        r#"<decisionTable hitPolicy="FIRST">"#,
        r#"<input label="Age"/><output label="Result"/>"#,
        r#"<rule><inputEntry><text>&gt;= 20</text></inputEntry><outputEntry><text>"allow"</text></outputEntry></rule>"#,
        r#"</decisionTable></decision></definitions>"#,
    );
    let dmn_tree = render_fence(dmn, "dmn layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        dmn_tree.contains("<figure class=\"spec-preview\">"),
        "{dmn_tree}"
    );
    assert!(
        dmn_tree.contains("Eligibility · FIRST <span class=\"spec-count\">(1)</span>"),
        "{dmn_tree}"
    );
    assert!(dmn_tree.contains("Rule 1"), "{dmn_tree}");
    assert!(
        dmn_tree.contains("<code class=\"language-xml\">"),
        "{dmn_tree}"
    );

    let dmn_source = render_fence(dmn, "dmn layout=source").unwrap().unwrap();
    assert!(
        dmn_source.contains("<code class=\"language-xml\">"),
        "{dmn_source}"
    );
    assert!(!dmn_source.contains("<table"), "{dmn_source}");
}

#[cfg(feature = "diagrams")]
#[test]
fn bpmn_xml_renders_gateways_events_flows_subprocesses_and_wrapped_labels() {
    let xml = concat!(
        r#"<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" "#,
        r#"xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" "#,
        r#"xmlns:dc="http://www.omg.org/spec/DD/20100524/DC" "#,
        r#"xmlns:di="http://www.omg.org/spec/DD/20100524/DI">"#,
        r#"<process id="p" name="Intake Process">"#,
        r#"<laneSet><lane id="l1" name="Front Desk Lane With Long Label"/></laneSet>"#,
        r#"<intermediateCatchEvent id="catch1" name="Wait"><timerEventDefinition/></intermediateCatchEvent>"#,
        r#"<userTask id="t1" name="Verify Long Intake Application Documents Quickly" default="seq_def"/>"#,
        r#"<boundaryEvent id="bnd1" attachedToRef="t1" cancelActivity="false"><timerEventDefinition/></boundaryEvent>"#,
        r#"<inclusiveGateway id="gw1" name="Route"/>"#,
        r#"<subProcess id="sub1" name="Subprocess Details"><serviceTask id="sub_inner" name="Check"/></subProcess>"#,
        r#"<callActivity id="call1" name="External Audit"/>"#,
        r#"<dataObjectReference id="data1" name="Dossier"/>"#,
        r#"<textAnnotation id="note1" name="Must complete within 2 days"/>"#,
        r#"<sequenceFlow id="seq_def" sourceRef="t1" targetRef="gw1"/>"#,
        r#"<sequenceFlow id="seq_cond" sourceRef="t1" targetRef="call1"><conditionExpression>urgent == true</conditionExpression></sequenceFlow>"#,
        r#"<messageFlow id="msg1" sourceRef="t1" targetRef="call1" name="Notify"/>"#,
        r#"<association id="assoc1" sourceRef="t1" targetRef="note1"/>"#,
        r#"</process>"#,
        r#"<bpmndi:BPMNDiagram><bpmndi:BPMNPlane bpmnElement="p">"#,
        r#"<bpmndi:BPMNShape bpmnElement="l1"><dc:Bounds x="0" y="0" width="760" height="240"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="catch1"><dc:Bounds x="20" y="80" width="36" height="36"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="t1"><dc:Bounds x="90" y="70" width="110" height="60"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="bnd1"><dc:Bounds x="160" y="112" width="32" height="32"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="gw1"><dc:Bounds x="240" y="75" width="44" height="44"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="sub1" isExpanded="true"><dc:Bounds x="310" y="30" width="200" height="140"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="sub_inner"><dc:Bounds x="350" y="70" width="90" height="50"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="call1"><dc:Bounds x="540" y="70" width="90" height="50"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="data1"><dc:Bounds x="240" y="150" width="36" height="46"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="note1"><dc:Bounds x="90" y="160" width="120" height="50"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNEdge bpmnElement="seq_def"><di:waypoint x="200" y="97"/><di:waypoint x="240" y="97"/></bpmndi:BPMNEdge>"#,
        r#"<bpmndi:BPMNEdge bpmnElement="seq_cond"><di:waypoint x="200" y="100"/><di:waypoint x="540" y="95"/></bpmndi:BPMNEdge>"#,
        r#"<bpmndi:BPMNEdge bpmnElement="msg1"><di:waypoint x="145" y="70"/><di:waypoint x="585" y="70"/></bpmndi:BPMNEdge>"#,
        r#"<bpmndi:BPMNEdge bpmnElement="assoc1"><di:waypoint x="145" y="130"/><di:waypoint x="145" y="160"/></bpmndi:BPMNEdge>"#,
        r#"</bpmndi:BPMNPlane></bpmndi:BPMNDiagram></definitions>"#,
    );
    let html = render_fence(xml, "bpmn").unwrap().unwrap();
    let svg = support::decode_svg(&html);
    assert!(svg.contains(r#"role="img""#), "{svg}");
    assert!(svg.contains("<title>Intake Process</title>"), "{svg}");
    assert!(svg.contains(r#"text-anchor="start""#), "{svg}");
    assert!(svg.contains(r#"stroke-dasharray="4 3""#), "{svg}");
    assert!(svg.contains(r#"stroke-dasharray="6 4""#), "{svg}");
    assert!(svg.contains(r#"url(#circle-start)"#), "{svg}");
    assert!(svg.contains(r#"url(#arrow-open)"#), "{svg}");
    assert!(svg.contains(r#"stroke-dasharray="2 4""#), "{svg}");
    assert!(svg.contains(r#"url(#default-slash)"#), "{svg}");
    assert!(svg.contains(r#"url(#cond-diamond)"#), "{svg}");
    assert!(svg.contains(r#"stroke-width="3""#), "{svg}");
    assert!(svg.contains("<tspan "), "{svg}");
    assert!(svg.contains("Front Desk Lane With Long Label"), "{svg}");
    let sub_pos = svg.find("Subprocess Details").unwrap();
    let inner_pos = svg.find(">Check</text>").unwrap();
    assert!(sub_pos < inner_pos, "{svg}");
}

#[cfg(feature = "diagrams")]
#[test]
fn bpmn_yaml_supports_extended_nodes_inclusive_gateways_and_message_flows() {
    let source = concat!(
        "process: { id: review, name: Review }\n",
        "lanes:\n",
        "  - { id: desk, name: Desk }\n",
        "nodes:\n",
        "  - { id: start, type: startEvent, lane: desk }\n",
        "  - { id: wait, type: intermediateCatchEvent, name: Wait SLA, lane: desk }\n",
        "  - { id: gw, type: inclusiveGateway, lane: desk, default: fallback }\n",
        "  - { id: sub, type: subProcess, name: Verify Docs, lane: desk }\n",
        "  - { id: ext, type: callActivity, name: External Check }\n",
        "  - { id: done, type: endEvent }\n",
        "flows:\n",
        "  - { from: start, to: wait }\n",
        "  - { from: wait, to: gw }\n",
        "  - { from: gw, to: sub, condition: 'score > 0' }\n",
        "  - { id: fallback, from: gw, to: done, name: Skip }\n",
        "  - { type: messageFlow, from: sub, to: ext, name: Send request }\n",
        "  - { type: association, from: ext, to: done, name: Record }\n",
    );
    let html = render_fence(source, "bpmn-yaml").unwrap().unwrap();
    let svg = support::decode_svg(&html);
    assert!(svg.contains("Wait SLA"), "{svg}");
    assert!(svg.contains("Verify Docs"), "{svg}");
    assert!(svg.contains("External Check"), "{svg}");
    assert!(svg.contains("Skip (default)"), "{svg}");
    assert!(svg.contains("Send request"), "{svg}");

    let bad_kind = format!("{source}  - {{ type: unknownFlow, from: start, to: done }}\n");
    assert!(render_fence(&bad_kind, "bpmn-yaml").unwrap().is_err());

    let bad_cond =
        format!("{source}  - {{ type: messageFlow, from: sub, to: ext, condition: 'x' }}\n");
    assert!(render_fence(&bad_cond, "bpmn-yaml").unwrap().is_err());
}

#[cfg(feature = "diagrams")]
#[test]
fn structurizr_renders_boundaries_technology_deployment_dynamic_and_dsl() {
    let workspace = r#"{
  "model": {
    "people": [
      {
        "id": "u1",
        "name": "Citizen",
        "relationships": [
          { "id": "r1", "sourceId": "u1", "destinationId": "c1", "description": "Submits form", "technology": "HTTPS/JSON" }
        ]
      }
    ],
    "softwareSystems": [
      {
        "id": "sys1",
        "name": "Intake Platform",
        "containers": [
          {
            "id": "c1",
            "name": "Web Portal",
            "technology": "Rust",
            "description": "Accepts requests",
            "relationships": [
              { "id": "r2", "sourceId": "c1", "destinationId": "c2", "description": "Stores", "technology": "SQL" }
            ]
          },
          {
            "id": "c2",
            "name": "Records Store",
            "technology": "PostgreSQL 16",
            "description": "Primary ledger"
          }
        ]
      }
    ],
    "deploymentNodes": [
      {
        "id": "dn1",
        "name": "Production Region",
        "technology": "Cloud",
        "children": [
          {
            "id": "dn2",
            "name": "App Host",
            "technology": "Ubuntu Linux",
            "containerInstances": [
              { "id": "ci1", "containerId": "c1" }
            ]
          }
        ]
      }
    ]
  },
  "views": {
    "containerViews": [
      {
        "key": "Containers",
        "softwareSystemId": "sys1",
        "title": "Container Architecture",
        "description": "Runtime services",
        "elements": [{ "id": "u1" }, { "id": "c1" }, { "id": "c2" }]
      }
    ],
    "deploymentViews": [
      {
        "key": "Prod",
        "title": "Production Topology",
        "elements": [{ "id": "dn1" }, { "id": "dn2" }, { "id": "ci1" }]
      }
    ],
    "dynamicViews": [
      {
        "key": "Flow",
        "softwareSystemId": "sys1",
        "title": "Submission Flow",
        "elements": [{ "id": "u1" }, { "id": "c1" }, { "id": "c2" }],
        "relationships": [
          { "id": "r1", "order": "1" },
          { "id": "r2", "order": "2", "description": "Writes row" }
        ]
      }
    ]
  }
}"#;

    let cont_svg = support::decode_svg(
        &render_fence(workspace, "structurizr view=Containers")
            .unwrap()
            .unwrap(),
    );
    assert!(cont_svg.contains("Intake Platform"), "{cont_svg}");
    assert!(cont_svg.contains("Container: Rust"), "{cont_svg}");
    assert!(cont_svg.contains("HTTPS/JSON"), "{cont_svg}");
    assert!(cont_svg.contains("Records Store"), "{cont_svg}");

    let dep_svg = support::decode_svg(
        &render_fence(workspace, "structurizr view=Prod")
            .unwrap()
            .unwrap(),
    );
    assert!(dep_svg.contains("Production Region"), "{dep_svg}");
    assert!(dep_svg.contains("App Host"), "{dep_svg}");
    assert!(dep_svg.contains("Web Portal"), "{dep_svg}");
    assert!(dep_svg.contains("Container: Rust"), "{dep_svg}");

    let dyn_svg = support::decode_svg(
        &render_fence(workspace, "structurizr view=Flow")
            .unwrap()
            .unwrap(),
    );
    assert!(dyn_svg.contains("1. Submits form"), "{dyn_svg}");
    assert!(dyn_svg.contains("2. Writes row"), "{dyn_svg}");

    let dsl = "workspace {\n  model {\n    u = person \"Citizen\"\n    s = softwareSystem \"Intake\"\n    u -> s \"Uses\"\n  }\n  views {\n    systemContext s {\n      include *\n    }\n  }\n}\n";
    let dsl_svg = support::decode_svg(&render_fence(dsl, "structurizr").unwrap().unwrap());
    assert!(dsl_svg.contains("Intake"), "{dsl_svg}");

    assert!(render_fence(dsl, "structurizr view=Sys").unwrap().is_err());
}

#[cfg(feature = "specifications")]
#[test]
fn gherkin_decision_traceability_and_catalog_disclosure_layouts() {
    let feature = concat!(
        "@intake\n",
        "Feature: Application Intake\n",
        "  Verify submitted forms before persistence.\n\n",
        "  Rule: Validation rules\n",
        "    @form\n",
        "    Scenario Outline: Required fields check\n",
        "      Given form \"<kind>\" is submitted\n",
        "      Then status is \"<status>\"\n\n",
        "      @smoke\n",
        "      Examples: Fast check\n",
        "        | kind | status |\n",
        "        | fast | ok     |\n\n",
        "      @slow\n",
        "      Examples: Full audit\n",
        "        | kind | status |\n",
        "        | deep | audit  |\n",
    );
    let gherkin_table = render_fence(feature, "gherkin tag=@smoke")
        .unwrap()
        .unwrap();
    assert!(gherkin_table.contains("fast | ok"), "{gherkin_table}");
    assert!(!gherkin_table.contains("deep | audit"), "{gherkin_table}");

    let gherkin_tree = render_fence(feature, "gherkin layout=tree source=full tag=@smoke")
        .unwrap()
        .unwrap();
    assert!(
        gherkin_tree
            .contains("<dt>Description</dt><dd>Verify submitted forms before persistence.</dd>"),
        "{gherkin_tree}"
    );
    assert!(
        gherkin_tree
            .contains("<summary>Validation rules <span class=\"spec-count\">(1)</span></summary>"),
        "{gherkin_tree}"
    );
    assert!(
        gherkin_tree.contains("<dt>Tags</dt><dd>@form</dd>"),
        "{gherkin_tree}"
    );
    assert!(gherkin_tree.contains("<dt>1. Given</dt>"), "{gherkin_tree}");
    assert!(
        gherkin_tree.contains("<dt>Fast check</dt>"),
        "{gherkin_tree}"
    );
    let tree_body = gherkin_tree
        .split("<details class=\"spec-source\">")
        .next()
        .unwrap();
    assert!(!tree_body.contains("Full audit"), "{gherkin_tree}");
    assert!(
        gherkin_tree.contains("<code class=\"language-gherkin\">"),
        "{gherkin_tree}"
    );

    let decision = concat!(
        "title: Fee Waiver\n",
        "hit_policy: FIRST\n",
        "description: Determine fee exemption\n",
        "inputs: [Applicant, Income]\n",
        "outputs: [Waived]\n",
        "rules:\n",
        "  - when: [resident, low]\n",
        "    then: [true]\n",
        "    note: Exempt under ordinance\n",
    );
    let dec_table = render_fence(decision, "decision-table").unwrap().unwrap();
    assert!(
        dec_table.contains("<th scope=\"col\">Annotation</th>"),
        "{dec_table}"
    );
    assert!(
        dec_table.contains("<td>Exempt under ordinance</td>"),
        "{dec_table}"
    );

    let dec_tree = render_fence(decision, "decision-table layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        dec_tree.contains("<dt>Hit policy</dt><dd>FIRST</dd>"),
        "{dec_tree}"
    );
    assert!(
        dec_tree.contains("<dt>Description</dt><dd>Determine fee exemption</dd>"),
        "{dec_tree}"
    );
    assert!(
        dec_tree.contains("<dt>Annotation</dt><dd>Exempt under ordinance</dd>"),
        "{dec_tree}"
    );
    let dec_src = render_fence(decision, "decision-table layout=source")
        .unwrap()
        .unwrap();
    assert!(
        dec_src.contains("<code class=\"language-yaml\">"),
        "{dec_src}"
    );
    assert!(!dec_src.contains("<table"), "{dec_src}");

    let trace = concat!(
        "title: Core Controls\n",
        "requirements:\n",
        "  - id: REQ-1\n",
        "    title: Validate input\n",
        "    status: verified\n",
        "    owner: Security\n",
        "    decisions: [ADR-1]\n",
        "    tests: [test_input]\n",
        "    notes: Checked at boundary\n",
        "  - id: REQ-2\n",
        "    title: Audit log\n",
        "    status: draft\n",
    );
    let trace_table = render_fence(trace, "traceability status=verified")
        .unwrap()
        .unwrap();
    assert!(trace_table.contains("REQ-1"), "{trace_table}");
    assert!(!trace_table.contains("REQ-2"), "{trace_table}");
    assert!(
        trace_table.contains("<th scope=\"col\">Status</th>"),
        "{trace_table}"
    );
    assert!(
        trace_table.contains("<td>Checked at boundary</td>"),
        "{trace_table}"
    );

    let trace_tree = render_fence(trace, "traceability layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        trace_tree.contains("<dt>With decisions</dt><dd>1/2</dd>"),
        "{trace_tree}"
    );
    assert!(
        trace_tree.contains("<dt>With tests</dt><dd>1/2</dd>"),
        "{trace_tree}"
    );
    assert!(
        trace_tree.contains("<summary>REQ-1 — Validate input</summary>"),
        "{trace_tree}"
    );
    assert!(
        render_fence(trace, "traceability status=missing")
            .unwrap()
            .is_err()
    );

    let adr = concat!(
        "title: Use PostgreSQL\n",
        "status: Accepted\n",
        "deciders: [Core, Ops]\n",
    );
    let adr_tree = render_fence(adr, "adr layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        adr_tree.contains("<summary>Fields <span class=\"spec-count\">(1)</span></summary>"),
        "{adr_tree}"
    );
    assert!(
        adr_tree.contains("<dt>deciders</dt><dd>Core, Ops</dd>"),
        "{adr_tree}"
    );
    assert!(!adr_tree.contains("No entries in this view."), "{adr_tree}");

    let net = concat!(
        "title: Firewall Matrix\n",
        "rules:\n",
        "  - id: FW-1\n",
        "    ports: [80, 443]\n",
        "    action: allow\n",
    );
    let net_table = render_fence(net, "network-matrix").unwrap().unwrap();
    assert!(net_table.contains("<td>80, 443</td>"), "{net_table}");

    let net_tree = render_fence(net, "network-matrix layout=tree")
        .unwrap()
        .unwrap();
    assert!(net_tree.contains("<summary>FW-1</summary>"), "{net_tree}");
    assert!(
        net_tree.contains("<dt>ports</dt><dd>80, 443</dd>"),
        "{net_tree}"
    );

    let row_obj: String = (0..10)
        .map(|i| format!("c{i}: v"))
        .collect::<Vec<_>>()
        .join(", ");
    let table_rows: String = (0..95)
        .map(|_| format!("  - {{{row_obj}}}"))
        .collect::<Vec<_>>()
        .join("\n");
    let huge_catalog = (0..5)
        .map(|s| format!("s{s}:\n{table_rows}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(render_fence(&huge_catalog, "slo").unwrap().is_err());
}

#[test]
fn link_cards_escape_fields_and_encode_the_destination_locally() {
    let url = "https://example.org/search?q=1&lang=ja";
    let source = format!("url: {url}\ntitle: '<手順>'\ndescription: '<img src=x> & 詳細'\n");
    let html = render_fence(&source, "link").unwrap().unwrap();
    assert!(
        html.contains("<a href=\"https://example.org/search?q=1&amp;lang=ja\">&lt;手順&gt;</a>")
    );
    assert!(html.contains("<small>https://example.org/search?q=1&amp;lang=ja</small>"));
    assert!(html.contains("&lt;img src=x&gt; &amp; 詳細"));
    let qr = render_fence(url, "qr").unwrap().unwrap();
    assert_eq!(support::decode_svg(&html), support::decode_svg(&qr));

    let relative = render_fence(
        "href: /help\nname: Guide\nsummary: Read me",
        "url title=操作",
    )
    .unwrap()
    .unwrap();
    assert!(relative.contains("<a href=\"/help\">操作</a>"));
    assert!(relative.contains("Read me"));
    assert!(!relative.contains("<img"));
    let long = format!("url: https://example.org/{}", "a".repeat(4000));
    let text = render_fence(&long, "link").unwrap().unwrap();
    assert!(text.contains("href=\"https://example.org/"));
    assert!(!text.contains("<img"));
}

#[test]
fn invalid_link_cards_remain_escaped_source() {
    for invalid in [
        "url: 'javascript:alert(1)'",
        "href: 'data:text/html,<script>'",
        "url: https://example.org/a b",
        "url: https://example.org/\nurl: https://example.net/",
        "url: /a\nhref: /b",
        "title: no URL",
        "url: /a\nunknown: private",
        "url: ''",
    ] {
        let source = format!("```link\n{invalid}\n```\n");
        let doc = render(&source, &RenderOptions::default()).unwrap();
        assert_eq!(doc.diagnostics.len(), 1, "{invalid}");
        assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::InvalidFence);
        assert!(doc.html.contains("<pre><code"));
        assert!(!doc.html.contains("<a ") && !doc.html.contains("<script>"));
    }
}

#[cfg(feature = "specifications")]
#[test]
fn terms_and_references_accept_record_lists_with_existing_table_limits() {
    let source = include_str!("fixtures/compatibility/manual-cards.md");
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty());
    assert_eq!(doc.fences.len(), 3);
    assert!(doc.html.contains("<caption>用語</caption>"));
    assert!(doc.html.contains("<th scope=\"col\">note</th>"));
    assert!(doc.html.contains("情報を提出する手続</td><td></td>"));
    assert!(doc.html.contains("<td>受付番号を使用</td>"));
    assert!(doc.html.contains("<summary>DOC-02</summary>"));
    assert!(doc.html.contains("<dt>title</dt><dd>記入例</dd>"));
    assert!(doc.html.contains("class=\"language-yaml\">- id: DOC-01"));
    assert!(doc.fences[1].source.starts_with("- id: T-1"));

    for language in ["glossary", "normative-refs"] {
        let html = render_fence(
            r#"[{"id":"X","title":"<script>"}]"#,
            &format!("{language} source=full"),
        )
        .unwrap()
        .unwrap();
        assert!(html.contains("<td>&lt;script&gt;</td>"));
        assert!(html.contains("class=\"language-json\">[{"));
        assert!(!html.contains("<script>"));
        for invalid in ["[]", "[{}]", "[42]", "- id: OK\n- text"] {
            assert!(render_fence(invalid, language).unwrap().is_err());
        }
    }
    let over_limit = "- {id: X, term: T}\n".repeat(501);
    assert!(render_fence(&over_limit, "terms").unwrap().is_err());
    assert!(render_fence("- id: T", "slo").unwrap().is_err());
}

#[cfg(feature = "diagrams")]
#[test]
fn mermaid_retries_unicode_labels_before_layout_and_keeps_the_manuscript() {
    let source = include_str!("fixtures/compatibility/mermaid-labels.md");
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert_eq!(doc.fences.len(), 6);
    let svgs = support::decode_svgs(&doc.html);
    assert_eq!(svgs.len(), 6);
    for ((fence, svg), labels) in doc.fences.iter().zip(svgs).zip([
        &["4月", "5月", "6月"][..],
        &["受付前", "確認中", "受付済み"],
        &["FORM-01", "受付番号を発行すること", "satisfies"],
        &["受付 16", "確認中 2", "再確認, 必要 1", "処理済み 15"],
        &["募集期間", "結果通知"],
        &["開始", "分岐", "照合", "送信", "合流", "終了"],
    ]) {
        assert!(source.contains(&fence.source));
        let image = roxmltree::Document::parse(&svg).unwrap();
        for label in labels {
            assert!(
                image
                    .descendants()
                    .any(|n| n.is_text() && n.text().unwrap().contains(label)),
                "{label}"
            );
        }
    }
}

#[cfg(feature = "diagrams")]
#[test]
fn label_retries_keep_invalid_mermaid_as_escaped_code() {
    for invalid in [
        "sankey\n受付,完了,2\n完了,受付,1",
        "sankey-beta\n受付,完了,-2",
        "sankey\n受付,完了,2件",
        "sankey\n受付,完了,3,extra",
        "sankey\n受付,<script>,3",
        "xychart-beta\nx-axis [月,,水]\nbar [1,2,3]",
        "xychart-beta\nx-axis [月,火]\nbar [a,b]",
        "requirementDiagram\nrequirement sample {\nid: REQ-01\ntext: 未完",
    ] {
        assert!(
            render_fence(invalid, "mermaid").unwrap().is_err(),
            "{invalid}"
        );
    }
}

#[cfg(feature = "standard-fences")]
#[test]
fn render_fence_svg_returns_raw_svg_for_svg_fences_and_none_for_others() {
    let qr = render_fence_svg("https://docs.sorane.dev", "qr ec=H alt=\"Docs QR\"")
        .unwrap()
        .unwrap();
    assert!(qr.svg.contains("<svg"));
    assert_eq!(qr.alt, "Docs QR");

    let packet = render_fence_svg(
        "bits: 16\nfields:\n  - { name: Type, bits: 4 }\n  - { name: Flags, bits: 12 }\n",
        "packet caption=\"Header\"",
    )
    .unwrap()
    .unwrap();
    assert!(packet.svg.contains("<svg"));
    assert_eq!(packet.caption.as_deref(), Some("Header"));

    let bitfield = render_fence_svg("0-3: EN\n4-7: MODE\n", "bitfield bits=8")
        .unwrap()
        .unwrap();
    assert!(bitfield.svg.contains("<svg"));

    let dot = render_fence_svg("digraph G { A -> B; }", "dot")
        .unwrap()
        .unwrap();
    assert!(dot.svg.contains("<svg"));

    let d2 = render_fence_svg("a -> b: call", "d2").unwrap().unwrap();
    assert!(d2.svg.contains("<svg"));

    let svgbob = render_fence_svg("+---+\n| A |\n+---+", "svgbob")
        .unwrap()
        .unwrap();
    assert!(svgbob.svg.contains("<svg"));

    let geojson = render_fence_svg(
        r#"{"type":"Feature","geometry":{"type":"Point","coordinates":[139.7,35.6]},"properties":{"name":"Tokyo"}}"#,
        "geojson",
    )
    .unwrap()
    .unwrap();
    assert!(geojson.svg.contains("<svg"));

    let gpx = render_fence_svg(
        r#"<gpx version="1.1"><trk><name>Route</name><trkseg><trkpt lat="35.6" lon="139.7"><ele>40</ele></trkpt><trkpt lat="35.7" lon="139.8"><ele>60</ele></trkpt></trkseg></trk></gpx>"#,
        "gpx preview view=profile",
    )
    .unwrap()
    .unwrap();
    assert!(gpx.svg.contains("<svg"));

    let canvas = render_fence_svg(
        r#"{"nodes":[{"id":"a","type":"text","text":"Node A","x":0,"y":0,"width":120,"height":60}],"edges":[]}"#,
        "jsoncanvas",
    )
    .unwrap()
    .unwrap();
    assert!(canvas.svg.contains("<svg"));

    let abnf = render_fence_svg("rule = \"ok\" / \"err\"", "abnf preview")
        .unwrap()
        .unwrap();
    assert!(abnf.svg.contains("<svg"));

    let otel = render_fence_svg(
        "spans:\n  - { id: s1, service: api, name: GET, start_ms: 0, duration_ms: 12, status: ok }\n",
        "otel-trace preview",
    )
    .unwrap()
    .unwrap();
    assert!(otel.svg.contains("<svg"));

    let theme = Theme::from_yaml("colors:\n  primary: '#112233'\n").unwrap();
    let themed = render_fence_svg_with_theme("a -> b", "d2", &theme)
        .unwrap()
        .unwrap();
    assert!(themed.svg.contains("<svg"));

    for non_svg in [
        (
            "openapi: '3.0.0'\ninfo:\n  title: API\n  version: '1.0'\npaths: {}",
            "openapi",
        ),
        (
            "{\"$schema\":\"https://json-schema.org/draft/2020-12/schema\"}",
            "sarif preview",
        ),
        ("BEGIN:VCALENDAR\nEND:VCALENDAR", "icalendar preview"),
        ("hello", "ansi preview"),
        ("--- a\n+++ b\n@@ -1 +1 @@\n-x\n+y", "diff preview"),
        ("WEBVTT\n\n00:00.000 --> 00:01.000\nhi", "vtt preview"),
        ("<div>hi</div>", "browser html"),
        ("fn main() {}", "rust"),
    ] {
        assert!(
            render_fence_svg(non_svg.0, non_svg.1).is_none(),
            "{}",
            non_svg.1
        );
    }
    assert!(render_fence_svg("{\"nodes\":[],\"edges\":[]}", "jsoncanvas layout=table").is_none());
    assert!(render_fence_svg("rule = \"ok\"", "abnf preview layout=source").is_none());
    assert!(
        render_fence_svg(
            "spans:\n  - { id: s1, service: api, name: GET, start_ms: 0, duration_ms: 12 }",
            "otel-trace preview layout=table"
        )
        .is_none()
    );
}

#[cfg(feature = "plantuml")]
#[test]
fn plantuml_chronology_timing_salt_scale_and_style_preserve_transparency() {
    let chronology = support::decode_svg(
        &render_fence(
            "@startchronology\n2026-01-01 : Launch\n2026-06-01 : GA\n@endchronology",
            "plantuml",
        )
        .unwrap()
        .unwrap(),
    );
    support::assert_transparent_svg_raw(&chronology, "plantuml chronology");

    let timing = support::decode_svg(
        &render_fence(
            "@startuml\nrobust \"Web\" as W\nconcise \"DB\" as D\n@0\nW is Idle\nD is Off\n@100\nW is Busy\nD is On\n@enduml",
            "plantuml",
        )
        .unwrap()
        .unwrap(),
    );
    support::assert_transparent_svg_raw(&timing, "plantuml timing");

    let salt_scaled = support::decode_svg(
        &render_fence(
            "@startsalt\nscale 1.5\n{\n  Login | \"user\"\n}\n@endsalt",
            "plantuml",
        )
        .unwrap()
        .unwrap(),
    );
    support::assert_transparent_svg_raw(&salt_scaled, "plantuml salt+scale");
    assert!(
        !salt_scaled.contains(r#"data-salt-style="canvas""#),
        "{salt_scaled}"
    );

    let nested_style = support::decode_svg(
        &render_fence(
            "@startuml\n<style>\nstateDiagram {\n  note {\n    BackgroundColor #fef3c7\n  }\n}\n</style>\n[*] --> Idle\nnote right of Idle : Wait\n@enduml",
            "plantuml",
        )
        .unwrap()
        .unwrap(),
    );
    support::assert_transparent_svg_raw(&nested_style, "plantuml nested style note bg");

    let root_style = support::decode_svg(
        &render_fence(
            "@startuml\n<style>\nsequenceDiagram {\n  BackgroundColor #e8ddba\n}\n</style>\nAlice -> Bob: Hello\n@enduml",
            "plantuml",
        )
        .unwrap()
        .unwrap(),
    );
    assert!(
        root_style.contains(r##"fill="#e8ddba""##),
        "expected explicit sequenceDiagram <style> background preserved: {root_style}"
    );
}

#[cfg(feature = "diagrams")]
#[test]
fn mermaid_zenuml_and_state_composite_handle_transparent_and_dark_themes() {
    use sorane_mark::{Theme, render_fence_with_theme};

    let zenuml = support::decode_svg(
        &render_fence("zenuml\n    title Demo\n    Alice->Bob: Hello", "mermaid")
            .unwrap()
            .unwrap(),
    );
    support::assert_transparent_svg_raw(&zenuml, "mermaid zenuml");
    assert!(zenuml.contains("participant-box"), "{zenuml}");

    let explicit_zenuml = support::decode_svg(
        &render_fence(
            "---\nconfig:\n  themeVariables:\n    backgroundColor: '#e8ddba'\n---\nzenuml\n    Alice->Bob: Hello",
            "mermaid",
        )
        .unwrap()
        .unwrap(),
    );
    assert!(
        explicit_zenuml.contains(r##"class="zenuml-frame-background""##)
            && explicit_zenuml.contains(r##"fill="#e8ddba""##),
        "{explicit_zenuml}"
    );

    let dark = Theme::from_yaml(
        "colors:\n  surface: '#0f172a'\n  surface_subtle: '#1e293b'\n  text: '#f8fafc'\n  primary: '#38bdf8'\n",
    )
    .unwrap();
    let state = support::decode_svg(
        &render_fence_with_theme(
            "stateDiagram-v2\n    state Composite {\n        [*] --> Inner\n    }",
            "mermaid",
            &dark,
        )
        .unwrap()
        .unwrap(),
    );
    support::assert_transparent_svg_raw(&state, "dark themed mermaid state composite");
    assert!(state.contains("#1e293b"), "{state}");
}

#[cfg(feature = "grammars")]
#[test]
fn abnf_preview_renders_single_transparent_style_without_beige_fallback() {
    let svg = support::decode_svg(
        &render_fence("rule = \"ok\" / \"err\"", "abnf preview")
            .unwrap()
            .unwrap(),
    );
    support::assert_transparent_svg_raw(&svg, "abnf preview");
    let doc = roxmltree::Document::parse(&svg).unwrap();
    assert_eq!(
        doc.descendants()
            .filter(|n| n.has_tag_name("style"))
            .count(),
        1,
        "{svg}"
    );
    assert!(svg.contains("background: transparent"), "{svg}");
    assert!(!svg.contains("hsl(30, 20%, 95%)"), "{svg}");
    assert!(!svg.contains("linear-gradient"), "{svg}");
}

#[cfg(feature = "browser-mockups")]
#[test]
fn browser_mockups_omit_unauthored_background_while_keeping_authored_fills() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use sorane_mark::{Theme, render_fence_with_theme};

    let decode_png = |html: &str| {
        let b64 = html
            .split("data:image/png;base64,")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        let bytes = STANDARD.decode(b64).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(bytes[25], 6, "expected RGBA PNG color_type=6");
        bytes
    };

    let unauthored = decode_png(
        &render_fence("<main>hi</main>", "browser html width=160 height=120")
            .unwrap()
            .unwrap(),
    );
    let explicit_transparent = decode_png(
        &render_fence(
            "<style>body{background:transparent}</style><main>hi</main>",
            "browser html width=160 height=120",
        )
        .unwrap()
        .unwrap(),
    );
    assert_eq!(unauthored, explicit_transparent);

    let white_bg = decode_png(
        &render_fence(
            "<style>body{background:#fff}</style><main>hi</main>",
            "browser html width=160 height=120",
        )
        .unwrap()
        .unwrap(),
    );
    assert_ne!(unauthored, white_bg);

    let authored_bg = decode_png(
        &render_fence(
            "<style>body{background:#f0f9ff}</style><main>hi</main>",
            "browser html width=160 height=120",
        )
        .unwrap()
        .unwrap(),
    );
    assert_ne!(unauthored, authored_bg);

    let dark = Theme::from_yaml(
        "colors:\n  surface: '#0f172a'\n  surface_subtle: '#1e293b'\n  text: '#f8fafc'\n  primary: '#38bdf8'\n",
    )
    .unwrap();
    let plain_unthemed = decode_png(
        &render_fence("https://example.org\nHello", "browser width=200 height=140")
            .unwrap()
            .unwrap(),
    );
    let plain_dark = decode_png(
        &render_fence_with_theme(
            "https://example.org\nHello",
            "browser width=200 height=140",
            &dark,
        )
        .unwrap()
        .unwrap(),
    );
    assert_ne!(plain_unthemed, plain_dark);
}

#[cfg(all(feature = "diagrams", feature = "maps", feature = "canvases"))]
#[test]
fn dark_theme_diagrams_charts_maps_and_canvases_omit_white_assumptions() {
    use sorane_mark::{Theme, render_fence_with_theme};

    let dark = Theme::from_yaml(
        r##"
colors:
  surface: "#0f172a"
  surface_subtle: "#1e293b"
  text: "#f8fafc"
  primary: "#38bdf8"
  chart: ["#38bdf8", "#34d399", "#fbbf24"]
"##,
    )
    .unwrap();

    let dot = render_fence_with_theme("digraph { A -> B [label=\"edge\"] }", "dot", &dark)
        .unwrap()
        .unwrap();
    support::assert_transparent_svg(&dot, "dark dot");
    let dot_svg = support::decode_svg(&dot);
    assert!(!dot_svg.contains("fill=\"#FFF\""), "{dot_svg}");

    let d2 = render_fence_with_theme("a -> b: hi", "d2", &dark)
        .unwrap()
        .unwrap();
    support::assert_transparent_svg(&d2, "dark d2");
    let d2_svg = support::decode_svg(&d2);
    assert!(!d2_svg.contains("fill=\"#FFF\""), "{d2_svg}");

    let column = render_fence_with_theme(
        "type: column\ntitle: Dark\ncategories: [A, B]\nseries:\n  - { name: S1, values: [10, 20] }\n",
        "chart",
        &dark,
    )
    .unwrap()
    .unwrap();
    support::assert_transparent_svg(&column, "dark column chart");
    let column_svg = support::decode_svg(&column);
    assert!(
        column_svg.contains("#F8FAFC") || column_svg.contains("#f8fafc"),
        "{column_svg}"
    );

    let timeline_chart = render_fence_with_theme(
        "type: timeline\ntitle: Roadmap\nperiods:\n  - { label: Alpha, start: 2026-01-01, end: 2026-03-31 }\n",
        "chart",
        &dark,
    )
    .unwrap()
    .unwrap();
    support::assert_transparent_svg(&timeline_chart, "dark timeline chart");

    let bpmn_xml = concat!(
        r#"<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" "#,
        r#"xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" "#,
        r#"xmlns:dc="http://www.omg.org/spec/DD/20100524/DC" "#,
        r#"xmlns:di="http://www.omg.org/spec/DD/20100524/DI">"#,
        r#"<process id="p"><startEvent id="s" name="Start"><messageEventDefinition/></startEvent>"#,
        r#"<exclusiveGateway id="g"/><sequenceFlow id="f" sourceRef="s" targetRef="g" name="go"/></process>"#,
        r#"<bpmndi:BPMNDiagram><bpmndi:BPMNPlane bpmnElement="p">"#,
        r#"<bpmndi:BPMNShape bpmnElement="s"><dc:Bounds x="10" y="20" width="36" height="36"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="g"><dc:Bounds x="100" y="16" width="44" height="44"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNEdge bpmnElement="f"><di:waypoint x="46" y="38"/><di:waypoint x="100" y="38"/></bpmndi:BPMNEdge>"#,
        r#"</bpmndi:BPMNPlane></bpmndi:BPMNDiagram></definitions>"#,
    );
    let unthemed_bpmn = support::decode_svg(&render_fence(bpmn_xml, "bpmn").unwrap().unwrap());
    assert!(!unthemed_bpmn.contains("fill=\"white\""), "{unthemed_bpmn}");
    assert!(
        !unthemed_bpmn.contains("stroke=\"#ffffff\""),
        "{unthemed_bpmn}"
    );
    let dark_bpmn = support::decode_svg(
        &render_fence_with_theme(bpmn_xml, "bpmn", &dark)
            .unwrap()
            .unwrap(),
    );
    support::assert_transparent_svg_raw(&dark_bpmn, "dark bpmn");
    assert!(dark_bpmn.contains("#1e293b"), "{dark_bpmn}");
    assert!(dark_bpmn.contains("#0f172a"), "{dark_bpmn}");
    assert!(!dark_bpmn.contains("#fef3c7"), "{dark_bpmn}");

    let canvas = support::decode_svg(
        &render_fence_with_theme(
            r#"{"nodes":[{"id":"a","type":"text","text":"A","x":0,"y":0,"width":80,"height":40},{"id":"b","type":"text","text":"B","x":160,"y":0,"width":80,"height":40}],"edges":[{"id":"e1","fromNode":"a","toNode":"b","label":"go"}]}"#,
            "jsoncanvas",
            &dark,
        )
        .unwrap()
        .unwrap(),
    );
    support::assert_transparent_svg_raw(&canvas, "dark jsoncanvas");
    assert!(canvas.contains("stroke=\"#0f172a\""), "{canvas}");
    assert!(canvas.contains("fill=\"#1e293b\""), "{canvas}");

    let geojson = support::decode_svg(
        &render_fence_with_theme(
            r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name":"Spot"},"geometry":{"type":"Point","coordinates":[139.75,35.68]}}]}"#,
            "geojson scale=true north=true legend=true",
            &dark,
        )
        .unwrap()
        .unwrap(),
    );
    support::assert_transparent_svg_raw(&geojson, "dark geojson");
    assert!(geojson.contains("fill=\"#f8fafc\""), "{geojson}");
    assert!(geojson.contains("stroke=\"#0f172a\""), "{geojson}");

    let gpx = support::decode_svg(
        &render_fence_with_theme(
            r#"<gpx version="1.1"><trk><name>Route</name><trkseg><trkpt lat="35.6" lon="139.7"><ele>40</ele></trkpt><trkpt lat="35.7" lon="139.8"><ele>60</ele></trkpt></trkseg></trk></gpx>"#,
            "gpx preview view=profile",
            &dark,
        )
        .unwrap()
        .unwrap(),
    );
    support::assert_transparent_svg_raw(&gpx, "dark gpx profile");
    assert!(gpx.contains("fill=\"#f8fafc\""), "{gpx}");
}

#[cfg(feature = "diagrams")]
#[test]
fn mermaid_v13_diagrams_and_layouts_render_statically_with_themes() {
    use sorane_mark::render_fence_with_theme;

    let dark = Theme::from_yaml(
        "colors:\n  surface: '#0f172a'\n  surface_subtle: '#1e293b'\n  text: '#f8fafc'\n  primary: '#38bdf8'\n",
    )
    .unwrap();

    let cases = [
        (
            "json",
            "---\ntitle: Service Manifest\n---\njson\ndirection LR\nclassDef accent fill:#fef3c7,stroke:#d97706\n{\n  \"service\": \"checkout\",\n  \"version\": 3,\n  \"retry\": { \"attempts\": 3 }\n}\nclass retry accent\n",
            &["checkout", "retry"][..],
        ),
        (
            "yaml",
            "yaml\ndirection LR\nname: deploy-docs\njobs:\n  build:\n    runs-on: ubuntu-latest\n",
            &["deploy-docs", "ubuntu-latest"],
        ),
        (
            "c4-beta",
            "c4-beta\n  person user \"利用者\"\n  softwareSystem app \"受付システム\"\n  user --> app : \"申請\"\n",
            &["利用者", "受付システム"],
        ),
        (
            "embedded-flowchart",
            "flowchart LR\n  Start([Request]) --> auth\n  mermaid auth[\"Auth Handshake\"] {\n    sequenceDiagram\n      Client->>IdP: Credentials\n      IdP-->>Client: Signed JWT\n  }\n  auth --> Done([App])\n",
            &["Auth Handshake", "Credentials", "Signed JWT"],
        ),
        (
            "embedded-state",
            "stateDiagram\n  [*] --> Idle\n  Idle --> checkout : Begin\n  mermaid checkout[\"Checkout\"] {\n    flowchart LR\n      Cart --> Pay --> Receipt\n  }\n  checkout --> [*]\n",
            &["Checkout", "Cart", "Receipt"],
        ),
        (
            "swimlane",
            "swimlane LR\n  subgraph Customer\n    req[Request]\n  end\n  subgraph Support\n    ans[Answer]\n  end\n  req --> ans\n",
            &["Customer", "Support", "Request", "Answer"],
        ),
        (
            "eventmodeling-swimlane",
            "---\nconfig:\n  layout: swimlane\n---\neventmodeling\n  tf 01 ui ReceptionScreen\n  tf 02 cmd AssignNumber\n",
            &["ReceptionScreen", "AssignNumber"],
        ),
        (
            "grid-layout",
            "---\nconfig:\n  layout: grid\n---\nflowchart TB\n  A@{ row: 1, column: 1 } --> B@{ row: 1, column: 2 }\n  B --> C@{ row: 2, column: 2 }\n",
            &["A", "B", "C"],
        ),
        (
            "math-label",
            "flowchart LR\n  A[\"`$$E = mc^2$$`\"] --> B[Result]\n",
            &["Result"],
        ),
    ];

    for (name, source, expected_labels) in cases {
        let light_svg = support::decode_svg(&render_fence(source, "mermaid").unwrap().unwrap());
        support::assert_transparent_svg_raw(&light_svg, name);
        assert!(
            !light_svg.contains("var(--")
                && !light_svg.contains("color-mix(")
                && !light_svg.contains("hsl(from ")
                && !light_svg.contains("color(from "),
            "{name}: expected statically resolved CSS in SVG:\n{light_svg}"
        );
        for label in expected_labels {
            assert!(
                light_svg.contains(label),
                "{name}: expected label {label:?} in SVG"
            );
        }

        let dark_svg = support::decode_svg(
            &render_fence_with_theme(source, "mermaid", &dark)
                .unwrap()
                .unwrap(),
        );
        support::assert_transparent_svg_raw(&dark_svg, &format!("dark {name}"));
        assert!(
            !dark_svg.contains("var(--") && !dark_svg.contains("color-mix("),
            "dark {name}: unresolved CSS variable in SVG:\n{dark_svg}"
        );
    }
}

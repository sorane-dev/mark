// SPDX-License-Identifier: MIT OR Apache-2.0

use base64::{Engine as _, engine::general_purpose::STANDARD};
use sorane_markup::{DiagnosticKind, RenderOptions, render, render_fence};

const FIXTURE: &str = include_str!("fixtures/native-fences.md");

fn svg(html: &str) -> String {
    let data = html.split_once("data:image/svg+xml;base64,").unwrap().1;
    let encoded = data.split_once('"').unwrap().0;
    String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap()
}

#[test]
fn native_fences_render_a_mixed_japanese_document_with_sources_retained() {
    let doc = render(FIXTURE, &RenderOptions::default()).unwrap();
    assert_eq!(
        doc.diagnostics,
        [],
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
    assert!(doc.html.contains("data:image/png;base64,iVBOR"));
    assert!(doc.html.contains("ix_receipt"));
    assert!(!doc.html.contains("unrelated"));
    assert!(doc.html.contains("受付番号を発行する"));
    assert!(doc.html.contains("001"));
    for fence in &doc.fences {
        let standalone = render_fence(&fence.source, &fence.info).unwrap().unwrap();
        assert!(doc.html.contains(&standalone));
    }
    let mermaid = svg(&render_fence(&doc.fences[0].source, &doc.fences[0].info)
        .unwrap()
        .unwrap());
    assert!(mermaid.contains("申請") && mermaid.contains("受付"));
    let plantuml = svg(&render_fence(&doc.fences[1].source, &doc.fences[1].info)
        .unwrap()
        .unwrap());
    assert!(plantuml.contains("窓口") && plantuml.contains("受付番号"));
    let bpmn = svg(&render_fence(&doc.fences[4].source, &doc.fences[4].info)
        .unwrap()
        .unwrap());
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
    let html = render_fence("flowchart LR\nA --> B", r#"mermaid alt='A "< B' "#)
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

#[test]
fn geojson_and_topojson_render_geometries_and_reject_invalid_data() {
    let geo = r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{"name":"避難所 <東>"},"geometry":{"type":"Point","coordinates":[139.7,35.6]}},{"type":"Feature","properties":{},"geometry":{"type":"Polygon","coordinates":[[[139,35],[140,35],[140,36],[139,35]],[[139.2,35.1],[139.3,35.1],[139.3,35.2],[139.2,35.1]]]}}]}"#;
    let rendered = render_fence(geo, "geojson alt=地図").unwrap().unwrap();
    let image = svg(&rendered);
    assert!(image.contains("避難所 &lt;東&gt;"));
    assert!(image.contains("fill-rule=\"evenodd\""));
    assert!(rendered.contains("alt=\"地図\""));
    let topology = r#"{"type":"Topology","transform":{"scale":[0.1,0.1],"translate":[139,35]},"arcs":[[[0,0],[10,0],[0,10],[-10,-10]]],"objects":{"area":{"type":"Polygon","arcs":[[0]],"properties":{"name":"区域"}},"reverse":{"type":"LineString","arcs":[-1]}}}"#;
    let image = svg(&render_fence(topology, "topojson").unwrap().unwrap());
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

#[test]
fn maps_fit_antimeridian_and_reject_disconnected_topology_arcs() {
    let data = r#"{"type":"LineString","coordinates":[[179,0],[-179,0]]}"#;
    let image = svg(&render_fence(data, "geojson").unwrap().unwrap());
    assert!(image.contains("40.00,220.00 600.00,220.00"));
    let invalid = r#"{"type":"Topology","arcs":[[[0,0],[1,1]],[[2,2],[3,3]]],"objects":{"line":{"type":"LineString","arcs":[0,1]}}}"#;
    let error = render_fence(invalid, "topojson").unwrap().unwrap_err();
    assert!(error.message.contains("do not connect"));
}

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

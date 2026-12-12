// SPDX-License-Identifier: MIT OR Apache-2.0

use base64::{Engine as _, engine::general_purpose::STANDARD};
use sorane_markup::{DiagnosticKind, RenderOptions, render};

fn image(html: &str) -> String {
    let encoded = html
        .split_once("data:image/svg+xml;base64,")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap()
}

#[test]
fn packet_fields_keep_bit_widths_labels_and_original_source() {
    let source = include_str!("fixtures/compatibility/packet.md");
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty());
    assert_eq!(doc.fences[0].language, "ascii-art");
    assert!(doc.fences[0].source.contains("| Ver | Flags |"));
    let svg = image(&doc.html);
    for value in [
        "Ver (3 bits)",
        "Flags (4 bits)",
        "Length (9 bits)",
        "Counter (16 bits)",
    ] {
        assert!(svg.contains(value), "{value}");
    }
    assert!(svg.contains("width=\"120.00\""));
    assert!(svg.contains("width=\"360.00\""));
}

#[test]
fn box_diagram_preserves_node_text_and_connectors() {
    let doc = render(
        include_str!("fixtures/compatibility/boxes.md"),
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(doc.diagnostics.is_empty());
    let svg = image(&doc.html);
    for name in ["Client", "Service", "Store"] {
        assert!(svg.contains(name));
    }
    assert!(svg.contains("<path") || svg.contains("<line"));
    assert!(doc.fences[0].source.contains("------->"));
}

#[test]
fn malformed_packet_falls_back_to_original_fence_with_diagnostic() {
    let source = include_str!("fixtures/compatibility/invalid-packet.md");
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert_eq!(doc.diagnostics.len(), 1);
    assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::InvalidFence);
    assert!(doc.html.contains("broken"));
    assert!(doc.html.contains("language-rfc-diagram"));
}

#[test]
fn japanese_document_compatibility_preserves_structure() {
    let doc = render(
        include_str!("fixtures/compatibility/japanese.md"),
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(doc.diagnostics.is_empty());
    assert_eq!(doc.metadata.unwrap().values["title"], "利用案内");
    assert!(doc.headings.iter().any(|heading| heading.id == "reception"));
    assert!(doc.html.contains("<ruby>申請<rt>しんせい</rt></ruby>"));
    assert!(doc.html.contains("受付時間"));
    assert!(doc.html.contains("<table>"));
    assert!(doc.html.contains("窓口は平日に開いています"));
}

// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "diagrams")]
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sorane_mark::{DiagnosticKind, RenderOptions, render};

#[cfg(feature = "diagrams")]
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

#[cfg(feature = "diagrams")]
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
    assert!(svg.contains("fill=\"#eff6ff\""));
    assert!(!svg.contains("<rect width=\"688\""));
}

#[cfg(feature = "diagrams")]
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

#[cfg(feature = "diagrams")]
#[test]
fn unicode_boxes_have_an_arrow_between_the_named_nodes() {
    let doc = render(
        include_str!("fixtures/compatibility/unicode-boxes.md"),
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(doc.diagnostics.is_empty());
    let svg = image(&doc.html);
    let xml = roxmltree::Document::parse(&svg).unwrap();
    let texts: Vec<_> = xml
        .descendants()
        .filter(|node| node.has_tag_name("text"))
        .filter_map(|node| {
            Some((
                node.text()?,
                node.attribute("x")?.parse::<f64>().ok()?,
                node.attribute("y")?.parse::<f64>().ok()?,
            ))
        })
        .collect();
    let left = texts.iter().find(|(label, _, _)| *label == "受付").unwrap();
    let right = texts.iter().find(|(label, _, _)| *label == "審査").unwrap();
    let arrow = xml
        .descendants()
        .find(|node| node.has_tag_name("polygon"))
        .unwrap();
    let tip = arrow
        .attribute("points")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let (x, y) = tip.split_once(',').unwrap();
    let (x, y) = (x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap());
    assert!(left.1 < x && x < right.1);
    assert_eq!(left.2, y);
    assert_eq!(right.2, y);
}

#[test]
fn table_of_contents_resolves_actual_heading_ids() {
    let source = "[TOC]\n\n# 受付\n\n## 審査 {#review}\n\n## 審査\n\n## 審査\n\n::: toc\n";
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert_eq!(doc.html.matches("class=\"table-of-contents\"").count(), 2);
    for heading in &doc.headings {
        let link = format!("href=\"#{}\"", heading.id);
        assert_eq!(doc.html.matches(&link).count(), 2, "{link}");
    }
    assert_eq!(doc.headings[1].id, "review");
}

#[test]
fn resolves_forward_references_and_leaves_literal_code_alone() {
    let source = "図 {{ref:setup}}、表 {{ref:rows}}、{{ref:absent}}。\n\n図 {{seq:figure}}\n\n図 {{seq:figure}} {#setup align=right}\n\n表 {{seq:table}} {#rows}\n\n`{{seq:figure}}`\n\n```text\n{{ref:setup}}\n```";
    let doc = render(source, &RenderOptions::default()).unwrap();
    for expected in [
        "<a href=\"#setup\">2</a>",
        "<a href=\"#rows\">1</a>",
        "<p id=\"setup\" align=\"right\">図 2</p>",
        "<code>{{seq:figure}}</code>",
        "<span class=\"unresolved-reference\">{{ref:absent}}</span>",
        "language-text\">{{ref:setup}}",
    ] {
        assert!(doc.html.contains(expected), "{expected}: {}", doc.html);
    }
}

#[test]
fn renders_bibliography_from_word_sources_with_page_ranges() {
    let source = concat!(
        "```word-bibliography\n",
        "<b:Sources xmlns:b=\"http://schemas.openxmlformats.org/officeDocument/2006/bibliography\">",
        "<b:Source><b:Tag>Tanaka</b:Tag><b:Title>調査 &amp; 方法</b:Title><b:Year>2025</b:Year></b:Source></b:Sources>\n",
        "```\n\n引用 {{cite:Tanaka:1041#12–15}}。\n\n::: bibliography 1041\n"
    );
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(
        doc.html
            .contains("href=\"#sorane-bib-Tanaka\">1, p. 12–15</a>"),
        "{}",
        doc.html
    );
    assert!(
        doc.html
            .contains("id=\"sorane-bib-Tanaka\">調査 &amp; 方法. 2025</li>")
    );
    assert_eq!(doc.fences[0].language, "word-bibliography");
    assert!(!doc.html.contains("language-word-bibliography"));
}

#[cfg(feature = "diagrams")]
#[test]
fn ascii_junctions_keep_connected_segments_and_arrow_directions() {
    let doc = render(
        include_str!("fixtures/compatibility/ascii-junctions.md"),
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(doc.diagnostics.is_empty());
    let mut figures = doc.html.split_inclusive("</figure>");
    let branch = image(figures.next().unwrap());
    let crossing = image(figures.next().unwrap());

    // The branch meets both horizontal lines at x=92.5.
    for path in [
        "M 92.5 34 L 137.5 34",
        "M 70 70 L 137.5 70",
        "M 92.5 34 L 92.5 70",
    ] {
        assert!(branch.contains(&format!("d=\"{path}\"")));
    }
    for label in ["審査", "受付", "控え"] {
        assert!(branch.contains(label));
    }
    assert_eq!(branch.matches("<polygon points=\"141.5,").count(), 2);

    // Both paths cross at (65.5, 70), and each arrow points out of the crossing.
    assert!(crossing.contains("d=\"M 29.5 70 L 110.5 70\""));
    assert!(crossing.contains("d=\"M 65.5 34 L 65.5 106\""));
    for tip in ["65.5,26", "25.5,70", "114.5,70", "65.5,114"] {
        assert!(crossing.contains(&format!("<polygon points=\"{tip} ")));
    }
}

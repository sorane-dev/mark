// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "standard-fences")]

mod support;

use sorane_mark::{
    DiagnosticKind, RenderOptions, Theme, render, render_fence, render_fence_svg_with_theme,
};

const SOURCE: &str = include_str!("fixtures/compatibility/data-publication.md");

#[test]
fn document_publishes_statistical_charts_route_calendar_and_canvas() {
    let document = render(SOURCE, &RenderOptions::default()).unwrap();
    assert!(
        document.diagnostics.is_empty(),
        "{:?}\n{}",
        document.diagnostics,
        document
            .html
            .lines()
            .filter(|line| !line.contains("base64,"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    let html = document.html;
    let images = support::decode_svgs(&html);
    assert_eq!(images.len(), 7);
    for (index, expected) in [
        "受付時間と処理件数",
        "所要時間の分布",
        "受付件数の変化",
        "拠点ごとの所要時間",
        "集合場所",
        "Elevation profile",
        "受付の関係図",
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            images[index].contains(expected),
            "missing {expected} in image {index}"
        );
    }
    assert_eq!(images[5].matches("<polyline").count(), 2);
    assert!(images[5].contains("93 m"));
    let profile = roxmltree::Document::parse(&images[5]).unwrap();
    assert!(
        !profile
            .root_element()
            .children()
            .any(|node| node.has_tag_name("rect"))
    );
    assert!(images[6].contains("class=\"canvas-edge\""));
    assert!(images[6].contains("引き継ぎ"));
    assert!(images[6].find("受付の流れ") < images[6].find("申請"));
    assert!(images[6].find("申請") < images[6].find("審査"));
    for expected in [
        r#"<table class="calendar-preview"><caption>12月の案内予定 (2026-12-01–2026-12-31, Asia/Tokyo)"#,
        r#"datetime="2026-12-03T01:00:00Z">2026-12-03 10:00</time>"#,
        r#"datetime="2026-12-12T01:00:00Z">2026-12-12 10:00</time>"#,
        r#"datetime="2026-12-17T03:00:00Z">2026-12-17 12:00</time>"#,
        "<td>公開説明会（変更）</td><td>第一会議室</td>",
        r#"datetime="2026-12-25">2026-12-25</time></td><td>年末の窓口案内"#,
        "<figcaption>測量例</figcaption>",
    ] {
        assert!(html.contains(expected), "missing {expected}");
    }
    assert!(!html.contains("2026-12-10T"));
    assert!(!html.contains("2026-12-24T"));
}

#[test]
fn validates_statistical_chart_shapes_and_preserves_existing_series_syntax() {
    for source in [
        "type: scatter\nseries: [{A: [[1, 2, 3]]}]",
        "type: histogram\nbins: 0\nseries: [{A: [1, 2]}]",
        "type: heatmap\ncategories: [Mon, Tue]\nseries: [{A: [1]}]",
        "type: boxplot\ncategories: [A]\nseries: [{S: [[1, 4, 3, 8, 9]]}]",
    ] {
        assert!(render_fence(source, "chart").unwrap().is_err(), "{source}");
    }
    for source in [
        "type: line\ncategories: [月, 火]\nseries: [{案内: [1, 2]}]",
        "title,月,火\n案内,1,2\n",
        "type: heatmap\ncategories: [月, 火]\nseries: [{案内: [-2, -2]}]",
    ] {
        assert!(render_fence(source, "chart").unwrap().is_ok(), "{source}");
    }
}

#[test]
fn gpx_views_handle_route_points_and_missing_elevations() {
    let source = concat!(
        r#"<gpx version="1.1" creator="Test" xmlns="http://www.topografix.com/GPX/1/1"><rte><name>日付変更線</name>"#,
        r#"<rtept lat="35" lon="179.9"><ele>22</ele></rtept><rtept lat="35" lon="-179.9"/>"#,
        r#"<rtept lat="35.1" lon="-179.9"><ele>42</ele></rtept></rte></gpx>"#,
    );
    assert!(render_fence(source, "gpx").is_none());
    let html = render_fence(source, "gpx preview view=profile")
        .unwrap()
        .unwrap();
    assert!(html.contains("diagram--gpx-profile"));
    assert_eq!(support::decode_svgs(&html)[0].matches("<circle").count(), 2);
    let html = render_fence(source, "gpx preview view=map")
        .unwrap()
        .unwrap();
    assert_eq!(support::decode_svgs(&html).len(), 1);
    assert!(
        render_fence(source, "gpx preview view=surface")
            .unwrap()
            .is_err()
    );
}

#[test]
fn rejects_invalid_canvas_references_and_preserves_original_source() {
    let source = concat!(
        r#"{"nodes":[{"id":"x","type":"text","x":0,"y":0,"width":120,"height":90,"text":"受付"}],"#,
        r#""edges":[{"id":"edge","fromNode":"x","toNode":"missing"}]}"#,
    );
    let markdown = format!("説明\n\n```jsoncanvas\n{source}\n```\n");
    let document = render(&markdown, &RenderOptions::default()).unwrap();
    assert_eq!(document.diagnostics.len(), 1);
    assert_eq!(document.diagnostics[0].kind, DiagnosticKind::InvalidFence);
    assert_eq!(document.fences[0].source.trim(), source);
    assert!(document.html.contains("language-jsoncanvas"));
}

#[test]
fn calendar_filters_private_records_and_bounds_the_period_and_recurrence_count() {
    let input = concat!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:Test\nBEGIN:VEVENT\n",
        "UID:1\nDTSTAMP:20261201T000000Z\nDTSTART:20261201T010000\n",
    );
    let event = format!("{input}SUMMARY:Private entry\nCLASS:PRIVATE\nEND:VEVENT\nEND:VCALENDAR\n");
    let info = "icalendar preview from=2026-12-01 to=2026-12-31";
    let html = render_fence(&event, info).unwrap().unwrap();
    assert!(!html.contains("Private entry"));
    assert!(html.contains("No events in this period."));
    let dense = format!("{input}SUMMARY:Dense\nRRULE:FREQ=SECONDLY\nEND:VEVENT\nEND:VCALENDAR\n");
    assert!(render_fence(&dense, info).unwrap().is_err());
    assert!(
        render_fence(&event, "icalendar preview from=2026-02-30 to=2026-03-01")
            .unwrap()
            .is_err()
    );
    assert!(
        render_fence(&event, "icalendar preview from=2026-01-01 to=2030-01-01")
            .unwrap()
            .is_err()
    );
}

#[test]
fn recurring_calendar_events_keep_their_local_time_across_dst() {
    let source = concat!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:Example\r\nBEGIN:VEVENT\r\n",
        "UID:us@example.org\r\nDTSTAMP:20260301T000000Z\r\n",
        "DTSTART;TZID=America/New_York:20260302T090000\r\n",
        "DTEND;TZID=America/New_York:20260302T093000\r\n",
        "RRULE:FREQ=WEEKLY;COUNT=2\r\nSUMMARY:時差確認\r\n",
        "END:VEVENT\r\nEND:VCALENDAR\r\n",
    );
    let html = render_fence(
        source,
        "icalendar preview from=2026-03-01 to=2026-03-13 timezone=America/New_York",
    )
    .unwrap()
    .unwrap();
    assert!(html.contains(r#"datetime="2026-03-02T14:00:00Z">2026-03-02 09:00"#));
    assert!(html.contains(r#"datetime="2026-03-09T13:00:00Z">2026-03-09 09:00"#));
}

#[test]
fn canvas_treats_reference_labels_as_text_and_rejects_duplicate_nodes() {
    let link = r#"{"id":"ref","type":"link","x":0,"y":0,"width":450,"height":100,"url":"https://example.org/?a=1&b=2"}"#;
    let html = render_fence(&format!(r#"{{"nodes":[{link}]}}"#), "jsoncanvas")
        .unwrap()
        .unwrap();
    let decoded = support::decode_svgs(&html);
    assert!(decoded[0].contains("https://example.org/?a=1&amp;b=2"));
    assert!(!decoded[0].contains("href="));
    assert!(
        render_fence(&format!(r#"{{"nodes":[{link},{link}]}}"#), "jsoncanvas")
            .unwrap()
            .is_err()
    );
}

#[test]
fn calendar_rejects_excessive_rrule_count_and_cartesian_expansions() {
    let base = concat!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:Test\nBEGIN:VEVENT\n",
        "UID:1\nDTSTAMP:20261201T000000Z\nDTSTART:20261201T010000Z\n",
    );
    let info = "icalendar preview from=2026-12-01 to=2026-12-31";
    let huge_count =
        format!("{base}SUMMARY:Many\nRRULE:FREQ=DAILY;COUNT=10000\nEND:VEVENT\nEND:VCALENDAR\n");
    assert!(render_fence(&huge_count, info).unwrap().is_err());

    let cartesian = format!(
        "{base}SUMMARY:Cartesian\nRRULE:FREQ=YEARLY;BYMONTHDAY=1;BYHOUR=0,1,2,3,4,5,6,7,8,9,10,11;BYMINUTE=0,10,20,30,40,50;BYSECOND=0,10,20,30,40,50\nEND:VEVENT\nEND:VCALENDAR\n"
    );
    assert!(render_fence(&cartesian, info).unwrap().is_err());

    let valid =
        format!("{base}SUMMARY:Valid\nRRULE:FREQ=DAILY;COUNT=3\nEND:VEVENT\nEND:VCALENDAR\n");
    let html = render_fence(&valid, info).unwrap().unwrap();
    assert!(html.contains("Valid"));
}

#[test]
fn gpx_rejects_doctype_and_renders_elevation_profile_attribution() {
    let doctype = "<!DOCTYPE gpx [<!ENTITY a 'x'>]><gpx version=\"1.1\"/>";
    let error = render_fence(doctype, "gpx preview view=map")
        .unwrap()
        .unwrap_err();
    assert!(error.message.contains("GPX document types are unsupported"));

    let route = concat!(
        r#"<gpx version="1.1"><rte>"#,
        r#"<rtept lat="35.0" lon="139.0"><ele>10</ele></rtept>"#,
        r#"<rtept lat="35.1" lon="139.1"><ele>50</ele></rtept></rte></gpx>"#,
    );
    let html = render_fence(route, r#"gpx preview view=profile attribution="© Survey""#)
        .unwrap()
        .unwrap();
    assert!(html.contains("<figcaption>© Survey</figcaption>"));
}

#[test]
fn chart_supports_csv_with_colons_and_yaml_with_commas() {
    let csv = "Slot:A,Count\n09:00,3\n10:00,5\n";
    let csv_svg = support::decode_svg(&render_fence(csv, "chart").unwrap().unwrap());
    assert!(csv_svg.contains("09:00"));

    let yaml = "title: \"A, B\"\ntype: column\ncategories: [One, Two]\nseries:\n  - S: [1, 2]\n";
    let yaml_svg = support::decode_svg(&render_fence(yaml, "chart").unwrap().unwrap());
    assert!(yaml_svg.contains("A, B"));
}

#[test]
fn jsoncanvas_draws_edges_above_nodes() {
    let source = concat!(
        r#"{"nodes":["#,
        r#"{"id":"a","type":"text","x":0,"y":0,"width":100,"height":60,"text":"A"},"#,
        r#"{"id":"b","type":"text","x":200,"y":0,"width":100,"height":60,"text":"B"}"#,
        r#"],"edges":[{"id":"e","fromNode":"a","toNode":"b"}]}"#,
    );
    let svg = support::decode_svg(&render_fence(source, "jsoncanvas").unwrap().unwrap());
    let rect = svg.find("<rect").unwrap();
    let edge = svg.find("marker-end=\"url(#arrow)\"").unwrap();
    assert!(rect < edge);
}

#[test]
fn chart_supports_csv_fence_attrs_axis_titles_units_smooth_and_missing_values() {
    let csv = "Series,Jan,Feb,Mar\nSales,10,,30\n";
    let svg = support::decode_svg(
        &render_fence(
            csv,
            r#"chart type=line title="Monthly" subtitle="2026" x_title="Month" y_title="Score" unit="%" legend=bottom smooth=true values=true"#,
        )
        .unwrap()
        .unwrap(),
    );
    assert!(svg.contains("Monthly"), "{svg}");
    assert!(svg.contains("2026"), "{svg}");
    assert!(svg.contains("Month"), "{svg}");
    assert!(svg.contains("Score"), "{svg}");
    assert!(svg.contains("%"), "{svg}");

    let yaml = concat!(
        "type: column\n",
        "y_min: 0\n",
        "y_max: 100\n",
        "unit: ms\n",
        "categories: [A, B, C]\n",
        "series:\n",
        "  - Latency: [12, null, 45]\n",
    );
    let col_svg = support::decode_svg(&render_fence(yaml, "chart").unwrap().unwrap());
    assert!(col_svg.contains("ms"), "{col_svg}");

    assert!(render_fence(csv, "chart legend=bogus").unwrap().is_err());
    let bad_bounds = "type: column\ny_min: 50\ny_max: 10\ncategories: [A]\nseries: [{S: [20]}]\n";
    assert!(render_fence(bad_bounds, "chart").unwrap().is_err());
}

#[test]
fn gpx_profile_shows_midline_gain_loss_area_and_theme_color() {
    let gpx = concat!(
        r#"<gpx version="1.1" xmlns="http://www.topografix.com/GPX/1/1"><trk><trkseg>"#,
        r#"<trkpt lat="35.0" lon="139.0"><ele>10</ele></trkpt>"#,
        r#"<trkpt lat="35.01" lon="139.0"><ele>50</ele></trkpt>"#,
        r#"<trkpt lat="35.02" lon="139.0"><ele>35</ele></trkpt>"#,
        r#"</trkseg></trk></gpx>"#,
    );
    let theme = sorane_mark::Theme::from_yaml("colors:\n  chart: [\"#d97706\"]\n").unwrap();
    let html = sorane_mark::render_fence_with_theme(gpx, "gpx preview view=profile", &theme)
        .unwrap()
        .unwrap();
    let svg = support::decode_svg(&html);
    assert!(svg.contains("stroke-dasharray=\"4 4\""), "{svg}");
    assert!(svg.contains("30 m"), "{svg}");
    assert!(svg.contains("↑ +40 m / ↓ -15 m"), "{svg}");
    assert!(svg.contains("fill-opacity=\"0.12\""), "{svg}");
    assert!(svg.contains("#d97706"), "{svg}");
}

#[test]
fn jsoncanvas_colors_arrowheads_routes_self_loops_and_fits_edge_labels() {
    let source = concat!(
        r#"{"nodes":["#,
        r#"{"id":"a","type":"text","x":0,"y":0,"width":100,"height":60,"text":"A"},"#,
        r#"{"id":"b","type":"text","x":220,"y":0,"width":100,"height":60,"text":"B"}"#,
        r#"],"edges":["#,
        r#"{"id":"e1","fromNode":"a","toNode":"b","label":"VeryWideEdgeLabelThatMustNotBeClipped"},"#,
        r#"{"id":"self","fromNode":"b","toNode":"b","fromSide":"right","toSide":"right","color":"1"}"#,
        r#"]}"#,
    );
    let svg = support::decode_svg(&render_fence(source, "jsoncanvas").unwrap().unwrap());
    assert!(svg.contains(r#"id="arrow""#), "{svg}");
    assert!(svg.contains(r##"id="arrow-1""##), "{svg}");
    assert!(svg.contains(r##"fill="#b94149""##), "{svg}");
    assert!(svg.contains(r#"marker-end="url(#arrow)""#), "{svg}");
    assert!(svg.contains(r#"marker-end="url(#arrow-1)""#), "{svg}");
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let vb: Vec<f64> = doc
        .root_element()
        .attribute("viewBox")
        .unwrap()
        .split_whitespace()
        .map(|n| n.parse::<f64>().unwrap())
        .collect();
    assert!(vb[0] + vb[2] > 380.0, "{vb:?}");
}

#[test]
fn calendar_supports_disclosure_tree_source_and_descriptions() {
    let source = concat!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:Test\nBEGIN:VEVENT\n",
        "UID:1\nDTSTAMP:20261201T000000Z\nDTSTART:20261203T090000Z\nDTEND:20261203T103000Z\n",
        "SUMMARY:Design Review\nLOCATION:Room A\nSTATUS:TENTATIVE\nDESCRIPTION:Prepare slides\n",
        "END:VEVENT\nEND:VCALENDAR\n",
    );
    let tree = render_fence(
        source,
        "icalendar preview from=2026-12-01 to=2026-12-10 layout=tree source=full",
    )
    .unwrap()
    .unwrap();
    assert!(tree.contains("<figure class=\"spec-preview\">"), "{tree}");
    assert!(tree.contains("Design Review"), "{tree}");
    assert!(tree.contains("TENTATIVE"), "{tree}");
    assert!(tree.contains("Prepare slides"), "{tree}");
    assert!(tree.contains("<code class=\"language-ics\">"), "{tree}");

    let source_only = render_fence(
        source,
        "icalendar preview from=2026-12-01 to=2026-12-10 layout=source",
    )
    .unwrap()
    .unwrap();
    assert!(
        source_only.contains("<code class=\"language-ics\">"),
        "{source_only}"
    );
    assert!(!source_only.contains("<table"), "{source_only}");
}

#[test]
fn themed_heatmap_uses_sequential_ramp_and_contrasting_labels() {
    let theme = Theme::from_yaml(concat!(
        "colors:\n",
        "  primary: '#0017c1'\n",
        "  surface_subtle: '#e8f1fe'\n",
        "  text: '#1a1a1a'\n",
        "  chart:\n",
        "    - '#0017c1'\n",
        "    - '#197a4b'\n",
        "    - '#c74700'\n",
        "    - '#5109ad'\n",
    ))
    .unwrap();
    let source = concat!(
        "type: heatmap\n",
        "title: Coverage\n",
        "categories: [Low, Mid, High]\n",
        "series:\n",
        "  - Row: [1, 2, 3]\n",
    );
    let svg = render_fence_svg_with_theme(source, "chart", &theme)
        .unwrap()
        .unwrap()
        .svg;
    let upper = svg.to_ascii_uppercase();
    assert!(
        upper.contains("FILL=\"#E8F1FE\""),
        "missing low fill: {svg}"
    );
    assert!(
        upper.contains("FILL=\"#0017C1\""),
        "missing high fill: {svg}"
    );
    for forbidden in ["#706126", "#197A4B", "#C74700", "#5109AD"] {
        assert!(
            !upper.contains(forbidden),
            "heatmap must not use categorical/muddy color {forbidden}: {svg}"
        );
    }
    assert!(
        upper.contains("FILL=\"#1A1A1A\""),
        "missing dark ink for light cells: {svg}"
    );
    assert!(
        upper.contains("FILL=\"#FFF\"") || upper.contains("FILL=\"#FFFFFF\""),
        "missing light ink for dark cells: {svg}"
    );
}

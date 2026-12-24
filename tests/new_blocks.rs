// SPDX-License-Identifier: MIT OR Apache-2.0

mod support;

#[cfg(feature = "diagrams")]
mod charts_and_traces {
    use super::support;
    use sorane_mark::{Theme, render_fence, render_fence_with_theme};

    fn assert_transparent_svg(html: &str, label: &str) {
        support::assert_transparent_svg(html, label);
    }

    #[test]
    fn new_chart_types_render_valid_transparent_svgs_and_respect_theme() {
        let theme = Theme::from_yaml(
            r##"
colors:
  primary: "#125b9a"
  text: "#182230"
  surface_subtle: "#eef2f6"
  chart: ["#125b9a", "#0e9f6e", "#d97706", "#7c3aed"]
"##,
        )
        .unwrap();

        let cases = [
            (
                "waterfall",
                r#"
type: waterfall
title: Cash flow
unit: $
steps:
  - { label: Start, value: 120 }
  - { label: Sales, value: 85 }
  - { label: Costs, value: -45 }
  - { label: Net, value: 0, total: true }
"#,
            ),
            (
                "funnel",
                r#"
type: funnel
title: Activation
stages:
  - { label: Visit, value: 1000 }
  - { label: Signup, value: 320 }
  - { label: Paid, value: 95 }
"#,
            ),
            (
                "sankey",
                r##"
type: sankey
title: Energy flow
nodes:
  - name: Grid
    color: "#125b9a"
  - Compute
  - Cooling
links:
  - { source: Grid, target: Compute, value: 70 }
  - { source: Grid, target: Cooling, value: 30 }
"##,
            ),
            (
                "treemap",
                r#"
type: treemap
title: Storage breakdown
items:
  - name: Media
    children:
      - { name: Video, value: 120 }
      - { name: Audio, value: 45 }
  - { name: Logs, value: 35 }
"#,
            ),
            (
                "sunburst",
                r#"
type: sunburst
title: Taxonomy
items:
  - name: Platform
    children:
      - { name: API, value: 60 }
      - { name: Worker, value: 40 }
  - { name: Client, value: 50 }
"#,
            ),
            (
                "gauge",
                r#"
type: gauge
title: SLO compliance
value: 92.5
min: 0
max: 100
unit: "%"
thresholds: [50, 85]
categories: [Uptime]
"#,
            ),
            (
                "gauge-multi",
                r#"
type: gauge
title: Pool utilization
categories: [CPU, Memory]
series:
  - Primary: [68, 74]
"#,
            ),
            (
                "bullet",
                r#"
type: bullet
title: Quarterly OKRs
bullets:
  - { name: Throughput, value: 240, target: 250, ranges: [150, 220, 300], min: 0, max: 300 }
  - { name: Availability, value: 99.9, target: 99.95, ranges: [95, 99, 100] }
"#,
            ),
            (
                "candlestick",
                r#"
type: candlestick
title: Token rate
candles:
  - { label: Mon, open: 100, high: 112, low: 95, close: 108 }
  - { label: Tue, open: 108, high: 115, low: 102, close: 104 }
"#,
            ),
            (
                "ohlc",
                r#"
type: ohlc
title: Session spread
categories: [D1, D2]
series:
  - Price: [[20, 24, 18, 25], [24, 21, 19, 26]]
"#,
            ),
            (
                "gantt-dates",
                r#"
type: gantt
title: Release train
now: 2026-04-10
tasks:
  - { name: Spec, row: Design, category: Planning, start: "2026-04-01", end: "2026-04-06", progress: 1.0 }
  - { name: Build, row: Core, category: Engineering, start: "2026-04-05", end: "2026-04-18", progress: 0.5 }
  - { name: Launch, row: Release, start: "2026-04-20" }
"#,
            ),
            (
                "gantt-numeric",
                r#"
type: gantt
title: Critical path
tasks:
  - { name: Init, start: 0, end: 12, progress: 0.75 }
  - { name: Verify, start: 12, end: 20 }
"#,
            ),
            (
                "timeline",
                r#"
type: timeline
title: Delivery roadmap
periods:
  - { label: Q1, section: Foundation, events: ["Parser hardening", "Test suite"] }
  - { label: Q2, section: Expansion, events: ["Charts", "OTel waterfall"] }
"#,
            ),
        ];

        for (name, source) in cases {
            let rendered = render_fence(source, "chart")
                .unwrap()
                .unwrap_or_else(|e| panic!("{name} failed: {e}"));
            assert_transparent_svg(&rendered, name);
            let themed = render_fence_with_theme(source, "chart", &theme)
                .unwrap()
                .unwrap_or_else(|e| panic!("{name} themed failed: {e}"));
            let svg = support::decode_svg(&themed).to_ascii_lowercase();
            assert!(
                svg.contains("#125b9a"),
                "{name}: expected theme primary chart color in SVG: {svg}"
            );
            assert!(
                svg.contains("#182230"),
                "{name}: expected theme text color in SVG: {svg}"
            );
        }

        for (name, source) in [
            (
                "standard-column",
                "type: column\ntitle: Quarterly\ny_title: Revenue\ncategories: [Q1, Q2]\nseries:\n  - Sales: [10, 20]\n",
            ),
            (
                "standard-line",
                "type: line\ntitle: Latency\ncategories: [T1, T2]\nseries:\n  - P95: [12, 18]\n",
            ),
            (
                "standard-pie",
                "type: pie\ntitle: Share\ncategories: [A, B]\nseries:\n  - Mix: [60, 40]\n",
            ),
        ] {
            let themed = render_fence_with_theme(source, "chart", &theme)
                .unwrap()
                .unwrap_or_else(|e| panic!("{name} themed failed: {e}"));
            assert_transparent_svg(&themed, name);
            let svg = support::decode_svg(&themed).to_ascii_lowercase();
            assert!(
                svg.contains("#125b9a") && svg.contains("#182230"),
                "{name}: expected theme palette and text color in SVG: {svg}"
            );
        }
    }

    #[test]
    fn new_chart_types_reject_invalid_inputs() {
        let invalid_cases = [
            (
                "sankey cycle",
                "type: sankey\nlinks:\n  - { source: A, target: B, value: 10 }\n  - { source: B, target: A, value: 5 }\n",
            ),
            (
                "inverted ohlc",
                "type: candlestick\ncandles:\n  - { label: Bad, open: 10, high: 9, low: 5, close: 8 }\n",
            ),
            (
                "gantt inverted dates",
                "type: gantt\ntasks:\n  - { name: Bad, start: '2026-05-10', end: '2026-05-01' }\n",
            ),
            (
                "gantt mixed moments",
                "type: gantt\ntasks:\n  - { name: One, start: '2026-05-01', end: '2026-05-05' }\n  - { name: Two, start: 1, end: 2 }\n",
            ),
            ("empty hierarchy", "type: treemap\nitems: []\n"),
            (
                "bad color",
                "type: timeline\nperiods:\n  - { label: Q1, color: 'not-a-color' }\n",
            ),
        ];
        for (name, source) in invalid_cases {
            assert!(
                render_fence(source, "chart").unwrap().is_err(),
                "{name} should fail validation"
            );
        }
    }

    #[cfg(feature = "specifications")]
    #[test]
    fn standalone_gantt_fence_keeps_roadmap_catalog_behavior() {
        let html = render_fence("milestone: Alpha\nstatus: planned\n", "gantt")
            .unwrap()
            .unwrap();
        assert!(html.contains("<caption>Roadmap</caption>"));
        assert!(html.contains("Alpha"));
    }

    #[test]
    fn otel_trace_waterfall_renders_otlp_and_yaml_with_theme_and_layouts() {
        let otlp = r#"{
          "resourceSpans": [
            {
              "resource": {
                "attributes": [{ "key": "service.name", "value": { "stringValue": "edge-proxy" } }]
              },
              "scopeSpans": [{
                "spans": [{
                  "traceId": "0af7651916cd43dd8448eb211c80319c",
                  "spanId": "span-root",
                  "name": "GET /checkout",
                  "kind": 2,
                  "startTimeUnixNano": "1710000000000000000",
                  "endTimeUnixNano": "1710000000150000000",
                  "status": { "code": 1 },
                  "attributes": [{ "key": "http.status_code", "value": { "intValue": "200" } }]
                }]
              }]
            },
            {
              "resource": {
                "attributes": [{ "key": "service.name", "value": { "stringValue": "billing-db" } }]
              },
              "scopeSpans": [{
                "spans": [{
                  "traceId": "0af7651916cd43dd8448eb211c80319c",
                  "spanId": "span-db",
                  "parentSpanId": "span-root",
                  "name": "SELECT invoice",
                  "kind": "SPAN_KIND_CLIENT",
                  "startTimeUnixNano": "1710000000040000000",
                  "endTimeUnixNano": "1710000000125000000",
                  "status": { "code": 2, "message": "lock wait <script>" }
                }]
              }]
            }
          ]
        }"#;

        // Plain otel-trace without preview stays unrendered.
        assert!(render_fence(otlp, "otel-trace").is_none());

        let html = render_fence(otlp, "otel-trace preview alt=\"Checkout trace\"")
            .unwrap()
            .unwrap();
        assert!(html.contains("alt=\"Checkout trace\""));
        assert_transparent_svg(&html, "otel-trace");
        let svg = support::decode_svg(&html);
        assert!(svg.contains("GET /checkout"));
        assert!(svg.contains("[ERR] SELECT invoice"));
        assert!(svg.contains("edge-proxy"));
        assert!(svg.contains("billing-db"));

        let theme = Theme::from_yaml(
            r##"
colors:
  primary: "#1a56db"
  text: "#111827"
  surface_subtle: "#cbd5e1"
  chart: ["#0f766e", "#b45309"]
"##,
        )
        .unwrap();
        let themed_svg = support::decode_svg(
            &render_fence_with_theme(otlp, "otel-trace preview", &theme)
                .unwrap()
                .unwrap(),
        );
        assert!(themed_svg.contains("#1a56db"));
        assert!(themed_svg.contains("#0f766e"));

        let compact = r#"
title: Auth flow
trace_id: trace-abc
spans:
  - { id: s1, service: gateway, name: verify_token, start_ms: 0, duration_ms: 42, status: ok }
  - { id: s2, parent: s1, service: auth-svc, name: check_session, start_ms: 8, duration_ms: 21, attributes: { cache: hit } }
"#;
        let filtered = support::decode_svg(
            &render_fence(compact, "trace-waterfall service=auth-svc")
                .unwrap()
                .unwrap(),
        );
        assert!(filtered.contains("check_session"));
        assert!(!filtered.contains("verify_token"));

        let tree = render_fence(otlp, "otel-trace preview layout=tree source=full")
            .unwrap()
            .unwrap();
        assert!(tree.contains("spec-preview"));
        assert!(tree.contains("lock wait &lt;script&gt;"));
        assert!(!tree.contains("<script>lock wait"));
        assert!(tree.contains("<details class=\"spec-source\">"));

        let tbl = render_fence(compact, "trace-waterfall layout=table")
            .unwrap()
            .unwrap();
        assert!(tbl.contains("<table class=\"sorane-spec\">"));
        assert!(tbl.contains("verify_token"));

        let src = render_fence(compact, "trace-waterfall layout=source")
            .unwrap()
            .unwrap();
        assert!(src.contains("language-yaml"));

        let cycle = "spans:\n  - { id: a, parent: b, name: A, start_ms: 0, duration_ms: 5 }\n  - { id: b, parent: a, name: B, start_ms: 1, duration_ms: 2 }\n";
        assert!(render_fence(cycle, "trace-waterfall").unwrap().is_err());

        let neg = "spans:\n  - { id: a, name: A, start_ms: 0, duration_ms: -1 }\n";
        assert!(render_fence(neg, "trace-waterfall").unwrap().is_err());
    }

    #[test]
    fn diagram_theme_parity_and_precedence() {
        let theme = Theme::from_yaml(
            r##"
colors:
  primary: "#125b9a"
  text: "#182230"
  surface_subtle: "#eef2f6"
  chart: ["#125b9a", "#0e9f6e", "#d97706", "#7c3aed"]
"##,
        )
        .unwrap();
        let empty_theme = Theme::from_yaml(
            r##"
name: empty-surface
colors:
  surface: "#ffffff"
"##,
        )
        .unwrap();

        let flow = "flowchart LR\n  A --> B\n";
        assert_eq!(
            render_fence_with_theme(flow, "mermaid", &empty_theme)
                .unwrap()
                .unwrap(),
            render_fence(flow, "mermaid").unwrap().unwrap()
        );

        let themed_flow = render_fence_with_theme(flow, "mermaid", &theme)
            .unwrap()
            .unwrap();
        assert_transparent_svg(&themed_flow, "themed mermaid flowchart");
        let flow_svg = support::decode_svg(&themed_flow).to_ascii_lowercase();
        assert!(
            flow_svg.contains("#125b9a")
                && flow_svg.contains("#eef2f6")
                && flow_svg.contains("#182230"),
            "themed mermaid flowchart missing expected colors: {flow_svg}"
        );

        let seq = "sequenceDiagram\n  Alice->>Bob: Hello\n";
        let themed_seq = render_fence_with_theme(seq, "mermaid", &theme)
            .unwrap()
            .unwrap();
        assert_transparent_svg(&themed_seq, "themed mermaid sequence");
        let seq_svg = support::decode_svg(&themed_seq).to_ascii_lowercase();
        assert!(
            seq_svg.contains("#125b9a")
                || seq_svg.contains("#eef2f6")
                || seq_svg.contains("#182230"),
            "themed mermaid sequence missing expected colors: {seq_svg}"
        );

        let override_flow = "%%{init: {'themeVariables': {'mainBkg': '#112233', 'nodeBorder': '#445566'}}}%%\nflowchart LR\n  A --> B\n";
        let override_svg = support::decode_svg(
            &render_fence_with_theme(override_flow, "mermaid", &theme)
                .unwrap()
                .unwrap(),
        )
        .to_ascii_lowercase();
        assert!(
            override_svg.contains("#112233") && override_svg.contains("#445566"),
            "explicit Mermaid themeVariables override was lost: {override_svg}"
        );
        assert!(
            override_svg.contains("#182230"),
            "unoverridden theme colors should still apply: {override_svg}"
        );

        let bpmn_xml = concat!(
            r#"<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" "#,
            r#"xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" "#,
            r#"xmlns:dc="http://www.omg.org/spec/DD/20100524/DC" "#,
            r#"xmlns:di="http://www.omg.org/spec/DD/20100524/DI">"#,
            r#"<process id="p"><task id="a" name="A"/><task id="b" name="B"/>"#,
            r#"<sequenceFlow id="f1" sourceRef="a" targetRef="b" name="Go"/></process>"#,
            r#"<bpmndi:BPMNDiagram><bpmndi:BPMNPlane bpmnElement="p">"#,
            r#"<bpmndi:BPMNShape bpmnElement="a"><dc:Bounds x="0" y="30" width="40" height="40"/></bpmndi:BPMNShape>"#,
            r#"<bpmndi:BPMNShape bpmnElement="b"><dc:Bounds x="180" y="30" width="40" height="40"/></bpmndi:BPMNShape>"#,
            r#"<bpmndi:BPMNEdge bpmnElement="f1"><di:waypoint x="40" y="50"/><di:waypoint x="180" y="50"/></bpmndi:BPMNEdge>"#,
            r#"</bpmndi:BPMNPlane></bpmndi:BPMNDiagram></definitions>"#,
        );
        let bpmn_yaml = "process: { id: p1, name: Intake }\nnodes:\n  - { id: start, type: startEvent }\n  - { id: task, type: task, name: Work }\n  - { id: done, type: endEvent }\nflows:\n  - { from: start, to: task }\n  - { from: task, to: done }\n";
        let structurizr = "workspace {\n  model {\n    u = person \"User\"\n    s = softwareSystem \"App\"\n    u -> s \"Uses\"\n  }\n  views {\n    systemContext s {\n      include *\n    }\n  }\n}\n";

        for (lang, src) in [
            ("dot", "digraph { a -> b }"),
            ("d2", "a -> b"),
            ("bpmn", bpmn_xml),
            ("bpmn-yaml", bpmn_yaml),
            ("structurizr", structurizr),
        ] {
            let themed = render_fence_with_theme(src, lang, &theme)
                .unwrap()
                .unwrap_or_else(|e| panic!("{lang} themed failed: {e}"));
            assert_transparent_svg(&themed, lang);
            let svg = support::decode_svg(&themed).to_ascii_lowercase();
            assert!(
                svg.contains("#125b9a") || svg.contains("#eef2f6") || svg.contains("#182230"),
                "{lang}: expected theme color in SVG: {svg}"
            );
        }
    }

    #[test]
    fn universal_captions_and_source_disclosure() {
        let mermaid = render_fence(
            "flowchart LR\n  A --> B\n",
            "mermaid caption=\"Flow\" source=full",
        )
        .unwrap()
        .unwrap();
        assert!(mermaid.contains("<figcaption>Flow</figcaption>"));
        assert!(
            mermaid.contains("<details class=\"spec-source\"><summary>Original Mermaid</summary>")
        );

        let chart = render_fence(
            "type: column\ncategories: [One]\nseries:\n  - A: [1]\n",
            "chart caption=\"Metrics\" source=full",
        )
        .unwrap()
        .unwrap();
        assert!(chart.contains("<figcaption>Metrics</figcaption>"));
        assert!(chart.contains("<details class=\"spec-source\"><summary>Original chart</summary>"));

        let dot = render_fence("digraph { a -> b }", "dot caption=\"Topology\" source=full")
            .unwrap()
            .unwrap();
        assert!(dot.contains("<figcaption>Topology</figcaption>"));
        assert!(dot.contains("<details class=\"spec-source\"><summary>Original DOT</summary>"));

        let dbml = render_fence(
            "Table users {\n  id integer [pk]\n}\n",
            "dbml table=users source=full",
        )
        .unwrap()
        .unwrap();
        assert!(dbml.contains("<details class=\"spec-source\"><summary>Original DBML</summary>"));

        let trace = render_fence(
            "spans:\n  - { id: s1, service: api, name: call, start_ms: 0, duration_ms: 10 }\n",
            "otel-trace preview source=full",
        )
        .unwrap()
        .unwrap();
        assert_eq!(trace.matches("<details class=\"spec-source\">").count(), 1);
    }

    #[test]
    fn advanced_chart_types_render_valid_transparent_svgs_and_respect_theme() {
        let theme = Theme::from_yaml(
            r##"
colors:
  primary: "#125b9a"
  text: "#182230"
  surface_subtle: "#eef2f6"
  chart: ["#125b9a", "#0e9f6e", "#d97706", "#7c3aed"]
"##,
        )
        .unwrap();

        let cases = [
            (
                "calendar",
                r#"
type: calendar
title: Daily Deploys
days:
  - { date: "2026-01-05", value: 2 }
  - { date: "2026-01-12", value: 5 }
  - { date: "2026-02-02", value: 9 }
"#,
            ),
            (
                "stat",
                r#"
type: stat
title: Service KPIs
columns: 2
sparkline_type: bar
items:
  - { label: Latency, value: 42, unit: ms, delta: -8.5, delta_label: "vs last week", sparkline: [55, 50, 46, 42] }
  - { label: Availability, value_text: "99.99%", delta: 0.02, sparkline: [99.9, 99.95, 99.99] }
"#,
            ),
            (
                "kpi",
                r#"
type: kpi
cards:
  - { label: Throughput, value: 1200, unit: " req/s" }
"#,
            ),
            (
                "chord",
                r#"
type: chord
title: Service Mesh
link_gradient: true
link_opacity: 0.6
nodes: [Gateway, Auth, Billing]
links:
  - { source: Gateway, target: Auth, value: 40 }
  - { source: Auth, target: Gateway, value: 15 }
  - { source: Gateway, target: Billing, value: 25 }
"#,
            ),
            (
                "tree-orthogonal",
                r#"
type: tree
title: Component Tree
orient: LR
layout: orthogonal
edge_shape: polyline
items:
  - name: Root
    children:
      - name: Ingress
        children:
          - { name: HTTP }
          - { name: gRPC }
      - { name: Worker }
"#,
            ),
            (
                "tree-radial",
                r#"
type: tree
layout: radial
items:
  - name: Core
    children:
      - { name: Auth, value: 10 }
      - { name: Billing, value: 20 }
"#,
            ),
            (
                "graph",
                r#"
type: graph
title: Dependency Graph
layout: circular
categories: [Service, Store]
nodes:
  - { name: API, category: 0, value: 20 }
  - { name: Cache, category: 1, value: 15 }
links:
  - { source: API, target: Cache, value: 5 }
  - { source: API, target: Queue }
"#,
            ),
            (
                "polar-bar",
                r#"
type: polar-bar
title: Latency by Region
categories: [APAC, EMEA, NA]
series:
  - P95: [32, 48, 29]
"#,
            ),
            (
                "stacked-radial-bar",
                r#"
type: stacked-radial-bar
title: Quota Usage
round_cap: true
categories: [CPU, Mem, Disk]
series:
  - System: [20, 35, 15]
  - Workloads: [45, 40, 55]
"#,
            ),
            (
                "parallel",
                r#"
type: parallel
title: Instance Benchmarks
categories: [vCPU, RAM, IOPS, Price]
series:
  - Small: [2, 4, 1500, 12]
  - Large: [8, 32, 6000, 64]
"#,
            ),
            (
                "theme-river",
                r#"
type: theme-river
title: Traffic Channels
categories: ["Q1", "Q2", "Q3", "Q4"]
series:
  - Web: [40, 55, 70, 65]
  - Mobile: [25, 35, 50, 80]
"#,
            ),
            (
                "streamgraph",
                r#"
type: streamgraph
categories: [T1, T2, T3]
series:
  - Events: [10, 20, 15]
  - Alerts: [4, 2, 6]
"#,
            ),
            (
                "wordcloud",
                r#"
type: wordcloud
title: Stack Keywords
seed: 42
words:
  - { name: Rust, value: 95, category: Language }
  - { name: WebAssembly, value: 78, category: Runtime }
  - { name: SVG, value: 64, category: Output }
"#,
            ),
        ];

        for (name, source) in cases {
            let rendered = render_fence(source, "chart")
                .unwrap()
                .unwrap_or_else(|e| panic!("{name} failed: {e}"));
            assert_transparent_svg(&rendered, name);
            let themed = render_fence_with_theme(source, "chart", &theme)
                .unwrap()
                .unwrap_or_else(|e| panic!("{name} themed failed: {e}"));
            assert_transparent_svg(&themed, &format!("{name} themed"));
            let svg = support::decode_svg(&themed).to_ascii_lowercase();
            assert!(
                svg.contains("#125b9a") || svg.contains("#eef2f6") || svg.contains("#182230"),
                "{name}: expected theme colors in SVG: {svg}"
            );
        }
    }

    #[test]
    fn advanced_chart_types_reject_invalid_inputs() {
        let invalid_cases = [
            (
                "calendar invalid date",
                "type: calendar\ndays:\n  - { date: '2026-02-30', value: 1 }\n",
            ),
            (
                "calendar inverted date range",
                "type: calendar\nstart_date: '2026-06-01'\nend_date: '2026-05-01'\ndays:\n  - { date: '2026-05-15', value: 2 }\n",
            ),
            (
                "calendar range exceeds 5 years",
                "type: calendar\nstart_date: '2020-01-01'\nend_date: '2026-01-01'\ndays:\n  - { date: '2023-01-01', value: 1 }\n",
            ),
            ("stat empty", "type: stat\nitems: []\n"),
            (
                "stat columns out of range",
                "type: stat\ncolumns: 9\nitems:\n  - { label: RPS, value: 10 }\n",
            ),
            (
                "stat missing value and value_text",
                "type: stat\nitems:\n  - { label: Broken }\n",
            ),
            (
                "chord self loop",
                "type: chord\nlinks:\n  - { source: A, target: A, value: 10 }\n",
            ),
            (
                "chord zero link value",
                "type: chord\nlinks:\n  - { source: A, target: B, value: 0 }\n",
            ),
            (
                "tree invalid orient",
                "type: tree\norient: DIAGONAL\nitems:\n  - { name: Root }\n",
            ),
            (
                "graph negative weight",
                "type: graph\nlinks:\n  - { source: A, target: B, value: -1 }\n",
            ),
            (
                "graph out of range category",
                "type: graph\ncategories: [One]\nnodes:\n  - { name: A, category: 2 }\n",
            ),
            (
                "polar invalid category_axis",
                "type: polar\ncategory_axis: diagonal\ncategories: [A]\nseries:\n  - S: [1]\n",
            ),
            (
                "parallel too few dimensions",
                "type: parallel\ncategories: [OnlyOne]\nseries:\n  - Row: [1]\n",
            ),
            (
                "theme-river negative value",
                "type: theme-river\ncategories: [T1, T2]\nseries:\n  - S: [5, -1]\n",
            ),
            (
                "wordcloud non-positive weight",
                "type: wordcloud\nwords:\n  - { name: Zero, value: 0 }\n",
            ),
        ];
        for (name, source) in invalid_cases {
            assert!(
                render_fence(source, "chart").unwrap().is_err(),
                "{name} should fail validation"
            );
        }
    }

    #[test]
    fn source_format_diagrams_transpile_and_preserve_existing_fences() {
        let theme = Theme::from_yaml(
            r##"
colors:
  primary: "#125b9a"
  text: "#182230"
  surface_subtle: "#eef2f6"
  chart: ["#125b9a", "#0e9f6e"]
"##,
        )
        .unwrap();

        let cargo_meta = r#"{
          "packages": [
            { "name": "app", "version": "0.1.0", "id": "app 0.1.0" },
            { "name": "core", "version": "0.2.0", "id": "core 0.2.0" }
          ],
          "workspace_members": ["app 0.1.0"],
          "resolve": {
            "root": "app 0.1.0",
            "nodes": [
              { "id": "app 0.1.0", "deps": [{ "name": "core", "pkg": "core 0.2.0" }] },
              { "id": "core 0.2.0", "deps": [] }
            ]
          }
        }"#;
        let go_mod = "example.com/app@v1.0.0 github.com/pkg/errors@v0.9.1\n";
        let pkg_lock = r#"{
          "name": "web-app",
          "version": "1.0.0",
          "lockfileVersion": 3,
          "packages": {
            "": { "name": "web-app", "version": "1.0.0", "dependencies": { "tiny": "^1.0.0" } },
            "node_modules/tiny": { "version": "1.0.0" }
          }
        }"#;
        let sql_ddl = "CREATE TABLE orgs (id INT PRIMARY KEY, name TEXT);\nCREATE TABLE repos (id INT PRIMARY KEY, org_id INT REFERENCES orgs(id));\n";
        let openapi_json = r#"{"openapi":"3.0.3","paths":{"/orders":{"get":{"responses":{"200":{"description":"OK"}}}}},"components":{"schemas":{"Order":{"type":"object","properties":{"id":{"type":"string"},"total":{"type":"number"}}}}}}"#;
        let openapi_yaml = "openapi: '3.0.3'\ncomponents:\n  schemas:\n    User:\n      type: object\n      properties:\n        id:\n          type: string\n        email:\n          type: string\n";
        let json_schema_json = r#"{"$schema":"https://json-schema.org/draft/2020-12/schema","type":"object","properties":{"host":{"type":"string"},"port":{"type":"integer"}}}"#;
        let json_schema_yaml =
            "type: object\nproperties:\n  name:\n    type: string\n  enabled:\n    type: boolean\n";
        let markdown_doc =
            "# System Architecture\n## Ingestion\n- Queue\n- Parser\n## Storage\n- Ledger\n";
        let json_doc = r#"{"service":{"name":"mark","features":["charts","diagrams"]}}"#;

        let diagram_cases = [
            (cargo_meta, "cargo-metadata", "Original Cargo metadata"),
            (go_mod, "go-mod-graph", "Original Go module graph"),
            (pkg_lock, "package-lock", "Original package-lock.json"),
            (sql_ddl, "sql-ddl diagram", "Original SQL DDL"),
            (openapi_json, "openapi diagram", "Original OpenAPI"),
            (openapi_yaml, "openapi diagram", "Original OpenAPI"),
            (
                json_schema_json,
                "json-schema diagram",
                "Original JSON Schema",
            ),
            (
                json_schema_yaml,
                "json-schema diagram",
                "Original JSON Schema",
            ),
            (
                markdown_doc,
                "markdown-outline",
                "Original Markdown outline",
            ),
            (markdown_doc, "markdown diagram", "Original Markdown"),
            (markdown_doc, "md diagram", "Original Markdown"),
            (json_doc, "json-mindmap", "Original JSON"),
            (json_doc, "json diagram", "Original JSON"),
        ];

        for (src, info, expected_summary) in diagram_cases {
            let rendered = render_fence(src, info)
                .unwrap_or_else(|| panic!("{info} returned None"))
                .unwrap_or_else(|e| panic!("{info} failed: {e}"));
            assert_transparent_svg(&rendered, info);

            let with_meta = format!("{info} caption=\"Diagram\" source=full");
            let disclosed = render_fence(src, &with_meta).unwrap().unwrap();
            assert!(
                disclosed.contains("<figcaption>Diagram</figcaption>"),
                "{info}"
            );
            assert!(
                disclosed.contains(&format!("<summary>{expected_summary}</summary>")),
                "{info}: missing expected summary {expected_summary} in {disclosed}"
            );

            let themed = render_fence_with_theme(src, info, &theme)
                .unwrap()
                .unwrap_or_else(|e| panic!("{info} themed failed: {e}"));
            assert_transparent_svg(&themed, &format!("{info} themed"));
            let svg = support::decode_svg(&themed).to_ascii_lowercase();
            assert!(
                svg.contains("#125b9a") || svg.contains("#eef2f6") || svg.contains("#182230"),
                "{info}: expected theme colors in SVG: {svg}"
            );
        }

        // Preserve existing non-diagram behavior for shared fence languages.
        assert!(render_fence(json_doc, "json").is_none());
        assert!(render_fence(markdown_doc, "markdown").is_none());
        assert!(render_fence(markdown_doc, "md").is_none());

        let json_preview = render_fence(json_doc, "json preview").unwrap().unwrap();
        assert!(!json_preview.contains("data:image/svg+xml"));

        #[cfg(feature = "specifications")]
        {
            for (src, lang) in [
                (sql_ddl, "sql-ddl"),
                (openapi_json, "openapi"),
                (json_schema_json, "json-schema"),
            ] {
                let spec_html = render_fence(src, lang).unwrap().unwrap();
                assert!(
                    !spec_html.contains("data:image/svg+xml"),
                    "bare {lang} should keep rendering HTML table preview"
                );
            }
        }
    }

    #[test]
    fn structured_packet_and_bitfield_render_themed_transparent_svgs() {
        let theme = Theme::from_yaml(
            r##"
colors:
  primary: "#125b9a"
  text: "#182230"
  surface_subtle: "#eef2f6"
  chart: ["#125b9a", "#0e9f6e"]
"##,
        )
        .unwrap();

        let yaml_packet = r#"
title: IPv4 Header Prefix
bits: 32
fields:
  - { name: Version, bits: 4, note: "Always 4" }
  - { name: IHL, bits: 4 }
  - { name: DSCP, range: "8-13" }
  - { name: ECN, start: 14, end: 15 }
  - { name: Total Length, bits: 16 }
  - { name: Payload Preview, bits: 16, color: slate }
"#;
        let compact_bitfield = r#"
packet-beta
title Control Register
bits 16
msb true
0: "EN"
1-3: "MODE"
4-7: "IRQ"
+8: "STATUS"
"#;
        let rfc_ascii = concat!(
            " 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5\n",
            "+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+\n",
            "|   Type    |Code   | Checksum  |\n",
            "+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+\n",
        );

        for (lang, src) in [
            ("packet", yaml_packet),
            ("bitfield", compact_bitfield),
            ("packet", rfc_ascii),
        ] {
            let html = render_fence(src, lang).unwrap().unwrap();
            assert_transparent_svg(&html, lang);

            let meta = render_fence(src, &format!("{lang} caption=\"Layout\" source=full"))
                .unwrap()
                .unwrap();
            assert!(meta.contains("<figcaption>Layout</figcaption>"));
            assert!(meta.contains("Original "));

            let themed = render_fence_with_theme(src, lang, &theme).unwrap().unwrap();
            assert_transparent_svg(&themed, &format!("{lang} themed"));
            let svg = support::decode_svg(&themed).to_ascii_lowercase();
            if src == yaml_packet {
                assert!(svg.contains("#475569"), "Docs slate color: {svg}");
            }
            assert!(
                svg.contains("#125b9a") && svg.contains("#eef2f6") && svg.contains("#182230"),
                "{lang}: expected full theme parity in packet SVG: {svg}"
            );
        }

        let invalid = [
            ("overlap", "0-7: A\n4-11: B\n"),
            ("zero bits", "fields:\n  - { name: Bad, bits: 0 }\n"),
            ("inverted range", "7-3: Backwards\n"),
            ("bad width", "bits 128\n0-7: Byte\n"),
            ("empty label", "fields:\n  - { name: '  ', bits: 4 }\n"),
        ];
        for (name, src) in invalid {
            assert!(
                render_fence(src, "packet").unwrap().is_err(),
                "packet {name} should fail"
            );
        }
    }
}

#[cfg(feature = "specifications")]
mod security_and_http_specs {
    use sorane_mark::render_fence;

    #[test]
    fn sarif_preview_renders_findings_rules_filters_and_layouts() {
        let sarif = r#"{
          "version": "2.1.0",
          "runs": [{
            "tool": {
              "driver": {
                "name": "Semgrep",
                "version": "1.64.0",
                "rules": [
                  {
                    "id": "RUST-001",
                    "name": "UnsafeCommand",
                    "defaultConfiguration": { "level": "error" },
                    "shortDescription": { "text": "Command injection risk <script>" },
                    "helpUri": "https://example.org/rules/RUST-001"
                  },
                  {
                    "id": "RUST-002",
                    "name": "WeakHash",
                    "defaultConfiguration": { "level": "note" }
                  }
                ]
              }
            },
            "results": [
              {
                "ruleIndex": 0,
                "message": { "text": "Untrusted arg passed to shell" },
                "locations": [{
                  "physicalLocation": {
                    "artifactLocation": { "uri": "src/main.rs" },
                    "region": {
                      "startLine": 42,
                      "startColumn": 9,
                      "snippet": { "text": "Command::new(\"sh\")" }
                    }
                  }
                }]
              },
              {
                "ruleId": "RUST-002",
                "suppressions": [{ "kind": "inSource" }],
                "message": { "text": "MD5 checksum used" }
              }
            ]
          }]
        }"#;

        assert!(render_fence(sarif, "sarif").is_none());

        let tree = render_fence(sarif, "sarif preview view=all source=full")
            .unwrap()
            .unwrap();
        assert!(tree.contains("Semgrep 1.64.0"));
        assert!(tree.contains("RUST-001"));
        assert!(tree.contains("src/main.rs:42:9"));
        assert!(tree.contains("note [suppressed]"));
        assert!(tree.contains("Command injection risk &lt;script&gt;"));
        assert!(!tree.contains("<script>"));
        assert!(tree.contains("<details class=\"spec-source\">"));

        let filtered = render_fence(sarif, "sarif preview level=error layout=table")
            .unwrap()
            .unwrap();
        assert!(filtered.contains("Untrusted arg"));
        assert!(!filtered.contains("MD5 checksum"));

        let json_src = render_fence(sarif, "sarif preview layout=json")
            .unwrap()
            .unwrap();
        assert!(json_src.contains("language-json"));

        assert!(
            render_fence(r#"{"version":"2.0.0","runs":[{}]}"#, "sarif preview")
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn spdx_preview_renders_packages_files_purls_and_relationships() {
        let spdx = r#"{
          "spdxVersion": "SPDX-2.3",
          "dataLicense": "CC0-1.0",
          "SPDXID": "SPDXRef-DOCUMENT",
          "name": "sorane-gateway",
          "creationInfo": {
            "created": "2026-04-01T00:00:00Z",
            "creators": ["Tool: syft-1.0"]
          },
          "packages": [
            {
              "name": "tokio",
              "SPDXID": "SPDXRef-tokio",
              "versionInfo": "1.39.0",
              "licenseConcluded": "MIT",
              "licenseDeclared": "MIT",
              "supplier": "Organization: Tokio Contributors",
              "externalRefs": [
                { "referenceCategory": "PACKAGE-MANAGER", "referenceType": "purl", "referenceLocator": "pkg:cargo/tokio@1.39.0" }
              ]
            },
            {
              "name": "gateway",
              "SPDXID": "SPDXRef-gateway",
              "versionInfo": "0.1.0",
              "licenseConcluded": "Apache-2.0"
            }
          ],
          "files": [
            {
              "fileName": "src/main.rs",
              "SPDXID": "SPDXRef-main",
              "licenseConcluded": "Apache-2.0",
              "checksums": [{ "algorithm": "SHA256", "checksumValue": "abcd" }]
            }
          ],
          "relationships": [
            {
              "spdxElementId": "SPDXRef-gateway",
              "relationshipType": "DEPENDS_ON",
              "relatedSpdxElement": "SPDXRef-tokio"
            }
          ]
        }"#;

        let html = render_fence(spdx, "spdx preview source=full")
            .unwrap()
            .unwrap();
        assert!(html.contains("pkg:cargo/tokio@1.39.0"));
        assert!(html.contains("gateway 0.1.0 (SPDXRef-gateway)"));
        assert!(html.contains("tokio 1.39.0 (SPDXRef-tokio)"));
        assert!(html.contains("SHA256: abcd"));
        assert!(html.contains("Original JSON"));

        let pkgs_only = render_fence(spdx, "spdx preview view=packages layout=table")
            .unwrap()
            .unwrap();
        assert!(pkgs_only.contains("tokio"));
        assert!(!pkgs_only.contains("DEPENDS_ON"));

        let dup_id = spdx.replace("SPDXRef-gateway", "SPDXRef-tokio");
        assert!(render_fence(&dup_id, "spdx preview").unwrap().is_err());
    }

    #[test]
    fn vex_preview_renders_statements_products_and_filters() {
        let vex = r#"{
          "@context": "https://openvex.dev/ns/v0.2.0",
          "@id": "https://example.org/vex/1",
          "author": "Security Team",
          "timestamp": "2026-04-02T12:00:00Z",
          "version": 1,
          "statements": [
            {
              "vulnerability": { "name": "CVE-2026-0001", "aliases": ["GHSA-1111-2222-3333"] },
              "products": [{
                "@id": "pkg:oci/app@1.2",
                "subcomponents": [{ "@id": "pkg:cargo/openssl@0.10" }]
              }],
              "status": "not_affected",
              "justification": "vulnerable_code_not_in_execute_path",
              "impact_statement": "Unused helper module"
            },
            {
              "vulnerability": { "name": "CVE-2026-0002" },
              "products": [{ "@id": "pkg:oci/app@1.2" }],
              "status": "fixed",
              "action_statement": "Upgraded dependency to 2.0.1"
            }
          ]
        }"#;

        let tree = render_fence(vex, "vex preview layout=tree")
            .unwrap()
            .unwrap();
        assert!(tree.contains("CVE-2026-0001"));
        assert!(tree.contains("pkg:oci/app@1.2 [pkg:cargo/openssl@0.10]"));
        assert!(tree.contains("vulnerable_code_not_in_execute_path"));
        assert!(tree.contains("Upgraded dependency to 2.0.1"));

        let filtered = render_fence(vex, "vex preview status=fixed layout=table")
            .unwrap()
            .unwrap();
        assert!(filtered.contains("CVE-2026-0002"));
        assert!(!filtered.contains("CVE-2026-0001"));

        assert!(
            render_fence(vex.replace("fixed", "bogus").as_str(), "vex preview")
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn har_and_http_exchange_previews_handle_har_yaml_and_raw_http() {
        let har = r#"{
          "log": {
            "creator": { "name": "DevTools", "version": "120" },
            "entries": [
              {
                "time": 42.5,
                "request": {
                  "method": "POST",
                  "url": "https://api.example.org/items",
                  "headers": [{ "name": "Content-Type", "value": "application/json" }],
                  "postData": { "text": "{\"name\":\"widget\"}" }
                },
                "response": {
                  "status": 201,
                  "statusText": "Created",
                  "headers": [{ "name": "Location", "value": "/items/9" }],
                  "content": { "text": "{\"id\":9}" }
                }
              },
              {
                "time": 12.0,
                "request": {
                  "method": "GET",
                  "url": "https://api.example.org/missing"
                },
                "response": {
                  "status": 404,
                  "statusText": "Not Found"
                }
              }
            ]
          }
        }"#;

        let har_html = render_fence(har, "har preview status=2xx headers=true")
            .unwrap()
            .unwrap();
        assert!(har_html.contains("POST https://api.example.org/items"));
        assert!(har_html.contains("201 Created"));
        assert!(!har_html.contains("GET https://api.example.org/missing"));

        let no_headers = render_fence(har, "har preview headers=false layout=table")
            .unwrap()
            .unwrap();
        assert!(!no_headers.contains("Request headers"));
        assert!(no_headers.contains("404 Not Found"));

        let raw_http = format!(
            "POST /v1/orders HTTP/1.1\nHost: api.example.org\nContent-Type: application/json\n\n{{\"note\":\"<img src=x onerror=1>\",\"pad\":\"{}\"}}\n\nHTTP/1.1 202 Accepted\nContent-Type: application/json\n\n{{\"queued\":true}}\n",
            "x".repeat(700)
        );
        let raw_html = render_fence(&raw_http, "http-exchange preview source=full")
            .unwrap()
            .unwrap();
        assert!(raw_html.contains("POST /v1/orders"));
        assert!(raw_html.contains("202 Accepted"));
        assert!(raw_html.contains("Original HTTP"));
        assert!(raw_html.contains("language-http"));
        assert!(raw_html.contains("&lt;img src=x onerror=1&gt;"));
        assert!(!raw_html.contains("<img src=x"));
        assert!(raw_html.contains('…'));

        let yaml_ex = r#"
title: Health check
request:
  method: GET
  path: /healthz
response:
  status: 200
  status_text: OK
  body: "ok"
duration_ms: 3.4
"#;
        let yaml_html = render_fence(yaml_ex, "http-exchange preview layout=table")
            .unwrap()
            .unwrap();
        assert!(yaml_html.contains("GET /healthz"));
        assert!(yaml_html.contains("3.4 ms"));
    }

    #[test]
    fn jwt_and_jwks_previews_handle_claims_warnings_and_redaction() {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

        let hdr = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","typ":"JWT","kid":"k1"}"#);
        let pld = URL_SAFE_NO_PAD.encode(
            br#"{"sub":"user-42","email":"alice@example.org","iat":1704067200,"exp":1704070800}"#,
        );
        let compact = format!("Bearer {hdr}.{pld}.c2ln");

        let html = render_fence(&compact, "jwt preview redact=email source=full")
            .unwrap()
            .unwrap();
        assert!(html.contains("Unverified (static inspection only)"));
        assert!(html.contains("HS256"));
        assert!(html.contains("2024-01-01 00:00:00 UTC"));
        assert!(html.contains("1h"));
        assert!(html.contains("&lt;redacted&gt;"));
        assert!(!html.contains("alice@example.org"));
        assert!(html.contains("<details class=\"spec-source\"><summary>Original JWT</summary>"));

        let unsigned_hdr =
            URL_SAFE_NO_PAD.encode(br#"{"alg":"none","jku":"https://evil.test/jwks"}"#);
        let unsigned_pld = URL_SAFE_NO_PAD.encode(br#"{"sub":"anon"}"#);
        let warn_html = render_fence(&format!("{unsigned_hdr}.{unsigned_pld}."), "jwt preview")
            .unwrap()
            .unwrap();
        assert!(warn_html.contains("none"));
        assert!(warn_html.contains("jku"));
        assert!(warn_html.contains("missing expiration"));

        let rsa_n = URL_SAFE_NO_PAD.encode(vec![1u8; 256]);
        let jwks = format!(
            r#"{{
              "keys": [
                {{ "kty": "RSA", "kid": "rsa-1", "use": "sig", "alg": "RS256", "n": "{rsa_n}", "e": "AQAB" }},
                {{ "kty": "EC", "kid": "ec-priv", "crv": "P-256", "x": "abc", "y": "def", "d": "SECRET_EC_PRIVATE_KEY_VALUE" }}
              ]
            }}"#
        );
        let jwks_html = render_fence(&jwks, "jwks preview layout=table")
            .unwrap()
            .unwrap();
        assert!(jwks_html.contains("2048-bit RSA"));
        assert!(jwks_html.contains("Curve P-256"));
        assert!(jwks_html.contains("Present (redacted)"));
        assert!(!jwks_html.contains("SECRET_EC_PRIVATE_KEY_VALUE"));

        let filtered = render_fence(&jwks, "jwks preview kty=RSA")
            .unwrap()
            .unwrap();
        assert!(filtered.contains("rsa-1"));
        assert!(!filtered.contains("Curve P-256"));
    }

    #[test]
    fn jwt_and_jwks_support_rfc9964_pqc_algorithms_and_redact_akp_priv() {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

        let hdr = URL_SAFE_NO_PAD.encode(br#"{"alg":"ML-DSA-65","typ":"JWT","kid":"pq-1"}"#);
        let pld = URL_SAFE_NO_PAD.encode(br#"{"sub":"svc-pqc","iat":1760000000,"exp":1760003600}"#);
        let sig = URL_SAFE_NO_PAD.encode(vec![0xAAu8; 64]);
        let jwt_html = render_fence(&format!("{hdr}.{pld}.{sig}"), "jwt preview")
            .unwrap()
            .unwrap();
        assert!(jwt_html.contains("ML-DSA-65"));
        assert!(jwt_html.contains("Post-quantum ML-DSA-65 (FIPS 204 / RFC 9964, NIST Level 3)"));

        let pub_b64 = URL_SAFE_NO_PAD.encode(vec![0x11u8; 1952]);
        let jwks = format!(
            r#"{{
              "keys": [
                {{
                  "kty": "AKP",
                  "kid": "pq-sig-1",
                  "alg": "ML-DSA-65",
                  "use": "sig",
                  "pub": "{pub_b64}",
                  "priv": "SECRET_ML_DSA_SEED_MUST_NOT_LEAK"
                }},
                {{
                  "kty": "AKP",
                  "kid": "pq-no-alg",
                  "pub": "{pub_b64}"
                }}
              ]
            }}"#
        );
        let jwks_html = render_fence(&jwks, "jwks preview layout=table source=full")
            .unwrap()
            .unwrap();
        assert!(jwks_html.contains("1952-byte public key"));
        assert!(jwks_html.contains("Post-quantum ML-DSA-65 (FIPS 204 / RFC 9964, NIST Level 3)"));
        assert!(jwks_html.contains("Private/symmetric parameters redacted (priv)"));
        assert!(jwks_html.contains("AKP key is missing required 'alg' parameter (RFC 9964)"));
        assert!(!jwks_html.contains("SECRET_ML_DSA_SEED_MUST_NOT_LEAK"));
    }

    #[test]
    fn cron_preview_parses_schedules_and_computes_deterministic_utc_runs() {
        let crontab = concat!(
            "CRON_TZ=UTC\n",
            "*/15 * * * * /usr/local/bin/poll\n",
            "0 */6 * * * /usr/local/bin/sync\n",
            "@daily /usr/local/bin/rotate\n",
            "@weekly /usr/local/bin/compact\n",
            "@monthly /usr/local/bin/bill\n",
            "@yearly /usr/local/bin/archive\n",
            "30 8 * * 1-5 /usr/local/bin/standup\n",
            "0 10 * * 0,6 /usr/local/bin/backup\n",
            "@reboot /usr/local/bin/boot\n",
            "0 0 31 2 * /usr/local/bin/never\n",
        );
        let html = render_fence(
            crontab,
            "cron preview from=2026-01-01T00:00 count=2 source=full",
        )
        .unwrap()
        .unwrap();
        assert!(html.contains("Every 15 minutes"));
        assert!(html.contains("Every 6 hours"));
        assert!(html.contains("Daily at 00:00"));
        assert!(html.contains("Weekly on Sunday at 00:00"));
        assert!(html.contains("Monthly on day 1 at 00:00"));
        assert!(html.contains("Yearly on Jan 1 at 00:00"));
        assert!(html.contains("Weekdays at 08:30"));
        assert!(html.contains("Weekends at 10:00"));
        assert!(html.contains("2026-01-01 00:00:00 UTC"));
        assert!(html.contains("2026-01-01 00:15:00 UTC"));
        assert!(html.contains("No matching UTC occurrences within 4 years"));
        assert!(html.contains("Original crontab"));

        let yaml_cron = "timezone: Asia/Tokyo\njobs:\n  - name: sync\n    schedule: '30 4 * * 1'\n    command: sync.sh\n";
        let yaml_html = render_fence(yaml_cron, "crontab preview layout=table")
            .unwrap()
            .unwrap();
        assert!(yaml_html.contains("Asia/Tokyo"));
        assert!(yaml_html.contains("Weekly on Monday at 04:30"));
        assert!(yaml_html.contains("sync.sh"));

        assert!(
            render_fence("99 * * * * bad", "cron preview")
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn dotenv_ini_and_properties_mask_secrets_by_default() {
        let env_src = concat!(
            "# App config\n",
            "export API_TOKEN=\"MY_SUPER_SECRET_TOKEN\"\n",
            "DATABASE_URL=postgres://svc:DB_PASSWORD_SECRET@db.internal:5432/app\n",
            "APP_ENV=production # inline comment\n",
        );
        let masked = render_fence(env_src, "dotenv preview").unwrap().unwrap();
        assert!(masked.contains("APP_ENV"));
        assert!(masked.contains("production"));
        assert!(!masked.contains("MY_SUPER_SECRET_TOKEN"));
        assert!(!masked.contains("DB_PASSWORD_SECRET"));
        assert!(masked.contains("postgres://svc:********@db.internal:5432/app"));

        let masked_disclosed = render_fence(env_src, "dotenv preview source=full")
            .unwrap()
            .unwrap();
        let masked_table = masked_disclosed
            .split("<details class=\"spec-source\">")
            .next()
            .unwrap();
        assert!(!masked_table.contains("MY_SUPER_SECRET_TOKEN"));
        assert!(masked_disclosed.contains("Original .env"));

        let unmasked = render_fence(env_src, "env preview mask=false prefix=APP_")
            .unwrap()
            .unwrap();
        assert!(unmasked.contains("production"));
        assert!(!unmasked.contains("API_TOKEN"));

        let ini_src = "[server]\nhost = 127.0.0.1\n\n[auth]\nclient_secret = INI_SECRET_VAL\n";
        let ini_html = render_fence(ini_src, "ini preview").unwrap().unwrap();
        assert!(ini_html.contains("127.0.0.1"));
        assert!(!ini_html.contains("INI_SECRET_VAL"));

        let props_src =
            "! Java config\napp.title = Hello \\\n  World \\u0021\ndb.password: PROP_SECRET_PW\n";
        let props_html = render_fence(props_src, "properties preview")
            .unwrap()
            .unwrap();
        assert!(props_html.contains("Hello World !"));
        assert!(!props_html.contains("PROP_SECRET_PW"));
    }

    #[test]
    fn prometheus_and_openmetrics_previews_parse_families_and_samples() {
        let prom = concat!(
            "# HELP http_requests_total Total HTTP requests\n",
            "# TYPE http_requests_total counter\n",
            "http_requests_total{method=\"GET\",status=\"200\"} 1024 1704067200 # {trace_id=\"abc\"} 1.0\n",
            "# TYPE request_latency_seconds histogram\n",
            "request_latency_seconds_bucket{le=\"0.1\"} 4\n",
            "request_latency_seconds_bucket{le=\"+Inf\"} 5\n",
            "request_latency_seconds_sum 1.25\n",
            "request_latency_seconds_count 5\n",
            "# TYPE legacy_metric untyped\n",
            "legacy_metric 7\n",
            "# EOF\n",
        );
        let html = render_fence(
            prom,
            "openmetrics preview metric=http_requests_total source=full",
        )
        .unwrap()
        .unwrap();
        let preview_tables = html
            .split("<details class=\"spec-source\">")
            .next()
            .unwrap();
        assert!(preview_tables.contains("http_requests_total"));
        assert!(preview_tables.contains("method=GET, status=200"));
        assert!(preview_tables.contains("1024"));
        assert!(!preview_tables.contains("request_latency_seconds"));
        assert!(!preview_tables.contains("legacy_metric"));
        assert!(html.contains("Original metrics"));

        let hist = render_fence(prom, "prometheus preview type=histogram")
            .unwrap()
            .unwrap();
        assert!(hist.contains("request_latency_seconds_bucket"));
        assert!(hist.contains("request_latency_seconds_sum"));
        assert!(hist.contains("request_latency_seconds_count"));
        assert!(hist.contains(">4<"));
        assert!(!hist.contains("http_requests_total"));
        assert!(!hist.contains("legacy_metric"));

        let by_family = render_fence(prom, "prometheus preview metric=request_latency_seconds")
            .unwrap()
            .unwrap();
        assert!(by_family.contains("request_latency_seconds_bucket"));
        assert!(by_family.contains("request_latency_seconds_count"));
        assert!(!by_family.contains("http_requests_total"));

        let untyped = render_fence(prom, "openmetrics preview type=untyped")
            .unwrap()
            .unwrap();
        assert!(untyped.contains("legacy_metric"));
        assert!(untyped.contains("untyped"));
        assert!(!untyped.contains("http_requests_total"));
        assert!(!untyped.contains("request_latency_seconds"));
    }

    #[test]
    fn json_patch_and_merge_patch_validate_and_simulate() {
        let patch_doc = r#"{
          "target": { "user": { "name": "Ada", "role": "guest" }, "tags": ["a"] },
          "patch": [
            { "op": "test", "path": "/user/role", "value": "guest" },
            { "op": "replace", "path": "/user/role", "value": "admin" },
            { "op": "add", "path": "/tags/-", "value": "b" }
          ]
        }"#;
        let html = render_fence(patch_doc, "json-patch preview source=full")
            .unwrap()
            .unwrap();
        assert!(html.contains("RFC 6902"));
        assert!(html.contains("Applied cleanly"));
        assert!(html.contains("admin"));
        assert!(html.contains("Original JSON Patch"));

        let merge_doc = r#"{
          "target": { "a": 1, "b": "drop", "arr": [1] },
          "patch": { "a": 2, "b": null, "arr": [3, 4], "nested": { "ok": true } }
        }"#;
        let merge_html = render_fence(merge_doc, "json-merge-patch preview")
            .unwrap()
            .unwrap();
        assert!(merge_html.contains("RFC 7396"));
        assert!(merge_html.contains("delete"));
        assert!(merge_html.contains("replace array"));
        assert!(merge_html.contains("Applied cleanly"));

        let bad_move = r#"[{"op":"move","from":"/a","path":"/a/b"}]"#;
        assert!(
            render_fence(bad_move, "json-patch preview")
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn github_actions_and_docker_compose_previews_work() {
        let gha = r#"
name: CI
on:
  push:
    branches: [main]
permissions: read-all
jobs:
  test:
    runs-on: ubuntu-latest
    strategy:
      matrix:
        node: [20, 22]
    steps:
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262
      - uses: actions/setup-node@v4
      - run: npm test
"#;
        let gha_html = render_fence(gha, "github-actions preview source=full")
            .unwrap()
            .unwrap();
        assert!(gha_html.contains("SHA-pinned"));
        assert!(gha_html.contains("Mutable ref"));
        assert!(gha_html.contains("ubuntu-latest"));
        assert!(gha_html.contains("Original GitHub Actions workflow"));

        let compose = r#"
services:
  db:
    image: postgres:16
    ports: ["5432:5432"]
    environment:
      POSTGRES_USER: app
      POSTGRES_PASSWORD: SUPER_SECRET_DB_PASS
  web:
    build: { context: ., dockerfile: Dockerfile }
    depends_on:
      db:
        condition: service_healthy
"#;
        let compose_html = render_fence(compose, "docker-compose preview")
            .unwrap()
            .unwrap();
        assert!(compose_html.contains("postgres:16"));
        assert!(compose_html.contains("db (service_healthy)"));
        assert!(!compose_html.contains("SUPER_SECRET_DB_PASS"));
    }

    #[test]
    fn graphql_preview_parses_sdl_and_operations_while_keeping_diagram_mode() {
        let gql = r#"
directive @auth on FIELD_DEFINITION
scalar DateTime
enum Role {
  """Administrator"""
  ADMIN
  MEMBER
}
union SearchResult = User | Post
"""User account"""
type User @auth {
  id: ID!
  """Latest posts"""
  posts(limit: Int = 10): [Post!]!
}
input PostFilter {
  tag: String = "rust"
}
type Post { id: ID! title: String! }
query FetchUser($id: ID!) {
  user(id: $id) { id }
}
"#;
        let preview_html = render_fence(gql, "graphql preview source=full")
            .unwrap()
            .unwrap();
        assert!(preview_html.contains("FetchUser"));
        assert!(preview_html.contains("[Post!]!"));
        assert!(preview_html.contains("limit: Int = 10"));
        assert!(!preview_html.contains("&lt;num&gt;"));
        assert!(preview_html.contains("User account"));
        assert!(preview_html.contains("Latest posts"));
        assert!(preview_html.contains("Administrator"));
        assert!(preview_html.contains("rust"));
        assert!(!preview_html.contains("\"...\""));
        assert!(preview_html.contains("Original GraphQL"));
        assert!(!preview_html.contains("data:image/svg+xml"));

        let ops = render_fence(gql, "graphql preview kind=operation")
            .unwrap()
            .unwrap();
        assert!(ops.contains("FetchUser"));
        assert!(!ops.contains("SearchResult"));
        assert!(!ops.contains("PostFilter"));

        #[cfg(feature = "diagrams")]
        {
            let diagram_gql = "type User { id: ID! name: String! }";
            let svg_html = render_fence(diagram_gql, "graphql").unwrap().unwrap();
            assert!(svg_html.contains("data:image/svg+xml"));
        }

        assert!(
            render_fence("this is not graphql {{{", "graphql preview")
                .unwrap()
                .is_err()
        );
    }

    #[test]
    fn rss_and_atom_previews_strip_html_and_reject_dtd() {
        let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Release Notes</title>
    <link>https://example.org</link>
    <item>
      <title>v2.0</title>
      <link>https://example.org/v2</link>
      <category>Release</category>
      <pubDate>Mon, 01 Jan 2026 00:00:00 GMT</pubDate>
      <description>&lt;p&gt;Faster &lt;b&gt;builds&lt;/b&gt; everywhere.&lt;/p&gt;</description>
    </item>
    <item>
      <title>v1.0</title>
      <category>Legacy</category>
      <description>Initial release</description>
    </item>
  </channel>
</rss>"#;
        let rss_html = render_fence(rss, "rss preview category=Release limit=1")
            .unwrap()
            .unwrap();
        assert!(rss_html.contains("Release Notes"));
        assert!(rss_html.contains("Faster builds everywhere."));
        assert!(!rss_html.contains("<b>"));
        assert!(!rss_html.contains("Initial release"));

        let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Security Advisories</title>
  <link href="https://example.org/feed.xml" rel="self"/>
  <link href="https://example.org/" rel="alternate"/>
  <entry>
    <title>Advisory 1</title>
    <link href="https://example.org/adv/1"/>
    <updated>2026-01-02T00:00:00Z</updated>
    <summary>Patched parser.</summary>
  </entry>
</feed>"#;
        let atom_html = render_fence(atom, "atom preview source=full")
            .unwrap()
            .unwrap();
        assert!(atom_html.contains("Atom 1.0"));
        assert!(atom_html.contains("Patched parser."));
        assert!(atom_html.contains("Original Atom"));

        let dtd = "<!DOCTYPE rss [ <!ENTITY x \"y\"> ]><rss version=\"2.0\"><channel><title>X</title></channel></rss>";
        assert!(render_fence(dtd, "rss preview").unwrap().is_err());
    }

    #[test]
    fn bare_preview_gated_wave3_fences_return_none() {
        let langs = [
            "jwt",
            "jwks",
            "cron",
            "crontab",
            "dotenv",
            "env",
            "ini",
            "properties",
            "prometheus",
            "openmetrics",
            "json-patch",
            "json-merge-patch",
            "github-actions",
            "docker-compose",
            "rss",
            "atom",
        ];
        for lang in langs {
            assert!(
                render_fence("placeholder", lang).is_none(),
                "bare {lang} fence must remain plain code"
            );
        }
    }
}

#[cfg(feature = "canvases")]
mod canvases {
    use super::support;
    use sorane_mark::{RenderOptions, Theme, render, render_fence, render_fence_with_theme};

    #[test]
    fn jsoncanvas_supports_themes_captions_and_layouts() {
        let board = r##"{
          "nodes": [
            { "id": "g1", "type": "group", "x": 0, "y": 0, "width": 400, "height": 220, "label": "Service Group" },
            { "id": "t1", "type": "text", "x": 20, "y": 40, "width": 160, "height": 80, "text": "# API\nHandles requests" },
            { "id": "l1", "type": "link", "x": 220, "y": 40, "width": 160, "height": 80, "url": "https://example.org" }
          ],
          "edges": [
            { "id": "e1", "fromNode": "t1", "toNode": "l1", "label": "calls" }
          ]
        }"##;
        let theme = Theme::from_yaml(
            r##"
colors:
  primary: "#125b9a"
  text: "#182230"
  surface_subtle: "#eef2f6"
"##,
        )
        .unwrap();

        let themed = render_fence_with_theme(
            board,
            "jsoncanvas caption=\"Architecture\" source=full",
            &theme,
        )
        .unwrap()
        .unwrap();
        assert!(themed.contains("<figcaption>Architecture</figcaption>"));
        assert!(
            themed
                .contains("<details class=\"spec-source\"><summary>Original JSON Canvas</summary>")
        );
        let svg = support::decode_svg(&themed).to_ascii_lowercase();
        assert!(svg.contains("#125b9a"));
        assert!(svg.contains("#182230"));
        assert!(svg.contains("#eef2f6"));

        let tree = render_fence(board, "jsoncanvas layout=tree title=\"Canvas Tree\"")
            .unwrap()
            .unwrap();
        assert!(tree.contains("spec-preview"));
        assert!(tree.contains("Canvas Tree"));
        assert!(tree.contains("Service Group"));
        assert!(tree.contains("calls"));

        let tbl = render_fence(
            board,
            "jsoncanvas layout=table title=\"Canvas Table\" source=full",
        )
        .unwrap()
        .unwrap();
        assert!(tbl.contains("<table class=\"sorane-spec\">"));
        assert!(tbl.contains("Canvas Table"));
        assert!(tbl.contains("Handles requests"));
        assert!(
            tbl.contains("<details class=\"spec-source\"><summary>Original JSON Canvas</summary>")
        );

        let src = render_fence(board, "jsoncanvas layout=source")
            .unwrap()
            .unwrap();
        assert!(src.contains("<figcaption>JSON Canvas</figcaption>"));
        assert!(src.contains("language-json"));

        assert!(
            render_fence(board, "jsoncanvas layout=grid")
                .unwrap()
                .is_err()
        );

        let bad_color_board = r##"{"nodes":[{"id":"n1","type":"text","x":0,"y":0,"width":100,"height":60,"color":"#zzz","text":"Bad"}],"edges":[]}"##;
        assert!(
            render_fence(bad_color_board, "jsoncanvas layout=source")
                .unwrap()
                .is_err()
        );
        let doc = render(
            &format!("```jsoncanvas layout=source\n{bad_color_board}\n```"),
            &RenderOptions::default(),
        )
        .unwrap();
        assert_eq!(doc.diagnostics.len(), 1);
    }
}

#[cfg(feature = "maps")]
mod maps_captions {
    use sorane_mark::render_fence;

    #[test]
    fn maps_support_caption_fallback_and_source_disclosure() {
        let point = r#"{"type":"Feature","geometry":{"type":"Point","coordinates":[139.767,35.681]},"properties":{"name":"Tokyo"}}"#;
        let captioned = render_fence(point, "geojson caption=\"Tokyo Station\"")
            .unwrap()
            .unwrap();
        assert!(captioned.contains("<figcaption>Tokyo Station</figcaption>"));

        let attr_wins = render_fence(
            point,
            "geojson attribution=\"OSM Contributors\" caption=\"Ignored\" source=full",
        )
        .unwrap()
        .unwrap();
        assert!(attr_wins.contains("<figcaption>OSM Contributors</figcaption>"));
        assert!(!attr_wins.contains("Ignored"));
        assert!(
            attr_wins
                .contains("<details class=\"spec-source\"><summary>Original GeoJSON</summary>")
        );

        let gpx = r#"<gpx version="1.1" creator="test"><trk><trkseg><trkpt lat="35.0" lon="135.0"><ele>10</ele></trkpt><trkpt lat="35.01" lon="135.01"><ele>50</ele></trkpt></trkseg></trk></gpx>"#;
        let profile = render_fence(gpx, "gpx preview view=profile source=full")
            .unwrap()
            .unwrap();
        assert!(profile.contains("<details class=\"spec-source\"><summary>Original GPX</summary>"));
    }
}

#[cfg(feature = "plantuml")]
mod plantuml_captions {
    use sorane_mark::render_fence;

    #[test]
    fn plantuml_supports_caption_and_source_disclosure() {
        let html = render_fence(
            "@startuml\nAlice -> Bob: Hi\n@enduml",
            "plantuml caption=\"Sequence\" source=full",
        )
        .unwrap()
        .unwrap();
        assert!(html.contains("<figcaption>Sequence</figcaption>"));
        assert!(
            html.contains("<details class=\"spec-source\"><summary>Original PlantUML</summary>")
        );
    }
}

mod core_blocks {
    use super::support;
    use sorane_mark::{DiagnosticKind, RenderOptions, render, render_fence};

    #[test]
    fn qr_supports_size_ec_caption_and_source_disclosure() {
        let html = render_fence(
            "https://example.org",
            "qr size=240 ec=H caption=\"Scan me\" source=full",
        )
        .unwrap()
        .unwrap();
        assert!(html.contains("<figcaption>Scan me</figcaption>"));
        assert!(
            html.contains("<details class=\"spec-source\"><summary>Original QR data</summary>")
        );

        let svg = support::decode_svg(&html);
        let doc = roxmltree::Document::parse(&svg).expect("valid QR SVG");
        let width: u32 = doc
            .root_element()
            .attribute("width")
            .expect("QR SVG width")
            .parse()
            .expect("numeric QR width");
        assert!(width >= 240, "expected QR width >= 240, got {width}");

        let default_svg =
            support::decode_svg(&render_fence("https://example.org", "qr").unwrap().unwrap());
        let explicit_none_svg = support::decode_svg(
            &render_fence("https://example.org", "qr transparent=none")
                .unwrap()
                .unwrap(),
        );
        assert_eq!(default_svg, explicit_none_svg);

        let light_svg = support::decode_svg(
            &render_fence("https://example.org", "qr transparent=light")
                .unwrap()
                .unwrap(),
        );
        let white_svg = support::decode_svg(
            &render_fence("https://example.org", "qr transparent=white")
                .unwrap()
                .unwrap(),
        );
        assert_eq!(light_svg, white_svg);
        let light_doc = roxmltree::Document::parse(&light_svg).expect("valid light QR SVG");
        assert!(
            !light_svg.contains(r##"fill="#fff""##),
            "expected no white background path in light-transparent QR: {light_svg}"
        );
        assert_eq!(
            light_doc
                .descendants()
                .filter(|n| n.has_tag_name("path"))
                .count(),
            1
        );
        assert!(light_svg.contains(r##"<path fill="#000" d=""##));

        let dark_svg = support::decode_svg(
            &render_fence("https://example.org", "qrcode transparent=dark")
                .unwrap()
                .unwrap(),
        );
        let black_svg = support::decode_svg(
            &render_fence("https://example.org", "qrcode transparent=black")
                .unwrap()
                .unwrap(),
        );
        assert_eq!(dark_svg, black_svg);
        let dark_doc = roxmltree::Document::parse(&dark_svg).expect("valid dark QR SVG");
        let dark_paths: Vec<_> = dark_doc
            .descendants()
            .filter(|n| n.has_tag_name("path"))
            .collect();
        assert_eq!(dark_paths.len(), 1, "{dark_svg}");
        assert_eq!(dark_paths[0].attribute("fill"), Some("#fff"));
        assert_eq!(dark_paths[0].attribute("fill-rule"), Some("evenodd"));
        assert!(
            dark_paths[0]
                .attribute("d")
                .is_some_and(|d| d.starts_with("M0 0h") && d.matches('M').count() > 5),
            "expected outer rect plus module cutout holes: {dark_svg}"
        );
        assert!(!dark_svg.contains("#000"), "{dark_svg}");

        assert!(
            render_fence("https://example.org", "qr size=10")
                .unwrap()
                .is_err()
        );
        assert!(
            render_fence("https://example.org", "qr ec=Z")
                .unwrap()
                .is_err()
        );
        assert!(
            render_fence("https://example.org", "qr transparent=yes")
                .unwrap()
                .is_err()
        );

        let bad_doc = render(
            "```qrcode ec=INVALID\nhttps://example.org\n```\n",
            &RenderOptions::default(),
        )
        .unwrap();
        assert_eq!(bad_doc.diagnostics.len(), 1);
        assert!(matches!(
            bad_doc.diagnostics[0].kind,
            DiagnosticKind::InvalidFence
        ));
        assert!(bad_doc.html.contains("https://example.org"));
    }

    #[test]
    fn svg_supports_caption_and_source_disclosure() {
        let html = render_fence(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="4"/></svg>"#,
            "svg caption=\"Inline\" source=full",
        )
        .unwrap()
        .unwrap();
        assert!(html.contains("<figcaption>Inline</figcaption>"));
        assert!(html.contains("<details class=\"spec-source\"><summary>Original SVG</summary>"));
    }
}

#[cfg(all(feature = "diagrams", feature = "specifications"))]
#[test]
fn wave_extensions_compatibility_fixture_renders_cleanly() {
    let doc = sorane_mark::render(
        include_str!("fixtures/compatibility/wave-extensions.md"),
        &sorane_mark::RenderOptions::default(),
    )
    .expect("wave-extensions fixture should parse cleanly");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        doc.diagnostics
    );
    assert!(doc.html.contains("data:image/svg+xml;base64,"));
    assert!(doc.html.contains("Weekly on Sunday at 00:00"));
    assert!(doc.html.contains("limit: Int = 10"));
    assert!(doc.html.contains("http_latency_seconds_count"));
}

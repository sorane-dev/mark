// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "specifications")]

use base64::{Engine as _, engine::general_purpose::STANDARD};
use sorane_mark::{
    Audience, LintOptions, RenderOptions, lint, render, render_fence, render_fence_svg,
};

const CSV: &str = "datetime,message,system,id,certainty,precision,evidence\r\n\
2026-12-14T00:14:30Z,\"検知, 通知\",運用,ev-2,確認済み,秒,E-02\r\n\
2026-12-14T09:12:00+09:00,発生 <観測>,認証,ev-1,推定,分,E-01\r\n";

fn fence(source: &str, info: &str) -> String {
    render_fence(source, info).unwrap().unwrap()
}

#[test]
fn structured_incident_orders_by_instant_and_keeps_evidence() {
    let table = fence(CSV, "incident format=csv lang=ja");
    let early = table.find("2026-12-14T09:12:00+09:00").unwrap();
    let late = table.find("2026-12-14T00:14:30Z").unwrap();
    assert!(early < late);
    for expected in [
        "根拠 ID",
        "E-01",
        "推定",
        "発生 &lt;観測&gt;",
        "id=\"event-ev-1\"",
    ] {
        assert!(table.contains(expected), "{table}");
    }
    let svg = render_fence_svg(CSV, "postmortem format=csv layout=diagram lang=ja")
        .unwrap()
        .unwrap();
    let svg = svg.svg;
    assert!(svg.contains("発生 &lt;観測&gt;") && svg.contains("E-01"));
    assert!(svg.find("2026-12-14T09:12:00+09:00") < svg.find("2026-12-14T00:14:30Z"));
    let both = fence(CSV, "incident format=csv layout=diagram table=true lang=ja");
    assert!(both.contains("data:image/svg+xml;base64,") && both.contains("根拠 ID"));
    let filtered = fence(CSV, "incident format=csv system=認証 source=full");
    assert!(filtered.contains("<details"));
    let without_source = fence(CSV, "incident format=csv system=認証");
    assert!(!without_source.contains("E-02"));
    let legacy = fence(
        "impact: 軽微\ntimeline: [{year: 2026, event: 検知}]",
        "postmortem",
    );
    assert!(legacy.contains("2026") && legacy.contains("軽微"));
}

#[test]
fn structured_incident_validates_time_and_links_to_event_rows() {
    let invalid = r#"{"datetime":"2026-12-14T00:14:30","message":"検知"}"#;
    assert!(
        render_fence(invalid, "incident format=jsonl")
            .unwrap()
            .is_err()
    );
    let source = r#"See [[event:auth-01]] and [the detection record](#event-auth-01).

```incident format=jsonl
{"datetime":"2026-12-14T00:15:30Z","message":"検知","timestamp_desc":"initial","id":"auth-01"}
```
"#;
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("href=\"#event-auth-01\""));
    assert!(doc.html.contains("id=\"event-auth-01\""));
    let lint = lint(source, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(lint.issues.is_empty(), "{:?}", lint.issues);
}

#[test]
fn stix_preview_follows_report_refs_and_keeps_distinct_objects() {
    let source = r#"{
      "type":"bundle",
      "objects":[
        {"type":"report","id":"report--r","name":"Case","object_refs":["sighting--s"]},
        {"type":"sighting","id":"sighting--s","sighting_of_ref":"indicator--i","observed_data_refs":["observed-data--o"]},
        {"type":"indicator","id":"indicator--i","name":"Latest indicator","modified":"2026-12-14T01:00:00Z","pattern":"<script>"},
        {"type":"indicator","id":"indicator--i","name":"Previous indicator","modified":"2026-12-14T00:00:00Z"},
        {"type":"observed-data","id":"observed-data--o","object_refs":["domain-name--d","file--external"]},
        {"type":"domain-name","id":"domain-name--d","value":"associated.example"},
        {"type":"domain-name","id":"domain-name--other","value":"unrelated.example"}
      ]
    }"#;
    assert!(render_fence(source, "stix").is_none());
    let tree = fence(source, "stix preview layout=tree source=full");
    assert!(tree.contains("class=\"sorane-stix-tree\""));
    assert!(tree.contains("<details class=\"spec-section\"><summary>Indicators"));
    assert!(tree.contains("class=\"spec-source\""));
    let html = fence(source, "stix preview report=report--r");
    for expected in [
        "Indicators",
        "Observed data",
        "Sightings",
        "Latest indicator",
        "associated.example",
        "References outside bundle",
        "file--external",
        "&lt;script&gt;",
    ] {
        assert!(html.contains(expected), "{html}");
    }
    for excluded in ["Previous indicator", "unrelated.example", "<script>", "<a "] {
        assert!(!html.contains(excluded), "{html}");
    }
    assert!(
        render_fence(source, "stix preview report=report--absent")
            .unwrap()
            .is_err()
    );
    assert!(render_fence("[]", "stix preview").unwrap().is_err());
}

#[test]
fn incident_publication_omits_private_fence_before_rendering_svg_and_disclosure() {
    let source = r#"---
audience: internal
---

```incident format=csv layout=diagram
time,summary
2026-12-14T00:00:00Z,Public timeline
```

:::internal-only

```incident format=events layout=diagram source=full
events:
  - time: 2026-12-14T00:10:00Z
    summary: PRIVATE-FIXTURE
```

:::
"#;
    let private_doc = render(source, &RenderOptions::default()).unwrap();
    assert!(private_doc.html.contains("PRIVATE-FIXTURE"));
    assert!(private_doc.html.contains("<details"));
    let public_doc = render(
        source,
        &RenderOptions {
            audience: Some(Audience::External),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(public_doc.diagnostics.is_empty());
    assert!(!public_doc.html.contains("PRIVATE-FIXTURE"));
    assert!(!public_doc.html.contains("<details"));
    let svgs: Vec<_> = public_doc
        .html
        .split("data:image/svg+xml;base64,")
        .skip(1)
        .collect();
    assert_eq!(svgs.len(), 1);
    let svg = STANDARD.decode(svgs[0].split('"').next().unwrap()).unwrap();
    let svg = String::from_utf8(svg).unwrap();
    assert!(svg.contains("Public timeline") && !svg.contains("PRIVATE-FIXTURE"));
}

#[test]
fn incident_publication_lint_rejects_references_to_removed_sections_and_events() {
    let source = r#"[根拠台帳](#sec:evidence) と [検知記録](#event-auth-01)。

:::internal-only

## 根拠台帳 {#sec:evidence}

```incident format=jsonl
{"datetime":"2026-12-14T00:15:30Z","message":"検知","id":"auth-01"}
```

:::
"#;
    let internal = lint(
        source,
        &RenderOptions {
            audience: Some(Audience::Internal),
            ..Default::default()
        },
        &LintOptions::default(),
    )
    .unwrap();
    assert!(internal.issues.is_empty(), "{:?}", internal.issues);
    let external = lint(
        source,
        &RenderOptions {
            audience: Some(Audience::External),
            ..Default::default()
        },
        &LintOptions::default(),
    )
    .unwrap();
    for target in ["sec:evidence", "event-auth-01"] {
        assert!(external.issues.iter().any(|issue| issue.rule == "broken-fragment-link" && issue.message.contains(target)),
            "{:?}", external.issues);
    }
}

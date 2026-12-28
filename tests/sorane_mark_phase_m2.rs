// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{
    CvssSeverity, CvssVersion, LintOptions, LintProfile, RenderOptions, SlideLayoutKind, SlideSpan,
    SlideVisualBlock, calculate_cvss, check_ui_spec_cross_references, collect_document_findings,
    defang_ioc, export_xml2rfc_v3, lint, lint_standards, parse_iso_timestamp_sort_key,
    parse_slide_deck, render, split_slides,
};

#[test]
fn cvss_v31_and_v40_scoring() {
    let critical =
        calculate_cvss("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H").expect("valid v3.1");
    assert_eq!(critical.version, CvssVersion::V3_1);
    assert_eq!(critical.base_score, 9.8);
    assert_eq!(critical.severity, CvssSeverity::Critical);

    let medium_sc =
        calculate_cvss("CVSS:3.1/AV:N/AC:L/PR:L/UI:R/S:C/C:L/I:L/A:N").expect("valid v3.1 S:C");
    assert_eq!(medium_sc.base_score, 5.4);
    assert_eq!(medium_sc.severity, CvssSeverity::Medium);

    let medium_su =
        calculate_cvss("CVSS:3.1/AV:N/AC:L/PR:L/UI:R/S:U/C:L/I:L/A:N").expect("valid v3.1 S:U");
    assert_eq!(medium_su.base_score, 4.6);
    assert_eq!(medium_su.severity, CvssSeverity::Medium);

    let none =
        calculate_cvss("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:N/A:N").expect("valid v3.1 none");
    assert_eq!(none.base_score, 0.0);
    assert_eq!(none.severity, CvssSeverity::None);

    let v4_crit = calculate_cvss("CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:H/VI:H/VA:H/SC:H/SI:H/SA:H")
        .expect("valid v4.0 critical");
    assert_eq!(v4_crit.version, CvssVersion::V4_0);
    assert_eq!(v4_crit.base_score, 10.0);
    assert_eq!(v4_crit.severity, CvssSeverity::Critical);

    let v4_none = calculate_cvss("CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:N/VI:N/VA:N/SC:N/SI:N/SA:N")
        .expect("valid v4.0 none");
    assert_eq!(v4_none.base_score, 0.0);
    assert_eq!(v4_none.severity, CvssSeverity::None);

    let v4_mid = calculate_cvss("CVSS:4.0/AV:N/AC:L/AT:N/PR:L/UI:P/VC:L/VI:L/VA:N/SC:N/SI:N/SA:N")
        .expect("valid v4.0 mid");
    assert!(v4_mid.base_score > 0.0 && v4_mid.base_score < 10.0);
}

#[test]
fn ioc_defang_and_idempotence() {
    let cases = [
        (
            "https://evil.example.com/payload",
            "hxxps://evil[.]example[.]com/payload",
        ),
        (
            "http://198.51.100.42/drop",
            "hxxp://198[.]51[.]100[.]42/drop",
        ),
        ("198.51.100.42", "198[.]51[.]100[.]42"),
        ("malicious.example.org", "malicious[.]example[.]org"),
        (
            "attacker@evil.example.org",
            "attacker[@]evil[.]example[.]org",
        ),
        (
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
    ];
    for (input, expected) in cases {
        let once = defang_ioc(input);
        assert_eq!(once, expected, "defang failed for {input}");
        assert_eq!(defang_ioc(&once), once, "defang not idempotent for {input}");
    }

    let md = "\
:::ioc
url: https://evil.example.com/a
ip: 203.0.113.9
sha256: e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855
:::
";
    let doc = render(md, &RenderOptions::default()).expect("render ioc");
    assert!(
        doc.html.contains("hxxps://evil[.]example[.]com/a"),
        "html={}",
        doc.html
    );
    assert!(doc.html.contains("203[.]0[.]113[.]9"), "html={}", doc.html);
    assert!(
        doc.html
            .contains("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        "html={}",
        doc.html
    );
}

#[test]
fn security_timeline_auto_sorts_iso8601() {
    let k1 = parse_iso_timestamp_sort_key("2026-01-01T09:00:00Z").expect("ts1");
    let k2 = parse_iso_timestamp_sort_key("2026-01-01T10:30:00+00:00").expect("ts2");
    assert!(k1 < k2);

    let md = "\
:::timeline
- 2026-01-03T12:00:00Z - Containment completed
- 2026-01-01T08:00:00Z - Initial alert triggered
- 2026-01-02T15:30:00Z - Triage started
:::
";
    let doc = render(md, &RenderOptions::default()).expect("render timeline");
    let p_initial = doc.html.find("Initial alert triggered").expect("initial");
    let p_triage = doc.html.find("Triage started").expect("triage");
    let p_contain = doc.html.find("Containment completed").expect("contain");
    assert!(
        p_initial < p_triage && p_triage < p_contain,
        "html={}",
        doc.html
    );
}

#[test]
fn finding_summary_auto_aggregates_and_computes_cvss() {
    let md = "\
:::finding-summary
:::

```finding
id: F-002
title: Reflected XSS
cvss: CVSS:3.1/AV:N/AC:L/PR:L/UI:R/S:C/C:L/I:L/A:N
status: Open
```

```vuln
id: F-001
title: Unauthenticated RCE
cvss: CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H
status: Mitigated
```
";
    let rows = collect_document_findings(md);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "F-001");
    assert_eq!(rows[0].severity, "Critical");
    assert_eq!(rows[0].cvss_score, Some(9.8));
    assert_eq!(rows[1].id, "F-002");
    assert_eq!(rows[1].severity, "Medium");
    assert_eq!(rows[1].cvss_score, Some(5.4));

    let doc = render(md, &RenderOptions::default()).expect("render findings");
    assert!(
        doc.html.contains("sorane-finding-summary-table"),
        "html={}",
        doc.html
    );
    assert!(doc.html.contains("Critical: 1"), "html={}", doc.html);
    assert!(doc.html.contains("Medium: 1"), "html={}", doc.html);
    let pos_001 = doc.html.find("F-001").expect("F-001");
    let pos_002 = doc.html.find("F-002").expect("F-002");
    assert!(
        pos_001 < pos_002,
        "expected Critical before Medium: {}",
        doc.html
    );
    #[cfg(feature = "specifications")]
    {
        assert!(
            doc.html.contains("9.8"),
            "finding card should include computed CVSS score: {}",
            doc.html
        );
        assert!(
            doc.html.contains("5.4"),
            "finding card should include computed CVSS score: {}",
            doc.html
        );
    }
}

#[cfg(feature = "specifications")]
#[test]
fn unified_incident_card_and_events() {
    let md = "\
```incident
id: INC-2026-042
title: API Latency Spike
severity: SEV2
status: Resolved
commander: Alice
root_cause: Connection pool exhaustion
summary: Requests timed out for 12 minutes.
actions:
  - Increase pool limit to 200
events:
  - time: \"2026-12-01T10:00:00Z\"
    actor: monitor
    text: Latency exceeded 2s
  - time: \"2026-12-01T10:12:00Z\"
    actor: oncall
    text: Pool scaled and recovered
```
";
    let doc = render(md, &RenderOptions::default()).expect("render unified incident");
    assert!(doc.html.contains("INC-2026-042"), "html={}", doc.html);
    assert!(
        doc.html.contains("Connection pool exhaustion"),
        "html={}",
        doc.html
    );
    assert!(
        doc.html.contains("Increase pool limit to 200"),
        "html={}",
        doc.html
    );
    assert!(
        doc.html.contains("Latency exceeded 2s"),
        "html={}",
        doc.html
    );
    assert!(
        doc.html.contains("Pool scaled and recovered"),
        "html={}",
        doc.html
    );
}

#[cfg(feature = "specifications")]
#[test]
fn openapi_and_asyncapi_tag_filter() {
    let md = "\
```openapi tag=billing
openapi: 3.1.0
info:
  title: Shop API
  version: 1.0.0
paths:
  /invoices:
    get:
      operationId: listInvoices
      tags: [billing]
      responses:
        \"200\":
          description: OK
  /users:
    get:
      operationId: listUsers
      tags: [identity]
      responses:
        \"200\":
          description: OK
```

```asyncapi preview tag=orders
asyncapi: 3.0.0
info:
  title: Events API
  version: 1.0.0
channels:
  ordersCreated:
    address: orders/created
    tags:
      - name: orders
  usersDeleted:
    address: users/deleted
    tags:
      - name: identity
operations:
  onOrderCreated:
    action: receive
    channel:
      $ref: \"#/channels/ordersCreated\"
  onUserDeleted:
    action: receive
    channel:
      $ref: \"#/channels/usersDeleted\"
```
";
    let doc = render(md, &RenderOptions::default()).expect("render filtered specs");
    assert!(doc.html.contains("listInvoices"), "html={}", doc.html);
    assert!(!doc.html.contains("listUsers"), "html={}", doc.html);
    assert!(doc.html.contains("onOrderCreated"), "html={}", doc.html);
    assert!(!doc.html.contains("onUserDeleted"), "html={}", doc.html);
}

#[test]
fn ui_spec_cross_reference_check() {
    let md = "\
```ui-spec
id: login-screen
elements:
  - id: email-input
    label: Email
  - id: submit-btn
    label: Sign in
  - id: forgotten-link
    label: Reset password
```

```browser html annotate=true
<form>
  <input data-spec-id=\"email-input\" type=\"email\" />
  <button data-spec-id=\"submit-btn\">Sign in</button>
  <span data-spec-id=\"mystery-badge\">New</span>
</form>
```
";
    let check = check_ui_spec_cross_references(md, &RenderOptions::default()).expect("crosscheck");
    assert_eq!(check.missing_in_spec, vec!["mystery-badge".to_owned()]);
    assert!(
        check
            .unused_in_mockup
            .contains(&"forgotten-link".to_owned())
    );
    assert!(check.declared_ids.contains(&"email-input".to_owned()));
    assert!(check.annotated_ids.contains(&"submit-btn".to_owned()));

    let report = lint(
        md,
        &RenderOptions::default(),
        &LintOptions {
            profile: Some(LintProfile::Standards),
            ..LintOptions::default()
        },
    )
    .expect("lint ui-spec crossref");
    assert!(
        report.issues.iter().any(|i| i.rule == "ui-spec-crossref"),
        "expected ui-spec-crossref issue, got: {:?}",
        report.issues
    );
}

#[test]
fn standards_linter_checks_rfc_iso_terms_abnf_cddl() {
    let rfc_md = "\
---
title: Example RFC Draft
docName: draft-example-proto-00
---

:::requirement
The client must send a valid header and MUST close the socket on error.
:::
";
    let rfc_report = lint_standards(rfc_md, &RenderOptions::default()).expect("lint rfc");
    let rfc_ids: Vec<&str> = rfc_report
        .issues
        .iter()
        .map(|i| i.rule_id.as_str())
        .collect();
    assert!(
        rfc_ids.iter().any(|id| id.contains("rfc2119")),
        "expected RFC 2119 issue in {rfc_ids:?}"
    );
    assert!(
        rfc_ids.iter().any(|id| id.contains("rfc8174")),
        "expected RFC 8174 lowercase issue in {rfc_ids:?}"
    );

    let iso_md = "\
---
title: Example ISO Standard
sdo: iso
---

:::requirement
The client must send a valid header.
:::

```terms
- term: Session
  definition: Active Session established between peers.
```

```abnf
packet = header undefined-trailer
header = %x01
```

```cddl
message = { kind: tstr, payload: undefined-type }
```
";
    let report = lint_standards(iso_md, &RenderOptions::default()).expect("lint_standards");
    let ids: Vec<&str> = report.issues.iter().map(|i| i.rule_id.as_str()).collect();
    assert!(
        ids.iter().any(|id| id.contains("iso-directives")),
        "expected ISO issue in {ids:?}"
    );
    assert!(
        ids.iter().any(|id| id.contains("iso10241-circular")),
        "expected ISO 10241-1 circular term issue in {ids:?}"
    );
    assert!(
        ids.iter().any(|id| id.contains("abnf")),
        "expected ABNF undefined rule issue in {ids:?}"
    );
    assert!(
        ids.iter().any(|id| id.contains("cddl")),
        "expected CDDL undefined rule issue in {ids:?}"
    );
    assert!(
        !report
            .issues
            .iter()
            .any(|i| i.rule_id == "cddl-undefined-rule" && i.message.contains("`message`")),
        "LHS rule `message` must not be flagged as undefined: {:?}",
        report.issues
    );
}

#[test]
fn cddl_plain_equals_and_augment_definitions_are_recognized() {
    let md = "\
```cddl
doc-envelope = { payload: bstr }
choice /= tstr
group-ext //= ( extra: uint )
wrapper = {
  inner: doc-envelope,
  alt: choice,
  group-ext,
}
```
";
    let report = lint_standards(md, &RenderOptions::default()).expect("lint_standards");
    let cddl_issues: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.rule_id == "cddl-undefined-rule")
        .collect();
    assert!(
        cddl_issues.is_empty(),
        "expected no undefined CDDL rules for defined `=`, `/=`, `//=` rules, got: {cddl_issues:?}"
    );

    let md_undef = "\
```cddl
doc-envelope = {
key => missing-type
}
```
";
    let report_undef =
        lint_standards(md_undef, &RenderOptions::default()).expect("lint_standards undef");
    let cddl_undef: Vec<_> = report_undef
        .issues
        .iter()
        .filter(|i| i.rule_id == "cddl-undefined-rule")
        .map(|i| i.message.as_str())
        .collect();
    assert!(
        cddl_undef.iter().any(|m| m.contains("`missing-type`")),
        "expected missing-type to be flagged: {cddl_undef:?}"
    );
    assert!(
        !cddl_undef.iter().any(|m| m.contains("`key`")),
        "map key before `=>` must not be flagged as undefined: {cddl_undef:?}"
    );
}

#[test]
fn xml2rfc_v3_export_is_well_formed_xml() {
    let md = "\
---
title: Sample Protocol Spec
docName: draft-sorane-sample-00
category: std
author:
  - fullname: Jane Doe
    organization: Sorane Labs
date: 2026-12-23
---

# Introduction

The client MUST transmit a greeting packet.

```abnf
greeting = \"HELLO\" CRLF
```
";
    let xml = export_xml2rfc_v3(md, &RenderOptions::default()).expect("export_xml2rfc_v3");
    let parsed = roxmltree::Document::parse(&xml).expect("valid xml2rfc v3 XML");
    let root = parsed.root_element();
    assert_eq!(root.tag_name().name(), "rfc");
    assert_eq!(root.attribute("version"), Some("3"));
    assert_eq!(root.attribute("docName"), Some("draft-sorane-sample-00"));
    assert!(xml.contains("Jane Doe"));
    assert!(xml.contains("Introduction"));
}

#[test]
fn marp_slide_deck_ir_parsing() {
    let md = "\
---
marp: true
paginate: true
size: 16:9
header: Sorane Deck
custom_key: custom_val
---

<!-- _class: lead -->
<!-- _paginate: false -->

# Welcome Slide

![bg right:40% opacity:0.8](hero.png)

```yaml
# Dashes inside a code fence must not split slides
---
key: value
```

<!-- Speaker note on slide 1 -->

---

<!-- footer: Confidential -->

# Metrics Slide

```kpi
- label: Users
  value: 120K
  delta: +18%
```

:::notes
Remember to mention Q4 growth.
:::

---

# Roadmap & Cards

:::cards
### Alpha
First milestone.
### Beta
Second milestone.
:::

```roadmap
- label: Q1
  title: Core IR
- label: Q2
  title: PPTX Export
```

```compare
left_title: Before
left_items:
  - Manual layout
right_title: After
right_items:
  - Unified SlideDeckIr
```
";
    let deck = parse_slide_deck(md, &RenderOptions::default()).expect("parse_slide_deck");
    assert!(deck.marp);
    assert_eq!(deck.global_directives.paginate, Some(true));
    assert_eq!(deck.global_directives.size.as_deref(), Some("16:9"));
    assert_eq!(
        deck.global_directives.header.as_deref(),
        Some("Sorane Deck")
    );
    assert_eq!(
        deck.metadata
            .as_ref()
            .and_then(|m| m.values.get("custom_key"))
            .and_then(|v| v.as_str()),
        Some("custom_val")
    );
    assert_eq!(deck.slides.len(), 3, "slides={:?}", deck.slides);

    let s0 = &deck.slides[0];
    assert_eq!(s0.directives.class.as_deref(), Some("lead"));
    assert_eq!(s0.directives.paginate, Some(false));
    assert_eq!(s0.backgrounds.len(), 1);
    assert_eq!(s0.backgrounds[0].src, "hero.png");
    assert_eq!(s0.backgrounds[0].placement.as_deref(), Some("right"));
    assert_eq!(s0.backgrounds[0].split_percent, Some(40));
    assert_eq!(s0.backgrounds[0].opacity, Some(0.8));
    assert_eq!(s0.speaker_notes, vec!["Speaker note on slide 1".to_owned()]);
    assert!(s0.span.start < s0.span.end);
    assert!(md[s0.span.start..s0.span.end].contains("Welcome Slide"));

    let s1 = &deck.slides[1];
    assert_eq!(
        s1.directives.class, None,
        "_class must not leak to next slide"
    );
    assert_eq!(
        s1.directives.paginate,
        Some(true),
        "_paginate must revert to global"
    );
    assert_eq!(s1.directives.footer.as_deref(), Some("Confidential"));
    assert_eq!(s1.layout, SlideLayoutKind::Kpi);
    assert!(s1.speaker_notes.iter().any(|n| n.contains("Q4 growth")));
    assert!(
        s1.visual_blocks
            .iter()
            .any(|b| matches!(b, SlideVisualBlock::Kpi { items } if items.len() == 1))
    );

    let s2 = &deck.slides[2];
    assert_eq!(
        s2.directives.footer.as_deref(),
        Some("Confidential"),
        "sticky footer persists"
    );
    assert!(
        s2.visual_blocks
            .iter()
            .any(|b| matches!(b, SlideVisualBlock::Roadmap { .. }))
    );
    assert!(
        s2.visual_blocks
            .iter()
            .any(|b| matches!(b, SlideVisualBlock::Compare { .. }))
    );
    assert!(s2.span.start > s1.span.start);
    assert!(s2.span.end <= md.len());
}

#[test]
fn marp_slide_deck_heading_divider_setext_separators_handout_and_lossless_roundtrip() {
    // 1. headingDivider: 1 (splits on H1 only) + Setext H2 `---` (must NOT split) + *** / ___ + :::handout
    let md = "\
---
marp: true
headingDivider: 1
---
# Intro Slide

Setext Heading
---
Body under setext heading.

:::handout
Handout explanation for printed material.
:::note
Nested container inside handout.
:::
:::

# Second Slide by Heading Divider

Paragraph right before asterisk separator.
***
Third Slide after Asterisks
___
Fourth Slide after Underscores
";
    let deck = parse_slide_deck(md, &RenderOptions::default()).expect("parse_slide_deck");
    assert!(deck.marp);
    assert_eq!(deck.global_directives.heading_divider, vec![1]);
    assert_eq!(
        deck.slides.len(),
        4,
        "expected 4 slides (Setext `---` must not split), got: {:?}",
        deck.slides
            .iter()
            .map(|s| (&s.title, s.span, s.separator))
            .collect::<Vec<_>>()
    );

    // Slide 0: Intro + Setext heading (not split) + :::handout extracted and stripped from body
    let s0 = &deck.slides[0];
    assert_eq!(s0.separator, None);
    assert_eq!(s0.title.as_deref(), Some("Intro Slide"));
    assert_eq!(s0.handout_notes.len(), 1);
    assert!(s0.handout_notes[0].contains("Handout explanation"));
    assert!(s0.handout_notes[0].contains("Nested container inside handout."));
    let s0_body_text = format!("{:?}", s0.blocks);
    assert!(
        !s0_body_text.contains("Handout explanation"),
        "handout container must be stripped from slide body blocks: {s0_body_text}"
    );
    assert!(
        md[s0.span.start..s0.span.end].contains("Setext Heading\n---"),
        "Setext heading underline must remain inside slide 0"
    );

    // Slide 1: split by headingDivider (#), so separator is None
    let s1 = &deck.slides[1];
    assert_eq!(s1.separator, None);
    assert_eq!(s1.title.as_deref(), Some("Second Slide by Heading Divider"));

    // Slide 2: split by ***
    let s2 = &deck.slides[2];
    let sep2 = s2.separator.expect("separator for *** slide");
    assert_eq!(&md[sep2.start..sep2.end], "***\n");
    assert!(md[s2.span.start..s2.span.end].contains("Third Slide after Asterisks"));

    // Slide 3: split by ___
    let s3 = &deck.slides[3];
    let sep3 = s3.separator.expect("separator for ___ slide");
    assert_eq!(&md[sep3.start..sep3.end], "___\n");
    assert!(md[s3.span.start..s3.span.end].contains("Fourth Slide after Underscores"));

    // Verify lossless byte-for-byte Markdown reconstruction using separator + span ranges.
    let first_start = deck.slides[0]
        .separator
        .map_or(deck.slides[0].span.start, |r| r.start);
    let mut reconstructed = String::from(&md[..first_start]);
    for slide in &deck.slides {
        if let Some(sep) = slide.separator {
            reconstructed.push_str(&md[sep.start..sep.end]);
        }
        reconstructed.push_str(&md[slide.span.start..slide.span.end]);
    }
    assert_eq!(
        reconstructed, md,
        "front matter + slide separator/span ranges must reconstruct original Markdown losslessly"
    );

    // 2. headingDivider: 2 splits on both H1 and H2 (including Setext H2 before the heading line)
    let md2 = "\
---
marp: true
headingDivider: 2
---
# Slide A
Intro
## Slide B
Details
### Not a Split
Still Slide B
Slide C
---
Setext H2 Body
";
    let deck2 = parse_slide_deck(md2, &RenderOptions::default()).expect("parse_slide_deck 2");
    assert_eq!(deck2.global_directives.heading_divider, vec![1, 2]);
    assert_eq!(deck2.slides.len(), 3);
    assert_eq!(deck2.slides[0].title.as_deref(), Some("Slide A"));
    assert_eq!(deck2.slides[1].title.as_deref(), Some("Slide B"));
    assert_eq!(deck2.slides[2].title.as_deref(), Some("Slide C"));
    assert!(deck2.slides.iter().all(|s| s.separator.is_none()));
}

#[test]
fn lightweight_split_slides_handles_fragments_heading_divider_and_lossless_spans() {
    // Fragment without YAML front matter (including fences, containers, comments, Setext, *** / ___)
    let body = "\
# Slide One

Setext Title
---
Body text.

```md
---
# Not a heading split
```

:::notes
---
:::

<!-- headingDivider: 2 -->

## Slide Two by Inline Heading Divider

Text before asterisks.
***
Slide Three
___
Slide Four
";
    let spans: Vec<SlideSpan> = split_slides(body, &[]);
    assert_eq!(spans.len(), 4, "spans={spans:?}");
    assert_eq!(spans[0].separator, None);
    assert!(body[spans[0].span.start..spans[0].span.end].contains("Setext Title\n---"));
    assert_eq!(spans[1].separator, None);
    assert!(
        body[spans[1].span.start..spans[1].span.end]
            .starts_with("## Slide Two by Inline Heading Divider")
    );
    let sep2 = spans[2].separator.expect("separator for ***");
    assert_eq!(&body[sep2.start..sep2.end], "***\n");
    assert_eq!(
        &body[spans[2].span.start..spans[2].span.end],
        "Slide Three\n"
    );
    let sep3 = spans[3].separator.expect("separator for ___");
    assert_eq!(&body[sep3.start..sep3.end], "___\n");
    assert_eq!(
        &body[spans[3].span.start..spans[3].span.end],
        "Slide Four\n"
    );

    // Lossless byte-for-byte reconstruction of `body`.
    let mut reconstructed = String::new();
    for slide in &spans {
        if let Some(sep) = slide.separator {
            reconstructed.push_str(&body[sep.start..sep.end]);
        }
        reconstructed.push_str(&body[slide.span.start..slide.span.end]);
    }
    assert_eq!(reconstructed, body);

    // Explicit heading_divider argument without front matter.
    let frag = "# First\nIntro\n## Second\nMore\nSetext H2\n---\nEnd\n";
    let h2_spans = split_slides(frag, &[1, 2]);
    assert_eq!(h2_spans.len(), 3);
    assert_eq!(
        &frag[h2_spans[0].span.start..h2_spans[0].span.end],
        "# First\nIntro\n"
    );
    assert_eq!(
        &frag[h2_spans[1].span.start..h2_spans[1].span.end],
        "## Second\nMore\n"
    );
    assert_eq!(
        &frag[h2_spans[2].span.start..h2_spans[2].span.end],
        "Setext H2\n---\nEnd\n"
    );
    assert!(h2_spans.iter().all(|s| s.separator.is_none()));
}

#[test]
fn standards_lint_honors_rule_overrides_and_edition_selection() {
    use sorane_mark::{Audience, LintSeverity, RuleLevel};
    use std::collections::BTreeMap;

    let md = "\
---
title: Standards Override Test
sdo: iso
---

:::internal-only
:::requirement{id=REQ-INT}
The client must send an internal header.
:::
:::

```terms
- term: Session
  definition: Active Session between peers.
```
";

    // External edition must not flag requirements hidden inside :::internal-only.
    let mut rules = BTreeMap::new();
    rules.insert("iso10241-circular-term".to_owned(), RuleLevel::Off);
    let report = lint(
        md,
        &RenderOptions {
            audience: Some(Audience::External),
            ..RenderOptions::default()
        },
        &LintOptions {
            profile: Some(LintProfile::Standards),
            rules,
            ..LintOptions::default()
        },
    )
    .expect("lint with standards overrides");
    assert!(
        !report
            .issues
            .iter()
            .any(|i| i.rule == "iso-directives-verb"),
        "internal-only requirement should not leak into external standards lint: {:?}",
        report.issues
    );
    assert!(
        !report
            .issues
            .iter()
            .any(|i| i.rule == "iso10241-circular-term"),
        "rule override to Off must suppress standards rule: {:?}",
        report.issues
    );

    // Without override, LintProfile::Standards escalates iso10241-circular-term to Error.
    let default_report = lint(
        md,
        &RenderOptions {
            audience: Some(Audience::Internal),
            ..RenderOptions::default()
        },
        &LintOptions {
            profile: Some(LintProfile::Standards),
            ..LintOptions::default()
        },
    )
    .expect("lint internal standards");
    assert!(
        default_report
            .issues
            .iter()
            .any(|i| i.rule == "iso-directives-verb"),
        "internal edition should inspect requirement inside :::internal-only"
    );
    let circular = default_report
        .issues
        .iter()
        .find(|i| i.rule == "iso10241-circular-term")
        .expect("expected iso10241-circular-term issue");
    assert_eq!(circular.severity, LintSeverity::Error);
}

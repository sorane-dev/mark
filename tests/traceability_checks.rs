// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "specifications")]

use std::collections::BTreeMap;

use sorane_mark::{Audience, ReferenceStatus::*, RenderOptions, check_traceability};

#[test]
fn checks_explicit_adr_headings_and_gherkin_scenario_tags() {
    let source = "requirements:\n  - id: REQ_014\n    title: 受付番号\n    decisions: ['adr/intake.md#%E5%8F%97%E4%BB%98', 'adr/intake.md#private', 'adr/missing.md#id', 'https://example.org/a.md#id']\n    tests: ['acceptance.feature#@REQ_014', 'acceptance.feature#RULE', 'acceptance.feature#MISSING', 'bad.feature#REQ_014']\n  - id: REQ_015\n    title: 照会";
    let targets = BTreeMap::from([
        ("adr/intake.md".into(), "# 受付 {#受付}\n\n:::internal-only\n## Private {#private}\n:::\n".into()),
        ("acceptance.feature".into(), "Feature: Intake\n  @RULE\n  Rule: Issue a number\n    @REQ_014\n    Scenario: Submit\n      Given a form\n".into()),
        ("bad.feature".into(), "invalid Gherkin".into()),
    ]);
    let report = check_traceability(source, &targets, &RenderOptions::default()).unwrap();
    assert_eq!(report[0].id, "REQ_014");
    let statuses =
        |items: &[sorane_mark::ReferenceCheck]| items.iter().map(|r| r.status).collect::<Vec<_>>();
    assert_eq!(
        statuses(&report[0].decisions),
        [Found, MissingFragment, Unchecked, InvalidReference]
    );
    assert_eq!(
        statuses(&report[0].tests),
        [Found, Found, MissingFragment, InvalidTarget]
    );
    assert!(report[1].tests.is_empty());

    let internal = check_traceability(
        source,
        &targets,
        &RenderOptions {
            audience: Some(Audience::Internal),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(internal[0].decisions[1].status, Found);
}

#[test]
fn rejects_ambiguous_requirement_ids() {
    let source = "requirements: [{id: REQ, title: First}, {id: ' REQ ', title: Second}]";
    assert!(check_traceability(source, &BTreeMap::new(), &RenderOptions::default()).is_err());
}

const MATRIX: &str =
    "```traceability\nrequirements:\n  - id: PUB-01\n    title: Supply a title\n```\n\n";
const DEFINITION: &str = ":::requirement{id=PUB-01 title=\"Supply a title\" level=MUST status=active}\nEach publication has a title.\n:::\n\n";

#[test]
fn definition_owns_the_anchor_in_both_orders_and_views() {
    for layout in ["table", "tree"] {
        let matrix = MATRIX.replace(
            "traceability",
            &format!("traceability layout={layout} source=full"),
        );
        for (a, b) in [(matrix.as_str(), DEFINITION), (DEFINITION, matrix.as_str())] {
            let source = format!("{a}{b}See [[req:PUB-01]].\n\n:::list-of-requirements\n:::\n");
            let html = sorane_mark::render(&source, &RenderOptions::default())
                .unwrap()
                .html;
            assert_eq!(html.matches(r#"id="req-PUB-01""#).count(), 1, "{html}");
            assert!(
                html.contains(r#"sorane-req-must" id="req-PUB-01""#),
                "{html}"
            );
            assert_eq!(
                html.matches(r#"id="trace-req-PUB-01-1""#).count(),
                1,
                "{html}"
            );
            assert_eq!(html.matches(r##"href="#req-PUB-01""##).count(), 2, "{html}");
        }
    }
}

#[test]
fn first_visible_matrix_keeps_the_public_anchor_and_repeats_skip_headings() {
    let hidden = MATRIX.replace("traceability", "traceability layout=source");
    let source = format!(
        "{hidden}{MATRIX}{MATRIX}{MATRIX}# Appendix {{#trace-req-PUB-01-1}}\n\nSee [[req:PUB-01]].\n"
    );
    let html = sorane_mark::render(&source, &RenderOptions::default())
        .unwrap()
        .html;
    assert_eq!(html.matches(r#"<tr id="req-PUB-01">"#).count(), 1, "{html}");
    assert!(html.contains(r##"href="#req-PUB-01""##));
    for n in 1..=3 {
        assert_eq!(
            html.matches(&format!("id=\"trace-req-PUB-01-{n}\""))
                .count(),
            1,
            "{html}"
        );
    }
}

#[test]
fn only_the_conflicting_row_is_renamed_and_escaped_source_stays_text() {
    let matrix = MATRIX.replace(
        "Supply a title",
        "Title\n  - id: PUB-02\n    title: '<tr id=\"req-PUB-01\">'",
    );
    let source = format!("{matrix}{DEFINITION}See [[req:PUB-02]].\n");
    let html = sorane_mark::render(&source, &RenderOptions::default())
        .unwrap()
        .html;
    assert!(html.contains(r#"<tr id="req-PUB-02">"#), "{html}");
    assert!(html.contains(r##"href="#req-PUB-02""##), "{html}");
    assert!(html.contains("&lt;tr id="), "{html}");
    assert_eq!(html.matches("trace-req-PUB-01").count(), 1, "{html}");
}

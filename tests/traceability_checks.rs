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

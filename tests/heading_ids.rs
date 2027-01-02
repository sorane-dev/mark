// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{HeadingIds, RenderOptions, render};

const DOCS: &str = include_str!("fixtures/compatibility/docs-headings.md");

fn ids(source: &str, policy: HeadingIds) -> Vec<String> {
    render(
        source,
        &RenderOptions {
            heading_ids: policy,
            ..Default::default()
        },
    )
    .unwrap()
    .headings
    .into_iter()
    .map(|h| h.id)
    .collect()
}

#[test]
fn docs_uses_unicode_and_numbers_only_published_headings() {
    let options = serde_json::from_str(r#"{"heading_ids":"docs"}"#).unwrap();
    let doc = render(DOCS, &options).unwrap();
    assert_eq!(
        doc.headings
            .iter()
            .map(|h| h.id.as_str())
            .collect::<Vec<_>>(),
        [
            "同じ見出し",
            "同じ見出し-1",
            "同じ見出し-2",
            "a---b",
            "über-cafe",
            "ｑａとは",
            "one_two",
            "qa-とは",
            "123-番号",
            "setext-の見出し",
        ]
    );
    for h in &doc.headings {
        assert!(doc.html.contains(&format!("href=\"#{}\"", h.id)));
        assert_eq!(doc.html.matches(&format!("id=\"{}\"", h.id)).count(), 1);
    }
    assert!(
        doc.html
            .contains(r##"href="#%E5%90%8C%E3%81%98%E8%A6%8B%E5%87%BA%E3%81%97-2">3番目</a>"##)
    );
    assert!(doc.diagnostics.is_empty());
}

#[test]
fn docs_reserves_explicit_targets_and_keeps_combining_marks() {
    let source = "## CAFE\u{301} ☕️\n\n## B\n\n## B\n\n## 名前 {#b-1}\n\n## 見出し {#b}\n\n## !!!\n\n## Sorane fn 1\n";
    assert_eq!(
        ids(source, HeadingIds::Docs),
        [
            "cafe\u{301}-",
            "b-2",
            "b-3",
            "b-1",
            "b",
            "section",
            "section-sorane-fn-1",
        ]
    );
}

#[test]
fn sites_fragments_are_stable_by_default() {
    let doc = render(DOCS, &RenderOptions::default()).unwrap();
    let sites = ids(DOCS, HeadingIds::Sites);
    assert_eq!(
        &sites[..6],
        [
            "同じ見出し",
            "同じ見出し-2",
            "同じ見出し-3",
            "a-b",
            "ber-cafe",
            "とは"
        ]
    );
    assert_eq!(
        doc.headings.into_iter().map(|h| h.id).collect::<Vec<_>>(),
        sites
    );
    assert!(serde_json::from_str::<RenderOptions>(r#"{"heading_ids":"unknown"}"#).is_err());
}

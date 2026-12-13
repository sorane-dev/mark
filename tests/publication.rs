// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_markup::{RenderOptions, render};

#[test]
fn publication_links_and_table_merges_preserve_content_and_targets() {
    let document = render(
        include_str!("fixtures/compatibility/publication.md"),
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(document.diagnostics.is_empty());
    assert_eq!(
        document
            .headings
            .iter()
            .map(|heading| heading.id.as_str())
            .collect::<Vec<_>>(),
        ["review-2", "review", "explicit", "duplicate", "duplicate-2"],
    );
    let html = document.html;
    for expected in [
        r##"<a href="#review">手続の案内</a>"##,
        r##"<a href="#review">手順</a>"##,
        r##"<a href="#review">申請の 流れ</a>"##,
        r##"<a href="#explicit">明示 ID</a>"##,
        "{ref}`保留 &lt;missing&gt;`",
        "{ref}`重複 &lt;duplicate&gt;`",
        "[[#存在しない]]",
        "[[#申請の 流れ]]、![[#申請の 流れ]]、<code>[[#申請の 流れ]]</code>",
        r#"<th align="left" colspan="2">申請区分"#,
        r#"<td align="left" colspan="2" rowspan="3">国内"#,
        r#"<td align="left">セルの値は保持</td>"#,
        r#"<td align="left">空でない"#,
        "&lt;!-- colspan:2 --&gt;",
    ] {
        assert!(html.contains(expected), "missing {expected:?}\n{html}");
    }
    assert_eq!(html.matches("rowspan=").count(), 1);
    assert_eq!(html.matches("colspan=").count(), 2);
    assert!(!html.contains("(review)="));
    assert!(!html.contains("href=\"#duplicate\">重複"));
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{DiagnosticKind, RenderOptions, render, render_fence};

const PUBLICATION: &str = include_str!("fixtures/compatibility/static-publication-blocks.md");

#[test]
fn prompt_preserves_text_and_escapes_its_title_and_body() {
    let source = "Compare <client> & server.\n  Keep indentation.";
    let info = r#"prompt title="TLS <check>""#;
    let expected = concat!(
        r#"<figure class="prompt-preview"><figcaption>TLS &lt;check&gt;</figcaption>"#,
        "<pre><code>Compare &lt;client&gt; &amp; server.\n  Keep indentation.</code></pre></figure>\n",
    );
    assert_eq!(render_fence(source, info).unwrap().unwrap(), expected);
    let markdown = format!("```{info}\n{source}\n```\n");
    let document = render(&markdown, &RenderOptions::default()).unwrap();
    assert!(document.diagnostics.is_empty());
    let from_markdown = &document.fences[0].source;
    assert_eq!(from_markdown, &format!("{source}\n"));
    let expected_markdown = render_fence(from_markdown, info).unwrap().unwrap();
    assert!(document.html.contains(expected_markdown.trim_end()));
    assert!(render_fence(source, "code").is_none());
}

#[test]
fn document_renders_patch_tables_and_timed_transcripts() {
    let document = render(PUBLICATION, &RenderOptions::default()).unwrap();
    assert!(
        document.diagnostics.is_empty(),
        "{:?}",
        document.diagnostics
    );
    assert_eq!(document.fences.len(), 3);
    let html = document.html;
    for expected in [
        r#"<figure class="patch-preview"><figcaption>受付文言の変更</figcaption>"#,
        "<caption>a/guide.txt → b/guide.txt</caption>",
        r#"class="patch-number">11</td><td class="patch-number"></td><td><code class="patch-line"><del>- 旧手順 &lt;draft&gt;</del>"#,
        r#"class="patch-number"></td><td class="patch-number">11</td><td><code class="patch-line"><ins>+ 新手順 &lt;reviewed&gt;</ins>"#,
        r#"class="patch-number">12</td><td class="patch-number">13</td><td><code class="patch-line"> 問い合わせ窓口"#,
        r#"<code>\ No newline at end of file</code>"#,
        "<li><code>rename to new.md</code></li>",
        r#"<figure class="transcript"><figcaption>受付窓口の案内</figcaption>"#,
        r#"<time datetime="PT1.000S">00:00:01.000</time>"#,
        r#"<time datetime="PT4.500S">00:00:04.500</time>"#,
        r#"<span class="transcript-speaker">受付係:</span> <span>受付番号を控えてください。</span><br>"#,
        r#"<ruby>受付<rt>うけつけ</rt></ruby> &amp; 確認"#,
        r#"<span lang="en"><i>Review</i></span> &lt;記録&gt;"#,
        r#"<time datetime="PT6.020S">00:00:06.020</time>"#,
        r#"<b>次の画面</b>を開いてください。<br>&lt;script&gt;原文を文字で表示&lt;/script&gt;"#,
    ] {
        assert!(html.contains(expected), "missing {expected:?}\n{html}");
    }
    assert!(!html.contains("公開本文には表示しないメモ"));
    assert!(!html.contains("::cue"));
    assert!(!html.contains("<script>"));
    assert_eq!(html.matches("<dd>").count(), 3);
    assert!(document.fences[1].source.contains("::cue"));
}

#[test]
fn standard_unified_ranges_handle_insertions_deletions_and_multiple_hunks() {
    let source = concat!(
        "--- old.txt\t2026-12-01\r\n+++ new.txt\t2026-12-02\r\n",
        "@@ -0,0 +1 @@\r\n+    before\r\n",
        "@@ -8 +9,0 @@\r\n-\tformer\r\n",
    );
    let html = render_fence(source, "patch preview").unwrap().unwrap();
    assert!(html.contains("<caption>old.txt → new.txt</caption>"));
    assert!(html.contains(r#"<td class="patch-number"></td><td class="patch-number">1</td><td><code class="patch-line"><ins>+    before</ins>"#));
    assert!(html.contains(&format!("<del>-\t{}</del>", "former")));
    assert_eq!(html.matches("<tbody>").count(), 2);
}

#[test]
fn malformed_fences_keep_source_and_report_the_correct_offsets() {
    let markdown = concat!(
        "---\r\ntitle: 公開\r\n---\r\n\r\n",
        "```diff preview\r\n@@ -1,2 +1 @@\r\n-行\r\n+新しい行\r\n```\r\n\r\n",
        "```srt preview\r\n1\r\n00:00:02,000 --> 00:00:01,000\r\n本文\r\n```\r\n"
    );
    let result = render(markdown, &RenderOptions::default()).unwrap();
    assert_eq!(result.diagnostics.len(), 2);
    for (diagnostic, opening) in result.diagnostics.iter().zip(["```diff", "```srt"]) {
        assert_eq!(diagnostic.kind, DiagnosticKind::InvalidFence);
        assert_eq!(diagnostic.offset, markdown.find(opening).unwrap());
    }
    assert!(result.html.contains("class=\"language-diff\""));
    assert!(result.html.contains("class=\"language-srt\""));
    assert!(result.html.contains("本文"));
}

#[test]
fn rejects_invalid_formats_but_leaves_plain_language_fences_to_highlighters() {
    let invalid = [
        ("diff preview", "diff --cc document\n@@@ -1 -1 +1 @@@\n"),
        ("diff preview", "@@ -18446744073709551615 +1 @@\n row\n"),
        ("diff preview", "@@ -1 +1 @@\n row\n+extra\n"),
        (
            "diff preview",
            "diff --git a/asset b/asset\nindex 123..456\nGIT binary patch\n",
        ),
        (
            "vtt preview",
            "WEBVTT\n00:01.000 --> 00:02.000\nNo blank line",
        ),
        (
            "webvtt preview",
            "WEBVTT\n\na\n00:01.000 --> 00:02.000\nA\n\na\n00:03.000 --> 00:04.000\nB",
        ),
        (
            "vtt preview",
            "WEBVTT\n\n00:03.000 --> 00:04.000\nA\n\n00:02.000 --> 00:03.000\nB",
        ),
        (
            "srt preview",
            "1\n00:60:00,000 --> 00:61:00,000\nIncorrect minute",
        ),
        (
            "srt preview src=external.srt",
            "1\n00:00:01,000 --> 00:00:02,000\nCaption",
        ),
    ];
    for (info, source) in invalid {
        assert!(
            render_fence(source, info).unwrap().is_err(),
            "{info}: {source}"
        );
    }
    for plain in ["diff", "patch", "vtt", "webvtt", "srt"] {
        assert!(render_fence(PUBLICATION, plain).is_none());
    }
}

#[test]
fn subtitle_timestamps_and_inline_text_survive_bom_and_cr_line_endings() {
    let source = "\u{feff}WEBVTT\r\r1\r01:00:00.100 --> 01:00:09.999\r<v 添&amp;付>本文 <b>字 <00:02.000> 続き";
    let html = render_fence(source, r#"webvtt preview title="A & B""#)
        .unwrap()
        .unwrap();
    assert!(html.contains("A &amp; B"));
    assert!(html.contains(r#"<time datetime="PT3600.100S">01:00:00.100</time>"#));
    assert!(html.contains("本文 <b>字  続き</b></span></dd>"));
}

#[test]
fn transcript_handles_uppercase_voice_lang_and_overlapping_tags() {
    let source = "WEBVTT\n\n00:00.000 --> 00:01.000\n<V Alice><LANG en><b><i>Hello</b></i></LANG></V></script>";
    let html = render_fence(source, "webvtt preview").unwrap().unwrap();
    assert!(html.contains("<span class=\"transcript-speaker\">Alice:</span>"));
    assert!(html.contains("<span lang=\"en\">"));
    assert!(html.contains("<b><i>Hello</i></b>"));
    assert!(!html.contains("&lt;/i&gt;"));
    assert!(html.contains("&lt;/script&gt;"));
}

#[test]
fn patch_renders_stats_disclosure_and_source_layouts() {
    let diff = concat!(
        "diff --git a/a.txt b/a.txt\n",
        "--- a/a.txt\n+++ b/a.txt\n",
        "@@ -1,2 +1,3 @@\n line1\n-old\n+new1\n+new2\n",
        "diff --git a/b.txt b/b.txt\n",
        "--- a/b.txt\n+++ b/b.txt\n",
        "@@ -1 +1 @@\n-removed\n+kept\n",
    );
    let table = render_fence(diff, "diff preview title=\"Changes\"")
        .unwrap()
        .unwrap();
    assert!(
        table.contains(
            "<p class=\"patch-stats\"><span class=\"patch-stat-files\">2 files</span> <span class=\"patch-stat-added\">+3</span> <span class=\"patch-stat-removed\">-2</span></p>"
        ),
        "{table}"
    );

    let no_stats = render_fence(diff, "diff preview stats=false")
        .unwrap()
        .unwrap();
    assert!(!no_stats.contains("patch-stats"), "{no_stats}");

    let tree = render_fence(diff, "diff preview layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        tree.contains("<details class=\"patch-file-disclosure\"><summary>a/a.txt → b/a.txt <span class=\"patch-file-stats\"><span class=\"patch-stat-added\">+2</span> <span class=\"patch-stat-removed\">-1</span></span></summary>"),
        "{tree}"
    );
    assert!(
        tree.contains("<details class=\"spec-source\"><summary>Original diff</summary>"),
        "{tree}"
    );

    let src = render_fence(diff, "diff preview layout=source")
        .unwrap()
        .unwrap();
    assert!(src.contains("<code class=\"language-diff\">"), "{src}");
    assert!(!src.contains("<table"), "{src}");
}

#[test]
fn transcript_supports_header_title_ids_speaker_filter_classes_and_layouts() {
    let vtt = concat!(
        "WEBVTT - Intro Session\n\n",
        "chapter-1\n",
        "00:00.500 --> 00:02.000\n",
        "<v Alice>Welcome <c.highlight.key>aboard</c></v>\n\n",
        "chapter-2\n",
        "00:02.500 --> 00:05.000\n",
        "<v Bob>Questions?</v>\n",
    );
    let table = render_fence(vtt, "vtt preview ids=true").unwrap().unwrap();
    assert!(
        table.contains("<figcaption>Intro Session</figcaption>"),
        "{table}"
    );
    assert!(
        table.contains("<span class=\"transcript-cue-id\">chapter-1</span>"),
        "{table}"
    );
    assert!(
        table.contains("<span class=\"transcript-cue-highlight transcript-cue-key\">aboard</span>"),
        "{table}"
    );

    let alice_only = render_fence(vtt, "vtt preview speaker=alice layout=tree source=full")
        .unwrap()
        .unwrap();
    assert!(
        alice_only.contains("<summary>chapter-1 (00:00:00.500 – 00:00:02.000)</summary>"),
        "{alice_only}"
    );
    assert!(
        alice_only.contains("<dt>Filter</dt><dd>alice</dd>"),
        "{alice_only}"
    );
    assert!(
        !alice_only
            .split("<details class=\"spec-source\">")
            .next()
            .unwrap()
            .contains("chapter-2"),
        "{alice_only}"
    );
    assert!(
        alice_only.contains("<code class=\"language-vtt\">"),
        "{alice_only}"
    );

    let src = render_fence(vtt, "vtt preview layout=source")
        .unwrap()
        .unwrap();
    assert!(src.contains("<code class=\"language-vtt\">"), "{src}");
    assert!(!src.contains("<dl"), "{src}");

    assert!(
        render_fence(vtt, "vtt preview speaker=missing")
            .unwrap()
            .is_err()
    );
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use serde_json::json;
use sorane_mark::{
    CriticMarkup, LintOptions, RenderOptions, RuleLevel, analyze, fix_lint, lint, lint_workspace,
    parse_policy_refs_fence, render, resolve_markdown,
};

#[cfg(feature = "specifications")]
#[test]
fn p1_1_amendment_diff_preserves_spaces_newlines_and_skips_null() {
    let payload = json!({
        "items": [
            {
                "before": "alpha foo\ngamma",
                "after": "alpha bar\ngamma"
            },
            {
                "before": null,
                "old": "1111",
                "after": "2222"
            }
        ]
    });
    let html = sorane_mark::render_fence(&payload.to_string(), "amendment")
        .unwrap()
        .unwrap();
    assert!(
        html.contains("alpha <del class=\"amendment-del\">foo</del><br>gamma"),
        "{html}"
    );
    assert!(
        html.contains("alpha <ins class=\"amendment-ins\">bar</ins><br>gamma"),
        "{html}"
    );
    assert!(
        html.contains("<del class=\"amendment-del\">1111</del>"),
        "{html}"
    );
    assert!(!html.contains(">null<"), "{html}");
}

#[test]
fn p1_2_policy_refs_preserve_multiline_plain_ids_and_reject_blank_object_ids() {
    let refs = parse_policy_refs_fence("1-27\n1-31 補助説明\n").unwrap();
    assert_eq!(refs, vec!["1-27".to_owned(), "1-31".to_owned()]);

    assert!(parse_policy_refs_fence("- id: \"   \"\n").is_err());
    assert!(parse_policy_refs_fence("- id: \"bad id\"\n").is_err());
}

#[test]
fn p1_3_parse_toc_directive_strictly_validates_syntax_and_options() {
    for valid in [
        "[TOC]\n\n# Heading\n",
        "::: toc depth=2\n\n# Heading\n",
        "[TOC depth=2]\n\n# Heading\n",
    ] {
        let doc = render(valid, &RenderOptions::default()).unwrap();
        assert!(doc.html.contains("toc-level-1"), "{valid}\n{}", doc.html);
    }

    for (invalid, needle) in [
        ("[TOC foo]\n\n# Heading\n", "[TOC foo]"),
        ("[TOC] [bar]\n\n# Heading\n", "[TOC] [bar]"),
        ("::: toc\nfoo\n\n# Heading\n", "::: toc"),
        ("[TOC depth=9]\n\n# Heading\n", "[TOC depth=9]"),
        (
            "[TOC depth=2 depth=3]\n\n# Heading\n",
            "[TOC depth=2 depth=3]",
        ),
    ] {
        let doc = render(invalid, &RenderOptions::default()).unwrap();
        assert!(!doc.html.contains("toc-level-1"), "{invalid}\n{}", doc.html);
        assert!(doc.html.contains(needle), "{invalid}\n{}", doc.html);
    }
}

#[test]
fn p1_4_exclusive_end_offsets_do_not_jump_across_deleted_or_hidden_blocks() {
    let critic_src =
        "# Title\n\nLead [Link](#next){--deleted secret text--} tail.\n\n## Next {#next}\n";
    let critic_analysis = analyze(critic_src, &RenderOptions::default()).unwrap();
    let link = critic_analysis
        .links
        .iter()
        .find(|l| l.target == "#next")
        .unwrap();
    assert_eq!(&critic_src[link.span.start..link.span.end], "[Link](#next)");

    let edition_src = "# Title\n\n:::internal-only\nSECRET BLOCK\n:::\n\nNext\n";
    let edition_analysis = analyze(edition_src, &RenderOptions::default()).unwrap();
    assert_eq!(
        &edition_src
            [edition_analysis.headings[0].span.start..edition_analysis.headings[0].span.end],
        "# Title\n"
    );
    assert!(edition_analysis.headings[0].span.end <= edition_src.find(":::internal-only").unwrap());
}

#[test]
fn p1_5_includes_editions_slides_and_critic_edge_cases() {
    let mut includes = BTreeMap::new();
    includes.insert("part.md".into(), "Included body.".into());
    includes.insert("a.md".into(), "::: include ./b.md\n".into());
    includes.insert("b.md".into(), "::: include ./a.md\n".into());

    let opts = RenderOptions {
        includes,
        ..RenderOptions::default()
    };

    // Line-start inline code followed by inline include, whitespace variations, and ./ prefix
    let src = "`code` {{include:part.md}}\n\n{{  include:part.md}}\n\n{{\tinclude:part.md}}\n\n::: include ./part.md\n";
    let md = resolve_markdown(src, &opts, &Default::default()).unwrap();
    assert_eq!(md.matches("Included body.").count(), 4, "{md}");

    // Cyclic includes across ./a.md and a.md are caught
    let err = resolve_markdown("::: include a.md\n", &opts, &Default::default()).unwrap_err();
    assert!(err.message.contains("cyclic include"), "{err}");

    // :::only[all] and :::exclude[all] with targets = ["doc"]
    let target_src = ":::only[all]\nShown\n:::\n\n:::exclude[all]\nHidden\n:::\n";
    let doc_opts = RenderOptions {
        targets: vec!["doc".into()],
        ..RenderOptions::default()
    };
    let doc_md = resolve_markdown(target_src, &doc_opts, &Default::default()).unwrap();
    assert!(doc_md.contains("Shown"), "{doc_md}");
    assert!(!doc_md.contains("Hidden"), "{doc_md}");

    // Unclosed slide comment inside a stripped block must not error
    let slide_src = concat!(
        "---\nslides: true\n---\n\n",
        ":::only[doc]\n<!-- unclosed slide note inside stripped block\n:::\n\n",
        "Visible slide\n",
    );
    let slide_opts = RenderOptions {
        targets: vec!["slides".into()],
        ..RenderOptions::default()
    };
    let slide_doc = render(slide_src, &slide_opts).unwrap();
    assert!(
        slide_doc.html.contains("Visible slide"),
        "{}",
        slide_doc.html
    );

    // CriticMarkup comments ignore inner delimiters & support >10 char Japanese authors & vars
    let review_src = concat!(
        "---\nvars:\n  product: soraneDocs\n  xss: \"<script>x</script>\"\n---\n\n",
        "{>>fix {++ and ~> inside comment<<} ",
        "{++令和八年度重点計画担当部署長: Added {{vars.product}} {{vars.xss}}++}\n",
    );
    let review_doc = render(
        review_src,
        &RenderOptions {
            critic_markup: CriticMarkup::Review,
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert!(
        review_doc.html.contains(
            r#"<span class="critic-comment" role="note">fix {++ and ~&gt; inside comment</span>"#
        ),
        "{}",
        review_doc.html
    );
    assert!(
        review_doc
            .html
            .contains("title=\"令和八年度重点計画担当部署長\""),
        "{}",
        review_doc.html
    );
    assert!(
        review_doc
            .html
            .contains("Added soraneDocs &lt;script&gt;x&lt;/script&gt;"),
        "{}",
        review_doc.html
    );
    assert!(!review_doc.html.contains("<script>"), "{}", review_doc.html);

    let accept_doc = render(review_src, &RenderOptions::default()).unwrap();
    assert!(
        accept_doc.html.contains("Added soraneDocs"),
        "{}",
        accept_doc.html
    );
}

#[test]
fn p1_6_lint_autofix_and_workspace_policy_and_percent_links() {
    // 1) Duplicate heading autofix eliminates duplicate-heading on re-lint
    let dup_fixed = fix_lint(
        "# Top\n\n## Repeat\n\n## Repeat\n",
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        dup_fixed.source.contains("## Repeat {#repeat-2}"),
        "{}",
        dup_fixed.source
    );
    assert!(
        !dup_fixed
            .remaining
            .issues
            .iter()
            .any(|i| i.rule == "duplicate-heading"),
        "{:?}",
        dup_fixed.remaining.issues
    );

    // 2) broken-fragment-link autofix ignores (#...) in titles and handles <#...>
    let frag_fixed = fix_lint(
        "# Setup {#setup}\n\n[Jump](#SETUP \"see (#other)\")\n\n[Angle](<#SETUP>)\n",
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        frag_fixed
            .source
            .contains("[Jump](#setup \"see (#other)\")"),
        "{}",
        frag_fixed.source
    );
    assert!(
        frag_fixed.source.contains("[Angle](<#setup>)"),
        "{}",
        frag_fixed.source
    );
    assert!(
        !frag_fixed
            .remaining
            .issues
            .iter()
            .any(|i| i.rule == "broken-fragment-link"),
        "{:?}",
        frag_fixed.remaining.issues
    );

    // 3) Indented MyST figure preserves leading prefix when adding `:alt:`
    let fig_fixed = fix_lint(
        "# Guide\n\n  ```{figure} pic.png\n  Caption\n  ```\n",
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        fig_fixed
            .source
            .contains("  ```{figure} pic.png\n  :alt: Image\n  Caption\n  ```"),
        "{}",
        fig_fixed.source
    );
    assert!(
        !fig_fixed
            .remaining
            .issues
            .iter()
            .any(|i| i.rule == "missing-image-alt"),
        "{:?}",
        fig_fixed.remaining.issues
    );

    // 4) lint_workspace collects defined_policies even when duplicate-policy-id and unresolved-policy-ref are Off
    let ws_files = [
        ("a.md", "# A\n\nSee @policy:1-1.\n"),
        (
            "b.md",
            "# B\n\n```policy\nid: 1-1\ntitle: Policy One\noverview: Details\nlead_ministry: Agency\n```\n",
        ),
    ];
    let mut off_opts = LintOptions::default();
    off_opts
        .rules
        .insert("duplicate-policy-id".into(), RuleLevel::Off);
    off_opts
        .rules
        .insert("unresolved-policy-ref".into(), RuleLevel::Off);
    let ws_policy = lint_workspace(&ws_files, &RenderOptions::default(), &off_opts).unwrap();
    assert!(
        !ws_policy.files[0]
            .report
            .issues
            .iter()
            .any(|i| i.rule == "render-diagnostic" && i.message.contains("@policy:1-1")),
        "{:?}",
        ws_policy.files[0].report.issues
    );

    // 5) lint_workspace percent-decodes relative Markdown link paths
    let pct_files = [
        (
            "index.md",
            "# Home\n\n[章](%E7%AC%AC1%E7%AB%A0.md) and [Guide](my%20guide.md)\n",
        ),
        ("第1章.md", "# 第1章\n"),
        ("my guide.md", "# Guide\n"),
    ];
    let pct_report = lint_workspace(
        &pct_files,
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert_eq!(pct_report.summary.errors, 0, "{:?}", pct_report.files);
}

#[test]
fn p1_7_analyze_aligns_anchors_footnotes_sequences_and_table_spans_with_render() {
    // Policy anchor + MyST directive label collision with headings
    let collision_src = concat!(
        "# Policy\n\n",
        "## policy-1-1\n\n",
        "```{figure} fig.png\n:label: intro\n:alt: diagram\nCaption\n```\n\n",
        "# intro\n\n",
        "```policy\nid: 1-1\ntitle: Policy\noverview: Text\nlead_ministry: Agency\n```\n",
    );
    let opts = RenderOptions::default();
    let doc = render(collision_src, &opts).unwrap();
    let analysis = analyze(collision_src, &opts).unwrap();
    let doc_ids: Vec<&str> = doc.headings.iter().map(|h| h.id.as_str()).collect();
    let analysis_ids: Vec<&str> = analysis.headings.iter().map(|h| h.id.as_str()).collect();
    assert_eq!(analysis_ids, doc_ids);

    // 2-pass footnote numbering (definitions precede references, referenced in reverse order)
    let fn_src = "[^b]: second def\n\n[^a]: first def\n\nRef [^a] then [^b], [first](#sorane-fn-1), [back](#sorane-fnref-1-1).\n";
    let fn_lint = lint(fn_src, &opts, &LintOptions::default()).unwrap();
    assert!(
        !fn_lint
            .issues
            .iter()
            .any(|i| i.rule == "broken-fragment-link"),
        "{:?}",
        fn_lint.issues
    );

    // Numbered {#id} paragraph from references.rs
    let seq_src = "式 ({{seq:equation}}) {#eq_1}\n\n[式1へ](#eq_1)\n";
    let seq_analysis = analyze(seq_src, &opts).unwrap();
    assert!(
        seq_analysis.labels.iter().any(|l| l.id == "eq_1"),
        "{:?}",
        seq_analysis.labels
    );
    let seq_lint = lint(seq_src, &opts, &LintOptions::default()).unwrap();
    assert!(
        !seq_lint
            .issues
            .iter()
            .any(|i| i.rule == "broken-fragment-link"),
        "{:?}",
        seq_lint.issues
    );

    // Table header spans match table_spans.rs (duplicate colspan ignored; vmerge:continue in TableHead ignored)
    let table_src = concat!(
        "| A <!-- colspan:2 --> <!-- colspan:3 --> | | <!-- vmerge:continue --> |\n",
        "| --- | --- | --- |\n",
        "| 1 | 2 | 3 |\n",
    );
    let table_analysis = analyze(table_src, &opts).unwrap();
    let headers = &table_analysis.tables[0].header_cells;
    assert_eq!(headers.len(), 3);
    assert!(!headers[0].covered_by_span);
    assert!(!headers[1].covered_by_span);
    assert!(!headers[2].covered_by_span);
}

#[cfg(feature = "references")]
#[test]
fn p1_7_citations_in_headings_and_auto_references_heading_align_with_analyze() {
    let en_src = concat!(
        "# Overview [@k1]\n\n",
        "[Jump](#references)\n\n",
        "```bibtex\n@book{k1, title={Ref Book}, author={Author}}\n```\n",
    );
    let en_doc = render(en_src, &RenderOptions::default()).unwrap();
    let en_analysis = analyze(en_src, &RenderOptions::default()).unwrap();
    assert_eq!(en_analysis.headings[0].text, en_doc.headings[0].text);
    assert_eq!(en_analysis.headings[0].id, en_doc.headings[0].id);
    let en_lint = lint(en_src, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(
        !en_lint
            .issues
            .iter()
            .any(|i| i.rule == "broken-fragment-link"),
        "{:?}",
        en_lint.issues
    );

    let ja_src = concat!(
        "---\nlang: ja\n---\n\n",
        "# 概要 [@k1]\n\n",
        "[参考文献へ](#参考文献)\n\n",
        "```bibtex\n@book{k1, title={参考書籍}, author={著者}}\n```\n",
    );
    let ja_lint = lint(ja_src, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(
        !ja_lint
            .issues
            .iter()
            .any(|i| i.rule == "broken-fragment-link"),
        "{:?}",
        ja_lint.issues
    );
}

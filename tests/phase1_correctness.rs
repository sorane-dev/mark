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

#[test]
fn uppercase_kbd_tag_is_handled() {
    let doc = sorane_mark::render(
        "Press <KBD>Ctrl</KBD> + <KBD>K</KBD>.\n",
        &sorane_mark::RenderOptions::default(),
    )
    .unwrap();
    assert!(!doc.html.contains("<KBD>"));
    assert!(doc.html.contains("<code>[Ctrl]</code>"));
    assert!(doc.html.contains("<code>[K]</code>"));
}

#[test]
fn dotfile_md_link_is_not_rewritten_to_empty_stem() {
    let doc =
        sorane_mark::render("[dot](dir/.md)\n", &sorane_mark::RenderOptions::default()).unwrap();
    assert!(doc.html.contains(r#"href="dir/.md""#));
}

#[test]
fn mixed_case_note_link_strips_md_and_replaces_existing_fragment() {
    let mut opts = sorane_mark::RenderOptions::default();
    let mut headings = std::collections::BTreeMap::new();
    headings.insert("intro".into(), "intro-id".into());
    opts.note_links.insert(
        "Notes/Guide".into(),
        sorane_mark::NoteLink {
            href: "/notes/guide#old".into(),
            headings,
        },
    );
    let doc = sorane_mark::render("See [[notes/guide.MD#intro]].\n", &opts).unwrap();
    assert!(doc.html.contains(r#"href="/notes/guide#intro-id""#));
    assert!(!doc.html.contains("#old#intro-id"));
}

#[test]
fn chunk_tiny_max_chars_handles_multibyte_utf8_and_leading_pipe_free_tables() {
    let multibyte = "日本語の最初の文です。二番目の文も日本語です。\n";
    let chunks = sorane_mark::chunk(
        multibyte,
        &sorane_mark::RenderOptions::default(),
        &sorane_mark::ChunkOptions {
            max_chars: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!chunks.chunks.is_empty());

    let table = "\
Name | Value
--- | ---
Row 1 | Alpha value
Row 2 | Beta value
Row 3 | Gamma value
Row 4 | Delta value
Row 5 | Epsilon value
";
    let table_chunks = sorane_mark::chunk(
        table,
        &sorane_mark::RenderOptions::default(),
        &sorane_mark::ChunkOptions {
            max_chars: Some(55),
            repeat_table_headers: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(table_chunks.chunks.len() >= 2);
    assert!(table_chunks.chunks[1..].iter().all(
        |chunk| chunk.markdown.contains("Name | Value") && chunk.markdown.contains("--- | ---")
    ));
}

#[test]
fn resolve_markdown_preserves_crlf_front_matter_blank_line() {
    let src = "---\r\ntitle: Hello\r\n---\r\n\r\nBody\r\n";
    let resolved = sorane_mark::resolve_markdown(
        src,
        &sorane_mark::RenderOptions::default(),
        &sorane_mark::ResolveOptions {
            include_front_matter: true,
            normalize_blank_lines: true,
        },
    )
    .unwrap();
    assert!(!resolved.contains("---\r\n\r\n\n"));
    assert_eq!(resolved, "---\r\ntitle: Hello\r\n---\r\n\nBody\r\n");
}

#[test]
fn theme_accepts_uppercase_var_prefix_in_css_color() {
    let yaml = "name: test\ncolors:\n  primary: VAR(--brand)\n";
    let theme = sorane_mark::Theme::from_yaml_with_tokens(
        yaml,
        Some(sorane_mark::ThemeTokenSource::Css(
            ":root { --brand: #123456; }",
        )),
    );
    assert!(
        theme.is_ok(),
        "VAR(...) should be accepted cleanly: {theme:?}"
    );
}

#[test]
fn sheet_plain_text_bounds_recursion_and_emits_compare_notes() {
    let mut deepest = sorane_mark::SheetCol {
        title: Some("Too deep".into()),
        items: vec!["hidden-at-depth-10".into()],
        ..Default::default()
    };
    for depth in (0..10).rev() {
        deepest = sorane_mark::SheetCol {
            rows: vec![sorane_mark::SheetRow {
                banner: Some(sorane_mark::SheetBanner {
                    text: format!("depth-{depth}"),
                    sub: None,
                    color: None,
                }),
                cols: vec![deepest],
                ..Default::default()
            }],
            ..Default::default()
        };
    }
    let spec = sorane_mark::SheetSpec {
        cols: vec![
            deepest,
            sorane_mark::SheetCol {
                compare: Some(sorane_mark::SheetCompare {
                    before: sorane_mark::SheetCompareSide {
                        title: Some("Old".into()),
                        note: Some("Before caveat".into()),
                        ..Default::default()
                    },
                    after: sorane_mark::SheetCompareSide {
                        title: Some("New".into()),
                        note: Some("After caveat".into()),
                        ..Default::default()
                    },
                    arrow_label: None,
                }),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let text = sorane_mark::format_sheet_plain_text(&spec);
    assert!(text.contains("depth-0"));
    assert!(!text.contains("hidden-at-depth-10"));
    assert!(text.contains("Before caveat"));
    assert!(text.contains("After caveat"));
}

#[cfg(feature = "references")]
#[test]
fn bibliography_supports_uppercase_extension_and_multiple_included_bib_blocks() {
    let mut fm_opts = sorane_mark::RenderOptions::default();
    fm_opts.bibliographies.insert(
        "refs.BIB".into(),
        "@article{smith2024,\n  author = {Smith},\n  title = {Upper},\n  year = {2024}\n}\n".into(),
    );
    let fm_doc = sorane_mark::render(
        "---\nbibliography: refs.BIB\n---\n\nCited [@smith2024].\n",
        &fm_opts,
    )
    .unwrap();
    assert!(fm_doc.html.contains("Upper"));

    let mut inc_opts = sorane_mark::RenderOptions::default();
    inc_opts.includes.insert(
        "bibs.md".into(),
        "```bibtex\n@article{alpha2024,\n  author = {Alpha},\n  title = {First Work},\n  year = {2024}\n}\n```\n\n```bibtex\n@article{beta2025,\n  author = {Beta},\n  title = {Second Work},\n  year = {2025}\n}\n```\n"
            .into(),
    );
    let inc_doc = sorane_mark::render(
        "{{include:bibs.md}}\n\nSee [@alpha2024] and [@beta2025].\n",
        &inc_opts,
    )
    .unwrap();
    assert!(inc_doc.html.contains("First Work"));
    assert!(inc_doc.html.contains("Second Work"));
    assert!(!inc_doc.html.contains("@article{alpha2024"));
    assert!(!inc_doc.html.contains("@article{beta2025"));
}

#[test]
fn base_css_supports_shadow_host_and_light_bg_overrides() {
    assert!(sorane_mark::BASE_CSS.contains(":host"));
    assert!(sorane_mark::BASE_CSS.contains(r#"[data-bg="light"]"#));
}

#[test]
fn cli_phase1_2_3_flags_vars_precedence_includes_and_collisions() {
    use std::process::Command;

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sorane-cli-p123-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = env!("CARGO_BIN_EXE_sorane-render");

    // 1. --cache-dir with --chunks-jsonl must be rejected.
    let dash_file = dir.join("-leading-dash.md");
    std::fs::write(&dash_file, "# Dash Heading\n\nBody.\n").unwrap();
    let chunks_cache = Command::new(bin)
        .args([
            "--no-config",
            "--cache-dir",
            dir.to_str().unwrap(),
            "--chunks-jsonl",
        ])
        .arg(&dash_file)
        .output()
        .unwrap();
    assert!(!chunks_cache.status.success());

    // 2. `--` option terminator allows filenames starting with `-`.
    let dash_out = Command::new(bin)
        .current_dir(&dir)
        .args(["--no-config", "--", "-leading-dash.md"])
        .output()
        .unwrap();
    assert!(
        dash_out.status.success(),
        "{}",
        String::from_utf8_lossy(&dash_out.stderr)
    );
    assert!(String::from_utf8_lossy(&dash_out.stdout).contains("Dash Heading"));

    // 3. vars_files precedence: config.vars_files < --options vars < CLI --vars.
    let vars_dir = dir.join("vars-prec");
    std::fs::create_dir_all(&vars_dir).unwrap();
    std::fs::write(
        vars_dir.join("sorane-mark.toml"),
        "vars_files = [\"cfg.yaml\"]\n",
    )
    .unwrap();
    std::fs::write(vars_dir.join("cfg.yaml"), "who: from_cfg\nonly_cfg: yes\n").unwrap();
    std::fs::write(
        vars_dir.join("opts.json"),
        r#"{"vars":{"who":"from_opts"}}"#,
    )
    .unwrap();
    std::fs::write(vars_dir.join("cli.yaml"), "who: from_cli\n").unwrap();
    std::fs::write(
        vars_dir.join("doc.md"),
        "who={{vars.who}} cfg={{vars.only_cfg}}\n",
    )
    .unwrap();

    let opts_over_cfg = Command::new(bin)
        .current_dir(&vars_dir)
        .args(["--options", "opts.json", "--resolved-markdown", "doc.md"])
        .output()
        .unwrap();
    assert!(opts_over_cfg.status.success());
    let text1 = String::from_utf8_lossy(&opts_over_cfg.stdout);
    assert!(text1.contains("who=from_opts cfg=yes"), "{text1}");

    let cli_over_all = Command::new(bin)
        .current_dir(&vars_dir)
        .args([
            "--options",
            "opts.json",
            "--vars",
            "cli.yaml",
            "--resolved-markdown",
            "doc.md",
        ])
        .output()
        .unwrap();
    assert!(cli_over_all.status.success());
    let text2 = String::from_utf8_lossy(&cli_over_all.stdout);
    assert!(text2.contains("who=from_cli cfg=yes"), "{text2}");

    // 4. --format json ignores broken sibling .md file.
    let fmt_dir = dir.join("non-md");
    std::fs::create_dir_all(&fmt_dir).unwrap();
    std::fs::write(fmt_dir.join("data.json"), "{\"a\": 1}\n").unwrap();
    std::fs::write(fmt_dir.join("broken.md"), [0xff, 0xfe, b'\n']).unwrap();
    let json_out = Command::new(bin)
        .current_dir(&fmt_dir)
        .args(["--no-config", "--format", "json", "data.json"])
        .output()
        .unwrap();
    assert!(
        json_out.status.success(),
        "{}",
        String::from_utf8_lossy(&json_out.stderr)
    );

    // 5. Batch skips unreadable unrelated sibling .md include with warning.
    let inc_warn_dir = dir.join("inc-warn");
    std::fs::create_dir_all(&inc_warn_dir).unwrap();
    std::fs::write(inc_warn_dir.join("a.md"), "# A\n").unwrap();
    std::fs::write(inc_warn_dir.join("b.md"), "# B\n").unwrap();
    std::fs::write(inc_warn_dir.join("unreadable.md"), [0xff, 0xfe, b'\n']).unwrap();
    let batch_warn_out = dir.join("out-warn");
    let warn_res = Command::new(bin)
        .current_dir(&inc_warn_dir)
        .args([
            "--no-config",
            "--out-dir",
            batch_warn_out.to_str().unwrap(),
            "a.md",
            "b.md",
        ])
        .output()
        .unwrap();
    assert!(
        warn_res.status.success(),
        "{}",
        String::from_utf8_lossy(&warn_res.stderr)
    );
    assert!(
        String::from_utf8_lossy(&warn_res.stderr).contains("warning: skipping unreadable include"),
        "{}",
        String::from_utf8_lossy(&warn_res.stderr)
    );

    // 6. Batch detects case-insensitive collisions (Readme.md + readme.md) and disambiguates stems & multi-dirs.
    let col_dir = dir.join("collisions");
    std::fs::create_dir_all(col_dir.join("same")).unwrap();
    std::fs::create_dir_all(col_dir.join("sub1/docs")).unwrap();
    std::fs::create_dir_all(col_dir.join("sub2/docs")).unwrap();
    std::fs::write(col_dir.join("same/Readme.md"), "# Upper\n").unwrap();
    std::fs::write(col_dir.join("same/readme.md"), "# Lower\n").unwrap();
    let case_res = Command::new(bin)
        .args([
            "--no-config",
            "--out-dir",
            dir.join("out-case").to_str().unwrap(),
        ])
        .arg(col_dir.join("same"))
        .output()
        .unwrap();
    assert!(!case_res.status.success());

    std::fs::write(col_dir.join("sub1/foo.md"), "# Foo 1\n").unwrap();
    std::fs::write(col_dir.join("sub2/foo.markdown"), "# Foo 2\n").unwrap();
    let stem_out = dir.join("out-stem");
    let stem_res = Command::new(bin)
        .current_dir(&col_dir)
        .args(["--no-config", "--out-dir", stem_out.to_str().unwrap()])
        .args(["sub1/foo.md", "sub2/foo.markdown"])
        .output()
        .unwrap();
    assert!(
        stem_res.status.success(),
        "{}",
        String::from_utf8_lossy(&stem_res.stderr)
    );
    assert!(stem_out.join("sub1/foo.html").is_file());
    assert!(stem_out.join("sub2/foo.html").is_file());

    std::fs::write(col_dir.join("sub1/docs/page.md"), "# Left\n").unwrap();
    std::fs::write(col_dir.join("sub2/docs/page.md"), "# Right\n").unwrap();
    let dir_out = dir.join("out-dirs");
    let dir_res = Command::new(bin)
        .current_dir(&col_dir)
        .args(["--no-config", "--out-dir", dir_out.to_str().unwrap()])
        .args(["sub1/docs", "sub2/docs"])
        .output()
        .unwrap();
    assert!(
        dir_res.status.success(),
        "{}",
        String::from_utf8_lossy(&dir_res.stderr)
    );
    assert!(dir_out.join("sub1/docs/page.html").is_file());
    assert!(dir_out.join("sub2/docs/page.html").is_file());

    // 7. --theme auto --theme-tokens-css rejected uniformly.
    std::fs::write(dir.join("tokens.css"), ":root { --primary: #112233; }\n").unwrap();
    let auto_tok = Command::new(bin)
        .args([
            "--no-config",
            "--theme",
            "auto",
            "--theme-tokens-css",
            dir.join("tokens.css").to_str().unwrap(),
        ])
        .arg(&dash_file)
        .output()
        .unwrap();
    assert!(!auto_tok.status.success());

    let _ = std::fs::remove_dir_all(&dir);
}

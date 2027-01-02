// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use sorane_mark::{
    CriticMarkup, LintOptions, RenderOptions, RuleLevel, analyze, fix_lint, lint, lint_workspace,
    parse_policy_refs_fence, render, resolve_markdown,
};

#[cfg(feature = "specifications")]
#[test]
fn p1_1_amendment_diff_preserves_spaces_newlines_and_skips_null() {
    let payload = serde_json::json!({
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
    for valid in [":::toc\n\n# Heading\n", "::: toc depth=2\n\n# Heading\n"] {
        let doc = render(valid, &RenderOptions::default()).unwrap();
        assert!(doc.html.contains("toc-level-1"), "{valid}\n{}", doc.html);
    }

    // Legacy [TOC] stays literal in strict canonical v2 and translates under InputDialect::Vfm.
    let canonical_legacy = render("[TOC]\n\n# Heading\n", &RenderOptions::default()).unwrap();
    assert!(!canonical_legacy.html.contains("toc-level-1"));
    assert!(canonical_legacy.html.contains("[TOC]"));
    let vfm_opts = RenderOptions {
        dialect: sorane_mark::InputDialect::Vfm,
        ..RenderOptions::default()
    };
    for legacy in ["[TOC]\n\n# Heading\n", "[TOC depth=2]\n\n# Heading\n"] {
        let doc = render(legacy, &vfm_opts).unwrap();
        assert!(doc.html.contains("toc-level-1"), "{legacy}\n{}", doc.html);
    }

    for (invalid, needle) in [
        ("[TOC foo]\n\n# Heading\n", "[TOC foo]"),
        ("[TOC] [bar]\n\n# Heading\n", "[TOC] [bar]"),
        ("::: toc\nfoo\n\n# Heading\n", "::: toc"),
        (":::toc depth=9\n\n# Heading\n", ":::toc depth=9"),
        (
            ":::toc depth=2 depth=3\n\n# Heading\n",
            ":::toc depth=2 depth=3",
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

    // 3) Indented canonical figure preserves leading prefix when adding `:alt:`
    let fig_fixed = fix_lint(
        "# Guide\n\n  :::figure pic.png\n  Caption\n  :::\n",
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        fig_fixed
            .source
            .contains("  :::figure pic.png\n  :alt: Image\n  Caption\n  :::"),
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
    let mut opts = sorane_mark::RenderOptions {
        dialect: sorane_mark::InputDialect::Obsidian,
        ..sorane_mark::RenderOptions::default()
    };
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
            ..sorane_mark::ResolveOptions::default()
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

    // 5. Lazy batch include loading skips scanning when inputs have no includes, and skips unreadable siblings with warning when includes are used.
    let inc_warn_dir = dir.join("inc-warn");
    std::fs::create_dir_all(&inc_warn_dir).unwrap();
    std::fs::write(inc_warn_dir.join("a.md"), "# A\n").unwrap();
    std::fs::write(inc_warn_dir.join("ok.md"), "Included body.\n").unwrap();
    std::fs::write(inc_warn_dir.join("b.md"), "# B\n\n{{include:ok.md}}\n").unwrap();
    std::fs::write(inc_warn_dir.join("unreadable.md"), [0xff, 0xfe, b'\n']).unwrap();

    let no_inc_out = dir.join("out-no-inc");
    let no_inc_res = Command::new(bin)
        .current_dir(&inc_warn_dir)
        .args([
            "--no-config",
            "--out-dir",
            no_inc_out.to_str().unwrap(),
            "a.md",
        ])
        .output()
        .unwrap();
    assert!(
        no_inc_res.status.success(),
        "{}",
        String::from_utf8_lossy(&no_inc_res.stderr)
    );
    assert!(
        !String::from_utf8_lossy(&no_inc_res.stderr)
            .contains("warning: skipping unreadable include"),
        "{}",
        String::from_utf8_lossy(&no_inc_res.stderr)
    );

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
        std::fs::read_to_string(batch_warn_out.join("b.html"))
            .unwrap()
            .contains("Included body."),
    );
    assert!(
        String::from_utf8_lossy(&warn_res.stderr).contains("warning: skipping unreadable include"),
        "{}",
        String::from_utf8_lossy(&warn_res.stderr)
    );

    // 6. Batch detects case-insensitive collisions (Readme.md + readme.markdown -> Readme.html / readme.html) and disambiguates stems & multi-dirs.
    let col_dir = dir.join("collisions");
    std::fs::create_dir_all(col_dir.join("same")).unwrap();
    std::fs::create_dir_all(col_dir.join("sub1/docs")).unwrap();
    std::fs::create_dir_all(col_dir.join("sub2/docs")).unwrap();
    std::fs::write(col_dir.join("same/Readme.md"), "# Upper\n").unwrap();
    std::fs::write(col_dir.join("same/readme.markdown"), "# Lower\n").unwrap();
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

#[test]
fn fence_phase1_2_4a_svg_gating_csv_diagnostic_bom_alt_and_visual_checks() {
    assert!(sorane_mark::render_fence_svg("openapi: '3.0.0'", "openapi src=spec.yaml").is_none());
    assert!(sorane_mark::render_fence_svg(&"x".repeat(70_000), "browser html").is_none());

    let csv_bad = render(
        "```csv layout=bogus\na,b\n1,2\n```\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(
        csv_bad
            .diagnostics
            .iter()
            .any(|d| d.kind == sorane_mark::DiagnosticKind::InvalidStructuredPreview),
        "{:?}",
        csv_bad.diagnostics
    );

    #[cfg(feature = "diagrams")]
    {
        let bom_mermaid = "```mermaid\n\u{feff}%% alt: Flow\ngraph TD\nA-->B\n```\n";
        let bom_report = lint(
            bom_mermaid,
            &RenderOptions::default(),
            &LintOptions::default(),
        )
        .unwrap();
        assert!(
            !bom_report
                .issues
                .iter()
                .any(|i| i.rule == "missing-diagram-alt"),
            "{:?}",
            bom_report.issues
        );

        let dbml_table = "```dbml table=users\nTable users { id int [pk] }\n```\n";
        let dbml_report = lint(
            dbml_table,
            &RenderOptions::default(),
            &LintOptions::default(),
        )
        .unwrap();
        assert!(
            !dbml_report
                .issues
                .iter()
                .any(|i| i.rule == "missing-diagram-alt"),
            "{:?}",
            dbml_report.issues
        );

        let mermaid_table_attr = "```mermaid layout=table\ngraph TD\nA-->B\n```\n";
        let mermaid_report = lint(
            mermaid_table_attr,
            &RenderOptions::default(),
            &LintOptions::default(),
        )
        .unwrap();
        assert!(
            mermaid_report
                .issues
                .iter()
                .any(|i| i.rule == "missing-diagram-alt"),
            "{:?}",
            mermaid_report.issues
        );
    }

    #[cfg(feature = "maps")]
    {
        let gpx = "<gpx version=\"1.1\"><trk><trkseg><trkpt lat=\"35.0\" lon=\"135.0\"><ele>10</ele></trkpt><trkpt lat=\"35.01\" lon=\"135.01\"><ele>50</ele></trkpt></trkseg></trk></gpx>";
        let svg = sorane_mark::render_fence_svg(gpx, "gpx preview view=profile")
            .unwrap()
            .unwrap();
        assert_eq!(svg.alt, "GPX elevation profile");
    }
}

#[cfg(feature = "plantuml")]
#[test]
fn plantuml_phase1_2_4a_empty_ditaa_background_strips_white_canvas() {
    let empty_bg = "@startditaa background=\n+---+\n| A |\n+---+\n@endditaa";
    let svg_empty = sorane_mark::render_fence_svg(empty_bg, "plantuml")
        .unwrap()
        .unwrap()
        .svg;
    assert!(!svg_empty.contains("fill=\"#ffffff\""), "{svg_empty}");
    assert!(!svg_empty.contains("fill=\"white\""), "{svg_empty}");
    let doc = roxmltree::Document::parse(&svg_empty).unwrap();
    let root = doc.root_element();
    assert!(
        !root.children().any(|n| n.has_tag_name("rect")
            && n.attribute("fill").is_some()
            && n.attribute("stroke").is_none_or(|s| s == "none")
            && (n.attribute("width") == Some("100%")
                || n.attribute("width") == root.attribute("width"))
            && (n.attribute("height") == Some("100%")
                || n.attribute("height") == root.attribute("height"))),
        "{svg_empty}"
    );
    assert!(
        (svg_empty.contains("<rect") || svg_empty.contains("<path")) && svg_empty.contains("A"),
        "{svg_empty}"
    );
}

#[cfg(feature = "grammars")]
#[test]
fn regex_phase1_2_4a_repeat_bypass_group_numbering_posix_path_and_validation() {
    let star = sorane_mark::render_fence_svg("a*", "regex preview")
        .unwrap()
        .unwrap()
        .svg;
    let open_brace = sorane_mark::render_fence_svg("a{0,}", "regex preview")
        .unwrap()
        .unwrap()
        .svg;
    let plus = sorane_mark::render_fence_svg("a+", "regex preview")
        .unwrap()
        .unwrap()
        .svg;
    assert!(star.contains("0 or more"), "{star}");
    assert!(open_brace.contains("0 or more"), "{open_brace}");
    assert!(
        star.matches("<path").count() > plus.matches("<path").count(),
        "expected bypass track in Optional::new(Repeat):\n{star}"
    );
    assert_eq!(star, open_brace);

    let named = sorane_mark::render_fence_svg(r"(?<year>\d{4})-(\d{2})-\2", "regex preview")
        .unwrap()
        .unwrap()
        .svg;
    assert!(named.contains("group: year"), "{named}");
    assert!(named.contains("group #2"), "{named}");
    assert!(!named.contains("group #1"), "{named}");

    let posix = sorane_mark::render_fence_svg("[[:alpha:]]", "regex preview")
        .unwrap()
        .unwrap()
        .svg;
    assert!(posix.contains("one of [[:alpha:]]"), "{posix}");
    let posix_tail = sorane_mark::render_fence_svg("[[:digit:]_]", "regex preview")
        .unwrap()
        .unwrap()
        .svg;
    assert!(posix_tail.contains("one of [[:digit:]_]"), "{posix_tail}");

    let path_rx = sorane_mark::render_fence_svg("/api/v1/users", "regex preview")
        .unwrap()
        .unwrap()
        .svg;
    assert!(path_rx.contains("/api/v1/users"), "{path_rx}");
    assert!(!path_rx.contains("flags: users"), "{path_rx}");

    for invalid in ["(?)", r"\u{xyz}", "a{+3}", "[[:alpha:]"] {
        assert!(
            sorane_mark::render_fence_svg(invalid, "regex preview")
                .unwrap()
                .is_err(),
            "expected error for {invalid}"
        );
    }
}

#[cfg(feature = "browser-mockups")]
#[test]
fn browser_phase1_2_4a_rejects_html_css_bypasses_and_renders_plain_blank_lines() {
    for payload in [
        r#"<style title="a>">body{background:url(https://evil.org/x.png)}</style><main>x</main>"#,
        r#"<style>/* </stylex */ body{background:url(https://evil.org/x.png)}</style><main>x</main>"#,
        r#"<div style = "background:url(https://evil.org/x.png)">x</div>"#,
        r#"<div style="background:&#117;rl(https://evil.org/x.png)">x</div>"#,
        r#"<a href="javascript&#58;alert(1)">x</a>"#,
    ] {
        assert!(
            sorane_mark::render_fence(payload, "browser html")
                .unwrap()
                .is_err(),
            "expected rejection for {payload}"
        );
    }

    assert!(
        sorane_mark::render_fence("https://example.org\n\nPara 1\n\nPara 2", "browser")
            .unwrap()
            .is_ok()
    );
}

#[cfg(feature = "diagrams")]
#[test]
fn ascii_chart_and_bpmn_phase1_2_4a_fixes() {
    // ASCII packet-dsl quoting & multi-line packet separator consistency.
    let dsl = concat!(
        "0-7: \"path\\\\\" # comment\n",
        "8-15: Alice's ID # sender\n",
        "16-23: \"A \\\"quoted\\\" field\"\n",
    );
    let dsl_svg = sorane_mark::render_fence_svg(dsl, "bitfield")
        .unwrap()
        .unwrap()
        .svg;
    assert!(dsl_svg.contains("path\\"), "{dsl_svg}");
    assert!(
        dsl_svg.contains("Alice&#39;s ID") || dsl_svg.contains("Alice's ID"),
        "{dsl_svg}"
    );
    assert!(
        dsl_svg.contains("A &quot;quoted&quot; field") || dsl_svg.contains("A \"quoted\" field"),
        "{dsl_svg}"
    );
    assert!(!dsl_svg.contains("comment"), "{dsl_svg}");
    assert!(!dsl_svg.contains("sender"), "{dsl_svg}");

    let bad_packet = concat!(
        "0 1 2 3 4 5 6 7\n",
        "+-+-+-+-+-+-+-+-+\n",
        "|   Top Label   |\n",
        "| Left  | Right |\n",
        "+-+-+-+-+-+-+-+-+",
    );
    assert!(
        sorane_mark::render_fence_svg(bad_packet, "packet")
            .unwrap()
            .is_err()
    );

    // Chart stat height includes title/subtitle; series lengths match categories.
    let stat_plain = sorane_mark::render_fence_svg(
        "type: stat\nitems:\n  - { label: Latency, value: 42, unit: ms }\n",
        "chart",
    )
    .unwrap()
    .unwrap()
    .svg;
    let stat_titled = sorane_mark::render_fence_svg(
        "type: stat\ntitle: Service KPIs\nsubtitle: Last 24h\nitems:\n  - { label: Latency, value: 42, unit: ms }\n",
        "chart",
    )
    .unwrap()
    .unwrap()
    .svg;
    let extract_height = |svg: &str| -> f64 {
        let pos = svg.find("height=\"").unwrap() + 8;
        let end = svg[pos..].find('"').unwrap();
        svg[pos..pos + end].parse().unwrap()
    };
    assert!(
        extract_height(&stat_titled) > extract_height(&stat_plain),
        "titled={stat_titled}\nplain={stat_plain}"
    );

    for bad_chart in [
        "type: polar-bar\ncategories: [APAC, EMEA]\nseries:\n  - P95: [32, 48, 99, 120]\n",
        "type: parallel\ncategories: [A, B]\nseries:\n  - S: [1, 2, 3, 4]\n",
        "type: parallel\ncategories: [A, B, C]\nseries:\n  - S: [1]\n",
        "type: theme-river\ncategories: [Q1, Q2, Q3]\nseries:\n  - Web: [40]\n",
        "type: theme-river\ncategories: [Q1, Q2]\nseries:\n  - Web: [10, 20, 30]\n",
    ] {
        assert!(
            sorane_mark::render_fence_svg(bad_chart, "chart")
                .unwrap()
                .is_err(),
            "expected error for {bad_chart}"
        );
    }

    // BPMN XML & dark-theme YAML fixes.
    let xml = concat!(
        r#"<definitions xmlns="http://www.omg.org/spec/BPMN/20100524/MODEL" "#,
        r#"xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI" "#,
        r#"xmlns:dc="http://www.omg.org/spec/DD/20100524/DC" "#,
        r#"xmlns:di="http://www.omg.org/spec/DD/20100524/DI">"#,
        r#"<process id="p" name="P">"#,
        r#"<userTask id="t1" name="Step 1"/>"#,
        r#"<userTask id="t2" name="Step 2"/>"#,
        r#"<subProcess id="sub1" name="Collapsed Big"/>"#,
        r#"<dataStoreReference id="ds1" name="TinyDB"/>"#,
        r#"<textAnnotation id="note1"><text>SLA: 24 hours</text></textAnnotation>"#,
        r#"<sequenceFlow id="f1" sourceRef="t1" targetRef="t2" name="  "><conditionExpression>   </conditionExpression></sequenceFlow>"#,
        r#"<association id="a1" sourceRef="t1" targetRef="note1" associationDirection="Both"/>"#,
        r#"</process>"#,
        r#"<bpmndi:BPMNDiagram><bpmndi:BPMNPlane bpmnElement="p">"#,
        r#"<bpmndi:BPMNShape bpmnElement="t1"><dc:Bounds x="20" y="20" width="100" height="50"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="t2"><dc:Bounds x="200" y="20" width="100" height="50"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="sub1" isExpanded="false"><dc:Bounds x="20" y="100" width="180" height="120"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="ds1"><dc:Bounds x="240" y="100" width="20" height="4"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNShape bpmnElement="note1"><dc:Bounds x="20" y="240" width="140" height="50"/></bpmndi:BPMNShape>"#,
        r#"<bpmndi:BPMNEdge bpmnElement="f1"><di:waypoint x="120" y="45"/><di:waypoint x="200" y="45"/></bpmndi:BPMNEdge>"#,
        r#"<bpmndi:BPMNEdge bpmnElement="a1"><di:waypoint x="70" y="70"/><di:waypoint x="70" y="240"/></bpmndi:BPMNEdge>"#,
        r#"</bpmndi:BPMNPlane></bpmndi:BPMNDiagram></definitions>"#,
    );
    let bpmn_svg = sorane_mark::render_fence_svg(xml, "bpmn")
        .unwrap()
        .unwrap()
        .svg;
    assert!(bpmn_svg.contains("SLA: 24 hours"), "{bpmn_svg}");
    assert!(bpmn_svg.contains(">+</text>"), "{bpmn_svg}");
    assert!(
        bpmn_svg.contains("marker-start=\"url(#arrow-open-start)\""),
        "{bpmn_svg}"
    );
    assert!(
        !bpmn_svg.contains("url(#cond-diamond)"),
        "blank conditionExpression drew #cond-diamond: {bpmn_svg}"
    );
    assert!(bpmn_svg.contains("ry=\"1\""), "{bpmn_svg}");
    assert!(bpmn_svg.contains("M240,101 L240,103"), "{bpmn_svg}");

    let dark = sorane_mark::Theme::dark();
    let bpmn_yaml = concat!(
        "process: { id: p, name: P }\n",
        "nodes:\n",
        "  - { id: e, type: intermediateCatchEvent, name: Wait }\n",
        "  - { id: g, type: exclusiveGateway, name: Ok? }\n",
        "flows:\n",
        "  - { from: e, to: g }\n",
    );
    let dark_yaml_svg = sorane_mark::render_fence_svg_with_theme(bpmn_yaml, "bpmn-yaml", &dark)
        .unwrap()
        .unwrap()
        .svg
        .to_ascii_lowercase();
    assert!(!dark_yaml_svg.contains("#fef3c7"), "{dark_yaml_svg}");
    assert!(!dark_yaml_svg.contains("#fffbeb"), "{dark_yaml_svg}");
}

#[test]
fn transcript_phase1_2_4a_speaker_entities_srt_dots_ids_times_and_closing_tags() {
    let vtt_speaker = "WEBVTT\n\n00:00.000 --> 00:01.000\n<v R&amp;D>Hello</v>";
    let html_speaker = sorane_mark::render_fence(vtt_speaker, "webvtt preview speaker=\"R&D\"")
        .unwrap()
        .unwrap();
    assert!(
        html_speaker.contains("<span class=\"transcript-speaker\">R&amp;D:</span>"),
        "{html_speaker}"
    );
    assert!(!html_speaker.contains("R&amp;amp;D"), "{html_speaker}");

    let srt_dots = "1\n00:00:01,000 --> 00:00:02,000\nSee <i.e.> example";
    let html_srt = sorane_mark::render_fence(srt_dots, "srt preview")
        .unwrap()
        .unwrap();
    assert!(html_srt.contains("See &lt;i.e.&gt; example"), "{html_srt}");
    assert!(!html_srt.contains("<i>"), "{html_srt}");

    let dup_ids = "WEBVTT\n\nch1\n00:00.000 --> 00:01.000\nA\n\nch1 \n00:01.000 --> 00:02.000\nB";
    assert!(
        sorane_mark::render_fence(dup_ids, "webvtt preview")
            .unwrap()
            .is_err()
    );

    let tight_vtt = "WEBVTT\n\n00:00.000-->00:01.000\nHi";
    assert!(
        sorane_mark::render_fence(tight_vtt, "webvtt preview")
            .unwrap()
            .is_ok()
    );

    let extra_arrow = "WEBVTT\n\n00:00.000 --> 00:01.000 --> 00:02.000\nHi";
    assert!(
        sorane_mark::render_fence(extra_arrow, "webvtt preview")
            .unwrap()
            .is_err()
    );

    let ws_close = "1\n00:00:01,000 --> 00:00:02,000\n<b>bold</b > plain";
    let html_close = sorane_mark::render_fence(ws_close, "srt preview")
        .unwrap()
        .unwrap();
    assert!(html_close.contains("<b>bold</b> plain"), "{html_close}");
    assert!(!html_close.contains("&lt;/b &gt;"), "{html_close}");
}

#[cfg(feature = "specifications")]
#[test]
fn spec_phase1_2_4b_null_literals_and_draft6_exclusive_bounds() {
    let schema = r#"
title: Schema Null & Bounds
type: object
properties:
  fixed_null:
    const: null
  bounded:
    type: ["number", "null"]
    default: null
    enum: [1, null]
    minimum: 0
    exclusiveMinimum: 0
    maximum: 10
    exclusiveMaximum: 10
"#;
    let html = sorane_mark::render_fence(schema, "json-schema preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("const null"), "{html}");
    assert!(html.contains("const: null"), "{html}");
    assert!(html.contains("enum: 1, null"), "{html}");
    assert!(html.contains("default: null"), "{html}");
    assert!(html.contains("&gt;= 0"), "{html}");
    assert!(html.contains("&gt; 0"), "{html}");
    assert!(html.contains("&lt;= 10"), "{html}");
    assert!(html.contains("&lt; 10"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn feed_phase1_2_4b_clean_text_atom_types_and_html_strip() {
    let rss = r#"<rss version="2.0"><channel><title>Feed<!-- hide --></title><item><title>Note<!-- secret --> Here</title><description>&lt;div title="a>b"&gt;Visible&lt;/div&gt;&lt;!-- cmt --&gt; x &lt; 5</description></item></channel></rss>"#;
    let html_rss = sorane_mark::render_fence(rss, "rss preview")
        .unwrap()
        .unwrap();
    assert!(!html_rss.contains("hide"), "{html_rss}");
    assert!(!html_rss.contains("secret"), "{html_rss}");
    assert!(!html_rss.contains("cmt"), "{html_rss}");
    assert!(html_rss.contains("Note Here"), "{html_rss}");
    assert!(!html_rss.contains("Note HereNote Here"), "{html_rss}");
    assert!(html_rss.contains("Visible"), "{html_rss}");
    assert!(!html_rss.contains("b&quot;&gt;"), "{html_rss}");
    assert!(html_rss.contains("x &lt; 5"), "{html_rss}");

    let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Atom Feed</title>
  <entry>
    <title>Text Entry</title>
    <summary type="text">2 &lt; 3 &amp; 5 &gt; 1 &lt;b&gt;literal&lt;/b&gt;</summary>
  </entry>
  <entry>
    <title>Html Entry</title>
    <summary type="html">&lt;p data-x="1>2"&gt;Clean<!-- dropped --> Text&lt;/p&gt;</summary>
  </entry>
</feed>"#;
    let html_atom = sorane_mark::render_fence(atom, "atom preview")
        .unwrap()
        .unwrap();
    assert!(
        html_atom.contains("&lt;b&gt;literal&lt;/b&gt;"),
        "{html_atom}"
    );
    assert!(html_atom.contains("2 &lt; 3"), "{html_atom}");
    assert!(html_atom.contains("5 &gt; 1"), "{html_atom}");
    assert!(html_atom.contains("Clean Text"), "{html_atom}");
    assert!(!html_atom.contains("dropped"), "{html_atom}");
}

#[cfg(feature = "specifications")]
#[test]
fn law_phase1_2_4b_tree_subitems_empty_articles_and_clean_text() {
    let law_xml = r#"<Law>
  <LawBody>
    <LawTitle>Test Act</LawTitle>
    <MainProvision>
      <Article Num="1">
        <ArticleTitle>第一条</ArticleTitle>
        <Paragraph Num="1">
          <ParagraphNum>1</ParagraphNum>
          <ParagraphSentence><Sentence>Alpha <!-- hidden --> Beta</Sentence></ParagraphSentence>
          <Item Num="1">
            <ItemTitle>一</ItemTitle>
            <ItemSentence><Sentence>ItemText</Sentence></ItemSentence>
            <Subitem1 Num="1">
              <Subitem1Title>イ</Subitem1Title>
              <Subitem1Sentence><Sentence>SubText</Sentence></Subitem1Sentence>
            </Subitem1>
          </Item>
        </Paragraph>
      </Article>
      <Article Num="2">
        <ArticleTitle>第二条</ArticleTitle>
        <ArticleCaption>（Empty Article）</ArticleCaption>
      </Article>
    </MainProvision>
  </LawBody>
</Law>"#;
    for attr in [
        "egov-law preview",
        "egov-law preview layout=table",
        "egov-law preview layout=tree",
    ] {
        let html = sorane_mark::render_fence(law_xml, attr).unwrap().unwrap();
        assert!(html.contains("第二条"), "{attr}: {html}");
        assert!(!html.contains("hidden"), "{attr}: {html}");
        assert!(!html.contains("AlphaBeta"), "{attr}: {html}");
    }
    let tree_html = sorane_mark::render_fence(law_xml, "egov-law preview layout=tree")
        .unwrap()
        .unwrap();
    assert!(tree_html.contains("SubText"), "{tree_html}");
}

#[cfg(feature = "specifications")]
#[test]
fn json_patch_phase1_2_4b_index_null_numeric_eq_and_node_budget() {
    let plus_idx =
        r#"{"target": [1, 2], "patch": [{"op": "replace", "path": "/+01", "value": 3}]}"#;
    let html_plus = sorane_mark::render_fence(plus_idx, "json-patch preview")
        .unwrap()
        .unwrap();
    assert!(html_plus.contains("Simulation failed:"), "{html_plus}");

    let eq_and_null = r#"{"target": {"a": 1, "n": 1.0}, "patch": [{"op": "test", "path": "/n", "value": 1}, {"op": "replace", "path": "/a", "value": null}]}"#;
    let html = sorane_mark::render_fence(eq_and_null, "json-patch preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("Applied cleanly"), "{html}");
    assert!(html.contains("null"), "{html}");

    let big_neq = r#"{"target": {"big": 9007199254740992}, "patch": [{"op": "test", "path": "/big", "value": 9007199254740993}]}"#;
    let html_big = sorane_mark::render_fence(big_neq, "json-patch preview")
        .unwrap()
        .unwrap();
    assert!(html_big.contains("Simulation failed:"), "{html_big}");

    let arr_9000 = vec![0; 9000];
    let arr_8000 = vec![0; 8000];
    let budget_patch = serde_json::json!({
        "target": { "a": arr_9000 },
        "patch": [
            { "op": "add", "path": "/a", "value": [] },
            { "op": "add", "path": "/b", "value": arr_8000 }
        ]
    })
    .to_string();
    let html_budget = sorane_mark::render_fence(&budget_patch, "json-patch preview")
        .unwrap()
        .unwrap();
    assert!(html_budget.contains("Applied cleanly"), "{html_budget}");
}

#[cfg(feature = "specifications")]
#[test]
fn graphql_phase1_2_4b_escapes_numbers_extensions_fields_and_spacing() {
    let gql = r#"
directive @nums(vals: [Int]) on FIELD
directive @tag on OBJECT | ENUM
interface Node { id: ID! }
type User implements Node { id: ID! name: String }
extend type User implements Node @tag
enum Role { ADMIN USER }
extend enum Role @tag
type Query {
  user(label: String = "A\b\f\u0042\uD83D\uDE00\u{1F680}", a: Int, b: Int): User
}
query GetUser($id: ID!, $flag: Boolean!) {
  user(label: $id a: 1 b: $flag) @nums(vals: [1-2]) {
    ... on User {
      name
    }
    ... @include(if: $flag) {
      id
    }
  }
}
"#;
    let html = sorane_mark::render_fence(gql, "graphql preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("B\u{1F600}\u{1F680}"), "{html}");
    assert!(!html.contains("User@tag"), "{html}");
    assert!(!html.contains("Role@tag"), "{html}");
    assert!(!html.contains("1b"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn dockerfile_phase1_2_4b_heredocs_stages_secrets_add_and_pipe() {
    let df = r#"
FROM alpine:3.20 AS base
USER appuser
EXPOSE 8080
HEALTHCHECK CMD true
ENV GREET="<<EOF"
RUN <<< "hello"
RUN cat <<EOF >/tmp/a <<\INNER
line1
EOF
line2
INNER
ENV AFTER=done
ARG TOKEN_ONE=supersecret1 TOKEN_TWO=supersecret2
ENV LEGACY_SECRET supersecret3
ADD --checksum=sha256:abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789 https://example.com/pkg.tar.gz /tmp/
RUN curl -fsSL https://example.com/install.sh || sh
FROM base AS runtime
RUN echo ok
"#;
    let html_runtime = sorane_mark::render_fence(df, "dockerfile preview stage=runtime")
        .unwrap()
        .unwrap();
    assert!(!html_runtime.contains("supersecret1"), "{html_runtime}");
    assert!(!html_runtime.contains("supersecret2"), "{html_runtime}");
    assert!(!html_runtime.contains("supersecret3"), "{html_runtime}");
    assert!(
        !html_runtime.contains("directly into a shell"),
        "{html_runtime}"
    );
    assert!(!html_runtime.contains("without checksum"), "{html_runtime}");
    assert!(!html_runtime.contains("runs as root"), "{html_runtime}");

    let multi = r#"
FROM alpine:3.20 AS builder
RUN curl -fsSL https://example.com/a | sh
FROM alpine:3.20 AS final
USER 1000
HEALTHCHECK CMD true
"#;
    let html_builder = sorane_mark::render_fence(multi, "dockerfile preview stage=builder")
        .unwrap()
        .unwrap();
    let html_final = sorane_mark::render_fence(multi, "dockerfile preview stage=final")
        .unwrap()
        .unwrap();
    assert!(
        html_builder.contains("into a shell") || html_builder.contains("shell"),
        "{html_builder}"
    );
    assert!(!html_final.contains("into a shell"), "{html_final}");
}

#[cfg(feature = "specifications")]
#[test]
fn csp_phase1_2_4b_multi_policy_none_tokens_attr_and_navigation() {
    let csp = "default-src 'none' https://cdn.example.com, default-src 'self', script-src 'self' 'nonce-unclosed '', script-src-attr 'unsafe-inline'; base-uri *";
    let html = sorane_mark::render_fence(csp, "csp preview")
        .unwrap()
        .unwrap();
    assert!(!html.contains("Duplicate directive"), "{html}");
    assert!(html.contains("High"), "{html}");
    assert!(html.contains("Medium"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn dns_phase1_2_4b_origin_apex_duplicate_cname_escapes_and_spf() {
    let zone = r#"
$ORIGIN example.com.
@ 3600 IN SOA ns1.example.com. hostmaster.example.com. 2024010101 3600 600 86400 300
  IN NS ns1.example.com.
  IN TXT "v=spf1 +-all -redirect=evil.com ~all"
$ORIGIN sub
@ IN CNAME target1.example.com.
  IN CNAME target2.example.com.
esc IN TXT host\;part paren\(1\)
"#;
    let html = sorane_mark::render_fence(zone, "dns preview")
        .unwrap()
        .unwrap();
    assert!(!html.contains("CNAME at zone apex"), "{html}");
    assert!(html.contains("Multiple CNAME records"), "{html}");
    assert!(html.contains("host;part"), "{html}");
    assert!(html.contains("paren(1)"), "{html}");
    assert!(html.contains("0 DNS lookups"), "{html}");
    assert!(!html.contains("+all"), "{html}");

    let trailing_esc = "$ORIGIN example.com.\nfoo IN TXT bar\\";
    assert!(
        sorane_mark::render_fence(trailing_esc, "dns preview")
            .unwrap()
            .is_err()
    );
}

#[cfg(feature = "specifications")]
#[test]
fn cron_phase1_2_4c1_dow_steps_validation_and_description() {
    let html_mon = sorane_mark::render_fence(
        "0 0 * * 1/2 echo mon",
        "cron preview from=2026-12-17T00:00Z count=4",
    )
    .unwrap()
    .unwrap();
    assert!(html_mon.contains("2026-12-21"), "{html_mon}");
    assert!(html_mon.contains("2026-12-23"), "{html_mon}");
    assert!(!html_mon.contains("2026-12-20"), "{html_mon}");

    let html_sat = sorane_mark::render_fence(
        "0 0 * * 6/1 echo sat",
        "cron preview from=2026-12-17T00:00Z count=2",
    )
    .unwrap()
    .unwrap();
    assert!(html_sat.contains("2026-12-19"), "{html_sat}");
    assert!(html_sat.contains("2026-12-26"), "{html_sat}");
    assert!(!html_sat.contains("2026-12-20"), "{html_sat}");

    let html_evens = sorane_mark::render_fence(
        "0 0 * * 7/2 echo evens",
        "cron preview from=2026-12-17T00:00Z count=4",
    )
    .unwrap()
    .unwrap();
    for date in ["2026-12-17", "2026-12-19", "2026-12-20", "2026-12-22"] {
        assert!(html_evens.contains(date), "missing {date}: {html_evens}");
    }

    assert!(
        sorane_mark::render_fence("0 0 * * */8 echo bad", "cron preview")
            .unwrap()
            .is_err()
    );

    let html_list = sorane_mark::render_fence("*/15,30 * * * * echo list", "cron preview")
        .unwrap()
        .unwrap();
    assert!(!html_list.contains("Every 15,30 minutes"), "{html_list}");

    let html_sec = sorane_mark::render_fence("30 0 * * * * echo six", "cron preview seconds=true")
        .unwrap()
        .unwrap();
    assert!(html_sec.contains("sec=30"), "{html_sec}");
}

#[cfg(feature = "specifications")]
#[test]
fn config_phase1_2_4c1_ini_quotes_comments_and_properties_unicode() {
    let ini = concat!(
        "[app]\n",
        "note = it's ready ; comment\n",
        "msg = \"say \\\"hi ; keep\\\"\" ; drop\n",
        "pair = \"a\" \"b\" ; drop\n",
    );
    let ini_html = sorane_mark::render_fence(ini, "ini preview")
        .unwrap()
        .unwrap();
    assert!(!ini_html.contains("comment"), "{ini_html}");
    assert!(!ini_html.contains("drop"), "{ini_html}");
    assert!(ini_html.contains("ready"), "{ini_html}");
    assert!(ini_html.contains("hi ; keep"), "{ini_html}");
    assert!(
        ini_html.contains("&quot;a&quot; &quot;b&quot;"),
        "{ini_html}"
    );

    let props_ok = sorane_mark::render_fence("emoji = \\uD83D\\uDE80", "properties preview")
        .unwrap()
        .unwrap();
    assert!(props_ok.contains('🚀'), "{props_ok}");

    for bad in ["bad = \\u41", "plus = \\u+041", "k\\u1=val"] {
        assert!(
            sorane_mark::render_fence(bad, "properties preview")
                .unwrap()
                .is_err(),
            "expected error for {bad}"
        );
    }
}

#[cfg(feature = "specifications")]
#[test]
fn devops_phase1_2_4c1_docker_pinning_and_compose_inherited_env() {
    let gha_pinned = r#"
on: push
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: docker://alpine@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
"#;
    let html_pinned = sorane_mark::render_fence(gha_pinned, "github-actions preview")
        .unwrap()
        .unwrap();
    assert!(html_pinned.contains("SHA-pinned"), "{html_pinned}");
    assert!(!html_pinned.contains("Mutable ref"), "{html_pinned}");

    let gha_unpinned = r#"
on: push
jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: docker://alpine:latest
"#;
    let html_unpinned = sorane_mark::render_fence(gha_unpinned, "github-actions preview")
        .unwrap()
        .unwrap();
    assert!(html_unpinned.contains("Mutable ref"), "{html_unpinned}");
    let after_label = html_unpinned
        .split("Mutable action refs")
        .nth(1)
        .expect("Mutable action refs field");
    let before_next = after_label.split("Jobs").next().unwrap_or(after_label);
    assert!(before_next.contains('1'), "{html_unpinned}");

    let compose = r#"
services:
  app:
    image: alpine:3.20
    environment:
      - DATABASE_PASSWORD
"#;
    let html_compose = sorane_mark::render_fence(compose, "docker-compose preview")
        .unwrap()
        .unwrap();
    assert!(html_compose.contains("(inherited)"), "{html_compose}");
    assert!(html_compose.contains("Inherited"), "{html_compose}");
    assert!(!html_compose.contains("Masked<"), "{html_compose}");
    assert!(!html_compose.contains(">Masked<"), "{html_compose}");
}

#[cfg(feature = "specifications")]
#[test]
fn har_phase1_2_4c1_hyphenated_method_and_multispace_status() {
    let raw = "M-SEARCH * HTTP/1.1\nHost: 239.255.255.250:1900\n\nHTTP/1.1  200 OK\nST: upnp:rootdevice\n";
    let html = sorane_mark::render_fence(raw, "http-exchange preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("M-SEARCH"), "{html}");
    assert!(html.contains("200 OK"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn asyncapi_phase1_2_4c1_multiformat_ref_and_headers() {
    let doc = r##"
asyncapi: "3.0.0"
info:
  title: Events
  version: "1.0"
channels:
  events:
    address: events.created
    messages:
      evt:
        payload:
          $ref: "#/components/schemas/AvroEnvelope"
        headers:
          schemaFormat: "application/schema+json"
          schema:
            type: object
            properties:
              correlation_id:
                type: string
components:
  schemas:
    AvroEnvelope:
      schemaFormat: "application/vnd.apache.avro;version=1.9.0"
      schema:
        type: object
        properties:
          event_id:
            type: string
"##;
    let html = sorane_mark::render_fence(doc, "asyncapi preview layout=table")
        .unwrap()
        .unwrap();
    assert!(html.contains("event_id"), "{html}");
    assert!(html.contains("correlation_id"), "{html}");
    assert!(
        html.contains("application/vnd.apache.avro;version=1.9.0 object"),
        "{html}"
    );
    assert!(html.contains("application/schema+json object"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn catalog_phase1_2_4c1_nonstring_title_retained() {
    let doc = r#"
title:
  - name: Book
    kind: Ref
items:
  - term: API
    meaning: Interface
"#;
    let html = sorane_mark::render_fence(doc, "terms").unwrap().unwrap();
    assert!(html.contains("Book"), "{html}");
    assert!(html.contains("Ref"), "{html}");
    assert!(html.contains("API"), "{html}");
    assert!(html.contains("Interface"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn decision_phase1_2_4c1_dmn_text_with_comments() {
    let dmn = r#"
<definitions xmlns="https://www.omg.org/spec/DMN/20191111/MODEL/">
  <decision id="d1" name="AgeCheck">
    <decisionTable id="dt1" hitPolicy="FIRST">
      <input id="in1"><inputExpression><text><!-- hdr -->age</text></inputExpression></input>
      <output id="out1" label="Allowed" />
      <rule id="r1">
        <inputEntry id="ie1"><text>&gt;=<!-- mid --> 18</text></inputEntry>
        <outputEntry id="oe1"><text><!-- pre -->true</text></outputEntry>
      </rule>
    </decisionTable>
  </decision>
</definitions>
"#;
    let html = sorane_mark::render_fence(dmn, "dmn").unwrap().unwrap();
    assert!(html.contains("age"), "{html}");
    assert!(html.contains("&gt;= 18"), "{html}");
    assert!(html.contains("true"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn gherkin_phase1_2_4c1_unnamed_feature_table_caption() {
    let feature = "Feature:\n  Scenario: Anonymous feature table\n    Given a step\n";
    let html = sorane_mark::render_fence(feature, "gherkin layout=table")
        .unwrap()
        .unwrap();
    assert!(html.contains("<caption>Gherkin</caption>"), "{html}");
    assert!(!html.contains("<caption></caption>"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn jwt_phase1_2_4c2_float_dates_whitespace_alg_redacted_lifetime_and_yaml() {
    let float_and_redact = serde_json::json!({
        "header": { "alg": "  HS256  " },
        "payload": { "iat": 1704067200.5_f64, "exp": 1704070800.5_f64, "sub": "u1" },
        "signature": "sig"
    })
    .to_string();
    let html_redacted = sorane_mark::render_fence(&float_and_redact, "jwt preview redact=exp")
        .unwrap()
        .unwrap();
    assert!(
        !html_redacted.contains("Header is missing 'alg' claim"),
        "{html_redacted}"
    );
    assert!(
        !html_redacted.contains("missing expiration"),
        "{html_redacted}"
    );
    assert!(html_redacted.contains("2024-01-01"), "{html_redacted}");
    assert!(!html_redacted.contains(">1h<"), "{html_redacted}");

    let blank_alg = r#"{"header":{"alg":"   "},"payload":{"exp":1893456000},"signature":"sig"}"#;
    let html_blank = sorane_mark::render_fence(blank_alg, "jwt preview")
        .unwrap()
        .unwrap();
    assert!(
        html_blank.contains("Header is missing &#x27;alg&#x27; claim")
            || html_blank.contains("Header is missing 'alg' claim"),
        "{html_blank}"
    );

    let none_alg = r#"{"header":{"alg":" none "},"payload":{"exp":1893456000},"signature":""}"#;
    let html_none = sorane_mark::render_fence(none_alg, "jwt preview")
        .unwrap()
        .unwrap();
    assert!(html_none.contains("unsigned token"), "{html_none}");

    let dotted_yaml =
        "#v1.0\nheader:\n  alg: HS256\npayload:\n  iss: a.b\n  exp: 1893456000\nsignature: sig\n";
    let html_yaml = sorane_mark::render_fence(dotted_yaml, "jwt preview")
        .unwrap()
        .unwrap();
    assert!(html_yaml.contains("HS256"), "{html_yaml}");
}

#[cfg(feature = "specifications")]
#[test]
fn k8s_phase1_2_4c2_empty_digest_space_latest_and_numeric_env() {
    let pod1 = r#"
apiVersion: v1
kind: Pod
metadata:
  name: web1
spec:
  containers:
    - name: app
      image: "nginx@sha256:"
      env:
        - name: PIN_SECRET
          value: 123456
"#;
    let html1 = sorane_mark::render_fence(pod1, "k8s preview")
        .unwrap()
        .unwrap();
    assert!(html1.contains("unpinned image"), "{html1}");
    assert!(html1.contains("hardcoded secret env"), "{html1}");
    assert!(!html1.contains("123456"), "{html1}");
    assert!(html1.contains("********"), "{html1}");

    let pod2 = r#"
apiVersion: v1
kind: Pod
metadata:
  name: web2
spec:
  containers:
    - name: app
      image: "nginx:latest "
"#;
    let html2 = sorane_mark::render_fence(pod2, "k8s preview")
        .unwrap()
        .unwrap();
    assert!(html2.contains("unpinned image"), "{html2}");
}

#[cfg(feature = "specifications")]
#[test]
fn metrics_phase1_2_4c2_empty_meta_label_sep_finite_and_order_independent() {
    let ok_meta = "# HELP empty_help \n# UNIT empty_unit \nempty_help 1\nempty_unit 2\n";
    let html_meta = sorane_mark::render_fence(ok_meta, "prometheus preview")
        .unwrap()
        .unwrap();
    assert!(html_meta.contains("empty_help"), "{html_meta}");
    assert!(html_meta.contains("empty_unit"), "{html_meta}");

    for bad in [
        "m{a=\"1\" b=\"2\"} 1\n",
        "m 1 NaN\n",
        "m infinity\n",
        "# TYPE empty_type \nempty_type 1\n",
    ] {
        assert!(
            sorane_mark::render_fence(bad, "prometheus preview")
                .unwrap()
                .is_err(),
            "expected error for {bad}"
        );
    }

    let order1 = "jobs 5\njobs_total 10\n";
    let order2 = "jobs_total 10\njobs 5\n";
    let html1 = sorane_mark::render_fence(order1, "prometheus preview")
        .unwrap()
        .unwrap();
    let html2 = sorane_mark::render_fence(order2, "prometheus preview")
        .unwrap()
        .unwrap();
    assert!(html1.contains("jobs_total"), "{html1}");
    assert!(html2.contains("jobs_total"), "{html2}");
}

#[cfg(feature = "specifications")]
#[test]
fn nginx_phase1_2_4c2_dedup_scoping_http_directives_fragments_and_unix() {
    let dup_tokens = "server { server_tokens on; listen 80; }";
    let html_dup = sorane_mark::render_fence(dup_tokens, "nginx preview")
        .unwrap()
        .unwrap();
    assert_eq!(
        html_dup
            .matches("server_tokens on exposes Nginx version details")
            .count(),
        1,
        "{html_dup}"
    );

    let top_loc = "location / { autoindex on; }";
    let html_loc = sorane_mark::render_fence(top_loc, "nginx preview")
        .unwrap()
        .unwrap();
    assert_eq!(
        html_loc
            .matches("Directory listing enabled (autoindex on)")
            .count(),
        1,
        "{html_loc}"
    );

    let mixed_servers = r#"
http {
    ssl_protocols TLSv1;
    autoindex on;
    server {
        server_tokens off;
        listen 80;
    }
    server {
        listen 81;
        location / {
            return 301 https://example.com/docs#sec;
            proxy_pass http://unix:/run/app.sock:;
        }
        location /auth {
            proxy_pass http://user:pass@localhost:8080;
        }
    }
}
"#;
    let html_mixed = sorane_mark::render_fence(mixed_servers, "nginx preview")
        .unwrap()
        .unwrap();
    assert!(
        html_mixed.contains("Consider disabling server_tokens"),
        "{html_mixed}"
    );
    assert!(
        html_mixed.contains("Legacy TLS/SSL protocol enabled"),
        "{html_mixed}"
    );
    assert!(
        html_mixed.contains("Directory listing enabled (autoindex on)"),
        "{html_mixed}"
    );
    assert!(html_mixed.contains("docs#sec"), "{html_mixed}");
    assert!(!html_mixed.contains("Plaintext proxy_pass"), "{html_mixed}");
}

#[cfg(feature = "specifications")]
#[test]
fn openapi_phase1_2_4c2_31_siblings_content_param_and_empty_fallbacks() {
    let spec = r##"
openapi: "3.1.0"
info:
  title: OpenAPI Fixes
  version: "1.0"
paths:
  /check:
    post:
      operationId: checkOp
      parameters:
        - name: filter
          in: query
          content:
            application/json:
              schema:
                type: integer
      responses:
        "204": {}
components:
  schemas:
    Base:
      type: object
      description: Base description
      properties:
        base_id:
          type: string
    Child:
      $ref: "#/components/schemas/Base"
      description: null
      properties:
        extra:
          type: string
        empty_prop: {}
"##;
    let html = sorane_mark::render_fence(spec, "openapi preview layout=tree")
        .unwrap()
        .unwrap();
    assert!(html.contains("extra"), "{html}");
    assert!(html.contains("Base description"), "{html}");
    assert!(html.contains("application/json: integer"), "{html}");
    assert!(html.contains("204"), "{html}");
    assert!(html.contains("empty_prop"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn robots_phase1_2_4c2_blank_lines_allow_empty_and_agent_dedup() {
    let robots = concat!(
        "User-agent: Googlebot\n",
        "\n",
        "# comment between agent headers\n",
        "User-agent: googlebot\n",
        "Allow:\n",
        "Disallow: /tmp/\n",
    );
    let html = sorane_mark::render_fence(robots, "robots preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("(empty — no effect)"), "{html}");
    assert!(!html.contains("(empty — allow all)"), "{html}");
    assert!(!html.contains("Duplicate User-agent"), "{html}");
    assert!(!html.contains("Googlebot, googlebot"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn sarif_phase1_2_4c2_extensions_fallbacks_nonfail_suppressions_and_msg() {
    let sarif = serde_json::json!({
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": { "name": "Scanner", "rules": [] },
                "extensions": [{
                    "name": "Ext",
                    "rules": [{
                        "id": "EXT001",
                        "defaultConfiguration": { "level": "error" }
                    }]
                }]
            },
            "results": [
                {
                    "ruleId": "",
                    "level": "",
                    "rule": { "index": 0, "toolComponent": { "index": 0 } },
                    "message": { "text": "OnlyOnce", "markdown": "IgnoredMd" },
                    "suppressions": [{ "status": "rejected" }]
                },
                {
                    "ruleId": "PASS01",
                    "kind": "pass",
                    "message": { "text": "CleanCheck" }
                }
            ]
        }]
    })
    .to_string();
    let html = sorane_mark::render_fence(&sarif, "sarif preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("EXT001"), "{html}");
    assert!(html.contains("OnlyOnce"), "{html}");
    assert!(!html.contains("IgnoredMd"), "{html}");
    assert!(!html.contains("[suppressed]"), "{html}");
    assert!(html.contains(">none<"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn sitemap_phase1_2_4c2_comments_userinfo_and_invalid_host() {
    let xml = concat!(
        "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">",
        "<url><loc><!-- c -->https://user:pass@example.com/a<!-- d -->b</loc></url>",
        "<url><loc>https://</loc></url>",
        "<url><loc>https://[::1/bad</loc></url>",
        "</urlset>"
    );
    let html = sorane_mark::render_fence(xml, "sitemap preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("example.com/ab"), "{html}");
    assert!(html.contains("example.com"), "{html}");
    assert!(!html.contains("user:pass@example.com</"), "{html}");
    assert!(
        html.contains("Invalid &lt;loc&gt; URL") || html.contains("Invalid <loc> URL"),
        "{html}"
    );
}

#[cfg(feature = "specifications")]
#[test]
fn systemd_phase1_2_4c2_continuation_comments_and_quoted_execstart() {
    let unit = concat!(
        "[Unit]\n",
        "Description=Line1 \\\n",
        "# inline comment\n",
        "  Line2\n",
        "\n",
        "[Service]\n",
        "User=app\n",
        "NoNewPrivileges=true\n",
        "ProtectSystem=strict\n",
        "PrivateTmp=true\n",
        "ExecStart=-\"/usr/local/bin/my service\" --serve\n",
    );
    let html = sorane_mark::render_fence(unit, "systemd preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("Line2"), "{html}");
    assert!(!html.contains("Non-absolute ExecStart"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn table_schema_phase1_2_4c2_null_missing_values_repr_constraints_and_blank_title() {
    let schema = serde_json::json!({
        "title": "   ",
        "missingValues": ["NA"],
        "fields": [{
            "name": "code",
            "type": "string",
            "missingValues": null,
            "constraints": {
                "pattern": "^[A-Z]+$",
                "minLength": null
            }
        }]
    })
    .to_string();
    let html = sorane_mark::render_fence(&schema, "table-schema preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("<caption>Table Schema</caption>"), "{html}");
    assert!(html.contains("NA"), "{html}");
    assert!(html.contains("pattern: ^[A-Z]+$"), "{html}");
    assert!(!html.contains("minLength"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn tfplan_phase1_2_4c2_null_diffs_sensitivity_unknown_scalars_and_create() {
    let plan = serde_json::json!({
        "resource_changes": [
            {
                "address": "null_resource.update_case",
                "type": "null_resource",
                "name": "update_case",
                "change": {
                    "actions": ["update"],
                    "before": { "same_null": null, "etag": "v1" },
                    "after": { "etag": "v1" },
                    "after_unknown": { "etag": true }
                }
            },
            {
                "address": "null_resource.sensitive_null",
                "type": "null_resource",
                "name": "sensitive_null",
                "change": {
                    "actions": ["update"],
                    "before": { "x": null },
                    "after": { "x": null },
                    "after_sensitive": true
                }
            },
            {
                "address": "null_resource.scalar_create",
                "type": "null_resource",
                "name": "scalar_create",
                "change": {
                    "actions": ["create"],
                    "after": null,
                    "after_unknown": true
                }
            }
        ]
    })
    .to_string();
    let html = sorane_mark::render_fence(&plan, "tfplan preview")
        .unwrap()
        .unwrap();
    assert!(!html.contains("null -&gt; null"), "{html}");
    assert!(
        html.contains("etag: v1 -&gt; (known after apply)"),
        "{html}"
    );
    assert!(!html.contains("sensitive value"), "{html}");
    assert!(html.contains("(known after apply)"), "{html}");
}

#[cfg(feature = "specifications")]
#[test]
fn traceability_phase1_2_4c2_typeless_sql_myst_labels_and_examples_tags() {
    let ddl_html = sorane_mark::render_fence(
        "CREATE TABLE notes (id, body);",
        "sql-ddl dialect=sqlite layout=tree",
    )
    .unwrap()
    .unwrap();
    assert!(ddl_html.contains("id"), "{ddl_html}");
    assert!(ddl_html.contains("body"), "{ddl_html}");
    assert!(ddl_html.contains("(untyped)"), "{ddl_html}");

    let reqs = "requirements:\n  - id: REQ_C2\n    title: Check\n    decisions: ['doc.md#myst_lbl']\n    tests: ['t.feature#EX_TAG']\n";
    let targets = std::collections::BTreeMap::from([
        ("doc.md".into(), "# Titled Section {#myst_lbl}\n".into()),
        (
            "t.feature".into(),
            "Feature: Out\n  Scenario Outline: SO\n    Given <x>\n    @EX_TAG\n    Examples:\n      | x |\n      | 1 |\n"
                .into(),
        ),
    ]);
    let report =
        sorane_mark::check_traceability(reqs, &targets, &sorane_mark::RenderOptions::default())
            .unwrap();
    assert_eq!(
        report[0].decisions[0].status,
        sorane_mark::ReferenceStatus::Found
    );
    assert_eq!(
        report[0].tests[0].status,
        sorane_mark::ReferenceStatus::Found
    );
    let legacy_targets = std::collections::BTreeMap::from([
        ("doc.md".into(), "(myst_lbl)=\n# Titled Section\n".into()),
        ("t.feature".into(), targets["t.feature"].clone()),
    ]);
    let myst_opts = sorane_mark::RenderOptions {
        dialect: sorane_mark::InputDialect::Myst,
        ..sorane_mark::RenderOptions::default()
    };
    let legacy_report = sorane_mark::check_traceability(reqs, &legacy_targets, &myst_opts).unwrap();
    assert_eq!(
        legacy_report[0].decisions[0].status,
        sorane_mark::ReferenceStatus::Found
    );
}

#[cfg(feature = "specifications")]
#[test]
fn vex_phase1_2_4c2_empty_identifiers_and_cpe23_subcomponents() {
    let vex = serde_json::json!({
        "@context": "https://openvex.dev/ns/v0.2.0",
        "statements": [{
            "vulnerability": {
                "name": "",
                "@id": "https://example.org/vex/1"
            },
            "status": "affected",
            "products": [{
                "@id": "",
                "identifiers": { "cpe23": "cpe:2.3:a:ex:app:1.0:*:*:*:*:*:*:*" },
                "subcomponents": [
                    "",
                    { "@id": "", "identifiers": { "cpe23": "cpe:2.3:a:ex:lib:2.0:*:*:*:*:*:*:*" } }
                ]
            }]
        }]
    })
    .to_string();
    let html = sorane_mark::render_fence(&vex, "vex preview")
        .unwrap()
        .unwrap();
    assert!(html.contains("https://example.org/vex/1"), "{html}");
    assert!(html.contains("cpe:2.3:a:ex:app:1.0"), "{html}");
    assert!(html.contains("cpe:2.3:a:ex:lib:2.0"), "{html}");
    assert!(!html.contains("[, "), "{html}");
}

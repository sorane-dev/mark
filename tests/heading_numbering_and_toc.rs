// SPDX-License-Identifier: MIT OR Apache-2.0

//! Integration tests for Phase B heading auto-numbering & multi-level publication TOC.

use sorane_mark::{
    ProjectConfig, PublicationConfig, PublicationTocChapter, PublicationTocHeading, RenderOptions,
    SchemaTarget, StandaloneOptions, WritingMode, build_paged_media_css,
    build_shared_publication_css, extract_chapter_publication_meta, extract_toc_headings,
    find_auto_toc_insert_index, generate_publication_toc_html, json_schema, render,
    render_standalone, should_include_chapter_in_toc,
};

#[test]
fn publication_config_defaults_and_schema_include_new_fields() {
    let default_cfg = PublicationConfig::default();
    assert_eq!(default_cfg.toc_depth, 2);
    assert!(!default_cfg.heading_numbers);
    assert_eq!(default_cfg.heading_number_depth, 3);
    assert!(!default_cfg.frontmatter_roman_pages);

    let toml_src = r#"
[publication]
title = "Test Book"
lang = "ja"
toc_depth = 3
heading_numbers = true
heading_number_depth = 4
heading_number_style = "chapter-ja"
chapter_counter_style = "japanese-informal"
appendix_counter_style = "upper-alpha"
frontmatter_roman_pages = true
entries = ["cover.md", ":toc", "ch1.md"]
"#;
    let proj = ProjectConfig::from_toml(toml_src).expect("valid TOML");
    let pub_cfg = proj.publication.expect("publication section");
    assert_eq!(pub_cfg.toc_depth, 3);
    assert!(pub_cfg.heading_numbers);
    assert_eq!(pub_cfg.heading_number_depth, 4);
    assert_eq!(pub_cfg.heading_number_style.as_deref(), Some("chapter-ja"));
    assert_eq!(
        pub_cfg.chapter_counter_style.as_deref(),
        Some("japanese-informal")
    );
    assert_eq!(
        pub_cfg.appendix_counter_style.as_deref(),
        Some("upper-alpha")
    );
    assert!(pub_cfg.frontmatter_roman_pages);

    let schema = json_schema(SchemaTarget::ProjectConfig);
    let props = &schema["properties"]["publication"]["properties"];
    assert_eq!(props["toc_depth"]["default"], 2);
    assert_eq!(props["heading_numbers"]["default"], false);
    assert_eq!(props["heading_number_depth"]["default"], 3);
    assert_eq!(props["frontmatter_roman_pages"]["default"], false);
}

#[test]
fn heading_hidden_and_structural_classes_work_without_allow_safe_html() {
    let md = r#":::toc

# 表紙 {.cover}

# はじめに {.no-number}

## 本文の節 {#sec-main}

## 目次除外節 {.no-toc}

# 奥付 {hidden}

## Untrusted {.custom-untrusted}
"#;
    let doc = render(md, &RenderOptions::default()).expect("render ok");
    // Structural classes are allowed even when allow_safe_html = false.
    assert!(doc.html.contains(r#"class="cover""#), "{}", doc.html);
    assert!(doc.html.contains(r#"class="no-number""#), "{}", doc.html);
    assert!(doc.html.contains(r#"class="no-toc""#), "{}", doc.html);
    // Untrusted custom class is still stripped when allow_safe_html = false.
    assert!(
        !doc.html.contains("custom-untrusted"),
        "arbitrary class must not pass when allow_safe_html=false: {}",
        doc.html
    );
    // HTML5 standard `hidden` attribute is preserved.
    assert!(
        doc.html.contains("hidden>")
            || doc.html.contains("hidden ")
            || doc.html.contains("hidden=\"\""),
        "expected hidden attribute on colophon h1: {}",
        doc.html
    );

    // Single-document [TOC] excludes `.cover`, `.no-toc`, and `hidden`.
    let toc_slice = doc.html.split("</nav>").next().expect("toc nav block");
    assert!(toc_slice.contains("はじめに"), "{toc_slice}");
    assert!(toc_slice.contains("本文の節"), "{toc_slice}");
    assert!(!toc_slice.contains("表紙"), "{toc_slice}");
    assert!(!toc_slice.contains("目次除外節"), "{toc_slice}");
    assert!(!toc_slice.contains("奥付"), "{toc_slice}");

    // `extract_toc_headings` applies the same exclusions.
    let extracted = extract_toc_headings(&doc.html, &doc.headings);
    let titles: Vec<&str> = extracted.iter().map(|h| h.text.as_str()).collect();
    assert_eq!(titles, vec!["はじめに", "本文の節", "Untrusted"]);
}

#[test]
fn chapter_matter_meta_emitted_in_standalone_html() {
    let md = r#"---
matter: front
numbered: false
toc: true
---

# はじめに
"#;
    let doc = render(md, &RenderOptions::default()).expect("render ok");
    let meta = doc.metadata.as_ref().expect("metadata");
    let ch = extract_chapter_publication_meta(meta);
    assert_eq!(ch.matter.as_deref(), Some("front"));
    assert_eq!(ch.numbered, Some(false));
    assert_eq!(ch.toc, Some(true));

    let html = render_standalone(
        md,
        &RenderOptions::default(),
        None,
        &StandaloneOptions::default(),
    )
    .expect("standalone");
    assert!(
        html.contains(r#"<meta name="sorane.matter" content="front">"#),
        "{html}"
    );
    assert!(
        html.contains(r#"<meta name="sorane.numbered" content="false">"#),
        "{html}"
    );
    assert!(
        html.contains(r#"<meta name="sorane.toc" content="true">"#),
        "{html}"
    );
}

#[test]
fn multilevel_publication_toc_nesting_and_cover_placement() {
    let cover_meta = Default::default();
    assert!(!should_include_chapter_in_toc(
        "cover.html",
        r#"<h1 class="cover">Book</h1>"#,
        &cover_meta
    ));
    assert!(!should_include_chapter_in_toc(
        "colophon.html",
        r#"<section role="doc-colophon"><h1>奥付</h1></section>"#,
        &cover_meta
    ));

    let chapters = vec![
        PublicationTocChapter {
            url: "cover.html".to_owned(),
            title: "Cover".to_owned(),
            rel: None,
            matter: Some("front".to_owned()),
            include_in_toc: false,
            headings: vec![],
        },
        PublicationTocChapter {
            url: "intro.html".to_owned(),
            title: "はじめに".to_owned(),
            rel: None,
            matter: Some("front".to_owned()),
            include_in_toc: true,
            headings: vec![PublicationTocHeading {
                level: 1,
                id: "intro".to_owned(),
                text: "はじめに".to_owned(),
            }],
        },
        PublicationTocChapter {
            url: "ch1.html".to_owned(),
            title: "基礎知識".to_owned(),
            rel: None,
            matter: Some("main".to_owned()),
            include_in_toc: true,
            headings: vec![
                PublicationTocHeading {
                    level: 1,
                    id: "basic".to_owned(),
                    text: "基礎知識".to_owned(),
                },
                PublicationTocHeading {
                    level: 2,
                    id: "terms".to_owned(),
                    text: "用語の定義".to_owned(),
                },
                PublicationTocHeading {
                    level: 3,
                    id: "char".to_owned(),
                    text: "文字".to_owned(),
                },
            ],
        },
    ];

    assert_eq!(find_auto_toc_insert_index(&chapters), 1);

    let toc_d2 = generate_publication_toc_html(
        "目次",
        "ja",
        &chapters,
        &["sorane-mark.css".to_owned()],
        WritingMode::Horizontal,
        2,
    );
    assert!(
        toc_d2.contains(r#"<nav id="toc" role="doc-toc""#),
        "{toc_d2}"
    );
    assert!(toc_d2.contains(r#"href="ch1.html#basic""#), "{toc_d2}");
    assert!(toc_d2.contains(r#"href="ch1.html#terms""#), "{toc_d2}");
    assert!(!toc_d2.contains("ch1.html#char"), "{toc_d2}");
    assert!(!toc_d2.contains("cover.html"), "{toc_d2}");
    assert_eq!(
        toc_d2.matches("<ol").count(),
        toc_d2.matches("</ol>").count()
    );
    assert_eq!(
        toc_d2.matches("<li ").count(),
        toc_d2.matches("</li>").count()
    );

    let toc_d3 = generate_publication_toc_html(
        "目次",
        "ja",
        &chapters,
        &["sorane-mark.css".to_owned()],
        WritingMode::Horizontal,
        3,
    );
    assert!(toc_d3.contains(r#"href="ch1.html#char""#), "{toc_d3}");
    assert_eq!(
        toc_d3.matches("<ol").count(),
        toc_d3.matches("</ol>").count()
    );
    assert_eq!(
        toc_d3.matches("<li ").count(),
        toc_d3.matches("</li>").count()
    );
}

#[test]
fn paged_css_generates_presets_roman_pages_and_vertical_leader() {
    let opts_ja = StandaloneOptions {
        heading_numbers: true,
        heading_number_depth: 3,
        heading_number_style: Some("chapter-ja".to_owned()),
        target_counter_pages: true,
        frontmatter_roman_pages: true,
        ..StandaloneOptions::default()
    };
    let css_ja = build_shared_publication_css(None, &opts_ja, "ja");
    assert!(
        css_ja.contains("--sorane-chapter-prefix: \"第\";"),
        "{css_ja}"
    );
    assert!(
        css_ja.contains("--sorane-chapter-suffix: \"章 \";"),
        "{css_ja}"
    );
    assert!(
        css_ja.contains("--sorane-appendix-prefix: \"付録\";"),
        "{css_ja}"
    );
    assert!(css_ja.contains("counter-reset: chapter;"), "{css_ja}");
    assert!(css_ja.contains("list-style: none;"), "{css_ja}");
    assert!(
        css_ja.contains("target-text(attr(href url), before)"),
        "{css_ja}"
    );
    assert!(css_ja.contains("leader('.')"), "{css_ja}");
    assert!(css_ja.contains("@page frontmatter"), "{css_ja}");
    assert!(css_ja.contains("counter(page, lower-roman)"), "{css_ja}");
    assert!(
        css_ja.contains("section[data-matter-start=\"main\"] { counter-reset: page 1; }"),
        "{css_ja}"
    );
    assert!(
        css_ja.contains("section[data-matter-start=\"appendix\"] { counter-reset: chapter; }"),
        "{css_ja}"
    );

    let opts_v = StandaloneOptions {
        writing_mode: WritingMode::Vertical,
        heading_numbers: true,
        target_counter_pages: true,
        ..StandaloneOptions::default()
    };
    let css_v = build_paged_media_css(&opts_v, "ja", false);
    assert!(
        css_v.contains("counter(chapter, japanese-informal)"),
        "{css_v}"
    );
    assert!(css_v.contains("--sorane-toc-leader: \"・\";"), "{css_v}");
    assert!(
        css_v.contains("leader(var(--sorane-toc-leader, '・'))"),
        "{css_v}"
    );

    for (style, expected) in [
        ("chapter-en", "--sorane-chapter-prefix: \"Chapter \";"),
        ("decimal", "--sorane-chapter-prefix: \"\";"),
        ("decimal-dot", "--sorane-chapter-suffix: \". \";"),
    ] {
        let o = StandaloneOptions {
            heading_numbers: true,
            heading_number_style: Some(style.to_owned()),
            ..StandaloneOptions::default()
        };
        let c = build_paged_media_css(&o, "en", false);
        assert!(c.contains(expected), "style={style}: {c}");
    }
}

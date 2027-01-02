// SPDX-License-Identifier: MIT OR Apache-2.0

//! Integration tests for P2 features:
//! single-document book matter containers, `[publication.prepress]` / `@page`
//! bleed & marks CSS, and `hard_line_breaks`.

use sorane_mark::{
    PrepressConfig, ProjectConfig, PublicationConfig, PublicationEntry, RenderOptions,
    StandaloneOptions, build_paged_media_css, generate_webpub_manifest, render,
};

#[test]
fn single_doc_matter_containers_and_roman_page_css() {
    let src = r#"---
lang: en
---

:::frontmatter
# Preface

Introductory text.
:::

:::mainmatter
# Chapter One

Body text.
:::

:::appendix
# Appendix A

First appendix.
:::

:::appendix
# Appendix B

Second appendix does not repeat data-matter-start.
:::

:::backmatter
# Colophon

Published 2027.
:::
"#;

    let opts = RenderOptions {
        sectionize: true,
        ..RenderOptions::default()
    };
    let doc = render(src, &opts).expect("render");
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diags: {:?}",
        doc.diagnostics
    );
    assert!(
        doc.html.contains(
            r#"<section class="sorane-matter sorane-matter-front" data-matter="front" data-matter-start="front">"#
        ),
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(
            r#"<section class="sorane-matter sorane-matter-main" data-matter="main" data-matter-start="main">"#
        ),
        "html:\n{}",
        doc.html
    );
    assert_eq!(
        doc.html.matches(r#"data-matter-start="appendix""#).count(),
        1,
        "only the first appendix should carry data-matter-start:\n{}",
        doc.html
    );
    assert_eq!(
        doc.html.matches(r#"data-matter="appendix""#).count(),
        2,
        "html:\n{}",
        doc.html
    );
    assert!(
        doc.html.contains(
            r#"<section class="sorane-matter sorane-matter-back" data-matter="back" data-matter-start="back">"#
        ),
        "html:\n{}",
        doc.html
    );

    // Ensure balanced <section> open/close tags after sectionize.
    let opens = doc.html.matches("<section").count();
    let closes = doc.html.matches("</section>").count();
    assert_eq!(opens, closes, "unbalanced sections:\n{}", doc.html);

    let css = build_paged_media_css(
        &StandaloneOptions {
            frontmatter_roman_pages: true,
            heading_numbers: true,
            ..StandaloneOptions::default()
        },
        "en",
        false,
    );
    assert!(css.contains("@page frontmatter"), "css:\n{css}");
    assert!(
        css.contains(r#"section[data-matter="front"] { page: frontmatter; }"#),
        "css:\n{css}"
    );
    assert!(
        css.contains(r#"section[data-matter-start="main"] { counter-reset: page 1; }"#),
        "css:\n{css}"
    );
    assert!(
        css.contains(r#"section[data-matter-start="appendix"] { counter-reset: chapter; }"#),
        "css:\n{css}"
    );
}

#[test]
fn prepress_config_webpub_manifest_and_page_css() {
    let toml_src = r#"
[publication]
title = "Print Edition"
lang = "ja"

[publication.prepress]
bleed = "3mm"
marks = "crop cross"
marks_style = "japanese"
imposition = "booklet"
binding = "right"
signature_pages = 8
collation_marks = true
color_bars = true
page_info = true
pdf_standard = "pdfx-4"
cmyk_profile = "profiles/japan-color.icc"
output_intent_name = "Japan Color 2001 Coated"
convert_rgb_to_cmyk = true
overprint_black_text = true
"#;

    let cfg = ProjectConfig::from_toml(toml_src).expect("parse prepress config");
    let pub_cfg: &PublicationConfig = cfg.publication.as_ref().expect("publication config");
    let prepress: &PrepressConfig = pub_cfg.prepress.as_ref().expect("prepress config");
    assert_eq!(prepress.bleed.as_deref(), Some("3mm"));
    assert_eq!(prepress.marks.as_deref(), Some("crop cross"));
    assert_eq!(prepress.binding.as_deref(), Some("right"));
    assert_eq!(prepress.signature_pages, Some(8));
    assert!(prepress.collation_marks);

    let manifest = generate_webpub_manifest(
        pub_cfg,
        &[PublicationEntry {
            url: "01.html".to_owned(),
            title: "Ch 1".to_owned(),
            rel: None,
        }],
        &["sorane-mark.css".to_owned()],
    );
    assert_eq!(manifest["sorane:prepress"]["bleed"], "3mm");
    assert_eq!(manifest["sorane:prepress"]["marks_style"], "japanese");

    let css = build_paged_media_css(
        &StandaloneOptions {
            prepress: Some(prepress.clone()),
            ..StandaloneOptions::default()
        },
        "ja",
        false,
    );
    assert!(css.contains("bleed: 3mm;"), "css:\n{css}");
    assert!(css.contains("marks: crop cross;"), "css:\n{css}");

    // Metadata bleed/marks fallback in StandaloneOptions::apply_metadata.
    let md = "---\nbleed: 8.5pt\nmarks: crop\n---\n\nBody.\n";
    let rendered = render(md, &RenderOptions::default()).expect("render");
    let mut standalone = StandaloneOptions::default();
    standalone.apply_metadata(rendered.metadata.as_ref().expect("meta"));
    let meta_css = build_paged_media_css(&standalone, "en", false);
    assert!(meta_css.contains("bleed: 8.5pt;"), "css:\n{meta_css}");
    assert!(meta_css.contains("marks: crop;"), "css:\n{meta_css}");
}

#[test]
fn hard_line_breaks_option_and_frontmatter() {
    let src = "Line one\nLine two\n\n```\ncode line 1\ncode line 2\n```\n";

    // Default: soft line breaks stay newlines, no <br />.
    let default_doc = render(src, &RenderOptions::default()).expect("default render");
    assert!(
        !default_doc.html.contains("<br"),
        "default html:\n{}",
        default_doc.html
    );

    // Via RenderOptions.
    let opts = RenderOptions {
        hard_line_breaks: true,
        ..RenderOptions::default()
    };
    let hard_doc = render(src, &opts).expect("hard breaks render");
    assert!(
        hard_doc.html.contains("Line one<br />"),
        "hard html:\n{}",
        hard_doc.html
    );
    assert!(
        hard_doc.html.contains("code line 1\ncode line 2"),
        "code block must not get <br />:\n{}",
        hard_doc.html
    );

    // Via front matter.
    let fm_src = "---\nhard_line_breaks: true\n---\n\nFirst\nSecond\n";
    let fm_doc = render(fm_src, &RenderOptions::default()).expect("fm render");
    assert!(
        fm_doc.html.contains("First<br />"),
        "fm html:\n{}",
        fm_doc.html
    );
}

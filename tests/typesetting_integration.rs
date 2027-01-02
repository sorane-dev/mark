// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use serde_json::Value;
use sorane_mark::{
    AiMarkdownOptions, FootnoteMode, ProjectConfig, RenderOptions, Renderer, StandaloneOptions,
    TypstExportOptions, WritingMode, build_paged_media_css, export_ai_markdown, export_typst,
    render_standalone,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn inline_paged_footnotes_inline_flattening_and_duplicate_refs() {
    let md = "\
# Title

First claim[^a] and second claim[^a].

[^a]: First paragraph.

    Second paragraph with **bold**.
";

    // Default Endnotes mode stays unchanged.
    let endnotes = Renderer::default().render(md).unwrap().document.html;
    assert!(!endnotes.contains("class=\"footnote\""), "{endnotes}");
    assert!(
        endnotes.contains("class=\"footnote-definition\""),
        "{endnotes}"
    );

    // InlinePaged mode emits inline spans and preserves duplicate reference semantics.
    let opts = RenderOptions {
        footnotes: FootnoteMode::InlinePaged,
        ..RenderOptions::default()
    };
    let paged = Renderer::with_options(&opts)
        .render(md)
        .unwrap()
        .document
        .html;
    assert!(
        paged.contains("<span class=\"footnote\" role=\"doc-footnote\">"),
        "{paged}"
    );
    assert!(
        paged.contains("First paragraph.") && paged.contains("<strong>bold</strong>"),
        "{paged}"
    );
    assert!(!paged.contains("<section class=\"footnotes\""), "{paged}");
}

#[test]
fn sectionize_dpub_aria_xrefs_and_source_lines() {
    let md = "\
:::toc

# Chapter 1 {#sec-ch1}

See @fig:arch for details.

## Section 1.1

![Architecture](arch.png){#fig:arch}

## References

- Item [@k]
";
    let opts = RenderOptions {
        sectionize: true,
        emit_source_lines: true,
        bibliographies: [(
            "refs.bib".to_owned(),
            "@book{k, title={Book}, author={A}, year={2026}}".to_owned(),
        )]
        .into_iter()
        .collect(),
        ..RenderOptions::default()
    };
    let src = format!("---\nbibliography: refs.bib\n---\n\n{md}");
    let html = Renderer::with_options(&opts)
        .render(&src)
        .unwrap()
        .document
        .html;
    assert!(html.contains("<section class=\"level1\">"), "{html}");
    assert!(html.contains("<section class=\"level2\">"), "{html}");
    assert!(html.contains("role=\"doc-toc\""), "{html}");
    assert!(html.contains("class=\"sorane-xref\""), "{html}");
    if cfg!(feature = "references") {
        assert!(html.contains("role=\"doc-bibliography\""), "{html}");
    }
    assert!(html.contains("data-source-line="), "{html}");
}

#[test]
fn pagebreak_and_page_containers_html_and_ai_export() {
    let md = "\
# Part 1

:::pagebreak
:::pagebreak right
:::pagebreak left

:::page landscape
Wide table content.
:::

:::page colophon
Published by soraneMark.
:::

:::page cover
Cover copy.
:::
";
    let html = Renderer::default().render(md).unwrap().document.html;
    assert!(html.contains("class=\"sorane-pagebreak\""), "{html}");
    assert!(
        html.contains("class=\"sorane-pagebreak sorane-pagebreak-right\""),
        "{html}"
    );
    assert!(
        html.contains("class=\"sorane-pagebreak sorane-pagebreak-left\""),
        "{html}"
    );
    assert!(
        html.contains("class=\"sorane-page sorane-page-landscape\""),
        "{html}"
    );
    assert!(html.contains("role=\"doc-colophon\""), "{html}");
    assert!(html.contains("role=\"doc-cover\""), "{html}");

    let ai = export_ai_markdown(md, &RenderOptions::default(), &AiMarkdownOptions::default())
        .unwrap()
        .markdown;
    assert!(!ai.contains("sorane-pagebreak"), "{ai}");
    assert!(!ai.contains("sorane-page"), "{ai}");
    assert!(ai.contains("Wide table content."), "{ai}");
    assert!(ai.contains("Published by soraneMark."), "{ai}");
}

#[test]
fn paged_media_standalone_options_and_css_sanitization() {
    let md = "---\ntitle: \"縦書き文書\"\nsubtitle: \"副題\"\nauthor: \"Author\"\ndate: \"2026-12-18\"\nlang: \"ja\"\n---\n\n:::toc\n\n# 第一章\n\nSee @sec:s1 and [site](https://example.com).\n\n## 節 {#s1}\n\n本文。\n";
    let opts = RenderOptions {
        sectionize: true,
        footnotes: FootnoteMode::InlinePaged,
        ..RenderOptions::default()
    };
    let standalone = StandaloneOptions {
        page_size: Some("A5".to_owned()),
        page_margin: Some("20mm 15mm".to_owned()),
        writing_mode: WritingMode::Vertical,
        spread: true,
        print_link_urls: false,
        target_counter_pages: true,
        layout_styles: false,
        embed_base_css: true,
        css_layer: true,
        stylesheets: vec!["custom.css".to_owned(), "javascript:alert(1)".to_owned()],
        include_title_page: true,
        paged_footnotes_css: true,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(md, &opts, None, &standalone).unwrap();
    assert!(html.contains("class=\"sorane-vertical\""), "{html}");
    assert!(html.contains("@layer sorane-base {"), "{html}");
    assert!(
        html.contains("<link rel=\"stylesheet\" href=\"custom.css\">"),
        "{html}"
    );
    assert!(!html.contains("javascript:alert"), "{html}");
    assert!(
        html.contains("class=\"sorane-titlepage\" role=\"doc-titlepage\""),
        "{html}"
    );
    assert!(html.contains("size: A5;"), "{html}");
    assert!(html.contains("margin: 20mm 15mm;"), "{html}");
    assert!(html.contains("@page :left"), "{html}");
    assert!(html.contains("@page :right"), "{html}");
    assert!(
        html.contains("target-counter(attr(href url), page)"),
        "{html}"
    );
    assert!(html.contains("（p."), "{html}");
    assert!(!html.contains("content: \" (\" attr(href) \")\""), "{html}");
    assert!(html.contains("float: footnote;"), "{html}");

    // English target-counter phrasing + embed_base_css: false
    let en_standalone = StandaloneOptions {
        target_counter_pages: true,
        embed_base_css: false,
        layout_styles: false,
        ..StandaloneOptions::default()
    };
    let en_css = build_paged_media_css(&en_standalone, "en", false);
    assert!(en_css.contains("\" (p. \" target-counter("), "{en_css}");
    let en_html =
        render_standalone("# Hello\n", &RenderOptions::default(), None, &en_standalone).unwrap();
    assert!(!en_html.contains("@layer sorane-base"), "{en_html}");
    assert!(
        !en_html.contains(".sorane-skip-link { position: absolute;"),
        "{en_html}"
    );

    // CSS injection payloads in page_size/page_margin are rejected.
    let evil = StandaloneOptions {
        page_size: Some("A4; } body { display: none; }".to_owned()),
        page_margin: Some("10mm} /*bad*/".to_owned()),
        ..StandaloneOptions::default()
    };
    let evil_css = build_paged_media_css(&evil, "en", false);
    assert!(!evil_css.contains("body { display: none"), "{evil_css}");
    assert!(!evil_css.contains("size: A4;"), "{evil_css}");
    assert!(!evil_css.contains("/*bad*/"), "{evil_css}");
    assert!(evil_css.contains("margin: 18mm 16mm;"), "{evil_css}");
}

#[test]
fn project_config_parses_publication_and_rejects_unknown_fields() {
    let toml = r#"
[publication]
title = "Handbook"
author = "Agency"
lang = "ja"
size = "B5"
margin = "18mm 16mm"
writing_mode = "vertical"
entries = ["ch2.md", "ch1.md"]
toc = true
toc_title = "目次"
output = "handbook.pdf"
spread = true
inline_footnotes = true
sectionize = true
target_counter_pages = true
"#;
    let cfg = ProjectConfig::from_toml(toml).expect("valid publication config");
    let pub_cfg = cfg.publication.expect("publication section");
    assert_eq!(pub_cfg.title.as_deref(), Some("Handbook"));
    assert_eq!(pub_cfg.writing_mode, WritingMode::Vertical);
    assert_eq!(pub_cfg.entries, vec!["ch2.md", "ch1.md"]);
    assert!(pub_cfg.spread);

    let bad = ProjectConfig::from_toml("[publication]\nunknown = true\n");
    assert!(bad.is_err());
}

#[test]
fn cli_vivliostyle_exports_ordered_publication_bundle() {
    let dir = TempDir::new("sorane-typesetting");
    let out_dir = dir.path().join("dist");
    let src_dir = dir.path().join("book");
    fs::create_dir_all(&src_dir).unwrap();

    fs::write(
        src_dir.join("sorane-mark.toml"),
        r#"
[publication]
title = "Test Book"
author = "sorane"
lang = "ja"
size = "A5"
margin = "16mm"
entries = ["ch2.md", "ch1.md"]
output = "book.pdf"
"#,
    )
    .unwrap();
    fs::write(src_dir.join("ch1.md"), "# First File\n\nBody one.\n").unwrap();
    fs::write(
        src_dir.join("ch2.md"),
        "---\ntitle: \"Second File\"\n---\n\n# Intro\n\nClaim[^f].\n\n[^f]: Footnote text.\n",
    )
    .unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args([
            "--vivliostyle",
            "--out-dir",
            out_dir.to_str().unwrap(),
            src_dir.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let css = fs::read_to_string(out_dir.join("sorane-mark.css")).unwrap();
    assert!(css.contains("@layer sorane-base {"), "{css}");
    assert!(css.contains("size: A5;"), "{css}");
    assert!(css.contains("margin: 16mm;"), "{css}");

    let toc = fs::read_to_string(out_dir.join("toc.html")).unwrap();
    assert!(toc.contains("role=\"doc-toc\""), "{toc}");
    let ch2_pos = toc.find("ch2.html").unwrap();
    let ch1_pos = toc.find("ch1.html").unwrap();
    assert!(
        ch2_pos < ch1_pos,
        "toc should honor publication.entries ordering: {toc}"
    );

    let manifest_raw = fs::read_to_string(out_dir.join("publication.json")).unwrap();
    let manifest: Value = serde_json::from_str(&manifest_raw).unwrap();
    assert_eq!(manifest["type"], "Book");
    assert_eq!(manifest["name"], "Test Book");
    assert_eq!(manifest["readingOrder"][0]["url"], "toc.html");
    assert_eq!(manifest["readingOrder"][0]["rel"], "contents");
    assert_eq!(manifest["readingOrder"][1]["url"], "ch2.html");
    assert_eq!(manifest["readingOrder"][2]["url"], "ch1.html");

    let viv_cfg = fs::read_to_string(out_dir.join("vivliostyle.config.js")).unwrap();
    assert!(
        viv_cfg.starts_with("// Generated by sorane-render\nmodule.exports ="),
        "{viv_cfg}"
    );
    assert!(viv_cfg.contains("\"book.pdf\""), "{viv_cfg}");

    let ch2_html = fs::read_to_string(out_dir.join("ch2.html")).unwrap();
    assert!(
        ch2_html.contains("<section class=\"level1\">"),
        "{ch2_html}"
    );
    assert!(ch2_html.contains("class=\"footnote\""), "{ch2_html}");
    assert!(
        ch2_html.contains("<link rel=\"stylesheet\" href=\"sorane-mark.css\">"),
        "{ch2_html}"
    );
    assert!(!ch2_html.contains("@layer sorane-base"), "{ch2_html}");
}

#[test]
fn pure_rust_typst_export_and_cli_single_and_batch() {
    let md = "\
---
title: \"Sample Spec\"
author: \"Team\"
lang: \"ja\"
---

:::toc

# Heading {#sec-intro}

{漢字|かんじ}と[傍点]{.em}と脚注[^1]。Special chars: # * _ $ < > @ ` [ ]

:::note
Callout body.
:::

:::pagebreak right

| A | B |
|---|---|
| 1 | 2 |

````markdown
```rust
fn main() {}
```
````

[^1]: Inline footnote content.
";
    let typ = export_typst(
        md,
        &RenderOptions::default(),
        &TypstExportOptions::default(),
    )
    .unwrap();
    assert!(
        typ.contains("#set document(title: \"Sample Spec\", author: \"Team\")"),
        "{typ}"
    );
    assert!(typ.contains("#outline()"), "{typ}");
    assert!(typ.contains("= Heading <sec-intro>"), "{typ}");
    assert!(typ.contains("#sorane-ruby(\"漢字\", \"かんじ\")"), "{typ}");
    assert!(typ.contains("#sorane-em[傍点]"), "{typ}");
    assert!(typ.contains("#footnote[Inline footnote content.]"), "{typ}");
    assert!(typ.contains("#sorane-callout(\"NOTE\")["), "{typ}");
    assert!(typ.contains("#pagebreak(to: \"odd\")"), "{typ}");
    assert!(typ.contains("#table(\n  columns: 2,"), "{typ}");
    assert!(typ.contains("````markdown"), "{typ}");
    assert!(
        typ.contains("\\#") && typ.contains("\\*") && typ.contains("\\$"),
        "{typ}"
    );

    let dir = TempDir::new("sorane-typesetting-typst");
    let in_file = dir.path().join("sample.md");
    fs::write(&in_file, "# CLI Title\n\nText.\n").unwrap();

    let single = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args([
            "--no-config",
            "--typst",
            "--typst-paper",
            "a4",
            in_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        single.status.success(),
        "{}",
        String::from_utf8_lossy(&single.stderr)
    );
    let stdout = String::from_utf8(single.stdout).unwrap();
    assert!(stdout.contains("#set page(paper: \"a4\")"), "{stdout}");
    assert!(stdout.contains("= CLI Title"), "{stdout}");

    let out_dir = dir.path().join("typ_out");
    let batch = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args([
            "--no-config",
            "--typst",
            "--no-preamble",
            "--out-dir",
            out_dir.to_str().unwrap(),
            in_file.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(batch.success());
    let exported = fs::read_to_string(out_dir.join("sample.typ")).unwrap();
    assert!(!exported.contains("#set text("), "{exported}");
    assert!(exported.contains("= CLI Title"), "{exported}");
}

#[test]
fn typst_export_v11_specification_authoring_parity() {
    let md = r#"---
title: v1.1 Spec Parity
lang: en
---

# Specification {#sec:spec}

:::normative [Core Rules]
Implementations MUST parse [Canonical XML]{.index sub="serialization" sort="canonical-xml"} strictly.[^norm-1]
:::

:::informative
Helpful background[Margin note inline.]{.sidenote} for implementers.[^ed-1]
:::

:::requirement{id=REQ-001 level=MUST title="Deterministic Output" profile=core since=1.1}
Output MUST be byte-for-byte deterministic.[^sn-1]
:::

:::example{id=ex:sample title="Minimal Example"}
Run `sorane-render --typst spec.md`.
:::

:::issue{id=ISSUE-7 status=open owner=alice title="Edge Case"}
Clarify empty payload handling.
:::

:::algorithm{id=algo:verify title="Verify Envelope" inputs="bytes, key" outputs="ok | err" invariants="constant-time"}
1. Parse envelope header.
2. Verify signature.
:::

:::sidenote [Historical Note]
Adopted from RFC 9110.
:::

```error-codes
codes:
  - code: E_BAD_INPUT
    severity: error
    http_status: 400
    message: Invalid payload
```

```limits
title: Security Budgets
limits:
  - name: max_nesting_depth
    default: "64"
    configurable: true
    error_code: E_TOO_DEEP
    rationale: Prevent stack exhaustion
```

```compat-matrix
title: Target Support
targets: [Web, PDF]
rows:
  - feature: PDF/A-3
    Web: partial
    PDF: supported
```

```glyph-table
title: Glyph Variants
glyphs:
  - id: MJ000123
    char: "高"
    mj: MJ000123
    fallback: "高"
```

:::list-of-figures
:::list-of-tables
:::list-of-requirements
:::list-of-issues
:::index

[^norm-1]: Normative stream note.
[^ed-1]: Editorial stream note.
[^sn-1]: Sidenote stream note.
"#;

    let typ = export_typst(
        md,
        &RenderOptions::default(),
        &TypstExportOptions::default(),
    )
    .expect("export_typst v1.1");

    // Preamble helpers
    assert!(typ.contains("#let sorane-box("), "{typ}");
    assert!(typ.contains("#let sorane-sidenote("), "{typ}");
    assert!(typ.contains("#let sorane-index("), "{typ}");
    assert!(typ.contains("#let sorane-footnote-stream("), "{typ}");

    // Containers
    assert!(
        typ.contains("#sorane-box(\"Normative\", title: \"Core Rules\")["),
        "{typ}"
    );
    assert!(
        typ.contains("#sorane-box(\"Non-Normative\")[\n_This section is non-normative._"),
        "{typ}"
    );
    assert!(
        typ.contains(
            "#sorane-box(\"Requirement REQ-001 (MUST)\", title: \"Deterministic Output\")["
        ),
        "{typ}"
    );
    assert!(typ.contains("profile: core"), "{typ}");
    assert!(typ.contains("<req-REQ-001>"), "{typ}");
    assert!(
        typ.contains("#sorane-box(\"Example ex:sample\", title: \"Minimal Example\")["),
        "{typ}"
    );
    assert!(typ.contains("<ex-sample>"), "{typ}");
    assert!(
        typ.contains("#sorane-box(\"Issue ISSUE-7 (open)\", title: \"Edge Case\")["),
        "{typ}"
    );
    assert!(typ.contains("_Owner: alice_"), "{typ}");
    assert!(
        typ.contains("#sorane-box(\"Algorithm algo:verify\", title: \"Verify Envelope\")["),
        "{typ}"
    );
    assert!(typ.contains("*Inputs*: bytes, key"), "{typ}");
    assert!(typ.contains("*Outputs*: ok | err"), "{typ}");
    assert!(typ.contains("*Invariants*: constant-time"), "{typ}");
    assert!(typ.contains("<algo-verify>"), "{typ}");
    assert!(
        typ.contains("#sorane-sidenote[*Historical Note*: Adopted from RFC 9110.]"),
        "{typ}"
    );

    // Inline index term, sidenote, and named footnote streams
    assert!(
        typ.contains(
            "#sorane-index(\"Canonical XML\", sub: \"serialization\", sort: \"canonical-xml\")[Canonical XML]"
        ),
        "{typ}"
    );
    assert!(
        typ.contains("#sorane-sidenote[Margin note inline.]"),
        "{typ}"
    );
    assert!(
        typ.contains("#sorane-footnote-stream(\"normative\")[Normative stream note.]"),
        "{typ}"
    );
    assert!(
        typ.contains("#sorane-footnote-stream(\"editorial\")[Editorial stream note.]"),
        "{typ}"
    );
    assert!(
        typ.contains("#sorane-sidenote[Sidenote stream note.]"),
        "{typ}"
    );

    // Auto-lists & index
    assert!(
        typ.contains("#outline(title: [List of Figures], target: figure.where(kind: image))"),
        "{typ}"
    );
    assert!(
        typ.contains("#outline(title: [List of Tables], target: figure.where(kind: table))"),
        "{typ}"
    );
    assert!(typ.contains("== List of Requirements"), "{typ}");
    assert!(typ.contains("[#link(<req-REQ-001>)[`REQ-001`]]"), "{typ}");
    assert!(typ.contains("== List of Issues"), "{typ}");
    assert!(typ.contains("== Index"), "{typ}");
    assert!(
        typ.contains("- Canonical XML\n  - serialization\n"),
        "{typ}"
    );

    // v1.1.0 structured spec fences rendered as Typst tables when spec-core is enabled
    #[cfg(feature = "spec-core")]
    {
        assert!(!typ.contains("```error-codes"), "{typ}");
        assert!(!typ.contains("```limits"), "{typ}");
        assert!(!typ.contains("```compat-matrix"), "{typ}");
        assert!(!typ.contains("```glyph-table"), "{typ}");
        assert!(
            typ.contains("E\\_BAD\\_INPUT") || typ.contains("`E_BAD_INPUT`"),
            "{typ}"
        );
        assert!(
            typ.contains("max\\_nesting\\_depth") || typ.contains("`max_nesting_depth`"),
            "{typ}"
        );
        assert!(typ.contains("PDF/A-3"), "{typ}");
        assert!(typ.contains("MJ000123"), "{typ}");
    }
}

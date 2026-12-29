// SPDX-License-Identifier: MIT OR Apache-2.0

//! Integration tests for book-authoring compatibility:
//! - Opt-in `allow_safe_html` strict allowlist & XSS hardening
//! - Heading brace CSS classes (`{#id .no-number}`)
//! - VFM/Pandoc standalone image brace attributes & `<figure>` wrapping
//! - `ProjectConfig` TOML and JSON schema support for `allow_safe_html`

use sorane_mark::{
    DiagnosticKind, ProjectConfig, RenderOptions, SchemaTarget, json_schema, render,
};

#[test]
fn default_escapes_raw_html_when_allow_safe_html_is_false() {
    let md = "<div class=\"cover\"><h1 class=\"cover-title\">Book</h1></div>\n\n<span id=\"idx-a\" class=\"idx\">term</span>\n";
    let doc = render(md, &RenderOptions::default()).expect("render ok");
    assert!(
        doc.html.contains("&lt;div class=\"cover\"&gt;"),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("&lt;span id=\"idx-a\""), "{}", doc.html);
    assert!(!doc.html.contains("<div class=\"cover\">"), "{}", doc.html);
}

#[test]
fn allow_safe_html_renders_book_patterns() {
    let cover = r#"<div class="cover">
  <div class="cover-title-area">
    <h1 class="cover-title">Digital Credentials</h1>
    <p class="cover-subtitle"><strong>Passkey Federation</strong> から <strong>Agentic Wallet</strong> まで</p>
  </div>
  <div class="cover-animal">
    <img src="figures/monban-dog.png" alt="monban dog" class="cover-animal-img">
  </div>
  <div class="cover-footer">
    <p class="cover-author">楠 正憲 著</p>
  </div>
</div>
"#;
    let colophon = r#"# 著者プロフィール {.no-number}

<div class="colophon">

## Digital Credentials {.no-number}
### Passkey Federation から Agentic Wallet まで {.no-number}

| | |
|--|--|
| 著者 | 楠 正憲 |

</div>
"#;
    let toc = r#"<nav role="doc-toc">

# 目次

- [はじめに](preface.md)
- [第1章](ch1.md)

</nav>
"#;
    let inline_and_index = r#"本文中の<span id="idx-oid4vp" class="idx">**OID4VP**</span>と<span class="nobr">RFC 9901</span>。

<p class="index-group-heading">A</p>

<ul class="index-list">
  <li class="index-entry"><a href="ch1.md#idx-a">Attestation</a></li>
</ul>
"#;

    let opts = RenderOptions {
        allow_safe_html: true,
        ..RenderOptions::default()
    };

    let d_cover = render(cover, &opts).expect("cover");
    assert!(
        d_cover.html.contains(r#"<div class="cover">"#),
        "{}",
        d_cover.html
    );
    assert!(
        d_cover
            .html
            .contains(r#"<h1 class="cover-title">Digital Credentials</h1>"#),
        "{}",
        d_cover.html
    );
    assert!(
        d_cover.html.contains(
            r#"<img src="figures/monban-dog.png" alt="monban dog" class="cover-animal-img">"#
        ),
        "{}",
        d_cover.html
    );

    let d_colophon = render(colophon, &opts).expect("colophon");
    assert!(
        d_colophon.html.contains(r#"<div class="colophon">"#),
        "{}",
        d_colophon.html
    );
    assert!(
        d_colophon.html.contains(r#"class="no-number""#),
        "{}",
        d_colophon.html
    );
    assert!(d_colophon.html.contains("<table>"), "{}", d_colophon.html);
    assert!(d_colophon.html.contains("</div>"), "{}", d_colophon.html);

    for sectionize in [false, true] {
        let toc_opts = RenderOptions {
            allow_safe_html: true,
            sectionize,
            ..RenderOptions::default()
        };
        let d_toc = render(toc, &toc_opts).expect("toc");
        assert!(
            d_toc.html.contains(r#"<nav role="doc-toc">"#),
            "{}",
            d_toc.html
        );
        assert!(d_toc.html.contains("</nav>"), "{}", d_toc.html);
        assert!(
            d_toc.html.contains(r#"href="preface.html""#),
            "{}",
            d_toc.html
        );
        if sectionize {
            let open_sec = d_toc.html.matches("<section").count();
            let close_sec = d_toc.html.matches("</section>").count();
            assert_eq!(
                open_sec, close_sec,
                "unbalanced sections in:\n{}",
                d_toc.html
            );
        }
    }

    let d_idx = render(inline_and_index, &opts).expect("index");
    assert!(
        d_idx
            .html
            .contains(r#"<span id="idx-oid4vp" class="idx"><strong>OID4VP</strong></span>"#),
        "{}",
        d_idx.html
    );
    assert!(
        d_idx.html.contains(r#"<span class="nobr">RFC 9901</span>"#),
        "{}",
        d_idx.html
    );
    assert!(
        d_idx
            .html
            .contains(r#"<p class="index-group-heading">A</p>"#),
        "{}",
        d_idx.html
    );
    assert!(
        d_idx.html.contains(r#"<ul class="index-list">"#),
        "{}",
        d_idx.html
    );
    assert!(
        d_idx
            .html
            .contains(r#"<li class="index-entry"><a href="ch1.html#idx-a">Attestation</a></li>"#),
        "{}",
        d_idx.html
    );
}

#[test]
fn allow_safe_html_blocks_xss_and_preserves_prose_angle_brackets() {
    let md = concat!(
        "<script>alert(1)</script>\n\n",
        "<style>body{display:none}</style>\n\n",
        "<iframe src=\"https://evil.example\"></iframe>\n\n",
        "<svg><script>alert(2)</script></svg>\n\n",
        "<div class=\"ok\" onclick=\"alert(3)\" style=\"color:red\">hi</div>\n\n",
        "<img src=\"x.png\" onerror=\"alert(4)\" alt=\"safe\">\n\n",
        "<a href=\"javascript:alert(5)\">bad1</a>\n\n",
        "<a href=\"&#x6a;avascript:alert(6)\">bad2</a>\n\n",
        "<!--sorane-sl:99-->\n\n",
        "URI 例: wimse://<issuer のホスト>/agent\n",
    );
    let opts = RenderOptions {
        allow_safe_html: true,
        emit_source_lines: true,
        ..RenderOptions::default()
    };
    let doc = render(md, &opts).expect("render ok");
    let lower = doc.html.to_ascii_lowercase();
    assert!(!lower.contains("<script"), "{}", doc.html);
    assert!(!lower.contains("<style"), "{}", doc.html);
    assert!(!lower.contains("<iframe"), "{}", doc.html);
    assert!(!lower.contains("<svg"), "{}", doc.html);
    assert!(!lower.contains("onclick="), "{}", doc.html);
    assert!(!lower.contains("onerror="), "{}", doc.html);
    assert!(!lower.contains("style="), "{}", doc.html);
    assert!(!lower.contains("href=\"javascript:"), "{}", doc.html);
    assert!(!lower.contains("data-source-line=\"99\""), "{}", doc.html);
    assert!(doc.html.contains("&lt;script&gt;"), "{}", doc.html);
    assert!(
        doc.html.contains(r#"<div class="ok">hi</div>"#),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains(r#"<img src="x.png" alt="safe">"#),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("&lt;issuer のホスト&gt;"), "{}", doc.html);
}

#[test]
fn heading_brace_classes_are_preserved() {
    let md = "# 著者プロフィール {.no-number}\n\n## Sub {#sec-id .no-number .accent onclick=bad style=hide}\n";
    let doc_default = render(md, &RenderOptions::default()).expect("default render ok");
    assert!(
        doc_default.html.contains("class=\"no-number\""),
        "{}",
        doc_default.html
    );
    assert!(
        !doc_default.html.contains("accent"),
        "custom non-structural class must stay stripped when allow_safe_html=false: {}",
        doc_default.html
    );

    let opts = RenderOptions {
        allow_safe_html: true,
        ..RenderOptions::default()
    };
    let doc = render(md, &opts).expect("safe-html render ok");
    assert!(
        doc.html
            .contains(r#"<h1 id="著者プロフィール" class="no-number">"#),
        "{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<h2 id="sec-id" class="no-number accent">"#),
        "{}",
        doc.html
    );
    assert!(!doc.html.contains("onclick"), "{}", doc.html);
    assert!(!doc.html.contains("style="), "{}", doc.html);
}

#[test]
fn standalone_image_brace_attributes_wrap_in_figure() {
    let md = concat!(
        "![図のキャプション](figures/a.png){.figure}\n\n",
        "![](figures/b.svg){.mermaid-figure}\n\n",
        "![題名](figures/c.png \"Title\"){#fig-1 .figure .wide}\n\n",
        "![plain](figures/plain.png)\n\n",
        "![alt](figures/r.png) {漢字|かんじ}\n\n",
        "![bad](javascript:alert(1)){.figure}\n",
    );
    let doc = render(md, &RenderOptions::default()).expect("render ok");
    assert!(
        doc.html.contains(
            r#"<figure class="figure"><img src="figures/a.png" alt="図のキャプション" /><figcaption>図のキャプション</figcaption></figure>"#
        ),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains(
            r#"<figure class="mermaid-figure"><img src="figures/b.svg" alt="" /></figure>"#
        ),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains(
            r#"<figure id="fig-1" class="figure wide"><img src="figures/c.png" alt="題名" title="Title" /><figcaption>題名</figcaption></figure>"#
        ),
        "{}",
        doc.html
    );
    assert!(
        doc.html
            .contains(r#"<p><img src="figures/plain.png" alt="plain" /></p>"#),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains("<ruby>漢字<rt>かんじ</rt></ruby>"),
        "{}",
        doc.html
    );
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::UnsafeUrl),
        "{:?}",
        doc.diagnostics
    );
}

#[test]
fn config_and_schema_support_allow_safe_html() {
    let toml = r#"
[options]
allow_safe_html = true

[publication]
allow_safe_html = true
entries = ["ch1.md"]
"#;
    let cfg = ProjectConfig::from_toml(toml).expect("valid config");
    assert!(cfg.options.expect("options").allow_safe_html);
    assert!(cfg.publication.expect("publication").allow_safe_html);

    let opts_schema = json_schema(SchemaTarget::RenderOptions);
    assert!(opts_schema["properties"].get("allow_safe_html").is_some());
    let cfg_schema = json_schema(SchemaTarget::ProjectConfig);
    assert!(
        cfg_schema["properties"]["publication"]["properties"]
            .get("allow_safe_html")
            .is_some()
    );
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{
    ChunkOptions, RenderOptions, StandaloneOptions, chunk, render, render_standalone,
};

#[test]
fn definition_lists_support_inline_markup_continuations_and_chunk_text() {
    let md = concat!(
        "用語集\n\n",
        "審査請求\n",
        ":   処分に不服があるときに{申立|もうした}てを行う手続き。\n",
        "    [詳細](https://example.com) と数式 $a + b = c$ を参照。\n\n",
        "電子証明書\n",
        ":   本人確認に用いる署名用トークン。\n",
        ":   更新手順の例:\n\n",
        "    ```sh\n",
        "    sorane-mark verify --strict\n",
        "    ```\n",
    );

    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(
        doc.html.contains("<dl class=\"sorane-dl\">"),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("<dt>審査請求</dt>"), "{}", doc.html);
    assert!(
        doc.html.contains("<ruby>申立<rt>もうした</rt></ruby>"),
        "{}",
        doc.html
    );
    assert!(
        doc.html
            .contains("<a href=\"https://example.com\">詳細</a>"),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("<math"), "{}", doc.html);
    assert!(doc.html.contains("<dt>電子証明書</dt>"), "{}", doc.html);
    assert_eq!(doc.html.matches("<dd>").count(), 3, "{}", doc.html);
    assert!(
        doc.html.contains("sorane-mark verify --strict"),
        "{}",
        doc.html
    );
    assert!(!doc.html.contains("style="), "{}", doc.html);

    let chunks = chunk(md, &RenderOptions::default(), &ChunkOptions::default()).unwrap();
    assert!(!chunks.chunks.is_empty());
    let text = &chunks.chunks[0].text;
    assert!(text.contains("審査請求"), "{text}");
    assert!(text.contains("電子証明書"), "{text}");
    assert!(text.contains("sorane-mark verify --strict"), "{text}");
}

#[test]
fn definition_lists_do_not_collide_with_colon_containers() {
    let md = concat!(
        "Intro paragraph\n",
        ":::tip[確認]\n",
        "本文\n",
        ":::\n\n",
        "Plain paragraph\n",
        ":::unknown\n",
        "literal\n",
        ":::\n",
    );

    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(!doc.html.contains("<dl"), "{}", doc.html);
    assert!(!doc.html.contains("<dt>"), "{}", doc.html);
    assert!(doc.html.contains("callout-tip"), "{}", doc.html);
    assert!(doc.html.contains(":::unknown"), "{}", doc.html);
}

#[test]
fn tabs_render_accessible_css_radio_tabs_and_escape_labels() {
    let md = concat!(
        ":::tabs\n",
        ":::tab[CLI & <script>]\n",
        "First panel\n",
        ":::\n",
        ":::tab[SDK Setup] active\n",
        "```rust\n",
        "fn main() {}\n",
        "```\n\n",
        ":::note\n",
        "Nested callout inside tab\n",
        ":::\n",
        ":::\n",
        ":::\n\n",
        "::::tabs\n",
        ":::tab[Second group]\n",
        "Second tab body\n",
        ":::\n",
        "::::\n",
    );

    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert_eq!(
        doc.html.matches("class=\"sorane-tabs\"").count(),
        2,
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains("CLI &amp; &lt;script&gt;"),
        "expected escaped tab label: {}",
        doc.html
    );
    assert!(!doc.html.contains("<script>"), "{}", doc.html);
    assert!(
        doc.html
            .contains("class=\"sorane-tab-input\" type=\"radio\" name=\"sorane-tabs-1-"),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains("-1\" checked>"),
        "expected second tab in first group to be active: {}",
        doc.html
    );
    assert!(
        doc.html.contains("name=\"sorane-tabs-2-"),
        "expected second tab group to have distinct name: {}",
        doc.html
    );
    assert!(
        doc.html.contains("-0\" checked>"),
        "expected first tab in second group to default to checked: {}",
        doc.html
    );
    assert!(
        doc.html
            .contains("class=\"sorane-tab-print-title\" aria-hidden=\"true\""),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("callout-note"), "{}", doc.html);
    assert!(doc.html.contains("fn main() {}"), "{}", doc.html);
    assert!(!doc.html.contains("style="), "{}", doc.html);

    // Deterministic output across runs
    let second = render(md, &RenderOptions::default()).unwrap();
    assert_eq!(doc.html, second.html);

    // Chunks include tab labels and bodies
    let chunks = chunk(md, &RenderOptions::default(), &ChunkOptions::default()).unwrap();
    let text = &chunks.chunks[0].text;
    assert!(text.contains("SDK Setup"), "{text}");
    assert!(text.contains("Nested callout inside tab"), "{text}");
}

#[test]
fn tabs_work_inside_callouts_and_details_and_forged_markers_stay_escaped() {
    let md = concat!(
        "<!--sorane-layout-->\n\n",
        ":::tip[ガイド]\n",
        ":::tabs\n",
        ":::tab[Web]\n",
        "Browser step\n",
        ":::\n",
        ":::tab[API]\n",
        "Curl step\n",
        ":::\n",
        ":::\n",
        ":::\n\n",
        ":::details[開く]\n",
        ":::steps 手順\n",
        "1. First\n",
        "2. Second\n",
        ":::\n",
        ":::\n\n",
        ":::tabs\n",
        "Not a tab container\n",
        ":::\n",
    );

    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(!doc.html.contains("<!--sorane-layout-->"), "{}", doc.html);
    assert!(
        doc.html.contains("&lt;!--sorane-layout--&gt;"),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("callout-tip"), "{}", doc.html);
    assert!(
        doc.html.contains("data-callout=\"details\""),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("class=\"sorane-tabs\""), "{}", doc.html);
    assert!(doc.html.contains("class=\"sorane-steps\""), "{}", doc.html);
    assert!(
        doc.html
            .contains("<p class=\"sorane-steps-title\">手順</p>"),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains("Not a tab container") && doc.html.contains(":::tabs"),
        "malformed :::tabs should fall back literally: {}",
        doc.html
    );
}

#[test]
fn columns_cards_lead_center_align_and_editions_compose_cleanly() {
    let md = concat!(
        ":::lead\n",
        "重要なお知らせです。\n",
        ":::\n\n",
        "::::columns cols=2 ratio=2:1 align=center\n",
        ":::column\n",
        "Left content\n",
        ":::only slides\n",
        "Slide only bullet\n",
        ":::\n",
        ":::\n",
        ":::column\n",
        "Right content\n",
        ":::\n",
        "::::\n\n",
        ":::columns\n",
        "First break col\n",
        ":::columnbreak\n",
        "Second break col\n",
        ":::\n\n",
        ":::columns ratio=bad align=bogus\n",
        "First invalid\n",
        ":::columnbreak\n",
        "Second invalid\n",
        ":::\n\n",
        ":::cards 3\n",
        ":::card[設計]\n",
        "Card one body\n",
        ":::\n",
        ":::card[実装]\n",
        "Card two body\n",
        ":::\n",
        ":::\n\n",
        ":::center\n",
        "Centered statement\n",
        ":::\n\n",
        ":::align right\n",
        "2026年12月\n",
        ":::\n\n",
        ":::align bogus\n",
        "Invalid align stays literal\n",
        ":::\n",
    );

    let slide_opts = RenderOptions {
        targets: vec!["slides".into()],
        ..Default::default()
    };
    let slide_doc = render(md, &slide_opts).unwrap();
    assert!(
        slide_doc.html.contains("<div class=\"sorane-lead\">"),
        "{}",
        slide_doc.html
    );
    assert!(
        slide_doc
            .html
            .contains("<div class=\"sorane-columns\" data-columns=\"2\" data-ratio=\"2:1\" data-align=\"center\">"),
        "{}",
        slide_doc.html
    );
    assert!(
        slide_doc.html.contains("Slide only bullet"),
        "{}",
        slide_doc.html
    );
    assert_eq!(
        slide_doc
            .html
            .matches("<div class=\"sorane-column\">")
            .count(),
        4,
        "{}",
        slide_doc.html
    );
    assert!(
        slide_doc
            .html
            .contains("<div class=\"sorane-columns\" data-columns=\"2\">\n<div class=\"sorane-column\">\n<p>First break col</p>"),
        "{}",
        slide_doc.html
    );
    assert!(
        slide_doc.html.contains(":::columns ratio=bad align=bogus"),
        "invalid ratio/align should keep container literal: {}",
        slide_doc.html
    );
    assert!(
        slide_doc
            .html
            .contains("<div class=\"sorane-cards\" data-columns=\"3\">"),
        "{}",
        slide_doc.html
    );
    assert!(
        slide_doc.html.contains("<article class=\"sorane-card\">"),
        "{}",
        slide_doc.html
    );
    assert!(
        slide_doc
            .html
            .contains("<p class=\"sorane-card-title\">設計</p>"),
        "{}",
        slide_doc.html
    );
    assert!(
        slide_doc
            .html
            .contains("<div class=\"sorane-align sorane-align-center\">"),
        "{}",
        slide_doc.html
    );
    assert!(
        slide_doc
            .html
            .contains("<div class=\"sorane-align sorane-align-right\">"),
        "{}",
        slide_doc.html
    );
    assert!(
        slide_doc.html.contains(":::align bogus"),
        "invalid :::align should stay literal: {}",
        slide_doc.html
    );
    assert!(!slide_doc.html.contains("style="), "{}", slide_doc.html);

    let doc_opts = RenderOptions {
        targets: vec!["doc".into()],
        ..Default::default()
    };
    let doc = render(md, &doc_opts).unwrap();
    assert!(!doc.html.contains("Slide only bullet"), "{}", doc.html);
}

#[test]
fn code_block_attributes_highlighting_and_dos_caps() {
    let md = concat!(
        "```rust title=\"src/main.rs\" hl=\"2,4-5\" linenos\n",
        "fn main() {\n",
        "    /* keep multiline\n",
        "       comment safe */\n",
        "    let x = 1;\n",
        "    println!(\"{x}\");\n",
        "}\n",
        "```\n\n",
        "```ts{10} start=10\n",
        "const a = 1;\n",
        "const b = 2;\n",
        "```\n\n",
        "```python {2} showLineNumbers\n",
        "def hi():\n",
        "    return 1\n",
        "```\n\n",
        "```rust\n",
        "let plain = 1;\n",
        "```\n\n",
        "```rust hl=\"1-999999999\"\n",
        "let bounded = 1;\n",
        "```\n",
    );

    // Without highlight_code, attributes are still safe and plain fence stays simple <pre><code>
    let plain_doc = render(md, &RenderOptions::default()).unwrap();
    assert!(plain_doc.html.contains("src/main.rs"), "{}", plain_doc.html);
    assert!(
        plain_doc
            .html
            .contains("<pre><code class=\"language-rust\">let plain = 1;\n</code></pre>"),
        "{}",
        plain_doc.html
    );

    let hl_opts = RenderOptions {
        highlight_code: true,
        ..Default::default()
    };
    let doc = render(md, &hl_opts).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(
        doc.html.contains("<figure class=\"sorane-code-block\">"),
        "{}",
        doc.html
    );
    assert!(
        doc.html
            .contains("<figcaption class=\"sorane-code-title\">src/main.rs</figcaption>"),
        "{}",
        doc.html
    );
    assert!(
        doc.html.contains(
            "<pre class=\"sorane-code\" data-linenos=\"true\"><code class=\"language-rust\">"
        ),
        "{}",
        doc.html
    );
    assert!(doc.html.contains("data-line=\"10\""), "{}", doc.html);
    assert!(doc.html.contains("data-line=\"11\""), "{}", doc.html);
    assert!(
        doc.html
            .contains("<span class=\"sorane-code-line sorane-code-line-hl\" data-line=\"2\">    <span class=\"hl-cm\">"),
        "{}",
        doc.html
    );
    assert!(
        doc.html
            .contains("<span class=\"sorane-code-line\" data-line=\"3\"><span class=\"hl-cm\">"),
        "multiline comment span should be reopened on line 3: {}",
        doc.html
    );
    assert!(
        doc.html
            .contains("<span class=\"sorane-code-line sorane-code-line-hl\" data-line=\"10\">"),
        "ts{{10}} start=10 shorthand should highlight line 10: {}",
        doc.html
    );
    assert!(
        doc.html
            .contains("<span class=\"sorane-code-line sorane-code-line-hl\" data-line=\"2\">"),
        "spaced {{2}} shorthand should highlight: {}",
        doc.html
    );
    // Plain highlighted fence without attributes uses <pre class="sorane-code"> without data-linenos or title wrapper
    assert!(
        doc.html
            .contains("<pre class=\"sorane-code\"><code class=\"language-rust\"><span class=\"hl-kw\">let</span> plain"),
        "{}",
        doc.html
    );
    // Large hl interval does not OOM/hang and highlights line 1
    assert!(
        doc.html.contains("<span class=\"sorane-code-line sorane-code-line-hl\"><span class=\"hl-kw\">let</span> bounded"),
        "{}",
        doc.html
    );
    assert!(!doc.html.contains("style="), "{}", doc.html);
}

#[test]
fn expanded_syntax_highlighters_cover_all_new_languages_and_aliases() {
    let always_highlighted = [
        (
            "markdown",
            "# Heading\n\n`code` **bold** [link](https://example.com)\n",
        ),
        ("md", "## Subheading\n"),
        (
            "dockerfile",
            "FROM rust:1.80 AS builder\nRUN cargo build --release\n",
        ),
        ("containerfile", "FROM alpine:3.20\nCMD [\"sh\"]\n"),
        (
            "hcl",
            "resource \"aws_s3_bucket\" \"docs\" {\n  acl = \"private\"\n  count = 1\n}\n",
        ),
        (
            "terraform",
            "variable \"region\" { default = \"ap-northeast-1\" }\n",
        ),
        ("tf", "output \"url\" { value = \"https://example.com\" }\n"),
        ("gql", "query GetDoc { doc(id: 1) { title } }\n"),
        ("ruby", "def greet(name)\n  puts \"hello #{name}\"\nend\n"),
        ("rb", "class Item < Base\n  attr_reader :id\nend\n"),
        (
            "csharp",
            "public async Task<string> GetAsync() => \"ok\";\n",
        ),
        ("cs", "public sealed record Item(int Id);\n"),
        (
            "kotlin",
            "data class User(val id: Int)\nfun greet() = \"hi\"\n",
        ),
        ("kt", "suspend fun fetch(): String = \"ok\"\n"),
        (
            "swift",
            "struct User { let id: Int }\nfunc greet() -> String { \"hi\" }\n",
        ),
    ];

    let opts = RenderOptions {
        highlight_code: true,
        ..Default::default()
    };
    for (lang, code) in always_highlighted {
        let md = format!("```{lang}\n{code}```\n");
        let doc = render(&md, &opts).unwrap();
        assert!(
            doc.html.contains("<span class=\"hl-"),
            "expected highlight tokens for language `{lang}`:\n{}",
            doc.html
        );
    }

    // Bare graphql/protobuf/proto act as diagram fences when `diagrams` is enabled,
    // and fall back cleanly to plain <code class="language-..."> when `diagrams` is disabled
    // (their syntax highlighters live in highlight::highlight_code for split/direct callers).
    let diagram_or_code = [
        ("graphql", "type Query {\n  user(id: ID!): String\n}\n"),
        (
            "protobuf",
            "syntax = \"proto3\";\nmessage Request { string id = 1; }\n",
        ),
        ("proto", "service Api { rpc Get (Req) returns (Res); }\n"),
    ];
    for (lang, code) in diagram_or_code {
        let md = format!("```{lang}\n{code}```\n");
        let doc = render(&md, &opts).unwrap();
        #[cfg(feature = "diagrams")]
        assert!(
            doc.html.contains("class=\"diagram"),
            "expected diagram rendering for `{lang}` with diagrams feature:\n{}",
            doc.html
        );
        #[cfg(not(feature = "diagrams"))]
        assert!(
            doc.html
                .contains(&format!("<code class=\"language-{lang}\">")),
            "expected safe fallback for `{lang}` without diagrams feature:\n{}",
            doc.html
        );
    }
}

#[test]
fn standalone_html_includes_csp_safe_layout_and_print_css() {
    let md = concat!(
        ":::tabs\n",
        ":::tab[Overview]\n",
        ":::cards 2\n",
        ":::card[Policy]\n",
        "```rust title=\"lib.rs\" linenos\n",
        "pub fn ok() {}\n",
        "```\n",
        ":::\n",
        ":::\n",
        ":::\n",
        ":::\n",
    );
    let opts = RenderOptions {
        highlight_code: true,
        ..Default::default()
    };
    let html = render_standalone(md, &opts, None, &StandaloneOptions::default()).unwrap();
    assert!(!html.contains("style="), "{html}");
    assert!(html.contains(".sorane-tabs"), "{html}");
    assert!(
        html.contains(".sorane-tab-panel { display: block;"),
        "{html}"
    );
    assert!(
        html.contains(
            ".sorane-card, .sorane-code-block, .sorane-tab-panel, .sorane-columns { break-inside: avoid;"
        ),
        "expected print break-inside rules: {html}"
    );

    let no_print = render_standalone(
        md,
        &opts,
        None,
        &StandaloneOptions {
            print_styles: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!no_print.contains("@media print"), "{no_print}");
}

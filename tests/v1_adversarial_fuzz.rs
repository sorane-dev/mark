// SPDX-License-Identifier: MIT OR Apache-2.0

//! Adversarial robustness & deterministic mutation fuzz suite for v1.0 readiness.
//!
//! Verifies that no public parsing, rendering, SVG diagramming, spec extraction,
//! or linting entry point panics on malformed, deeply nested, truncated,
//! multibyte UTF-8, or hostile inputs, and that XSS payloads are never emitted unescaped.

use sorane_mark::{
    LintOptions, PreviewFormat, RenderOptions, Theme, extract_specs, lint, parse_document, preview,
    render, render_fence, render_fence_svg_with_theme, render_fence_with_theme,
};

const ADVERSARIAL_FENCES: &[&str] = &[
    "ebnf preview",
    "cddl preview",
    "cddl preview layout=diagram",
    "x509 preview",
    "pem preview",
    "csr preview",
    "sd-jwt preview",
    "did preview",
    "vc preview",
    "security-txt preview",
    "osv preview",
    "sigma preview",
    "aws-iam preview",
    "gitlab-ci preview",
    "gitlab-ci preview layout=diagram",
    "wireguard preview",
    "wireguard preview layout=diagram",
    "ssh-config preview",
    "otel-collector preview",
    "otel-collector preview layout=diagram",
    "prom-rules preview",
    "openapi-overlay preview",
    "openrpc preview",
    "cose preview",
    "vpat",
    "github-actions preview layout=diagram",
    "docker-compose preview layout=diagram",
    "k8s preview layout=diagram",
    "arazzo preview layout=diagram",
    "bpmn",
    "regex preview",
    "svg",
];

fn xorshift64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

#[test]
fn deeply_nested_asn1_cbor_ebnf_cddl_and_json_do_not_panic() {
    let dark = Theme::dark();

    // 1. Deeply nested ASN.1 DER SEQUENCE inside PEM (512 levels of 0x30 0x82 ...)
    let mut der = Vec::with_capacity(1200);
    for _ in 0..512 {
        der.extend_from_slice(&[0x30, 0x02]);
    }
    der.extend_from_slice(&[0x05, 0x00]);
    let b64 = base64_encode_std(&der);
    let pem = format!("-----BEGIN CERTIFICATE-----\n{b64}\n-----END CERTIFICATE-----\n");
    let _ = render_fence(&pem, "x509 preview");
    let _ = render_fence(&pem, "csr preview");
    let _ = render_fence(&pem, "pem preview");

    // 2. Deeply nested CBOR indefinite/definite arrays & maps for COSE/CWT
    let cbor_nested_hex = "81".repeat(512) + "f6";
    let _ = render_fence(&cbor_nested_hex, "cose preview");
    let cbor_map_hex = "a101".repeat(256) + "60";
    let _ = render_fence(&cbor_map_hex, "cose preview");
    let cbor_huge_len = "5bffffffffffffffff";
    let _ = render_fence(cbor_huge_len, "cose preview");

    // 3. Deeply nested EBNF groups/options/repeats
    let deep_ebnf = format!("r = {}{}{};", "(".repeat(256), "\"a\"", ")".repeat(256));
    let _ = render_fence_with_theme(&deep_ebnf, "ebnf preview", &dark);
    let _ = render_fence_svg_with_theme(&deep_ebnf, "ebnf preview", &dark);

    // 4. Deeply nested CDDL maps & cyclic references
    let deep_cddl = format!(
        "a = b\nb = a\nc = {}uint{}\n",
        "{ x: ".repeat(128),
        " }".repeat(128)
    );
    let _ = render_fence_with_theme(&deep_cddl, "cddl preview layout=diagram", &dark);
    let _ = render_fence_svg_with_theme(&deep_cddl, "cddl preview layout=diagram", &dark);

    // 5. Deeply nested JSON/YAML for structured specs
    let deep_json = format!("{}{}", "[".repeat(300), "]".repeat(300));
    for info in [
        "did preview",
        "vc preview",
        "osv preview",
        "aws-iam preview",
        "openapi-overlay preview",
        "openrpc preview",
        "vpat",
    ] {
        let _ = render_fence(&deep_json, info);
    }
    let _ = preview(&deep_json, PreviewFormat::Json);
    let _ = preview(&deep_json, PreviewFormat::Yaml);

    // 6. Malformed SD-JWT with huge tilde segments and invalid base64url
    let bad_sd_jwt = format!("eyJhbGciOiJub25lIn0.e30.sig{}", "~!!!".repeat(500));
    let _ = render_fence(&bad_sd_jwt, "sd-jwt preview");
}

#[test]
fn hostile_xss_payloads_are_escaped_across_new_fences_and_diagrams() {
    let dark = Theme::dark();
    let xss = "<script>alert(1)</script><img src=x onerror=alert(1)>";

    let samples: &[(&str, String)] = &[
        (
            "cddl preview layout=diagram",
            format!("root = {{ \"{xss}\" => tstr }}\n"),
        ),
        (
            "security-txt preview",
            format!("Contact: https://example.com/{xss}\nExpires: 2027-01-01T00:00:00Z\n"),
        ),
        (
            "wireguard preview layout=diagram",
            format!(
                "[Interface]\nAddress = 10.0.0.1/24\nPrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\n\n# {xss}\n[Peer]\nPublicKey = BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=\nAllowedIPs = 10.0.0.2/32\n"
            ),
        ),
        (
            "ssh-config preview",
            format!("Host {xss}\n  HostName 10.0.0.5\n  User admin\n"),
        ),
        (
            "gitlab-ci preview layout=diagram",
            format!("stages: [build]\n\"{xss}\":\n  stage: build\n  script: [\"echo hi\"]\n"),
        ),
        (
            "otel-collector preview layout=diagram",
            format!(
                "receivers:\n  otlp:\nexporters:\n  debug:\nservice:\n  pipelines:\n    \"{xss}\":\n      receivers: [otlp]\n      exporters: [debug]\n"
            ),
        ),
        (
            "vpat",
            format!(
                "product: \"{xss}\"\ncriteria:\n  - id: \"1.1.1\"\n    name: \"{xss}\"\n    level: A\n    status: Supports\n    remarks: \"{xss}\"\n"
            ),
        ),
    ];

    for (info, body) in samples {
        if let Some(Ok(html)) = render_fence_with_theme(body, info, &dark) {
            assert!(
                !html.contains("<script>"),
                "unescaped <script> in {info}: {html}"
            );
            assert!(
                !html.contains("<img src=x"),
                "unescaped <img> tag in {info}: {html}"
            );
        }
        if let Some(Ok(fence_svg)) = render_fence_svg_with_theme(body, info, &dark) {
            assert!(
                !fence_svg.svg.contains("<script>"),
                "unescaped <script> in SVG {info}: {}",
                fence_svg.svg
            );
        }
    }
}

#[test]
fn deterministic_mutation_fuzz_across_fences_and_markdown_pipeline() {
    let dark = Theme::dark();
    let corpus = [
        "",
        " \t\r\n",
        "\0\x01\x02\x1b[31m日本語🚀\u{200d}👨‍👩‍👧‍👦",
        "-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----",
        "a = b / c (* comment *)",
        "key: [1, 2, {a: \"<script>\", b: null}]",
        "groups:\n  - name: g\n    rules:\n      - alert: A\n        expr: up == 0\n",
        "services:\n  web:\n    image: nginx:latest\n    depends_on: [web]\n",
        "jobs:\n  a:\n    needs: [b]\n    runs-on: ubuntu-latest\n  b:\n    needs: [a]\n    runs-on: ubuntu-latest\n",
        "apiVersion: v1\nkind: Service\nmetadata:\n  name: s\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: d\n",
    ];

    let mut rng = 0x50FA_4E10_2026_1227_u64;
    let alphabet = [
        'a', '1', ':', '=', '{', '}', '[', ']', '(', ')', '<', '>', '/', '\\', '"', '\'', '\n',
        '\t', '~', ';', '#', '*', '.', '-', 'あ', '🚀', '\0',
    ];

    for (idx, info) in ADVERSARIAL_FENCES.iter().enumerate() {
        for seed in &corpus {
            let _ = render_fence(seed, info);
            let _ = render_fence_with_theme(seed, info, &dark);
        }
        // 8 deterministic mutated strings per fence
        for _ in 0..8 {
            let len = (xorshift64(&mut rng) % 160) as usize;
            let mut s = String::with_capacity(len * 2);
            for _ in 0..len {
                let c = alphabet[(xorshift64(&mut rng) as usize) % alphabet.len()];
                s.push(c);
            }
            let _ = render_fence(&s, info);
            if idx % 3 == 0 {
                let _ = render_fence_svg_with_theme(&s, info, &dark);
            }
        }
    }

    // End-to-end Markdown document pipeline with malformed frontmatter & nested fences
    let opts = RenderOptions::default();
    let lint_opts = LintOptions::default();
    for i in 0..24 {
        let fence = ADVERSARIAL_FENCES[i % ADVERSARIAL_FENCES.len()];
        let body = corpus[i % corpus.len()];
        let md = format!("---\ntitle: Fuzz {i}\n---\n\n# Heading {i}\n\n```{fence}\n{body}\n```\n");
        let _ = render(&md, &opts);
        let _ = parse_document(&md, &opts);
        let _ = lint(&md, &opts, &lint_opts);
        let _ = extract_specs(&md, &opts);
    }
}

#[test]
fn pathological_cjk_emphasis_delimiters_complete_in_linear_time() {
    let opts = RenderOptions::default();
    let unclosed = "**（".repeat(5_000);
    let _ = render(&unclosed, &opts).expect("unclosed CJK delimiters render safely");
    let alternating = "*（*）".repeat(5_000);
    let _ = render(&alternating, &opts).expect("alternating CJK delimiters render safely");
}

#[test]
fn adversarial_csl_math_macros_and_bibtex_stay_bounded_and_safe() {
    // 1. Malformed and oversized custom CSL XML
    for bad_csl in ["<style><unclosed", &"<x/>".repeat(80_000)] {
        let mut opts = RenderOptions::default();
        opts.csl_styles.insert("bad.csl".into(), bad_csl.to_owned());
        let src = "---\ncsl: bad.csl\n---\n\n[@a]\n\n```bibtex\n@book{a, title={T}, author={A}, year={2020}}\n```\n";
        let doc = render(src, &opts).expect("must not panic on bad CSL");
        assert!(!doc.diagnostics.is_empty());
    }

    // 2. Excess math_macros (>128) and recursive macro expansion
    let mut macro_lines = String::new();
    for i in 0..140 {
        macro_lines.push_str(&format!("  m{i}: \"x_{i}\"\n"));
    }
    macro_lines.push_str("  loopa: \"\\\\loopb\"\n  loopb: \"\\\\loopa\"\n");
    let src_macros = format!("---\nmath_macros:\n{macro_lines}---\n\n$$\\loopa$$\n");
    let doc_macros = render(&src_macros, &RenderOptions::default()).expect("must not panic");
    assert!(!doc_macros.diagnostics.is_empty());

    // 3. Hostile HTML/URL in BibTeX never executes or leaks unescaped tags
    let src_xss = "---\n---\n\n[@x]\n\n```bibtex\n@misc{x, author={<img src=x onerror=alert(1)>}, title={<script>alert(1)</script>}, url={javascript:alert(1)}}\n```\n";
    let doc_xss = render(src_xss, &RenderOptions::default()).expect("must not panic");
    assert!(!doc_xss.html.contains("<script>"));
    assert!(!doc_xss.html.contains("onerror=alert"));
    assert!(!doc_xss.html.contains("href=\"javascript:"));
}

#[test]
fn p1_adversarial_inline_footnotes_and_generic_attrs() {
    // 1. Unclosed inline footnote must not panic or hang.
    let unclosed = "Start ^[unclosed text without bracket";
    let doc_unclosed = render(unclosed, &RenderOptions::default()).expect("unclosed must not fail");
    assert!(doc_unclosed.html.contains("^[unclosed"));

    // 2. Deeply nested brackets exceed nesting limit and stay literal.
    let deep = format!("X ^[{}inner{}]", "[".repeat(16), "]".repeat(16));
    let doc_deep = render(&deep, &RenderOptions::default()).expect("deep nesting must not fail");
    assert!(doc_deep.html.contains("inner"));
    assert!(!doc_deep.html.contains("footnote-reference"));

    // 3. More than MAX_INLINE_FOOTNOTES (512) are capped safely.
    let mut many = String::new();
    for i in 0..600 {
        many.push_str(&format!("n{i}^[note {i}] "));
    }
    let doc_many = render(&many, &RenderOptions::default()).expect("many notes must not fail");
    let count = doc_many
        .html
        .matches("class=\"footnote-reference\"")
        .count();
    assert!(
        count <= 512,
        "expected inline footnotes to be capped at 512, got {count}"
    );

    // 4. Hostile generic span/div attributes are rejected cleanly.
    let hostile = r#"[click]{onclick=alert(1)} and [x]{.a"onmouseover=alert(1)}

::: {#bad onclick=alert(1)}
body
:::
"#;
    let doc_hostile = render(hostile, &RenderOptions::default()).expect("hostile attrs safe");
    assert!(doc_hostile.html.contains("[click]{onclick=alert(1)}"));
    assert!(!doc_hostile.html.contains("<span onclick"));
    assert!(!doc_hostile.html.contains("<div id=\"bad\""));
    assert!(!doc_hostile.html.contains("onmouseover=\"alert"));
}

#[test]
fn p2_adversarial_prepress_css_sanitization() {
    use sorane_mark::{PrepressConfig, StandaloneOptions, build_paged_media_css};
    for bad_bleed in [
        "3mm; background: url(evil)",
        "-3mm",
        "3mm 4mm",
        "calc(10mm)",
        "3em",
        "9999999999999999999999999mm",
    ] {
        let opts = StandaloneOptions {
            prepress: Some(PrepressConfig {
                bleed: Some(bad_bleed.to_owned()),
                marks: Some("crop; content: 'xss'".to_owned()),
                ..PrepressConfig::default()
            }),
            ..StandaloneOptions::default()
        };
        let css = build_paged_media_css(&opts, "en", false);
        assert!(
            !css.contains("bleed:"),
            "bad bleed {bad_bleed:?} leaked into CSS:\n{css}"
        );
        assert!(!css.contains("marks:"), "bad marks leaked into CSS:\n{css}");
        assert!(!css.contains("evil") && !css.contains("xss"));
    }
}

#[test]
fn adversarial_dialect_translator_rejects_unsafe_and_malformed_inputs() {
    use sorane_mark::{InputDialect, RenderOptions, render, translate_dialect};

    let cases = [
        // Backslash followed by multi-byte UTF-8 (regression for char-boundary slicing)
        "\\あ漢字《かんじ》 \\《《強調》》 \\![[pic.png]] \\漢字《かんじ》",
        // Multi-byte note name where len() - 3 lands inside a UTF-8 char
        "[[あa]]",
        // Deeply nested callout / alert markers
        &format!("{} [!NOTE] deep\n{} body\n", ">".repeat(64), ">".repeat(64)),
        // Unbalanced delimiters and control chars
        "｜《》 《《unclosed [[unclosed ![[unclosed {ref}`unclosed\0\x01\x1b",
        // Malformed / unclosed front matter
        "---\ntitle: unclosed\n漢字《かんじ》\n> [!NOTE] x\n",
        "+++\ntitle = 'unclosed\n[[Note]]\n",
        // Unsafe URL schemes inside Obsidian links/embeds
        "[[javascript:alert(1)|x]] ![[data:text/html,<script>x</script>]] [[vbscript:msgbox(1)]]",
        // Long ruby / bouten runs exceeding MAX_INLINE_LEN
        &format!("｜{}《{}》", "漢".repeat(20_000), "か".repeat(100)),
        &format!("《《{}》》", "あ".repeat(20_000)),
        // Escaped backslash before code span / math span with multi-byte chars
        "$\\あ + \\漢$ `[[a]]` ```\n> [!NOTE] x\n",
        // BOM + CRLF + mixed retired syntax
        "\u{feff}---\r\ntitle: t\r\n---\r\n\r\n[TOC]\r\n\r\n:::message alert\r\n漢字《か》\r\n:::\r\n",
    ];

    for input in cases {
        let first = translate_dialect(input, InputDialect::Auto);
        let second = translate_dialect(&first.text, InputDialect::Auto);
        assert_eq!(first.text, second.text, "non-idempotent on {input:?}");
        if let Ok(doc) = render(&first.text, &RenderOptions::default()) {
            assert!(
                !doc.html.contains("<script>"),
                "script leaked for {input:?}"
            );
            assert!(
                !doc.html.contains("href=\"javascript:"),
                "unsafe href for {input:?}"
            );
            assert!(!doc.html.contains("<img"), "unsafe img for {input:?}");
        }
    }

    // Unsafe URL schemes in Obsidian links/embeds must stay untranslated as inert text.
    let unsafe_obs =
        "[[javascript:alert(1)|x]] ![[data:text/html,<script>x</script>]] [[vbscript:msgbox(1)]]";
    let obs_res = translate_dialect(unsafe_obs, InputDialect::Auto);
    assert!(!obs_res.changed, "rewrote unsafe link: {}", obs_res.text);
    assert_eq!(obs_res.text, unsafe_obs);

    // Specifically verify escaped \![[ stays escaped and never becomes a wiki link or image.
    let escaped = translate_dialect("\\![[pic.png]]", InputDialect::Obsidian);
    assert_eq!(escaped.text, "\\![[pic.png]]");
    assert!(!escaped.changed);
}

#[cfg(feature = "diagrams")]
#[test]
fn mermaid_frontmatter_yaml_alias_bomb_is_bounded() {
    let bomb = "\
---
a: &a [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
b: &b [*a, *a, *a, *a, *a, *a, *a, *a, *a, *a]
c: &c [*b, *b, *b, *b, *b, *b, *b, *b, *b, *b]
d: &d [*c, *c, *c, *c, *c, *c, *c, *c, *c, *c]
---
flowchart LR
  A --> B
";
    let _ = render_fence(bomb, "mermaid");
}

fn base64_encode_std(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).copied().map(u32::from).unwrap_or(0);
        let b2 = chunk.get(2).copied().map(u32::from).unwrap_or(0);
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

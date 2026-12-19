// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{
    ChunkOptions, LintOptions, ProjectConfig, RenderOptions, ResolveOptions, StandaloneOptions,
    Theme, analyze, chunk, fix_lint, lint, render, render_standalone_with_theme_pair,
    render_with_theme_pair, resolve_markdown,
};

struct Xorshift64(u64);

impl Xorshift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }
}

const FRAGMENTS: &[&str] = &[
    "# Heading {#sec-1}\n\n",
    "### Skipped Level\n\n",
    "--- \n",
    "---\ntitle: 案内\naudience: external\n---\n\n",
    "+++\ntitle = \"TOML\"\n[vars]\nx = \"1\"\n+++\n\n",
    "> [!WARNING]\n> 注意: {申請|しんせい}の手順。\n\n",
    "| A | B |\n|---|---|\n| 1 | `code` |\n\n",
    "{++追加++}{--削除--}{~~旧~>新~~}{==強調==}{>>コメント<<}\n",
    ":::internal-only\n秘密 SECRET_TOKEN_XYZ\n:::\n",
    "[redacted: API_KEY_999]\n",
    "[^fn1]: 脚注の説明\n\n本文[^fn1] と [broken](#missing) と @fig:none。\n",
    "```rust\nfn x<'a>(s: &'a str) -> i32 { /* c */ let r = r#\"<script>\"#; 0x10 }\n```\n",
    "```json\n{\"k\": \"v\", \"n\": -12.5, \"b\": true}\n```\n",
    "```yaml\na: true\n# cm\nlist:\n  - 42\n```\n",
    "```toml\n[section]\nkey = \"val\"\n```\n",
    "```diff\n--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n```\n",
    "```html\n<div class=\"x\" onclick=\"bad()\">日本語 &amp;</div>\n```\n",
    "```sql\nSELECT id, name FROM users WHERE id = 1 -- trailing\n```\n",
    "```mermaid\ngraph LR\n  A --> B\n```\n",
    "```plantuml\nA -> B: call\n```\n",
    "```svg\n<svg><rect width=\"10\" height=\"10\"/></svg>\n```\n",
    "```qr\nhttps://example.org\n```\n",
    "```math\n\\frac{1}{2}\n```\n",
    "日本語テキスト\u{200d}e\u{0301}\r\n\u{feff}\0",
    "```\nunclosed fence\n",
    "[[wikilink|表示]] and [link](javascript:alert(1))\n",
    "[[term:unknown]] and ![[img.png|alt]]\n",
];

#[test]
fn deterministic_fuzz_documents_never_panic() {
    let mut rng = Xorshift64(0x5eed_cafe_1234_9876);
    let plain_opts = RenderOptions::default();
    let hl_opts = RenderOptions {
        highlight_code: true,
        ..Default::default()
    };
    let lint_opts = LintOptions::default();
    let light = Theme::light();
    let dark = Theme::dark();

    for case_idx in 0..450usize {
        let count = 2 + rng.gen_range(8);
        let mut doc = String::new();
        for _ in 0..count {
            let frag = FRAGMENTS[rng.gen_range(FRAGMENTS.len())];
            if rng.gen_range(4) == 0 && !frag.is_empty() {
                let mut slice_start = rng.gen_range(frag.len());
                while slice_start > 0 && !frag.is_char_boundary(slice_start) {
                    slice_start -= 1;
                }
                let mut slice_end = slice_start + rng.gen_range(frag.len() - slice_start + 1);
                while slice_end < frag.len() && !frag.is_char_boundary(slice_end) {
                    slice_end += 1;
                }
                doc.push_str(&frag[slice_start..slice_end]);
            } else {
                doc.push_str(frag);
            }
        }

        let _ = render(&doc, &plain_opts);
        let _ = render(&doc, &hl_opts);
        if case_idx % 5 == 0 {
            let _ = render_with_theme_pair(&doc, &hl_opts, &light, &dark);
        }
        let _ = analyze(&doc, &plain_opts);
        let _ = lint(&doc, &plain_opts, &lint_opts);
        if let Ok(fixed) = fix_lint(&doc, &plain_opts, &lint_opts) {
            let _ = render(&fixed.source, &plain_opts);
        }
        let _ = chunk(&doc, &plain_opts, &ChunkOptions::default());
        let _ = resolve_markdown(&doc, &plain_opts, &ResolveOptions::default());
        let _ = Theme::from_yaml(&doc);
        let _ = ProjectConfig::from_toml(&doc);
    }
}

#[test]
fn adversarial_xss_payloads_never_leak_executable_markup() {
    let payload_doc = concat!(
        "# Security Check\n\n",
        "[bad1](javascript:alert(1))\n",
        "[bad2](JaVaScRiPt:alert(2))\n",
        "[bad3](&#106;avascript:alert(3))\n",
        "[bad4](data:text/html,<script>alert(4)</script>)\n\n",
        "{++<script>alert(5)</script>++}\n\n",
        "```rust\nlet s = \"<script>alert(6)</script><img src=x onerror=alert(1)>\";\n```\n\n",
        "```html\n<script>alert(7)</script><div onclick=\"alert(8)\">x</div>\n```\n\n",
        "```json\n{\"xss\": \"<script>alert(9)</script>\"}\n```\n\n",
        "```yaml\npayload: \"<script>alert(10)</script>\"\n```\n",
    );

    let hl_opts = RenderOptions {
        highlight_code: true,
        critic_markup: sorane_mark::CriticMarkup::Review,
        ..Default::default()
    };
    let light = Theme::light();
    let dark = Theme::dark();

    for html in [
        render(payload_doc, &RenderOptions::default()).unwrap().html,
        render(payload_doc, &hl_opts).unwrap().html,
        render_with_theme_pair(payload_doc, &hl_opts, &light, &dark)
            .unwrap()
            .document
            .html,
        render_standalone_with_theme_pair(
            payload_doc,
            &hl_opts,
            &light,
            &dark,
            &StandaloneOptions {
                embed_json_ld: false,
                ..StandaloneOptions::default()
            },
        )
        .unwrap(),
    ] {
        let lower = html.to_ascii_lowercase();
        assert!(
            !lower.contains("<script"),
            "unexpected <script> in:\n{html}"
        );
        assert!(
            !lower.contains("<img"),
            "unexpected unescaped <img> tag in:\n{html}"
        );
        assert!(
            !lower.contains("<div onclick"),
            "unexpected unescaped <div onclick> tag in:\n{html}"
        );
        assert!(
            !lower.contains("href=\"javascript:"),
            "unexpected javascript href in:\n{html}"
        );
        assert!(
            !lower.contains("href=\"data:text/html"),
            "unexpected data:text/html href in:\n{html}"
        );
    }

    let standalone_with_json_ld = render_standalone_with_theme_pair(
        &format!("---\ntitle: \"Adv </script><script>alert(11)</script>\"\n---\n\n{payload_doc}"),
        &hl_opts,
        &light,
        &dark,
        &StandaloneOptions::default(),
    )
    .unwrap();
    let lower_json_ld = standalone_with_json_ld.to_ascii_lowercase();
    let mut rest = lower_json_ld.as_str();
    let mut json_ld_count = 0usize;
    while let Some(start) = rest.find("<script type=\"application/ld+json\">") {
        let prefix = &rest[..start];
        assert!(
            !prefix.contains("<script"),
            "unexpected non-JSON-LD <script> in:\n{standalone_with_json_ld}"
        );
        let after_open = &rest[start + "<script type=\"application/ld+json\">".len()..];
        let close = after_open
            .find("</script>")
            .expect("unclosed JSON-LD script block");
        let payload = &after_open[..close];
        assert!(
            !payload.contains("<script"),
            "unescaped <script in JSON-LD payload: {payload}"
        );
        json_ld_count += 1;
        rest = &after_open[close + "</script>".len()..];
    }
    assert_eq!(json_ld_count, 1);
    assert!(
        !rest.contains("<script"),
        "unexpected trailing <script> in:\n{standalone_with_json_ld}"
    );
    assert!(
        standalone_with_json_ld.contains("\\u003c/script\\u003e\\u003cscript\\u003e"),
        "expected escaped </script><script> inside JSON-LD:\n{standalone_with_json_ld}"
    );

    assert!(
        Theme::from_yaml("colors:\n  primary: 'red; } </style><script>alert(1)</script>'\n")
            .is_err()
    );
    assert!(Theme::from_yaml("typography:\n  font_family: \"Arial</style><script>\"\n").is_ok());
    let injected =
        Theme::from_yaml("typography:\n  font_family: \"Arial</style><script>\"\n").unwrap();
    assert!(!injected.stylesheet().css.contains("</style>"));
    assert!(!injected.stylesheet().css.contains("<script>"));
}

const ALL_FENCE_INFOS: &[&str] = &[
    "mermaid",
    "chart",
    "bpmn",
    "structurizr",
    "protobuf",
    "dbml",
    "dot",
    "d2",
    "wavedrom",
    "c4",
    "ascii-art",
    "ditaa",
    "rfc-diagram",
    "svgbob",
    "tree",
    "filetree",
    "trace-waterfall",
    "cargo-metadata",
    "go-mod-graph",
    "package-lock",
    "markdown-outline",
    "json-mindmap",
    "packet",
    "bitfield",
    "otel-trace",
    "markdown",
    "graphql diagram",
    "sql-ddl diagram",
    "openapi diagram",
    "json-schema diagram",
    "json diagram",
    "plantuml",
    "geojson",
    "topojson",
    "gpx",
    "gpx view=profile",
    "icalendar",
    "jsoncanvas",
    "turtle",
    "ntriples",
    "ansi",
    "asciicast",
    "bibtex",
    "csl-json",
    "abnf",
    "regex",
    "browser",
    "amendment",
    "gherkin",
    "decision-table",
    "dmn",
    "traceability",
    "cyclonedx",
    "sarif",
    "spdx",
    "har",
    "prometheus",
    "openmetrics",
    "rss",
    "atom",
    "egov-law",
    "law-provision",
    "tfplan",
    "k8s",
    "dns",
    "nginx",
    "sitemap",
    "vex",
    "http-exchange",
    "table-schema",
    "jwt",
    "jwks",
    "cron",
    "dotenv",
    "ini",
    "properties",
    "json-patch",
    "json-merge-patch",
    "github-actions",
    "docker-compose",
    "csp",
    "dockerfile",
    "systemd",
    "robots",
    "ui-spec",
    "rev-history",
    "raci",
    "slo",
    "stride",
    "adr",
    "roadmap",
    "incident",
    "api",
    "arch",
    "state-table",
    "asyncapi",
    "test-vectors",
    "finding",
    "fw-rule",
    "iam-matrix",
    "terms",
    "references",
    "itu-header",
    "iana",
    "conformance",
    "graphql",
    "sql-ddl",
    "openapi",
    "json-schema",
    "csv",
    "tsv",
    "jsonl preview",
    "json preview",
    "yaml preview",
    "toml preview",
    "xml preview",
    "diff preview",
    "vtt preview",
    "srt preview",
    "typst preview",
    "link",
    "qr",
    "svg",
    "prompt",
    "policy",
    "policy-list",
    "policy-refs",
    "sheet",
    "era-timeline",
    "annotated-image",
];

#[test]
fn deterministic_fuzz_all_fences_previews_and_workspace_never_panic() {
    use std::collections::{BTreeMap, HashSet};

    use sorane_mark::{
        Audience, CriticMarkup, HeadingIds, MetadataFormat, PreviewFormat, lint_workspace,
        lint_workspace_with_known_paths, parse_metadata, preview, render_fence,
        render_fence_with_theme, render_standalone, sarif_log, select_body,
    };

    let sample_payloads = [
        "",
        "graph TD\nA --> B\n",
        "{\"key\": [1, true, null], \"jp\": \"日本語\"}\n",
        "title: 設計\nitems:\n  - id: REQ-1\n    status: ok\n",
        "name = \"sorane\"\ncount = 42\n",
        "col1,col2\n日本語,値\n",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"10\" height=\"10\"/></svg>",
        "<xml><item attr=\"日本語\">v</item></xml>\n",
        "\u{feff}A -> B\r\n\0\u{200d}",
    ];
    let dark = Theme::dark();
    for &info in ALL_FENCE_INFOS {
        for &payload in &sample_payloads {
            let _ = render_fence(payload, info);
            let _ = render_fence_with_theme(payload, info, &dark);
        }
    }

    let formats = [
        PreviewFormat::Json,
        PreviewFormat::Jsonl,
        PreviewFormat::Yaml,
        PreviewFormat::Toml,
        PreviewFormat::Csv,
        PreviewFormat::Tsv,
        PreviewFormat::Xml,
    ];
    let mut rng = Xorshift64(0x9e37_79b9_7f4a_7c15);
    let known_paths: HashSet<String> = ["docs/existing.md", "assets/img.png", "inc.md"]
        .into_iter()
        .map(str::to_owned)
        .collect();

    for idx in 0..240usize {
        let mut buf = String::new();
        for _ in 0..3 {
            let part = FRAGMENTS[rng.gen_range(FRAGMENTS.len())];
            buf.push_str(part);
        }

        let format = formats[idx % formats.len()];
        let _ = preview(&buf, format);
        let _ = parse_metadata(&buf, MetadataFormat::Yaml);
        let _ = parse_metadata(&buf, MetadataFormat::Toml);

        let info = ALL_FENCE_INFOS[rng.gen_range(ALL_FENCE_INFOS.len())];
        let _ = render_fence(&buf, info);
        let _ = render_fence_with_theme(&buf, info, &dark);

        let mut includes = BTreeMap::new();
        includes.insert("inc.md".to_owned(), "Included\n".to_owned());
        let active_opts = RenderOptions {
            heading_ids: HeadingIds::Docs,
            audience: Some(Audience::External),
            critic_markup: CriticMarkup::Review,
            highlight_code: true,
            targets: vec!["rag".to_owned(), "doc".to_owned()],
            preserve_speaker_notes: true,
            includes,
            ..Default::default()
        };
        let _ = select_body(&buf, &active_opts);
        let _ = render_standalone(
            &buf,
            &active_opts,
            Some(&dark),
            &StandaloneOptions::default(),
        );
        let _ = chunk(
            &buf,
            &active_opts,
            &ChunkOptions {
                max_chars: Some(64),
                max_heading_level: 3,
                include_code_in_text: false,
                overlap_chars: 16,
                attach_referenced_footnotes: true,
                repeat_table_headers: true,
                expand_structured_fences: true,
                doc_id: Some("fuzz-ws".to_owned()),
            },
        );
        let _ = resolve_markdown(
            &buf,
            &active_opts,
            &ResolveOptions {
                include_front_matter: true,
                normalize_blank_lines: false,
                ..ResolveOptions::default()
            },
        );
        if let Ok(report) = lint(&buf, &active_opts, &LintOptions::default()) {
            let _ = sarif_log(&[("日本語/doc.md", &report)]);
        }

        let other = FRAGMENTS[rng.gen_range(FRAGMENTS.len())];
        let ws_files = [
            ("index.md", buf.as_str()),
            ("日本語/詳細.md", other),
            ("nested/child.md", "[[詳細]] [Up](../index.md#sec-1)\n"),
        ];
        let _ = lint_workspace(
            &ws_files,
            &RenderOptions::default(),
            &LintOptions::default(),
        );
        let _ = lint_workspace_with_known_paths(
            &ws_files,
            &known_paths,
            &RenderOptions::default(),
            &LintOptions::default(),
        );
    }
}

#[test]
fn regression_audit_invariants_end_to_end() {
    use sorane_mark::{Audience, lint_workspace, render_fence, sarif_log, select_body};

    // 1. Single-source built-in theme presets match parsed themes.
    assert!(Theme::builtin_yaml("light").is_some());
    assert!(Theme::builtin_yaml("DARK").is_some());
    assert!(Theme::builtin_yaml("nonexistent").is_none());
    let light_from_yaml = Theme::from_yaml(Theme::builtin_yaml("light").unwrap()).unwrap();
    let dark_from_yaml = Theme::from_yaml(Theme::builtin_yaml("dark").unwrap()).unwrap();
    assert_eq!(light_from_yaml.stylesheet(), Theme::light().stylesheet());
    assert_eq!(dark_from_yaml.stylesheet(), Theme::dark().stylesheet());

    // 2. SVG fence rejects executable scripts, foreignObject, and event handlers,
    //    and encapsulates valid SVGs inside data: URI <img> tags.
    for malicious_svg in [
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><foreignObject><body xmlns=\"http://www.w3.org/1999/xhtml\">x</body></foreignObject></svg>",
        "<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"><rect width=\"10\" height=\"10\"/></svg>",
    ] {
        assert!(
            matches!(render_fence(malicious_svg, "svg"), Some(Err(_))),
            "expected SVG validator rejection for: {malicious_svg}"
        );
    }
    let valid_svg = render_fence(
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><rect width=\"10\" height=\"10\"/></svg>",
        "svg",
    )
    .expect("svg renderer present")
    .expect("valid svg");
    assert!(valid_svg.contains("data:image/svg+xml;base64,"));
    assert!(!valid_svg.to_ascii_lowercase().contains("<script"));

    // 3. Edition redaction applies consistently across render, select_body, chunk, and resolve_markdown.
    let confidential =
        "# Public Title\n\n公開文。\n\n:::internal-only\nSECRET_INTERNAL_TOKEN\n:::\n";
    let ext_opts = RenderOptions {
        audience: Some(Audience::External),
        ..Default::default()
    };
    let rendered = render(confidential, &ext_opts).unwrap();
    let selected = select_body(confidential, &ext_opts).unwrap();
    let chunks = chunk(confidential, &ext_opts, &ChunkOptions::default()).unwrap();
    let resolved = resolve_markdown(confidential, &ext_opts, &ResolveOptions::default()).unwrap();
    assert!(!rendered.html.contains("SECRET_INTERNAL_TOKEN"));
    assert!(!selected.text.contains("SECRET_INTERNAL_TOKEN"));
    assert!(
        chunks
            .chunks
            .iter()
            .all(|c| !c.text.contains("SECRET_INTERNAL_TOKEN"))
    );
    assert!(!resolved.contains("SECRET_INTERNAL_TOKEN"));

    // 4. Autofix + lint + SARIF + workspace cross-file checks handle multibyte paths cleanly.
    let fixable = "# Top\n\n### Skipped\n\n![](img.png)\n";
    let fixed = fix_lint(fixable, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(!fixed.applied.is_empty());
    let before_report = lint(fixable, &RenderOptions::default(), &LintOptions::default()).unwrap();
    let sarif = sarif_log(&[("docs/案内.md", &before_report)]);
    assert_eq!(sarif["version"], "2.1.0");
    assert!(
        !sarif["runs"][0]["results"]
            .as_array()
            .expect("sarif results")
            .is_empty()
    );

    let ws_report = lint_workspace(
        &[
            (
                "docs/設計書.md",
                "# 設計\n\n[詳細へ](詳細.md#アーキテクチャ)\n\n```policy\n- id: POL-1\n  title: Auth\n```\n",
            ),
            (
                "docs/詳細.md",
                "# 詳細\n\n## アーキテクチャ {#アーキテクチャ}\n\n```policy\n- id: POL-1\n  title: Dup\n```\n",
            ),
        ],
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        ws_report
            .files
            .iter()
            .flat_map(|f| f.report.issues.iter())
            .any(|issue| issue.rule == "duplicate-policy-id")
    );
}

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
            &StandaloneOptions::default(),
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

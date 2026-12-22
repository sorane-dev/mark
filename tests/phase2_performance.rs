// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{cell::Cell, fmt::Write as _};

#[cfg(feature = "diagrams")]
use sorane_mark::render_with_theme_pair;
use sorane_mark::{
    ChunkOptions, FenceContext, LintOptions, MemoryFenceCache, RenderExtensions, RenderOptions,
    Theme, chunk, fence_cache_key, fix_lint, lint, lint_workspace, render, render_with_extensions,
    render_with_theme_pair_and_extensions,
};

#[test]
fn myst_definition_lists_and_large_non_dl_documents_preserve_output() {
    let mut md = String::from(":::{note}\nIntro note before long prose.\n:::\n\n");
    for idx in 0..1_500 {
        let _ = writeln!(md, "Plain paragraph line {idx} with ratio 1:2 in text.");
    }
    md.push_str("\n```rust\nfn demo() { let x = 1; }\n```\n\n");
    md.push_str(
        "Paragraph immediately before directive\n:::{tip}\nDirective still parsed.\n:::\n\n",
    );
    md.push_str("Outer Term\n:   Inner Term\n    : Nested definition\n");

    let doc = render(&md, &RenderOptions::default()).expect("render succeeds");
    assert!(doc.html.contains("callout-note"));
    assert!(doc.html.contains("callout-tip"));
    assert!(doc.html.contains("<code class=\"language-rust\">fn demo()"));
    assert!(doc.html.contains("Paragraph immediately before directive"));
    assert_eq!(doc.html.matches("<dl class=\"sorane-dl\">").count(), 2);
    assert!(doc.html.contains("Nested definition"));
}

#[test]
fn chunk_reuses_policy_titles_and_splits_oversized_sections_and_tables() {
    let mut md = String::from(
        "# Section\n\n\
         ```policy\n\
         id: POL-01\n\
         title: Digital Infrastructure\n\
         brief: Core modernization\n\
         ```\n\n\
         See @policy:POL-01[^fn1].\n\n\
         [^fn1]: Footnote referencing @policy:POL-01.\n\n",
    );
    for idx in 0..60 {
        let _ = writeln!(
            md,
            "Line {idx:02}: structured documentation text repeated to force block splitting."
        );
    }
    md.push_str("\n| Key | Value |\n| --- | --- |\n");
    for row in 0..40 {
        let _ = writeln!(md, "| row-{row:02} | value-{row:02}-payload |");
    }

    let chunks = chunk(
        &md,
        &RenderOptions::default(),
        &ChunkOptions {
            max_chars: Some(160),
            repeat_table_headers: true,
            attach_referenced_footnotes: true,
            ..Default::default()
        },
    )
    .expect("chunk succeeds");

    assert!(chunks.chunks.len() > 5);
    assert!(
        chunks
            .chunks
            .iter()
            .any(|c| c.text.contains("POL-01 Digital Infrastructure"))
    );
    assert!(
        chunks
            .chunks
            .iter()
            .filter(|c| !c.footnotes.is_empty())
            .any(|c| c.text.contains("POL-01 Digital Infrastructure"))
    );
    let table_chunks: Vec<_> = chunks
        .chunks
        .iter()
        .filter(|c| c.markdown.contains("| row-"))
        .collect();
    assert!(table_chunks.len() > 1);
    for table_chunk in table_chunks {
        assert!(
            table_chunk
                .markdown
                .starts_with("| Key | Value |\n| --- | --- |")
        );
    }
    for item in &chunks.chunks {
        assert_eq!(item.char_count, item.text.chars().count());
    }
}

#[test]
fn policy_lint_workspace_fix_and_table_alignment_remain_exact() {
    let md = concat!(
        "# Title\n\n",
        "```policy\n",
        "id: POL-10\n",
        "title: Policy Ten\n",
        "```\n\n",
        "```policy\n",
        "id: POL-10\n",
        "title: Duplicate Ten\n",
        "```\n\n",
        "```policy-refs\n",
        "- POL-10\n",
        "- POL-99\n",
        "```\n\n",
        "| Left | Center | Right |\n",
        "| :--- | :---: | ---: |\n",
        "| a | b | c |\n",
    );

    let report = lint(md, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "duplicate-policy-id")
    );
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "unresolved-policy-ref")
    );

    let no_fix_input = "# Clean\n\nBody paragraph.\n";
    let unchanged = fix_lint(
        no_fix_input,
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .expect("fix_lint succeeds");
    assert!(unchanged.applied.is_empty());
    assert_eq!(unchanged.source, no_fix_input);
    let direct = lint(
        no_fix_input,
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert_eq!(unchanged.remaining, direct);

    let fixable = "# Title\n\n### Skipped\n\n![](pic.png)\n";
    let fixed = fix_lint(fixable, &RenderOptions::default(), &LintOptions::default())
        .expect("fix_lint succeeds on fixable input");
    assert!(!fixed.applied.is_empty());
    assert!(fixed.source.contains("## Skipped"));
    assert!(fixed.source.contains("![Image](pic.png)"));
    assert_eq!(fixed.remaining.summary.warnings, 0);

    let ws = lint_workspace(
        &[
            (
                "a.md",
                "```policy\nid: POL-A\ntitle: Alpha\n```\n\nSee @policy:POL-A.\n",
            ),
            (
                "b.md",
                "```policy\nid: POL-A\ntitle: Duplicate\n```\n\nSee @policy:POL-A.\n",
            ),
        ],
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        ws.files[1]
            .report
            .issues
            .iter()
            .any(|i| i.rule == "duplicate-policy-id")
    );

    let rendered = render(md, &RenderOptions::default()).unwrap();
    assert!(rendered.html.contains(r#"<th align="left">"#));
    assert!(rendered.html.contains(r#"<th align="center">"#));
    assert!(rendered.html.contains(r#"<th align="right">"#));
    assert!(!rendered.html.contains("style=\"text-align:"));

    let no_table = render(no_fix_input, &RenderOptions::default()).unwrap();
    assert!(no_table.html.contains("Body paragraph."));
    assert!(!no_table.html.contains("align="));
}

#[test]
fn fence_cache_skips_plain_code_scopes_extensions_and_avoids_frame_collisions() {
    assert_ne!(
        fence_cache_key("bc", "a", None),
        fence_cache_key("c", "ab", None)
    );

    let plain_md = "```rust\nfn alpha() {}\n```\n\n```python\nprint(1)\n```\n";
    let mut cache = MemoryFenceCache::new();
    {
        let mut ext = RenderExtensions::new().with_cache(&mut cache);
        let doc = render_with_extensions(plain_md, &RenderOptions::default(), &mut ext).unwrap();
        assert!(doc.html.contains("language-rust"));
    }
    assert_eq!(cache.len(), 0);
    assert_eq!(cache.misses(), 0);
    assert_eq!(cache.hits(), 0);

    let qr_md = "```qr\nhttps://example.org/cache-test\n```\n";
    {
        let mut ext = RenderExtensions::new().with_cache(&mut cache);
        let _ = render_with_extensions(qr_md, &RenderOptions::default(), &mut ext).unwrap();
    }
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.misses(), 1);
    assert_eq!(cache.hits(), 0);

    {
        let mut ext = RenderExtensions::new().with_cache(&mut cache);
        let _ = render_with_extensions(qr_md, &RenderOptions::default(), &mut ext).unwrap();
    }
    assert_eq!(cache.misses(), 1);
    assert_eq!(cache.hits(), 1);

    struct KeyedQrOverride<'a> {
        tag: &'a str,
        calls: &'a Cell<usize>,
    }

    impl sorane_mark::FenceRenderer for KeyedQrOverride<'_> {
        fn cache_key(&self, ctx: &FenceContext<'_>) -> Option<String> {
            (ctx.language == "qr").then(|| format!("qr-override-v1:{}", self.tag))
        }

        fn render_fence(
            &mut self,
            ctx: &FenceContext<'_>,
        ) -> Option<Result<String, sorane_mark::FenceError>> {
            if ctx.language == "qr" {
                self.calls.set(self.calls.get() + 1);
                Some(Ok(format!("<custom-qr>{}</custom-qr>\n", self.tag)))
            } else {
                None
            }
        }
    }

    let hook_calls = Cell::new(0usize);
    {
        let mut ext = RenderExtensions::new()
            .before_builtin(KeyedQrOverride {
                tag: "override",
                calls: &hook_calls,
            })
            .with_cache(&mut cache);
        let doc = render_with_extensions(qr_md, &RenderOptions::default(), &mut ext).unwrap();
        assert!(doc.html.contains("<custom-qr>override</custom-qr>"));
        let doc2 = render_with_extensions(qr_md, &RenderOptions::default(), &mut ext).unwrap();
        assert!(doc2.html.contains("<custom-qr>override</custom-qr>"));
    }
    assert_eq!(hook_calls.get(), 1);
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.misses(), 2);
    assert_eq!(cache.hits(), 2);

    {
        let mut ext = RenderExtensions::new()
            .before_builtin(KeyedQrOverride {
                tag: "override-v2",
                calls: &hook_calls,
            })
            .with_cache(&mut cache);
        let doc3 = render_with_extensions(qr_md, &RenderOptions::default(), &mut ext).unwrap();
        assert!(doc3.html.contains("<custom-qr>override-v2</custom-qr>"));
    }
    assert_eq!(hook_calls.get(), 2);
    assert_eq!(cache.len(), 3);
}

#[test]
fn dual_theme_renders_invariant_fences_once_and_preserves_diagrams() {
    let md = "```qr\nhttps://example.org/dual\n```\n\n```prompt title=Hi\nhello\n```\n\n```rust\nlet a = 1;\n```\n";
    let mut cache = MemoryFenceCache::new();
    {
        let mut ext = RenderExtensions::new().with_cache(&mut cache);
        let themed = render_with_theme_pair_and_extensions(
            md,
            &RenderOptions::default(),
            &Theme::light(),
            &Theme::dark(),
            &mut ext,
        )
        .unwrap();
        assert_eq!(themed.document.html.matches("diagram--qr").count(), 1);
        assert_eq!(themed.document.html.matches("prompt-preview").count(), 1);
        assert!(!themed.document.html.contains("sorane-dual-light"));
    }
    // Only qr and prompt hit the cache, each once (plain rust skipped, invariant not doubled).
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.misses(), 2);
    assert_eq!(cache.hits(), 0);

    #[cfg(feature = "diagrams")]
    {
        let diagram_md =
            "```mermaid\ngraph LR\n  A --> B\n```\n\n```qr\nhttps://example.org/qr\n```\n";
        let themed = render_with_theme_pair(
            diagram_md,
            &RenderOptions::default(),
            &Theme::light(),
            &Theme::dark(),
        )
        .unwrap();
        assert!(themed.document.html.contains("<picture>"));
        assert_eq!(themed.document.html.matches("diagram--qr").count(), 1);
    }
}

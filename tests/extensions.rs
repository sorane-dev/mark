// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell::Cell;

use sorane_mark::{
    DiagnosticKind, FenceCache, FenceContext, FenceError, FenceRenderer, MemoryFenceCache,
    RenderExtensions, RenderOptions, StandaloneOptions, Theme, fence_cache_key,
    render_standalone_with_extensions, render_with_extensions, render_with_theme_and_extensions,
};

struct WidgetRenderer<'a> {
    calls: &'a Cell<usize>,
}

impl FenceRenderer for WidgetRenderer<'_> {
    fn cache_key(&self, ctx: &FenceContext<'_>) -> Option<String> {
        (ctx.language == "widget").then(|| "test-widget-v1".into())
    }

    fn render_fence(&mut self, ctx: &FenceContext<'_>) -> Option<Result<String, FenceError>> {
        if ctx.language != "widget" {
            return None;
        }
        self.calls.set(self.calls.get() + 1);
        let color = ctx
            .theme
            .and_then(|t| t.color("primary"))
            .unwrap_or("inherit");
        Some(Ok(format!(
            "<div class=\"widget\" data-color=\"{color}\">{}</div>\n",
            ctx.source.trim()
        )))
    }
}

#[test]
fn custom_renderers_extend_unknown_fences_and_preserve_builtin_and_code() {
    let source = concat!(
        "```widget\nhello\n```\n\n",
        "```qr\nhttps://example.com\n```\n\n",
        "```rust\nfn main() {}\n```\n",
    );
    let calls = Cell::new(0);
    let renderer = WidgetRenderer { calls: &calls };
    let mut ext = RenderExtensions::new().after_builtin(renderer);
    let doc = render_with_extensions(source, &RenderOptions::default(), &mut ext).unwrap();

    assert_eq!(calls.get(), 1);
    assert!(
        doc.html
            .contains("<div class=\"widget\" data-color=\"inherit\">hello</div>")
    );
    assert!(doc.html.contains("class=\"diagram diagram--qr\""));
    assert!(
        doc.html
            .contains("<code class=\"language-rust\">fn main() {}")
    );
    assert!(doc.diagnostics.is_empty());
}

#[test]
fn before_builtin_can_override_builtin_and_errors_emit_invalid_fence() {
    let source = concat!(
        "```qr\noverride-me\n```\n\n",
        "```broken-widget\nbad\n```\n",
    );

    let mut ext = RenderExtensions::new()
        .before_builtin(|ctx: &FenceContext<'_>| {
            (ctx.language == "qr")
                .then(|| Ok(format!("<custom-qr>{}</custom-qr>\n", ctx.source.trim())))
        })
        .after_builtin(|ctx: &FenceContext<'_>| {
            (ctx.language == "broken-widget").then(|| {
                Err(FenceError {
                    language: ctx.language.into(),
                    message: "widget parse failed".into(),
                })
            })
        });

    let doc = render_with_extensions(source, &RenderOptions::default(), &mut ext).unwrap();
    assert!(doc.html.contains("<custom-qr>override-me</custom-qr>"));
    assert!(!doc.html.contains("diagram--qr"));
    assert!(
        doc.html
            .contains("<code class=\"language-broken-widget\">bad")
    );
    assert_eq!(doc.diagnostics.len(), 1);
    assert_eq!(doc.diagnostics[0].kind, DiagnosticKind::InvalidFence);
    assert_eq!(
        doc.diagnostics[0].offset,
        source.find("```broken-widget").unwrap()
    );
}

#[test]
fn fence_cache_key_is_deterministic_and_theme_sensitive() {
    let t1 = Theme::from_yaml("colors:\n  primary: \"#112233\"\n").unwrap();
    let t2 = Theme::from_yaml("colors:\n  primary: \"#445566\"\n").unwrap();
    let t3 = Theme::from_yaml("colors:\n  chart: [\"#112233\", \"#abcdef\"]\n").unwrap();

    let k_none_a = fence_cache_key("body", "widget", None);
    let k_none_b = fence_cache_key("body", "widget", None);
    assert_eq!(k_none_a, k_none_b);
    assert_eq!(k_none_a.len(), 32);

    assert_ne!(k_none_a, fence_cache_key("body2", "widget", None));
    assert_ne!(k_none_a, fence_cache_key("body", "widget title=x", None));

    let k_t1 = fence_cache_key("body", "widget", Some(&t1));
    let k_t2 = fence_cache_key("body", "widget", Some(&t2));
    let k_t3 = fence_cache_key("body", "widget", Some(&t3));
    assert_ne!(k_none_a, k_t1);
    assert_ne!(k_t1, k_t2);
    assert_ne!(k_t1, k_t3);
}

#[test]
fn memory_fence_cache_reuses_entries_and_evicts_when_bounded() {
    let source = "```widget\ncached-payload\n```\n\n```widget\ncached-payload\n```\n";
    let calls = Cell::new(0usize);
    let mut cache = MemoryFenceCache::new();

    {
        let mut ext = RenderExtensions::new()
            .after_builtin(WidgetRenderer { calls: &calls })
            .with_cache(&mut cache);

        let first = render_with_extensions(source, &RenderOptions::default(), &mut ext).unwrap();
        let second = render_with_extensions(source, &RenderOptions::default(), &mut ext).unwrap();
        assert_eq!(first.html, second.html);
    }

    assert_eq!(calls.get(), 1);
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.misses(), 1);
    assert_eq!(cache.hits(), 3);

    // Bounded FIFO eviction
    let mut bounded = MemoryFenceCache::with_max_entries(2);
    bounded.insert("k1".into(), "v1".into());
    bounded.insert("k2".into(), "v2".into());
    bounded.insert("k3".into(), "v3".into());
    assert_eq!(bounded.len(), 2);
    assert_eq!(bounded.get("k1"), None);
    assert_eq!(bounded.get("k2").as_deref(), Some("v2"));
    assert_eq!(bounded.get("k3").as_deref(), Some("v3"));
}

#[test]
fn unkeyed_custom_renderers_bypass_cache_while_builtins_stay_cached() {
    let source = "```widget\nhello\n```\n\n```qr\nhttps://example.org/shared\n```\n";
    let mut cache = MemoryFenceCache::new();

    {
        let mut ext = RenderExtensions::new()
            .before_builtin(|ctx: &FenceContext<'_>| {
                (ctx.language == "widget").then(|| Ok("<p>config-v1</p>\n".into()))
            })
            .with_cache(&mut cache);
        let first = render_with_extensions(source, &RenderOptions::default(), &mut ext).unwrap();
        assert!(first.html.contains("<p>config-v1</p>"));
    }
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.misses(), 1);
    assert_eq!(cache.hits(), 0);

    {
        let mut ext = RenderExtensions::new()
            .before_builtin(|ctx: &FenceContext<'_>| {
                (ctx.language == "widget").then(|| Ok("<p>config-v2</p>\n".into()))
            })
            .with_cache(&mut cache);
        let second = render_with_extensions(source, &RenderOptions::default(), &mut ext).unwrap();
        assert!(second.html.contains("<p>config-v2</p>"));
        assert!(!second.html.contains("<p>config-v1</p>"));
    }
    // Only the built-in qr fence used the cache (1 miss then 1 hit).
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.misses(), 1);
    assert_eq!(cache.hits(), 1);
}

#[test]
fn keyed_custom_renderers_reflect_cache_key_changes() {
    struct LabelRenderer<'a> {
        label: &'a str,
        calls: &'a Cell<usize>,
    }

    impl FenceRenderer for LabelRenderer<'_> {
        fn cache_key(&self, ctx: &FenceContext<'_>) -> Option<String> {
            (ctx.language == "widget").then(|| format!("label-v1:{}", self.label))
        }

        fn render_fence(&mut self, ctx: &FenceContext<'_>) -> Option<Result<String, FenceError>> {
            if ctx.language != "widget" {
                return None;
            }
            self.calls.set(self.calls.get() + 1);
            Some(Ok(format!("<p>{}</p>\n", self.label)))
        }
    }

    let source = "```widget\nsame-payload\n```\n";
    let calls = Cell::new(0);
    let mut cache = MemoryFenceCache::new();

    {
        let mut ext = RenderExtensions::new()
            .before_builtin(LabelRenderer {
                label: "alpha",
                calls: &calls,
            })
            .with_cache(&mut cache);
        assert!(
            render_with_extensions(source, &RenderOptions::default(), &mut ext)
                .unwrap()
                .html
                .contains("<p>alpha</p>")
        );
        assert!(
            render_with_extensions(source, &RenderOptions::default(), &mut ext)
                .unwrap()
                .html
                .contains("<p>alpha</p>")
        );
    }
    assert_eq!(calls.get(), 1);

    {
        let mut ext = RenderExtensions::new()
            .before_builtin(LabelRenderer {
                label: "beta",
                calls: &calls,
            })
            .with_cache(&mut cache);
        let html = render_with_extensions(source, &RenderOptions::default(), &mut ext)
            .unwrap()
            .html;
        assert!(html.contains("<p>beta</p>"));
        assert!(!html.contains("<p>alpha</p>"));
    }
    assert_eq!(calls.get(), 2);
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.misses(), 2);
    assert_eq!(cache.hits(), 1);
}

#[test]
fn themed_and_standalone_renders_pass_theme_to_custom_fences() {
    let source = "---\ntitle: Ext Test\n---\n\n```widget\npayload\n```\n";
    let theme = Theme::from_yaml("colors:\n  primary: \"#0f766e\"\n").unwrap();
    let calls = Cell::new(0);
    let renderer = WidgetRenderer { calls: &calls };
    let mut cache = MemoryFenceCache::new();

    let mut ext = RenderExtensions::new()
        .after_builtin(renderer)
        .with_cache(&mut cache);

    let themed =
        render_with_theme_and_extensions(source, &RenderOptions::default(), &theme, &mut ext)
            .unwrap();
    assert!(themed.document.html.contains("data-color=\"#0f766e\""));
    assert!(themed.stylesheet.css.contains("#0f766e"));

    let standalone = render_standalone_with_extensions(
        source,
        &RenderOptions::default(),
        Some(&theme),
        &StandaloneOptions::default(),
        &mut ext,
    )
    .unwrap();
    assert!(standalone.starts_with("<!DOCTYPE html>"));
    assert!(standalone.contains("data-color=\"#0f766e\""));
    assert!(standalone.contains("#0f766e"));
    // Second render hit the fence cache populated by the first render.
    assert_eq!(calls.get(), 1);
}

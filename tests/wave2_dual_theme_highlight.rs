// SPDX-License-Identifier: MIT OR Apache-2.0

use std::process::Command;

#[cfg(feature = "diagrams")]
use sorane_mark::render_with_theme_pair;
use sorane_mark::{
    FenceContext, RenderExtensions, RenderOptions, StandaloneOptions, Theme, render,
    render_standalone_with_theme_pair, render_with_theme_pair_and_extensions,
};

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_temp_dir(name: &str) -> TempDirGuard {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sorane-mark-{name}-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    TempDirGuard(dir)
}

#[test]
fn dual_stylesheet_and_built_in_presets_preserve_structure() {
    let light = Theme::light();
    let dark = Theme::dark();
    assert!(!light.is_dark());
    assert!(dark.is_dark());

    let sheet_a = Theme::dual_stylesheet(&light, &dark);
    let sheet_b = Theme::dual_stylesheet(&light, &dark);
    assert_eq!(sheet_a, sheet_b);
    assert!(sheet_a.class_name.starts_with("sorane-theme-"));
    assert!(sheet_a.css.contains("color-scheme: light dark;"));

    let custom_light = Theme::from_yaml(
        "colors:\n  surface: '#fafafa'\n  text: '#111111'\ntypography:\n  heading_font_family: Noto Sans JP\n",
    )
    .unwrap();
    let custom_dark = Theme::from_yaml(
        "colors:\n  surface: '#111827'\n  text: '#f8fafc'\ntypography:\n  heading_font_family: Noto Sans JP\n",
    )
    .unwrap();
    let custom = Theme::dual_stylesheet(&custom_light, &custom_dark);
    let (_, after_media) = custom
        .css
        .split_once("@media (prefers-color-scheme: dark)")
        .expect("has dark media query");
    let (auto_part, forced_part) = after_media
        .split_once("[data-theme=\"dark\"]")
        .expect("has data-theme=dark override");
    assert!(auto_part.contains("--sm-surface: #111827;"));
    assert!(auto_part.contains("[data-theme=\"light\"]"));
    assert!(auto_part.contains(":is(h1,h2,h3,h4,h5,h6)"));
    assert!(forced_part.contains("--sm-surface: #111827;"));
    assert!(forced_part.contains(":is(h1,h2,h3,h4,h5,h6)"));
}

#[cfg(feature = "diagrams")]
#[test]
fn dual_theme_pair_merges_diagrams_as_picture_and_deduplicates_qr() {
    let md =
        "# Diagrams\n\n```mermaid\ngraph LR\n  A --> B\n```\n\n```qr\nhttps://example.org\n```\n";
    let themed = render_with_theme_pair(
        md,
        &RenderOptions::default(),
        &Theme::light(),
        &Theme::dark(),
    )
    .unwrap();
    let html = &themed.document.html;
    assert!(
        html.contains(
            r#"<picture><source media="(prefers-color-scheme: dark)" srcset="data:image/svg+xml;base64,"#
        ),
        "expected <picture> wrapper for theme-sensitive diagram, got:\n{html}"
    );
    assert_eq!(html.matches("<picture>").count(), 1);
    assert_eq!(html.matches("<img ").count(), 2);
    assert!(!html.contains("sorane-dual-light"));
    assert!(!html.contains("sorane-dual-dark"));
}

#[test]
fn dual_theme_extensions_fallback_and_invariant_dedup() {
    let md = "```panel\nStatus\n```\n\n```badge\nv1\n```\n";
    let mut ext = RenderExtensions::new().before_builtin(|ctx: &FenceContext<'_>| {
        if ctx.language == "panel" {
            let label = if ctx.theme.is_some_and(Theme::is_dark) {
                "DARK"
            } else {
                "LIGHT"
            };
            Some(Ok(format!("<div class=\"panel\">{label}</div>")))
        } else if ctx.language == "badge" {
            Some(Ok(format!(
                "<span class=\"badge\">{}</span>",
                ctx.source.trim()
            )))
        } else {
            None
        }
    });
    let themed = render_with_theme_pair_and_extensions(
        md,
        &RenderOptions::default(),
        &Theme::light(),
        &Theme::dark(),
        &mut ext,
    )
    .unwrap();
    let html = &themed.document.html;
    assert!(
        html.contains("<div class=\"sorane-dual-light\"><div class=\"panel\">LIGHT</div></div>")
    );
    assert!(html.contains("<div class=\"sorane-dual-dark\"><div class=\"panel\">DARK</div></div>"));
    assert_eq!(html.matches("<span class=\"badge\">v1</span>").count(), 1);
}

#[test]
fn standalone_dual_theme_emits_dark_body_and_highlight_styles() {
    let options = RenderOptions {
        highlight_code: true,
        ..Default::default()
    };
    let html = render_standalone_with_theme_pair(
        "# Dual Standalone\n\n```rust\nlet x = 1;\n```\n",
        &options,
        &Theme::light(),
        &Theme::dark(),
        &StandaloneOptions::default(),
    )
    .unwrap();
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("color-scheme: light dark;"));
    assert!(html.contains("@media (prefers-color-scheme: dark)"));
    assert!(html.contains("html:not([data-theme=\"light\"]) body:not([data-theme=\"light\"])"));
    assert!(html.contains(
        "html[data-theme=\"dark\"] body:not([data-theme=\"light\"]), body[data-theme=\"dark\"]"
    ));
    assert!(html.contains("#0f172a"));
    assert!(html.contains("--sm-hl-kw"));
    assert!(html.contains("<pre class=\"sorane-code\"><code class=\"language-rust\">"));
    assert!(html.contains("<span class=\"hl-kw\">let</span>"));
}

#[test]
fn syntax_highlighting_is_opt_in_and_xss_safe() {
    let md = "```rust\n// comment\nfn f<'a>(s: &'a str) -> i32 {\n    let raw = \"<script>&'\";\n    42\n}\n```\n\n```json\n{\"key\": \"val\", \"ok\": false, \"n\": 7}\n```\n\n```diff\n--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n```\n\n```unknownlang\nplain <x> text\n```\n";
    let off = render(md, &RenderOptions::default()).unwrap();
    assert!(off.html.contains("<pre><code class=\"language-rust\">"));
    assert!(!off.html.contains("sorane-code"));
    assert!(!off.html.contains("<span class=\"hl-"));

    let on = render(
        md,
        &RenderOptions {
            highlight_code: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        on.html
            .contains("<pre class=\"sorane-code\"><code class=\"language-rust\">")
    );
    assert!(on.html.contains("<span class=\"hl-cm\">// comment</span>"));
    assert!(on.html.contains("<span class=\"hl-kw\">fn</span>"));
    assert!(on.html.contains("<span class=\"hl-num\">42</span>"));
    assert!(!on.html.contains("<script>"));
    assert!(on.html.contains("&lt;script&gt;&amp;&#39;"));
    assert!(!on.html.contains("<span class=\"hl-str\">&#39;a"));

    assert!(
        on.html
            .contains("<span class=\"hl-attr\">&quot;key&quot;</span>")
    );
    assert!(
        on.html
            .contains("<span class=\"hl-str\">&quot;val&quot;</span>")
    );
    assert!(on.html.contains("<span class=\"hl-kw\">false</span>"));

    assert!(on.html.contains("<span class=\"hl-hdr\">--- a</span>"));
    assert!(on.html.contains("<span class=\"hl-del\">-old</span>"));
    assert!(on.html.contains("<span class=\"hl-add\">+new</span>"));

    assert!(
        on.html.contains(
            "<pre><code class=\"language-unknownlang\">plain &lt;x&gt; text\n</code></pre>"
        )
    );
}

#[test]
fn cli_dual_theme_presets_config_and_highlight() {
    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let tmp = make_temp_dir("wave2-cli");
    let doc_path = tmp.0.join("sample.md");
    std::fs::write(
        &doc_path,
        "# CLI Dual\n\n```rust\nconst N: usize = 3;\n```\n",
    )
    .unwrap();

    let out = Command::new(bin)
        .args([
            "--no-config",
            "--theme",
            "auto",
            "--standalone",
            "--highlight",
        ])
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let html = String::from_utf8_lossy(&out.stdout);
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("@media (prefers-color-scheme: dark)"));
    assert!(html.contains("<span class=\"hl-kw\">const</span>"));

    let light_out = Command::new(bin)
        .args(["--no-config", "--theme", "light"])
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(light_out.status.success());
    assert!(String::from_utf8_lossy(&light_out.stdout).contains("#ffffff"));

    let dark_out = Command::new(bin)
        .args(["--no-config", "--theme", "dark"])
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(dark_out.status.success());
    assert!(String::from_utf8_lossy(&dark_out.stdout).contains("#0f172a"));

    std::fs::write(
        tmp.0.join("light.yaml"),
        "colors:\n  surface: '#faf8f5'\n  text: '#1f2937'\n",
    )
    .unwrap();
    std::fs::write(
        tmp.0.join("dark.yaml"),
        "colors:\n  surface: '#18181b'\n  text: '#f4f4f5'\n",
    )
    .unwrap();
    let cfg_path = tmp.0.join("sorane-mark.toml");
    std::fs::write(
        &cfg_path,
        "theme = \"auto\"\ntheme_light = \"light.yaml\"\ntheme_dark = \"dark.yaml\"\n\n[options]\nhighlight_code = true\n",
    )
    .unwrap();
    let cfg_out = Command::new(bin)
        .arg("--config")
        .arg(&cfg_path)
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(
        cfg_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&cfg_out.stderr)
    );
    let cfg_html = String::from_utf8_lossy(&cfg_out.stdout);
    assert!(cfg_html.contains("#faf8f5"));
    assert!(cfg_html.contains("#18181b"));
    assert!(cfg_html.contains("<span class=\"hl-kw\">const</span>"));

    let fence_err = Command::new(bin)
        .args(["--no-config", "--theme", "auto", "--fences-json"])
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(!fence_err.status.success());

    let tok_err = Command::new(bin)
        .args([
            "--no-config",
            "--theme",
            "auto",
            "--theme-tokens-css",
            "tokens.css",
        ])
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(!tok_err.status.success());
}

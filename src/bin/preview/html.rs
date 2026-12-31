// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use sorane_mark::Theme;

use crate::cli_support::theme::LoadedThemeRef;

fn write_preview_root_vars(css: &mut String, selector: &str, theme: &Theme, indent: &str) {
    let _ = writeln!(css, "{indent}{selector} {{");
    if let Some(v) = theme.color("surface") {
        let _ = writeln!(css, "{indent}  --preview-bg: {v};");
    }
    if let Some(v) = theme.color("text") {
        let _ = writeln!(css, "{indent}  --preview-fg: {v};");
    }
    if let Some(v) = theme.color("surface_subtle") {
        let _ = writeln!(css, "{indent}  --preview-chrome-bg: {v};");
    }
    if let Some(v) = theme.color("primary") {
        let _ = writeln!(css, "{indent}  --preview-accent: {v};");
    }
    if let Some(v) = theme.color("text_muted") {
        let _ = writeln!(css, "{indent}  --preview-chrome-muted: {v};");
    }
    if let Some(v) = theme.color("link").or_else(|| theme.color("primary")) {
        let _ = writeln!(css, "{indent}  --preview-link: {v};");
    }
    if let Some(v) = theme
        .color("code_background")
        .or_else(|| theme.color("surface_subtle"))
    {
        let _ = writeln!(css, "{indent}  --preview-code-bg: {v};");
    }
    if theme.is_dark() {
        css.push_str(indent);
        css.push_str("  --preview-chrome-border: #334155;\n");
        css.push_str(indent);
        css.push_str("  --preview-table-border: #334155;\n");
        css.push_str(indent);
        css.push_str("  --preview-quote-border: #475569;\n");
        css.push_str(indent);
        css.push_str("  --preview-notice: #fbbf24;\n");
    } else {
        css.push_str(indent);
        css.push_str("  --preview-chrome-border: #dae4e9;\n");
        css.push_str(indent);
        css.push_str("  --preview-table-border: #cfdae0;\n");
        css.push_str(indent);
        css.push_str("  --preview-quote-border: #a7bec8;\n");
        css.push_str(indent);
        css.push_str("  --preview-notice: #953d08;\n");
    }
    let _ = writeln!(css, "{indent}}}");
}

#[cfg(test)]
pub(super) fn build_page_html(watch: bool, nonce: &str, theme: Option<&Theme>) -> String {
    build_page_html_mode(
        watch,
        false,
        false,
        nonce,
        theme.map_or(LoadedThemeRef::None, LoadedThemeRef::Single),
    )
}

const PREVIEW_BASE_CSS: &str = r#":root {
  --preview-bg: #ffffff;
  --preview-fg: #192937;
  --preview-chrome-bg: #f4f8fa;
  --preview-chrome-border: #dae4e9;
  --preview-accent: #00675d;
  --preview-chrome-muted: #506272;
  --preview-notice: #953d08;
  --preview-link: #006c84;
  --preview-code-bg: #f2f6f8;
  --preview-table-border: #cfdae0;
  --preview-quote-border: #a7bec8;
}
html, body { height: 100%; }
body { margin: 0; display: flex; flex-direction: column; background: var(--preview-bg); color: var(--preview-fg); font: 17px/1.8 system-ui, sans-serif; overflow-wrap: anywhere }
body.preview-frame-body { display: block; height: auto; min-height: 100% }
header { position: sticky; top: 0; background: var(--preview-chrome-bg); border-bottom: 1px solid var(--preview-chrome-border);
  font-size: 14px; display: flex; align-items: center; gap: 1rem; padding: .65rem 4vw; z-index: 1; flex-shrink: 0 }
header b { color: var(--preview-accent) }
header span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap }
.bg-toggle { display: inline-flex; gap: .25rem; margin-left: auto; flex-shrink: 0 }
.bg-toggle button { font: inherit; font-size: 12px; padding: .15rem .45rem; border-radius: .3rem;
  border: 1px solid var(--preview-chrome-border); background: transparent; color: var(--preview-chrome-muted); cursor: pointer }
.bg-toggle button[aria-pressed="true"] { background: var(--preview-accent); border-color: var(--preview-accent); color: #ffffff }
.view-controls { display: inline-flex; gap: .35rem; flex-shrink: 0; align-items: center }
.view-controls[hidden] { display: none }
.view-controls select { font: inherit; font-size: 12px; padding: .15rem .35rem; border-radius: .3rem;
  border: 1px solid var(--preview-chrome-border); background: var(--preview-chrome-bg); color: var(--preview-fg); cursor: pointer }
header small { margin-left: 0; white-space: nowrap; color: var(--preview-chrome-muted) }
main, #notice { max-width: 54rem; margin: 2rem auto; padding: 0 5vw }
#preview-frame { flex: 1 1 auto; width: 100%; border: 0; min-height: 0; background: transparent }
#notice { color: var(--preview-notice); font-size: .9rem }
#notice:empty { display: none }
a { color: var(--preview-link) }
h1,h2,h3 { line-height: 1.4; margin-top: 1.5em; letter-spacing: -.02em }
:target { scroll-margin-top: 4rem }
pre, :not(pre)>code { background: var(--preview-code-bg); border-radius: .3rem; padding: .15em .3em }
pre { padding: 1rem; overflow: auto }
img,svg { max-width: 100% }
table { border-collapse: collapse; font-size: .93em }
th,td { border: 1px solid var(--preview-table-border); padding: .35rem .75rem }
th { background: var(--preview-chrome-bg) }
blockquote { border-left: .25rem solid var(--preview-quote-border); margin-left: 0; padding-left: 1rem }
"#;

const PREVIEW_TAIL_CSS: &str = r#".patch-file thead th { white-space: nowrap }
.patch-file code, table.data-preview code { background: transparent; padding: 0 }
html[data-bg="light"] {
  --preview-bg: #ffffff;
  --preview-fg: #192937;
  --preview-chrome-bg: #f4f8fa;
  --preview-chrome-border: #dae4e9;
  --preview-accent: #00675d;
  --preview-chrome-muted: #506272;
  --preview-notice: #953d08;
  --preview-link: #006c84;
  --preview-code-bg: #f2f6f8;
  --preview-table-border: #cfdae0;
  --preview-quote-border: #a7bec8;
}
html[data-bg="light"] main > div {
  background-color: transparent;
  color: #192937;
  --sm-surface: transparent;
  --sm-surface-subtle: #f1f5f9;
  --sm-text: #192937;
  --sm-text-muted: #506272;
  --sm-link: #006c84;
  --sm-code-background: #f2f6f8;
  --sm-code-text: #192937;
}
html[data-bg="dark"] {
  --preview-bg: #0f172a;
  --preview-fg: #f1f5f9;
  --preview-chrome-bg: #1e293b;
  --preview-chrome-border: #334155;
  --preview-accent: #60a5fa;
  --preview-chrome-muted: #94a3b8;
  --preview-notice: #fbbf24;
  --preview-link: #60a5fa;
  --preview-code-bg: #1e293b;
  --preview-table-border: #334155;
  --preview-quote-border: #475569;
}
html[data-bg="dark"] .bg-toggle button[aria-pressed="true"] {
  color: #0f172a;
}
html[data-bg="dark"] main > div {
  background-color: transparent;
  color: #f1f5f9;
  --sm-surface: transparent;
  --sm-surface-subtle: #1e293b;
  --sm-text: #f1f5f9;
  --sm-text-muted: #94a3b8;
  --sm-link: #60a5fa;
  --sm-code-background: #1e293b;
  --sm-code-text: #e2e8f0;
}
html[data-bg="grid"] {
  --grid-base: #f8fafc;
  --grid-tile: #dce4ec;
}
html[data-bg="grid"][data-theme-dark="true"] {
  --grid-base: #0f172a;
  --grid-tile: #1e293b;
}
html[data-bg="grid"] body {
  background-color: var(--grid-base);
  background-image:
    linear-gradient(45deg, var(--grid-tile) 25%, transparent 25%),
    linear-gradient(-45deg, var(--grid-tile) 25%, transparent 25%),
    linear-gradient(45deg, transparent 75%, var(--grid-tile) 75%),
    linear-gradient(-45deg, transparent 75%, var(--grid-tile) 75%);
  background-size: 16px 16px;
  background-position: 0 0, 0 8px, 8px -8px, -8px 0;
}
html[data-bg="grid"] main > div {
  background-color: transparent;
  --sm-surface: transparent;
}
.sorane-sync-highlight {
  outline: 2px solid var(--preview-accent);
  outline-offset: 4px;
  border-radius: .2rem;
  transition: outline-color .8s ease-out;
}
#layout-report {padding: .6rem 1rem; white-space: pre-wrap; overflow-wrap: anywhere}
.export-pdf { font: inherit; font-size: 12px; padding: .15rem .5rem; border-radius: .3rem;
  border: 1px solid var(--preview-accent); background: transparent; color: var(--preview-accent);
  text-decoration: none; white-space: nowrap; flex-shrink: 0 }
.export-pdf:hover { background: var(--preview-accent); color: #ffffff }
html[data-bg="dark"] .export-pdf:hover { color: #0f172a }
"#;

pub(super) fn build_preview_css(theme: LoadedThemeRef<'_>) -> String {
    let theme_css = match theme {
        LoadedThemeRef::None => String::new(),
        LoadedThemeRef::Single(theme) => {
            let mut css = theme.stylesheet().css;
            css.push('\n');
            write_preview_root_vars(&mut css, ":root", theme, "");
            css
        }
        LoadedThemeRef::Dual { light, dark } => {
            let mut css = Theme::dual_stylesheet(light, dark).css;
            css.push('\n');
            write_preview_root_vars(&mut css, ":root", light, "");
            css.push_str("@media (prefers-color-scheme: dark) {\n");
            write_preview_root_vars(&mut css, "html[data-bg=\"auto\"]", dark, "  ");
            css.push_str(
                "  html[data-bg=\"grid\"] { --grid-base: #0f172a; --grid-tile: #1e293b; }\n",
            );
            css.push_str("}\n");
            css
        }
    };
    let mut out = String::with_capacity(
        PREVIEW_BASE_CSS.len()
            + sorane_mark::BASE_CSS.len()
            + theme_css.len()
            + PREVIEW_TAIL_CSS.len()
            + 2,
    );
    out.push_str(PREVIEW_BASE_CSS);
    out.push_str(sorane_mark::BASE_CSS);
    out.push('\n');
    out.push_str(&theme_css);
    out.push('\n');
    out.push_str(PREVIEW_TAIL_CSS);
    out
}

pub(super) fn build_page_html_mode(
    watch: bool,
    editor_sync: bool,
    checked_public_export: bool,
    nonce: &str,
    theme: LoadedThemeRef<'_>,
) -> String {
    let theme_dark = matches!(theme, LoadedThemeRef::Single(t) if t.is_dark());
    include_str!("index.html")
        .replace("{{watch}}", if watch { "true" } else { "false" })
        .replace(
            "{{editor_sync}}",
            if editor_sync { "true" } else { "false" },
        )
        .replace(
            "{{checked_public_export}}",
            if checked_public_export {
                r#"<a class="export-pdf" href="export-public.pdf" download>Export checked public PDF</a>"#
            } else {
                ""
            },
        )
        .replace("{{nonce}}", nonce)
        .replace("{{theme_dark}}", if theme_dark { "true" } else { "false" })
}

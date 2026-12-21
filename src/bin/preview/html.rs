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

pub(super) fn build_page_html_mode(
    watch: bool,
    editor_sync: bool,
    checked_public_export: bool,
    nonce: &str,
    theme: LoadedThemeRef<'_>,
) -> String {
    let theme_dark = matches!(theme, LoadedThemeRef::Single(t) if t.is_dark());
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
        .replace("{{css}}", sorane_mark::BASE_CSS)
        .replace("{{theme_css}}", &theme_css)
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use turbo_dom_raster::{ScreenshotOptions, Viewport, screenshot_png_with_options};

use crate::{fence::uint_attr, inline::escape};

pub(crate) fn render(
    source: &str,
    mode: &str,
    theme: Option<&crate::Theme>,
) -> Result<super::fence::DiagramImage, String> {
    let width = uint_attr(mode, "width", 720, 160, 1600, || {
        "width must be between 160 and 1600".into()
    })?;
    let height = uint_attr(mode, "height", 480, 120, 1200, || {
        "height must be between 120 and 1200".into()
    })?;
    if source.trim().is_empty() || source.matches('<').take(513).count() > 512 {
        return Err("expected a nonempty mockup with at most 512 tags".into());
    }
    let viewport = Viewport { width, height };
    let html = if mode.split_whitespace().next() == Some("html") {
        validate_browser_html(source)?;
        format!("<!doctype html>\n{source}")
    } else {
        let mut lines = source.lines().filter(|line| !line.trim().is_empty());
        let address = lines.next().unwrap_or_default();
        let body = escape(&lines.collect::<Vec<_>>().join("\n"));
        let ink = theme.and_then(|t| t.color("text")).unwrap_or("#0f172a");
        let header_bg = theme
            .and_then(|t| t.color("surface_subtle"))
            .unwrap_or("#e2e8f0");
        let border = theme.and_then(|t| t.color("primary")).unwrap_or("#cbd5e1");
        format!(
            "<!doctype html><style>body{{margin:0;font:16px sans-serif;color:{ink}}}header{{padding:14px 20px;background:{header_bg};border-bottom:1px solid {border}}}main{{padding:20px;white-space:pre-wrap}}</style><header>{}</header><main>{body}</main>",
            escape(address)
        )
    };
    let mut options = ScreenshotOptions::default();
    options.omit_background = true;
    let bytes = screenshot_png_with_options(&html, "", viewport, &Default::default(), &options)
        .map_err(|error| format!("mockup could not be rasterized: {error:?}"))?;
    Ok(super::fence::DiagramImage::Png(bytes))
}

fn validate_browser_html(source: &str) -> Result<(), String> {
    let clean: String = source.chars().filter(|c| *c != '\0').collect();
    let lower = clean.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while let Some(rel) = bytes[i..].iter().position(|&b| b == b'<') {
        let mut pos = i + rel + 1;
        if bytes.get(pos) == Some(&b'/') {
            pos += 1;
        }
        let start = pos;
        while let Some(&b) = bytes.get(pos) {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                pos += 1;
            } else {
                break;
            }
        }
        let tag = &lower[start..pos];
        if matches!(
            tag,
            "script" | "iframe" | "object" | "embed" | "meta" | "link" | "base" | "svg"
        ) {
            return Err(format!("browser HTML mockup cannot contain <{tag}> tags"));
        }
        if tag == "style"
            && start == i + rel + 1
            && let Some(gt_rel) = bytes[pos..].iter().position(|&b| b == b'>')
        {
            let body_start = pos + gt_rel + 1;
            let body_end = lower[body_start..]
                .find("</style")
                .map_or(clean.len(), |end| body_start + end);
            if crate::fence::has_external_css_url(&clean[body_start..body_end]) {
                return Err("browser HTML <style> cannot reference external resources".into());
            }
        }
        i = pos.max(i + rel + 1);
    }

    let compact: String = lower
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect();
    for forbidden in [
        "data:image/svg+xml",
        "javascript:",
        "vbscript:",
        "file://",
        "@import",
    ] {
        if compact.contains(forbidden) {
            return Err(format!(
                "browser HTML mockup contains disallowed resource or scheme ({forbidden})"
            ));
        }
    }

    // Validate CSS inside inline style attributes (both quoted and unquoted).
    let mut scan = 0;
    while let Some(rel) = lower[scan..].find("style=") {
        let attr_idx = scan + rel;
        let prev_ok = attr_idx == 0
            || !lower.as_bytes()[attr_idx - 1].is_ascii_alphanumeric()
                && lower.as_bytes()[attr_idx - 1] != b'-';
        let mut val_start = attr_idx + 6;
        scan = val_start;
        if !prev_ok {
            continue;
        }
        while let Some(&b) = clean.as_bytes().get(val_start) {
            if b.is_ascii_whitespace() {
                val_start += 1;
            } else {
                break;
            }
        }
        let css = match clean.as_bytes().get(val_start) {
            Some(&q @ (b'"' | b'\'')) => {
                let content_start = val_start + 1;
                let end = clean.as_bytes()[content_start..]
                    .iter()
                    .position(|&b| b == q)
                    .map_or(clean.len(), |p| content_start + p);
                scan = end.min(clean.len());
                &clean[content_start..end]
            }
            Some(_) => {
                let end = clean.as_bytes()[val_start..]
                    .iter()
                    .position(|&b| b.is_ascii_whitespace() || b == b'>')
                    .map_or(clean.len(), |p| val_start + p);
                scan = end;
                &clean[val_start..end]
            }
            None => "",
        };
        if crate::fence::has_external_css_url(css) {
            return Err("browser HTML inline style cannot reference external resources".into());
        }
    }
    Ok(())
}

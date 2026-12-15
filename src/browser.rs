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

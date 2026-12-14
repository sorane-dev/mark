// SPDX-License-Identifier: MIT OR Apache-2.0

use turbo_dom_raster::{ScreenshotOptions, Viewport, screenshot_png_with_options};

use crate::{fence::uint_attr, inline::escape};

pub(crate) fn render(source: &str, mode: &str) -> Result<super::fence::DiagramImage, String> {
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
        format!(
            "<!doctype html><style>body{{margin:0;font:16px sans-serif;color:#0f172a;background:#fff}}header{{padding:14px 20px;background:#e2e8f0;border-bottom:1px solid #cbd5e1}}main{{padding:20px;white-space:pre-wrap}}</style><header>{}</header><main>{body}</main>",
            escape(address)
        )
    };
    let bytes = screenshot_png_with_options(
        &html,
        "",
        viewport,
        &Default::default(),
        &ScreenshotOptions::default(),
    )
    .map_err(|error| format!("mockup could not be rasterized: {error:?}"))?;
    Ok(super::fence::DiagramImage::Png(bytes))
}

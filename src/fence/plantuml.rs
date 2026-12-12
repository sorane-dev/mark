// SPDX-License-Identifier: MIT OR Apache-2.0

use super::{DiagramImage, render_image};

pub(super) fn render(source: &str, language: &str, attrs: &str) -> Result<String, String> {
    let svg = plantuml(source)?;
    render_image(source, language, attrs, DiagramImage::Svg(svg))
}

fn plantuml(source: &str) -> Result<String, String> {
    if source
        .lines()
        .any(|line| line.trim_start().starts_with('!'))
    {
        return Err("PlantUML preprocessor directives are disabled in Markdown fences".into());
    }
    puml::render_source_to_svg(source).map_err(|error| error.message)
}

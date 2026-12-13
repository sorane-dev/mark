// SPDX-License-Identifier: MIT OR Apache-2.0

use puml::ast::StatementKind;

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
    let mut svg = puml::render_source_to_svg(source).map_err(|error| error.message)?;
    if let Some(background) = canvas_background(&svg)
        && !has_explicit_background(source)
    {
        svg.replace_range(background, "");
    }
    Ok(svg)
}

fn canvas_background(svg: &str) -> Option<std::ops::Range<usize>> {
    let doc = roxmltree::Document::parse(svg).ok()?;
    let root = doc.root_element();
    // puml emits the canvas as the first drawn element, even in families
    // whose renderers hard-code their canvas color.
    let rect = root
        .children()
        .filter(roxmltree::Node::is_element)
        .find(|node| !matches!(node.tag_name().name(), "defs" | "style" | "title" | "desc"))?;
    (rect.has_tag_name("rect")
        && ["width", "height"].iter().all(|&edge| {
            rect.attribute(edge)
                .is_some_and(|size| size == "100%" || root.attribute(edge) == Some(size))
        })
        && ["x", "y"]
            .iter()
            .all(|&pos| matches!(rect.attribute(pos), None | Some("0")))
        && rect.attribute("fill").is_some()
        && matches!(rect.attribute("stroke"), None | Some("none")))
    .then(|| rect.range())
}

fn has_explicit_background(source: &str) -> bool {
    let header = source.trim_start().lines().next().unwrap_or_default();
    let header = header.to_ascii_lowercase();
    if header.starts_with("@startditaa") && header.contains("background=") {
        return true;
    }
    if !source.to_ascii_lowercase().contains("backgroundcolor") {
        return false;
    }

    puml::parse(source).is_ok_and(|doc| {
        doc.statements
            .iter()
            .any(|statement| match &statement.kind {
                StatementKind::SkinParam { key, .. } => key.eq_ignore_ascii_case("backgroundcolor"),
                StatementKind::StyleParam { key, property, .. } => key
                    .as_deref()
                    .unwrap_or(property)
                    .eq_ignore_ascii_case("backgroundcolor"),
                _ => false,
            })
    })
}

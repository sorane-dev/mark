// SPDX-License-Identifier: MIT OR Apache-2.0

use puml::ast::StatementKind;

use super::{DiagramImage, render_image};

pub(super) fn render(source: &str, language: &str, attrs: &str) -> Result<String, String> {
    let svg = plantuml(source)?;
    let mut html = render_image(source, language, attrs, DiagramImage::Svg(svg))?;
    crate::disclosure::maybe_append_source(&mut html, source, language, attrs)?;
    Ok(html)
}

pub(super) fn render_svg(source: &str) -> Result<String, String> {
    plantuml(source)
}

fn plantuml(source: &str) -> Result<String, String> {
    if source
        .lines()
        .any(|line| line.trim_start().starts_with('!'))
    {
        return Err("PlantUML preprocessor directives are disabled in Markdown fences".into());
    }
    let (mut svg, explicit_background) = if is_specialized_source(source) {
        let svg = puml::render_source_to_svg(source).map_err(|error| error.message)?;
        let header = source.trim_start().lines().next().unwrap_or_default();
        let ditaa_bg = starts_with_ignore_ascii_case(header, "@startditaa")
            && header.to_ascii_lowercase().contains("background=");
        (svg, ditaa_bg)
    } else {
        let document = puml::parse(source).map_err(|error| error.message)?;
        let explicit = has_explicit_background(&document);
        let model = puml::normalize_family(document).map_err(|error| error.message)?;
        let pages = puml::render_svg_pages_from_model(&model);
        if pages.len() > 1 {
            return Err("multiple pages detected; use render_source_to_svgs or --multi".into());
        }
        (pages.into_iter().next().unwrap_or_default(), explicit)
    };
    if !explicit_background && let Some(background) = canvas_background(&svg) {
        svg.replace_range(background, "");
    }
    Ok(svg)
}

fn starts_with_ignore_ascii_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn is_specialized_source(source: &str) -> bool {
    let trimmed = source.trim_start();
    [
        "@startregex",
        "@startebnf",
        "@startmath",
        "@startlatex",
        "@startditaa",
    ]
    .iter()
    .any(|prefix| starts_with_ignore_ascii_case(trimmed, prefix))
}

fn canvas_background(svg: &str) -> Option<std::ops::Range<usize>> {
    let doc = super::parse_xml(svg, 32_768).ok()?;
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

fn has_explicit_background(doc: &puml::ast::Document) -> bool {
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
}

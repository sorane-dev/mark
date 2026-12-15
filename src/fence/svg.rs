// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{HashMap, HashSet};

pub(crate) fn parse_xml(
    source: &str,
    nodes_limit: u32,
) -> Result<roxmltree::Document<'_>, roxmltree::Error> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(source, options)
}

pub(super) fn svg_bytes(svg: String) -> Result<Vec<u8>, String> {
    validate_svg(&svg)?;
    Ok(svg.into_bytes())
}

pub(crate) fn validate_svg(svg: &str) -> Result<(), &'static str> {
    if svg.len() > super::MAX_IMAGE_BYTES {
        return Err("diagram image exceeds 1 MiB");
    }
    let document = parse_xml(svg, 32_768).map_err(|_| "renderer returned invalid SVG")?;
    if !document
        .root_element()
        .has_tag_name(("http://www.w3.org/2000/svg", "svg"))
    {
        return Err("renderer did not return an SVG root");
    }
    Ok(())
}

pub(super) fn validate_user_svg(svg: &str) -> Result<(), String> {
    if svg.len() > super::MAX_IMAGE_BYTES {
        return Err("diagram image exceeds 1 MiB".into());
    }
    let document = parse_xml(svg, 8_192).map_err(|_| "invalid SVG")?;
    if !document
        .root_element()
        .has_tag_name(("http://www.w3.org/2000/svg", "svg"))
    {
        return Err("SVG fence requires an <svg> root element".into());
    }
    let mut ids = HashMap::new();
    let mut uses = Vec::new();
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        let tag = node.tag_name().name();
        if matches!(
            tag.to_ascii_lowercase().as_str(),
            "script" | "foreignobject" | "iframe" | "object" | "embed" | "handler" | "listener"
        ) {
            return Err(format!("SVG element <{tag}> is not allowed"));
        }
        if tag.eq_ignore_ascii_case("style") {
            let css: String = node
                .children()
                .filter(|child| child.is_text())
                .filter_map(|child| child.text())
                .collect();
            if css.to_ascii_lowercase().contains("@import") || has_external_css_url(&css) {
                return Err("SVG <style> cannot reference external resources".into());
            }
        }
        for attr in node.attributes() {
            let name = attr.name();
            if name.len() >= 2 && name[..2].eq_ignore_ascii_case("on") {
                return Err("SVG event handler attributes are not allowed".into());
            }
            let value = attr.value();
            if name.eq_ignore_ascii_case("href") && !value.trim().starts_with('#') {
                return Err("SVG href attributes must target local fragment IDs".into());
            }
            if has_external_css_url(value) {
                return Err("SVG url() references must target local fragment IDs".into());
            }
        }
        if let Some(id) = node
            .attribute("id")
            .or_else(|| node.attribute(("http://www.w3.org/XML/1998/namespace", "id")))
            .filter(|id| !id.is_empty())
        {
            ids.entry(id).or_insert(node);
        }
        if tag.eq_ignore_ascii_case("use") {
            uses.push(node);
            if uses.len() > 64 {
                return Err("SVG contains more than 64 <use> elements".into());
            }
        }
    }
    let mut budget = 256usize;
    let mut visiting = HashSet::new();
    for use_node in uses {
        check_svg_use(use_node, &ids, &mut visiting, &mut budget)?;
    }
    Ok(())
}

fn has_external_css_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("url(") {
        let after = rest[pos + 4..].trim_start();
        let target = after
            .strip_prefix(['\'', '"'])
            .unwrap_or(after)
            .trim_start();
        if !target.starts_with('#') {
            return true;
        }
        rest = &rest[pos + 4..];
    }
    false
}

fn check_svg_use<'a>(
    use_node: roxmltree::Node<'a, 'a>,
    ids: &HashMap<&'a str, roxmltree::Node<'a, 'a>>,
    visiting: &mut HashSet<roxmltree::NodeId>,
    budget: &mut usize,
) -> Result<(), String> {
    *budget = budget
        .checked_sub(1)
        .ok_or("SVG <use> expansion exceeds 256 elements")?;
    let Some(target_id) = use_node
        .attributes()
        .find(|attr| attr.name().eq_ignore_ascii_case("href"))
        .and_then(|attr| attr.value().trim().strip_prefix('#'))
    else {
        return Ok(());
    };
    let Some(&target) = ids.get(target_id) else {
        return Ok(());
    };
    if !visiting.insert(target.id()) {
        return Err("SVG contains cyclic <use> references".into());
    }
    for desc in target
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name().eq_ignore_ascii_case("use"))
    {
        check_svg_use(desc, ids, visiting, budget)?;
    }
    visiting.remove(&target.id());
    Ok(())
}

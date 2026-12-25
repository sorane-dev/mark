// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{HashMap, HashSet};

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XHTML_NS: &str = "http://www.w3.org/1999/xhtml";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const MAX_SVG_USE_EXPAND: usize = 256;
const MAX_SVG_EXPANDED_NODES: usize = 16_384;
const MAX_XML_DEPTH: usize = 256;

pub(crate) fn parse_xml(
    source: &str,
    nodes_limit: u32,
) -> Result<roxmltree::Document<'_>, roxmltree::Error> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(source, options)?;
    let mut stack = vec![(doc.root(), 0usize)];
    while let Some((node, depth)) = stack.pop() {
        if depth > MAX_XML_DEPTH {
            return Err(roxmltree::Error::NodesLimitReached);
        }
        for child in node.children() {
            if child.is_element() {
                stack.push((child, depth + 1));
            }
        }
    }
    Ok(doc)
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
    if !document.root_element().has_tag_name((SVG_NS, "svg")) {
        return Err("renderer did not return an SVG root");
    }
    validate_svg_document(&document, true).map_err(|_| "renderer SVG contains disallowed content")
}

pub(super) fn validate_user_svg(svg: &str) -> Result<(), String> {
    if svg.len() > super::MAX_IMAGE_BYTES {
        return Err("diagram image exceeds 1 MiB".into());
    }
    let document = parse_xml(svg, 8_192).map_err(|_| "invalid SVG")?;
    if !document.root_element().has_tag_name((SVG_NS, "svg")) {
        return Err("SVG fence requires an <svg> root element".into());
    }
    validate_svg_document(&document, false)
}

fn ascii_lower_stack<'a>(s: &str, buf: &'a mut [u8; 32]) -> Option<&'a str> {
    let bytes = s.as_bytes();
    if !s.is_ascii() || bytes.len() > buf.len() {
        return None;
    }
    for (dst, &src) in buf.iter_mut().zip(bytes) {
        *dst = src.to_ascii_lowercase();
    }
    std::str::from_utf8(&buf[..bytes.len()]).ok()
}

fn validate_svg_document(
    document: &roxmltree::Document<'_>,
    allow_renderer_features: bool,
) -> Result<(), String> {
    let mut ids = HashMap::new();
    let mut uses = Vec::new();
    let use_limit = if allow_renderer_features { 512 } else { 64 };
    let mut tag_buf = [0u8; 32];
    let mut attr_buf = [0u8; 32];

    let mut stack = vec![(document.root(), false)];
    while let Some((node, has_fo_ancestor)) = stack.pop() {
        if node.is_pi() {
            return Err("SVG processing instructions are not allowed".into());
        }
        let child_has_fo = if node.is_element() {
            let tag = node.tag_name().name();
            let is_fo_tag = tag.eq_ignore_ascii_case("foreignobject");
            let inside_foreign_object = allow_renderer_features && has_fo_ancestor && !is_fo_tag;
            let lower_tag = ascii_lower_stack(tag, &mut tag_buf);

            if inside_foreign_object {
                if !matches!(
                    node.tag_name().namespace(),
                    Some(XHTML_NS) | Some(SVG_NS) | None
                ) {
                    return Err("SVG foreignObject element uses an unsupported namespace".into());
                }
                if !lower_tag.is_some_and(is_safe_foreign_object_tag) {
                    return Err(format!("SVG foreignObject element <{tag}> is not allowed"));
                }
            } else {
                if node.tag_name().namespace() != Some(SVG_NS) {
                    return Err("SVG elements must use the SVG namespace".into());
                }
                if lower_tag.is_some_and(|l| is_disallowed_svg_tag(l, allow_renderer_features)) {
                    return Err(format!("SVG element <{tag}> is not allowed"));
                }
            }

            if !inside_foreign_object && lower_tag == Some("style") {
                if node.children().any(|child| child.is_element()) {
                    return Err("SVG <style> cannot contain child elements".into());
                }
                let mut text_iter = node
                    .children()
                    .filter(|child| child.is_text())
                    .filter_map(|child| child.text());
                if let Some(first) = text_iter.next() {
                    if let Some(second) = text_iter.next() {
                        let mut css = String::with_capacity(first.len() + second.len());
                        css.push_str(first);
                        css.push_str(second);
                        for part in text_iter {
                            css.push_str(part);
                        }
                        if has_external_css_url(&css) {
                            return Err("SVG <style> cannot reference external resources".into());
                        }
                    } else if has_external_css_url(first) {
                        return Err("SVG <style> cannot reference external resources".into());
                    }
                }
            }

            for attr in node.attributes() {
                let name = attr.name();
                if name
                    .as_bytes()
                    .get(..2)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"on"))
                {
                    return Err("SVG event handler attributes are not allowed".into());
                }
                let lower_name = ascii_lower_stack(name, &mut attr_buf);
                if matches!(
                    lower_name,
                    Some(
                        "src" | "srcset" | "action" | "formaction" | "poster" | "data" | "codebase"
                    )
                ) || (lower_name == Some("base") && attr.namespace() == Some(XML_NS))
                {
                    return Err(format!("SVG attribute {name} is not allowed"));
                }
                let value = attr.value();
                if lower_name == Some("href") {
                    let allow_http = allow_renderer_features && lower_tag == Some("a");
                    if !is_allowed_svg_url(value, allow_http) {
                        return Err("SVG href attribute uses an unsupported target".into());
                    }
                } else if has_external_css_url(value) {
                    return Err("SVG url() references must target local fragment IDs".into());
                }
            }

            if let Some(id) = node
                .attribute("id")
                .or_else(|| node.attribute((XML_NS, "id")))
                .filter(|id| !id.is_empty())
            {
                ids.entry(id).or_insert(node);
            }
            if !inside_foreign_object && lower_tag == Some("use") {
                uses.push(node);
                if uses.len() > use_limit {
                    return Err(format!("SVG contains more than {use_limit} <use> elements"));
                }
            }

            has_fo_ancestor || (allow_renderer_features && is_fo_tag)
        } else {
            has_fo_ancestor
        };

        let mut child = node.last_child();
        while let Some(c) = child {
            stack.push((c, child_has_fo));
            child = c.prev_sibling();
        }
    }

    let mut use_budget = MAX_SVG_USE_EXPAND;
    let mut node_budget = MAX_SVG_EXPANDED_NODES;
    let mut visiting = HashSet::new();
    for use_node in uses {
        check_svg_use(
            use_node,
            &ids,
            &mut visiting,
            &mut use_budget,
            &mut node_budget,
        )?;
    }
    Ok(())
}

fn is_disallowed_svg_tag(lower_tag: &str, allow_foreign_object: bool) -> bool {
    if lower_tag == "foreignobject" {
        return !allow_foreign_object;
    }
    matches!(
        lower_tag,
        "script"
            | "iframe"
            | "object"
            | "embed"
            | "handler"
            | "listener"
            | "set"
            | "animate"
            | "animatetransform"
            | "animatemotion"
            | "animatecolor"
            | "mpath"
            | "feimage"
            | "meta"
            | "base"
            | "link"
            | "audio"
            | "video"
            | "canvas"
    )
}

fn is_safe_foreign_object_tag(lower_tag: &str) -> bool {
    matches!(
        lower_tag,
        "body"
            | "div"
            | "span"
            | "p"
            | "br"
            | "b"
            | "i"
            | "em"
            | "strong"
            | "code"
            | "pre"
            | "small"
            | "sub"
            | "sup"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "kbd"
            | "mark"
            | "s"
            | "u"
            | "table"
            | "thead"
            | "tbody"
            | "tr"
            | "th"
            | "td"
            | "a"
    )
}

fn is_allowed_svg_url(value: &str, allow_http_urls: bool) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return false;
    }
    if trimmed.starts_with('#') {
        return true;
    }
    allow_http_urls
        && (trimmed
            .as_bytes()
            .get(..7)
            .is_some_and(|p| p.eq_ignore_ascii_case(b"http://"))
            || trimmed
                .as_bytes()
                .get(..8)
                .is_some_and(|p| p.eq_ignore_ascii_case(b"https://")))
}

pub(crate) fn has_external_css_url(text: &str) -> bool {
    if !text
        .as_bytes()
        .iter()
        .any(|&b| matches!(b, b'(' | b'@' | b'[' | b'{'))
    {
        return false;
    }
    let mut input = cssparser::ParserInput::new(text);
    let mut parser = cssparser::Parser::new(&mut input);
    scan_css_tokens(&mut parser, false, 0)
}

fn scan_css_tokens<'i, 't>(
    parser: &mut cssparser::Parser<'i, 't>,
    in_image_set: bool,
    depth: usize,
) -> bool {
    if depth > 32 {
        return true;
    }
    while let Ok(token) = parser.next() {
        match token {
            cssparser::Token::AtKeyword(kw) if kw.eq_ignore_ascii_case("import") => {
                return true;
            }
            cssparser::Token::BadUrl(_) => return true,
            cssparser::Token::UnquotedUrl(url) => {
                if !is_allowed_svg_url(url.as_ref(), false) {
                    return true;
                }
            }
            cssparser::Token::QuotedString(s) if in_image_set => {
                if !is_allowed_svg_url(s.as_ref(), false) {
                    return true;
                }
            }
            cssparser::Token::Function(name) => {
                if name.eq_ignore_ascii_case("expression") {
                    return true;
                }
                if name.eq_ignore_ascii_case("url") || name.eq_ignore_ascii_case("src") {
                    let bad = parser.parse_nested_block(|nested| {
                        let mut saw_url = false;
                        while let Ok(inner) = nested.next() {
                            match inner {
                                cssparser::Token::QuotedString(s) if !saw_url => {
                                    saw_url = true;
                                    if !is_allowed_svg_url(s.as_ref(), false) {
                                        return Ok::<bool, cssparser::ParseError<'i, ()>>(true);
                                    }
                                }
                                _ => return Ok(true),
                            }
                        }
                        Ok(!saw_url)
                    });
                    if !matches!(bad, Ok(false)) {
                        return true;
                    }
                } else {
                    let nested_image_set = in_image_set
                        || name.eq_ignore_ascii_case("image-set")
                        || name.eq_ignore_ascii_case("-webkit-image-set")
                        || name.eq_ignore_ascii_case("image");
                    let bad = parser.parse_nested_block(|nested| {
                        Ok::<bool, cssparser::ParseError<'i, ()>>(scan_css_tokens(
                            nested,
                            nested_image_set,
                            depth + 1,
                        ))
                    });
                    if !matches!(bad, Ok(false)) {
                        return true;
                    }
                }
            }
            cssparser::Token::ParenthesisBlock
            | cssparser::Token::SquareBracketBlock
            | cssparser::Token::CurlyBracketBlock => {
                let bad = parser.parse_nested_block(|nested| {
                    Ok::<bool, cssparser::ParseError<'i, ()>>(scan_css_tokens(
                        nested,
                        in_image_set,
                        depth + 1,
                    ))
                });
                if !matches!(bad, Ok(false)) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

fn check_svg_use<'a>(
    use_node: roxmltree::Node<'a, 'a>,
    ids: &HashMap<&'a str, roxmltree::Node<'a, 'a>>,
    visiting: &mut HashSet<roxmltree::NodeId>,
    use_budget: &mut usize,
    node_budget: &mut usize,
) -> Result<(), String> {
    *use_budget = use_budget
        .checked_sub(1)
        .ok_or_else(|| format!("SVG <use> expansion exceeds {MAX_SVG_USE_EXPAND} elements"))?;
    *node_budget = node_budget
        .checked_sub(1)
        .ok_or_else(|| format!("SVG <use> expansion exceeds {MAX_SVG_EXPANDED_NODES} nodes"))?;
    let mut targets = Vec::new();
    for attr in use_node
        .attributes()
        .filter(|attr| attr.name().eq_ignore_ascii_case("href"))
    {
        let Some(target_id) = attr.value().trim().strip_prefix('#') else {
            return Err("SVG href attribute uses an unsupported target".into());
        };
        if let Some(&target) = ids.get(target_id) {
            targets.push(target);
        }
    }
    for target in targets {
        if !visiting.insert(target.id()) {
            return Err("SVG contains cyclic <use> references".into());
        }
        for desc in target.descendants().skip(1).filter(|n| n.is_element()) {
            if desc.tag_name().name().eq_ignore_ascii_case("use") {
                check_svg_use(desc, ids, visiting, use_budget, node_budget)?;
            } else {
                *node_budget = node_budget.checked_sub(1).ok_or_else(|| {
                    format!("SVG <use> expansion exceeds {MAX_SVG_EXPANDED_NODES} nodes")
                })?;
            }
        }
        visiting.remove(&target.id());
    }
    Ok(())
}

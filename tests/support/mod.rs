// SPDX-License-Identifier: MIT OR Apache-2.0

// FNV-1a locks output across runtimes without redistributing the corpus.
#[allow(dead_code)]
pub fn fingerprint(html: &str) -> String {
    let hash = html.bytes().fold(0xcbf29ce484222325_u64, |state, byte| {
        (state ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    format!("{hash:016x}")
}

#[allow(dead_code)]
pub fn decode_svgs(html: &str) -> Vec<String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    html.split("data:image/svg+xml;base64,")
        .skip(1)
        .map(|data| {
            let encoded = data.split('"').next().unwrap();
            String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap()
        })
        .collect()
}

#[allow(dead_code)]
pub fn decode_svg(html: &str) -> String {
    decode_svgs(html).into_iter().next().unwrap()
}

#[allow(dead_code)]
pub fn assert_transparent_svg(html: &str, label: &str) {
    let svg = decode_svg(html);
    assert_transparent_svg_raw(&svg, label);
}

#[allow(dead_code)]
pub fn assert_transparent_svg_raw(svg: &str, label: &str) {
    let doc =
        roxmltree::Document::parse(svg).unwrap_or_else(|e| panic!("{label}: invalid SVG: {e}"));
    let root = doc.root_element();
    if let Some(style) = root.attribute("style") {
        for decl in style.split(';') {
            let Some((name, val)) = decl.split_once(':') else {
                continue;
            };
            let name = name.trim().to_ascii_lowercase();
            let val = val.trim().to_ascii_lowercase();
            if matches!(
                name.as_str(),
                "background" | "background-color" | "background-image"
            ) {
                let ok =
                    name != "background-image" && matches!(val.as_str(), "transparent" | "none");
                assert!(ok, "{label}: root style has opaque {name}: {val}");
            }
        }
    }

    let root_w = root.attribute("width");
    let root_h = root.attribute("height");
    let vb: Vec<&str> = root
        .attribute("viewBox")
        .map(|v| {
            v.split(|c: char| c.is_ascii_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let (vb_x, vb_y, vb_w, vb_h) = match vb.as_slice() {
        [x, y, w, h] => (Some(*x), Some(*y), Some(*w), Some(*h)),
        _ => (None, None, None, None),
    };

    let same_num = |a: &str, b: &str| {
        a == b
            || a.parse::<f64>()
                .ok()
                .zip(b.parse::<f64>().ok())
                .is_some_and(|(x, y)| (x - y).abs() < 1e-6)
    };
    let matches_extent = |attr: Option<&str>, root_edge: Option<&str>, vb_edge: Option<&str>| {
        let Some(size) = attr else {
            return false;
        };
        size == "100%"
            || root_edge.is_some_and(|edge| same_num(size, edge))
            || vb_edge.is_some_and(|edge| same_num(size, edge))
    };
    let matches_origin = |attr: Option<&str>, vb_origin: Option<&str>| match attr {
        None => true,
        Some(pos) => same_num(pos, "0") || vb_origin.is_some_and(|origin| same_num(pos, origin)),
    };
    let is_transparent_fill =
        |fill: Option<&str>| matches!(fill.map(str::trim), Some("none" | "transparent"));

    let mut frame_outer_fill: Option<String> = None;
    let mut frame_inner_fill: Option<String> = None;
    let mut svg_bg_opaque = false;

    for style_node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "style")
    {
        let stripped = strip_css_comments(style_node.text().unwrap_or_default());
        for block in stripped.split('}') {
            let Some((selector, decls)) = block.split_once('{') else {
                continue;
            };
            let sel = selector.trim();
            for prop in decls.split(';') {
                let Some((name, val)) = prop.split_once(':') else {
                    continue;
                };
                let name = name.trim().to_ascii_lowercase();
                let val = val.trim().to_ascii_lowercase();
                if matches!(sel, "svg" | "svg.railroad")
                    && matches!(
                        name.as_str(),
                        "background" | "background-color" | "background-image"
                    )
                {
                    svg_bg_opaque = !(name != "background-image"
                        && matches!(val.as_str(), "transparent" | "none"));
                }
                for sub_sel in sel.split(',').map(str::trim) {
                    if sub_sel.ends_with(".frame-border-outer") && name == "fill" {
                        frame_outer_fill = Some(val.clone());
                    }
                    if sub_sel.ends_with(".frame-border-inner") && name == "fill" {
                        frame_inner_fill = Some(val.clone());
                    }
                }
            }
        }
    }
    assert!(
        !svg_bg_opaque,
        "{label}: <style> assigns opaque background to root SVG"
    );
    if let Some(fill) = frame_outer_fill {
        assert!(
            matches!(fill.as_str(), "none" | "transparent"),
            "{label}: .frame-border-outer has opaque fill={fill}"
        );
    }
    if let Some(fill) = frame_inner_fill {
        assert!(
            matches!(fill.as_str(), "none" | "transparent"),
            "{label}: .frame-border-inner has opaque fill={fill}"
        );
    }

    let is_chronology = root.attribute("data-chronology-renderer").is_some();
    let is_timing = root
        .children()
        .any(|n| n.has_tag_name("metadata") && n.attribute("data-timing-style").is_some());

    for node in doc.descendants().filter(|n| n.has_tag_name("rect")) {
        if node.ancestors().any(|a| {
            matches!(
                a.tag_name().name(),
                "defs" | "clipPath" | "mask" | "pattern"
            )
        }) {
            continue;
        }
        let class = node.attribute("class").unwrap_or_default();
        if class == "railroad_canvas" {
            continue;
        }
        let fill = node.attribute("fill");
        let stroke = node.attribute("stroke");
        let full_bleed = matches_extent(node.attribute("width"), root_w, vb_w)
            && matches_extent(node.attribute("height"), root_h, vb_h)
            && matches_origin(node.attribute("x"), vb_x)
            && matches_origin(node.attribute("y"), vb_y);
        if full_bleed
            && !is_transparent_fill(fill)
            && !class.split_whitespace().any(|c| c == "frame-border-outer")
        {
            panic!(
                "{label}: expected transparent canvas without full-bleed <rect> (class={class:?}, fill={fill:?})"
            );
        }
        if is_chronology
            && class.is_empty()
            && matches!(stroke, None | Some("none"))
            && matches_origin(node.attribute("y"), vb_y)
            && matches_extent(node.attribute("height"), root_h, vb_h)
            && !is_transparent_fill(fill)
        {
            panic!(
                "{label}: expected transparent chronology pane without full-height backdrop <rect>"
            );
        }
        if is_timing
            && class.is_empty()
            && matches!(stroke, None | Some("none"))
            && matches_origin(node.attribute("x"), vb_x)
            && matches_extent(node.attribute("width"), root_w, vb_w)
            && matches!(fill, Some("#ffffff" | "#f8fafc" | "white"))
        {
            panic!(
                "{label}: expected transparent timing diagram without white/#f8fafc row backdrop <rect>"
            );
        }
    }
}

#[allow(dead_code)]
fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 2..].find("*/") {
            rest = &rest[start + 2 + end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

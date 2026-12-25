// SPDX-License-Identifier: MIT OR Apache-2.0

//! Presentation MathML DOM and XML fragment parser.

use crate::dom::{Dom, NodeId, NodeKind, parse_html};

use super::{MathAttrs, MathNode};

/// Return whether the DOM `<math>` element declares `display="block"`.
pub fn is_block_math_dom(dom: &Dom, node_id: NodeId) -> bool {
    dom.element(node_id)
        .and_then(|el| el.attr("display"))
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("block"))
}

/// Return whether the serialized `<math ...>` XML declares `display="block"`.
pub fn is_block_math_xml(xml: &str) -> bool {
    let dom = parse_html(xml);
    find_math_node(&dom, dom.root).is_some_and(|nid| is_block_math_dom(&dom, nid))
}

/// Maximum MathML nesting depth permitted to prevent stack overflow on hostile input.
const MAX_MATHML_DEPTH: usize = 128;

/// Parse a MathML subtree from an existing [`Dom`] starting at `node_id`.
pub fn parse_mathml_dom(dom: &Dom, node_id: NodeId) -> Option<MathNode> {
    parse_mathml_dom_depth(dom, node_id, 0)
}

fn parse_mathml_dom_depth(dom: &Dom, node_id: NodeId, depth: usize) -> Option<MathNode> {
    if depth > MAX_MATHML_DEPTH {
        return None;
    }
    let el = dom.element(node_id)?;
    let attrs = MathAttrs {
        pairs: el.attrs.clone(),
    };
    let tag = el.tag.as_str();

    match tag {
        "math" => Some(MathNode::Math {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "semantics" => {
            for &cid in &dom.node(node_id).children {
                if let Some(cel) = dom.element(cid)
                    && !matches!(cel.tag.as_str(), "annotation" | "annotation-xml")
                    && let Some(node) = parse_mathml_dom_depth(dom, cid, depth + 1)
                {
                    return Some(node);
                }
            }
            None
        }
        "mrow" => Some(MathNode::Row {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "mstyle" => Some(MathNode::Style {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "mpadded" => Some(MathNode::Padded {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "mphantom" => Some(MathNode::Phantom {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "merror" => Some(MathNode::Error {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "menclose" => Some(MathNode::Enclose {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "mfenced" => Some(MathNode::Mfenced {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "mi" => Some(MathNode::Mi {
            attrs,
            text: dom.text_content(node_id),
        }),
        "mn" => Some(MathNode::Mn {
            attrs,
            text: dom.text_content(node_id),
        }),
        "mo" => Some(MathNode::Mo {
            attrs,
            text: dom.text_content(node_id),
        }),
        "mtext" => Some(MathNode::Mtext {
            attrs,
            text: dom.text_content(node_id),
        }),
        "ms" => Some(MathNode::Ms {
            attrs,
            text: dom.text_content(node_id),
        }),
        "mspace" => Some(MathNode::Mspace { attrs }),
        "none" => Some(MathNode::NoneSlot),
        "mfrac" => {
            let mut ch = parse_child_nodes(dom, node_id, depth + 1).into_iter();
            let num = ch.next().unwrap_or(MathNode::NoneSlot);
            let den = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Mfrac {
                attrs,
                num: Box::new(num),
                den: Box::new(den),
            })
        }
        "msup" => {
            let mut ch = parse_child_nodes(dom, node_id, depth + 1).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let sup = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Msup {
                attrs,
                base: Box::new(base),
                sup: Box::new(sup),
            })
        }
        "msub" => {
            let mut ch = parse_child_nodes(dom, node_id, depth + 1).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let sub = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Msub {
                attrs,
                base: Box::new(base),
                sub: Box::new(sub),
            })
        }
        "msubsup" => {
            let mut ch = parse_child_nodes(dom, node_id, depth + 1).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let sub = ch.next().unwrap_or(MathNode::NoneSlot);
            let sup = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Msubsup {
                attrs,
                base: Box::new(base),
                sub: Box::new(sub),
                sup: Box::new(sup),
            })
        }
        "mmultiscripts" => {
            let mut base = MathNode::NoneSlot;
            let mut post = Vec::new();
            let mut pre = Vec::new();
            let mut seen_base = false;
            let mut in_pre = false;
            let mut pending: Option<MathNode> = None;
            for &cid in &dom.node(node_id).children {
                let Some(cel) = dom.element(cid) else {
                    continue;
                };
                if cel.tag == "mprescripts" {
                    if let Some(sub) = pending.take() {
                        if in_pre {
                            pre.push((sub, MathNode::NoneSlot));
                        } else {
                            post.push((sub, MathNode::NoneSlot));
                        }
                    }
                    in_pre = true;
                    continue;
                }
                let Some(child_node) = parse_mathml_dom_depth(dom, cid, depth + 1) else {
                    continue;
                };
                if !seen_base {
                    base = child_node;
                    seen_base = true;
                } else if let Some(sub) = pending.take() {
                    if in_pre {
                        pre.push((sub, child_node));
                    } else {
                        post.push((sub, child_node));
                    }
                } else {
                    pending = Some(child_node);
                }
            }
            if let Some(sub) = pending.take() {
                if in_pre {
                    pre.push((sub, MathNode::NoneSlot));
                } else {
                    post.push((sub, MathNode::NoneSlot));
                }
            }
            Some(MathNode::Mmultiscripts {
                attrs,
                base: Box::new(base),
                post,
                pre,
            })
        }
        "msqrt" => Some(MathNode::Msqrt {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "mroot" => {
            let mut ch = parse_child_nodes(dom, node_id, depth + 1).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let index = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Mroot {
                attrs,
                base: Box::new(base),
                index: Box::new(index),
            })
        }
        "munder" => {
            let mut ch = parse_child_nodes(dom, node_id, depth + 1).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let under = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Munder {
                attrs,
                base: Box::new(base),
                under: Box::new(under),
            })
        }
        "mover" => {
            let mut ch = parse_child_nodes(dom, node_id, depth + 1).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let over = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Mover {
                attrs,
                base: Box::new(base),
                over: Box::new(over),
            })
        }
        "munderover" => {
            let mut ch = parse_child_nodes(dom, node_id, depth + 1).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let under = ch.next().unwrap_or(MathNode::NoneSlot);
            let over = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Munderover {
                attrs,
                base: Box::new(base),
                under: Box::new(under),
                over: Box::new(over),
            })
        }
        "mtable" => Some(MathNode::Mtable {
            attrs,
            rows: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "mtr" | "mlabeledtr" => {
            let mut cells = parse_child_nodes(dom, node_id, depth + 1);
            if tag == "mlabeledtr" && !cells.is_empty() {
                // Keep label as first cell only if there are no other cells; otherwise place at end.
                if cells.len() > 1 {
                    let label = cells.remove(0);
                    cells.push(label);
                }
            }
            Some(MathNode::Mtr { attrs, cells })
        }
        "mtd" => Some(MathNode::Mtd {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
        "annotation" | "annotation-xml" | "mprescripts" => None,
        _ => Some(MathNode::Row {
            attrs,
            children: parse_child_nodes(dom, node_id, depth + 1),
        }),
    }
}

/// Parse a serialized MathML XML fragment (`<math>...</math>`) into a [`MathNode`].
pub fn parse_mathml_xml(xml: &str) -> Option<MathNode> {
    let dom = parse_html(xml);
    let math_id = find_math_node(&dom, dom.root)?;
    parse_mathml_dom(&dom, math_id)
}

fn find_math_node(dom: &Dom, root: NodeId) -> Option<NodeId> {
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        if dom.element(id).is_some_and(|el| el.tag == "math") {
            return Some(id);
        }
        for &cid in dom.node(id).children.iter().rev() {
            stack.push(cid);
        }
    }
    None
}

fn parse_child_nodes(dom: &Dom, parent: NodeId, depth: usize) -> Vec<MathNode> {
    if depth > MAX_MATHML_DEPTH {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &cid in &dom.node(parent).children {
        match &dom.node(cid).kind {
            NodeKind::Element(_) => {
                if let Some(node) = parse_mathml_dom_depth(dom, cid, depth) {
                    out.push(node);
                }
            }
            NodeKind::Text(t) => {
                let trimmed = t.trim();
                if !trimmed.is_empty() {
                    out.push(MathNode::Mtext {
                        attrs: MathAttrs::default(),
                        text: trimmed.to_owned(),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deeply_nested_mathml_is_bounded_without_stack_overflow() {
        let depth = MAX_MATHML_DEPTH + 100;
        let mut xml = String::from("<math>");
        for _ in 0..depth {
            xml.push_str("<mrow>");
        }
        xml.push_str("<mi>x</mi>");
        for _ in 0..depth {
            xml.push_str("</mrow>");
        }
        xml.push_str("</math>");
        let parsed = parse_mathml_xml(&xml);
        assert!(parsed.is_some());
    }
}

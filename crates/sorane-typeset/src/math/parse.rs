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

/// Parse a MathML subtree from an existing [`Dom`] starting at `node_id`.
pub fn parse_mathml_dom(dom: &Dom, node_id: NodeId) -> Option<MathNode> {
    let el = dom.element(node_id)?;
    let attrs = MathAttrs {
        pairs: el.attrs.clone(),
    };
    let tag = el.tag.as_str();

    match tag {
        "math" => Some(MathNode::Math {
            attrs,
            children: parse_child_nodes(dom, node_id),
        }),
        "semantics" => {
            for &cid in &dom.node(node_id).children {
                if let Some(cel) = dom.element(cid)
                    && !matches!(cel.tag.as_str(), "annotation" | "annotation-xml")
                    && let Some(node) = parse_mathml_dom(dom, cid)
                {
                    return Some(node);
                }
            }
            None
        }
        "mrow" => Some(MathNode::Row {
            attrs,
            children: parse_child_nodes(dom, node_id),
        }),
        "mstyle" => Some(MathNode::Style {
            attrs,
            children: parse_child_nodes(dom, node_id),
        }),
        "mpadded" => Some(MathNode::Padded {
            attrs,
            children: parse_child_nodes(dom, node_id),
        }),
        "mphantom" => Some(MathNode::Phantom {
            attrs,
            children: parse_child_nodes(dom, node_id),
        }),
        "merror" => Some(MathNode::Error {
            attrs,
            children: parse_child_nodes(dom, node_id),
        }),
        "menclose" => Some(MathNode::Enclose {
            attrs,
            children: parse_child_nodes(dom, node_id),
        }),
        "mfenced" => Some(MathNode::Mfenced {
            attrs,
            children: parse_child_nodes(dom, node_id),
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
            let mut ch = parse_child_nodes(dom, node_id).into_iter();
            let num = ch.next().unwrap_or(MathNode::NoneSlot);
            let den = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Mfrac {
                attrs,
                num: Box::new(num),
                den: Box::new(den),
            })
        }
        "msup" => {
            let mut ch = parse_child_nodes(dom, node_id).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let sup = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Msup {
                attrs,
                base: Box::new(base),
                sup: Box::new(sup),
            })
        }
        "msub" => {
            let mut ch = parse_child_nodes(dom, node_id).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let sub = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Msub {
                attrs,
                base: Box::new(base),
                sub: Box::new(sub),
            })
        }
        "msubsup" => {
            let mut ch = parse_child_nodes(dom, node_id).into_iter();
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
                let Some(child_node) = parse_mathml_dom(dom, cid) else {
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
            children: parse_child_nodes(dom, node_id),
        }),
        "mroot" => {
            let mut ch = parse_child_nodes(dom, node_id).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let index = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Mroot {
                attrs,
                base: Box::new(base),
                index: Box::new(index),
            })
        }
        "munder" => {
            let mut ch = parse_child_nodes(dom, node_id).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let under = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Munder {
                attrs,
                base: Box::new(base),
                under: Box::new(under),
            })
        }
        "mover" => {
            let mut ch = parse_child_nodes(dom, node_id).into_iter();
            let base = ch.next().unwrap_or(MathNode::NoneSlot);
            let over = ch.next().unwrap_or(MathNode::NoneSlot);
            Some(MathNode::Mover {
                attrs,
                base: Box::new(base),
                over: Box::new(over),
            })
        }
        "munderover" => {
            let mut ch = parse_child_nodes(dom, node_id).into_iter();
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
            rows: parse_child_nodes(dom, node_id),
        }),
        "mtr" | "mlabeledtr" => {
            let mut cells = parse_child_nodes(dom, node_id);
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
            children: parse_child_nodes(dom, node_id),
        }),
        "annotation" | "annotation-xml" | "mprescripts" => None,
        _ => Some(MathNode::Row {
            attrs,
            children: parse_child_nodes(dom, node_id),
        }),
    }
}

/// Parse a serialized MathML XML fragment (`<math>...</math>`) into a [`MathNode`].
pub fn parse_mathml_xml(xml: &str) -> Option<MathNode> {
    let dom = parse_html(xml);
    let math_id = find_math_node(&dom, dom.root)?;
    parse_mathml_dom(&dom, math_id)
}

fn find_math_node(dom: &Dom, id: NodeId) -> Option<NodeId> {
    if dom.element(id).is_some_and(|el| el.tag == "math") {
        return Some(id);
    }
    for &cid in &dom.node(id).children {
        if let Some(found) = find_math_node(dom, cid) {
            return Some(found);
        }
    }
    None
}

fn parse_child_nodes(dom: &Dom, parent: NodeId) -> Vec<MathNode> {
    let mut out = Vec::new();
    for &cid in &dom.node(parent).children {
        match &dom.node(cid).kind {
            NodeKind::Element(_) => {
                if let Some(node) = parse_mathml_dom(dom, cid) {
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

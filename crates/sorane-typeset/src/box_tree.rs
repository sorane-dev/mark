// SPDX-License-Identifier: MIT OR Apache-2.0

//! Logical box tree lowering from an arena [`Dom`] and [`StyledTree`].

use serde::Serialize;

use crate::{
    css::{selector::PseudoElement, values::ContentValue},
    dom::{Dom, NamespaceKind, NodeId, NodeKind},
    style::{ComputedStyle, Display, FloatValue, StyledTree},
};

/// Opaque index into [`LogicalBoxTree::boxes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct BoxId(pub usize);

/// Row-group classification for table sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum TableSectionKind {
    /// `thead` (`table-header-group`).
    Header,
    /// `tbody` (`table-row-group`).
    Body,
    /// `tfoot` (`table-footer-group`).
    Footer,
}

/// Payload for replaced elements (images, inline SVG, inline MathML).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ReplacedKind {
    /// Raster or data-URI image (`img`).
    Image {
        /// `src` attribute value.
        src: String,
        /// `alt` attribute value.
        alt: String,
    },
    /// Embedded inline SVG subtree serialized as XML.
    Svg {
        /// Serialized `<svg>...</svg>` XML markup.
        xml: String,
    },
    /// Embedded inline MathML subtree serialized as XML.
    MathMl {
        /// Serialized `<math>...</math>` XML markup.
        xml: String,
    },
}

/// Layout box kind in the fragmentation-ready [`LogicalBoxTree`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum BoxKind {
    /// Normal block-level container.
    Block,
    /// Synthetic wrapper generated around contiguous inline siblings inside a mixed block.
    AnonymousBlock,
    /// Inline-level container.
    Inline,
    /// Atomic inline-block container.
    InlineBlock,
    /// Character data run (UTF-8 / IVS preserved verbatim).
    Text(String),
    /// Forced line break (`br`).
    LineBreak,
    /// Ruby container (`ruby`).
    Ruby,
    /// Ruby base run (`rb` or implicit inline base).
    RubyBase,
    /// Ruby annotation text (`rt`).
    RubyText,
    /// Table container (`table`).
    Table,
    /// Table row group (`thead`, `tbody`, `tfoot`).
    TableSection(TableSectionKind),
    /// Table row (`tr`).
    TableRow,
    /// Table cell (`td`, `th`) with resolved span counts.
    TableCell {
        /// Horizontal column span (`>= 1`).
        colspan: u16,
        /// Vertical row span (`>= 1`).
        rowspan: u16,
    },
    /// GCPM floating footnote box (`float: footnote`).
    Footnote,
    /// Non-fragmented Flexbox container (eligible for `taffy` sub-layout).
    FlexContainer,
    /// Non-fragmented Grid container (eligible for `taffy` sub-layout).
    GridContainer,
    /// Replaced visual element (`img`, `svg`, `math`).
    Replaced(ReplacedKind),
    /// Pseudo-element generated content (`::before`, `::after`, etc.).
    Generated {
        /// Origin pseudo-element kind.
        pseudo: PseudoElement,
        /// Parsed CSS `content` value.
        content: ContentValue,
    },
}

impl BoxKind {
    /// Return whether this box participates as a block-level child during anonymous block fixup.
    pub fn is_block_level(&self) -> bool {
        matches!(
            self,
            Self::Block
                | Self::AnonymousBlock
                | Self::Table
                | Self::TableSection(_)
                | Self::TableRow
                | Self::FlexContainer
                | Self::GridContainer
        )
    }
}

/// One node in the [`LogicalBoxTree`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LayoutBox {
    /// Unique box identifier.
    pub id: BoxId,
    /// Originating DOM node, if not synthetic.
    pub dom_node: Option<NodeId>,
    /// Lowercased HTML tag name, if backed by an element.
    pub tag: Option<String>,
    /// HTML `id` attribute, if present.
    pub html_id: Option<String>,
    /// ARIA `role` attribute, if present.
    pub role: Option<String>,
    /// Semantic layout box kind.
    pub kind: BoxKind,
    /// Logical-normalized computed style.
    pub style: ComputedStyle,
    /// Ordered child box identifiers.
    pub children: Vec<BoxId>,
}

/// Arena-allocated logical box tree ready for Phase 2+ fragmentation and shaping.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LogicalBoxTree {
    /// All allocated boxes indexed by [`BoxId`].
    pub boxes: Vec<LayoutBox>,
    /// Root layout box identifier.
    pub root: BoxId,
}

/// Aggregate box counts for diagnostics and conformance assertions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct BoxTreeStats {
    /// Total boxes in the tree.
    pub total: usize,
    /// Number of [`BoxKind::Footnote`] boxes.
    pub footnotes: usize,
    /// Number of [`BoxKind::Ruby`] boxes.
    pub ruby: usize,
    /// Number of [`BoxKind::Table`] boxes.
    pub tables: usize,
    /// Number of [`BoxKind::Generated`] boxes.
    pub generated: usize,
    /// Number of [`BoxKind::Replaced`] boxes.
    pub replaced: usize,
    /// Number of [`BoxKind::AnonymousBlock`] boxes.
    pub anonymous_blocks: usize,
}

impl LogicalBoxTree {
    /// Look up a layout box by [`BoxId`].
    pub fn get(&self, id: BoxId) -> &LayoutBox {
        &self.boxes[id.0]
    }

    /// Iterate over all boxes in allocation order.
    pub fn iter(&self) -> impl Iterator<Item = &LayoutBox> {
        self.boxes.iter()
    }

    /// Compute aggregate counts across the box tree.
    pub fn stats(&self) -> BoxTreeStats {
        let mut s = BoxTreeStats {
            total: self.boxes.len(),
            ..BoxTreeStats::default()
        };
        for b in &self.boxes {
            match b.kind {
                BoxKind::Footnote => s.footnotes += 1,
                BoxKind::Ruby => s.ruby += 1,
                BoxKind::Table => s.tables += 1,
                BoxKind::Generated { .. } => s.generated += 1,
                BoxKind::Replaced(_) => s.replaced += 1,
                BoxKind::AnonymousBlock => s.anonymous_blocks += 1,
                _ => {}
            }
        }
        s
    }

    /// Collect all [`BoxKind::Text`] payloads in pre-order traversal (preserving IVS verbatim).
    pub fn collect_text(&self) -> String {
        let mut out = String::new();
        self.append_text(self.root, &mut out);
        out
    }

    fn append_text(&self, id: BoxId, out: &mut String) {
        let b = &self.boxes[id.0];
        if let BoxKind::Text(ref t) = b.kind {
            out.push_str(t);
            return;
        }
        for &child in &b.children {
            self.append_text(child, out);
        }
    }
}

/// Lower a [`Dom`] and [`StyledTree`] into a [`LogicalBoxTree`].
pub fn build_box_tree(dom: &Dom, styled: &StyledTree) -> LogicalBoxTree {
    let mut builder = BoxBuilder {
        dom,
        styled,
        boxes: Vec::new(),
    };
    let root_dom = dom
        .body_element()
        .or_else(|| dom.document_element())
        .unwrap_or(dom.root);
    let root = builder
        .lower_node(root_dom, &ComputedStyle::default())
        .unwrap_or_else(|| {
            builder.alloc(LayoutBox {
                id: BoxId(0),
                dom_node: None,
                tag: None,
                html_id: None,
                role: None,
                kind: BoxKind::Block,
                style: ComputedStyle::default(),
                children: Vec::new(),
            })
        });
    LogicalBoxTree {
        boxes: builder.boxes,
        root,
    }
}

struct BoxBuilder<'a> {
    dom: &'a Dom,
    styled: &'a StyledTree,
    boxes: Vec<LayoutBox>,
}

impl BoxBuilder<'_> {
    fn alloc(&mut self, mut b: LayoutBox) -> BoxId {
        let id = BoxId(self.boxes.len());
        b.id = id;
        self.boxes.push(b);
        id
    }

    fn lower_node(&mut self, node_id: NodeId, parent_style: &ComputedStyle) -> Option<BoxId> {
        let node = self.dom.node(node_id);
        match &node.kind {
            NodeKind::Text(text) => {
                if text.is_empty() {
                    return None;
                }
                Some(self.alloc(LayoutBox {
                    id: BoxId(0),
                    dom_node: Some(node_id),
                    tag: None,
                    html_id: None,
                    role: None,
                    kind: BoxKind::Text(text.clone()),
                    style: parent_style.clone(),
                    children: Vec::new(),
                }))
            }
            NodeKind::Element(el) => {
                let style = self.styled.style(node_id).clone();
                if style.display == Display::None || el.tag == "rp" {
                    return None;
                }

                let html_id = el.id.clone();
                let role = el.attr("role").map(str::to_owned);
                let tag = Some(el.tag.clone());

                // Replaced subtrees (do not lower inner HTML/XML children).
                if el.tag == "br" {
                    return Some(self.alloc(LayoutBox {
                        id: BoxId(0),
                        dom_node: Some(node_id),
                        tag,
                        html_id,
                        role,
                        kind: BoxKind::LineBreak,
                        style,
                        children: Vec::new(),
                    }));
                }
                if el.tag == "img" {
                    let src = el.attr("src").unwrap_or_default().to_owned();
                    let alt = el.attr("alt").unwrap_or_default().to_owned();
                    return Some(self.alloc(LayoutBox {
                        id: BoxId(0),
                        dom_node: Some(node_id),
                        tag,
                        html_id,
                        role,
                        kind: BoxKind::Replaced(ReplacedKind::Image { src, alt }),
                        style,
                        children: Vec::new(),
                    }));
                }
                if el.tag == "svg" || el.namespace == NamespaceKind::Svg {
                    let xml = self.dom.serialize_element_xml(node_id);
                    return Some(self.alloc(LayoutBox {
                        id: BoxId(0),
                        dom_node: Some(node_id),
                        tag,
                        html_id,
                        role,
                        kind: BoxKind::Replaced(ReplacedKind::Svg { xml }),
                        style,
                        children: Vec::new(),
                    }));
                }
                if el.tag == "math" || el.namespace == NamespaceKind::MathMl {
                    let xml = self.dom.serialize_element_xml(node_id);
                    return Some(self.alloc(LayoutBox {
                        id: BoxId(0),
                        dom_node: Some(node_id),
                        tag,
                        html_id,
                        role,
                        kind: BoxKind::Replaced(ReplacedKind::MathMl { xml }),
                        style,
                        children: Vec::new(),
                    }));
                }

                let kind = if style.float == FloatValue::Footnote {
                    BoxKind::Footnote
                } else {
                    match el.tag.as_str() {
                        "table" => BoxKind::Table,
                        "thead" => BoxKind::TableSection(TableSectionKind::Header),
                        "tbody" => BoxKind::TableSection(TableSectionKind::Body),
                        "tfoot" => BoxKind::TableSection(TableSectionKind::Footer),
                        "tr" => BoxKind::TableRow,
                        "td" | "th" => BoxKind::TableCell {
                            colspan: parse_span_attr(el.attr("colspan")),
                            rowspan: parse_span_attr(el.attr("rowspan")),
                        },
                        "ruby" => BoxKind::Ruby,
                        "rb" => BoxKind::RubyBase,
                        "rt" => BoxKind::RubyText,
                        _ => match style.display {
                            Display::Flex => BoxKind::FlexContainer,
                            Display::Grid => BoxKind::GridContainer,
                            Display::Table => BoxKind::Table,
                            Display::TableHeaderGroup => {
                                BoxKind::TableSection(TableSectionKind::Header)
                            }
                            Display::TableRowGroup => BoxKind::TableSection(TableSectionKind::Body),
                            Display::TableFooterGroup => {
                                BoxKind::TableSection(TableSectionKind::Footer)
                            }
                            Display::TableRow => BoxKind::TableRow,
                            Display::TableCell => BoxKind::TableCell {
                                colspan: 1,
                                rowspan: 1,
                            },
                            Display::Ruby => BoxKind::Ruby,
                            Display::RubyBase => BoxKind::RubyBase,
                            Display::RubyText => BoxKind::RubyText,
                            Display::InlineBlock => BoxKind::InlineBlock,
                            Display::Inline => BoxKind::Inline,
                            Display::Block | Display::ListItem | Display::TableCaption => {
                                BoxKind::Block
                            }
                            Display::None => return None,
                        },
                    }
                };

                let mut raw_children = Vec::new();
                let pseudo_set = self.styled.pseudo(node_id);

                if let Some(ref before_style) = pseudo_set.before
                    && let ContentValue::Items(ref items) = before_style.content
                    && !items.is_empty()
                {
                    raw_children.push(self.alloc(LayoutBox {
                        id: BoxId(0),
                        dom_node: Some(node_id),
                        tag: None,
                        html_id: None,
                        role: None,
                        kind: BoxKind::Generated {
                            pseudo: PseudoElement::Before,
                            content: before_style.content.clone(),
                        },
                        style: before_style.clone(),
                        children: Vec::new(),
                    }));
                }

                if matches!(kind, BoxKind::Footnote) {
                    if let Some(ref call_style) = pseudo_set.footnote_call
                        && matches!(call_style.content, ContentValue::Items(ref items) if !items.is_empty())
                    {
                        raw_children.push(self.alloc(LayoutBox {
                            id: BoxId(0),
                            dom_node: Some(node_id),
                            tag: None,
                            html_id: None,
                            role: None,
                            kind: BoxKind::Generated {
                                pseudo: PseudoElement::FootnoteCall,
                                content: call_style.content.clone(),
                            },
                            style: call_style.clone(),
                            children: Vec::new(),
                        }));
                    }
                    if let Some(ref marker_style) = pseudo_set.footnote_marker
                        && matches!(marker_style.content, ContentValue::Items(ref items) if !items.is_empty())
                    {
                        raw_children.push(self.alloc(LayoutBox {
                            id: BoxId(0),
                            dom_node: Some(node_id),
                            tag: None,
                            html_id: None,
                            role: None,
                            kind: BoxKind::Generated {
                                pseudo: PseudoElement::FootnoteMarker,
                                content: marker_style.content.clone(),
                            },
                            style: marker_style.clone(),
                            children: Vec::new(),
                        }));
                    }
                }

                for &child_id in &node.children {
                    if let Some(b_id) = self.lower_node(child_id, &style) {
                        raw_children.push(b_id);
                    }
                }

                if let Some(ref after_style) = pseudo_set.after
                    && let ContentValue::Items(ref items) = after_style.content
                    && !items.is_empty()
                {
                    raw_children.push(self.alloc(LayoutBox {
                        id: BoxId(0),
                        dom_node: Some(node_id),
                        tag: None,
                        html_id: None,
                        role: None,
                        kind: BoxKind::Generated {
                            pseudo: PseudoElement::After,
                            content: after_style.content.clone(),
                        },
                        style: after_style.clone(),
                        children: Vec::new(),
                    }));
                }

                let children = match kind {
                    BoxKind::Block
                    | BoxKind::InlineBlock
                    | BoxKind::TableCell { .. }
                    | BoxKind::Footnote => self.wrap_anonymous_blocks(raw_children, &style),
                    BoxKind::Ruby => self.normalize_ruby_children(raw_children, &style),
                    _ => raw_children,
                };

                Some(self.alloc(LayoutBox {
                    id: BoxId(0),
                    dom_node: Some(node_id),
                    tag,
                    html_id,
                    role,
                    kind,
                    style,
                    children,
                }))
            }
            NodeKind::Document | NodeKind::Doctype { .. } | NodeKind::Comment(_) => None,
        }
    }

    fn normalize_ruby_children(
        &mut self,
        raw_children: Vec<BoxId>,
        ruby_style: &ComputedStyle,
    ) -> Vec<BoxId> {
        let has_explicit_rb = raw_children
            .iter()
            .any(|&id| matches!(self.boxes[id.0].kind, BoxKind::RubyBase));
        if has_explicit_rb {
            return raw_children;
        }
        let mut out = Vec::with_capacity(raw_children.len());
        let mut pending_base = Vec::new();
        for cid in raw_children {
            if matches!(self.boxes[cid.0].kind, BoxKind::RubyText) {
                if !pending_base.is_empty() {
                    let base_id = self.alloc(LayoutBox {
                        id: BoxId(0),
                        dom_node: None,
                        tag: None,
                        html_id: None,
                        role: None,
                        kind: BoxKind::RubyBase,
                        style: ruby_style.clone(),
                        children: std::mem::take(&mut pending_base),
                    });
                    out.push(base_id);
                }
                out.push(cid);
            } else {
                pending_base.push(cid);
            }
        }
        if !pending_base.is_empty() {
            let base_id = self.alloc(LayoutBox {
                id: BoxId(0),
                dom_node: None,
                tag: None,
                html_id: None,
                role: None,
                kind: BoxKind::RubyBase,
                style: ruby_style.clone(),
                children: pending_base,
            });
            out.push(base_id);
        }
        out
    }

    fn wrap_anonymous_blocks(
        &mut self,
        raw_children: Vec<BoxId>,
        parent_style: &ComputedStyle,
    ) -> Vec<BoxId> {
        let has_block = raw_children
            .iter()
            .any(|&id| self.boxes[id.0].kind.is_block_level());
        let has_inline = raw_children
            .iter()
            .any(|&id| !self.boxes[id.0].kind.is_block_level());
        if !(has_block && has_inline) {
            return raw_children;
        }

        let mut out = Vec::with_capacity(raw_children.len());
        let mut inline_run: Vec<BoxId> = Vec::new();

        for cid in raw_children {
            if self.boxes[cid.0].kind.is_block_level() {
                if !inline_run.is_empty() {
                    let all_ws = inline_run.iter().all(|&id| match &self.boxes[id.0].kind {
                        BoxKind::Text(t) => t.chars().all(char::is_whitespace),
                        _ => false,
                    });
                    if !all_ws {
                        let anon = self.alloc(LayoutBox {
                            id: BoxId(0),
                            dom_node: None,
                            tag: None,
                            html_id: None,
                            role: None,
                            kind: BoxKind::AnonymousBlock,
                            style: parent_style.clone(),
                            children: std::mem::take(&mut inline_run),
                        });
                        out.push(anon);
                    } else {
                        inline_run.clear();
                    }
                }
                out.push(cid);
            } else {
                inline_run.push(cid);
            }
        }

        if !inline_run.is_empty() {
            let all_ws = inline_run.iter().all(|&id| match &self.boxes[id.0].kind {
                BoxKind::Text(t) => t.chars().all(char::is_whitespace),
                _ => false,
            });
            if !all_ws {
                let anon = self.alloc(LayoutBox {
                    id: BoxId(0),
                    dom_node: None,
                    tag: None,
                    html_id: None,
                    role: None,
                    kind: BoxKind::AnonymousBlock,
                    style: parent_style.clone(),
                    children: inline_run,
                });
                out.push(anon);
            }
        }

        out
    }
}

fn parse_span_attr(raw: Option<&str>) -> u16 {
    raw.and_then(|s| s.trim().parse::<u16>().ok())
        .map_or(1, |n| n.max(1))
}

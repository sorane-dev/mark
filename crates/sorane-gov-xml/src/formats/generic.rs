// SPDX-License-Identifier: MIT OR Apache-2.0

//! Safe fallback inspector for arbitrary well-formed XML documents.

use roxmltree::Node;

use crate::{
    error::GovXmlError,
    ir::{DocKind, FieldEntry, GovDocument},
    xml_util::{
        DEFAULT_MAX_FIELDS, DEFAULT_MAX_XML_NODES, decode_xml_bytes, extract_stylesheet_href,
        inspect_signature_summaries, parse_xml_stripped, strip_external_doctype,
    },
};

/// Inspect an arbitrary well-formed XML document into a [`GovDocument`].
pub fn inspect(data: &[u8]) -> Result<GovDocument, GovXmlError> {
    let text = decode_xml_bytes(data);
    let stylesheet_href = extract_stylesheet_href(&text);
    let clean = strip_external_doctype(&text);
    let doc = parse_xml_stripped(&clean, DEFAULT_MAX_XML_NODES)?;
    let root = doc.root_element();
    let signatures = inspect_signature_summaries(&doc);

    let mut fields = Vec::new();
    for child in root.children().filter(Node::is_element) {
        collect_leaves(child, "", &mut fields);
    }

    Ok(GovDocument {
        kind: DocKind::GenericXml,
        title: format!("XML 文書 (<{}>)", root.tag_name().name()),
        root_element: root.tag_name().name().to_owned(),
        namespace: root.default_namespace().map(str::to_owned),
        stylesheet_href,
        metadata: Vec::new(),
        sections: Vec::new(),
        fields,
        signatures,
        package_entries: Vec::new(),
        diagnostics: Vec::new(),
    })
}

fn collect_leaves(node: Node<'_, '_>, prefix: &str, out: &mut Vec<FieldEntry>) {
    if out.len() >= DEFAULT_MAX_FIELDS {
        return;
    }
    let name = node.tag_name().name();
    if name == "Signature" {
        return;
    }
    let path = if prefix.is_empty() {
        name.to_owned()
    } else {
        format!("{prefix}/{name}")
    };
    let mut has_child = false;
    for child in node.children().filter(Node::is_element) {
        has_child = true;
        collect_leaves(child, &path, out);
    }
    if !has_child && let Some(val) = node.text().map(str::trim).filter(|s| !s.is_empty()) {
        out.push(FieldEntry {
            path,
            value: val.to_owned(),
        });
    }
}

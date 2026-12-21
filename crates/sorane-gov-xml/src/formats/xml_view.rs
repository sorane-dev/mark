// SPDX-License-Identifier: MIT OR Apache-2.0

//! Declarative namespace-aware JSON view definitions for custom XML previews.

use std::collections::BTreeMap;

use roxmltree::{ExpandedName, Node};
use serde::Deserialize;

use crate::{
    error::GovXmlError,
    ir::{DocKind, FieldEntry, GovDocument, KeyValue},
    xml_util::{
        DEFAULT_MAX_FIELDS, DEFAULT_MAX_XML_BYTES, DEFAULT_MAX_XML_NODES, decode_xml_bytes,
        inspect_signature_summaries, parse_xml_stripped, strip_external_doctype,
    },
};

const MAX_DEPTH: usize = 32;

/// Declarative XML view specification (schema version 1).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct XmlViewDefinition {
    /// Must be `1`.
    pub version: u32,
    /// Display title for the rendered document.
    pub title: String,
    /// Root element matcher.
    pub root: RootMatcher,
    /// Prefix-to-URI namespace map used by element selectors.
    #[serde(default)]
    pub namespaces: BTreeMap<String, String>,
    /// Ordered field and repeating group extractors.
    pub entries: Vec<ViewEntry>,
}

/// Root matching criteria for an [`XmlViewDefinition`].
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootMatcher {
    /// Expected root namespace URI (empty string matches no namespace).
    pub namespace: String,
    /// Expected root element local name.
    pub name: String,
    /// Required exact attribute values on the root element.
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    /// Required descendant leaf values matching given paths.
    #[serde(default)]
    pub elements: Vec<ElementSelector>,
}

/// Child element equality selector inside [`RootMatcher`].
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElementSelector {
    /// Element path relative to the root.
    pub path: Vec<String>,
    /// Expected trimmed leaf text.
    pub value: String,
}

/// Extractor node inside an [`XmlViewDefinition`].
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ViewEntry {
    /// Extract a leaf element's text with optional digit grouping and unit suffix.
    Field {
        path: Vec<String>,
        label: String,
        #[serde(default)]
        unit: String,
        #[serde(default)]
        group_digits: bool,
    },
    /// Repeat nested extractors for every element matching `path`.
    Group {
        path: Vec<String>,
        label: String,
        entries: Vec<ViewEntry>,
    },
}

/// Apply a declarative JSON [`XmlViewDefinition`] to raw XML bytes.
pub fn apply_xml_view(xml_bytes: &[u8], def_json: &[u8]) -> Result<GovDocument, GovXmlError> {
    if xml_bytes.len() > DEFAULT_MAX_XML_BYTES {
        return Err(GovXmlError::SizeLimit(format!(
            "XML exceeds {DEFAULT_MAX_XML_BYTES} bytes"
        )));
    }
    if def_json.len() > DEFAULT_MAX_XML_BYTES {
        return Err(GovXmlError::SizeLimit(
            "XML view definition exceeds size limit".into(),
        ));
    }
    let def: XmlViewDefinition = serde_json::from_slice(def_json)
        .map_err(|e| GovXmlError::InvalidDefinition(e.to_string()))?;
    if def.version != 1 || def.title.trim().is_empty() {
        return Err(GovXmlError::InvalidDefinition(
            "expected version=1 and non-empty title".into(),
        ));
    }

    let text = decode_xml_bytes(xml_bytes);
    let clean = strip_external_doctype(&text);
    let doc = parse_xml_stripped(&clean, DEFAULT_MAX_XML_NODES)?;
    let root = doc.root_element();

    if !def.matches(root)? {
        return Err(GovXmlError::InvalidDefinition(
            "XML does not match view definition root selectors".into(),
        ));
    }

    let mut metadata = Vec::new();
    let mut fields = Vec::new();
    def.render(root, &def.entries, 0, &mut metadata, &mut fields)?;
    let signatures = inspect_signature_summaries(&doc);

    Ok(GovDocument {
        kind: DocKind::CustomXmlView,
        title: def.title,
        root_element: root.tag_name().name().to_owned(),
        namespace: root.default_namespace().map(str::to_owned),
        stylesheet_href: None,
        metadata,
        sections: Vec::new(),
        fields,
        signatures,
        package_entries: Vec::new(),
        diagnostics: Vec::new(),
    })
}

impl XmlViewDefinition {
    fn matches(&self, root: Node<'_, '_>) -> Result<bool, GovXmlError> {
        let expected = make_expanded(
            (!self.root.namespace.is_empty()).then_some(self.root.namespace.as_str()),
            &self.root.name,
        );
        if root.tag_name() != expected {
            return Ok(false);
        }
        for (k, expected_val) in &self.root.attributes {
            let attr_name = self.selector_name(k, None)?;
            let found = root
                .attributes()
                .find(|a| a.name() == attr_name.name() && a.namespace() == attr_name.namespace())
                .map(|a| a.value());
            if found != Some(expected_val.as_str()) {
                return Ok(false);
            }
        }
        for sel in &self.root.elements {
            let nodes = self.select(root, &sel.path)?;
            let [node] = nodes.as_slice() else {
                return Ok(false);
            };
            if leaf_text(*node).is_none_or(|v| v.trim() != sel.value) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn select<'a, 'i>(
        &self,
        root: Node<'a, 'i>,
        path: &[String],
    ) -> Result<Vec<Node<'a, 'i>>, GovXmlError> {
        if path.is_empty() || path.len() > MAX_DEPTH {
            return Err(GovXmlError::InvalidDefinition(
                "invalid XML view path length".into(),
            ));
        }
        let default_ns = (!self.root.namespace.is_empty()).then_some(self.root.namespace.as_str());
        let mut nodes = vec![root];
        for seg in path {
            let name = self.selector_name(seg, default_ns)?;
            nodes = nodes
                .into_iter()
                .flat_map(|n| n.children())
                .filter(|c| c.is_element() && c.tag_name() == name)
                .collect();
        }
        Ok(nodes)
    }

    fn selector_name<'a>(
        &'a self,
        selector: &'a str,
        default_ns: Option<&'a str>,
    ) -> Result<ExpandedName<'a, 'a>, GovXmlError> {
        let (ns, local) = match selector.split_once(':') {
            Some((prefix, local)) => {
                let uri = self.namespaces.get(prefix).ok_or_else(|| {
                    GovXmlError::InvalidDefinition(format!("unknown namespace prefix '{prefix}'"))
                })?;
                (Some(uri.as_str()), local)
            }
            None => (default_ns, selector),
        };
        if local.is_empty() || local.contains([':', '/', '*', '[', ']']) {
            return Err(GovXmlError::InvalidDefinition(format!(
                "invalid element name '{local}'"
            )));
        }
        Ok(make_expanded(ns, local))
    }

    fn render(
        &self,
        context: Node<'_, '_>,
        entries: &[ViewEntry],
        depth: usize,
        metadata: &mut Vec<KeyValue>,
        fields: &mut Vec<FieldEntry>,
    ) -> Result<(), GovXmlError> {
        if depth > MAX_DEPTH {
            return Err(GovXmlError::InvalidDefinition(
                "XML view nesting depth exceeded".into(),
            ));
        }
        for entry in entries {
            match entry {
                ViewEntry::Field {
                    path,
                    label,
                    unit,
                    group_digits,
                } => {
                    for node in self.select(context, path)? {
                        if fields.len() >= DEFAULT_MAX_FIELDS {
                            break;
                        }
                        let raw = leaf_text(node).ok_or_else(|| {
                            GovXmlError::InvalidDefinition(format!(
                                "field '{label}' must select a leaf element"
                            ))
                        })?;
                        let mut value = if *group_digits {
                            group_integer(raw.trim())
                        } else {
                            raw
                        };
                        if !unit.is_empty() && !value.is_empty() {
                            value.push(' ');
                            value.push_str(unit);
                        }
                        if depth == 0 && metadata.len() < 8 {
                            metadata.push(KeyValue {
                                label: label.clone(),
                                value: value.clone(),
                            });
                        }
                        fields.push(FieldEntry {
                            path: label.clone(),
                            value,
                        });
                    }
                }
                ViewEntry::Group {
                    path,
                    label,
                    entries: nested,
                } => {
                    for (idx, node) in self.select(context, path)?.into_iter().enumerate() {
                        fields.push(FieldEntry {
                            path: format!("{label} {}", idx + 1),
                            value: String::new(),
                        });
                        self.render(node, nested, depth + 1, metadata, fields)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn make_expanded<'a, 'b>(ns: Option<&'a str>, local: &'b str) -> ExpandedName<'a, 'b> {
    match ns.filter(|u| !u.is_empty()) {
        Some(uri) => (uri, local).into(),
        None => local.into(),
    }
}

fn leaf_text(node: Node<'_, '_>) -> Option<String> {
    if node.children().any(|c| c.is_element()) {
        return None;
    }
    Some(node.text().unwrap_or("").trim().to_owned())
}

fn group_integer(s: &str) -> String {
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", s),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(sign.len() + digits.len() + digits.len() / 3);
    out.push_str(sign);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

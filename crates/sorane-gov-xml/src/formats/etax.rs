// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reader for NTA e-Tax (`.xtx` / XML) and local tax eLTAX XML filings.

use roxmltree::Node;

use crate::{
    error::GovXmlError,
    ir::{DocKind, FieldEntry, GovDocument, KeyValue, TableSection},
    xml_util::{
        DEFAULT_MAX_FIELDS, DEFAULT_MAX_XML_NODES, decode_xml_bytes, inspect_signature_summaries,
        looks_like_xml, parse_xml_stripped, sniff_head, strip_external_doctype,
    },
};

/// Return true if bytes represent an NTA e-Tax XML document.
pub fn is_etax_xml(data: &[u8]) -> bool {
    if !looks_like_xml(data) {
        return false;
    }
    let head = sniff_head(data, 4096);
    head.contains("xml.e-tax.nta.go.jp/")
}

/// Return true if bytes represent a local tax eLTAX XML document.
pub fn is_eltax_xml(data: &[u8]) -> bool {
    if !looks_like_xml(data) {
        return false;
    }
    let head = sniff_head(data, 4096);
    head.contains("www.eltax.jp/") || head.contains("://eltax.jp/")
}

/// Inspect an e-Tax or eLTAX XML document into a [`GovDocument`].
pub fn inspect(data: &[u8]) -> Result<GovDocument, GovXmlError> {
    let text = decode_xml_bytes(data);
    let clean = strip_external_doctype(&text);
    let doc = parse_xml_stripped(&clean, DEFAULT_MAX_XML_NODES)?;
    let root = doc.root_element();
    let ns = root.default_namespace().unwrap_or("");
    let kind = if ns.contains("eltax.jp") {
        DocKind::Eltax
    } else {
        DocKind::Etax
    };

    let mut metadata = Vec::new();
    for (attr, label) in [
        ("VR", "様式バージョン (VR)"),
        ("softNM", "作成ソフト"),
        ("sakuseiNM", "作成者"),
        ("sakuseiDay", "作成日"),
    ] {
        if let Some(val) = root
            .attribute(attr)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            metadata.push(KeyValue {
                label: label.into(),
                value: val.to_owned(),
            });
        }
    }

    let mut form_rows = Vec::new();
    for child in root.children().filter(Node::is_element) {
        let tag = child.tag_name().name();
        if tag == "Signature" {
            continue;
        }
        if let Some(vr) = child.attribute("VR") {
            form_rows.push(vec![tag.to_owned(), vr.to_owned()]);
        } else if tag == "IT" {
            form_rows.push(vec!["IT (基本情報)".into(), "-".into()]);
        }
    }

    let mut sections = Vec::new();
    if !form_rows.is_empty() {
        sections.push(TableSection {
            title: "収録帳票一覧".into(),
            headers: vec!["帳票コード".into(), "VR".into()],
            rows: form_rows,
        });
    }

    let mut fields = Vec::new();
    for child in root.children().filter(Node::is_element) {
        collect_fields(child, "", &mut fields);
    }

    let signatures = inspect_signature_summaries(&doc);
    let title = if kind == DocKind::Eltax {
        format!("eLTAX 申告データ ({})", root.tag_name().name())
    } else {
        format!("e-Tax 申告データ ({})", root.tag_name().name())
    };

    Ok(GovDocument {
        kind,
        title,
        root_element: root.tag_name().name().to_owned(),
        namespace: (!ns.is_empty()).then(|| ns.to_owned()),
        stylesheet_href: None,
        metadata,
        sections,
        fields,
        signatures,
        package_entries: Vec::new(),
        diagnostics: Vec::new(),
    })
}

pub(crate) fn format_date_node(node: Node<'_, '_>) -> Option<String> {
    let mut yyyy = None;
    let mut era = None;
    let mut yy = None;
    let mut mm = None;
    let mut dd = None;
    let mut has_child = false;

    for child in node.children().filter(Node::is_element) {
        has_child = true;
        let val = child.text().map(str::trim).unwrap_or("");
        match child.tag_name().name() {
            "yyyy" => yyyy = Some(val),
            "era" => era = Some(val),
            "yy" => yy = Some(val),
            "mm" => mm = Some(val),
            "dd" => dd = Some(val),
            _ => return None,
        }
    }
    if !has_child {
        return None;
    }
    if let Some(y) = yyyy {
        return Some(match (mm, dd) {
            (Some(m), Some(d)) => format!("{y}-{m:0>2}-{d:0>2}"),
            (Some(m), None) => format!("{y}-{m:0>2}"),
            _ => y.to_owned(),
        });
    }
    if let (Some(e), Some(y)) = (era, yy) {
        let era_name = match e {
            "1" => "明治",
            "2" => "大正",
            "3" => "昭和",
            "4" => "平成",
            "5" => "令和",
            _ => "元号",
        };
        return Some(match (mm, dd) {
            (Some(m), Some(d)) => format!("{era_name}{y}年{m}月{d}日"),
            (Some(m), None) => format!("{era_name}{y}年{m}月"),
            _ => format!("{era_name}{y}年"),
        });
    }
    None
}

fn collect_fields(node: Node<'_, '_>, prefix: &str, out: &mut Vec<FieldEntry>) {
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
    if let Some(date) = format_date_node(node) {
        out.push(FieldEntry { path, value: date });
        return;
    }
    let mut has_child = false;
    for child in node.children().filter(Node::is_element) {
        has_child = true;
        collect_fields(child, &path, out);
    }
    if !has_child && let Some(val) = node.text().map(str::trim).filter(|s| !s.is_empty()) {
        out.push(FieldEntry {
            path,
            value: val.to_owned(),
        });
    }
}

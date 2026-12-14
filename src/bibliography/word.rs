// SPDX-License-Identifier: MIT OR Apache-2.0

//! Optional importer for pre-existing Word bibliography metadata.

use super::valid_id;

const NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";

pub(crate) fn read(source: &str) -> Option<Vec<(String, String)>> {
    if source.len() > 65_536 {
        return None;
    }
    let doc = crate::fence::parse_xml(source, 8_192).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name((NS, "Sources")) {
        return None;
    }
    let mut entries = Vec::new();
    for node in root.children().filter(|n| n.has_tag_name((NS, "Source"))) {
        let field = |key| {
            node.children()
                .find(|n| n.has_tag_name((NS, key)))
                .and_then(|n| n.text())
                .unwrap_or_default()
                .trim()
        };
        let tag = field("Tag");
        let title = field("Title");
        if !valid_id(tag) || title.is_empty() || entries.iter().any(|(id, _)| id == tag) {
            return None;
        }
        let authors = node
            .descendants()
            .filter(|n| n.has_tag_name((NS, "Last")))
            .filter_map(|n| n.text())
            .collect::<Vec<_>>()
            .join(", ");
        let description = [authors.as_str(), title, field("Year")]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(". ");
        entries.push((tag.to_owned(), description));
    }
    (!entries.is_empty()).then_some(entries)
}

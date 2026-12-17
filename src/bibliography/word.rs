// SPDX-License-Identifier: MIT OR Apache-2.0

//! Optional importer for pre-existing Word bibliography metadata.

use std::collections::HashSet;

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
    let mut seen = HashSet::new();
    for node in root.children().filter(|n| n.has_tag_name((NS, "Source"))) {
        let mut tag = None;
        let mut title = None;
        let mut year = None;
        for child in node.children() {
            if tag.is_none() && child.has_tag_name((NS, "Tag")) {
                tag = Some(child.text().unwrap_or_default().trim());
            } else if title.is_none() && child.has_tag_name((NS, "Title")) {
                title = Some(child.text().unwrap_or_default().trim());
            } else if year.is_none() && child.has_tag_name((NS, "Year")) {
                year = Some(child.text().unwrap_or_default().trim());
            }
        }
        let tag = tag.unwrap_or_default();
        let title = title.unwrap_or_default();
        let year = year.unwrap_or_default();
        if !valid_id(tag) || title.is_empty() || !seen.insert(tag) {
            return None;
        }
        let mut description = String::with_capacity(64 + title.len() + year.len());
        let mut has_author = false;
        for last in node
            .descendants()
            .filter(|n| n.has_tag_name((NS, "Last")))
            .filter_map(|n| n.text())
        {
            if has_author {
                description.push_str(", ");
            }
            description.push_str(last);
            has_author = true;
        }
        if !description.is_empty() {
            description.push_str(". ");
        }
        description.push_str(title);
        if !year.is_empty() {
            description.push_str(". ");
            description.push_str(year);
        }
        entries.push((tag.to_owned(), description));
    }
    (!entries.is_empty()).then_some(entries)
}

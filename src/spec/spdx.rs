// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};

use super::{Rendered, attribute, items, nonempty_attr, repr, table, text};

const MAX_SPDX_ITEMS: usize = 512;
const MAX_SPDX_RELS: usize = 2_048;

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let root: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
    let version = text(&root["spdxVersion"]);
    let doc_id = text(&root["SPDXID"]);
    if !version.starts_with("SPDX-2.") || doc_id.trim().is_empty() {
        return Err("expected an SPDX 2.x JSON document with spdxVersion and SPDXID".into());
    }
    let view = attribute(attrs, "view").unwrap_or_else(|| "all".into());
    if !matches!(
        view.as_str(),
        "all" | "packages" | "files" | "relationships"
    ) {
        return Err("expected view=all, packages, files, or relationships".into());
    }
    let layout = parse_layout(attrs, Layout::Tree, true)?;
    let include_source = parse_include_source(attrs)?;

    let doc_name = text(&root["name"]);
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| {
        if doc_name.trim().is_empty() {
            version.to_owned()
        } else {
            doc_name.to_owned()
        }
    });
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "json",
        source_label: source_label_for_lang("json"),
        include_source,
    };
    if layout == Layout::Source {
        return Ok(render_source_only(&config));
    }

    let packages = items(&root["packages"]).collect::<Vec<_>>();
    if packages.len() > MAX_SPDX_ITEMS {
        return Err("SPDX preview exceeds 512 packages".into());
    }
    let files = items(&root["files"]).collect::<Vec<_>>();
    if files.len() > MAX_SPDX_ITEMS {
        return Err("SPDX preview exceeds 512 files".into());
    }
    let relationships = items(&root["relationships"]).collect::<Vec<_>>();
    if relationships.len() > MAX_SPDX_RELS {
        return Err("SPDX preview exceeds 2048 relationships".into());
    }

    let mut id_map: HashMap<&str, String> = HashMap::new();
    let doc_label = if doc_name.trim().is_empty() {
        doc_id.to_owned()
    } else {
        doc_name.to_owned()
    };
    id_map.insert(doc_id, doc_label);

    let mut package_entries = Vec::with_capacity(packages.len());
    for pkg in &packages {
        let name = text(&pkg["name"]);
        if name.trim().is_empty() {
            return Err("SPDX packages require a name".into());
        }
        let spdx_id = text(&pkg["SPDXID"]);
        let ver = repr(&pkg["versionInfo"]);
        if !spdx_id.is_empty() {
            let label = if ver.is_empty() {
                name.to_owned()
            } else {
                format!("{name} {ver}")
            };
            if id_map.insert(spdx_id, label).is_some() {
                return Err(format!("duplicate SPDXID {spdx_id}"));
            }
        }
        let purl = items(&pkg["externalRefs"])
            .filter_map(|ext| {
                (text(&ext["referenceType"]) == "purl")
                    .then(|| text(&ext["referenceLocator"]))
                    .filter(|s| !s.is_empty())
            })
            .collect::<Vec<_>>()
            .join(", ");
        package_entries.push(Entry {
            name: name.to_owned(),
            cells: [
                ver,
                repr(&pkg["licenseConcluded"]),
                repr(&pkg["licenseDeclared"]),
                repr(&pkg["supplier"]),
                purl,
                spdx_id.to_owned(),
            ]
            .into_iter()
            .map(Cell::Text)
            .collect(),
        });
    }

    let mut file_entries = Vec::with_capacity(files.len());
    for file in &files {
        let file_name = text(&file["fileName"]);
        if file_name.trim().is_empty() {
            return Err("SPDX files require a fileName".into());
        }
        let spdx_id = text(&file["SPDXID"]);
        if !spdx_id.is_empty() && id_map.insert(spdx_id, file_name.to_owned()).is_some() {
            return Err(format!("duplicate SPDXID {spdx_id}"));
        }
        let checksum = items(&file["checksums"])
            .filter_map(|cs| {
                let alg = text(&cs["algorithm"]);
                let val = text(&cs["checksumValue"]);
                (!alg.is_empty() && !val.is_empty()).then(|| format!("{alg}: {val}"))
            })
            .collect::<Vec<_>>()
            .join(", ");
        file_entries.push(Entry {
            name: file_name.to_owned(),
            cells: [
                repr(&file["licenseConcluded"]),
                repr(&file["copyrightText"]),
                checksum,
                spdx_id.to_owned(),
            ]
            .into_iter()
            .map(Cell::Text)
            .collect(),
        });
    }

    let resolve_id = |id: &str| {
        id_map
            .get(id)
            .map(|name| format!("{name} ({id})"))
            .unwrap_or_else(|| id.to_owned())
    };
    let mut rel_entries = Vec::with_capacity(relationships.len());
    for rel in &relationships {
        let element = text(&rel["spdxElementId"]);
        let rel_type = text(&rel["relationshipType"]);
        let related = text(&rel["relatedSpdxElement"]);
        if element.is_empty() || rel_type.is_empty() || related.is_empty() {
            return Err(
                "SPDX relationships require spdxElementId, relationshipType, and relatedSpdxElement"
                    .into(),
            );
        }
        rel_entries.push(Entry {
            name: resolve_id(element),
            cells: [
                rel_type.to_owned(),
                resolve_id(related),
                repr(&rel["comment"]),
            ]
            .into_iter()
            .map(Cell::Text)
            .collect(),
        });
    }

    let cols = |list: &[&str]| list.iter().map(|&s| s.to_owned()).collect();
    let mut sections = Vec::new();
    if !package_entries.is_empty() && matches!(view.as_str(), "all" | "packages") {
        sections.push(Section {
            title: "Packages".into(),
            columns: cols(&[
                "Name",
                "Version",
                "Concluded license",
                "Declared license",
                "Supplier",
                "Package URL",
                "SPDX ID",
            ]),
            entries: package_entries,
        });
    }
    if !file_entries.is_empty() && matches!(view.as_str(), "all" | "files") {
        sections.push(Section {
            title: "Files".into(),
            columns: cols(&[
                "File",
                "Concluded license",
                "Copyright",
                "Checksum",
                "SPDX ID",
            ]),
            entries: file_entries,
        });
    }
    if !rel_entries.is_empty() && matches!(view.as_str(), "all" | "relationships") {
        sections.push(Section {
            title: "Relationships".into(),
            columns: cols(&["Element", "Relationship", "Related element", "Comment"]),
            entries: rel_entries,
        });
    }

    let data_license = repr(&root["dataLicense"]);
    let created = repr(&root["creationInfo"]["created"]);
    let creators = items(&root["creationInfo"]["creators"])
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let pkg_count = packages.len().to_string();
    let rel_count = relationships.len().to_string();

    if layout == Layout::Table {
        let mut html = table(
            &title,
            &[
                "Document",
                "SPDX version",
                "Data license",
                "Created",
                "Packages",
                "Relationships",
            ],
            [vec![
                doc_name.to_owned(),
                version.to_owned(),
                data_license,
                created,
                pkg_count,
                rel_count,
            ]],
        );
        for section in &sections {
            let columns: Vec<&str> = section.columns.iter().map(String::as_str).collect();
            let rows = section.entries.iter().map(|entry| {
                std::iter::once(entry.name.clone())
                    .chain(entry.cells.iter().map(Cell::table_text))
                    .collect()
            });
            html.push_str(&table(&section.title, &columns, rows));
        }
        if include_source {
            append_source_disclosure(&mut html, &config);
        }
        return Ok(html);
    }

    Ok(render_tree(
        &config,
        &[
            ("Document", doc_name),
            ("SPDX version", version),
            ("Data license", &data_license),
            ("Created", &created),
            ("Creators", &creators),
            ("Packages", &pkg_count),
            ("Relationships", &rel_count),
        ],
        &sections,
    ))
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, fmt::Write as _};

use serde_json::Value;

use super::{Rendered, attribute, items, nonempty_attr, repr, table, text};
use crate::inline::escape;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Tree,
    Table,
    Json,
}

struct Entry {
    name: String,
    cells: Vec<Cell>,
}

enum Cell {
    Text(String),
    Fields {
        values: Vec<(String, String)>,
        table_labels: bool,
    },
}

impl Cell {
    fn table_text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Fields {
                values,
                table_labels,
            } => values
                .iter()
                .map(|(key, value)| {
                    if *table_labels {
                        format!("{key}: {value}")
                    } else {
                        value.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" · "),
        }
    }
}

struct Section {
    title: &'static str,
    columns: &'static [&'static str],
    entries: Vec<Entry>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let root: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
    let version = text(&root["specVersion"]);
    if text(&root["bomFormat"]) != "CycloneDX" || !matches!(version, "1.6" | "1.7") {
        return Err("expected a CycloneDX 1.6 or 1.7 JSON BOM".into());
    }
    let view = attribute(attrs, "view").unwrap_or_else(|| "all".into());
    if !matches!(
        view.as_str(),
        "all" | "components" | "crypto" | "dependencies"
    ) {
        return Err("expected view=all, components, crypto, or dependencies".into());
    }
    let layout = match attribute(attrs, "layout").as_deref() {
        None | Some("tree") => Layout::Tree,
        Some("table") => Layout::Table,
        Some("json") => Layout::Json,
        Some(_) => return Err("expected layout=tree, table, or json".into()),
    };
    let include_source = match attribute(attrs, "source").as_deref() {
        None => false,
        Some("full") => true,
        Some(_) => return Err("expected source=full".into()),
    };
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| format!("CycloneDX {version}"));
    if layout == Layout::Json {
        let mut html = preview(&title);
        append_source(&mut html, source);
        html.push_str("</figure>\n");
        return Ok(html);
    }

    let subject = &root["metadata"]["component"];
    let mut components = Vec::new();
    collect(&root["components"], &mut components)?;
    if subject.is_object() {
        collect(&subject["components"], &mut components)?;
    }
    let mut names = HashMap::new();
    for component in components
        .iter()
        .copied()
        .chain(subject.is_object().then_some(subject))
    {
        let name = text(&component["name"]);
        if name.trim().is_empty() {
            return Err("CycloneDX components require a name".into());
        }
        if let Some(reference) = component["bom-ref"].as_str()
            && names.insert(reference, component_name(component)).is_some()
        {
            return Err(format!("duplicate CycloneDX bom-ref {reference}"));
        }
    }

    let (crypto, software): (Vec<_>, Vec<_>) = components
        .into_iter()
        .partition(|entry| text(&entry["type"]) == "cryptographic-asset");
    let mut sections = Vec::new();
    if !software.is_empty() && matches!(view.as_str(), "all" | "components") {
        sections.push(Section {
            title: "Software components",
            columns: &[
                "Name",
                "Version",
                "Type",
                "Scope",
                "Supplier",
                "Licenses",
                "Package URL",
                "Reference",
            ],
            entries: software
                .iter()
                .map(|component| software_entry(component))
                .collect(),
        });
    }
    if !crypto.is_empty() && matches!(view.as_str(), "all" | "crypto") {
        sections.push(Section {
            title: "Cryptographic assets",
            columns: &[
                "Name",
                "Asset type",
                "Details",
                "OID",
                "Description",
                "Properties",
            ],
            entries: crypto
                .iter()
                .map(|component| crypto_entry(component))
                .collect(),
        });
    }
    if matches!(view.as_str(), "all" | "dependencies") {
        let entries = dependencies(&root["dependencies"], &names)?;
        if !entries.is_empty() {
            sections.push(Section {
                title: "Dependencies",
                columns: &["Component", "Relation", "Target"],
                entries,
            });
        }
    }

    if layout == Layout::Table {
        let mut html = table(
            &title,
            &["Subject", "Version", "Components", "Cryptographic assets"],
            [vec![
                repr(&subject["name"]),
                repr(&subject["version"]),
                (software.len() + crypto.len()).to_string(),
                crypto.len().to_string(),
            ]],
        );
        for section in &sections {
            let rows = section.entries.iter().map(|entry| {
                std::iter::once(entry.name.clone())
                    .chain(entry.cells.iter().map(Cell::table_text))
                    .collect()
            });
            html.push_str(&table(section.title, section.columns, rows));
        }
        return Ok(html);
    }

    let mut html = preview(&title);
    html.push_str("<dl class=\"cyclonedx-fields\">");
    field(&mut html, "Subject", text(&subject["name"]));
    field(&mut html, "Subject version", &repr(&subject["version"]));
    field(&mut html, "Specification", &format!("CycloneDX {version}"));
    field(&mut html, "BOM revision", &repr(&root["version"]));
    html.push_str("</dl>\n");
    for section in &sections {
        append_section(&mut html, section, sections.len() == 1);
    }
    if sections.is_empty() {
        html.push_str("<p>No entries in this view.</p>\n");
    }
    if include_source {
        html.push_str("<details class=\"cyclonedx-source\"><summary>Original JSON</summary>");
        append_source(&mut html, source);
        html.push_str("</details>\n");
    }
    html.push_str("</figure>\n");
    Ok(html)
}

fn preview(title: &str) -> String {
    format!(
        "<figure class=\"cyclonedx-preview\"><figcaption>{}</figcaption>\n",
        escape(title)
    )
}

fn append_source(html: &mut String, source: &str) {
    writeln!(
        html,
        "<pre tabindex=\"0\"><code class=\"language-json\">{}</code></pre>",
        escape(source)
    )
    .unwrap();
}

fn append_section(html: &mut String, section: &Section, show_section: bool) {
    let open = if show_section { " open" } else { "" };
    let count = section.entries.len();
    writeln!(html, "<details class=\"cyclonedx-section\"{open}><summary>{} <span class=\"cyclonedx-count\">({count})</span></summary>", section.title).unwrap();
    let open_entry = if count == 1 { " open" } else { "" };
    for entry in &section.entries {
        writeln!(html, "<details class=\"cyclonedx-entry\"{open_entry}><summary>{}</summary><dl class=\"cyclonedx-fields\">", escape(&entry.name)).unwrap();
        for (label, cell) in section.columns[1..].iter().zip(&entry.cells) {
            match cell {
                Cell::Text(value) => field(html, label, value),
                Cell::Fields { values, .. } => {
                    for (key, value) in values {
                        field(html, key, value);
                    }
                }
            }
        }
        html.push_str("</dl></details>\n");
    }
    html.push_str("</details>\n");
}

fn field(html: &mut String, label: &str, value: &str) {
    if !value.trim().is_empty() {
        write!(
            html,
            "<div><dt>{}</dt><dd>{}</dd></div>",
            escape(label),
            escape(value)
        )
        .unwrap();
    }
}

fn software_entry(component: &Value) -> Entry {
    Entry {
        name: repr(&component["name"]),
        cells: [
            repr(&component["version"]),
            repr(&component["type"]),
            repr(&component["scope"]),
            repr(&component["supplier"]["name"]),
            licenses(component),
            repr(&component["purl"]),
            repr(&component["bom-ref"]),
        ]
        .into_iter()
        .map(Cell::Text)
        .collect(),
    }
}

fn crypto_entry(component: &Value) -> Entry {
    let crypto = &component["cryptoProperties"];
    let algorithm = &crypto["algorithmProperties"];
    let certificate = &crypto["certificateProperties"];
    let protocol = &crypto["protocolProperties"];
    let material = &crypto["relatedCryptoMaterialProperties"];
    let details = [
        ("Primitive", &algorithm["primitive"]),
        ("Parameter set", &algorithm["parameterSetIdentifier"]),
        ("Cryptographic functions", &algorithm["cryptoFunctions"]),
        ("Certificate format", &certificate["certificateFormat"]),
        ("Certificate subject", &certificate["subjectName"]),
        ("Certificate issuer", &certificate["issuerName"]),
        ("Protocol", &protocol["type"]),
        ("Protocol version", &protocol["version"]),
        ("Material type", &material["type"]),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_null())
    .map(|(label, value)| (label.to_owned(), repr(value)))
    .collect();
    let properties = items(&component["properties"])
        .filter_map(|item| {
            Some((
                item["name"].as_str()?.to_owned(),
                item["value"].as_str()?.to_owned(),
            ))
        })
        .collect();
    Entry {
        name: repr(&component["name"]),
        cells: vec![
            Cell::Text(repr(&crypto["assetType"])),
            Cell::Fields {
                values: details,
                table_labels: false,
            },
            Cell::Text(repr(&crypto["oid"])),
            Cell::Text(repr(&component["description"])),
            Cell::Fields {
                values: properties,
                table_labels: true,
            },
        ],
    }
}

fn dependencies(source: &Value, names: &HashMap<&str, String>) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    let label = |reference: &str| {
        names
            .get(reference)
            .map(|name| format!("{name} ({reference})"))
            .unwrap_or_else(|| reference.into())
    };
    for dependency in items(source) {
        let from = dependency["ref"]
            .as_str()
            .ok_or("CycloneDX dependency requires ref")?;
        for relationship in ["dependsOn", "provides"] {
            for target in items(&dependency[relationship]) {
                let to = target
                    .as_str()
                    .ok_or("expected a CycloneDX dependency reference")?;
                if entries.len() == 2_048 {
                    return Err("CycloneDX preview exceeds 2048 dependency edges".into());
                }
                entries.push(Entry {
                    name: label(from),
                    cells: vec![Cell::Text(relationship.into()), Cell::Text(label(to))],
                });
            }
        }
    }
    Ok(entries)
}

fn collect<'a>(group: &'a Value, components: &mut Vec<&'a Value>) -> Result<(), String> {
    if !group.is_null() && !group.is_array() {
        return Err("expected a CycloneDX components array".into());
    }
    for component in items(group) {
        if components.len() == 512 {
            return Err("CycloneDX preview exceeds 512 components".into());
        }
        components.push(component);
        collect(&component["components"], components)?;
    }
    Ok(())
}

fn component_name(component: &Value) -> String {
    let name = text(&component["name"]);
    let version = text(&component["version"]);
    if version.is_empty() {
        name.into()
    } else {
        format!("{name} {version}")
    }
}

fn licenses(component: &Value) -> String {
    items(&component["licenses"])
        .filter_map(|item| {
            item["expression"].as_str().or_else(|| {
                let license = &item["license"];
                license["id"].as_str().or_else(|| license["name"].as_str())
            })
        })
        .collect::<Vec<_>>()
        .join(", ")
}

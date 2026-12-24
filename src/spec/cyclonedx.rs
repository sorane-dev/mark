// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use serde_json::Value;

use super::{
    Rendered, SpecLayout, attribute, items, nonempty_attr, push_section, repr, table, text,
};
use crate::disclosure::{self, Cell, Entry, Layout};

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
    let spec_layout = SpecLayout::parse(attrs, Layout::Tree, true)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| format!("CycloneDX {version}"));
    let disclosure = spec_layout
        .view(&title, source, "json", "json")
        .with_prefix("cyclonedx");
    if disclosure.is_source() {
        return Ok(disclosure.render_source());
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
    if matches!(view.as_str(), "all" | "components") {
        push_section(
            &mut sections,
            "Software components",
            &[
                "Name",
                "Version",
                "Type",
                "Scope",
                "Supplier",
                "Licenses",
                "Package URL",
                "Reference",
            ],
            software
                .iter()
                .map(|component| software_entry(component))
                .collect(),
        );
    }
    if matches!(view.as_str(), "all" | "crypto") {
        push_section(
            &mut sections,
            "Cryptographic assets",
            &[
                "Name",
                "Asset type",
                "Details",
                "OID",
                "Description",
                "Properties",
            ],
            crypto
                .iter()
                .map(|component| crypto_entry(component))
                .collect(),
        );
    }
    if matches!(view.as_str(), "all" | "dependencies") {
        let entries = dependencies(&root["dependencies"], &names)?;
        push_section(
            &mut sections,
            "Dependencies",
            &["Component", "Relation", "Target"],
            entries,
        );
    }

    let subject_version = repr(&subject["version"]);
    let spec_version = format!("CycloneDX {version}");
    let revision = repr(&root["version"]);
    let pqc_summary = summarize_pqc_readiness(&crypto);
    disclosure.render_with_table(
        |html| {
            *html = table(
                &title,
                &["Subject", "Version", "Components", "Cryptographic assets"],
                [vec![
                    repr(&subject["name"]),
                    subject_version.clone(),
                    (software.len() + crypto.len()).to_string(),
                    crypto.len().to_string(),
                ]],
            );
            disclosure::append_section_tables(html, &sections);
            Ok(())
        },
        || {
            Ok(disclosure.render_tree(
                &[
                    ("Subject", text(&subject["name"])),
                    ("Subject version", &subject_version),
                    ("Specification", &spec_version),
                    ("BOM revision", &revision),
                    ("PQC readiness", &pqc_summary),
                ],
                &sections,
            ))
        },
    )
}

fn summarize_pqc_readiness(crypto: &[&Value]) -> String {
    let mut quantum_safe = 0usize;
    let mut vulnerable = 0usize;
    for component in crypto {
        let level =
            &component["cryptoProperties"]["algorithmProperties"]["nistQuantumSecurityLevel"];
        if let Some(n) = level.as_u64() {
            if n >= 1 {
                quantum_safe += 1;
            } else {
                vulnerable += 1;
            }
        }
    }
    if quantum_safe == 0 && vulnerable == 0 {
        return String::new();
    }
    let mut parts = Vec::new();
    if quantum_safe > 0 {
        parts.push(format!("{quantum_safe} quantum-safe (NIST L1+)"));
    }
    if vulnerable > 0 {
        parts.push(format!("{vulnerable} quantum-vulnerable (L0)"));
    }
    parts.join(", ")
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
    let mut details: Vec<(String, String)> = [
        ("Primitive", &algorithm["primitive"]),
        ("Parameter set", &algorithm["parameterSetIdentifier"]),
        ("Curve", &algorithm["curve"]),
        ("Mode", &algorithm["mode"]),
        ("Padding", &algorithm["padding"]),
        ("Cryptographic functions", &algorithm["cryptoFunctions"]),
        (
            "Classical security level",
            &algorithm["classicalSecurityLevel"],
        ),
        ("Execution environment", &algorithm["executionEnvironment"]),
        (
            "Implementation platform",
            &algorithm["implementationPlatform"],
        ),
        ("Certification level", &algorithm["certificationLevel"]),
        ("Certificate format", &certificate["certificateFormat"]),
        ("Certificate subject", &certificate["subjectName"]),
        ("Certificate issuer", &certificate["issuerName"]),
        ("Protocol", &protocol["type"]),
        ("Protocol version", &protocol["version"]),
        ("Material type", &material["type"]),
        ("Material size", &material["size"]),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_null())
    .map(|(label, value)| (label.to_owned(), repr(value)))
    .collect();
    if let Some(level) = algorithm["nistQuantumSecurityLevel"].as_u64() {
        let formatted = match level {
            0 => "0 (not quantum-resistant)".to_owned(),
            n => format!("NIST Category {n}"),
        };
        details.push(("NIST quantum security level".to_owned(), formatted));
    }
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

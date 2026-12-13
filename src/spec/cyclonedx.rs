// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashMap;

use serde_json::Value;

use super::{Rendered, attribute, items, repr, table, text};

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
    let title = attribute(attrs, "title").unwrap_or_else(|| format!("CycloneDX {version}"));
    let crypto = |component: &&Value| text(&component["type"]) == "cryptographic-asset";
    let mut html = table(
        &title,
        &["Subject", "Version", "Components", "Cryptographic assets"],
        [vec![
            repr(&subject["name"]),
            repr(&subject["version"]),
            components.len().to_string(),
            components
                .iter()
                .filter(|entry| crypto(entry))
                .count()
                .to_string(),
        ]],
    );
    if matches!(view.as_str(), "all" | "components") {
        let rows = components
            .iter()
            .filter(|entry| !crypto(entry))
            .map(|component| {
                vec![
                    repr(&component["name"]),
                    repr(&component["version"]),
                    repr(&component["type"]),
                    repr(&component["scope"]),
                    repr(&component["supplier"]["name"]),
                    licenses(component),
                    repr(&component["purl"]),
                    repr(&component["bom-ref"]),
                ]
            })
            .collect::<Vec<_>>();
        if !rows.is_empty() {
            html.push_str(&table(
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
                rows,
            ));
        }
    }
    if matches!(view.as_str(), "all" | "crypto") {
        let rows = components
            .iter()
            .filter(|entry| crypto(entry))
            .map(|component| {
                let crypto = &component["cryptoProperties"];
                let algorithm = &crypto["algorithmProperties"];
                let certificate = &crypto["certificateProperties"];
                let protocol = &crypto["protocolProperties"];
                let material = &crypto["relatedCryptoMaterialProperties"];
                let details = [
                    &algorithm["primitive"],
                    &algorithm["parameterSetIdentifier"],
                    &algorithm["cryptoFunctions"],
                    &certificate["certificateFormat"],
                    &certificate["subjectName"],
                    &certificate["issuerName"],
                    &protocol["type"],
                    &protocol["version"],
                    &material["type"],
                ]
                .into_iter()
                .filter(|value| !value.is_null())
                .map(repr)
                .collect::<Vec<_>>()
                .join(" · ");
                let properties = items(&component["properties"])
                    .filter_map(|item| {
                        Some(format!(
                            "{}: {}",
                            item["name"].as_str()?,
                            item["value"].as_str()?
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                vec![
                    repr(&component["name"]),
                    repr(&crypto["assetType"]),
                    details,
                    repr(&crypto["oid"]),
                    repr(&component["description"]),
                    properties,
                ]
            })
            .collect::<Vec<_>>();
        if !rows.is_empty() {
            html.push_str(&table(
                "Cryptographic assets",
                &[
                    "Name",
                    "Asset type",
                    "Details",
                    "OID",
                    "Description",
                    "Properties",
                ],
                rows,
            ));
        }
    }
    if matches!(view.as_str(), "all" | "dependencies") {
        let mut rows = Vec::new();
        for dependency in items(&root["dependencies"]) {
            let from = dependency["ref"]
                .as_str()
                .ok_or("CycloneDX dependency requires ref")?;
            for relationship in ["dependsOn", "provides"] {
                for target in items(&dependency[relationship]) {
                    let to = target
                        .as_str()
                        .ok_or("expected a CycloneDX dependency reference")?;
                    if rows.len() == 2_048 {
                        return Err("CycloneDX preview exceeds 2048 dependency edges".into());
                    }
                    let label = |reference: &str| {
                        names
                            .get(reference)
                            .map(|name| format!("{name} ({reference})"))
                            .unwrap_or_else(|| reference.into())
                    };
                    rows.push(vec![label(from), relationship.into(), label(to)]);
                }
            }
        }
        if !rows.is_empty() {
            html.push_str(&table(
                "Dependencies",
                &["Component", "Relation", "Target"],
                rows,
            ));
        }
    }
    Ok(html)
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

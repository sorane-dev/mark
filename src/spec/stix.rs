// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::Value;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{analysis::spec_extract::SpecBlockExtraction, util::truncate_chars};

use super::{
    Layout, MAX_SPEC_ROWS, Rendered, Section, SpecLayout, nonempty_attr, push_section, repr,
    text_entry,
};

const MAX_REFERENCE_LABELS: usize = 12;
const REFERENCES: &[&str] = &[
    "object_refs",
    "sighting_of_ref",
    "observed_data_refs",
    "where_sighted_refs",
    "source_ref",
    "target_ref",
    "object_marking_refs",
];

struct Bundle<'a> {
    id: &'a str,
    objects: BTreeMap<&'a str, (&'a Value, Option<OffsetDateTime>)>,
    selected: BTreeSet<&'a str>,
    missing: BTreeSet<&'a str>,
}

fn field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn refs<'a>(object: &'a Value, key: &str) -> impl Iterator<Item = &'a str> + use<'a> {
    let value = &object[key];
    value.as_str().into_iter().chain(
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
    )
}

impl<'a> Bundle<'a> {
    fn parse(root: &'a Value, report: Option<&str>) -> Result<Self, String> {
        let objects = root["objects"]
            .as_array()
            .filter(|_| field(root, "type") == "bundle")
            .ok_or("expected a STIX 2.1 JSON bundle with an objects array")?;
        if objects.len() > MAX_SPEC_ROWS {
            return Err(format!("STIX bundle exceeds {MAX_SPEC_ROWS} objects"));
        }
        let mut indexed = BTreeMap::new();
        let mut versions = BTreeMap::new();
        for object in objects {
            let id = field(object, "id");
            let kind = field(object, "type");
            if kind.is_empty()
                || id.len() > 200
                || id
                    .split_once("--")
                    .is_none_or(|(prefix, suffix)| prefix != kind || suffix.is_empty())
            {
                return Err("each STIX bundle object needs a type and matching ID".into());
            }
            if object.get("spec_version").is_some() && field(object, "spec_version") != "2.1" {
                return Err(format!("STIX object {id} has an unsupported spec_version"));
            }
            let version = object
                .get("modified")
                .map(|_| {
                    OffsetDateTime::parse(field(object, "modified"), &Rfc3339)
                        .map_err(|_| format!("invalid STIX modified timestamp for {id}"))
                })
                .transpose()?;
            if versions
                .insert((id, version), object)
                .is_some_and(|previous| previous != object)
            {
                return Err(format!(
                    "conflicting STIX objects for {id} at the same version"
                ));
            }
            match indexed.entry(id) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert((object, version));
                }
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    if version > entry.get().1 {
                        entry.insert((object, version));
                    }
                }
            }
        }

        let mut queue = VecDeque::new();
        if let Some(report) = report {
            let (&id, _) = indexed
                .get_key_value(report)
                .filter(|(_, (object, _))| field(object, "type") == "report")
                .ok_or("report= must identify a Report in this STIX bundle")?;
            queue.push_back(id);
        } else {
            queue.extend(indexed.keys().copied());
        }
        let mut selected = BTreeSet::new();
        let mut missing = BTreeSet::new();
        while let Some(id) = queue.pop_front() {
            let Some((object, _)) = indexed.get(id) else {
                missing.insert(id);
                continue;
            };
            if selected.insert(id) {
                queue.extend(REFERENCES.iter().flat_map(|key| refs(object, key)));
            }
        }
        Ok(Self {
            id: field(root, "id"),
            objects: indexed,
            selected,
            missing,
        })
    }

    fn label(&self, id: &str) -> String {
        let display_id = truncate_chars(id, 160);
        self.objects.get(id).map_or_else(
            || format!("{display_id} (outside bundle)"),
            |(object, _)| {
                let name = field(object, "name");
                if name.is_empty() {
                    display_id.clone()
                } else {
                    format!("{} ({display_id})", truncate_chars(name, 96))
                }
            },
        )
    }

    fn references(&self, object: &Value, key: &str) -> String {
        let mut references = refs(object, key);
        let mut shown = references
            .by_ref()
            .take(MAX_REFERENCE_LABELS)
            .map(|id| self.label(id))
            .collect::<Vec<_>>();
        let remaining = references.count();
        if remaining > 0 {
            shown.push(format!("… {remaining} more"));
        }
        shown.join("\n")
    }

    fn sections(&self) -> Vec<Section> {
        let mut reports = Vec::new();
        let mut indicators = Vec::new();
        let mut observations = Vec::new();
        let mut sightings = Vec::new();
        let mut other = Vec::new();
        for &id in &self.selected {
            let object = self.objects[id].0;
            let labels = self.references(object, "object_marking_refs");
            let name = field(object, "name").to_owned();
            let revoked = repr(&object["revoked"]);
            match field(object, "type") {
                "report" => reports.push(text_entry(
                    id,
                    [
                        name,
                        repr(&object["published"]),
                        self.references(object, "object_refs"),
                        revoked,
                        labels,
                    ],
                )),
                "indicator" => indicators.push(text_entry(
                    id,
                    [
                        name,
                        repr(&object["pattern_type"]),
                        repr(&object["pattern"]),
                        repr(&object["valid_from"]),
                        repr(&object["valid_until"]),
                        repr(&object["confidence"]),
                        revoked,
                        labels,
                    ],
                )),
                "observed-data" => observations.push(text_entry(
                    id,
                    [
                        repr(&object["first_observed"]),
                        repr(&object["last_observed"]),
                        repr(&object["number_observed"]),
                        self.references(object, "object_refs"),
                        revoked,
                        labels,
                    ],
                )),
                "sighting" => sightings.push(text_entry(
                    id,
                    [
                        self.references(object, "sighting_of_ref"),
                        repr(&object["first_seen"]),
                        repr(&object["last_seen"]),
                        repr(&object["count"]),
                        repr(&object["summary"]),
                        self.references(object, "observed_data_refs"),
                        self.references(object, "where_sighted_refs"),
                        revoked,
                        labels,
                    ],
                )),
                kind => {
                    let detail = match kind {
                        "marking-definition" => {
                            let label = field(&object["definition"], "tlp");
                            if label.is_empty() {
                                repr(&object["definition"])
                            } else {
                                format!("TLP:{}", label.to_uppercase())
                            }
                        }
                        "relationship" => format!(
                            "{} → {} → {}",
                            self.references(object, "source_ref"),
                            field(object, "relationship_type"),
                            self.references(object, "target_ref")
                        ),
                        "url" | "domain-name" | "ipv4-addr" | "ipv6-addr" | "email-addr" => {
                            repr(&object["value"])
                        }
                        "file" => repr(&object["hashes"]),
                        _ => String::new(),
                    };
                    other.push(text_entry(
                        id,
                        [kind.to_owned(), name, detail, revoked, labels],
                    ));
                }
            }
        }
        let mut sections = Vec::new();
        push_section(
            &mut sections,
            "Reports",
            &[
                "ID",
                "Name",
                "Published",
                "References",
                "Revoked",
                "Markings",
            ],
            reports,
        );
        push_section(
            &mut sections,
            "Indicators",
            &[
                "ID",
                "Name",
                "Pattern type",
                "Pattern",
                "Valid from",
                "Valid until",
                "Confidence",
                "Revoked",
                "Markings",
            ],
            indicators,
        );
        push_section(
            &mut sections,
            "Observed data",
            &[
                "ID",
                "First observed",
                "Last observed",
                "Observations",
                "Objects",
                "Revoked",
                "Markings",
            ],
            observations,
        );
        push_section(
            &mut sections,
            "Sightings",
            &[
                "ID",
                "Sighted object",
                "First seen",
                "Last seen",
                "Count",
                "Summary",
                "Observed data",
                "Where sighted",
                "Revoked",
                "Markings",
            ],
            sightings,
        );
        push_section(
            &mut sections,
            "Other objects",
            &["ID", "Type", "Name", "Details", "Revoked", "Markings"],
            other,
        );
        push_section(
            &mut sections,
            "References outside bundle",
            &["ID"],
            self.missing.iter().map(|&id| text_entry(id, [])).collect(),
        );
        sections
    }
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let root: Value =
        serde_json::from_str(source).map_err(|e| format!("invalid STIX JSON: {e}"))?;
    let report = nonempty_attr(attrs, "report");
    let parsed = Bundle::parse(&root, report.as_deref())?;
    let layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let count = parsed.selected.len().to_string();
    let overview = [("Bundle", parsed.id), ("Objects shown", count.as_str())];
    let sections = parsed.sections();
    let view = layout.view("STIX 2.1", source, "json", "json");
    let html = view.render(&overview, &sections);
    if layout.layout == Layout::Tree {
        let print = crate::disclosure::render_print_tree(&view.config, &overview, &sections);
        return Ok(format!(
            "<div class=\"sorane-stix-tree\">\n{html}</div>\n<div class=\"sorane-stix-print\" hidden>\n{print}</div>\n"
        ));
    }
    Ok(html)
}

pub(super) fn extract(source: &str, attrs: &str) -> SpecBlockExtraction {
    let parse = || -> Result<_, String> {
        let root: Value =
            serde_json::from_str(source).map_err(|e| format!("invalid STIX JSON: {e}"))?;
        let report = nonempty_attr(attrs, "report");
        let parsed = Bundle::parse(&root, report.as_deref())?;
        Ok(serde_json::json!({
            "id": parsed.id,
            "objects": parsed.selected.iter().map(|id| parsed.objects[id].0).collect::<Vec<_>>(),
            "external_refs": parsed.missing,
        }))
    };
    match parse() {
        Ok(data) => SpecBlockExtraction::ok(Some("STIX 2.1".into()), Vec::new(), Vec::new(), data),
        Err(error) => SpecBlockExtraction::from_error(error),
    }
}

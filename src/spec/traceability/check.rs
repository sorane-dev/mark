// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, HashMap, HashSet};

use pulldown_cmark::{Event, Tag};
use serde::Serialize;

use crate::{CriticMarkup, FenceError, RenderOptions, select_body};

/// The result of looking up a named fragment in the supplied sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceStatus {
    Found,
    Unchecked,
    MissingFragment,
    InvalidReference,
    InvalidTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReferenceCheck {
    pub reference: String,
    pub status: ReferenceStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RequirementCheck {
    pub id: String,
    pub decisions: Vec<ReferenceCheck>,
    pub tests: Vec<ReferenceCheck>,
}

/// Check the body of a traceability fence. Target keys match the path
/// before the fragment exactly. The map contains Markdown and Gherkin source
/// strings supplied by the host. Missing targets are reported as unchecked.
pub fn check_traceability(
    source: &str,
    targets: &BTreeMap<String, String>,
    options: &RenderOptions,
) -> Result<Vec<RequirementCheck>, FenceError> {
    let error = |message| FenceError {
        language: "traceability".into(),
        message,
    };
    if source.len() > 64 * 1024 {
        return Err(error("traceability source exceeds 64 KiB".into()));
    }
    let trace = super::read_requirements(source).map_err(error)?;
    let mut options = options.clone();
    if options.critic_markup == CriticMarkup::Review {
        options.critic_markup = CriticMarkup::Accept;
    }

    let mut seen = HashSet::new();
    let mut indexes = HashMap::new();
    let mut requirements = Vec::with_capacity(trace.requirements.len());
    for row in trace.requirements {
        if row.id.trim().is_empty() || !seen.insert(row.id.trim().to_owned()) {
            return Err(error(format!(
                "empty or duplicate requirement ID: {}",
                row.id
            )));
        }
        let mut check = |references: Vec<String>, extension| {
            references
                .into_iter()
                .map(|reference| {
                    let status = verify(&reference, extension, targets, &options, &mut indexes);
                    ReferenceCheck { reference, status }
                })
                .collect()
        };
        requirements.push(RequirementCheck {
            id: row.id,
            decisions: check(row.decisions, "md"),
            tests: check(row.tests, "feature"),
        });
    }
    Ok(requirements)
}

fn verify<'a>(
    reference: &str,
    extension: &str,
    targets: &'a BTreeMap<String, String>,
    options: &RenderOptions,
    indexes: &mut HashMap<&'a str, Option<HashSet<String>>>,
) -> ReferenceStatus {
    use ReferenceStatus::*;
    let Some((path, fragment)) = reference.split_once('#') else {
        return InvalidReference;
    };
    let Some(fragment) = decode_fragment(fragment) else {
        return InvalidReference;
    };
    let fragment = if extension == "feature" {
        fragment.strip_prefix('@').unwrap_or(&fragment)
    } else {
        &fragment
    };
    if fragment.is_empty()
        || fragment.chars().any(|c| c.is_control() || c == '#')
        || path.starts_with('/')
        || path.contains(['\\', ':', '?'])
        || path.chars().any(char::is_control)
        || !path.rsplit_once('.').is_some_and(|(stem, suffix)| {
            !stem.is_empty() && suffix.eq_ignore_ascii_case(extension)
        })
    {
        return InvalidReference;
    }
    let Some((key, text)) = targets.get_key_value(path) else {
        return Unchecked;
    };
    let index = indexes.entry(key).or_insert_with(|| {
        if text.len() > 1024 * 1024 {
            return None;
        }
        if extension == "feature" {
            scenario_tags(text)
        } else {
            let body = select_body(text, options).ok()?;
            let normalized = crate::myst::normalize(&body.text);
            let events: Vec<_> = crate::render::parser(&normalized.text)
                .into_offset_iter()
                .collect();
            let mut ids = HashSet::new();
            let mut pending_label: Option<String> = None;
            let mut i = 0usize;
            while i < events.len() {
                if let Some(label) =
                    crate::local_links::heading_label(&events[i..], &normalized.text)
                {
                    pending_label = Some(label.to_owned());
                    i += 3;
                    continue;
                }
                match &events[i].0 {
                    Event::Start(Tag::Heading { id, .. }) => {
                        if let Some(explicit) = id.as_ref().filter(|s| crate::render::valid_id(s)) {
                            ids.insert(explicit.as_ref().to_owned());
                        } else if let Some(label) = pending_label.take() {
                            ids.insert(label);
                        }
                        pending_label = None;
                    }
                    _ => {
                        pending_label = None;
                    }
                }
                i += 1;
            }
            Some(ids)
        }
    });
    match index {
        None => InvalidTarget,
        Some(ids) if ids.contains(fragment) => Found,
        Some(_) => MissingFragment,
    }
}

fn scenario_tags(source: &str) -> Option<HashSet<String>> {
    let feature =
        gherkin::Feature::parse(source.trim_start_matches('\u{feff}'), Default::default()).ok()?;
    let mut tags = HashSet::new();
    for (rule_tags, scenarios) in std::iter::once(([].as_slice(), &feature.scenarios)).chain(
        feature
            .rules
            .iter()
            .map(|rule| (rule.tags.as_slice(), &rule.scenarios)),
    ) {
        if !scenarios.is_empty() {
            tags.extend(feature.tags.iter().chain(rule_tags).cloned());
        }
        tags.extend(scenarios.iter().flat_map(|scenario| {
            scenario
                .tags
                .iter()
                .chain(scenario.examples.iter().flat_map(|ex| ex.tags.iter()))
                .cloned()
        }));
    }
    Some(tags)
}

fn decode_fragment(fragment: &str) -> Option<String> {
    let mut bytes = fragment.bytes();
    let mut decoded = Vec::with_capacity(fragment.len());
    let hex = |c: u8| char::from(c).to_digit(16).map(|n| n as u8);
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            decoded.push(hex(bytes.next()?)? * 16 + hex(bytes.next()?)?);
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8(decoded).ok()
}

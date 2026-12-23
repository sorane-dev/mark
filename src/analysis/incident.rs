// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    analysis::spec_extract::{ExtractedEntity, entity_anchor_id},
    fence::{attribute, nonempty_attr, validate_default_input},
    metadata::parse_json_or_yaml_value,
};

const MAX_EVENTS: usize = 256;
const MAX_LANES: usize = 4;
const MAX_DIAGRAM_EVENTS: usize = 16;

#[derive(Deserialize, Serialize)]
pub(crate) struct Event {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(alias = "datetime")]
    pub(crate) time: String,
    #[serde(alias = "message")]
    pub(crate) summary: String,
    #[serde(default)]
    pub(crate) system: String,
    #[serde(default, alias = "timestamp_desc")]
    pub(crate) phase: String,
    #[serde(default)]
    pub(crate) certainty: String,
    #[serde(default)]
    pub(crate) precision: String,
    #[serde(default)]
    pub(crate) evidence: String,
}

#[derive(Default, Deserialize, Serialize)]
pub(crate) struct Report {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) severity: String,
    #[serde(default)]
    pub(crate) status: String,
    #[serde(default)]
    pub(crate) commander: String,
    #[serde(default)]
    pub(crate) impact: String,
    #[serde(default)]
    pub(crate) root_cause: String,
    #[serde(default)]
    pub(crate) summary: String,
    #[serde(default)]
    pub(crate) actions: Vec<String>,
    pub(crate) events: Vec<Event>,
}

pub(crate) fn uses_events(attrs: &str) -> bool {
    attribute(attrs, "format").is_some() || diagram(attrs)
}

#[cfg(feature = "specifications")]
pub(crate) fn is_event_incident(source: &str, attrs: &str) -> bool {
    if uses_events(attrs) {
        return true;
    }
    let Ok((val, _)) =
        parse_json_or_yaml_value(source.strip_prefix('\u{feff}').unwrap_or(source), true)
    else {
        return false;
    };
    if let Some(arr) = val.as_array() {
        return !arr.is_empty()
            && arr.iter().all(|item| {
                item.as_object()
                    .is_some_and(|obj| obj.contains_key("time") || obj.contains_key("datetime"))
            });
    }
    val.as_object()
        .and_then(|obj| obj.get("events"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|arr| {
            !arr.is_empty()
                && arr.iter().all(|item| {
                    item.as_object()
                        .is_some_and(|obj| obj.contains_key("time") || obj.contains_key("datetime"))
                })
        })
}

pub(crate) fn diagram(attrs: &str) -> bool {
    matches!(
        attribute(attrs, "layout").as_deref(),
        Some("diagram" | "svg")
    )
}

pub(crate) fn parse(source: &str, attrs: &str) -> Result<(Report, &'static str), String> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    validate_default_input(source, attrs)?;
    let (mut report, source_lang): (Report, _) = match attribute(attrs, "format").as_deref() {
        None | Some("events") => {
            let (value, language) = parse_json_or_yaml_value(source, true)?;
            let report = if value.is_array() {
                Report {
                    events: serde_json::from_value(value).map_err(|e| e.to_string())?,
                    ..Default::default()
                }
            } else {
                serde_json::from_value(value).map_err(|e| e.to_string())?
            };
            (report, language)
        }
        Some("csv") | Some("jsonl") => {
            let mut events = Vec::new();
            let language = if attribute(attrs, "format").as_deref() == Some("csv") {
                let mut reader = csv::Reader::from_reader(source.as_bytes());
                for (index, row) in reader.deserialize::<Event>().enumerate() {
                    if index >= MAX_EVENTS {
                        return Err(format!("incident timeline exceeds {MAX_EVENTS} events"));
                    }
                    events.push(row.map_err(|e| format!("invalid incident CSV: {e}"))?);
                }
                "csv"
            } else {
                for (index, line) in source
                    .lines()
                    .enumerate()
                    .filter(|(_, line)| !line.trim().is_empty())
                {
                    if events.len() >= MAX_EVENTS {
                        return Err(format!("incident timeline exceeds {MAX_EVENTS} events"));
                    }
                    events.push(serde_json::from_str(line).map_err(|e| {
                        format!("invalid incident JSONL on line {}: {e}", index + 1)
                    })?);
                }
                "jsonl"
            };
            (
                Report {
                    events,
                    ..Default::default()
                },
                language,
            )
        }
        Some(_) => return Err("expected format=events, csv, or jsonl".into()),
    };

    if report.events.is_empty() || report.events.len() > MAX_EVENTS {
        return Err(format!("expected 1 to {MAX_EVENTS} incident events"));
    }
    if let Some(title) = nonempty_attr(attrs, "title") {
        report.title = title;
    }
    let mut anchors = HashSet::new();
    let mut timed = Vec::with_capacity(report.events.len());
    for (index, event) in report.events.into_iter().enumerate() {
        let timestamp = OffsetDateTime::parse(&event.time, &Rfc3339).map_err(|_| {
            format!(
                "incident event {} needs an RFC 3339 timestamp with offset",
                index + 1
            )
        })?;
        if event.summary.trim().is_empty() {
            return Err(format!("incident event {} needs a summary", index + 1));
        }
        if !event.id.is_empty() && !anchors.insert(entity_anchor_id("event", &event.id)) {
            return Err(format!(
                "duplicate incident event ID or anchor: {}",
                event.id
            ));
        }
        timed.push((timestamp, event));
    }
    if let Some(system) = nonempty_attr(attrs, "system") {
        timed.retain(|(_, event)| event.system == system);
    }
    if timed.is_empty() {
        return Err("no incident events match system=".into());
    }
    timed.sort_by_key(|(timestamp, _)| *timestamp);
    report.events = timed.into_iter().map(|(_, event)| event).collect();
    if diagram(attrs)
        && (report.events.len() > MAX_DIAGRAM_EVENTS
            || report
                .events
                .iter()
                .map(|event| &event.system)
                .collect::<HashSet<_>>()
                .len()
                > MAX_LANES)
    {
        return Err(format!(
            "incident diagram supports at most {MAX_LANES} systems and {MAX_DIAGRAM_EVENTS} events; use system=, split the events, or use layout=table"
        ));
    }
    Ok((report, source_lang))
}

pub(crate) fn entities(report: &Report, attrs: &str) -> Vec<ExtractedEntity> {
    let linkable = match attribute(attrs, "layout").as_deref() {
        None | Some("table" | "tree") => true,
        Some("diagram" | "svg") => attribute(attrs, "table").as_deref() == Some("true"),
        _ => false,
    };
    if !linkable {
        return Vec::new();
    }
    report
        .events
        .iter()
        .filter(|event| !event.id.is_empty())
        .map(|event| ExtractedEntity {
            kind: "event".into(),
            id: event.id.clone(),
            anchor: Some(entity_anchor_id("event", &event.id)),
            label: Some(event.summary.clone()),
            references: Vec::new(),
        })
        .collect()
}

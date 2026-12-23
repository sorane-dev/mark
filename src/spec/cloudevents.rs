// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeSet, HashSet},
    fmt::Write as _,
};

use serde_json::Value;

use crate::{disclosure::Layout, util::truncate_single_line};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, entries,
    findings_section, findings_summary_count, is_unsafe_uri_scheme, nonempty_attr, push_finding,
    push_section, repr, str_at, text_entry, value_with_lang,
};

const STANDARD_ATTRS: &[&str] = &[
    "id",
    "source",
    "specversion",
    "type",
    "datacontenttype",
    "dataschema",
    "subject",
    "time",
    "data",
    "data_base64",
];

struct CloudEventRow {
    id: String,
    event_type: String,
    source_uri: String,
    subject: String,
    time: String,
    content_type: String,
    payload: String,
}

struct ExtensionRow {
    event_id: String,
    name: String,
    value: String,
}

struct ParsedCloudEvents {
    title: String,
    spec_version: String,
    unique_types: usize,
    unique_sources: usize,
    events: Vec<CloudEventRow>,
    extensions: Vec<ExtensionRow>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (root, src_lang) = value_with_lang(source)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let type_filter = attribute(attrs, "type").map(|s| s.trim().to_ascii_lowercase());
    let subject_filter = attribute(attrs, "subject").map(|s| s.trim().to_ascii_lowercase());

    let parsed = parse_cloudevents(
        &root,
        type_filter.as_deref().filter(|s| !s.is_empty()),
        subject_filter.as_deref().filter(|s| !s.is_empty()),
        nonempty_attr(attrs, "title").as_deref(),
    )?;

    let view = spec_layout.view(&parsed.title, source, src_lang, "cloudevents");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let events_str = parsed.events.len().to_string();
    let types_str = parsed.unique_types.to_string();
    let sources_str = parsed.unique_sources.to_string();
    let findings_str = findings_summary_count(parsed.findings.len());

    let overview = [
        ("Spec Version", parsed.spec_version.as_str()),
        ("Events", events_str.as_str()),
        ("Unique Types", types_str.as_str()),
        ("Sources", sources_str.as_str()),
        ("Audit Findings", findings_str.as_str()),
    ];

    let mut sections = Vec::new();
    let event_entries: Vec<_> = parsed
        .events
        .iter()
        .map(|ev| {
            text_entry(
                &ev.id,
                [
                    ev.event_type.clone(),
                    ev.source_uri.clone(),
                    ev.subject.clone(),
                    ev.time.clone(),
                    ev.content_type.clone(),
                    ev.payload.clone(),
                ],
            )
        })
        .collect();
    push_section(
        &mut sections,
        "Events",
        &[
            "ID",
            "Type",
            "Source",
            "Subject",
            "Time",
            "Content Type",
            "Payload",
        ],
        event_entries,
    );

    let ext_entries: Vec<_> = parsed
        .extensions
        .iter()
        .map(|ext| text_entry(&ext.event_id, [ext.name.clone(), ext.value.clone()]))
        .collect();
    push_section(
        &mut sections,
        "Extensions",
        &["Event ID", "Extension", "Value"],
        ext_entries,
    );

    for sec in &mut sections {
        if sec.title == "Events" {
            super::attach_entry_ids(sec, "event");
        }
    }

    if let Some(sec) = findings_section("Audit Findings", "Event", &parsed.findings) {
        sections.push(sec);
    }

    Ok(view.render(&overview, &sections))
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let parsed = parse_cloudevents(&root, None, None, None).ok()?;
    let mut out = format!(
        "[CloudEvents {}] {} (events: {}, types: {})",
        parsed.spec_version,
        parsed.title,
        parsed.events.len(),
        parsed.unique_types
    );
    for ev in parsed.events.iter().take(40) {
        let subj = if ev.subject.is_empty() {
            String::new()
        } else {
            format!(" subject={}", ev.subject)
        };
        let _ = write!(
            out,
            "\n・ {} {} (source={}{subj})",
            ev.id, ev.event_type, ev.source_uri
        );
    }
    if !parsed.findings.is_empty() {
        let _ = write!(out, "\nFindings: {}", parsed.findings.len());
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let (root, _) = match value_with_lang(source) {
        Ok(v) => v,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let parsed = match parse_cloudevents(&root, None, None, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let entities = parsed
        .events
        .iter()
        .map(|ev| crate::analysis::spec_extract::ExtractedEntity {
            kind: "event".into(),
            id: ev.id.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "event", &ev.id,
            )),
            label: Some(ev.event_type.clone()),
            references: if ev.source_uri.trim().is_empty() {
                Vec::new()
            } else {
                vec![ev.source_uri.clone()]
            },
        })
        .collect();
    let findings = super::findings_to_extract(&parsed.findings);
    let data = serde_json::json!({
        "title": parsed.title,
        "spec_version": parsed.spec_version,
        "unique_types": parsed.unique_types,
        "unique_sources": parsed.unique_sources,
        "events": parsed.events.iter().map(|ev| serde_json::json!({
            "id": ev.id,
            "type": ev.event_type,
            "source": ev.source_uri,
            "subject": ev.subject,
            "time": ev.time,
            "datacontenttype": ev.content_type,
        })).collect::<Vec<_>>(),
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_cloudevents(
    root: &Value,
    type_filter: Option<&str>,
    subject_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedCloudEvents, String> {
    let raw_events: Vec<&Value> = match root {
        Value::Object(_) => vec![root],
        Value::Array(arr) if !arr.is_empty() => arr.iter().collect(),
        _ => return Err("expected a CloudEvents object or non-empty batch array".into()),
    };

    if raw_events.len() > MAX_SPEC_ROWS {
        return Err(format!("CloudEvents batch exceeds {MAX_SPEC_ROWS} events"));
    }

    let looks_valid = raw_events.iter().any(|ev| {
        ev.as_object().is_some_and(|m| {
            m.contains_key("specversion")
                || (m.contains_key("id") && m.contains_key("source") && m.contains_key("type"))
        })
    });
    if !looks_valid {
        return Err("expected CloudEvents object(s) with 'specversion' or id/source/type".into());
    }

    let mut seen_pairs: HashSet<(String, String)> = HashSet::new();
    let mut versions: BTreeSet<String> = BTreeSet::new();
    let mut unique_types: BTreeSet<String> = BTreeSet::new();
    let mut unique_sources: BTreeSet<String> = BTreeSet::new();
    let mut events = Vec::new();
    let mut extensions = Vec::new();
    let mut findings = Vec::new();

    for (idx, ev) in raw_events.iter().enumerate() {
        if !ev.is_object() {
            return Err(format!("CloudEvent #{} must be an object", idx + 1));
        }
        let id = str_at(ev, &["id"]);
        let src = str_at(ev, &["source"]);
        let spec_ver = str_at(ev, &["specversion"]);
        let ev_type = str_at(ev, &["type"]);
        let subject = str_at(ev, &["subject"]);
        let time = str_at(ev, &["time"]);
        let content_type = str_at(ev, &["datacontenttype"]);
        let dataschema = str_at(ev, &["dataschema"]);

        let label = if id.is_empty() {
            format!("event-{}", idx + 1)
        } else {
            id.to_owned()
        };

        for (attr_name, val) in [
            ("id", id),
            ("source", src),
            ("specversion", spec_ver),
            ("type", ev_type),
        ] {
            if val.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Missing required attribute",
                    format!("{label}.{attr_name}"),
                    format!("CloudEvent '{label}' omits required '{attr_name}' attribute"),
                );
            }
        }

        if !spec_ver.is_empty() {
            versions.insert(spec_ver.to_owned());
            if spec_ver != "1.0" {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Non-1.0 specversion",
                    format!("{label}.specversion"),
                    format!("Expected specversion '1.0', found '{spec_ver}'"),
                );
            }
        }

        if !id.is_empty() && !src.is_empty() && !seen_pairs.insert((src.to_owned(), id.to_owned()))
        {
            push_finding(
                &mut findings,
                Severity::High,
                "Duplicate event (source, id)",
                label.clone(),
                format!("Duplicate CloudEvent identity source='{src}', id='{id}'"),
            );
        }

        for (attr_name, uri) in [("source", src), ("dataschema", dataschema)] {
            if !uri.is_empty() && is_unsafe_uri_scheme(uri) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Unsafe URI",
                    format!("{label}.{attr_name}"),
                    format!("Disallowed URI scheme in CloudEvent '{attr_name}'"),
                );
            }
        }

        let has_data = ev.get("data").is_some_and(|v| !v.is_null());
        let has_b64 = ev.get("data_base64").is_some_and(|v| !v.is_null());
        if has_data && has_b64 {
            push_finding(
                &mut findings,
                Severity::High,
                "Conflicting data and data_base64",
                label.clone(),
                "CloudEvent must not contain both 'data' and 'data_base64'",
            );
        }

        let matches_type =
            type_filter.is_none_or(|want| ev_type.to_ascii_lowercase().contains(want));
        let matches_subj =
            subject_filter.is_none_or(|want| subject.to_ascii_lowercase().contains(want));

        for (k, v) in entries(ev) {
            if STANDARD_ATTRS.contains(&k) {
                continue;
            }
            if !is_valid_extension_name(k) {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Invalid extension attribute name",
                    format!("{label}.{k}"),
                    format!(
                        "Extension attribute '{k}' must contain only lowercase ASCII letters and digits"
                    ),
                );
            }
            if matches_type && matches_subj {
                if extensions.len() >= MAX_SPEC_ROWS {
                    return Err(format!(
                        "CloudEvents extensions exceed {MAX_SPEC_ROWS} entries"
                    ));
                }
                extensions.push(ExtensionRow {
                    event_id: label.clone(),
                    name: k.to_owned(),
                    value: truncate_single_line(&repr(v), 120),
                });
            }
        }

        if !matches_type || !matches_subj {
            continue;
        }

        if !ev_type.is_empty() {
            unique_types.insert(ev_type.to_owned());
        }
        if !src.is_empty() {
            unique_sources.insert(src.to_owned());
        }

        let payload = if let Some(b64) = ev.get("data_base64").and_then(Value::as_str) {
            format!("[base64: {} chars]", b64.trim().len())
        } else if let Some(data) = ev.get("data").filter(|v| !v.is_null()) {
            truncate_single_line(&repr(data), 120)
        } else {
            String::new()
        };

        events.push(CloudEventRow {
            id: label,
            event_type: ev_type.to_owned(),
            source_uri: src.to_owned(),
            subject: subject.to_owned(),
            time: time.to_owned(),
            content_type: content_type.to_owned(),
            payload,
        });
    }

    let spec_version = if versions.is_empty() {
        "unknown".into()
    } else {
        versions.into_iter().collect::<Vec<_>>().join(", ")
    };
    let auto_title = if events.len() == 1 && !events[0].event_type.is_empty() {
        format!("CloudEvent: {}", events[0].event_type)
    } else {
        format!("CloudEvents ({})", events.len())
    };
    let title = title_override
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .unwrap_or(auto_title);

    Ok(ParsedCloudEvents {
        title,
        spec_version,
        unique_types: unique_types.len(),
        unique_sources: unique_sources.len(),
        events,
        extensions,
        findings,
    })
}

fn is_valid_extension_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9'))
}

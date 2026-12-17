// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};

use super::{
    MAX_SPEC_ROWS, Rendered, attribute, collect_schema_properties, entries, items, join_nonempty,
    local_target, nonempty_attr, repr, schema_type, table, text, value_with_lang,
};

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let (root, source_lang) = value_with_lang(source)?;
    if !matches!(text(&root["asyncapi"]), "3.0.0" | "3.1.0") {
        return Err("expected an AsyncAPI 3.0 or 3.1 document".into());
    }
    let channels: Vec<_> = entries(&root["channels"]).collect();
    let requested_channel = attribute(attrs, "channel");
    let requested_operation = attribute(attrs, "operation");
    let matches_channel = |name: &str, channel: &Value| {
        requested_channel
            .as_ref()
            .is_none_or(|selector| selector == name || selector == text(&channel["address"]))
    };
    let mut operation_rows = Vec::new();
    let mut messages = Vec::new();
    let mut seen = HashSet::new();
    let mut active_channels = HashSet::new();
    for (id, operation) in entries(&root["operations"]) {
        if requested_operation
            .as_deref()
            .is_some_and(|selected| selected != id)
        {
            continue;
        }
        let target = local_target(operation, &root).unwrap_or(operation);
        let channel_source = &target["channel"];
        let channel = local_target(channel_source, &root).unwrap_or(channel_source);
        let linked_name = channels.iter().find_map(|(name, entry)| {
            local_target(entry, &root)
                .is_some_and(|candidate| std::ptr::eq(channel, candidate))
                .then_some(*name)
        });
        let channel_name = linked_name.unwrap_or_else(|| text(&channel_source["$ref"]));
        if !matches_channel(channel_name, channel) {
            continue;
        }
        let action = text(&target["action"]);
        if !matches!(action, "send" | "receive") && target.get("$ref").is_none() {
            return Err(format!("AsyncAPI operation {id} requires send or receive"));
        }
        if !channel_source.is_object() && target.get("$ref").is_none() {
            return Err(format!("AsyncAPI operation {id} requires a channel"));
        }
        if let Some(linked_name) = linked_name {
            active_channels.insert(linked_name);
        }
        if operation_rows.len() >= MAX_SPEC_ROWS {
            return Err("AsyncAPI preview exceeds 1024 operations".into());
        }
        let caption = channel_caption(channel_name, channel);
        operation_rows.push(vec![
            id.into(),
            action.into(),
            caption.clone(),
            first_text(&target["summary"], &target["description"]).into(),
            repr(&operation["$ref"]),
        ]);
        if let Some(operation_messages) = target["messages"].as_array() {
            for (index, message) in operation_messages.iter().enumerate() {
                let reference = text(&message["$ref"]);
                let name = entries(&channel["messages"])
                    .find_map(|(name, entry)| {
                        let item = local_target(message, &root)?;
                        let channel_item = local_target(entry, &root)?;
                        std::ptr::eq(item, channel_item).then_some(name)
                    })
                    .or_else(|| reference.rsplit_once('/').map(|(_, name)| name))
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("{id} #{}", index + 1));
                add_message(&mut messages, &mut seen, &caption, name, message, &root)?;
            }
        } else {
            for (name, message) in entries(&channel["messages"]) {
                add_message(
                    &mut messages,
                    &mut seen,
                    &caption,
                    name.into(),
                    message,
                    &root,
                )?;
            }
        }
    }
    if requested_operation.is_some() && operation_rows.is_empty() {
        return Err("no matching AsyncAPI operation".into());
    }

    let mut channel_rows = Vec::new();
    for (name, entry) in channels {
        let channel = local_target(entry, &root).unwrap_or(entry);
        if !matches_channel(name, channel)
            || (requested_operation.is_some() && !active_channels.contains(name))
        {
            continue;
        }
        if channel_rows.len() >= MAX_SPEC_ROWS {
            return Err("AsyncAPI preview exceeds 1024 channels".into());
        }
        let caption = channel_caption(name, channel);
        channel_rows.push(vec![
            name.into(),
            repr(&channel["address"]),
            first_text(&channel["summary"], &channel["description"]).into(),
            repr(&entry["$ref"]),
        ]);
        if requested_operation.is_none() {
            for (id, message) in entries(&channel["messages"]) {
                add_message(
                    &mut messages,
                    &mut seen,
                    &caption,
                    id.into(),
                    message,
                    &root,
                )?;
            }
        }
    }
    if channel_rows.is_empty() && operation_rows.is_empty() {
        return Err("no matching AsyncAPI channels or operations".into());
    }

    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| {
        root["info"]["title"]
            .as_str()
            .unwrap_or("AsyncAPI")
            .to_owned()
    });
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang,
        source_label: source_label_for_lang(source_lang),
        include_source,
    };
    if layout == Layout::Source {
        return Ok(render_source_only(&config));
    }

    let mut examples = Vec::new();
    let mut fields = Vec::new();
    let mut message_entries = Vec::new();
    for message in &messages {
        let mut msg_examples = Vec::new();
        for example in items(&message.data["examples"]) {
            if examples.len() + fields.len() >= 512 {
                return Err("AsyncAPI preview exceeds 512 example and schema rows".into());
            }
            let ex_name = first_text(&example["name"], &example["summary"]).to_owned();
            let ex_headers = repr(&example["headers"]);
            let ex_payload = repr(&example["payload"]);
            if layout == Layout::Tree {
                let label = if ex_name.is_empty() {
                    format!("Example {}", msg_examples.len() + 1)
                } else {
                    format!("Example: {ex_name}")
                };
                let value = join_nonempty(&[ex_headers.as_str(), ex_payload.as_str()], " | ");
                if !value.is_empty() {
                    msg_examples.push((label, value));
                }
            }
            examples.push(vec![message.name.clone(), ex_name, ex_headers, ex_payload]);
        }
        let mut msg_fields = Vec::new();
        for (part, schema) in [
            ("Payload", &message.data["payload"]),
            ("Headers", &message.data["headers"]),
        ] {
            let (_, schema) = schema_document(schema, &root);
            let remaining = 512usize.saturating_sub(examples.len() + fields.len());
            let props = collect_schema_properties(schema, &root, remaining)
                .map_err(|_| "AsyncAPI preview exceeds 512 example and schema rows".to_owned())?;
            for prop in props {
                if layout == Layout::Tree {
                    let req = if prop.required { "required" } else { "" };
                    let detail = join_nonempty(
                        &[
                            prop.schema_type.as_str(),
                            req,
                            prop.constraints.as_str(),
                            prop.description.as_str(),
                        ],
                        " · ",
                    );
                    msg_fields.push((format!("{part}: {}", prop.name), detail));
                }
                let desc = if prop.constraints.is_empty() {
                    prop.description
                } else if prop.description.is_empty() {
                    prop.constraints
                } else {
                    format!("{} · {}", prop.constraints, prop.description)
                };
                fields.push(vec![
                    message.name.clone(),
                    part.into(),
                    prop.name,
                    prop.schema_type,
                    if prop.required { "yes" } else { "" }.into(),
                    desc,
                ]);
            }
        }
        if layout == Layout::Tree {
            let summary = message_summary(message, &root);
            message_entries.push(Entry {
                name: message.name.clone(),
                cells: vec![
                    Cell::Text(summary.channel),
                    Cell::Text(summary.content_type),
                    Cell::Text(summary.payload),
                    Cell::Text(summary.headers),
                    Cell::Text(summary.description),
                    Cell::Text(summary.reference),
                    Cell::Fields {
                        values: msg_fields,
                        table_labels: false,
                    },
                    Cell::Fields {
                        values: msg_examples,
                        table_labels: false,
                    },
                ],
            });
        }
    }

    match layout {
        Layout::Source => unreachable!(),
        Layout::Table => {
            let mut html = String::new();
            if !operation_rows.is_empty() {
                html.push_str(&table(
                    &format!("{title} · Operations"),
                    &["Operation", "Action", "Channel", "Summary", "Reference"],
                    operation_rows,
                ));
            }
            if !channel_rows.is_empty() {
                html.push_str(&table(
                    &format!("{title} · Channels"),
                    &["Channel", "Address", "Summary", "Reference"],
                    channel_rows,
                ));
            }
            if !messages.is_empty() {
                html.push_str(&message_table(&messages, &root));
                if !fields.is_empty() {
                    html.push_str(&table(
                        "Message fields",
                        &[
                            "Message",
                            "Part",
                            "Field",
                            "Type",
                            "Required",
                            "Description",
                        ],
                        fields,
                    ));
                }
                if !examples.is_empty() {
                    html.push_str(&table(
                        "Message examples",
                        &["Message", "Example", "Headers", "Payload"],
                        examples,
                    ));
                }
            }
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let op_count = operation_rows.len().to_string();
            let chan_count = channel_rows.len().to_string();
            let msg_count = message_entries.len().to_string();
            let overview = [
                ("AsyncAPI", text(&root["asyncapi"])),
                ("Version", text(&root["info"]["version"])),
                ("Operations", op_count.as_str()),
                ("Channels", chan_count.as_str()),
                ("Messages", msg_count.as_str()),
            ];
            let mut sections = Vec::new();
            if !operation_rows.is_empty() {
                sections.push(Section {
                    title: "Operations".into(),
                    columns: vec![
                        "Operation".into(),
                        "Action".into(),
                        "Channel".into(),
                        "Summary".into(),
                        "Reference".into(),
                    ],
                    entries: rows_to_entries(operation_rows),
                });
            }
            if !channel_rows.is_empty() {
                sections.push(Section {
                    title: "Channels".into(),
                    columns: vec![
                        "Channel".into(),
                        "Address".into(),
                        "Summary".into(),
                        "Reference".into(),
                    ],
                    entries: rows_to_entries(channel_rows),
                });
            }
            if !message_entries.is_empty() {
                sections.push(Section {
                    title: "Messages".into(),
                    columns: vec![
                        "Message".into(),
                        "Channel".into(),
                        "Content type".into(),
                        "Payload".into(),
                        "Headers".into(),
                        "Description".into(),
                        "Reference".into(),
                        "Fields".into(),
                        "Examples".into(),
                    ],
                    entries: message_entries,
                });
            }
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn rows_to_entries(rows: Vec<Vec<String>>) -> Vec<Entry> {
    rows.into_iter()
        .map(|mut row| {
            let name = row.remove(0);
            Entry {
                name,
                cells: row.into_iter().map(Cell::Text).collect(),
            }
        })
        .collect()
}

struct MessageSummary {
    channel: String,
    content_type: String,
    payload: String,
    headers: String,
    description: String,
    reference: String,
}

fn message_summary(message: &Message<'_>, root: &Value) -> MessageSummary {
    let data = message.data;
    MessageSummary {
        channel: message.channel.clone(),
        content_type: first_text(&data["contentType"], &root["defaultContentType"]).into(),
        payload: format_schema_summary(&data["payload"], root),
        headers: format_schema_summary(&data["headers"], root),
        description: first_text(&data["summary"], &data["description"]).into(),
        reference: message.reference.into(),
    }
}

fn format_schema_summary(schema: &Value, root: &Value) -> String {
    let (format, doc) = schema_document(schema, root);
    let ty = schema_type(doc, root);
    if let Some(fmt) = format {
        format!("{fmt} {ty}").trim_end().into()
    } else {
        ty
    }
}

fn first_text<'a>(preferred: &'a Value, fallback: &'a Value) -> &'a str {
    preferred
        .as_str()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| text(fallback))
}

fn channel_caption(id: &str, channel: &Value) -> String {
    channel["address"]
        .as_str()
        .filter(|address| !address.is_empty())
        .unwrap_or(id)
        .to_owned()
}

struct Message<'a> {
    channel: String,
    name: String,
    reference: &'a str,
    data: &'a Value,
}

fn add_message<'a>(
    messages: &mut Vec<Message<'a>>,
    seen: &mut HashSet<(*const Value, String)>,
    channel: &str,
    name: String,
    entry: &'a Value,
    root: &'a Value,
) -> Result<(), String> {
    let data = local_target(entry, root).unwrap_or(entry);
    if seen.insert((std::ptr::from_ref(data), channel.into())) {
        if messages.len() >= 128 {
            return Err(
                "AsyncAPI preview exceeds 128 messages; select an operation or channel".into(),
            );
        }
        messages.push(Message {
            channel: channel.into(),
            name: data["name"].as_str().unwrap_or(&name).to_owned(),
            reference: text(&entry["$ref"]),
            data,
        });
    }
    Ok(())
}

fn schema_document<'a>(schema: &'a Value, root: &'a Value) -> (Option<&'a str>, &'a Value) {
    let resolved = local_target(schema, root).unwrap_or(schema);
    if resolved.get("schemaFormat").is_some() {
        (
            resolved["schemaFormat"].as_str(),
            resolved.get("schema").unwrap_or(&Value::Null),
        )
    } else {
        (None, schema)
    }
}

fn message_table(messages: &[Message<'_>], root: &Value) -> String {
    table(
        "Messages",
        &[
            "Channel",
            "Message",
            "Content type",
            "Payload",
            "Headers",
            "Description",
            "Reference",
        ],
        messages.iter().map(|message| {
            let summary = message_summary(message, root);
            vec![
                summary.channel,
                message.name.clone(),
                summary.content_type,
                summary.payload,
                summary.headers,
                summary.description,
                summary.reference,
            ]
        }),
    )
}

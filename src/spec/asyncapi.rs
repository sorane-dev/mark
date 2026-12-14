// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::Value;

use super::{
    MAX_SPEC_ROWS, Rendered, attribute, entries, items, local_target, nonempty_attr, repr,
    schema_type, table, text, value,
};

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let root = value(source)?;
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
        let mut examples = Vec::new();
        let mut fields = Vec::new();
        for message in &messages {
            for example in items(&message.data["examples"]) {
                if examples.len() + fields.len() >= 512 {
                    return Err("AsyncAPI preview exceeds 512 example and schema rows".into());
                }
                examples.push(vec![
                    message.name.clone(),
                    first_text(&example["name"], &example["summary"]).into(),
                    repr(&example["headers"]),
                    repr(&example["payload"]),
                ]);
            }
            for (part, schema) in [
                ("Payload", &message.data["payload"]),
                ("Headers", &message.data["headers"]),
            ] {
                let schema = schema_document(schema);
                let resolved = local_target(schema, &root).unwrap_or(schema);
                for (key, property) in entries(&resolved["properties"]) {
                    if examples.len() + fields.len() >= 512 {
                        return Err("AsyncAPI preview exceeds 512 example and schema rows".into());
                    }
                    fields.push(vec![
                        message.name.clone(),
                        part.into(),
                        key.into(),
                        schema_type(property, &root),
                        if items(&resolved["required"])
                            .any(|required| required.as_str() == Some(key))
                        {
                            "yes".into()
                        } else {
                            String::new()
                        },
                        repr(&property["description"]),
                    ]);
                }
            }
        }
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
    Ok(html)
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

fn schema_document(schema: &Value) -> &Value {
    if schema.get("schemaFormat").is_some() {
        &schema["schema"]
    } else {
        schema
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
            let data = message.data;
            let payload = &data["payload"];
            let schema = schema_type(schema_document(payload), root);
            vec![
                message.channel.clone(),
                message.name.clone(),
                first_text(&data["contentType"], &root["defaultContentType"]).into(),
                if let Some(format) = payload["schemaFormat"].as_str() {
                    format!("{format} {schema}").trim_end().into()
                } else {
                    schema
                },
                schema_type(&data["headers"], root),
                first_text(&data["summary"], &data["description"]).into(),
                message.reference.into(),
            ]
        }),
    )
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{borrow::Cow, collections::HashSet};

use serde_json::Value;

pub(super) use crate::disclosure::render_disclosure_view;
use crate::fence::{attribute, nonempty_attr, table};
use crate::metadata::parse_yaml;

mod amendment;
mod asyncapi;
mod catalog;
mod config;
mod cron;
mod csp;
mod cyclonedx;
mod decision;
mod devops;
mod dns;
mod dockerfile;
mod feed;
mod gherkin;
mod graphql;
mod har;
mod json_patch;
mod jwt;
mod k8s;
mod law;
mod metrics;
mod nginx;
mod openapi;
mod robots;
mod sarif;
mod sitemap;
mod spdx;
mod systemd;
mod table_schema;
mod tfplan;
pub(crate) mod traceability;
mod vex;

type Rendered = Result<String, String>;

const MAX_SPEC_ROWS: usize = 1_024;

pub(crate) fn render(language: &str, source: &str, attrs: &str) -> Rendered {
    match language {
        "openapi" => openapi::openapi(source, attrs),
        "json-schema" => openapi::json_schema(source, attrs),
        "gherkin" => gherkin::gherkin(source, attrs),
        "decision-table" => decision::decision_table(source, attrs),
        "dmn" => decision::dmn(source, attrs),
        "traceability" => traceability::traceability(source, attrs),
        "sql-ddl" => traceability::sql_ddl(source, attrs),
        "asyncapi" if attrs.split_whitespace().next() == Some("preview") => {
            asyncapi::render(source, attrs)
        }
        "cyclonedx" => cyclonedx::render(source, attrs),
        "table-schema" => table_schema::render(source, attrs),
        "sarif" => sarif::render(source, attrs),
        "spdx" => spdx::render(source, attrs),
        "vex" => vex::render(source, attrs),
        "har" => har::render(source, attrs, false),
        "http-exchange" => har::render(source, attrs, true),
        "jwt" => jwt::render_jwt(source, attrs),
        "jwks" => jwt::render_jwks(source, attrs),
        "cron" | "crontab" => cron::render(source, attrs),
        "dotenv" | "env" => config::render_dotenv(source, attrs),
        "ini" => config::render_ini(source, attrs),
        "properties" => config::render_properties(source, attrs),
        "prometheus" | "openmetrics" => metrics::render(source, attrs),
        "json-patch" => json_patch::render_json_patch(source, attrs),
        "json-merge-patch" => json_patch::render_merge_patch(source, attrs),
        "github-actions" => devops::render_github_actions(source, attrs),
        "docker-compose" => devops::render_docker_compose(source, attrs),
        "graphql" => graphql::render(source, attrs),
        "rss" | "atom" => feed::render(source, language, attrs),
        "amendment" | "law-diff" => amendment::render(source, attrs),
        "egov-law" | "law-provision" => law::render(source, language, attrs),
        "tfplan" | "terraform-plan" => tfplan::render(source, attrs),
        "k8s" | "kubernetes" => k8s::render(source, attrs),
        "csp" => csp::render(source, attrs),
        "dns" | "zonefile" => dns::render(source, attrs),
        "dockerfile" | "containerfile" => dockerfile::render(source, language, attrs),
        "systemd" | "systemd-unit" => systemd::render(source, attrs),
        "nginx" => nginx::render(source, attrs),
        "robots" | "robots-txt" => robots::render(source, attrs),
        "sitemap" => sitemap::render(source, attrs),
        _ => catalog::catalog(source, language, attrs),
    }
}

pub(crate) fn value_with_lang(source: &str) -> Result<(Value, &'static str), String> {
    if source.trim_start().starts_with(['{', '['])
        && let Ok(parsed) = serde_json::from_str(source)
    {
        return Ok((parsed, "json"));
    }
    parse_yaml(source)
        .map(|parsed| (parsed, "yaml"))
        .map_err(|error| error.to_string())
}

fn detect_source_lang(source: &str) -> &'static str {
    if source.trim_start().starts_with('{')
        && serde_json::from_str::<serde::de::IgnoredAny>(source).is_ok()
    {
        "json"
    } else {
        "yaml"
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn repr(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        _ => value.to_string(),
    }
}

fn literal_repr(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        _ => repr(value),
    }
}

fn entries(value: &Value) -> impl Iterator<Item = (&str, &Value)> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.as_str(), value))
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn local_target<'a>(mut current: &'a Value, root: &'a Value) -> Option<&'a Value> {
    let mut visited = [""; 16];
    let mut visited_len = 0usize;
    while let Some(reference) = current.get("$ref") {
        let reference = reference.as_str()?;
        if visited_len == 16 || visited[..visited_len].contains(&reference) {
            return None;
        }
        visited[visited_len] = reference;
        visited_len += 1;
        let pointer = decode_fragment(reference.strip_prefix('#')?)?;
        current = root.pointer(&pointer)?;
    }
    Some(current)
}

fn decode_fragment(fragment: &str) -> Option<Cow<'_, str>> {
    if !fragment.contains('%') {
        return Some(Cow::Borrowed(fragment));
    }
    let mut output = Vec::with_capacity(fragment.len());
    let mut input = fragment.bytes();
    while let Some(byte) = input.next() {
        let byte = if byte == b'%' {
            let high = char::from(input.next()?).to_digit(16)?;
            let low = char::from(input.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        };
        output.push(byte);
    }
    String::from_utf8(output).ok().map(Cow::Owned)
}

pub(crate) struct SchemaProperty {
    pub(crate) name: String,
    pub(crate) schema_type: String,
    pub(crate) required: bool,
    pub(crate) constraints: String,
    pub(crate) description: String,
}

pub(crate) fn join_nonempty(parts: &[&str], sep: &str) -> String {
    let mut out = String::new();
    for part in parts {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(sep);
        }
        out.push_str(trimmed);
    }
    out
}

pub(crate) fn schema_type(schema: &Value, root: &Value) -> String {
    let mut budget = 256usize;
    schema_type_depth(schema, root, 0, &mut Vec::new(), &mut budget)
}

fn schema_type_depth<'a>(
    schema: &'a Value,
    root: &'a Value,
    depth: usize,
    visited: &mut Vec<&'a str>,
    budget: &mut usize,
) -> String {
    if *budget == 0 {
        return "...".into();
    }
    *budget -= 1;
    if depth >= 8 {
        return repr(&schema["type"]);
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        if visited.contains(&reference) {
            return reference.to_owned();
        }
        if let Some(target) = local_target(schema, root) {
            visited.push(reference);
            let direct = direct_schema_type(schema, root, depth, visited, budget);
            let mut kind = if !direct.is_empty() {
                direct
            } else {
                schema_type_depth(target, root, depth + 1, visited, budget)
            };
            visited.pop();
            if schema["nullable"].as_bool() == Some(true)
                && !kind.is_empty()
                && !kind.split(" | ").any(|part| part == "null")
            {
                kind.push_str(" | null");
            }
            if !kind.is_empty() {
                return format!("{kind} ({reference})");
            }
        }
        return reference.to_owned();
    }
    direct_schema_type(schema, root, depth, visited, budget)
}

fn direct_schema_type<'a>(
    schema: &'a Value,
    root: &'a Value,
    depth: usize,
    visited: &mut Vec<&'a str>,
    budget: &mut usize,
) -> String {
    if *budget == 0 {
        return "...".into();
    }
    let mut base = match schema.get("type") {
        Some(Value::String(kind)) if kind == "array" => {
            format_array_type(schema, root, depth, visited, budget)
        }
        Some(Value::String(kind)) => {
            let fmt = text(&schema["format"]);
            if fmt.is_empty() {
                kind.clone()
            } else {
                format!("{kind} ({fmt})")
            }
        }
        Some(Value::Array(kinds)) => {
            let fmt = text(&schema["format"]);
            let non_null_count = kinds
                .iter()
                .filter_map(Value::as_str)
                .filter(|kind| *kind != "null")
                .count();
            kinds
                .iter()
                .filter_map(Value::as_str)
                .take(32)
                .map(|kind| {
                    if kind == "array" {
                        format_array_type(schema, root, depth + 1, visited, budget)
                    } else if kind != "null" && !fmt.is_empty() && non_null_count == 1 {
                        format!("{kind} ({fmt})")
                    } else {
                        kind.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join(" | ")
        }
        _ => {
            let mut combined =
                combinator_type(&schema["oneOf"], " | ", root, depth, visited, budget);
            if combined.is_empty() {
                combined = combinator_type(&schema["anyOf"], " | ", root, depth, visited, budget);
            }
            if combined.is_empty() {
                combined = combinator_type(&schema["allOf"], " & ", root, depth, visited, budget);
            }
            if !combined.is_empty() {
                combined
            } else if schema["items"].is_object() || schema["items"].is_array() {
                format_array_type(schema, root, depth, visited, budget)
            } else if schema["properties"].is_object()
                || schema
                    .get("additionalProperties")
                    .is_some_and(|value| !value.is_null() && *value != Value::Bool(false))
            {
                "object".into()
            } else if let Some(constant) = schema.get("const") {
                format!("const {}", literal_repr(constant))
            } else {
                String::new()
            }
        }
    };
    if schema["nullable"].as_bool() == Some(true)
        && !base.is_empty()
        && !base.split(" | ").any(|part| part == "null")
    {
        base.push_str(" | null");
    }
    base
}

fn format_array_type<'a>(
    schema: &'a Value,
    root: &'a Value,
    depth: usize,
    visited: &mut Vec<&'a str>,
    budget: &mut usize,
) -> String {
    if schema["items"].is_object() {
        let item = schema_type_depth(&schema["items"], root, depth + 1, visited, budget);
        if !item.is_empty() {
            return format!("array<{item}>");
        }
    } else if let Some(tuple_items) = schema["items"].as_array() {
        let mut parts = Vec::new();
        for item in tuple_items.iter().take(32) {
            if *budget == 0 {
                parts.push("...".into());
                break;
            }
            let formatted = schema_type_depth(item, root, depth + 1, visited, budget);
            if !formatted.is_empty() {
                parts.push(formatted);
            }
        }
        if !parts.is_empty() {
            return format!("array<[{}]>", parts.join(", "));
        }
    }
    "array".into()
}

fn combinator_type<'a>(
    variants: &'a Value,
    sep: &str,
    root: &'a Value,
    depth: usize,
    visited: &mut Vec<&'a str>,
    budget: &mut usize,
) -> String {
    let mut parts = Vec::new();
    for variant in items(variants).take(32) {
        if *budget == 0 {
            parts.push("...".into());
            break;
        }
        let formatted = schema_type_depth(variant, root, depth + 1, visited, budget);
        if !formatted.is_empty() {
            parts.push(formatted);
        }
    }
    parts.join(sep)
}

pub(crate) fn schema_constraints(schema: &Value, target: &Value) -> String {
    let attr = |key: &str| {
        schema
            .get(key)
            .filter(|value| !value.is_null())
            .or_else(|| target.get(key).filter(|value| !value.is_null()))
    };
    let raw_attr = |key: &str| schema.get(key).or_else(|| target.get(key));
    let mut parts = Vec::new();
    if let Some(variants) = attr("enum").and_then(Value::as_array)
        && !variants.is_empty()
    {
        let joined = variants
            .iter()
            .map(literal_repr)
            .collect::<Vec<_>>()
            .join(", ");
        parts.push(format!("enum: {joined}"));
    }
    if let Some(constant) = raw_attr("const") {
        parts.push(format!("const: {}", literal_repr(constant)));
    }
    if let Some(default_val) = raw_attr("default") {
        parts.push(format!("default: {}", literal_repr(default_val)));
    }
    if let Some(pattern) = attr("pattern").and_then(Value::as_str) {
        parts.push(format!("pattern: {pattern}"));
    }
    match (attr("minimum"), attr("exclusiveMinimum")) {
        (Some(min), Some(Value::Bool(true))) => parts.push(format!("> {}", repr(min))),
        (Some(min), Some(emin)) if !emin.is_boolean() => {
            parts.push(format!(">= {}", repr(min)));
            parts.push(format!("> {}", repr(emin)));
        }
        (None, Some(emin)) if !emin.is_boolean() => parts.push(format!("> {}", repr(emin))),
        (Some(min), _) => parts.push(format!(">= {}", repr(min))),
        _ => {}
    }
    match (attr("maximum"), attr("exclusiveMaximum")) {
        (Some(max), Some(Value::Bool(true))) => parts.push(format!("< {}", repr(max))),
        (Some(max), Some(emax)) if !emax.is_boolean() => {
            parts.push(format!("<= {}", repr(max)));
            parts.push(format!("< {}", repr(emax)));
        }
        (None, Some(emax)) if !emax.is_boolean() => parts.push(format!("< {}", repr(emax))),
        (Some(max), _) => parts.push(format!("<= {}", repr(max))),
        _ => {}
    }
    if let Some(multiple) = attr("multipleOf") {
        parts.push(format!("multipleOf: {}", repr(multiple)));
    }
    match (attr("minLength"), attr("maxLength")) {
        (Some(min), Some(max)) => parts.push(format!("len: {}..{}", repr(min), repr(max))),
        (Some(min), None) => parts.push(format!("minLength: {}", repr(min))),
        (None, Some(max)) => parts.push(format!("maxLength: {}", repr(max))),
        (None, None) => {}
    }
    match (attr("minItems"), attr("maxItems")) {
        (Some(min), Some(max)) => parts.push(format!("items: {}..{}", repr(min), repr(max))),
        (Some(min), None) => parts.push(format!("minItems: {}", repr(min))),
        (None, Some(max)) => parts.push(format!("maxItems: {}", repr(max))),
        (None, None) => {}
    }
    if attr("uniqueItems").and_then(Value::as_bool) == Some(true) {
        parts.push("uniqueItems".into());
    }
    if attr("readOnly").and_then(Value::as_bool) == Some(true) {
        parts.push("readOnly".into());
    }
    if attr("writeOnly").and_then(Value::as_bool) == Some(true) {
        parts.push("writeOnly".into());
    }
    if attr("deprecated").and_then(Value::as_bool) == Some(true) {
        parts.push("deprecated".into());
    }
    parts.join("; ")
}

pub(crate) fn collect_schema_properties(
    schema: &Value,
    root: &Value,
    limit: usize,
) -> Result<Vec<SchemaProperty>, String> {
    let mut visited = Vec::new();
    let mut out = Vec::new();
    collect_object_properties(schema, "", 0, root, &mut visited, &mut out, limit)?;
    Ok(out)
}

fn collect_object_properties<'a>(
    schema: &'a Value,
    prefix: &str,
    depth: usize,
    root: &'a Value,
    visited: &mut Vec<&'a str>,
    out: &mut Vec<SchemaProperty>,
    limit: usize,
) -> Result<(), String> {
    let saved_visited_len = visited.len();
    let mut layers = Vec::new();
    let mut required = HashSet::new();
    collect_level_layers(schema, root, visited, &mut layers, &mut required);
    let result = (|| {
        let mut seen: Option<HashSet<&'a str>> = (layers.len() > 1).then(HashSet::new);
        for layer in layers {
            for (name, property) in entries(&layer["properties"]) {
                if let Some(ref mut seen_set) = seen
                    && !seen_set.insert(name)
                {
                    continue;
                }
                if out.len() >= limit {
                    return Err(format!("schema exceeds {limit} properties"));
                }
                let full_name = if prefix.is_empty() {
                    name.to_owned()
                } else {
                    format!("{prefix}.{name}")
                };
                let target = local_target(property, root).unwrap_or(property);
                out.push(SchemaProperty {
                    name: full_name.clone(),
                    schema_type: schema_type(property, root),
                    required: required.contains(name),
                    constraints: schema_constraints(property, target),
                    description: repr(
                        property
                            .get("description")
                            .filter(|value| !value.is_null())
                            .unwrap_or(&target["description"]),
                    ),
                });
                if depth + 1 < 6 {
                    descend_property(
                        property,
                        target,
                        &full_name,
                        depth + 1,
                        root,
                        visited,
                        out,
                        limit,
                    )?;
                }
            }
        }
        Ok(())
    })();
    visited.truncate(saved_visited_len);
    result
}

fn collect_level_layers<'a>(
    schema: &'a Value,
    root: &'a Value,
    visited: &mut Vec<&'a str>,
    layers: &mut Vec<&'a Value>,
    required: &mut HashSet<&'a str>,
) {
    layers.push(schema);
    required.extend(items(&schema["required"]).filter_map(Value::as_str));
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str)
        && !visited.contains(&reference)
        && visited.len() < 32
        && let Some(fragment) = reference.strip_prefix('#')
        && let Some(pointer) = decode_fragment(fragment)
        && let Some(target) = root.pointer(&pointer)
    {
        visited.push(reference);
        collect_level_layers(target, root, visited, layers, required);
    }
    for branch in items(&schema["allOf"]) {
        collect_level_layers(branch, root, visited, layers, required);
    }
}

#[allow(clippy::too_many_arguments)]
fn descend_property<'a>(
    property: &'a Value,
    target: &'a Value,
    prefix: &str,
    depth: usize,
    root: &'a Value,
    visited: &mut Vec<&'a str>,
    out: &mut Vec<SchemaProperty>,
    limit: usize,
) -> Result<(), String> {
    collect_object_properties(property, prefix, depth, root, visited, out, limit)?;
    if let Some(items_schema) = property
        .get("items")
        .filter(|value| value.is_object())
        .or_else(|| target.get("items").filter(|value| value.is_object()))
    {
        let prop_ref = property.get("$ref").and_then(Value::as_str);
        if prop_ref.is_some_and(|reference| visited.contains(&reference)) {
            return Ok(());
        }
        let saved_visited_len = visited.len();
        if let Some(reference) = prop_ref {
            visited.push(reference);
        }
        let items_prefix = format!("{prefix}[]");
        let result = collect_object_properties(
            items_schema,
            &items_prefix,
            depth,
            root,
            visited,
            out,
            limit,
        );
        visited.truncate(saved_visited_len);
        return result;
    }
    Ok(())
}

pub(super) use crate::util::{civil_from_days, days_from_civil};

pub(super) fn format_utc_epoch(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02} UTC")
}

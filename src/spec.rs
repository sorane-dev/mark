// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::Value;

pub(super) use crate::disclosure::{Cell, Entry, Layout, Section};
use crate::disclosure::{
    RenderConfig, append_source_disclosure, parse_include_source, parse_layout,
    render_disclosure_view, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::uint_attr;
pub(super) use crate::fence::{attribute, nonempty_attr, table, table_with_ids};

mod a2a_card;
mod aibom;
mod akoma_ntoso;
mod amendment;
mod api_ext;
mod arazzo;
mod asyncapi;
mod aws_iam;
mod bilingual;
mod catalog;
mod cddl;
mod cloudevents;
mod config;
mod cose;
mod cron;
mod csaf;
mod csp;
mod csvw;
mod cyclonedx;
pub(crate) mod decision;
mod devops;
mod diagram_util;
mod dns;
mod dockerfile;
mod feed;
#[cfg(feature = "spec-bdd")]
mod gherkin;
mod gitlab_ci;
mod gov_blocks;
mod graphql;
mod har;
mod identity;
mod incident;
mod infra_diagrams;
mod json_ld;
mod json_patch;
mod jwt;
mod k8s;
pub(crate) mod law;
mod mcp_tools;
mod metrics;
mod net_config;
mod nginx;
mod observability;
mod openapi;
mod openslo;
mod oscal;
mod osv;
mod policy_code;
mod robots;
mod sarif;
mod security_txt;
mod sigma;
mod sitemap;
mod slsa;
mod spdx;
mod spec_blocks;
mod stix;
mod systemd;
mod table_schema;
mod tfplan;
pub(crate) mod traceability;
mod vex;
mod vpat;
mod x509;

type Rendered = Result<String, String>;

const MAX_SPEC_ROWS: usize = 1_024;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Severity {
    Info,
    Medium,
    High,
}

impl Severity {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

pub(super) struct AuditFinding {
    pub(super) title: String,
    pub(super) severity: Severity,
    pub(super) subject: String,
    pub(super) detail: String,
}

pub(super) fn findings_section<'a>(
    title: &str,
    subject_column: &str,
    findings: impl IntoIterator<Item = &'a AuditFinding>,
) -> Option<Section> {
    let entries: Vec<Entry> = findings
        .into_iter()
        .map(|finding| Entry {
            name: finding.title.clone(),
            cells: vec![
                Cell::Text(finding.severity.label().into()),
                Cell::Text(finding.subject.clone()),
                Cell::Text(finding.detail.clone()),
            ],
        })
        .collect();
    (!entries.is_empty()).then(|| {
        Section::new(
            title,
            &["Finding", "Severity", subject_column, "Detail"],
            entries,
        )
    })
}

pub(super) fn findings_summary_count(count: usize) -> String {
    if count == 0 {
        String::new()
    } else {
        format!("{count} issues")
    }
}

#[derive(Clone, Copy)]
pub(super) struct SpecLayout {
    pub(super) layout: Layout,
    pub(super) include_source: bool,
}

impl SpecLayout {
    pub(super) fn parse(attrs: &str, default: Layout, json_alias: bool) -> Result<Self, String> {
        Ok(Self {
            layout: parse_layout(attrs, default, json_alias)?,
            include_source: parse_include_source(attrs)?,
        })
    }

    pub(super) fn view<'a>(
        self,
        title: &'a str,
        source: &'a str,
        source_lang: &'a str,
        source_label_lang: &str,
    ) -> SpecView<'a> {
        SpecView {
            layout: self.layout,
            config: RenderConfig {
                prefix: "spec",
                title,
                source,
                source_lang,
                source_label: source_label_for_lang(source_label_lang),
                include_source: self.include_source,
            },
        }
    }
}

pub(super) struct SpecView<'a> {
    pub(super) layout: Layout,
    pub(super) config: RenderConfig<'a>,
}

impl<'a> SpecView<'a> {
    pub(super) fn with_prefix(mut self, prefix: &'a str) -> Self {
        self.config.prefix = prefix;
        self
    }

    pub(super) fn is_source(&self) -> bool {
        self.layout == Layout::Source
    }

    pub(super) fn render_source(&self) -> String {
        render_source_only(&self.config)
    }

    pub(super) fn render_tree(&self, overview: &[(&str, &str)], sections: &[Section]) -> String {
        render_tree(&self.config, overview, sections)
    }

    pub(super) fn render(&self, overview: &[(&str, &str)], sections: &[Section]) -> String {
        render_disclosure_view(self.layout, &self.config, overview, sections)
    }

    pub(super) fn render_with_table<FTab, FTree>(
        &self,
        render_table: FTab,
        render_tree_view: FTree,
    ) -> Rendered
    where
        FTab: FnOnce(&mut String) -> Result<(), String>,
        FTree: FnOnce() -> Rendered,
    {
        match self.layout {
            Layout::Source => Ok(render_source_only(&self.config)),
            Layout::Table => {
                let mut html = String::new();
                render_table(&mut html)?;
                if self.config.include_source {
                    append_source_disclosure(&mut html, &self.config);
                }
                Ok(html)
            }
            Layout::Tree => render_tree_view(),
        }
    }
}

pub(super) fn bool_attr(attrs: &str, name: &str, default: bool) -> Result<bool, String> {
    match attribute(attrs, name).as_deref() {
        None => Ok(default),
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(_) => Err(format!("expected {name}=true or false")),
    }
}

pub(super) fn usize_attr(
    attrs: &str,
    name: &str,
    default: usize,
    min: usize,
    max: usize,
    label: &str,
) -> Result<usize, String> {
    uint_attr(attrs, name, default as u32, min as u32, max as u32, || {
        format!("expected {label} between {min} and {max}")
    })
    .map(|value| value as usize)
}

pub(super) fn push_section(
    sections: &mut Vec<Section>,
    title: impl Into<String>,
    columns: &[&str],
    entries: Vec<Entry>,
) {
    if !entries.is_empty() {
        sections.push(Section::new(title, columns, entries));
    }
}

pub(super) fn attach_entry_ids(section: &mut Section, kind: &str) {
    section.entry_ids = section
        .entries
        .iter()
        .map(|entry| {
            let id = entry.name.trim();
            (!id.is_empty() && id != "(unknown)")
                .then(|| crate::analysis::spec_extract::entity_anchor_id(kind, id))
        })
        .collect();
}

pub(super) fn nonempty_str(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

pub(super) fn is_unpinned_image(image: &str) -> bool {
    let image = image.trim();
    if image
        .split_once("@sha256:")
        .is_some_and(|(_, d)| !d.is_empty())
    {
        return false;
    }
    let last_segment = image.rsplit('/').next().unwrap_or(image);
    match last_segment.split_once(':') {
        None => true,
        Some((_, tag)) => tag.is_empty() || tag.eq_ignore_ascii_case("latest"),
    }
}

mod dispatch;
#[cfg(test)]
use dispatch::SPEC_HANDLERS;
use dispatch::{ExtractMode, find_handler};

pub(crate) fn render(
    language: &str,
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Rendered {
    if let Some(handler) = find_handler(language)
        && handler.is_active(source, attrs)
    {
        return (handler.render)(source, language, attrs, theme);
    }
    catalog::catalog(source, language, attrs)
}

pub(crate) fn render_svg_only(
    language: &str,
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<Option<String>, String> {
    match find_handler(language).and_then(|h| h.render_svg) {
        Some(render_svg) => render_svg(source, attrs, theme),
        None => Ok(None),
    }
}

pub(crate) fn expand_plain_text(lang: &str, source: &str) -> Option<String> {
    find_handler(lang)
        .and_then(|h| h.summarize)
        .and_then(|summarize| summarize(source))
}

fn append_fence_inlines_text(inlines: &[crate::FenceInline], out: &mut String) {
    use crate::FenceInline;
    for inline in inlines {
        match inline {
            FenceInline::Text { text } | FenceInline::Code { text } => out.push_str(text),
            FenceInline::Math { tex, .. } => out.push_str(tex),
            FenceInline::Ruby { base, ruby } => {
                out.push_str(base);
                if !ruby.is_empty() {
                    out.push('(');
                    out.push_str(ruby);
                    out.push(')');
                }
            }
            FenceInline::Strong { children }
            | FenceInline::Emphasis { children }
            | FenceInline::Underline { children }
            | FenceInline::Superscript { children }
            | FenceInline::Subscript { children }
            | FenceInline::Ins { children }
            | FenceInline::Del { children }
            | FenceInline::Link { children, .. }
            | FenceInline::Anchor { children, .. } => append_fence_inlines_text(children, out),
            FenceInline::LineBreak => out.push(' '),
        }
    }
}

fn append_fence_blocks_plain_text(blocks: &[crate::FenceBlock], out: &mut String) {
    use crate::FenceBlock;
    use std::fmt::Write as _;

    for block in blocks {
        match block {
            FenceBlock::Heading { text, .. } => {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    let _ = write!(out, "[{trimmed}]");
                }
            }
            FenceBlock::Paragraph { text, .. } => {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(trimmed);
                }
            }
            FenceBlock::Table {
                caption,
                headers,
                rows,
            } => {
                if let Some(cap) = caption.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    let _ = write!(out, "[{cap}]");
                }
                let header_labels: Vec<&str> = headers.iter().map(|c| c.text.trim()).collect();
                for row in rows {
                    let mut parts = Vec::with_capacity(row.len());
                    for (idx, cell) in row.iter().enumerate() {
                        let val = cell.text.trim();
                        if val.is_empty() {
                            continue;
                        }
                        if let Some(&col) = header_labels.get(idx)
                            && !col.is_empty()
                        {
                            parts.push(format!("{col}: {val}"));
                        } else {
                            parts.push(val.to_owned());
                        }
                    }
                    if !parts.is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        let _ = write!(out, "- {}", parts.join(" | "));
                    }
                }
            }
            FenceBlock::List { items, .. } => {
                for item in items {
                    let mut line = String::new();
                    append_fence_inlines_text(item, &mut line);
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        let _ = write!(out, "- {trimmed}");
                    }
                }
            }
            FenceBlock::Callout { title, blocks, .. } => {
                if let Some(t) = title.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    let _ = write!(out, "[{t}]");
                }
                append_fence_blocks_plain_text(blocks, out);
            }
            // Deliberately omit raw Code / Svg / Chart blocks so source disclosures
            // never bypass secret masking in AI Markdown or RAG chunk text.
            FenceBlock::Code { .. } | FenceBlock::Svg { .. } | FenceBlock::Chart(_) => {}
        }
    }
}

pub(super) fn summarize_masked_view(rendered: Rendered) -> Option<String> {
    let html = rendered.ok()?;
    let blocks = crate::fence_blocks::html_to_blocks(&html);
    let mut out = String::new();
    append_fence_blocks_plain_text(&blocks, &mut out);
    (!out.trim().is_empty()).then_some(out)
}

pub(super) fn findings_to_extract(
    findings: &[AuditFinding],
) -> Vec<crate::analysis::spec_extract::ExtractedFinding> {
    findings
        .iter()
        .map(|f| crate::analysis::spec_extract::ExtractedFinding {
            severity: f.severity.label().to_ascii_lowercase(),
            title: f.title.clone(),
            subject: f.subject.clone(),
            detail: f.detail.clone(),
        })
        .collect()
}

pub(super) fn sections_to_json(overview: &[(&str, String)], sections: &[Section]) -> Value {
    use serde_json::Map;

    let mut ov = Map::new();
    for (k, v) in overview {
        if !v.trim().is_empty() {
            ov.insert((*k).to_owned(), Value::String(v.clone()));
        }
    }

    let mut sec_map = Map::new();
    for sec in sections {
        let mut items = Vec::with_capacity(sec.entries.len());
        for entry in &sec.entries {
            let mut row = Map::new();
            let first_col = sec.columns.first().map(String::as_str).unwrap_or("Name");
            row.insert(first_col.to_owned(), Value::String(entry.name.clone()));
            for (idx, cell) in entry.cells.iter().enumerate() {
                let col_name = sec
                    .columns
                    .get(idx + 1)
                    .map(String::as_str)
                    .unwrap_or("Value");
                let cell_val = match cell {
                    Cell::Text(t) => Value::String(t.clone()),
                    Cell::Fields { values, .. } => {
                        let mut fields = Map::new();
                        for (fk, fv) in values {
                            fields.insert(fk.clone(), Value::String(fv.clone()));
                        }
                        Value::Object(fields)
                    }
                };
                row.insert(col_name.to_owned(), cell_val);
            }
            items.push(Value::Object(row));
        }
        sec_map.insert(sec.title.clone(), Value::Array(items));
    }

    serde_json::json!({
        "overview": Value::Object(ov),
        "sections": Value::Object(sec_map),
    })
}

pub(crate) fn extract_spec_block(
    canonical: &str,
    attrs: &str,
    source: &str,
) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let Some(handler) = find_handler(canonical) else {
        return catalog::extract(source, canonical);
    };
    if !handler.is_active(source, attrs) {
        return catalog::extract(source, canonical);
    }
    match handler.extract {
        ExtractMode::Custom(extract) => extract(source, attrs),
        ExtractMode::AsyncApiPreview => {
            if let Err(err) = asyncapi::render(source, attrs) {
                return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err);
            }
            match value_with_lang(source) {
                Ok((val, _)) => {
                    let title = val
                        .get("info")
                        .and_then(|i| i.get("title"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    crate::analysis::spec_extract::SpecBlockExtraction::ok(
                        title,
                        Vec::new(),
                        Vec::new(),
                        val,
                    )
                }
                Err(err) => crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
            }
        }
        ExtractMode::ValidatedJsonOrYaml => {
            if let Err(err) = (handler.render)(source, canonical, attrs, None) {
                return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err);
            }
            match value_with_lang(source) {
                Ok((val, _)) => {
                    let title = val
                        .get("title")
                        .or_else(|| val.get("name"))
                        .or_else(|| val.get("metadata").and_then(|m| m.get("name")))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    crate::analysis::spec_extract::SpecBlockExtraction::ok(
                        title,
                        Vec::new(),
                        Vec::new(),
                        val,
                    )
                }
                Err(_) => crate::analysis::spec_extract::SpecBlockExtraction::ok(
                    None,
                    Vec::new(),
                    Vec::new(),
                    serde_json::json!({ "source": source, "valid": true }),
                ),
            }
        }
        ExtractMode::ValidatedSourceOnly => {
            match (handler.render)(source, canonical, attrs, None) {
                Ok(_) => crate::analysis::spec_extract::SpecBlockExtraction::ok(
                    None,
                    Vec::new(),
                    Vec::new(),
                    serde_json::json!({ "source": source, "valid": true }),
                ),
                Err(err) => crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
            }
        }
    }
}

pub(crate) fn value_with_lang(source: &str) -> Result<(Value, &'static str), String> {
    crate::metadata::parse_json_or_yaml_value(source, true)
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
        let pointer = crate::util::percent_decode_strict(reference.strip_prefix('#')?)?;
        current = root.pointer(&pointer)?;
    }
    Some(current)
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
        && let Some(pointer) = crate::util::percent_decode_strict(fragment)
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

pub(super) fn str_at<'a>(mut val: &'a Value, path: &[&str]) -> &'a str {
    for &key in path {
        let Some(next) = val.get(key) else {
            return "";
        };
        val = next;
    }
    val.as_str().map(str::trim).unwrap_or("")
}

pub(super) fn value_field_str<'a>(val: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|k| {
            val.get(*k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("")
}

pub(super) fn redact_source_secrets<'a>(
    source: &'a str,
    secrets: &[String],
    any_redacted: bool,
) -> std::borrow::Cow<'a, str> {
    if !any_redacted && secrets.is_empty() {
        return std::borrow::Cow::Borrowed(source);
    }
    let mut needles: Vec<&str> = secrets
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "<redacted>" && !s.starts_with('$'))
        .collect();
    needles.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    needles.dedup();
    let mut out = source.to_owned();
    let mut replaced = false;
    for needle in needles {
        if out.contains(needle) {
            out = out.replace(needle, "<redacted>");
            replaced = true;
        }
    }
    if !replaced && any_redacted {
        return std::borrow::Cow::Borrowed(
            "<redacted: sensitive values masked (pass mask=false to inspect raw source)>",
        );
    }
    std::borrow::Cow::Owned(out)
}

pub(super) fn map_str(map: &serde_json::Map<String, Value>, key: &str) -> String {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

pub(super) fn value_str_list(val: Option<&Value>) -> Vec<String> {
    match val {
        Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_owned()],
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn or_dash(s: &str) -> String {
    if s.is_empty() {
        "—".into()
    } else {
        s.to_owned()
    }
}

pub(super) fn join_or_dash(items: &[String]) -> String {
    if items.is_empty() {
        "—".into()
    } else {
        items.join(", ")
    }
}

pub(super) fn array_at<'a>(mut val: &'a Value, path: &[&str]) -> &'a [Value] {
    for &key in path {
        let Some(next) = val.get(key) else {
            return &[];
        };
        val = next;
    }
    val.as_array().map(Vec::as_slice).unwrap_or(&[])
}

pub(super) fn first_nonempty<'a>(candidates: &[&'a str]) -> &'a str {
    candidates
        .iter()
        .copied()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("")
}

pub(super) fn format_digest_map(val: &Value) -> String {
    let mut pairs: Vec<(&str, String)> = entries(val)
        .filter_map(|(alg, digest)| {
            let alg = alg.trim();
            let raw = digest.as_str()?.trim();
            if alg.is_empty() || raw.is_empty() {
                return None;
            }
            let shown = if raw.chars().count() > 16 {
                let mut prefix: String = raw.chars().take(12).collect();
                prefix.push('…');
                prefix
            } else {
                raw.to_owned()
            };
            Some((alg, shown))
        })
        .collect();
    pairs.sort_unstable_by_key(|(alg, _)| *alg);
    pairs
        .into_iter()
        .map(|(alg, d)| format!("{alg}:{d}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn push_finding(
    findings: &mut Vec<AuditFinding>,
    severity: Severity,
    title: impl Into<String>,
    subject: impl Into<String>,
    detail: impl Into<String>,
) {
    findings.push(AuditFinding {
        title: title.into(),
        severity,
        subject: subject.into(),
        detail: detail.into(),
    });
}

pub(super) fn text_entry(
    name: impl Into<String>,
    cells: impl IntoIterator<Item = String>,
) -> Entry {
    Entry {
        name: name.into(),
        cells: cells.into_iter().map(Cell::Text).collect(),
    }
}

pub(super) fn is_unsafe_uri_scheme(uri: &str) -> bool {
    let trimmed = uri.trim();
    let Some((scheme, _)) = trimmed.split_once(':') else {
        return false;
    };
    let scheme = scheme.trim();
    scheme.eq_ignore_ascii_case("javascript")
        || scheme.eq_ignore_ascii_case("vbscript")
        || scheme.eq_ignore_ascii_case("data")
}

pub(super) fn lang_map_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_owned(),
        Value::Array(arr) => arr
            .iter()
            .map(lang_map_text)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(map) => {
            if let Some(val) = map.get("@value") {
                let text = repr(val);
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    return String::new();
                }
                if let Some(lang) = map.get("@language").and_then(Value::as_str).map(str::trim)
                    && !lang.is_empty()
                {
                    return format!("{trimmed} ({lang})");
                }
                if let Some(ty) = map.get("@type").and_then(Value::as_str).map(str::trim)
                    && !ty.is_empty()
                {
                    return format!("{trimmed} ({ty})");
                }
                return trimmed.to_owned();
            }
            if map.len() == 1
                && let Some((k, v)) = map.iter().next()
                && (k == "und" || k == "@none")
            {
                return lang_map_text(v);
            }
            map.iter()
                .filter_map(|(k, v)| {
                    let rendered = lang_map_text(v);
                    if rendered.is_empty() {
                        None
                    } else if k == "und" || k == "@none" {
                        Some(rendered)
                    } else {
                        Some(format!("{k}: {rendered}"))
                    }
                })
                .collect::<Vec<_>>()
                .join("; ")
        }
        _ => repr(value),
    }
}

pub(super) fn parse_yaml_or_json_docs(
    source: &str,
    max_docs: usize,
) -> Result<(Vec<Value>, &'static str), String> {
    if source.trim_start().starts_with(['{', '['])
        && let Ok(parsed) = serde_json::from_str::<Value>(source)
    {
        let docs = match parsed {
            Value::Array(arr) => arr,
            Value::Null => Vec::new(),
            other => vec![other],
        };
        return Ok((docs, "json"));
    }
    let docs = crate::metadata::parse_yaml_documents::<Value>(source, max_docs)
        .map_err(|error| error.to_string())?;
    Ok((docs, "yaml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_handlers_have_unique_names_and_are_registered() {
        let mut seen = HashSet::new();
        for handler in SPEC_HANDLERS {
            assert!(
                seen.insert(handler.canonical),
                "duplicate canonical in SPEC_HANDLERS: {}",
                handler.canonical
            );
            assert!(
                crate::fence::is_registered_fence(handler.canonical, "")
                    || crate::fence::is_registered_fence(handler.canonical, "preview"),
                "SPEC_HANDLERS canonical not registered in fence registry: {}",
                handler.canonical
            );
            for &alias in handler.aliases {
                assert!(
                    seen.insert(alias),
                    "duplicate alias in SPEC_HANDLERS: {alias}"
                );
                assert!(
                    crate::fence::is_registered_fence(alias, "")
                        || crate::fence::is_registered_fence(alias, "preview"),
                    "SPEC_HANDLERS alias not registered in fence registry: {alias}"
                );
            }
        }
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashMap},
    error::Error,
    fmt::{self, Write as _},
};

use serde::Serialize;
use serde_json::{Value, value::RawValue};

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::nonempty_attr;
use crate::inline::escape;
use crate::metadata::{MetadataFormat, parse_metadata, parse_yaml};

const MAX_SOURCE_BYTES: usize = 1 << 20;
const MAX_HTML_BYTES: usize = 2 << 20;
const MAX_FIELDS: usize = 1_000;
const MAX_DEPTH: usize = 32;

/// Structured text syntaxes supported by the read-only HTML preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum PreviewFormat {
    Json,
    Jsonl,
    Yaml,
    Toml,
    Csv,
    Tsv,
    Xml,
}

impl PreviewFormat {
    /// Look up a lower-case format name for a CLI argument or Markdown fence.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "json" => Self::Json,
            "jsonl" | "ndjson" => Self::Jsonl,
            "yaml" | "yml" => Self::Yaml,
            "toml" => Self::Toml,
            "csv" => Self::Csv,
            "tsv" | "tab" => Self::Tsv,
            "xml" => Self::Xml,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Jsonl => "jsonl",
            Self::Yaml => "yaml",
            Self::Toml => "toml",
            Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Xml => "xml",
        }
    }

    fn display_name(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Jsonl => "JSONL",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
            Self::Csv => "CSV",
            Self::Tsv => "TSV",
            Self::Xml => "XML",
        }
    }
}

/// An HTML table containing the preview of a UTF-8 data document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StructuredPreview {
    pub format: PreviewFormat,
    pub html: String,
}

/// The source failed to parse or exceeded a preview limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewError {
    pub format: PreviewFormat,
    pub message: String,
}

impl fmt::Display for PreviewError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} preview: {}",
            self.format.name(),
            self.message
        )
    }
}

impl Error for PreviewError {}

/// Render structured data to escaped HTML. The data is never interpreted as
/// markup. Sources larger than 1 MiB, trees deeper than 32 levels, output
/// larger than 2 MiB, and previews with more than 1,000 fields are rejected.
pub fn preview(source: &str, format: PreviewFormat) -> Result<StructuredPreview, PreviewError> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let html = render_table_html(source, format, None)?;
    Ok(StructuredPreview { format, html })
}

pub(crate) fn preview_fence(
    source: &str,
    format: PreviewFormat,
    attrs: &str,
) -> Result<String, PreviewError> {
    let layout = parse_layout(attrs, Layout::Table, false)
        .map_err(|message| PreviewError { format, message })?;
    let include_source =
        parse_include_source(attrs).map_err(|message| PreviewError { format, message })?;
    let title = nonempty_attr(attrs, "title");
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let config = RenderConfig {
        prefix: "spec",
        title: title.as_deref().unwrap_or(format.display_name()),
        source,
        source_lang: format.name(),
        source_label: source_label_for_lang(format.name()),
        include_source,
    };
    let html = match layout {
        Layout::Table => {
            let mut html = render_table_html(source, format, title.as_deref())?;
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            html
        }
        Layout::Source => {
            collect_data(source, format, false)?;
            render_source_only(&config)
        }
        Layout::Tree => {
            let data =
                collect_data(source, format, true)?.expect("tree layout collects parsed entries");
            render_tree_preview(&config, format, data)
        }
    };
    if html.len() > MAX_HTML_BYTES {
        return Err(PreviewError {
            format,
            message: "HTML output exceeds 2 MiB".into(),
        });
    }
    Ok(html)
}

fn render_table_html(
    source: &str,
    format: PreviewFormat,
    title: Option<&str>,
) -> Result<String, PreviewError> {
    let mut html = format!(
        "<table class=\"sorane-data-preview\" data-format=\"{}\">\n",
        format.name()
    );
    if let Some(caption) = title {
        writeln!(html, "<caption>{}</caption>", escape(caption)).unwrap();
    }
    if !matches!(format, PreviewFormat::Csv | PreviewFormat::Tsv) {
        html.push_str(
            "<thead><tr><th scope=\"col\">Path</th><th scope=\"col\">Value</th></tr></thead>\n<tbody>\n",
        );
    }
    let mut table = Table {
        format,
        sink: Sink::Html(html),
        fields: 0,
    };
    table.parse_input(source)?;
    let Sink::Html(mut html) = table.sink else {
        unreachable!("HTML sink expected");
    };
    html.push_str("</tbody>\n</table>\n");
    Ok(html)
}

enum TreeData {
    Pairs(Vec<(String, String)>),
    Delimited {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

fn collect_data(
    source: &str,
    format: PreviewFormat,
    keep_values: bool,
) -> Result<Option<TreeData>, PreviewError> {
    let sink = if !keep_values {
        Sink::Validate { approx_bytes: 0 }
    } else if matches!(format, PreviewFormat::Csv | PreviewFormat::Tsv) {
        Sink::Delimited {
            headers: Vec::new(),
            rows: Vec::new(),
            approx_bytes: 0,
        }
    } else {
        Sink::Pairs {
            pairs: Vec::new(),
            approx_bytes: 0,
        }
    };
    let mut table = Table {
        format,
        sink,
        fields: 0,
    };
    table.parse_input(source)?;
    Ok(match table.sink {
        Sink::Pairs { pairs, .. } => Some(TreeData::Pairs(pairs)),
        Sink::Delimited { headers, rows, .. } => Some(TreeData::Delimited { headers, rows }),
        Sink::Validate { .. } => None,
        Sink::Html(_) => unreachable!("non-HTML sink expected"),
    })
}

fn render_tree_preview(config: &RenderConfig<'_>, format: PreviewFormat, data: TreeData) -> String {
    match data {
        TreeData::Delimited { headers, rows } => {
            let col_count = headers.len().to_string();
            let row_count = rows.len().to_string();
            let overview = [
                ("Format", format.display_name()),
                ("Columns", col_count.as_str()),
                ("Rows", row_count.as_str()),
            ];
            let sections = if rows.is_empty() {
                Vec::new()
            } else {
                let mut columns = Vec::with_capacity(headers.len() + 1);
                columns.push("Row".into());
                columns.extend(headers.iter().cloned());
                let entries = rows
                    .into_iter()
                    .enumerate()
                    .map(|(index, row)| {
                        let row_number = index + 1;
                        let name = if headers.len() > 1
                            && let Some(first) = row.first().map(|cell| cell.trim())
                            && !first.is_empty()
                        {
                            format!("Row {row_number}: {first}")
                        } else {
                            format!("Row {row_number}")
                        };
                        Entry {
                            name,
                            cells: row.into_iter().map(Cell::Text).collect(),
                        }
                    })
                    .collect();
                vec![Section {
                    title: "Rows".into(),
                    columns,
                    entries,
                }]
            };
            render_tree(config, &overview, &sections)
        }
        TreeData::Pairs(pairs) => {
            let field_count = pairs.len().to_string();
            let mut groups: Vec<(String, Vec<(String, String)>)> = Vec::new();
            let mut indices: HashMap<String, usize> = HashMap::new();
            for (path, value) in pairs {
                let (group_key, field_key) = match format {
                    PreviewFormat::Jsonl => jsonl_group_and_field(&path),
                    PreviewFormat::Xml => xml_group_and_field(&path),
                    PreviewFormat::Json | PreviewFormat::Yaml | PreviewFormat::Toml => {
                        pointer_group_and_field(&path)
                    }
                    PreviewFormat::Csv | PreviewFormat::Tsv => unreachable!(),
                };
                if let Some(&idx) = indices.get(group_key) {
                    groups[idx].1.push((field_key.to_owned(), value));
                } else {
                    indices.insert(group_key.to_owned(), groups.len());
                    groups.push((group_key.to_owned(), vec![(field_key.to_owned(), value)]));
                }
            }
            let group_count = groups.len().to_string();
            let (group_label, section_title, key_col) = match format {
                PreviewFormat::Jsonl => ("Records", "Records", "Record"),
                PreviewFormat::Xml => ("Elements", "Elements", "Element"),
                _ => ("Groups", "Entries", "Path"),
            };
            let overview = [
                ("Format", format.display_name()),
                (group_label, group_count.as_str()),
                ("Fields", field_count.as_str()),
            ];
            let entries: Vec<Entry> = groups
                .into_iter()
                .map(|(name, values)| {
                    let name = if format == PreviewFormat::Jsonl {
                        format!("Line {}", name.strip_prefix("$/").unwrap_or(&name))
                    } else {
                        name
                    };
                    Entry {
                        name,
                        cells: vec![Cell::Fields {
                            values,
                            table_labels: false,
                        }],
                    }
                })
                .collect();
            let sections = if entries.is_empty() {
                Vec::new()
            } else {
                vec![Section {
                    title: section_title.into(),
                    columns: vec![key_col.into(), "Fields".into()],
                    entries,
                }]
            };
            render_tree(config, &overview, &sections)
        }
    }
}

fn pointer_group_and_field(path: &str) -> (&str, &str) {
    let Some(after_root) = path.strip_prefix("$/") else {
        return (path, "Value");
    };
    match after_root.find('/') {
        Some(pos) => (&path[..2 + pos], &after_root[pos + 1..]),
        None => (path, "Value"),
    }
}

fn jsonl_group_and_field(path: &str) -> (&str, &str) {
    let Some(after_root) = path.strip_prefix("$/") else {
        return (path, "Value");
    };
    match after_root.find('/') {
        Some(pos) => (&path[..2 + pos], &after_root[pos + 1..]),
        None => (path, "Value"),
    }
}

fn xml_group_and_field(path: &str) -> (&str, &str) {
    let bytes = path.as_bytes();
    let mut brace_depth = 0usize;
    let mut slashes = Vec::with_capacity(3);
    for (index, &byte) in bytes.iter().enumerate() {
        match byte {
            b'{' => brace_depth += 1,
            b'}' => brace_depth = brace_depth.saturating_sub(1),
            b'/' if brace_depth == 0 => {
                slashes.push(index);
                if slashes.len() == 3 {
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(&slash1) = slashes.get(1) else {
        return (path, "Value");
    };
    let seg1 = &path[slash1 + 1..];
    if seg1.starts_with('@') || seg1.starts_with("text()[") {
        return (&path[..slash1], seg1);
    }
    match slashes.get(2) {
        Some(&slash2) => (&path[..slash2], &path[slash2 + 1..]),
        None => (path, "Value"),
    }
}

enum Sink {
    Html(String),
    Pairs {
        pairs: Vec<(String, String)>,
        approx_bytes: usize,
    },
    Delimited {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
        approx_bytes: usize,
    },
    Validate {
        approx_bytes: usize,
    },
}

struct Table {
    format: PreviewFormat,
    sink: Sink,
    fields: usize,
}

impl Table {
    fn error(&self, message: impl Into<String>) -> PreviewError {
        PreviewError {
            format: self.format,
            message: message.into(),
        }
    }

    fn parse_input(&mut self, source: &str) -> Result<(), PreviewError> {
        if source.len() > MAX_SOURCE_BYTES {
            return Err(self.error("input exceeds 1 MiB"));
        }
        match self.format {
            PreviewFormat::Json => self.json_document(source, "$"),
            PreviewFormat::Jsonl => self.json_lines(source),
            PreviewFormat::Yaml => {
                let value =
                    parse_yaml::<Value>(source).map_err(|error| self.error(error.to_string()))?;
                self.value(&value, "$", 1)
            }
            PreviewFormat::Toml => {
                let values = parse_metadata(source, MetadataFormat::Toml)
                    .map_err(|error| self.error(error.to_string()))?
                    .values;
                self.value(&Value::Object(values.into_iter().collect()), "$", 1)
            }
            PreviewFormat::Csv | PreviewFormat::Tsv => self.delimited(source),
            PreviewFormat::Xml => self.xml_document(source),
        }
    }

    fn check_depth(&self, depth: usize) -> Result<(), PreviewError> {
        if depth > MAX_DEPTH {
            return Err(self.error("nesting exceeds 32 levels"));
        }
        Ok(())
    }

    fn field(&mut self, path: &str, value: &str) -> Result<(), PreviewError> {
        self.count(1)?;
        match &mut self.sink {
            Sink::Html(_) => {
                self.push_html("<tr>");
                self.cell(path, true)?;
                self.cell(value, false)?;
                self.push_html("</tr>\n");
            }
            Sink::Pairs {
                pairs,
                approx_bytes,
            } => {
                let delta = escape(path).len() + escape(value).len() + 64;
                if *approx_bytes + delta > MAX_HTML_BYTES {
                    return Err(PreviewError {
                        format: self.format,
                        message: "HTML output exceeds 2 MiB".into(),
                    });
                }
                *approx_bytes += delta;
                pairs.push((path.to_owned(), value.to_owned()));
            }
            Sink::Validate { approx_bytes } => {
                let delta = escape(path).len() + escape(value).len() + 64;
                if *approx_bytes + delta > MAX_HTML_BYTES {
                    return Err(PreviewError {
                        format: self.format,
                        message: "HTML output exceeds 2 MiB".into(),
                    });
                }
                *approx_bytes += delta;
            }
            Sink::Delimited { .. } => unreachable!("delimited format does not call field()"),
        }
        Ok(())
    }

    fn push_html(&mut self, snippet: &str) {
        if let Sink::Html(html) = &mut self.sink {
            html.push_str(snippet);
        }
    }

    fn count(&mut self, fields: usize) -> Result<(), PreviewError> {
        self.fields += fields;
        if self.fields > MAX_FIELDS {
            return Err(self.error("preview exceeds 1,000 fields"));
        }
        Ok(())
    }

    fn cell(&mut self, value: &str, header: bool) -> Result<(), PreviewError> {
        let escaped = escape(value);
        let format = self.format;
        let Sink::Html(html) = &mut self.sink else {
            return Ok(());
        };
        // Reserve space for the containing row and table terminators as well.
        if html.len() + escaped.len() + 64 > MAX_HTML_BYTES {
            return Err(PreviewError {
                format,
                message: "HTML output exceeds 2 MiB".into(),
            });
        }
        if header {
            let scope = if format == PreviewFormat::Csv || format == PreviewFormat::Tsv {
                "col"
            } else {
                "row"
            };
            html.push_str(&format!(
                "<th scope=\"{scope}\"><code>{escaped}</code></th>"
            ));
        } else {
            html.push_str(&format!("<td><code>{escaped}</code></td>"));
        }
        Ok(())
    }

    fn json_document(&mut self, source: &str, path: &str) -> Result<(), PreviewError> {
        let root = serde_json::from_str::<&RawValue>(source)
            .map_err(|error| self.error(error.to_string()))?;
        JsonCursor::new(root.get()).read_value(self, path, 1)
    }

    fn json_lines(&mut self, source: &str) -> Result<(), PreviewError> {
        for (index, line) in source.lines().enumerate() {
            if !line.trim().is_empty() {
                let line_number = index + 1;
                self.json_document(line, &format!("$/{line_number}"))
                    .map_err(|error| {
                        self.error(format!("line {line_number}: {}", error.message))
                    })?;
            }
        }
        Ok(())
    }

    fn value(&mut self, value: &Value, path: &str, depth: usize) -> Result<(), PreviewError> {
        self.check_depth(depth)?;
        match value {
            Value::Object(map) if !map.is_empty() => {
                for (key, value) in map {
                    self.value(value, &pointer(path, key), depth + 1)?;
                }
            }
            Value::Array(items) if !items.is_empty() => {
                for (index, value) in items.iter().enumerate() {
                    self.value(value, &format!("{path}/{index}"), depth + 1)?;
                }
            }
            _ => self.field(path, &value.to_string())?,
        }
        Ok(())
    }

    fn delimited(&mut self, source: &str) -> Result<(), PreviewError> {
        let delimiter = if self.format == PreviewFormat::Csv {
            b','
        } else {
            b'\t'
        };
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .from_reader(source.as_bytes());
        let header = reader
            .headers()
            .map_err(|error| self.error(error.to_string()))?
            .clone();
        self.push_html("<thead>\n");
        self.record(&header, true)?;
        self.push_html("</thead>\n<tbody>\n");
        for record in reader.records() {
            let record = record.map_err(|error| self.error(error.to_string()))?;
            self.record(&record, false)?;
        }
        Ok(())
    }

    fn record(&mut self, record: &csv::StringRecord, header: bool) -> Result<(), PreviewError> {
        if record.is_empty() {
            return Ok(());
        }
        self.count(record.len())?;
        match &mut self.sink {
            Sink::Html(_) => {
                self.push_html("<tr>");
                for value in record {
                    self.cell(value, header)?;
                }
                self.push_html("</tr>\n");
            }
            Sink::Delimited {
                headers,
                rows,
                approx_bytes,
            } => {
                let delta: usize = record.iter().map(|cell| escape(cell).len() + 24).sum();
                if *approx_bytes + delta > MAX_HTML_BYTES {
                    return Err(PreviewError {
                        format: self.format,
                        message: "HTML output exceeds 2 MiB".into(),
                    });
                }
                *approx_bytes += delta;
                let cells: Vec<String> = record.iter().map(str::to_owned).collect();
                if header {
                    *headers = cells;
                } else {
                    rows.push(cells);
                }
            }
            Sink::Validate { approx_bytes } => {
                let delta: usize = record.iter().map(|cell| escape(cell).len() + 24).sum();
                if *approx_bytes + delta > MAX_HTML_BYTES {
                    return Err(PreviewError {
                        format: self.format,
                        message: "HTML output exceeds 2 MiB".into(),
                    });
                }
                *approx_bytes += delta;
            }
            Sink::Pairs { .. } => unreachable!("pairs sink does not call record()"),
        }
        Ok(())
    }

    fn xml_document(&mut self, source: &str) -> Result<(), PreviewError> {
        let document = crate::fence::parse_xml(source, MAX_FIELDS as u32 * 8)
            .map_err(|error| self.error(error.to_string()))?;
        let root = document.root_element();
        let name = expanded_name(root.tag_name());
        self.xml(root, &format!("/{name}[1]"), 1)
    }

    fn xml(
        &mut self,
        node: roxmltree::Node<'_, '_>,
        path: &str,
        depth: usize,
    ) -> Result<(), PreviewError> {
        self.check_depth(depth)?;
        if path.len() > MAX_HTML_BYTES {
            return Err(self.error("HTML output exceeds 2 MiB"));
        }
        let mut has_fields = false;
        for attr in node.attributes() {
            has_fields = true;
            let name = qualified_name(attr.namespace(), attr.name());
            self.field(&format!("{path}/@{name}"), attr.value())?;
        }
        let mut children = BTreeMap::new();
        let mut text_nodes = 0;
        for child in node.children() {
            if child.is_element() {
                has_fields = true;
                let tag = child.tag_name();
                let index = children.entry((tag.namespace(), tag.name())).or_insert(0);
                *index += 1;
                let name = expanded_name(tag);
                self.xml(child, &format!("{path}/{name}[{index}]"), depth + 1)?;
            } else if child.is_text()
                && let Some(value) = child.text()
            {
                has_fields = true;
                text_nodes += 1;
                self.field(&format!("{path}/text()[{text_nodes}]"), value)?;
            }
        }
        if !has_fields {
            self.field(path, "")?;
        }
        Ok(())
    }
}

struct JsonCursor<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while matches!(self.bytes.get(self.pos), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn scan_string_raw(&mut self, table: &Table) -> Result<&'a str, PreviewError> {
        let start = self.pos;
        if self.peek() != Some(b'"') {
            return Err(table.error("expected JSON string"));
        }
        self.pos += 1;
        while let Some(&byte) = self.bytes.get(self.pos) {
            self.pos += 1;
            match byte {
                b'\\' => {
                    if self.pos >= self.bytes.len() {
                        return Err(table.error("unterminated JSON string escape"));
                    }
                    self.pos += 1;
                }
                b'"' => return Ok(&self.src[start..self.pos]),
                _ => {}
            }
        }
        Err(table.error("unterminated JSON string"))
    }

    // Keep member order and raw scalars, including numbers outside the finite f64
    // range. A preview also shows repeated member names as separate fields.
    fn read_value(
        &mut self,
        table: &mut Table,
        path: &str,
        depth: usize,
    ) -> Result<(), PreviewError> {
        table.check_depth(depth)?;
        self.skip_ws();
        match self.peek() {
            Some(b'{') => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return table.field(path, "{}");
                }
                loop {
                    self.skip_ws();
                    let key_raw = self.scan_string_raw(table)?;
                    let key: String = serde_json::from_str(key_raw)
                        .map_err(|error| table.error(error.to_string()))?;
                    self.skip_ws();
                    if self.peek() != Some(b':') {
                        return Err(table.error("expected ':' in JSON object"));
                    }
                    self.pos += 1;
                    self.read_value(table, &pointer(path, &key), depth + 1)?;
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            break;
                        }
                        _ => return Err(table.error("expected ',' or '}' in JSON object")),
                    }
                }
                Ok(())
            }
            Some(b'[') => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return table.field(path, "[]");
                }
                let mut index = 0usize;
                loop {
                    self.read_value(table, &format!("{path}/{index}"), depth + 1)?;
                    index += 1;
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            break;
                        }
                        _ => return Err(table.error("expected ',' or ']' in JSON array")),
                    }
                }
                Ok(())
            }
            Some(b'"') => {
                let raw = self.scan_string_raw(table)?;
                let text: String =
                    serde_json::from_str(raw).map_err(|error| table.error(error.to_string()))?;
                table.field(path, &Value::String(text).to_string())
            }
            Some(_) => {
                let start = self.pos;
                while let Some(&byte) = self.bytes.get(self.pos) {
                    if matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | b',' | b']' | b'}') {
                        break;
                    }
                    self.pos += 1;
                }
                table.field(path, &self.src[start..self.pos])
            }
            None => Err(table.error("unexpected end of JSON input")),
        }
    }
}

fn pointer(path: &str, key: &str) -> String {
    format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"))
}

fn expanded_name(name: roxmltree::ExpandedName<'_, '_>) -> String {
    qualified_name(name.namespace(), name.name())
}

fn qualified_name(namespace: Option<&str>, name: &str) -> String {
    match namespace {
        Some(namespace) => format!("{{{namespace}}}{name}"),
        None => name.to_owned(),
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, error::Error, fmt};

use serde::Serialize;
use serde_json::{Value, value::RawValue};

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
    let mut table = Table {
        format,
        html: format!(
            "<table class=\"sorane-data-preview\" data-format=\"{}\">\n",
            format.name()
        ),
        fields: 0,
    };
    if source.len() > MAX_SOURCE_BYTES {
        return Err(table.error("input exceeds 1 MiB"));
    }
    if !matches!(format, PreviewFormat::Csv | PreviewFormat::Tsv) {
        table.html.push_str("<thead><tr><th scope=\"col\">Path</th><th scope=\"col\">Value</th></tr></thead>\n<tbody>\n");
    }
    match format {
        PreviewFormat::Json => table.json_document(source, "$")?,
        PreviewFormat::Jsonl => table.json_lines(source)?,
        PreviewFormat::Yaml => {
            let value =
                parse_yaml::<Value>(source).map_err(|error| table.error(error.to_string()))?;
            table.value(&value, "$", 1)?;
        }
        PreviewFormat::Toml => {
            let values = parse_metadata(source, MetadataFormat::Toml)
                .map_err(|error| table.error(error.to_string()))?
                .values;
            table.value(&Value::Object(values.into_iter().collect()), "$", 1)?;
        }
        PreviewFormat::Csv | PreviewFormat::Tsv => table.delimited(source)?,
        PreviewFormat::Xml => table.xml_document(source)?,
    }
    table.html.push_str("</tbody>\n</table>\n");
    Ok(StructuredPreview {
        format,
        html: table.html,
    })
}

struct Table {
    format: PreviewFormat,
    html: String,
    fields: usize,
}

impl Table {
    fn error(&self, message: impl Into<String>) -> PreviewError {
        PreviewError {
            format: self.format,
            message: message.into(),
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
        self.html.push_str("<tr>");
        self.cell(path, true)?;
        self.cell(value, false)?;
        self.html.push_str("</tr>\n");
        Ok(())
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
        // Reserve space for the containing row and table terminators as well.
        if self.html.len() + escaped.len() + 64 > MAX_HTML_BYTES {
            return Err(self.error("HTML output exceeds 2 MiB"));
        }
        if header {
            let scope = if self.format == PreviewFormat::Csv || self.format == PreviewFormat::Tsv {
                "col"
            } else {
                "row"
            };
            self.html.push_str(&format!(
                "<th scope=\"{scope}\"><code>{escaped}</code></th>"
            ));
        } else {
            self.html
                .push_str(&format!("<td><code>{escaped}</code></td>"));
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
            .map_err(|error| self.error(error.to_string()))?;
        self.html.push_str("<thead>\n");
        self.record(header, true)?;
        self.html.push_str("</thead>\n<tbody>\n");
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
        self.html.push_str("<tr>");
        for value in record {
            self.cell(value, header)?;
        }
        self.html.push_str("</tr>\n");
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

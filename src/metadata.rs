// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, error::Error, fmt};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Number, Value};
use serde_saphyr::options::{DuplicateKeyPolicy, MergeKeyPolicy};
use toml_parser::{Source, lexer::TokenKind};

/// Metadata syntax used in a standalone input or a front matter block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MetadataFormat {
    Yaml,
    Toml,
}

impl fmt::Display for MetadataFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
        })
    }
}

/// A metadata mapping. TOML dates and times are represented as strings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Metadata {
    pub format: MetadataFormat,
    pub values: BTreeMap<String, Value>,
}

/// An error while decoding metadata or applying the document edition it selects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataError {
    pub format: MetadataFormat,
    pub message: String,
}

impl fmt::Display for MetadataError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} metadata: {}", self.format, self.message)
    }
}

impl Error for MetadataError {}

/// Parse a standalone mapping using the same rules as Markdown front matter.
/// YAML uses Core boolean spellings and strict indentation. Duplicate keys,
/// aliases, merge keys and custom tags are rejected.
/// TOML floating-point values must be finite to fit the JSON value model.
pub fn parse_metadata(source: &str, format: MetadataFormat) -> Result<Metadata, MetadataError> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let fail = |message| MetadataError { format, message };
    let values = match format {
        MetadataFormat::Yaml if source.trim().is_empty() => BTreeMap::new(),
        MetadataFormat::Yaml => parse_yaml(source).map_err(|error| fail(error.to_string()))?,
        MetadataFormat::Toml => {
            let table =
                toml::from_str::<toml::Table>(source).map_err(|error| fail(error.to_string()))?;
            table
                .into_iter()
                .map(|(key, value)| Ok((key, toml_value(value)?)))
                .collect::<Result<_, String>>()
                .map_err(fail)?
        }
    };
    Ok(Metadata { format, values })
}

pub(crate) fn parse_yaml<T: DeserializeOwned>(source: &str) -> Result<T, serde_saphyr::Error> {
    let options = serde_saphyr::options! {
        strict_booleans: true,
        strict_indentation: true,
        duplicate_keys: DuplicateKeyPolicy::Error,
        merge_keys: MergeKeyPolicy::Error,
        reject_unsupported_tags: true,
        budget: serde_saphyr::budget! { max_documents: 1, max_aliases: 0 },
    };
    serde_saphyr::from_str_with_options(source, options)
}

#[cfg(any(feature = "diagrams", feature = "specifications"))]
pub(crate) fn parse_json_or_yaml_value(
    source: &str,
    allow_json_array: bool,
) -> Result<(Value, &'static str), String> {
    let trimmed = source.trim_start();
    let is_json = if allow_json_array {
        trimmed.starts_with(['{', '['])
    } else {
        trimmed.starts_with('{')
    };
    if is_json && let Ok(parsed) = serde_json::from_str::<Value>(source) {
        return Ok((parsed, "json"));
    }
    parse_yaml(source)
        .map(|parsed| (parsed, "yaml"))
        .map_err(|error| error.to_string())
}

#[cfg(feature = "specifications")]
pub(crate) fn parse_yaml_documents<T: DeserializeOwned>(
    source: &str,
    max_documents: usize,
) -> Result<Vec<T>, serde_saphyr::Error> {
    let options = serde_saphyr::options! {
        strict_booleans: true,
        strict_indentation: true,
        duplicate_keys: DuplicateKeyPolicy::Error,
        merge_keys: MergeKeyPolicy::Error,
        reject_unsupported_tags: true,
        budget: serde_saphyr::budget! { max_documents: max_documents, max_aliases: 0 },
    };
    serde_saphyr::from_multiple_with_options(source, options)
}

fn toml_value(value: toml::Value) -> Result<Value, String> {
    use toml::Value as Toml;
    Ok(match value {
        Toml::String(value) => Value::String(value),
        Toml::Integer(value) => Value::Number(value.into()),
        Toml::Float(value) => Value::Number(Number::from_f64(value).ok_or("non-finite number")?),
        Toml::Boolean(value) => Value::Bool(value),
        Toml::Datetime(value) => Value::String(value.to_string()),
        Toml::Array(values) => Value::Array(
            values
                .into_iter()
                .map(toml_value)
                .collect::<Result<_, _>>()?,
        ),
        Toml::Table(values) => Value::Object(
            values
                .into_iter()
                .map(|(key, value)| Ok((key, toml_value(value)?)))
                .collect::<Result<_, String>>()?,
        ),
    })
}

pub(crate) fn front_matter(source: &str) -> Result<(Option<Metadata>, usize), MetadataError> {
    let input = source.strip_prefix('\u{feff}').unwrap_or(source);
    let bom = source.len() - input.len();
    let Some((opening, remainder)) = input.split_once('\n') else {
        return Ok((None, bom));
    };
    let delimiter = opening.trim_end_matches('\r');
    let format = match delimiter {
        "---" => MetadataFormat::Yaml,
        "+++" => MetadataFormat::Toml,
        _ => return Ok((None, bom)),
    };
    let mut toml_tokens =
        (format == MetadataFormat::Toml).then(|| Source::new(remainder).lex().peekable());
    let mut cursor = 0;
    let mut saw_inner_delimiter = false;
    for line in remainder.split_inclusive('\n') {
        let closing = line.trim_end_matches(['\r', '\n']);
        if closing == delimiter || (format == MetadataFormat::Yaml && closing == "...") {
            let inside_value = toml_tokens.as_mut().is_some_and(|tokens| {
                // The lexer skips an entire multiline string, including any
                // delimiter-looking lines inside it. Stop at the first real delimiter.
                while tokens
                    .peek()
                    .is_some_and(|token| token.span().end() <= cursor)
                {
                    tokens.next();
                }
                tokens.peek().is_some_and(|token| {
                    token.span().start() < cursor
                        && matches!(
                            token.kind(),
                            TokenKind::MlBasicString | TokenKind::MlLiteralString
                        )
                })
            });
            if !inside_value {
                let metadata = parse_metadata(&remainder[..cursor], format)?;
                return Ok((
                    Some(metadata),
                    bom + opening.len() + 1 + cursor + line.len(),
                ));
            }
            saw_inner_delimiter = true;
        }
        cursor += line.len();
    }
    if saw_inner_delimiter {
        return Err(MetadataError {
            format,
            message: "expected a closing delimiter outside the multiline value".into(),
        });
    }
    Ok((None, bom))
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Render Markdown with Sorane extensions and YAML or TOML metadata.
//!
//! The renderer consumes a UTF-8 string and returns an HTML fragment. It does
//! not read files, fetch resources, or execute code in fenced blocks. See the
//! crate README for the syntax and output contract.

mod ascii;
mod bibliography;
mod bpmn;
#[cfg(feature = "browser-mockups")]
mod browser;
mod chart;
mod fence;
mod inline;
mod map;
mod metadata;
mod notes;
mod preview;
mod references;
mod render;
mod spec;
mod structurizr;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use fence::{FenceError, render_fence};
pub use metadata::{Metadata, MetadataError, MetadataFormat, parse_metadata};
pub use preview::{PreviewError, PreviewFormat, StructuredPreview, preview};

/// Options shared by native builds and WebAssembly builds.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RenderOptions {
    /// Site-wide glossary, keyed by the source identifier in `[[term:id]]`.
    pub glossary: BTreeMap<String, GlossaryTerm>,
}

/// A link target supplied by the site that owns the glossary.
#[derive(Debug, Clone, Deserialize)]
pub struct GlossaryTerm {
    pub title: String,
    pub href: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// A rendered document and the information needed by a site generator.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Document {
    pub html: String,
    pub metadata: Option<Metadata>,
    pub headings: Vec<Heading>,
    pub fences: Vec<Fence>,
    pub diagnostics: Vec<Diagnostic>,
}

/// A heading in document order with its actual output ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Heading {
    pub level: u8,
    pub id: String,
    pub text: String,
}

/// An explicitly fenced block, available to hosts for additional rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fence {
    pub language: String,
    pub info: String,
    pub source: String,
}

/// A recoverable problem while rendering. Positions are UTF-8 byte offsets
/// into the input document, including its front matter if present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub offset: usize,
}

/// Why a construct fell back to a safe rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum DiagnosticKind {
    DuplicateFootnote,
    InvalidFence,
    InvalidMath,
    InvalidStructuredPreview,
    UnsafeUrl,
    UnknownTerm,
}

/// Render a document. Malformed delimited front matter is an error. Unsupported
/// math and unresolved glossary links fall back to readable text in the HTML.
pub fn render(source: &str, options: &RenderOptions) -> Result<Document, MetadataError> {
    let (metadata, body_offset) = metadata::front_matter(source)?;
    Ok(render::document(source, body_offset, metadata, options))
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
mod wasm {
    use wasm_bindgen::prelude::*;

    use crate::{PreviewFormat, RenderOptions, preview, render, render_fence};

    /// Render to the same JSON representation as `sorane-render --json`.
    #[wasm_bindgen]
    pub fn render_json(source: &str, options_json: Option<String>) -> Result<String, JsError> {
        let options = match options_json {
            Some(json) => {
                serde_json::from_str(&json).map_err(|error| JsError::new(&error.to_string()))?
            }
            None => RenderOptions::default(),
        };
        let document =
            render(source, &options).map_err(|error| JsError::new(&error.to_string()))?;
        serde_json::to_string(&document).map_err(|error| JsError::new(&error.to_string()))
    }

    /// Render structured data to the same JSON as `sorane-render --format FORMAT --json`.
    #[wasm_bindgen]
    pub fn preview_json(source: &str, format: &str) -> Result<String, JsError> {
        let format = PreviewFormat::from_name(format)
            .ok_or_else(|| JsError::new(&format!("unknown format {format}")))?;
        let preview = preview(source, format).map_err(|error| JsError::new(&error.to_string()))?;
        serde_json::to_string(&preview).map_err(|error| JsError::new(&error.to_string()))
    }

    /// Render a single fence as HTML, or return no result for an unknown language.
    #[wasm_bindgen]
    pub fn fence_html(source: &str, info: &str) -> Result<Option<String>, JsError> {
        render_fence(source, info)
            .transpose()
            .map_err(|error| JsError::new(&error.to_string()))
    }
}

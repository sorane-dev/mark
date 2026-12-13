// SPDX-License-Identifier: MIT OR Apache-2.0

//! Render Markdown with Sorane extensions and YAML or TOML metadata.
//!
//! The renderer consumes a UTF-8 string and returns an HTML fragment. It does
//! not read files, fetch resources, or execute code in fenced blocks. See the
//! crate README for the syntax and output contract.

#[cfg(feature = "references")]
mod academic;
#[cfg(feature = "diagrams")]
mod ascii;
mod bibliography;
#[cfg(feature = "diagrams")]
mod bpmn;
#[cfg(feature = "browser-mockups")]
mod browser;
#[cfg(feature = "calendars")]
mod calendar;
#[cfg(feature = "canvases")]
mod canvas;
#[cfg(feature = "diagrams")]
mod chart;
mod fence;
#[cfg(feature = "grammars")]
mod grammar;
mod inline;
mod local_links;
#[cfg(feature = "maps")]
mod map;
mod metadata;
mod myst;
mod notes;
mod patch;
mod preview;
#[cfg(feature = "rdf")]
mod rdf;
mod references;
mod render;
#[cfg(feature = "specifications")]
mod spec;
#[cfg(feature = "diagrams")]
mod structurizr;
mod table_spans;
#[cfg(feature = "terminals")]
mod terminal;
mod transcript;
#[cfg(all(feature = "typst-preview", not(target_arch = "wasm32")))]
mod typst_preview;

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
    /// Published paths or aliases for resolving Obsidian note links.
    pub note_links: BTreeMap<String, NoteLink>,
    /// Published image URLs keyed by the source-relative attachment path.
    pub image_links: BTreeMap<String, String>,
}

/// A published note and the anchors of its headings.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteLink {
    pub href: String,
    #[serde(default)]
    pub headings: BTreeMap<String, String>,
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
    Ok(render::document(
        source,
        body_offset,
        metadata,
        options,
        &mut |_, source, info| render_fence(source, info),
    ))
}

#[cfg(all(feature = "wasm-fences", target_arch = "wasm32"))]
mod wasm {
    use wasm_bindgen::prelude::*;

    #[cfg(not(feature = "wasm"))]
    use crate::fence::render_module_fence as render_fence;
    #[cfg(feature = "wasm")]
    use crate::render_fence;

    #[cfg(feature = "wasm")]
    mod document {
        use std::collections::HashMap;

        use super::render_fence;
        use crate::fence::FenceModule;
        use crate::{FenceError, PreviewFormat, RenderOptions, metadata, preview, render};
        use wasm_bindgen::prelude::*;

        fn options(options_json: Option<String>) -> Result<RenderOptions, JsError> {
            match options_json {
                Some(json) => {
                    serde_json::from_str(&json).map_err(|error| JsError::new(&error.to_string()))
                }
                None => Ok(RenderOptions::default()),
            }
        }

        /// Render to the same JSON representation as `sorane-render --json`.
        #[wasm_bindgen]
        pub fn render_json(source: &str, options_json: Option<String>) -> Result<String, JsError> {
            let document = render(source, &options(options_json)?)
                .map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&document).map_err(|error| JsError::new(&error.to_string()))
        }

        /// Collect external renderer requests with their UTF-8 source offsets.
        #[wasm_bindgen]
        pub fn fence_requests_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            options(options_json)?;
            let (_, body_offset) =
                metadata::front_matter(source).map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&crate::render::fence_requests(source, body_offset))
                .map_err(|error| JsError::new(&error.to_string()))
        }

        /// Render a document with HTML produced by trusted, matching fence modules.
        #[wasm_bindgen]
        pub fn render_with_fences_json(
            source: &str,
            results_json: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let options = options(options_json)?;
            let (metadata, body_offset) =
                metadata::front_matter(source).map_err(|error| JsError::new(&error.to_string()))?;
            let mut results: HashMap<usize, Option<String>> = serde_json::from_str(results_json)
                .map_err(|error| JsError::new(&error.to_string()))?;
            let document = crate::render::document(
                source,
                body_offset,
                metadata,
                &options,
                &mut |offset, source, info| {
                    if FenceModule::for_info(info).is_some() {
                        return Some(results.remove(&offset).flatten().ok_or_else(|| FenceError {
                            language: info.split_whitespace().next().unwrap_or_default().into(),
                            message: "fence module did not render the source".into(),
                        }));
                    }
                    render_fence(source, info)
                },
            );
            serde_json::to_string(&document).map_err(|error| JsError::new(&error.to_string()))
        }

        /// Identify the lazy-loaded module for a fence, if any.
        #[wasm_bindgen]
        pub fn fence_module(info: &str) -> Option<String> {
            let module = FenceModule::for_info(info)?;
            Some(module.name().to_owned())
        }

        /// Render structured data to the same JSON as `sorane-render --format FORMAT --json`.
        #[wasm_bindgen]
        pub fn preview_json(source: &str, format: &str) -> Result<String, JsError> {
            let format = PreviewFormat::from_name(format)
                .ok_or_else(|| JsError::new(&format!("unknown format {format}")))?;
            let preview =
                preview(source, format).map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&preview).map_err(|error| JsError::new(&error.to_string()))
        }
    }

    /// Render a single fence as HTML, or return no result for an unknown language.
    #[wasm_bindgen]
    pub fn fence_html(source: &str, info: &str) -> Result<Option<String>, JsError> {
        render_fence(source, info)
            .transpose()
            .map_err(|error| JsError::new(&error.to_string()))
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! `wasm-bindgen` bindings and JSON option parsers for browser and edge WASM execution.
//!
//! All font bytes are passed explicitly through `WasmFontBundle` on `wasm32-unknown-unknown`
//! so execution stays deterministic and free of system font scanning.

use serde::Deserialize;

use crate::{
    font::FontRole,
    pdf::{PdfOptions, PdfStandard},
};

const fn default_true() -> bool {
    true
}

/// JSON-deserializable PDF export options accepted by the WASM API.
#[derive(Debug, Clone, Deserialize)]
pub struct WasmPdfOptions {
    /// Document title embedded in PDF metadata.
    #[serde(default)]
    pub title: Option<String>,
    /// RFC 3066 document language tag (e.g. `"ja"`, `"en"`).
    #[serde(default)]
    pub lang: Option<String>,
    /// Emit Tagged PDF structure tree (`/StructTreeRoot`). Defaults to `true`.
    #[serde(default = "default_true")]
    pub tagged: bool,
    /// Optional archival/accessibility conformance standard
    /// (`"default"`, `"pdf-a2b"`, `"pdf-ua1"`, or `"pdf-a2b-ua1"`).
    #[serde(default)]
    pub standard: Option<String>,
    /// Emit clickable PDF link annotations. Defaults to `true`.
    #[serde(default = "default_true")]
    pub enable_links: bool,
}

impl Default for WasmPdfOptions {
    fn default() -> Self {
        Self {
            title: None,
            lang: None,
            tagged: true,
            standard: None,
            enable_links: true,
        }
    }
}

/// Parse a string role name into a [`FontRole`].
///
/// Accepted values (case-insensitive, `-` / `_` interchangeable):
/// `regular`, `bold`, `italic`, `bold-italic` (`bold_italic`), `mono`,
/// and `cjk` (`cjk-fallback`, `cjk_fallback`).
pub fn parse_font_role(role: &str) -> Result<FontRole, String> {
    match role.trim().to_ascii_lowercase().as_str() {
        "regular" => Ok(FontRole::Regular),
        "bold" => Ok(FontRole::Bold),
        "italic" => Ok(FontRole::Italic),
        "bold-italic" | "bold_italic" | "bolditalic" => Ok(FontRole::BoldItalic),
        "mono" | "monospace" => Ok(FontRole::Mono),
        "cjk" | "cjk-fallback" | "cjk_fallback" => Ok(FontRole::CjkFallback),
        other => Err(format!(
            "unknown font role {other:?}; expected regular, bold, italic, bold-italic, mono, or cjk-fallback"
        )),
    }
}

/// Parse a PDF conformance standard identifier into a [`PdfStandard`].
pub fn parse_pdf_standard(raw: &str) -> Result<PdfStandard, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "default" => Ok(PdfStandard::Default),
        "pdf-a2b" | "pdf/a-2b" | "pdfa2b" => Ok(PdfStandard::PdfA2b),
        "pdf-ua1" | "pdf/ua-1" | "pdfua1" => Ok(PdfStandard::PdfUa1),
        "pdf-a2b-ua1" | "pdf/a-2b+ua-1" | "pdfa2b-ua1" | "pdfa2bua1" => Ok(PdfStandard::PdfA2bUa1),
        other => Err(format!(
            "unknown PDF standard {other:?}; expected default, pdf-a2b, pdf-ua1, or pdf-a2b-ua1"
        )),
    }
}

/// Parse optional JSON [`WasmPdfOptions`] into [`PdfOptions`].
pub fn parse_pdf_options_json(json: Option<&str>) -> Result<PdfOptions, String> {
    let Some(raw) = json.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(PdfOptions::default());
    };
    let parsed: WasmPdfOptions =
        serde_json::from_str(raw).map_err(|e| format!("invalid PDF options JSON: {e}"))?;
    let standard = match parsed.standard.as_deref() {
        Some(s) => parse_pdf_standard(s)?,
        None => PdfStandard::Default,
    };
    Ok(PdfOptions {
        title: parsed.title,
        lang: parsed.lang,
        tagged: parsed.tagged,
        standard,
        enable_links: parsed.enable_links,
        cmyk_profile: None,
    })
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
mod bindings {
    use std::collections::BTreeMap;

    use wasm_bindgen::prelude::*;

    use super::{parse_font_role, parse_pdf_options_json};
    use crate::{
        font::FontBundle,
        layout::paginate_document,
        prepare_document, render_html_to_pdf,
        webpub::{parse_webpub_manifest, render_webpub_chapters_to_pdf},
    };

    /// Deterministic in-memory font bundle exposed to JavaScript / WebAssembly callers.
    #[wasm_bindgen]
    pub struct WasmFontBundle {
        inner: FontBundle,
    }

    #[wasm_bindgen]
    impl WasmFontBundle {
        /// Create an empty font bundle.
        #[wasm_bindgen(constructor)]
        pub fn new() -> Self {
            Self {
                inner: FontBundle::new(),
            }
        }

        /// Register raw TTF/OTF/TTC font bytes under the named role.
        #[wasm_bindgen(js_name = addFont)]
        pub fn add_font(
            &mut self,
            role: &str,
            bytes: &[u8],
            face_index: u32,
        ) -> Result<u32, JsError> {
            let role = parse_font_role(role).map_err(|e| JsError::new(&e))?;
            let id = self
                .inner
                .add_font(role, bytes.to_vec(), face_index)
                .map_err(|e| JsError::new(&e.to_string()))?;
            Ok(id.0 as u32)
        }

        /// Register raw TTF/OTF/TTC font bytes under an explicit CSS `font-family` name.
        #[wasm_bindgen(js_name = addNamedFont)]
        pub fn add_named_font(
            &mut self,
            family: &str,
            weight: u16,
            italic: bool,
            bytes: &[u8],
            face_index: u32,
        ) -> Result<u32, JsError> {
            let id = self
                .inner
                .add_named_font(family, weight, italic, bytes.to_vec(), face_index)
                .map_err(|e| JsError::new(&e.to_string()))?;
            Ok(id.0 as u32)
        }

        /// Return the number of registered font faces.
        pub fn len(&self) -> usize {
            self.inner.len()
        }

        /// Return whether the bundle contains no font faces.
        #[wasm_bindgen(js_name = isEmpty)]
        pub fn is_empty(&self) -> bool {
            self.inner.is_empty()
        }
    }

    impl Default for WasmFontBundle {
        fn default() -> Self {
            Self::new()
        }
    }

    /// Render HTML5 + optional extra CSS directly into deterministic PDF bytes.
    #[wasm_bindgen(js_name = renderHtmlToPdf)]
    pub fn render_html_to_pdf_js(
        html: &str,
        extra_css: Option<String>,
        fonts: &WasmFontBundle,
        options_json: Option<String>,
    ) -> Result<Vec<u8>, JsError> {
        let pdf_opts =
            parse_pdf_options_json(options_json.as_deref()).map_err(|e| JsError::new(&e))?;
        let css_slices: Vec<&str> = extra_css
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .into_iter()
            .collect();
        let (_tree, pdf_bytes) = render_html_to_pdf(html, &css_slices, &fonts.inner, &pdf_opts)
            .map_err(|e| JsError::new(&e.to_string()))?;
        Ok(pdf_bytes)
    }

    /// Lay out HTML5 + optional extra CSS and return the serialized [`crate::layout::FragmentTree`] JSON.
    #[wasm_bindgen(js_name = renderHtmlToFragmentJson)]
    pub fn render_html_to_fragment_json_js(
        html: &str,
        extra_css: Option<String>,
        fonts: &WasmFontBundle,
    ) -> Result<String, JsError> {
        let css_slices: Vec<&str> = extra_css
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .into_iter()
            .collect();
        let doc = prepare_document(html, &css_slices);
        let augmented;
        let effective_fonts = if doc.stylesheet.font_faces.is_empty() {
            &fonts.inner
        } else {
            augmented = fonts.inner.with_stylesheet_font_faces(&doc.stylesheet);
            &augmented
        };
        let tree =
            paginate_document(&doc, effective_fonts).map_err(|e| JsError::new(&e.to_string()))?;
        serde_json::to_string(&tree).map_err(|e| JsError::new(&e.to_string()))
    }

    /// Concatenate an in-memory Web Publication Manifest (`publication.json`) and its resource map
    /// (`{ "relative/path": "content" }`) into a single unified PDF.
    #[wasm_bindgen(js_name = renderWebPubToPdf)]
    pub fn render_webpub_to_pdf_js(
        manifest_json: &str,
        resources_json: &str,
        fonts: &WasmFontBundle,
        options_json: Option<String>,
    ) -> Result<Vec<u8>, JsError> {
        let pdf_opts =
            parse_pdf_options_json(options_json.as_deref()).map_err(|e| JsError::new(&e))?;
        let manifest =
            parse_webpub_manifest(manifest_json).map_err(|e| JsError::new(&e.to_string()))?;
        let resources: BTreeMap<String, String> = serde_json::from_str(resources_json)
            .map_err(|e| JsError::new(&format!("invalid resources JSON: {e}")))?;

        let lookup = |url: &str| -> Option<&String> {
            let trimmed = url.trim();
            let norm = trimmed.strip_prefix("./").unwrap_or(trimmed);
            resources.get(trimmed).or_else(|| resources.get(norm))
        };

        let mut resource_css: Vec<&str> = Vec::new();
        for res in &manifest.resources {
            if !res.url.to_ascii_lowercase().ends_with(".css") {
                continue;
            }
            let content = lookup(&res.url)
                .ok_or_else(|| JsError::new(&format!("missing CSS resource: {}", res.url)))?;
            resource_css.push(content.as_str());
        }

        let mut chapters: Vec<(String, String)> = Vec::with_capacity(manifest.reading_order.len());
        for item in &manifest.reading_order {
            let html = lookup(&item.url)
                .ok_or_else(|| JsError::new(&format!("missing chapter resource: {}", item.url)))?;
            chapters.push((item.url.clone(), html.clone()));
        }

        let (_tree, pdf_bytes) = render_webpub_chapters_to_pdf(
            &manifest,
            &chapters,
            &resource_css,
            &fonts.inner,
            &pdf_opts,
        )
        .map_err(|e| JsError::new(&e.to_string()))?;
        Ok(pdf_bytes)
    }
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub use bindings::*;

// SPDX-License-Identifier: MIT OR Apache-2.0

//! WebAssembly entry points for `sorane-gov-xml`.

use wasm_bindgen::prelude::*;

/// Inspect raw XML or ZIP bytes and return a JSON-serialized [`crate::GovDocument`].
#[wasm_bindgen]
pub fn inspect_xml_json(bytes: &[u8]) -> Result<String, JsValue> {
    let doc = crate::formats::inspect(bytes).map_err(|e| JsValue::from_str(&e.to_string()))?;
    serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Inspect raw XML or ZIP bytes and return rendered Markdown.
#[wasm_bindgen]
pub fn inspect_xml_markdown(bytes: &[u8]) -> Result<String, JsValue> {
    let doc = crate::formats::inspect(bytes).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(doc.to_markdown())
}

/// Transform and sanitize an official document ZIP package and return a JSON summary array.
#[cfg(all(feature = "xslt", feature = "zip"))]
#[wasm_bindgen]
pub fn render_package_json(bytes: &[u8]) -> Result<String, JsValue> {
    let engine = crate::xslt::PureRustXslt1Engine::new();
    let pkg = crate::package::render_official_package(
        bytes,
        &engine,
        &crate::xslt::XsltOptions::default(),
        &crate::sandbox::SandboxOptions::default(),
    )
    .map_err(|e| JsValue::from_str(&e.to_string()))?;

    let items: Vec<serde_json::Value> = pkg
        .documents
        .into_iter()
        .map(|d| {
            serde_json::json!({
                "path": d.path,
                "title": d.title,
                "doc_kind": d.doc_kind,
                "stylesheet_used": d.stylesheet_used,
                "rendered_via_xslt": d.rendered_via_xslt,
                "html": d.sanitized_html.html,
                "quirks_mode": d.sanitized_html.quirks_mode,
                "stripped_elements": d.sanitized_html.stripped_elements,
                "stripped_attributes": d.sanitized_html.stripped_attributes,
                "rewritten_links": d.sanitized_html.rewritten_links,
                "diagnostics": d.diagnostics,
            })
        })
        .collect();
    let payload = serde_json::json!({
        "documents": items,
        "package_entries": pkg.package_entries,
        "diagnostics": pkg.diagnostics,
    });
    serde_json::to_string(&payload).map_err(|e| JsValue::from_str(&e.to_string()))
}

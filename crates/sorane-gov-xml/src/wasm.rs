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

/// Inspect raw XML or ZIP bytes and return rendered HTML summary markup.
#[wasm_bindgen]
pub fn inspect_xml_html(bytes: &[u8]) -> Result<String, JsValue> {
    let doc = crate::formats::inspect(bytes).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(doc.to_html())
}

/// Inspect raw XML or ZIP bytes and return a summary SVG card.
#[wasm_bindgen]
pub fn inspect_xml_svg(bytes: &[u8]) -> Result<String, JsValue> {
    let doc = crate::formats::inspect(bytes).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(doc.to_summary_svg())
}

fn inspect_with_views_inner(bytes: &[u8], views_json: &str) -> Result<crate::GovDocument, JsValue> {
    let mut reg = crate::FormatRegistry::builtin();
    reg.register_views_json_str(views_json)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    reg.inspect(bytes)
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Inspect raw XML or ZIP bytes with one or more custom JSON view definitions (object or array)
/// and return a JSON-serialized [`crate::GovDocument`].
#[wasm_bindgen]
pub fn inspect_xml_with_views_json(bytes: &[u8], views_json: &str) -> Result<String, JsValue> {
    let doc = inspect_with_views_inner(bytes, views_json)?;
    serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Inspect raw XML or ZIP bytes with custom JSON view definitions and return rendered Markdown.
#[wasm_bindgen]
pub fn inspect_xml_with_views_markdown(bytes: &[u8], views_json: &str) -> Result<String, JsValue> {
    Ok(inspect_with_views_inner(bytes, views_json)?.to_markdown())
}

/// Inspect raw XML or ZIP bytes with custom JSON view definitions and return rendered HTML summary markup.
#[wasm_bindgen]
pub fn inspect_xml_with_views_html(bytes: &[u8], views_json: &str) -> Result<String, JsValue> {
    Ok(inspect_with_views_inner(bytes, views_json)?.to_html())
}

/// Transform a single XML document using an explicit XSL stylesheet and return a JSON summary.
#[cfg(feature = "xslt")]
#[wasm_bindgen]
pub fn render_xml_with_xsl_json(xml_bytes: &[u8], xsl_bytes: &[u8]) -> Result<String, JsValue> {
    let engine = crate::xslt::PureRustXslt1Engine::new();
    let doc = crate::package::render_xml_with_xsl(
        xml_bytes,
        xsl_bytes,
        None,
        &engine,
        &crate::xslt::XsltOptions::default(),
        &crate::sandbox::SandboxOptions::default(),
    )
    .map_err(|e| JsValue::from_str(&e.to_string()))?;

    let payload = serde_json::json!({
        "path": doc.path,
        "title": doc.title,
        "doc_kind": doc.doc_kind,
        "stylesheet_used": doc.stylesheet_used,
        "rendered_via_xslt": doc.rendered_via_xslt,
        "html": doc.sanitized_html.html,
        "quirks_mode": doc.sanitized_html.quirks_mode,
        "stripped_elements": doc.sanitized_html.stripped_elements,
        "stripped_attributes": doc.sanitized_html.stripped_attributes,
        "rewritten_links": doc.sanitized_html.rewritten_links,
        "diagnostics": doc.diagnostics,
    });
    serde_json::to_string(&payload).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Transform and sanitize an official document ZIP package and return a JSON summary object.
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

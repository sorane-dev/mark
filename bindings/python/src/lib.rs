// SPDX-License-Identifier: MIT OR Apache-2.0

#![forbid(unsafe_code)]

use pyo3::{exceptions::PyValueError, prelude::*};
use sorane_mark::{
    AiMarkdownOptions, ChunkOptions, LintOptions, RenderOptions, chunk as core_chunk,
    diff_specs as core_diff_specs, export_ai_markdown as core_export_ai,
    extract_specs as core_extract_specs, lint as core_lint, render as core_render,
    verify_decision_tables as core_verify_decisions,
};

fn parse_opt<T: serde::de::DeserializeOwned + Default>(raw: Option<&str>) -> PyResult<T> {
    match raw {
        Some(s) if !s.trim().is_empty() => {
            serde_json::from_str(s).map_err(|e| PyValueError::new_err(e.to_string()))
        }
        _ => Ok(T::default()),
    }
}

fn to_json_str<T: serde::Serialize>(val: &T) -> PyResult<String> {
    serde_json::to_string(val).map_err(|e| PyValueError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (source, options_json=None))]
fn render_json(source: &str, options_json: Option<&str>) -> PyResult<String> {
    let opts: RenderOptions = parse_opt(options_json)?;
    let doc = core_render(source, &opts).map_err(|e| PyValueError::new_err(e.to_string()))?;
    to_json_str(&doc)
}

#[pyfunction]
#[pyo3(signature = (source, options_json=None, lint_options_json=None))]
fn lint_json(
    source: &str,
    options_json: Option<&str>,
    lint_options_json: Option<&str>,
) -> PyResult<String> {
    let opts: RenderOptions = parse_opt(options_json)?;
    let lint_opts: LintOptions = parse_opt(lint_options_json)?;
    let report =
        core_lint(source, &opts, &lint_opts).map_err(|e| PyValueError::new_err(e.to_string()))?;
    to_json_str(&report)
}

#[pyfunction]
#[pyo3(signature = (source, options_json=None, chunk_options_json=None))]
fn chunks_json(
    source: &str,
    options_json: Option<&str>,
    chunk_options_json: Option<&str>,
) -> PyResult<String> {
    let opts: RenderOptions = parse_opt(options_json)?;
    let chunk_opts: ChunkOptions = parse_opt(chunk_options_json)?;
    let chunks =
        core_chunk(source, &opts, &chunk_opts).map_err(|e| PyValueError::new_err(e.to_string()))?;
    to_json_str(&chunks)
}

#[pyfunction]
#[pyo3(signature = (source, options_json=None, ai_options_json=None))]
fn export_ai_markdown_json(
    source: &str,
    options_json: Option<&str>,
    ai_options_json: Option<&str>,
) -> PyResult<String> {
    let opts: RenderOptions = parse_opt(options_json)?;
    let ai_opts: AiMarkdownOptions = parse_opt(ai_options_json)?;
    let exported =
        core_export_ai(source, &opts, &ai_opts).map_err(|e| PyValueError::new_err(e.to_string()))?;
    to_json_str(&exported)
}

#[pyfunction]
#[pyo3(signature = (source, options_json=None))]
fn extract_specs_json(source: &str, options_json: Option<&str>) -> PyResult<String> {
    let opts: RenderOptions = parse_opt(options_json)?;
    let specs =
        core_extract_specs(source, &opts).map_err(|e| PyValueError::new_err(e.to_string()))?;
    to_json_str(&specs)
}

#[pyfunction]
#[pyo3(signature = (source, options_json=None))]
fn verify_decision_tables_json(source: &str, options_json: Option<&str>) -> PyResult<String> {
    let opts: RenderOptions = parse_opt(options_json)?;
    let report =
        core_verify_decisions(source, &opts).map_err(|e| PyValueError::new_err(e.to_string()))?;
    to_json_str(&report)
}

#[pyfunction]
#[pyo3(signature = (before, after, options_json=None))]
fn diff_specs_json(before: &str, after: &str, options_json: Option<&str>) -> PyResult<String> {
    let opts: RenderOptions = parse_opt(options_json)?;
    let report =
        core_diff_specs(before, after, &opts).map_err(|e| PyValueError::new_err(e.to_string()))?;
    to_json_str(&report)
}

#[pymodule]
fn _native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(render_json, m)?)?;
    m.add_function(wrap_pyfunction!(lint_json, m)?)?;
    m.add_function(wrap_pyfunction!(chunks_json, m)?)?;
    m.add_function(wrap_pyfunction!(export_ai_markdown_json, m)?)?;
    m.add_function(wrap_pyfunction!(extract_specs_json, m)?)?;
    m.add_function(wrap_pyfunction!(verify_decision_tables_json, m)?)?;
    m.add_function(wrap_pyfunction!(diff_specs_json, m)?)?;
    Ok(())
}

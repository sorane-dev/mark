// SPDX-License-Identifier: MIT OR Apache-2.0

//! Structured technical specification fences for the sorane stack:
//! - `algorithm`: deterministic algorithm / normative procedure specification
//! - `error-codes` (alias `diagnostics`): error & diagnostic code registry with `#err-*` anchors
//! - `limits` (alias `security-budgets`): bounded resource & DoS security limit specification
//! - `compat-matrix` (alias `feature-matrix`): target/profile compatibility & conformance matrix

use std::fmt::Write as _;

use serde_json::{Value, json};

use crate::{
    analysis::spec_extract::{
        ExtractedEntity, ExtractedFinding, SpecBlockExtraction, entity_anchor_id,
        sanitize_anchor_token,
    },
    inline::escape,
    metadata::parse_json_or_yaml_value,
};

use super::{MAX_SPEC_ROWS, Rendered, nonempty_attr, text};

fn str_val(v: &Value) -> &str {
    v.as_str().map(str::trim).unwrap_or("")
}

fn scalar_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn string_list(v: &Value) -> Vec<String> {
    match v {
        Value::Array(arr) => arr
            .iter()
            .map(scalar_string)
            .filter(|s| !s.is_empty())
            .collect(),
        Value::String(s) => s
            .split([',', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn severity_class(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "fatal" | "critical" | "error" | "err" => "sorane-badge-error",
        "warn" | "warning" => "sorane-badge-warn",
        "info" | "note" | "advisory" => "sorane-badge-info",
        _ => "sorane-badge-neutral",
    }
}

fn compat_badge(raw: &str) -> (&'static str, String) {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "supported" | "yes" | "full" | "pass" | "true" | "✓" => {
            ("sorane-compat-supported", "Supported".to_owned())
        }
        "partial" | "limited" | "subset" => ("sorane-compat-partial", "Partial".to_owned()),
        "experimental" | "preview" | "beta" => {
            ("sorane-compat-experimental", "Experimental".to_owned())
        }
        "planned" | "roadmap" | "todo" => ("sorane-compat-planned", "Planned".to_owned()),
        "out-of-scope" | "unsupported" | "no" | "none" | "false" | "n/a" | "-" => (
            "sorane-compat-unsupported",
            if lower == "out-of-scope" {
                "Out of scope".to_owned()
            } else if lower == "n/a" {
                "N/A".to_owned()
            } else {
                "Unsupported".to_owned()
            },
        ),
        _ => ("sorane-compat-neutral", trimmed.to_owned()),
    }
}

// =========================================================================
// B1: `algorithm` fence
// =========================================================================

pub(super) fn render_algorithm(source: &str, attrs: &str) -> Rendered {
    let root = parse_json_or_yaml_value(source, true)
        .map(|(v, _)| v)
        .map_err(|e| e.to_string())?;
    let obj = root
        .as_object()
        .ok_or("algorithm fence expects a YAML/JSON object")?;
    let id = str_val(obj.get("id").unwrap_or(&Value::Null));
    let title = nonempty_attr(attrs, "title")
        .or_else(|| {
            let t = str_val(
                obj.get("title")
                    .or_else(|| obj.get("name"))
                    .unwrap_or(&Value::Null),
            );
            (!t.is_empty()).then(|| t.to_owned())
        })
        .unwrap_or_else(|| {
            if id.is_empty() {
                "Algorithm".to_owned()
            } else {
                id.to_owned()
            }
        });
    let anchor = if !id.is_empty() {
        if id.starts_with("algo:") {
            id.to_owned()
        } else {
            format!("algo:{}", sanitize_anchor_token(id))
        }
    } else {
        format!("algo:{}", sanitize_anchor_token(&title))
    };

    let inputs = obj.get("inputs").map(string_list).unwrap_or_default();
    let outputs = obj.get("outputs").map(string_list).unwrap_or_default();
    let preconditions = obj
        .get("preconditions")
        .map(string_list)
        .unwrap_or_default();
    let invariants = obj.get("invariants").map(string_list).unwrap_or_default();
    let complexity = str_val(obj.get("complexity").unwrap_or(&Value::Null));
    let steps = obj
        .get("steps")
        .and_then(Value::as_array)
        .ok_or("algorithm fence requires a `steps` list")?;
    if steps.is_empty() {
        return Err("algorithm `steps` list must not be empty".into());
    }
    if steps.len() > MAX_SPEC_ROWS {
        return Err("algorithm exceeds 1024 steps".into());
    }

    let mut html = format!(
        "<section class=\"spec-preview sorane-algorithm\" id=\"{}\" data-sorane-algo-id=\"{}\">\n<header class=\"sorane-algo-header\"><span class=\"sorane-algo-badge\">Algorithm</span>",
        escape(&anchor),
        escape(if id.is_empty() { &title } else { id }),
    );
    if !id.is_empty() {
        let _ = write!(html, "<span class=\"sorane-algo-id\">{}</span>", escape(id));
    }
    let _ = write!(
        html,
        "<span class=\"sorane-algo-title\">{}</span>",
        escape(&title)
    );
    if !complexity.is_empty() {
        let _ = write!(
            html,
            "<span class=\"sorane-algo-complexity\">{}</span>",
            escape(complexity)
        );
    }
    html.push_str("</header>\n");

    if !inputs.is_empty()
        || !outputs.is_empty()
        || !preconditions.is_empty()
        || !invariants.is_empty()
    {
        html.push_str("<dl class=\"sorane-algo-signature\">");
        if !inputs.is_empty() {
            let _ = write!(
                html,
                "<dt>Inputs</dt><dd>{}</dd>",
                escape(&inputs.join(", "))
            );
        }
        if !outputs.is_empty() {
            let _ = write!(
                html,
                "<dt>Outputs</dt><dd>{}</dd>",
                escape(&outputs.join(", "))
            );
        }
        if !preconditions.is_empty() {
            let _ = write!(
                html,
                "<dt>Preconditions</dt><dd>{}</dd>",
                escape(&preconditions.join("; "))
            );
        }
        if !invariants.is_empty() {
            let _ = write!(
                html,
                "<dt>Invariants</dt><dd>{}</dd>",
                escape(&invariants.join("; "))
            );
        }
        html.push_str("</dl>\n");
    }

    html.push_str("<ol class=\"sorane-algo-steps\">\n");
    for step in steps {
        render_algo_step(&mut html, step, 0);
    }
    html.push_str("</ol>\n</section>\n");
    Ok(html)
}

fn render_algo_step(out: &mut String, step: &Value, depth: usize) {
    if depth >= 6 {
        return;
    }
    match step {
        Value::String(s) => {
            let _ = writeln!(out, "<li>{}</li>", escape(s.trim()));
        }
        Value::Object(map) => {
            let label = str_val(map.get("id").unwrap_or(&Value::Null));
            let text_body = str_val(
                map.get("text")
                    .or_else(|| map.get("action"))
                    .or_else(|| map.get("step"))
                    .or_else(|| map.get("if"))
                    .unwrap_or(&Value::Null),
            );
            let error_ref = str_val(map.get("error").unwrap_or(&Value::Null));
            if !label.is_empty() {
                let _ = write!(
                    out,
                    "<li id=\"step-{}\"><span class=\"sorane-algo-step-id\">{}</span> ",
                    escape(&sanitize_anchor_token(label)),
                    escape(label)
                );
            } else {
                out.push_str("<li>");
            }
            if map.contains_key("if") && !text_body.is_empty() {
                let _ = write!(out, "<strong>If</strong> {}: ", escape(text_body));
                let then_val = str_val(map.get("then").unwrap_or(&Value::Null));
                if !then_val.is_empty() {
                    out.push_str(&escape(then_val));
                }
            } else {
                out.push_str(&escape(text_body));
            }
            if !error_ref.is_empty() {
                let _ = write!(
                    out,
                    " <code class=\"sorane-algo-err\">{}</code>",
                    escape(error_ref)
                );
            }
            if let Some(sub) = map
                .get("steps")
                .or_else(|| map.get("substeps"))
                .and_then(Value::as_array)
                && !sub.is_empty()
            {
                out.push_str("\n<ol class=\"sorane-algo-substeps\">\n");
                for child in sub {
                    render_algo_step(out, child, depth + 1);
                }
                out.push_str("</ol>\n");
            }
            out.push_str("</li>\n");
        }
        other => {
            let s = scalar_string(other);
            if !s.is_empty() {
                let _ = writeln!(out, "<li>{}</li>", escape(&s));
            }
        }
    }
}

pub(super) fn summarize_algorithm_plain_text(source: &str) -> Option<String> {
    let root = parse_json_or_yaml_value(source, true)
        .map(|(v, _)| v)
        .ok()?;
    let obj = root.as_object()?;
    let id = str_val(obj.get("id").unwrap_or(&Value::Null));
    let title = str_val(
        obj.get("title")
            .or_else(|| obj.get("name"))
            .unwrap_or(&Value::Null),
    );
    let steps = obj.get("steps").and_then(Value::as_array)?;
    let mut lines = Vec::new();
    let header = match (id.is_empty(), title.is_empty()) {
        (false, false) => format!("[Algorithm {id}] {title}"),
        (false, true) => format!("[Algorithm {id}]"),
        (true, false) => format!("[Algorithm] {title}"),
        (true, true) => "[Algorithm]".to_owned(),
    };
    lines.push(header);
    for (idx, step) in steps.iter().enumerate() {
        let s = match step {
            Value::String(s) => s.trim().to_owned(),
            Value::Object(m) => str_val(
                m.get("text")
                    .or_else(|| m.get("action"))
                    .or_else(|| m.get("step"))
                    .or_else(|| m.get("if"))
                    .unwrap_or(&Value::Null),
            )
            .to_owned(),
            other => scalar_string(other),
        };
        if !s.is_empty() {
            lines.push(format!("{}. {s}", idx + 1));
        }
    }
    Some(lines.join("\n"))
}

pub(super) fn extract_algorithm(source: &str) -> SpecBlockExtraction {
    let root = match parse_json_or_yaml_value(source, true).map(|(v, _)| v) {
        Ok(v) => v,
        Err(e) => return SpecBlockExtraction::from_error(e.to_string()),
    };
    let Some(obj) = root.as_object() else {
        return SpecBlockExtraction::from_error("algorithm fence expects a YAML/JSON object");
    };
    let id = str_val(obj.get("id").unwrap_or(&Value::Null));
    let title = str_val(
        obj.get("title")
            .or_else(|| obj.get("name"))
            .unwrap_or(&Value::Null),
    );
    let entity_id = if !id.is_empty() {
        id.to_owned()
    } else if !title.is_empty() {
        sanitize_anchor_token(title)
    } else {
        "algorithm".to_owned()
    };
    let anchor = if entity_id.starts_with("algo:") {
        entity_id.clone()
    } else {
        format!("algo:{}", sanitize_anchor_token(&entity_id))
    };
    let step_count = obj
        .get("steps")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let mut findings = Vec::new();
    if step_count == 0 {
        findings.push(ExtractedFinding {
            severity: "error".into(),
            title: "Empty algorithm steps".into(),
            subject: entity_id.clone(),
            detail: "algorithm block must define at least one step".into(),
        });
    }
    let entities = vec![ExtractedEntity {
        kind: "algorithm".into(),
        id: entity_id.clone(),
        anchor: Some(anchor),
        label: (!title.is_empty()).then(|| title.to_owned()),
        references: Vec::new(),
    }];
    SpecBlockExtraction::ok(
        (!title.is_empty()).then(|| title.to_owned()),
        entities,
        findings,
        json!({
            "id": entity_id,
            "title": title,
            "inputs": obj.get("inputs").map(string_list).unwrap_or_default(),
            "outputs": obj.get("outputs").map(string_list).unwrap_or_default(),
            "invariants": obj.get("invariants").map(string_list).unwrap_or_default(),
            "step_count": step_count,
        }),
    )
}

// =========================================================================
// B2: `error-codes` / `diagnostics` fence
// =========================================================================

fn parse_error_code_rows(root: &Value) -> Result<(Option<String>, &[Value]), String> {
    if let Some(arr) = root.as_array() {
        return Ok((None, arr.as_slice()));
    }
    if let Some(obj) = root.as_object() {
        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let rows = obj
            .get("codes")
            .or_else(|| obj.get("errors"))
            .or_else(|| obj.get("diagnostics"))
            .or_else(|| obj.get("items"))
            .and_then(Value::as_array)
            .ok_or("error-codes fence requires a list or object with `codes` / `errors` / `diagnostics`")?;
        return Ok((title, rows.as_slice()));
    }
    Err("error-codes fence expects a YAML/JSON list or object".into())
}

pub(super) fn render_error_codes(source: &str, attrs: &str) -> Rendered {
    let root = parse_json_or_yaml_value(source, true)
        .map(|(v, _)| v)
        .map_err(|e| e.to_string())?;
    let (doc_title, rows) = parse_error_code_rows(&root)?;
    if rows.is_empty() {
        return Err("error-codes fence must contain at least one entry".into());
    }
    if rows.len() > MAX_SPEC_ROWS {
        return Err("error-codes fence exceeds 1024 entries".into());
    }
    let title = nonempty_attr(attrs, "title")
        .or(doc_title)
        .unwrap_or_else(|| "Error & Diagnostic Codes".to_owned());

    let mut html = format!(
        "<section class=\"spec-preview sorane-error-codes\" data-sorane-block=\"error-codes\">\n<header class=\"sorane-spec-header\"><span class=\"sorane-spec-badge\">Error Codes</span><span class=\"sorane-spec-title\">{}</span><span class=\"sorane-spec-count\">{} codes</span></header>\n<table class=\"sorane-spec-table\"><thead><tr><th>Code</th><th>Severity</th><th>Status</th><th>Cause &amp; Remediation</th></tr></thead><tbody>\n",
        escape(&title),
        rows.len()
    );

    for row in rows {
        let code = str_val(
            row.get("code")
                .or_else(|| row.get("id"))
                .unwrap_or(&Value::Null),
        );
        if code.is_empty() {
            return Err("each error-codes entry requires a non-empty `code`".into());
        }
        let anchor = entity_anchor_id("error_code", code);
        let name = str_val(
            row.get("name")
                .or_else(|| row.get("title"))
                .unwrap_or(&Value::Null),
        );
        let severity = {
            let s = str_val(row.get("severity").unwrap_or(&Value::Null));
            if s.is_empty() { "error" } else { s }
        };
        let exit_code = scalar_string(row.get("exit_code").unwrap_or(&Value::Null));
        let http_status = scalar_string(row.get("http_status").unwrap_or(&Value::Null));
        let recoverable = row.get("recoverable").and_then(Value::as_bool);
        let since = str_val(row.get("since").unwrap_or(&Value::Null));
        let cause = str_val(
            row.get("cause")
                .or_else(|| row.get("message"))
                .or_else(|| row.get("description"))
                .or_else(|| row.get("summary"))
                .unwrap_or(&Value::Null),
        );
        let remediation = str_val(
            row.get("remediation")
                .or_else(|| row.get("recovery"))
                .or_else(|| row.get("action"))
                .or_else(|| row.get("fix"))
                .unwrap_or(&Value::Null),
        );

        let mut status_parts = Vec::new();
        if !http_status.is_empty() {
            status_parts.push(format!("HTTP {http_status}"));
        }
        if !exit_code.is_empty() {
            status_parts.push(format!("exit {exit_code}"));
        }
        if let Some(rec) = recoverable {
            status_parts.push(if rec {
                "recoverable".to_owned()
            } else {
                "fatal".to_owned()
            });
        }
        if !since.is_empty() {
            status_parts.push(format!("since {since}"));
        }

        let _ = write!(
            html,
            "<tr id=\"{}\" data-sorane-err-code=\"{}\"><td><code>{}</code>",
            escape(&anchor),
            escape(code),
            escape(code),
        );
        if !name.is_empty() {
            let _ = write!(
                html,
                "<div class=\"sorane-err-name\">{}</div>",
                escape(name)
            );
        }
        let _ = write!(
            html,
            "</td><td><span class=\"sorane-badge {}\">{}</span></td><td>{}</td><td>",
            severity_class(severity),
            escape(severity),
            escape(&status_parts.join(" · "))
        );
        if !cause.is_empty() {
            let _ = write!(
                html,
                "<div class=\"sorane-err-cause\">{}</div>",
                escape(cause)
            );
        }
        if !remediation.is_empty() {
            let _ = write!(
                html,
                "<div class=\"sorane-err-remediation\"><strong>Remediation:</strong> {}</div>",
                escape(remediation)
            );
        }
        html.push_str("</td></tr>\n");
    }

    html.push_str("</tbody></table>\n</section>\n");
    Ok(html)
}

pub(super) fn summarize_error_codes_plain_text(source: &str) -> Option<String> {
    let root = parse_json_or_yaml_value(source, true)
        .map(|(v, _)| v)
        .ok()?;
    let (title, rows) = parse_error_code_rows(&root).ok()?;
    let mut lines = vec![format!(
        "[Error Codes] {}",
        title.as_deref().unwrap_or("Registry")
    )];
    for row in rows {
        let code = str_val(
            row.get("code")
                .or_else(|| row.get("id"))
                .unwrap_or(&Value::Null),
        );
        if code.is_empty() {
            continue;
        }
        let sev = str_val(row.get("severity").unwrap_or(&Value::Null));
        let cause = str_val(
            row.get("cause")
                .or_else(|| row.get("description"))
                .unwrap_or(&Value::Null),
        );
        lines.push(format!("- {code} ({sev}): {cause}"));
    }
    Some(lines.join("\n"))
}

pub(super) fn extract_error_codes(source: &str) -> SpecBlockExtraction {
    let root = match parse_json_or_yaml_value(source, true).map(|(v, _)| v) {
        Ok(v) => v,
        Err(e) => return SpecBlockExtraction::from_error(e.to_string()),
    };
    let (title, rows) = match parse_error_code_rows(&root) {
        Ok(r) => r,
        Err(e) => return SpecBlockExtraction::from_error(e),
    };
    let mut entities = Vec::new();
    let mut findings = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut extracted_rows = Vec::new();
    for row in rows {
        let code = str_val(
            row.get("code")
                .or_else(|| row.get("id"))
                .unwrap_or(&Value::Null),
        );
        if code.is_empty() {
            continue;
        }
        if !seen.insert(code.to_owned()) {
            findings.push(ExtractedFinding {
                severity: "warning".into(),
                title: "Duplicate error code".into(),
                subject: code.to_owned(),
                detail: format!("error code `{code}` is declared more than once"),
            });
        }
        let name = str_val(
            row.get("name")
                .or_else(|| row.get("title"))
                .unwrap_or(&Value::Null),
        );
        let severity = {
            let s = str_val(row.get("severity").unwrap_or(&Value::Null));
            if s.is_empty() { "error" } else { s }
        };
        let remediation = str_val(
            row.get("remediation")
                .or_else(|| row.get("action"))
                .unwrap_or(&Value::Null),
        );
        if severity.eq_ignore_ascii_case("error") && remediation.is_empty() {
            findings.push(ExtractedFinding {
                severity: "info".into(),
                title: "Missing remediation guidance".into(),
                subject: code.to_owned(),
                detail: format!("error code `{code}` does not specify remediation"),
            });
        }
        entities.push(ExtractedEntity {
            kind: "error_code".into(),
            id: code.to_owned(),
            anchor: Some(entity_anchor_id("error_code", code)),
            label: if name.is_empty() {
                Some(code.to_owned())
            } else {
                Some(format!("{code} ({name})"))
            },
            references: Vec::new(),
        });
        extracted_rows.push(json!({
            "code": code,
            "name": name,
            "severity": severity,
            "http_status": row.get("http_status").cloned().unwrap_or(Value::Null),
            "exit_code": row.get("exit_code").cloned().unwrap_or(Value::Null),
            "recoverable": row.get("recoverable").cloned().unwrap_or(Value::Null),
            "since": str_val(row.get("since").unwrap_or(&Value::Null)),
        }));
    }
    SpecBlockExtraction::ok(
        title,
        entities,
        findings,
        json!({ "codes": extracted_rows }),
    )
}

// =========================================================================
// B3: `limits` / `security-budgets` fence
// =========================================================================

fn parse_limits_rows(root: &Value) -> Result<(Option<String>, &[Value]), String> {
    if let Some(arr) = root.as_array() {
        return Ok((None, arr.as_slice()));
    }
    if let Some(obj) = root.as_object() {
        let title = obj
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let rows = obj
            .get("limits")
            .or_else(|| obj.get("budgets"))
            .or_else(|| obj.get("items"))
            .and_then(Value::as_array)
            .ok_or("limits fence requires a list or object with `limits` / `budgets`")?;
        return Ok((title, rows.as_slice()));
    }
    Err("limits fence expects a YAML/JSON list or object".into())
}

pub(super) fn render_limits(source: &str, attrs: &str) -> Rendered {
    let root = parse_json_or_yaml_value(source, true)
        .map(|(v, _)| v)
        .map_err(|e| e.to_string())?;
    let (doc_title, rows) = parse_limits_rows(&root)?;
    if rows.is_empty() {
        return Err("limits fence must contain at least one entry".into());
    }
    if rows.len() > MAX_SPEC_ROWS {
        return Err("limits fence exceeds 1024 entries".into());
    }
    let title = nonempty_attr(attrs, "title")
        .or(doc_title)
        .unwrap_or_else(|| "Security & Resource Budgets".to_owned());

    let mut html = format!(
        "<section class=\"spec-preview sorane-limits\" data-sorane-block=\"limits\">\n<header class=\"sorane-spec-header\"><span class=\"sorane-spec-badge\">Security Budgets</span><span class=\"sorane-spec-title\">{}</span><span class=\"sorane-spec-count\">{} limits</span></header>\n<table class=\"sorane-spec-table\"><thead><tr><th>Constant / Limit</th><th>Component</th><th>Bound</th><th>Policy</th><th>On Exceed / Rationale</th></tr></thead><tbody>\n",
        escape(&title),
        rows.len()
    );

    for row in rows {
        let name = str_val(
            row.get("constant")
                .or_else(|| row.get("name"))
                .or_else(|| row.get("id"))
                .unwrap_or(&Value::Null),
        );
        if name.is_empty() {
            return Err("each limits entry requires a `name` or `constant`".into());
        }
        let anchor = format!("limit-{}", sanitize_anchor_token(name));
        let component = str_val(row.get("component").unwrap_or(&Value::Null));
        let limit_val = scalar_string(
            row.get("limit")
                .or_else(|| row.get("value"))
                .or_else(|| row.get("max"))
                .unwrap_or(&Value::Null),
        );
        let unit = str_val(row.get("unit").unwrap_or(&Value::Null));
        let bound_str = if unit.is_empty() {
            limit_val
        } else {
            format!("{limit_val} {unit}")
        };
        let configurable = match row.get("configurable") {
            Some(Value::Bool(true)) => "configurable",
            Some(Value::Bool(false)) => "fixed",
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim(),
            _ => "fixed",
        };
        let on_exceed = str_val(
            row.get("on_exceed")
                .or_else(|| row.get("error"))
                .unwrap_or(&Value::Null),
        );
        let rationale = str_val(
            row.get("rationale")
                .or_else(|| row.get("description"))
                .unwrap_or(&Value::Null),
        );

        let policy_cls = if configurable.eq_ignore_ascii_case("fixed") {
            "sorane-badge-warn"
        } else {
            "sorane-badge-info"
        };
        let _ = write!(
            html,
            "<tr id=\"{}\"><td><code>{}</code></td><td>{}</td><td><strong>{}</strong></td><td><span class=\"sorane-badge {policy_cls}\">{}</span></td><td>",
            escape(&anchor),
            escape(name),
            escape(component),
            escape(&bound_str),
            escape(configurable)
        );
        if !on_exceed.is_empty() {
            let _ = write!(html, "<div><code>{}</code></div>", escape(on_exceed));
        }
        if !rationale.is_empty() {
            let _ = write!(
                html,
                "<div class=\"sorane-limit-rationale\">{}</div>",
                escape(rationale)
            );
        }
        html.push_str("</td></tr>\n");
    }

    html.push_str("</tbody></table>\n</section>\n");
    Ok(html)
}

pub(super) fn summarize_limits_plain_text(source: &str) -> Option<String> {
    let root = parse_json_or_yaml_value(source, true)
        .map(|(v, _)| v)
        .ok()?;
    let (title, rows) = parse_limits_rows(&root).ok()?;
    let mut lines = vec![format!(
        "[Limits] {}",
        title.as_deref().unwrap_or("Security Budgets")
    )];
    for row in rows {
        let name = str_val(
            row.get("constant")
                .or_else(|| row.get("name"))
                .unwrap_or(&Value::Null),
        );
        let val = scalar_string(
            row.get("limit")
                .or_else(|| row.get("value"))
                .unwrap_or(&Value::Null),
        );
        let unit = str_val(row.get("unit").unwrap_or(&Value::Null));
        if !name.is_empty() {
            lines.push(format!("- {name}: {val} {unit}").trim_end().to_owned());
        }
    }
    Some(lines.join("\n"))
}

pub(super) fn extract_limits(source: &str) -> SpecBlockExtraction {
    let root = match parse_json_or_yaml_value(source, true).map(|(v, _)| v) {
        Ok(v) => v,
        Err(e) => return SpecBlockExtraction::from_error(e.to_string()),
    };
    let (title, rows) = match parse_limits_rows(&root) {
        Ok(r) => r,
        Err(e) => return SpecBlockExtraction::from_error(e),
    };
    let mut entities = Vec::new();
    let mut extracted = Vec::new();
    for row in rows {
        let name = str_val(
            row.get("constant")
                .or_else(|| row.get("name"))
                .or_else(|| row.get("id"))
                .unwrap_or(&Value::Null),
        );
        if name.is_empty() {
            continue;
        }
        let val = scalar_string(
            row.get("limit")
                .or_else(|| row.get("value"))
                .or_else(|| row.get("max"))
                .unwrap_or(&Value::Null),
        );
        let unit = str_val(row.get("unit").unwrap_or(&Value::Null));
        entities.push(ExtractedEntity {
            kind: "limit".into(),
            id: name.to_owned(),
            anchor: Some(format!("limit-{}", sanitize_anchor_token(name))),
            label: Some(format!("{name} = {val} {unit}").trim().to_owned()),
            references: Vec::new(),
        });
        extracted.push(json!({
            "name": name,
            "component": str_val(row.get("component").unwrap_or(&Value::Null)),
            "limit": val,
            "unit": unit,
            "configurable": row.get("configurable").cloned().unwrap_or(Value::Bool(false)),
            "on_exceed": str_val(row.get("on_exceed").or_else(|| row.get("error")).unwrap_or(&Value::Null)),
        }));
    }
    SpecBlockExtraction::ok(title, entities, Vec::new(), json!({ "limits": extracted }))
}

// =========================================================================
// B4: `compat-matrix` / `feature-matrix` fence
// =========================================================================

pub(super) fn render_compat_matrix(source: &str, attrs: &str) -> Rendered {
    let root = parse_json_or_yaml_value(source, true)
        .map(|(v, _)| v)
        .map_err(|e| e.to_string())?;
    let obj = root
        .as_object()
        .ok_or("compat-matrix fence expects a YAML/JSON object")?;
    let columns: Vec<String> = obj
        .get("columns")
        .or_else(|| obj.get("targets"))
        .or_else(|| obj.get("profiles"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(scalar_string)
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let rows = obj
        .get("rows")
        .or_else(|| obj.get("features"))
        .and_then(Value::as_array)
        .ok_or("compat-matrix fence requires a `rows` / `features` array")?;
    if rows.is_empty() {
        return Err("compat-matrix `rows` must not be empty".into());
    }
    if rows.len() > MAX_SPEC_ROWS {
        return Err("compat-matrix exceeds 1024 rows".into());
    }
    let effective_cols: Vec<String> = if !columns.is_empty() {
        columns
    } else {
        // Infer columns deterministically from first row's `cells` / `support` map.
        rows[0]
            .get("cells")
            .or_else(|| rows[0].get("support"))
            .and_then(Value::as_object)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    };
    if effective_cols.is_empty() {
        return Err("compat-matrix requires `columns` / `targets` or object-keyed `cells`".into());
    }

    let title = nonempty_attr(attrs, "title")
        .or_else(|| {
            let t = text(obj.get("title").unwrap_or(&Value::Null));
            (!t.is_empty()).then(|| t.to_owned())
        })
        .unwrap_or_else(|| "Compatibility Matrix".to_owned());

    let mut html = format!(
        "<section class=\"spec-preview sorane-compat-matrix\" data-sorane-block=\"compat-matrix\">\n<header class=\"sorane-spec-header\"><span class=\"sorane-spec-badge\">Compatibility</span><span class=\"sorane-spec-title\">{}</span></header>\n<table class=\"sorane-spec-table sorane-compat-table\"><thead><tr><th>Feature</th>",
        escape(&title)
    );
    for col in &effective_cols {
        let _ = write!(html, "<th>{}</th>", escape(col));
    }
    let has_notes = rows.iter().any(|r| {
        !str_val(
            r.get("notes")
                .or_else(|| r.get("note"))
                .unwrap_or(&Value::Null),
        )
        .is_empty()
    });
    if has_notes {
        html.push_str("<th>Notes</th>");
    }
    html.push_str("</tr></thead><tbody>\n");

    for row in rows {
        let feature = str_val(
            row.get("feature")
                .or_else(|| row.get("name"))
                .unwrap_or(&Value::Null),
        );
        let req = str_val(
            row.get("req")
                .or_else(|| row.get("requirement"))
                .unwrap_or(&Value::Null),
        );
        let _ = write!(html, "<tr><td><strong>{}</strong>", escape(feature));
        if !req.is_empty() {
            let _ = write!(
                html,
                " <code class=\"sorane-compat-req\">{}</code>",
                escape(req)
            );
        }
        html.push_str("</td>");
        let cell_map = row
            .get("cells")
            .or_else(|| row.get("support"))
            .and_then(Value::as_object);
        let cell_arr = row
            .get("cells")
            .or_else(|| row.get("support"))
            .and_then(Value::as_array);
        for (idx, col) in effective_cols.iter().enumerate() {
            let raw_val = cell_map
                .and_then(|m| m.get(col))
                .or_else(|| cell_arr.and_then(|a| a.get(idx)))
                .or_else(|| row.get(col))
                .map(scalar_string)
                .unwrap_or_default();
            let (cls, label) = compat_badge(&raw_val);
            let _ = write!(
                html,
                "<td><span class=\"sorane-badge {cls}\">{}</span></td>",
                escape(&label)
            );
        }
        if has_notes {
            let note = str_val(
                row.get("notes")
                    .or_else(|| row.get("note"))
                    .unwrap_or(&Value::Null),
            );
            let _ = write!(html, "<td>{}</td>", escape(note));
        }
        html.push_str("</tr>\n");
    }
    html.push_str("</tbody></table>\n</section>\n");
    Ok(html)
}

pub(super) fn summarize_compat_matrix_plain_text(source: &str) -> Option<String> {
    let root = parse_json_or_yaml_value(source, true)
        .map(|(v, _)| v)
        .ok()?;
    let obj = root.as_object()?;
    let title = str_val(obj.get("title").unwrap_or(&Value::Null));
    let rows = obj
        .get("rows")
        .or_else(|| obj.get("features"))
        .and_then(Value::as_array)?;
    let mut lines = vec![format!(
        "[Compatibility Matrix] {}",
        if title.is_empty() { "Summary" } else { title }
    )];
    for row in rows {
        let feat = str_val(
            row.get("feature")
                .or_else(|| row.get("name"))
                .unwrap_or(&Value::Null),
        );
        if !feat.is_empty() {
            lines.push(format!("- {feat}"));
        }
    }
    Some(lines.join("\n"))
}

pub(super) fn extract_compat_matrix(source: &str) -> SpecBlockExtraction {
    let root = match parse_json_or_yaml_value(source, true).map(|(v, _)| v) {
        Ok(v) => v,
        Err(e) => return SpecBlockExtraction::from_error(e.to_string()),
    };
    let Some(obj) = root.as_object() else {
        return SpecBlockExtraction::from_error("compat-matrix expects a YAML/JSON object");
    };
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let rows = obj
        .get("rows")
        .or_else(|| obj.get("features"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut entities = Vec::new();
    for row in &rows {
        let feat = str_val(
            row.get("feature")
                .or_else(|| row.get("name"))
                .unwrap_or(&Value::Null),
        );
        if feat.is_empty() {
            continue;
        }
        let req = str_val(
            row.get("req")
                .or_else(|| row.get("requirement"))
                .unwrap_or(&Value::Null),
        );
        entities.push(ExtractedEntity {
            kind: "compat_feature".into(),
            id: sanitize_anchor_token(feat),
            anchor: None,
            label: Some(feat.to_owned()),
            references: if req.is_empty() {
                Vec::new()
            } else {
                vec![format!("req:{req}")]
            },
        });
    }
    SpecBlockExtraction::ok(
        title,
        entities,
        Vec::new(),
        json!({ "row_count": rows.len(), "rows": rows }),
    )
}

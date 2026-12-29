// SPDX-License-Identifier: MIT OR Apache-2.0

//! Standards-authoring utilities: `ui-spec` × `browser` `data-spec-id` cross-checking,
//! SDO normative linting (RFC 2119 / RFC 8174, ISO/IEC Directives Part 2, ISO 10241-1
//! `terms`, ABNF / CDDL undefined rules), and RFC 7991 `xml2rfc v3` XML export.

use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::{
    DocumentBlock, DocumentInline, DocumentIr, LintSeverity, MetadataError, RenderOptions,
    SelectedBody, TextSpan, analysis::analyze::LineIndex, inline::escape,
    metadata::parse_json_or_yaml_value, parse_document, select_body,
};

static DATA_SPEC_ID_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"data-spec-id\s*=\s*["']([^"']+)["']"#).expect("valid regex"));
static RFC_KW_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(MUST NOT|SHALL NOT|SHOULD NOT|NOT RECOMMENDED|REQUIRED|RECOMMENDED|OPTIONAL|MUST|SHALL|SHOULD|MAY)\b",
    )
    .expect("valid regex")
});
static ISO_BAD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(must|will|can)\b").expect("valid regex"));
static RFC_LOWER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(must|shall|should|may)\b").expect("valid regex"));
static ABNF_DEF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Za-z][A-Za-z0-9-]*)\s*=/?").expect("valid regex"));
static ABNF_TOK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b([A-Za-z][A-Za-z0-9-]*)\b").expect("valid regex"));
static CDDL_DEF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([A-Za-z_@][A-Za-z0-9_@.-]*)\s*(?://|/)?=").expect("valid regex")
});
static CDDL_TOK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b([A-Za-z_][A-Za-z0-9_-]*)\b").expect("valid regex"));

/// Cross-reference report comparing `ui-spec`/`screen-spec` declared IDs with
/// `browser html` `data-spec-id` annotations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UiSpecCrossCheck {
    pub declared_ids: Vec<String>,
    pub annotated_ids: Vec<String>,
    pub missing_in_spec: Vec<String>,
    pub unused_in_mockup: Vec<String>,
}

/// Compare IDs declared in `ui-spec`/`screen-spec` fences with `data-spec-id="..."`
/// attributes inside `browser` HTML mockups.
pub fn check_ui_spec_cross_references(
    source: &str,
    options: &RenderOptions,
) -> Result<UiSpecCrossCheck, MetadataError> {
    let ir = parse_document(source, options)?;
    Ok(check_ui_spec_cross_references_with_ir(&ir))
}

pub(crate) fn check_ui_spec_cross_references_with_ir(ir: &DocumentIr) -> UiSpecCrossCheck {
    let mut declared = BTreeSet::new();
    let mut annotated = BTreeSet::new();
    collect_ui_spec_and_annotations(&ir.blocks, &mut declared, &mut annotated);

    let missing_in_spec: Vec<String> = annotated.difference(&declared).cloned().collect();
    let unused_in_mockup: Vec<String> = declared.difference(&annotated).cloned().collect();

    UiSpecCrossCheck {
        declared_ids: declared.into_iter().collect(),
        annotated_ids: annotated.into_iter().collect(),
        missing_in_spec,
        unused_in_mockup,
    }
}

fn collect_ui_spec_and_annotations(
    blocks: &[DocumentBlock],
    declared: &mut BTreeSet<String>,
    annotated: &mut BTreeSet<String>,
) {
    for block in blocks {
        match block {
            DocumentBlock::CodeFence {
                language, source, ..
            } => {
                let lang = language.to_ascii_lowercase();
                if matches!(lang.as_str(), "ui-spec" | "screen-spec") {
                    extract_ui_spec_ids(source, declared);
                } else if lang == "browser" {
                    for caps in DATA_SPEC_ID_RE.captures_iter(source) {
                        let id = caps[1].trim();
                        if !id.is_empty() {
                            annotated.insert(id.to_owned());
                        }
                    }
                }
            }
            DocumentBlock::Callout { blocks, .. }
            | DocumentBlock::Container { blocks, .. }
            | DocumentBlock::BlockQuote { blocks, .. } => {
                collect_ui_spec_and_annotations(blocks, declared, annotated);
            }
            DocumentBlock::List { items, .. } => {
                for item in items {
                    collect_ui_spec_and_annotations(&item.blocks, declared, annotated);
                }
            }
            _ => {}
        }
    }
}

fn extract_ui_spec_ids(raw: &str, out: &mut BTreeSet<String>) {
    let Ok((val, _)) = parse_json_or_yaml_value(raw, true) else {
        return;
    };
    fn walk_array(arr: &[Value], out: &mut BTreeSet<String>) {
        for item in arr {
            if let Some(obj) = item.as_object() {
                for k in ["id", "spec_id", "element_id"] {
                    if let Some(s) = obj.get(k).and_then(Value::as_str) {
                        let id = s.trim();
                        if !id.is_empty() {
                            out.insert(id.to_owned());
                        }
                    }
                }
            }
        }
    }
    match val {
        Value::Array(arr) => walk_array(&arr, out),
        Value::Object(map) => {
            if let Some(id) = map.get("id").and_then(Value::as_str) {
                let trimmed = id.trim();
                if !trimmed.is_empty() {
                    out.insert(trimmed.to_owned());
                }
            }
            for (_, v) in map {
                if let Some(arr) = v.as_array() {
                    walk_array(arr, out);
                }
            }
        }
        _ => {}
    }
}

/// A single finding emitted by [`lint_standards`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StandardsLintIssue {
    pub rule_id: String,
    pub severity: LintSeverity,
    pub message: String,
    pub span: TextSpan,
}

/// Report returned by [`lint_standards`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StandardsLintReport {
    pub issues: Vec<StandardsLintIssue>,
}

/// Run SDO normative checks:
/// - RFC 2119 / RFC 8174 boilerplate & mixed-case normative verbs in `:::requirement` blocks
/// - ISO/IEC Directives Part 2 (`must` / `will` / `can` in ISO normative clauses)
/// - ISO 10241-1 `terms` validation (missing definition, circular self-reference)
/// - ABNF (RFC 5234) and CDDL (RFC 8610) undefined rule detection across all document fences
pub fn lint_standards(
    source: &str,
    options: &RenderOptions,
) -> Result<StandardsLintReport, MetadataError> {
    let ir = parse_document(source, options)?;
    let selected = select_body(source, options)?;
    let line_index = LineIndex::new(source);
    Ok(lint_standards_with_ir(source, &ir, &selected, &line_index))
}

pub(crate) fn lint_standards_with_ir(
    source: &str,
    ir: &DocumentIr,
    selected: &SelectedBody,
    line_index: &LineIndex<'_>,
) -> StandardsLintReport {
    let mut issues = Vec::new();
    let body_text: &str = selected.text.as_ref();

    let is_iso = ir.metadata.as_ref().is_some_and(|m| {
        ["standard", "sdo"]
            .iter()
            .filter_map(|k| m.values.get(*k).and_then(Value::as_str))
            .any(|v| v.to_ascii_lowercase().contains("iso"))
    }) || has_fence_kind(&ir.blocks, &["itu-header", "conformance", "ics", "pics"]);

    let has_rfc_meta = ir.metadata.as_ref().is_some_and(|m| {
        m.values.contains_key("rfc")
            || m.values.contains_key("docname")
            || m.values.contains_key("docName")
            || m.values
                .get("sdo")
                .and_then(Value::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case("ietf"))
    });

    // 1. RFC 2119 / RFC 8174 keyword & boilerplate check (prose only; ignore code fences & inline code)
    let mut prose_text = String::new();
    collect_prose_text(&ir.blocks, &mut prose_text);
    let has_rfc_kw = RFC_KW_RE.is_match(&prose_text);
    let has_boilerplate = (prose_text.contains("2119") || prose_text.contains("8174"))
        && (prose_text.contains("NOT RECOMMENDED")
            || prose_text.contains("as described in BCP 14"));
    if (has_rfc_kw || has_rfc_meta) && !has_boilerplate && !is_iso {
        issues.push(StandardsLintIssue {
            rule_id: "rfc2119-boilerplate".to_owned(),
            severity: LintSeverity::Warning,
            message: "document uses RFC 2119/8174 normative keywords without BCP 14 (RFC 2119 / RFC 8174) boilerplate".to_owned(),
            span: line_index.span_of(0, source.len().min(1)),
        });
    }

    // 2. Check requirement directives (RFC 2119 lowercase mixing & ISO Directives Part 2)
    for req in crate::myst::scan_requirement_directives(body_text) {
        let start = selected.source_offset(req.start).unwrap_or(0);
        let end = selected
            .source_offset(req.end.saturating_sub(1))
            .map(|p| (p + 1).min(source.len()))
            .unwrap_or(start);
        let span = line_index.span_of(start, end);
        if is_iso {
            if let Some(m) = ISO_BAD_RE.find(&req.body) {
                let word = m.as_str();
                let suggestion = match word {
                    "must" => "use `shall` for requirements",
                    "will" => "use `shall` for obligations or present tense for statements of fact",
                    _ => "use `may` for permission or `is able to` for capability",
                };
                issues.push(StandardsLintIssue {
                    rule_id: "iso-directives-verb".to_owned(),
                    severity: LintSeverity::Warning,
                    message: format!(
                        "ISO/IEC Directives Part 2: avoid `{word}` in requirement `{}` ({suggestion})",
                        req.id
                    ),
                    span: span.clone(),
                });
            }
        } else if has_rfc_kw && let Some(m) = RFC_LOWER_RE.find(&req.body) {
            issues.push(StandardsLintIssue {
                rule_id: "rfc8174-lowercase".to_owned(),
                severity: LintSeverity::Info,
                message: format!(
                    "RFC 8174: lowercase `{}` in requirement `{}` is not normative; use uppercase if intended",
                    m.as_str(),
                    req.id
                ),
                span,
            });
        }
    }

    // 2b. Warn when informative / non-normative blocks contain uppercase RFC 2119 keywords
    for info_block in crate::myst::scan_informative_directives(body_text) {
        if let Some(m) = RFC_KW_RE.find(&info_block.body) {
            let start = selected.source_offset(info_block.start).unwrap_or(0);
            let end = selected
                .source_offset(info_block.end.saturating_sub(1))
                .map(|p| (p + 1).min(source.len()))
                .unwrap_or(start);
            issues.push(StandardsLintIssue {
                rule_id: "informative-normative-keyword".to_owned(),
                severity: LintSeverity::Warning,
                message: format!(
                    "non-normative/informative block contains uppercase RFC 2119 keyword `{}`; avoid normative keywords in informative prose",
                    m.as_str()
                ),
                span: line_index.span_of(start, end),
            });
        }
    }

    // 2c. Flag unresolved :::issue blocks in Standards profile
    let (spec_issues, _) = crate::myst::scan_issue_and_algorithm_directives(body_text);
    for spec_issue in spec_issues {
        let status_lower = spec_issue.status.trim().to_ascii_lowercase();
        if !matches!(
            status_lower.as_str(),
            "closed" | "resolved" | "fixed" | "wontfix" | "deferred"
        ) {
            let start = selected.source_offset(spec_issue.start).unwrap_or(0);
            let end = selected
                .source_offset(spec_issue.end.saturating_sub(1))
                .map(|p| (p + 1).min(source.len()))
                .unwrap_or(start);
            let title_suffix = spec_issue
                .title
                .as_deref()
                .map(|t| format!(" ({t})"))
                .unwrap_or_default();
            issues.push(StandardsLintIssue {
                rule_id: "open-spec-issue".to_owned(),
                severity: LintSeverity::Warning,
                message: format!(
                    "specification issue `{}`{title_suffix} is still `{}`",
                    spec_issue.id, spec_issue.status
                ),
                span: line_index.span_of(start, end),
            });
        }
    }

    // 3. Collect terms, ABNF, and CDDL fences across all blocks
    let mut abnf_sources = Vec::new();
    let mut cddl_sources = Vec::new();
    let mut term_blocks = Vec::new();
    collect_standards_fences(
        &ir.blocks,
        &mut abnf_sources,
        &mut cddl_sources,
        &mut term_blocks,
    );

    // 3a. ISO 10241-1 terms validation
    for (src, byte_start, byte_end) in term_blocks {
        let span = line_index.span_of(byte_start, byte_end);
        validate_iso_terms(&src, &span, &mut issues);
    }

    // 3b. ABNF undefined rules (RFC 5234)
    if !abnf_sources.is_empty() {
        check_abnf_undefined_rules(&abnf_sources, line_index, &mut issues);
    }

    // 3c. CDDL undefined rules (RFC 8610)
    if !cddl_sources.is_empty() {
        check_cddl_undefined_rules(&cddl_sources, line_index, &mut issues);
    }

    StandardsLintReport { issues }
}

fn has_fence_kind(blocks: &[DocumentBlock], langs: &[&str]) -> bool {
    for block in blocks {
        match block {
            DocumentBlock::CodeFence { language, .. }
                if langs.iter().any(|l| language.eq_ignore_ascii_case(l)) =>
            {
                return true;
            }
            DocumentBlock::Callout { blocks, .. }
            | DocumentBlock::Container { blocks, .. }
            | DocumentBlock::BlockQuote { blocks, .. } => {
                if has_fence_kind(blocks, langs) {
                    return true;
                }
            }
            DocumentBlock::List { items, .. }
                if items.iter().any(|i| has_fence_kind(&i.blocks, langs)) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

fn collect_standards_fences(
    blocks: &[DocumentBlock],
    abnf: &mut Vec<(String, usize, usize)>,
    cddl: &mut Vec<(String, usize, usize)>,
    terms: &mut Vec<(String, usize, usize)>,
) {
    for block in blocks {
        match block {
            DocumentBlock::CodeFence {
                language,
                source,
                span,
                ..
            } => {
                let lang = language.to_ascii_lowercase();
                if lang == "abnf" {
                    abnf.push((source.clone(), span.start, span.end));
                } else if lang == "cddl" {
                    cddl.push((source.clone(), span.start, span.end));
                } else if matches!(lang.as_str(), "terms" | "glossary") {
                    terms.push((source.clone(), span.start, span.end));
                }
            }
            DocumentBlock::Callout { blocks, .. }
            | DocumentBlock::Container { blocks, .. }
            | DocumentBlock::BlockQuote { blocks, .. } => {
                collect_standards_fences(blocks, abnf, cddl, terms);
            }
            DocumentBlock::List { items, .. } => {
                for item in items {
                    collect_standards_fences(&item.blocks, abnf, cddl, terms);
                }
            }
            _ => {}
        }
    }
}

fn validate_iso_terms(raw: &str, span: &TextSpan, issues: &mut Vec<StandardsLintIssue>) {
    let Ok((val, _)) = parse_json_or_yaml_value(raw, true) else {
        return;
    };
    let entries: Vec<&Value> = if let Some(arr) = val.as_array() {
        arr.iter().collect()
    } else if let Some(arr) = val
        .as_object()
        .and_then(|o| o.get("terms").or_else(|| o.get("entries")))
        .and_then(Value::as_array)
    {
        arr.iter().collect()
    } else {
        Vec::new()
    };
    for entry in entries {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let term = obj
            .get("term")
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let def = obj
            .get("definition")
            .or_else(|| obj.get("def"))
            .or_else(|| obj.get("description"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if term.is_empty() {
            continue;
        }
        if def.is_empty() {
            issues.push(StandardsLintIssue {
                rule_id: "iso10241-missing-definition".to_owned(),
                severity: LintSeverity::Warning,
                message: format!("ISO 10241-1: term `{term}` is missing a definition"),
                span: span.clone(),
            });
        } else if def
            .to_ascii_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
            .any(|tok| !tok.is_empty() && tok == term.to_ascii_lowercase())
        {
            issues.push(StandardsLintIssue {
                rule_id: "iso10241-circular-term".to_owned(),
                severity: LintSeverity::Warning,
                message: format!(
                    "ISO 10241-1: definition of `{term}` references itself (possible circular definition)"
                ),
                span: span.clone(),
            });
        }
    }
}

fn check_abnf_undefined_rules(
    sources: &[(String, usize, usize)],
    line_index: &LineIndex<'_>,
    issues: &mut Vec<StandardsLintIssue>,
) {
    const CORE: &[&str] = &[
        "alpha", "bit", "char", "cr", "crlf", "ctl", "digit", "dquote", "hexdig", "htab", "lf",
        "lwsp", "octet", "sp", "vchar", "wsp",
    ];
    let mut defined: HashSet<String> = CORE.iter().map(|s| (*s).to_owned()).collect();
    let mut refs: Vec<(String, usize, usize)> = Vec::new();

    for (src, start, end) in sources {
        let mut current_rhs = String::new();
        let flush = |rhs: &str, out: &mut Vec<(String, usize, usize)>| {
            // Strip double-quoted strings and prose values <...>.
            let stripped = strip_quoted_and_angle(rhs);
            for caps in ABNF_TOK_RE.captures_iter(&stripped) {
                out.push((caps[1].to_ascii_lowercase(), *start, *end));
            }
        };
        for line in src.lines() {
            let clean = line.split(';').next().unwrap_or("").trim_end();
            if clean.trim().is_empty() {
                continue;
            }
            if !clean.starts_with([' ', '\t'])
                && let Some(caps) = ABNF_DEF_RE.captures(clean)
            {
                if !current_rhs.is_empty() {
                    flush(&current_rhs, &mut refs);
                    current_rhs.clear();
                }
                defined.insert(caps[1].to_ascii_lowercase());
                let eq_pos = clean.find('=').expect("matched =");
                let rhs = clean[eq_pos + 1..].trim_start_matches('/');
                current_rhs.push_str(rhs);
                current_rhs.push(' ');
            } else {
                current_rhs.push_str(clean);
                current_rhs.push(' ');
            }
        }
        if !current_rhs.is_empty() {
            flush(&current_rhs, &mut refs);
        }
    }

    let mut reported = HashSet::new();
    for (name, start, end) in refs {
        if !defined.contains(&name) && reported.insert(name.clone()) {
            issues.push(StandardsLintIssue {
                rule_id: "abnf-undefined-rule".to_owned(),
                severity: LintSeverity::Error,
                message: format!("ABNF references undefined rule `{name}`"),
                span: line_index.span_of(start, end),
            });
        }
    }
}

fn check_cddl_undefined_rules(
    sources: &[(String, usize, usize)],
    line_index: &LineIndex<'_>,
    issues: &mut Vec<StandardsLintIssue>,
) {
    const PRELUDE: &[&str] = &[
        "any",
        "uint",
        "nint",
        "int",
        "bstr",
        "bytes",
        "tstr",
        "text",
        "tdate",
        "time",
        "number",
        "biguint",
        "bignint",
        "bigint",
        "unsigned",
        "decfrac",
        "bigfloat",
        "eb64url",
        "eb64legacy",
        "eb16",
        "encoded-cbor",
        "uri",
        "b64url",
        "b64legacy",
        "regexp",
        "mime-message",
        "cbor-any",
        "float16",
        "float32",
        "float64",
        "float16-32",
        "float",
        "false",
        "true",
        "bool",
        "nil",
        "null",
        "undefined",
        "size",
        "bits",
        "lt",
        "le",
        "gt",
        "ge",
        "eq",
        "ne",
        "default",
        "cbor",
        "cborseq",
        "within",
        "and",
    ];

    let mut defined: HashSet<String> = PRELUDE.iter().map(|s| (*s).to_owned()).collect();
    let mut refs: Vec<(String, usize, usize)> = Vec::new();

    for (src, start, end) in sources {
        let mut current_rhs = String::new();
        let flush = |rhs: &str, out: &mut Vec<(String, usize, usize)>| {
            let stripped = strip_quoted_and_angle(rhs);
            for caps in CDDL_TOK_RE.captures_iter(&stripped) {
                let name = caps[1].to_owned();
                if name.starts_with("h'") || name.starts_with("b64'") {
                    continue;
                }
                // Skip bare map member keys immediately followed by ':' inside { ... }.
                let m = caps.get(1).expect("match");
                let after = stripped[m.end()..].trim_start();
                if after.starts_with(':') || after.starts_with("=>") {
                    continue;
                }
                out.push((name, *start, *end));
            }
        };
        for line in src.lines() {
            let clean = line.split(';').next().unwrap_or("").trim_end();
            if clean.trim().is_empty() {
                continue;
            }
            if !clean.starts_with([' ', '\t'])
                && let Some(caps) = CDDL_DEF_RE.captures(clean)
                && let Some(m) = caps.get(0)
                && !clean[m.end()..].starts_with('>')
            {
                if !current_rhs.is_empty() {
                    flush(&current_rhs, &mut refs);
                    current_rhs.clear();
                }
                defined.insert(caps[1].to_owned());
                current_rhs.push_str(&clean[m.end()..]);
                current_rhs.push(' ');
            } else {
                current_rhs.push_str(clean);
                current_rhs.push(' ');
            }
        }
        if !current_rhs.is_empty() {
            flush(&current_rhs, &mut refs);
        }
    }

    let mut reported = HashSet::new();
    for (name, start, end) in refs {
        if !defined.contains(&name) && reported.insert(name.clone()) {
            issues.push(StandardsLintIssue {
                rule_id: "cddl-undefined-rule".to_owned(),
                severity: LintSeverity::Error,
                message: format!("CDDL references undefined rule `{name}`"),
                span: line_index.span_of(start, end),
            });
        }
    }
}

fn strip_quoted_and_angle(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                i += 1;
                out.push(' ');
            }
            b'<' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'>' {
                    i += 1;
                }
                i += 1;
                out.push(' ');
            }
            _ => {
                let ch = s[i..].chars().next().expect("valid utf8");
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    out
}

/// Export a Markdown standards document to RFC 7991 `xml2rfc v3` (`<rfc version="3">`) XML.
pub fn export_xml2rfc_v3(source: &str, options: &RenderOptions) -> Result<String, MetadataError> {
    let ir = parse_document(source, options)?;
    let meta = ir.metadata.as_ref();
    let meta_str = |keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|k| {
            meta?.values.get(*k).and_then(|v| match v {
                Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
                _ => None,
            })
        })
    };

    let title = meta_str(&["title"])
        .or_else(|| ir.headings.first().map(|h| h.text.clone()))
        .unwrap_or_else(|| "Untitled Draft".to_owned());
    let doc_name = meta_str(&["docname", "docName", "doc_name"])
        .unwrap_or_else(|| "draft-unspecified-00".to_owned());
    let category = meta_str(&["category"]).unwrap_or_else(|| "std".to_owned());
    let area = meta_str(&["area"]);
    let workgroup = meta_str(&["workgroup", "wg"]);
    let date_raw = meta_str(&["date"]);

    let mut xml = String::with_capacity(2048);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(&format!(
        "<rfc version=\"3\" docName=\"{}\" category=\"{}\" submissionType=\"IETF\" ipr=\"trust200902\" consensus=\"true\">\n",
        escape(&doc_name),
        escape(&category)
    ));
    xml.push_str("  <front>\n");
    xml.push_str(&format!("    <title>{}</title>\n", escape(&title)));
    xml.push_str(&format!(
        "    <seriesInfo name=\"Internet-Draft\" value=\"{}\"/>\n",
        escape(&doc_name)
    ));
    if let Some(authors) =
        meta.and_then(|m| m.values.get("author").or_else(|| m.values.get("authors")))
    {
        match authors {
            Value::String(name) => {
                xml.push_str(&format!(
                    "    <author fullname=\"{}\"/>\n",
                    escape(name.trim())
                ));
            }
            Value::Array(list) => {
                for entry in list {
                    if let Some(name) = entry.as_str() {
                        xml.push_str(&format!(
                            "    <author fullname=\"{}\"/>\n",
                            escape(name.trim())
                        ));
                    } else if let Some(obj) = entry.as_object() {
                        let name = obj
                            .get("fullname")
                            .or_else(|| obj.get("name"))
                            .and_then(Value::as_str)
                            .unwrap_or("Unknown");
                        let org = obj
                            .get("organization")
                            .or_else(|| obj.get("org"))
                            .and_then(Value::as_str);
                        if let Some(org) = org {
                            xml.push_str(&format!(
                                "    <author fullname=\"{}\"><organization>{}</organization></author>\n",
                                escape(name),
                                escape(org)
                            ));
                        } else {
                            xml.push_str(&format!("    <author fullname=\"{}\"/>\n", escape(name)));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(d) = date_raw {
        let parts: Vec<&str> = d.split('-').collect();
        if let Some(year) = parts.first().filter(|y| y.len() == 4) {
            xml.push_str(&format!("    <date year=\"{}\"", escape(year)));
            if let Some(month) = parts.get(1) {
                xml.push_str(&format!(" month=\"{}\"", escape(month)));
            }
            if let Some(day) = parts.get(2) {
                xml.push_str(&format!(" day=\"{}\"", escape(day)));
            }
            xml.push_str("/>\n");
        }
    }
    if let Some(area) = area {
        xml.push_str(&format!("    <area>{}</area>\n", escape(&area)));
    }
    if let Some(wg) = workgroup {
        xml.push_str(&format!("    <workgroup>{}</workgroup>\n", escape(&wg)));
    }
    if let Some(abs) = meta_str(&["abstract", "summary"]) {
        xml.push_str(&format!(
            "    <abstract><t>{}</t></abstract>\n",
            escape(&abs)
        ));
    }
    xml.push_str("  </front>\n");

    xml.push_str("  <middle>\n");
    let mut section_stack: Vec<u8> = Vec::new();
    let mut normative_refs = Vec::new();
    let mut informative_refs = Vec::new();
    let mut iana_blocks = Vec::new();
    let mut seen_heading = false;

    for block in &ir.blocks {
        match block {
            DocumentBlock::Heading {
                level, id, text, ..
            } => {
                // Skip top-level document title H1 if it duplicates front matter title.
                if *level == 1 && !seen_heading && text == &title {
                    seen_heading = true;
                    continue;
                }
                seen_heading = true;
                while section_stack
                    .last()
                    .is_some_and(|&open_lvl| open_lvl >= *level)
                {
                    xml.push_str("    </section>\n");
                    section_stack.pop();
                }
                xml.push_str(&format!(
                    "    <section anchor=\"{}\" numbered=\"true\">\n      <name>{}</name>\n",
                    escape(id),
                    escape(text)
                ));
                section_stack.push(*level);
            }
            DocumentBlock::CodeFence {
                language, source, ..
            } => {
                let lang = language.to_ascii_lowercase();
                if matches!(lang.as_str(), "references" | "normative-refs") {
                    collect_xml2rfc_refs(
                        source,
                        lang == "normative-refs",
                        &mut normative_refs,
                        &mut informative_refs,
                    );
                    continue;
                }
                if lang == "iana" {
                    iana_blocks.push(source.clone());
                    continue;
                }
                if section_stack.is_empty() {
                    xml.push_str("    <section anchor=\"body\"><name>Body</name>\n");
                    section_stack.push(2);
                }
                if matches!(
                    lang.as_str(),
                    "ascii-art" | "rfc-diagram" | "packet" | "bitfield"
                ) {
                    xml.push_str(&format!(
                        "      <artwork><![CDATA[\n{}\n]]></artwork>\n",
                        source.replace("]]>", "]]]]><![CDATA[>")
                    ));
                } else {
                    let type_attr = if lang.is_empty() {
                        String::new()
                    } else {
                        format!(" type=\"{}\"", escape(&lang))
                    };
                    xml.push_str(&format!(
                        "      <sourcecode{type_attr}><![CDATA[\n{}\n]]></sourcecode>\n",
                        source.replace("]]>", "]]]]><![CDATA[>")
                    ));
                }
            }
            other => {
                if section_stack.is_empty() {
                    xml.push_str("    <section anchor=\"intro\"><name>Introduction</name>\n");
                    section_stack.push(2);
                }
                emit_xml2rfc_block(other, &mut xml);
            }
        }
    }
    while section_stack.pop().is_some() {
        xml.push_str("    </section>\n");
    }
    if !iana_blocks.is_empty() {
        xml.push_str("    <section anchor=\"iana\" numbered=\"true\">\n      <name>IANA Considerations</name>\n");
        for iana in &iana_blocks {
            xml.push_str(&format!(
                "      <sourcecode type=\"yaml\"><![CDATA[\n{}\n]]></sourcecode>\n",
                iana.replace("]]>", "]]]]><![CDATA[>")
            ));
        }
        xml.push_str("    </section>\n");
    }
    xml.push_str("  </middle>\n");

    xml.push_str("  <back>\n");
    for (anchor, label, list) in [
        ("normative", "Normative References", &normative_refs),
        ("informative", "Informative References", &informative_refs),
    ] {
        if !list.is_empty() {
            xml.push_str(&format!(
                "    <references anchor=\"sec-{anchor}-refs\">\n      <name>{label}</name>\n"
            ));
            for (r_id, r_title) in list {
                xml.push_str(&format!(
                    "      <reference anchor=\"{}\"><front><title>{}</title></front></reference>\n",
                    escape(r_id),
                    escape(r_title)
                ));
            }
            xml.push_str("    </references>\n");
        }
    }
    if !ir.citations.is_empty() {
        xml.push_str("    <references anchor=\"sec-citations\">\n      <name>References</name>\n");
        for cit in &ir.citations {
            xml.push_str(&format!(
                "      <reference anchor=\"{}\"><front><title>{}</title></front></reference>\n",
                escape(&cit.id),
                escape(&cit.id)
            ));
        }
        xml.push_str("    </references>\n");
    }
    xml.push_str("  </back>\n");
    xml.push_str("</rfc>\n");
    Ok(xml)
}

fn emit_xml2rfc_block(block: &DocumentBlock, xml: &mut String) {
    match block {
        DocumentBlock::Paragraph { inlines, .. } => {
            xml.push_str("      <t>");
            emit_xml2rfc_inlines(inlines, xml);
            xml.push_str("</t>\n");
        }
        DocumentBlock::Table {
            caption,
            headers,
            rows,
            ..
        } => {
            xml.push_str("      <table>\n");
            if let Some(cap) = caption {
                xml.push_str(&format!("        <name>{}</name>\n", escape(cap)));
            }
            if !headers.is_empty() {
                xml.push_str("        <thead>\n");
                for row in headers {
                    xml.push_str("          <tr>");
                    for cell in &row.cells {
                        xml.push_str(&format!("<th>{}</th>", escape(&cell.text)));
                    }
                    xml.push_str("</tr>\n");
                }
                xml.push_str("        </thead>\n");
            }
            if !rows.is_empty() {
                xml.push_str("        <tbody>\n");
                for row in rows {
                    xml.push_str("          <tr>");
                    for cell in &row.cells {
                        xml.push_str(&format!("<td>{}</td>", escape(&cell.text)));
                    }
                    xml.push_str("</tr>\n");
                }
                xml.push_str("        </tbody>\n");
            }
            xml.push_str("      </table>\n");
        }
        DocumentBlock::List { ordered, items, .. } => {
            let tag = if *ordered { "ol" } else { "ul" };
            xml.push_str(&format!("      <{tag}>\n"));
            for item in items {
                xml.push_str("        <li>");
                for sub in &item.blocks {
                    if let DocumentBlock::Paragraph { inlines, .. } = sub {
                        emit_xml2rfc_inlines(inlines, xml);
                    }
                }
                xml.push_str("</li>\n");
            }
            xml.push_str(&format!("      </{tag}>\n"));
        }
        DocumentBlock::Callout { blocks, .. }
        | DocumentBlock::Container { blocks, .. }
        | DocumentBlock::BlockQuote { blocks, .. } => {
            xml.push_str("      <blockquote>\n");
            for sub in blocks {
                emit_xml2rfc_block(sub, xml);
            }
            xml.push_str("      </blockquote>\n");
        }
        _ => {}
    }
}

fn emit_xml2rfc_inlines(inlines: &[DocumentInline], xml: &mut String) {
    for inline in inlines {
        match inline {
            DocumentInline::Text { text }
            | DocumentInline::JapaneseStyle { text, .. }
            | DocumentInline::CriticComment { text } => xml.push_str(&escape(text)),
            DocumentInline::Code { text } => {
                xml.push_str(&format!("<tt>{}</tt>", escape(text)));
            }
            DocumentInline::Strong { children } => {
                xml.push_str("<strong>");
                emit_xml2rfc_inlines(children, xml);
                xml.push_str("</strong>");
            }
            DocumentInline::Emphasis { children } => {
                xml.push_str("<em>");
                emit_xml2rfc_inlines(children, xml);
                xml.push_str("</em>");
            }
            DocumentInline::CrossRef { target_id, .. } => {
                xml.push_str(&format!("<xref target=\"{}\"/>", escape(target_id)));
            }
            DocumentInline::Citation { keys, .. } => {
                for key in keys {
                    xml.push_str(&format!("<xref target=\"{}\"/>", escape(key)));
                }
            }
            DocumentInline::Link { href, children, .. } => {
                xml.push_str(&format!("<eref target=\"{}\">", escape(href)));
                emit_xml2rfc_inlines(children, xml);
                xml.push_str("</eref>");
            }
            DocumentInline::Ruby { base, .. } => xml.push_str(&escape(base)),
            DocumentInline::Math { tex, .. } => xml.push_str(&escape(tex)),
            DocumentInline::TermRef { display, .. }
            | DocumentInline::EntityRef { display, .. }
            | DocumentInline::WikiLink { display, .. } => xml.push_str(&escape(display)),
            DocumentInline::SoftBreak | DocumentInline::HardBreak => xml.push(' '),
            DocumentInline::Strikethrough { children }
            | DocumentInline::Underline { children }
            | DocumentInline::Highlight { children }
            | DocumentInline::Superscript { children }
            | DocumentInline::Subscript { children }
            | DocumentInline::CriticIns { children }
            | DocumentInline::CriticDel { children }
            | DocumentInline::CriticHighlight { children } => {
                emit_xml2rfc_inlines(children, xml);
            }
            DocumentInline::IndexTerm {
                text, term, sub, ..
            } => {
                if let Some(sub) = sub.as_deref().filter(|s| !s.is_empty()) {
                    xml.push_str(&format!(
                        "<iref item=\"{}\" subitem=\"{}\"/>",
                        escape(term),
                        escape(sub)
                    ));
                } else {
                    xml.push_str(&format!("<iref item=\"{}\"/>", escape(term)));
                }
                xml.push_str(&escape(text));
            }
            DocumentInline::Sidenote { text } => {
                xml.push_str(&format!(" ({})", escape(text)));
            }
            _ => {}
        }
    }
}

fn collect_xml2rfc_refs(
    raw: &str,
    default_normative: bool,
    normative: &mut Vec<(String, String)>,
    informative: &mut Vec<(String, String)>,
) {
    let Ok((val, _)) = parse_json_or_yaml_value(raw, true) else {
        return;
    };
    let push_item = |item: &Value,
                     is_norm: bool,
                     norm: &mut Vec<(String, String)>,
                     info: &mut Vec<(String, String)>| {
        let Some(obj) = item.as_object() else {
            return;
        };
        let id = obj
            .get("id")
            .or_else(|| obj.get("ref"))
            .and_then(Value::as_str)
            .unwrap_or("REF")
            .trim()
            .to_owned();
        let title = obj
            .get("title")
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .trim()
            .to_owned();
        if is_norm {
            norm.push((id, title));
        } else {
            info.push((id, title));
        }
    };
    if let Some(arr) = val.as_array() {
        for item in arr {
            push_item(item, default_normative, normative, informative);
        }
    } else if let Some(obj) = val.as_object() {
        if let Some(arr) = obj.get("normative").and_then(Value::as_array) {
            for item in arr {
                push_item(item, true, normative, informative);
            }
        }
        if let Some(arr) = obj.get("informative").and_then(Value::as_array) {
            for item in arr {
                push_item(item, false, normative, informative);
            }
        }
        if let Some(arr) = obj
            .get("references")
            .or_else(|| obj.get("entries"))
            .and_then(Value::as_array)
        {
            for item in arr {
                let is_norm = item
                    .get("kind")
                    .or_else(|| item.get("type"))
                    .and_then(Value::as_str)
                    .map_or(default_normative, |k| k.eq_ignore_ascii_case("normative"));
                push_item(item, is_norm, normative, informative);
            }
        }
    }
}

fn collect_prose_text(blocks: &[DocumentBlock], out: &mut String) {
    for block in blocks {
        match block {
            DocumentBlock::Heading { inlines, .. } | DocumentBlock::Paragraph { inlines, .. } => {
                collect_prose_inlines(inlines, out);
                out.push('\n');
            }
            DocumentBlock::List { items, .. } => {
                for item in items {
                    collect_prose_text(&item.blocks, out);
                }
            }
            DocumentBlock::BlockQuote { blocks, .. }
            | DocumentBlock::Callout { blocks, .. }
            | DocumentBlock::Container { blocks, .. } => {
                collect_prose_text(blocks, out);
            }
            DocumentBlock::Table { headers, rows, .. } => {
                for row in headers.iter().chain(rows.iter()) {
                    for cell in &row.cells {
                        collect_prose_inlines(&cell.inlines, out);
                        out.push(' ');
                    }
                    out.push('\n');
                }
            }
            DocumentBlock::DefinitionList { items, .. } => {
                for item in items {
                    collect_prose_inlines(&item.term, out);
                    out.push('\n');
                    for def in &item.definitions {
                        collect_prose_text(def, out);
                    }
                }
            }
            DocumentBlock::Figure { caption, .. } => {
                collect_prose_inlines(caption, out);
                out.push('\n');
            }
            // Deliberately skip CodeFence, MathBlock, RawHtml, AutoList, Toc, Bibliography, ThematicBreak.
            _ => {}
        }
    }
}

fn collect_prose_inlines(inlines: &[DocumentInline], out: &mut String) {
    for inline in inlines {
        match inline {
            DocumentInline::Text { text }
            | DocumentInline::JapaneseStyle { text, .. }
            | DocumentInline::CriticComment { text }
            | DocumentInline::IndexTerm { text, .. }
            | DocumentInline::Sidenote { text } => out.push_str(text),
            DocumentInline::Ruby { base, .. } => out.push_str(base),
            DocumentInline::TermRef { display, .. }
            | DocumentInline::EntityRef { display, .. }
            | DocumentInline::WikiLink { display, .. } => out.push_str(display),
            DocumentInline::Strong { children }
            | DocumentInline::Emphasis { children }
            | DocumentInline::Strikethrough { children }
            | DocumentInline::Underline { children }
            | DocumentInline::Highlight { children }
            | DocumentInline::Superscript { children }
            | DocumentInline::Subscript { children }
            | DocumentInline::Link { children, .. }
            | DocumentInline::CriticIns { children }
            | DocumentInline::CriticDel { children }
            | DocumentInline::CriticHighlight { children } => {
                collect_prose_inlines(children, out);
            }
            DocumentInline::SoftBreak | DocumentInline::HardBreak => out.push(' '),
            // Deliberately skip inline Code, Math, RawHtml, Image, CrossRef, Citation, FootnoteRef.
            _ => {}
        }
    }
}

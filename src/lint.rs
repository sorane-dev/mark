// SPDX-License-Identifier: MIT OR Apache-2.0

//! Configurable, read-only document linter built on top of [`crate::analyze()`].

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
    fmt,
    sync::LazyLock,
};

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::{
    Audience, DiagnosticKind, MetadataError, RenderOptions,
    analyze::{AnalysisContext, LinkKind, TextSpan, analyze_internal},
};

const CUSTOM_REGEX_SIZE_LIMIT: usize = 1 << 20;

static DRAFT_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:TODO|FIXME|TBD|WIP|XXX)\b|社内限|社外秘|取扱注意|部外秘|草稿")
        .expect("draft marker pattern")
});

static BUILTIN_SECRETS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    vec![
        (
            "private key header",
            Regex::new(r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----")
                .expect("private key pattern"),
        ),
        (
            "AWS access key ID",
            Regex::new(r"\bAKIA[0-9A-Z]{16}\b").expect("aws key pattern"),
        ),
        (
            "GitHub token",
            Regex::new(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36}\b")
                .expect("github token pattern"),
        ),
        (
            "GitHub fine-grained token",
            Regex::new(r"\bgithub_pat_[A-Za-z0-9_]{22,}\b").expect("github pat pattern"),
        ),
        (
            "Slack token",
            Regex::new(r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b").expect("slack token pattern"),
        ),
        (
            "secret API key",
            Regex::new(r"\bsk-(?:live|proj)-[A-Za-z0-9_-]{20,}\b").expect("api key pattern"),
        ),
    ]
});

/// Errors returned when linting cannot proceed (invalid metadata or lint configuration).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LintError {
    Metadata(MetadataError),
    InvalidPattern { pattern: String, message: String },
}

impl fmt::Display for LintError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Metadata(error) => write!(formatter, "{error}"),
            Self::InvalidPattern { pattern, message } => {
                write!(formatter, "invalid secret pattern {pattern:?}: {message}")
            }
        }
    }
}

impl Error for LintError {}

impl From<MetadataError> for LintError {
    fn from(error: MetadataError) -> Self {
        Self::Metadata(error)
    }
}

/// Severity of a reported lint issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LintSeverity {
    Info,
    Warning,
    Error,
}

impl fmt::Display for LintSeverity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        })
    }
}

/// Per-rule severity override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleLevel {
    Off,
    Info,
    Warning,
    Error,
}

/// Configuration for [`lint`].
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LintOptions {
    /// Override severity (or `"off"`) for specific rule IDs.
    pub rules: BTreeMap<String, RuleLevel>,
    /// Include existing renderer diagnostics (`render-diagnostic` rule).
    pub include_render_diagnostics: bool,
    /// Render enabled fences while collecting render diagnostics.
    pub check_fences: bool,
    /// Additional regex patterns checked by `potential-secret` in external editions.
    pub custom_secret_patterns: Vec<String>,
}

impl Default for LintOptions {
    fn default() -> Self {
        Self {
            rules: BTreeMap::new(),
            include_render_diagnostics: true,
            check_fences: true,
            custom_secret_patterns: Vec::new(),
        }
    }
}

/// A single issue discovered while linting a Markdown document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LintIssue {
    pub rule: String,
    pub severity: LintSeverity,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// Counts of reported issues by severity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct LintSummary {
    pub errors: usize,
    pub warnings: usize,
    pub infos: usize,
}

/// Full lint report for a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LintReport {
    pub issues: Vec<LintIssue>,
    pub summary: LintSummary,
}

impl LintReport {
    /// Returns `true` if any error-level issue was reported.
    pub fn has_errors(&self) -> bool {
        self.summary.errors > 0
    }

    /// Returns `true` if any warning-level issue was reported.
    pub fn has_warnings(&self) -> bool {
        self.summary.warnings > 0
    }
}

/// Lint a Markdown document without altering `render()` behavior.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{LintOptions, RenderOptions, lint};
///
/// let report = lint("# Top\n\n### Skipped\n", &RenderOptions::default(), &LintOptions::default())
///     .expect("valid input");
/// assert!(report.has_warnings());
/// assert_eq!(report.issues[0].rule, "heading-level-skip");
/// ```
pub fn lint(
    source: &str,
    render_options: &RenderOptions,
    lint_options: &LintOptions,
) -> Result<LintReport, LintError> {
    let custom_patterns = compile_custom_patterns(&lint_options.custom_secret_patterns)?;
    let ctx = analyze_internal(source, render_options)?;
    lint_with_context(
        source,
        render_options,
        lint_options,
        &ctx,
        &custom_patterns,
        true,
    )
}

pub(crate) fn lint_with_context(
    source: &str,
    render_options: &RenderOptions,
    lint_options: &LintOptions,
    ctx: &AnalysisContext<'_>,
    custom_patterns: &[Regex],
    run_single_file_policy_and_includes: bool,
) -> Result<LintReport, LintError> {
    let mut issues = Vec::new();

    check_heading_level_skip(ctx, lint_options, &mut issues);
    check_duplicate_heading(ctx, lint_options, &mut issues);
    check_broken_fragment_link(ctx, lint_options, &mut issues);
    check_unused_footnote(ctx, lint_options, &mut issues);
    check_render_diagnostics(source, render_options, lint_options, ctx, &mut issues)?;
    check_missing_image_alt(ctx, lint_options, &mut issues);
    check_missing_diagram_alt(ctx, lint_options, &mut issues);
    check_empty_link_text(ctx, lint_options, &mut issues);
    check_generic_link_text(ctx, lint_options, &mut issues);
    check_empty_table_header(ctx, lint_options, &mut issues);
    check_draft_marker(ctx, lint_options, &mut issues);
    check_potential_secret(ctx, lint_options, custom_patterns, &mut issues);
    if run_single_file_policy_and_includes {
        check_policy_catalog(ctx, lint_options, &mut issues);
        check_unresolved_includes(ctx, lint_options, &mut issues);
    }

    issues.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then_with(|| a.end.cmp(&b.end))
            .then_with(|| a.rule.cmp(&b.rule))
            .then_with(|| a.message.cmp(&b.message))
    });

    let mut summary = LintSummary::default();
    for issue in &issues {
        match issue.severity {
            LintSeverity::Error => summary.errors += 1,
            LintSeverity::Warning => summary.warnings += 1,
            LintSeverity::Info => summary.infos += 1,
        }
    }

    Ok(LintReport { issues, summary })
}

/// Format one or more `(uri, LintReport)` results as a SARIF 2.1.0 JSON log.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{LintOptions, RenderOptions, lint, sarif_log};
///
/// let report = lint("# Top\n\n### Skipped\n", &RenderOptions::default(), &LintOptions::default())
///     .expect("valid input");
/// let sarif = sarif_log(&[("docs/guide.md", &report)]);
/// assert_eq!(sarif["version"], "2.1.0");
/// ```
pub fn sarif_log(reports: &[(&str, &LintReport)]) -> serde_json::Value {
    let mut seen_rules = std::collections::BTreeSet::new();
    let mut results = Vec::new();
    for &(uri, report) in reports {
        for issue in &report.issues {
            seen_rules.insert(issue.rule.as_str());
            let level = match issue.severity {
                LintSeverity::Error => "error",
                LintSeverity::Warning => "warning",
                LintSeverity::Info => "note",
            };
            results.push(serde_json::json!({
                "ruleId": issue.rule,
                "level": level,
                "message": { "text": issue.message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": uri },
                        "region": {
                            "startLine": issue.line.max(1),
                            "startColumn": issue.column.max(1)
                        }
                    }
                }]
            }));
        }
    }
    let rules: Vec<serde_json::Value> = seen_rules
        .into_iter()
        .map(|id| {
            serde_json::json!({
                "id": id,
                "shortDescription": { "text": rule_description(id) }
            })
        })
        .collect();
    serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "sorane-mark",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": "https://github.com/sorane-dev/mark",
                    "rules": rules
                }
            },
            "results": results
        }]
    })
}

fn rule_description(rule: &str) -> &str {
    match rule {
        "heading-level-skip" => "Heading level skipped one or more levels",
        "duplicate-heading" => "Duplicate heading text within the selected edition",
        "broken-fragment-link" => "Document fragment link target does not exist",
        "broken-relative-link" => "Cross-file Markdown or Wiki link target does not exist",
        "unused-footnote" => "Footnote is defined but never referenced",
        "render-diagnostic" => "Renderer diagnostic emitted while processing document",
        "missing-image-alt" => "Image or figure directive is missing alt text",
        "missing-diagram-alt" => "Visual diagram or specification fence is missing alt text",
        "empty-link-text" => "Markdown link has empty accessible link text",
        "generic-link-text" => "Markdown link uses generic non-descriptive text",
        "empty-table-header" => "Table header cell is empty",
        "draft-marker" => "Draft or internal marker appears in external edition",
        "potential-secret" => "Potential secret or credential exposed in external edition",
        "duplicate-policy-id" => "Policy ID is defined more than once",
        "unresolved-policy-ref" => "Referenced policy ID does not exist",
        "unresolved-include" => "Include directive path was not provided by host",
        "circular-include" => "Include directives form a dependency cycle",
        _ => rule,
    }
}

pub(crate) fn compile_custom_patterns(patterns: &[String]) -> Result<Vec<Regex>, LintError> {
    patterns
        .iter()
        .map(|pattern| {
            RegexBuilder::new(pattern)
                .size_limit(CUSTOM_REGEX_SIZE_LIMIT)
                .build()
                .map_err(|error| LintError::InvalidPattern {
                    pattern: pattern.clone(),
                    message: error.to_string(),
                })
        })
        .collect()
}

pub(crate) fn effective_severity(
    options: &LintOptions,
    rule: &str,
    default: LintSeverity,
) -> Option<LintSeverity> {
    match options.rules.get(rule) {
        Some(RuleLevel::Off) => None,
        Some(RuleLevel::Info) => Some(LintSeverity::Info),
        Some(RuleLevel::Warning) => Some(LintSeverity::Warning),
        Some(RuleLevel::Error) => Some(LintSeverity::Error),
        None => Some(default),
    }
}

pub(crate) fn push_span_issue(
    issues: &mut Vec<LintIssue>,
    rule: &str,
    severity: LintSeverity,
    span: &crate::analyze::TextSpan,
    message: String,
) {
    issues.push(LintIssue {
        rule: rule.to_owned(),
        severity,
        start: span.start,
        end: span.end,
        line: span.line,
        column: span.column,
        message,
    });
}

fn check_heading_level_skip(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "heading-level-skip", LintSeverity::Warning)
    else {
        return;
    };
    let mut prev: Option<u8> = None;
    for heading in &ctx.analysis.headings {
        if let Some(prev_level) = prev
            && heading.level > prev_level + 1
        {
            push_span_issue(
                issues,
                "heading-level-skip",
                severity,
                &heading.span,
                format!(
                    "heading level skipped from h{prev_level} to h{}",
                    heading.level
                ),
            );
        }
        prev = Some(heading.level);
    }
}

fn check_duplicate_heading(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "duplicate-heading", LintSeverity::Warning)
    else {
        return;
    };
    let mut seen: HashMap<String, (usize, HashSet<&str>)> = HashMap::new();
    for heading in &ctx.analysis.headings {
        let key = heading.text.trim().to_lowercase();
        if key.is_empty() {
            continue;
        }
        if let Some((first_line, ids)) = seen.get_mut(&key) {
            if let Some(exp) = heading.explicit_id.as_deref()
                && ids.insert(exp)
            {
                continue;
            }
            push_span_issue(
                issues,
                "duplicate-heading",
                severity,
                &heading.span,
                format!(
                    "duplicate heading {:?} (first defined at line {first_line})",
                    heading.text
                ),
            );
        } else {
            let mut ids = HashSet::new();
            ids.insert(heading.id.as_str());
            if let Some(exp) = heading.explicit_id.as_deref() {
                ids.insert(exp);
            }
            seen.insert(key, (heading.span.line, ids));
        }
    }
}

fn check_broken_fragment_link(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "broken-fragment-link", LintSeverity::Error)
    else {
        return;
    };
    let mut anchors: HashSet<String> = ctx
        .analysis
        .headings
        .iter()
        .map(|heading| heading.id.clone())
        .chain(ctx.analysis.labels.iter().map(|label| label.id.clone()))
        .chain(ctx.extra_anchors.iter().cloned())
        .collect();
    // Ensure case/trimmed exact match behavior matches HTML id lookup.
    anchors.remove("");

    for link in &ctx.analysis.links {
        if link.kind != LinkKind::Markdown {
            continue;
        }
        let Some(fragment) = link.target.strip_prefix('#') else {
            continue;
        };
        if fragment.is_empty() {
            continue;
        }
        let decoded = percent_decode(fragment);
        if !anchors.contains(fragment) && !anchors.contains(decoded.as_str()) {
            push_span_issue(
                issues,
                "broken-fragment-link",
                severity,
                &link.span,
                format!("fragment target \"#{fragment}\" does not exist in document"),
            );
        }
    }
}

pub(crate) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn check_unused_footnote(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "unused-footnote", LintSeverity::Warning)
    else {
        return;
    };
    for footnote in &ctx.analysis.footnotes {
        if !footnote.defined.is_empty() && footnote.references.is_empty() {
            for span in &footnote.defined {
                push_span_issue(
                    issues,
                    "unused-footnote",
                    severity,
                    span,
                    format!(
                        "footnote [^{}] is defined but never referenced",
                        footnote.label
                    ),
                );
            }
        }
    }
}

fn check_render_diagnostics(
    source: &str,
    render_options: &RenderOptions,
    lint_options: &LintOptions,
    ctx: &AnalysisContext<'_>,
    issues: &mut Vec<LintIssue>,
) -> Result<(), LintError> {
    if !lint_options.include_render_diagnostics
        || matches!(
            lint_options.rules.get("render-diagnostic"),
            Some(RuleLevel::Off)
        )
    {
        return Ok(());
    }
    let document = crate::render::document(source, render_options, &mut |_, src, info| {
        if lint_options.check_fences && crate::fence::is_renderer_enabled(info) {
            crate::render_fence(src, info)
        } else {
            None
        }
    })?;
    for diagnostic in document.diagnostics {
        let default = match diagnostic.kind {
            DiagnosticKind::InvalidFence
            | DiagnosticKind::InvalidMath
            | DiagnosticKind::InvalidStructuredPreview
            | DiagnosticKind::InvalidBibliography
            | DiagnosticKind::UnsafeUrl => LintSeverity::Error,
            DiagnosticKind::UnresolvedReference
            | DiagnosticKind::UnresolvedCitation
            | DiagnosticKind::UnknownTerm
            | DiagnosticKind::DuplicateLabel
            | DiagnosticKind::DuplicateFootnote => LintSeverity::Warning,
            DiagnosticKind::ReviewSource => LintSeverity::Info,
        };
        let Some(severity) = effective_severity(lint_options, "render-diagnostic", default) else {
            continue;
        };
        let span = ctx.line_index.span_of(diagnostic.offset, diagnostic.offset);
        let message = match diagnostic.message.as_deref() {
            Some(detail) if !detail.is_empty() => {
                format!("{}: {detail}", diagnostic_message(diagnostic.kind))
            }
            _ => diagnostic_message(diagnostic.kind),
        };
        push_span_issue(issues, "render-diagnostic", severity, &span, message);
    }
    Ok(())
}

fn diagnostic_message(kind: DiagnosticKind) -> String {
    match kind {
        DiagnosticKind::DuplicateFootnote => "duplicate footnote definition (duplicate_footnote)",
        DiagnosticKind::DuplicateLabel => "duplicate cross-reference label (duplicate_label)",
        DiagnosticKind::UnresolvedReference => {
            "unresolved cross-reference or local link (unresolved_reference)"
        }
        DiagnosticKind::InvalidBibliography => {
            "missing or invalid bibliography source (invalid_bibliography)"
        }
        DiagnosticKind::UnresolvedCitation => "unresolved citation key (unresolved_citation)",
        DiagnosticKind::InvalidFence => "invalid diagram or specification fence (invalid_fence)",
        DiagnosticKind::InvalidMath => "invalid LaTeX math expression (invalid_math)",
        DiagnosticKind::InvalidStructuredPreview => {
            "invalid structured data preview fence (invalid_structured_preview)"
        }
        DiagnosticKind::ReviewSource => {
            "CriticMarkup change in structural position forced source review fallback (review_source)"
        }
        DiagnosticKind::UnsafeUrl => "unsafe URL scheme stripped from link or image (unsafe_url)",
        DiagnosticKind::UnknownTerm => "unknown glossary term reference (unknown_term)",
    }
    .into()
}

fn check_missing_image_alt(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "missing-image-alt", LintSeverity::Warning)
    else {
        return;
    };
    for image in &ctx.analysis.images {
        if image.alt.trim().is_empty() {
            push_span_issue(
                issues,
                "missing-image-alt",
                severity,
                &image.span,
                format!("image {:?} is missing alt text", image.dest),
            );
        }
    }
}

fn check_missing_diagram_alt(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "missing-diagram-alt", LintSeverity::Warning)
    else {
        return;
    };
    for fence in &ctx.analysis.fences {
        if fence.is_visual && fence.alt.is_none() {
            push_span_issue(
                issues,
                "missing-diagram-alt",
                severity,
                &fence.span,
                format!("visual `{}` fence is missing alt text", fence.language),
            );
        }
    }
}

fn check_empty_link_text(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "empty-link-text", LintSeverity::Error) else {
        return;
    };
    for link in &ctx.analysis.links {
        if link.kind == LinkKind::Markdown && link.text.trim().is_empty() {
            push_span_issue(
                issues,
                "empty-link-text",
                severity,
                &link.span,
                format!("link to {:?} has empty link text", link.target),
            );
        }
    }
}

fn check_generic_link_text(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "generic-link-text", LintSeverity::Info)
    else {
        return;
    };
    for link in &ctx.analysis.links {
        if link.kind != LinkKind::Markdown {
            continue;
        }
        let normalized = link.text.trim().to_lowercase();
        if matches!(
            normalized.as_str(),
            "here"
                | "click here"
                | "link"
                | "read more"
                | "more"
                | "this link"
                | "こちら"
                | "ここ"
                | "クリック"
                | "リンク"
                | "詳細"
                | "もっと見る"
                | "こちらをクリック"
        ) {
            push_span_issue(
                issues,
                "generic-link-text",
                severity,
                &link.span,
                format!(
                    "link text {:?} is generic; use descriptive text for accessibility",
                    link.text.trim()
                ),
            );
        }
    }
}

fn check_empty_table_header(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "empty-table-header", LintSeverity::Warning)
    else {
        return;
    };
    for table in &ctx.analysis.tables {
        for cell in &table.header_cells {
            if !cell.covered_by_span && cell.text.trim().is_empty() {
                push_span_issue(
                    issues,
                    "empty-table-header",
                    severity,
                    &cell.span,
                    "table header cell is empty".into(),
                );
            }
        }
    }
}

fn check_draft_marker(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    if ctx.analysis.audience != Some(Audience::External) {
        return;
    }
    let Some(severity) = effective_severity(options, "draft-marker", LintSeverity::Warning) else {
        return;
    };
    for seg in &ctx.prose_segments {
        for found in DRAFT_MARKER.find_iter(&seg.text) {
            let (start, end) = if seg.verbatim_in_source {
                (seg.orig_start + found.start(), seg.orig_start + found.end())
            } else {
                (seg.orig_start, seg.orig_end)
            };
            let span = ctx.line_index.span_of(start, end);
            push_span_issue(
                issues,
                "draft-marker",
                severity,
                &span,
                format!(
                    "draft or internal marker {:?} appears in external edition",
                    found.as_str()
                ),
            );
        }
    }
}

fn check_potential_secret(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    custom_patterns: &[Regex],
    issues: &mut Vec<LintIssue>,
) {
    if ctx.analysis.audience != Some(Audience::External) {
        return;
    }
    let Some(severity) = effective_severity(options, "potential-secret", LintSeverity::Error)
    else {
        return;
    };
    let text = ctx.body.text.as_ref();
    let mut reported: HashSet<(usize, usize)> = HashSet::new();

    for (label, pattern) in BUILTIN_SECRETS.iter() {
        for found in pattern.find_iter(text) {
            if is_synthetic_redaction(ctx, found.start(), found.end()) {
                continue;
            }
            if reported.insert((found.start(), found.end())) {
                let start = ctx.body.original(found.start());
                let end = ctx.body.original_end(found.start(), found.end());
                let span = ctx.line_index.span_of(start, end);
                push_span_issue(
                    issues,
                    "potential-secret",
                    severity,
                    &span,
                    format!("potential {label} exposed in external edition"),
                );
            }
        }
    }

    for pattern in custom_patterns {
        for found in pattern.find_iter(text) {
            if is_synthetic_redaction(ctx, found.start(), found.end()) {
                continue;
            }
            if reported.insert((found.start(), found.end())) {
                let start = ctx.body.original(found.start());
                let end = ctx.body.original_end(found.start(), found.end());
                let span = ctx.line_index.span_of(start, end);
                push_span_issue(
                    issues,
                    "potential-secret",
                    severity,
                    &span,
                    format!(
                        "potential secret matching custom pattern {:?} exposed in external edition",
                        pattern.as_str()
                    ),
                );
            }
        }
    }
}

fn is_synthetic_redaction(ctx: &AnalysisContext<'_>, start: usize, end: usize) -> bool {
    let text = ctx.body.text.as_ref();
    let idx = ctx.body.spans.partition_point(|span| span.end <= start);
    if ctx.body.spans.get(idx).is_some_and(|span| span.start < end) {
        return false;
    }
    let gap_start = idx
        .checked_sub(1)
        .and_then(|prev| ctx.body.spans.get(prev))
        .map_or(0, |span| span.end);
    let gap_end = ctx
        .body
        .spans
        .get(idx)
        .map_or(text.len(), |span| span.start);
    if start < gap_start || end > gap_end {
        return false;
    }
    let Some(gap) = text.get(gap_start..gap_end) else {
        return false;
    };
    let (chunks, rem) = gap.as_bytes().as_chunks::<{ br"\[REDACTED\]".len() }>();
    !gap.is_empty() && rem.is_empty() && chunks.iter().all(|chunk| chunk == br"\[REDACTED\]")
}

fn check_policy_catalog(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let dup_sev = effective_severity(options, "duplicate-policy-id", LintSeverity::Error);
    let ref_sev = effective_severity(options, "unresolved-policy-ref", LintSeverity::Error);
    if dup_sev.is_none() && ref_sev.is_none() {
        return;
    }

    let mut defined: HashMap<String, usize> = HashMap::new();
    for (item, span) in crate::policy::extract_policies_from_fences(&ctx.analysis.fences) {
        if let Some(first_line) = defined.get(&item.id) {
            if let Some(severity) = dup_sev {
                push_span_issue(
                    issues,
                    "duplicate-policy-id",
                    severity,
                    &span,
                    format!(
                        "duplicate policy id {:?} (first defined at line {first_line})",
                        item.id
                    ),
                );
            }
        } else {
            defined.insert(item.id, span.line);
        }
    }

    let Some(severity) = ref_sev else {
        return;
    };

    for fence in &ctx.analysis.fences {
        if fence.language == "policy-refs"
            && let Ok(ref_ids) = crate::policy::parse_policy_refs_fence(&fence.source)
        {
            for id in ref_ids {
                if !defined.contains_key(&id) {
                    push_span_issue(
                        issues,
                        "unresolved-policy-ref",
                        severity,
                        &fence.span,
                        format!("unresolved policy reference {id:?} in policy-refs fence"),
                    );
                }
            }
        }
    }

    for link in &ctx.analysis.links {
        if link.kind == LinkKind::CrossRef
            && let Some(id) = link.target.strip_prefix("policy:")
            && !defined.contains_key(id)
        {
            push_span_issue(
                issues,
                "unresolved-policy-ref",
                severity,
                &link.span,
                format!("unresolved inline policy reference @policy:{id}"),
            );
        }
    }
}

pub(crate) fn extract_include_refs(ctx: &AnalysisContext<'_>) -> Vec<(String, TextSpan)> {
    let text = ctx.body.text.as_ref();
    if !text.contains(":::") && !text.contains("include:") {
        return Vec::new();
    }
    static INLINE_INC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\{\{[ \t]*include:([^\s{}]+)[ \t]*\}\}").expect("inline include pattern")
    });
    let literals = crate::publication::code_ranges(text);
    let mut out = Vec::new();
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let begin = offset;
        offset += line.len();
        let trimmed_start = begin + (line.len() - line.trim_start().len());
        if !crate::publication::literal(&literals, trimmed_start)
            && let Some(path) = crate::publication::parse_include_directive_line(line)
        {
            let orig_start = ctx.body.original(begin);
            let orig_end = ctx.body.original_end(begin, offset);
            let span = ctx.line_index.span_of(orig_start, orig_end);
            out.push((path.to_owned(), span));
            continue;
        }
        if line.contains("include:") {
            for cap in INLINE_INC.captures_iter(line) {
                let whole = cap.get(0).expect("whole include");
                let at = begin + whole.start();
                if crate::publication::literal(&literals, at) || crate::inline::escaped(text, at) {
                    continue;
                }
                let orig_start = ctx.body.original(at);
                let orig_end = ctx.body.original_end(at, begin + whole.end());
                let span = ctx.line_index.span_of(orig_start, orig_end);
                out.push((cap[1].to_owned(), span));
            }
        }
    }
    out
}

fn check_unresolved_includes(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_severity(options, "unresolved-include", LintSeverity::Warning)
    else {
        return;
    };
    for (path, span) in extract_include_refs(ctx) {
        push_span_issue(
            issues,
            "unresolved-include",
            severity,
            &span,
            format!("unresolved include path {path:?}"),
        );
    }
}

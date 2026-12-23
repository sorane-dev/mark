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

/// Built-in preset lint profile for specialized documentation domains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LintProfile {
    /// Strict accessibility and structural rules for public government documents.
    GovAccessible,
    /// Metadata and hygiene rules for `SKILL.md` agent skill instructions.
    AgentSkill,
    /// Architecture Decision Record (MADR) structure and status rules.
    Madr,
    /// International standards authoring rules (RFC 2119/8174, ISO/IEC Directives Part 2, ABNF/CDDL).
    Standards,
}

impl LintProfile {
    /// Parse a preset lint profile name (`gov-accessible`, `agent-skill`, `madr`, or `standards`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "gov-accessible" | "gov" => Some(Self::GovAccessible),
            "agent-skill" | "skill" => Some(Self::AgentSkill),
            "madr" | "adr" => Some(Self::Madr),
            "standards" | "sdo" | "rfc" | "iso" => Some(Self::Standards),
            _ => None,
        }
    }

    /// Return the canonical CLI/config name for this profile.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GovAccessible => "gov-accessible",
            Self::AgentSkill => "agent-skill",
            Self::Madr => "madr",
            Self::Standards => "standards",
        }
    }

    /// Detect the most appropriate [`LintProfile`] from a file path and document contents.
    pub fn detect(source: &str, file_path: Option<&str>) -> Option<Self> {
        if let Some(raw_path) = file_path {
            let norm = raw_path.replace('\\', "/").to_ascii_lowercase();
            let base = norm.rsplit('/').next().unwrap_or(norm.as_str());
            if base == "skill.md" {
                return Some(Self::AgentSkill);
            }
            if norm.starts_with("adr/") || norm.contains("/adr/") || base.starts_with("adr-") {
                return Some(Self::Madr);
            }
        }

        let (meta, fm_end) = crate::metadata::front_matter(source)
            .ok()
            .unwrap_or((None, 0));
        let body = &source[fm_end..];

        if let Some(ref m) = meta {
            if let Some(profile_name) = m.values.get("lint_profile").and_then(|v| v.as_str())
                && let Some(profile) = Self::from_name(profile_name)
            {
                return Some(profile);
            }
            let has_nonempty_str = |k: &str| {
                m.values
                    .get(k)
                    .and_then(|v| v.as_str())
                    .is_some_and(|s| !s.trim().is_empty())
            };
            if has_nonempty_str("name")
                && has_nonempty_str("description")
                && (m.values.contains_key("allowed-tools")
                    || m.values.contains_key("user-invocable"))
            {
                return Some(Self::AgentSkill);
            }
            if has_nonempty_str("status")
                && (m.values.contains_key("decision-makers")
                    || m.values.contains_key("consulted")
                    || m.values.contains_key("informed"))
            {
                return Some(Self::Madr);
            }
            if has_nonempty_str("sdo")
                || has_nonempty_str("rfc")
                || has_nonempty_str("standard")
                || has_nonempty_str("docName")
            {
                return Some(Self::Standards);
            }
            let is_ja = m
                .values
                .get("lang")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.trim().to_ascii_lowercase().starts_with("ja"));
            let is_external = m
                .values
                .get("audience")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("external"));
            if is_ja
                && is_external
                && (body.contains(":::requirement")
                    || body.contains("```egov-law")
                    || body.contains("```form-spec")
                    || body.contains("```dcat")
                    || body.contains("```dpia")
                    || body.contains("```ocds")
                    || body.contains("```amendment"))
            {
                return Some(Self::GovAccessible);
            }
        }
        None
    }
}

impl fmt::Display for LintProfile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// Configuration for [`lint`].
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LintOptions {
    /// Preset domain lint profile (`gov-accessible`, `agent-skill`, or `madr`).
    pub profile: Option<LintProfile>,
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
            profile: None,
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

    if let Some(meta) = &ctx.analysis.metadata
        && let Err(message) = crate::typesetting::Settings::from_metadata(meta)
        && let Some(level) =
            effective_severity(lint_options, "invalid-typesetting", LintSeverity::Error)
    {
        let start = source.find("typesetting").unwrap_or(0);
        push_span_issue(
            &mut issues,
            "invalid-typesetting",
            level,
            &ctx.line_index.span_of(start, start + "typesetting".len()),
            message,
        );
    }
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
    check_gov_accessible_rules(source, ctx, lint_options, &mut issues);
    check_agent_skill_rules(source, ctx, lint_options, &mut issues);
    check_madr_rules(source, ctx, lint_options, &mut issues);
    check_standards_rules(source, render_options, lint_options, &mut issues);
    check_ui_spec_crossref(source, render_options, ctx, lint_options, &mut issues);
    check_normative_ambiguity(ctx, lint_options, &mut issues);
    check_unresolved_variables(ctx, lint_options, &mut issues);
    check_unresolved_clause_refs(ctx, lint_options, &mut issues);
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
        "invalid-typesetting" => "Invalid Japanese typesetting profile or grid",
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
        "unresolved-entity-ref" => "Referenced typed entity ID does not exist",
        "unresolved-include" => "Include directive path was not provided by host",
        "circular-include" => "Include directives form a dependency cycle",
        "unresolved-variable" => "Template variable placeholder was not expanded",
        "unresolved-clause-ref" => {
            "Referenced clause number (第N条 / Article N) is not defined in this document"
        }
        "missing-h1" => "Accessible documents must contain a top-level H1 heading",
        "multiple-h1" => "Document should have only one top-level H1 heading",
        "missing-document-lang" => {
            "Front matter should declare a non-empty document language (lang)"
        }
        "bare-url-link" => {
            "Bare URLs should be replaced with descriptive link text for accessibility"
        }
        "unlabeled-code-block" => {
            "Fenced code blocks should declare an explicit language identifier"
        }
        "skill-missing-front-matter" => {
            "Agent skill document must start with YAML or TOML front matter"
        }
        "skill-missing-name" => "Agent skill front matter must specify a non-empty name",
        "skill-missing-description" => {
            "Agent skill front matter must specify a non-empty description"
        }
        "skill-excessive-length" => "Agent skill document exceeds recommended maximum line count",
        "skill-missing-heading" => {
            "Agent skill document should organize instructions with at least one heading"
        }
        "madr-missing-h1" => "MADR decision record must have a top-level H1 title",
        "madr-missing-status" => "MADR decision record must declare a decision status",
        "madr-invalid-status" => {
            "MADR decision status should be proposed, accepted, rejected, deprecated, or superseded"
        }
        "madr-missing-context" => {
            "MADR decision record must include a Context (and Problem Statement) section"
        }
        "madr-missing-decision" => "MADR decision record must include a Decision (Outcome) section",
        "madr-missing-consequences" => "MADR decision record should include a Consequences section",
        "normative-ambiguity" => {
            "Requirement block uses ambiguous wording or lacks a normative keyword"
        }
        "redundant-image-alt" => {
            "Image alt text is generic, redundant, or resembles a raw filename"
        }
        "non-descriptive-heading" => {
            "Heading text is empty, punctuation-only, or a placeholder title"
        }
        "missing-table-caption" => {
            "Markdown table should provide an explicit caption or {#tbl:...} label"
        }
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

fn profile_rule_severity(profile: Option<LintProfile>, rule: &str) -> Option<LintSeverity> {
    let profile = profile?;
    match profile {
        LintProfile::GovAccessible => match rule {
            "missing-image-alt"
            | "missing-diagram-alt"
            | "empty-link-text"
            | "generic-link-text"
            | "empty-table-header"
            | "heading-level-skip"
            | "broken-fragment-link"
            | "missing-h1" => Some(LintSeverity::Error),
            "multiple-h1"
            | "missing-document-lang"
            | "bare-url-link"
            | "unlabeled-code-block"
            | "normative-ambiguity"
            | "redundant-image-alt"
            | "non-descriptive-heading" => Some(LintSeverity::Warning),
            _ => None,
        },
        LintProfile::AgentSkill => match rule {
            "potential-secret"
            | "skill-missing-front-matter"
            | "skill-missing-name"
            | "skill-missing-description" => Some(LintSeverity::Error),
            "draft-marker" | "skill-excessive-length" | "skill-missing-heading" => {
                Some(LintSeverity::Warning)
            }
            _ => None,
        },
        LintProfile::Madr => match rule {
            "madr-missing-h1"
            | "madr-missing-status"
            | "madr-missing-context"
            | "madr-missing-decision" => Some(LintSeverity::Error),
            "madr-invalid-status" | "madr-missing-consequences" => Some(LintSeverity::Warning),
            _ => None,
        },
        LintProfile::Standards => match rule {
            "abnf-undefined-rule"
            | "cddl-undefined-rule"
            | "iso10241-missing-definition"
            | "iso10241-circular-term" => Some(LintSeverity::Error),
            "rfc2119-boilerplate"
            | "iso-directives-verb"
            | "ui-spec-crossref"
            | "normative-ambiguity" => Some(LintSeverity::Warning),
            _ => None,
        },
    }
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
        None => Some(profile_rule_severity(options.profile, rule).unwrap_or(default)),
    }
}

fn effective_optional_severity(options: &LintOptions, rule: &str) -> Option<LintSeverity> {
    match options.rules.get(rule) {
        Some(RuleLevel::Off) => None,
        Some(RuleLevel::Info) => Some(LintSeverity::Info),
        Some(RuleLevel::Warning) => Some(LintSeverity::Warning),
        Some(RuleLevel::Error) => Some(LintSeverity::Error),
        None => profile_rule_severity(options.profile, rule),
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

pub(crate) use crate::util::percent_decode_lenient as percent_decode;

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
    if ctx.analysis.audience != Some(Audience::External)
        && options.profile != Some(LintProfile::AgentSkill)
    {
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
    for (item, span) in &ctx.policies {
        if let Some(first_line) = defined.get(&item.id) {
            if let Some(severity) = dup_sev {
                push_span_issue(
                    issues,
                    "duplicate-policy-id",
                    severity,
                    span,
                    format!(
                        "duplicate policy id {:?} (first defined at line {first_line})",
                        item.id
                    ),
                );
            }
        } else {
            defined.insert(item.id.clone(), span.line);
        }
    }

    let Some(severity) = ref_sev else {
        return;
    };

    let _ = check_unresolved_policy_refs(&ctx.analysis, &defined, severity, issues);
}

pub(crate) fn check_unresolved_policy_refs<V>(
    analysis: &crate::analyze::DocumentAnalysis,
    defined: &HashMap<String, V>,
    severity: LintSeverity,
    issues: &mut Vec<LintIssue>,
) -> bool {
    let mut added = false;
    for fence in &analysis.fences {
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
                    added = true;
                }
            }
        }
    }

    for link in &analysis.links {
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
            added = true;
        }
    }
    added
}

pub(crate) fn extract_include_refs(ctx: &AnalysisContext<'_>) -> Vec<(String, TextSpan)> {
    let text = ctx.body.text.as_ref();
    let mut out = Vec::new();
    let _ = crate::publication::for_each_include_ref(text, |inc| {
        let orig_start = ctx.body.original(inc.range.start);
        let orig_end = ctx.body.original_end(inc.range.start, inc.range.end);
        let span = ctx.line_index.span_of(orig_start, orig_end);
        out.push((inc.path.to_owned(), span));
        Ok::<bool, std::convert::Infallible>(true)
    });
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

fn check_gov_accessible_rules(
    source: &str,
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let doc_start = ctx.line_index.span_of(0, 0);

    if let Some(severity) = effective_optional_severity(options, "missing-h1")
        && !ctx.analysis.headings.iter().any(|h| h.level == 1)
    {
        push_span_issue(
            issues,
            "missing-h1",
            severity,
            &doc_start,
            "document is missing a top-level H1 heading".to_owned(),
        );
    }

    if let Some(severity) = effective_optional_severity(options, "multiple-h1") {
        for heading in ctx
            .analysis
            .headings
            .iter()
            .filter(|h| h.level == 1)
            .skip(1)
        {
            push_span_issue(
                issues,
                "multiple-h1",
                severity,
                &heading.span,
                format!("multiple top-level H1 headings: {:?}", heading.text),
            );
        }
    }

    if let Some(severity) = effective_optional_severity(options, "missing-document-lang") {
        let has_lang = ctx.analysis.metadata.as_ref().is_some_and(|meta| {
            ["lang", "language"].into_iter().any(|key| {
                meta.values
                    .get(key)
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|value| !value.trim().is_empty())
            })
        });
        if !has_lang {
            push_span_issue(
                issues,
                "missing-document-lang",
                severity,
                &doc_start,
                "front matter is missing a non-empty \"lang\" attribute".to_owned(),
            );
        }
    }

    if let Some(severity) = effective_optional_severity(options, "bare-url-link") {
        for link in &ctx.analysis.links {
            let is_http = link.target.starts_with("http://") || link.target.starts_with("https://");
            if is_http
                && (link.kind == LinkKind::Autolink || link.text.trim() == link.target.trim())
            {
                push_span_issue(
                    issues,
                    "bare-url-link",
                    severity,
                    &link.span,
                    format!(
                        "bare URL link {:?} should use descriptive link text",
                        link.target
                    ),
                );
            }
        }
    }

    if let Some(severity) = effective_optional_severity(options, "unlabeled-code-block") {
        for fence in &ctx.analysis.fences {
            if fence.language.trim().is_empty() {
                push_span_issue(
                    issues,
                    "unlabeled-code-block",
                    severity,
                    &fence.span,
                    "fenced code block should specify a language identifier".to_owned(),
                );
            }
        }
    }

    if let Some(severity) = effective_optional_severity(options, "redundant-image-alt") {
        for image in &ctx.analysis.images {
            let alt = image.alt.trim();
            if !alt.is_empty() && is_redundant_image_alt(alt) {
                push_span_issue(
                    issues,
                    "redundant-image-alt",
                    severity,
                    &image.span,
                    format!(
                        "image alt text {alt:?} is generic, redundant, or resembles a filename"
                    ),
                );
            }
        }
    }

    if let Some(severity) = effective_optional_severity(options, "non-descriptive-heading") {
        for heading in &ctx.analysis.headings {
            let trimmed = heading.text.trim();
            if is_non_descriptive_heading(trimmed) {
                push_span_issue(
                    issues,
                    "non-descriptive-heading",
                    severity,
                    &heading.span,
                    format!("heading text {trimmed:?} should be descriptive"),
                );
            }
        }
    }

    if let Some(severity) = effective_optional_severity(options, "missing-table-caption") {
        for table in &ctx.analysis.tables {
            if !table_has_caption_or_label(source, ctx, table) {
                push_span_issue(
                    issues,
                    "missing-table-caption",
                    severity,
                    &table.span,
                    "Markdown table should have a preceding caption or {#tbl:...} label".to_owned(),
                );
            }
        }
    }
}

fn is_redundant_image_alt(alt: &str) -> bool {
    let lower = alt.trim().to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "image" | "picture" | "photo" | "icon" | "img" | "graphic" | "figure" | "chart" | "diagram"
    ) || matches!(alt.trim(), "図" | "画像" | "写真" | "アイコン")
    {
        return true;
    }
    if ["image of ", "picture of ", "photo of ", "graphic of "]
        .iter()
        .any(|p| lower.starts_with(p))
    {
        return true;
    }
    [".png", ".jpg", ".jpeg", ".gif", ".svg", ".webp", ".bmp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn is_non_descriptive_heading(text: &str) -> bool {
    if text.is_empty() || !text.chars().any(char::is_alphanumeric) {
        return true;
    }
    let lower = text.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "untitled" | "section" | "details" | "tbd" | "todo" | "heading"
    ) || matches!(text, "無題" | "仮題" | "見出し")
}

fn table_has_caption_or_label(
    source: &str,
    ctx: &AnalysisContext<'_>,
    table: &crate::analyze::AnalyzedTable,
) -> bool {
    if ctx.analysis.labels.iter().any(|lbl| {
        lbl.kind == crate::analyze::LabelKind::Table
            && ((lbl.span.end_line <= table.span.line
                && table.span.line.saturating_sub(lbl.span.end_line) <= 2)
                || (lbl.span.line >= table.span.end_line
                    && lbl.span.line.saturating_sub(table.span.end_line) <= 2))
    }) {
        return true;
    }
    let before = source
        .get(..table.span.start.min(source.len()))
        .unwrap_or("");
    let mut non_empty_checked = 0usize;
    for raw_line in before.lines().rev() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        non_empty_checked += 1;
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("table:")
            || trimmed.starts_with(": ")
            || trimmed.starts_with("表:")
            || trimmed.starts_with("表：")
            || lower.contains("{#tbl:")
            || lower.contains("<caption")
        {
            return true;
        }
        if non_empty_checked >= 2 {
            break;
        }
    }
    false
}

fn check_agent_skill_rules(
    source: &str,
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    const SKILL_MAX_LINES: usize = 500;
    let doc_start = ctx.line_index.span_of(0, 0);

    match &ctx.analysis.metadata {
        None => {
            if let Some(severity) =
                effective_optional_severity(options, "skill-missing-front-matter")
            {
                push_span_issue(
                    issues,
                    "skill-missing-front-matter",
                    severity,
                    &doc_start,
                    "agent skill document is missing YAML or TOML front matter".to_owned(),
                );
            }
        }
        Some(meta) => {
            if let Some(severity) = effective_optional_severity(options, "skill-missing-name")
                && meta
                    .values
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .is_none_or(|value| value.trim().is_empty())
            {
                push_span_issue(
                    issues,
                    "skill-missing-name",
                    severity,
                    &doc_start,
                    "agent skill front matter is missing a non-empty \"name\"".to_owned(),
                );
            }

            if let Some(severity) =
                effective_optional_severity(options, "skill-missing-description")
                && meta
                    .values
                    .get("description")
                    .and_then(serde_json::Value::as_str)
                    .is_none_or(|value| value.trim().is_empty())
            {
                push_span_issue(
                    issues,
                    "skill-missing-description",
                    severity,
                    &doc_start,
                    "agent skill front matter is missing a non-empty \"description\"".to_owned(),
                );
            }
        }
    }

    if let Some(severity) = effective_optional_severity(options, "skill-excessive-length") {
        let line_count = source.lines().count();
        if line_count > SKILL_MAX_LINES {
            let end_span = ctx.line_index.span_of(source.len(), source.len());
            push_span_issue(
                issues,
                "skill-excessive-length",
                severity,
                &end_span,
                format!(
                    "agent skill document is {line_count} lines (recommended maximum: {SKILL_MAX_LINES})"
                ),
            );
        }
    }

    if let Some(severity) = effective_optional_severity(options, "skill-missing-heading")
        && ctx.analysis.headings.is_empty()
    {
        push_span_issue(
            issues,
            "skill-missing-heading",
            severity,
            &doc_start,
            "agent skill document should include at least one section heading".to_owned(),
        );
    }
}

fn check_madr_rules(
    source: &str,
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let doc_start = ctx.line_index.span_of(0, 0);

    if let Some(severity) = effective_optional_severity(options, "madr-missing-h1")
        && !ctx.analysis.headings.iter().any(|h| h.level == 1)
    {
        push_span_issue(
            issues,
            "madr-missing-h1",
            severity,
            &doc_start,
            "MADR decision record is missing a top-level H1 heading".to_owned(),
        );
    }

    let status_sev = effective_optional_severity(options, "madr-missing-status");
    let invalid_status_sev = effective_optional_severity(options, "madr-invalid-status");
    if status_sev.is_some() || invalid_status_sev.is_some() {
        match extract_madr_status(source, ctx) {
            None => {
                if let Some(severity) = status_sev {
                    push_span_issue(
                        issues,
                        "madr-missing-status",
                        severity,
                        &doc_start,
                        "MADR decision record is missing a status declaration".to_owned(),
                    );
                }
            }
            Some((status, offset)) => {
                if let Some(severity) = invalid_status_sev
                    && !is_valid_madr_status(&status)
                {
                    let span = ctx.line_index.span_of(offset, offset);
                    push_span_issue(
                        issues,
                        "madr-invalid-status",
                        severity,
                        &span,
                        format!(
                            "unrecognized MADR status {status:?} (expected proposed, accepted, rejected, deprecated, or superseded)"
                        ),
                    );
                }
            }
        }
    }

    let normalized_headings: Vec<String> = ctx
        .analysis
        .headings
        .iter()
        .filter(|h| h.level >= 2)
        .map(|h| h.text.trim().to_ascii_lowercase())
        .collect();

    if let Some(severity) = effective_optional_severity(options, "madr-missing-context")
        && !normalized_headings.iter().any(|text| {
            text == "context"
                || text == "context and problem statement"
                || text.starts_with("context and ")
        })
    {
        push_span_issue(
            issues,
            "madr-missing-context",
            severity,
            &doc_start,
            "MADR decision record is missing a \"Context and Problem Statement\" section"
                .to_owned(),
        );
    }

    if let Some(severity) = effective_optional_severity(options, "madr-missing-decision")
        && !normalized_headings.iter().any(|text| {
            text == "decision" || text == "decision outcome" || text.starts_with("decision ")
        })
    {
        push_span_issue(
            issues,
            "madr-missing-decision",
            severity,
            &doc_start,
            "MADR decision record is missing a \"Decision Outcome\" section".to_owned(),
        );
    }

    if let Some(severity) = effective_optional_severity(options, "madr-missing-consequences")
        && !normalized_headings.iter().any(|text| {
            text == "consequences"
                || text.starts_with("consequences ")
                || text.starts_with("consequences:")
        })
    {
        push_span_issue(
            issues,
            "madr-missing-consequences",
            severity,
            &doc_start,
            "MADR decision record should include a \"Consequences\" section".to_owned(),
        );
    }
}

fn extract_madr_status(source: &str, ctx: &AnalysisContext<'_>) -> Option<(String, usize)> {
    if let Some(val) = ctx
        .analysis
        .metadata
        .as_ref()
        .and_then(|meta| meta.values.get("status"))
        .and_then(serde_json::Value::as_str)
    {
        let trimmed = val.trim();
        return (!trimmed.is_empty()).then(|| (trimmed.to_owned(), 0));
    }

    let first_h2 = ctx
        .analysis
        .headings
        .iter()
        .find(|h| h.level >= 2)
        .map_or(source.len(), |h| h.span.start.min(source.len()));
    let header_slice = source.get(..first_h2).unwrap_or(source);
    let mut offset = 0usize;
    let mut lines = header_slice.split_inclusive('\n').peekable();
    if let Some(&first_line) = lines.peek() {
        let trimmed = first_line.trim();
        if trimmed == "---" || trimmed == "+++" {
            let is_yaml = trimmed == "---";
            offset += first_line.len();
            lines.next();
            for line in lines.by_ref() {
                offset += line.len();
                let t = line.trim();
                if (is_yaml && (t == "---" || t == "...")) || (!is_yaml && t == "+++") {
                    break;
                }
            }
        }
    }
    for line in lines {
        let trimmed = line.trim();
        let cleaned = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
            .unwrap_or(trimmed)
            .trim();
        if let Some(prefix) = cleaned.get(..7)
            && prefix.eq_ignore_ascii_case("status:")
        {
            let val = cleaned[7..].trim();
            return (!val.is_empty()).then(|| (val.to_owned(), offset));
        }
        offset += line.len();
    }

    for heading in &ctx.analysis.headings {
        if heading.level >= 2 && heading.text.trim().eq_ignore_ascii_case("status") {
            let start = heading.span.end.min(source.len());
            let end = heading.section_end.min(source.len());
            if let Some(section) = source.get(start..end) {
                let mut rel_off = 0usize;
                for line in section.split_inclusive('\n') {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() && !trimmed.starts_with("<!--") {
                        let cleaned = trimmed
                            .strip_prefix("- ")
                            .or_else(|| trimmed.strip_prefix("* "))
                            .or_else(|| trimmed.strip_prefix("+ "))
                            .unwrap_or(trimmed)
                            .trim();
                        if !cleaned.is_empty() {
                            return Some((cleaned.to_owned(), start + rel_off));
                        }
                    }
                    rel_off += line.len();
                }
            }
            return None;
        }
    }

    None
}

fn is_valid_madr_status(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    let first = lower
        .split(|ch: char| ch.is_whitespace() || ch == ',' || ch == ';')
        .next()
        .unwrap_or_default();
    matches!(
        first,
        "proposed" | "accepted" | "rejected" | "deprecated" | "superseded"
    )
}

fn check_standards_rules(
    source: &str,
    options: &RenderOptions,
    lint_options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    if lint_options.profile != Some(LintProfile::Standards) {
        return;
    }
    let Ok(report) = crate::standards::lint_standards(source, options) else {
        return;
    };
    for item in report.issues {
        push_span_issue(
            issues,
            &item.rule_id,
            item.severity,
            &item.span,
            item.message,
        );
    }
}

fn check_ui_spec_crossref(
    source: &str,
    options: &RenderOptions,
    ctx: &AnalysisContext<'_>,
    lint_options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    if !source.contains("data-spec-id") {
        return;
    }
    let Some(severity) =
        effective_severity(lint_options, "ui-spec-crossref", LintSeverity::Warning)
    else {
        return;
    };
    let Ok(check) = crate::standards::check_ui_spec_cross_references(source, options) else {
        return;
    };
    let span = ctx.line_index.span_of(0, source.len().min(1));
    for missing in check.missing_in_spec {
        push_span_issue(
            issues,
            "ui-spec-crossref",
            severity,
            &span,
            format!(
                "browser mockup references data-spec-id `{missing}` not declared in any ui-spec fence"
            ),
        );
    }
}

fn check_normative_ambiguity(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_optional_severity(options, "normative-ambiguity") else {
        return;
    };

    for req in crate::myst::scan_requirement_directives(&ctx.body.text) {
        let body = req.body.trim();
        let start = ctx.body.original(req.start);
        let end = ctx.body.original_end(req.start, req.end);
        let span = ctx.line_index.span_of(start, end);
        if let Some(ambiguous) = find_ambiguous_normative_phrase(body) {
            push_span_issue(
                issues,
                "normative-ambiguity",
                severity,
                &span,
                format!(
                    "requirement `{}` uses ambiguous wording (`{ambiguous}`); use concrete normative obligations",
                    req.id
                ),
            );
        } else if !body.is_empty() && !has_normative_keyword(body) {
            push_span_issue(
                issues,
                "normative-ambiguity",
                severity,
                &span,
                format!(
                    "requirement `{}` lacks an explicit normative keyword (MUST/SHALL/SHOULD/MAY or 〜しなければならない/〜すること)",
                    req.id
                ),
            );
        }
    }
}

fn contains_ascii_term(haystack_lower: &str, term: &str) -> bool {
    let check_left = term
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric);
    let check_right = term
        .as_bytes()
        .last()
        .is_some_and(u8::is_ascii_alphanumeric);
    let mut offset = 0usize;
    while let Some(pos) = haystack_lower[offset..].find(term) {
        let start = offset + pos;
        let end = start + term.len();
        let left_ok = !check_left
            || haystack_lower[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric());
        let right_ok = !check_right
            || haystack_lower[end..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric());
        if left_ok && right_ok {
            return true;
        }
        offset = end;
    }
    false
}

fn find_ambiguous_normative_phrase(body: &str) -> Option<&'static str> {
    const EN_AMBIGUOUS: &[&str] = &[
        "as appropriate",
        "as needed",
        "when necessary",
        "if necessary",
        "if possible",
        "where practicable",
        "and/or",
        "etc.",
        "reasonably",
        "reasonable",
        "todo",
        "tbd",
    ];
    const JA_AMBIGUOUS: &[&str] = &[
        "適切に",
        "適切な措置",
        "必要に応じて",
        "原則として",
        "なるべく",
        "できるだけ",
        "すみやかに",
        "速やかに",
        "適宜",
    ];
    let lower = body.to_ascii_lowercase();
    EN_AMBIGUOUS
        .iter()
        .copied()
        .find(|phrase| contains_ascii_term(&lower, phrase))
        .or_else(|| {
            JA_AMBIGUOUS
                .iter()
                .copied()
                .find(|phrase| body.contains(phrase))
        })
}

fn has_normative_keyword(body: &str) -> bool {
    const EN_NORMATIVE: &[&str] = &[
        "must",
        "shall",
        "should",
        "may",
        "required",
        "recommended",
        "optional",
        "prohibited",
    ];
    const JA_NORMATIVE: &[&str] = &[
        "しなければならない",
        "してはならない",
        "するものとする",
        "しないものとする",
        "すること",
        "しないこと",
        "推奨",
        "任意",
        "必須",
        "禁止",
    ];
    let lower = body.to_ascii_lowercase();
    EN_NORMATIVE
        .iter()
        .any(|kw| contains_ascii_term(&lower, kw))
        || JA_NORMATIVE.iter().any(|kw| body.contains(kw))
}

static UNRESOLVED_VAR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{[ \t]*([^\s{}:]+)[ \t]*\}\}").expect("var pattern"));

static CLAUSE_JA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"第([0-9０-９]+)条").expect("ja clause pattern"));

static CLAUSE_EN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bArticle[ \t]+([0-9]+)\b").expect("en clause pattern"));

fn parse_clause_digits(raw: &str) -> Option<usize> {
    let ascii: String = raw
        .chars()
        .map(|c| {
            if ('０'..='９').contains(&c) {
                char::from_u32((c as u32) - ('０' as u32) + ('0' as u32)).unwrap_or(c)
            } else {
                c
            }
        })
        .collect();
    ascii.parse::<usize>().ok()
}

fn check_unresolved_variables(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_optional_severity(options, "unresolved-variable") else {
        return;
    };
    for seg in &ctx.prose_segments {
        if !seg.text.contains("{{") {
            continue;
        }
        for m in UNRESOLVED_VAR.find_iter(&seg.text) {
            if crate::inline::escaped(&seg.text, m.start()) {
                continue;
            }
            let (start, end) = if seg.verbatim_in_source {
                (seg.orig_start + m.start(), seg.orig_start + m.end())
            } else {
                (seg.orig_start, seg.orig_end)
            };
            if seg.verbatim_in_source && crate::inline::escaped(ctx.line_index.source(), start) {
                continue;
            }
            let span = ctx.line_index.span_of(start, end);
            push_span_issue(
                issues,
                "unresolved-variable",
                severity,
                &span,
                format!("unresolved variable placeholder `{}`", m.as_str()),
            );
        }
    }
}

fn check_unresolved_clause_refs(
    ctx: &AnalysisContext<'_>,
    options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    let Some(severity) = effective_optional_severity(options, "unresolved-clause-ref") else {
        return;
    };
    let mut defined = HashSet::new();
    for heading in &ctx.analysis.headings {
        for cap in CLAUSE_JA.captures_iter(&heading.text) {
            if let Some(n) = parse_clause_digits(&cap[1]) {
                defined.insert(n);
            }
        }
        for cap in CLAUSE_EN.captures_iter(&heading.text) {
            if let Some(n) = parse_clause_digits(&cap[1]) {
                defined.insert(n);
            }
        }
    }
    let mut fence = crate::util::MarkdownFenceScanner::default();
    for line in ctx.body.text.lines() {
        let stripped = line.trim_end_matches(['\r', '\n']);
        if matches!(
            fence.step(stripped),
            crate::util::FenceState::Inside
                | crate::util::FenceState::Opened
                | crate::util::FenceState::Closed
        ) {
            continue;
        }
        let mut trimmed = stripped.trim_start();
        let marker = if let Some(rest) = trimmed.strip_prefix("**") {
            trimmed = rest;
            Some("**")
        } else if let Some(rest) = trimmed.strip_prefix("__") {
            trimmed = rest;
            Some("__")
        } else {
            None
        };
        if let Some(cap) = CLAUSE_JA.captures(trimmed)
            && let Some(m) = cap.get(0)
            && m.start() == 0
            && let Some(n) = parse_clause_digits(&cap[1])
        {
            let mut rest = &trimmed[m.end()..];
            if let Some(mark) = marker {
                rest = rest.strip_prefix(mark).unwrap_or(rest);
            }
            if rest.is_empty() || rest.starts_with(['（', '(', ' ', '\u{3000}', '\t', '：', ':'])
            {
                defined.insert(n);
            }
        }
        if let Some(cap) = CLAUSE_EN.captures(trimmed)
            && let Some(m) = cap.get(0)
            && m.start() == 0
            && let Some(n) = parse_clause_digits(&cap[1])
        {
            let mut rest = &trimmed[m.end()..];
            if let Some(mark) = marker {
                rest = rest.strip_prefix(mark).unwrap_or(rest);
            }
            if rest.is_empty() || rest.starts_with(['.', ':', '—', '–', '-', '(']) {
                defined.insert(n);
            }
        }
    }
    if defined.is_empty() {
        return;
    }

    for seg in &ctx.prose_segments {
        for re in [&*CLAUSE_JA, &*CLAUSE_EN] {
            for cap in re.captures_iter(&seg.text) {
                let whole = cap.get(0).expect("clause match");
                let Some(num) = parse_clause_digits(&cap[1]) else {
                    continue;
                };
                if defined.contains(&num) {
                    continue;
                }
                let (start, end) = if seg.verbatim_in_source {
                    (seg.orig_start + whole.start(), seg.orig_start + whole.end())
                } else {
                    (seg.orig_start, seg.orig_end)
                };
                let span = ctx.line_index.span_of(start, end);
                push_span_issue(
                    issues,
                    "unresolved-clause-ref",
                    severity,
                    &span,
                    format!(
                        "referenced clause `{}` is not defined in this document",
                        whole.as_str()
                    ),
                );
            }
        }
    }
}

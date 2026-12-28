// SPDX-License-Identifier: MIT OR Apache-2.0

//! Configurable, read-only document linter built on top of [`crate::analyze()`].

mod profiles;
mod rules;
mod sarif;

use std::{collections::BTreeMap, error::Error, fmt};

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::{
    MetadataError, RenderOptions,
    analysis::analyze::{AnalysisContext, analyze_internal},
};

use self::profiles::{
    check_agent_skill_rules, check_gov_accessible_rules, check_madr_rules,
    check_normative_ambiguity, check_standards_rules, check_ui_spec_crossref,
};
use self::rules::{
    check_broken_fragment_link, check_draft_marker, check_duplicate_heading, check_empty_link_text,
    check_empty_table_header, check_generic_link_text, check_heading_level_skip,
    check_missing_diagram_alt, check_missing_image_alt, check_policy_catalog,
    check_potential_secret, check_render_diagnostics, check_unresolved_clause_refs,
    check_unresolved_includes, check_unresolved_variables, check_unused_footnote,
};
pub(crate) use self::rules::{check_unresolved_policy_refs, extract_include_refs, percent_decode};
pub use self::sarif::sarif_log;

const CUSTOM_REGEX_SIZE_LIMIT: usize = 1 << 20;

/// Errors returned when linting cannot proceed (invalid metadata or lint configuration).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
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
#[non_exhaustive]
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
    /// Preset domain lint profile (`gov-accessible`, `agent-skill`, `madr`, or `standards`).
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
    let needs_ir =
        lint_options.profile == Some(LintProfile::Standards) || source.contains("data-spec-id");
    let shared_ir = if needs_ir {
        crate::parse_document(source, render_options).ok()
    } else {
        None
    };
    check_standards_rules(source, ctx, shared_ir.as_ref(), lint_options, &mut issues);
    check_ui_spec_crossref(source, ctx, shared_ir.as_ref(), lint_options, &mut issues);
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

const MAX_CUSTOM_SECRET_PATTERNS: usize = 64;

pub(crate) fn compile_custom_patterns(patterns: &[String]) -> Result<Vec<Regex>, LintError> {
    if patterns.len() > MAX_CUSTOM_SECRET_PATTERNS {
        return Err(LintError::InvalidPattern {
            pattern: String::new(),
            message: format!(
                "too many custom secret patterns ({} > {MAX_CUSTOM_SECRET_PATTERNS})",
                patterns.len()
            ),
        });
    }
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
            | "normative-ambiguity"
            | "informative-normative-keyword"
            | "open-spec-issue" => Some(LintSeverity::Warning),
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
    span: &crate::analysis::analyze::TextSpan,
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

/// Render a deterministic Markdown matrix of all built-in and preset-profile lint rules
/// and their default severities across `default`, `gov-accessible`, `agent-skill`, `madr`, and `standards`.
pub fn lint_rules_markdown() -> String {
    use std::fmt::Write as _;

    const RULES: &[(&str, Option<LintSeverity>)] = &[
        ("invalid-typesetting", Some(LintSeverity::Error)),
        ("heading-level-skip", Some(LintSeverity::Warning)),
        ("duplicate-heading", Some(LintSeverity::Warning)),
        ("broken-fragment-link", Some(LintSeverity::Error)),
        ("unused-footnote", Some(LintSeverity::Warning)),
        ("render-diagnostic", Some(LintSeverity::Warning)),
        ("missing-image-alt", Some(LintSeverity::Warning)),
        ("missing-diagram-alt", Some(LintSeverity::Warning)),
        ("empty-link-text", Some(LintSeverity::Error)),
        ("generic-link-text", Some(LintSeverity::Info)),
        ("empty-table-header", Some(LintSeverity::Warning)),
        ("draft-marker", Some(LintSeverity::Warning)),
        ("potential-secret", Some(LintSeverity::Error)),
        ("duplicate-policy-id", Some(LintSeverity::Error)),
        ("unresolved-policy-ref", Some(LintSeverity::Error)),
        ("unresolved-include", Some(LintSeverity::Warning)),
        ("unresolved-variable", None),
        ("unresolved-clause-ref", None),
        ("ui-spec-crossref", Some(LintSeverity::Warning)),
        ("missing-h1", None),
        ("multiple-h1", None),
        ("missing-document-lang", None),
        ("bare-url-link", None),
        ("unlabeled-code-block", None),
        ("redundant-image-alt", None),
        ("non-descriptive-heading", None),
        ("missing-table-caption", None),
        ("normative-ambiguity", None),
        ("skill-missing-front-matter", None),
        ("skill-missing-name", None),
        ("skill-missing-description", None),
        ("skill-excessive-length", None),
        ("skill-missing-heading", None),
        ("madr-missing-h1", None),
        ("madr-missing-status", None),
        ("madr-invalid-status", None),
        ("madr-missing-context", None),
        ("madr-missing-decision", None),
        ("madr-missing-consequences", None),
        ("rfc2119-boilerplate", None),
        ("rfc8174-lowercase", None),
        ("iso-directives-verb", None),
        ("iso10241-missing-definition", None),
        ("iso10241-circular-term", None),
        ("abnf-undefined-rule", None),
        ("cddl-undefined-rule", None),
        ("informative-normative-keyword", None),
        ("open-spec-issue", None),
    ];

    let fmt_sev = |sev: Option<LintSeverity>| -> &'static str {
        match sev {
            Some(LintSeverity::Error) => "`error`",
            Some(LintSeverity::Warning) => "`warning`",
            Some(LintSeverity::Info) => "`info`",
            None => "off",
        }
    };

    let mut out = String::new();
    let _ = writeln!(out, "## Lint Rules and Profile Severities\n");
    let _ = writeln!(out, "- Registered lint rules: **{}**\n", RULES.len());
    out.push_str(
        "| Rule ID | Default | `gov-accessible` | `agent-skill` | `madr` | `standards` |\n",
    );
    out.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for &(rule, default_sev) in RULES {
        let gov = profile_rule_severity(Some(LintProfile::GovAccessible), rule).or(default_sev);
        let skill = profile_rule_severity(Some(LintProfile::AgentSkill), rule).or(default_sev);
        let madr = profile_rule_severity(Some(LintProfile::Madr), rule).or(default_sev);
        let std_sev = if rule == "rfc8174-lowercase" {
            Some(LintSeverity::Info)
        } else {
            profile_rule_severity(Some(LintProfile::Standards), rule).or(default_sev)
        };
        let _ = writeln!(
            out,
            "| `{rule}` | {} | {} | {} | {} | {} |",
            fmt_sev(default_sev),
            fmt_sev(gov),
            fmt_sev(skill),
            fmt_sev(madr),
            fmt_sev(std_sev),
        );
    }
    out
}

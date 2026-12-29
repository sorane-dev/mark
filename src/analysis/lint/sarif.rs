// SPDX-License-Identifier: MIT OR Apache-2.0

use super::{LintReport, LintSeverity};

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
        "ui-spec-crossref" => {
            "UI element data-spec-id reference does not resolve to a declared specification entity"
        }
        "rfc2119-boilerplate" => {
            "Standards specification using RFC 2119/8174 keywords should include the RFC 2119/8174 boilerplate"
        }
        "rfc8174-lowercase" => {
            "Lowercase RFC 2119 modal verb appears in a normative context (see RFC 8174)"
        }
        "iso-directives-verb" => {
            "ISO/IEC Directives Part 2 recommends avoiding ambiguous modal verbs in normative prose"
        }
        "iso10241-missing-definition" => {
            "Referenced terminology term is missing a definition in the terms section"
        }
        "iso10241-circular-term" => "Terminology definitions contain a circular dependency cycle",
        "abnf-undefined-rule" => "ABNF grammar references an undefined rule name",
        "cddl-undefined-rule" => "CDDL schema references an undefined rule name",
        "informative-normative-keyword" => {
            "Uppercase RFC 2119 normative keyword appears inside an informative or non-normative container"
        }
        "open-spec-issue" => "Open specification issue block remains in the document",
        _ => rule,
    }
}

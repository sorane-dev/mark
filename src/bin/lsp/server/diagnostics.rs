// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::LazyLock,
};

use regex::Regex;
use serde_json::{Value, json};
use sorane_mark::{
    LinkKind, LintError, LintIssue, LintOptions, LintSeverity, RenderOptions, RuleLevel, lint,
    parse_policy_refs_fence,
};

use super::{
    super::{
        actions,
        fences::collect_fence_src_spans,
        helpers::find_workspace_crossref_target,
        utf16::Utf16Index,
        workspace::{WorkspaceDoc, WorkspaceIndex, target_has_fragment, uri_to_path},
    },
    Server,
};

static BYTE_OFFSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bbyte (\d+)\b").expect("byte offset pattern"));

impl Server {
    pub(super) fn publish_diagnostics(&self, uri: &str, text: &str) -> Value {
        let cached = self.workspace.get(uri).filter(|d| d.text == text);
        let index = cached
            .map(WorkspaceDoc::utf16_index)
            .unwrap_or_else(|| Utf16Index::new(text));
        let mut lint_result = lint(text, &self.render_options, &self.lint_options);
        if let Ok(ref mut report) = lint_result
            && self.workspace.len() >= 2
            && let Some(doc) = cached
        {
            let dup_sev = effective_rule_severity(
                &self.lint_options,
                "duplicate-policy-id",
                LintSeverity::Error,
            );
            let has_local_dups = doc.policy_ids.len() < doc.policies.len();

            report.issues.retain(|issue| {
                if issue.rule == "render-diagnostic"
                    && let Some((_, rest)) = issue
                        .message
                        .rsplit_once("unresolved cross-reference @policy:")
                    && self.workspace.has_policy(rest.trim())
                {
                    return false;
                }
                if issue.rule == "render-diagnostic"
                    && let Some((_, rest)) =
                        issue.message.rsplit_once("unresolved cross-reference @")
                {
                    let target = rest.trim().trim_end_matches('.');
                    if find_workspace_crossref_target(&self.workspace, target).is_some() {
                        return false;
                    }
                }
                if issue.rule == "render-diagnostic"
                    && issue.message.contains("unresolved entity reference [[")
                {
                    return false;
                }
                if issue.rule == "unresolved-policy-ref" {
                    return false;
                }
                if issue.rule == "duplicate-policy-id" && dup_sev.is_some() && has_local_dups {
                    return false;
                }
                if issue.rule == "unresolved-include"
                    && doc.include_refs.iter().any(|(inc_path, s, e)| {
                        *s >= issue.start
                            && *e <= issue.end
                            && (has_host_include(&self.render_options, inc_path)
                                || self
                                    .workspace
                                    .resolve_include_rel(&doc.rel_path, inc_path)
                                    .is_some())
                    })
                {
                    return false;
                }
                true
            });

            let mut added = false;
            if let Some(severity) = dup_sev
                && !doc.policies.is_empty()
            {
                let mut first_local = has_local_dups.then(HashMap::new);
                for (item, span) in &doc.policies {
                    if let Some((first_doc, _, first_span)) =
                        self.workspace.first_policy_def(&item.id)
                        && first_doc.uri != doc.uri
                    {
                        report.issues.push(LintIssue {
                            rule: "duplicate-policy-id".to_owned(),
                            severity,
                            start: span.start,
                            end: span.end,
                            line: span.line,
                            column: span.column,
                            message: format!(
                                "duplicate policy id {:?} (first defined in {:?} at line {})",
                                item.id, first_doc.rel_path, first_span.line
                            ),
                        });
                        added = true;
                    } else if let Some(ref mut seen_local) = first_local {
                        if let Some(&first_line) = seen_local.get(item.id.as_str()) {
                            report.issues.push(LintIssue {
                                rule: "duplicate-policy-id".to_owned(),
                                severity,
                                start: span.start,
                                end: span.end,
                                line: span.line,
                                column: span.column,
                                message: format!(
                                    "duplicate policy id {:?} (first defined at line {first_line})",
                                    item.id
                                ),
                            });
                            added = true;
                        } else {
                            seen_local.insert(item.id.as_str(), span.line);
                        }
                    }
                }
            }

            let broken_rel_sev = effective_rule_severity(
                &self.lint_options,
                "broken-relative-link",
                LintSeverity::Error,
            );
            let broken_frag_sev = effective_rule_severity(
                &self.lint_options,
                "broken-fragment-link",
                LintSeverity::Error,
            );
            let ref_sev = effective_rule_severity(
                &self.lint_options,
                "unresolved-policy-ref",
                LintSeverity::Error,
            );
            if let Some(ref analysis) = doc.analysis {
                if let Some(severity) = ref_sev {
                    for fence in &analysis.fences {
                        if fence.language == "policy-refs"
                            && let Ok(ref_ids) = parse_policy_refs_fence(&fence.source)
                        {
                            for id in ref_ids {
                                if !self.workspace.has_policy(&id) {
                                    report.issues.push(LintIssue {
                                        rule: "unresolved-policy-ref".to_owned(),
                                        severity,
                                        start: fence.span.start,
                                        end: fence.span.end,
                                        line: fence.span.line,
                                        column: fence.span.column,
                                        message: format!(
                                            "unresolved policy reference {id:?} in policy-refs fence"
                                        ),
                                    });
                                    added = true;
                                }
                            }
                        }
                    }
                    for link in &analysis.links {
                        if link.kind == LinkKind::CrossRef
                            && let Some(id) = link.target.strip_prefix("policy:")
                            && !self.workspace.has_policy(id)
                        {
                            report.issues.push(LintIssue {
                                rule: "unresolved-policy-ref".to_owned(),
                                severity,
                                start: link.span.start,
                                end: link.span.end,
                                line: link.span.line,
                                column: link.span.column,
                                message: format!("unresolved inline policy reference @policy:{id}"),
                            });
                            added = true;
                        }
                    }
                }
                if let Some(severity) = effective_rule_severity(
                    &self.lint_options,
                    "unresolved-entity-ref",
                    LintSeverity::Warning,
                ) {
                    for link in &analysis.links {
                        if link.kind == LinkKind::EntityRef
                            && let Some((prefix, id)) = link.target.split_once(':')
                            && !self.workspace.has_entity(prefix, id)
                        {
                            report.issues.push(LintIssue {
                                rule: "unresolved-entity-ref".to_owned(),
                                severity,
                                start: link.span.start,
                                end: link.span.end,
                                line: link.span.line,
                                column: link.span.column,
                                message: format!("unresolved entity reference [[{}]]", link.target),
                            });
                            added = true;
                        }
                    }
                }

                if broken_rel_sev.is_some() || broken_frag_sev.is_some() {
                    for link in &analysis.links {
                        let target = link.target.trim();
                        if target.is_empty() {
                            continue;
                        }
                        match link.kind {
                            LinkKind::Markdown => {
                                if target.starts_with('#') || has_uri_scheme(target) {
                                    continue;
                                }
                                let (path_part, frag_part) = split_md_link_target(target);
                                if path_part.is_empty()
                                    || path_part.starts_with('/')
                                    || !is_markdown_path(path_part)
                                {
                                    continue;
                                }
                                let (resolved, _) = self
                                    .workspace
                                    .resolve_markdown_link_rel(&doc.rel_path, path_part);
                                if let Some(target_doc) = resolved {
                                    if let Some(frag) = frag_part
                                        && let Some(severity) = broken_frag_sev
                                        && !target_has_fragment(target_doc, frag, false)
                                    {
                                        report.issues.push(LintIssue {
                                            rule: "broken-fragment-link".to_owned(),
                                            severity,
                                            start: link.span.start,
                                            end: link.span.end,
                                            line: link.span.line,
                                            column: link.span.column,
                                            message: format!(
                                                "fragment target \"#{frag}\" does not exist in {:?}",
                                                target_doc.rel_path
                                            ),
                                        });
                                        added = true;
                                    }
                                } else if let Some(severity) = broken_rel_sev {
                                    report.issues.push(LintIssue {
                                        rule: "broken-relative-link".to_owned(),
                                        severity,
                                        start: link.span.start,
                                        end: link.span.end,
                                        line: link.span.line,
                                        column: link.span.column,
                                        message: format!(
                                            "relative link target {:?} does not exist in workspace",
                                            link.target
                                        ),
                                    });
                                    added = true;
                                }
                            }
                            LinkKind::WikiNote => {
                                let (note_part, frag_part) =
                                    link.target
                                        .split_once('#')
                                        .map_or((target, None), |(n, f)| {
                                            let frag = f.trim();
                                            (n.trim(), (!frag.is_empty()).then_some(frag))
                                        });
                                if note_part.is_empty() {
                                    continue;
                                }
                                let note_lower = note_part.to_lowercase();
                                let note_key_no_ext = note_lower
                                    .strip_suffix(".markdown")
                                    .or_else(|| note_lower.strip_suffix(".md"))
                                    .unwrap_or(&note_lower);
                                if self.render_options.note_links.contains_key(&note_lower)
                                    || self.render_options.note_links.contains_key(note_key_no_ext)
                                    || self.render_options.note_links.contains_key(note_part)
                                {
                                    continue;
                                }
                                if let Some(target_doc) =
                                    self.workspace.resolve_wikilink_for_lint(note_part)
                                {
                                    if let Some(frag) = frag_part
                                        && let Some(severity) = broken_frag_sev
                                        && !target_has_fragment(target_doc, frag, true)
                                    {
                                        report.issues.push(LintIssue {
                                            rule: "broken-fragment-link".to_owned(),
                                            severity,
                                            start: link.span.start,
                                            end: link.span.end,
                                            line: link.span.line,
                                            column: link.span.column,
                                            message: format!(
                                                "fragment target \"#{frag}\" does not exist in [[{note_part}]]"
                                            ),
                                        });
                                        added = true;
                                    }
                                } else if let Some(severity) = broken_rel_sev {
                                    report.issues.push(LintIssue {
                                        rule: "broken-relative-link".to_owned(),
                                        severity,
                                        start: link.span.start,
                                        end: link.span.end,
                                        line: link.span.line,
                                        column: link.span.column,
                                        message: format!(
                                            "wiki note target [[{note_part}]] does not exist in workspace"
                                        ),
                                    });
                                    added = true;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }

            if let Some(severity) =
                effective_rule_severity(&self.lint_options, "circular-include", LintSeverity::Error)
            {
                for (inc_path, s, e) in &doc.include_refs {
                    if has_host_include(&self.render_options, inc_path) {
                        continue;
                    }
                    if let Some(target_doc) =
                        self.workspace.resolve_include_rel(&doc.rel_path, inc_path)
                        && has_circular_include_to(
                            &self.workspace,
                            &self.render_options,
                            target_doc,
                            &doc.uri,
                        )
                    {
                        let span_pos = index.span_to_range(*s, *e);
                        report.issues.push(LintIssue {
                            rule: "circular-include".to_owned(),
                            severity,
                            start: *s,
                            end: *e,
                            line: span_pos.start.line as usize + 1,
                            column: span_pos.start.character as usize + 1,
                            message: format!("circular include detected involving {inc_path:?}"),
                        });
                        added = true;
                    }
                }
            }

            if added {
                report.issues.sort_by(|a, b| {
                    a.start
                        .cmp(&b.start)
                        .then_with(|| a.end.cmp(&b.end))
                        .then_with(|| a.rule.cmp(&b.rule))
                        .then_with(|| a.message.cmp(&b.message))
                });
            }
        }
        if let Ok(ref mut report) = lint_result
            && (uri_to_path(uri).is_some() || cached.is_some())
            && let Some(severity) = effective_rule_severity(
                &self.lint_options,
                "unresolved-include",
                LintSeverity::Warning,
            )
        {
            let mut src_added = false;
            for (lang, src_path, s, e) in collect_fence_src_spans(text) {
                let err_msg = if matches!(lang.as_str(), "plantuml" | "puml") {
                    Some("external src= is disabled on plantuml fences for security".to_owned())
                } else {
                    self.workspace
                        .resolve_fence_src(uri, &src_path)
                        .err()
                        .map(|reason| format!("fence src={src_path:?}: {reason}"))
                };
                if let Some(message) = err_msg {
                    let span_pos = index.span_to_range(s, e);
                    report.issues.push(LintIssue {
                        rule: "unresolved-fence-src".to_owned(),
                        severity,
                        start: s,
                        end: e,
                        line: span_pos.start.line as usize + 1,
                        column: span_pos.start.character as usize + 1,
                        message,
                    });
                    src_added = true;
                }
            }
            if src_added {
                report.issues.sort_by(|a, b| {
                    a.start
                        .cmp(&b.start)
                        .then_with(|| a.end.cmp(&b.end))
                        .then_with(|| a.rule.cmp(&b.rule))
                        .then_with(|| a.message.cmp(&b.message))
                });
            }
        }
        let diagnostics: Vec<Value> = match lint_result {
            Ok(report) => report
                .issues
                .into_iter()
                .map(|issue| {
                    actions::issue_to_diagnostic(
                        &issue,
                        index.diagnostic_range(issue.start, issue.end),
                    )
                })
                .collect(),
            Err(LintError::Metadata(error)) => {
                let offset = BYTE_OFFSET
                    .captures(&error.message)
                    .and_then(|caps| caps[1].parse::<usize>().ok())
                    .unwrap_or(0);
                vec![json!({
                    "range": index.diagnostic_range(offset, offset),
                    "severity": 1,
                    "source": "soraneMark",
                    "code": "metadata-error",
                    "message": error.to_string()
                })]
            }
            Err(LintError::InvalidPattern { message, .. }) => vec![json!({
                "range": index.diagnostic_range(0, 0),
                "severity": 1,
                "source": "soraneMark",
                "code": "invalid-pattern",
                "message": message
            })],
            Err(other) => vec![json!({
                "range": index.diagnostic_range(0, 0),
                "severity": 1,
                "source": "soraneMark",
                "code": "lint-error",
                "message": other.to_string()
            })],
        };
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": diagnostics
            }
        })
    }
}

fn effective_rule_severity(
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

fn has_host_include(render_options: &RenderOptions, inc_path: &str) -> bool {
    render_options.includes.contains_key(inc_path)
        || inc_path
            .strip_prefix("./")
            .is_some_and(|trimmed| render_options.includes.contains_key(trimmed))
}

fn has_circular_include_to(
    workspace: &WorkspaceIndex,
    render_options: &RenderOptions,
    start: &WorkspaceDoc,
    target_uri: &str,
) -> bool {
    const MAX_VISITED: usize = 256;
    if start.uri == target_uri {
        return true;
    }
    let mut visited = HashSet::new();
    visited.insert(start.uri.as_str());
    let mut queue = VecDeque::new();
    queue.push_back(start);
    while let Some(cur) = queue.pop_front() {
        for (inc_path, _, _) in &cur.include_refs {
            if has_host_include(render_options, inc_path) {
                continue;
            }
            let Some(next) = workspace.resolve_include_rel(&cur.rel_path, inc_path) else {
                continue;
            };
            if next.uri == target_uri {
                return true;
            }
            if visited.len() < MAX_VISITED && visited.insert(next.uri.as_str()) {
                queue.push_back(next);
            }
        }
    }
    false
}

fn split_md_link_target(target: &str) -> (&str, Option<&str>) {
    let (before_frag, frag) = match target.split_once('#') {
        Some((p, f)) => (p, (!f.is_empty()).then_some(f)),
        None => (target, None),
    };
    let path_only = before_frag.split_once('?').map_or(before_frag, |(p, _)| p);
    (path_only, frag)
}

fn has_uri_scheme(target: &str) -> bool {
    if target.starts_with("//") {
        return true;
    }
    match target.split_once(':') {
        Some((scheme, _)) => {
            !scheme.is_empty()
                && scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        }
        None => false,
    }
}

fn is_markdown_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

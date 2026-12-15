// SPDX-License-Identifier: MIT OR Apache-2.0

//! Workspace-wide cross-file Markdown and Wiki link linting.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::{
    DocumentAnalysis, LintError, LintOptions, LintReport, LintSeverity, LintSummary, RenderOptions,
    analyze::{LinkKind, analyze_internal},
    lint::{effective_severity, percent_decode, push_span_issue},
};

/// Lint result for a single file within a [`WorkspaceLintReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WorkspaceLintFile {
    pub path: String,
    pub report: LintReport,
}

/// Aggregated lint results across a collection of Markdown files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct WorkspaceLintReport {
    pub files: Vec<WorkspaceLintFile>,
    pub summary: LintSummary,
}

/// Lint a set of `(relative_path, source)` Markdown files together, including
/// cross-file relative `.md` links and Obsidian `[[Note]]` links.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{LintOptions, RenderOptions, lint_workspace};
///
/// let files = [
///     ("index.md", "# Home\n\nSee [Guide](guide.md#setup).\n"),
///     ("guide.md", "# Guide\n\n## Setup {#setup}\n"),
/// ];
/// let report = lint_workspace(&files, &RenderOptions::default(), &LintOptions::default())
///     .expect("valid input");
/// assert_eq!(report.summary.errors, 0);
/// ```
pub fn lint_workspace(
    files: &[(&str, &str)],
    render_options: &RenderOptions,
    lint_options: &LintOptions,
) -> Result<WorkspaceLintReport, LintError> {
    lint_workspace_with_known_paths(files, &HashSet::new(), render_options, lint_options)
}

/// Like [`lint_workspace`], additionally treating paths in `existing_paths`
/// (normalized `/` relative paths) as valid link targets on disk outside the
/// linted file set.
pub fn lint_workspace_with_known_paths(
    files: &[(&str, &str)],
    existing_paths: &HashSet<String>,
    render_options: &RenderOptions,
    lint_options: &LintOptions,
) -> Result<WorkspaceLintReport, LintError> {
    struct IndexedFile {
        norm_path: String,
        analysis: DocumentAnalysis,
        extra_anchors: HashSet<String>,
    }

    let mut indexed = Vec::with_capacity(files.len());
    let mut reports = Vec::with_capacity(files.len());
    let mut path_to_idx: HashMap<String, usize> = HashMap::new();
    let mut path_stem_to_idx: HashMap<String, usize> = HashMap::new();
    let mut file_stem_counts: HashMap<String, usize> = HashMap::new();
    let mut file_stem_to_idx: HashMap<String, usize> = HashMap::new();

    let norm_existing: HashSet<String> = existing_paths
        .iter()
        .map(|p| normalize_workspace_path(p))
        .collect();

    for &(raw_path, source) in files {
        let report = crate::lint(source, render_options, lint_options)?;
        let ctx = analyze_internal(source, render_options)?;
        let norm_path = normalize_workspace_path(raw_path);
        let idx = indexed.len();
        path_to_idx.entry(norm_path.clone()).or_insert(idx);

        let no_ext = strip_markdown_ext(&norm_path).to_lowercase();
        path_stem_to_idx.entry(no_ext.clone()).or_insert(idx);

        let file_stem = no_ext.rsplit('/').next().unwrap_or(&no_ext).to_owned();
        *file_stem_counts.entry(file_stem.clone()).or_insert(0) += 1;
        file_stem_to_idx.entry(file_stem).or_insert(idx);

        indexed.push(IndexedFile {
            norm_path,
            analysis: ctx.analysis,
            extra_anchors: ctx.extra_anchors,
        });
        reports.push((raw_path.to_owned(), report));
    }

    let rel_severity =
        effective_severity(lint_options, "broken-relative-link", LintSeverity::Error);
    let frag_severity =
        effective_severity(lint_options, "broken-fragment-link", LintSeverity::Error);

    for (file_idx, entry) in indexed.iter().enumerate() {
        let report = &mut reports[file_idx].1;
        let mut added = false;

        for link in &entry.analysis.links {
            match link.kind {
                LinkKind::Markdown => {
                    let Some((path_part, frag_opt)) = split_link_target(&link.target) else {
                        continue;
                    };
                    if path_part.is_empty()
                        || has_uri_scheme(path_part)
                        || !is_markdown_path(path_part)
                    {
                        continue;
                    }
                    let resolved = resolve_relative_path(&entry.norm_path, path_part);
                    if let Some(&target_idx) = path_to_idx.get(&resolved) {
                        if let Some(frag) = frag_opt
                            && let Some(severity) = frag_severity
                            && !target_has_fragment(
                                &indexed[target_idx].analysis,
                                &indexed[target_idx].extra_anchors,
                                frag,
                                false,
                            )
                        {
                            push_span_issue(
                                &mut report.issues,
                                "broken-fragment-link",
                                severity,
                                &link.span,
                                format!(
                                    "fragment target \"#{frag}\" does not exist in {}",
                                    indexed[target_idx].norm_path
                                ),
                            );
                            added = true;
                        }
                    } else if norm_existing.contains(&resolved) {
                        // File exists outside the linted set.
                    } else if let Some(severity) = rel_severity {
                        push_span_issue(
                            &mut report.issues,
                            "broken-relative-link",
                            severity,
                            &link.span,
                            format!("relative link target {:?} does not exist", resolved),
                        );
                        added = true;
                    }
                }
                LinkKind::WikiNote => {
                    let (note_part, frag_opt) = match link.target.split_once('#') {
                        Some((note, frag)) => {
                            (note.trim(), Some(frag.trim()).filter(|f| !f.is_empty()))
                        }
                        None => (link.target.trim(), None),
                    };
                    if note_part.is_empty() {
                        continue;
                    }
                    let note_lower = note_part.to_lowercase();
                    let note_key_no_ext = strip_markdown_ext(&note_lower);
                    if render_options.note_links.contains_key(&note_lower)
                        || render_options.note_links.contains_key(note_key_no_ext)
                    {
                        continue;
                    }
                    let norm_note =
                        strip_markdown_ext(&normalize_workspace_path(note_part)).to_lowercase();
                    let target_idx = path_stem_to_idx.get(&norm_note).copied().or_else(|| {
                        (!norm_note.contains('/')
                            && file_stem_counts.get(&norm_note).copied().unwrap_or(0) == 1)
                            .then(|| file_stem_to_idx.get(&norm_note).copied())
                            .flatten()
                    });
                    if let Some(target_idx) = target_idx {
                        if let Some(frag) = frag_opt
                            && let Some(severity) = frag_severity
                            && !target_has_fragment(
                                &indexed[target_idx].analysis,
                                &indexed[target_idx].extra_anchors,
                                frag,
                                true,
                            )
                        {
                            push_span_issue(
                                &mut report.issues,
                                "broken-fragment-link",
                                severity,
                                &link.span,
                                format!(
                                    "fragment target \"#{frag}\" does not exist in {}",
                                    indexed[target_idx].norm_path
                                ),
                            );
                            added = true;
                        }
                    } else if norm_existing.iter().any(|existing| {
                        let lower = strip_markdown_ext(existing).to_lowercase();
                        lower == norm_note
                            || (!norm_note.contains('/')
                                && lower.rsplit('/').next() == Some(norm_note.as_str()))
                    }) {
                        // Note exists outside the linted set.
                    } else if let Some(severity) = rel_severity {
                        push_span_issue(
                            &mut report.issues,
                            "broken-relative-link",
                            severity,
                            &link.span,
                            format!("wiki link target {:?} does not exist", note_part),
                        );
                        added = true;
                    }
                }
                _ => {}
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
            recompute_summary(report);
        }
    }

    let mut total = LintSummary::default();
    let mut out_files = Vec::with_capacity(reports.len());
    for (path, report) in reports {
        total.errors += report.summary.errors;
        total.warnings += report.summary.warnings;
        total.infos += report.summary.infos;
        out_files.push(WorkspaceLintFile { path, report });
    }

    Ok(WorkspaceLintReport {
        files: out_files,
        summary: total,
    })
}

fn recompute_summary(report: &mut LintReport) {
    let mut summary = LintSummary::default();
    for issue in &report.issues {
        match issue.severity {
            LintSeverity::Error => summary.errors += 1,
            LintSeverity::Warning => summary.warnings += 1,
            LintSeverity::Info => summary.infos += 1,
        }
    }
    report.summary = summary;
}

fn normalize_workspace_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let is_abs = replaced.starts_with('/');
    let mut stack: Vec<&str> = Vec::new();
    for part in replaced.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if let Some(&top) = stack.last()
                    && top != ".."
                {
                    stack.pop();
                } else if !is_abs {
                    stack.push("..");
                }
            }
            _ => stack.push(part),
        }
    }
    let joined = stack.join("/");
    if is_abs { format!("/{joined}") } else { joined }
}

fn resolve_relative_path(from_norm_file: &str, rel_target: &str) -> String {
    let replaced = rel_target.trim().replace('\\', "/");
    if replaced.starts_with('/') {
        return normalize_workspace_path(&replaced);
    }
    let base_dir = match from_norm_file.rfind('/') {
        Some(pos) => &from_norm_file[..pos],
        None => "",
    };
    if base_dir.is_empty() {
        normalize_workspace_path(&replaced)
    } else {
        normalize_workspace_path(&format!("{base_dir}/{replaced}"))
    }
}

fn split_link_target(target: &str) -> Option<(&str, Option<&str>)> {
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let (before_hash, frag_opt) = match trimmed.split_once('#') {
        Some((path, frag)) => (path, Some(frag.trim()).filter(|f| !f.is_empty())),
        None => (trimmed, None),
    };
    let (path_part, _) = before_hash.split_once('?').unwrap_or((before_hash, ""));
    Some((path_part.trim(), frag_opt))
}

fn has_uri_scheme(path: &str) -> bool {
    let before_slash = path.split('/').next().unwrap_or("");
    before_slash.contains(':')
}

fn is_markdown_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

fn strip_markdown_ext(path: &str) -> &str {
    if path.len() >= 9 && path[path.len() - 9..].eq_ignore_ascii_case(".markdown") {
        &path[..path.len() - 9]
    } else if path.len() >= 3 && path[path.len() - 3..].eq_ignore_ascii_case(".md") {
        &path[..path.len() - 3]
    } else {
        path
    }
}

fn target_has_fragment(
    analysis: &DocumentAnalysis,
    extra_anchors: &HashSet<String>,
    frag: &str,
    allow_heading_text: bool,
) -> bool {
    let decoded = percent_decode(frag);
    if analysis.headings.iter().any(|h| {
        h.id == frag
            || h.id == decoded
            || (allow_heading_text
                && (h.text.eq_ignore_ascii_case(frag) || h.text.eq_ignore_ascii_case(&decoded)))
    }) {
        return true;
    }
    if analysis
        .labels
        .iter()
        .any(|l| l.id == frag || l.id == decoded)
    {
        return true;
    }
    extra_anchors.contains(frag) || extra_anchors.contains(decoded.as_str())
}

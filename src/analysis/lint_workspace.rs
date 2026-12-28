// SPDX-License-Identifier: MIT OR Apache-2.0

//! Workspace-wide cross-file Markdown and Wiki link linting.

use std::{
    borrow::Cow,
    cell::OnceCell,
    collections::{HashMap, HashSet},
};

use serde::Serialize;

use crate::{
    DocumentAnalysis, LintError, LintOptions, LintReport, LintSeverity, LintSummary, RenderOptions,
    analysis::analyze::{LinkKind, TextSpan, analyze_internal},
    analysis::lint::{
        compile_custom_patterns, effective_severity, extract_include_refs, lint_with_context,
        percent_decode, push_span_issue,
    },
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
/// cross-file relative `.md` links, Obsidian `[[Note]]` links, policy IDs,
/// and include directives.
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
/// (normalized `/` relative paths) as valid link or include targets on disk
/// outside the linted file set.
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
        heading_texts_ascii_lower: OnceCell<HashSet<String>>,
        include_refs: Vec<(String, TextSpan)>,
        policies: Vec<(crate::analysis::policy::PolicyItem, TextSpan)>,
    }

    let custom_patterns = compile_custom_patterns(&lint_options.custom_secret_patterns)?;
    let mut indexed = Vec::with_capacity(files.len());
    let mut reports = Vec::with_capacity(files.len());
    let mut path_to_idx: HashMap<String, usize> = HashMap::with_capacity(files.len());
    let mut path_stem_to_idx: HashMap<String, usize> = HashMap::with_capacity(files.len());
    let mut file_stem_counts: HashMap<String, usize> = HashMap::with_capacity(files.len());
    let mut file_stem_to_idx: HashMap<String, usize> = HashMap::with_capacity(files.len());

    let mut norm_existing = HashSet::with_capacity(existing_paths.len());
    let mut existing_path_stems = HashSet::with_capacity(existing_paths.len());
    let mut existing_file_stems = HashSet::with_capacity(existing_paths.len());
    for p in existing_paths {
        let norm = normalize_workspace_path(p);
        let lower = strip_markdown_ext(&norm).to_lowercase();
        let leaf = lower.rsplit('/').next().unwrap_or(&lower).to_owned();
        existing_file_stems.insert(leaf);
        existing_path_stems.insert(lower);
        norm_existing.insert(norm);
    }

    let mut defined_entities: HashSet<(String, String)> = HashSet::new();
    let mut defined_crossrefs: HashSet<String> = HashSet::new();
    for &(raw_path, source) in files {
        let mut ctx = analyze_internal(source, render_options)?;
        let report = lint_with_context(
            source,
            render_options,
            lint_options,
            &ctx,
            &custom_patterns,
            false,
        )?;
        for (entity, _) in
            crate::analysis::spec_extract::scan_source_entities(source, &ctx.analysis.fences)
        {
            let prefix = crate::analysis::spec_extract::entity_prefix_for_kind(&entity.kind);
            if prefix == "algo" {
                defined_crossrefs.insert(format!("algo:{}", entity.id));
            }
            defined_entities.insert((prefix.to_owned(), entity.id));
        }
        let include_refs = extract_include_refs(&ctx);
        for h in &ctx.analysis.headings {
            if !h.id.is_empty() {
                ctx.extra_anchors.insert(h.id.clone());
            }
        }
        for l in &ctx.analysis.labels {
            if !l.id.is_empty() {
                ctx.extra_anchors.insert(l.id.clone());
                defined_crossrefs.insert(l.id.clone());
            }
        }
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
            heading_texts_ascii_lower: OnceCell::new(),
            include_refs,
            policies: ctx.policies,
        });
        reports.push((raw_path.to_owned(), report));
    }

    let mut added = vec![false; indexed.len()];
    for file_idx in 0..indexed.len() {
        let before = reports[file_idx].1.issues.len();
        reports[file_idx].1.issues.retain(|issue| {
            !(issue.rule == "render-diagnostic"
                && issue.message.contains("unresolved entity reference [["))
        });
        if reports[file_idx].1.issues.len() != before {
            added[file_idx] = true;
        }
    }

    let dup_sev = effective_severity(lint_options, "duplicate-policy-id", LintSeverity::Error);
    let ref_sev = effective_severity(lint_options, "unresolved-policy-ref", LintSeverity::Error);
    let mut defined_policies: HashMap<String, (usize, usize)> = HashMap::new();
    for (file_idx, entry) in indexed.iter().enumerate() {
        for (item, span) in &entry.policies {
            if let Some(&(first_file_idx, first_line)) = defined_policies.get(&item.id) {
                if let Some(severity) = dup_sev {
                    let message = if first_file_idx == file_idx {
                        format!(
                            "duplicate policy id {:?} (first defined at line {first_line})",
                            item.id
                        )
                    } else {
                        format!(
                            "duplicate policy id {:?} (first defined in {} at line {first_line})",
                            item.id, indexed[first_file_idx].norm_path
                        )
                    };
                    push_span_issue(
                        &mut reports[file_idx].1.issues,
                        "duplicate-policy-id",
                        severity,
                        span,
                        message,
                    );
                    added[file_idx] = true;
                }
            } else {
                defined_policies.insert(item.id.clone(), (file_idx, span.line));
            }
        }
    }
    if !defined_policies.is_empty() || !defined_crossrefs.is_empty() {
        for file_idx in 0..indexed.len() {
            let before = reports[file_idx].1.issues.len();
            reports[file_idx].1.issues.retain(|issue| {
                if issue.rule == "render-diagnostic" {
                    if let Some((_, id)) = issue
                        .message
                        .rsplit_once("unresolved cross-reference @policy:")
                        && defined_policies.contains_key(id.trim())
                    {
                        return false;
                    }
                    if let Some((_, id)) = issue.message.rsplit_once("unresolved cross-reference @")
                        && defined_crossrefs.contains(id.trim())
                    {
                        return false;
                    }
                }
                true
            });
            if reports[file_idx].1.issues.len() != before {
                added[file_idx] = true;
            }
        }
    }
    if let Some(severity) = ref_sev {
        for (file_idx, entry) in indexed.iter().enumerate() {
            added[file_idx] |= crate::analysis::lint::check_unresolved_policy_refs(
                &entry.analysis,
                &defined_policies,
                severity,
                &mut reports[file_idx].1.issues,
            );
        }
    }

    let rel_severity =
        effective_severity(lint_options, "broken-relative-link", LintSeverity::Error);
    let frag_severity =
        effective_severity(lint_options, "broken-fragment-link", LintSeverity::Error);
    let entity_ref_severity =
        effective_severity(lint_options, "unresolved-entity-ref", LintSeverity::Warning);

    for (file_idx, entry) in indexed.iter().enumerate() {
        let report = &mut reports[file_idx].1;

        for link in &entry.analysis.links {
            match link.kind {
                LinkKind::Markdown => {
                    let Some((path_part, frag_opt)) = split_link_target(&link.target) else {
                        continue;
                    };
                    if path_part.is_empty() || has_uri_scheme(path_part) {
                        continue;
                    }
                    let decoded_path = crate::analysis::lint::percent_decode(path_part);
                    if !is_markdown_path(&decoded_path) && !is_markdown_path(path_part) {
                        continue;
                    }
                    let resolved_decoded = resolve_relative_path(&entry.norm_path, &decoded_path);
                    let resolved = if path_to_idx.contains_key(&resolved_decoded)
                        || norm_existing.contains(&resolved_decoded)
                        || decoded_path == path_part
                    {
                        resolved_decoded
                    } else {
                        resolve_relative_path(&entry.norm_path, path_part)
                    };
                    if let Some(&target_idx) = path_to_idx.get(&resolved) {
                        if let Some(frag) = frag_opt
                            && let Some(severity) = frag_severity
                            && !target_has_fragment_in_anchors(
                                &indexed[target_idx].analysis,
                                &indexed[target_idx].extra_anchors,
                                &indexed[target_idx].heading_texts_ascii_lower,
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
                            added[file_idx] = true;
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
                        added[file_idx] = true;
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
                            && !target_has_fragment_in_anchors(
                                &indexed[target_idx].analysis,
                                &indexed[target_idx].extra_anchors,
                                &indexed[target_idx].heading_texts_ascii_lower,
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
                            added[file_idx] = true;
                        }
                    } else if existing_path_stems.contains(&norm_note)
                        || (!norm_note.contains('/') && existing_file_stems.contains(&norm_note))
                    {
                        // Note exists outside the linted set.
                    } else if let Some(severity) = rel_severity {
                        push_span_issue(
                            &mut report.issues,
                            "broken-relative-link",
                            severity,
                            &link.span,
                            format!("wiki link target {:?} does not exist", note_part),
                        );
                        added[file_idx] = true;
                    }
                }
                LinkKind::EntityRef => {
                    if let Some(severity) = entity_ref_severity
                        && let Some((prefix, id)) = link.target.split_once(':')
                        && !defined_entities.contains(&(prefix.to_owned(), id.to_owned()))
                    {
                        push_span_issue(
                            &mut report.issues,
                            "unresolved-entity-ref",
                            severity,
                            &link.span,
                            format!("unresolved entity reference [[{}]]", link.target),
                        );
                        added[file_idx] = true;
                    }
                }
                _ => {}
            }
        }
    }

    let inc_sev = effective_severity(lint_options, "unresolved-include", LintSeverity::Warning);
    let cyc_sev = effective_severity(lint_options, "circular-include", LintSeverity::Error);
    let mut include_edges: Vec<Vec<(usize, TextSpan)>> = vec![Vec::new(); indexed.len()];
    for (file_idx, entry) in indexed.iter().enumerate() {
        for (inc_path, span) in &entry.include_refs {
            let trimmed = inc_path.strip_prefix("./").unwrap_or(inc_path);
            if render_options.includes.contains_key(inc_path)
                || render_options.includes.contains_key(trimmed)
            {
                continue;
            }
            let resolved = resolve_relative_path(&entry.norm_path, inc_path);
            let norm_direct = normalize_workspace_path(inc_path);
            let target_idx = path_to_idx.get(&resolved).copied().or_else(|| {
                (!inc_path.starts_with("./") && !inc_path.starts_with("../"))
                    .then(|| path_to_idx.get(&norm_direct).copied())
                    .flatten()
            });
            if let Some(target_idx) = target_idx {
                include_edges[file_idx].push((target_idx, span.clone()));
            } else if norm_existing.contains(&resolved) || norm_existing.contains(&norm_direct) {
                // Include file exists on disk outside the linted set.
            } else if let Some(severity) = inc_sev {
                push_span_issue(
                    &mut reports[file_idx].1.issues,
                    "unresolved-include",
                    severity,
                    span,
                    format!("unresolved include path {inc_path:?}"),
                );
                added[file_idx] = true;
            }
        }
    }

    if let Some(severity) = cyc_sev {
        #[allow(clippy::too_many_arguments)]
        fn dfs(
            u: usize,
            include_edges: &[Vec<(usize, TextSpan)>],
            indexed: &[IndexedFile],
            color: &mut [u8],
            stack: &mut Vec<usize>,
            stack_pos: &mut [usize],
            reports: &mut [(String, LintReport)],
            added: &mut [bool],
            severity: LintSeverity,
        ) {
            color[u] = 1;
            stack_pos[u] = stack.len();
            stack.push(u);
            for (v, span) in &include_edges[u] {
                let v = *v;
                if color[v] == 1 {
                    let pos = stack_pos[v];
                    if pos < stack.len() {
                        let mut parts: Vec<&str> = stack[pos..]
                            .iter()
                            .map(|&idx| indexed[idx].norm_path.as_str())
                            .collect();
                        parts.push(indexed[v].norm_path.as_str());
                        let chain = parts.join(" -> ");
                        push_span_issue(
                            &mut reports[u].1.issues,
                            "circular-include",
                            severity,
                            span,
                            format!("circular include detected: {chain}"),
                        );
                        added[u] = true;
                    }
                } else if color[v] == 0 {
                    dfs(
                        v,
                        include_edges,
                        indexed,
                        color,
                        stack,
                        stack_pos,
                        reports,
                        added,
                        severity,
                    );
                }
            }
            stack_pos[u] = usize::MAX;
            stack.pop();
            color[u] = 2;
        }

        let mut color = vec![0u8; indexed.len()];
        let mut stack = Vec::new();
        let mut stack_pos = vec![usize::MAX; indexed.len()];
        for idx in 0..indexed.len() {
            if color[idx] == 0 {
                dfs(
                    idx,
                    &include_edges,
                    &indexed,
                    &mut color,
                    &mut stack,
                    &mut stack_pos,
                    &mut reports,
                    &mut added,
                    severity,
                );
            }
        }
    }

    for (file_idx, was_added) in added.into_iter().enumerate() {
        if was_added {
            let report = &mut reports[file_idx].1;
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

fn normalize_segments<'a>(is_abs: bool, parts: impl Iterator<Item = &'a str>) -> String {
    let mut stack: Vec<&str> = Vec::new();
    for part in parts {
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

fn normalize_workspace_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let is_abs = trimmed.starts_with(['/', '\\']);
    normalize_segments(is_abs, trimmed.split(['/', '\\']))
}

fn resolve_relative_path(from_norm_file: &str, rel_target: &str) -> String {
    let trimmed = rel_target.trim();
    if trimmed.starts_with(['/', '\\']) {
        return normalize_segments(true, trimmed.split(['/', '\\']));
    }
    let base_dir = match from_norm_file.rfind('/') {
        Some(pos) => &from_norm_file[..pos],
        None => "",
    };
    if base_dir.is_empty() {
        normalize_segments(false, trimmed.split(['/', '\\']))
    } else {
        normalize_segments(
            base_dir.starts_with('/'),
            base_dir.split('/').chain(trimmed.split(['/', '\\'])),
        )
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
    strip_markdown_ext(path).len() != path.len()
}

fn strip_markdown_ext(path: &str) -> &str {
    let bytes = path.as_bytes();
    if bytes.len() >= 9 && bytes[bytes.len() - 9..].eq_ignore_ascii_case(b".markdown") {
        &path[..path.len() - 9]
    } else if bytes.len() >= 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".md") {
        &path[..path.len() - 3]
    } else {
        path
    }
}

fn target_has_fragment_in_anchors(
    analysis: &DocumentAnalysis,
    extra_anchors: &HashSet<String>,
    heading_texts_ascii_lower: &OnceCell<HashSet<String>>,
    frag: &str,
    allow_heading_text: bool,
) -> bool {
    let decoded: Cow<'_, str> = if frag.as_bytes().contains(&b'%') {
        Cow::Owned(percent_decode(frag))
    } else {
        Cow::Borrowed(frag)
    };
    if extra_anchors.contains(frag) || extra_anchors.contains(decoded.as_ref()) {
        return true;
    }
    if allow_heading_text {
        let texts = heading_texts_ascii_lower.get_or_init(|| {
            analysis
                .headings
                .iter()
                .map(|h| h.text.to_ascii_lowercase())
                .collect()
        });
        if texts.contains(&frag.to_ascii_lowercase()) {
            return true;
        }
        if let Cow::Owned(ref dec) = decoded {
            return texts.contains(&dec.to_ascii_lowercase());
        }
    }
    false
}

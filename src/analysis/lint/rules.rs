// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use regex::Regex;

use crate::{
    Audience, DiagnosticKind, RenderOptions,
    analysis::analyze::{AnalysisContext, LinkKind, TextSpan},
};

use super::{
    LintError, LintIssue, LintOptions, LintProfile, LintSeverity, RuleLevel,
    effective_optional_severity, effective_severity, push_span_issue,
};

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

pub(super) fn check_heading_level_skip(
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

pub(super) fn check_duplicate_heading(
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

pub(super) fn check_broken_fragment_link(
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

pub(super) fn check_unused_footnote(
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

pub(super) fn check_render_diagnostics(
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

pub(super) fn check_missing_image_alt(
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

pub(super) fn check_missing_diagram_alt(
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

pub(super) fn check_empty_link_text(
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

pub(super) fn check_generic_link_text(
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

pub(super) fn check_empty_table_header(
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

pub(super) fn check_draft_marker(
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

pub(super) fn check_potential_secret(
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

pub(super) fn check_policy_catalog(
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
    analysis: &crate::analysis::analyze::DocumentAnalysis,
    defined: &HashMap<String, V>,
    severity: LintSeverity,
    issues: &mut Vec<LintIssue>,
) -> bool {
    let mut added = false;
    for fence in &analysis.fences {
        if fence.language == "policy-refs"
            && let Ok(ref_ids) = crate::analysis::policy::parse_policy_refs_fence(&fence.source)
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

pub(super) fn check_unresolved_includes(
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

pub(super) fn check_unresolved_variables(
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

pub(super) fn check_unresolved_clause_refs(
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

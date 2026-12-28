// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::analysis::analyze::{AnalysisContext, LinkKind};

use super::{
    LintIssue, LintOptions, LintProfile, LintSeverity, effective_optional_severity,
    effective_severity, push_span_issue,
};

pub(super) fn check_gov_accessible_rules(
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
    table: &crate::analysis::analyze::AnalyzedTable,
) -> bool {
    if ctx.analysis.labels.iter().any(|lbl| {
        lbl.kind == crate::analysis::analyze::LabelKind::Table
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

pub(super) fn check_agent_skill_rules(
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

pub(super) fn check_madr_rules(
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

pub(super) fn check_standards_rules(
    source: &str,
    ctx: &AnalysisContext<'_>,
    ir: Option<&crate::DocumentIr>,
    lint_options: &LintOptions,
    issues: &mut Vec<LintIssue>,
) {
    if lint_options.profile != Some(LintProfile::Standards) {
        return;
    }
    let Some(ir) = ir else {
        return;
    };
    let report =
        crate::export::standards::lint_standards_with_ir(source, ir, &ctx.body, &ctx.line_index);
    for item in report.issues {
        let Some(severity) = effective_severity(lint_options, &item.rule_id, item.severity) else {
            continue;
        };
        push_span_issue(issues, &item.rule_id, severity, &item.span, item.message);
    }
}

pub(super) fn check_ui_spec_crossref(
    source: &str,
    ctx: &AnalysisContext<'_>,
    ir: Option<&crate::DocumentIr>,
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
    let Some(ir) = ir else {
        return;
    };
    let check = crate::export::standards::check_ui_spec_cross_references_with_ir(ir);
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

pub(super) fn check_normative_ambiguity(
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

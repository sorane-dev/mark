// SPDX-License-Identifier: MIT OR Apache-2.0

//! Non-destructive safe auto-fix for lint issues reported by [`crate::lint()`].

use std::collections::HashSet;

use serde::Serialize;

use crate::{
    LintError, LintOptions, LintReport, RenderOptions,
    analyze::{AnalyzedHeading, LinkKind, analyze_internal},
    lint::{compile_custom_patterns, lint_with_context, percent_decode},
};

/// A single edit applied by [`fix_lint()`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppliedFix {
    pub rule: String,
    pub line: usize,
    pub description: String,
}

/// Result of running safe lint auto-fixes over a Markdown document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FixReport {
    pub source: String,
    pub applied: Vec<AppliedFix>,
    pub remaining: LintReport,
}

struct TextEdit {
    start: usize,
    end: usize,
    replacement: String,
    rule: &'static str,
    line: usize,
    description: String,
}

/// Apply safe, non-destructive fixes for structural and accessibility lint issues
/// and return the updated Markdown alongside the remaining lint report.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{LintOptions, RenderOptions, fix_lint};
///
/// let input = "# Title\n\n### Skipped\n\n![](pic.png)\n";
/// let fixed = fix_lint(input, &RenderOptions::default(), &LintOptions::default())
///     .expect("valid input");
/// assert!(fixed.source.contains("## Skipped"));
/// assert!(fixed.source.contains("![Image](pic.png)"));
/// assert_eq!(fixed.remaining.summary.warnings, 0);
/// ```
pub fn fix_lint(
    source: &str,
    render_options: &RenderOptions,
    lint_options: &LintOptions,
) -> Result<FixReport, LintError> {
    let custom_patterns = compile_custom_patterns(&lint_options.custom_secret_patterns)?;
    let ctx = analyze_internal(source, render_options)?;
    let report = lint_with_context(
        source,
        render_options,
        lint_options,
        &ctx,
        &custom_patterns,
        true,
    )?;
    let analysis = &ctx.analysis;
    let mut edits: Vec<TextEdit> = Vec::new();

    if report.issues.iter().any(|i| i.rule == "heading-level-skip") {
        let mut prev_fixed: Option<u8> = None;
        for heading in &analysis.headings {
            let mut effective_level = heading.level;
            if let Some(prev) = prev_fixed
                && heading.level > prev + 1
                && let Some((hash_start, hashes)) = atx_hash_run(source, heading)
            {
                let expected = (prev + 1).min(6);
                if usize::from(expected) < hashes {
                    edits.push(TextEdit {
                        start: hash_start,
                        end: hash_start + hashes,
                        replacement: "#".repeat(usize::from(expected)),
                        rule: "heading-level-skip",
                        line: heading.span.line,
                        description: format!(
                            "adjusted heading level from h{} to h{expected}",
                            heading.level
                        ),
                    });
                    effective_level = expected;
                }
            }
            prev_fixed = Some(effective_level);
        }
    }

    if report.issues.iter().any(|i| i.rule == "duplicate-heading") {
        let mut used_ids: HashSet<String> = analysis
            .headings
            .iter()
            .filter_map(|h| h.explicit_id.clone())
            .chain(analysis.labels.iter().map(|l| l.id.clone()))
            .collect();
        let mut assigned_ids: HashSet<String> = used_ids.clone();
        for heading in &analysis.headings {
            assigned_ids.insert(heading.id.clone());
        }
        for issue in report
            .issues
            .iter()
            .filter(|i| i.rule == "duplicate-heading")
        {
            let Some(heading) = analysis
                .headings
                .iter()
                .find(|h| h.span.start == issue.start && h.span.end == issue.end)
            else {
                continue;
            };
            if heading.explicit_id.is_some() {
                continue;
            }
            let Some(snippet) = source.get(heading.span.start..heading.span.end) else {
                continue;
            };
            let line_trimmed = snippet.trim_end_matches(['\r', '\n']);
            if line_trimmed.contains('\n') || atx_hash_run(source, heading).is_none() {
                continue;
            }
            // Avoid inserting inside trailing closing ATX hashes like `## Heading ##`.
            let without_closing = line_trimmed.trim_end_matches('#');
            if without_closing.len() < line_trimmed.len() && without_closing.ends_with([' ', '\t'])
            {
                continue;
            }
            let mut candidate = heading.id.clone();
            if !used_ids.insert(candidate.clone()) {
                let mut n = 2usize;
                loop {
                    let next = format!("{}-{n}", heading.id);
                    if !assigned_ids.contains(&next) && used_ids.insert(next.clone()) {
                        candidate = next;
                        break;
                    }
                    n += 1;
                }
            }
            assigned_ids.insert(candidate.clone());
            let insert_at = heading.span.start + line_trimmed.len();
            edits.push(TextEdit {
                start: insert_at,
                end: insert_at,
                replacement: format!(" {{#{candidate}}}"),
                rule: "duplicate-heading",
                line: heading.span.line,
                description: format!("added explicit heading ID {{#{candidate}}}"),
            });
        }
    }

    for issue in &report.issues {
        match issue.rule.as_str() {
            "broken-fragment-link" => {
                if let Some(link) = analysis.links.iter().find(|l| {
                    l.kind == LinkKind::Markdown
                        && l.span.start == issue.start
                        && l.span.end == issue.end
                }) && let Some(broken) = link.target.strip_prefix('#')
                    && let Some(snippet) = source.get(issue.start..issue.end)
                    && let Some((frag_rel_start, frag_rel_end)) =
                        find_inline_link_fragment_range(snippet)
                {
                    let raw_frag = &snippet[frag_rel_start..frag_rel_end];
                    let decoded = percent_decode(broken);
                    if raw_frag == broken || percent_decode(raw_frag) == decoded {
                        let mut matches: Vec<&str> = Vec::new();
                        for heading in &analysis.headings {
                            if !heading.id.is_empty()
                                && (heading.id.eq_ignore_ascii_case(broken)
                                    || heading.id.eq_ignore_ascii_case(&decoded)
                                    || heading.text.eq_ignore_ascii_case(broken)
                                    || heading.text.eq_ignore_ascii_case(&decoded))
                                && !matches.contains(&heading.id.as_str())
                            {
                                matches.push(heading.id.as_str());
                            }
                        }
                        for label in &analysis.labels {
                            if !label.id.is_empty()
                                && (label.id.eq_ignore_ascii_case(broken)
                                    || label.id.eq_ignore_ascii_case(&decoded))
                                && !matches.contains(&label.id.as_str())
                            {
                                matches.push(label.id.as_str());
                            }
                        }
                        if matches.len() == 1 {
                            let target_id = matches[0];
                            let frag_start = issue.start + frag_rel_start;
                            let frag_end = issue.start + frag_rel_end;
                            edits.push(TextEdit {
                                start: frag_start,
                                end: frag_end,
                                replacement: target_id.to_owned(),
                                rule: "broken-fragment-link",
                                line: issue.line,
                                description: format!(
                                    "updated fragment \"#{broken}\" to \"#{target_id}\""
                                ),
                            });
                        }
                    }
                }
            }
            "missing-image-alt" => {
                if let Some(img) = analysis
                    .images
                    .iter()
                    .find(|img| img.span.start == issue.start && img.span.end == issue.end)
                    && let Some(snippet) = source.get(issue.start..issue.end)
                {
                    if img.is_myst_figure {
                        if let Some(nl_rel) = snippet.find('\n') {
                            let eol = if snippet[..nl_rel].ends_with('\r') {
                                "\r\n"
                            } else {
                                "\n"
                            };
                            let line_start = source[..issue.start].rfind('\n').map_or(0, |i| i + 1);
                            let line_text = &source[line_start..issue.start + nl_rel];
                            let prefix_len = line_text
                                .bytes()
                                .take_while(|&b| matches!(b, b' ' | b'\t' | b'>'))
                                .count();
                            let line_prefix = &line_text[..prefix_len];
                            let insert_at = issue.start + nl_rel + 1;
                            edits.push(TextEdit {
                                start: insert_at,
                                end: insert_at,
                                replacement: format!("{line_prefix}:alt: Image{eol}"),
                                rule: "missing-image-alt",
                                line: issue.line,
                                description: "added `:alt: Image` to MyST figure".into(),
                            });
                        }
                    } else if let Some(after_bang) = snippet.strip_prefix("![")
                        && let Some(close_rel) = after_bang.find(']')
                        && after_bang[..close_rel].trim().is_empty()
                        && after_bang[close_rel + 1..].starts_with('(')
                    {
                        let alt_start = issue.start + 2;
                        let alt_end = alt_start + close_rel;
                        edits.push(TextEdit {
                            start: alt_start,
                            end: alt_end,
                            replacement: "Image".into(),
                            rule: "missing-image-alt",
                            line: issue.line,
                            description: "added fallback alt text \"Image\"".into(),
                        });
                    }
                }
            }
            "missing-diagram-alt" => {
                if let Some(fence) = analysis
                    .fences
                    .iter()
                    .find(|f| f.span.start == issue.start && f.span.end == issue.end)
                    && let Some(snippet) = source.get(issue.start..issue.end)
                {
                    let first_line_end = snippet.find('\n').unwrap_or(snippet.len());
                    let first_line = snippet[..first_line_end].trim_end_matches('\r');
                    if !first_line.contains("alt=") {
                        let insert_at = issue.start + first_line.len();
                        let alt = default_diagram_alt(&fence.language);
                        let insertion = if first_line.ends_with([' ', '\t']) {
                            format!("alt=\"{alt}\"")
                        } else {
                            format!(" alt=\"{alt}\"")
                        };
                        edits.push(TextEdit {
                            start: insert_at,
                            end: insert_at,
                            replacement: insertion,
                            rule: "missing-diagram-alt",
                            line: issue.line,
                            description: format!(
                                "added `alt=\"{alt}\"` to `{}` fence",
                                fence.language
                            ),
                        });
                    }
                }
            }
            _ => {}
        }
    }

    edits.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.end.cmp(&b.end)));

    let mut updated = String::with_capacity(source.len());
    let mut cursor = 0usize;
    let mut applied = Vec::new();
    for edit in edits {
        if edit.start < cursor
            || edit.end > source.len()
            || !source.is_char_boundary(edit.start)
            || !source.is_char_boundary(edit.end)
        {
            continue;
        }
        updated.push_str(&source[cursor..edit.start]);
        updated.push_str(&edit.replacement);
        cursor = edit.end;
        applied.push(AppliedFix {
            rule: edit.rule.to_owned(),
            line: edit.line,
            description: edit.description,
        });
    }
    updated.push_str(&source[cursor..]);

    let remaining = if applied.is_empty() {
        report
    } else {
        let updated_ctx = analyze_internal(&updated, render_options)?;
        lint_with_context(
            &updated,
            render_options,
            lint_options,
            &updated_ctx,
            &custom_patterns,
            true,
        )?
    };
    Ok(FixReport {
        source: updated,
        applied,
        remaining,
    })
}

fn atx_hash_run(source: &str, heading: &AnalyzedHeading) -> Option<(usize, usize)> {
    let snippet = source.get(heading.span.start..heading.span.end)?;
    let leading_spaces = snippet.bytes().take_while(|&b| b == b' ').count();
    if leading_spaces > 3 {
        return None;
    }
    let hashes = snippet[leading_spaces..]
        .bytes()
        .take_while(|&b| b == b'#')
        .count();
    let after = snippet.get(leading_spaces + hashes..).unwrap_or_default();
    if hashes == usize::from(heading.level)
        && (1..=6).contains(&hashes)
        && (after.is_empty() || after.starts_with([' ', '\t', '\r', '\n']))
    {
        Some((heading.span.start + leading_spaces, hashes))
    } else {
        None
    }
}

fn find_inline_link_fragment_range(snippet: &str) -> Option<(usize, usize)> {
    let bytes = snippet.as_bytes();
    if bytes.first().copied() != Some(b'[') {
        return None;
    }
    let mut i = 1usize;
    let mut bracket_depth = 1usize;
    let mut close_bracket = None;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => {
                i += if i + 1 < bytes.len() { 2 } else { 1 };
            }
            b'`' => {
                let tick_len = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                let mut k = i + tick_len;
                let mut found_close = None;
                while k < bytes.len() {
                    if bytes[k] == b'`' {
                        let run = bytes[k..].iter().take_while(|&&b| b == b'`').count();
                        k += run;
                        if run == tick_len {
                            found_close = Some(k);
                            break;
                        }
                    } else {
                        k += 1;
                    }
                }
                i = found_close.unwrap_or(i + tick_len);
            }
            b'[' => {
                bracket_depth += 1;
                i += 1;
            }
            b']' => {
                bracket_depth -= 1;
                if bracket_depth == 0 {
                    close_bracket = Some(i);
                    break;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    let close = close_bracket?;
    if bytes.get(close + 1).copied() != Some(b'(') {
        return None;
    }
    let mut j = close + 2;
    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
        j += 1;
    }
    if bytes.get(j).copied() == Some(b'<') {
        j += 1;
        if bytes.get(j).copied() != Some(b'#') {
            return None;
        }
        let frag_start = j + 1;
        let mut k = frag_start;
        while k < bytes.len() {
            match bytes[k] {
                b'\\' if k + 1 < bytes.len() => k += 2,
                b'>' => return (k > frag_start).then_some((frag_start, k)),
                b'\n' | b'\r' | b'<' => return None,
                _ => k += 1,
            }
        }
        None
    } else if bytes.get(j).copied() == Some(b'#') {
        let frag_start = j + 1;
        let mut k = frag_start;
        let mut paren_depth = 0usize;
        while k < bytes.len() {
            match bytes[k] {
                b'\\' if k + 1 < bytes.len() => k += 2,
                b'(' => {
                    paren_depth += 1;
                    k += 1;
                }
                b')' => {
                    if paren_depth == 0 {
                        break;
                    }
                    paren_depth -= 1;
                    k += 1;
                }
                b if b.is_ascii_whitespace() => break,
                _ => k += 1,
            }
        }
        (k > frag_start).then_some((frag_start, k))
    } else {
        None
    }
}

fn default_diagram_alt(language: &str) -> String {
    match language {
        "mermaid" => "Mermaid diagram".into(),
        "plantuml" | "puml" => "PlantUML diagram".into(),
        "chart" => "Chart".into(),
        "svg" => "SVG diagram".into(),
        "qr" | "qrcode" => "QR code".into(),
        _ => format!("{language} diagram"),
    }
}

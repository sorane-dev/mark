// SPDX-License-Identifier: MIT OR Apache-2.0

//! Non-destructive safe auto-fix for lint issues reported by [`crate::lint()`].

use std::collections::HashSet;

use serde::Serialize;

use crate::{
    LintError, LintOptions, LintReport, RenderOptions,
    analysis::analyze::{
        AnalyzedFence, AnalyzedHeading, AnalyzedImage, LinkKind, analyze_internal,
    },
    analysis::lint::{compile_custom_patterns, lint_with_context, percent_decode},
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
                && let Some((hash_start, end, replacement)) =
                    heading_level_skip_edit(source, heading, prev + 1)
            {
                let expected = (prev + 1).min(6);
                edits.push(TextEdit {
                    start: hash_start,
                    end,
                    replacement,
                    rule: "heading-level-skip",
                    line: heading.span.line,
                    description: format!(
                        "adjusted heading level from h{} to h{expected}",
                        heading.level
                    ),
                });
                effective_level = expected;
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
            let Some(insert_at) = duplicate_heading_id_insert_offset(source, heading) else {
                continue;
            };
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
                    && let Some((start, end, replacement)) = image_alt_edit(source, img, "Image")
                {
                    let description = if img.is_myst_figure {
                        "added `:alt: Image` to MyST figure".into()
                    } else {
                        "added fallback alt text \"Image\"".into()
                    };
                    edits.push(TextEdit {
                        start,
                        end,
                        replacement,
                        rule: "missing-image-alt",
                        line: issue.line,
                        description,
                    });
                }
            }
            "missing-diagram-alt" => {
                if let Some(fence) = analysis
                    .fences
                    .iter()
                    .find(|f| f.span.start == issue.start && f.span.end == issue.end)
                    && let Some((start, end, insertion, alt)) = diagram_alt_edit(source, fence)
                {
                    edits.push(TextEdit {
                        start,
                        end,
                        replacement: insertion,
                        rule: "missing-diagram-alt",
                        line: issue.line,
                        description: format!("added `alt=\"{alt}\"` to `{}` fence", fence.language),
                    });
                }
            }
            "rfc2119-boilerplate" => {
                if !edits.iter().any(|e| e.rule == "rfc2119-boilerplate") {
                    let (start, end, replacement) = rfc2119_boilerplate_edit(source, analysis);
                    edits.push(TextEdit {
                        start,
                        end,
                        replacement,
                        rule: "rfc2119-boilerplate",
                        line: issue.line,
                        description: "inserted BCP 14 (RFC 2119 / RFC 8174) boilerplate".into(),
                    });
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

/// Compute the ATX heading-prefix edit (`#` run -> expected level) when `heading` skips a level.
pub fn heading_level_skip_edit(
    source: &str,
    heading: &AnalyzedHeading,
    expected_level: u8,
) -> Option<(usize, usize, String)> {
    let (hash_start, hashes) = atx_hash_run(source, heading)?;
    let expected = usize::from(expected_level.clamp(1, 6));
    if expected < hashes {
        Some((hash_start, hash_start + hashes, "#".repeat(expected)))
    } else {
        None
    }
}

/// Compute the byte offset where `{#id}` can safely be inserted at the end of a duplicate ATX heading.
pub fn duplicate_heading_id_insert_offset(
    source: &str,
    heading: &AnalyzedHeading,
) -> Option<usize> {
    if heading.explicit_id.is_some() {
        return None;
    }
    let snippet = source.get(heading.span.start..heading.span.end)?;
    let line_trimmed = snippet.trim_end_matches(['\r', '\n']);
    if line_trimmed.contains('\n') || atx_hash_run(source, heading).is_none() {
        return None;
    }
    // Avoid inserting inside trailing closing ATX hashes like `## Heading ##`.
    let without_closing = line_trimmed.trim_end_matches('#');
    if without_closing.len() < line_trimmed.len() && without_closing.ends_with([' ', '\t']) {
        return None;
    }
    Some(heading.span.start + line_trimmed.len())
}

/// Compute the byte edit `(start, end, replacement)` that supplies `alt` for an image or MyST figure.
pub fn image_alt_edit(
    source: &str,
    img: &AnalyzedImage,
    alt: &str,
) -> Option<(usize, usize, String)> {
    let snippet = source.get(img.span.start..img.span.end)?;
    if img.is_myst_figure {
        let nl_rel = snippet.find('\n')?;
        let eol = if snippet[..nl_rel].ends_with('\r') {
            "\r\n"
        } else {
            "\n"
        };
        let line_start = source[..img.span.start].rfind('\n').map_or(0, |i| i + 1);
        let line_text = &source[line_start..img.span.start + nl_rel];
        let prefix_len = line_text
            .bytes()
            .take_while(|&b| matches!(b, b' ' | b'\t' | b'>'))
            .count();
        let line_prefix = &line_text[..prefix_len];
        let insert_at = img.span.start + nl_rel + 1;
        return Some((
            insert_at,
            insert_at,
            format!("{line_prefix}:alt: {alt}{eol}"),
        ));
    }
    let after_bang = snippet.strip_prefix("![")?;
    let close_rel = after_bang.find(']')?;
    if !after_bang[..close_rel].trim().is_empty()
        || !after_bang[close_rel + 1..].starts_with(['(', '['])
    {
        return None;
    }
    let alt_start = img.span.start + 2;
    let alt_end = alt_start + close_rel;
    Some((alt_start, alt_end, alt.to_owned()))
}

/// Compute `(start, end, insertion, default_alt)` to add `alt="..."` to a diagram fence header line.
pub fn diagram_alt_edit(
    source: &str,
    fence: &AnalyzedFence,
) -> Option<(usize, usize, String, String)> {
    let snippet = source.get(fence.span.start..fence.span.end)?;
    let first_line_end = snippet.find('\n').unwrap_or(snippet.len());
    let first_line = snippet[..first_line_end].trim_end_matches('\r');
    if first_line.contains("alt=") {
        return None;
    }
    let insert_at = fence.span.start + first_line.len();
    let alt = crate::fence::default_alt_text(&fence.language);
    let insertion = if first_line.ends_with([' ', '\t']) {
        format!("alt=\"{alt}\"")
    } else {
        format!(" alt=\"{alt}\"")
    };
    Some((insert_at, insert_at, insertion, alt))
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

/// Return the snippet-relative byte span of the fragment after `#` inside an inline Markdown link.
pub fn find_inline_link_fragment_range(snippet: &str) -> Option<(usize, usize)> {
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

/// Standard BCP 14 (RFC 2119 / RFC 8174) normative keywords boilerplate section.
const BCP14_BOILERPLATE: &str = "## Conventions and Terminology\n\n\
The key words \"MUST\", \"MUST NOT\", \"REQUIRED\", \"SHALL\", \"SHALL NOT\", \
\"SHOULD\", \"SHOULD NOT\", \"RECOMMENDED\", \"NOT RECOMMENDED\", \"MAY\", and \
\"OPTIONAL\" in this document are to be interpreted as described in BCP 14 \
[RFC2119] [RFC8174] when, and only when, they appear in all capitals, as shown here.";

/// Compute the safe insertion edit for adding BCP 14 (RFC 2119 / RFC 8174)
/// boilerplate after the H1 heading (or after front matter / at byte 0).
pub fn rfc2119_boilerplate_edit(
    source: &str,
    analysis: &crate::DocumentAnalysis,
) -> (usize, usize, String) {
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let block = if eol == "\r\n" {
        BCP14_BOILERPLATE.replace('\n', "\r\n")
    } else {
        BCP14_BOILERPLATE.to_owned()
    };

    // Prefer inserting immediately after the first level-1 heading line.
    if let Some(h1) = analysis.headings.iter().find(|h| h.level == 1) {
        let mut insert_at = h1.span.end.min(source.len());
        if let Some(nl) = source[insert_at..].find('\n') {
            insert_at += nl + 1;
        } else {
            return (
                source.len(),
                source.len(),
                format!("{eol}{eol}{block}{eol}"),
            );
        }
        let trailing_blank = source[insert_at..].starts_with("\r\n")
            || source[insert_at..].starts_with('\n')
            || insert_at == source.len();
        let replacement = if trailing_blank {
            format!("{eol}{block}{eol}")
        } else {
            format!("{eol}{block}{eol}{eol}")
        };
        return (insert_at, insert_at, replacement);
    }

    // Otherwise insert after YAML (`---`) or TOML (`+++`) front matter if present.
    if let Some(after_fm) = front_matter_end_offset(source) {
        let trailing_blank = source[after_fm..].starts_with("\r\n")
            || source[after_fm..].starts_with('\n')
            || after_fm == source.len();
        let replacement = if trailing_blank {
            format!("{eol}{block}{eol}")
        } else {
            format!("{eol}{block}{eol}{eol}")
        };
        return (after_fm, after_fm, replacement);
    }

    if source.is_empty() {
        (0, 0, format!("{block}{eol}"))
    } else {
        (0, 0, format!("{block}{eol}{eol}"))
    }
}

fn front_matter_end_offset(source: &str) -> Option<usize> {
    let mut offset = 0usize;
    let mut first_delim: Option<&str> = None;
    for raw_line in source.split_inclusive('\n') {
        let trimmed = raw_line.trim_end_matches(['\r', '\n', ' ', '\t']);
        if first_delim.is_none() {
            match trimmed {
                "---" => first_delim = Some("---"),
                "+++" => first_delim = Some("+++"),
                _ => return None,
            }
        } else if Some(trimmed) == first_delim {
            return Some(offset + raw_line.len());
        }
        offset += raw_line.len();
    }
    None
}

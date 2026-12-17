// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::{Value, json};
use sorane_mark::{
    DocumentAnalysis, LinkKind, LintIssue, LintOptions, LintSeverity, RenderOptions, analyze, lint,
};

use super::utf16::{Position, Range, Utf16Index};

#[allow(clippy::too_many_arguments)]
pub(crate) fn code_actions(
    uri: &str,
    text: &str,
    requested_range: Range,
    only: Option<&[String]>,
    render_options: &RenderOptions,
    lint_options: &LintOptions,
    cached_analysis: Option<&DocumentAnalysis>,
    cached_index: Option<&Utf16Index<'_>>,
) -> Vec<Value> {
    if let Some(kinds) = only
        && !kinds
            .iter()
            .any(|k| k == "quickfix" || k.starts_with("quickfix.") || k.is_empty())
    {
        return Vec::new();
    }
    let Ok(report) = lint(text, render_options, lint_options) else {
        return Vec::new();
    };
    let owned_analysis;
    let analysis = match cached_analysis {
        Some(a) => Some(a),
        None => {
            owned_analysis = analyze(text, render_options).ok();
            owned_analysis.as_ref()
        }
    };
    let owned_index;
    let index = match cached_index {
        Some(idx) => idx,
        None => {
            owned_index = Utf16Index::new(text);
            &owned_index
        }
    };
    let mut actions = Vec::new();

    for issue in &report.issues {
        let diag_range = index.diagnostic_range(issue.start, issue.end);
        if !ranges_overlap(diag_range, requested_range) {
            continue;
        }
        let diag = issue_to_diagnostic(issue, diag_range);
        collect_issue_actions(uri, text, analysis, issue, &diag, index, &mut actions);
    }

    actions
}

fn ranges_overlap(a: Range, b: Range) -> bool {
    pos_le(a.start, b.end) && pos_le(b.start, a.end)
}

fn pos_le(a: Position, b: Position) -> bool {
    (a.line, a.character) <= (b.line, b.character)
}

fn issue_to_diagnostic(issue: &LintIssue, range: Range) -> Value {
    let severity = match issue.severity {
        LintSeverity::Error => 1,
        LintSeverity::Warning => 2,
        LintSeverity::Info => 3,
    };
    json!({
        "range": range,
        "severity": severity,
        "source": "soraneMark",
        "code": issue.rule,
        "message": issue.message
    })
}

fn push_action(
    out: &mut Vec<Value>,
    uri: &str,
    title: impl Into<String>,
    preferred: bool,
    diag: &Value,
    edit_range: Range,
    new_text: String,
) {
    out.push(json!({
        "title": title.into(),
        "kind": "quickfix",
        "isPreferred": preferred,
        "diagnostics": [diag],
        "edit": {
            "changes": {
                uri: [{
                    "range": edit_range,
                    "newText": new_text
                }]
            }
        }
    }));
}

fn collect_issue_actions(
    uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    match issue.rule.as_str() {
        "heading-level-skip" => {
            fix_heading_level_skip(uri, text, analysis, issue, diag, index, out);
        }
        "missing-image-alt" => fix_missing_image_alt(uri, text, analysis, issue, diag, index, out),
        "missing-diagram-alt" => {
            fix_missing_diagram_alt(uri, text, analysis, issue, diag, index, out);
        }
        "empty-link-text" => fix_empty_link_text(uri, text, analysis, issue, diag, index, out),
        "broken-fragment-link" => {
            fix_broken_fragment_link(uri, text, analysis, issue, diag, index, out);
        }
        "unused-footnote" => fix_unused_footnote(uri, text, issue, diag, index, out),
        "draft-marker" => fix_draft_marker(uri, text, issue, diag, index, out),
        "potential-secret" => fix_potential_secret(uri, text, issue, diag, index, out),
        "duplicate-heading" => fix_duplicate_heading(uri, text, analysis, issue, diag, index, out),
        _ => {}
    }
}

fn fix_heading_level_skip(
    uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let Some(analysis) = analysis else {
        return;
    };
    let Some(pos) = analysis
        .headings
        .iter()
        .position(|h| h.span.start == issue.start && h.span.end == issue.end)
    else {
        return;
    };
    if pos == 0 {
        return;
    }
    let expected = (usize::from(analysis.headings[pos - 1].level) + 1).min(6);
    let Some(snippet) = text.get(issue.start..issue.end) else {
        return;
    };
    let leading_spaces = snippet.bytes().take_while(|&b| b == b' ').count();
    if leading_spaces > 3 {
        return;
    }
    let hashes = snippet[leading_spaces..]
        .bytes()
        .take_while(|&b| b == b'#')
        .count();
    let after = snippet.get(leading_spaces + hashes..).unwrap_or_default();
    if hashes <= expected
        || hashes > 6
        || (!after.is_empty() && !after.starts_with([' ', '\t', '\r', '\n']))
    {
        return;
    }
    let hash_start = issue.start + leading_spaces;
    let edit_range = index.span_to_range(hash_start, hash_start + hashes);
    push_action(
        out,
        uri,
        format!("Change heading level to h{expected}"),
        true,
        diag,
        edit_range,
        "#".repeat(expected),
    );
}

fn derive_alt_from_dest(dest: &str) -> String {
    let without_query = dest.split(['?', '#']).next().unwrap_or(dest).trim();
    let file = without_query
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(without_query);
    let stem = file
        .rsplit_once('.')
        .map_or(file, |(head, _)| head)
        .replace(['-', '_'], " ");
    let cleaned: String = stem.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned = cleaned.replace([']', '\r', '\n'], "");
    if cleaned.is_empty() {
        "image".to_owned()
    } else {
        cleaned
    }
}

fn fix_missing_image_alt(
    uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let Some(analysis) = analysis else {
        return;
    };
    let Some(img) = analysis
        .images
        .iter()
        .find(|img| img.span.start == issue.start && img.span.end == issue.end)
    else {
        return;
    };
    let Some(snippet) = text.get(issue.start..issue.end) else {
        return;
    };
    let alt = derive_alt_from_dest(&img.dest);

    if img.is_myst_figure {
        if let Some(nl_rel) = snippet.find('\n') {
            let eol = if snippet[..nl_rel].ends_with('\r') {
                "\r\n"
            } else {
                "\n"
            };
            let insert_at = issue.start + nl_rel + 1;
            let edit_range = index.span_to_range(insert_at, insert_at);
            push_action(
                out,
                uri,
                format!("Add :alt: \"{alt}\""),
                true,
                diag,
                edit_range,
                format!(":alt: {alt}{eol}"),
            );
        }
        return;
    }

    if let Some(after_bang) = snippet.strip_prefix("![")
        && let Some(close_rel) = after_bang.find(']')
        && after_bang[..close_rel].trim().is_empty()
    {
        let start = issue.start + 2;
        let end = start + close_rel;
        let edit_range = index.span_to_range(start, end);
        push_action(
            out,
            uri,
            format!("Add alt text \"{alt}\""),
            true,
            diag,
            edit_range,
            alt,
        );
    }
}

fn fix_missing_diagram_alt(
    uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let Some(analysis) = analysis else {
        return;
    };
    let Some(fence) = analysis
        .fences
        .iter()
        .find(|f| f.span.start == issue.start && f.span.end == issue.end)
    else {
        return;
    };
    let Some(snippet) = text.get(issue.start..issue.end) else {
        return;
    };
    let first_line_end = snippet.find('\n').unwrap_or(snippet.len());
    let first_line = snippet[..first_line_end].trim_end_matches('\r');
    let insert_at = issue.start + first_line.len();
    let needs_space = !first_line.ends_with([' ', '\t']);
    let alt = sorane_mark::default_fence_alt(&fence.language);
    let insertion = if needs_space {
        format!(" alt=\"{alt}\"")
    } else {
        format!("alt=\"{alt}\"")
    };
    let edit_range = index.span_to_range(insert_at, insert_at);
    push_action(
        out,
        uri,
        format!("Add alt attribute for `{}` fence", fence.language),
        true,
        diag,
        edit_range,
        insertion,
    );
}

fn fix_empty_link_text(
    uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let Some(analysis) = analysis else {
        return;
    };
    let Some(link) = analysis.links.iter().find(|l| {
        l.kind == LinkKind::Markdown && l.span.start == issue.start && l.span.end == issue.end
    }) else {
        return;
    };
    let Some(snippet) = text.get(issue.start..issue.end) else {
        return;
    };
    if snippet.starts_with("![") || !snippet.starts_with('[') {
        return;
    }
    let Some(close_rel) = snippet[1..].find(']') else {
        return;
    };
    if !snippet[1..1 + close_rel].trim().is_empty() {
        return;
    }
    let label = if let Some(frag) = link.target.strip_prefix('#') {
        analysis
            .headings
            .iter()
            .find(|h| h.id == frag)
            .map(|h| h.text.trim())
            .filter(|t| !t.is_empty())
            .unwrap_or(frag)
            .to_owned()
    } else {
        link.target.trim().to_owned()
    };
    let label = label.replace(['[', ']', '\r', '\n'], "");
    if label.is_empty() {
        return;
    }
    let edit_range = index.span_to_range(issue.start + 1, issue.start + 1 + close_rel);
    push_action(
        out,
        uri,
        format!("Add link text \"{label}\""),
        true,
        diag,
        edit_range,
        label,
    );
}

fn fix_broken_fragment_link(
    uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let Some(analysis) = analysis else {
        return;
    };
    let Some(link) = analysis.links.iter().find(|l| {
        l.kind == LinkKind::Markdown && l.span.start == issue.start && l.span.end == issue.end
    }) else {
        return;
    };
    let Some(broken) = link.target.strip_prefix('#') else {
        return;
    };
    let Some(snippet) = text.get(issue.start..issue.end) else {
        return;
    };
    let Some(open_rel) = snippet.rfind("(#") else {
        return;
    };
    let frag_rel_start = open_rel + 2;
    let tail = &snippet[frag_rel_start..];
    let frag_rel_end = tail
        .find(|c: char| c == ')' || c.is_ascii_whitespace())
        .unwrap_or(tail.len());
    let frag_start = issue.start + frag_rel_start;
    let frag_end = frag_start + frag_rel_end;

    let mut anchors: Vec<&str> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for id in analysis
        .headings
        .iter()
        .map(|h| h.id.as_str())
        .chain(analysis.labels.iter().map(|l| l.id.as_str()))
    {
        if !id.is_empty() && seen.insert(id) {
            anchors.push(id);
        }
    }

    const MAX_LEVENSHTEIN_LEN: usize = 128;
    const MAX_LEVENSHTEIN_DIST: usize = 32;

    let broken_lower: Vec<char> = broken.to_lowercase().chars().collect();
    if broken_lower.len() > MAX_LEVENSHTEIN_LEN {
        return;
    }
    let mut ranked: Vec<(usize, bool, &str)> = anchors
        .into_iter()
        .filter_map(|cand| {
            let cand_lower: Vec<char> = cand.to_lowercase().chars().collect();
            let max_len = broken_lower.len().max(cand_lower.len());
            let max_dist = 3.max(max_len / 2).min(MAX_LEVENSHTEIN_DIST);
            let dist = levenshtein_bounded(&broken_lower, &cand_lower, max_dist)?;
            Some((dist, cand_lower.as_slice() != broken_lower.as_slice(), cand))
        })
        .collect();
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(b.2))
    });

    let edit_range = index.span_to_range(frag_start, frag_end);
    for (idx, (_, _, cand)) in ranked.into_iter().take(3).enumerate() {
        push_action(
            out,
            uri,
            format!("Replace with \"#{cand}\""),
            idx == 0,
            diag,
            edit_range,
            cand.to_owned(),
        );
    }
}

fn fix_unused_footnote(
    uri: &str,
    text: &str,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    if issue.start >= issue.end || issue.end > text.len() {
        return;
    }
    let mut del_end = issue.end;
    if let Some(after) = text.get(issue.end..) {
        if after.starts_with("\r\n") {
            del_end += 2;
        } else if after.starts_with('\n') {
            del_end += 1;
        }
    }
    let edit_range = index.span_to_range(issue.start, del_end);
    push_action(
        out,
        uri,
        "Remove unused footnote definition",
        false,
        diag,
        edit_range,
        String::new(),
    );
}

fn fix_draft_marker(
    uri: &str,
    text: &str,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    if issue.start >= issue.end || issue.end > text.len() {
        return;
    }
    if let (Some(before), Some(after)) = (text.get(..issue.start), text.get(issue.end..)) {
        let line_start = before.rfind('\n').map_or(0, |p| p + 1);
        let line_end = after.find('\n').map_or(text.len(), |p| issue.end + p + 1);
        if let Some(block) = text.get(line_start..line_end) {
            let eol = if block.ends_with("\r\n") {
                "\r\n"
            } else {
                "\n"
            };
            let trimmed = block.trim_end_matches(['\r', '\n']);
            let wrap_range = index.span_to_range(line_start, line_end);
            push_action(
                out,
                uri,
                "Wrap line in :::internal-only container",
                false,
                diag,
                wrap_range,
                format!(":::internal-only{eol}{trimmed}{eol}:::{eol}"),
            );
        }
    }
    let del_range = index.span_to_range(issue.start, issue.end);
    push_action(
        out,
        uri,
        "Remove draft marker",
        false,
        diag,
        del_range,
        String::new(),
    );
}

fn fix_potential_secret(
    uri: &str,
    text: &str,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let Some(matched) = text.get(issue.start..issue.end) else {
        return;
    };
    if matched.contains(['\r', '\n', ']']) {
        return;
    }
    let edit_range = index.span_to_range(issue.start, issue.end);
    push_action(
        out,
        uri,
        "Redact secret with [redacted: ...]",
        true,
        diag,
        edit_range,
        format!("[redacted: {matched}]"),
    );
}

fn fix_duplicate_heading(
    uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let Some(analysis) = analysis else {
        return;
    };
    let Some(heading) = analysis
        .headings
        .iter()
        .find(|h| h.span.start == issue.start && h.span.end == issue.end)
    else {
        return;
    };
    if heading.explicit_id.is_some() {
        return;
    }
    let Some(snippet) = text.get(issue.start..issue.end) else {
        return;
    };
    if snippet.contains('\n') {
        return;
    }
    let trimmed = snippet.trim_end_matches('\r');
    let insert_at = issue.start + trimmed.len();
    let edit_range = index.span_to_range(insert_at, insert_at);
    push_action(
        out,
        uri,
        format!("Add explicit heading ID {{#{}}}", heading.id),
        false,
        diag,
        edit_range,
        format!(" {{#{}}}", heading.id),
    );
}

fn levenshtein_bounded(a: &[char], b: &[char], max_dist: usize) -> Option<usize> {
    const MAX_LEN: usize = 128;
    if a.len() > MAX_LEN || b.len() > MAX_LEN || a.len().abs_diff(b.len()) > max_dist {
        return None;
    }
    let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let mut prev: Vec<usize> = (0..=short.len()).collect();
    let mut curr = vec![0usize; short.len() + 1];
    for (i, &ac) in long.iter().enumerate() {
        curr[0] = i + 1;
        let mut row_min = curr[0];
        for (j, &bc) in short.iter().enumerate() {
            let cost = usize::from(ac != bc);
            let val = (curr[j] + 1).min(prev[j + 1] + 1).min(prev[j] + cost);
            curr[j + 1] = val;
            if val < row_min {
                row_min = val;
            }
        }
        if row_min > max_dist {
            return None;
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    let dist = prev[short.len()];
    (dist <= max_dist).then_some(dist)
}

#[cfg(test)]
mod tests {
    use super::levenshtein_bounded;

    #[test]
    fn levenshtein_bounded_enforces_distance_and_length_caps() {
        let a: Vec<char> = "install-guide".chars().collect();
        let b: Vec<char> = "instal-gude".chars().collect();
        assert_eq!(levenshtein_bounded(&a, &b, 3), Some(2));
        assert_eq!(levenshtein_bounded(&a, &b, 1), None);

        let long_a = vec!['x'; 200];
        let long_b = vec!['x'; 200];
        assert_eq!(levenshtein_bounded(&long_a, &long_b, 32), None);
    }
}

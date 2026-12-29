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
    let wants_quickfix = match only {
        None => true,
        Some(kinds) => kinds
            .iter()
            .any(|k| k == "quickfix" || k.starts_with("quickfix.") || k.is_empty()),
    };
    let wants_fix_all = match only {
        None => false,
        Some(kinds) => kinds.iter().any(|k| {
            k == "source" || k == "source.fixAll" || k == "source.fixAll.soraneMark" || k.is_empty()
        }),
    };
    if !wants_quickfix && !wants_fix_all {
        return Vec::new();
    }
    let owned_index;
    let index = match cached_index {
        Some(idx) => idx,
        None => {
            owned_index = Utf16Index::new(text);
            &owned_index
        }
    };
    let mut actions = Vec::new();

    if wants_quickfix && let Ok(report) = lint(text, render_options, lint_options) {
        let owned_analysis;
        let analysis = match cached_analysis {
            Some(a) => Some(a),
            None => {
                owned_analysis = analyze(text, render_options).ok();
                owned_analysis.as_ref()
            }
        };
        for issue in &report.issues {
            let diag_range = index.diagnostic_range(issue.start, issue.end);
            if !ranges_overlap(diag_range, requested_range) {
                continue;
            }
            let diag = issue_to_diagnostic(issue, diag_range);
            collect_issue_actions(uri, text, analysis, issue, &diag, index, &mut actions);
        }
    }

    if wants_fix_all
        && let Ok(fixed) = sorane_mark::fix_lint(text, render_options, lint_options)
        && !fixed.applied.is_empty()
        && fixed.source != text
    {
        let n = fixed.applied.len();
        let plural = if n == 1 { "" } else { "es" };
        let end = index.byte_to_position(text.len());
        actions.push(json!({
            "title": format!("Fix all soraneMark lint issues ({n} fix{plural})"),
            "kind": "source.fixAll.soraneMark",
            "edit": {
                "changes": {
                    uri: [{
                        "range": {
                            "start": { "line": 0, "character": 0 },
                            "end": end
                        },
                        "newText": fixed.source
                    }]
                }
            }
        }));
    }

    actions
}

fn ranges_overlap(a: Range, b: Range) -> bool {
    pos_le(a.start, b.end) && pos_le(b.start, a.end)
}

fn pos_le(a: Position, b: Position) -> bool {
    (a.line, a.character) <= (b.line, b.character)
}

pub(super) fn issue_to_diagnostic(issue: &LintIssue, range: Range) -> Value {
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
        "rfc2119-boilerplate" => {
            fix_rfc2119_boilerplate(uri, text, analysis, diag, index, out);
        }
        "iso-directives-verb" => {
            fix_iso_directives_verb(uri, text, issue, diag, index, out);
        }
        "rfc8174-lowercase" => {
            fix_rfc8174_lowercase(uri, text, issue, diag, index, out);
        }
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
    let expected = (analysis.headings[pos - 1].level + 1).min(6);
    let Some((hash_start, hash_end, replacement)) =
        sorane_mark::heading_level_skip_edit(text, &analysis.headings[pos], expected)
    else {
        return;
    };
    let edit_range = index.span_to_range(hash_start, hash_end);
    push_action(
        out,
        uri,
        format!("Change heading level to h{expected}"),
        true,
        diag,
        edit_range,
        replacement,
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
    let alt = derive_alt_from_dest(&img.dest);
    let Some((start, end, replacement)) = sorane_mark::image_alt_edit(text, img, &alt) else {
        return;
    };
    let title = if img.is_myst_figure {
        format!("Add :alt: \"{alt}\"")
    } else {
        format!("Add alt text \"{alt}\"")
    };
    let edit_range = index.span_to_range(start, end);
    push_action(out, uri, title, true, diag, edit_range, replacement);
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
    let Some((insert_at, end, insertion, _alt)) = sorane_mark::diagram_alt_edit(text, fence) else {
        return;
    };
    let edit_range = index.span_to_range(insert_at, end);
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
    let Some((frag_rel_start, frag_rel_end)) =
        sorane_mark::find_inline_link_fragment_range(snippet)
    else {
        return;
    };
    let frag_start = issue.start + frag_rel_start;
    let frag_end = issue.start + frag_rel_end;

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
    let Some(insert_at) = sorane_mark::duplicate_heading_id_insert_offset(text, heading) else {
        return;
    };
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

fn fix_rfc2119_boilerplate(
    uri: &str,
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let owned_analysis;
    let analysis = match analysis {
        Some(a) => a,
        None => {
            let Ok(a) = analyze(text, &RenderOptions::default()) else {
                return;
            };
            owned_analysis = a;
            &owned_analysis
        }
    };
    let (start, end, replacement) = sorane_mark::rfc2119_boilerplate_edit(text, analysis);
    let edit_range = index.span_to_range(start, end);
    push_action(
        out,
        uri,
        "Insert BCP 14 (RFC 2119 / RFC 8174) boilerplate",
        true,
        diag,
        edit_range,
        replacement,
    );
}

fn fix_iso_directives_verb(
    uri: &str,
    text: &str,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let Some(word) = extract_backticked_word(&issue.message, "avoid `") else {
        return;
    };
    let replacement = match word {
        "must" | "will" => "shall",
        "can" => "may",
        _ => return,
    };
    let Some((start, end)) = find_word_in_directive_body(text, issue.start, issue.end, word) else {
        return;
    };
    let edit_range = index.span_to_range(start, end);
    push_action(
        out,
        uri,
        format!("Replace `{word}` with `{replacement}` (ISO/IEC Directives Part 2)"),
        true,
        diag,
        edit_range,
        replacement.to_owned(),
    );
}

fn fix_rfc8174_lowercase(
    uri: &str,
    text: &str,
    issue: &LintIssue,
    diag: &Value,
    index: &Utf16Index<'_>,
    out: &mut Vec<Value>,
) {
    let Some(word) = extract_backticked_word(&issue.message, "lowercase `") else {
        return;
    };
    let Some((start, end)) = find_word_in_directive_body(text, issue.start, issue.end, word) else {
        return;
    };
    let upper = word.to_ascii_uppercase();
    let edit_range = index.span_to_range(start, end);
    push_action(
        out,
        uri,
        format!("Uppercase RFC 8174 keyword `{word}` to `{upper}`"),
        false,
        diag,
        edit_range,
        upper,
    );
}

fn extract_backticked_word<'a>(message: &'a str, prefix: &str) -> Option<&'a str> {
    let after = message.split_once(prefix)?.1;
    let word = after.split('`').next()?;
    (!word.is_empty()).then_some(word)
}

fn find_word_in_directive_body(
    text: &str,
    start: usize,
    end: usize,
    word: &str,
) -> Option<(usize, usize)> {
    let slice = text.get(start..end.min(text.len()))?;
    // Skip opening `:::requirement{...}` line if present so we only edit requirement prose.
    let body_rel_start = if slice.starts_with(":::") {
        slice.find('\n').map_or(0, |nl| nl + 1)
    } else {
        0
    };
    let body = &slice[body_rel_start..];
    let bytes = body.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = body[search_from..].find(word) {
        let pos = search_from + rel;
        let end_pos = pos + word.len();
        let before_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
        let after_ok = end_pos == bytes.len() || !bytes[end_pos].is_ascii_alphanumeric();
        if before_ok && after_ok {
            let abs_start = start + body_rel_start + pos;
            return Some((abs_start, abs_start + word.len()));
        }
        search_from = pos + 1;
    }
    None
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
    use sorane_mark::{LintOptions, RenderOptions};

    use super::super::utf16::{Position, Range};
    use super::{code_actions, levenshtein_bounded};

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

    #[test]
    fn broken_fragment_quickfix_handles_title_parens_and_angle_brackets() {
        let text = "# Top\n\n[Jump](#topp \"see (#other)\")\n[Angle](<#topp>)\n";
        let actions = code_actions(
            "file:///doc.md",
            text,
            Range {
                start: Position {
                    line: 0,
                    character: 0,
                },
                end: Position {
                    line: 10,
                    character: 0,
                },
            },
            None,
            &RenderOptions::default(),
            &LintOptions::default(),
            None,
            None,
        );
        let edits: Vec<_> = actions
            .iter()
            .filter(|a| a["title"].as_str() == Some("Replace with \"#top\""))
            .map(|a| &a["edit"]["changes"]["file:///doc.md"][0])
            .collect();
        assert_eq!(edits.len(), 2, "actions: {actions:?}");
        assert_eq!(edits[0]["newText"], "top");
        assert_eq!(edits[0]["range"]["start"]["line"], 2);
        assert_eq!(edits[0]["range"]["start"]["character"], 8);
        assert_eq!(edits[0]["range"]["end"]["character"], 12);
        assert_eq!(edits[1]["newText"], "top");
        assert_eq!(edits[1]["range"]["start"]["line"], 3);
        assert_eq!(edits[1]["range"]["start"]["character"], 10);
        assert_eq!(edits[1]["range"]["end"]["character"], 14);
    }

    #[test]
    fn missing_image_alt_quickfix_preserves_myst_figure_indentation() {
        let text = "# Title\n\n  ```{figure} pic.png\n  Caption\n  ```\n";
        let actions = code_actions(
            "file:///doc.md",
            text,
            Range {
                start: Position {
                    line: 0,
                    character: 0,
                },
                end: Position {
                    line: 10,
                    character: 0,
                },
            },
            None,
            &RenderOptions::default(),
            &LintOptions::default(),
            None,
            None,
        );
        let fig = actions
            .iter()
            .find(|a| a["title"].as_str() == Some("Add :alt: \"pic\""))
            .expect("figure alt quickfix");
        let edit = &fig["edit"]["changes"]["file:///doc.md"][0];
        assert_eq!(edit["newText"], "  :alt: pic\n");
        assert_eq!(edit["range"]["start"]["line"], 3);
        assert_eq!(edit["range"]["start"]["character"], 0);
    }
}

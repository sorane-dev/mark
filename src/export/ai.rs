// SPDX-License-Identifier: MIT OR Apache-2.0

//! AI-ready Markdown export, token estimation, and `llms.txt` / `llms-full.txt` generation.

use std::{collections::BTreeMap, fmt::Write as _, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Metadata, MetadataError, RenderOptions,
    analysis::analyze::{AnalysisContext, analyze_internal},
    chunk::expand_fence_text,
    export::output::{normalize_blank_lines, prepend_front_matter},
    myst::normalize_for_ai,
    util::{FenceState, MarkdownFenceScanner},
};

const MAX_DESCRIPTION_CHARS: usize = 180;
const OPTIONAL_STEMS: &[&str] = &[
    "changelog",
    "changes",
    "history",
    "license",
    "contributing",
    "appendix",
];

use crate::util::default_true;

fn default_llms_title() -> String {
    "Documentation".to_owned()
}

fn default_llms_section() -> String {
    "Docs".to_owned()
}

/// Gate controlling how missing or non-public classification labels are handled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassificationGate {
    /// Reject only explicitly restricted labels (`RESTRICTED`, `TLP:RED`, `極秘`).
    #[default]
    Permissive,
    /// Fail closed: unclassified documents are treated as `CONFIDENTIAL`.
    /// Only explicit `PUBLIC`, `TLP:CLEAR`, or `公開` labels are permitted.
    StrictPublic,
}

/// Returns `true` when `classification` may be released under `gate`.
pub fn is_publicly_releasable(classification: Option<&str>, gate: ClassificationGate) -> bool {
    let norm = classification
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty());
    match gate {
        ClassificationGate::StrictPublic => {
            matches!(norm.as_deref(), Some("PUBLIC" | "TLP:CLEAR" | "公開"))
        }
        ClassificationGate::Permissive => {
            !matches!(norm.as_deref(), Some("RESTRICTED" | "TLP:RED" | "極秘"))
        }
    }
}

/// Remove `:::internal-only ... :::` blocks and replace `[redacted: ...]` / `[redacted]`
/// spans (outside fenced code blocks) so zero internal or redacted text leaks.
pub fn strip_internal_and_redacted(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut code_fence: Option<(u8, usize)> = None;
    let mut internal_fence_len: Option<usize> = None;

    for line in markdown.split_inclusive('\n') {
        let stripped = line.trim_end_matches(['\r', '\n']);
        let trimmed = stripped.trim_start_matches([' ', '\t']);

        if let Some((fch, flen)) = code_fence {
            out.push_str(line);
            if is_closing_code_fence(trimmed, fch, flen) {
                code_fence = None;
            }
            continue;
        }

        if let Some(ilen) = internal_fence_len {
            if is_closing_colon_fence(trimmed, ilen) {
                internal_fence_len = None;
            }
            continue;
        }

        if let Some((fch, flen)) = opening_code_fence(trimmed) {
            code_fence = Some((fch, flen));
            out.push_str(line);
            continue;
        }

        if let Some(ilen) = opening_internal_only_fence(trimmed) {
            internal_fence_len = Some(ilen);
            continue;
        }

        out.push_str(&scrub_redacted_spans(line));
    }

    out
}

fn opening_code_fence(trimmed: &str) -> Option<(u8, usize)> {
    let b = trimmed.as_bytes();
    let &ch = b.first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = b.iter().take_while(|&&c| c == ch).count();
    (len >= 3).then_some((ch, len))
}

fn is_closing_code_fence(trimmed: &str, ch: u8, min_len: usize) -> bool {
    let b = trimmed.as_bytes();
    let len = b.iter().take_while(|&&c| c == ch).count();
    len >= min_len && trimmed[len..].trim().is_empty()
}

fn opening_internal_only_fence(trimmed: &str) -> Option<usize> {
    let len = trimmed.bytes().take_while(|&c| c == b':').count();
    if len < 3 {
        return None;
    }
    let info = trimmed[len..].trim().to_ascii_lowercase();
    (info == "internal-only" || info.starts_with("internal-only ") || info == "{internal-only}")
        .then_some(len)
}

fn is_closing_colon_fence(trimmed: &str, min_len: usize) -> bool {
    let len = trimmed.bytes().take_while(|&c| c == b':').count();
    len >= min_len && trimmed[len..].trim().is_empty()
}

fn scrub_redacted_spans(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open_idx) = rest.find('[') {
        out.push_str(&rest[..open_idx]);
        let after_open = &rest[open_idx + 1..];
        let lower_prefix_ok = after_open
            .as_bytes()
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case(b"redacted"));
        if lower_prefix_ok {
            let after_word = &after_open[8..];
            let next = after_word.chars().next();
            if matches!(next, Some(']' | ':'))
                && let Some(close_rel) = after_word.find(']')
            {
                out.push_str("[REDACTED]");
                rest = &after_word[close_rel + 1..];
                continue;
            }
        }
        out.push('[');
        rest = after_open;
    }
    out.push_str(rest);
    out
}

/// Options controlling [`export_ai_markdown`].
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct AiMarkdownOptions {
    /// Prepend the original YAML or TOML front matter block before the exported body.
    pub include_front_matter: bool,
    /// Expand structured domain fences (`policy`, `roadmap`, `arch`, `sheet`, etc.) into readable plain text.
    #[serde(default = "default_true")]
    pub expand_structured_fences: bool,
    /// Convert Sorane/MyST layout containers (`:::tabs`, `:::columns`, `:::cards`, `:::{math}`, `:::{figure}`) into portable Markdown.
    #[serde(default = "default_true")]
    pub strip_layout_containers: bool,
    /// Collapse runs of extra blank lines outside fenced code blocks.
    #[serde(default = "default_true")]
    pub normalize_blank_lines: bool,
    /// When `true`, fail closed unless front matter explicitly declares `PUBLIC`, `TLP:CLEAR`, or `公開`.
    #[serde(default)]
    pub strict_public_gate: bool,
}

impl Default for AiMarkdownOptions {
    fn default() -> Self {
        Self {
            include_front_matter: false,
            expand_structured_fences: true,
            strip_layout_containers: true,
            normalize_blank_lines: true,
            strict_public_gate: false,
        }
    }
}

/// Exported AI-ready Markdown along with extracted title, summary, and token estimate.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AiMarkdownDocument {
    pub markdown: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub estimated_tokens: usize,
}

/// A single entry in a `llms.txt` index or `llms-full.txt` corpus.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LlmsEntry {
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub estimated_tokens: usize,
}

/// Options controlling [`llms_entry_from_source`], [`generate_llms_txt`], and [`generate_llms_full_txt`].
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct LlmsOptions {
    /// Top-level H1 title for `llms.txt` and `llms-full.txt`.
    #[serde(default = "default_llms_title")]
    pub title: String,
    /// Optional blockquote summary rendered immediately after the title.
    pub summary: Option<String>,
    /// Optional Markdown prose notes rendered below the summary before sections.
    pub notes: Option<String>,
    /// Optional URL prefix (e.g. `https://docs.example.gov`) prepended to relative paths.
    pub base_url: Option<String>,
    /// Default section heading when an entry has no explicit `section` and lives at root level.
    #[serde(default = "default_llms_section")]
    pub default_section: String,
    /// Normalization options used when exporting documents to Markdown.
    pub ai_markdown: AiMarkdownOptions,
}

impl Default for LlmsOptions {
    fn default() -> Self {
        Self {
            title: default_llms_title(),
            summary: None,
            notes: None,
            base_url: None,
            default_section: default_llms_section(),
            ai_markdown: AiMarkdownOptions::default(),
        }
    }
}

/// Estimate LLM token count for UTF-8 text (CJK-aware heuristic).
///
/// # Examples
///
/// ```rust
/// use sorane_mark::estimate_tokens;
///
/// assert_eq!(estimate_tokens("   \n"), 0);
/// assert!(estimate_tokens("Hello world") >= 3);
/// assert!(estimate_tokens("日本語テキスト") >= 7);
/// ```
pub fn estimate_tokens(text: &str) -> usize {
    if text.trim().is_empty() {
        return 0;
    }
    let mut ascii_chars = 0usize;
    let mut non_ascii_chars = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_chars += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    ascii_chars.div_ceil(4) + non_ascii_chars
}

/// Export edition-selected, AI-ready Markdown with optional fence expansion and layout stripping.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{AiMarkdownOptions, RenderOptions, export_ai_markdown};
///
/// let doc = export_ai_markdown(
///     "# Guide\n\n:::internal-only\nSecret\n:::\n\nPublic text.\n",
///     &RenderOptions::default(),
///     &AiMarkdownOptions::default(),
/// )?;
/// assert_eq!(doc.title, "Guide");
/// assert!(doc.markdown.contains("Public text."));
/// assert!(!doc.markdown.contains("Secret"));
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn export_ai_markdown(
    source: &str,
    options: &RenderOptions,
    ai_options: &AiMarkdownOptions,
) -> Result<AiMarkdownDocument, MetadataError> {
    let ctx = analyze_internal(source, options)?;
    let (doc, _) = export_ai_markdown_with_ctx(source, &ctx, ai_options)?;
    Ok(doc)
}

/// Build a [`LlmsEntry`] and exported [`AiMarkdownDocument`] from a Markdown source file.
pub fn llms_entry_from_source(
    rel_path: &str,
    source: &str,
    options: &RenderOptions,
    llms_options: &LlmsOptions,
) -> Result<(LlmsEntry, AiMarkdownDocument), MetadataError> {
    let ctx = analyze_internal(source, options)?;
    let (exported, has_explicit_title) =
        export_ai_markdown_with_ctx(source, &ctx, &llms_options.ai_markdown)?;

    let norm_path = normalize_rel_path(rel_path);
    let url = join_base_url(llms_options.base_url.as_deref(), &norm_path);
    let title = if has_explicit_title {
        exported.title.clone()
    } else {
        title_from_path(&norm_path).unwrap_or_else(|| exported.title.clone())
    };
    let metadata = ctx.analysis.metadata.as_ref();
    let section = meta_str(metadata, "section")
        .or_else(|| meta_str(metadata, "category"))
        .or_else(|| section_from_path(&norm_path));
    let optional = meta_bool(metadata, "llms_optional")
        .or_else(|| meta_bool(metadata, "optional"))
        .unwrap_or_else(|| is_optional_path(&norm_path));

    let entry = LlmsEntry {
        title,
        url,
        description: exported.description.clone(),
        section,
        optional,
        estimated_tokens: exported.estimated_tokens,
    };
    Ok((entry, exported))
}

/// Format a `llms.txt` index following the llmstxt.org Markdown structure.
pub fn generate_llms_txt(entries: &[LlmsEntry], llms_options: &LlmsOptions) -> String {
    let mut out = String::new();
    push_llms_header(&mut out, llms_options);

    let default_section = {
        let trimmed = llms_options.default_section.trim();
        if trimmed.is_empty() { "Docs" } else { trimmed }
    };

    let mut sections: Vec<(String, Vec<&LlmsEntry>)> = Vec::new();
    let mut optional_entries: Vec<&LlmsEntry> = Vec::new();

    for entry in entries {
        if entry.optional {
            optional_entries.push(entry);
            continue;
        }
        let sec = entry
            .section
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_section);
        if let Some((_, list)) = sections.iter_mut().find(|(name, _)| name == sec) {
            list.push(entry);
        } else {
            sections.push((sec.to_owned(), vec![entry]));
        }
    }

    for (sec, list) in sections {
        let _ = write!(out, "\n## {}\n\n", sanitize_heading_line(&sec));
        for entry in list {
            push_llms_bullet(&mut out, entry);
        }
    }

    if !optional_entries.is_empty() {
        out.push_str("\n## Optional\n\n");
        for entry in optional_entries {
            push_llms_bullet(&mut out, entry);
        }
    }

    out
}

/// Format `llms-full.txt` from pre-exported `(LlmsEntry, markdown)` pairs.
pub fn generate_llms_full_txt_from_exported(
    items: &[(LlmsEntry, String)],
    llms_options: &LlmsOptions,
) -> String {
    let mut out = String::new();
    push_llms_header(&mut out, llms_options);

    for (entry, markdown) in items {
        out.push_str("\n---\n\nSource: ");
        out.push_str(entry.url.trim());
        out.push('\n');
        let trimmed_md = markdown.trim();
        if !trimmed_md.is_empty() {
            out.push('\n');
            out.push_str(trimmed_md);
            out.push('\n');
        }
    }

    out
}

/// Render and concatenate multiple `(rel_path, source)` Markdown documents into `llms-full.txt`.
pub fn generate_llms_full_txt(
    docs: &[(&str, &str)],
    options: &RenderOptions,
    llms_options: &LlmsOptions,
) -> Result<String, MetadataError> {
    let mut exported = Vec::with_capacity(docs.len());
    for &(rel_path, source) in docs {
        let (entry, doc) = llms_entry_from_source(rel_path, source, options, llms_options)?;
        exported.push((entry, doc.markdown));
    }
    Ok(generate_llms_full_txt_from_exported(
        &exported,
        llms_options,
    ))
}

fn export_ai_markdown_with_ctx(
    source: &str,
    ctx: &AnalysisContext<'_>,
    ai_options: &AiMarkdownOptions,
) -> Result<(AiMarkdownDocument, bool), MetadataError> {
    let metadata = ctx.analysis.metadata.as_ref();
    if ai_options.strict_public_gate {
        let cls = metadata.and_then(super::output::extract_classification_from_metadata);
        if !is_publicly_releasable(cls.as_deref(), ClassificationGate::StrictPublic) {
            return Err(MetadataError {
                format: metadata
                    .map(|m| m.format)
                    .unwrap_or(crate::MetadataFormat::Yaml),
                message: format!(
                    "strict public gate rejected document classification {:?} (unclassified defaults to CONFIDENTIAL)",
                    cls.as_deref().unwrap_or("UNCLASSIFIED")
                ),
            });
        }
    }
    let mut body = strip_internal_and_redacted(ctx.body.text.as_ref());
    if ai_options.expand_structured_fences {
        body = expand_structured_fences_in_markdown(&body, &ctx.policy_titles);
    }
    if ai_options.strip_layout_containers {
        body = normalize_for_ai(&body);
    }
    if ai_options.normalize_blank_lines {
        body = normalize_blank_lines(&body);
    }

    let explicit_title = meta_str(metadata, "title").or_else(|| {
        ctx.analysis
            .headings
            .first()
            .map(|h| collapse_single_line(&h.text))
            .filter(|s| !s.is_empty())
    });
    let has_explicit_title = explicit_title.is_some();
    let title = explicit_title.unwrap_or_else(|| "Document".to_owned());
    let description = meta_str(metadata, "description")
        .or_else(|| meta_str(metadata, "summary"))
        .map(|s| truncate_description(&s))
        .or_else(|| extract_first_paragraph_description(&body));

    if ai_options.include_front_matter {
        body = prepend_front_matter(source, body)?;
    }

    let estimated_tokens = estimate_tokens(&body);
    Ok((
        AiMarkdownDocument {
            markdown: body,
            title,
            description,
            estimated_tokens,
        },
        has_explicit_title,
    ))
}

fn expand_structured_fences_in_markdown(
    body: &str,
    policy_titles: &BTreeMap<String, String>,
) -> String {
    let mut scanner = MarkdownFenceScanner::default();
    let mut out = String::with_capacity(body.len());
    let mut open_line = String::new();
    let mut open_lang = None::<String>;
    let mut fence_body = String::new();

    for line in body.split_inclusive('\n') {
        let stripped = line.trim_end_matches(['\r', '\n']);
        match scanner.step(stripped) {
            FenceState::Opened => {
                open_line.clear();
                open_line.push_str(line);
                fence_body.clear();
                open_lang = fence_info_from_opening_line(stripped);
            }
            FenceState::Inside => {
                fence_body.push_str(line);
            }
            FenceState::Closed => {
                let expanded = open_lang
                    .as_deref()
                    .and_then(|info| expand_fence_text(info, &fence_body, policy_titles))
                    .map(|text| text.trim().to_owned())
                    .filter(|text| !text.is_empty());
                if let Some(text) = expanded {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    if !out.is_empty() && !out.ends_with("\n\n") {
                        out.push('\n');
                    }
                    out.push_str(&text);
                    out.push_str("\n\n");
                } else {
                    out.push_str(&open_line);
                    out.push_str(&fence_body);
                    out.push_str(line);
                }
                open_line.clear();
                open_lang = None;
                fence_body.clear();
            }
            FenceState::Outside => {
                out.push_str(line);
            }
        }
    }

    if !open_line.is_empty() {
        out.push_str(&open_line);
        out.push_str(&fence_body);
    }

    out
}

fn fence_info_from_opening_line(stripped_line: &str) -> Option<String> {
    let trimmed = stripped_line.trim_start_matches(' ');
    let after_fence = trimmed.trim_start_matches(['`', '~']).trim();
    (!after_fence.is_empty()).then(|| after_fence.to_owned())
}

fn meta_str(metadata: Option<&Metadata>, key: &str) -> Option<String> {
    metadata
        .and_then(|m| m.values.get(key))
        .and_then(Value::as_str)
        .map(collapse_single_line)
        .filter(|s| !s.is_empty())
}

fn meta_bool(metadata: Option<&Metadata>, key: &str) -> Option<bool> {
    metadata
        .and_then(|m| m.values.get(key))
        .and_then(Value::as_bool)
}

fn collapse_single_line(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn truncate_description(raw: &str) -> String {
    crate::util::truncate_single_line(raw, MAX_DESCRIPTION_CHARS)
}

fn extract_first_paragraph_description(body: &str) -> Option<String> {
    let mut scanner = MarkdownFenceScanner::default();
    let mut in_html_comment = false;
    let mut in_callout_quote = false;
    let mut in_display_math = false;
    let mut para_lines: Vec<String> = Vec::new();

    for raw_line in body.lines() {
        let trimmed_end = raw_line.trim_end_matches(['\r', '\n']);
        match scanner.step(trimmed_end) {
            FenceState::Opened | FenceState::Inside | FenceState::Closed => {
                if !para_lines.is_empty() {
                    break;
                }
                continue;
            }
            FenceState::Outside => {}
        }

        let trimmed = trimmed_end.trim();
        if in_html_comment {
            if trimmed.contains("-->") {
                in_html_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("<!--") {
            if !trimmed.contains("-->") {
                in_html_comment = true;
            }
            if !para_lines.is_empty() {
                break;
            }
            continue;
        }
        if in_display_math {
            if trimmed.starts_with("$$") {
                in_display_math = false;
            }
            continue;
        }
        if let Some(after_dollar) = trimmed.strip_prefix("$$") {
            if !para_lines.is_empty() {
                break;
            }
            if after_dollar.is_empty() || !after_dollar.ends_with("$$") {
                in_display_math = true;
            }
            continue;
        }

        if trimmed.is_empty() {
            in_callout_quote = false;
            if !para_lines.is_empty() {
                break;
            }
            continue;
        }

        if let Some(after_gt) = trimmed.strip_prefix('>') {
            let inner = after_gt.trim_start();
            if inner.starts_with("[!") {
                in_callout_quote = true;
                if !para_lines.is_empty() {
                    break;
                }
                continue;
            }
            if in_callout_quote {
                continue;
            }
        } else {
            in_callout_quote = false;
        }

        if is_non_prose_line(trimmed) {
            if !para_lines.is_empty() {
                break;
            }
            continue;
        }

        let clean = strip_inline_markdown(trimmed);
        if !clean.is_empty() {
            para_lines.push(clean);
        }
    }

    if para_lines.is_empty() {
        return None;
    }
    let joined = collapse_single_line(&para_lines.join(" "));
    if joined.is_empty() {
        None
    } else {
        Some(truncate_description(&joined))
    }
}

fn is_non_prose_line(trimmed: &str) -> bool {
    trimmed.starts_with('#')
        || trimmed.starts_with('|')
        || trimmed.starts_with(":::")
        || trimmed.starts_with("![")
        || is_thematic_break(trimmed)
        || is_link_or_footnote_def(trimmed)
}

fn is_thematic_break(trimmed: &str) -> bool {
    let chars: Vec<char> = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(&first) = chars.first() {
        chars.len() >= 3 && matches!(first, '-' | '*' | '_') && chars.iter().all(|&c| c == first)
    } else {
        false
    }
}

fn is_link_or_footnote_def(trimmed: &str) -> bool {
    trimmed.starts_with('[') && trimmed.contains("]:")
}

fn strip_inline_markdown(input: &str) -> String {
    let mut s = input.to_owned();
    // Strip ruby syntax `{漢字|かんじ}` or `{漢字\|かんじ}` -> `漢字`
    let mut ruby_cursor = 0usize;
    while let Some(rel_open) = s[ruby_cursor..].find('{') {
        let open = ruby_cursor + rel_open;
        let rest = &s[open + 1..];
        let Some(close_rel) = rest.find('}') else {
            break;
        };
        let inner = &rest[..close_rel];
        let replacement = if let Some((base, _)) = inner.split_once("\\|") {
            Some(base.to_owned())
        } else {
            inner.split_once('|').map(|(base, _)| base.to_owned())
        };
        if let Some(base) = replacement {
            let base_len = base.len();
            s.replace_range(open..open + 1 + close_rel + 1, &base);
            ruby_cursor = open + base_len;
        } else {
            ruby_cursor = open + 1;
        }
    }

    // Replace inline links/images `[text](url)`, `![alt](url)`, bracketed spans `[term]{.index ...}` /
    // `[note]{.sidenote}`, and footnote markers `[^id]`.
    let mut link_out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let is_img = bytes[i] == b'!' && i + 1 < bytes.len() && bytes[i + 1] == b'[';
        if bytes[i] == b'['
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'^'
            && let Some(end_rel) = s[i + 2..].find(']')
        {
            let id = &s[i + 2..i + 2 + end_rel];
            if !id.is_empty() && !id.chars().any(char::is_whitespace) {
                i = i + 2 + end_rel + 1;
                continue;
            }
        }
        if bytes[i] == b'[' || is_img {
            let label_start = if is_img { i + 2 } else { i + 1 };
            if !is_img
                && let Some(label_end_rel) = s[label_start..].find("]{")
                && let Some(attr_end_rel) = s[label_start + label_end_rel + 2..].find('}')
            {
                let label = &s[label_start..label_start + label_end_rel];
                let attrs = &s[label_start + label_end_rel + 2
                    ..label_start + label_end_rel + 2 + attr_end_rel];
                if attrs.contains(".index") {
                    link_out.push_str(label);
                    i = label_start + label_end_rel + 2 + attr_end_rel + 1;
                    continue;
                }
                if attrs.contains(".sidenote") {
                    i = label_start + label_end_rel + 2 + attr_end_rel + 1;
                    continue;
                }
            }
            if let Some(label_end_rel) = s[label_start..].find("](") {
                let label_end = label_start + label_end_rel;
                if let Some(url_end_rel) = s[label_end + 2..].find(')') {
                    link_out.push_str(&s[label_start..label_end]);
                    i = label_end + 2 + url_end_rel + 1;
                    continue;
                }
            }
        }
        let ch = s[i..].chars().next().expect("valid utf8 boundary");
        link_out.push(ch);
        i += ch.len_utf8();
    }

    // Strip paired inline delimiters (**, __, ~~, ==, ++, `) while keeping snake_case underscores.
    let mut out = String::with_capacity(link_out.len());
    let chars: Vec<char> = link_out.chars().collect();
    let mut idx = 0usize;
    while idx < chars.len() {
        let c = chars[idx];
        if idx + 1 < chars.len() {
            let next = chars[idx + 1];
            if c == next && matches!(c, '*' | '_' | '~' | '=' | '+') {
                idx += 2;
                continue;
            }
        }
        if c == '`' {
            idx += 1;
            continue;
        }
        if c == '*' {
            idx += 1;
            continue;
        }
        if c == '_' {
            let prev_alnum = idx > 0 && chars[idx - 1].is_alphanumeric();
            let next_alnum = idx + 1 < chars.len() && chars[idx + 1].is_alphanumeric();
            if !(prev_alnum && next_alnum) {
                idx += 1;
                continue;
            }
        }
        out.push(c);
        idx += 1;
    }

    collapse_single_line(&out)
}

fn normalize_rel_path(rel_path: &str) -> String {
    let replaced = rel_path.trim().replace('\\', "/");
    let mut s = replaced.as_str();
    loop {
        if let Some(rest) = s.strip_prefix("./") {
            s = rest;
        } else if let Some(rest) = s.strip_prefix('/') {
            s = rest;
        } else {
            break;
        }
    }
    s.to_owned()
}

fn join_base_url(base_url: Option<&str>, norm_path: &str) -> String {
    let Some(base) = base_url.map(str::trim).filter(|s| !s.is_empty()) else {
        return norm_path.to_owned();
    };
    let trimmed_base = base.trim_end_matches('/');
    if norm_path.is_empty() {
        trimmed_base.to_owned()
    } else {
        format!("{trimmed_base}/{norm_path}")
    }
}

fn title_from_path(norm_path: &str) -> Option<String> {
    Path::new(norm_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn section_from_path(norm_path: &str) -> Option<String> {
    let (top, _) = norm_path.split_once('/')?;
    let trimmed = top.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut chars = trimmed.chars();
    let first = chars.next()?;
    if first.is_ascii_lowercase() {
        let mut out = String::with_capacity(trimmed.len());
        out.push(first.to_ascii_uppercase());
        out.push_str(chars.as_str());
        Some(out)
    } else {
        Some(trimmed.to_owned())
    }
}

fn is_optional_path(norm_path: &str) -> bool {
    let Some(stem) = Path::new(norm_path).file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let lower = stem.trim().to_ascii_lowercase();
    OPTIONAL_STEMS.contains(&lower.as_str())
}

fn sanitize_heading_line(raw: &str) -> String {
    collapse_single_line(raw)
        .trim_start_matches('#')
        .trim()
        .to_owned()
}

fn push_llms_header(out: &mut String, llms_options: &LlmsOptions) {
    let title = sanitize_heading_line(&llms_options.title);
    let title = if title.is_empty() {
        "Documentation"
    } else {
        title.as_str()
    };
    let _ = writeln!(out, "# {title}");

    if let Some(summary) = llms_options
        .summary
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push('\n');
        for line in summary.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                out.push_str(">\n");
            } else {
                let _ = writeln!(out, "> {trimmed}");
            }
        }
    }

    if let Some(notes) = llms_options
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push('\n');
        out.push_str(notes);
        out.push('\n');
    }
}

fn escape_link_title(raw: &str) -> String {
    collapse_single_line(raw)
        .replace('[', "\\[")
        .replace(']', "\\]")
}

fn format_link_url(raw: &str) -> String {
    raw.trim()
        .replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
}

fn push_llms_bullet(out: &mut String, entry: &LlmsEntry) {
    let title = escape_link_title(&entry.title);
    let url = format_link_url(&entry.url);
    match entry
        .description
        .as_deref()
        .map(collapse_single_line)
        .filter(|s| !s.is_empty())
    {
        Some(desc) => {
            let _ = writeln!(out, "- [{title}]({url}): {desc}");
        }
        None => {
            let _ = writeln!(out, "- [{title}]({url})");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_tokens_handles_empty_ascii_and_japanese() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("   \n\t "), 0);
        // 4 ASCII chars => 1 token; 5 ASCII chars => 2 tokens.
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        // 5 Japanese chars => 5 tokens.
        assert_eq!(estimate_tokens("日本語案内"), 5);
        // Mixed: 4 ASCII + 2 Japanese => 1 + 2 = 3 tokens.
        assert_eq!(estimate_tokens("API例図x"), 3);
    }

    #[test]
    fn export_ai_markdown_applies_editions_expands_fences_and_strips_containers() {
        let src = "\
---
title: Gov API Guide
description: Authentication and {申請|しんせい} **guide** for partners.
section: Reference
vars:
  ver: v2
---

# Ignored Heading Because Front Matter Title Wins

:::internal-only
Internal secret notes.
:::

:::tabs
:::tab[Overview] active
Use API {{vars.ver}}.
:::
:::tab[Details]
See table below.
:::
:::

```policy
- id: P-1
  title: Open Standard
  status: adopted
```

:::{figure} arch.png
:alt: Architecture Diagram
System overview diagram
:::

:::{math}
:label: eq_rate
a + b = c
:::
";
        let doc = export_ai_markdown(
            src,
            &RenderOptions::default(),
            &AiMarkdownOptions::default(),
        )
        .unwrap();
        assert_eq!(doc.title, "Gov API Guide");
        assert_eq!(
            doc.description.as_deref(),
            Some("Authentication and {申請|しんせい} **guide** for partners.")
        );
        assert!(!doc.markdown.contains("title: Gov API Guide"));
        assert!(!doc.markdown.contains("Internal secret notes."));
        assert!(doc.markdown.contains("**Overview**"));
        assert!(doc.markdown.contains("Use API v2."));
        assert!(doc.markdown.contains("**Details**"));
        assert!(doc.markdown.contains("P-1"));
        assert!(doc.markdown.contains("Open Standard"));
        assert!(doc.markdown.contains("![Architecture Diagram](arch.png)"));
        assert!(doc.markdown.contains("System overview diagram"));
        assert!(doc.markdown.contains("$$\na + b = c\n$$"));
        assert!(!doc.markdown.contains("<!--sorane-layout-->"));
        assert!(!doc.markdown.contains("sorane-myst-figure"));
        assert!(doc.estimated_tokens > 0);
    }

    #[test]
    fn export_ai_markdown_preserves_options_and_literal_layout_comment() {
        let src = "---\ntitle: Raw\n---\n\nLiteral `<!--sorane-layout-->` stays.\n\nFirst {漢字|かんじ} [link](https://example.org) with `snake_case` here.\n";
        let doc = export_ai_markdown(
            src,
            &RenderOptions::default(),
            &AiMarkdownOptions {
                include_front_matter: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(doc.markdown.starts_with("---\ntitle: Raw\n---"));
        assert!(doc.markdown.contains("<!--sorane-layout-->"));
        assert_eq!(
            doc.description.as_deref(),
            Some("Literal <!--sorane-layout--> stays.")
        );

        let desc_only = extract_first_paragraph_description(
            "# Title\n\n> [!NOTE]\n> Ignored callout text.\n\nFirst {漢字|かんじ} [link](https://example.org) with `snake_case` and **bold**.\n",
        );
        assert_eq!(
            desc_only.as_deref(),
            Some("First 漢字 link with snake_case and bold.")
        );
    }

    #[test]
    fn llms_entry_and_index_generation_follow_spec() {
        let llms_opts = LlmsOptions {
            title: "Portal Specs".into(),
            summary: Some("Machine-readable documentation.\nAlways current.".into()),
            notes: Some("All paths are UTF-8 Markdown.".into()),
            base_url: Some("https://docs.example.gov/".into()),
            ..Default::default()
        };

        let (e1, d1) = llms_entry_from_source(
            "./guides/setup.md",
            "# Setup Guide\n\nInstall the CLI tool first.\n",
            &RenderOptions::default(),
            &llms_opts,
        )
        .unwrap();
        assert_eq!(e1.url, "https://docs.example.gov/guides/setup.md");
        assert_eq!(e1.section.as_deref(), Some("Guides"));
        assert!(!e1.optional);

        let (e2, d2) = llms_entry_from_source(
            "CHANGELOG.md",
            "# Changes\n\nRelease history notes.\n",
            &RenderOptions::default(),
            &llms_opts,
        )
        .unwrap();
        assert_eq!(e2.url, "https://docs.example.gov/CHANGELOG.md");
        assert!(e2.optional);

        let txt = generate_llms_txt(&[e1.clone(), e2.clone()], &llms_opts);
        let expected_prefix = "\
# Portal Specs

> Machine-readable documentation.
> Always current.

All paths are UTF-8 Markdown.

## Guides

- [Setup Guide](https://docs.example.gov/guides/setup.md): Install the CLI tool first.

## Optional

- [Changes](https://docs.example.gov/CHANGELOG.md): Release history notes.
";
        assert_eq!(txt, expected_prefix);

        let full = generate_llms_full_txt_from_exported(
            &[(e1, d1.markdown), (e2, d2.markdown)],
            &llms_opts,
        );
        assert!(full.contains("Source: https://docs.example.gov/guides/setup.md"));
        assert!(full.contains("Install the CLI tool first."));
        assert!(full.contains("Source: https://docs.example.gov/CHANGELOG.md"));
    }

    #[test]
    fn strict_public_gate_rejects_unclassified_and_scrubs_redacted_spans() {
        let strict = AiMarkdownOptions {
            strict_public_gate: true,
            ..AiMarkdownOptions::default()
        };
        assert!(
            export_ai_markdown(
                "# Unclassified\nHello\n",
                &RenderOptions::default(),
                &strict
            )
            .is_err()
        );
        assert!(
            export_ai_markdown(
                "---\nclassification: CONFIDENTIAL\n---\n# Secret\n",
                &RenderOptions::default(),
                &strict
            )
            .is_err()
        );
        let doc = export_ai_markdown(
            "---\ntlp: TLP:CLEAR\n---\n# Public\n\n:::internal-only\nTOP_SECRET_BLOCK\n:::\n\nVisible [redacted: TOKEN_123] end.\n",
            &RenderOptions::default(),
            &strict,
        )
        .expect("public doc");
        assert!(
            doc.markdown.contains("Visible \\[REDACTED\\] end."),
            "unexpected markdown:\n{}",
            doc.markdown
        );
        assert!(!doc.markdown.contains("TOP_SECRET_BLOCK"));
        assert!(!doc.markdown.contains("TOKEN_123"));
    }
}

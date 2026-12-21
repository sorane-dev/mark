// SPDX-License-Identifier: MIT OR Apache-2.0

//! Resolved Markdown and standalone printable HTML export targets.

use serde::Deserialize;

use crate::{
    BASE_CSS, Document, Heading, Metadata, MetadataError, RenderOptions, Renderer, Theme,
    ThemeStylesheet, inline::escape, publication, select_body,
};

const STANDALONE_LAYOUT_CSS: &str = "\
body { margin: 0; background: #fff; color: #1a1a1a; font-family: system-ui, -apple-system, sans-serif; }
.sorane-skip-link { position: absolute; left: -9999px; top: 0; z-index: 1000; padding: .5rem 1rem; background: #0b57d0; color: #fff; text-decoration: none; border-radius: 0 0 .375rem 0; }
.sorane-skip-link:focus { position: fixed; left: 0; top: 0; }
.sorane-document { box-sizing: border-box; max-inline-size: 52rem; margin: 0 auto; padding: 2rem 1.25rem; line-height: 1.7; }
";

const STANDALONE_PRINT_CSS: &str = "\
@media print {
  @page {
    margin: 18mm 16mm;
    @top-left { content: string(doc-title); font-size: 9pt; color: #555; }
    @bottom-center { content: counter(page) \" / \" counter(pages); font-size: 9pt; color: #555; }
  }
  @page :first {
    @top-left { content: none; }
  }
  body { background: #fff; color: #000; }
  .sorane-skip-link { display: none; }
  .sorane-document { max-inline-size: none; padding: 0; margin: 0; }
  h1 { string-set: doc-title content(text); }
  h1, h2, h3, h4, h5, h6 { break-after: avoid; page-break-after: avoid; }
  p, li { orphans: 3; widows: 3; }
  figure, pre, blockquote, table, aside.callout, details.callout, .sorane-link-card, .sorane-card, .sorane-code-block, .sorane-tab-panel, .sorane-columns { break-inside: avoid; page-break-inside: avoid; }
  .sorane-requirement, .sorane-policy-card, .sorane-finding-summary, .sorane-ioc, .sorane-timeline, .spec-preview { break-inside: avoid; page-break-inside: avoid; }
  thead { display: table-header-group; }
  tr, img { break-inside: avoid; page-break-inside: avoid; }
  a[href^=\"http\"]:not(.sorane-link-card)::after { content: \" (\" attr(href) \")\"; font-size: 85%; color: #444; word-break: break-all; }
  .sorane-tabs { display: block; border: 0; }
  .sorane-tab-label { display: none; }
  .sorane-tab-panel { display: block; border: 1px solid var(--sorane-rule); border-radius: var(--sorane-radius); margin-block-end: .65rem; }
  .sorane-tab-print-title { display: block; }
}
";

/// Options for [`resolve_markdown`].
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ResolveOptions {
    /// Prepend the original YAML or TOML front matter block before the resolved body.
    pub include_front_matter: bool,
    /// Collapse runs of extra blank lines outside fenced code blocks.
    pub normalize_blank_lines: bool,
    /// Expand `{{vars.*}}` placeholders inside prepended front matter (excluding `vars:` / `[vars]` definitions).
    pub expand_front_matter_vars: bool,
}

impl Default for ResolveOptions {
    fn default() -> Self {
        Self {
            include_front_matter: false,
            normalize_blank_lines: true,
            expand_front_matter_vars: false,
        }
    }
}

/// Export the edition-selected, CriticMarkup-applied, variable-expanded Markdown.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{RenderOptions, ResolveOptions, resolve_markdown};
///
/// let md = resolve_markdown(
///     "---\nvars:\n  product: soraneMark\n---\n\nHello {{vars.product}}.\n",
///     &RenderOptions::default(),
///     &ResolveOptions::default(),
/// )?;
/// assert_eq!(md.trim(), "Hello soraneMark.");
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn resolve_markdown(
    source: &str,
    options: &RenderOptions,
    resolve_options: &ResolveOptions,
) -> Result<String, MetadataError> {
    let selected = select_body(source, options)?;
    let body = if resolve_options.normalize_blank_lines {
        normalize_blank_lines(&selected.text)
    } else {
        selected.text.into_owned()
    };

    if !resolve_options.include_front_matter {
        return Ok(body);
    }

    if !resolve_options.expand_front_matter_vars {
        return prepend_front_matter(source, body);
    }

    let fm_end = publication::front_matter_end(source)?;
    if fm_end == 0 {
        return Ok(body);
    }
    let fm = source[..fm_end]
        .strip_prefix('\u{feff}')
        .unwrap_or(&source[..fm_end]);
    let (metadata, _) = crate::metadata::front_matter(source)?;
    let expanded = publication::expand_front_matter_text(fm, metadata.as_ref(), &options.vars);
    Ok(join_front_matter(&expanded, body))
}

pub(crate) fn prepend_front_matter(source: &str, body: String) -> Result<String, MetadataError> {
    let fm_end = publication::front_matter_end(source)?;
    if fm_end == 0 {
        return Ok(body);
    }
    let fm = source[..fm_end]
        .strip_prefix('\u{feff}')
        .unwrap_or(&source[..fm_end]);
    Ok(join_front_matter(fm, body))
}

fn join_front_matter(fm: &str, body: String) -> String {
    if body.is_empty() {
        return fm.to_owned();
    }
    let mut out = String::with_capacity(fm.len() + body.len() + 2);
    out.push_str(fm);
    if !fm.ends_with('\n') {
        out.push('\n');
    }
    if !fm.ends_with("\n\n") && !fm.ends_with("\r\n\r\n") {
        out.push('\n');
    }
    out.push_str(&body);
    out
}

pub(crate) fn normalize_blank_lines(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut fence = crate::util::MarkdownFenceScanner::default();
    let mut pending_blank = false;
    let mut saw_content = false;

    for line in input.split_inclusive('\n') {
        let stripped = line.trim_end_matches(['\r', '\n']);
        match fence.step(stripped) {
            crate::util::FenceState::Inside | crate::util::FenceState::Closed => {
                out.push_str(line);
                saw_content = true;
                pending_blank = false;
            }
            crate::util::FenceState::Opened => {
                if saw_content && pending_blank {
                    out.push('\n');
                }
                pending_blank = false;
                saw_content = true;
                out.push_str(line);
            }
            crate::util::FenceState::Outside => {
                if stripped.trim().is_empty() {
                    if saw_content {
                        pending_blank = true;
                    }
                    continue;
                }
                if saw_content && pending_blank {
                    out.push('\n');
                }
                pending_blank = false;
                saw_content = true;
                out.push_str(line);
            }
        }
    }

    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn default_true() -> bool {
    true
}

/// Writing direction for standalone HTML and publication exports.
#[derive(Clone, Copy, Debug, Default, Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum WritingMode {
    /// Standard left-to-right horizontal layout (default).
    #[serde(alias = "horizontal-tb")]
    #[default]
    Horizontal,
    /// Japanese vertical right-to-left layout (`writing-mode: vertical-rl`).
    #[serde(alias = "vertical-rl")]
    Vertical,
}

/// Strictly validate a CSS `@page` dimension/margin token against CSS injection.
pub(crate) fn sanitize_css_page_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'.' | b'-' | b'%'))
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn sanitize_css_font_family(raw: &str) -> Option<String> {
    const GENERICS: &[&str] = &[
        "serif",
        "sans-serif",
        "monospace",
        "cursive",
        "fantasy",
        "system-ui",
        "ui-serif",
        "ui-sans-serif",
        "ui-monospace",
        "ui-rounded",
        "math",
    ];
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return None;
    }
    let mut out = Vec::new();
    for part in trimmed.split(',') {
        let mut name = part.trim();
        if let Some(unquoted) = name
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .or_else(|| name.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        {
            name = unquoted.trim();
        }
        if name.is_empty() || name.len() > 96 {
            return None;
        }
        if name.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    ';' | '{' | '}' | '(' | ')' | '<' | '>' | '\\' | '/' | '*' | '"' | '\''
                )
        }) {
            return None;
        }
        let lower = name.to_ascii_lowercase();
        if GENERICS.contains(&lower.as_str()) {
            out.push(lower);
        } else {
            out.push(format!("\"{name}\""));
        }
    }
    (!out.is_empty()).then(|| out.join(", "))
}

fn sanitize_css_length_or_number(raw: &str, allow_unitless: bool) -> Option<String> {
    const UNITS: &[&str] = &["pt", "px", "mm", "cm", "in", "em", "rem", "%"];
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let split = trimmed
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(trimmed.len());
    let (num_str, unit_raw) = trimmed.split_at(split);
    if num_str.is_empty() {
        return None;
    }
    let val = num_str.parse::<f64>().ok()?;
    if !val.is_finite() || val <= 0.0 {
        return None;
    }
    let unit = unit_raw.trim().to_ascii_lowercase();
    if unit.is_empty() {
        return allow_unitless.then(|| num_str.to_owned());
    }
    if UNITS.contains(&unit.as_str()) {
        Some(format!("{num_str}{unit}"))
    } else {
        None
    }
}

fn sanitize_design_system(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 48 {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn sanitize_page_grid_label(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.' | b' '))
    {
        return None;
    }
    Some(trimmed.to_owned())
}

/// Escape and quote a literal string for CSS `content:` declarations, preventing `</style>` breakout.
fn escape_css_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars().take(200) {
        let ch = if ch.is_control() { ' ' } else { ch };
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '<' => out.push_str("\\3c "),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn escape_css_string(raw: &str) -> String {
    escape_css_quoted(raw.trim())
}

fn build_watermark_svg_data_uri(raw: &str) -> Option<String> {
    use base64::Engine as _;

    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    let capped: String = trimmed.chars().take(80).collect();
    let xml_escaped = escape(&capped);
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 600 600\"><text x=\"300\" y=\"300\" text-anchor=\"middle\" dominant-baseline=\"central\" transform=\"rotate(-35 300 300)\" font-family=\"sans-serif\" font-size=\"64\" font-weight=\"700\" fill=\"#888888\" fill-opacity=\"0.14\">{xml_escaped}</text></svg>"
    );
    let b64 = base64::engine::general_purpose::STANDARD.encode(svg.as_bytes());
    Some(format!("data:image/svg+xml;base64,{b64}"))
}

fn format_footer_template_css(raw: &str) -> Option<String> {
    if !raw.contains("{page}") && !raw.contains("{pages}") {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    let mut rest = raw;
    while !rest.is_empty() {
        let next_page = rest.find("{page}");
        let next_pages = rest.find("{pages}");
        let hit = match (next_page, next_pages) {
            (Some(a), Some(b)) => {
                if a <= b {
                    Some((a, "{page}", "counter(page)"))
                } else {
                    Some((b, "{pages}", "counter(pages)"))
                }
            }
            (Some(a), None) => Some((a, "{page}", "counter(page)")),
            (None, Some(b)) => Some((b, "{pages}", "counter(pages)")),
            (None, None) => None,
        };
        if let Some((idx, token, counter_expr)) = hit {
            let literal = &rest[..idx];
            if !literal.is_empty() {
                parts.push(escape_css_quoted(literal));
            }
            parts.push(counter_expr.to_owned());
            rest = &rest[idx + token.len()..];
        } else {
            parts.push(escape_css_quoted(rest));
            break;
        }
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn unescape_html_attr(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp..];
        if let Some(tail) = after.strip_prefix("&amp;") {
            out.push('&');
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("&lt;") {
            out.push('<');
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("&gt;") {
            out.push('>');
            rest = tail;
        } else if let Some(tail) = after.strip_prefix("&quot;") {
            out.push('"');
            rest = tail;
        } else if let Some(tail) = after
            .strip_prefix("&#39;")
            .or_else(|| after.strip_prefix("&#x27;"))
            .or_else(|| after.strip_prefix("&#X27;"))
        {
            out.push('\'');
            rest = tail;
        } else {
            out.push('&');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

fn html_tag_attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let mut search = tag;
    while let Some(idx) = search.find(&needle) {
        let valid_boundary = idx == 0
            || search.as_bytes()[idx - 1].is_ascii_whitespace()
            || search.as_bytes()[idx - 1] == b'<';
        let after = &search[idx + needle.len()..];
        if valid_boundary {
            let end = after.find('"')?;
            return Some(unescape_html_attr(&after[..end]));
        }
        search = after;
    }
    None
}

/// Emit dynamic `@page sorane-sec-N` and `.sorane-section-N` print CSS for `::: section` blocks.
pub(crate) fn build_section_paged_media_css(html: &str) -> String {
    if !html.contains("data-sorane-section=") {
        return String::new();
    }
    let mut seen = std::collections::HashSet::new();
    let mut rules = String::new();
    let mut rest = html;

    while let Some(start) = rest.find("<section") {
        let after = &rest[start..];
        let boundary_ok = after
            .as_bytes()
            .get("<section".len())
            .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>');
        let Some(gt) = after.find('>') else {
            break;
        };
        let tag = &after[..=gt];
        rest = &after[gt + 1..];
        if !boundary_ok {
            continue;
        }
        let Some(page_name) = html_tag_attr(tag, "data-sorane-section") else {
            continue;
        };
        let Some(seq) = page_name.strip_prefix("sorane-sec-") else {
            continue;
        };
        if seq.is_empty() || !seq.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if !seen.insert(seq.to_owned()) {
            continue;
        }

        let sec_size = html_tag_attr(tag, "data-section-size");
        let sec_orient = html_tag_attr(tag, "data-section-orientation");
        let size_decl = match (
            sec_size.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            sec_orient
                .as_deref()
                .map(str::trim)
                .map(str::to_ascii_lowercase)
                .as_deref(),
        ) {
            (Some(base), Some(orient @ ("landscape" | "portrait")))
                if !base.to_ascii_lowercase().contains("landscape")
                    && !base.to_ascii_lowercase().contains("portrait") =>
            {
                sanitize_css_page_value(&format!("{base} {orient}"))
            }
            (Some(base), _) => sanitize_css_page_value(base),
            (None, Some(orient @ ("landscape" | "portrait"))) => sanitize_css_page_value(orient),
            _ => None,
        };
        let margin_decl = html_tag_attr(tag, "data-section-margin")
            .as_deref()
            .and_then(sanitize_css_page_value);
        let header_decl = html_tag_attr(tag, "data-section-header")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let footer_decl = html_tag_attr(tag, "data-section-footer")
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        let has_page_rule = size_decl.is_some()
            || margin_decl.is_some()
            || header_decl.is_some()
            || footer_decl.is_some();
        if has_page_rule {
            rules.push_str(&format!("  @page sorane-sec-{seq} {{\n"));
            if let Some(s) = &size_decl {
                rules.push_str(&format!("    size: {s};\n"));
            }
            if let Some(m) = &margin_decl {
                rules.push_str(&format!("    margin: {m};\n"));
            }
            if let Some(h) = &header_decl {
                rules.push_str(&format!(
                    "    @top-left {{ content: {}; font-size: 9pt; color: #555; }}\n",
                    escape_css_string(h)
                ));
            }
            if let Some(f) = &footer_decl {
                rules.push_str(&format!(
                    "    @bottom-left {{ content: {}; font-size: 9pt; color: #555; }}\n",
                    escape_css_string(f)
                ));
            }
            rules.push_str("  }\n");
        }

        let mut sec_decls = Vec::new();
        if has_page_rule {
            sec_decls.push(format!("page: sorane-sec-{seq};"));
        }
        if let Some(cols_raw) = html_tag_attr(tag, "data-section-columns")
            && let Ok(cols) = cols_raw.trim().parse::<u8>()
        {
            if (2..=6).contains(&cols) {
                sec_decls.push(format!("column-count: {cols}; column-gap: 8mm;"));
                if html_tag_attr(tag, "data-section-column-separator").as_deref() == Some("true") {
                    sec_decls.push("column-rule: 0.5pt solid #888;".to_owned());
                }
            } else if cols == 1 {
                sec_decls.push("column-count: 1;".to_owned());
            }
        }
        if let Some(pn_raw) = html_tag_attr(tag, "data-section-page-number")
            && let Ok(pn) = pn_raw.trim().parse::<u32>()
            && pn >= 1
        {
            sec_decls.push(format!("counter-reset: page {pn};"));
        }
        if !sec_decls.is_empty() {
            rules.push_str(&format!(
                "  .sorane-section-{seq} {{ {} }}\n",
                sec_decls.join(" ")
            ));
        }
    }

    if rules.is_empty() {
        String::new()
    } else {
        format!("@media print {{\n{rules}}}\n")
    }
}

/// Build `@media print` / CSS Paged Media rules for standalone HTML or shared publication stylesheets.
pub fn build_paged_media_css(
    standalone: &StandaloneOptions,
    lang: &str,
    has_inline_footnotes: bool,
) -> String {
    let is_default = standalone.page_size.is_none()
        && standalone.page_margin.is_none()
        && !standalone.spread
        && standalone.print_link_urls
        && !standalone.target_counter_pages
        && !standalone.paged_footnotes_css
        && !has_inline_footnotes
        && standalone.columns.is_none()
        && !standalone.column_separator
        && standalone.header.is_none()
        && standalone.footer.is_none()
        && standalone.watermark.is_none()
        && standalone.classification.is_none()
        && standalone.font_family.is_none()
        && standalone.east_asian_font.is_none()
        && standalone.font_size.is_none()
        && standalone.line_height.is_none()
        && standalone.page_grid.is_none()
        && standalone.indent_paragraphs.is_none()
        && standalone.hanging_indent.is_none()
        && !standalone.cover_page;
    if is_default {
        return STANDALONE_PRINT_CSS.to_owned();
    }

    let page_size = standalone
        .page_size
        .as_deref()
        .and_then(sanitize_css_page_value);
    let size_decl = page_size
        .as_deref()
        .map(|s| format!("    size: {s};\n"))
        .unwrap_or_default();
    let named_paper = page_size.as_deref().and_then(|size| {
        size.split_whitespace().find(|part| {
            matches!(
                part.to_ascii_lowercase().as_str(),
                "a0" | "a1"
                    | "a2"
                    | "a3"
                    | "a4"
                    | "a5"
                    | "a6"
                    | "b4"
                    | "b5"
                    | "jis-b4"
                    | "jis-b5"
                    | "letter"
                    | "legal"
                    | "ledger"
            )
        })
    });
    let margin_val = standalone
        .page_margin
        .as_deref()
        .and_then(sanitize_css_page_value)
        .unwrap_or_else(|| "18mm 16mm".to_owned());
    let header_content = standalone
        .header
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(escape_css_string)
        .unwrap_or_else(|| "string(doc-title)".to_owned());
    let footer_clean = standalone
        .footer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let footer_template = footer_clean.and_then(format_footer_template_css);
    let plain_footer = if footer_template.is_none() {
        footer_clean
    } else {
        None
    };

    let classification = standalone
        .classification
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let tlp_color = classification
        .and_then(|label| label.split_whitespace().next())
        .and_then(tlp_color);
    let tlp_has_restrictions = tlp_color.is_some()
        && classification.is_some_and(|label| label.split_whitespace().nth(1).is_some());
    let footer_box = if tlp_color.is_some() {
        "bottom-right"
    } else {
        "bottom-center"
    };

    let mut css = String::from("@media print {\n  @page {\n");
    css.push_str(&size_decl);
    css.push_str(&format!("    margin: {margin_val};\n"));
    if let Some(uri) = standalone
        .watermark
        .as_deref()
        .and_then(build_watermark_svg_data_uri)
    {
        css.push_str(&format!(
            "    background-image: url(\"{uri}\");\n    background-repeat: no-repeat;\n    background-position: center;\n    background-size: 75%;\n"
        ));
    }
    css.push_str(&format!(
        "    @top-left {{ content: {header_content}; font-size: 9pt; color: #555; }}\n"
    ));
    if let Some(classif) = classification {
        let label = escape_css_string(classif);
        if let Some(color) = tlp_color {
            let band_width = if tlp_has_restrictions { "78%" } else { "13em" };
            for margin_box in ["top-center", "bottom-center"] {
                css.push_str(&format!(
                    "    @{margin_box} {{ content: {label}; font-size: 12pt; font-weight: 700; color: {color}; background-color: #000; width: {band_width}; height: 1.3em; print-color-adjust: exact; }}\n"
                ));
            }
        } else {
            css.push_str(&format!(
                "    @top-center {{ content: {label}; font-size: 9pt; font-weight: 700; color: #b00020; }}\n"
            ));
        }
    }
    if let Some(expr) = &footer_template {
        css.push_str(&format!(
            "    @{footer_box} {{ content: {expr}; font-size: 9pt; color: #555; }}\n"
        ));
    } else if let Some(f) = plain_footer {
        css.push_str(&format!(
            "    @bottom-left {{ content: {}; font-size: 9pt; color: #555; }}\n",
            escape_css_string(f)
        ));
        css.push_str(
            "    @bottom-right { content: counter(page) \" / \" counter(pages); font-size: 9pt; color: #555; }\n",
        );
    } else {
        css.push_str(&format!(
            "    @{footer_box} {{ content: counter(page) \" / \" counter(pages); font-size: 9pt; color: #555; }}\n"
        ));
    }
    if standalone.paged_footnotes_css || has_inline_footnotes {
        css.push_str(
            "    @footnote { border-top: 0.5pt solid #888; padding-top: 4pt; margin-top: 8pt; }\n",
        );
    }
    css.push_str("  }\n");
    css.push_str("  @page :first {\n    @top-left { content: none; }\n  }\n");
    for orientation in ["landscape", "portrait"] {
        let size = named_paper.map_or_else(
            || orientation.to_owned(),
            |paper| format!("{paper} {orientation}"),
        );
        css.push_str(&format!("  @page {orientation} {{ size: {size}; }}\n"));
    }
    if standalone.cover_page {
        css.push_str("  @page cover { @top-left { content: none; } @top-right { content: none; } @bottom-left { content: none; } @bottom-right { content: none; }");
        if tlp_color.is_none() {
            css.push_str(" @top-center { content: none; } @bottom-center { content: none; }");
        }
        css.push_str(" }\n");
        css.push_str("  #sorane-main-content:empty { display: none; }\n");
        if tlp_color.is_some() {
            css.push_str("  .sorane-titlepage-classification { display: none; }\n");
        }
        css.push_str("  .sorane-titlepage { page: cover; break-after: page; }\n");
    }
    if standalone.spread {
        css.push_str("  @page :left {\n");
        css.push_str(&format!("    @top-left {{ content: {header_content}; }}\n"));
        css.push_str("    @top-right { content: none; }\n");
        css.push_str("    @bottom-left { content: counter(page); font-size: 9pt; color: #555; }\n");
        if let Some(f) = plain_footer {
            css.push_str(&format!(
                "    @bottom-right {{ content: {}; font-size: 9pt; color: #555; }}\n",
                escape_css_string(f)
            ));
        }
        if tlp_color.is_none() {
            css.push_str("    @bottom-center { content: none; }\n");
        } else if plain_footer.is_none() {
            css.push_str("    @bottom-right { content: none; }\n");
        }
        css.push_str("  }\n");

        css.push_str("  @page :right {\n");
        css.push_str("    @top-left { content: none; }\n");
        css.push_str(&format!(
            "    @top-right {{ content: {header_content}; }}\n"
        ));
        if let Some(f) = plain_footer {
            css.push_str(&format!(
                "    @bottom-left {{ content: {}; font-size: 9pt; color: #555; }}\n",
                escape_css_string(f)
            ));
        }
        css.push_str(
            "    @bottom-right { content: counter(page); font-size: 9pt; color: #555; }\n",
        );
        if tlp_color.is_none() {
            css.push_str("    @bottom-center { content: none; }\n");
        }
        css.push_str("  }\n");
    }
    let mut body_decls = String::from("background: #fff; color: #000;");
    let mut font_parts = Vec::new();
    if let Some(ff) = standalone
        .font_family
        .as_deref()
        .and_then(sanitize_css_font_family)
    {
        font_parts.push(ff);
    }
    if let Some(ea) = standalone
        .east_asian_font
        .as_deref()
        .and_then(sanitize_css_font_family)
    {
        font_parts.push(ea);
    }
    if !font_parts.is_empty() {
        body_decls.push_str(&format!(" font-family: {};", font_parts.join(", ")));
    }
    if let Some(fs) = standalone
        .font_size
        .as_deref()
        .and_then(|s| sanitize_css_length_or_number(s, false))
    {
        body_decls.push_str(&format!(" font-size: {fs};"));
    }
    if let Some(lh) = standalone
        .line_height
        .as_deref()
        .and_then(|s| sanitize_css_length_or_number(s, true))
    {
        body_decls.push_str(&format!(" line-height: {lh};"));
    }
    css.push_str(&format!("  body {{ {body_decls} }}\n"));
    css.push_str("  .sorane-skip-link { display: none; }\n");
    css.push_str("  .sorane-document { max-inline-size: none; padding: 0; margin: 0; }\n");
    if let Some(cols) = standalone.columns.filter(|n| (2..=6).contains(n)) {
        if standalone.column_separator {
            css.push_str(&format!(
                "  .sorane-document {{ column-count: {cols}; column-gap: 8mm; column-rule: 0.5pt solid #888; }}\n"
            ));
        } else {
            css.push_str(&format!(
                "  .sorane-document {{ column-count: {cols}; column-gap: 8mm; }}\n"
            ));
        }
        css.push_str("  .sorane-document > h1, .sorane-titlepage { column-span: all; }\n");
    }
    css.push_str("  h1 { string-set: doc-title content(text); }\n");
    css.push_str("  h1, h2, h3, h4, h5, h6 { break-after: avoid; page-break-after: avoid; }\n");
    css.push_str("  p, li { orphans: 3; widows: 3; }\n");
    let indent_val = standalone
        .indent_paragraphs
        .as_deref()
        .and_then(|s| sanitize_css_length_or_number(s, false));
    let hanging_val = standalone
        .hanging_indent
        .as_deref()
        .and_then(|s| sanitize_css_length_or_number(s, false));
    if let Some(ref ind) = indent_val {
        css.push_str(&format!("  p {{ text-indent: {ind}; }}\n"));
        css.push_str(
            "  .sorane-titlepage p, blockquote p, li p, td p, th p, figcaption p { text-indent: 0; }\n",
        );
    }
    if let Some(ref hang) = hanging_val {
        if indent_val.is_none() {
            css.push_str(&format!(
                "  p {{ padding-inline-start: {hang}; text-indent: -{hang}; }}\n"
            ));
            css.push_str(
                "  .sorane-titlepage p, td p, th p, figcaption p { padding-inline-start: 0; text-indent: 0; }\n",
            );
        } else {
            css.push_str(&format!(
                "  .sorane-bibliography li, .sorane-hanging {{ padding-inline-start: {hang}; text-indent: -{hang}; }}\n"
            ));
        }
    }
    css.push_str("  figure, pre, blockquote, table, aside.callout, details.callout, .sorane-link-card, .sorane-card, .sorane-code-block, .sorane-tab-panel, .sorane-columns { break-inside: avoid; page-break-inside: avoid; }\n");
    css.push_str("  .sorane-requirement, .sorane-policy-card, .sorane-finding-summary, .sorane-ioc, .sorane-timeline, .spec-preview { break-inside: avoid; page-break-inside: avoid; }\n");
    css.push_str("  thead { display: table-header-group; }\n");
    css.push_str(
        "  .sorane-page-landscape table { break-inside: auto; page-break-inside: auto; }\n",
    );
    css.push_str("  tr, img { break-inside: avoid; page-break-inside: avoid; }\n");
    if standalone.print_link_urls {
        css.push_str("  a[href^=\"http\"]:not(.sorane-link-card)::after { content: \" (\" attr(href) \")\"; font-size: 85%; color: #444; word-break: break-all; }\n");
    }
    if standalone.paged_footnotes_css || has_inline_footnotes {
        css.push_str("  .footnote { float: footnote; font-size: 85%; line-height: 1.45; }\n");
        css.push_str("  ::footnote-call { content: counter(footnote); font-size: 75%; vertical-align: super; line-height: none; }\n");
        css.push_str(
            "  ::footnote-marker { content: counter(footnote) \". \"; font-size: 85%; }\n",
        );
    }
    if standalone.target_counter_pages {
        css.push_str("  .table-of-contents a::after, nav[role=\"doc-toc\"] a::after { content: leader('.') target-counter(attr(href url), page); }\n");
        let xref_fmt = if lang.to_ascii_lowercase().starts_with("ja") {
            "\"（p.\" target-counter(attr(href url), page) \"）\""
        } else {
            "\" (p. \" target-counter(attr(href url), page) \")\""
        };
        css.push_str(&format!(
            "  a.sorane-xref::after, a.sorane-entity-ref::after, a[href^=\"#sec:\"]::after, a[href^=\"#event-\"]::after {{ content: {xref_fmt}; font-size: 90%; }}\n"
        ));
    }
    css.push_str("  .sorane-tabs { display: block; border: 0; }\n");
    css.push_str("  .sorane-tab-label { display: none; }\n");
    css.push_str("  .sorane-tab-panel { display: block; border: 1px solid var(--sorane-rule); border-radius: var(--sorane-radius); margin-block-end: .65rem; }\n");
    css.push_str("  .sorane-tab-print-title { display: block; }\n");
    css.push_str("}\n");
    css
}

/// Options for [`render_standalone`] and [`standalone_html_from_document`].
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StandaloneOptions {
    /// Override `<title>` (defaults to front matter `title`, first heading, or `"Document"`).
    pub title: Option<String>,
    /// Override `<html lang="...">` (defaults to front matter `lang` or auto-detected `"ja"` / `"en"`).
    pub lang: Option<String>,
    /// Include `@media print` pagination rules in the embedded stylesheet.
    #[serde(default = "default_true")]
    pub print_styles: bool,
    /// Embed Schema.org and active `json-ld` `<script type="application/ld+json">` metadata in `<head>`.
    #[serde(default = "default_true")]
    pub embed_json_ld: bool,
    /// Optional CSS `@page` size (e.g. `"A4"`, `"JIS-B5"`, `"A4 landscape"`).
    pub page_size: Option<String>,
    /// Optional CSS `@page` margin (e.g. `"18mm 16mm"`).
    pub page_margin: Option<String>,
    /// Horizontal (default) or vertical Japanese writing mode (`html.sorane-vertical`).
    pub writing_mode: WritingMode,
    /// Emit `@page :left` / `@page :right` running header and folio rules for spread layouts.
    pub spread: bool,
    /// Append external link URLs in print CSS (`a[href^="http"]::after`).
    #[serde(default = "default_true")]
    pub print_link_urls: bool,
    /// Emit CSS Paged Media `target-counter(attr(href url), page)` page numbers for TOC and `.sorane-xref`.
    pub target_counter_pages: bool,
    /// Include `STANDALONE_LAYOUT_CSS` (`body` / `.sorane-document` defaults). Disable for Vivliostyle themes.
    #[serde(default = "default_true")]
    pub layout_styles: bool,
    /// Embed `BASE_CSS` inline inside `<style>`. Disable when linking an external `sorane-mark.css`.
    #[serde(default = "default_true")]
    pub embed_base_css: bool,
    /// Wrap embedded `BASE_CSS` in `@layer sorane-base { ... }` so external typesetting themes override cleanly.
    pub css_layer: bool,
    /// External stylesheet URLs emitted as `<link rel="stylesheet" href="...">` in `<head>`.
    pub stylesheets: Vec<String>,
    /// Prepend a `<section class="sorane-titlepage" role="doc-titlepage">` built from front matter metadata.
    pub include_title_page: bool,
    /// Always emit CSS Paged Media `@footnote` / `float: footnote` rules even if no inline footnotes are detected.
    pub paged_footnotes_css: bool,
    /// Multi-column layout count (`2..=6` emits `column-count` on `.sorane-document` in `@media print`).
    pub columns: Option<u8>,
    /// Emit `column-rule: 0.5pt solid #888;` when `columns >= 2`.
    pub column_separator: bool,
    /// Custom running header text for `@top-left` (and `@top-right` in spread mode).
    pub header: Option<String>,
    /// Custom running footer text (supports `{page}` / `{pages}` placeholders, or plain text with page counter).
    pub footer: Option<String>,
    /// Page watermark text rendered as a Base64 Data URI SVG on `@page` `background-image`.
    pub watermark: Option<String>,
    /// Sensitivity / classification label (`機密区分` / `sensitivity` / `tlp`).
    pub classification: Option<String>,
    /// Primary body font family (`font` / `font_family`).
    pub font_family: Option<String>,
    /// East Asian / CJK fallback font family (`east_asian_font`).
    pub east_asian_font: Option<String>,
    /// Base body font size (e.g. `"10.5pt"`).
    pub font_size: Option<String>,
    /// Body line height / line pitch (e.g. `"1.65"` or `"18pt"`).
    pub line_height: Option<String>,
    /// Optional page grid preset or label (`page_grid`).
    pub page_grid: Option<String>,
    /// Optional Japanese composition profile.
    pub typesetting: Option<crate::typesetting::Settings>,
    /// Paragraph first-line indentation (`indent_paragraphs`, e.g. `"1em"`).
    pub indent_paragraphs: Option<String>,
    /// Paragraph hanging indentation (`hanging_indent`, e.g. `"1.5em"`).
    pub hanging_indent: Option<String>,
    /// Assign `.sorane-titlepage` to a dedicated `@page cover` with TLP markings when configured.
    pub cover_page: bool,
    /// Optional design system preset identifier (`design_system`).
    pub design_system: Option<String>,
}

impl Default for StandaloneOptions {
    fn default() -> Self {
        Self {
            title: None,
            lang: None,
            print_styles: true,
            embed_json_ld: true,
            page_size: None,
            page_margin: None,
            writing_mode: WritingMode::Horizontal,
            spread: false,
            print_link_urls: true,
            target_counter_pages: false,
            layout_styles: true,
            embed_base_css: true,
            css_layer: false,
            stylesheets: Vec::new(),
            include_title_page: false,
            paged_footnotes_css: false,
            columns: None,
            column_separator: false,
            header: None,
            footer: None,
            watermark: None,
            classification: None,
            font_family: None,
            east_asian_font: None,
            font_size: None,
            line_height: None,
            page_grid: None,
            typesetting: None,
            indent_paragraphs: None,
            hanging_indent: None,
            cover_page: false,
            design_system: None,
        }
    }
}

pub(crate) fn extract_string_from_metadata(metadata: &Metadata, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = metadata
            .values
            .get(*key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(val.to_owned());
        }
    }
    None
}

fn extract_nested_page_obj(
    metadata: &Metadata,
) -> Option<&serde_json::Map<String, serde_json::Value>> {
    metadata.values.get("page").and_then(|v| v.as_object())
}

fn extract_str_from_value(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn extract_bool_from_keys(metadata: &Metadata, keys: &[&str]) -> Option<bool> {
    for key in keys {
        if let Some(val) = metadata.values.get(*key).and_then(|v| v.as_bool()) {
            return Some(val);
        }
    }
    None
}

pub(crate) fn extract_page_size_from_metadata(metadata: &Metadata) -> Option<String> {
    let page_obj = extract_nested_page_obj(metadata);
    let base = extract_string_from_metadata(metadata, &["size", "paper", "page"]).or_else(|| {
        page_obj.and_then(|obj| {
            ["size", "paper"]
                .iter()
                .find_map(|k| obj.get(*k).and_then(extract_str_from_value))
        })
    });
    let orientation = extract_string_from_metadata(metadata, &["orientation"]).or_else(|| {
        page_obj.and_then(|obj| obj.get("orientation").and_then(extract_str_from_value))
    });
    let orient_lower = orientation
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());
    let combined = match (base, orient_lower.as_deref()) {
        (Some(base), Some(orient @ ("landscape" | "portrait")))
            if !base.to_ascii_lowercase().contains("landscape")
                && !base.to_ascii_lowercase().contains("portrait") =>
        {
            format!("{base} {orient}")
        }
        (Some(base), _) => base,
        (None, Some(orient @ ("landscape" | "portrait"))) => orient.to_owned(),
        (None, _) => return None,
    };
    sanitize_css_page_value(&combined)
}

fn extract_margin_value(value: &serde_json::Value) -> Option<String> {
    if let Some(s) = value.as_str()
        && let Some(clean) = sanitize_css_page_value(s)
    {
        return Some(clean);
    }
    if let Some(obj) = value.as_object() {
        let pick = |side: &str, fallback: &str| -> Option<String> {
            match obj.get(side) {
                Some(v) => v.as_str().and_then(sanitize_css_page_value),
                None => Some(fallback.to_owned()),
            }
        };
        let has_any = ["top", "right", "bottom", "left"]
            .iter()
            .any(|side| obj.contains_key(*side));
        if has_any
            && let (Some(t), Some(r), Some(b), Some(l)) = (
                pick("top", "18mm"),
                pick("right", "16mm"),
                pick("bottom", "18mm"),
                pick("left", "16mm"),
            )
        {
            let combined = format!("{t} {r} {b} {l}");
            return sanitize_css_page_value(&combined);
        }
    }
    None
}

pub(crate) fn extract_page_margin_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["margins", "margin"] {
        if let Some(value) = metadata.values.get(key)
            && let Some(clean) = extract_margin_value(value)
        {
            return Some(clean);
        }
    }
    let page_obj = extract_nested_page_obj(metadata);
    if let Some(obj) = page_obj {
        for key in ["margins", "margin"] {
            if let Some(value) = obj.get(key)
                && let Some(clean) = extract_margin_value(value)
            {
                return Some(clean);
            }
        }
    }
    let pick_split = |keys: &[&str], nested_key: &str| -> Option<String> {
        for key in keys {
            if let Some(v) = metadata.values.get(*key).and_then(|v| v.as_str())
                && let Some(clean) = sanitize_css_page_value(v)
            {
                return Some(clean);
            }
        }
        page_obj
            .and_then(|obj| obj.get(nested_key))
            .and_then(|v| v.as_str())
            .and_then(sanitize_css_page_value)
    };
    let t = pick_split(&["margin_top", "margin-top"], "margin_top");
    let r = pick_split(&["margin_right", "margin-right"], "margin_right");
    let b = pick_split(&["margin_bottom", "margin-bottom"], "margin_bottom");
    let l = pick_split(&["margin_left", "margin-left"], "margin_left");
    if t.is_some() || r.is_some() || b.is_some() || l.is_some() {
        let combined = format!(
            "{} {} {} {}",
            t.as_deref().unwrap_or("18mm"),
            r.as_deref().unwrap_or("16mm"),
            b.as_deref().unwrap_or("18mm"),
            l.as_deref().unwrap_or("16mm"),
        );
        return sanitize_css_page_value(&combined);
    }
    None
}

fn parse_column_count_value(value: &serde_json::Value) -> Option<u8> {
    let raw = if let Some(n) = value.as_u64() {
        u8::try_from(n).ok()?
    } else if let Some(s) = value.as_str() {
        s.trim().parse::<u8>().ok()?
    } else {
        let obj = value.as_object()?;
        return obj.get("count").and_then(parse_column_count_value);
    };
    (1..=6).contains(&raw).then_some(raw)
}

pub(crate) fn extract_columns_from_metadata(metadata: &Metadata) -> Option<u8> {
    metadata
        .values
        .get("columns")
        .and_then(parse_column_count_value)
        .or_else(|| {
            extract_nested_page_obj(metadata)
                .and_then(|obj| obj.get("columns"))
                .and_then(parse_column_count_value)
        })
}

pub(crate) fn extract_column_separator_from_metadata(metadata: &Metadata) -> Option<bool> {
    if let Some(b) = extract_bool_from_keys(
        metadata,
        &[
            "column_separator",
            "column-separator",
            "column_rule",
            "column-rule",
        ],
    ) {
        return Some(b);
    }
    if let Some(obj) = extract_nested_page_obj(metadata) {
        for key in [
            "column_separator",
            "column-separator",
            "column_rule",
            "column-rule",
        ] {
            if let Some(b) = obj.get(key).and_then(|v| v.as_bool()) {
                return Some(b);
            }
        }
    }
    if let Some(obj) = metadata.values.get("columns").and_then(|v| v.as_object()) {
        for key in ["separator", "rule"] {
            if let Some(b) = obj.get(key).and_then(|v| v.as_bool()) {
                return Some(b);
            }
        }
    }
    None
}

pub(crate) fn extract_header_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["header", "running_header"]).or_else(|| {
        extract_nested_page_obj(metadata)
            .and_then(|obj| obj.get("header"))
            .and_then(extract_str_from_value)
    })
}

pub(crate) fn extract_footer_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["footer", "running_footer"]).or_else(|| {
        extract_nested_page_obj(metadata)
            .and_then(|obj| obj.get("footer"))
            .and_then(extract_str_from_value)
    })
}

pub(crate) fn extract_watermark_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["watermark"]).or_else(|| {
        extract_nested_page_obj(metadata)
            .and_then(|obj| obj.get("watermark"))
            .and_then(extract_str_from_value)
    })
}

fn tlp_color(label: &str) -> Option<&'static str> {
    match label {
        "TLP:RED" => Some("#ff2b2b"),
        "TLP:AMBER" | "TLP:AMBER+STRICT" => Some("#ffc000"),
        "TLP:GREEN" => Some("#33ff00"),
        "TLP:CLEAR" => Some("#fff"),
        _ => None,
    }
}

pub(crate) fn extract_classification_from_metadata(metadata: &Metadata) -> Option<String> {
    if let Some(val) = extract_string_from_metadata(
        metadata,
        &[
            "機密区分",
            "sensitivity",
            "classification",
            "confidentiality",
            "security_classification",
        ],
    ) {
        return Some(val);
    }
    if let Some(tlp) = extract_string_from_metadata(metadata, &["tlp"]) {
        let upper = tlp.to_ascii_uppercase();
        let label = if upper.starts_with("TLP:") {
            upper
        } else {
            format!("TLP:{upper}")
        };
        if tlp_color(&label).is_some()
            && let Some(restrictions) =
                extract_string_from_metadata(metadata, &["tlp_restrictions"])
        {
            return Some(format!("{label} — {restrictions}"));
        }
        return Some(label);
    }
    None
}

pub(crate) fn extract_spread_from_metadata(metadata: &Metadata) -> Option<bool> {
    extract_bool_from_keys(
        metadata,
        &[
            "even_and_odd_headers",
            "even-and-odd-headers",
            "spread",
            "facing_pages",
            "different_odd_and_even",
        ],
    )
}

pub(crate) fn extract_writing_mode_from_metadata(metadata: &Metadata) -> Option<WritingMode> {
    let raw = extract_string_from_metadata(
        metadata,
        &[
            "writing_mode",
            "writing-mode",
            "direction",
            "text_direction",
        ],
    )?;
    match raw.to_ascii_lowercase().as_str() {
        "vertical" | "vertical-rl" | "tategaki" | "rl" | "tb-rl" => Some(WritingMode::Vertical),
        "horizontal" | "horizontal-tb" | "yokogaki" | "lr" | "lr-tb" => {
            Some(WritingMode::Horizontal)
        }
        _ => None,
    }
}

fn format_json_number(n: f64) -> Option<String> {
    if !n.is_finite() || n <= 0.0 {
        return None;
    }
    if (n - n.round()).abs() < 1e-6 {
        Some(format!("{}", n.round() as i64))
    } else {
        let s = format!("{n:.3}");
        Some(s.trim_end_matches('0').trim_end_matches('.').to_owned())
    }
}

fn extract_pitch_value(value: &serde_json::Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return sanitize_css_length_or_number(s, true);
    }
    if let Some(n) = value.as_f64() {
        let num = format_json_number(n)?;
        if n >= 6.0 {
            return Some(format!("{num}pt"));
        }
        return Some(num);
    }
    None
}

fn extract_indent_value(value: &serde_json::Value, default_em: &str) -> Option<String> {
    match value {
        serde_json::Value::Bool(true) => Some(default_em.to_owned()),
        serde_json::Value::Bool(false) => None,
        serde_json::Value::String(s) => sanitize_css_length_or_number(s, false),
        serde_json::Value::Number(n) => {
            let num = format_json_number(n.as_f64()?)?;
            Some(format!("{num}em"))
        }
        _ => None,
    }
}

pub(crate) fn extract_design_system_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["design_system", "design-system"])
        .and_then(|s| sanitize_design_system(&s))
}

pub(crate) fn extract_font_family_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["font_family", "font-family", "font"])
        .and_then(|s| sanitize_css_font_family(&s))
}

pub(crate) fn extract_east_asian_font_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(
        metadata,
        &["east_asian_font", "east-asian-font", "cjk_font"],
    )
    .and_then(|s| sanitize_css_font_family(&s))
}

pub(crate) fn extract_font_size_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["font_size", "font-size"] {
        if let Some(val) = metadata.values.get(key) {
            if let Some(s) = val.as_str()
                && let Some(clean) = sanitize_css_length_or_number(s, false)
            {
                return Some(clean);
            }
            if let Some(n) = val.as_f64()
                && let Some(num) = format_json_number(n)
            {
                return Some(format!("{num}pt"));
            }
        }
    }
    None
}

pub(crate) fn extract_page_grid_from_metadata(
    metadata: &Metadata,
) -> Option<(String, Option<String>)> {
    for key in ["page_grid", "page-grid"] {
        let Some(val) = metadata.values.get(key) else {
            continue;
        };
        match val {
            serde_json::Value::Bool(true) => return Some(("lines".to_owned(), None)),
            serde_json::Value::String(s) => {
                if let Some(label) = sanitize_page_grid_label(s) {
                    return Some((label, None));
                }
            }
            serde_json::Value::Object(obj) => {
                let pitch = obj.get("line_pitch").and_then(extract_pitch_value);
                let chars = obj
                    .get("chars_per_line")
                    .and_then(|v| v.as_u64())
                    .filter(|&n| n > 0 && n <= 200);
                let lines = obj
                    .get("lines_per_page")
                    .and_then(|v| v.as_u64())
                    .filter(|&n| n > 0 && n <= 200);
                let grid_type = obj
                    .get("type")
                    .and_then(|v| v.as_str())
                    .and_then(sanitize_page_grid_label);
                let label = match (chars, lines, grid_type) {
                    (Some(c), Some(l), _) => format!("{c}x{l}"),
                    (_, _, Some(t)) => t,
                    _ => "lines".to_owned(),
                };
                return Some((label, pitch));
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn extract_line_height_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["page_line_pitch", "page-line-pitch", "line_pitch"] {
        if let Some(val) = metadata.values.get(key)
            && let Some(clean) = extract_pitch_value(val)
        {
            return Some(clean);
        }
    }
    for key in ["line_height", "line-height"] {
        if let Some(val) = metadata.values.get(key) {
            if let Some(s) = val.as_str()
                && let Some(clean) = sanitize_css_length_or_number(s, true)
            {
                return Some(clean);
            }
            if let Some(n) = val.as_f64()
                && let Some(num) = format_json_number(n)
            {
                return Some(num);
            }
        }
    }
    if let Some(page_obj) = extract_nested_page_obj(metadata)
        && let Some(val) = page_obj.get("line_pitch")
        && let Some(clean) = extract_pitch_value(val)
    {
        return Some(clean);
    }
    if let Some((_, pitch)) = extract_page_grid_from_metadata(metadata) {
        return pitch.or_else(|| Some("1.75".to_owned()));
    }
    None
}

pub(crate) fn extract_indent_paragraphs_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["indent_paragraphs", "indent-paragraphs"] {
        if let Some(val) = metadata.values.get(key)
            && let Some(clean) = extract_indent_value(val, "1em")
        {
            return Some(clean);
        }
    }
    None
}

pub(crate) fn extract_hanging_indent_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["hanging_indent", "hanging-indent"] {
        if let Some(val) = metadata.values.get(key)
            && let Some(clean) = extract_indent_value(val, "1.5em")
        {
            return Some(clean);
        }
    }
    None
}

pub(crate) fn extract_cover_from_metadata(metadata: &Metadata) -> Option<bool> {
    let val = metadata.values.get("cover")?;
    match val {
        serde_json::Value::Bool(b) => Some(*b),
        serde_json::Value::Object(obj) => {
            Some(obj.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true))
        }
        _ => None,
    }
}

impl StandaloneOptions {
    /// Build [`StandaloneOptions`] initialized from front matter [`Metadata`].
    pub fn from_metadata(metadata: &Metadata) -> Self {
        let mut options = Self::default();
        options.apply_metadata(metadata);
        options
    }

    /// Populate unset or default fields from document front matter [`Metadata`].
    ///
    /// Explicit values already set on `self` take precedence over front matter.
    pub fn apply_metadata(&mut self, metadata: &Metadata) {
        if self.title.is_none() {
            self.title = extract_string_from_metadata(metadata, &["title"]);
        }
        if self.lang.is_none() {
            self.lang = extract_string_from_metadata(metadata, &["lang"]);
        }
        if self.page_size.is_none() {
            self.page_size = extract_page_size_from_metadata(metadata);
        }
        if self.page_margin.is_none() {
            self.page_margin = extract_page_margin_from_metadata(metadata);
        }
        if self.writing_mode == WritingMode::Horizontal
            && let Some(mode) = extract_writing_mode_from_metadata(metadata)
        {
            self.writing_mode = mode;
        }
        if self.columns.is_none() {
            self.columns = extract_columns_from_metadata(metadata);
        }
        if !self.column_separator
            && let Some(sep) = extract_column_separator_from_metadata(metadata)
        {
            self.column_separator = sep;
        }
        if self.header.is_none() {
            self.header = extract_header_from_metadata(metadata);
        }
        if self.footer.is_none() {
            self.footer = extract_footer_from_metadata(metadata);
        }
        if self.watermark.is_none() {
            self.watermark = extract_watermark_from_metadata(metadata);
        }
        if self.classification.is_none() {
            self.classification = extract_classification_from_metadata(metadata);
        }
        if !self.spread
            && let Some(spread) = extract_spread_from_metadata(metadata)
        {
            self.spread = spread;
        }
        if self.design_system.is_none() {
            self.design_system = extract_design_system_from_metadata(metadata);
        }
        if self.font_family.is_none() {
            self.font_family = extract_font_family_from_metadata(metadata);
        }
        if self.east_asian_font.is_none() {
            self.east_asian_font = extract_east_asian_font_from_metadata(metadata);
        }
        if self.font_size.is_none() {
            self.font_size = extract_font_size_from_metadata(metadata);
        }
        if self.page_grid.is_none()
            && let Some((label, _)) = extract_page_grid_from_metadata(metadata)
        {
            self.page_grid = Some(label);
        }
        if self.line_height.is_none() {
            self.line_height = extract_line_height_from_metadata(metadata);
        }
        if self.indent_paragraphs.is_none() {
            self.indent_paragraphs = extract_indent_paragraphs_from_metadata(metadata);
        }
        if self.hanging_indent.is_none() {
            self.hanging_indent = extract_hanging_indent_from_metadata(metadata);
        }
        if !self.cover_page && extract_cover_from_metadata(metadata) == Some(true) {
            self.include_title_page = true;
            self.cover_page = true;
        }
        if self.typesetting.is_none() {
            self.typesetting = crate::typesetting::Settings::from_metadata(metadata)
                .ok()
                .flatten();
        }
        self.apply_design_system_defaults();
    }

    fn apply_design_system_defaults(&mut self) {
        let Some(ds) = self.design_system.as_deref() else {
            return;
        };
        let lower = ds.to_ascii_lowercase();
        let (margin, fs, lh, indent) = match lower.as_str() {
            "gov" | "government" | "digital-agency" => {
                (Some("25mm 20mm"), Some("10.5pt"), Some("1.6"), None)
            }
            "academic" | "paper" => (None, Some("10pt"), Some("1.5"), Some("1em")),
            "book" | "novel" | "bunko" => (None, Some("10.5pt"), Some("1.75"), Some("1em")),
            "common" | "modern" | "minimal" => (None, Some("10.5pt"), Some("1.65"), None),
            _ => return,
        };
        if self.page_margin.is_none()
            && let Some(m) = margin
        {
            self.page_margin = Some(m.to_owned());
        }
        if self.font_size.is_none()
            && let Some(f) = fs
        {
            self.font_size = Some(f.to_owned());
        }
        if self.line_height.is_none()
            && let Some(l) = lh
        {
            self.line_height = Some(l.to_owned());
        }
        if self.indent_paragraphs.is_none()
            && self.hanging_indent.is_none()
            && let Some(i) = indent
        {
            self.indent_paragraphs = Some(i.to_owned());
        }
    }
}

/// Render a Markdown document into a complete standalone HTML5 document with embedded CSS.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{RenderOptions, StandaloneOptions, render_standalone};
///
/// let html = render_standalone(
///     "# Release Notes\n\nBody text.\n",
///     &RenderOptions::default(),
///     None,
///     &StandaloneOptions::default(),
/// )?;
/// assert!(html.starts_with("<!DOCTYPE html>"));
/// assert!(html.contains("<title>Release Notes</title>"));
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn render_standalone(
    source: &str,
    options: &RenderOptions,
    theme: Option<&Theme>,
    standalone: &StandaloneOptions,
) -> Result<String, MetadataError> {
    Renderer::with_options(options)
        .theme_opt(theme)
        .render_standalone(source, standalone)
}

/// Wrap an already rendered [`Document`] (and optional [`ThemeStylesheet`]) into a standalone HTML5 page.
pub fn standalone_html_from_document(
    document: &Document,
    stylesheet: Option<&ThemeStylesheet>,
    standalone: &StandaloneOptions,
) -> String {
    standalone_html_parts(
        &document.html,
        document.metadata.as_ref(),
        &document.headings,
        &document.fences,
        stylesheet.map(|s| s.css.as_str()),
        standalone,
    )
}

pub(crate) fn standalone_html_parts(
    html: &str,
    metadata: Option<&Metadata>,
    headings: &[Heading],
    fences: &[crate::Fence],
    theme_css: Option<&str>,
    standalone: &StandaloneOptions,
) -> String {
    let mut settings = standalone.typesetting.or_else(|| {
        metadata.and_then(|m| {
            crate::typesetting::Settings::from_metadata(m)
                .ok()
                .flatten()
        })
    });
    if let Some(s) = &mut settings
        && s.writing_mode.is_none()
    {
        s.writing_mode = if standalone.writing_mode == WritingMode::Vertical {
            Some(WritingMode::Vertical)
        } else {
            metadata.and_then(extract_writing_mode_from_metadata)
        };
    }
    let explicit_title = standalone
        .title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            metadata
                .and_then(|m| m.values.get("title"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        });
    let has_explicit_title = explicit_title.is_some();
    let title = explicit_title
        .or_else(|| {
            headings
                .first()
                .map(|h| h.text.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("Document");

    let lang = standalone
        .lang
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            metadata
                .and_then(|m| m.values.get("lang"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| {
            if crate::util::has_japanese(title) || crate::util::has_japanese(html) {
                "ja"
            } else {
                "en"
            }
        });

    let body_override = theme_css.and_then(|css_text| {
        if let Some((light_part, dark_part)) =
            css_text.split_once("@media (prefers-color-scheme: dark)")
        {
            let mut css = String::new();
            let light_decls = body_color_decls(light_part);
            if light_decls.is_empty() {
                css.push_str("body { color-scheme: light dark; }\n");
            } else {
                css.push_str("body { color-scheme: light dark; ");
                css.push_str(&light_decls);
                css.push_str("}\n");
            }
            let dark_decls = body_color_decls(dark_part);
            if !dark_decls.is_empty() {
                css.push_str("@media (prefers-color-scheme: dark) {\n  html:not([data-theme=\"light\"]) body:not([data-theme=\"light\"]) { ");
                css.push_str(&dark_decls);
                css.push_str("}\n}\n");
                css.push_str("html[data-theme=\"dark\"] body:not([data-theme=\"light\"]), body[data-theme=\"dark\"] { ");
                css.push_str(&dark_decls);
                css.push_str("}\n");
            }
            Some(css)
        } else {
            let decls = body_color_decls(css_text);
            (!decls.is_empty()).then(|| format!("body {{ {decls}}}\n"))
        }
    });

    let effective_classification = standalone
        .classification
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| metadata.and_then(extract_classification_from_metadata));

    let has_inline_footnotes = html.contains("class=\"footnote\"");
    let mut print_css = if standalone.print_styles {
        let print_options = StandaloneOptions {
            classification: effective_classification.clone(),
            ..standalone.clone()
        };
        build_paged_media_css(&print_options, lang, has_inline_footnotes)
    } else {
        String::new()
    };
    if standalone.print_styles {
        print_css.push_str(include_str!("../assets/sorane-mark-stix-print.css"));
        let section_css = build_section_paged_media_css(html);
        if !section_css.is_empty() {
            print_css.push_str(&section_css);
        }
    }

    let effective_design_system = standalone
        .design_system
        .as_deref()
        .and_then(sanitize_design_system)
        .or_else(|| metadata.and_then(extract_design_system_from_metadata));
    let effective_page_grid = standalone
        .page_grid
        .as_deref()
        .and_then(sanitize_page_grid_label)
        .or_else(|| {
            metadata
                .and_then(extract_page_grid_from_metadata)
                .map(|(l, _)| l)
        });

    let mut css = String::with_capacity(
        if standalone.embed_base_css {
            BASE_CSS.len() + 32
        } else {
            0
        } + if standalone.layout_styles {
            STANDALONE_LAYOUT_CSS.len()
        } else {
            0
        } + print_css.len()
            + theme_css.map_or(0, str::len)
            + body_override.as_ref().map_or(0, String::len)
            + 16,
    );
    if standalone.embed_base_css {
        if standalone.css_layer {
            css.push_str("@layer sorane-base {\n");
            css.push_str(BASE_CSS);
            if !css.ends_with('\n') {
                css.push('\n');
            }
            css.push_str("}\n");
        } else {
            css.push_str(BASE_CSS);
            if !css.ends_with('\n') {
                css.push('\n');
            }
        }
    }
    if standalone.layout_styles {
        css.push_str(STANDALONE_LAYOUT_CSS);
    }
    let mut grid_css = String::new();
    if let Some((chars, lines)) = effective_page_grid
        .as_deref()
        .and_then(|v| v.split_once('x'))
        && let (Ok(c), Ok(l)) = (chars.parse::<u16>(), lines.parse::<u16>())
        && (1..=200).contains(&c)
        && (1..=200).contains(&l)
    {
        grid_css.push_str(&format!(
            "body {{ --sorane-characters-per-line: {c}; --sorane-lines-per-column: {l}; }}\n"
        ));
    }
    if settings.is_none() {
        css.push_str(&grid_css);
    }
    if let Some(theme_css) = theme_css {
        // Escape </style sequences so caller-provided CSS cannot close the enclosing <style> element.
        let bytes = theme_css.as_bytes();
        let mut cursor = 0;
        while let Some(rel) = bytes[cursor..]
            .windows(7)
            .position(|window| window.eq_ignore_ascii_case(b"</style"))
        {
            let hit = cursor + rel;
            css.push_str(&theme_css[cursor..hit]);
            css.push_str("\\3c ");
            cursor = hit + 1;
        }
        css.push_str(&theme_css[cursor..]);
        if !css.ends_with('\n') {
            css.push('\n');
        }
    }
    if standalone.layout_styles
        && let Some(body_css) = body_override
    {
        css.push_str(&body_css);
    }
    if !print_css.is_empty() {
        css.push_str(&print_css);
    }

    if let Some(s) = settings {
        css.push_str(&s.css());
        if standalone.print_styles {
            for (key, value) in [
                ("size", &standalone.page_size),
                ("margin", &standalone.page_margin),
            ] {
                if let Some(value) = value.as_deref().and_then(sanitize_css_page_value) {
                    css.push_str(&format!("@page {{ {key}: {value}; }}\n"));
                }
            }
            for (key, value, number) in [
                ("font-size", &standalone.font_size, false),
                ("line-height", &standalone.line_height, true),
            ] {
                if let Some(value) = value
                    .as_deref()
                    .and_then(|s| sanitize_css_length_or_number(s, number))
                {
                    css.push_str(&format!("body {{ {key}: {value}; }}\n"));
                }
            }
        }
    }
    if settings.is_some() {
        css.push_str(&grid_css);
    }
    let json_ld_scripts = if standalone.embed_json_ld {
        crate::json_ld_embed::build_standalone_json_ld_scripts(
            title,
            lang,
            metadata,
            headings,
            fences,
            has_explicit_title,
        )
    } else {
        String::new()
    };

    let mut meta_tags = format!(
        "<meta name=\"dcterms.language\" content=\"{}\">\n",
        escape(lang)
    );
    if let Some(s) = settings {
        meta_tags.push_str(&format!(
            "<meta name=\"sorane.typesetting\" content=\"{}\">\n",
            s.profile.name()
        ));
    }
    if let Some(ref classif) = effective_classification {
        meta_tags.push_str(&format!(
            "<meta name=\"sorane.classification\" content=\"{}\">\n",
            escape(classif)
        ));
    }
    if let Some(ref ds) = effective_design_system {
        meta_tags.push_str(&format!(
            "<meta name=\"sorane.design-system\" content=\"{}\">\n",
            escape(ds)
        ));
    }
    if let Some(ref grid) = effective_page_grid {
        meta_tags.push_str(&format!(
            "<meta name=\"sorane.page-grid\" content=\"{}\">\n",
            escape(grid)
        ));
    }
    if let Some(meta) = metadata {
        for (src_key, meta_name) in [
            ("description", "description"),
            ("summary", "description"),
            ("author", "author"),
            ("date", "dcterms.issued"),
            ("issued", "dcterms.issued"),
            ("updated", "dcterms.modified"),
            ("modified", "dcterms.modified"),
        ] {
            if let Some(val) = meta
                .values
                .get(src_key)
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let marker = format!("name=\"{meta_name}\"");
                if !meta_tags.contains(&marker) {
                    meta_tags.push_str(&format!(
                        "<meta name=\"{meta_name}\" content=\"{}\">\n",
                        escape(val)
                    ));
                }
            }
        }
    }
    let mut link_tags = String::new();
    for href in &standalone.stylesheets {
        let trimmed = href.trim();
        if !trimmed.is_empty() && crate::inline::safe_url(trimmed, false) {
            link_tags.push_str(&format!(
                "<link rel=\"stylesheet\" href=\"{}\">\n",
                escape(trimmed)
            ));
        }
    }
    let style_block = if css.is_empty() {
        String::new()
    } else {
        format!("<style>\n{css}</style>\n")
    };
    let html_class = match settings.map_or(standalone.writing_mode, |s| s.mode()) {
        WritingMode::Horizontal => "",
        WritingMode::Vertical => " class=\"sorane-vertical\"",
    };
    let title_page_html = if standalone.include_title_page || standalone.cover_page {
        build_title_page_html(title, metadata, effective_classification.as_deref())
    } else {
        String::new()
    };
    let main_ds_attr = effective_design_system
        .as_deref()
        .map(|ds| format!(" data-design-system=\"{}\"", escape(ds)))
        .unwrap_or_default();
    let skip_label = if lang.to_ascii_lowercase().starts_with("ja") {
        "本文へスキップ"
    } else {
        "Skip to main content"
    };

    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\"{html_class}>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n{}<title>{}</title>\n{}{}{}</head>\n<body>\n<a class=\"sorane-skip-link\" href=\"#sorane-main-content\">{}</a>\n<main class=\"sorane-document\"{main_ds_attr}>\n<div id=\"sorane-main-content\" tabindex=\"-1\"></div>\n{}{}</main>\n</body>\n</html>\n",
        escape(lang),
        meta_tags,
        escape(title),
        json_ld_scripts,
        link_tags,
        style_block,
        skip_label,
        title_page_html,
        html
    )
}

fn build_title_page_html(
    title: &str,
    metadata: Option<&Metadata>,
    classification: Option<&str>,
) -> String {
    let cover_obj = metadata
        .and_then(|m| m.values.get("cover"))
        .and_then(|v| v.as_object());
    let cover_str = |key: &str| -> Option<&str> {
        cover_obj
            .and_then(|obj| obj.get(key))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let effective_title = cover_str("title").unwrap_or(title);
    let mut out = String::from("<section class=\"sorane-titlepage\" role=\"doc-titlepage\">\n");
    if let Some(classif) = classification {
        out.push_str(&format!(
            "<p class=\"sorane-titlepage-classification\">{}</p>\n",
            escape(classif)
        ));
    }
    if let Some(badge) = cover_str("badge") {
        out.push_str(&format!(
            "<p class=\"sorane-titlepage-badge\">{}</p>\n",
            escape(badge)
        ));
    }
    out.push_str(&format!("<h1>{}</h1>\n", escape(effective_title)));
    let subtitle = cover_str("subtitle").or_else(|| {
        metadata
            .and_then(|m| m.values.get("subtitle"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    });
    if let Some(subtitle) = subtitle {
        out.push_str(&format!(
            "<p class=\"sorane-titlepage-subtitle\">{}</p>\n",
            escape(subtitle)
        ));
    }
    let mut meta_lines = Vec::new();
    if let Some(org) = cover_str("organization") {
        meta_lines.push(format!("<p>{}</p>", escape(org)));
    }
    if let Some(author) = cover_str("author").or_else(|| {
        metadata
            .and_then(|m| m.values.get("author"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }) {
        meta_lines.push(format!("<p>{}</p>", escape(author)));
    }
    if let Some(date) = cover_str("date").or_else(|| {
        metadata.and_then(|m| {
            m.values
                .get("date")
                .or_else(|| m.values.get("issued"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
    }) {
        meta_lines.push(format!("<p>{}</p>", escape(date)));
    }
    if let Some(version) = metadata
        .and_then(|m| m.values.get("version"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        meta_lines.push(format!("<p>{}</p>", escape(version)));
    }
    if !meta_lines.is_empty() {
        out.push_str("<div class=\"sorane-titlepage-meta\">\n");
        for line in meta_lines {
            out.push_str(&line);
            out.push('\n');
        }
        out.push_str("</div>\n");
    }
    out.push_str("</section>\n");
    out
}

fn body_color_decls(theme_css: &str) -> String {
    let surface =
        extract_theme_var(theme_css, "--sm-surface").and_then(crate::theme::color_literal);
    let text = extract_theme_var(theme_css, "--sm-text").and_then(crate::theme::color_literal);
    let mut decls = String::new();
    if let Some(bg) = surface {
        decls.push_str("background: ");
        decls.push_str(&bg);
        decls.push_str("; ");
    }
    if let Some(fg) = text {
        decls.push_str("color: ");
        decls.push_str(&fg);
        decls.push_str("; ");
    }
    decls
}

fn extract_theme_var<'a>(theme_css: &'a str, name: &str) -> Option<&'a str> {
    theme_css.lines().find_map(|line| {
        let rest = line.trim().strip_prefix(name)?.trim_start();
        let value = rest.strip_prefix(':')?.trim();
        Some(value.trim_end_matches(';').trim()).filter(|v| !v.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standalone_html_parts_neutralizes_style_breakout() {
        let html = standalone_html_parts(
            "<p>ok</p>",
            None,
            &[],
            &[],
            Some("body{color:red}</style><script>alert(1)</script></STYLE >"),
            &StandaloneOptions::default(),
        );
        let lower = html.to_ascii_lowercase();
        assert_eq!(lower.matches("</style").count(), 1, "{html}");
        assert!(html.contains("\\3c /style"), "{html}");
        let after_style = lower.split_once("</style>").unwrap().1;
        assert!(!after_style.contains("<script"), "{html}");
    }
}

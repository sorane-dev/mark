// SPDX-License-Identifier: MIT OR Apache-2.0

use super::StandaloneOptions;
use super::metadata::tlp_color;
use super::standalone::STANDALONE_PRINT_CSS;
use crate::{WritingMode, inline::escape};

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

fn sanitize_css_bleed_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 24 {
        return None;
    }
    if trimmed == "0" {
        return Some("0".to_owned());
    }
    let unit_start = trimmed
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .filter(|&idx| idx > 0)?;
    let (num, unit) = trimmed.split_at(unit_start);
    if num.starts_with('.') || num.ends_with('.') || num.matches('.').count() > 1 {
        return None;
    }
    let norm_unit = if unit.eq_ignore_ascii_case("q") {
        "Q"
    } else {
        match unit.to_ascii_lowercase().as_str() {
            "mm" => "mm",
            "cm" => "cm",
            "in" => "in",
            "pt" => "pt",
            "pc" => "pc",
            "px" => "px",
            _ => return None,
        }
    };
    Some(format!("{num}{norm_unit}"))
}

fn sanitize_css_marks_value(raw: &str) -> Option<String> {
    let normalized = raw
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join(" ");
    match normalized.as_str() {
        "none" | "crop" | "cross" | "crop cross" | "cross crop" => Some(normalized),
        _ => None,
    }
}

pub(super) fn sanitize_css_font_family(raw: &str) -> Option<String> {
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

pub(super) fn sanitize_css_length_or_number(raw: &str, allow_unitless: bool) -> Option<String> {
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

pub(super) fn sanitize_design_system(raw: &str) -> Option<String> {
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

pub(super) fn sanitize_page_grid_label(raw: &str) -> Option<String> {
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
pub(super) fn escape_css_quoted(raw: &str) -> String {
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

pub(super) fn escape_css_string(raw: &str) -> String {
    escape_css_quoted(raw.trim())
}

pub(super) fn build_watermark_svg_data_uri(raw: &str) -> Option<String> {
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

pub(super) fn format_footer_template_css(raw: &str) -> Option<String> {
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

pub(super) fn unescape_html_attr(raw: &str) -> String {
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

pub(super) fn html_tag_attr(tag: &str, name: &str) -> Option<String> {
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
        && !standalone.cover_page
        && !standalone.heading_numbers
        && !standalone.frontmatter_roman_pages
        && standalone.prepress.is_none()
        && !(standalone.target_counter_pages && standalone.writing_mode == WritingMode::Vertical);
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
    if let Some(ref prepress) = standalone.prepress {
        if let Some(bleed) = prepress.bleed.as_deref().and_then(sanitize_css_bleed_value) {
            css.push_str(&format!("    bleed: {bleed};\n"));
        }
        if let Some(marks) = prepress.marks.as_deref().and_then(sanitize_css_marks_value) {
            css.push_str(&format!("    marks: {marks};\n"));
        }
    }
    let watermark_uri = standalone
        .watermark
        .as_deref()
        .and_then(build_watermark_svg_data_uri);
    let has_watermark = watermark_uri.is_some();
    if let Some(uri) = watermark_uri {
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
    let mut body_decls = if has_watermark {
        String::from("background: transparent; color: #000;")
    } else {
        String::from("background: #fff; color: #000;")
    };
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
    if has_watermark {
        css.push_str(
            "  .sorane-document, .sorane-document > div { background-color: transparent; }\n",
        );
    }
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
    css.push_str("  .sorane-requirement, .sorane-policy-card, .sorane-finding-summary, .sorane-ioc, .sorane-timeline, .sorane-algorithm, .sorane-issue, .sorane-example, .sorane-theorem, .sorane-epigraph, .sorane-informative, .sorane-normative, .spec-preview { break-inside: avoid; page-break-inside: avoid; }\n");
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
    css.push_str("  .sorane-sidenote { float: sidenote; font-size: 82%; line-height: 1.4; color: #475569; }\n");
    css.push_str("  .sorane-float-top { float: top; }\n");
    css.push_str("  .sorane-float-bottom { float: bottom; }\n");
    css.push_str("  .sorane-float-block-start { float: block-start; }\n");
    css.push_str("  .sorane-float-block-end { float: block-end; }\n");
    css.push_str("  .sorane-float-snap-block { float: snap-block; }\n");
    css.push_str("  .sorane-equation { display: flex; align-items: center; justify-content: space-between; gap: 1rem; break-inside: avoid; page-break-inside: avoid; }\n");
    css.push_str("  .sorane-equation-body { flex: 1 1 auto; text-align: center; }\n");
    css.push_str("  .sorane-equation-number { flex: 0 0 auto; }\n");
    css.push_str("  .sorane-theorem { margin-block: 0.8em; padding: 0.6em 0.8em; border-inline-start: 3pt solid #7c3aed; }\n");
    css.push_str("  .sorane-theorem-header { font-weight: bold; margin-block-end: 0.35em; }\n");
    css.push_str("  .sorane-theorem-badge { font-weight: bold; margin-inline-end: 0.4em; }\n");
    css.push_str("  .sorane-proof { margin-block: 0.7em; }\n");
    css.push_str("  .sorane-proof-header { font-style: italic; font-weight: bold; }\n");
    css.push_str("  .sorane-qed { float: right; }\n");
    css.push_str("  .sorane-epigraph { margin-block: 1em; margin-inline-start: auto; max-inline-size: 70%; text-align: end; }\n");
    css.push_str("  table > caption { caption-side: top; text-align: start; font-weight: bold; margin-block-end: 0.35em; }\n");
    if standalone.target_counter_pages {
        if standalone.writing_mode == WritingMode::Vertical {
            css.push_str("  .table-of-contents a::after, nav[role=\"doc-toc\"] a::after, .sorane-lof a::after, .sorane-lot a::after { content: leader(var(--sorane-toc-leader, '・')) target-counter(attr(href url), page); }\n");
        } else {
            css.push_str("  .table-of-contents a::after, nav[role=\"doc-toc\"] a::after, .sorane-lof a::after, .sorane-lot a::after { content: leader('.') target-counter(attr(href url), page); }\n");
        }
        css.push_str("  .sorane-index a.sorane-index-ref::after { content: target-counter(attr(href url), page); }\n");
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

    let needs_base_layer = (standalone.heading_numbers && standalone.heading_number_depth > 0)
        || standalone.frontmatter_roman_pages
        || (standalone.target_counter_pages && standalone.writing_mode == WritingMode::Vertical);
    if needs_base_layer {
        append_heading_and_matter_css(&mut css, standalone, lang);
    }
    css
}

fn sanitize_counter_style_ident(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    ok.then(|| trimmed.to_owned())
}

fn resolve_heading_number_preset(standalone: &StandaloneOptions, lang: &str) -> &'static str {
    if let Some(raw) = standalone.heading_number_style.as_deref() {
        match raw.trim().to_ascii_lowercase().as_str() {
            "chapter-ja" => return "chapter-ja",
            "chapter-ja-kanji" => return "chapter-ja-kanji",
            "chapter-en" => return "chapter-en",
            "decimal" => return "decimal",
            "decimal-dot" => return "decimal-dot",
            "" | "auto" => {}
            _ => {}
        }
    }
    let is_ja = lang.to_ascii_lowercase().starts_with("ja");
    if is_ja && standalone.writing_mode == WritingMode::Vertical {
        return "chapter-ja-kanji";
    }
    if is_ja {
        if let Some(settings) = standalone.typesetting {
            use crate::typesetting::Profile;
            if matches!(
                settings.profile,
                Profile::JpReport | Profile::JpGovernment | Profile::JpGeneral
            ) {
                return "decimal";
            }
        }
        return "chapter-ja";
    }
    "chapter-en"
}

fn counter_expr(counter_name: &str, style: &str) -> String {
    if style.is_empty() || style == "decimal" {
        format!("counter({counter_name})")
    } else {
        format!("counter({counter_name}, {style})")
    }
}

fn append_heading_and_matter_css(css: &mut String, standalone: &StandaloneOptions, lang: &str) {
    const COUNTERS: [&str; 6] = [
        "chapter",
        "section",
        "subsection",
        "subsubsection",
        "paragraph",
        "subparagraph",
    ];

    let is_vertical = standalone.writing_mode == WritingMode::Vertical;
    let default_leader = if is_vertical { "・" } else { "." };

    css.push_str("\n@layer sorane-base {\n");
    if standalone.heading_numbers && standalone.heading_number_depth > 0 {
        let preset = resolve_heading_number_preset(standalone, lang);
        let default_ch_style = if preset == "chapter-ja-kanji" {
            "japanese-informal"
        } else {
            "decimal"
        };
        let ch_style = standalone
            .chapter_counter_style
            .as_deref()
            .and_then(sanitize_counter_style_ident)
            .unwrap_or_else(|| default_ch_style.to_owned());
        let app_style = standalone
            .appendix_counter_style
            .as_deref()
            .and_then(sanitize_counter_style_ident)
            .unwrap_or_else(|| "upper-alpha".to_owned());
        let (ch_prefix, ch_suffix, app_prefix, app_suffix, h_suffix) = match preset {
            "chapter-ja" | "chapter-ja-kanji" => ("第", "章 ", "付録", " ", " "),
            "chapter-en" => ("Chapter ", " ", "Appendix ", " ", " "),
            "decimal-dot" => ("", ". ", "", ". ", ". "),
            _ => ("", " ", "", " ", " "),
        };

        css.push_str("  :root {\n");
        css.push_str(&format!(
            "    --sorane-chapter-prefix: \"{}\";\n",
            ch_prefix
        ));
        css.push_str(&format!(
            "    --sorane-chapter-suffix: \"{}\";\n",
            ch_suffix
        ));
        css.push_str(&format!(
            "    --sorane-appendix-prefix: \"{}\";\n",
            app_prefix
        ));
        css.push_str(&format!(
            "    --sorane-appendix-suffix: \"{}\";\n",
            app_suffix
        ));
        css.push_str("    --sorane-heading-sep: \".\";\n");
        css.push_str(&format!("    --sorane-heading-suffix: \"{}\";\n", h_suffix));
        css.push_str(&format!(
            "    --sorane-toc-leader: \"{}\";\n",
            default_leader
        ));
        css.push_str("  }\n");

        let depth = standalone.heading_number_depth.clamp(1, 6) as usize;
        css.push_str("  body { counter-reset: chapter; }\n");
        css.push_str("  section[data-matter-start=\"appendix\"] { counter-reset: chapter; }\n");

        let build_dotted_chain = |lvl: usize, top_style: &str, suffix_token: &str| -> String {
            let mut parts = Vec::with_capacity(lvl * 2);
            parts.push(counter_expr(COUNTERS[0], top_style));
            for &cname in &COUNTERS[1..lvl] {
                parts.push("var(--sorane-heading-sep)".to_owned());
                parts.push(format!("counter({cname})"));
            }
            parts.push(suffix_token.to_owned());
            parts.join(" ")
        };

        for lvl in 1..=depth {
            let h_tag = format!("h{lvl}");
            let cur_counter = COUNTERS[lvl - 1];
            let reset_part = if lvl < COUNTERS.len() {
                format!(" counter-reset: {};", COUNTERS[lvl..].join(" "))
            } else {
                String::new()
            };
            let content_expr = if lvl == 1 {
                format!(
                    "var(--sorane-chapter-prefix) {} var(--sorane-chapter-suffix)",
                    counter_expr(cur_counter, &ch_style)
                )
            } else if preset == "chapter-ja-kanji" && lvl == 2 {
                "counter(section, japanese-informal) \" \"".to_owned()
            } else if preset == "chapter-ja-kanji" && lvl == 3 {
                "\"（\" counter(subsection, japanese-informal) \"）\"".to_owned()
            } else {
                let suf = if preset == "decimal-dot" {
                    "var(--sorane-chapter-suffix)"
                } else {
                    "var(--sorane-heading-suffix)"
                };
                build_dotted_chain(lvl, &ch_style, suf)
            };

            if lvl == 1 {
                css.push_str(&format!(
                    "  h1 {{ counter-increment: chapter;{reset_part} string-set: doc-title {content_expr} content(text); }}\n"
                ));
            } else {
                css.push_str(&format!(
                    "  {h_tag} {{ counter-increment: {cur_counter};{reset_part} }}\n"
                ));
            }
            css.push_str(&format!(
                "  {h_tag}::before {{ content: {content_expr}; }}\n"
            ));

            // Appendix overrides using appendix prefix/suffix/counter-style.
            let app_content_expr = if lvl == 1 {
                format!(
                    "var(--sorane-appendix-prefix) {} var(--sorane-appendix-suffix)",
                    counter_expr(cur_counter, &app_style)
                )
            } else if preset == "chapter-ja-kanji" && lvl == 2 {
                "counter(section, japanese-informal) \" \"".to_owned()
            } else if preset == "chapter-ja-kanji" && lvl == 3 {
                "\"（\" counter(subsection, japanese-informal) \"）\"".to_owned()
            } else {
                let suf = if preset == "decimal-dot" {
                    "var(--sorane-appendix-suffix)"
                } else {
                    "var(--sorane-heading-suffix)"
                };
                build_dotted_chain(lvl, &app_style, suf)
            };
            if lvl == 1 {
                css.push_str(&format!(
                    "  section[data-matter=\"appendix\"] h1 {{ string-set: doc-title {app_content_expr} content(text); }}\n"
                ));
            }
            css.push_str(&format!(
                "  section[data-matter=\"appendix\"] {h_tag}::before {{ content: {app_content_expr}; }}\n"
            ));

            // Excluded headings: reset increment & suppress ::before.
            let excl_selectors = [
                format!("section[data-matter=\"front\"] {h_tag}"),
                format!("section[data-matter=\"back\"] {h_tag}"),
                format!("section[data-numbered=\"false\"] {h_tag}"),
                format!("nav[role=\"doc-toc\"] {h_tag}"),
                format!("[role=\"doc-cover\"] {h_tag}"),
                format!("[role=\"doc-colophon\"] {h_tag}"),
                format!("{h_tag}.no-number"),
                format!("{h_tag}.cover"),
                format!("{h_tag}[hidden]"),
            ];
            let excl_before: Vec<String> = excl_selectors
                .iter()
                .map(|s| format!("{s}::before"))
                .collect();
            if lvl == 1 {
                css.push_str(&format!(
                    "  {} {{ counter-increment: none; string-set: doc-title content(text); }}\n",
                    excl_selectors.join(", ")
                ));
            } else {
                css.push_str(&format!(
                    "  {} {{ counter-increment: none; }}\n",
                    excl_selectors.join(", ")
                ));
            }
            css.push_str(&format!(
                "  {} {{ content: none; }}\n",
                excl_before.join(", ")
            ));
        }

        // Mirror rendered heading numbers directly into TOC entries and suppress duplicate <ol> list markers.
        css.push_str("  nav[role=\"doc-toc\"] ol, nav[role=\"doc-toc\"] ul, .table-of-contents ol, .table-of-contents ul { list-style: none; padding-inline-start: 0; margin: 0; }\n");
        css.push_str("  nav[role=\"doc-toc\"] ol ol, nav[role=\"doc-toc\"] ul ul, .table-of-contents ol ol, .table-of-contents ul ul { padding-inline-start: 1.5em; }\n");
        css.push_str("  nav[role=\"doc-toc\"] a::before, .table-of-contents a::before { content: target-text(attr(href url), before); }\n");
    } else if standalone.target_counter_pages && is_vertical {
        css.push_str(&format!(
            "  :root {{ --sorane-toc-leader: \"{}\"; }}\n",
            default_leader
        ));
    }

    if standalone.frontmatter_roman_pages {
        css.push_str("  @page frontmatter {\n");
        if standalone.spread {
            css.push_str("    @bottom-left { content: counter(page, lower-roman); font-size: 9pt; color: #555; }\n");
            css.push_str("    @bottom-right { content: counter(page, lower-roman); font-size: 9pt; color: #555; }\n");
            css.push_str("    @bottom-center { content: none; }\n");
        } else {
            css.push_str("    @bottom-center { content: counter(page, lower-roman); font-size: 9pt; color: #555; }\n");
        }
        css.push_str("  }\n");
        css.push_str("  section[data-matter=\"front\"] { page: frontmatter; }\n");
        css.push_str("  section[data-matter-start=\"main\"] { counter-reset: page 1; }\n");
    }
    css.push_str("}\n");
}

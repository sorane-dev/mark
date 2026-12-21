// SPDX-License-Identifier: MIT OR Apache-2.0

//! Safe HTML sanitizer and Quirks-Mode-preserving sandbox `<iframe>` builder for XSLT output.

use std::collections::BTreeSet;

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::{xml_util::escape_html, xslt::normalize_rel_path};

/// Policy options for sanitizing XSLT-generated HTML forms.
#[derive(Debug, Clone)]
pub struct SandboxOptions {
    /// Do not inject `<!doctype html>` when absent, so legacy e-Gov table layouts keep Quirks Mode.
    pub preserve_quirks_mode: bool,
    /// Ensure `<meta charset="UTF-8">` is present near the top of the document.
    pub inject_utf8_meta: bool,
    /// Allow inline raster `data:image/png|jpeg|gif|webp` URIs inside `<img>` / CSS `url()`.
    pub allow_data_uri_images: bool,
    /// Normalized in-package relative paths whose `<a href="...">` links are rewritten for host routing.
    pub rewrite_package_links: BTreeSet<String>,
    /// Base directory of the source XML inside the package (used when resolving relative `<a href>`).
    pub base_dir: String,
}

impl Default for SandboxOptions {
    fn default() -> Self {
        Self {
            preserve_quirks_mode: true,
            inject_utf8_meta: true,
            allow_data_uri_images: true,
            rewrite_package_links: BTreeSet::new(),
            base_dir: String::new(),
        }
    }
}

/// Sanitized HTML output together with audit counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedHtml {
    /// Sanitized HTML string ready for a sandboxed iframe / Blob URL.
    pub html: String,
    /// Number of disallowed elements dropped (`<script>`, `<iframe>`, etc.).
    pub stripped_elements: usize,
    /// Number of disallowed attributes dropped (`on*`, `javascript:`, external `src`, etc.).
    pub stripped_attributes: usize,
    /// Number of internal package links rewritten to `data-sorane-package-href`.
    pub rewritten_links: usize,
    /// True when the sanitized HTML has no `<!doctype ...>` declaration.
    pub quirks_mode: bool,
}

const DROPPED_BLOCK_TAGS: &[&str] = &["script", "iframe", "object", "applet"];
const DROPPED_EMPTY_TAGS: &[&str] = &["embed", "base"];

/// Sanitize HTML produced by an XSLT stylesheet for safe isolated display.
pub fn sanitize_form_html(raw_html: &str, options: &SandboxOptions) -> SanitizedHtml {
    let mut out = String::with_capacity(raw_html.len() + 64);
    let mut stripped_elements = 0usize;
    let mut stripped_attributes = 0usize;
    let mut rewritten_links = 0usize;
    let mut has_doctype = false;
    let mut has_charset_meta = false;
    let mut meta_injected = false;

    let bytes = raw_html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel_lt) = bytes[i..].iter().position(|&b| b == b'<') else {
            out.push_str(&raw_html[i..]);
            break;
        };
        let lt = i + rel_lt;
        out.push_str(&raw_html[i..lt]);

        if bytes[lt..].starts_with(b"<!--") {
            let end = bytes[lt + 4..]
                .windows(3)
                .position(|w| w == b"-->")
                .map_or(bytes.len(), |p| lt + 4 + p + 3);
            out.push_str(&raw_html[lt..end]);
            i = end;
            continue;
        }
        if bytes[lt..].starts_with(b"<!") {
            let end = find_tag_end(bytes, lt + 2).map_or(bytes.len(), |p| p + 1);
            let decl = &raw_html[lt..end];
            if decl.len() >= 9 && decl[..9].eq_ignore_ascii_case("<!doctype") {
                has_doctype = true;
                out.push_str(decl);
            }
            i = end;
            continue;
        }
        if bytes[lt..].starts_with(b"<?") {
            let end = bytes[lt + 2..]
                .windows(2)
                .position(|w| w == b"?>")
                .map_or(bytes.len(), |p| lt + 2 + p + 2);
            i = end;
            continue;
        }

        let Some(gt) = find_tag_end(bytes, lt + 1) else {
            out.push_str(&raw_html[lt..]);
            break;
        };
        let raw_tag = &raw_html[lt + 1..gt];
        let trimmed = raw_tag.trim_start();
        if let Some(close_rest) = trimmed.strip_prefix('/') {
            let name = parse_tag_name(close_rest.trim_start());
            let lower = name.to_ascii_lowercase();
            if DROPPED_BLOCK_TAGS.contains(&lower.as_str())
                || DROPPED_EMPTY_TAGS.contains(&lower.as_str())
            {
                stripped_elements += 1;
            } else {
                out.push_str(&raw_html[lt..=gt]);
            }
            i = gt + 1;
            continue;
        }

        let tag_name = parse_tag_name(trimmed);
        if tag_name.is_empty() {
            out.push_str(&raw_html[lt..=gt]);
            i = gt + 1;
            continue;
        }
        let lower = tag_name.to_ascii_lowercase();
        let after_name = &trimmed[tag_name.len()..];
        let self_closing = after_name.trim_end().ends_with('/');
        let attr_str = if self_closing {
            let t = after_name.trim_end();
            &t[..t.len().saturating_sub(1)]
        } else {
            after_name
        };

        if DROPPED_BLOCK_TAGS.contains(&lower.as_str()) {
            stripped_elements += 1;
            if self_closing {
                i = gt + 1;
            } else {
                i = skip_raw_block(raw_html, gt + 1, &lower);
            }
            continue;
        }
        if DROPPED_EMPTY_TAGS.contains(&lower.as_str()) {
            stripped_elements += 1;
            i = gt + 1;
            continue;
        }

        if lower == "style" {
            let body_start = gt + 1;
            let (body_end, next_i) = find_closing_tag(raw_html, body_start, "style");
            let sanitized_css = sanitize_style_block(&raw_html[body_start..body_end], options);
            let attrs = sanitize_attrs(
                "style",
                attr_str,
                options,
                &mut stripped_attributes,
                &mut rewritten_links,
            );
            out.push_str("<style");
            out.push_str(&attrs);
            out.push('>');
            out.push_str(&sanitized_css);
            out.push_str("</style>");
            i = next_i;
            continue;
        }

        if lower == "meta" {
            let parsed = parse_attrs(attr_str);
            let is_refresh = parsed.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("http-equiv") && v.eq_ignore_ascii_case("refresh")
            });
            if is_refresh {
                stripped_elements += 1;
                i = gt + 1;
                continue;
            }
            let declares_charset = parsed
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("charset"))
                || parsed.iter().any(|(k, v)| {
                    k.eq_ignore_ascii_case("http-equiv") && v.eq_ignore_ascii_case("content-type")
                });
            if declares_charset {
                if options.inject_utf8_meta {
                    // Replace legacy Shift_JIS content-type meta with a single UTF-8 meta tag.
                    if !meta_injected {
                        out.push_str(r#"<meta charset="UTF-8">"#);
                        meta_injected = true;
                    }
                    has_charset_meta = true;
                    i = gt + 1;
                    continue;
                }
                has_charset_meta = true;
            }
        }

        let attrs = sanitize_attrs(
            &lower,
            attr_str,
            options,
            &mut stripped_attributes,
            &mut rewritten_links,
        );
        out.push('<');
        out.push_str(tag_name);
        out.push_str(&attrs);
        if self_closing {
            out.push_str(" />");
        } else {
            out.push('>');
        }
        if lower == "head" && options.inject_utf8_meta && !meta_injected {
            out.push_str(r#"<meta charset="UTF-8">"#);
            meta_injected = true;
            has_charset_meta = true;
        }
        i = gt + 1;
    }

    if options.inject_utf8_meta && !has_charset_meta {
        if has_doctype
            && out.len() >= 9
            && out[..9].eq_ignore_ascii_case("<!doctype")
            && let Some(gt) = find_tag_end(out.as_bytes(), 9)
        {
            let mut insert_at = gt + 1;
            if out.as_bytes().get(insert_at) == Some(&b'\n') {
                insert_at += 1;
            }
            out.insert_str(insert_at, r#"<meta charset="UTF-8">"#);
        } else {
            out.insert_str(0, r#"<meta charset="UTF-8">"#);
        }
    }

    let quirks_mode = if !options.preserve_quirks_mode && !has_doctype {
        out.insert_str(0, "<!doctype html>\n");
        false
    } else {
        !has_doctype
    };

    SanitizedHtml {
        html: out,
        stripped_elements,
        stripped_attributes,
        rewritten_links,
        quirks_mode,
    }
}

/// Wrap [`SanitizedHtml`] inside an isolated `<iframe sandbox="allow-same-origin allow-modals">`
/// using a base64 `data:text/html;charset=utf-8` URL (preserving Quirks Mode without `srcdoc`).
pub fn build_sandboxed_iframe_tag(sanitized: &SanitizedHtml, title: &str) -> String {
    let b64 = STANDARD.encode(sanitized.html.as_bytes());
    format!(
        r#"<iframe class="sorane-gov-form-frame" sandbox="allow-same-origin allow-modals" title="{}" data-quirks-mode="{}" src="data:text/html;charset=utf-8;base64,{}" style="width:100%;min-height:480px;border:1px solid #cbd5e1;background:#fff;"></iframe>"#,
        escape_html(title),
        if sanitized.quirks_mode {
            "true"
        } else {
            "false"
        },
        b64
    )
}

fn find_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (idx, &b) in bytes[start..].iter().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None => match b {
                b'"' | b'\'' => quote = Some(b),
                b'>' => return Some(start + idx),
                _ => {}
            },
        }
    }
    None
}

fn parse_tag_name(s: &str) -> &str {
    let end = s
        .bytes()
        .position(|b| !(b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b':'))
        .unwrap_or(s.len());
    &s[..end]
}

fn skip_raw_block(html: &str, from: usize, tag_lower: &str) -> usize {
    let (_, next_i) = find_closing_tag(html, from, tag_lower);
    next_i
}

fn find_closing_tag(html: &str, from: usize, tag_lower: &str) -> (usize, usize) {
    let lower = html[from..].to_ascii_lowercase();
    let needle = format!("</{tag_lower}");
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find(&needle) {
        let abs = pos + rel;
        let after = abs + needle.len();
        let valid_end = lower
            .as_bytes()
            .get(after)
            .is_none_or(|&b| b.is_ascii_whitespace() || b == b'>' || b == b'/');
        if valid_end && let Some(gt_rel) = lower[after..].find('>') {
            return (from + abs, from + after + gt_rel + 1);
        }
        pos = abs + needle.len();
    }
    (html.len(), html.len())
}

fn parse_attrs(raw: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = &raw[name_start..i];
        if name.is_empty() {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if bytes.get(i) == Some(&b'=') {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            match bytes.get(i) {
                Some(&q @ (b'"' | b'\'')) => {
                    i += 1;
                    let vstart = i;
                    while i < bytes.len() && bytes[i] != q {
                        i += 1;
                    }
                    let v = raw[vstart..i].to_owned();
                    if i < bytes.len() {
                        i += 1;
                    }
                    v
                }
                Some(_) => {
                    let vstart = i;
                    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    raw[vstart..i].to_owned()
                }
                None => String::new(),
            }
        } else {
            String::new()
        };
        attrs.push((name.to_owned(), val));
    }
    attrs
}

fn sanitize_attrs(
    tag_lower: &str,
    attr_str: &str,
    options: &SandboxOptions,
    stripped_attrs: &mut usize,
    rewritten_links: &mut usize,
) -> String {
    let mut out = String::new();
    for (name, val) in parse_attrs(attr_str) {
        let lower_name = name.to_ascii_lowercase();
        if lower_name.starts_with("on") || lower_name == "srcdoc" {
            *stripped_attrs += 1;
            continue;
        }
        if lower_name == "style" {
            let safe_css = sanitize_inline_css(&val, options);
            if safe_css.is_empty() {
                *stripped_attrs += 1;
                continue;
            }
            out.push_str(&format!(r#" style="{}""#, escape_html(&safe_css)));
            continue;
        }
        if matches!(
            lower_name.as_str(),
            "href" | "src" | "action" | "formaction" | "xlink:href"
        ) {
            let compact: String = val
                .to_ascii_lowercase()
                .chars()
                .filter(|c| !c.is_control() && !c.is_whitespace())
                .collect();
            if compact.starts_with("javascript:")
                || compact.starts_with("vbscript:")
                || compact.starts_with("file:")
            {
                *stripped_attrs += 1;
                continue;
            }

            if lower_name == "src" {
                let is_external = compact.starts_with("http://")
                    || compact.starts_with("https://")
                    || compact.starts_with("//");
                if is_external {
                    *stripped_attrs += 1;
                    continue;
                }
                if compact.starts_with("data:") && !is_allowed_data_image(&compact, options) {
                    *stripped_attrs += 1;
                    continue;
                }
            }

            if tag_lower == "a" && lower_name == "href" {
                let is_external = compact.starts_with("http://")
                    || compact.starts_with("https://")
                    || compact.starts_with("mailto:")
                    || compact.starts_with('#');
                if !is_external
                    && !options.rewrite_package_links.is_empty()
                    && let Ok(norm) = normalize_rel_path(&options.base_dir, &val)
                    && options.rewrite_package_links.contains(&norm)
                {
                    *rewritten_links += 1;
                    out.push_str(&format!(
                        r##" href="#sorane-package-link" data-sorane-package-href="{}""##,
                        escape_html(&norm)
                    ));
                    continue;
                }
            }
        }
        out.push(' ');
        out.push_str(&name);
        out.push_str(r#"=""#);
        out.push_str(&escape_html(&val));
        out.push('"');
    }
    out
}

fn is_allowed_data_image(compact_lower: &str, options: &SandboxOptions) -> bool {
    if !options.allow_data_uri_images {
        return false;
    }
    compact_lower.starts_with("data:image/png")
        || compact_lower.starts_with("data:image/jpeg")
        || compact_lower.starts_with("data:image/jpg")
        || compact_lower.starts_with("data:image/gif")
        || compact_lower.starts_with("data:image/webp")
}

fn sanitize_style_block(css: &str, options: &SandboxOptions) -> String {
    let mut cleaned = String::with_capacity(css.len());
    for line in css.lines() {
        let trimmed_raw = line.trim_start();
        let trimmed = trimmed_raw
            .strip_prefix("<!--")
            .unwrap_or(trimmed_raw)
            .trim_start()
            .to_ascii_lowercase();
        if trimmed.starts_with("@import") {
            continue;
        }
        cleaned.push_str(&sanitize_inline_css(line, options));
        cleaned.push('\n');
    }
    cleaned
}

fn sanitize_inline_css(css: &str, options: &SandboxOptions) -> String {
    let lower = css.to_ascii_lowercase();
    if lower.contains("expression(") || lower.contains("javascript:") || lower.contains("vbscript:")
    {
        return String::new();
    }
    if lower.contains("url(") {
        let mut out = String::with_capacity(css.len());
        let mut rest = css;
        let mut rest_lower = lower.as_str();
        while let Some(idx) = rest_lower.find("url(") {
            out.push_str(&rest[..idx]);
            let after = &rest[idx + 4..];
            let Some(end_rel) = after.find(')') else {
                rest = "";
                break;
            };
            let raw_target = after[..end_rel].trim().trim_matches(['"', '\'']);
            let compact: String = raw_target
                .to_ascii_lowercase()
                .chars()
                .filter(|c| !c.is_whitespace() && !c.is_control())
                .collect();
            let allowed = if compact.starts_with("data:") {
                is_allowed_data_image(&compact, options)
            } else {
                !compact.starts_with("http://")
                    && !compact.starts_with("https://")
                    && !compact.starts_with("//")
                    && !compact.starts_with("file:")
            };
            if allowed {
                out.push_str(&rest[idx..idx + 4 + end_rel + 1]);
            } else {
                out.push_str("none");
            }
            rest = &after[end_rel + 1..];
            rest_lower = &rest_lower[idx + 4 + end_rel + 1..];
        }
        out.push_str(rest);
        return out;
    }
    css.to_owned()
}

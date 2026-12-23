// SPDX-License-Identifier: MIT OR Apache-2.0

use turbo_dom_raster::{ScreenshotOptions, Viewport, screenshot_png_with_options};

use crate::{fence::uint_attr, inline::escape};

pub(crate) fn render(
    source: &str,
    mode: &str,
    theme: Option<&crate::Theme>,
) -> Result<super::fence::DiagramImage, String> {
    let width = uint_attr(mode, "width", 720, 160, 1600, || {
        "width must be between 160 and 1600".into()
    })?;
    let height = uint_attr(mode, "height", 480, 120, 1200, || {
        "height must be between 120 and 1200".into()
    })?;
    if source.trim().is_empty() || source.matches('<').take(513).count() > 512 {
        return Err("expected a nonempty mockup with at most 512 tags".into());
    }
    let viewport = Viewport { width, height };
    let html = if mode.split_whitespace().next() == Some("html") {
        validate_browser_html(source)?;
        if crate::fence::attribute(mode, "annotate").as_deref() == Some("true") {
            let overlay_css = "<style>[data-spec-id]{outline:2px solid #2563eb;outline-offset:1px;position:relative}[data-spec-id]::after{content:attr(data-spec-id);position:absolute;top:-10px;right:2px;background:#2563eb;color:#fff;font:700 9px/1.2 sans-serif;padding:1px 4px;border-radius:3px;z-index:9999}</style>";
            format!("<!doctype html>\n{overlay_css}\n{source}")
        } else {
            format!("<!doctype html>\n{source}")
        }
    } else {
        plain_mockup_html(source, theme)
    };
    let mut options = ScreenshotOptions::default();
    options.omit_background = true;
    let bytes = screenshot_png_with_options(&html, "", viewport, &Default::default(), &options)
        .map_err(|error| format!("mockup could not be rasterized: {error:?}"))?;
    Ok(super::fence::DiagramImage::Png(bytes))
}

fn validate_browser_html(source: &str) -> Result<(), String> {
    let clean: String = source.chars().filter(|c| *c != '\0').collect();
    let lower = clean.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while let Some(rel) = bytes[i..].iter().position(|&b| b == b'<') {
        let mut pos = i + rel + 1;
        if bytes.get(pos) == Some(&b'/') {
            pos += 1;
        }
        let start = pos;
        while let Some(&b) = bytes.get(pos) {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                pos += 1;
            } else {
                break;
            }
        }
        let tag = &lower[start..pos];
        if matches!(
            tag,
            "script" | "iframe" | "object" | "embed" | "meta" | "link" | "base" | "svg"
        ) {
            return Err(format!("browser HTML mockup cannot contain <{tag}> tags"));
        }
        if tag == "style"
            && start == i + rel + 1
            && bytes
                .get(pos)
                .is_none_or(|&b| b.is_ascii_whitespace() || b == b'/' || b == b'>')
            && let Some(gt_abs) = find_tag_close(bytes, pos)
        {
            let body_start = gt_abs + 1;
            let body_end = find_style_close(&lower, body_start).unwrap_or(clean.len());
            if crate::fence::has_external_css_url(&clean[body_start..body_end]) {
                return Err("browser HTML <style> cannot reference external resources".into());
            }
        }
        i = pos.max(i + rel + 1);
    }

    let decoded_all = decode_html_entities(&clean);
    let compact: String = decoded_all
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_control() && !c.is_whitespace())
        .collect();
    for forbidden in [
        "data:image/svg+xml",
        "javascript:",
        "vbscript:",
        "file://",
        "@import",
    ] {
        if compact.contains(forbidden) {
            return Err(format!(
                "browser HTML mockup contains disallowed resource or scheme ({forbidden})"
            ));
        }
    }

    // Validate CSS inside inline style attributes (both quoted and unquoted).
    let mut scan = 0;
    while let Some(rel) = lower[scan..].find("style") {
        let attr_idx = scan + rel;
        let prev_ok = attr_idx == 0 || {
            let prev = lower.as_bytes()[attr_idx - 1];
            !prev.is_ascii_alphanumeric() && prev != b'-' && prev != b'_'
        };
        let mut eq_idx = attr_idx + 5;
        while let Some(&b) = lower.as_bytes().get(eq_idx) {
            if b.is_ascii_whitespace() {
                eq_idx += 1;
            } else {
                break;
            }
        }
        if !prev_ok || lower.as_bytes().get(eq_idx) != Some(&b'=') {
            scan = (attr_idx + 5).min(clean.len());
            continue;
        }
        let mut val_start = eq_idx + 1;
        while let Some(&b) = clean.as_bytes().get(val_start) {
            if b.is_ascii_whitespace() {
                val_start += 1;
            } else {
                break;
            }
        }
        let css = match clean.as_bytes().get(val_start) {
            Some(&q @ (b'"' | b'\'')) => {
                let content_start = val_start + 1;
                let end = clean.as_bytes()[content_start..]
                    .iter()
                    .position(|&b| b == q)
                    .map_or(clean.len(), |p| content_start + p);
                scan = end.min(clean.len());
                &clean[content_start..end]
            }
            Some(_) => {
                let end = clean.as_bytes()[val_start..]
                    .iter()
                    .position(|&b| b.is_ascii_whitespace() || b == b'>')
                    .map_or(clean.len(), |p| val_start + p);
                scan = end;
                &clean[val_start..end]
            }
            None => {
                scan = val_start;
                ""
            }
        };
        let decoded_css = decode_html_entities(css);
        if crate::fence::has_external_css_url(&decoded_css) {
            return Err("browser HTML inline style cannot reference external resources".into());
        }
    }
    Ok(())
}

fn find_tag_close(bytes: &[u8], start: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    let mut pos = start;
    while let Some(&b) = bytes.get(pos) {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(pos);
        }
        pos += 1;
    }
    None
}

fn find_style_close(lower: &str, body_start: usize) -> Option<usize> {
    let bytes = lower.as_bytes();
    let mut pos = body_start;
    while let Some(rel) = lower[pos..].find("</style") {
        let abs = pos + rel;
        if bytes
            .get(abs + 7)
            .is_none_or(|&b| b.is_ascii_whitespace() || b == b'/' || b == b'>')
        {
            return Some(abs);
        }
        pos = abs + 7;
    }
    None
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(after_hash) = rest.strip_prefix("&#") {
            let (is_hex, digits_src) = if let Some(hex) = after_hash.strip_prefix(['x', 'X']) {
                (true, hex)
            } else {
                (false, after_hash)
            };
            let count = digits_src
                .bytes()
                .take_while(|b| {
                    if is_hex {
                        b.is_ascii_hexdigit()
                    } else {
                        b.is_ascii_digit()
                    }
                })
                .count();
            if count > 0 {
                let digits = &digits_src[..count];
                let after = &digits_src[count..];
                rest = after.strip_prefix(';').unwrap_or(after);
                let code = if is_hex {
                    u32::from_str_radix(digits, 16).ok()
                } else {
                    digits.parse::<u32>().ok()
                };
                match code {
                    Some(0) => out.push('\u{FFFD}'),
                    Some(cp) => match char::from_u32(cp) {
                        Some(ch) => out.push(ch),
                        None => out.push('\u{FFFD}'),
                    },
                    None => out.push('\u{FFFD}'),
                }
                continue;
            }
        } else if let Some(semi) = rest[1..].find(';')
            && semi > 0
            && semi <= 10
        {
            let name = &rest[1..1 + semi];
            let decoded = if name.eq_ignore_ascii_case("amp") {
                Some('&')
            } else if name.eq_ignore_ascii_case("lt") {
                Some('<')
            } else if name.eq_ignore_ascii_case("gt") {
                Some('>')
            } else if name.eq_ignore_ascii_case("quot") {
                Some('"')
            } else if name.eq_ignore_ascii_case("apos") {
                Some('\'')
            } else if name.eq_ignore_ascii_case("colon") {
                Some(':')
            } else if name.eq_ignore_ascii_case("tab") {
                Some('\t')
            } else if name.eq_ignore_ascii_case("newline") {
                Some('\n')
            } else {
                None
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &rest[1 + semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn plain_mockup_html(source: &str, theme: Option<&crate::Theme>) -> String {
    let mut lines = source.lines().skip_while(|line| line.trim().is_empty());
    let address = lines.next().unwrap_or_default();
    let body_lines: Vec<&str> = lines.skip_while(|line| line.trim().is_empty()).collect();
    let body = escape(&body_lines.join("\n"));
    let ink = theme.and_then(|t| t.color("text")).unwrap_or("#0f172a");
    let header_bg = theme
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#e2e8f0");
    let border = theme.and_then(|t| t.color("primary")).unwrap_or("#cbd5e1");
    format!(
        "<!doctype html><style>body{{margin:0;font:16px sans-serif;color:{ink}}}header{{padding:14px 20px;background:{header_bg};border-bottom:1px solid {border}}}main{{padding:20px;white-space:pre-wrap}}</style><header>{}</header><main>{body}</main>",
        escape(address)
    )
}

#[cfg(test)]
mod tests {
    use super::plain_mockup_html;

    #[test]
    fn plain_mockup_preserves_internal_blank_lines() {
        let html = plain_mockup_html("\n\nhttps://example.org\n\nPara 1\n\nPara 2", None);
        assert!(
            html.contains("<header>https://example.org</header>"),
            "{html}"
        );
        assert!(html.contains("<main>Para 1\n\nPara 2</main>"), "{html}");
    }
}

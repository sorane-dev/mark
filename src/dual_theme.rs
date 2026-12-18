// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{Document, FenceError, Theme, ThemedDocument, theme};

fn wrap_themed_document(
    mut document: Document,
    stylesheet: theme::ThemeStylesheet,
) -> ThemedDocument {
    document.html = format!(
        "<div class=\"{}\">\n{}</div>\n",
        stylesheet.class_name, document.html
    );
    ThemedDocument {
        document,
        stylesheet,
    }
}

pub(crate) fn theme_document(document: Document, theme: &Theme) -> ThemedDocument {
    wrap_themed_document(document, theme.stylesheet())
}

pub(crate) fn dual_theme_document(
    document: Document,
    light: &Theme,
    dark: &Theme,
) -> ThemedDocument {
    wrap_themed_document(document, Theme::dual_stylesheet(light, dark))
}

pub(crate) fn combine_dual_fence(
    light: Option<Result<String, FenceError>>,
    dark: Option<Result<String, FenceError>>,
) -> Option<Result<String, FenceError>> {
    match (light, dark) {
        (None, None) => None,
        (Some(Err(err)), _) | (_, Some(Err(err))) => Some(Err(err)),
        (Some(Ok(light_html)), Some(Ok(dark_html))) => {
            if light_html == dark_html {
                Some(Ok(light_html))
            } else {
                Some(Ok(merge_dual_picture(&light_html, &dark_html).unwrap_or_else(
                    || {
                        format!(
                            "<div class=\"sorane-dual-light\">{light_html}</div>\n<div class=\"sorane-dual-dark\">{dark_html}</div>\n"
                        )
                    },
                )))
            }
        }
        (Some(Ok(html)), None) => Some(Ok(format!(
            "<div class=\"sorane-dual-light\">{html}</div>\n"
        ))),
        (None, Some(Ok(html))) => Some(Ok(format!(
            "<div class=\"sorane-dual-dark\">{html}</div>\n"
        ))),
    }
}

fn merge_dual_picture(light_html: &str, dark_html: &str) -> Option<String> {
    let l_start = light_html.find("<img ")?;
    let l_end = find_tag_end(light_html, l_start)?;
    let prefix = &light_html[..l_start];
    let suffix = &light_html[l_end..];
    if suffix.contains("<img ") {
        return None;
    }

    let d_start = dark_html.find("<img ")?;
    let d_end = find_tag_end(dark_html, d_start)?;
    if dark_html[d_end..].contains("<img ") {
        return None;
    }
    if prefix != &dark_html[..d_start] || suffix != &dark_html[d_end..] {
        return None;
    }

    let light_img = &light_html[l_start..l_end];
    let dark_img = &dark_html[d_start..d_end];
    let (l_s, l_e, l_q) = extract_img_src(light_img)?;
    let (d_s, d_e, d_q) = extract_img_src(dark_img)?;
    if l_q != d_q || light_img[..l_s] != dark_img[..d_s] || light_img[l_e..] != dark_img[d_e..] {
        return None;
    }

    let light_src = &light_img[l_s..l_e];
    let dark_src = &dark_img[d_s..d_e];
    if light_src == dark_src
        || dark_src.is_empty()
        || dark_src.contains(char::is_whitespace)
        || dark_src.starts_with(',')
        || dark_src.ends_with(',')
        || dark_src.contains(['"', '\'', '<', '>'])
    {
        return None;
    }
    Some(format!(
        "{prefix}<picture><source media=\"(prefers-color-scheme: dark)\" srcset=\"{dark_src}\">{light_img}</picture>{suffix}"
    ))
}

fn find_tag_end(html: &str, start: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (offset, byte) in html.as_bytes()[start..].iter().copied().enumerate() {
        match quote {
            Some(q) if byte == q => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == b'>' => return Some(start + offset + 1),
            None => {}
        }
    }
    None
}

fn extract_img_src(tag: &str) -> Option<(usize, usize, u8)> {
    let bytes = tag.as_bytes();
    let mut i = bytes.strip_prefix(b"<img").map(|_| 4)?;
    while i < bytes.len() && !matches!(bytes[i], b'>' | b'/') {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || matches!(bytes[i], b'>' | b'/') {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'=' | b'>' | b'/')
        {
            i += 1;
        }
        let name = &tag[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let quote = bytes[i];
            if matches!(quote, b'"' | b'\'') {
                i += 1;
                let val_start = i;
                let rel_end = bytes[i..].iter().position(|&b| b == quote)?;
                let val_end = val_start + rel_end;
                if name.eq_ignore_ascii_case("src") {
                    return Some((val_start, val_end, quote));
                }
                i = val_end + 1;
            } else {
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_dual_picture_rejects_embedded_src_and_mismatches() {
        assert_eq!(
            merge_dual_picture(
                r#"<img alt='x src="a.png"'>"#,
                r#"<img alt='x src="a.png"'>"#,
            ),
            None
        );
        assert_eq!(
            merge_dual_picture(
                r#"<img class="a" src="light.svg">"#,
                r#"<img class="b" src="dark.svg">"#,
            ),
            None
        );
        assert_eq!(
            merge_dual_picture(
                r#"<img src="light.svg" alt="x">"#,
                r#"<img src='dark.svg' alt="x">"#,
            ),
            None
        );
        assert_eq!(
            merge_dual_picture(
                r#"<img src="light.svg" alt="x">"#,
                r#"<img src="dark.svg" alt='x'>"#,
            ),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src=",dark.svg">"#),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src="dark.svg,">"#),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src="dark, 2x.svg">"#),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src="dark 2x.svg">"#),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src='dark"x.svg'>"#),
            None
        );

        let merged = merge_dual_picture(
            "<img class='diagram' src='light.svg' alt='Chart'>",
            "<img class='diagram' src='dark.svg' alt='Chart'>",
        )
        .expect("matching single-quoted img tags should merge");
        assert!(merged.starts_with("<picture>"));
        assert!(merged.contains("dark.svg"));
        assert!(merged.contains("<img class='diagram' src='light.svg' alt='Chart'>"));

        let data_uri = merge_dual_picture(
            r#"<img src="data:image/svg+xml;base64,AAA">"#,
            r#"<img src="data:image/svg+xml;base64,BBB">"#,
        )
        .expect("data URI with internal comma should merge");
        assert!(data_uri.contains(r#"srcset="data:image/svg+xml;base64,BBB""#));
    }
}

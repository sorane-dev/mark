// SPDX-License-Identifier: MIT OR Apache-2.0

//! Zero-dependency, opt-in syntax highlighter emitting semantic `<span class="hl-*">` tokens.

mod custom;
mod lang;
mod scan;
mod spec;
#[cfg(test)]
mod tests;

use std::fmt::Write as _;

use self::{
    custom::{
        highlight_css, highlight_diff, highlight_dockerfile, highlight_markdown, highlight_markup,
        highlight_shell, highlight_toml, highlight_yaml,
    },
    lang::*,
    scan::skip_escaped_char,
    spec::{LangSpec, highlight_with_spec},
};

const MAX_HIGHLIGHT_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy)]
enum Lang {
    Spec(&'static LangSpec),
    Yaml,
    Toml,
    Css { line_comments: bool },
    Markup,
    Diff,
    Markdown,
    Dockerfile,
    Shell,
}

impl Lang {
    fn from_name(name: &str) -> Option<Self> {
        let bytes = name.as_bytes();
        if bytes.len() > 24 || !bytes.is_ascii() {
            return None;
        }
        let mut buf = [0u8; 24];
        for (dst, &src) in buf.iter_mut().zip(bytes) {
            *dst = src.to_ascii_lowercase();
        }
        let lower = std::str::from_utf8(&buf[..bytes.len()]).ok()?;
        Some(match lower {
            "rust" | "rs" => Self::Spec(&RUST_SPEC),
            "javascript" | "js" | "mjs" | "cjs" | "jsx" => Self::Spec(&JS_SPEC),
            "typescript" | "ts" | "mts" | "cts" | "tsx" => Self::Spec(&TS_SPEC),
            "python" | "py" => Self::Spec(&PYTHON_SPEC),
            "go" | "golang" => Self::Spec(&GO_SPEC),
            "c" | "h" | "cpp" | "c++" | "cc" | "cxx" | "hpp" | "java" | "csharp" | "cs"
            | "kotlin" | "kt" | "swift" => Self::Spec(&CLIKE_SPEC),
            "sh" | "bash" | "zsh" | "shell" => Self::Shell,
            "json" => Self::Spec(&JSON_SPEC),
            "jsonc" => Self::Spec(&JSONC_SPEC),
            "yaml" | "yml" => Self::Yaml,
            "toml" => Self::Toml,
            "css" => Self::Css {
                line_comments: false,
            },
            "scss" => Self::Css {
                line_comments: true,
            },
            "html" | "xml" | "svg" => Self::Markup,
            "sql" => Self::Spec(&SQL_SPEC),
            "diff" | "patch" => Self::Diff,
            "markdown" | "md" => Self::Markdown,
            "dockerfile" | "containerfile" => Self::Dockerfile,
            "hcl" | "terraform" | "tf" => Self::Spec(&HCL_SPEC),
            "graphql" | "gql" => Self::Spec(&GRAPHQL_SPEC),
            "protobuf" | "proto" => Self::Spec(&PROTOBUF_SPEC),
            "ruby" | "rb" => Self::Spec(&RUBY_SPEC),
            _ => return None,
        })
    }
}

const MAX_HL_INTERVALS: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CodeFenceMeta {
    pub(crate) lang: String,
    pub(crate) title: Option<String>,
    pub(crate) hl: Vec<(usize, usize)>,
    pub(crate) linenos: bool,
    pub(crate) start_line: usize,
}

impl CodeFenceMeta {
    pub(crate) fn parse(language_token: &str, attrs: &str) -> Self {
        let mut hl = Vec::new();
        let lang = if let Some((base, ranges)) = split_lang_brace_ranges(language_token) {
            hl.extend(ranges.into_iter().take(MAX_HL_INTERVALS));
            base.to_owned()
        } else {
            language_token.to_owned()
        };

        let title = crate::fence::nonempty_attr(attrs, "title")
            .or_else(|| crate::fence::nonempty_attr(attrs, "filename"));

        if let Some(raw_hl) = crate::fence::attribute(attrs, "hl")
            && let Some(ranges) = parse_hl_ranges(raw_hl.trim())
        {
            for r in ranges {
                if hl.len() >= MAX_HL_INTERVALS {
                    break;
                }
                hl.push(r);
            }
        }

        let mut linenos = false;
        let mut start_line = 1usize;

        for token in split_info_tokens(attrs) {
            if token.eq_ignore_ascii_case("linenos")
                || token.eq_ignore_ascii_case("showlinenumbers")
            {
                linenos = true;
            } else if let Some(inner) = token.strip_prefix('{').and_then(|s| s.strip_suffix('}'))
                && let Some(ranges) = parse_hl_ranges(inner)
            {
                for r in ranges {
                    if hl.len() >= MAX_HL_INTERVALS {
                        break;
                    }
                    hl.push(r);
                }
            }
        }

        if let Some(val) = crate::fence::attribute(attrs, "linenos") {
            let trimmed = val.trim();
            if trimmed.eq_ignore_ascii_case("true") {
                linenos = true;
            } else if let Ok(n) = trimmed.parse::<usize>()
                && n >= 1
            {
                linenos = true;
                start_line = n;
            }
        }

        if let Some(val) = crate::fence::attribute(attrs, "start")
            && let Ok(n) = val.trim().parse::<usize>()
            && n >= 1
        {
            linenos = true;
            start_line = n;
        }

        hl.sort_unstable();
        let mut merged: Vec<(usize, usize)> = Vec::with_capacity(hl.len());
        for (start, end) in hl {
            if let Some(last) = merged.last_mut()
                && start <= last.1.saturating_add(1)
            {
                last.1 = last.1.max(end);
            } else {
                merged.push((start, end));
            }
        }

        Self {
            lang,
            title,
            hl: merged,
            linenos,
            start_line,
        }
    }

    fn is_line_highlighted(&self, line_no: usize) -> bool {
        let idx = self.hl.partition_point(|&(start, _)| start <= line_no);
        idx > 0 && self.hl[idx - 1].1 >= line_no
    }
}

pub(crate) fn code_fence_language(language_token: &str) -> &str {
    split_lang_brace_ranges(language_token).map_or(language_token, |(base, _)| base)
}

fn split_lang_brace_ranges(token: &str) -> Option<(&str, Vec<(usize, usize)>)> {
    if token.starts_with('{') {
        return None;
    }
    let brace = token.find('{')?;
    let rest = &token[brace..];
    let inner = rest.strip_prefix('{')?.strip_suffix('}')?;
    let ranges = parse_hl_ranges(inner)?;
    Some((&token[..brace], ranges))
}

fn parse_hl_ranges(raw: &str) -> Option<Vec<(usize, usize)>> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or(trimmed)
        .trim();
    if inner.is_empty() {
        return None;
    }
    let mut ranges = Vec::new();
    for item in inner.split(',') {
        let part = item.trim();
        if part.is_empty() {
            return None;
        }
        if let Some((a, b)) = part.split_once('-') {
            let start = a.trim().parse::<usize>().ok()?;
            let end = b.trim().parse::<usize>().ok()?;
            if start >= 1 && end >= 1 && ranges.len() < MAX_HL_INTERVALS {
                ranges.push((start.min(end), start.max(end)));
            }
        } else {
            let line = part.parse::<usize>().ok()?;
            if line >= 1 && ranges.len() < MAX_HL_INTERVALS {
                ranges.push((line, line));
            }
        }
    }
    Some(ranges)
}

fn split_info_tokens(attrs: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = quote {
                if b == b'\\' {
                    i = skip_escaped_char(attrs, i);
                    continue;
                }
                if b == q {
                    quote = None;
                }
                i += 1;
            } else if b.is_ascii_whitespace() {
                break;
            } else if matches!(b, b'"' | b'\'') {
                quote = Some(b);
                i += 1;
            } else {
                i += 1;
            }
        }
        tokens.push(&attrs[start..i]);
    }
    tokens
}

pub(crate) fn split_highlighted_lines(html: &str) -> Vec<String> {
    if html.is_empty() {
        return Vec::new();
    }
    let body = html.strip_suffix('\n').unwrap_or(html);
    let mut lines = Vec::new();
    let mut open_spans: Vec<&str> = Vec::new();

    for seg in body.split('\n') {
        let raw_line = seg.strip_suffix('\r').unwrap_or(seg);
        let mut out = String::with_capacity(raw_line.len() + open_spans.len() * 24);
        for open in &open_spans {
            out.push_str(open);
        }
        out.push_str(raw_line);

        let mut scan = 0usize;
        while let Some(rel) = raw_line[scan..].find('<') {
            let lt = scan + rel;
            let rest = &raw_line[lt..];
            if rest.starts_with("<span")
                && rest
                    .as_bytes()
                    .get(5)
                    .is_some_and(|&b| b == b' ' || b == b'>')
                && let Some(gt_rel) = rest.find('>')
            {
                let tag = &rest[..=gt_rel];
                open_spans.push(tag);
                scan = lt + gt_rel + 1;
            } else if rest.starts_with("</span>") {
                open_spans.pop();
                scan = lt + "</span>".len();
            } else {
                scan = lt + 1;
            }
        }

        for _ in 0..open_spans.len() {
            out.push_str("</span>");
        }
        lines.push(out);
    }
    lines
}

pub(crate) fn render_code_block(
    language: &str,
    attrs: &str,
    content: &str,
    highlight_enabled: bool,
) -> Option<String> {
    let meta = CodeFenceMeta::parse(language, attrs);
    let highlighted = if highlight_enabled && !meta.lang.is_empty() {
        highlight_code(&meta.lang, content)
    } else {
        None
    };

    if meta.title.is_none() && meta.hl.is_empty() && !meta.linenos && highlighted.is_none() {
        return None;
    }

    let lang_class = if meta.lang.is_empty() {
        String::new()
    } else {
        format!(" class=\"language-{}\"", crate::inline::escape(&meta.lang))
    };

    let line_markup = (!meta.hl.is_empty() || meta.linenos)
        && content.len() <= MAX_HIGHLIGHT_BYTES
        && content.lines().nth(8_000).is_none();
    let pre = if line_markup {
        let body_html = highlighted.unwrap_or_else(|| crate::inline::escape(content));
        let lines = split_highlighted_lines(&body_html);
        let mut inner = String::with_capacity(body_html.len() + lines.len() * 40);
        for (idx, line_html) in lines.into_iter().enumerate() {
            let line_no = meta.start_line.saturating_add(idx);
            let hl_cls = if meta.is_line_highlighted(line_no) {
                " sorane-code-line-hl"
            } else {
                ""
            };
            if meta.linenos {
                let _ = writeln!(
                    inner,
                    "<span class=\"sorane-code-line{hl_cls}\" data-line=\"{line_no}\">{line_html}</span>"
                );
            } else {
                let _ = writeln!(
                    inner,
                    "<span class=\"sorane-code-line{hl_cls}\">{line_html}</span>"
                );
            }
        }
        let linenos_attr = if meta.linenos {
            " data-linenos=\"true\""
        } else {
            ""
        };
        format!("<pre class=\"sorane-code\"{linenos_attr}><code{lang_class}>{inner}</code></pre>\n")
    } else {
        let body_html = highlighted.unwrap_or_else(|| crate::inline::escape(content));
        format!("<pre class=\"sorane-code\"><code{lang_class}>{body_html}</code></pre>\n")
    };

    Some(match meta.title {
        Some(title) => format!(
            "<figure class=\"sorane-code-block\"><figcaption class=\"sorane-code-title\">{}</figcaption>\n{pre}</figure>\n",
            crate::inline::escape(&title)
        ),
        None => pre,
    })
}

/// Highlight a code fence body for a recognized language into HTML with `<span class="hl-*">`.
///
/// Returns `None` for unrecognized languages or payloads larger than 256 KiB.
pub(crate) fn highlight_code(language: &str, source: &str) -> Option<String> {
    if source.len() > MAX_HIGHLIGHT_BYTES {
        return None;
    }
    let lang = Lang::from_name(language)?;
    let mut out = String::with_capacity(source.len().saturating_mul(2));
    match lang {
        Lang::Spec(spec) => highlight_with_spec(source, spec, &mut out),
        Lang::Yaml => highlight_yaml(source, &mut out),
        Lang::Toml => highlight_toml(source, &mut out),
        Lang::Css { line_comments } => highlight_css(source, line_comments, &mut out),
        Lang::Markup => highlight_markup(source, &mut out),
        Lang::Diff => highlight_diff(source, &mut out),
        Lang::Markdown => highlight_markdown(source, &mut out),
        Lang::Dockerfile => highlight_dockerfile(source, &mut out),
        Lang::Shell => highlight_shell(source, &mut out),
    }
    Some(out)
}

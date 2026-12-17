// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::{Value, json};
use sorane_mark::{FenceSpec, fence_specs, lookup_fence_spec};

use super::utf16::Utf16Index;

fn spec_completion(spec: &FenceSpec, with_docs: bool) -> Value {
    let insert = if spec.requires_preview {
        format!("{} preview", spec.language)
    } else {
        spec.language.to_owned()
    };
    if with_docs {
        json!({
            "label": insert,
            "kind": 14,
            "detail": spec.summary,
            "documentation": {
                "kind": "markdown",
                "value": format_spec_markdown(spec)
            },
            "insertText": insert
        })
    } else {
        json!({
            "label": insert,
            "kind": 14,
            "detail": spec.summary,
            "insertText": insert
        })
    }
}

fn push_matching_attrs(
    items: &mut Vec<Value>,
    attrs: &[(&str, &str)],
    existing: &str,
    trailing_lower: &str,
    skip: &[(&str, &str)],
) {
    for &(attr_insert, attr_desc) in attrs {
        let key_part = attr_insert.split('=').next().unwrap_or(attr_insert);
        if has_attr_key(existing, key_part)
            || skip
                .iter()
                .any(|&(k, _)| k.split('=').next().unwrap_or(k) == key_part)
            || !attr_insert.to_ascii_lowercase().starts_with(trailing_lower)
        {
            continue;
        }
        items.push(json!({
            "label": attr_insert,
            "kind": 10,
            "detail": attr_desc,
            "insertText": attr_insert
        }));
    }
}

pub(super) fn fence_completions(text: &str, cursor: usize) -> Option<Vec<Value>> {
    let cursor = cursor.min(text.len());
    let line_start = text[..cursor].rfind(['\r', '\n']).map_or(0, |pos| pos + 1);
    if is_inside_open_fence(text, line_start) {
        return None;
    }
    let prefix = &text[line_start..cursor];
    let (_fence_offset, after_marker) = parse_fence_opener(prefix)?;
    let has_whitespace = after_marker.contains(char::is_whitespace);

    if !has_whitespace {
        let needle = after_marker.to_ascii_lowercase();
        let items = fence_specs()
            .iter()
            .filter(|spec| spec.language.starts_with(&needle))
            .map(|spec| spec_completion(spec, true))
            .collect();
        return Some(items);
    }

    let trimmed = after_marker.trim_start();
    let Some((lang, rest)) = split_first_word(trimmed) else {
        // Typed only whitespace after fence marker; offer all fence languages.
        let items = fence_specs()
            .iter()
            .map(|spec| spec_completion(spec, false))
            .collect();
        return Some(items);
    };

    let lang_base = lang.split('{').next().unwrap_or(lang);
    let trailing = if rest.ends_with(char::is_whitespace) {
        ""
    } else {
        rest.split_whitespace().next_back().unwrap_or("")
    };
    let existing = &rest[..rest.len() - trailing.len()];
    let trailing_lower = trailing.to_ascii_lowercase();

    const CODE_FENCE_ATTRS: &[(&str, &str)] = &[
        ("title=\"\"", "Custom code block header filename or title"),
        (
            "hl=\"\"",
            "Highlighted 1-based line numbers or ranges (e.g. \"2,4-6\")",
        ),
        ("linenos", "Show line numbers beside each code line"),
        (
            "start=",
            "Starting line number when line numbers are enabled (e.g. 10)",
        ),
    ];

    let mut items = Vec::new();
    let Some(spec) = lookup_fence_spec(lang_base) else {
        if lang_base.starts_with('{') {
            return None;
        }
        push_matching_attrs(&mut items, CODE_FENCE_ATTRS, existing, &trailing_lower, &[]);
        return (!items.is_empty()).then_some(items);
    };

    let has_preview_flag = existing.split_whitespace().any(|tok| tok == "preview");
    if spec.requires_preview && !has_preview_flag && "preview".starts_with(&trailing_lower) {
        items.push(json!({
            "label": "preview",
            "kind": 14,
            "detail": "Enable Sorane preview renderer for this fence",
            "insertText": "preview"
        }));
    }

    push_matching_attrs(&mut items, spec.attributes, existing, &trailing_lower, &[]);

    if spec.requires_preview && !has_preview_flag {
        push_matching_attrs(
            &mut items,
            CODE_FENCE_ATTRS,
            existing,
            &trailing_lower,
            spec.attributes,
        );
    }

    Some(items)
}

pub(super) fn fence_hover(text: &str, cursor: usize, index: &Utf16Index<'_>) -> Option<Value> {
    let cursor = cursor.min(text.len());
    let line_start = text[..cursor].rfind(['\r', '\n']).map_or(0, |pos| pos + 1);
    if is_inside_open_fence(text, line_start) {
        return None;
    }
    let raw_end = text[cursor..]
        .find(['\r', '\n'])
        .map_or(text.len(), |pos| cursor + pos);
    let line = &text[line_start..raw_end];
    let trimmed_len = line.len();
    let (info_rel_start, after_marker) = parse_fence_opener(line)?;
    let after_ws = after_marker.trim_start();
    let (lang, _) = split_first_word(after_ws)?;
    let spec = lookup_fence_spec(lang)?;

    let lang_rel_start = info_rel_start + (after_marker.len() - after_ws.len());
    let span_start = line_start + lang_rel_start;
    let span_end = line_start + trimmed_len;

    Some(json!({
        "contents": {
            "kind": "markdown",
            "value": format_spec_markdown(spec)
        },
        "range": index.span_to_range(span_start, span_end)
    }))
}

fn is_inside_open_fence(text: &str, target_line_start: usize) -> bool {
    let before = &text[..target_line_start.min(text.len())];
    let mut fence: Option<(u8, usize)> = None;
    for seg in before.split('\n') {
        for raw_line in seg.split('\r') {
            if let Some((fc, width)) = fence {
                let bytes = raw_line.as_bytes();
                let mut indent = 0usize;
                while indent < bytes.len() && indent < 3 && bytes[indent] == b' ' {
                    indent += 1;
                }
                let run = bytes[indent..].iter().take_while(|&&b| b == fc).count();
                if run >= width && raw_line[indent + run..].trim().is_empty() {
                    fence = None;
                }
            } else if parse_fence_opener(raw_line).is_some() {
                let trimmed = raw_line.trim_start_matches(' ');
                let fc = trimmed.as_bytes()[0];
                let width = trimmed.bytes().take_while(|&b| b == fc).count();
                fence = Some((fc, width));
            }
        }
    }
    fence.is_some()
}

fn parse_fence_opener(line: &str) -> Option<(usize, &str)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && i < 3 && bytes[i] == b' ' {
        i += 1;
    }
    let marker = *bytes.get(i)?;
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let marker_start = i;
    while i < bytes.len() && bytes[i] == marker {
        i += 1;
    }
    if i - marker_start < 3 {
        return None;
    }
    let after = &line[i..];
    if marker == b'`' && after.contains('`') {
        return None;
    }
    Some((i, after))
}

fn split_first_word(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.find(char::is_whitespace) {
        Some(idx) => Some((&trimmed[..idx], trimmed[idx..].trim_start())),
        None => Some((trimmed, "")),
    }
}

fn has_attr_key(existing: &str, key: &str) -> bool {
    existing.split_whitespace().any(|tok| {
        tok.split('=')
            .next()
            .is_some_and(|k| k.eq_ignore_ascii_case(key))
    })
}

fn format_spec_markdown(spec: &FenceSpec) -> String {
    let heading = if spec.requires_preview {
        format!("**`{} preview`**", spec.language)
    } else {
        format!("**`{}`**", spec.language)
    };
    let preview_note = if spec.requires_preview {
        "Requires explicit `preview` flag (bare fences remain ordinary code blocks)."
    } else {
        "Renders directly without a `preview` flag."
    };
    let mut md = format!("{heading}\n\n{}\n\n{preview_note}", spec.summary);
    if !spec.attributes.is_empty() {
        md.push_str("\n\n**Options:**");
        for &(attr, desc) in spec.attributes {
            md.push_str(&format!("\n- `{attr}`: {desc}"));
        }
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_and_asyncapi_do_not_require_preview_and_new_specs_exist() {
        let csv_items = fence_completions("```cs", 5).expect("csv completion");
        let csv_labels: Vec<&str> = csv_items
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        assert!(csv_labels.contains(&"csv"), "{csv_labels:?}");
        assert!(!csv_labels.contains(&"csv preview"), "{csv_labels:?}");

        let async_items = fence_completions("```async", 8).expect("asyncapi completion");
        let async_labels: Vec<&str> = async_items
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        assert!(async_labels.contains(&"asyncapi"), "{async_labels:?}");
        assert!(
            !async_labels.contains(&"asyncapi preview"),
            "{async_labels:?}"
        );

        for (lang, expect_preview) in [
            ("adr", false),
            ("dbml", false),
            ("browser", false),
            ("tsv", false),
            ("icalendar", true),
            ("typst", true),
            ("ttl", true),
            ("http-exchange", true),
        ] {
            let spec =
                lookup_fence_spec(lang).unwrap_or_else(|| panic!("missing FenceSpec for {lang}"));
            assert_eq!(
                spec.requires_preview, expect_preview,
                "wrong preview flag for {lang}"
            );
        }
    }

    #[test]
    fn ignores_completion_and_hover_on_closing_fence_line() {
        let doc = "# Heading\n\n```rust\nfn main() {}\n```";
        let closing_end = doc.len();
        assert_eq!(fence_completions(doc, closing_end), None);
        assert_eq!(fence_hover(doc, doc.len() - 1, &Utf16Index::new(doc)), None);

        let nested_like = "````markdown\n```csv\n````";
        let inner_line_end = "````markdown\n```csv".len();
        assert_eq!(fence_completions(nested_like, inner_line_end), None);
        assert_eq!(
            fence_hover(
                nested_like,
                inner_line_end - 2,
                &Utf16Index::new(nested_like)
            ),
            None
        );
    }
}

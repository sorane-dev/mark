// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{borrow::Cow, collections::BTreeMap, sync::LazyLock};

use regex::Regex;
use serde_json::{Map, Value};

use super::{Edition, Edits, Review, SelectedBody, critic::compose, select};
use crate::{Metadata, MetadataError, inline::escaped};

static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{[ \t]*([^\s{}]+)[ \t]*\}\}").expect("placeholder pattern"));

const MAX_EXPANDED_BYTES: usize = 1024 * 1024;

pub(super) fn expand<'a>(
    body: SelectedBody<'a>,
    mut review: Review,
    metadata: Option<&Metadata>,
    host_vars: &BTreeMap<String, Value>,
    edition: Edition<'_>,
) -> Result<(SelectedBody<'a>, Review), MetadataError> {
    let fm_vars = metadata
        .and_then(|m| m.values.get("vars"))
        .filter(|vars| vars.is_object());
    let Some(vars) = merge_vars(host_vars, fm_vars) else {
        return Ok((body, review));
    };
    if !body.text.contains("{{") && review.is_empty() {
        return Ok((body, review));
    }
    let mut edits = Edits {
        source: &body.text,
        ..Edits::default()
    };
    let mut generated = 0;
    for captures in PLACEHOLDER.captures_iter(&body.text) {
        let whole = captures.get(0).expect("whole placeholder");
        // Counters, references, and other Mark directives reserve the colon.
        if captures[1].contains(':') || escaped(&body.text, whole.start()) {
            continue;
        }
        let Some(value) = lookup(&vars, &captures[1]) else {
            continue;
        };
        generated += value.len();
        if generated > MAX_EXPANDED_BYTES {
            return Err(Edition {
                parent: Some(&body),
                ..edition
            }
            .error(whole.start(), "expanded variables exceed 1 MiB"));
        }
        edits.replace(whole.range(), &value);
    }
    let (out_body, mut out_review) = if edits.cursor == 0 {
        (body, review)
    } else {
        edits.copy_to(body.text.len());
        review.remap(&edits.spans);
        let expanded = SelectedBody {
            text: Cow::Owned(edits.text),
            spans: compose(&body.spans, edits.spans),
        };
        // Substitution can expose a publication marker at the start of a line
        // or assemble an inline redaction. Apply the same edition rules again.
        let checked = select(
            &expanded.text,
            &Edition {
                parent: Some(&expanded),
                start: 0,
                ..edition
            },
        )?;
        if let Cow::Owned(text) = checked.text {
            review.remap(&checked.spans);
            (
                SelectedBody {
                    text: Cow::Owned(text),
                    spans: compose(&expanded.spans, checked.spans),
                },
                review,
            )
        } else {
            (expanded, review)
        }
    };

    if !out_review.is_empty() {
        out_review.expand_vars(|text, escape_html| {
            let mut rev_edits = Edits {
                source: text,
                ..Edits::default()
            };
            for captures in PLACEHOLDER.captures_iter(text) {
                let whole = captures.get(0).expect("whole placeholder");
                if captures[1].contains(':') || escaped(text, whole.start()) {
                    continue;
                }
                let Some(value) = lookup(&vars, &captures[1]) else {
                    continue;
                };
                generated += value.len();
                if generated > MAX_EXPANDED_BYTES {
                    return Err(Edition {
                        parent: Some(&out_body),
                        ..edition
                    }
                    .error(0, "expanded variables exceed 1 MiB"));
                }
                if escape_html {
                    rev_edits.replace(whole.range(), &crate::inline::escape(&value));
                } else {
                    rev_edits.replace(whole.range(), &value);
                }
            }
            if rev_edits.cursor == 0 {
                Ok(None)
            } else {
                rev_edits.copy_to(text.len());
                Ok(Some(rev_edits.text))
            }
        })?;
    }

    Ok((out_body, out_review))
}

pub(crate) fn merge_vars(
    host_vars: &BTreeMap<String, Value>,
    fm_vars: Option<&Value>,
) -> Option<Value> {
    if host_vars.is_empty() {
        return fm_vars.cloned();
    }
    let mut merged: Map<String, Value> = host_vars
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if let Some(Value::Object(fm_map)) = fm_vars {
        merge_object_into(&mut merged, fm_map);
    }
    Some(Value::Object(merged))
}

fn merge_object_into(target: &mut Map<String, Value>, overrides: &Map<String, Value>) {
    for (key, value) in overrides {
        match (target.get_mut(key), value) {
            (Some(Value::Object(existing)), Value::Object(incoming)) => {
                merge_object_into(existing, incoming);
            }
            _ => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

fn lookup<'a>(vars: &'a Value, key: &str) -> Option<Cow<'a, str>> {
    let path = key.strip_prefix("vars.").unwrap_or(key);
    let value = path
        .split('.')
        .try_fold(vars, |node, part| node.as_object()?.get(part))?;
    match value {
        // A single placeholder can contribute to at most one source line.
        // Split Wasm identifies fence results by their original byte offsets.
        Value::String(s) if !s.contains(['\r', '\n']) => Some(Cow::Borrowed(s)),
        Value::Number(n) => Some(Cow::Owned(n.to_string())),
        Value::Bool(b) => Some(Cow::Borrowed(if *b { "true" } else { "false" })),
        _ => None,
    }
}

/// Expand `{{vars.*}}` / `{{key}}` placeholders inside front matter text while leaving
/// top-level YAML `vars:` / TOML `[vars]` definition blocks untouched.
pub(crate) fn expand_front_matter_text(
    fm: &str,
    metadata: Option<&Metadata>,
    host_vars: &BTreeMap<String, Value>,
) -> Result<String, MetadataError> {
    if !fm.contains("{{") {
        return Ok(fm.to_owned());
    }
    let fm_vars = metadata
        .and_then(|m| m.values.get("vars"))
        .filter(|vars| vars.is_object());
    let Some(vars) = merge_vars(host_vars, fm_vars) else {
        return Ok(fm.to_owned());
    };
    let is_toml = fm
        .strip_prefix('\u{feff}')
        .unwrap_or(fm)
        .trim_start()
        .starts_with("+++");
    let mut out = String::with_capacity(fm.len());
    let mut generated = 0usize;
    let mut in_vars_section = false;
    for (line_idx, line) in fm.split_inclusive('\n').enumerate() {
        let stripped = line.trim_end_matches(['\r', '\n']);
        let trimmed = stripped.trim();
        if is_toml {
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                let header = trimmed[1..trimmed.len() - 1].trim();
                in_vars_section = header == "vars" || header.starts_with("vars.");
                out.push_str(line);
                continue;
            }
        } else if !stripped.is_empty()
            && !stripped.starts_with([' ', '\t', '#'])
            && trimmed != "---"
            && trimmed != "..."
        {
            in_vars_section = trimmed == "vars:"
                || trimmed
                    .strip_prefix("vars")
                    .is_some_and(|r| r.trim_start().starts_with(':'));
            if in_vars_section {
                out.push_str(line);
                continue;
            }
        }
        if in_vars_section || !line.contains("{{") {
            out.push_str(line);
            continue;
        }
        let mut cursor = 0usize;
        for caps in PLACEHOLDER.captures_iter(line) {
            let whole = caps.get(0).expect("whole placeholder");
            if caps[1].contains(':') || escaped(line, whole.start()) {
                continue;
            }
            let Some(val) = lookup(&vars, &caps[1]) else {
                continue;
            };
            generated = generated.saturating_add(val.len());
            if generated > MAX_EXPANDED_BYTES {
                return Err(MetadataError {
                    format: if is_toml {
                        crate::MetadataFormat::Toml
                    } else {
                        crate::MetadataFormat::Yaml
                    },
                    message: format!(
                        "line {}: expanded front matter variables exceed 1 MiB",
                        line_idx + 1
                    ),
                });
            }
            out.push_str(&line[cursor..whole.start()]);
            out.push_str(&val);
            cursor = whole.end();
        }
        out.push_str(&line[cursor..]);
    }
    Ok(out)
}

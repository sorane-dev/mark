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

fn merge_vars(host_vars: &BTreeMap<String, Value>, fm_vars: Option<&Value>) -> Option<Value> {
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

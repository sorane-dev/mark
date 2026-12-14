// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::{Map, Value};

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::{
    MAX_SPEC_ROWS, Rendered, attribute, items, nonempty_attr, render_disclosure_view, repr,
    value_with_lang,
};

struct PatchStep<'a> {
    op: &'a str,
    path: &'a str,
    from: Option<&'a str>,
    value: Option<&'a Value>,
}

pub(super) fn render_json_patch(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, true)?;
    let include_source = parse_include_source(attrs)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "JSON Patch (RFC 6902)".into());
    let op_filter = attribute(attrs, "op");
    if let Some(ref want) = op_filter
        && !matches!(
            want.as_str(),
            "add" | "remove" | "replace" | "move" | "copy" | "test"
        )
    {
        return Err("expected op=add, remove, replace, move, copy, or test".into());
    }

    let (root, src_lang) = value_with_lang(source)?;
    let (target_opt, raw_ops): (Option<&Value>, &[Value]) = if let Some(arr) = root.as_array() {
        (None, arr.as_slice())
    } else if let Some(obj) = root.as_object() {
        let ops = obj
            .get("patch")
            .and_then(Value::as_array)
            .ok_or("expected a JSON Patch array or an object with a 'patch' array")?;
        (obj.get("target"), ops.as_slice())
    } else {
        return Err("expected a JSON Patch array or object".into());
    };

    if raw_ops.is_empty() || raw_ops.len() > MAX_SPEC_ROWS {
        return Err("JSON Patch requires 1–1024 operations".into());
    }

    let mut steps = Vec::with_capacity(raw_ops.len());
    for (idx, item) in raw_ops.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("patch operation #{} must be an object", idx + 1))?;
        let op = obj
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("patch operation #{} missing 'op'", idx + 1))?;
        let path = obj
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("patch operation #{} missing 'path'", idx + 1))?;
        parse_rfc6901_pointer(path)
            .map_err(|e| format!("operation #{} invalid path '{}': {e}", idx + 1, path))?;

        let from = match op {
            "add" | "replace" | "test" => {
                if !obj.contains_key("value") {
                    return Err(format!("'{op}' operation #{} requires 'value'", idx + 1));
                }
                None
            }
            "remove" => None,
            "move" | "copy" => {
                let f = obj
                    .get("from")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("'{op}' operation #{} requires 'from'", idx + 1))?;
                parse_rfc6901_pointer(f)
                    .map_err(|e| format!("operation #{} invalid from '{}': {e}", idx + 1, f))?;
                if op == "move" && is_strict_or_same_prefix(f, path) && f != path {
                    return Err(format!(
                        "'move' operation #{} cannot move '{f}' into its own descendant '{path}'",
                        idx + 1
                    ));
                }
                Some(f)
            }
            _ => {
                return Err(format!(
                    "unsupported JSON Patch op '{op}' at operation #{}",
                    idx + 1
                ));
            }
        };

        steps.push(PatchStep {
            op,
            path,
            from,
            value: obj.get("value"),
        });
    }

    let (sim_status, sim_output) = if let Some(target) = target_opt {
        let mut doc = target.clone();
        match apply_all_patch_steps(&mut doc, &steps) {
            Ok(()) => ("Applied cleanly".to_owned(), summarize_value(&doc)),
            Err(err) => (format!("Simulation failed: {err}"), String::new()),
        }
    } else {
        (String::new(), String::new())
    };

    let entries_list: Vec<Entry> = steps
        .iter()
        .enumerate()
        .filter(|(_, s)| op_filter.as_deref().is_none_or(|want| want == s.op))
        .map(|(idx, s)| {
            let val_text = s.value.map(summarize_value).unwrap_or_default();
            Entry {
                name: format!("#{} {}", idx + 1, s.op),
                cells: vec![
                    Cell::Text(if s.path.is_empty() {
                        "(root)".into()
                    } else {
                        s.path.to_owned()
                    }),
                    Cell::Text(s.from.unwrap_or("").to_owned()),
                    Cell::Text(val_text),
                ],
            }
        })
        .collect();

    let mut sections = Vec::new();
    if !entries_list.is_empty() {
        sections.push(Section {
            title: "Operations".into(),
            columns: vec!["Op".into(), "Path".into(), "From".into(), "Value".into()],
            entries: entries_list,
        });
    }
    if !sim_output.is_empty() {
        sections.push(Section {
            title: "Simulation result".into(),
            columns: vec!["Check".into(), "Value".into()],
            entries: vec![Entry {
                name: "Result".into(),
                cells: vec![Cell::Text(sim_output)],
            }],
        });
    }

    let count_str = steps.len().to_string();
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: src_lang,
        source_label: source_label_for_lang("json-patch"),
        include_source,
    };
    let overview = [
        ("Standard", "RFC 6902"),
        ("Operations", count_str.as_str()),
        ("Target simulation", sim_status.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

pub(super) fn render_merge_patch(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, true)?;
    let include_source = parse_include_source(attrs)?;
    let title =
        nonempty_attr(attrs, "title").unwrap_or_else(|| "JSON Merge Patch (RFC 7396)".into());

    let (root, src_lang) = value_with_lang(source)?;
    let obj = root
        .as_object()
        .ok_or("expected a JSON Merge Patch object")?;

    let (target_opt, patch_val): (Option<&Value>, &Value) =
        if obj.get("patch").is_some_and(Value::is_object)
            && obj.keys().all(|k| k == "patch" || k == "target")
        {
            (obj.get("target"), &obj["patch"])
        } else {
            (None, &root)
        };

    let mut flat_ops = Vec::new();
    collect_merge_ops(patch_val, "", 0, &mut flat_ops)?;

    let (sim_status, sim_output) = if let Some(target) = target_opt {
        let mut doc = target.clone();
        apply_merge_patch(&mut doc, patch_val);
        ("Applied cleanly".to_owned(), summarize_value(&doc))
    } else {
        (String::new(), String::new())
    };

    let entries_list: Vec<Entry> = flat_ops
        .iter()
        .map(|(path, action, val)| Entry {
            name: if path.is_empty() {
                "(root)".into()
            } else {
                path.clone()
            },
            cells: vec![Cell::Text((*action).to_owned()), Cell::Text(val.clone())],
        })
        .collect();

    let mut sections = Vec::new();
    if !entries_list.is_empty() {
        sections.push(Section {
            title: "Leaf changes".into(),
            columns: vec!["Pointer".into(), "Action".into(), "Value".into()],
            entries: entries_list,
        });
    }
    if !sim_output.is_empty() {
        sections.push(Section {
            title: "Simulation result".into(),
            columns: vec!["Check".into(), "Value".into()],
            entries: vec![Entry {
                name: "Result".into(),
                cells: vec![Cell::Text(sim_output)],
            }],
        });
    }

    let change_count = flat_ops.len().to_string();
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: src_lang,
        source_label: source_label_for_lang("json-merge-patch"),
        include_source,
    };
    let overview = [
        ("Standard", "RFC 7396"),
        ("Leaf changes", change_count.as_str()),
        ("Target simulation", sim_status.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

fn collect_merge_ops(
    patch: &Value,
    prefix: &str,
    depth: usize,
    out: &mut Vec<(String, &'static str, String)>,
) -> Result<(), String> {
    if depth > 16 {
        return Err("JSON Merge Patch nesting exceeds 16 levels".into());
    }
    if let Some(map) = patch.as_object() {
        if map.is_empty() {
            if out.len() >= MAX_SPEC_ROWS {
                return Err("JSON Merge Patch exceeds 1024 entries".into());
            }
            out.push((prefix.to_owned(), "set empty object", "{}".into()));
            return Ok(());
        }
        for (key, val) in map {
            let escaped = key.replace('~', "~0").replace('/', "~1");
            let next_path = format!("{prefix}/{escaped}");
            match val {
                Value::Null => {
                    if out.len() >= MAX_SPEC_ROWS {
                        return Err("JSON Merge Patch exceeds 1024 entries".into());
                    }
                    out.push((next_path, "delete", "null".into()));
                }
                Value::Array(_) => {
                    if out.len() >= MAX_SPEC_ROWS {
                        return Err("JSON Merge Patch exceeds 1024 entries".into());
                    }
                    out.push((next_path, "replace array", summarize_value(val)));
                }
                Value::Object(_) => collect_merge_ops(val, &next_path, depth + 1, out)?,
                _ => {
                    if out.len() >= MAX_SPEC_ROWS {
                        return Err("JSON Merge Patch exceeds 1024 entries".into());
                    }
                    out.push((next_path, "set", summarize_value(val)));
                }
            }
        }
    } else {
        if out.len() >= MAX_SPEC_ROWS {
            return Err("JSON Merge Patch exceeds 1024 entries".into());
        }
        out.push((prefix.to_owned(), "replace", summarize_value(patch)));
    }
    Ok(())
}

fn apply_merge_patch(target: &mut Value, patch: &Value) {
    if let Some(patch_obj) = patch.as_object() {
        if !target.is_object() {
            *target = Value::Object(Map::new());
        }
        let target_obj = target.as_object_mut().expect("object guaranteed");
        for (key, val) in patch_obj {
            if val.is_null() {
                target_obj.remove(key);
            } else {
                let child = target_obj.entry(key.clone()).or_insert(Value::Null);
                apply_merge_patch(child, val);
            }
        }
    } else {
        *target = patch.clone();
    }
}

fn is_strict_or_same_prefix(from: &str, path: &str) -> bool {
    if from.is_empty() {
        return true;
    }
    path == from || path.starts_with(&format!("{from}/"))
}

fn parse_rfc6901_pointer(pointer: &str) -> Result<Vec<String>, String> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    let Some(rest) = pointer.strip_prefix('/') else {
        return Err("non-empty JSON pointer must start with '/'".into());
    };
    let mut tokens = Vec::new();
    for raw in rest.split('/') {
        let mut decoded = String::with_capacity(raw.len());
        let mut chars = raw.chars();
        while let Some(ch) = chars.next() {
            if ch == '~' {
                match chars.next() {
                    Some('0') => decoded.push('~'),
                    Some('1') => decoded.push('/'),
                    _ => return Err(format!("invalid '~' escape in pointer segment '{raw}'")),
                }
            } else {
                decoded.push(ch);
            }
        }
        tokens.push(decoded);
    }
    Ok(tokens)
}

fn parse_array_index(token: &str) -> Result<usize, String> {
    if token.len() > 1 && token.starts_with('0') {
        return Err(format!("leading zeros disallowed in array index '{token}'"));
    }
    token
        .parse::<usize>()
        .map_err(|_| format!("invalid array index '{token}'"))
}

fn apply_all_patch_steps(doc: &mut Value, steps: &[PatchStep<'_>]) -> Result<(), String> {
    for (idx, step) in steps.iter().enumerate() {
        apply_single_step(doc, step).map_err(|e| format!("step {} ({}): {e}", idx + 1, step.op))?;
    }
    Ok(())
}

fn apply_single_step(doc: &mut Value, step: &PatchStep<'_>) -> Result<(), String> {
    match step.op {
        "add" => {
            let val = step.value.expect("validated value").clone();
            add_at_pointer(doc, step.path, val)
        }
        "remove" => {
            let _ = remove_at_pointer(doc, step.path)?;
            Ok(())
        }
        "replace" => {
            let val = step.value.expect("validated value").clone();
            replace_at_pointer(doc, step.path, val)
        }
        "move" => {
            let from = step.from.expect("validated from");
            if from == step.path {
                return Ok(());
            }
            let moved = remove_at_pointer(doc, from)?;
            add_at_pointer(doc, step.path, moved)
        }
        "copy" => {
            let from = step.from.expect("validated from");
            let copied = get_at_pointer(doc, from)?.clone();
            add_at_pointer(doc, step.path, copied)
        }
        "test" => {
            let expected = step.value.expect("validated value");
            let actual = get_at_pointer(doc, step.path)?;
            if actual != expected {
                return Err(format!(
                    "expected {}, found {}",
                    summarize_value(expected),
                    summarize_value(actual)
                ));
            }
            Ok(())
        }
        other => Err(format!("unknown op {other}")),
    }
}

fn resolve_parent_mut<'a>(
    mut doc: &'a mut Value,
    tokens: &[String],
) -> Result<&'a mut Value, String> {
    for token in tokens {
        doc = match doc {
            Value::Object(map) => map
                .get_mut(token)
                .ok_or_else(|| format!("missing object key '{token}'"))?,
            Value::Array(arr) => {
                let idx = parse_array_index(token)?;
                arr.get_mut(idx)
                    .ok_or_else(|| format!("array index {idx} out of bounds"))?
            }
            _ => return Err("cannot traverse into non-container value".into()),
        };
    }
    Ok(doc)
}

fn get_at_pointer<'a>(mut doc: &'a Value, pointer: &str) -> Result<&'a Value, String> {
    let tokens = parse_rfc6901_pointer(pointer)?;
    for token in &tokens {
        doc = match doc {
            Value::Object(map) => map
                .get(token)
                .ok_or_else(|| format!("missing object key '{token}'"))?,
            Value::Array(arr) => {
                let idx = parse_array_index(token)?;
                arr.get(idx)
                    .ok_or_else(|| format!("array index {idx} out of bounds"))?
            }
            _ => return Err("cannot traverse into non-container value".into()),
        };
    }
    Ok(doc)
}

fn add_at_pointer(doc: &mut Value, pointer: &str, value: Value) -> Result<(), String> {
    let tokens = parse_rfc6901_pointer(pointer)?;
    if tokens.is_empty() {
        *doc = value;
        return Ok(());
    }
    let (last, parent_tokens) = tokens.split_last().expect("non-empty tokens");
    let parent = resolve_parent_mut(doc, parent_tokens)?;
    match parent {
        Value::Object(map) => {
            map.insert(last.clone(), value);
            Ok(())
        }
        Value::Array(arr) => {
            if last == "-" {
                arr.push(value);
                Ok(())
            } else {
                let idx = parse_array_index(last)?;
                if idx > arr.len() {
                    return Err(format!("array index {idx} out of bounds"));
                }
                arr.insert(idx, value);
                Ok(())
            }
        }
        _ => Err("cannot add to non-container target".into()),
    }
}

fn remove_at_pointer(doc: &mut Value, pointer: &str) -> Result<Value, String> {
    let tokens = parse_rfc6901_pointer(pointer)?;
    if tokens.is_empty() {
        return Err("cannot remove root document".into());
    }
    let (last, parent_tokens) = tokens.split_last().expect("non-empty tokens");
    let parent = resolve_parent_mut(doc, parent_tokens)?;
    match parent {
        Value::Object(map) => map
            .remove(last)
            .ok_or_else(|| format!("missing key '{last}'")),
        Value::Array(arr) => {
            let idx = parse_array_index(last)?;
            if idx >= arr.len() {
                return Err(format!("array index {idx} out of bounds"));
            }
            Ok(arr.remove(idx))
        }
        _ => Err("cannot remove from non-container target".into()),
    }
}

fn replace_at_pointer(doc: &mut Value, pointer: &str, value: Value) -> Result<(), String> {
    let tokens = parse_rfc6901_pointer(pointer)?;
    if tokens.is_empty() {
        *doc = value;
        return Ok(());
    }
    let (last, parent_tokens) = tokens.split_last().expect("non-empty tokens");
    let parent = resolve_parent_mut(doc, parent_tokens)?;
    match parent {
        Value::Object(map) => {
            let slot = map
                .get_mut(last)
                .ok_or_else(|| format!("missing key '{last}'"))?;
            *slot = value;
            Ok(())
        }
        Value::Array(arr) => {
            let idx = parse_array_index(last)?;
            let slot = arr
                .get_mut(idx)
                .ok_or_else(|| format!("array index {idx} out of bounds"))?;
            *slot = value;
            Ok(())
        }
        _ => Err("cannot replace non-container child".into()),
    }
}

fn summarize_value(value: &Value) -> String {
    let rendered = match value {
        Value::String(_) => serde_json::to_string(value).unwrap_or_default(),
        Value::Array(arr) if arr.len() > 8 => format!("[{} items]", items(value).count()),
        _ => repr(value),
    };
    if rendered.chars().count() > 140 {
        let mut out: String = rendered.chars().take(139).collect();
        out.push('…');
        out
    } else {
        rendered
    }
}

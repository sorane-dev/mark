// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::{Map, Value};

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::{
    MAX_SPEC_ROWS, Rendered, attribute, nonempty_attr, render_disclosure_view, repr,
    value_with_lang,
};

struct PatchStep<'a> {
    op: &'a str,
    path: &'a str,
    path_tokens: Vec<String>,
    from: Option<&'a str>,
    from_tokens: Option<Vec<String>>,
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
        let path_tokens = parse_rfc6901_pointer(path)
            .map_err(|e| format!("operation #{} invalid path '{}': {e}", idx + 1, path))?;

        let (from, from_tokens) = match op {
            "add" | "replace" | "test" => {
                if !obj.contains_key("value") {
                    return Err(format!("'{op}' operation #{} requires 'value'", idx + 1));
                }
                (None, None)
            }
            "remove" => (None, None),
            "move" | "copy" => {
                let f = obj
                    .get("from")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("'{op}' operation #{} requires 'from'", idx + 1))?;
                let ft = parse_rfc6901_pointer(f)
                    .map_err(|e| format!("operation #{} invalid from '{}': {e}", idx + 1, f))?;
                if op == "move" && is_strict_or_same_prefix(f, path) && f != path {
                    return Err(format!(
                        "'move' operation #{} cannot move '{f}' into its own descendant '{path}'",
                        idx + 1
                    ));
                }
                (Some(f), Some(ft))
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
            path_tokens,
            from,
            from_tokens,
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
            let mut next_path = String::with_capacity(prefix.len() + 1 + key.len());
            next_path.push_str(prefix);
            next_path.push('/');
            for ch in key.chars() {
                match ch {
                    '~' => next_path.push_str("~0"),
                    '/' => next_path.push_str("~1"),
                    _ => next_path.push(ch),
                }
            }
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
            } else if let Some(child) = target_obj.get_mut(key) {
                apply_merge_patch(child, val);
            } else {
                let mut child = Value::Null;
                apply_merge_patch(&mut child, val);
                target_obj.insert(key.clone(), child);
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
    path.strip_prefix(from)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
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
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid array index '{token}'"));
    }
    if token.len() > 1 && token.starts_with('0') {
        return Err(format!("leading zeros disallowed in array index '{token}'"));
    }
    token
        .parse::<usize>()
        .map_err(|_| format!("invalid array index '{token}'"))
}

const MAX_SIMULATED_NODES: usize = 16_384;

fn count_value_nodes_capped(value: &Value, budget: usize) -> Option<usize> {
    let mut stack = vec![value];
    let mut count = 0usize;
    while let Some(node) = stack.pop() {
        count += 1;
        if count > budget {
            return None;
        }
        match node {
            Value::Array(arr) => stack.extend(arr.iter()),
            Value::Object(map) => stack.extend(map.values()),
            _ => {}
        }
    }
    Some(count)
}

fn replaced_target_nodes(doc: &Value, tokens: &[String], budget: usize) -> usize {
    if tokens.is_empty() {
        return count_value_nodes_capped(doc, budget).unwrap_or(0);
    }
    let Some((last, parent_tokens)) = tokens.split_last() else {
        return 0;
    };
    let mut cur = doc;
    for tok in parent_tokens {
        cur = match cur {
            Value::Object(map) => match map.get(tok) {
                Some(v) => v,
                None => return 0,
            },
            Value::Array(arr) => match parse_array_index(tok).ok().and_then(|i| arr.get(i)) {
                Some(v) => v,
                None => return 0,
            },
            _ => return 0,
        };
    }
    if let Value::Object(map) = cur
        && let Some(existing) = map.get(last)
    {
        count_value_nodes_capped(existing, budget).unwrap_or(0)
    } else {
        0
    }
}

fn rfc6902_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(ba), Value::Bool(bb)) => ba == bb,
        (Value::Number(na), Value::Number(nb)) => json_numbers_eq(na, nb),
        (Value::String(sa), Value::String(sb)) => sa == sb,
        (Value::Array(aa), Value::Array(ab)) => {
            aa.len() == ab.len() && aa.iter().zip(ab.iter()).all(|(x, y)| rfc6902_eq(x, y))
        }
        (Value::Object(oa), Value::Object(ob)) => {
            oa.len() == ob.len()
                && oa
                    .iter()
                    .all(|(k, va)| ob.get(k).is_some_and(|vb| rfc6902_eq(va, vb)))
        }
        _ => false,
    }
}

fn json_numbers_eq(a: &serde_json::Number, b: &serde_json::Number) -> bool {
    if let (Some(ia), Some(ib)) = (a.as_i64(), b.as_i64()) {
        return ia == ib;
    }
    if let (Some(ua), Some(ub)) = (a.as_u64(), b.as_u64()) {
        return ua == ub;
    }
    if (a.as_i64().is_some() && b.as_u64().is_some())
        || (a.as_u64().is_some() && b.as_i64().is_some())
    {
        return false;
    }
    let int_vs_float = |i: i128, f: f64| -> bool {
        if !f.is_finite() || f.fract() != 0.0 {
            return false;
        }
        if f < (i64::MIN as f64) || f > (u64::MAX as f64) {
            return false;
        }
        let fi = f as i128;
        fi == i && (fi as f64) == f
    };
    match (
        a.as_i64()
            .map(i128::from)
            .or_else(|| a.as_u64().map(i128::from)),
        b.as_i64()
            .map(i128::from)
            .or_else(|| b.as_u64().map(i128::from)),
    ) {
        (Some(ia), None) => b.as_f64().is_some_and(|fb| int_vs_float(ia, fb)),
        (None, Some(ib)) => a.as_f64().is_some_and(|fa| int_vs_float(ib, fa)),
        (None, None) => match (a.as_f64(), b.as_f64()) {
            (Some(fa), Some(fb)) => fa == fb,
            _ => a == b,
        },
        _ => unreachable!(),
    }
}

fn apply_all_patch_steps(doc: &mut Value, steps: &[PatchStep<'_>]) -> Result<(), String> {
    let mut total_nodes = count_value_nodes_capped(doc, MAX_SIMULATED_NODES)
        .ok_or_else(|| format!("target document exceeds {MAX_SIMULATED_NODES} JSON nodes"))?;
    for (idx, step) in steps.iter().enumerate() {
        apply_single_step(doc, step, &mut total_nodes)
            .map_err(|e| format!("step {} ({}): {e}", idx + 1, step.op))?;
    }
    Ok(())
}

fn apply_single_step(
    doc: &mut Value,
    step: &PatchStep<'_>,
    total_nodes: &mut usize,
) -> Result<(), String> {
    match step.op {
        "add" => {
            let raw_val = step.value.expect("validated value");
            let added = count_value_nodes_capped(raw_val, MAX_SIMULATED_NODES)
                .ok_or_else(|| "patch value exceeds simulated document size limit".to_owned())?;
            if total_nodes.saturating_add(added) <= MAX_SIMULATED_NODES {
                let overwritten = add_at_pointer(doc, &step.path_tokens, raw_val.clone())?;
                let replaced = overwritten
                    .as_ref()
                    .and_then(|v| count_value_nodes_capped(v, *total_nodes))
                    .unwrap_or(0);
                *total_nodes = total_nodes.saturating_sub(replaced).saturating_add(added);
                Ok(())
            } else {
                let replaced = replaced_target_nodes(doc, &step.path_tokens, *total_nodes);
                let next_total = total_nodes.saturating_sub(replaced).saturating_add(added);
                if next_total > MAX_SIMULATED_NODES {
                    return Err(format!(
                        "simulated document exceeds {MAX_SIMULATED_NODES} JSON nodes"
                    ));
                }
                add_at_pointer(doc, &step.path_tokens, raw_val.clone())?;
                *total_nodes = next_total;
                Ok(())
            }
        }
        "remove" => {
            let removed = remove_at_pointer(doc, &step.path_tokens)?;
            if let Some(n) = count_value_nodes_capped(&removed, *total_nodes) {
                *total_nodes = total_nodes.saturating_sub(n);
            }
            Ok(())
        }
        "replace" => {
            let raw_val = step.value.expect("validated value");
            let added = count_value_nodes_capped(raw_val, MAX_SIMULATED_NODES)
                .ok_or_else(|| "patch value exceeds simulated document size limit".to_owned())?;
            let slot = get_mut_at_pointer(doc, &step.path_tokens)?;
            let old_nodes = count_value_nodes_capped(slot, *total_nodes).unwrap_or(0);
            if total_nodes.saturating_sub(old_nodes).saturating_add(added) > MAX_SIMULATED_NODES {
                return Err(format!(
                    "simulated document exceeds {MAX_SIMULATED_NODES} JSON nodes"
                ));
            }
            *slot = raw_val.clone();
            *total_nodes = total_nodes.saturating_sub(old_nodes).saturating_add(added);
            Ok(())
        }
        "move" => {
            let from = step.from.expect("validated from");
            let from_tokens = step.from_tokens.as_deref().expect("validated from tokens");
            if from == step.path {
                let _ = get_at_pointer(doc, from_tokens)?;
                return Ok(());
            }
            let moved = remove_at_pointer(doc, from_tokens)?;
            if let Some(overwritten) = add_at_pointer(doc, &step.path_tokens, moved)?
                && let Some(n) = count_value_nodes_capped(&overwritten, *total_nodes)
            {
                *total_nodes = total_nodes.saturating_sub(n);
            }
            Ok(())
        }
        "copy" => {
            let from = step.from.expect("validated from");
            let from_tokens = step.from_tokens.as_deref().expect("validated from tokens");
            if is_strict_or_same_prefix(from, step.path) && from != step.path {
                return Err(format!(
                    "cannot copy '{from}' into its own descendant '{}'",
                    step.path
                ));
            }
            let src = get_at_pointer(doc, from_tokens)?;
            let replaced = replaced_target_nodes(doc, &step.path_tokens, *total_nodes);
            let base = total_nodes.saturating_sub(replaced);
            let remaining = MAX_SIMULATED_NODES.saturating_sub(base);
            let added = count_value_nodes_capped(src, remaining).ok_or_else(|| {
                format!("simulated document exceeds {MAX_SIMULATED_NODES} JSON nodes")
            })?;
            let copied = src.clone();
            add_at_pointer(doc, &step.path_tokens, copied)?;
            *total_nodes = base + added;
            Ok(())
        }
        "test" => {
            let expected = step.value.expect("validated value");
            let actual = get_at_pointer(doc, &step.path_tokens)?;
            if !rfc6902_eq(actual, expected) {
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

fn get_at_pointer<'a>(mut doc: &'a Value, tokens: &[String]) -> Result<&'a Value, String> {
    for token in tokens {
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

fn get_mut_at_pointer<'a>(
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

fn add_at_pointer(
    doc: &mut Value,
    tokens: &[String],
    value: Value,
) -> Result<Option<Value>, String> {
    if tokens.is_empty() {
        let old = std::mem::replace(doc, value);
        return Ok(Some(old));
    }
    let (last, parent_tokens) = tokens.split_last().expect("non-empty tokens");
    let parent = resolve_parent_mut(doc, parent_tokens)?;
    match parent {
        Value::Object(map) => Ok(map.insert(last.clone(), value)),
        Value::Array(arr) => {
            if last == "-" {
                arr.push(value);
                Ok(None)
            } else {
                let idx = parse_array_index(last)?;
                if idx > arr.len() {
                    return Err(format!("array index {idx} out of bounds"));
                }
                arr.insert(idx, value);
                Ok(None)
            }
        }
        _ => Err("cannot add to non-container target".into()),
    }
}

fn remove_at_pointer(doc: &mut Value, tokens: &[String]) -> Result<Value, String> {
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

fn summarize_value(value: &Value) -> String {
    let mut rendered = match value {
        Value::Null => "null".into(),
        Value::String(_) => serde_json::to_string(value).unwrap_or_default(),
        Value::Array(arr) if arr.len() > 8 => format!("[{} items]", arr.len()),
        Value::Object(map) if map.len() > 16 => format!("{{{} keys}}", map.len()),
        _ => repr(value),
    };
    let mut ci = rendered.char_indices();
    if let Some((cut, _)) = ci.nth(139)
        && ci.next().is_some()
    {
        rendered.truncate(cut);
        rendered.push('…');
    }
    rendered
}

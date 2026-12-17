// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::config::{mask_secret_if_sensitive, parse_mask_attr};
use super::{
    MAX_SPEC_ROWS, Rendered, attribute, entries, items, join_nonempty, nonempty_attr,
    render_disclosure_view, text, value_with_lang,
};

const MAX_DIFF_ATTRS: usize = 16;

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, true)?;
    let include_source = parse_include_source(attrs)?;
    let mask = parse_mask_attr(attrs)?;
    let show_noop = parse_noop_attr(attrs)?;
    let action_filter = attribute(attrs, "action");
    let custom_title = nonempty_attr(attrs, "title");

    let (root, src_lang) = value_with_lang(source)?;
    let obj = root
        .as_object()
        .ok_or("expected a Terraform plan JSON/YAML object")?;

    let resource_changes = match obj.get("resource_changes") {
        Some(Value::Array(arr)) => Some(arr.as_slice()),
        Some(_) => return Err("Terraform plan 'resource_changes' must be an array".into()),
        None => None,
    };
    let output_changes = match obj.get("output_changes") {
        Some(Value::Object(map)) => Some(map),
        Some(_) => return Err("Terraform plan 'output_changes' must be an object".into()),
        None => None,
    };
    if resource_changes.is_none() && output_changes.is_none() {
        return Err("Terraform plan requires 'resource_changes' or 'output_changes'".into());
    }

    let resource_slice = resource_changes.unwrap_or(&[]);
    if resource_slice.len() > MAX_SPEC_ROWS {
        return Err("Terraform plan exceeds 1024 resource changes".into());
    }
    let output_count = output_changes.map_or(0, serde_json::Map::len);
    if output_count > MAX_SPEC_ROWS {
        return Err("Terraform plan exceeds 1024 output changes".into());
    }

    let tf_version = text(&root["terraform_version"]);
    let format_version = text(&root["format_version"]);
    let title = custom_title.unwrap_or_else(|| {
        if tf_version.is_empty() {
            "Terraform plan".into()
        } else {
            format!("Terraform plan (v{tf_version})")
        }
    });

    let mut add_count = 0usize;
    let mut change_count = 0usize;
    let mut replace_count = 0usize;
    let mut destroy_count = 0usize;
    let mut read_count = 0usize;
    let mut noop_count = 0usize;
    let mut masked_count = 0usize;

    let mut resource_entries = Vec::new();

    for (idx, rc) in resource_slice.iter().enumerate() {
        let rc_obj = rc
            .as_object()
            .ok_or_else(|| format!("resource_changes[{idx}] must be an object"))?;
        let address = rc_obj
            .get("address")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let rtype = rc_obj.get("type").and_then(Value::as_str).unwrap_or("");
                let rname = rc_obj.get("name").and_then(Value::as_str).unwrap_or("");
                join_nonempty(&[rtype, rname], ".")
            });
        let address = if address.is_empty() {
            format!("resource #{idx}")
        } else {
            address
        };
        let resource_type = rc_obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mode = rc_obj
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("managed");
        let change = rc_obj
            .get("change")
            .and_then(Value::as_object)
            .ok_or_else(|| format!("resource_changes[{idx}] missing 'change' object"))?;

        let (action_key, action_label) = classify_actions(change.get("actions"));
        match action_key.as_str() {
            "create" => add_count += 1,
            "update" => change_count += 1,
            "replace" => replace_count += 1,
            "delete" => destroy_count += 1,
            "read" => read_count += 1,
            "no-op" => noop_count += 1,
            _ => change_count += 1,
        }

        if !matches_action_filter(&action_key, action_filter.as_deref(), show_noop) {
            continue;
        }

        let replace_attrs = collect_replace_attrs(change.get("replace_paths"));
        let diff_summary = summarize_resource_diff(
            change,
            &action_key,
            &replace_attrs,
            rc_obj.get("action_reason").and_then(Value::as_str),
            mask,
            &mut masked_count,
        );
        let type_display = if mode != "managed" && !mode.is_empty() && !resource_type.is_empty() {
            format!("{mode}.{resource_type}")
        } else {
            resource_type.to_owned()
        };

        resource_entries.push(Entry {
            name: address,
            cells: vec![
                Cell::Text(action_label),
                Cell::Text(type_display),
                Cell::Text(diff_summary),
            ],
        });
    }

    let mut output_entries = Vec::new();
    if let Some(outputs) = output_changes {
        for (out_name, out_val) in outputs {
            let change = out_val
                .as_object()
                .ok_or_else(|| format!("output_changes['{out_name}'] must be an object"))?;
            let (action_key, action_label) = classify_actions(change.get("actions"));
            if !matches_action_filter(&action_key, action_filter.as_deref(), show_noop) {
                continue;
            }
            let summary =
                summarize_output_diff(out_name, change, &action_key, mask, &mut masked_count);
            output_entries.push(Entry {
                name: out_name.clone(),
                cells: vec![Cell::Text(action_label), Cell::Text(summary)],
            });
        }
    }

    let mut sections = Vec::new();
    if !resource_entries.is_empty() {
        sections.push(Section {
            title: "Resource changes".into(),
            columns: vec![
                "Resource".into(),
                "Action".into(),
                "Type".into(),
                "Changes".into(),
            ],
            entries: resource_entries,
        });
    }
    if !output_entries.is_empty() {
        sections.push(Section {
            title: "Output changes".into(),
            columns: vec!["Output".into(), "Action".into(), "Value".into()],
            entries: output_entries,
        });
    }

    let mut summary_parts = vec![
        format!("{add_count} to add"),
        format!("{change_count} to change"),
    ];
    if replace_count > 0 {
        summary_parts.push(format!("{replace_count} to replace"));
    }
    summary_parts.push(format!("{destroy_count} to destroy"));
    if read_count > 0 {
        summary_parts.push(format!("{read_count} to read"));
    }
    if noop_count > 0 {
        summary_parts.push(format!("{noop_count} unchanged"));
    }
    let summary = summary_parts.join(", ");

    let destructive = destroy_count + replace_count;
    let risk_note = if destructive > 0 {
        format!("Destructive changes ({destructive})")
    } else {
        String::new()
    };
    let masked_note = if masked_count > 0 {
        format!("{masked_count} sensitive values")
    } else {
        String::new()
    };

    let overview = [
        ("Terraform", tf_version),
        ("Format", format_version),
        ("Summary", summary.as_str()),
        ("Risk", risk_note.as_str()),
        ("Masked", masked_note.as_str()),
    ];

    Ok(render_disclosure_view(
        layout,
        &RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang: src_lang,
            source_label: source_label_for_lang("tfplan"),
            include_source,
        },
        &overview,
        &sections,
    ))
}

fn parse_noop_attr(attrs: &str) -> Result<bool, String> {
    match attribute(attrs, "noop").as_deref() {
        None | Some("false") => Ok(false),
        Some("true") => Ok(true),
        Some(_) => Err("expected noop=true or false".into()),
    }
}

fn matches_action_filter(action_key: &str, filter: Option<&str>, show_noop: bool) -> bool {
    if let Some(want) = filter {
        if want.eq_ignore_ascii_case("changes") {
            return action_key != "no-op";
        }
        return action_key.eq_ignore_ascii_case(want);
    }
    show_noop || action_key != "no-op"
}

fn classify_actions(actions_val: Option<&Value>) -> (String, String) {
    let acts: Vec<&str> = actions_val
        .into_iter()
        .flat_map(items)
        .filter_map(Value::as_str)
        .collect();
    match acts.as_slice() {
        ["create"] => ("create".into(), "+ create".into()),
        ["update"] => ("update".into(), "~ update".into()),
        ["delete"] => ("delete".into(), "- delete".into()),
        ["delete", "create"] | ["create", "delete"] => ("replace".into(), "-/+ replace".into()),
        ["read"] => ("read".into(), "<= read".into()),
        ["no-op"] | [] => ("no-op".into(), "= no-op".into()),
        other => {
            let joined = other.join(", ");
            (joined.clone(), joined)
        }
    }
}

fn collect_replace_attrs(replace_paths: Option<&Value>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for path in replace_paths.into_iter().flat_map(items) {
        if let Some(first) = items(path).next().and_then(Value::as_str) {
            out.insert(first.to_owned());
        }
    }
    out
}

fn is_sensitive(val: Option<&Value>) -> bool {
    match val {
        Some(Value::Bool(b)) => *b,
        Some(Value::Array(arr)) => arr.iter().any(|v| is_sensitive(Some(v))),
        Some(Value::Object(map)) => map.values().any(|v| is_sensitive(Some(v))),
        _ => false,
    }
}

fn is_unknown(val: Option<&Value>) -> bool {
    match val {
        Some(Value::Bool(b)) => *b,
        Some(Value::Array(arr)) => !arr.is_empty() && arr.iter().any(|v| is_unknown(Some(v))),
        Some(Value::Object(map)) => !map.is_empty() && map.values().any(|v| is_unknown(Some(v))),
        _ => false,
    }
}

fn summarize_resource_diff(
    change: &serde_json::Map<String, Value>,
    action_key: &str,
    replace_attrs: &BTreeSet<String>,
    action_reason: Option<&str>,
    mask: bool,
    masked_count: &mut usize,
) -> String {
    let before = change.get("before");
    let after = change.get("after");
    let after_unknown = change.get("after_unknown");
    let before_sensitive = change.get("before_sensitive");
    let after_sensitive = change.get("after_sensitive");

    let whole_b_sens = matches!(before_sensitive, Some(Value::Bool(true)));
    let whole_a_sens = matches!(after_sensitive, Some(Value::Bool(true)));
    let whole_unknown = matches!(after_unknown, Some(Value::Bool(true)));

    let mut keys = Vec::new();
    let mut seen = BTreeSet::new();
    for val in [before, after, after_unknown].into_iter().flatten() {
        for (k, _) in entries(val) {
            if seen.insert(k.to_owned()) {
                keys.push(k.to_owned());
            }
        }
    }

    let b_obj = before.and_then(Value::as_object);
    let a_obj = after.and_then(Value::as_object);
    let u_obj = after_unknown.and_then(Value::as_object);
    let bs_obj = before_sensitive.and_then(Value::as_object);
    let as_obj = after_sensitive.and_then(Value::as_object);

    let mut parts = Vec::new();
    let mut hidden_more = 0usize;

    for key in keys {
        let b_val = b_obj.and_then(|m| m.get(&key));
        let a_val = a_obj.and_then(|m| m.get(&key));
        let u_val = u_obj.and_then(|m| m.get(&key));
        let b_norm = b_val.filter(|v| !v.is_null());
        let a_norm = a_val.filter(|v| !v.is_null());
        let b_sens = whole_b_sens || is_sensitive(bs_obj.and_then(|m| m.get(&key)));
        let a_sens = whole_a_sens || is_sensitive(as_obj.and_then(|m| m.get(&key)));
        let a_unk = whole_unknown || is_unknown(u_val);
        let b_sens_eff = b_norm.is_some() && b_sens;
        let a_sens_eff = (a_norm.is_some() || a_unk) && a_sens;

        let changed = match action_key {
            "create" => a_norm.is_some() || a_unk,
            "delete" => b_norm.is_some(),
            "no-op" => false,
            _ => b_norm != a_norm || a_unk || b_sens_eff != a_sens_eff,
        };
        if !changed {
            continue;
        }

        if parts.len() >= MAX_DIFF_ATTRS {
            hidden_more += 1;
            continue;
        }

        let forces = if replace_attrs.contains(&key) {
            " (forces replacement)"
        } else {
            ""
        };
        let line = match action_key {
            "create" => {
                let after_str = format_side(&key, a_val, a_sens_eff, a_unk, mask, masked_count);
                format!("{key} = {after_str}{forces}")
            }
            "delete" => {
                let before_str = format_side(&key, b_val, b_sens_eff, false, mask, masked_count);
                format!("{key} = {before_str}")
            }
            _ => {
                let before_str = format_side(&key, b_val, b_sens_eff, false, mask, masked_count);
                let after_str = format_side(&key, a_val, a_sens_eff, a_unk, mask, masked_count);
                format!("{key}: {before_str} -> {after_str}{forces}")
            }
        };
        parts.push(line);
    }

    if hidden_more > 0 {
        parts.push(format!("... (+{hidden_more} more)"));
    }

    if parts.is_empty() {
        if !replace_attrs.is_empty() {
            let list = replace_attrs.iter().cloned().collect::<Vec<_>>().join(", ");
            return format!("forces replacement: {list}");
        }
        if let Some(reason) = action_reason.filter(|s| !s.is_empty()) {
            return reason.replace('_', " ");
        }
        let b_is_obj = before.is_some_and(Value::is_object);
        let a_is_obj = after.is_some_and(Value::is_object);
        if (before.is_some() || after.is_some() || whole_unknown) && (!b_is_obj || !a_is_obj) {
            let b_str = format_side("value", before, whole_b_sens, false, mask, masked_count);
            let a_str = format_side(
                "value",
                after,
                whole_a_sens,
                whole_unknown,
                mask,
                masked_count,
            );
            if action_key == "create" && (after.is_some_and(|v| !v.is_null()) || whole_unknown) {
                return a_str;
            }
            if b_str != a_str {
                return format!("{b_str} -> {a_str}");
            }
        }
    }

    parts.join("; ")
}

fn summarize_output_diff(
    name: &str,
    change: &serde_json::Map<String, Value>,
    action_key: &str,
    mask: bool,
    masked_count: &mut usize,
) -> String {
    let b_val = change.get("before");
    let a_val = change.get("after");
    let b_sens = is_sensitive(change.get("before_sensitive"));
    let a_sens = is_sensitive(change.get("after_sensitive"));
    let a_unk = is_unknown(change.get("after_unknown"));

    match action_key {
        "create" => format_side(name, a_val, a_sens, a_unk, mask, masked_count),
        "delete" => {
            let b_str = format_side(name, b_val, b_sens, false, mask, masked_count);
            format!("{b_str} -> (deleted)")
        }
        "no-op" => format_side(
            name,
            a_val.or(b_val),
            a_sens || b_sens,
            a_unk,
            mask,
            masked_count,
        ),
        _ => {
            let b_str = format_side(name, b_val, b_sens, false, mask, masked_count);
            let a_str = format_side(name, a_val, a_sens, a_unk, mask, masked_count);
            format!("{b_str} -> {a_str}")
        }
    }
}

fn format_side(
    key: &str,
    val: Option<&Value>,
    sensitive: bool,
    unknown: bool,
    mask: bool,
    masked_count: &mut usize,
) -> String {
    if mask && sensitive && (val.is_some_and(|v| !v.is_null()) || unknown) {
        *masked_count += 1;
        return "(sensitive value)".into();
    }
    match val {
        None | Some(Value::Null) => {
            if unknown {
                "(known after apply)".into()
            } else {
                "null".into()
            }
        }
        Some(v) => {
            let raw = match v {
                Value::String(s) => s.clone(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => n.to_string(),
                Value::Array(arr) => format!("[{} items]", arr.len()),
                Value::Object(map) => format!("{{{} keys}}", map.len()),
                Value::Null => unreachable!(),
            };
            let (shown, was_masked) = mask_secret_if_sensitive(key, &raw, mask);
            if was_masked {
                *masked_count += 1;
                shown
            } else if unknown {
                if matches!(v, Value::Array(_) | Value::Object(_)) {
                    format!("{shown} (partial; known after apply)")
                } else {
                    "(known after apply)".into()
                }
            } else {
                crate::util::truncate_within(&shown, 80)
            }
        }
    }
}

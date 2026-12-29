// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;

use crate::{fence::parse_xml, metadata::parse_json_or_yaml_value};

use super::{ExtractedEntity, entity_anchor_id, sanitize_anchor_token};

pub(super) fn str_field(val: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        val.get(*k).and_then(|v| match v {
            Value::String(s) => {
                let trimmed = s.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_owned())
            }
            Value::Number(_) => Some(v.to_string()),
            _ => None,
        })
    })
}

pub(super) fn str_list_field(val: &Value, keys: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for k in keys {
        match val.get(*k) {
            Some(Value::String(s)) => {
                let t = s.trim();
                if !t.is_empty() {
                    out.push(t.to_owned());
                }
            }
            Some(Value::Array(arr)) => {
                for item in arr {
                    if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        out.push(s.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

pub(super) fn scan_csaf_products_core(tree: &Value, out: &mut Vec<ExtractedEntity>) {
    fn push_product(obj: &Value, out: &mut Vec<ExtractedEntity>) {
        if let Some(id) = str_field(obj, &["product_id"]) {
            let label = str_field(obj, &["name"]);
            out.push(ExtractedEntity {
                kind: "product".into(),
                anchor: Some(entity_anchor_id("product", &id)),
                id,
                label,
                references: Vec::new(),
            });
        }
    }
    fn walk_branches(val: &Value, depth: usize, out: &mut Vec<ExtractedEntity>) {
        if depth >= 16 {
            return;
        }
        if let Some(arr) = val.as_array() {
            for b in arr {
                if let Some(prod) = b.get("product") {
                    push_product(prod, out);
                }
                if let Some(sub) = b.get("branches") {
                    walk_branches(sub, depth + 1, out);
                }
            }
        }
    }
    if let Some(arr) = tree.get("full_product_names").and_then(Value::as_array) {
        for item in arr {
            push_product(item, out);
        }
    }
    if let Some(branches) = tree.get("branches") {
        walk_branches(branches, 0, out);
    }
}

pub(super) fn scan_json_ld_nodes_core(val: &Value, depth: usize, out: &mut Vec<ExtractedEntity>) {
    if depth >= 16 {
        return;
    }
    match val {
        Value::Array(arr) => {
            for item in arr {
                scan_json_ld_nodes_core(item, depth + 1, out);
            }
        }
        Value::Object(map) => {
            if let Some(id) = str_field(val, &["@id", "id"]) {
                let label = str_field(val, &["name", "title", "dc:title"]);
                out.push(ExtractedEntity {
                    kind: "json-ld-node".into(),
                    anchor: Some(entity_anchor_id("json-ld-node", &id)),
                    id,
                    label,
                    references: Vec::new(),
                });
            }
            for (k, v) in map {
                if k != "@context" {
                    scan_json_ld_nodes_core(v, depth + 1, out);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn scan_law_entities_core(source: &str, out: &mut Vec<ExtractedEntity>) {
    let trimmed = source.trim_start();
    if trimmed.starts_with('<') {
        if let Ok(xml) = parse_xml(source, 8_192) {
            let mut idx = 0usize;
            for node in xml.root_element().descendants().filter(|n| n.is_element()) {
                if matches!(node.tag_name().name(), "Article" | "article") {
                    let eid = node
                        .attribute("eId")
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let num = node
                        .attribute("Num")
                        .or_else(|| node.attribute("num"))
                        .map(str::trim)
                        .filter(|s| !s.is_empty());
                    let id = if let Some(eid) = eid {
                        eid.to_owned()
                    } else if let Some(num) = num {
                        format!("art-{}", sanitize_anchor_token(num))
                    } else {
                        format!("art-{}", idx + 1)
                    };
                    let title = node
                        .children()
                        .find(|c| {
                            c.is_element()
                                && matches!(
                                    c.tag_name().name(),
                                    "ArticleTitle" | "ArticleCaption" | "heading" | "num"
                                )
                        })
                        .map(|c| c.descendants().filter_map(|d| d.text()).collect::<String>())
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty());
                    out.push(ExtractedEntity {
                        kind: "article".into(),
                        anchor: Some(entity_anchor_id("article", &id)),
                        id,
                        label: title,
                        references: Vec::new(),
                    });
                    idx += 1;
                }
            }
        }
    } else if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
        && let Some(arr) = val
            .get("articles")
            .or_else(|| val.get("provisions"))
            .and_then(Value::as_array)
    {
        for (idx, item) in arr.iter().enumerate() {
            let eid = str_field(item, &["eid", "eId", "id"]);
            let num = str_field(item, &["num", "article", "number"]);
            let id = if let Some(eid) = eid {
                eid
            } else if let Some(num) = num {
                format!("art-{}", sanitize_anchor_token(&num))
            } else {
                format!("art-{}", idx + 1)
            };
            let title = str_field(item, &["title", "caption"]);
            out.push(ExtractedEntity {
                kind: "article".into(),
                anchor: Some(entity_anchor_id("article", &id)),
                id,
                label: title,
                references: Vec::new(),
            });
        }
    }
}

pub(super) fn scan_decision_entities_core(source: &str, out: &mut Vec<ExtractedEntity>) {
    let trimmed = source.trim_start();
    if trimmed.starts_with('<') {
        if let Ok(xml) = parse_xml(source, 8_192) {
            for (d_idx, dec) in xml
                .root_element()
                .descendants()
                .filter(|n| n.is_element() && n.tag_name().name() == "decision")
                .enumerate()
            {
                let did = dec
                    .attribute("id")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("decision-{}", d_idx + 1));
                let title = dec
                    .attribute("name")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                out.push(ExtractedEntity {
                    kind: "decision".into(),
                    anchor: Some(entity_anchor_id("decision", &did)),
                    id: did,
                    label: title,
                    references: Vec::new(),
                });
                for (r_idx, rule) in dec
                    .descendants()
                    .filter(|n| n.is_element() && n.tag_name().name() == "rule")
                    .enumerate()
                {
                    let rid = rule
                        .attribute("id")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("rule-{}", r_idx + 1));
                    out.push(ExtractedEntity {
                        kind: "rule".into(),
                        anchor: Some(entity_anchor_id("rule", &rid)),
                        id: rid,
                        label: None,
                        references: Vec::new(),
                    });
                }
            }
        }
    } else if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
        if let Some(did) = str_field(&val, &["id"]) {
            let label = str_field(&val, &["title", "name"]);
            out.push(ExtractedEntity {
                kind: "decision".into(),
                anchor: Some(entity_anchor_id("decision", &did)),
                id: did,
                label,
                references: Vec::new(),
            });
        }
        if let Some(rules) = val.get("rules").and_then(Value::as_array) {
            for (idx, rule) in rules.iter().enumerate() {
                let rid = str_field(rule, &["id"]).unwrap_or_else(|| format!("rule-{}", idx + 1));
                let label = str_field(rule, &["annotation"]);
                out.push(ExtractedEntity {
                    kind: "rule".into(),
                    anchor: Some(entity_anchor_id("rule", &rid)),
                    id: rid,
                    label,
                    references: Vec::new(),
                });
            }
        }
    }
}

pub(super) fn scan_oscal_entities_core(root: &Value, out: &mut Vec<ExtractedEntity>) {
    fn walk_controls(controls: &[Value], out: &mut Vec<ExtractedEntity>) {
        for c in controls {
            if let Some(id) = str_field(c, &["id"]) {
                let label = str_field(c, &["title", "name"]);
                out.push(ExtractedEntity {
                    kind: "control".into(),
                    anchor: Some(entity_anchor_id("control", &id)),
                    id,
                    label,
                    references: Vec::new(),
                });
            }
            if let Some(sub) = c.get("controls").and_then(Value::as_array) {
                walk_controls(sub, out);
            }
        }
    }
    if let Some(cat) = root.get("catalog") {
        if let Some(ctrls) = cat.get("controls").and_then(Value::as_array) {
            walk_controls(ctrls, out);
        }
        if let Some(groups) = cat.get("groups").and_then(Value::as_array) {
            for g in groups {
                if let Some(ctrls) = g.get("controls").and_then(Value::as_array) {
                    walk_controls(ctrls, out);
                }
            }
        }
    }
    if let Some(ssp) = root.get("system-security-plan")
        && let Some(reqs) = ssp
            .get("control-implementation")
            .and_then(|ci| ci.get("implemented-requirements"))
            .and_then(Value::as_array)
    {
        for req in reqs {
            if let Some(id) = str_field(req, &["control-id"]) {
                out.push(ExtractedEntity {
                    kind: "control".into(),
                    anchor: Some(entity_anchor_id("control", &id)),
                    id,
                    label: None,
                    references: Vec::new(),
                });
            }
        }
    }
}

pub(super) fn scan_catalog_entities_core(
    data: &Value,
    entity_kind: &str,
    out: &mut Vec<ExtractedEntity>,
) {
    let mut collect_row = |obj: &serde_json::Map<String, Value>| {
        let val = Value::Object(obj.clone());
        let id = str_field(
            &val,
            &[
                "id", "term", "name", "key", "endpoint", "path", "control", "rule", "state",
                "title",
            ],
        );
        if let Some(id) = id {
            let label = str_field(
                &val,
                &["title", "name", "summary", "description", "definition"],
            );
            let references = str_list_field(
                &val,
                &[
                    "target",
                    "basis",
                    "refs",
                    "references",
                    "req",
                    "requirement",
                ],
            );
            out.push(ExtractedEntity {
                kind: entity_kind.into(),
                anchor: Some(entity_anchor_id(entity_kind, &id)),
                id,
                label,
                references,
            });
        }
    };
    match data {
        Value::Array(rows) => {
            for row in rows {
                if let Some(obj) = row.as_object() {
                    collect_row(obj);
                }
            }
        }
        Value::Object(map) => {
            if entity_kind == "adr" {
                collect_row(map);
            }
            for val in map.values() {
                if let Some(rows) = val.as_array() {
                    for row in rows {
                        if let Some(obj) = row.as_object() {
                            collect_row(obj);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

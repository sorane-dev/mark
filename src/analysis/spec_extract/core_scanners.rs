// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{analysis::policy::parse_policy_fence, metadata::parse_json_or_yaml_value};

use super::{
    ExtractedEntity,
    domain_scanners::{
        scan_catalog_entities_core, scan_csaf_products_core, scan_decision_entities_core,
        scan_json_ld_nodes_core, scan_law_entities_core, scan_oscal_entities_core, str_field,
        str_list_field,
    },
    entity_anchor_id, policy_core,
};

pub(crate) fn scan_fence_entities_core(
    canonical: &str,
    source: &str,
    attrs: &str,
) -> Vec<ExtractedEntity> {
    let mut entities = Vec::new();
    match canonical {
        "policy" | "policy-list" => {
            if let Ok(items) = parse_policy_fence(source) {
                for item in items {
                    entities.push(ExtractedEntity {
                        kind: "policy".into(),
                        anchor: Some(entity_anchor_id("policy", &item.id)),
                        id: item.id,
                        label: Some(item.title),
                        references: item.refs,
                    });
                }
            }
        }
        "egov-law" | "law-provision" | "akoma-ntoso" => {
            scan_law_entities_core(source, &mut entities);
        }
        "traceability" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(reqs) = val.get("requirements").and_then(Value::as_array)
            {
                for req in reqs {
                    if let Some(id) = str_field(req, &["id"]) {
                        let label = str_field(req, &["title"]);
                        let mut references = str_list_field(req, &["decisions"]);
                        references.extend(str_list_field(req, &["tests"]));
                        entities.push(ExtractedEntity {
                            kind: "requirement".into(),
                            anchor: Some(entity_anchor_id("requirement", &id)),
                            id,
                            label,
                            references,
                        });
                    }
                }
            }
        }
        "decision-table" | "dmn" => {
            scan_decision_entities_core(source, &mut entities);
        }
        "openapi" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(paths) = val.get("paths").and_then(Value::as_object)
            {
                for (path, path_item) in paths {
                    let Some(methods) = path_item.as_object() else {
                        continue;
                    };
                    for (method, op_val) in methods {
                        let upper = method.to_ascii_uppercase();
                        if !matches!(
                            upper.as_str(),
                            "GET"
                                | "POST"
                                | "PUT"
                                | "PATCH"
                                | "DELETE"
                                | "HEAD"
                                | "OPTIONS"
                                | "TRACE"
                        ) {
                            continue;
                        }
                        let id = str_field(op_val, &["operationId"])
                            .unwrap_or_else(|| format!("{upper} {path}"));
                        let label = str_field(op_val, &["summary"])
                            .or_else(|| Some(format!("{upper} {path}")));
                        entities.push(ExtractedEntity {
                            kind: "operation".into(),
                            anchor: Some(entity_anchor_id("operation", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "arazzo" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(wfs) = val.get("workflows").and_then(Value::as_array)
            {
                for (idx, wf) in wfs.iter().enumerate() {
                    let id = str_field(wf, &["workflowId"])
                        .unwrap_or_else(|| format!("workflow-{}", idx + 1));
                    let label = str_field(wf, &["summary", "description"]);
                    entities.push(ExtractedEntity {
                        kind: "workflow".into(),
                        anchor: Some(entity_anchor_id("workflow", &id)),
                        id,
                        label,
                        references: Vec::new(),
                    });
                }
            }
        }
        "oscal" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                scan_oscal_entities_core(&val, &mut entities);
            }
        }
        "csaf" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                if let Some(vulns) = val.get("vulnerabilities").and_then(Value::as_array) {
                    for v in vulns {
                        if let Some(id) = str_field(v, &["cve", "id", "title"]) {
                            let label = str_field(v, &["title", "notes"]);
                            entities.push(ExtractedEntity {
                                kind: "vulnerability".into(),
                                anchor: Some(entity_anchor_id("vulnerability", &id)),
                                id,
                                label,
                                references: Vec::new(),
                            });
                        }
                    }
                }
                if let Some(tree) = val.get("product_tree") {
                    scan_csaf_products_core(tree, &mut entities);
                }
            }
        }
        "slsa" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let target = val.get("predicate").unwrap_or(&val);
                if let Some(subjects) = val
                    .get("subject")
                    .or_else(|| target.get("subject"))
                    .and_then(Value::as_array)
                {
                    for subj in subjects {
                        if let Some(id) = str_field(subj, &["name"]) {
                            entities.push(ExtractedEntity {
                                kind: "artifact".into(),
                                anchor: Some(entity_anchor_id("artifact", &id)),
                                id,
                                label: None,
                                references: Vec::new(),
                            });
                        }
                    }
                }
            }
        }
        "csvw" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                if let Some(tables) = val.get("tables").and_then(Value::as_array) {
                    for t in tables {
                        if let Some(id) = str_field(t, &["url", "id"]) {
                            let label = str_field(t, &["dc:title", "title"]);
                            entities.push(ExtractedEntity {
                                kind: "dataset-table".into(),
                                anchor: Some(entity_anchor_id("dataset-table", &id)),
                                id,
                                label,
                                references: Vec::new(),
                            });
                        }
                    }
                } else if let Some(id) = str_field(&val, &["url", "id"]) {
                    let label = str_field(&val, &["dc:title", "title"]);
                    entities.push(ExtractedEntity {
                        kind: "dataset-table".into(),
                        anchor: Some(entity_anchor_id("dataset-table", &id)),
                        id,
                        label,
                        references: Vec::new(),
                    });
                }
            }
        }
        "json-ld" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                scan_json_ld_nodes_core(&val, 0, &mut entities);
            }
        }
        "openslo" => {
            for doc in
                crate::metadata::parse_yaml_documents::<Value>(source, 64).unwrap_or_default()
            {
                let is_slo = doc
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|k| k.eq_ignore_ascii_case("slo"));
                if !is_slo {
                    continue;
                }
                if let Some(name) = doc
                    .get("metadata")
                    .and_then(|m| str_field(m, &["name"]))
                    .or_else(|| str_field(&doc, &["name"]))
                {
                    let service = doc
                        .get("spec")
                        .and_then(|s| str_field(s, &["service"]))
                        .unwrap_or_default();
                    let label = if service.is_empty() {
                        Some(name.clone())
                    } else {
                        Some(format!("{name} ({service})"))
                    };
                    entities.push(ExtractedEntity {
                        kind: "slo".into(),
                        anchor: Some(entity_anchor_id("slo", &name)),
                        id: name,
                        label,
                        references: if service.is_empty() {
                            Vec::new()
                        } else {
                            vec![service]
                        },
                    });
                }
            }
        }
        "incident" if crate::analysis::incident::uses_events(attrs) => {
            if let Ok((report, _)) = crate::analysis::incident::parse(source, attrs) {
                entities = crate::analysis::incident::entities(&report, attrs);
            }
        }
        "cloudevents" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let items: Vec<&Value> = if let Some(arr) = val.as_array() {
                    arr.iter().collect()
                } else if let Some(arr) = val.get("events").and_then(Value::as_array) {
                    arr.iter().collect()
                } else {
                    vec![&val]
                };
                for ev in items {
                    if let Some(id) = str_field(ev, &["id"]) {
                        let label = str_field(ev, &["type"]);
                        entities.push(ExtractedEntity {
                            kind: "event".into(),
                            anchor: Some(entity_anchor_id("event", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "a2a-card" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(skills) = val.get("skills").and_then(Value::as_array)
            {
                for s in skills {
                    if let Some(id) = str_field(s, &["id", "name"]) {
                        let label = str_field(s, &["name", "description"]);
                        entities.push(ExtractedEntity {
                            kind: "skill".into(),
                            anchor: Some(entity_anchor_id("skill", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "mcp-tools" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(tools) = val.get("tools").and_then(Value::as_array)
            {
                for t in tools {
                    if let Some(id) = str_field(t, &["name", "id"]) {
                        let label = str_field(t, &["title", "description"]);
                        entities.push(ExtractedEntity {
                            kind: "tool".into(),
                            anchor: Some(entity_anchor_id("tool", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "aibom" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(components) = val.get("components").and_then(Value::as_array)
            {
                for c in components {
                    let ctype = str_field(c, &["type"]).unwrap_or_default();
                    let name = str_field(c, &["name"]);
                    if ctype == "data" {
                        if let Some(data_arr) = c
                            .get("data")
                            .and_then(Value::as_array)
                            .filter(|arr| !arr.is_empty())
                        {
                            for d in data_arr {
                                if let Some(id) = str_field(d, &["name"]) {
                                    entities.push(ExtractedEntity {
                                        kind: "dataset".into(),
                                        anchor: Some(entity_anchor_id("dataset", &id)),
                                        id,
                                        label: None,
                                        references: Vec::new(),
                                    });
                                }
                            }
                        } else if let Some(id) = name {
                            entities.push(ExtractedEntity {
                                kind: "dataset".into(),
                                anchor: Some(entity_anchor_id("dataset", &id)),
                                id,
                                label: None,
                                references: Vec::new(),
                            });
                        }
                    } else if let Some(id) = name
                        && (ctype == "machine-learning-model"
                            || c.get("modelCard").is_some_and(Value::is_object))
                    {
                        entities.push(ExtractedEntity {
                            kind: "model".into(),
                            anchor: Some(entity_anchor_id("model", &id)),
                            id,
                            label: None,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "gherkin" => {
            let mut count = 0usize;
            for line in source.lines() {
                let trimmed = line.trim();
                let lower = trimmed.to_ascii_lowercase();
                if let Some(rest) = lower
                    .strip_prefix("scenario outline:")
                    .or_else(|| lower.strip_prefix("scenario template:"))
                    .or_else(|| lower.strip_prefix("scenario:"))
                {
                    let name = &trimmed[trimmed.len() - rest.len()..];
                    let id = name.trim();
                    let id = if id.is_empty() {
                        format!("scenario-{}", count + 1)
                    } else {
                        id.to_owned()
                    };
                    count += 1;
                    entities.push(ExtractedEntity {
                        kind: "scenario".into(),
                        anchor: Some(entity_anchor_id("scenario", &id)),
                        id,
                        label: None,
                        references: Vec::new(),
                    });
                }
            }
        }
        "conformance" | "test-vectors" | "adr" | "ui-spec" | "stride" | "references" | "terms"
        | "slo" | "api" => {
            let entity_kind = match canonical {
                "terms" => "term",
                "references" => "reference",
                "conformance" => "conformance",
                "test-vectors" => "test-vector",
                "adr" => "adr",
                "ui-spec" => "screen",
                "stride" => "threat",
                "slo" => "slo",
                "api" => "endpoint",
                _ => return entities,
            };
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                scan_catalog_entities_core(&val, entity_kind, &mut entities);
            }
        }
        "rego" | "opa" => {
            if let Ok(doc) = policy_core::parse_rego_core(source) {
                let mut seen: BTreeMap<String, usize> = BTreeMap::new();
                for rule in doc.rules {
                    if let Some(&idx) = seen.get(&rule.entity_id) {
                        for r in rule.references {
                            if !entities[idx].references.contains(&r) {
                                entities[idx].references.push(r);
                            }
                        }
                    } else {
                        seen.insert(rule.entity_id.clone(), entities.len());
                        entities.push(ExtractedEntity {
                            kind: "rule".into(),
                            anchor: Some(entity_anchor_id("rule", &rule.entity_id)),
                            id: rule.entity_id,
                            label: Some(rule.head),
                            references: rule.references,
                        });
                    }
                }
            }
        }
        "cedar" => {
            if let Ok(doc) = policy_core::parse_cedar_core(source) {
                let mut seen: BTreeMap<String, usize> = BTreeMap::new();
                for pol in doc.policies {
                    if let Some(&idx) = seen.get(&pol.id) {
                        for r in pol.references {
                            if !entities[idx].references.contains(&r) {
                                entities[idx].references.push(r);
                            }
                        }
                    } else {
                        seen.insert(pol.id.clone(), entities.len());
                        entities.push(ExtractedEntity {
                            kind: "rule".into(),
                            anchor: Some(entity_anchor_id("rule", &pol.id)),
                            id: pol.id,
                            label: Some(format!(
                                "{}({}, {}, {})",
                                pol.effect, pol.principal, pol.action, pol.resource
                            )),
                            references: pol.references,
                        });
                    }
                }
            }
        }
        "form-spec" | "application-form" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && let Some(id) = str_field(&val, &["id"])
            {
                let label = str_field(&val, &["title", "name"]).or_else(|| Some(id.clone()));
                let references = str_list_field(&val, &["basis", "legal_basis", "refs"]);
                entities.push(ExtractedEntity {
                    kind: "form".into(),
                    anchor: Some(entity_anchor_id("form", &id)),
                    id,
                    label,
                    references,
                });
            }
        }
        "dcat" | "dcat-ap" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && val.is_object()
            {
                let datasets: Vec<&Value> = val
                    .get("datasets")
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .or_else(|| {
                        val.get("dcat:dataset")
                            .and_then(Value::as_array)
                            .filter(|a| !a.is_empty())
                    })
                    .map(|arr| arr.iter().collect())
                    .unwrap_or_else(|| vec![&val]);
                for (idx, ds) in datasets.iter().enumerate() {
                    let id = str_field(ds, &["id", "@id", "identifier", "dct:identifier"])
                        .unwrap_or_else(|| format!("dataset-{}", idx + 1));
                    let label =
                        str_field(ds, &["title", "dct:title", "name"]).or_else(|| Some(id.clone()));
                    let references =
                        str_list_field(ds, &["conformsTo", "dct:conformsTo", "basis", "refs"]);
                    entities.push(ExtractedEntity {
                        kind: "dataset".into(),
                        anchor: Some(entity_anchor_id("dataset", &id)),
                        id,
                        label,
                        references,
                    });
                }
            }
        }
        "dpia" | "pia" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                if let Some(risks) = val.get("risks").and_then(Value::as_array) {
                    for (idx, risk) in risks.iter().enumerate() {
                        let id =
                            str_field(risk, &["id"]).unwrap_or_else(|| format!("risk-{}", idx + 1));
                        let label = str_field(risk, &["title", "description", "name"]);
                        let references = str_list_field(risk, &["refs", "basis"]);
                        entities.push(ExtractedEntity {
                            kind: "threat".into(),
                            anchor: Some(entity_anchor_id("threat", &id)),
                            id,
                            label,
                            references,
                        });
                    }
                }
                let ctrls = val
                    .get("controls")
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .or_else(|| val.get("mitigations").and_then(Value::as_array));
                if let Some(ctrls) = ctrls {
                    for (idx, ctrl) in ctrls.iter().enumerate() {
                        let id =
                            str_field(ctrl, &["id"]).unwrap_or_else(|| format!("ctrl-{}", idx + 1));
                        let label = str_field(ctrl, &["title", "name", "description"]);
                        let references = str_list_field(ctrl, &["refs", "basis"]);
                        entities.push(ExtractedEntity {
                            kind: "control".into(),
                            anchor: Some(entity_anchor_id("control", &id)),
                            id,
                            label,
                            references,
                        });
                    }
                }
            }
        }
        "ocds" | "open-contracting" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && val.is_object()
            {
                let releases: Vec<&Value> = val
                    .get("releases")
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty())
                    .map(|arr| arr.iter().collect())
                    .unwrap_or_else(|| {
                        if val.get("ocid").is_some()
                            || val.get("tender").is_some()
                            || val.get("awards").is_some()
                            || val.get("contracts").is_some()
                        {
                            vec![&val]
                        } else {
                            Vec::new()
                        }
                    });
                let mut seen = std::collections::BTreeSet::new();
                for rel in releases {
                    if let Some(ocid) = str_field(rel, &["ocid"])
                        && seen.insert(ocid.clone())
                    {
                        let label = rel
                            .get("tender")
                            .and_then(|t| str_field(t, &["title", "id"]));
                        entities.push(ExtractedEntity {
                            kind: "reference".into(),
                            anchor: Some(entity_anchor_id("reference", &ocid)),
                            id: ocid,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "bilingual" | "parallel-text" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let rows: &[Value] = match &val {
                    Value::Array(arr) => arr.as_slice(),
                    Value::Object(_) => ["segments", "clauses", "rows", "items", "pairs"]
                        .into_iter()
                        .find_map(|k| val.get(k).and_then(Value::as_array).map(Vec::as_slice))
                        .unwrap_or(&[]),
                    _ => &[],
                };
                let mut seen = std::collections::BTreeSet::new();
                for seg in rows {
                    if let Some(id) = str_field(seg, &["id"])
                        && seen.insert(id.clone())
                    {
                        let label = str_field(seg, &["heading", "label", "article", "section"]);
                        entities.push(ExtractedEntity {
                            kind: "segment".into(),
                            anchor: Some(entity_anchor_id("segment", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        "algorithm" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true)
                && val.is_object()
            {
                let id = str_field(&val, &["id", "title", "name"]);
                if let Some(id) = id {
                    let label = str_field(&val, &["title", "name"]).or_else(|| Some(id.clone()));
                    let references = str_list_field(&val, &["errors", "refs", "references"]);
                    entities.push(ExtractedEntity {
                        kind: "algorithm".into(),
                        anchor: Some(entity_anchor_id("algorithm", &id)),
                        id,
                        label,
                        references,
                    });
                }
            }
        }
        "error-codes" | "diagnostics" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let rows: &[Value] = match &val {
                    Value::Array(arr) => arr.as_slice(),
                    Value::Object(_) => ["codes", "errors", "diagnostics", "items"]
                        .into_iter()
                        .find_map(|k| val.get(k).and_then(Value::as_array).map(Vec::as_slice))
                        .unwrap_or(&[]),
                    _ => &[],
                };
                for row in rows {
                    if let Some(code) = str_field(row, &["code", "id"]) {
                        let label = str_field(row, &["message", "summary", "title", "description"]);
                        let references = str_list_field(row, &["refs", "references", "req"]);
                        entities.push(ExtractedEntity {
                            kind: "error_code".into(),
                            anchor: Some(entity_anchor_id("error_code", &code)),
                            id: code,
                            label,
                            references,
                        });
                    }
                }
            }
        }
        "limits" | "security-budgets" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let rows: &[Value] = match &val {
                    Value::Array(arr) => arr.as_slice(),
                    Value::Object(_) => ["limits", "budgets", "items", "entries"]
                        .into_iter()
                        .find_map(|k| val.get(k).and_then(Value::as_array).map(Vec::as_slice))
                        .unwrap_or(&[]),
                    _ => &[],
                };
                for row in rows {
                    if let Some(name) = str_field(row, &["name", "id", "limit"]) {
                        let label = str_field(row, &["default", "value", "max", "description"]);
                        let references = str_list_field(row, &["error_code", "error", "refs"]);
                        entities.push(ExtractedEntity {
                            kind: "limit".into(),
                            anchor: Some(entity_anchor_id("limit", &name)),
                            id: name,
                            label,
                            references,
                        });
                    }
                }
            }
        }
        "glyph-table" | "ivs-map" => {
            if let Ok((val, _)) = parse_json_or_yaml_value(source, true) {
                let rows: &[Value] = match &val {
                    Value::Array(arr) => arr.as_slice(),
                    Value::Object(_) => ["entries", "glyphs", "rows", "items"]
                        .into_iter()
                        .find_map(|k| val.get(k).and_then(Value::as_array).map(Vec::as_slice))
                        .unwrap_or(&[]),
                    _ => &[],
                };
                for row in rows {
                    if let Some(id) = str_field(row, &["id", "mj", "gj", "glyph_id", "codepoint"]) {
                        let label = str_field(row, &["char", "glyph", "codepoint", "notes"]);
                        entities.push(ExtractedEntity {
                            kind: "glyph".into(),
                            anchor: Some(entity_anchor_id("glyph", &id)),
                            id,
                            label,
                            references: Vec::new(),
                        });
                    }
                }
            }
        }
        _ => {}
    }
    entities
}

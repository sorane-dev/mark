// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::disclosure::{Cell, Entry, Layout};

use super::config::mask_secret_if_sensitive;
use super::{
    MAX_SPEC_ROWS, Rendered, SpecLayout, attribute, bool_attr, entries, is_unpinned_image, items,
    join_nonempty, nonempty_attr, push_section, repr, text,
};

pub(super) fn render(source: &str, attrs: &str, theme: Option<&crate::Theme>) -> Rendered {
    let mask = bool_attr(attrs, "mask", true)?;
    if let Some(svg) = super::infra_diagrams::render_k8s_svg(source, attrs, theme)? {
        let secret_vals = if mask {
            collect_k8s_source_secrets(source)
        } else {
            Vec::new()
        };
        let display_source =
            super::redact_source_secrets(source, &secret_vals, !secret_vals.is_empty());
        return super::diagram_util::wrap_diagram_html(
            &display_source,
            "k8s",
            "yaml",
            "Kubernetes topology",
            attrs,
            svg,
        );
    }
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let kind_filter = attribute(attrs, "kind");
    let ns_filter = attribute(attrs, "namespace");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Kubernetes manifests".into());

    let (raw_docs, src_lang) = super::parse_yaml_or_json_docs(source, 256)?;
    let manifests = flatten_manifests(raw_docs)?;
    if manifests.is_empty() {
        return Err("expected at least one Kubernetes manifest object".into());
    }

    let mut kind_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut namespaces: BTreeSet<String> = BTreeSet::new();
    let mut resource_entries = Vec::new();
    let mut container_entries = Vec::new();
    let mut config_entries = Vec::new();
    let mut alert_count = 0usize;
    let mut masked_count = 0usize;

    for (idx, doc) in manifests.iter().enumerate() {
        let obj = doc
            .as_object()
            .ok_or_else(|| format!("Kubernetes manifest #{} must be an object", idx + 1))?;
        let api_version = obj
            .get("apiVersion")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                format!(
                    "Kubernetes manifest #{} requires a non-empty 'apiVersion'",
                    idx + 1
                )
            })?;
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                format!(
                    "Kubernetes manifest #{} requires a non-empty 'kind'",
                    idx + 1
                )
            })?;

        let meta = obj.get("metadata").and_then(Value::as_object);
        let res_name = meta
            .and_then(|m| {
                m.get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        m.get("generateName")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                    })
            })
            .unwrap_or("(unnamed)");
        let namespace = meta
            .and_then(|m| m.get("namespace"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("default");

        *kind_counts.entry(kind.to_owned()).or_insert(0) += 1;
        namespaces.insert(namespace.to_owned());

        if let Some(ref want_kind) = kind_filter
            && !kind.eq_ignore_ascii_case(want_kind)
        {
            continue;
        }
        if let Some(ref want_ns) = ns_filter
            && !namespace.eq_ignore_ascii_case(want_ns)
        {
            continue;
        }

        let mut res_alerts = Vec::new();
        let summary = summarize_resource(
            obj,
            kind,
            res_name,
            mask,
            &mut res_alerts,
            &mut container_entries,
            &mut config_entries,
            &mut masked_count,
        )?;
        alert_count += res_alerts.len();

        resource_entries.push(Entry {
            name: res_name.to_owned(),
            cells: vec![
                Cell::Text(format!("{kind} ({api_version})")),
                Cell::Text(namespace.to_owned()),
                Cell::Text(summary),
                Cell::Text(res_alerts.join("; ")),
            ],
        });
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Resources",
        &["Resource", "Kind", "Namespace", "Summary", "Alerts"],
        resource_entries,
    );
    push_section(
        &mut sections,
        "Containers",
        &["Container", "Image", "Ports", "Resources", "Env / Security"],
        container_entries,
    );
    push_section(
        &mut sections,
        "Config & Secrets",
        &["Key", "Resource", "Value"],
        config_entries,
    );

    let kinds_summary = kind_counts
        .iter()
        .map(|(k, n)| format!("{n} {k}"))
        .collect::<Vec<_>>()
        .join(", ");
    let ns_summary = namespaces.iter().cloned().collect::<Vec<_>>().join(", ");
    let total_str = manifests.len().to_string();
    let alerts_note = if alert_count > 0 {
        format!("{alert_count} security/ops warnings")
    } else {
        String::new()
    };
    let masked_note = if masked_count > 0 {
        format!("{masked_count} secret values")
    } else {
        String::new()
    };

    let overview = [
        ("Manifests", total_str.as_str()),
        ("Kinds", kinds_summary.as_str()),
        ("Namespaces", ns_summary.as_str()),
        ("Alerts", alerts_note.as_str()),
        ("Masked", masked_note.as_str()),
    ];

    let secret_vals = if mask {
        collect_k8s_manifest_secrets(&manifests)
    } else {
        Vec::new()
    };
    let display_source = super::redact_source_secrets(
        source,
        &secret_vals,
        masked_count > 0 || !secret_vals.is_empty(),
    );
    Ok(spec_layout
        .view(&title, &display_source, src_lang, "k8s")
        .render(&overview, &sections))
}

fn collect_k8s_source_secrets(source: &str) -> Vec<String> {
    let Ok((raw_docs, _)) = super::parse_yaml_or_json_docs(source, 256) else {
        return Vec::new();
    };
    let Ok(manifests) = flatten_manifests(raw_docs) else {
        return Vec::new();
    };
    collect_k8s_manifest_secrets(&manifests)
}

fn collect_k8s_manifest_secrets(manifests: &[Value]) -> Vec<String> {
    let mut secrets = Vec::new();
    for doc in manifests {
        let Some(obj) = doc.as_object() else {
            continue;
        };
        let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("");
        if kind.eq_ignore_ascii_case("Secret") {
            for field in ["data", "stringData"] {
                if let Some(map) = obj.get(field).and_then(Value::as_object) {
                    for v in map.values() {
                        let s = repr(v);
                        if !s.trim().is_empty() {
                            secrets.push(s);
                        }
                    }
                }
            }
        }
        if let Some(pod_spec) = obj
            .get("spec")
            .and_then(|s| s.get("template"))
            .and_then(|t| t.get("spec"))
            .or_else(|| obj.get("spec"))
        {
            for list_key in ["containers", "initContainers", "ephemeralContainers"] {
                for c in items(&pod_spec[list_key]) {
                    for env in items(&c["env"]) {
                        let k = text(&env["name"]);
                        let v = text(&env["value"]);
                        if !v.is_empty() && mask_secret_if_sensitive(k, v, true).1 {
                            secrets.push(v.to_owned());
                        }
                    }
                }
            }
        }
    }
    secrets
}

fn flatten_manifests(docs: Vec<Value>) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for doc in docs {
        if doc.is_null() {
            continue;
        }
        let is_list = doc
            .get("kind")
            .and_then(Value::as_str)
            .is_some_and(|k| k == "List" || k.ends_with("List"))
            && doc.get("items").is_some_and(Value::is_array);
        if is_list {
            for item in items(&doc["items"]) {
                if !item.is_null() {
                    if out.len() >= MAX_SPEC_ROWS {
                        return Err("Kubernetes manifests exceed 1024 resources".into());
                    }
                    out.push(item.clone());
                }
            }
        } else {
            if out.len() >= MAX_SPEC_ROWS {
                return Err("Kubernetes manifests exceed 1024 resources".into());
            }
            out.push(doc);
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn summarize_resource(
    obj: &serde_json::Map<String, Value>,
    kind: &str,
    res_name: &str,
    mask: bool,
    res_alerts: &mut Vec<String>,
    container_entries: &mut Vec<Entry>,
    config_entries: &mut Vec<Entry>,
    masked_count: &mut usize,
) -> Result<String, String> {
    if let Some((pod_spec, workload_summary)) = extract_workload(obj, kind) {
        inspect_pod_spec(
            res_name,
            pod_spec,
            mask,
            res_alerts,
            container_entries,
            masked_count,
        )?;
        return Ok(workload_summary);
    }

    match kind {
        "Service" => Ok(summarize_service(obj.get("spec"))),
        "Ingress" => Ok(summarize_ingress(obj.get("spec"))),
        "ConfigMap" => {
            let count = collect_config_entries(
                res_name,
                kind,
                obj.get("data"),
                obj.get("binaryData"),
                false,
                mask,
                config_entries,
                masked_count,
            )?;
            Ok(format!("{count} keys"))
        }
        "Secret" => {
            let secret_type = obj
                .get("type")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("Opaque");
            let count = collect_config_entries(
                res_name,
                kind,
                obj.get("data"),
                obj.get("stringData"),
                true,
                mask,
                config_entries,
                masked_count,
            )?;
            Ok(format!("type: {secret_type}, {count} keys"))
        }
        "NetworkPolicy" => Ok(summarize_network_policy(obj.get("spec"))),
        "Role" | "ClusterRole" => Ok(summarize_rbac_role(obj.get("rules"), res_alerts)),
        "HorizontalPodAutoscaler" => Ok(summarize_hpa(obj.get("spec"))),
        _ => Ok(summarize_generic_spec(obj.get("spec"))),
    }
}

fn extract_workload<'a>(
    obj: &'a serde_json::Map<String, Value>,
    kind: &str,
) -> Option<(&'a Value, String)> {
    let spec = obj.get("spec")?;
    match kind {
        "Pod" => {
            let phase = obj
                .get("status")
                .and_then(|s| s.get("phase"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let c_count = items(&spec["containers"]).count();
            let summary = if phase.is_empty() {
                format!("{c_count} containers")
            } else {
                format!("{c_count} containers, phase: {phase}")
            };
            Some((spec, summary))
        }
        "Deployment" | "StatefulSet" | "ReplicaSet" => {
            let pod_spec = spec.get("template").and_then(|t| t.get("spec"))?;
            let replicas = spec
                .get("replicas")
                .and_then(Value::as_i64)
                .map(|r| format!("{r} replicas"))
                .unwrap_or_default();
            let strategy = spec
                .get("strategy")
                .and_then(|s| s.get("type"))
                .and_then(Value::as_str)
                .map(|s| format!("strategy: {s}"))
                .unwrap_or_default();
            let c_count = format!("{} containers", items(&pod_spec["containers"]).count());
            Some((
                pod_spec,
                join_nonempty(&[&replicas, &strategy, &c_count], ", "),
            ))
        }
        "DaemonSet" => {
            let pod_spec = spec.get("template").and_then(|t| t.get("spec"))?;
            let c_count = items(&pod_spec["containers"]).count();
            Some((pod_spec, format!("DaemonSet, {c_count} containers")))
        }
        "Job" => {
            let pod_spec = spec.get("template").and_then(|t| t.get("spec"))?;
            let parallelism = spec
                .get("parallelism")
                .and_then(Value::as_i64)
                .map(|p| format!("parallelism: {p}"))
                .unwrap_or_default();
            let c_count = format!("{} containers", items(&pod_spec["containers"]).count());
            Some((pod_spec, join_nonempty(&[&parallelism, &c_count], ", ")))
        }
        "CronJob" => {
            let pod_spec = spec
                .get("jobTemplate")
                .and_then(|jt| jt.get("spec"))
                .and_then(|js| js.get("template"))
                .and_then(|t| t.get("spec"))?;
            let schedule = spec.get("schedule").and_then(Value::as_str).unwrap_or("");
            let c_count = items(&pod_spec["containers"]).count();
            let summary = if schedule.is_empty() {
                format!("{c_count} containers")
            } else {
                format!("schedule: {schedule}, {c_count} containers")
            };
            Some((pod_spec, summary))
        }
        _ => None,
    }
}

fn inspect_pod_spec(
    res_name: &str,
    pod_spec: &Value,
    mask: bool,
    res_alerts: &mut Vec<String>,
    container_entries: &mut Vec<Entry>,
    masked_count: &mut usize,
) -> Result<(), String> {
    let mut seen_alerts = BTreeSet::new();
    let mut push_alert = |msg: &str| {
        if seen_alerts.insert(msg.to_owned()) {
            res_alerts.push(msg.to_owned());
        }
    };

    if pod_spec["hostNetwork"].as_bool() == Some(true) {
        push_alert("hostNetwork");
    }
    if pod_spec["hostPID"].as_bool() == Some(true) {
        push_alert("hostPID");
    }
    if pod_spec["hostIPC"].as_bool() == Some(true) {
        push_alert("hostIPC");
    }
    let pod_root = pod_spec["securityContext"]["runAsUser"].as_i64() == Some(0);
    if pod_root {
        push_alert("runs as root");
    }

    let container_groups = [
        ("init", items(&pod_spec["initContainers"])),
        ("main", items(&pod_spec["containers"])),
    ];

    for (group, group_items) in container_groups {
        for c in group_items {
            if container_entries.len() >= MAX_SPEC_ROWS {
                return Err("Kubernetes manifests exceed 1024 containers".into());
            }
            let c_name = text(&c["name"]);
            let c_name = if c_name.is_empty() {
                "container"
            } else {
                c_name
            };
            let label = if group == "init" {
                format!("{res_name}/{c_name} (init)")
            } else {
                format!("{res_name}/{c_name}")
            };

            let image = text(&c["image"]);
            let ports = items(&c["ports"])
                .filter_map(|p| {
                    let port = p.get("containerPort").and_then(Value::as_i64)?;
                    let proto = p.get("protocol").and_then(Value::as_str).unwrap_or("TCP");
                    Some(format!("{port}/{proto}"))
                })
                .collect::<Vec<_>>()
                .join(", ");

            let resources = summarize_resources(&c["resources"]);

            let mut sec_notes = Vec::new();
            if !image.is_empty() && is_unpinned_image(image) {
                push_alert("unpinned image");
                sec_notes.push("unpinned image".to_owned());
            }
            if c["securityContext"]["privileged"].as_bool() == Some(true) {
                push_alert("privileged");
                sec_notes.push("privileged".to_owned());
            }
            if c["securityContext"]["runAsUser"].as_i64() == Some(0) {
                push_alert("runs as root");
                sec_notes.push("runAsUser=0".to_owned());
            }
            if group == "main"
                && c["resources"]["limits"]
                    .as_object()
                    .is_none_or(serde_json::Map::is_empty)
            {
                push_alert("no resource limits");
                sec_notes.push("no limits".to_owned());
            }

            let mut env_parts = Vec::new();
            for env in items(&c["env"]) {
                let env_name = text(&env["name"]);
                if env_name.is_empty() {
                    continue;
                }
                if let Some(raw_val) = env.get("value").filter(|v| !v.is_null()) {
                    let val_owned = repr(raw_val);
                    let val = val_owned.as_str();
                    if mask {
                        let (shown, masked) = mask_secret_if_sensitive(env_name, val, true);
                        if masked {
                            *masked_count += 1;
                            push_alert("hardcoded secret env");
                        }
                        env_parts.push(format!("{env_name}={shown}"));
                    } else {
                        if super::config::is_sensitive_secret(env_name, val) {
                            push_alert("hardcoded secret env");
                        }
                        let displayed = crate::util::truncate_within(val, 40);
                        env_parts.push(format!("{env_name}={displayed}"));
                    }
                } else if let Some(vf) = env.get("valueFrom").and_then(Value::as_object) {
                    let source_ref = if let Some(sr) = vf.get("secretKeyRef") {
                        format!("secret:{}/{}", text(&sr["name"]), text(&sr["key"]))
                    } else if let Some(cr) = vf.get("configMapKeyRef") {
                        format!("configmap:{}/{}", text(&cr["name"]), text(&cr["key"]))
                    } else if let Some(fr) = vf.get("fieldRef") {
                        format!("field:{}", text(&fr["fieldPath"]))
                    } else {
                        "valueFrom".into()
                    };
                    env_parts.push(format!("{env_name}={source_ref}"));
                }
            }

            let env_and_sec = match (env_parts.is_empty(), sec_notes.is_empty()) {
                (true, true) => String::new(),
                (false, true) => env_parts.join(", "),
                (true, false) => format!("[{}]", sec_notes.join(", ")),
                (false, false) => format!("{} [{}]", env_parts.join(", "), sec_notes.join(", ")),
            };

            container_entries.push(Entry {
                name: label,
                cells: vec![
                    Cell::Text(image.to_owned()),
                    Cell::Text(ports),
                    Cell::Text(resources),
                    Cell::Text(env_and_sec),
                ],
            });
        }
    }
    Ok(())
}

fn summarize_resources(res: &Value) -> String {
    let mut parts = Vec::new();
    for kind in ["requests", "limits"] {
        if let Some(map) = res.get(kind).and_then(Value::as_object) {
            let items_str = map
                .iter()
                .map(|(k, v)| format!("{k}={}", repr(v)))
                .collect::<Vec<_>>()
                .join(", ");
            if !items_str.is_empty() {
                parts.push(format!("{kind}: {items_str}"));
            }
        }
    }
    parts.join(" | ")
}

fn summarize_service(spec: Option<&Value>) -> String {
    let Some(spec) = spec else {
        return String::new();
    };
    let svc_type = spec
        .get("type")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("ClusterIP");
    let ports = items(&spec["ports"])
        .filter_map(|p| {
            let port = p.get("port").and_then(Value::as_i64)?;
            let target = repr(&p["targetPort"]);
            let proto = p.get("protocol").and_then(Value::as_str).unwrap_or("TCP");
            if target.is_empty() {
                Some(format!("{port}/{proto}"))
            } else {
                Some(format!("{port}->{target}/{proto}"))
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let selector = entries(&spec["selector"])
        .map(|(k, v)| format!("{k}={}", repr(v)))
        .collect::<Vec<_>>()
        .join(", ");
    let mut parts = vec![format!("type: {svc_type}")];
    if !ports.is_empty() {
        parts.push(format!("ports: {ports}"));
    }
    if !selector.is_empty() {
        parts.push(format!("selector: {selector}"));
    }
    parts.join(", ")
}

fn summarize_ingress(spec: Option<&Value>) -> String {
    let Some(spec) = spec else {
        return String::new();
    };
    let class_name = text(&spec["ingressClassName"]);
    let mut routes = Vec::new();
    for rule in items(&spec["rules"]) {
        let host = rule.get("host").and_then(Value::as_str).unwrap_or("*");
        for path in items(&rule["http"]["paths"]) {
            let p = path.get("path").and_then(Value::as_str).unwrap_or("/");
            let svc = text(&path["backend"]["service"]["name"]);
            let port = path["backend"]["service"]["port"]["number"]
                .as_i64()
                .map(|n| n.to_string())
                .unwrap_or_else(|| text(&path["backend"]["service"]["port"]["name"]).to_owned());
            if svc.is_empty() {
                routes.push(format!("{host}{p}"));
            } else if port.is_empty() {
                routes.push(format!("{host}{p} -> {svc}"));
            } else {
                routes.push(format!("{host}{p} -> {svc}:{port}"));
            }
        }
        if items(&rule["http"]["paths"]).next().is_none() {
            routes.push(host.to_owned());
        }
    }
    let tls_hosts = items(&spec["tls"])
        .flat_map(|t| items(&t["hosts"]))
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    let mut parts = Vec::new();
    if !class_name.is_empty() {
        parts.push(format!("class: {class_name}"));
    }
    if !routes.is_empty() {
        parts.push(routes.join(", "));
    }
    if !tls_hosts.is_empty() {
        parts.push(format!("TLS: {}", tls_hosts.join(", ")));
    }
    parts.join("; ")
}

#[allow(clippy::too_many_arguments)]
fn collect_config_entries(
    res_name: &str,
    kind: &str,
    primary: Option<&Value>,
    secondary: Option<&Value>,
    is_secret: bool,
    mask: bool,
    config_entries: &mut Vec<Entry>,
    masked_count: &mut usize,
) -> Result<usize, String> {
    let mut count = 0usize;
    for source_map in [primary, secondary].into_iter().flatten() {
        for (k, v) in entries(source_map) {
            if config_entries.len() >= MAX_SPEC_ROWS {
                return Err("Kubernetes manifests exceed 1024 config/secret entries".into());
            }
            count += 1;
            let raw = repr(v);
            let shown = if is_secret {
                if mask {
                    *masked_count += 1;
                    "********".to_owned()
                } else {
                    crate::util::truncate_within(&raw, 80)
                }
            } else {
                let (masked_val, was_masked) = mask_secret_if_sensitive(k, &raw, mask);
                if was_masked {
                    *masked_count += 1;
                }
                crate::util::truncate_within(&masked_val, 80)
            };
            config_entries.push(Entry {
                name: k.to_owned(),
                cells: vec![Cell::Text(format!("{kind}/{res_name}")), Cell::Text(shown)],
            });
        }
    }
    Ok(count)
}

fn summarize_network_policy(spec: Option<&Value>) -> String {
    let Some(spec) = spec else {
        return String::new();
    };
    let policy_types = items(&spec["policyTypes"])
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let ingress = items(&spec["ingress"]).count();
    let egress = items(&spec["egress"]).count();
    let mut parts = Vec::new();
    if !policy_types.is_empty() {
        parts.push(format!("types: {policy_types}"));
    }
    parts.push(format!("ingress rules: {ingress}"));
    parts.push(format!("egress rules: {egress}"));
    parts.join(", ")
}

fn summarize_rbac_role(rules: Option<&Value>, res_alerts: &mut Vec<String>) -> String {
    let Some(rules) = rules else {
        return "0 rules".into();
    };
    let mut count = 0usize;
    let mut wildcard = false;
    for rule in items(rules) {
        count += 1;
        for field_name in ["verbs", "resources", "apiGroups"] {
            if items(&rule[field_name]).any(|v| v.as_str() == Some("*")) {
                wildcard = true;
            }
        }
    }
    if wildcard {
        res_alerts.push("wildcard RBAC".into());
    }
    format!("{count} rules")
}

fn summarize_hpa(spec: Option<&Value>) -> String {
    let Some(spec) = spec else {
        return String::new();
    };
    let target_kind = text(&spec["scaleTargetRef"]["kind"]);
    let target_name = text(&spec["scaleTargetRef"]["name"]);
    let target = join_nonempty(&[target_kind, target_name], "/");
    let min_r = spec
        .get("minReplicas")
        .and_then(Value::as_i64)
        .map_or_else(|| "?".into(), |n| n.to_string());
    let max_r = spec
        .get("maxReplicas")
        .and_then(Value::as_i64)
        .map_or_else(|| "?".into(), |n| n.to_string());
    if target.is_empty() {
        format!("replicas: {min_r}..{max_r}")
    } else {
        format!("target: {target}, replicas: {min_r}..{max_r}")
    }
}

fn summarize_generic_spec(spec: Option<&Value>) -> String {
    let Some(spec) = spec else {
        return String::new();
    };
    let keys = entries(spec)
        .take(6)
        .map(|(k, _)| k)
        .collect::<Vec<_>>()
        .join(", ");
    if keys.is_empty() {
        String::new()
    } else {
        format!("spec: {keys}")
    }
}

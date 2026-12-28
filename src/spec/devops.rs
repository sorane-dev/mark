// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;

use crate::disclosure::{Cell, Entry, Layout, Section};

use super::config::mask_secret_if_sensitive;
use super::{
    MAX_SPEC_ROWS, Rendered, SpecLayout, attribute, bool_attr, entries, items, join_nonempty,
    nonempty_attr, push_section, repr, text, value_with_lang,
};

pub(super) fn render_github_actions(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Rendered {
    if let Some(svg) = super::infra_diagrams::render_github_actions_svg(source, attrs, theme)? {
        return super::diagram_util::wrap_diagram_html(
            source,
            "github-actions",
            "yaml",
            "GitHub Actions workflow",
            attrs,
            svg,
        );
    }
    let spec_layout = SpecLayout::parse(attrs, Layout::Tree, false)?;
    let job_filter = attribute(attrs, "job");
    let custom_title = nonempty_attr(attrs, "title");

    let (root, src_lang) = value_with_lang(source)?;
    let obj = root
        .as_object()
        .ok_or("expected a GitHub Actions workflow mapping")?;
    let jobs_val = obj
        .get("jobs")
        .filter(|v| v.is_object() && !v.as_object().expect("obj").is_empty())
        .ok_or("GitHub Actions workflow requires a non-empty 'jobs' mapping")?;

    let workflow_name = text(&root["name"]);
    let title = custom_title.unwrap_or_else(|| {
        if workflow_name.is_empty() {
            "GitHub Actions workflow".into()
        } else {
            workflow_name.to_owned()
        }
    });

    let triggers = summarize_triggers(obj.get("on").or_else(|| obj.get("true")));
    let permissions = summarize_value_compact(&root["permissions"]);
    let concurrency = summarize_value_compact(&root["concurrency"]);

    let mut job_entries = Vec::new();
    let mut step_entries = Vec::new();
    let mut unpinned_actions = 0usize;

    for (job_id, job_val) in entries(jobs_val) {
        if job_entries.len() >= MAX_SPEC_ROWS {
            return Err("GitHub Actions workflow exceeds 1024 jobs".into());
        }
        if let Some(ref want) = job_filter
            && !job_id.eq_ignore_ascii_case(want)
        {
            continue;
        }
        let job_name = text(&job_val["name"]);
        let runs_on = summarize_list_or_scalar(&job_val["runs-on"]);
        let needs = summarize_list_or_scalar(&job_val["needs"]);
        let environment = match &job_val["environment"] {
            Value::String(s) => s.clone(),
            Value::Object(map) => map
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            _ => String::new(),
        };
        let matrix = summarize_matrix(&job_val["strategy"]["matrix"]);
        let steps_arr: Vec<&Value> = items(&job_val["steps"]).collect();

        for (step_idx, step) in steps_arr.iter().enumerate() {
            if step_entries.len() >= MAX_SPEC_ROWS {
                return Err("GitHub Actions workflow exceeds 1024 steps".into());
            }
            let step_name = step["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    step["uses"]
                        .as_str()
                        .or_else(|| {
                            step["run"]
                                .as_str()
                                .map(|r| r.lines().next().unwrap_or("run"))
                        })
                        .unwrap_or("step")
                });
            let (kind, detail, pin_note) = if let Some(uses) = step["uses"].as_str() {
                let pinned = is_sha_pinned_action(uses);
                if !pinned && !uses.starts_with("./") {
                    unpinned_actions += 1;
                }
                let pin = if pinned {
                    "SHA-pinned"
                } else if uses.starts_with("./") {
                    "Local"
                } else {
                    "Mutable ref"
                };
                ("uses", uses.to_owned(), pin.to_owned())
            } else if let Some(run) = step["run"].as_str() {
                let first_line = run.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                (
                    "run",
                    crate::util::truncate_within(first_line.trim(), 80),
                    String::new(),
                )
            } else {
                ("step", String::new(), String::new())
            };
            step_entries.push(Entry {
                name: format!("{job_id} #{} {step_name}", step_idx + 1),
                cells: vec![
                    Cell::Text(kind.into()),
                    Cell::Text(detail),
                    Cell::Text(pin_note),
                ],
            });
        }

        let display_name = if job_name.is_empty() {
            job_id.to_owned()
        } else {
            format!("{job_id} ({job_name})")
        };
        job_entries.push(Entry {
            name: display_name,
            cells: vec![
                Cell::Text(runs_on),
                Cell::Text(needs),
                Cell::Text(environment),
                Cell::Text(matrix),
                Cell::Text(steps_arr.len().to_string()),
            ],
        });
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Jobs",
        &["Job", "Runs on", "Needs", "Environment", "Matrix", "Steps"],
        job_entries,
    );
    push_section(
        &mut sections,
        "Steps",
        &["Step", "Kind", "Action / Command", "Pinning"],
        step_entries,
    );

    let job_count = entries(jobs_val).count().to_string();
    let unpinned_str = unpinned_actions.to_string();

    let overview = [
        ("Triggers", triggers.as_str()),
        ("Jobs", job_count.as_str()),
        ("Permissions", permissions.as_str()),
        ("Concurrency", concurrency.as_str()),
        ("Mutable action refs", unpinned_str.as_str()),
    ];

    Ok(spec_layout
        .view(&title, source, src_lang, "github-actions")
        .render(&overview, &sections))
}

pub(super) fn render_docker_compose(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Rendered {
    let mask = bool_attr(attrs, "mask", true)?;
    if let Some(svg) = super::infra_diagrams::render_docker_compose_svg(source, attrs, theme)? {
        let secret_vals = if mask {
            collect_compose_source_secrets(source)
        } else {
            Vec::new()
        };
        let display_source =
            super::redact_source_secrets(source, &secret_vals, !secret_vals.is_empty());
        return super::diagram_util::wrap_diagram_html(
            &display_source,
            "docker-compose",
            "yaml",
            "Docker Compose services",
            attrs,
            svg,
        );
    }
    let spec_layout = SpecLayout::parse(attrs, Layout::Tree, false)?;
    let service_filter = attribute(attrs, "service");
    let custom_title = nonempty_attr(attrs, "title");

    let (root, src_lang) = value_with_lang(source)?;
    let obj = root
        .as_object()
        .ok_or("expected a Docker Compose YAML/JSON mapping")?;
    let services_val = obj
        .get("services")
        .filter(|v| v.as_object().is_some_and(|m| !m.is_empty()))
        .ok_or("Docker Compose specification requires a non-empty 'services' mapping")?;

    let title = custom_title.unwrap_or_else(|| {
        let proj = text(&root["name"]);
        if proj.is_empty() {
            "Docker Compose services".into()
        } else {
            format!("Compose: {proj}")
        }
    });

    let mut service_entries = Vec::new();
    let mut env_entries = Vec::new();
    let mut masked_secrets = 0usize;

    for (svc_name, svc) in entries(services_val) {
        if service_entries.len() >= MAX_SPEC_ROWS {
            return Err("Docker Compose exceeds 1024 services".into());
        }
        if let Some(ref want) = service_filter
            && !svc_name.eq_ignore_ascii_case(want)
        {
            continue;
        }

        let image_or_build = match svc.get("image").and_then(Value::as_str) {
            Some(img) => img.to_owned(),
            None => match &svc["build"] {
                Value::String(ctx) => format!("build: {ctx}"),
                Value::Object(map) => {
                    let ctx = map.get("context").and_then(Value::as_str).unwrap_or(".");
                    let df = map.get("dockerfile").and_then(Value::as_str);
                    match df {
                        Some(f) => format!("build: {ctx} ({f})"),
                        None => format!("build: {ctx}"),
                    }
                }
                _ => String::new(),
            },
        };

        let ports = format_compose_ports(&svc["ports"]);
        let depends_on = format_compose_depends(&svc["depends_on"]);
        let volumes = format_compose_volumes(&svc["volumes"]);
        let networks = format_compose_networks(&svc["networks"]);
        let restart = text(&svc["restart"]).to_owned();
        let healthcheck = format_healthcheck(&svc["healthcheck"]);

        let restart_tag = if restart.is_empty() {
            String::new()
        } else {
            format!("restart={restart}")
        };
        let health_tag = if healthcheck.is_empty() {
            String::new()
        } else {
            format!("health={healthcheck}")
        };
        let runtime = join_nonempty(&[&restart_tag, &health_tag], " · ");

        service_entries.push(Entry {
            name: svc_name.to_owned(),
            cells: vec![
                Cell::Text(image_or_build),
                Cell::Text(ports),
                Cell::Text(depends_on),
                Cell::Text(volumes),
                Cell::Text(networks),
                Cell::Text(runtime),
            ],
        });

        collect_compose_env(
            svc_name,
            &svc["environment"],
            mask,
            &mut env_entries,
            &mut masked_secrets,
        )?;
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Services",
        &[
            "Service",
            "Image / Build",
            "Ports",
            "Depends on",
            "Volumes",
            "Networks",
            "Runtime",
        ],
        service_entries,
    );
    push_section(
        &mut sections,
        "Service environment",
        &["Key", "Value", "Handling"],
        env_entries,
    );

    if let Some(net_map) = obj.get("networks").and_then(Value::as_object)
        && !net_map.is_empty()
    {
        if net_map.len() > MAX_SPEC_ROWS {
            return Err("Docker Compose preview exceeds 1024 networks".into());
        }
        sections.push(Section::new(
            "Networks",
            &["Network", "Driver / Config"],
            net_map
                .iter()
                .map(|(k, v)| Entry {
                    name: k.clone(),
                    cells: vec![Cell::Text(summarize_value_compact(v))],
                })
                .collect(),
        ));
    }
    if let Some(vol_map) = obj.get("volumes").and_then(Value::as_object)
        && !vol_map.is_empty()
    {
        if vol_map.len() > MAX_SPEC_ROWS {
            return Err("Docker Compose preview exceeds 1024 volumes".into());
        }
        sections.push(Section::new(
            "Volumes",
            &["Volume", "Driver / Config"],
            vol_map
                .iter()
                .map(|(k, v)| Entry {
                    name: k.clone(),
                    cells: vec![Cell::Text(summarize_value_compact(v))],
                })
                .collect(),
        ));
    }

    let svc_count = entries(services_val).count().to_string();
    let masked_str = masked_secrets.to_string();
    let version = text(&root["version"]);

    let overview = [
        ("Services", svc_count.as_str()),
        ("Version", version),
        ("Masked secrets", masked_str.as_str()),
    ];

    let secret_vals = if mask {
        collect_compose_root_secrets(services_val)
    } else {
        Vec::new()
    };
    let display_source = super::redact_source_secrets(
        source,
        &secret_vals,
        masked_secrets > 0 || !secret_vals.is_empty(),
    );
    Ok(spec_layout
        .view(&title, &display_source, src_lang, "docker-compose")
        .render(&overview, &sections))
}

fn collect_compose_source_secrets(source: &str) -> Vec<String> {
    let Ok((root, _)) = value_with_lang(source) else {
        return Vec::new();
    };
    collect_compose_root_secrets(&root["services"])
}

fn collect_compose_root_secrets(services_val: &Value) -> Vec<String> {
    let mut secrets = Vec::new();
    for (_, svc) in entries(services_val) {
        match &svc["environment"] {
            Value::Object(map) => {
                for (k, v) in map {
                    let s = repr(v);
                    if !s.is_empty() && super::config::mask_secret_if_sensitive(k, &s, true).1 {
                        secrets.push(s);
                    }
                }
            }
            Value::Array(arr) => {
                for item in arr {
                    if let Some(entry) = item.as_str()
                        && let Some((k, v)) = entry.split_once('=')
                        && !v.is_empty()
                        && super::config::mask_secret_if_sensitive(k.trim(), v.trim(), true).1
                    {
                        secrets.push(v.trim().to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    secrets
}

fn summarize_triggers(val: Option<&Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    match v {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(map) => map
            .iter()
            .map(|(event, cfg)| {
                let branches = cfg
                    .get("branches")
                    .or_else(|| cfg.get("tags"))
                    .map(summarize_list_or_scalar)
                    .unwrap_or_default();
                if branches.is_empty() {
                    event.clone()
                } else {
                    format!("{event} ({branches})")
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

fn summarize_list_or_scalar(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr.iter().map(repr).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
        other => repr(other),
    }
}

fn summarize_matrix(val: &Value) -> String {
    let Some(map) = val.as_object() else {
        return String::new();
    };
    map.iter()
        .map(|(k, v)| format!("{k}=[{}]", summarize_list_or_scalar(v)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn summarize_value_compact(val: &Value) -> String {
    match val {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Object(map) if map.is_empty() => "default".into(),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| format!("{k}: {}", repr(v)))
            .collect::<Vec<_>>()
            .join(", "),
        other => repr(other),
    }
}

fn is_sha_pinned_action(uses: &str) -> bool {
    let Some((_, reference)) = uses.rsplit_once('@') else {
        return false;
    };
    if uses.starts_with("docker://") {
        return reference
            .strip_prefix("sha256:")
            .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            || reference
                .strip_prefix("sha512:")
                .is_some_and(|hex| hex.len() == 128 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    reference.len() >= 40 && reference.bytes().all(|b| b.is_ascii_hexdigit())
}

fn format_compose_ports(val: &Value) -> String {
    items(val)
        .map(|p| match p {
            Value::String(s) => s.clone(),
            Value::Object(map) => {
                let target = map.get("target").map(repr).unwrap_or_default();
                let published = map.get("published").map(repr).unwrap_or_default();
                let proto = map.get("protocol").and_then(Value::as_str).unwrap_or("");
                let base = if published.is_empty() {
                    target
                } else {
                    format!("{published}:{target}")
                };
                if proto.is_empty() {
                    base
                } else {
                    format!("{base}/{proto}")
                }
            }
            other => repr(other),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_compose_depends(val: &Value) -> String {
    match val {
        Value::Array(arr) => arr.iter().map(repr).collect::<Vec<_>>().join(", "),
        Value::Object(map) => map
            .iter()
            .map(|(svc, cfg)| {
                let cond = cfg.get("condition").and_then(Value::as_str).unwrap_or("");
                if cond.is_empty() {
                    svc.clone()
                } else {
                    format!("{svc} ({cond})")
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

fn format_compose_volumes(val: &Value) -> String {
    items(val)
        .filter_map(|v| match v {
            Value::String(s) => Some(s.clone()),
            Value::Object(map) => {
                let src = map.get("source").and_then(Value::as_str).unwrap_or("");
                let tgt = map.get("target").and_then(Value::as_str).unwrap_or("");
                Some(format!("{src}:{tgt}"))
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_compose_networks(val: &Value) -> String {
    match val {
        Value::Array(arr) => arr.iter().map(repr).collect::<Vec<_>>().join(", "),
        Value::Object(map) => map.keys().cloned().collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

fn format_healthcheck(val: &Value) -> String {
    let Some(map) = val.as_object() else {
        return String::new();
    };
    if map.get("disable").and_then(Value::as_bool) == Some(true) {
        return "disabled".into();
    }
    match map.get("test") {
        Some(Value::String(s)) => crate::util::truncate_within(s, 48),
        Some(Value::Array(arr)) => {
            crate::util::truncate_within(&arr.iter().map(repr).collect::<Vec<_>>().join(" "), 48)
        }
        _ => String::new(),
    }
}

fn collect_compose_env(
    service: &str,
    env: &Value,
    mask: bool,
    out: &mut Vec<Entry>,
    masked_secrets: &mut usize,
) -> Result<(), String> {
    let mut push_pair = |key: &str, raw_val: &str, inherited: bool| -> Result<(), String> {
        if out.len() >= MAX_SPEC_ROWS {
            return Err("Docker Compose environment exceeds 1024 entries".into());
        }
        let (shown, state) = if inherited {
            ("(inherited)".into(), "Inherited")
        } else {
            let (masked_val, masked) = mask_secret_if_sensitive(key, raw_val, mask);
            if masked {
                *masked_secrets += 1;
            }
            (masked_val, if masked { "Masked" } else { "Plain" })
        };
        out.push(Entry {
            name: format!("{service}.{key}"),
            cells: vec![Cell::Text(shown), Cell::Text(state.into())],
        });
        Ok(())
    };

    match env {
        Value::Array(arr) => {
            for item in arr {
                if let Some(s) = item.as_str() {
                    if let Some((k, v)) = s.split_once('=') {
                        push_pair(k.trim(), v, false)?;
                    } else {
                        push_pair(s.trim(), "", true)?;
                    }
                }
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                push_pair(k, &repr(v), false)?;
            }
        }
        _ => {}
    }
    Ok(())
}

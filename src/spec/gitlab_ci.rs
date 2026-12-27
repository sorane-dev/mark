// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
};

use serde_json::Value;

use crate::{
    Theme,
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{
        Cell, Entry, Layout, RenderConfig, append_source_disclosure, parse_include_source,
        render_disclosure_view, render_source_only, source_label_for_lang,
    },
    fence::{DiagramImage, render_image},
    inline::escape,
    util::truncate_chars,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, attribute, bool_attr,
    config::mask_secret_if_sensitive, findings_section, findings_summary_count,
    findings_to_extract, is_unpinned_image, nonempty_attr, push_finding, push_section, repr,
    value_with_lang,
};

const RESERVED_TOP_KEYS: &[&str] = &[
    "default",
    "include",
    "stages",
    "variables",
    "workflow",
    "image",
    "services",
    "before_script",
    "after_script",
    "cache",
    "spec",
];

const MAX_DIAGRAM_JOBS: usize = 48;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CiLayout {
    Table,
    Tree,
    Diagram,
    Source,
}

impl CiLayout {
    fn parse(attrs: &str) -> Result<Self, String> {
        match attribute(attrs, "layout").as_deref() {
            None | Some("table") => Ok(Self::Table),
            Some("tree") => Ok(Self::Tree),
            Some("diagram" | "svg") => Ok(Self::Diagram),
            Some("source") => Ok(Self::Source),
            Some(_) => Err("expected layout=table, tree, diagram, svg, or source".into()),
        }
    }
}

struct CiJob {
    name: String,
    stage: String,
    image: String,
    needs: Vec<String>,
    rules_summary: String,
    script_count: usize,
}

struct ParsedGitLabCi {
    stages: Vec<String>,
    jobs: Vec<CiJob>,
    variables: Vec<(String, String)>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str, theme: Option<&Theme>) -> Rendered {
    let layout = CiLayout::parse(attrs)?;
    let include_source = parse_include_source(attrs)?;
    let mask = bool_attr(attrs, "mask", true)?;
    let stage_filter = attribute(attrs, "stage");
    let job_filter = attribute(attrs, "job");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "GitLab CI pipeline".into());

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_gitlab_ci(&data, mask)?;
    let filtered: Vec<&CiJob> = parsed
        .jobs
        .iter()
        .filter(|j| {
            stage_filter
                .as_deref()
                .is_none_or(|sf| j.stage.eq_ignore_ascii_case(sf))
                && job_filter.as_deref().is_none_or(|jf| {
                    j.name
                        .to_ascii_lowercase()
                        .contains(&jf.to_ascii_lowercase())
                })
        })
        .collect();

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang,
        source_label: source_label_for_lang("gitlab-ci"),
        include_source,
    };

    match layout {
        CiLayout::Source => Ok(render_source_only(&config)),
        CiLayout::Diagram => {
            let svg = render_diagram_svg(&parsed.stages, &filtered, theme)?;
            let mut html = render_image(source, "gitlab-ci", attrs, DiagramImage::Svg(svg))?;
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        CiLayout::Table | CiLayout::Tree => {
            let mut sections = Vec::new();
            let job_entries: Vec<Entry> = filtered
                .iter()
                .map(|j| Entry {
                    name: j.name.clone(),
                    cells: vec![
                        Cell::Text(j.stage.clone()),
                        Cell::Text(if j.image.is_empty() {
                            "—".into()
                        } else {
                            j.image.clone()
                        }),
                        Cell::Text(if j.needs.is_empty() {
                            "—".into()
                        } else {
                            j.needs.join(", ")
                        }),
                        Cell::Text(j.rules_summary.clone()),
                        Cell::Text(format!("{} cmd(s)", j.script_count)),
                    ],
                })
                .collect();
            push_section(
                &mut sections,
                "Jobs",
                &[
                    "Job",
                    "Stage",
                    "Image",
                    "Needs",
                    "Trigger / Rules",
                    "Script",
                ],
                job_entries,
            );

            let var_entries: Vec<Entry> = parsed
                .variables
                .iter()
                .map(|(k, v)| Entry {
                    name: k.clone(),
                    cells: vec![Cell::Text(v.clone())],
                })
                .collect();
            push_section(
                &mut sections,
                "Variables",
                &["Variable", "Value"],
                var_entries,
            );

            if let Some(sec) =
                findings_section("Static pipeline audits", "Subject", &parsed.findings)
            {
                sections.push(sec);
            }

            let stages_str = parsed.stages.join(" → ");
            let job_count = filtered.len().to_string();
            let finding_summary = findings_summary_count(parsed.findings.len());
            let mut overview = vec![("Jobs", job_count.as_str())];
            if !stages_str.is_empty() {
                overview.push(("Stages", stages_str.as_str()));
            }
            if !finding_summary.is_empty() {
                overview.push(("Audits", finding_summary.as_str()));
            }
            let disc = if layout == CiLayout::Tree {
                Layout::Tree
            } else {
                Layout::Table
            };
            Ok(render_disclosure_view(disc, &config, &overview, &sections))
        }
    }
}

pub(super) fn render_svg(
    source: &str,
    attrs: &str,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    if CiLayout::parse(attrs)? != CiLayout::Diagram {
        return Ok(None);
    }
    let (data, _) = value_with_lang(source)?;
    let parsed = parse_gitlab_ci(&data, true)?;
    let jobs: Vec<&CiJob> = parsed.jobs.iter().collect();
    render_diagram_svg(&parsed.stages, &jobs, theme).map(Some)
}

pub(super) fn extract(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_gitlab_ci(&data, true) else {
        return SpecBlockExtraction::default();
    };
    let entities = parsed
        .jobs
        .iter()
        .map(|j| ExtractedEntity {
            kind: "ci-job".into(),
            id: j.name.clone(),
            anchor: None,
            label: Some(format!("{} [{}]", j.name, j.stage)),
            references: j.needs.clone(),
        })
        .collect();
    SpecBlockExtraction {
        title: Some("GitLab CI pipeline".into()),
        entities,
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_gitlab_ci(data: &Value, mask: bool) -> Result<ParsedGitLabCi, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected a GitLab CI YAML/JSON mapping".to_owned())?;
    let mut findings = Vec::new();

    let mut stages: Vec<String> = obj
        .get("stages")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_else(|| vec!["build".into(), "test".into(), "deploy".into()]);

    let default_image = extract_image(
        obj.get("default")
            .and_then(|d| d.get("image"))
            .or_else(|| obj.get("image")),
    );
    if !default_image.is_empty() && is_unpinned_image(&default_image) {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Unpinned default container image",
            "default.image",
            format!("Default image '{default_image}' uses ':latest' or omits a digest/tag"),
        );
    }

    let mut variables = Vec::new();
    if let Some(vars) = obj.get("variables").and_then(Value::as_object) {
        for (k, v) in vars {
            let raw_val = match v {
                Value::Object(m) => m.get("value").map(repr).unwrap_or_else(|| repr(v)),
                _ => repr(v),
            };
            let (shown, is_secret) = mask_secret_if_sensitive(k, &raw_val, mask);
            if is_secret && !raw_val.starts_with('$') {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Hardcoded secret variable",
                    k,
                    format!("Pipeline variable '{k}' appears to contain a literal secret"),
                );
            }
            variables.push((k.clone(), shown));
        }
    }

    let mut jobs = Vec::new();
    let mut job_names = HashSet::new();
    for (key, val) in obj {
        if key.starts_with('.') || RESERVED_TOP_KEYS.contains(&key.as_str()) {
            continue;
        }
        let Some(job_obj) = val.as_object() else {
            continue;
        };
        if jobs.len() >= MAX_SPEC_ROWS {
            return Err("GitLab CI exceeds 1024 jobs".into());
        }
        job_names.insert(key.clone());
        let stage = job_obj
            .get("stage")
            .and_then(Value::as_str)
            .unwrap_or("test")
            .to_owned();
        if !stages.iter().any(|s| s == &stage) {
            stages.push(stage.clone());
            push_finding(
                &mut findings,
                Severity::Medium,
                "Undeclared stage",
                key,
                format!("Job '{key}' references stage '{stage}' not listed in top-level 'stages'"),
            );
        }
        let image = {
            let local = extract_image(job_obj.get("image"));
            if local.is_empty() {
                default_image.clone()
            } else {
                if is_unpinned_image(&local) {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Unpinned job container image",
                        key,
                        format!("Job '{key}' image '{local}' uses ':latest' or omits a tag/digest"),
                    );
                }
                local
            }
        };
        let needs = extract_needs(job_obj.get("needs"));
        if job_obj.contains_key("only") || job_obj.contains_key("except") {
            push_finding(
                &mut findings,
                Severity::Info,
                "Legacy only/except syntax",
                key,
                format!("Job '{key}' uses legacy 'only'/'except' instead of 'rules'"),
            );
        }
        let rules_summary = if let Some(arr) = job_obj.get("rules").and_then(Value::as_array) {
            format!("{} rule(s)", arr.len())
        } else if job_obj.contains_key("only") {
            "only".into()
        } else if let Some(when) = job_obj.get("when").and_then(Value::as_str) {
            format!("when: {when}")
        } else {
            "default".into()
        };
        let script_count = match job_obj.get("script") {
            Some(Value::Array(arr)) => arr.len(),
            Some(Value::String(_)) => 1,
            _ => 0,
        };
        jobs.push(CiJob {
            name: key.clone(),
            stage,
            image,
            needs,
            rules_summary,
            script_count,
        });
    }

    if jobs.is_empty() {
        return Err("expected at least one GitLab CI job definition".into());
    }

    for job in &jobs {
        for dep in &job.needs {
            if !job_names.contains(dep) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Undefined needs dependency",
                    &job.name,
                    format!("Job '{}' needs undefined job '{dep}'", job.name),
                );
            }
        }
    }

    Ok(ParsedGitLabCi {
        stages,
        jobs,
        variables,
        findings,
    })
}

fn extract_image(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Object(m)) => m
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_owned(),
        _ => String::new(),
    }
}

fn extract_needs(val: Option<&Value>) -> Vec<String> {
    let Some(arr) = val.and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| match item {
            Value::String(s) => Some(s.trim().to_owned()),
            Value::Object(m) => m
                .get("job")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_owned()),
            _ => None,
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn render_diagram_svg(
    stages: &[String],
    jobs: &[&CiJob],
    theme: Option<&Theme>,
) -> Result<String, String> {
    if jobs.len() > MAX_DIAGRAM_JOBS {
        return Err(format!(
            "GitLab CI diagram supports at most {MAX_DIAGRAM_JOBS} jobs"
        ));
    }

    let text_color = theme.and_then(|t| t.color("text")).unwrap_or("#1f2937");
    let muted = theme.and_then(|t| t.color("muted")).unwrap_or("#6b7280");
    let accent = theme
        .and_then(|t| t.color("primary"))
        .or_else(|| theme.and_then(|t| t.chart_colors().first().map(String::as_str)))
        .unwrap_or("#2563eb");
    let surface = theme
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#f8fafc");
    let border = theme.and_then(|t| t.color("border")).unwrap_or("#cbd5e1");

    // Group jobs by stage preserving stage order
    let mut stage_cols: Vec<(&str, Vec<&CiJob>)> = Vec::new();
    for s in stages {
        let in_stage: Vec<&CiJob> = jobs.iter().copied().filter(|j| &j.stage == s).collect();
        if !in_stage.is_empty() {
            stage_cols.push((s.as_str(), in_stage));
        }
    }
    if stage_cols.is_empty() {
        return Err("no jobs available to render pipeline diagram".into());
    }

    let col_w = 190usize;
    let col_gap = 64usize;
    let box_h = 54usize;
    let row_gap = 18usize;
    let header_h = 30usize;
    let pad = 20usize;
    let max_rows = stage_cols.iter().map(|(_, js)| js.len()).max().unwrap_or(1);

    let width = pad * 2 + stage_cols.len() * col_w + stage_cols.len().saturating_sub(1) * col_gap;
    let height = pad * 2 + header_h + max_rows * box_h + max_rows.saturating_sub(1) * row_gap;

    let mut pos: HashMap<&str, (usize, usize)> = HashMap::new();
    for (c_idx, (_, col_jobs)) in stage_cols.iter().enumerate() {
        let x = pad + c_idx * (col_w + col_gap);
        for (r_idx, job) in col_jobs.iter().enumerate() {
            let y = pad + header_h + r_idx * (box_h + row_gap);
            pos.insert(job.name.as_str(), (x, y));
        }
    }

    let mut svg = String::new();
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" style=\"background:transparent;font-family:ui-sans-serif,system-ui,sans-serif\">"
    );
    let _ = writeln!(
        svg,
        "<defs><marker id=\"gl-arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"{accent}\"/></marker></defs>"
    );

    // Stage headers
    for (c_idx, (stage_name, _)) in stage_cols.iter().enumerate() {
        let x = pad + c_idx * (col_w + col_gap);
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"11\" font-weight=\"700\" fill=\"{muted}\">{}</text>",
            x + 4,
            pad + 16,
            escape(&stage_name.to_ascii_uppercase())
        );
    }

    // Explicit `needs` DAG edges
    for job in jobs {
        let Some(&(tx, ty)) = pos.get(job.name.as_str()) else {
            continue;
        };
        for dep in &job.needs {
            let Some(&(sx, sy)) = pos.get(dep.as_str()) else {
                continue;
            };
            let x1 = sx + col_w;
            let y1 = sy + box_h / 2;
            let x2 = tx;
            let y2 = ty + box_h / 2;
            let mid = (x1 + x2) / 2;
            let _ = writeln!(
                svg,
                "<path d=\"M {x1} {y1} C {mid} {y1}, {mid} {y2}, {x2} {y2}\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"1.6\" marker-end=\"url(#gl-arrow)\"/>"
            );
        }
    }

    // Job cards
    for (c_idx, (_, col_jobs)) in stage_cols.iter().enumerate() {
        let x = pad + c_idx * (col_w + col_gap);
        for (r_idx, job) in col_jobs.iter().enumerate() {
            let y = pad + header_h + r_idx * (box_h + row_gap);
            let title_lbl = truncate_chars(&job.name, 22);
            let sub = if job.image.is_empty() {
                format!("{} cmd(s)", job.script_count)
            } else {
                truncate_chars(&job.image, 24)
            };
            let _ = writeln!(
                svg,
                "<g><rect x=\"{x}\" y=\"{y}\" width=\"{col_w}\" height=\"{box_h}\" rx=\"8\" fill=\"{surface}\" stroke=\"{border}\" stroke-width=\"1.5\"/>"
            );
            let _ = writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" font-size=\"12\" font-weight=\"700\" fill=\"{text_color}\">{}</text>",
                x + 12,
                y + 22,
                escape(&title_lbl)
            );
            let _ = writeln!(
                svg,
                "<text x=\"{}\" y=\"{}\" font-size=\"10\" fill=\"{muted}\">{}</text></g>",
                x + 12,
                y + 40,
                escape(&sub)
            );
        }
    }

    svg.push_str("</svg>");
    Ok(svg)
}

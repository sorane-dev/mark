// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, fmt::Write as _};

use serde_json::Value;

use crate::{
    Theme,
    disclosure::{
        Cell, Entry, Layout, RenderConfig, append_source_disclosure, parse_include_source,
        render_disclosure_view,
    },
    fence::{DiagramImage, render_image},
    inline::escape,
    util::truncate_chars,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, array_at, attribute, findings_section,
    findings_summary_count, is_unsafe_uri_scheme, items, nonempty_attr, push_finding, push_section,
    repr, str_at, text_entry, value_with_lang,
};

const MAX_WORKFLOWS: usize = 128;
const MAX_DIAGRAM_STEPS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArazzoLayout {
    Table,
    Tree,
    Diagram,
    Source,
}

impl ArazzoLayout {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum StepTargetKind {
    OperationId,
    OperationPath,
    WorkflowId,
    Missing,
}

impl StepTargetKind {
    fn badge(self) -> &'static str {
        match self {
            Self::OperationId => "OP",
            Self::OperationPath => "PATH",
            Self::WorkflowId => "WF",
            Self::Missing => "?",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::OperationId => "operationId",
            Self::OperationPath => "operationPath",
            Self::WorkflowId => "workflowId",
            Self::Missing => "missing",
        }
    }
}

#[derive(Clone)]
struct ActionRef {
    action_type: String,
    target_workflow: String,
    target_step: String,
    retry_info: String,
}

impl ActionRef {
    fn summary(&self) -> String {
        let mut s = self.action_type.clone();
        if !self.target_workflow.is_empty() {
            let _ = write!(s, " -> wf:{}", self.target_workflow);
        }
        if !self.target_step.is_empty() {
            let _ = write!(s, " -> {}", self.target_step);
        }
        if !self.retry_info.is_empty() {
            let _ = write!(s, " ({})", self.retry_info);
        }
        s
    }
}

struct ArazzoStep {
    workflow_id: String,
    step_id: String,
    description: String,
    target_kind: StepTargetKind,
    target: String,
    params_count: usize,
    criteria_count: usize,
    outputs_count: usize,
    on_success: Vec<ActionRef>,
    on_failure: Vec<ActionRef>,
}

struct ArazzoWorkflow {
    workflow_id: String,
    summary: String,
    depends_on: Vec<String>,
    steps: Vec<ArazzoStep>,
    outputs_count: usize,
}

struct SourceDesc {
    name: String,
    kind: String,
    url: String,
}

struct ParsedArazzo {
    spec_version: String,
    title: String,
    info_title: String,
    info_version: String,
    sources: Vec<SourceDesc>,
    workflows: Vec<ArazzoWorkflow>,
    total_steps: usize,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, language: &str, attrs: &str, theme: Option<&Theme>) -> Rendered {
    let layout = ArazzoLayout::parse(attrs)?;
    let include_source = parse_include_source(attrs)?;
    let (root, src_lang) = value_with_lang(source)?;
    let workflow_filter = attribute(attrs, "workflow");

    let parsed = parse_arazzo(
        &root,
        workflow_filter.as_deref(),
        nonempty_attr(attrs, "title").as_deref(),
    )?;

    let config = RenderConfig {
        prefix: "spec",
        title: &parsed.title,
        source,
        source_lang: src_lang,
        source_label: crate::disclosure::source_label_for_lang("arazzo"),
        include_source,
    };

    match layout {
        ArazzoLayout::Diagram => {
            let svg = render_workflow_svg(&parsed, theme)?;
            let mut html = render_image(source, language, attrs, DiagramImage::Svg(svg))?;
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        ArazzoLayout::Source | ArazzoLayout::Table | ArazzoLayout::Tree => {
            let disclosure_layout = match layout {
                ArazzoLayout::Source => Layout::Source,
                ArazzoLayout::Table => Layout::Table,
                ArazzoLayout::Tree => Layout::Tree,
                ArazzoLayout::Diagram => unreachable!(),
            };
            let wf_count = parsed.workflows.len().to_string();
            let step_count = parsed.total_steps.to_string();
            let src_count = parsed.sources.len().to_string();
            let findings_count = findings_summary_count(parsed.findings.len());

            let overview = [
                ("Arazzo", parsed.spec_version.as_str()),
                ("Title", parsed.info_title.as_str()),
                ("Version", parsed.info_version.as_str()),
                ("Sources", src_count.as_str()),
                ("Workflows", wf_count.as_str()),
                ("Steps", step_count.as_str()),
                ("Audit Findings", findings_count.as_str()),
            ];

            let mut sections = Vec::new();
            let source_entries: Vec<_> = parsed
                .sources
                .iter()
                .map(|s| text_entry(&s.name, [s.kind.clone(), s.url.clone()]))
                .collect();
            push_section(
                &mut sections,
                "Source Descriptions",
                &["Name", "Type", "URL"],
                source_entries,
            );

            let wf_entries: Vec<_> = parsed
                .workflows
                .iter()
                .map(|w| {
                    text_entry(
                        &w.workflow_id,
                        [
                            w.summary.clone(),
                            w.depends_on.join(", "),
                            w.steps.len().to_string(),
                            w.outputs_count.to_string(),
                        ],
                    )
                })
                .collect();
            push_section(
                &mut sections,
                "Workflows",
                &["Workflow ID", "Summary", "Depends On", "Steps", "Outputs"],
                wf_entries,
            );

            let mut step_entries = Vec::new();
            for wf in &parsed.workflows {
                for step in &wf.steps {
                    let ok_actions = step
                        .on_success
                        .iter()
                        .map(ActionRef::summary)
                        .collect::<Vec<_>>()
                        .join("; ");
                    let fail_actions = step
                        .on_failure
                        .iter()
                        .map(ActionRef::summary)
                        .collect::<Vec<_>>()
                        .join("; ");
                    let step_name = format!("{} / {}", step.workflow_id, step.step_id);
                    if disclosure_layout == Layout::Tree {
                        let fields = vec![
                            ("Target Kind".into(), step.target_kind.label().into()),
                            ("Target".into(), step.target.clone()),
                            ("Description".into(), step.description.clone()),
                            ("Parameters".into(), step.params_count.to_string()),
                            ("Success Criteria".into(), step.criteria_count.to_string()),
                            ("Outputs".into(), step.outputs_count.to_string()),
                            ("onSuccess".into(), ok_actions),
                            ("onFailure".into(), fail_actions),
                        ];
                        step_entries.push(Entry {
                            name: step_name,
                            cells: vec![Cell::Fields {
                                values: fields,
                                table_labels: false,
                            }],
                        });
                    } else {
                        step_entries.push(text_entry(
                            step_name,
                            [
                                step.target_kind.label().into(),
                                step.target.clone(),
                                step.criteria_count.to_string(),
                                ok_actions,
                                fail_actions,
                                step.description.clone(),
                            ],
                        ));
                    }
                }
            }
            if disclosure_layout == Layout::Tree {
                push_section(&mut sections, "Steps", &["Step", "Details"], step_entries);
            } else {
                push_section(
                    &mut sections,
                    "Steps",
                    &[
                        "Workflow / Step",
                        "Target Kind",
                        "Target",
                        "Criteria",
                        "onSuccess",
                        "onFailure",
                        "Description",
                    ],
                    step_entries,
                );
            }

            for sec in &mut sections {
                if sec.title == "Workflows" {
                    super::attach_entry_ids(sec, "workflow");
                }
            }

            if let Some(sec) = findings_section("Audit Findings", "Target", &parsed.findings) {
                sections.push(sec);
            }

            Ok(render_disclosure_view(
                disclosure_layout,
                &config,
                &overview,
                &sections,
            ))
        }
    }
}

pub(super) fn render_svg_only(
    source: &str,
    attrs: &str,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    if ArazzoLayout::parse(attrs)? != ArazzoLayout::Diagram {
        return Ok(None);
    }
    let (root, _) = value_with_lang(source)?;
    let parsed = parse_arazzo(
        &root,
        attribute(attrs, "workflow").as_deref(),
        nonempty_attr(attrs, "title").as_deref(),
    )?;
    render_workflow_svg(&parsed, theme).map(Some)
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let parsed = parse_arazzo(&root, None, None).ok()?;
    let mut out = format!("[Arazzo {}] {}", parsed.spec_version, parsed.title);
    if !parsed.info_version.is_empty() {
        let _ = write!(out, " (v{})", parsed.info_version);
    }
    if !parsed.sources.is_empty() {
        let src_names: Vec<_> = parsed
            .sources
            .iter()
            .map(|s| format!("{} ({})", s.name, s.kind))
            .collect();
        let _ = write!(out, "\nSources: {}", src_names.join(", "));
    }
    let mut lines = 0usize;
    for wf in &parsed.workflows {
        if lines >= 40 {
            break;
        }
        let _ = write!(out, "\n・ Workflow {}: {}", wf.workflow_id, wf.summary);
        lines += 1;
        for step in &wf.steps {
            if lines >= 40 {
                break;
            }
            let _ = write!(
                out,
                "\n  - {} [{}] {}",
                step.step_id,
                step.target_kind.badge(),
                step.target
            );
            lines += 1;
        }
    }
    if !parsed.findings.is_empty() {
        let _ = write!(out, "\nFindings: {}", parsed.findings.len());
    }
    Some(out)
}

pub(super) fn extract(
    source: &str,
    attrs: &str,
) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let (root, _) = match value_with_lang(source) {
        Ok(v) => v,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let parsed = match parse_arazzo(
        &root,
        attribute(attrs, "workflow").as_deref(),
        nonempty_attr(attrs, "title").as_deref(),
    ) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let entities = parsed
        .workflows
        .iter()
        .map(|wf| {
            let mut refs = wf.depends_on.clone();
            for step in &wf.steps {
                if !step.target.trim().is_empty() && !refs.contains(&step.target) {
                    refs.push(step.target.clone());
                }
            }
            crate::analysis::spec_extract::ExtractedEntity {
                kind: "workflow".into(),
                id: wf.workflow_id.clone(),
                anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                    "workflow",
                    &wf.workflow_id,
                )),
                label: (!wf.summary.trim().is_empty()).then(|| wf.summary.clone()),
                references: refs,
            }
        })
        .collect();
    let workflows_json: Vec<Value> = parsed
        .workflows
        .iter()
        .map(|wf| {
            let steps: Vec<Value> = wf
                .steps
                .iter()
                .map(|s| {
                    serde_json::json!({
                        "step_id": s.step_id,
                        "description": s.description,
                        "target_kind": s.target_kind.label(),
                        "target": s.target,
                        "on_success": s.on_success.iter().map(ActionRef::summary).collect::<Vec<_>>(),
                        "on_failure": s.on_failure.iter().map(ActionRef::summary).collect::<Vec<_>>(),
                    })
                })
                .collect();
            serde_json::json!({
                "workflow_id": wf.workflow_id,
                "summary": wf.summary,
                "depends_on": wf.depends_on,
                "steps": steps,
            })
        })
        .collect();
    let findings = super::findings_to_extract(&parsed.findings);
    let data = serde_json::json!({
        "spec_version": parsed.spec_version,
        "title": parsed.title,
        "info_title": parsed.info_title,
        "info_version": parsed.info_version,
        "sources": parsed.sources.iter().map(|s| serde_json::json!({
            "name": s.name,
            "type": s.kind,
            "url": s.url,
        })).collect::<Vec<_>>(),
        "workflows": workflows_json,
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_arazzo(
    root: &Value,
    workflow_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedArazzo, String> {
    let obj = root
        .as_object()
        .ok_or("expected an Arazzo 1.x YAML/JSON mapping")?;
    let spec_version = str_at(root, &["arazzo"]);
    if !spec_version.starts_with("1.") {
        return Err("expected an Arazzo 1.x specification with 'arazzo' version".into());
    }
    let raw_workflows = obj
        .get("workflows")
        .and_then(Value::as_array)
        .ok_or("Arazzo specification requires a 'workflows' list")?;
    if raw_workflows.is_empty() {
        return Err("Arazzo specification requires at least one workflow".into());
    }
    if raw_workflows.len() > MAX_WORKFLOWS {
        return Err(format!(
            "Arazzo specification exceeds {MAX_WORKFLOWS} workflows"
        ));
    }

    let info = &root["info"];
    let info_title = str_at(info, &["title"]).to_owned();
    let info_version = str_at(info, &["version"]).to_owned();

    let mut findings = Vec::new();
    if info_title.is_empty() {
        push_finding(
            &mut findings,
            Severity::Info,
            "Missing info.title",
            "info.title",
            "Arazzo info object omits title",
        );
    }
    if info_version.is_empty() {
        push_finding(
            &mut findings,
            Severity::Info,
            "Missing info.version",
            "info.version",
            "Arazzo info object omits version",
        );
    }

    let raw_sources = array_at(root, &["sourceDescriptions"]);
    if raw_sources.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing sourceDescriptions",
            "sourceDescriptions",
            "Arazzo document defines zero sourceDescriptions",
        );
    }
    if raw_sources.len() > MAX_SPEC_ROWS {
        return Err(format!(
            "Arazzo sourceDescriptions exceeds {MAX_SPEC_ROWS} entries"
        ));
    }

    let mut sources = Vec::with_capacity(raw_sources.len());
    let mut source_names = HashSet::new();
    for src in raw_sources {
        let name = str_at(src, &["name"]).to_owned();
        let kind = {
            let t = str_at(src, &["type"]);
            if t.is_empty() {
                "openapi".to_owned()
            } else {
                t.to_owned()
            }
        };
        let url = str_at(src, &["url"]).to_owned();
        if !name.is_empty() && !source_names.insert(name.clone()) {
            push_finding(
                &mut findings,
                Severity::High,
                "Duplicate sourceDescription name",
                &name,
                format!("sourceDescription name '{name}' appears multiple times"),
            );
        }
        if !url.is_empty() && is_unsafe_uri_scheme(&url) {
            push_finding(
                &mut findings,
                Severity::High,
                "Unsafe sourceDescription URL",
                if name.is_empty() {
                    "sourceDescriptions"
                } else {
                    &name
                },
                format!("Disallowed URI scheme in sourceDescription URL '{url}'"),
            );
        }
        sources.push(SourceDesc { name, kind, url });
    }

    let mut all_workflow_ids = HashSet::new();
    let mut dup_workflows = HashSet::new();
    for (w_idx, wf) in raw_workflows.iter().enumerate() {
        let wf_id = str_at(wf, &["workflowId"]);
        if !wf_id.is_empty()
            && !all_workflow_ids.insert(wf_id.to_owned())
            && dup_workflows.insert(wf_id.to_owned())
        {
            push_finding(
                &mut findings,
                Severity::High,
                "Duplicate workflowId",
                wf_id,
                format!("workflowId '{wf_id}' appears multiple times"),
            );
        }
        if wf_id.is_empty() {
            push_finding(
                &mut findings,
                Severity::High,
                "Missing workflowId",
                format!("workflows[{w_idx}]"),
                "Workflow object omits required workflowId",
            );
        }
    }

    let wanted_wfs: Option<Vec<String>> = match workflow_filter {
        Some(f) => {
            let list: Vec<String> = f
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_lowercase)
                .collect();
            if list.is_empty() {
                return Err("workflow= filter is empty".into());
            }
            Some(list)
        }
        None => None,
    };

    let components = &root["components"];
    let mut total_steps = 0usize;
    let mut parsed_workflows = Vec::new();

    for (w_idx, wf) in raw_workflows.iter().enumerate() {
        let raw_id = str_at(wf, &["workflowId"]);
        let workflow_id = if raw_id.is_empty() {
            format!("workflow-{}", w_idx + 1)
        } else {
            raw_id.to_owned()
        };
        let summary = str_at(wf, &["summary"]).to_owned();
        let summary = if summary.is_empty() {
            str_at(wf, &["description"]).to_owned()
        } else {
            summary
        };

        let depends_on: Vec<String> = items(&wf["dependsOn"])
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        for dep in &depends_on {
            let resolved_dep = extract_workflow_ref(dep);
            if !all_workflow_ids.contains(resolved_dep) {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Unknown dependsOn workflow",
                    &workflow_id,
                    format!("dependsOn references undefined workflowId '{dep}'"),
                );
            }
        }

        let raw_steps = array_at(wf, &["steps"]);
        total_steps += raw_steps.len();
        if total_steps > MAX_SPEC_ROWS {
            return Err(format!(
                "Arazzo specification exceeds {MAX_SPEC_ROWS} steps"
            ));
        }

        let mut wf_step_ids = HashSet::new();
        for step in raw_steps {
            let sid = str_at(step, &["stepId"]);
            if !sid.is_empty() && !wf_step_ids.insert(sid.to_owned()) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Duplicate stepId",
                    format!("{workflow_id}.{sid}"),
                    format!("stepId '{sid}' is duplicated in workflow '{workflow_id}'"),
                );
            }
        }

        let mut parsed_steps = Vec::with_capacity(raw_steps.len());
        for (s_idx, step) in raw_steps.iter().enumerate() {
            let sid_raw = str_at(step, &["stepId"]);
            let step_id = if sid_raw.is_empty() {
                format!("step-{}", s_idx + 1)
            } else {
                sid_raw.to_owned()
            };
            let description = str_at(step, &["description"]).to_owned();

            let op_id = str_at(step, &["operationId"]);
            let op_path = str_at(step, &["operationPath"]);
            let sub_wf = str_at(step, &["workflowId"]);
            let target_count = [!op_id.is_empty(), !op_path.is_empty(), !sub_wf.is_empty()]
                .into_iter()
                .filter(|b| *b)
                .count();

            let (target_kind, target) = if target_count > 1 {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Invalid step target",
                    format!("{workflow_id}.{step_id}"),
                    "Step specifies more than one of operationId, operationPath, or workflowId",
                );
                if !op_id.is_empty() {
                    (StepTargetKind::OperationId, op_id.to_owned())
                } else if !op_path.is_empty() {
                    (StepTargetKind::OperationPath, op_path.to_owned())
                } else {
                    (StepTargetKind::WorkflowId, sub_wf.to_owned())
                }
            } else if !op_id.is_empty() {
                audit_source_ref(op_id, &source_names, &workflow_id, &step_id, &mut findings);
                (StepTargetKind::OperationId, op_id.to_owned())
            } else if !op_path.is_empty() {
                audit_source_ref(
                    op_path,
                    &source_names,
                    &workflow_id,
                    &step_id,
                    &mut findings,
                );
                (StepTargetKind::OperationPath, op_path.to_owned())
            } else if !sub_wf.is_empty() {
                let target_wf = extract_workflow_ref(sub_wf);
                if !sub_wf.starts_with("$sourceDescriptions.")
                    && !all_workflow_ids.contains(target_wf)
                {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Unknown step workflowId",
                        format!("{workflow_id}.{step_id}"),
                        format!("Step references undefined workflowId '{sub_wf}'"),
                    );
                }
                (StepTargetKind::WorkflowId, sub_wf.to_owned())
            } else {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Invalid step target",
                    format!("{workflow_id}.{step_id}"),
                    "Step requires one of operationId, operationPath, or workflowId",
                );
                (StepTargetKind::Missing, String::new())
            };

            let on_success = resolve_actions(
                &step["onSuccess"],
                components,
                "successActions",
                &workflow_id,
                &step_id,
                &wf_step_ids,
                &all_workflow_ids,
                &mut findings,
            );
            let on_failure = resolve_actions(
                &step["onFailure"],
                components,
                "failureActions",
                &workflow_id,
                &step_id,
                &wf_step_ids,
                &all_workflow_ids,
                &mut findings,
            );

            parsed_steps.push(ArazzoStep {
                workflow_id: workflow_id.clone(),
                step_id,
                description,
                target_kind,
                target,
                params_count: array_at(step, &["parameters"]).len(),
                criteria_count: array_at(step, &["successCriteria"]).len(),
                outputs_count: step
                    .get("outputs")
                    .and_then(Value::as_object)
                    .map_or(0, |m| m.len()),
                on_success,
                on_failure,
            });
        }

        if let Some(ref wanted) = wanted_wfs
            && !wanted.contains(&workflow_id.to_ascii_lowercase())
        {
            continue;
        }

        let outputs_count = wf
            .get("outputs")
            .and_then(Value::as_object)
            .map_or(0, |m| m.len());

        parsed_workflows.push(ArazzoWorkflow {
            workflow_id,
            summary,
            depends_on,
            steps: parsed_steps,
            outputs_count,
        });
    }

    let shown_steps: usize = parsed_workflows.iter().map(|w| w.steps.len()).sum();
    let title = title_override
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .or_else(|| (!info_title.is_empty()).then_some(info_title.clone()))
        .unwrap_or_else(|| "Arazzo Workflows".into());

    Ok(ParsedArazzo {
        spec_version: spec_version.to_owned(),
        title,
        info_title,
        info_version,
        sources,
        workflows: parsed_workflows,
        total_steps: shown_steps,
        findings,
    })
}

fn extract_workflow_ref(raw: &str) -> &str {
    raw.trim()
        .strip_prefix("$workflows.")
        .map(|rest| rest.split('.').next().unwrap_or(rest))
        .unwrap_or_else(|| raw.trim())
}

fn audit_source_ref(
    target: &str,
    source_names: &HashSet<String>,
    workflow_id: &str,
    step_id: &str,
    findings: &mut Vec<AuditFinding>,
) {
    let Some(rest) = target.trim().strip_prefix("$sourceDescriptions.") else {
        return;
    };
    let src_name = rest.split(['.', '#', '/']).next().unwrap_or("");
    if !src_name.is_empty() && !source_names.contains(src_name) {
        push_finding(
            findings,
            Severity::Medium,
            "Unknown sourceDescription reference",
            format!("{workflow_id}.{step_id}"),
            format!("Target references undefined sourceDescription '{src_name}'"),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_actions(
    val: &Value,
    components: &Value,
    comp_section: &str,
    workflow_id: &str,
    step_id: &str,
    wf_step_ids: &HashSet<String>,
    all_workflow_ids: &HashSet<String>,
    findings: &mut Vec<AuditFinding>,
) -> Vec<ActionRef> {
    let mut actions = Vec::new();
    for raw in items(val) {
        let resolved = if let Some(reference) = raw
            .get("reference")
            .or_else(|| raw.get("$ref"))
            .and_then(Value::as_str)
        {
            if let Some(name) = reference
                .strip_prefix(&format!("$components.{comp_section}."))
                .or_else(|| reference.strip_prefix(&format!("#/components/{comp_section}/")))
            {
                let target = &components[comp_section][name];
                if target.is_object() { target } else { raw }
            } else {
                raw
            }
        } else {
            raw
        };

        let action_type = {
            let t = str_at(resolved, &["type"]);
            if t.is_empty() {
                str_at(raw, &["type"]).to_owned()
            } else {
                t.to_owned()
            }
        };
        let target_workflow = {
            let w = str_at(resolved, &["workflowId"]);
            if w.is_empty() {
                str_at(raw, &["workflowId"]).to_owned()
            } else {
                w.to_owned()
            }
        };
        let target_step = {
            let s = str_at(resolved, &["stepId"]);
            if s.is_empty() {
                str_at(raw, &["stepId"]).to_owned()
            } else {
                s.to_owned()
            }
        };
        let mut retry_parts = Vec::new();
        if let Some(limit) = resolved.get("retryLimit").filter(|v| !v.is_null()) {
            retry_parts.push(format!("limit={}", repr(limit)));
        }
        if let Some(after) = resolved.get("retryAfter").filter(|v| !v.is_null()) {
            retry_parts.push(format!("after={}s", repr(after)));
        }

        if action_type == "goto" {
            let bad_wf = !target_workflow.is_empty()
                && !all_workflow_ids.contains(extract_workflow_ref(&target_workflow));
            let local_step_check =
                target_workflow.is_empty() || extract_workflow_ref(&target_workflow) == workflow_id;
            let bad_step =
                !target_step.is_empty() && local_step_check && !wf_step_ids.contains(&target_step);
            let missing_target = target_workflow.is_empty() && target_step.is_empty();
            if bad_wf || bad_step || missing_target {
                push_finding(
                    findings,
                    Severity::High,
                    "Broken goto target",
                    format!("{workflow_id}.{step_id}"),
                    format!(
                        "Action 'goto' targets invalid step '{}' / workflow '{}'",
                        target_step, target_workflow
                    ),
                );
            }
        }

        if !action_type.is_empty() {
            actions.push(ActionRef {
                action_type,
                target_workflow,
                target_step,
                retry_info: retry_parts.join(" "),
            });
        }
    }
    actions
}

fn render_workflow_svg(parsed: &ParsedArazzo, theme: Option<&Theme>) -> Result<String, String> {
    let dark = theme.is_some_and(Theme::is_dark);
    let bg = theme_color(theme, "surface", if dark { "#0f172a" } else { "#ffffff" });
    let card_bg = theme_color(
        theme,
        "surface_subtle",
        if dark { "#1e293b" } else { "#f8fafc" },
    );
    let ink = theme_color(theme, "text", if dark { "#f1f5f9" } else { "#0f172a" });
    let muted = if dark { "#94a3b8" } else { "#475569" };
    let primary = theme_color(theme, "primary", if dark { "#38bdf8" } else { "#2563eb" });
    let success = if dark { "#4ade80" } else { "#16a34a" };
    let warning = if dark { "#fbbf24" } else { "#d97706" };
    let danger = if dark { "#f87171" } else { "#dc2626" };

    let cols = 4usize;
    let card_w = 212.0_f64;
    let card_h = 84.0_f64;
    let gap_x = 34.0_f64;
    let gap_y = 34.0_f64;
    let lane_pad_x = 18.0_f64;
    let lane_head_h = 40.0_f64;
    let outer_x = 20.0_f64;

    let max_cols = parsed
        .workflows
        .iter()
        .map(|w| w.steps.len().clamp(1, cols))
        .max()
        .unwrap_or(1);
    let lane_inner_w = (max_cols as f64) * card_w + ((max_cols - 1) as f64) * gap_x;
    let lane_w = lane_inner_w + lane_pad_x * 2.0;
    let width = (lane_w + outer_x * 2.0).max(520.0);

    let header_h = 62.0_f64;
    let lane_gap = 18.0_f64;

    let mut cur_y = header_h + 12.0;
    let mut rendered_steps = 0usize;
    let mut truncated = false;
    let mut lane_layouts = Vec::new();

    for wf in &parsed.workflows {
        if rendered_steps >= MAX_DIAGRAM_STEPS {
            truncated = true;
            break;
        }
        let avail = MAX_DIAGRAM_STEPS - rendered_steps;
        let show_count = wf.steps.len().min(avail);
        if show_count < wf.steps.len() {
            truncated = true;
        }
        rendered_steps += show_count;

        let rows = show_count.max(1).div_ceil(cols);
        let steps_h = (rows as f64) * card_h + ((rows - 1) as f64) * gap_y;
        let lane_h = lane_head_h + steps_h + 18.0;
        lane_layouts.push((wf, show_count, cur_y, lane_h));
        cur_y += lane_h + lane_gap;
    }

    let footer_h = if truncated { 26.0 } else { 8.0 };
    let total_h = cur_y + footer_h;

    let mut svg = String::with_capacity(4096);
    writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width:.0}\" height=\"{total_h:.0}\" viewBox=\"0 0 {width:.0} {total_h:.0}\" role=\"img\"><title>{}</title>",
        escape(&parsed.title)
    )
    .unwrap();
    writeln!(
        svg,
        "<defs>\
<marker id=\"az-arrow\" viewBox=\"0 0 8 6\" markerWidth=\"8\" markerHeight=\"6\" refX=\"7\" refY=\"3\" orient=\"auto\"><path d=\"M0,0 L8,3 L0,6 Z\" fill=\"{primary}\"/></marker>\
<marker id=\"az-ok\" viewBox=\"0 0 8 6\" markerWidth=\"8\" markerHeight=\"6\" refX=\"7\" refY=\"3\" orient=\"auto\"><path d=\"M0,0 L8,3 L0,6 Z\" fill=\"{success}\"/></marker>\
<marker id=\"az-err\" viewBox=\"0 0 8 6\" markerWidth=\"8\" markerHeight=\"6\" refX=\"7\" refY=\"3\" orient=\"auto\"><path d=\"M0,0 L8,3 L0,6 Z\" fill=\"{danger}\"/></marker>\
</defs>"
    )
    .unwrap();
    writeln!(
        svg,
        "<style>text{{font-family:system-ui,-apple-system,sans-serif}}.az-title{{font-size:15px;font-weight:700;fill:{ink}}}.az-sub{{font-size:11.5px;fill:{muted}}}.az-wf{{font-size:13px;font-weight:700;fill:{ink}}}.az-id{{font-size:12px;font-weight:700;fill:{ink}}}.az-target{{font-size:11px;fill:{muted}}}.az-badge{{font-size:10px;font-weight:700}}.az-meta{{font-size:10px;fill:{muted}}}</style>"
    )
    .unwrap();

    // Background
    writeln!(
        svg,
        "<rect x=\"0\" y=\"0\" width=\"{width:.0}\" height=\"{total_h:.0}\" rx=\"10\" fill=\"{bg}\"/>"
    )
    .unwrap();

    // Header
    writeln!(
        svg,
        "<rect x=\"{outer_x:.0}\" y=\"16\" width=\"4\" height=\"32\" rx=\"2\" fill=\"{primary}\"/>"
    )
    .unwrap();
    writeln!(
        svg,
        "<text class=\"az-title\" x=\"{:.1}\" y=\"30\">{}</text>",
        outer_x + 12.0,
        escape(&truncate_chars(&parsed.title, 64))
    )
    .unwrap();
    let sub = format!(
        "Arazzo {} · {} sources · {} workflows · {} steps",
        parsed.spec_version,
        parsed.sources.len(),
        parsed.workflows.len(),
        parsed.total_steps
    );
    writeln!(
        svg,
        "<text class=\"az-sub\" x=\"{:.1}\" y=\"47\">{}</text>",
        outer_x + 12.0,
        escape(&truncate_chars(&sub, 88))
    )
    .unwrap();

    for (wf, show_count, lane_y, lane_h) in lane_layouts {
        let lane_actual_w = width - outer_x * 2.0;
        writeln!(
            svg,
            "<rect x=\"{outer_x:.0}\" y=\"{lane_y:.1}\" width=\"{lane_actual_w:.1}\" height=\"{lane_h:.1}\" rx=\"8\" fill=\"{card_bg}\" stroke=\"{ink}\" stroke-opacity=\"0.18\" stroke-width=\"1.2\"/>"
        )
        .unwrap();

        let wf_head = if wf.summary.is_empty() {
            wf.workflow_id.clone()
        } else {
            format!("{} — {}", wf.workflow_id, wf.summary)
        };
        writeln!(
            svg,
            "<text class=\"az-wf\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
            outer_x + lane_pad_x,
            lane_y + 24.0,
            escape(&truncate_chars(&wf_head, 68))
        )
        .unwrap();
        if !wf.depends_on.is_empty() {
            let dep_text = format!("dependsOn: {}", wf.depends_on.join(", "));
            writeln!(
                svg,
                "<text class=\"az-sub\" text-anchor=\"end\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                outer_x + lane_actual_w - lane_pad_x,
                lane_y + 24.0,
                escape(&truncate_chars(&dep_text, 34))
            )
            .unwrap();
        }

        // Collect card positions for edges
        let mut card_rects = Vec::with_capacity(show_count);
        for idx in 0..show_count {
            let row = idx / cols;
            let col = idx % cols;
            let cx = outer_x + lane_pad_x + (col as f64) * (card_w + gap_x);
            let cy = lane_y + lane_head_h + (row as f64) * (card_h + gap_y);
            card_rects.push((cx, cy, row, col));
        }

        // Sequential edges between step[i] and step[i+1]
        for i in 0..card_rects.len().saturating_sub(1) {
            let (x1, y1, r1, _) = card_rects[i];
            let (x2, y2, r2, _) = card_rects[i + 1];
            if r1 == r2 {
                let sx = x1 + card_w;
                let sy = y1 + card_h * 0.5;
                let ex = x2 - 2.0;
                writeln!(
                    svg,
                    "<line x1=\"{sx:.1}\" y1=\"{sy:.1}\" x2=\"{ex:.1}\" y2=\"{sy:.1}\" stroke=\"{primary}\" stroke-width=\"1.6\" marker-end=\"url(#az-arrow)\"/>"
                )
                .unwrap();
            } else {
                let sx = x1 + card_w * 0.5;
                let sy = y1 + card_h;
                let mid_y = y1 + card_h + gap_y * 0.5;
                let ex = x2 + card_w * 0.5;
                let ey = y2 - 2.0;
                writeln!(
                    svg,
                    "<path d=\"M{sx:.1},{sy:.1} L{sx:.1},{mid_y:.1} L{ex:.1},{mid_y:.1} L{ex:.1},{ey:.1}\" fill=\"none\" stroke=\"{primary}\" stroke-width=\"1.5\" marker-end=\"url(#az-arrow)\"/>"
                )
                .unwrap();
            }
        }

        // Explicit goto edges within the workflow
        for (i, step) in wf.steps[..show_count].iter().enumerate() {
            let (x1, y1, _, _) = card_rects[i];
            for (actions, color, marker, above) in [
                (&step.on_success, success, "az-ok", true),
                (&step.on_failure, danger, "az-err", false),
            ] {
                for act in actions {
                    if act.action_type == "goto"
                        && (act.target_workflow.is_empty()
                            || extract_workflow_ref(&act.target_workflow) == wf.workflow_id)
                        && let Some(j) = wf.steps[..show_count]
                            .iter()
                            .position(|s| s.step_id == act.target_step)
                        && j != i + 1
                    {
                        let (x2, y2, _, _) = card_rects[j];
                        let sx = x1 + card_w * 0.5;
                        let ex = x2 + card_w * 0.5;
                        let (sy, ey, arc_y, dashed) = if above {
                            (y1, y2, y1.min(y2) - 16.0, "")
                        } else {
                            let b1 = y1 + card_h;
                            let b2 = y2 + card_h;
                            (b1, b2, b1.max(b2) + 16.0, " stroke-dasharray=\"4 3\"")
                        };
                        writeln!(
                            svg,
                            "<path d=\"M{sx:.1},{sy:.1} Q{:.1},{arc_y:.1} {ex:.1},{ey:.1}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"1.4\"{dashed} marker-end=\"url(#{marker})\"/>",
                            (sx + ex) * 0.5
                        )
                        .unwrap();
                    }
                }
            }
        }

        // Step cards
        for (idx, step) in wf.steps[..show_count].iter().enumerate() {
            let (cx, cy, _, _) = card_rects[idx];
            let has_err = !step.on_failure.is_empty();
            let badge_color = match step.target_kind {
                StepTargetKind::OperationId => primary,
                StepTargetKind::OperationPath => warning,
                StepTargetKind::WorkflowId => success,
                StepTargetKind::Missing => danger,
            };

            writeln!(
                svg,
                "<rect x=\"{cx:.1}\" y=\"{cy:.1}\" width=\"{card_w:.0}\" height=\"{card_h:.0}\" rx=\"6\" fill=\"{bg}\" stroke=\"{ink}\" stroke-opacity=\"0.28\" stroke-width=\"1.2\"/>"
            )
            .unwrap();
            // Badge pill
            writeln!(
                svg,
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"38\" height=\"16\" rx=\"3\" fill=\"{badge_color}\" fill-opacity=\"0.16\" stroke=\"{badge_color}\" stroke-width=\"0.9\"/>",
                cx + 10.0,
                cy + 10.0
            )
            .unwrap();
            writeln!(
                svg,
                "<text class=\"az-badge\" x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"{badge_color}\">{}</text>",
                cx + 29.0,
                cy + 21.5,
                step.target_kind.badge()
            )
            .unwrap();

            // Step ID
            let step_label = format!("{}. {}", idx + 1, step.step_id);
            writeln!(
                svg,
                "<text class=\"az-id\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                cx + 55.0,
                cy + 22.0,
                escape(&truncate_chars(&step_label, 19))
            )
            .unwrap();

            // Target string
            writeln!(
                svg,
                "<text class=\"az-target\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                cx + 10.0,
                cy + 44.0,
                escape(&truncate_chars(&step.target, 30))
            )
            .unwrap();

            // Bottom outcome / counts line
            let mut tags = Vec::new();
            if step.criteria_count > 0 {
                tags.push(format!("{} checks", step.criteria_count));
            }
            if step.outputs_count > 0 {
                tags.push(format!("{} out", step.outputs_count));
            }
            if let Some(first_ok) = step.on_success.first() {
                tags.push(format!("ok:{}", first_ok.action_type));
            }
            if has_err && let Some(first_err) = step.on_failure.first() {
                tags.push(format!("err:{}", first_err.action_type));
            }
            let meta_line = if tags.is_empty() {
                format!("params: {}", step.params_count)
            } else {
                tags.join(" · ")
            };
            writeln!(
                svg,
                "<text class=\"az-meta\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
                cx + 10.0,
                cy + 67.0,
                escape(&truncate_chars(&meta_line, 32))
            )
            .unwrap();
        }
    }

    if truncated {
        writeln!(
            svg,
            "<text class=\"az-sub\" x=\"{outer_x:.0}\" y=\"{:.1}\">Showing first {MAX_DIAGRAM_STEPS} steps (use workflow= to filter)</text>",
            total_h - 10.0
        )
        .unwrap();
    }

    svg.push_str("</svg>");
    Ok(svg)
}

fn theme_color<'a>(theme: Option<&'a Theme>, key: &str, default: &'a str) -> &'a str {
    theme.and_then(|t| t.color(key)).unwrap_or(default)
}

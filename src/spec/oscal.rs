// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, collections::HashSet, fmt::Write as _};

use serde_json::Value;

use crate::{
    disclosure::{Layout, Section},
    util::truncate_single_line,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, array_at, attribute,
    findings_section, findings_summary_count, first_nonempty, items, nonempty_attr, push_finding,
    push_section, str_at, text_entry, value_with_lang,
};

const MAX_GROUP_DEPTH: usize = 16;

#[derive(Clone, Copy)]
enum OscalModel {
    Catalog,
    Profile,
    SystemSecurityPlan,
    ComponentDefinition,
    AssessmentResults,
}

impl OscalModel {
    fn key(self) -> &'static str {
        match self {
            Self::Catalog => "catalog",
            Self::Profile => "profile",
            Self::SystemSecurityPlan => "system-security-plan",
            Self::ComponentDefinition => "component-definition",
            Self::AssessmentResults => "assessment-results",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Catalog => "Catalog",
            Self::Profile => "Profile",
            Self::SystemSecurityPlan => "System Security Plan",
            Self::ComponentDefinition => "Component Definition",
            Self::AssessmentResults => "Assessment Results",
        }
    }

    fn detect(root: &Value) -> Option<(Self, &Value)> {
        [
            Self::Catalog,
            Self::Profile,
            Self::SystemSecurityPlan,
            Self::ComponentDefinition,
            Self::AssessmentResults,
        ]
        .into_iter()
        .find_map(|model| {
            root.get(model.key())
                .filter(|v| v.is_object())
                .map(|obj| (model, obj))
        })
    }
}

struct ParsedOscal {
    title: String,
    model: OscalModel,
    overview_owned: Vec<(&'static str, String)>,
    sections: Vec<Section>,
    plain_lines: Vec<String>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (root, src_lang) = value_with_lang(source)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let control_filter = attribute(attrs, "control").map(|s| s.trim().to_ascii_lowercase());
    let status_filter = attribute(attrs, "status").map(|s| s.trim().to_ascii_lowercase());

    let parsed = parse_oscal(
        &root,
        control_filter.as_deref().filter(|s| !s.is_empty()),
        status_filter.as_deref().filter(|s| !s.is_empty()),
        nonempty_attr(attrs, "title").as_deref(),
    )?;

    let view = spec_layout.view(&parsed.title, source, src_lang, src_lang);
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = parsed.sections;
    for sec in &mut sections {
        let kind = match sec.title.as_str() {
            "Controls" | "Implemented Controls" | "Implemented Requirements" => Some("control"),
            "Components" => Some("component"),
            _ => None,
        };
        if let Some(kind) = kind {
            super::attach_entry_ids(sec, kind);
        }
    }
    let overview: Vec<(&str, &str)> = parsed
        .overview_owned
        .iter()
        .map(|(k, v)| (*k, v.as_str()))
        .collect();
    Ok(view.render(&overview, &sections))
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let parsed = parse_oscal(&root, None, None, None).ok()?;
    let mut out = format!("[OSCAL {}] {}", parsed.model.label(), parsed.title);
    for line in parsed.plain_lines.into_iter().take(40) {
        let _ = write!(out, "\n・ {line}");
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let (root, _) = match value_with_lang(source) {
        Ok(v) => v,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let parsed = match parse_oscal(&root, None, None, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let mut entities = Vec::new();
    for sec in &parsed.sections {
        let kind = match sec.title.as_str() {
            "Controls" | "Implemented Controls" | "Implemented Requirements" => Some("control"),
            "Components" => Some("component"),
            _ => None,
        };
        if let Some(kind) = kind {
            for entry in &sec.entries {
                if !entry.name.trim().is_empty() && entry.name != "(unknown)" {
                    entities.push(crate::analysis::spec_extract::ExtractedEntity {
                        kind: kind.into(),
                        id: entry.name.clone(),
                        anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                            kind,
                            &entry.name,
                        )),
                        label: entry.cells.first().map(crate::disclosure::Cell::table_text),
                        references: Vec::new(),
                    });
                }
            }
        }
    }
    let findings = super::findings_to_extract(&parsed.findings);
    let mut data = super::sections_to_json(&parsed.overview_owned, &parsed.sections);
    if let Some(map) = data.as_object_mut() {
        map.insert("model".into(), Value::String(parsed.model.key().to_owned()));
        map.insert("title".into(), Value::String(parsed.title.clone()));
    }
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_oscal(
    root: &Value,
    control_filter: Option<&str>,
    status_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedOscal, String> {
    let (model, obj) = OscalModel::detect(root).ok_or(
        "expected an OSCAL document with catalog, profile, system-security-plan, component-definition, or assessment-results",
    )?;
    let metadata = &obj["metadata"];
    let meta_title = str_at(metadata, &["title"]);
    let version = str_at(metadata, &["version"]);
    let oscal_version = str_at(metadata, &["oscal-version"]);
    let last_modified = str_at(metadata, &["last-modified"]);
    let published = str_at(metadata, &["published"]);

    let default_title = format!("OSCAL {}", model.label());
    let title = title_override
        .unwrap_or_else(|| first_nonempty(&[meta_title, &default_title]))
        .to_owned();

    let mut findings = Vec::new();
    if oscal_version.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing OSCAL version",
            "metadata.oscal-version",
            "Document omits metadata.oscal-version",
        );
    }

    let mut sections = Vec::new();
    let mut plain_lines = Vec::new();
    let mut overview_owned: Vec<(&'static str, String)> = vec![
        ("Model", model.label().to_owned()),
        ("Title", meta_title.to_owned()),
        ("Version", version.to_owned()),
        ("OSCAL Version", oscal_version.to_owned()),
        ("Last Modified", last_modified.to_owned()),
    ];
    if !published.is_empty() {
        overview_owned.push(("Published", published.to_owned()));
    }

    match model {
        OscalModel::Catalog => {
            if last_modified.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "Missing timestamp",
                    "metadata.last-modified",
                    "Catalog omits metadata.last-modified",
                );
            }
            let mut entries = Vec::new();
            let mut seen_ids = HashSet::new();
            let mut group_count = 0usize;
            let mut control_count = 0usize;

            for ctrl in array_at(obj, &["controls"]) {
                collect_catalog_control(
                    ctrl,
                    "",
                    0,
                    &mut control_count,
                    &mut seen_ids,
                    control_filter,
                    &mut entries,
                    &mut plain_lines,
                    &mut findings,
                )?;
            }
            for group in array_at(obj, &["groups"]) {
                collect_catalog_group(
                    group,
                    "",
                    0,
                    &mut group_count,
                    &mut control_count,
                    &mut seen_ids,
                    control_filter,
                    &mut entries,
                    &mut plain_lines,
                    &mut findings,
                )?;
            }
            push_section(
                &mut sections,
                "Controls",
                &["Control", "Title", "Group", "Class", "Params", "Summary"],
                entries,
            );
            overview_owned.push(("Groups", group_count.to_string()));
            overview_owned.push(("Controls", control_count.to_string()));
        }
        OscalModel::Profile => {
            let imports = array_at(obj, &["imports"]);
            if imports.len() > MAX_SPEC_ROWS {
                return Err(format!("OSCAL profile exceeds {MAX_SPEC_ROWS} imports"));
            }
            if imports.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Missing profile imports",
                    "profile.imports",
                    "Profile declares no catalog or profile imports",
                );
            }
            let mut import_entries = Vec::new();
            for imp in imports {
                let href = str_at(imp, &["href"]);
                if href.is_empty() {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Missing import href",
                        "profile.imports",
                        "Import entry omits required href",
                    );
                }
                let inc_all = imp.get("include-all").is_some();
                let inc_ids = collect_profile_with_ids(&imp["include-controls"]);
                let exc_ids = collect_profile_with_ids(&imp["exclude-controls"]);
                if let Some(prefix) = control_filter
                    && !inc_all
                    && !inc_ids.iter().any(|id| matches_prefix(id, prefix))
                {
                    continue;
                }
                let mode = if inc_all {
                    "include-all"
                } else if !inc_ids.is_empty() {
                    "include-controls"
                } else {
                    "unspecified"
                };
                let label = first_nonempty(&[href, "(missing href)"]).to_owned();
                let inc_text = if inc_all && inc_ids.is_empty() {
                    "all".to_owned()
                } else {
                    inc_ids.join(", ")
                };
                plain_lines.push(format!("{label} ({mode}): {inc_text}"));
                import_entries.push(text_entry(
                    label,
                    [mode.to_owned(), inc_text, exc_ids.join(", ")],
                ));
            }
            push_section(
                &mut sections,
                "Imports",
                &["Import", "Mode", "Controls", "Excluded"],
                import_entries,
            );

            let set_params = array_at(obj, &["modify", "set-parameters"]);
            let alters = array_at(obj, &["modify", "alters"]);
            if set_params.len() + alters.len() > MAX_SPEC_ROWS {
                return Err(format!(
                    "OSCAL profile exceeds {MAX_SPEC_ROWS} modifications"
                ));
            }
            let mut mod_entries = Vec::new();
            for sp in set_params {
                let param_id = str_at(sp, &["param-id"]);
                if let Some(prefix) = control_filter
                    && !matches_prefix(param_id, prefix)
                {
                    continue;
                }
                let label = str_at(sp, &["label"]);
                let vals = join_scalar_array(&sp["values"]);
                let choices = join_scalar_array(&sp["select"]["choice"]);
                let detail = first_nonempty(&[label, &vals, &choices]).to_owned();
                mod_entries.push(text_entry(
                    first_nonempty(&[param_id, "(param)"]),
                    ["set-parameter".to_owned(), detail],
                ));
            }
            for alter in alters {
                let ctrl_id = str_at(alter, &["control-id"]);
                if let Some(prefix) = control_filter
                    && !matches_prefix(ctrl_id, prefix)
                {
                    continue;
                }
                let adds = array_at(alter, &["adds"]).len();
                let removes = array_at(alter, &["removes"]).len();
                mod_entries.push(text_entry(
                    first_nonempty(&[ctrl_id, "(control)"]),
                    [
                        "alter".to_owned(),
                        format!("{adds} add(s), {removes} remove(s)"),
                    ],
                ));
            }
            push_section(
                &mut sections,
                "Modifications",
                &["Target", "Kind", "Detail"],
                mod_entries,
            );
            overview_owned.push(("Imports", imports.len().to_string()));
            overview_owned.push(("Parameter Overrides", set_params.len().to_string()));
            overview_owned.push(("Alters", alters.len().to_string()));
        }
        OscalModel::SystemSecurityPlan => {
            let sys_chars = &obj["system-characteristics"];
            let sys_name = str_at(sys_chars, &["system-name"]);
            let sensitivity = str_at(sys_chars, &["security-sensitivity-level"]);
            let sys_status = str_at(sys_chars, &["status", "state"]);
            let boundary = str_at(sys_chars, &["authorization-boundary", "description"]);
            let impact_c = str_at(
                sys_chars,
                &[
                    "security-impact-level",
                    "security-objective-confidentiality",
                ],
            );
            let impact_i = str_at(
                sys_chars,
                &["security-impact-level", "security-objective-integrity"],
            );
            let impact_a = str_at(
                sys_chars,
                &["security-impact-level", "security-objective-availability"],
            );
            let impact_label =
                if !impact_c.is_empty() || !impact_i.is_empty() || !impact_a.is_empty() {
                    format!("C:{impact_c} / I:{impact_i} / A:{impact_a}")
                } else {
                    String::new()
                };

            if sys_name.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Missing system name",
                    "system-characteristics.system-name",
                    "SSP omits system-characteristics.system-name",
                );
            }
            if boundary.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Missing authorization boundary",
                    "system-characteristics.authorization-boundary",
                    "SSP omits authorization boundary description",
                );
            }

            let components = array_at(obj, &["system-implementation", "components"]);
            if components.len() > MAX_SPEC_ROWS {
                return Err(format!("OSCAL SSP exceeds {MAX_SPEC_ROWS} components"));
            }
            let mut comp_titles: BTreeMap<&str, &str> = BTreeMap::new();
            let mut comp_entries = Vec::new();
            for comp in components {
                let uuid = str_at(comp, &["uuid"]);
                let ctitle = str_at(comp, &["title"]);
                let ctype = str_at(comp, &["type"]);
                let cstate = str_at(comp, &["status", "state"]);
                let cdesc = truncate_single_line(str_at(comp, &["description"]), 160);
                if !uuid.is_empty() && !ctitle.is_empty() {
                    comp_titles.insert(uuid, ctitle);
                }
                comp_entries.push(text_entry(
                    first_nonempty(&[ctitle, uuid, "Component"]),
                    [ctype.to_owned(), cstate.to_owned(), cdesc],
                ));
            }
            push_section(
                &mut sections,
                "Components",
                &["Component", "Type", "Status", "Description"],
                comp_entries,
            );

            let has_ctrl_impl = obj
                .get("control-implementation")
                .is_some_and(Value::is_object);
            let reqs = array_at(obj, &["control-implementation", "implemented-requirements"]);
            if reqs.len() > MAX_SPEC_ROWS {
                return Err(format!(
                    "OSCAL SSP exceeds {MAX_SPEC_ROWS} implemented requirements"
                ));
            }
            if !has_ctrl_impl {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Missing control implementation",
                    "control-implementation",
                    "SSP defines no control-implementation section",
                );
            }

            let mut req_entries = Vec::new();
            for req in reqs {
                let ctrl_id = first_nonempty(&[str_at(req, &["control-id"]), "(unknown)"]);
                let top_desc = str_at(req, &["description"]);
                let top_remarks = str_at(req, &["remarks"]);

                let by_comps = array_at(req, &["by-components"]);
                let mut states: Vec<String> = Vec::new();
                let mut comp_names: Vec<String> = Vec::new();
                let mut descs: Vec<&str> = Vec::new();
                for bc in by_comps {
                    let st = str_at(bc, &["implementation-status", "state"]);
                    if !st.is_empty() && !states.iter().any(|s| s.eq_ignore_ascii_case(st)) {
                        states.push(st.to_owned());
                    }
                    let cid = str_at(bc, &["component-uuid"]);
                    if let Some(&ctitle) = comp_titles.get(cid) {
                        comp_names.push(ctitle.to_owned());
                    } else if !cid.is_empty() {
                        comp_names.push(short_uuid(cid));
                    }
                    let bdesc = str_at(bc, &["description"]);
                    if !bdesc.is_empty() {
                        descs.push(bdesc);
                    }
                }
                if states.is_empty() {
                    let direct_state = str_at(req, &["implementation-status", "state"]);
                    if !direct_state.is_empty() {
                        states.push(direct_state.to_owned());
                    }
                }

                if states.is_empty() {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Missing implementation status",
                        ctrl_id,
                        "Implemented requirement omits implementation-status.state",
                    );
                } else {
                    for st in &states {
                        if st.eq_ignore_ascii_case("planned") {
                            push_finding(
                                &mut findings,
                                Severity::Medium,
                                "Planned control",
                                ctrl_id,
                                "Control implementation status is planned",
                            );
                        } else if st.eq_ignore_ascii_case("partial")
                            || st.eq_ignore_ascii_case("alternative")
                        {
                            push_finding(
                                &mut findings,
                                Severity::Info,
                                "Non-complete control status",
                                ctrl_id,
                                format!("Control implementation status is {st}"),
                            );
                        }
                    }
                }

                if let Some(prefix) = control_filter
                    && !matches_prefix(ctrl_id, prefix)
                {
                    continue;
                }
                if let Some(wanted_status) = status_filter
                    && !states.iter().any(|s| s.eq_ignore_ascii_case(wanted_status))
                {
                    continue;
                }

                let status_text = if states.is_empty() {
                    "unspecified".to_owned()
                } else {
                    states.join(", ")
                };
                let joined_desc = if !descs.is_empty() {
                    descs.join("; ")
                } else {
                    first_nonempty(&[top_desc, top_remarks]).to_owned()
                };
                let summary = truncate_single_line(&joined_desc, 160);
                plain_lines.push(format!("{ctrl_id} [{status_text}]: {summary}"));
                req_entries.push(text_entry(
                    ctrl_id,
                    [status_text, comp_names.join(", "), summary],
                ));
            }
            push_section(
                &mut sections,
                "Implemented Controls",
                &["Control", "Status", "Components", "Description"],
                req_entries,
            );

            overview_owned.push(("System Name", sys_name.to_owned()));
            overview_owned.push(("Sensitivity", sensitivity.to_owned()));
            overview_owned.push(("Status", sys_status.to_owned()));
            overview_owned.push(("Impact", impact_label));
            overview_owned.push(("Components", components.len().to_string()));
            overview_owned.push(("Implemented Controls", reqs.len().to_string()));
        }
        OscalModel::ComponentDefinition => {
            let components = array_at(obj, &["components"]);
            if components.len() > MAX_SPEC_ROWS {
                return Err(format!(
                    "OSCAL component-definition exceeds {MAX_SPEC_ROWS} components"
                ));
            }
            if components.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Missing components",
                    "component-definition.components",
                    "Component definition declares zero components",
                );
            }
            let mut comp_entries = Vec::new();
            let mut req_entries = Vec::new();
            let mut total_reqs = 0usize;
            for comp in components {
                let ctitle = first_nonempty(&[
                    str_at(comp, &["title"]),
                    str_at(comp, &["uuid"]),
                    "Component",
                ]);
                let ctype = str_at(comp, &["type"]);
                let cdesc = truncate_single_line(str_at(comp, &["description"]), 160);
                let impls = array_at(comp, &["control-implementations"]);
                if impls.is_empty() {
                    push_finding(
                        &mut findings,
                        Severity::Info,
                        "No control implementations",
                        ctitle,
                        "Component has no control-implementations entries",
                    );
                }
                let mut comp_req_count = 0usize;
                for ci in impls {
                    let source_ref = str_at(ci, &["source"]);
                    for req in array_at(ci, &["implemented-requirements"]) {
                        total_reqs += 1;
                        comp_req_count += 1;
                        if total_reqs > MAX_SPEC_ROWS {
                            return Err(format!(
                                "OSCAL component-definition exceeds {MAX_SPEC_ROWS} implemented requirements"
                            ));
                        }
                        let ctrl_id = first_nonempty(&[str_at(req, &["control-id"]), "(unknown)"]);
                        if let Some(prefix) = control_filter
                            && !matches_prefix(ctrl_id, prefix)
                        {
                            continue;
                        }
                        let rdesc = truncate_single_line(str_at(req, &["description"]), 160);
                        plain_lines.push(format!("{ctrl_id} ({ctitle}): {rdesc}"));
                        req_entries.push(text_entry(
                            ctrl_id,
                            [ctitle.to_owned(), source_ref.to_owned(), rdesc],
                        ));
                    }
                }
                comp_entries.push(text_entry(
                    ctitle,
                    [ctype.to_owned(), comp_req_count.to_string(), cdesc],
                ));
            }
            push_section(
                &mut sections,
                "Components",
                &["Component", "Type", "Controls", "Description"],
                comp_entries,
            );
            push_section(
                &mut sections,
                "Implemented Requirements",
                &["Control", "Component", "Source", "Description"],
                req_entries,
            );
            overview_owned.push(("Components", components.len().to_string()));
            overview_owned.push(("Implemented Controls", total_reqs.to_string()));
        }
        OscalModel::AssessmentResults => {
            let results = array_at(obj, &["results"]);
            if results.len() > MAX_SPEC_ROWS {
                return Err(format!(
                    "OSCAL assessment-results exceeds {MAX_SPEC_ROWS} results"
                ));
            }
            let mut finding_entries = Vec::new();
            let mut risk_entries = Vec::new();
            let mut total_findings = 0usize;
            let mut open_risks = 0usize;

            for result in results {
                let res_title = first_nonempty(&[str_at(result, &["title"]), "Result"]);
                for f in array_at(result, &["findings"]) {
                    total_findings += 1;
                    if total_findings > MAX_SPEC_ROWS {
                        return Err(format!(
                            "OSCAL assessment-results exceeds {MAX_SPEC_ROWS} findings"
                        ));
                    }
                    let target_id = first_nonempty(&[
                        str_at(f, &["target", "target-id"]),
                        str_at(f, &["title"]),
                        "finding",
                    ]);
                    let state = str_at(f, &["target", "status", "state"]);
                    let ftitle = str_at(f, &["title"]);
                    let fdesc = truncate_single_line(str_at(f, &["description"]), 160);
                    if state.eq_ignore_ascii_case("not-satisfied") {
                        push_finding(
                            &mut findings,
                            Severity::High,
                            "Control objective not satisfied",
                            target_id,
                            first_nonempty(&[
                                ftitle,
                                &fdesc,
                                "Assessment finding is not-satisfied",
                            ]),
                        );
                    }
                    if let Some(prefix) = control_filter
                        && !matches_prefix(target_id, prefix)
                    {
                        continue;
                    }
                    if let Some(wanted_status) = status_filter
                        && !state.eq_ignore_ascii_case(wanted_status)
                    {
                        continue;
                    }
                    plain_lines.push(format!("{target_id} [{state}]: {ftitle}"));
                    finding_entries.push(text_entry(
                        target_id,
                        [
                            state.to_owned(),
                            ftitle.to_owned(),
                            res_title.to_owned(),
                            fdesc,
                        ],
                    ));
                }

                for r in array_at(result, &["risks"]) {
                    if risk_entries.len() >= MAX_SPEC_ROWS {
                        return Err(format!(
                            "OSCAL assessment-results exceeds {MAX_SPEC_ROWS} risks"
                        ));
                    }
                    let rname =
                        first_nonempty(&[str_at(r, &["title"]), str_at(r, &["uuid"]), "Risk"]);
                    let rstatus = str_at(r, &["status"]);
                    let rstmt = truncate_single_line(
                        first_nonempty(&[str_at(r, &["statement"]), str_at(r, &["description"])]),
                        160,
                    );
                    let deadline = str_at(r, &["deadline"]);
                    if rstatus.eq_ignore_ascii_case("open") {
                        open_risks += 1;
                        push_finding(
                            &mut findings,
                            Severity::High,
                            "Open assessment risk",
                            rname,
                            first_nonempty(&[&rstmt, "Risk remains open"]),
                        );
                    }
                    if let Some(wanted_status) = status_filter
                        && !rstatus.eq_ignore_ascii_case(wanted_status)
                    {
                        continue;
                    }
                    plain_lines.push(format!("Risk {rname} [{rstatus}]: {rstmt}"));
                    risk_entries.push(text_entry(
                        rname,
                        [rstatus.to_owned(), rstmt, deadline.to_owned()],
                    ));
                }
            }
            push_section(
                &mut sections,
                "Findings",
                &["Target", "Status", "Title", "Result", "Description"],
                finding_entries,
            );
            push_section(
                &mut sections,
                "Risks",
                &["Risk", "Status", "Statement", "Deadline"],
                risk_entries,
            );
            overview_owned.push(("Results", results.len().to_string()));
            overview_owned.push(("Findings", total_findings.to_string()));
            overview_owned.push(("Open Risks", open_risks.to_string()));
        }
    }

    if let Some(sec) = findings_section("Audit Findings", "Subject", &findings) {
        sections.push(sec);
    }
    overview_owned.push(("Audit Findings", findings_summary_count(findings.len())));

    Ok(ParsedOscal {
        title,
        model,
        overview_owned,
        sections,
        plain_lines,
        findings,
    })
}

#[allow(clippy::too_many_arguments)]
fn collect_catalog_group(
    group: &Value,
    parent_path: &str,
    depth: usize,
    group_count: &mut usize,
    control_count: &mut usize,
    seen_ids: &mut HashSet<String>,
    control_filter: Option<&str>,
    entries: &mut Vec<crate::disclosure::Entry>,
    plain_lines: &mut Vec<String>,
    findings: &mut Vec<AuditFinding>,
) -> Result<(), String> {
    if depth >= MAX_GROUP_DEPTH {
        return Err(format!(
            "OSCAL catalog group nesting exceeds {MAX_GROUP_DEPTH} levels"
        ));
    }
    *group_count += 1;
    if *group_count > MAX_SPEC_ROWS {
        return Err(format!("OSCAL catalog exceeds {MAX_SPEC_ROWS} groups"));
    }
    let gid = first_nonempty(&[str_at(group, &["id"]), str_at(group, &["title"])]);
    let group_label = if parent_path.is_empty() {
        gid.to_owned()
    } else if gid.is_empty() {
        parent_path.to_owned()
    } else {
        format!("{parent_path} / {gid}")
    };

    for ctrl in array_at(group, &["controls"]) {
        collect_catalog_control(
            ctrl,
            &group_label,
            0,
            control_count,
            seen_ids,
            control_filter,
            entries,
            plain_lines,
            findings,
        )?;
    }
    for sub in array_at(group, &["groups"]) {
        collect_catalog_group(
            sub,
            &group_label,
            depth + 1,
            group_count,
            control_count,
            seen_ids,
            control_filter,
            entries,
            plain_lines,
            findings,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn collect_catalog_control(
    ctrl: &Value,
    group_label: &str,
    depth: usize,
    control_count: &mut usize,
    seen_ids: &mut HashSet<String>,
    control_filter: Option<&str>,
    entries: &mut Vec<crate::disclosure::Entry>,
    plain_lines: &mut Vec<String>,
    findings: &mut Vec<AuditFinding>,
) -> Result<(), String> {
    if depth >= MAX_GROUP_DEPTH {
        return Err(format!(
            "OSCAL control enhancement nesting exceeds {MAX_GROUP_DEPTH} levels"
        ));
    }
    *control_count += 1;
    if *control_count > MAX_SPEC_ROWS {
        return Err(format!("OSCAL catalog exceeds {MAX_SPEC_ROWS} controls"));
    }
    let id = str_at(ctrl, &["id"]);
    let ctitle = str_at(ctrl, &["title"]);
    let class = str_at(ctrl, &["class"]);
    let params_len = array_at(ctrl, &["params"]).len();

    if !id.is_empty() && !seen_ids.insert(id.to_ascii_lowercase()) {
        push_finding(
            findings,
            Severity::High,
            "Duplicate control ID",
            id,
            format!("Control ID `{id}` appears multiple times"),
        );
    }
    if ctitle.is_empty() {
        push_finding(
            findings,
            Severity::Medium,
            "Missing control title",
            first_nonempty(&[id, "(control)"]),
            "Control omits a title",
        );
    }

    let id_display = first_nonempty(&[id, "(control)"]);
    if control_filter.is_none_or(|prefix| matches_prefix(id_display, prefix)) {
        let prose = extract_control_statement(ctrl, 0);
        let summary = truncate_single_line(&prose, 160);
        plain_lines.push(if group_label.is_empty() {
            format!("{id_display}: {ctitle}")
        } else {
            format!("{id_display} ({group_label}): {ctitle}")
        });
        entries.push(text_entry(
            id_display,
            [
                ctitle.to_owned(),
                group_label.to_owned(),
                class.to_owned(),
                params_len.to_string(),
                summary,
            ],
        ));
    }

    for sub in array_at(ctrl, &["controls"]) {
        collect_catalog_control(
            sub,
            group_label,
            depth + 1,
            control_count,
            seen_ids,
            control_filter,
            entries,
            plain_lines,
            findings,
        )?;
    }
    Ok(())
}

fn extract_control_statement(ctrl_or_part: &Value, depth: usize) -> String {
    let parts = array_at(ctrl_or_part, &["parts"]);
    for part in parts {
        if str_at(part, &["name"]).eq_ignore_ascii_case("statement") {
            let prose = str_at(part, &["prose"]);
            if !prose.is_empty() {
                return prose.to_owned();
            }
            if depth < 4 {
                let nested = extract_first_prose(part, depth + 1);
                if !nested.is_empty() {
                    return nested;
                }
            }
        }
    }
    extract_first_prose(ctrl_or_part, depth)
}

fn extract_first_prose(val: &Value, depth: usize) -> String {
    if depth >= 4 {
        return String::new();
    }
    for part in array_at(val, &["parts"]) {
        let prose = str_at(part, &["prose"]);
        if !prose.is_empty() {
            return prose.to_owned();
        }
        let nested = extract_first_prose(part, depth + 1);
        if !nested.is_empty() {
            return nested;
        }
    }
    String::new()
}

fn collect_profile_with_ids(val: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for entry in items(val) {
        for id in array_at(entry, &["with-ids"]) {
            if let Some(s) = id.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                out.push(s.to_owned());
            }
        }
    }
    out
}

fn join_scalar_array(val: &Value) -> String {
    items(val)
        .filter_map(|v| match v {
            Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            Value::Number(n) => Some(n.to_string()),
            Value::Bool(b) => Some(b.to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn matches_prefix(value: &str, prefix_lower: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    lower == prefix_lower || lower.starts_with(prefix_lower)
}

fn short_uuid(uuid: &str) -> String {
    if uuid.chars().count() > 12 {
        let mut s: String = uuid.chars().take(8).collect();
        s.push('…');
        s
    } else {
        uuid.to_owned()
    }
}

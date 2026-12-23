// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, fmt::Write as _};

use serde_json::Value;

use crate::{disclosure::Layout, util::truncate_single_line};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, array_at, attribute,
    findings_section, findings_summary_count, first_nonempty, is_unsafe_uri_scheme, items,
    nonempty_attr, push_finding, push_section, repr, str_at, text_entry, value_with_lang,
};

struct ModelRow {
    name: String,
    version: String,
    arch_task: String,
    license: String,
    supplier: String,
    governance: String,
}

struct DatasetRow {
    name: String,
    kind: String,
    classification: String,
    governance: String,
    source_url: String,
}

struct MetricRow {
    model: String,
    metric_type: String,
    value: String,
    slice_ci: String,
}

struct ConsiderationRow {
    category: String,
    detail: String,
}

struct ParsedAiBom {
    title: String,
    format_label: &'static str,
    spec_version: String,
    models: Vec<ModelRow>,
    datasets: Vec<DatasetRow>,
    metrics: Vec<MetricRow>,
    considerations: Vec<ConsiderationRow>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (root, src_lang) = value_with_lang(source)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let kind_filter = match attribute(attrs, "kind").as_deref() {
        None | Some("all") => None,
        Some("model" | "models") => Some("model"),
        Some("dataset" | "datasets") => Some("dataset"),
        Some("metric" | "metrics") => Some("metric"),
        Some(_) => return Err("expected kind=all, model, dataset, or metric".into()),
    };

    let parsed = parse_aibom(&root, kind_filter, nonempty_attr(attrs, "title").as_deref())?;

    let view = spec_layout.view(&parsed.title, source, src_lang, "aibom");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let models_str = parsed.models.len().to_string();
    let datasets_str = parsed.datasets.len().to_string();
    let metrics_str = parsed.metrics.len().to_string();
    let findings_str = findings_summary_count(parsed.findings.len());

    let overview = [
        ("Format", parsed.format_label),
        ("Title", parsed.title.as_str()),
        ("Spec Version", parsed.spec_version.as_str()),
        ("Models", models_str.as_str()),
        ("Datasets", datasets_str.as_str()),
        ("Metrics", metrics_str.as_str()),
        ("Audit Findings", findings_str.as_str()),
    ];

    let mut sections = Vec::new();

    if kind_filter.is_none() || kind_filter == Some("model") {
        let entries: Vec<_> = parsed
            .models
            .iter()
            .map(|m| {
                text_entry(
                    &m.name,
                    [
                        m.version.clone(),
                        m.arch_task.clone(),
                        m.license.clone(),
                        m.supplier.clone(),
                        m.governance.clone(),
                    ],
                )
            })
            .collect();
        push_section(
            &mut sections,
            "Models",
            &[
                "Model",
                "Version",
                "Architecture / Task",
                "License",
                "Supplier",
                "Governance",
            ],
            entries,
        );
    }

    if kind_filter.is_none() || kind_filter == Some("dataset") {
        let entries: Vec<_> = parsed
            .datasets
            .iter()
            .map(|d| {
                text_entry(
                    &d.name,
                    [
                        d.kind.clone(),
                        d.classification.clone(),
                        d.governance.clone(),
                        d.source_url.clone(),
                    ],
                )
            })
            .collect();
        push_section(
            &mut sections,
            "Datasets",
            &[
                "Dataset",
                "Type",
                "Classification / PII",
                "Governance / License",
                "Source",
            ],
            entries,
        );
    }

    if kind_filter.is_none() || kind_filter == Some("metric") {
        let entries: Vec<_> = parsed
            .metrics
            .iter()
            .map(|m| {
                text_entry(
                    &m.model,
                    [m.metric_type.clone(), m.value.clone(), m.slice_ci.clone()],
                )
            })
            .collect();
        push_section(
            &mut sections,
            "Performance Metrics",
            &["Model", "Metric", "Value", "Slice / Confidence"],
            entries,
        );
    }

    if kind_filter.is_none() {
        let entries: Vec<_> = parsed
            .considerations
            .iter()
            .map(|c| text_entry(&c.category, [c.detail.clone()]))
            .collect();
        push_section(
            &mut sections,
            "Considerations & Limitations",
            &["Category", "Detail"],
            entries,
        );
    }

    for sec in &mut sections {
        match sec.title.as_str() {
            "Models" => super::attach_entry_ids(sec, "model"),
            "Datasets" => super::attach_entry_ids(sec, "dataset"),
            _ => {}
        }
    }

    if let Some(sec) = findings_section("Audit Findings", "Component", &parsed.findings) {
        sections.push(sec);
    }

    Ok(view.render(&overview, &sections))
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let parsed = parse_aibom(&root, None, None).ok()?;
    let mut out = format!(
        "[AI BOM ({})] {} (models: {}, datasets: {}, metrics: {})",
        parsed.format_label,
        parsed.title,
        parsed.models.len(),
        parsed.datasets.len(),
        parsed.metrics.len()
    );
    for m in parsed.models.iter().take(20) {
        let _ = write!(
            out,
            "\n・ Model {} v{} [{}] license={}",
            m.name, m.version, m.arch_task, m.license
        );
    }
    for d in parsed.datasets.iter().take(15) {
        let _ = write!(out, "\n・ Dataset {} ({})", d.name, d.classification);
    }
    if !parsed.findings.is_empty() {
        let _ = write!(out, "\nFindings: {}", parsed.findings.len());
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let (root, _) = match value_with_lang(source) {
        Ok(v) => v,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let parsed = match parse_aibom(&root, None, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let mut entities = Vec::with_capacity(parsed.models.len() + parsed.datasets.len());
    for m in &parsed.models {
        entities.push(crate::analysis::spec_extract::ExtractedEntity {
            kind: "model".into(),
            id: m.name.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "model", &m.name,
            )),
            label: (!m.arch_task.trim().is_empty()).then(|| m.arch_task.clone()),
            references: Vec::new(),
        });
    }
    for d in &parsed.datasets {
        entities.push(crate::analysis::spec_extract::ExtractedEntity {
            kind: "dataset".into(),
            id: d.name.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "dataset", &d.name,
            )),
            label: (!d.classification.trim().is_empty()).then(|| d.classification.clone()),
            references: if d.source_url.trim().is_empty() {
                Vec::new()
            } else {
                vec![d.source_url.clone()]
            },
        });
    }
    let findings = super::findings_to_extract(&parsed.findings);
    let data = serde_json::json!({
        "title": parsed.title,
        "format": parsed.format_label,
        "spec_version": parsed.spec_version,
        "models": parsed.models.iter().map(|m| serde_json::json!({
            "name": m.name,
            "version": m.version,
            "architecture_task": m.arch_task,
            "license": m.license,
            "supplier": m.supplier,
            "governance": m.governance,
        })).collect::<Vec<_>>(),
        "datasets": parsed.datasets.iter().map(|d| serde_json::json!({
            "name": d.name,
            "type": d.kind,
            "classification": d.classification,
            "governance": d.governance,
            "source_url": d.source_url,
        })).collect::<Vec<_>>(),
        "metrics": parsed.metrics.iter().map(|m| serde_json::json!({
            "model": m.model,
            "metric": m.metric_type,
            "value": m.value,
            "slice_ci": m.slice_ci,
        })).collect::<Vec<_>>(),
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_aibom(
    root: &Value,
    _kind_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedAiBom, String> {
    let obj = root
        .as_object()
        .ok_or("expected an AI BOM JSON/YAML object (CycloneDX, SPDX 3.0 AI, or Model Card)")?;

    let is_cyclonedx = str_at(root, &["bomFormat"]) == "CycloneDX";
    let is_spdx3 = !is_cyclonedx
        && (context_mentions_spdx(root.get("@context"))
            || str_at(root, &["spdxVersion"]).starts_with("SPDX-"))
        && (obj.get("@graph").is_some_and(Value::is_array)
            || obj.get("elements").is_some_and(Value::is_array)
            || obj.get("type").is_some());
    let is_model_card = !is_cyclonedx
        && !is_spdx3
        && (obj.get("modelCard").is_some_and(Value::is_object)
            || obj.get("model").is_some_and(Value::is_object)
            || obj.get("models").is_some_and(Value::is_array)
            || obj.get("modelDetails").is_some_and(Value::is_object));

    let mut models = Vec::new();
    let mut datasets = Vec::new();
    let mut metrics = Vec::new();
    let mut considerations = Vec::new();
    let mut findings = Vec::new();
    let mut seen_refs = HashSet::new();

    let (format_label, spec_version, auto_title) = if is_cyclonedx {
        let ver = str_at(root, &["specVersion"]).to_owned();
        let meta_comp = &root["metadata"]["component"];
        let mut all_comps = Vec::new();
        if meta_comp.is_object() {
            collect_cdx_components(meta_comp, &mut all_comps, true)?;
        }
        collect_cdx_components(&root["components"], &mut all_comps, false)?;

        for comp in all_comps {
            if models.len() + datasets.len() >= MAX_SPEC_ROWS {
                return Err(format!("AI BOM exceeds {MAX_SPEC_ROWS} components"));
            }
            let ctype = str_at(comp, &["type"]);
            let cname = first_nonempty(&[str_at(comp, &["name"]), "(unnamed)"]).to_owned();
            let cver = str_at(comp, &["version"]).to_owned();
            let bom_ref = str_at(comp, &["bom-ref"]);
            let ref_key = if !bom_ref.is_empty() {
                bom_ref.to_owned()
            } else {
                format!("{ctype}:{cname}@{cver}")
            };
            if !seen_refs.insert(ref_key.clone()) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Duplicate component reference",
                    &ref_key,
                    format!("Duplicate component reference '{ref_key}'"),
                );
            }
            let supplier = first_nonempty(&[
                str_at(comp, &["supplier", "name"]),
                str_at(comp, &["publisher"]),
            ])
            .to_owned();
            let license = extract_cdx_licenses(comp);

            if ctype == "data" {
                for d_item in array_at(comp, &["data"]) {
                    extract_cdx_dataset(d_item, &cname, &license, &mut datasets, &mut findings);
                }
                if array_at(comp, &["data"]).is_empty() {
                    let dl = str_at(comp, &["externalReferences", "0", "url"]);
                    if !dl.is_empty() && is_unsafe_uri_scheme(dl) {
                        push_finding(
                            &mut findings,
                            Severity::High,
                            "Unsafe URI",
                            &cname,
                            "Disallowed URI scheme in dataset reference",
                        );
                    }
                    datasets.push(DatasetRow {
                        name: cname,
                        kind: "data".into(),
                        classification: String::new(),
                        governance: license,
                        source_url: dl.to_owned(),
                    });
                }
            } else if ctype == "machine-learning-model"
                || comp.get("modelCard").is_some_and(Value::is_object)
            {
                let mc = &comp["modelCard"];
                let arch = first_nonempty(&[
                    str_at(mc, &["modelParameters", "architectureFamily"]),
                    str_at(mc, &["modelParameters", "modelArchitecture"]),
                ]);
                let task = str_at(mc, &["modelParameters", "task"]);
                let arch_task = match (arch.is_empty(), task.is_empty()) {
                    (false, false) => format!("{arch} ({task})"),
                    (false, true) => arch.to_owned(),
                    (true, false) => task.to_owned(),
                    (true, true) => String::new(),
                };
                let gov = summarize_cdx_governance(&mc["modelParameters"]);
                models.push(ModelRow {
                    name: cname.clone(),
                    version: cver,
                    arch_task,
                    license: license.clone(),
                    supplier,
                    governance: gov,
                });

                for d_item in array_at(mc, &["modelParameters", "datasets"]) {
                    if let Some(dref) = d_item.get("ref").and_then(Value::as_str)
                        && !dref.is_empty()
                    {
                        datasets.push(DatasetRow {
                            name: dref.to_owned(),
                            kind: "modelParameter ref".into(),
                            classification: String::new(),
                            governance: String::new(),
                            source_url: String::new(),
                        });
                    } else if d_item.is_object() {
                        extract_cdx_dataset(d_item, &cname, &license, &mut datasets, &mut findings);
                    }
                }
                for m_item in array_at(mc, &["quantitativeAnalysis", "performanceMetrics"]) {
                    if metrics.len() >= MAX_SPEC_ROWS {
                        break;
                    }
                    let mtype =
                        first_nonempty(&[str_at(m_item, &["type"]), str_at(m_item, &["name"])]);
                    let val = repr(&m_item["value"]);
                    let slice = str_at(m_item, &["slice"]);
                    let lower = str_at(m_item, &["confidenceInterval", "lowerBound"]);
                    let upper = str_at(m_item, &["confidenceInterval", "upperBound"]);
                    let slice_ci = match (slice.is_empty(), lower.is_empty() || upper.is_empty()) {
                        (false, false) => format!("{slice} [{lower}..{upper}]"),
                        (false, true) => slice.to_owned(),
                        (true, false) => format!("[{lower}..{upper}]"),
                        (true, true) => String::new(),
                    };
                    metrics.push(MetricRow {
                        model: cname.clone(),
                        metric_type: mtype.to_owned(),
                        value: val,
                        slice_ci,
                    });
                }
                extract_cdx_considerations(&mc["considerations"], &mut considerations);
            }
        }

        let title = first_nonempty(&[str_at(meta_comp, &["name"]), "CycloneDX AI BOM"]).to_owned();
        ("CycloneDX ML-BOM", ver, title)
    } else if is_spdx3 {
        let elements = obj
            .get("@graph")
            .or_else(|| obj.get("elements"))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(root));
        for el in elements {
            if models.len() + datasets.len() >= MAX_SPEC_ROWS {
                return Err(format!("SPDX AI BOM exceeds {MAX_SPEC_ROWS} elements"));
            }
            let etype = first_nonempty(&[str_at(el, &["type"]), str_at(el, &["@type"])]);
            let name =
                first_nonempty(&[str_at(el, &["name"]), str_at(el, &["spdxId"]), "(unnamed)"])
                    .to_owned();
            let id =
                first_nonempty(&[str_at(el, &["spdxId"]), str_at(el, &["@id"]), &name]).to_owned();
            if !seen_refs.insert(id.clone()) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Duplicate component reference",
                    &id,
                    format!("Duplicate SPDX element '{id}'"),
                );
            }
            let license = first_nonempty(&[
                str_at(el, &["declaredLicense"]),
                str_at(el, &["concludedLicense"]),
                str_at(el, &["ai_standardCompliance"]),
            ])
            .to_owned();

            if etype.contains("AIPackage") || el.get("ai_typeOfModel").is_some() {
                let dl = str_at(el, &["software_downloadLocation"]);
                if !dl.is_empty() && is_unsafe_uri_scheme(dl) {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Unsafe URI",
                        &name,
                        "Disallowed URI scheme in software_downloadLocation",
                    );
                }
                let task = first_nonempty(&[
                    str_at(el, &["ai_domain"]),
                    str_at(el, &["software_primaryPurpose"]),
                ])
                .to_owned();
                let ver = str_at(el, &["software_packageVersion"]).to_owned();
                let lim = str_at(el, &["ai_limitation"]);
                if !lim.is_empty() {
                    considerations.push(ConsiderationRow {
                        category: format!("Limitation ({name})"),
                        detail: truncate_single_line(lim, 160),
                    });
                }
                let gov = str_at(el, &["ai_safetyRiskAssessment"]).to_owned();
                models.push(ModelRow {
                    name,
                    version: ver,
                    arch_task: task,
                    license,
                    supplier: str_at(el, &["suppliedBy"]).to_owned(),
                    governance: gov,
                });
            } else if etype.contains("DatasetPackage") || el.get("dataset_datasetType").is_some() {
                let pii = str_at(el, &["dataset_hasSensitivePersonalInformation"]);
                let avail = str_at(el, &["dataset_datasetAvailability"]).to_owned();
                if pii.eq_ignore_ascii_case("yes") && avail.is_empty() && license.is_empty() {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Sensitive personal data without governance note",
                        &name,
                        "Dataset declares sensitive personal information without governance/availability details",
                    );
                }
                datasets.push(DatasetRow {
                    name,
                    kind: first_nonempty(&[str_at(el, &["dataset_datasetType"]), "dataset"])
                        .to_owned(),
                    classification: if pii.is_empty() {
                        String::new()
                    } else {
                        format!("PII: {pii}")
                    },
                    governance: if !license.is_empty() { license } else { avail },
                    source_url: str_at(el, &["software_downloadLocation"]).to_owned(),
                });
            }
        }
        let ver = first_nonempty(&[
            str_at(root, &["specVersion"]),
            str_at(root, &["spdxVersion"]),
            "3.0",
        ])
        .to_owned();
        let title = first_nonempty(&[str_at(root, &["name"]), "SPDX 3.0 AI BOM"]).to_owned();
        ("SPDX 3.0 AI", ver, title)
    } else if is_model_card {
        let mc_root = root
            .get("modelCard")
            .or_else(|| root.get("model"))
            .unwrap_or(root);
        let raw_models = if let Some(arr) = obj.get("models").and_then(Value::as_array) {
            arr.as_slice()
        } else {
            std::slice::from_ref(mc_root)
        };
        for m in raw_models {
            let m_name = first_nonempty(&[
                str_at(m, &["name"]),
                str_at(m, &["modelDetails", "name"]),
                "(unnamed model)",
            ])
            .to_owned();
            let ver = first_nonempty(&[
                str_at(m, &["version"]),
                str_at(m, &["modelDetails", "version"]),
            ])
            .to_owned();
            let arch = first_nonempty(&[
                str_at(m, &["architecture"]),
                str_at(m, &["task"]),
                str_at(m, &["modelDetails", "architecture"]),
            ])
            .to_owned();
            let lic = first_nonempty(&[
                str_at(m, &["license"]),
                str_at(m, &["modelDetails", "license"]),
            ])
            .to_owned();
            let sup = first_nonempty(&[
                str_at(m, &["owner"]),
                str_at(m, &["supplier"]),
                str_at(m, &["modelDetails", "developers"]),
            ])
            .to_owned();
            let gov = str_at(m, &["riskLevel"]).to_owned();
            models.push(ModelRow {
                name: m_name.clone(),
                version: ver,
                arch_task: arch,
                license: lic,
                supplier: sup,
                governance: gov,
            });
            for lim in items(
                m.get("limitations")
                    .unwrap_or(&m["considerations"]["limitations"]),
            ) {
                let text = repr(lim);
                if !text.is_empty() {
                    considerations.push(ConsiderationRow {
                        category: "Limitation".into(),
                        detail: truncate_single_line(&text, 160),
                    });
                }
            }
            for met in array_at(m, &["performanceMetrics"]) {
                metrics.push(MetricRow {
                    model: m_name.clone(),
                    metric_type: first_nonempty(&[str_at(met, &["name"]), str_at(met, &["type"])])
                        .to_owned(),
                    value: repr(&met["value"]),
                    slice_ci: str_at(met, &["slice"]).to_owned(),
                });
            }
        }
        for ds in array_at(root, &["datasets"])
            .iter()
            .chain(array_at(mc_root, &["datasets"]))
        {
            let dname = first_nonempty(&[str_at(ds, &["name"]), "(unnamed dataset)"]).to_owned();
            let url = str_at(ds, &["url"]).to_owned();
            if !url.is_empty() && is_unsafe_uri_scheme(&url) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Unsafe URI",
                    &dname,
                    "Disallowed URI scheme in dataset URL",
                );
            }
            let pii = ds.get("pii").and_then(Value::as_bool) == Some(true)
                || ds.get("sensitiveData").and_then(Value::as_bool) == Some(true);
            let gov =
                first_nonempty(&[str_at(ds, &["governance"]), str_at(ds, &["license"])]).to_owned();
            if pii && gov.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Sensitive personal data without governance note",
                    &dname,
                    "Dataset contains PII without a governance or license note",
                );
            }
            datasets.push(DatasetRow {
                name: dname,
                kind: first_nonempty(&[str_at(ds, &["type"]), "dataset"]).to_owned(),
                classification: if pii { "PII=yes".into() } else { String::new() },
                governance: gov,
                source_url: url,
            });
        }
        let title = first_nonempty(&[
            str_at(root, &["title"]),
            models
                .first()
                .map(|m| m.name.as_str())
                .unwrap_or("Model Card"),
        ])
        .to_owned();
        ("Model Card", str_at(root, &["version"]).to_owned(), title)
    } else {
        return Err(
            "expected an AI BOM (CycloneDX ML-BOM, SPDX 3.0 AI, or structured Model Card)".into(),
        );
    };

    // Cross-format compliance audits
    for m in &models {
        if m.license.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Missing model license",
                &m.name,
                format!("Model '{}' omits license metadata", m.name),
            );
        }
    }
    if !models.is_empty() && datasets.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing dataset provenance",
            "datasets",
            "AI BOM lists models with zero training/evaluation dataset provenance records",
        );
    }
    if !models.is_empty() && considerations.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing model limitations",
            "considerations",
            "AI BOM omits model limitations or ethical considerations",
        );
    }

    let title = title_override
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .unwrap_or(auto_title);

    Ok(ParsedAiBom {
        title,
        format_label,
        spec_version,
        models,
        datasets,
        metrics,
        considerations,
        findings,
    })
}

fn context_mentions_spdx(ctx: Option<&Value>) -> bool {
    match ctx {
        Some(Value::String(s)) => s.to_ascii_lowercase().contains("spdx"),
        Some(Value::Array(arr)) => arr.iter().any(|v| context_mentions_spdx(Some(v))),
        _ => false,
    }
}

fn collect_cdx_components<'a>(
    group: &'a Value,
    out: &mut Vec<&'a Value>,
    single: bool,
) -> Result<(), String> {
    if single {
        out.push(group);
        return collect_cdx_components(&group["components"], out, false);
    }
    for comp in items(group) {
        if out.len() >= MAX_SPEC_ROWS {
            return Err(format!("AI BOM exceeds {MAX_SPEC_ROWS} components"));
        }
        out.push(comp);
        if comp.get("components").is_some_and(Value::is_array) {
            collect_cdx_components(&comp["components"], out, false)?;
        }
    }
    Ok(())
}

fn extract_cdx_licenses(comp: &Value) -> String {
    items(&comp["licenses"])
        .filter_map(|l| {
            l.get("license")
                .and_then(|inner| inner.get("id").or_else(|| inner.get("name")))
                .or_else(|| l.get("expression"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn summarize_cdx_governance(params: &Value) -> String {
    let mut parts = Vec::new();
    let inputs = array_at(params, &["inputs"])
        .iter()
        .filter_map(|v| v.get("format").and_then(Value::as_str))
        .collect::<Vec<_>>();
    if !inputs.is_empty() {
        parts.push(format!("in:{}", inputs.join("/")));
    }
    let outputs = array_at(params, &["outputs"])
        .iter()
        .filter_map(|v| v.get("format").and_then(Value::as_str))
        .collect::<Vec<_>>();
    if !outputs.is_empty() {
        parts.push(format!("out:{}", outputs.join("/")));
    }
    parts.join(", ")
}

fn extract_cdx_dataset(
    d_item: &Value,
    parent_name: &str,
    license: &str,
    datasets: &mut Vec<DatasetRow>,
    findings: &mut Vec<AuditFinding>,
) {
    let name = first_nonempty(&[str_at(d_item, &["name"]), parent_name]).to_owned();
    let kind = first_nonempty(&[str_at(d_item, &["type"]), "dataset"]).to_owned();
    let cls = first_nonempty(&[
        str_at(d_item, &["classification"]),
        str_at(d_item, &["contents", "properties", "0", "value"]),
    ])
    .to_owned();
    let gov = items(&d_item["governance"]["owners"])
        .filter_map(|o| {
            o.get("organization")
                .and_then(|g| g.get("name"))
                .and_then(Value::as_str)
        })
        .collect::<Vec<_>>()
        .join(", ");
    let gov_display = if !gov.is_empty() {
        gov
    } else {
        license.to_owned()
    };
    let url = str_at(d_item, &["contents", "url"]).to_owned();
    if !url.is_empty() && is_unsafe_uri_scheme(&url) {
        push_finding(
            findings,
            Severity::High,
            "Unsafe URI",
            &name,
            "Disallowed URI scheme in dataset URL",
        );
    }
    let sensitive =
        cls.to_ascii_lowercase().contains("pii") || cls.to_ascii_lowercase().contains("sensitive");
    if sensitive && gov_display.is_empty() {
        push_finding(
            findings,
            Severity::High,
            "Sensitive personal data without governance note",
            &name,
            "Dataset contains sensitive data without governance or license details",
        );
    }
    datasets.push(DatasetRow {
        name,
        kind,
        classification: cls,
        governance: gov_display,
        source_url: url,
    });
}

fn extract_cdx_considerations(cons: &Value, out: &mut Vec<ConsiderationRow>) {
    for (key, label) in [
        ("users", "Users"),
        ("useCases", "Use Cases"),
        ("technicalLimitations", "Technical Limitations"),
        ("performanceTradeoffs", "Performance Tradeoffs"),
    ] {
        for item in items(&cons[key]) {
            let text = repr(item);
            if !text.is_empty() {
                out.push(ConsiderationRow {
                    category: label.into(),
                    detail: truncate_single_line(&text, 160),
                });
            }
        }
    }
    for ec in items(&cons["ethicalConsiderations"]) {
        let risk = first_nonempty(&[str_at(ec, &["name"]), str_at(ec, &["mitigationStrategy"])]);
        if !risk.is_empty() {
            out.push(ConsiderationRow {
                category: "Ethical Consideration".into(),
                detail: truncate_single_line(risk, 160),
            });
        }
    }
}

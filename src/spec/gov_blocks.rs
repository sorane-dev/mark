// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::Value;

use crate::analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction, entity_anchor_id};
use crate::disclosure::{Cell, Entry, Layout, Section};

use super::{
    AuditFinding, Rendered, Severity, SpecLayout, array_at, attach_entry_ids, findings_section,
    findings_summary_count, findings_to_extract, first_nonempty, is_unsafe_uri_scheme, items,
    lang_map_text, nonempty_attr, push_finding, push_section, str_at, value_with_lang,
};

fn field_str<'a>(val: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|k| {
            val.get(*k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("")
}

fn field_text(val: &Value, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = val.get(*k) {
            if let Some(s) = v.as_str() {
                let t = s.trim();
                if !t.is_empty() {
                    return t.to_owned();
                }
            } else if v.is_number() || v.is_boolean() {
                return v.to_string();
            } else if v.is_object() {
                let mapped = lang_map_text(v);
                if !mapped.is_empty() {
                    return mapped;
                }
            }
        }
    }
    String::new()
}

fn field_str_list(val: &Value, keys: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for k in keys {
        let Some(v) = val.get(*k) else {
            continue;
        };
        match v {
            Value::String(s) => {
                for part in s.split(',') {
                    let t = part.trim();
                    if !t.is_empty() && !out.iter().any(|x| x == t) {
                        out.push(t.to_owned());
                    }
                }
            }
            Value::Array(arr) => {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        let t = s.trim();
                        if !t.is_empty() && !out.iter().any(|x| x == t) {
                            out.push(t.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn amount_at(val: &Value) -> Option<f64> {
    val.get("value")
        .and_then(|v| v.get("amount"))
        .and_then(|a| {
            a.as_f64()
                .or_else(|| a.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
        })
        .filter(|n| n.is_finite())
}

fn value_display(val: &Value) -> String {
    let amount = val
        .get("value")
        .and_then(|v| v.get("amount"))
        .map(|a| match a {
            Value::String(s) => s.trim().to_owned(),
            _ => a.to_string(),
        })
        .unwrap_or_default();
    if amount.is_empty() {
        return String::new();
    }
    let currency = str_at(val, &["value", "currency"]);
    if currency.is_empty() {
        amount
    } else {
        format!("{amount} {currency}")
    }
}

// ---------------------------------------------------------------------------
// 1. form-spec (alias: application-form)
// ---------------------------------------------------------------------------

type FormSpecAnalysis = (
    Vec<Entry>,
    Vec<Entry>,
    Vec<AuditFinding>,
    Vec<ExtractedEntity>,
    String,
);
type DualSectionAnalysis = (
    Vec<Entry>,
    Vec<Entry>,
    Vec<AuditFinding>,
    Vec<ExtractedEntity>,
);
type TripleSectionAnalysis = (
    Vec<Entry>,
    Vec<Entry>,
    Vec<Entry>,
    Vec<AuditFinding>,
    Vec<ExtractedEntity>,
);

fn analyze_form_spec(root: &Value) -> Result<FormSpecAnalysis, String> {
    if !root.is_object() {
        return Err("expected form-spec YAML/JSON object".into());
    }
    let form_id = field_str(root, &["id"]);
    let form_basis = field_str_list(root, &["basis", "legal_basis", "refs"]);
    let mut raw_fields: Vec<(String, &Value)> = Vec::new();
    if let Some(sections) = root.get("sections").and_then(Value::as_array) {
        for sec in sections {
            let sec_title = field_str(sec, &["title", "name", "id"]);
            for f in array_at(sec, &["fields"]) {
                raw_fields.push((sec_title.to_owned(), f));
            }
        }
    }
    for f in array_at(root, &["fields"]) {
        raw_fields.push((String::new(), f));
    }
    if raw_fields.is_empty() && array_at(root, &["attachments"]).is_empty() {
        return Err("form-spec requires at least one field or attachment".into());
    }

    let mut findings = Vec::new();
    let mut seen_ids = BTreeSet::new();
    let mut field_entries = Vec::with_capacity(raw_fields.len());

    for (sec_title, f) in raw_fields {
        let fid = field_str(f, &["id", "name"]);
        let label = field_str(f, &["label", "title"]);
        let ftype = first_nonempty(&[field_str(f, &["type"]), "text"]);
        let required = f.get("required").and_then(Value::as_bool).unwrap_or(false);
        let options = field_str_list(f, &["options", "enum"]);
        let retention = field_str(f, &["retention"]);
        let field_basis = field_str_list(f, &["basis", "legal_basis", "refs"]);
        let pattern = field_str(f, &["pattern", "validation"]);
        let help = field_str(f, &["help", "description"]);

        let type_lower = ftype.to_ascii_lowercase();
        let is_pii = f.get("pii").and_then(Value::as_bool).unwrap_or(false)
            || matches!(
                type_lower.as_str(),
                "my_number" | "mynumber" | "ssn" | "passport" | "national_id"
            );

        let subject = first_nonempty(&[fid, label, "(unnamed)"]);
        if !fid.is_empty() && !seen_ids.insert(fid.to_owned()) {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Duplicate form field ID",
                fid,
                format!("Field ID `{fid}` is declared more than once."),
            );
        }
        if is_pii && (retention.is_empty() || (field_basis.is_empty() && form_basis.is_empty())) {
            push_finding(
                &mut findings,
                Severity::High,
                "PII field lacks retention or legal basis",
                subject,
                "Sensitive/PII form fields should declare `retention` and `basis`/`legal_basis`.",
            );
        }
        if matches!(
            type_lower.as_str(),
            "select" | "radio" | "checkbox-group" | "enum"
        ) && options.is_empty()
        {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Selection field missing options",
                subject,
                format!("Field type `{ftype}` should define `options` or `enum`."),
            );
        }
        if required && label.is_empty() {
            push_finding(
                &mut findings,
                Severity::Info,
                "Required field missing label",
                subject,
                "Required fields should specify a human-readable `label`.",
            );
        }

        let mut notes = Vec::new();
        if !sec_title.is_empty() {
            notes.push(format!("section: {sec_title}"));
        }
        if is_pii {
            notes.push("PII".into());
        }
        if !retention.is_empty() {
            notes.push(format!("retention: {retention}"));
        }
        if !pattern.is_empty() {
            notes.push(format!("pattern: {pattern}"));
        }
        if !options.is_empty() {
            notes.push(format!("options: {}", options.join(" | ")));
        }
        if !help.is_empty() {
            notes.push(help.to_owned());
        }

        field_entries.push(Entry {
            name: first_nonempty(&[fid, label, "(field)"]).to_owned(),
            cells: vec![
                Cell::Text(label.to_owned()),
                Cell::Text(ftype.to_owned()),
                Cell::Text(if required { "Yes" } else { "No" }.to_owned()),
                Cell::Text(notes.join("; ")),
            ],
        });
    }

    let attachment_entries: Vec<Entry> = array_at(root, &["attachments"])
        .iter()
        .map(|att| {
            let name = first_nonempty(&[field_str(att, &["name", "title", "id"]), "(attachment)"]);
            let required = att
                .get("required")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let format = field_str_list(att, &["format", "formats", "accept"]).join(", ");
            let desc = field_str(att, &["description", "note"]);
            Entry {
                name: name.to_owned(),
                cells: vec![
                    Cell::Text(if required { "Yes" } else { "No" }.to_owned()),
                    Cell::Text(format),
                    Cell::Text(desc.to_owned()),
                ],
            }
        })
        .collect();

    let mut entities = Vec::new();
    if !form_id.is_empty() {
        entities.push(ExtractedEntity {
            kind: "form".into(),
            id: form_id.to_owned(),
            anchor: Some(entity_anchor_id("form", form_id)),
            label: Some(first_nonempty(&[field_str(root, &["title", "name"]), form_id]).to_owned()),
            references: form_basis.clone(),
        });
    }

    Ok((
        field_entries,
        attachment_entries,
        findings,
        entities,
        form_basis.join(", "),
    ))
}

pub(super) fn render_form_spec(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let (root, src_lang) = value_with_lang(source)?;
    let (field_entries, attachment_entries, findings, _, basis_str) = analyze_form_spec(&root)?;
    let default_title = first_nonempty(&[field_str(&root, &["title", "name"]), "Application Form"]);
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| default_title.to_owned());

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Fields",
        &["Field", "Label", "Type", "Required", "Constraints / Notes"],
        field_entries,
    );
    push_section(
        &mut sections,
        "Attachments",
        &["Attachment", "Required", "Format", "Description"],
        attachment_entries,
    );
    if let Some(sec) = findings_section("Audit Findings", "Field", &findings) {
        sections.push(sec);
    }

    let form_id = field_str(&root, &["id"]);
    let version = field_str(&root, &["version"]);
    let agency = field_str(&root, &["agency", "authority"]);
    let field_count = sections
        .first()
        .filter(|s| s.title == "Fields")
        .map_or(0, |s| s.entries.len())
        .to_string();
    let findings_summary = findings_summary_count(findings.len());
    let overview = [
        ("ID", form_id),
        ("Version", version),
        ("Agency", agency),
        ("Basis", basis_str.as_str()),
        ("Fields", field_count.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    let view = spec_layout.view(&title, source, src_lang, "form-spec");
    let mut rendered = view.render(&overview, &sections);
    if !form_id.is_empty() && spec_layout.layout != crate::disclosure::Layout::Source {
        let anchor = entity_anchor_id("form", form_id);
        let marker = "<figure class=\"spec-preview\">";
        if rendered.starts_with(marker) {
            rendered = format!(
                "<figure class=\"spec-preview\" id=\"{}\">{}",
                crate::inline::escape(&anchor),
                &rendered[marker.len()..]
            );
        } else {
            rendered = format!(
                "<div id=\"{}\"></div>\n{rendered}",
                crate::inline::escape(&anchor)
            );
        }
    }
    Ok(rendered)
}

pub(super) fn summarize_form_spec_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let (fields, attachments, findings, _, basis) = analyze_form_spec(&root).ok()?;
    let title = first_nonempty(&[field_str(&root, &["title", "name"]), "Application Form"]);
    let mut out = format!(
        "[Form Spec] {title} ({} fields, {} attachments)",
        fields.len(),
        attachments.len()
    );
    if !basis.is_empty() {
        let _ = write!(out, "\nBasis: {basis}");
    }
    for entry in fields.iter().take(40) {
        let label = match entry.cells.first() {
            Some(Cell::Text(s)) => s.as_str(),
            _ => "",
        };
        let ftype = match entry.cells.get(1) {
            Some(Cell::Text(s)) => s.as_str(),
            _ => "",
        };
        let req = match entry.cells.get(2) {
            Some(Cell::Text(s)) => s.as_str(),
            _ => "",
        };
        let _ = write!(out, "\n- {} ({label}): {ftype}, required={req}", entry.name);
    }
    for f in findings.iter().take(12) {
        let _ = write!(
            out,
            "\nFinding [{}]: {} ({})",
            f.severity.label(),
            f.title,
            f.subject
        );
    }
    Some(out)
}

pub(super) fn extract_form_spec(source: &str) -> SpecBlockExtraction {
    match value_with_lang(source) {
        Ok((root, _)) => match analyze_form_spec(&root) {
            Ok((_, _, findings, entities, _)) => {
                let title = nonempty_str_owned(&root, &["title", "name"])
                    .or_else(|| Some("Application Form".into()));
                SpecBlockExtraction::ok(title, entities, findings_to_extract(&findings), root)
            }
            Err(err) => SpecBlockExtraction::from_error(err),
        },
        Err(err) => SpecBlockExtraction::from_error(err),
    }
}

fn nonempty_str_owned(val: &Value, keys: &[&str]) -> Option<String> {
    let s = field_str(val, keys);
    (!s.is_empty()).then(|| s.to_owned())
}

// ---------------------------------------------------------------------------
// 2. dcat (alias: dcat-ap)
// ---------------------------------------------------------------------------

fn dcat_actor_name(val: &Value, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = val.get(*k) {
            match v {
                Value::String(s) if !s.trim().is_empty() => return s.trim().to_owned(),
                Value::Object(_) => {
                    let s = field_text(v, &["name", "foaf:name", "fn", "hasEmail", "email", "id"]);
                    if !s.is_empty() {
                        return s;
                    }
                }
                _ => {}
            }
        }
    }
    String::new()
}

fn analyze_dcat(root: &Value) -> Result<DualSectionAnalysis, String> {
    if !root.is_object() {
        return Err("expected DCAT YAML/JSON object".into());
    }
    let cat_publisher = dcat_actor_name(root, &["publisher", "dct:publisher"]);
    let cat_license = field_text(root, &["license", "dct:license"]);
    let cat_contact = dcat_actor_name(root, &["contactPoint", "dcat:contactPoint"]);

    let datasets: Vec<&Value> = if !array_at(root, &["datasets"]).is_empty() {
        root.get("datasets").into_iter().flat_map(items).collect()
    } else if !array_at(root, &["dcat:dataset"]).is_empty() {
        root.get("dcat:dataset")
            .into_iter()
            .flat_map(items)
            .collect()
    } else {
        vec![root]
    };
    if datasets.is_empty() {
        return Err("DCAT block contains no datasets".into());
    }

    let mut findings = Vec::new();
    let mut ds_entries = Vec::with_capacity(datasets.len());
    let mut dist_entries = Vec::new();
    let mut entities = Vec::with_capacity(datasets.len());

    for (idx, ds) in datasets.iter().enumerate() {
        let raw_id = field_text(ds, &["id", "@id", "identifier", "dct:identifier"]);
        let id = if raw_id.is_empty() {
            format!("dataset-{}", idx + 1)
        } else {
            raw_id
        };
        let title = {
            let t = field_text(ds, &["title", "dct:title", "name"]);
            if t.is_empty() { id.clone() } else { t }
        };
        let publisher = {
            let p = dcat_actor_name(ds, &["publisher", "dct:publisher"]);
            if p.is_empty() {
                cat_publisher.clone()
            } else {
                p
            }
        };
        let license = {
            let l = field_text(ds, &["license", "dct:license"]);
            if l.is_empty() { cat_license.clone() } else { l }
        };
        let contact = {
            let c = dcat_actor_name(ds, &["contactPoint", "dcat:contactPoint"]);
            if c.is_empty() { cat_contact.clone() } else { c }
        };
        let modified = field_text(ds, &["modified", "dct:modified", "issued", "dct:issued"]);
        let refs = field_str_list(ds, &["conformsTo", "dct:conformsTo", "basis", "refs"]);

        if license.is_empty() {
            push_finding(
                &mut findings,
                Severity::High,
                "Missing dataset license",
                &id,
                format!("Dataset `{title}` does not specify a license."),
            );
        }
        if publisher.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Missing publisher",
                &id,
                format!("Dataset `{title}` is missing `publisher`."),
            );
        }
        if contact.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Missing contactPoint",
                &id,
                format!("Dataset `{title}` is missing `contactPoint`."),
            );
        }

        let dists: Vec<&Value> = ["distributions", "dcat:distribution", "distribution"]
            .iter()
            .find_map(|k| ds.get(*k).and_then(Value::as_array))
            .map(|arr| arr.iter().collect())
            .unwrap_or_default();
        for dist in &dists {
            let d_title = {
                let t = field_text(dist, &["title", "dct:title", "name", "id"]);
                if t.is_empty() {
                    "(distribution)".into()
                } else {
                    t
                }
            };
            let url = field_text(
                dist,
                &[
                    "accessURL",
                    "dcat:accessURL",
                    "downloadURL",
                    "dcat:downloadURL",
                    "url",
                ],
            );
            let format = field_text(
                dist,
                &["mediaType", "dcat:mediaType", "format", "dct:format"],
            );
            let size = field_text(dist, &["byteSize", "dcat:byteSize"]);
            let d_lic = field_text(dist, &["license", "dct:license"]);

            if !url.is_empty() && is_unsafe_uri_scheme(&url) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Unsafe distribution URI scheme",
                    &d_title,
                    format!("Distribution URL `{url}` uses a prohibited URI scheme."),
                );
            }
            if format.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "Distribution missing mediaType/format",
                    &d_title,
                    format!("Distribution `{d_title}` should specify `mediaType` or `format`."),
                );
            }
            dist_entries.push(Entry {
                name: d_title,
                cells: vec![
                    Cell::Text(id.clone()),
                    Cell::Text(format),
                    Cell::Text(url),
                    Cell::Text(if d_lic.is_empty() { size } else { d_lic }),
                ],
            });
        }

        entities.push(ExtractedEntity {
            kind: "dataset".into(),
            anchor: Some(entity_anchor_id("dataset", &id)),
            id: id.clone(),
            label: Some(title.clone()),
            references: refs,
        });

        ds_entries.push(Entry {
            name: id,
            cells: vec![
                Cell::Text(title),
                Cell::Text(publisher),
                Cell::Text(license),
                Cell::Text(modified),
            ],
        });
    }

    Ok((ds_entries, dist_entries, findings, entities))
}

pub(super) fn render_dcat(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let (root, src_lang) = value_with_lang(source)?;
    let (ds_entries, dist_entries, findings, _) = analyze_dcat(&root)?;
    let default_title = {
        let t = field_text(&root, &["title", "dct:title", "name"]);
        if t.is_empty() {
            "DCAT Catalog".into()
        } else {
            t
        }
    };
    let title = nonempty_attr(attrs, "title").unwrap_or(default_title);

    let mut sections = Vec::new();
    let mut ds_sec = Section::new(
        "Datasets",
        &[
            "Dataset ID",
            "Title",
            "Publisher",
            "License",
            "Issued/Modified",
        ],
        ds_entries,
    );
    attach_entry_ids(&mut ds_sec, "dataset");
    sections.push(ds_sec);

    push_section(
        &mut sections,
        "Distributions",
        &[
            "Distribution",
            "Dataset",
            "Format/MediaType",
            "URL",
            "License/Size",
        ],
        dist_entries,
    );
    if let Some(sec) = findings_section("Audit Findings", "Subject", &findings) {
        sections.push(sec);
    }

    let ds_cnt = sections[0].entries.len().to_string();
    let dist_cnt = sections
        .iter()
        .find(|s| s.title == "Distributions")
        .map_or(0, |s| s.entries.len())
        .to_string();
    let findings_summary = findings_summary_count(findings.len());
    let overview = [
        ("Datasets", ds_cnt.as_str()),
        ("Distributions", dist_cnt.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    Ok(spec_layout
        .view(&title, source, src_lang, "dcat")
        .render(&overview, &sections))
}

pub(super) fn summarize_dcat_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let (ds, dist, findings, _) = analyze_dcat(&root).ok()?;
    let title = {
        let t = field_text(&root, &["title", "dct:title", "name"]);
        if t.is_empty() {
            "DCAT Catalog".into()
        } else {
            t
        }
    };
    let mut out = format!(
        "[DCAT] {title} ({} datasets, {} distributions)",
        ds.len(),
        dist.len()
    );
    for entry in ds.iter().take(25) {
        let dtitle = match entry.cells.first() {
            Some(Cell::Text(s)) => s.as_str(),
            _ => "",
        };
        let _ = write!(out, "\nDataset {}: {dtitle}", entry.name);
    }
    for f in findings.iter().take(12) {
        let _ = write!(
            out,
            "\nFinding [{}]: {} ({})",
            f.severity.label(),
            f.title,
            f.subject
        );
    }
    Some(out)
}

pub(super) fn extract_dcat(source: &str) -> SpecBlockExtraction {
    match value_with_lang(source) {
        Ok((root, _)) => match analyze_dcat(&root) {
            Ok((_, _, findings, entities)) => {
                let title = nonempty_str_owned(&root, &["title", "dct:title", "name"])
                    .or_else(|| Some("DCAT Catalog".into()));
                SpecBlockExtraction::ok(title, entities, findings_to_extract(&findings), root)
            }
            Err(err) => SpecBlockExtraction::from_error(err),
        },
        Err(err) => SpecBlockExtraction::from_error(err),
    }
}

// ---------------------------------------------------------------------------
// 3. dpia (alias: pia)
// ---------------------------------------------------------------------------

fn analyze_dpia(root: &Value) -> Result<TripleSectionAnalysis, String> {
    if !root.is_object() {
        return Err("expected DPIA/PIA YAML/JSON object".into());
    }
    let legal_basis = field_str_list(root, &["legal_basis", "basis"]);
    let dpo = field_str(root, &["dpo"]);
    let review_date = field_str(root, &["review_date", "date"]);
    let data_cats = array_at(root, &["data_categories"]);
    let risks = array_at(root, &["risks"]);
    let controls = if !array_at(root, &["controls"]).is_empty() {
        array_at(root, &["controls"])
    } else {
        array_at(root, &["mitigations"])
    };
    if data_cats.is_empty() && risks.is_empty() && controls.is_empty() {
        return Err("DPIA requires data_categories, risks, or controls".into());
    }

    let mut findings = Vec::new();
    let mut entities = Vec::new();

    if legal_basis.is_empty() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing legal basis for processing",
            "dpia",
            "Specify `legal_basis` or `basis` for personal data processing.",
        );
    }
    if dpo.is_empty() {
        push_finding(
            &mut findings,
            Severity::Info,
            "Missing DPO contact",
            "dpo",
            "Data Protection Officer (`dpo`) is not specified.",
        );
    }
    if review_date.is_empty() {
        push_finding(
            &mut findings,
            Severity::Info,
            "Missing review date",
            "review_date",
            "Specify a `date` or `review_date` for periodic DPIA reassessment.",
        );
    }

    let mut cat_entries = Vec::with_capacity(data_cats.len());
    for cat in data_cats {
        let name = first_nonempty(&[field_str(cat, &["name", "category", "id"]), "(category)"]);
        let sensitive = cat
            .get("sensitive")
            .or_else(|| cat.get("special_category"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let retention = field_str(cat, &["retention"]);
        let subjects = field_str(cat, &["subjects"]);
        let transfer = field_str(cat, &["transfer"]);
        if sensitive && retention.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Sensitive data category lacks retention period",
                name,
                format!("Sensitive/special category `{name}` should define `retention`."),
            );
        }
        cat_entries.push(Entry {
            name: name.to_owned(),
            cells: vec![
                Cell::Text(if sensitive { "Yes" } else { "No" }.to_owned()),
                Cell::Text(subjects.to_owned()),
                Cell::Text(retention.to_owned()),
                Cell::Text(transfer.to_owned()),
            ],
        });
    }

    let mut risk_entries = Vec::with_capacity(risks.len());
    for (idx, risk) in risks.iter().enumerate() {
        let raw_id = field_str(risk, &["id"]);
        let id = if raw_id.is_empty() {
            format!("risk-{}", idx + 1)
        } else {
            raw_id.to_owned()
        };
        let label = field_str(risk, &["title", "description", "name"]);
        let likelihood = field_str(risk, &["likelihood"]);
        let impact = field_str(risk, &["impact", "severity"]);
        let mitigation = field_str_list(risk, &["mitigation", "mitigations", "controls"]);
        let residual = field_str(risk, &["residual_risk"]);
        let refs = field_str_list(risk, &["refs", "basis"]);

        let impact_lower = impact.to_ascii_lowercase();
        if matches!(impact_lower.as_str(), "high" | "critical" | "severe") && mitigation.is_empty()
        {
            push_finding(
                &mut findings,
                Severity::High,
                "High risk lacks mitigation",
                &id,
                format!("Risk `{id}` ({impact}) does not specify mitigation or controls."),
            );
        }
        entities.push(ExtractedEntity {
            kind: "threat".into(),
            anchor: Some(entity_anchor_id("threat", &id)),
            id: id.clone(),
            label: (!label.is_empty()).then(|| label.to_owned()),
            references: refs,
        });
        risk_entries.push(Entry {
            name: id,
            cells: vec![
                Cell::Text(label.to_owned()),
                Cell::Text(likelihood.to_owned()),
                Cell::Text(impact.to_owned()),
                Cell::Text(mitigation.join(", ")),
                Cell::Text(residual.to_owned()),
            ],
        });
    }

    let mut ctrl_entries = Vec::with_capacity(controls.len());
    for (idx, ctrl) in controls.iter().enumerate() {
        let raw_id = field_str(ctrl, &["id"]);
        let id = if raw_id.is_empty() {
            format!("ctrl-{}", idx + 1)
        } else {
            raw_id.to_owned()
        };
        let label = field_str(ctrl, &["title", "name", "description"]);
        let status = field_str(ctrl, &["status"]);
        let refs = field_str_list(ctrl, &["refs", "basis"]);
        entities.push(ExtractedEntity {
            kind: "control".into(),
            anchor: Some(entity_anchor_id("control", &id)),
            id: id.clone(),
            label: (!label.is_empty()).then(|| label.to_owned()),
            references: refs,
        });
        ctrl_entries.push(Entry {
            name: id,
            cells: vec![Cell::Text(label.to_owned()), Cell::Text(status.to_owned())],
        });
    }

    Ok((cat_entries, risk_entries, ctrl_entries, findings, entities))
}

pub(super) fn render_dpia(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let (root, src_lang) = value_with_lang(source)?;
    let (cat_entries, risk_entries, ctrl_entries, findings, _) = analyze_dpia(&root)?;
    let default_title =
        first_nonempty(&[field_str(&root, &["title", "system", "service"]), "DPIA"]);
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| default_title.to_owned());

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Data Categories",
        &["Category", "Sensitive", "Subjects", "Retention", "Transfer"],
        cat_entries,
    );
    if !risk_entries.is_empty() {
        let mut rsec = Section::new(
            "Risks",
            &[
                "Risk ID",
                "Description",
                "Likelihood",
                "Impact",
                "Mitigation",
                "Residual",
            ],
            risk_entries,
        );
        attach_entry_ids(&mut rsec, "threat");
        sections.push(rsec);
    }
    if !ctrl_entries.is_empty() {
        let mut csec = Section::new(
            "Controls",
            &["Control ID", "Description", "Status"],
            ctrl_entries,
        );
        attach_entry_ids(&mut csec, "control");
        sections.push(csec);
    }
    if let Some(sec) = findings_section("Audit Findings", "Subject", &findings) {
        sections.push(sec);
    }

    let system = field_str(&root, &["system", "service"]);
    let controller = field_str(&root, &["controller", "owner"]);
    let basis = field_str_list(&root, &["legal_basis", "basis"]).join(", ");
    let findings_summary = findings_summary_count(findings.len());
    let overview = [
        ("System", system),
        ("Controller", controller),
        ("Legal basis", basis.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    Ok(spec_layout
        .view(&title, source, src_lang, "dpia")
        .render(&overview, &sections))
}

pub(super) fn summarize_dpia_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let (cats, risks, ctrls, findings, _) = analyze_dpia(&root).ok()?;
    let title = first_nonempty(&[field_str(&root, &["title", "system", "service"]), "DPIA"]);
    let mut out = format!(
        "[DPIA] {title} ({} data categories, {} risks, {} controls)",
        cats.len(),
        risks.len(),
        ctrls.len()
    );
    for r in risks.iter().take(20) {
        let desc = match r.cells.first() {
            Some(Cell::Text(s)) => s.as_str(),
            _ => "",
        };
        let _ = write!(out, "\nRisk {}: {desc}", r.name);
    }
    for f in findings.iter().take(12) {
        let _ = write!(
            out,
            "\nFinding [{}]: {} ({})",
            f.severity.label(),
            f.title,
            f.subject
        );
    }
    Some(out)
}

pub(super) fn extract_dpia(source: &str) -> SpecBlockExtraction {
    match value_with_lang(source) {
        Ok((root, _)) => match analyze_dpia(&root) {
            Ok((_, _, _, findings, entities)) => {
                let title = nonempty_str_owned(&root, &["title", "system", "service"])
                    .or_else(|| Some("DPIA".into()));
                SpecBlockExtraction::ok(title, entities, findings_to_extract(&findings), root)
            }
            Err(err) => SpecBlockExtraction::from_error(err),
        },
        Err(err) => SpecBlockExtraction::from_error(err),
    }
}

// ---------------------------------------------------------------------------
// 4. ocds (alias: open-contracting)
// ---------------------------------------------------------------------------

fn analyze_ocds(root: &Value) -> Result<DualSectionAnalysis, String> {
    if !root.is_object() {
        return Err("expected OCDS YAML/JSON object".into());
    }
    let releases: Vec<&Value> = if !array_at(root, &["releases"]).is_empty() {
        root.get("releases").into_iter().flat_map(items).collect()
    } else if root.get("ocid").is_some()
        || root.get("tender").is_some()
        || root.get("awards").is_some()
        || root.get("contracts").is_some()
    {
        vec![root]
    } else {
        return Err("OCDS block requires `releases[]` or a release object".into());
    };

    let mut findings = Vec::new();
    let mut release_entries = Vec::with_capacity(releases.len());
    let mut detail_entries = Vec::new();
    let mut entities = Vec::new();
    let mut seen_ocids = BTreeSet::new();

    for (idx, rel) in releases.iter().enumerate() {
        let ocid = field_str(rel, &["ocid"]);
        let rel_id = field_str(rel, &["id"]);
        let date = field_str(rel, &["date"]);
        let buyer_name = str_at(rel, &["buyer", "name"]);
        let tender = rel.get("tender").unwrap_or(&Value::Null);
        let method = str_at(tender, &["procurementMethod"]);
        let rationale = str_at(tender, &["procurementMethodRationale"]);
        let tender_title = first_nonempty(&[str_at(tender, &["title"]), str_at(tender, &["id"])]);
        let tender_amount = amount_at(tender);
        let tender_val_disp = value_display(tender);
        let subject = first_nonempty(&[ocid, rel_id, "(release)"]);

        if ocid.is_empty() {
            push_finding(
                &mut findings,
                Severity::High,
                "Missing OCID",
                format!("release-{}", idx + 1),
                "OCDS release is missing required `ocid` identifier.",
            );
        } else if seen_ocids.insert(ocid.to_owned()) {
            entities.push(ExtractedEntity {
                kind: "reference".into(),
                anchor: Some(entity_anchor_id("reference", ocid)),
                id: ocid.to_owned(),
                label: (!tender_title.is_empty()).then(|| tender_title.to_owned()),
                references: Vec::new(),
            });
        }
        if matches!(method.to_ascii_lowercase().as_str(), "direct" | "limited")
            && rationale.is_empty()
        {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Non-competitive procurement lacks rationale",
                subject,
                format!(
                    "procurementMethod `{method}` should include `procurementMethodRationale`."
                ),
            );
        }
        if buyer_name.is_empty() {
            push_finding(
                &mut findings,
                Severity::Info,
                "Missing buyer name",
                subject,
                "OCDS release does not specify `buyer.name`.",
            );
        }

        let awards = array_at(rel, &["awards"]);
        let mut award_ids = BTreeSet::new();
        for award in awards {
            let aid = field_str(award, &["id"]);
            if !aid.is_empty() {
                award_ids.insert(aid.to_owned());
            }
            let suppliers: Vec<&str> = array_at(award, &["suppliers"])
                .iter()
                .map(|s| field_str(s, &["name", "id"]))
                .filter(|s| !s.is_empty())
                .collect();
            let a_amount = amount_at(award);
            if let (Some(ta), Some(aa)) = (tender_amount, a_amount)
                && ta > 0.0
                && aa > ta * 1.2
            {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Award value exceeds tender estimate by >20%",
                    first_nonempty(&[aid, subject]),
                    format!("Award amount ({aa}) exceeds 120% of tender estimate ({ta})."),
                );
            }
            detail_entries.push(Entry {
                name: format!("Award {}", first_nonempty(&[aid, "-"])),
                cells: vec![
                    Cell::Text(subject.to_owned()),
                    Cell::Text(field_str(award, &["status"]).to_owned()),
                    Cell::Text(value_display(award)),
                    Cell::Text(suppliers.join(", ")),
                ],
            });
        }

        for contract in array_at(rel, &["contracts"]) {
            let cid = field_str(contract, &["id"]);
            let award_ref = field_str(contract, &["awardID"]);
            if !award_ref.is_empty() && !award_ids.is_empty() && !award_ids.contains(award_ref) {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Contract references unknown awardID",
                    first_nonempty(&[cid, subject]),
                    format!(
                        "Contract references awardID `{award_ref}`, which is not declared in `awards[]`."
                    ),
                );
            }
            let c_amount = amount_at(contract);
            if let (Some(ta), Some(ca)) = (tender_amount, c_amount)
                && ta > 0.0
                && ca > ta * 1.2
            {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Contract value exceeds tender estimate by >20%",
                    first_nonempty(&[cid, subject]),
                    format!("Contract amount ({ca}) exceeds 120% of tender estimate ({ta})."),
                );
            }
            detail_entries.push(Entry {
                name: format!("Contract {}", first_nonempty(&[cid, "-"])),
                cells: vec![
                    Cell::Text(subject.to_owned()),
                    Cell::Text(field_str(contract, &["status"]).to_owned()),
                    Cell::Text(value_display(contract)),
                    Cell::Text(if award_ref.is_empty() {
                        String::new()
                    } else {
                        format!("award: {award_ref}")
                    }),
                ],
            });
        }

        let mut summary_notes = Vec::new();
        if !method.is_empty() {
            summary_notes.push(format!("method: {method}"));
        }
        if !tender_val_disp.is_empty() {
            summary_notes.push(format!("tender: {tender_val_disp}"));
        }
        if !date.is_empty() {
            summary_notes.push(format!("date: {date}"));
        }

        release_entries.push(Entry {
            name: first_nonempty(&[ocid, rel_id, "(missing-ocid)"]).to_owned(),
            cells: vec![
                Cell::Text(buyer_name.to_owned()),
                Cell::Text(tender_title.to_owned()),
                Cell::Text(str_at(tender, &["status"]).to_owned()),
                Cell::Text(summary_notes.join("; ")),
            ],
        });
    }

    Ok((release_entries, detail_entries, findings, entities))
}

pub(super) fn render_ocds(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let (root, src_lang) = value_with_lang(source)?;
    let (release_entries, detail_entries, findings, _) = analyze_ocds(&root)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "OCDS Procurement".into());

    let mut sections = Vec::new();
    let mut rsec = Section::new(
        "Releases",
        &["OCID", "Buyer", "Tender", "Status", "Details"],
        release_entries,
    );
    attach_entry_ids(&mut rsec, "reference");
    sections.push(rsec);
    push_section(
        &mut sections,
        "Awards & Contracts",
        &["Record", "OCID", "Status", "Value", "Party / Link"],
        detail_entries,
    );
    if let Some(sec) = findings_section("Audit Findings", "Subject", &findings) {
        sections.push(sec);
    }

    let rel_cnt = sections[0].entries.len().to_string();
    let det_cnt = sections
        .iter()
        .find(|s| s.title == "Awards & Contracts")
        .map_or(0, |s| s.entries.len())
        .to_string();
    let findings_summary = findings_summary_count(findings.len());
    let overview = [
        ("Releases", rel_cnt.as_str()),
        ("Awards/Contracts", det_cnt.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    Ok(spec_layout
        .view(&title, source, src_lang, "ocds")
        .render(&overview, &sections))
}

pub(super) fn summarize_ocds_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let (rels, dets, findings, _) = analyze_ocds(&root).ok()?;
    let mut out = format!(
        "[OCDS] {} releases, {} awards/contracts",
        rels.len(),
        dets.len()
    );
    for r in rels.iter().take(20) {
        let tender = match r.cells.get(1) {
            Some(Cell::Text(s)) => s.as_str(),
            _ => "",
        };
        let _ = write!(out, "\nRelease {}: {tender}", r.name);
    }
    for f in findings.iter().take(12) {
        let _ = write!(
            out,
            "\nFinding [{}]: {} ({})",
            f.severity.label(),
            f.title,
            f.subject
        );
    }
    Some(out)
}

pub(super) fn extract_ocds(source: &str) -> SpecBlockExtraction {
    match value_with_lang(source) {
        Ok((root, _)) => match analyze_ocds(&root) {
            Ok((_, _, findings, entities)) => {
                let title = Some("OCDS Procurement".to_owned());
                SpecBlockExtraction::ok(title, entities, findings_to_extract(&findings), root)
            }
            Err(err) => SpecBlockExtraction::from_error(err),
        },
        Err(err) => SpecBlockExtraction::from_error(err),
    }
}

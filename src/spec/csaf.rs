// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, fmt::Write as _};

use serde_json::Value;

use crate::{
    disclosure::{Layout, Section},
    util::truncate_single_line,
};

use super::{
    MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, array_at, attribute, findings_section,
    findings_summary_count, first_nonempty, format_digest_map, items, join_nonempty, nonempty_attr,
    push_finding, push_section, str_at, text_entry, value_with_lang,
};

const MAX_BRANCH_DEPTH: usize = 16;

const STATUS_BUCKETS: &[(&str, &str)] = &[
    ("known_affected", "affected"),
    ("fixed", "fixed"),
    ("known_not_affected", "not_affected"),
    ("under_investigation", "investigating"),
    ("first_affected", "first_affected"),
    ("first_fixed", "first_fixed"),
    ("last_affected", "last_affected"),
    ("recommended", "recommended"),
];

struct ProductInfo {
    id: String,
    name: String,
    category: String,
    identifiers: Vec<String>,
}

struct ParsedCsaf {
    title: String,
    category: String,
    tracking_id: String,
    overview_owned: Vec<(&'static str, String)>,
    sections: Vec<Section>,
    plain_lines: Vec<String>,
    findings: Vec<super::AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (root, src_lang) = value_with_lang(source)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let cve_filter = attribute(attrs, "cve").map(|s| s.trim().to_ascii_lowercase());
    let status_filter = attribute(attrs, "status").map(|s| s.trim().to_ascii_lowercase());
    if let Some(ref wanted) = status_filter
        && !STATUS_BUCKETS.iter().any(|(key, _)| key == wanted)
    {
        return Err(
            "expected status=known_affected, fixed, known_not_affected, under_investigation, first_affected, first_fixed, last_affected, or recommended"
                .into(),
        );
    }

    let parsed = parse_csaf(
        &root,
        cve_filter.as_deref().filter(|s| !s.is_empty()),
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
            "Vulnerabilities" => Some("vulnerability"),
            "Products" => Some("product"),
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
    let parsed = parse_csaf(&root, None, None, None).ok()?;
    let cat = if parsed.category.is_empty() {
        "advisory"
    } else {
        parsed.category.as_str()
    };
    let mut out = if parsed.tracking_id.is_empty() {
        format!("[CSAF 2.0 {cat}] {}", parsed.title)
    } else {
        format!("[CSAF 2.0 {cat}] {} ({})", parsed.title, parsed.tracking_id)
    };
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
    let parsed = match parse_csaf(&root, None, None, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let mut entities = Vec::new();
    for sec in &parsed.sections {
        let kind = match sec.title.as_str() {
            "Vulnerabilities" => Some("vulnerability"),
            "Products" => Some("product"),
            _ => None,
        };
        if let Some(kind) = kind {
            for entry in &sec.entries {
                if !entry.name.trim().is_empty() {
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
    let data = super::sections_to_json(&parsed.overview_owned, &parsed.sections);
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_csaf(
    root: &Value,
    cve_filter: Option<&str>,
    status_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedCsaf, String> {
    let doc = root
        .get("document")
        .filter(|v| v.is_object())
        .ok_or("expected an OASIS CSAF document with a document object")?;
    let csaf_version = str_at(doc, &["csaf_version"]);
    let category = str_at(doc, &["category"]);
    let tracking = &doc["tracking"];
    let tracking_id = str_at(tracking, &["id"]);
    if csaf_version.is_empty() && category.is_empty() && !tracking.is_object() {
        return Err(
            "expected an OASIS CSAF 2.0 document with csaf_version, category, or tracking".into(),
        );
    }

    let doc_title = str_at(doc, &["title"]);
    let title = title_override
        .unwrap_or_else(|| first_nonempty(&[doc_title, tracking_id, "CSAF Advisory"]))
        .to_owned();

    let tracking_status = str_at(tracking, &["status"]);
    let tracking_version = str_at(tracking, &["version"]);
    let release_date = str_at(tracking, &["current_release_date"]);
    let pub_name = str_at(doc, &["publisher", "name"]);
    let pub_cat = str_at(doc, &["publisher", "category"]);
    let publisher = join_nonempty(&[pub_name, pub_cat], " · ");
    let tlp = str_at(doc, &["distribution", "tlp", "label"]);
    let agg_severity = str_at(doc, &["aggregate_severity", "text"]);

    let mut findings = Vec::new();
    if csaf_version != "2.0" {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Unexpected CSAF version",
            "document.csaf_version",
            if csaf_version.is_empty() {
                "Missing csaf_version (expected \"2.0\")".to_owned()
            } else {
                format!("Found csaf_version \"{csaf_version}\" (expected \"2.0\")")
            },
        );
    }
    if tracking_id.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing tracking ID",
            "document.tracking.id",
            "Document omits document.tracking.id",
        );
    }
    if release_date.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing release date",
            "document.tracking.current_release_date",
            "Document omits current_release_date",
        );
    }
    if pub_name.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing publisher name",
            "document.publisher.name",
            "Document omits publisher.name",
        );
    }
    if tlp.eq_ignore_ascii_case("RED") || tlp.to_ascii_uppercase().starts_with("AMBER") {
        push_finding(
            &mut findings,
            Severity::Info,
            "Restricted TLP marking",
            "document.distribution.tlp.label",
            format!("Document carries TLP:{tlp} distribution restriction"),
        );
    }

    let mut products: BTreeMap<String, ProductInfo> = BTreeMap::new();
    if let Some(tree) = root.get("product_tree").filter(|v| v.is_object()) {
        collect_product_tree(tree, &mut products)?;
    }

    let vulns = array_at(root, &["vulnerabilities"]);
    if vulns.len() > MAX_SPEC_ROWS {
        return Err(format!(
            "CSAF document exceeds {MAX_SPEC_ROWS} vulnerabilities"
        ));
    }

    let mut vuln_entries = Vec::new();
    let mut plain_lines = Vec::new();
    let mut unknown_pids = BTreeMap::<String, String>::new();

    for vuln in vulns {
        let cve = str_at(vuln, &["cve"]);
        let vtitle = str_at(vuln, &["title"]);
        let ids: Vec<&str> = array_at(vuln, &["ids"])
            .iter()
            .filter_map(|id| {
                let text = str_at(id, &["text"]);
                (!text.is_empty()).then_some(text)
            })
            .collect();
        let primary_id = first_nonempty(&[
            cve,
            ids.first().copied().unwrap_or(""),
            vtitle,
            "Vulnerability",
        ]);
        let severity_cvss = extract_highest_cvss(vuln);
        let cwe = join_nonempty(
            &[str_at(vuln, &["cwe", "id"]), str_at(vuln, &["cwe", "name"])],
            " ",
        );

        let pstatus = &vuln["product_status"];
        let mut status_parts = Vec::new();
        let mut has_known_affected = false;
        let mut has_known_not_affected = false;

        for &(bucket, short_label) in STATUS_BUCKETS {
            let pids = array_at(pstatus, &[bucket]);
            if pids.is_empty() {
                continue;
            }
            if bucket == "known_affected" {
                has_known_affected = true;
            }
            if bucket == "known_not_affected" {
                has_known_not_affected = true;
            }
            let mut resolved_names = Vec::with_capacity(pids.len());
            for pid_val in pids {
                let Some(pid) = pid_val.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                if let Some(info) = products.get(pid) {
                    if info.name.is_empty() || info.name == pid {
                        resolved_names.push(pid.to_owned());
                    } else {
                        resolved_names.push(format!("{} ({pid})", info.name));
                    }
                } else {
                    unknown_pids
                        .entry(pid.to_owned())
                        .or_insert_with(|| primary_id.to_owned());
                    resolved_names.push(pid.to_owned());
                }
            }
            if !resolved_names.is_empty() {
                status_parts.push(format!("{short_label}: {}", resolved_names.join(", ")));
            }
        }

        let remediations = array_at(vuln, &["remediations"]);
        let flags = array_at(vuln, &["flags"]);
        let has_impact_threat = array_at(vuln, &["threats"])
            .iter()
            .any(|t| str_at(t, &["category"]).eq_ignore_ascii_case("impact"));

        if has_known_affected && remediations.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Affected vulnerability lacks remediation",
                primary_id,
                "Vulnerability lists known_affected products without remediation guidance",
            );
        }
        if category.eq_ignore_ascii_case("csaf_vex")
            && has_known_not_affected
            && flags.is_empty()
            && !has_impact_threat
        {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Missing VEX justification",
                primary_id,
                "CSAF VEX known_not_affected entry lacks flags or impact statement",
            );
        }

        if let Some(wanted_cve) = cve_filter {
            let matches_cve = cve.to_ascii_lowercase().contains(wanted_cve)
                || vtitle.to_ascii_lowercase().contains(wanted_cve)
                || ids
                    .iter()
                    .any(|id| id.to_ascii_lowercase().contains(wanted_cve));
            if !matches_cve {
                continue;
            }
        }
        if let Some(wanted_status) = status_filter
            && array_at(pstatus, &[wanted_status]).is_empty()
        {
            continue;
        }

        let mut action_parts = Vec::new();
        for flag in flags {
            let lbl = str_at(flag, &["label"]);
            if !lbl.is_empty() {
                action_parts.push(format!("flag:{lbl}"));
            }
        }
        for rem in remediations {
            let cat = str_at(rem, &["category"]);
            let det = truncate_single_line(str_at(rem, &["details"]), 120);
            let txt = join_nonempty(&[cat, &det], ": ");
            if !txt.is_empty() {
                action_parts.push(txt);
            }
        }
        let status_summary = status_parts.join("; ");
        let action_summary = action_parts.join("; ");

        plain_lines.push(format!(
            "{primary_id} [{}]: {}",
            first_nonempty(&[&severity_cvss, "unscored"]),
            first_nonempty(&[&status_summary, vtitle, &action_summary])
        ));
        vuln_entries.push(text_entry(
            primary_id,
            [severity_cvss, cwe, status_summary, action_summary],
        ));
    }

    for (pid, subj) in unknown_pids {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Unresolved product ID",
            pid.clone(),
            format!("{subj} references product_id `{pid}` missing from product_tree"),
        );
    }

    let product_entries: Vec<_> = products
        .values()
        .map(|info| {
            text_entry(
                &info.id,
                [
                    info.name.clone(),
                    info.category.clone(),
                    info.identifiers.join(", "),
                ],
            )
        })
        .collect();

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Vulnerabilities",
        &[
            "Vulnerability",
            "Severity / CVSS",
            "CWE",
            "Product Status",
            "Flags / Remediations",
        ],
        vuln_entries,
    );
    push_section(
        &mut sections,
        "Products",
        &["Product ID", "Name", "Category", "Identifiers"],
        product_entries,
    );
    if let Some(sec) = findings_section("Audit Findings", "Subject", &findings) {
        sections.push(sec);
    }

    let mut overview_owned = vec![
        ("Title", doc_title.to_owned()),
        ("Tracking ID", tracking_id.to_owned()),
        ("Category", category.to_owned()),
        ("CSAF Version", csaf_version.to_owned()),
        ("Status", tracking_status.to_owned()),
        ("Version", tracking_version.to_owned()),
        ("Publisher", publisher),
        ("Released", release_date.to_owned()),
    ];
    if !tlp.is_empty() {
        overview_owned.push(("TLP", tlp.to_owned()));
    }
    if !agg_severity.is_empty() {
        overview_owned.push(("Aggregate Severity", agg_severity.to_owned()));
    }
    overview_owned.push(("Vulnerabilities", vulns.len().to_string()));
    overview_owned.push(("Products", products.len().to_string()));
    overview_owned.push(("Audit Findings", findings_summary_count(findings.len())));

    Ok(ParsedCsaf {
        title,
        category: category.to_owned(),
        tracking_id: tracking_id.to_owned(),
        overview_owned,
        sections,
        plain_lines,
        findings,
    })
}

fn collect_product_tree(
    tree: &Value,
    products: &mut BTreeMap<String, ProductInfo>,
) -> Result<(), String> {
    for full in array_at(tree, &["full_product_names"]) {
        register_full_product(full, "", products)?;
    }
    for branch in array_at(tree, &["branches"]) {
        walk_branch(branch, "", 0, products)?;
    }
    for rel in array_at(tree, &["relationships"]) {
        if let Some(full) = rel.get("full_product_name").filter(|v| v.is_object()) {
            let rel_cat = str_at(rel, &["category"]);
            register_full_product(full, rel_cat, products)?;
        }
    }
    Ok(())
}

fn walk_branch(
    branch: &Value,
    parent_cat: &str,
    depth: usize,
    products: &mut BTreeMap<String, ProductInfo>,
) -> Result<(), String> {
    if depth >= MAX_BRANCH_DEPTH {
        return Err(format!(
            "CSAF product_tree branch nesting exceeds {MAX_BRANCH_DEPTH} levels"
        ));
    }
    let cat = first_nonempty(&[str_at(branch, &["category"]), parent_cat]);
    if let Some(full) = branch.get("product").filter(|v| v.is_object()) {
        register_full_product(full, cat, products)?;
    }
    for sub in array_at(branch, &["branches"]) {
        walk_branch(sub, cat, depth + 1, products)?;
    }
    Ok(())
}

fn register_full_product(
    full: &Value,
    category: &str,
    products: &mut BTreeMap<String, ProductInfo>,
) -> Result<(), String> {
    let pid = str_at(full, &["product_id"]);
    if pid.is_empty() {
        return Ok(());
    }
    if !products.contains_key(pid) && products.len() >= MAX_SPEC_ROWS {
        return Err(format!(
            "CSAF product_tree exceeds {MAX_SPEC_ROWS} products"
        ));
    }
    let name = str_at(full, &["name"]).to_owned();
    let helper = &full["product_identification_helper"];
    let mut identifiers = Vec::new();
    let purl = str_at(helper, &["purl"]);
    if !purl.is_empty() {
        identifiers.push(purl.to_owned());
    }
    let cpe = str_at(helper, &["cpe"]);
    if !cpe.is_empty() {
        identifiers.push(cpe.to_owned());
    }
    for hash_obj in array_at(helper, &["hashes"]) {
        let mut combined = serde_json::Map::new();
        for fh in array_at(hash_obj, &["file_hashes"]) {
            let alg = str_at(fh, &["algorithm"]);
            let val = str_at(fh, &["value"]);
            if !alg.is_empty() && !val.is_empty() {
                combined.insert(alg.to_owned(), Value::String(val.to_owned()));
            }
        }
        if !combined.is_empty() {
            identifiers.push(format_digest_map(&Value::Object(combined)));
        }
    }

    products.insert(
        pid.to_owned(),
        ProductInfo {
            id: pid.to_owned(),
            name,
            category: category.to_owned(),
            identifiers,
        },
    );
    Ok(())
}

fn extract_highest_cvss(vuln: &Value) -> String {
    let mut best: Option<(f64, String)> = None;
    for score in items(&vuln["scores"]) {
        for key in ["cvss_v4", "cvss_v3", "cvss_v2"] {
            let cvss = &score[key];
            if !cvss.is_object() {
                continue;
            }
            if let Some(num) = cvss["baseScore"].as_f64().filter(|n| n.is_finite()) {
                let sev = str_at(cvss, &["baseSeverity"]);
                let label = if sev.is_empty() {
                    format!("{num:.1}")
                } else {
                    format!("{num:.1} {sev}")
                };
                if best.as_ref().is_none_or(|(prev, _)| num > *prev) {
                    best = Some((num, label));
                }
            }
        }
    }
    best.map(|(_, label)| label).unwrap_or_default()
}

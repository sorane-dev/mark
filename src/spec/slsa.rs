// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};
use serde_json::Value;

use crate::{
    disclosure::{Layout, Section},
    util::truncate_single_line,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, array_at, entries,
    findings_section, findings_summary_count, first_nonempty, format_digest_map, items,
    nonempty_attr, push_finding, push_section, repr, str_at, text_entry, value_with_lang,
};

const MAX_DSSE_DECODED_BYTES: usize = 256 * 1024;
const MAX_DSSE_ENCODED_BYTES: usize = 384 * 1024;

#[derive(Clone, Copy)]
enum StatementForm {
    Direct,
    DsseEnvelope,
}

#[derive(Clone, Copy)]
enum PredicateKind {
    SlsaV1,
    SlsaV02,
    SlsaVsa,
    Generic,
}

impl PredicateKind {
    fn from_uri(uri: &str) -> Self {
        let lower = uri.to_ascii_lowercase();
        if lower.contains("slsa.dev/provenance/v1") {
            Self::SlsaV1
        } else if lower.contains("slsa.dev/provenance/v0.2")
            || lower.contains("slsa.dev/provenance/v0.1")
        {
            Self::SlsaV02
        } else if lower.contains("verification_summary") {
            Self::SlsaVsa
        } else {
            Self::Generic
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::SlsaV1 => "SLSA Provenance v1",
            Self::SlsaV02 => "SLSA Provenance v0.2",
            Self::SlsaVsa => "SLSA Verification Summary",
            Self::Generic => "in-toto Attestation",
        }
    }
}

struct ParsedSlsa {
    title: String,
    predicate_label: &'static str,
    builder_id: String,
    overview_owned: Vec<(&'static str, String)>,
    sections: Vec<Section>,
    plain_lines: Vec<String>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (root, src_lang) = value_with_lang(source)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let parsed = parse_slsa(&root, nonempty_attr(attrs, "title").as_deref())?;

    let view = spec_layout.view(&parsed.title, source, src_lang, src_lang);
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = parsed.sections;
    for sec in &mut sections {
        if sec.title == "Subjects" {
            super::attach_entry_ids(sec, "artifact");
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
    let parsed = parse_slsa(&root, None).ok()?;
    let mut out = if parsed.builder_id.is_empty() {
        format!("[SLSA / in-toto] {}", parsed.predicate_label)
    } else {
        format!(
            "[SLSA / in-toto] {} ({})",
            parsed.predicate_label, parsed.builder_id
        )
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
    let parsed = match parse_slsa(&root, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let mut entities = Vec::new();
    for sec in &parsed.sections {
        if sec.title == "Subjects" {
            for entry in &sec.entries {
                if !entry.name.trim().is_empty() {
                    entities.push(crate::analysis::spec_extract::ExtractedEntity {
                        kind: "artifact".into(),
                        id: entry.name.clone(),
                        anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                            "artifact",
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

fn parse_slsa(root: &Value, title_override: Option<&str>) -> Result<ParsedSlsa, String> {
    let (form, stmt_owned, dsse_sigs) = unwrap_statement(root)?;
    let stmt = stmt_owned.as_ref().unwrap_or(root);

    let stmt_type = str_at(stmt, &["_type"]);
    let predicate_type = str_at(stmt, &["predicateType"]);
    let has_subject = stmt.get("subject").is_some_and(Value::is_array);
    if !stmt_type.contains("in-toto.io/Statement") && (predicate_type.is_empty() || !has_subject) {
        return Err(
            "expected an in-toto Statement (_type / predicateType / subject) or DSSE Envelope"
                .into(),
        );
    }

    let pred_kind = PredicateKind::from_uri(predicate_type);
    let subjects = array_at(stmt, &["subject"]);
    if subjects.len() > MAX_SPEC_ROWS {
        return Err(format!(
            "in-toto Statement exceeds {MAX_SPEC_ROWS} subjects"
        ));
    }

    let mut findings = Vec::new();
    let mut plain_lines = Vec::new();

    if subjects.is_empty() {
        push_finding(
            &mut findings,
            Severity::High,
            "Missing subjects",
            "statement.subject",
            "Statement contains zero subjects",
        );
    }

    let mut subject_entries = Vec::with_capacity(subjects.len());
    for subj in subjects {
        let name = first_nonempty(&[str_at(subj, &["name"]), "(unnamed)"]);
        let digest_map = &subj["digest"];
        let digests = format_digest_map(digest_map);
        check_subject_digest(name, digest_map, &mut findings);
        let annotations = format_scalar_map(&subj["annotations"]);
        plain_lines.push(format!("Subject {name}: {digests}"));
        subject_entries.push(text_entry(name, [digests, annotations]));
    }

    let predicate = &stmt["predicate"];
    let mut builder_id = String::new();
    let mut build_type = String::new();
    let mut invocation_id = String::new();
    let mut started_on = String::new();
    let mut finished_on = String::new();
    let mut dep_entries = Vec::new();
    let mut detail_entries = Vec::new();
    let mut dep_count = 0usize;

    match pred_kind {
        PredicateKind::SlsaV1 => {
            build_type = str_at(predicate, &["buildDefinition", "buildType"]).to_owned();
            builder_id = str_at(predicate, &["runDetails", "builder", "id"]).to_owned();
            invocation_id =
                str_at(predicate, &["runDetails", "metadata", "invocationId"]).to_owned();
            started_on = str_at(predicate, &["runDetails", "metadata", "startedOn"]).to_owned();
            finished_on = str_at(predicate, &["runDetails", "metadata", "finishedOn"]).to_owned();

            let deps = array_at(predicate, &["buildDefinition", "resolvedDependencies"]);
            if deps.len() > MAX_SPEC_ROWS {
                return Err(format!(
                    "SLSA provenance exceeds {MAX_SPEC_ROWS} resolvedDependencies"
                ));
            }
            dep_count = deps.len();
            for dep in deps {
                let uri = first_nonempty(&[
                    str_at(dep, &["uri"]),
                    str_at(dep, &["name"]),
                    "(dependency)",
                ]);
                let digests = format_digest_map(&dep["digest"]);
                if digests.is_empty() {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Unpinned dependency",
                        uri,
                        "resolvedDependency omits digest",
                    );
                }
                let media_type = str_at(dep, &["mediaType"]).to_owned();
                plain_lines.push(format!("Dependency {uri}: {digests}"));
                dep_entries.push(text_entry(uri, [digests, media_type]));
            }
            push_prefixed_kv(
                &mut detail_entries,
                "externalParameters",
                &predicate["buildDefinition"]["externalParameters"],
            );
            push_prefixed_kv(
                &mut detail_entries,
                "internalParameters",
                &predicate["buildDefinition"]["internalParameters"],
            );
            for (idx, bp) in array_at(predicate, &["runDetails", "byproducts"])
                .iter()
                .take(32)
                .enumerate()
            {
                let lbl = first_nonempty(&[str_at(bp, &["name"]), str_at(bp, &["uri"])]);
                let digests = format_digest_map(&bp["digest"]);
                detail_entries.push(text_entry(
                    format!("byproduct[{idx}]"),
                    [format!("{lbl} {digests}").trim().to_owned()],
                ));
            }
            audit_provenance_fields(
                &builder_id,
                &build_type,
                &invocation_id,
                &started_on,
                &finished_on,
                &mut findings,
            );
        }
        PredicateKind::SlsaV02 => {
            build_type = str_at(predicate, &["buildType"]).to_owned();
            builder_id = str_at(predicate, &["builder", "id"]).to_owned();
            invocation_id = str_at(predicate, &["metadata", "buildInvocationId"]).to_owned();
            started_on = str_at(predicate, &["metadata", "buildStartedOn"]).to_owned();
            finished_on = str_at(predicate, &["metadata", "buildFinishedOn"]).to_owned();

            let mats = array_at(predicate, &["materials"]);
            if mats.len() > MAX_SPEC_ROWS {
                return Err(format!("SLSA provenance exceeds {MAX_SPEC_ROWS} materials"));
            }
            dep_count = mats.len();
            for mat in mats {
                let uri = first_nonempty(&[str_at(mat, &["uri"]), "(material)"]);
                let digests = format_digest_map(&mat["digest"]);
                if digests.is_empty() {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Unpinned material",
                        uri,
                        "material omits digest",
                    );
                }
                plain_lines.push(format!("Material {uri}: {digests}"));
                dep_entries.push(text_entry(uri, [digests, String::new()]));
            }
            push_prefixed_kv(
                &mut detail_entries,
                "invocation.configSource",
                &predicate["invocation"]["configSource"],
            );
            push_prefixed_kv(
                &mut detail_entries,
                "invocation.parameters",
                &predicate["invocation"]["parameters"],
            );
            audit_provenance_fields(
                &builder_id,
                &build_type,
                &invocation_id,
                &started_on,
                &finished_on,
                &mut findings,
            );
        }
        PredicateKind::SlsaVsa => {
            builder_id = str_at(predicate, &["verifier", "id"]).to_owned();
            let result = str_at(predicate, &["verificationResult"]);
            let levels = items(&predicate["verifiedLevels"])
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            let time_verified = str_at(predicate, &["timeVerified"]);
            for (k, v) in [
                ("verificationResult", result),
                ("verifiedLevels", levels.as_str()),
                ("timeVerified", time_verified),
                ("policy.uri", str_at(predicate, &["policy", "uri"])),
                ("resourceUri", str_at(predicate, &["resourceUri"])),
            ] {
                if !v.is_empty() {
                    detail_entries.push(text_entry(k, [v.to_owned()]));
                }
            }
            if result.eq_ignore_ascii_case("FAILED") {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Verification failed",
                    first_nonempty(&[&builder_id, "verifier"]),
                    "SLSA VSA verificationResult is FAILED",
                );
            }
        }
        PredicateKind::Generic => {
            push_prefixed_kv(&mut detail_entries, "predicate", predicate);
        }
    }

    let mut sig_entries = Vec::new();
    let sig_count = if matches!(form, StatementForm::DsseEnvelope) {
        if dsse_sigs.is_empty() {
            push_finding(
                &mut findings,
                Severity::High,
                "Unsigned DSSE envelope",
                "envelope.signatures",
                "DSSE envelope contains zero signatures",
            );
        }
        for (idx, sig) in dsse_sigs.iter().enumerate() {
            let fallback_id = format!("sig#{idx}");
            let keyid = first_nonempty(&[str_at(sig, &["keyid"]), &fallback_id]).to_owned();
            let raw_sig = str_at(sig, &["sig"]);
            let status = if raw_sig.is_empty() {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Empty DSSE signature",
                    &keyid,
                    "Signature entry omits sig payload",
                );
                "missing"
            } else {
                "present"
            };
            let masked = if raw_sig.chars().count() > 16 {
                let mut prefix: String = raw_sig.chars().take(12).collect();
                prefix.push('…');
                prefix
            } else {
                raw_sig.to_owned()
            };
            sig_entries.push(text_entry(keyid, [masked, status.to_owned()]));
        }
        Some(dsse_sigs.len())
    } else {
        None
    };

    let format_label = match (form, stmt_type.contains("/v1")) {
        (StatementForm::Direct, true) => "in-toto Statement v1",
        (StatementForm::Direct, false) => "in-toto Statement",
        (StatementForm::DsseEnvelope, true) => "DSSE Envelope (in-toto Statement v1)",
        (StatementForm::DsseEnvelope, false) => "DSSE Envelope (in-toto Statement)",
    };

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Subjects",
        &["Subject", "Digest", "Annotations"],
        subject_entries,
    );
    push_section(
        &mut sections,
        if matches!(pred_kind, PredicateKind::SlsaV02) {
            "Materials"
        } else {
            "Dependencies"
        },
        &["URI / Name", "Digest", "Media Type"],
        dep_entries,
    );
    push_section(
        &mut sections,
        "Build Details",
        &["Key", "Value"],
        detail_entries,
    );
    if matches!(form, StatementForm::DsseEnvelope) {
        push_section(
            &mut sections,
            "DSSE Signatures",
            &["Key ID", "Signature", "Status"],
            sig_entries,
        );
    }
    if let Some(sec) = findings_section("Audit Findings", "Subject", &findings) {
        sections.push(sec);
    }

    let pred_display = if predicate_type.is_empty() {
        pred_kind.label().to_owned()
    } else {
        format!("{} ({predicate_type})", pred_kind.label())
    };
    let builder_label = if matches!(pred_kind, PredicateKind::SlsaVsa) {
        "Verifier ID"
    } else {
        "Builder ID"
    };

    let mut overview_owned = vec![
        ("Format", format_label.to_owned()),
        ("Predicate", pred_display),
        (builder_label, builder_id.clone()),
        ("Build Type", build_type),
        ("Invocation ID", invocation_id),
        ("Started", started_on),
        ("Finished", finished_on),
        ("Subjects", subjects.len().to_string()),
        ("Dependencies", dep_count.to_string()),
    ];
    if let Some(count) = sig_count {
        overview_owned.push(("Signatures", count.to_string()));
    }
    overview_owned.push(("Audit Findings", findings_summary_count(findings.len())));

    let title = title_override
        .unwrap_or_else(|| pred_kind.label())
        .to_owned();

    Ok(ParsedSlsa {
        title,
        predicate_label: pred_kind.label(),
        builder_id,
        overview_owned,
        sections,
        plain_lines,
        findings,
    })
}

fn unwrap_statement(root: &Value) -> Result<(StatementForm, Option<Value>, &[Value]), String> {
    if let Some(payload_b64) = root.get("payload").and_then(Value::as_str)
        && root.get("payloadType").is_some()
    {
        let cleaned: String = payload_b64.chars().filter(|c| !c.is_whitespace()).collect();
        if cleaned.is_empty() {
            return Err("DSSE envelope payload is empty".into());
        }
        if cleaned.len() > MAX_DSSE_ENCODED_BYTES {
            return Err("DSSE envelope payload exceeds size limit".into());
        }
        let decoded =
            decode_base64_flex(&cleaned).ok_or("invalid base64 in DSSE envelope payload")?;
        if decoded.len() > MAX_DSSE_DECODED_BYTES {
            return Err("decoded DSSE payload exceeds 256 KiB limit".into());
        }
        let sigs = array_at(root, &["signatures"]);
        if sigs.len() > MAX_SPEC_ROWS {
            return Err(format!("DSSE envelope exceeds {MAX_SPEC_ROWS} signatures"));
        }
        let stmt: Value = serde_json::from_slice(&decoded)
            .map_err(|err| format!("invalid JSON inside DSSE payload: {err}"))?;
        return Ok((StatementForm::DsseEnvelope, Some(stmt), sigs));
    }
    Ok((StatementForm::Direct, None, &[]))
}

fn decode_base64_flex(encoded: &str) -> Option<Vec<u8>> {
    STANDARD
        .decode(encoded)
        .or_else(|_| URL_SAFE.decode(encoded))
        .or_else(|_| STANDARD_NO_PAD.decode(encoded))
        .or_else(|_| URL_SAFE_NO_PAD.decode(encoded))
        .ok()
}

fn check_subject_digest(subject: &str, digest_val: &Value, findings: &mut Vec<AuditFinding>) {
    let Some(obj) = digest_val.as_object() else {
        push_finding(
            findings,
            Severity::High,
            "Missing subject digest",
            subject,
            "Subject omits cryptographic digest map",
        );
        return;
    };
    let non_empty: Vec<(&str, &str)> = obj
        .iter()
        .filter_map(|(k, v)| {
            let val = v.as_str().map(str::trim).filter(|s| !s.is_empty())?;
            Some((k.trim(), val))
        })
        .collect();
    if non_empty.is_empty() {
        push_finding(
            findings,
            Severity::High,
            "Missing subject digest",
            subject,
            "Subject digest map contains no algorithms",
        );
        return;
    }
    let has_strong = non_empty.iter().any(|(alg, _)| {
        let lower = alg.to_ascii_lowercase();
        matches!(
            lower.as_str(),
            "sha256"
                | "sha384"
                | "sha512"
                | "sha3_256"
                | "sha3_512"
                | "blake2b"
                | "blake3"
                | "dirhash"
        )
    });
    if !has_strong {
        push_finding(
            findings,
            Severity::High,
            "Weak digest algorithm",
            subject,
            "Subject relies exclusively on weak digests (e.g. md5/sha1) without sha256+",
        );
    }
}

fn audit_provenance_fields(
    builder_id: &str,
    build_type: &str,
    invocation_id: &str,
    started_on: &str,
    finished_on: &str,
    findings: &mut Vec<AuditFinding>,
) {
    if builder_id.is_empty() {
        push_finding(
            findings,
            Severity::High,
            "Missing builder ID",
            "builder.id",
            "SLSA provenance omits builder.id",
        );
    }
    if build_type.is_empty() {
        push_finding(
            findings,
            Severity::Medium,
            "Missing build type",
            "buildType",
            "SLSA provenance omits buildType",
        );
    }
    if invocation_id.is_empty() || started_on.is_empty() || finished_on.is_empty() {
        push_finding(
            findings,
            Severity::Info,
            "Incomplete build metadata",
            "metadata",
            "Provenance omits invocationId, startedOn, or finishedOn timestamp",
        );
    }
}

fn format_scalar_map(val: &Value) -> String {
    entries(val)
        .filter_map(|(k, v)| {
            let text = repr(v);
            (!text.trim().is_empty()).then(|| format!("{k}={}", truncate_single_line(&text, 80)))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn push_prefixed_kv(out: &mut Vec<crate::disclosure::Entry>, prefix: &str, val: &Value) {
    for (k, v) in entries(val).take(32) {
        let key = format!("{prefix}.{k}");
        let rendered = match v {
            Value::Object(_) | Value::Array(_) => truncate_single_line(&v.to_string(), 160),
            _ => truncate_single_line(&repr(v), 160),
        };
        if !rendered.is_empty() {
            out.push(text_entry(key, [rendered]));
        }
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use serde_json::Value;

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, findings_to_extract, nonempty_attr, push_finding, push_section, repr,
    value_with_lang,
};

struct ParsedIamPolicy {
    version: String,
    policy_id: String,
    statement_count: usize,
    allow_count: usize,
    deny_count: usize,
    statement_entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let effect_filter = attribute(attrs, "effect");
    let action_filter = attribute(attrs, "action");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "AWS IAM Policy".into());

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_iam_policy(&data, effect_filter.as_deref(), action_filter.as_deref())?;
    let view = spec_layout.view(&title, source, source_lang, "aws-iam");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Statements",
        &[
            "Sid",
            "Effect",
            "Principal",
            "Actions",
            "Resources",
            "Conditions",
        ],
        parsed.statement_entries,
    );
    if let Some(sec) = findings_section(
        "Static least-privilege audits",
        "Statement",
        &parsed.findings,
    ) {
        sections.push(sec);
    }

    let stmt_str = parsed.statement_count.to_string();
    let counts = format!("{} Allow / {} Deny", parsed.allow_count, parsed.deny_count);
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = Vec::new();
    if !parsed.version.is_empty() {
        overview.push(("Version", parsed.version.as_str()));
    }
    if !parsed.policy_id.is_empty() {
        overview.push(("Id", parsed.policy_id.as_str()));
    }
    overview.push(("Statements", stmt_str.as_str()));
    overview.push(("Effects", counts.as_str()));
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_iam_policy(&data, None, None) else {
        return SpecBlockExtraction::default();
    };
    let refs = parsed
        .statement_entries
        .iter()
        .map(|e| e.name.clone())
        .collect();
    SpecBlockExtraction {
        title: Some("AWS IAM Policy".into()),
        entities: vec![ExtractedEntity {
            kind: "iam-policy".into(),
            id: if parsed.policy_id.is_empty() {
                "aws-iam-policy".into()
            } else {
                parsed.policy_id.clone()
            },
            anchor: None,
            label: Some(format!(
                "{} statements ({} Allow / {} Deny)",
                parsed.statement_count, parsed.allow_count, parsed.deny_count
            )),
            references: refs,
        }],
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_iam_policy(
    data: &Value,
    effect_filter: Option<&str>,
    action_filter: Option<&str>,
) -> Result<ParsedIamPolicy, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected an AWS IAM policy JSON/YAML object".to_owned())?;
    let mut findings = Vec::new();

    let version = obj
        .get("Version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let policy_id = obj
        .get("Id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    if version.is_empty() {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing policy Version",
            "Version",
            "IAM policy should specify 'Version': '2012-10-17'",
        );
    } else if version != "2012-10-17" {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Legacy IAM policy Version",
            "Version",
            format!("Policy Version is '{version}' (recommended: '2012-10-17')"),
        );
    }

    let stmts: Vec<&Value> = match obj.get("Statement") {
        Some(Value::Array(arr)) => arr.iter().collect(),
        Some(single @ Value::Object(_)) => vec![single],
        _ => return Err("expected 'Statement' object or array in AWS IAM policy".into()),
    };
    if stmts.is_empty() {
        return Err("AWS IAM policy Statement list is empty".into());
    }
    if stmts.len() > MAX_SPEC_ROWS {
        return Err("AWS IAM policy exceeds 1024 statements".into());
    }

    let mut seen_sids = HashSet::new();
    let mut statement_entries = Vec::new();
    let mut allow_count = 0usize;
    let mut deny_count = 0usize;

    for (idx, stmt_val) in stmts.iter().enumerate() {
        let Some(stmt) = stmt_val.as_object() else {
            return Err(format!("Statement #{} must be an object", idx + 1));
        };
        let sid_raw = stmt.get("Sid").and_then(Value::as_str).unwrap_or("").trim();
        let sid = if sid_raw.is_empty() {
            format!("Statement #{}", idx + 1)
        } else {
            if !seen_sids.insert(sid_raw.to_owned()) {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "Duplicate Statement Sid",
                    sid_raw,
                    format!("Sid '{sid_raw}' is used by multiple statements"),
                );
            }
            sid_raw.to_owned()
        };

        let effect = stmt
            .get("Effect")
            .and_then(Value::as_str)
            .unwrap_or("(missing)")
            .to_owned();
        let is_allow = effect.eq_ignore_ascii_case("Allow");
        if is_allow {
            allow_count += 1;
        } else if effect.eq_ignore_ascii_case("Deny") {
            deny_count += 1;
        } else {
            push_finding(
                &mut findings,
                Severity::High,
                "Invalid Effect value",
                &sid,
                format!("Statement Effect must be 'Allow' or 'Deny', found '{effect}'"),
            );
        }

        let has_not_action = stmt.contains_key("NotAction");
        let has_not_resource = stmt.contains_key("NotResource");
        let actions = collect_str_list(stmt.get("Action").or_else(|| stmt.get("NotAction")));
        let resources = collect_str_list(stmt.get("Resource").or_else(|| stmt.get("NotResource")));
        let has_condition = stmt
            .get("Condition")
            .and_then(Value::as_object)
            .is_some_and(|c| !c.is_empty());

        let principal_text = if let Some(p) = stmt.get("Principal") {
            repr(p)
        } else if let Some(np) = stmt.get("NotPrincipal") {
            format!("NOT {}", repr(np))
        } else {
            "—".into()
        };
        let is_public_principal = stmt.get("Principal").is_some_and(is_wildcard_principal);

        if is_allow {
            let has_star_action = actions.iter().any(|a| a == "*");
            let has_star_resource = resources.iter().any(|r| r == "*");

            if has_star_action && has_star_resource {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Full administrator wildcard (Allow * on *)",
                    &sid,
                    "Statement allows all actions ('*') on all resources ('*')",
                );
            } else {
                if has_star_action {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Wildcard Action (*)",
                        &sid,
                        "Statement grants Action: '*'",
                    );
                } else {
                    for act in &actions {
                        if act.ends_with(":*")
                            && matches!(
                                act.to_ascii_lowercase().as_str(),
                                "iam:*" | "sts:*" | "kms:*" | "organizations:*" | "s3:*"
                            )
                        {
                            push_finding(
                                &mut findings,
                                Severity::Medium,
                                "Broad privileged service wildcard",
                                &sid,
                                format!("Statement grants broad service wildcard '{act}'"),
                            );
                        }
                    }
                }
                if has_star_resource && !has_condition {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Unconditioned wildcard Resource (*)",
                        &sid,
                        "Statement allows actions on Resource: '*' without any Condition restriction",
                    );
                }
            }
            if is_public_principal && !has_condition {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Public wildcard Principal without Condition",
                    &sid,
                    "Statement grants Allow to Principal '*' without a Condition guard",
                );
            }
            if has_not_action {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Allow with NotAction",
                    &sid,
                    "Combining Effect: Allow with NotAction implicitly grants every unlisted AWS action",
                );
            }
            if has_not_resource {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Allow with NotResource",
                    &sid,
                    "Combining Effect: Allow with NotResource implicitly grants access to all unlisted resources",
                );
            }
        }

        if let Some(ef) = effect_filter
            && !effect.eq_ignore_ascii_case(ef)
        {
            continue;
        }
        if let Some(af) = action_filter {
            let afl = af.to_ascii_lowercase();
            if !actions
                .iter()
                .any(|a| a.to_ascii_lowercase().contains(&afl))
            {
                continue;
            }
        }

        let action_label = if has_not_action {
            format!("NOT [{}]", actions.join(", "))
        } else if actions.is_empty() {
            "—".into()
        } else {
            actions.join(", ")
        };
        let resource_label = if has_not_resource {
            format!("NOT [{}]", resources.join(", "))
        } else if resources.is_empty() {
            "—".into()
        } else {
            resources.join(", ")
        };
        let cond_label = stmt
            .get("Condition")
            .map(repr)
            .unwrap_or_else(|| "—".into());

        statement_entries.push(Entry {
            name: sid,
            cells: vec![
                Cell::Text(effect),
                Cell::Text(principal_text),
                Cell::Text(action_label),
                Cell::Text(resource_label),
                Cell::Text(cond_label),
            ],
        });
    }

    Ok(ParsedIamPolicy {
        version,
        policy_id,
        statement_count: stmts.len(),
        allow_count,
        deny_count,
        statement_entries,
        findings,
    })
}

fn collect_str_list(val: Option<&Value>) -> Vec<String> {
    match val {
        Some(Value::String(s)) => vec![s.trim().to_owned()],
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_owned())
            .collect(),
        _ => Vec::new(),
    }
}

fn is_wildcard_principal(val: &Value) -> bool {
    match val {
        Value::String(s) => s.trim() == "*",
        Value::Object(map) => map.values().any(is_wildcard_principal),
        Value::Array(arr) => arr.iter().any(is_wildcard_principal),
        _ => false,
    }
}

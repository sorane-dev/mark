// SPDX-License-Identifier: MIT OR Apache-2.0

use serde::Serialize;
use serde_json::Value;

use crate::MetadataError;
use crate::analysis::spec_extract::ExtractedFinding;
use crate::disclosure::{Cell, Entry, Section};
use crate::fence::{attribute, nonempty_attr};
use crate::metadata::parse_yaml;

use super::super::{repr, table};
use super::feel::{
    Domain, FeelValue, NumSet, UnaryTest, eval_unary_test, feel_values_equal, json_to_feel_value,
    parse_feel_value, parse_unary_test,
};
use super::{ParsedDecisionTable, ParsedDecisionTestCase, parse_decision_table, parse_dmn_tables};

/// Schema identifier emitted by [`verify_decision_tables`].
pub const DECISION_VERIFY_SCHEMA_VERSION: &str = "sorane-mark/decision-verify/v1";

/// Execution result of a single inline or linked decision-table test case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionTestResult {
    pub case_id: String,
    pub source: String,
    pub passed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub matched_rules: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actual: Option<Vec<String>>,
    pub expected: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Verification report for one decision table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionTableVerification {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub title: String,
    pub hit_policy: String,
    pub rule_count: usize,
    pub findings: Vec<ExtractedFinding>,
    pub test_results: Vec<DecisionTestResult>,
    pub tests_passed: usize,
    pub tests_failed: usize,
    pub ok: bool,
}

/// Aggregate decision-table verification report for a Markdown document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecisionVerificationReport {
    pub schema_version: &'static str,
    pub tables: Vec<DecisionTableVerification>,
    pub total_tables: usize,
    pub total_tests: usize,
    pub tests_passed: usize,
    pub tests_failed: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub ok: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CollectAgg {
    List,
    Sum,
    Min,
    Max,
    Count,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HitPolicy {
    Unique,
    First,
    Any,
    Priority,
    RuleOrder,
    Collect(CollectAgg),
}

fn parse_hit_policy(raw: &str) -> HitPolicy {
    let norm = raw
        .trim()
        .to_ascii_uppercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match norm.as_str() {
        "" | "UNIQUE" | "U" => HitPolicy::Unique,
        "FIRST" | "F" => HitPolicy::First,
        "ANY" | "A" => HitPolicy::Any,
        "PRIORITY" | "P" | "OUTPUT ORDER" | "O" => HitPolicy::Priority,
        "RULE ORDER" | "R" => HitPolicy::RuleOrder,
        "COLLECT" | "C" => HitPolicy::Collect(CollectAgg::List),
        "C+" | "COLLECT+" | "COLLECT +" => HitPolicy::Collect(CollectAgg::Sum),
        "C<" | "COLLECT<" | "COLLECT <" => HitPolicy::Collect(CollectAgg::Min),
        "C>" | "COLLECT>" | "COLLECT >" => HitPolicy::Collect(CollectAgg::Max),
        "C#" | "COLLECT#" | "COLLECT #" => HitPolicy::Collect(CollectAgg::Count),
        _ => HitPolicy::Unique,
    }
}

fn rule_label(tbl: &ParsedDecisionTable, idx: usize) -> String {
    tbl.rules[idx]
        .id
        .clone()
        .unwrap_or_else(|| format!("Rule {}", idx + 1))
}

fn rule_outputs_equal(a: &[String], b: &[String]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| feel_values_equal(&parse_feel_value(x), &parse_feel_value(y)))
}

pub(super) fn verify_parsed_table(
    tbl: &ParsedDecisionTable,
    external_cases: &[ParsedDecisionTestCase],
) -> DecisionTableVerification {
    let hp = parse_hit_policy(&tbl.hit_policy);
    let col_count = tbl.inputs.len();
    let parsed_rules: Vec<Vec<(UnaryTest, Domain)>> = tbl
        .rules
        .iter()
        .map(|rule| {
            rule.when
                .iter()
                .map(|cell| {
                    let test = parse_unary_test(cell);
                    let dom = Domain::from_test(&test);
                    (test, dom)
                })
                .collect()
        })
        .collect();

    let mut findings = Vec::new();
    let n = tbl.rules.len();

    for i in 0..n {
        for j in (i + 1)..n {
            let same_conds =
                (0..col_count).all(|c| parsed_rules[i][c].1.equivalent(&parsed_rules[j][c].1));
            let i_subsumes_j =
                (0..col_count).all(|c| parsed_rules[i][c].1.subsumes(&parsed_rules[j][c].1));
            let overlaps =
                (0..col_count).all(|c| parsed_rules[i][c].1.overlaps(&parsed_rules[j][c].1));
            let same_outputs = rule_outputs_equal(&tbl.rules[i].then, &tbl.rules[j].then);
            let li = rule_label(tbl, i);
            let lj = rule_label(tbl, j);

            if same_conds {
                if !same_outputs
                    && matches!(
                        hp,
                        HitPolicy::Unique | HitPolicy::Any | HitPolicy::First | HitPolicy::Priority
                    )
                {
                    findings.push(ExtractedFinding {
                        severity: "error".into(),
                        title: "Duplicate rule with conflicting outputs".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!(
                            "{li} and {lj} have identical conditions but different outputs ([{}] vs [{}])",
                            tbl.rules[i].then.join(", "),
                            tbl.rules[j].then.join(", ")
                        ),
                    });
                } else {
                    findings.push(ExtractedFinding {
                        severity: "warning".into(),
                        title: "Duplicate rule".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!("{lj} duplicates the conditions of {li}"),
                    });
                }
            } else if matches!(hp, HitPolicy::Unique | HitPolicy::First) && i_subsumes_j {
                if matches!(hp, HitPolicy::Unique) {
                    findings.push(ExtractedFinding {
                        severity: "error".into(),
                        title: "Overlapping rule subsumed by earlier rule".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!("{li} subsumes {lj}, violating UNIQUE hit policy"),
                    });
                } else {
                    findings.push(ExtractedFinding {
                        severity: "warning".into(),
                        title: "Unreachable rule shadowed by earlier rule".into(),
                        subject: lj.clone(),
                        detail: format!(
                            "{lj} is subsumed by earlier rule {li} under FIRST hit policy and can never match"
                        ),
                    });
                }
            } else if overlaps {
                if matches!(hp, HitPolicy::Unique) {
                    findings.push(ExtractedFinding {
                        severity: "error".into(),
                        title: "Overlapping rules in UNIQUE table".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!(
                            "{li} ([{}]) and {lj} ([{}]) overlap under UNIQUE hit policy",
                            tbl.rules[i].when.join(", "),
                            tbl.rules[j].when.join(", ")
                        ),
                    });
                } else if matches!(hp, HitPolicy::Any) && !same_outputs {
                    findings.push(ExtractedFinding {
                        severity: "error".into(),
                        title: "Overlapping rules with conflicting outputs in ANY table".into(),
                        subject: format!("{li} / {lj}"),
                        detail: format!(
                            "{li} and {lj} overlap with conflicting outputs ([{}] vs [{}])",
                            tbl.rules[i].then.join(", "),
                            tbl.rules[j].then.join(", ")
                        ),
                    });
                }
            }
        }
    }

    if col_count == 1 && n >= 2 && (0..n).all(|i| parsed_rules[i][0].1.is_purely_numeric()) {
        let mut covered = NumSet::empty();
        for row in &parsed_rules {
            covered = covered.union(&row[0].1.nums);
        }
        for gap in covered.interior_gaps() {
            findings.push(ExtractedFinding {
                severity: "warning".into(),
                title: "Uncovered numeric range gap".into(),
                subject: tbl.inputs[0].clone(),
                detail: format!("Values in {gap} do not match any rule"),
            });
        }
    }

    let mut test_results = Vec::with_capacity(tbl.test_cases.len() + external_cases.len());
    for tc in tbl.test_cases.iter().chain(external_cases.iter()) {
        test_results.push(run_decision_test_case(tbl, &parsed_rules, hp, tc));
    }
    let tests_passed = test_results.iter().filter(|r| r.passed).count();
    let tests_failed = test_results.len() - tests_passed;
    let has_error = findings.iter().any(|f| f.severity == "error");

    DecisionTableVerification {
        id: tbl.id.clone(),
        title: tbl.title.clone(),
        hit_policy: tbl.hit_policy.clone(),
        rule_count: n,
        findings,
        test_results,
        tests_passed,
        tests_failed,
        ok: !has_error && tests_failed == 0,
    }
}

fn normalize_test_inputs(raw: Option<&Value>, cols: &[String]) -> Result<Vec<FeelValue>, String> {
    let Some(val) = raw else {
        return Err("missing test case inputs".to_owned());
    };
    match val {
        Value::Array(arr) => {
            if arr.len() != cols.len() {
                return Err(format!("expected {} inputs, got {}", cols.len(), arr.len()));
            }
            Ok(arr.iter().map(json_to_feel_value).collect())
        }
        Value::Object(map) => {
            let mut out = Vec::with_capacity(cols.len());
            for col in cols {
                let Some(v) = map.get(col) else {
                    return Err(format!("missing input column `{col}`"));
                };
                out.push(json_to_feel_value(v));
            }
            Ok(out)
        }
        scalar if cols.len() == 1 => Ok(vec![json_to_feel_value(scalar)]),
        _ => Err(format!("expected {} inputs", cols.len())),
    }
}

fn expected_display(raw: Option<&Value>, cols: &[String]) -> Vec<String> {
    let Some(val) = raw else {
        return Vec::new();
    };
    match val {
        Value::Array(arr) => arr.iter().map(repr).collect(),
        Value::Object(map) => cols
            .iter()
            .map(|c| map.get(c).map(repr).unwrap_or_default())
            .collect(),
        other => vec![repr(other)],
    }
}

fn parse_expected_single_row(
    raw: Option<&Value>,
    cols: &[String],
) -> Result<Vec<FeelValue>, String> {
    let Some(val) = raw else {
        return Err("missing expected output".to_owned());
    };
    match val {
        Value::Array(arr) => {
            if arr.len() != cols.len() {
                return Err(format!(
                    "expected {} outputs, got {}",
                    cols.len(),
                    arr.len()
                ));
            }
            Ok(arr.iter().map(json_to_feel_value).collect())
        }
        Value::Object(map) => {
            let mut out = Vec::with_capacity(cols.len());
            for col in cols {
                let Some(v) = map.get(col) else {
                    return Err(format!("missing expected output column `{col}`"));
                };
                out.push(json_to_feel_value(v));
            }
            Ok(out)
        }
        scalar if cols.len() == 1 => Ok(vec![json_to_feel_value(scalar)]),
        _ => Err(format!("expected {} outputs", cols.len())),
    }
}

fn rows_match_expected(actual_row: &[String], expected: &[FeelValue]) -> bool {
    actual_row.len() == expected.len()
        && actual_row
            .iter()
            .zip(expected)
            .all(|(a, e)| feel_values_equal(&parse_feel_value(a), e))
}

fn run_decision_test_case(
    tbl: &ParsedDecisionTable,
    parsed_rules: &[Vec<(UnaryTest, Domain)>],
    hp: HitPolicy,
    tc: &ParsedDecisionTestCase,
) -> DecisionTestResult {
    let expected_disp = expected_display(tc.expected.as_ref(), &tbl.outputs);
    let inputs = match normalize_test_inputs(tc.raw_inputs.as_ref(), &tbl.inputs) {
        Ok(v) => v,
        Err(msg) => {
            return DecisionTestResult {
                case_id: tc.id.clone(),
                source: tc.source.clone(),
                passed: false,
                description: tc.description.clone(),
                matched_rules: Vec::new(),
                actual: None,
                expected: expected_disp,
                message: Some(msg),
            };
        }
    };

    let matched_indices: Vec<usize> = parsed_rules
        .iter()
        .enumerate()
        .filter_map(|(idx, conds)| {
            conds
                .iter()
                .zip(&inputs)
                .all(|((test, _), val)| eval_unary_test(test, val))
                .then_some(idx)
        })
        .collect();
    let matched_rules: Vec<String> = matched_indices
        .iter()
        .map(|&idx| rule_label(tbl, idx))
        .collect();

    match hp {
        HitPolicy::Unique => {
            if matched_indices.is_empty() {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched".to_owned()),
                };
            }
            if matched_indices.len() > 1 {
                let first_out = tbl.rules[matched_indices[0]].then.clone();
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(first_out),
                    expected: expected_disp,
                    message: Some(format!(
                        "UNIQUE hit policy violated: {} rules matched",
                        matched_indices.len()
                    )),
                };
            }
            let actual = tbl.rules[matched_indices[0]].then.clone();
            match parse_expected_single_row(tc.expected.as_ref(), &tbl.outputs) {
                Ok(exp_vals) => {
                    let passed = rows_match_expected(&actual, &exp_vals);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed)
                            .then(|| "actual output does not match expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::First | HitPolicy::Priority => {
            let Some(&first_idx) = matched_indices.first() else {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched".to_owned()),
                };
            };
            let actual = tbl.rules[first_idx].then.clone();
            match parse_expected_single_row(tc.expected.as_ref(), &tbl.outputs) {
                Ok(exp_vals) => {
                    let passed = rows_match_expected(&actual, &exp_vals);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed)
                            .then(|| "actual output does not match expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::Any => {
            let Some(&first_idx) = matched_indices.first() else {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched".to_owned()),
                };
            };
            let actual = tbl.rules[first_idx].then.clone();
            if matched_indices[1..]
                .iter()
                .any(|&idx| !rule_outputs_equal(&actual, &tbl.rules[idx].then))
            {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(
                        "ANY hit policy violated: matching rules have conflicting outputs"
                            .to_owned(),
                    ),
                };
            }
            match parse_expected_single_row(tc.expected.as_ref(), &tbl.outputs) {
                Ok(exp_vals) => {
                    let passed = rows_match_expected(&actual, &exp_vals);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed)
                            .then(|| "actual output does not match expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::Collect(CollectAgg::Count) => {
            let actual_num = FeelValue::Number(matched_indices.len() as f64);
            let actual = vec![matched_indices.len().to_string()];
            let exp_val = match tc.expected.as_ref() {
                Some(Value::Array(arr)) if arr.len() == 1 => Ok(json_to_feel_value(&arr[0])),
                Some(v) if !matches!(v, Value::Array(_) | Value::Object(_)) => {
                    Ok(json_to_feel_value(v))
                }
                _ => Err("expected numeric count for COLLECT#".to_owned()),
            };
            match exp_val {
                Ok(ev) => {
                    let passed = feel_values_equal(&actual_num, &ev);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed).then(|| "match count did not equal expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::Collect(agg @ (CollectAgg::Sum | CollectAgg::Min | CollectAgg::Max)) => {
            if matched_indices.is_empty() {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched for aggregation".to_owned()),
                };
            }
            let nums: Result<Vec<f64>, String> = matched_indices
                .iter()
                .map(|&idx| match parse_feel_value(&tbl.rules[idx].then[0]) {
                    FeelValue::Number(x) => Ok(x),
                    _ => Err("aggregation requires numeric outputs".to_owned()),
                })
                .collect();
            let val = match nums {
                Ok(vs) => match agg {
                    CollectAgg::Sum => vs.into_iter().sum::<f64>(),
                    CollectAgg::Min => vs.into_iter().fold(f64::INFINITY, f64::min),
                    CollectAgg::Max => vs.into_iter().fold(f64::NEG_INFINITY, f64::max),
                    _ => unreachable!(),
                },
                Err(msg) => {
                    return DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed: false,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: None,
                        expected: expected_disp,
                        message: Some(msg),
                    };
                }
            };
            let val_str = if val.fract() == 0.0 && val.abs() < 1e15 {
                format!("{}", val as i64)
            } else {
                format!("{val}")
            };
            let actual = vec![val_str];
            let exp_val = match tc.expected.as_ref() {
                Some(Value::Array(arr)) if arr.len() == 1 => Ok(json_to_feel_value(&arr[0])),
                Some(v) if !matches!(v, Value::Array(_) | Value::Object(_)) => {
                    Ok(json_to_feel_value(v))
                }
                _ => Err("expected numeric value for COLLECT aggregation".to_owned()),
            };
            match exp_val {
                Ok(ev) => {
                    let passed = feel_values_equal(&FeelValue::Number(val), &ev);
                    DecisionTestResult {
                        case_id: tc.id.clone(),
                        source: tc.source.clone(),
                        passed,
                        description: tc.description.clone(),
                        matched_rules,
                        actual: Some(actual),
                        expected: expected_disp,
                        message: (!passed)
                            .then(|| "aggregated output did not match expected".to_owned()),
                    }
                }
                Err(msg) => DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: Some(actual),
                    expected: expected_disp,
                    message: Some(msg),
                },
            }
        }
        HitPolicy::Collect(CollectAgg::List) | HitPolicy::RuleOrder => {
            if matched_indices.is_empty()
                && !matches!(tc.expected.as_ref(), Some(Value::Array(a)) if a.is_empty())
            {
                return DecisionTestResult {
                    case_id: tc.id.clone(),
                    source: tc.source.clone(),
                    passed: false,
                    description: tc.description.clone(),
                    matched_rules,
                    actual: None,
                    expected: expected_disp,
                    message: Some("no rule matched".to_owned()),
                };
            }
            let flat_actual: Vec<String> = matched_indices
                .iter()
                .flat_map(|&idx| tbl.rules[idx].then.iter().cloned())
                .collect();
            let passed = match tc.expected.as_ref() {
                Some(Value::Array(items)) => {
                    if items.iter().all(Value::is_array) {
                        items.len() == matched_indices.len()
                            && items.iter().zip(&matched_indices).all(|(row_val, &idx)| {
                                parse_expected_single_row(Some(row_val), &tbl.outputs)
                                    .is_ok_and(|ev| rows_match_expected(&tbl.rules[idx].then, &ev))
                            })
                    } else if tbl.outputs.len() == 1 {
                        items.len() == matched_indices.len()
                            && items.iter().zip(&matched_indices).all(|(v, &idx)| {
                                feel_values_equal(
                                    &parse_feel_value(&tbl.rules[idx].then[0]),
                                    &json_to_feel_value(v),
                                )
                            })
                    } else if matched_indices.len() == 1 {
                        parse_expected_single_row(tc.expected.as_ref(), &tbl.outputs).is_ok_and(
                            |ev| rows_match_expected(&tbl.rules[matched_indices[0]].then, &ev),
                        )
                    } else {
                        false
                    }
                }
                Some(other) => {
                    matched_indices.len() == 1
                        && parse_expected_single_row(Some(other), &tbl.outputs).is_ok_and(|ev| {
                            rows_match_expected(&tbl.rules[matched_indices[0]].then, &ev)
                        })
                }
                None => false,
            };
            DecisionTestResult {
                case_id: tc.id.clone(),
                source: tc.source.clone(),
                passed,
                description: tc.description.clone(),
                matched_rules,
                actual: Some(flat_actual),
                expected: expected_disp,
                message: (!passed).then(|| "collected outputs did not match expected".to_owned()),
            }
        }
    }
}

fn target_matches_table(raw_ref: &str, tbl: &ParsedDecisionTable) -> bool {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() {
        return false;
    }
    let stripped = trimmed
        .strip_prefix("decision:")
        .or_else(|| trimmed.strip_prefix("rule:"))
        .unwrap_or(trimmed)
        .trim();
    let fragment = stripped.split('#').next_back().unwrap_or(stripped).trim();
    if let Some(ref did) = tbl.id {
        let did_anchor = crate::analysis::spec_extract::entity_anchor_id("decision", did);
        if stripped == did || fragment == did || fragment == did_anchor {
            return true;
        }
    }
    stripped == tbl.title
}

fn extract_external_test_cases(
    source: &str,
    attrs: &str,
    tables: &[ParsedDecisionTable],
) -> Vec<(usize, ParsedDecisionTestCase)> {
    let Ok(val) = parse_yaml::<Value>(source) else {
        return Vec::new();
    };
    let fence_target = attribute(attrs, "decision")
        .or_else(|| attribute(attrs, "target"))
        .or_else(|| attribute(attrs, "verifies"));
    let container_target = val
        .as_object()
        .and_then(|o| {
            o.get("decision")
                .or_else(|| o.get("target"))
                .or_else(|| o.get("verifies"))
        })
        .and_then(Value::as_str);

    let items: Vec<&Value> = match &val {
        Value::Array(arr) => arr.iter().collect(),
        Value::Object(map) => {
            if let Some(arr) = ["vectors", "test_cases", "tests", "cases", "items"]
                .iter()
                .find_map(|k| map.get(*k).and_then(Value::as_array))
            {
                arr.iter().collect()
            } else if map.contains_key("inputs") || map.contains_key("input") {
                vec![&val]
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    };

    let mut out = Vec::new();
    for (idx, item) in items.into_iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let raw_inputs = obj.get("inputs").or_else(|| obj.get("input")).cloned();
        let expected = obj
            .get("expected")
            .or_else(|| obj.get("expect"))
            .or_else(|| obj.get("outputs"))
            .or_else(|| obj.get("output"))
            .cloned();
        if raw_inputs.is_none() || expected.is_none() {
            continue;
        }
        let link = obj
            .get("decision")
            .or_else(|| obj.get("target"))
            .or_else(|| obj.get("verifies"))
            .and_then(Value::as_str)
            .or(container_target)
            .or(fence_target.as_deref());
        let Some(target) = link else {
            continue;
        };
        let Some((table_idx, _)) = tables
            .iter()
            .enumerate()
            .find(|(_, tbl)| target_matches_table(target, tbl))
        else {
            continue;
        };
        let id = obj
            .get("id")
            .or_else(|| obj.get("name"))
            .or_else(|| obj.get("title"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("TV-{}", idx + 1));
        let description = obj
            .get("description")
            .or_else(|| obj.get("note"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        out.push((
            table_idx,
            ParsedDecisionTestCase {
                id,
                source: "test-vectors".to_owned(),
                description,
                raw_inputs,
                expected,
            },
        ));
    }
    out
}

/// Verify all `decision-table` and `dmn` blocks (plus linked `test-vectors`) in Markdown.
///
/// Evaluates FEEL unary tests for inline `test_cases:` and external `test-vectors` blocks
/// linked via `decision` / `target` / `verifies`, alongside static overlap/duplicate/unreachable/gap checks.
pub fn verify_decision_tables(
    source: &str,
    options: &crate::RenderOptions,
) -> Result<DecisionVerificationReport, MetadataError> {
    let analyzed = crate::analyze(source, options)?;
    enum TableSlot {
        Parsed,
        Failed(DecisionTableVerification),
    }

    let mut slots = Vec::new();
    let mut parsed_tables = Vec::new();
    let mut parsed_to_slot = Vec::new();

    for fence in &analyzed.fences {
        let Some((resolved, attrs)) = crate::fence::resolve_spec_fence(&fence.info) else {
            continue;
        };
        match resolved.canonical {
            "decision-table" => {
                let title_attr = nonempty_attr(attrs, "title");
                match parse_decision_table(&fence.source, title_attr.as_deref()) {
                    Ok(tbl) => {
                        let slot_idx = slots.len();
                        parsed_to_slot.push(slot_idx);
                        parsed_tables.push(tbl);
                        slots.push(TableSlot::Parsed);
                    }
                    Err(err) => {
                        slots.push(TableSlot::Failed(DecisionTableVerification {
                            id: None,
                            title: title_attr.unwrap_or_else(|| "Decision table".to_owned()),
                            hit_policy: String::new(),
                            rule_count: 0,
                            findings: vec![ExtractedFinding {
                                severity: "error".into(),
                                title: "Decision table parse error".into(),
                                subject: "decision-table".into(),
                                detail: err,
                            }],
                            test_results: Vec::new(),
                            tests_passed: 0,
                            tests_failed: 0,
                            ok: false,
                        }));
                    }
                }
            }
            "dmn" => {
                let selected = attribute(attrs, "decision");
                match parse_dmn_tables(&fence.source, selected.as_deref()) {
                    Ok(dmn_tables) => {
                        for tbl in dmn_tables {
                            let slot_idx = slots.len();
                            parsed_to_slot.push(slot_idx);
                            parsed_tables.push(tbl);
                            slots.push(TableSlot::Parsed);
                        }
                    }
                    Err(err) => {
                        slots.push(TableSlot::Failed(DecisionTableVerification {
                            id: selected,
                            title: "DMN".into(),
                            hit_policy: String::new(),
                            rule_count: 0,
                            findings: vec![ExtractedFinding {
                                severity: "error".into(),
                                title: "DMN parse error".into(),
                                subject: "dmn".into(),
                                detail: err,
                            }],
                            test_results: Vec::new(),
                            tests_passed: 0,
                            tests_failed: 0,
                            ok: false,
                        }));
                    }
                }
            }
            _ => {}
        }
    }

    let mut attached: Vec<Vec<ParsedDecisionTestCase>> = vec![Vec::new(); parsed_tables.len()];
    for fence in &analyzed.fences {
        let Some((resolved, attrs)) = crate::fence::resolve_spec_fence(&fence.info) else {
            continue;
        };
        if resolved.canonical == "test-vectors" {
            for (tbl_idx, tc) in extract_external_test_cases(&fence.source, attrs, &parsed_tables) {
                attached[tbl_idx].push(tc);
            }
        }
    }

    let mut parsed_iter = parsed_tables
        .iter()
        .zip(attached.iter())
        .enumerate()
        .peekable();
    let mut verifications = Vec::with_capacity(slots.len());
    for (slot_idx, slot) in slots.into_iter().enumerate() {
        match slot {
            TableSlot::Failed(v) => verifications.push(v),
            TableSlot::Parsed => {
                if let Some((p_idx, (tbl, ext))) = parsed_iter.next() {
                    debug_assert_eq!(parsed_to_slot[p_idx], slot_idx);
                    verifications.push(verify_parsed_table(tbl, ext));
                }
            }
        }
    }

    let total_tables = verifications.len();
    let total_tests: usize = verifications.iter().map(|t| t.test_results.len()).sum();
    let tests_passed: usize = verifications.iter().map(|t| t.tests_passed).sum();
    let tests_failed: usize = verifications.iter().map(|t| t.tests_failed).sum();
    let error_count: usize = verifications
        .iter()
        .flat_map(|t| &t.findings)
        .filter(|f| f.severity == "error")
        .count();
    let warning_count: usize = verifications
        .iter()
        .flat_map(|t| &t.findings)
        .filter(|f| f.severity == "warning")
        .count();
    let ok = verifications.iter().all(|t| t.ok);

    Ok(DecisionVerificationReport {
        schema_version: DECISION_VERIFY_SCHEMA_VERSION,
        tables: verifications,
        total_tables,
        total_tests,
        tests_passed,
        tests_failed,
        error_count,
        warning_count,
        ok,
    })
}

pub(super) fn render_test_cases_table(results: &[DecisionTestResult]) -> String {
    let rows = results.iter().map(|r| {
        vec![
            r.case_id.clone(),
            r.expected.join(", "),
            r.actual
                .as_ref()
                .map(|a| a.join(", "))
                .unwrap_or_else(|| "-".into()),
            if r.passed {
                "PASS".into()
            } else {
                "FAIL".into()
            },
            r.message
                .clone()
                .unwrap_or_else(|| r.matched_rules.join(", ")),
        ]
    });
    table(
        "Test Cases",
        &["Case", "Expected", "Actual", "Result", "Details"],
        rows,
    )
}

pub(super) fn render_findings_table(findings: &[ExtractedFinding]) -> String {
    let rows = findings.iter().map(|f| {
        vec![
            f.severity.to_ascii_uppercase(),
            f.title.clone(),
            f.subject.clone(),
            f.detail.clone(),
        ]
    });
    table(
        "Verification Findings",
        &["Severity", "Finding", "Subject", "Detail"],
        rows,
    )
}

pub(super) fn test_cases_tree_section(results: &[DecisionTestResult]) -> Option<Section> {
    (!results.is_empty()).then(|| {
        let entries = results
            .iter()
            .map(|r| Entry {
                name: r.case_id.clone(),
                cells: vec![
                    Cell::Text(r.expected.join(", ")),
                    Cell::Text(
                        r.actual
                            .as_ref()
                            .map(|a| a.join(", "))
                            .unwrap_or_else(|| "-".into()),
                    ),
                    Cell::Text(if r.passed {
                        "PASS".into()
                    } else {
                        "FAIL".into()
                    }),
                    Cell::Text(
                        r.message
                            .clone()
                            .unwrap_or_else(|| r.matched_rules.join(", ")),
                    ),
                ],
            })
            .collect();
        Section::new(
            "Test Cases",
            &["Case", "Expected", "Actual", "Result", "Details"],
            entries,
        )
    })
}

pub(super) fn findings_tree_section(findings: &[ExtractedFinding]) -> Option<Section> {
    (!findings.is_empty()).then(|| {
        let entries = findings
            .iter()
            .map(|f| Entry {
                name: f.title.clone(),
                cells: vec![
                    Cell::Text(f.severity.to_ascii_uppercase()),
                    Cell::Text(f.subject.clone()),
                    Cell::Text(f.detail.clone()),
                ],
            })
            .collect();
        Section::new(
            "Verification Findings",
            &["Finding", "Severity", "Subject", "Detail"],
            entries,
        )
    })
}

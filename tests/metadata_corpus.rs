// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    env, fs,
    path::{Path, PathBuf},
    str,
};

use serde_json::{Value, json};
use sorane_markup::{MetadataFormat, parse_metadata};

fn corpus_path(variable: &str) -> PathBuf {
    PathBuf::from(env::var_os(variable).expect("run scripts/test-markup-corpora.sh"))
}

fn yaml_cases(directory: &Path, cases: &mut Vec<PathBuf>) {
    if directory.join("in.yaml").is_file() {
        cases.push(directory.to_owned());
        return;
    }
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            yaml_cases(&entry.path(), cases);
        }
    }
}

fn yaml_has_unsupported_tag(events: &str) -> bool {
    events.lines().any(|line| {
        let Some((prefix, rest)) = line.split_once(" <") else {
            return false;
        };
        let mut words = prefix.split_whitespace();
        if !matches!(words.next(), Some("+MAP" | "+SEQ" | "=VAL"))
            || !words.all(|word| word.starts_with('&'))
        {
            return false;
        }
        let tag = rest.split('>').next().unwrap_or_default();
        !matches!(
            tag.strip_prefix("tag:yaml.org,2002:"),
            Some("map" | "seq" | "str" | "null" | "bool" | "int" | "float")
        )
    })
}

#[test]
#[ignore = "requires a pinned YAML Test Suite data tree; run scripts/test-markup-corpora.sh"]
fn yaml_12_metadata_corpus() {
    let root = corpus_path("SORANE_YAML_TEST_SUITE");
    let mut cases = Vec::new();
    // Top-level directories outside the case IDs can index the same cases under other names.
    for entry in fs::read_dir(&root).unwrap().map(Result::unwrap) {
        let name = entry.file_name();
        let name = name.to_str().unwrap_or_default();
        if entry.file_type().unwrap().is_dir()
            && name.len() == 4
            && name
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
        {
            yaml_cases(&entry.path(), &mut cases);
        }
    }
    cases.sort();
    assert_eq!(cases.len(), 402);
    let (mut invalid, mut compared, mut excluded) = (0, 0, 0);
    let mut failures = Vec::new();
    for case in cases {
        let id = case.strip_prefix(&root).unwrap().display().to_string();
        let source = fs::read_to_string(case.join("in.yaml")).unwrap();
        let actual =
            parse_metadata(&source, MetadataFormat::Yaml).map(|result| json!(result.values));
        if case.join("error").is_file() {
            invalid += 1;
            if let Ok(value) = actual {
                failures.push(format!("{id}: accepted invalid YAML as {value}"));
            }
            continue;
        }
        let events = fs::read_to_string(case.join("test.event")).unwrap();
        let documents = events
            .lines()
            .filter(|line| line.starts_with("+DOC"))
            .count();
        // The Rust API has a one-document, string-keyed JSON mapping contract.
        let expected = if documents == 0 {
            Some(json!({}))
        } else if documents > 1
            || events.lines().any(|line| line.starts_with("=ALI"))
            || yaml_has_unsupported_tag(&events)
        {
            None
        } else if case.join("in.json").is_file() {
            let value: Value =
                serde_json::from_slice(&fs::read(case.join("in.json")).unwrap()).unwrap();
            value.is_object().then_some(value)
        } else if id == "4ABK" {
            // A YAML flow mapping with omitted values and no upstream JSON fixture.
            Some(json!({"unquoted":"separate","http://foo.com":null,"omitted value":null}))
        } else {
            None
        };
        match expected {
            Some(expected) => {
                compared += 1;
                if !actual.as_ref().is_ok_and(|value| *value == expected) {
                    failures.push(format!("{id}: expected {expected}, got {actual:?}"));
                }
            }
            None => {
                excluded += 1;
                if let Ok(value) = actual {
                    failures.push(format!("{id}: expected metadata rejection, got {value}"));
                }
            }
        }
    }
    assert_eq!(invalid, 94);
    eprintln!(
        "YAML Test Suite: {invalid} invalid, {compared} value checks, {excluded} valid but outside metadata profile"
    );
    assert!(
        failures.is_empty(),
        "{} YAML differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

fn nonfinite_toml(value: &Value) -> bool {
    match value {
        Value::Array(entries) => entries.iter().any(nonfinite_toml),
        Value::Object(_) if value["type"] == "float" => value["value"]
            .as_str()
            .and_then(|text| text.parse::<f64>().ok())
            .is_some_and(|number| !number.is_finite()),
        Value::Object(entries) => entries.values().any(nonfinite_toml),
        _ => false,
    }
}

fn toml_value_matches(tagged: &Value, actual: &Value) -> bool {
    if let (Some(kind), Some(expected)) = (tagged["type"].as_str(), tagged["value"].as_str()) {
        return match kind {
            "string" => actual.as_str() == Some(expected),
            "integer" => actual
                .as_i64()
                .is_some_and(|number| Ok(number) == expected.parse()),
            "float" => {
                actual.is_f64()
                    && actual
                        .as_f64()
                        .is_some_and(|number| Ok(number) == expected.parse())
            }
            "bool" => actual
                .as_bool()
                .is_some_and(|value| Ok(value) == expected.parse()),
            "datetime" | "datetime-local" | "date-local" | "time-local" => {
                let canonical = |text: &str| {
                    text.parse::<toml::value::Datetime>().ok().map(|mut time| {
                        if let Some(clock) = &mut time.time {
                            clock.second.get_or_insert(0);
                        }
                        if time.offset == Some(toml::value::Offset::Custom { minutes: 0 }) {
                            time.offset = Some(toml::value::Offset::Z);
                        }
                        time
                    })
                };
                canonical(expected)
                    .is_some_and(|value| actual.as_str().and_then(canonical) == Some(value))
            }
            _ => false,
        };
    }
    match (tagged, actual) {
        (Value::Object(expected), Value::Object(actual)) => {
            expected.len() == actual.len()
                && expected.iter().all(|(key, value)| {
                    actual
                        .get(key)
                        .is_some_and(|cell| toml_value_matches(value, cell))
                })
        }
        (Value::Array(expected), Value::Array(actual)) => {
            expected.len() == actual.len()
                && expected
                    .iter()
                    .zip(actual)
                    .all(|(expected, actual)| toml_value_matches(expected, actual))
        }
        _ => false,
    }
}

#[test]
#[ignore = "requires the pinned toml-test tree; run scripts/test-markup-corpora.sh"]
fn toml_11_metadata_corpus() {
    let folder = corpus_path("SORANE_TOML_TEST").join("tests");
    let manifest = fs::read_to_string(folder.join("files-toml-1.1.0")).unwrap();
    let (mut invalid, mut compared, mut nonfinite) = (0, 0, 0);
    let mut failures = Vec::new();
    for name in manifest.lines().filter(|name| name.ends_with(".toml")) {
        let file = folder.join(name);
        let raw = fs::read(&file).unwrap();
        let actual = str::from_utf8(&raw)
            .map_err(|error| error.to_string())
            .and_then(|source| {
                parse_metadata(source, MetadataFormat::Toml)
                    .map(|result| json!(result.values))
                    .map_err(|error| error.message)
            });
        if name.starts_with("invalid/") {
            invalid += 1;
            if let Ok(value) = actual {
                failures.push(format!("{name}: accepted invalid TOML as {value}"));
            }
            continue;
        }
        let expected: Value =
            serde_json::from_slice(&fs::read(file.with_extension("json")).unwrap()).unwrap();
        if nonfinite_toml(&expected) {
            nonfinite += 1;
            if actual
                .as_ref()
                .err()
                .is_none_or(|error| error != "non-finite number")
            {
                failures.push(format!(
                    "{name}: expected non-finite number diagnostic, got {actual:?}"
                ));
            }
        } else {
            compared += 1;
            if !actual
                .as_ref()
                .is_ok_and(|value| toml_value_matches(&expected, value))
            {
                failures.push(format!("{name}: expected {expected}, got {actual:?}"));
            }
        }
    }
    assert_eq!((invalid, compared, nonfinite), (467, 211, 3));
    eprintln!(
        "toml-test 1.1: {invalid} invalid, {compared} value checks, {nonfinite} non-finite exclusions"
    );
    assert!(
        failures.is_empty(),
        "{} TOML differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

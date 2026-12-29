// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{fs, path::PathBuf, process::Command};

use serde_json::Value;
use sorane_mark::{SchemaTarget, json_schema};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn committed_schemas_match_generated_output() {
    let root = repo_root();
    let cases = [
        (
            SchemaTarget::ProjectConfig,
            "config",
            "schemas/sorane-mark.toml.schema.json",
        ),
        (
            SchemaTarget::RenderOptions,
            "options",
            "schemas/options.schema.json",
        ),
        (
            SchemaTarget::LintOptions,
            "lint",
            "schemas/lint.schema.json",
        ),
        (
            SchemaTarget::SpecSuite,
            "spec-suite",
            "schemas/spec-suite.toml.schema.json",
        ),
    ];

    for (target, cli_name, rel_path) in cases {
        let expected = format!(
            "{}\n",
            serde_json::to_string_pretty(&json_schema(target)).unwrap()
        );
        let committed = fs::read_to_string(root.join(rel_path))
            .unwrap_or_else(|e| panic!("missing committed schema {rel_path}: {e}"));
        assert_eq!(committed, expected, "{rel_path} is out of date");

        let out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .args(["--schema", cli_name])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "sorane-render --schema {cli_name} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    }

    for rel in [
        "options.schema.json",
        "lint.schema.json",
        "sorane-mark.toml.schema.json",
        "spec-suite.toml.schema.json",
    ] {
        let canonical = fs::read_to_string(root.join("schemas").join(rel)).unwrap();
        let bundled = fs::read_to_string(root.join("editors/vscode/schemas").join(rel)).unwrap();
        assert_eq!(bundled, canonical, "editors/vscode/schemas/{rel} is stale");
    }
}

#[test]
fn lint_schema_covers_standards_profile_and_all_documented_rules() {
    let lint_schema = json_schema(SchemaTarget::LintOptions);
    let profile_enum = lint_schema["properties"]["profile"]["enum"]
        .as_array()
        .expect("profile enum");
    assert!(
        profile_enum.iter().any(|v| v == "standards"),
        "lint.schema.json missing \"standards\" profile"
    );

    let rule_props = lint_schema["properties"]["rules"]["properties"]
        .as_object()
        .expect("rules properties");
    let catalog = sorane_mark::lint_rules_markdown();
    for line in catalog.lines() {
        if let Some(rest) = line.strip_prefix("| `")
            && let Some((rule, _)) = rest.split_once('`')
        {
            assert!(
                rule_props.contains_key(rule),
                "lint.schema.json missing documented rule {rule:?}"
            );
        }
    }

    let project_schema = json_schema(SchemaTarget::ProjectConfig);
    let project_rule_props =
        project_schema["properties"]["lint"]["properties"]["rules"]["properties"]
            .as_object()
            .expect("project lint rules properties");
    assert_eq!(project_rule_props.len(), rule_props.len());
}

#[test]
fn spec_suite_schema_describes_manifest_and_envelopes() {
    let schema = json_schema(SchemaTarget::SpecSuite);
    assert_eq!(
        schema["$schema"],
        "https://json-schema.org/draft/2020-12/schema"
    );
    assert_eq!(
        schema["$id"],
        "https://sorane.dev/schemas/spec-suite.toml.schema.json"
    );
    let manifest_props = schema["$defs"]["manifest"]["properties"]
        .as_object()
        .expect("manifest properties");
    for key in [
        "id",
        "title",
        "version",
        "status",
        "pdf_standard",
        "shared_vars",
        "shared_glossary",
        "attachments",
        "components",
    ] {
        assert!(
            manifest_props.contains_key(key),
            "spec-suite schema missing property {key:?}"
        );
    }
    let one_of = schema["oneOf"].as_array().expect("oneOf variants");
    assert_eq!(one_of.len(), 3);
}

#[test]
fn options_schema_covers_all_option_fixtures() {
    let root = repo_root();
    let schema = json_schema(SchemaTarget::RenderOptions);
    let props = schema["properties"].as_object().expect("properties object");

    for fixture in [
        "tests/fixtures/options.json",
        "tests/fixtures/docs-options.json",
        "tests/fixtures/review-options.json",
        "tests/fixtures/reject-options.json",
    ] {
        let raw = fs::read_to_string(root.join(fixture)).unwrap();
        let val: Value = serde_json::from_str(&raw).unwrap();
        let obj = val.as_object().expect("fixture JSON object");
        for key in obj.keys() {
            assert!(
                props.contains_key(key),
                "options.schema.json missing key {key:?} from {fixture}"
            );
        }
    }
}

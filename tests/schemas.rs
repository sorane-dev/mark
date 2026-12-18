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

    for rel in ["options.schema.json", "lint.schema.json"] {
        let canonical = fs::read_to_string(root.join("schemas").join(rel)).unwrap();
        let bundled = fs::read_to_string(root.join("editors/vscode/schemas").join(rel)).unwrap();
        assert_eq!(bundled, canonical, "editors/vscode/schemas/{rel} is stale");
    }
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

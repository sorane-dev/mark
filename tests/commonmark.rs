// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, env, fs, sync::LazyLock};

use regex::Regex;
use serde::Deserialize;
use sorane_markup::{MetadataError, RenderOptions, render};

static IDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(<h[1-6]) id="[^"]*">"#).unwrap());

#[derive(Deserialize)]
struct Example {
    example: u32,
    markdown: String,
    html: String,
    section: String,
}

#[derive(Debug)]
struct Difference {
    fingerprint: &'static str,
    reason: &'static str,
}

fn exception_ids() -> BTreeMap<u32, Difference> {
    include_str!("fixtures/commonmark-differences.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let mut fields = line.splitn(3, '\t');
            let id = fields.next().unwrap().parse().expect("example number");
            let fingerprint = fields.next().expect("expected output fingerprint");
            let reason = fields.next().expect("reason for difference");
            (
                id,
                Difference {
                    fingerprint,
                    reason,
                },
            )
        })
        .collect()
}

// FNV-1a gives deterministic regression fingerprints without redistributing the corpus.
fn fingerprint(output: &Result<String, MetadataError>) -> String {
    match output {
        Ok(html) => {
            let hash = html.bytes().fold(0xcbf29ce484222325_u64, |state, byte| {
                (state ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
            format!("{hash:016x}")
        }
        Err(error) => format!("{}-error", error.format.to_string().to_ascii_lowercase()),
    }
}

#[test]
#[ignore = "requires the published CommonMark 0.31.2 JSON corpus; run scripts/test-markup-commonmark.sh"]
fn commonmark_0312() {
    let path = env::var_os("SORANE_COMMONMARK_SPEC").expect("CommonMark JSON path");
    let examples: Vec<Example> = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(examples.len(), 652);
    let mut differences = exception_ids();
    let mut failures = Vec::new();
    let mut passed = 0;
    let mut excepted = 0;
    for example in examples {
        let actual = render(&example.markdown, &RenderOptions::default())
            .map(|doc| IDS.replace_all(&doc.html, "$1>").into_owned());
        // Pulldown-cmark leaves literal quotation marks unescaped in text.
        // Sorane's dedicated tests still compare exact attributes and HTML fragments.
        let matches = actual
            .as_ref()
            .is_ok_and(|html| html.replace("&quot;", "\"") == example.html.replace("&quot;", "\""));
        match (matches, differences.remove(&example.example)) {
            (true, None) => passed += 1,
            (false, Some(difference)) if fingerprint(&actual) == difference.fingerprint => {
                excepted += 1
            }
            (false, Some(difference)) => failures.push(format!(
                "{} ({}) changed from its approved output {} to {}: {:?}",
                example.example,
                difference.reason,
                difference.fingerprint,
                fingerprint(&actual),
                actual
            )),
            (true, Some(difference)) => failures.push(format!(
                "{} now matches; remove exception ({})",
                example.example, difference.reason
            )),
            (false, None) => failures.push(format!(
                "{} ({}):\n source {:?}\n expected {:?}\n got {:?}",
                example.example, example.section, example.markdown, example.html, actual
            )),
        }
    }
    assert!(
        differences.is_empty(),
        "unknown example IDs: {differences:?}"
    );
    assert!(
        failures.is_empty(),
        "{} unexpected differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
    eprintln!(
        "CommonMark 0.31.2: {passed} matching examples (normalizing generated heading IDs and quote entities), {excepted} enumerated differences"
    );
}

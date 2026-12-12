// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, env, fs, sync::LazyLock};

use regex::{Captures, Regex};
use sorane_markup::{RenderOptions, render};

mod support;

const EXTENSIONS: &[&str] = &["Tables", "Strikethroughs", "Task lists"];

#[derive(Debug)]
struct Example<'a> {
    id: usize,
    section: &'a str,
    source: String,
    html: String,
}

fn selected_examples(text: &str) -> Vec<Example<'_>> {
    let mut section = "";
    let mut id = 0;
    let mut examples = Vec::new();
    let mut input = text.lines();
    while let Some(line) = input.next() {
        if let Some(title) = line.strip_prefix("## ") {
            section = title;
        } else if let Some(fence) = line
            .split_whitespace()
            .next()
            .filter(|fence| fence.len() >= 24 && fence.bytes().all(|byte| byte == b'`'))
            && line.split_whitespace().nth(1) == Some("example")
        {
            id += 1;
            let mut source = String::new();
            let mut html = String::new();
            for line in input.by_ref().take_while(|&line| line != ".") {
                // The cmark format uses the visible arrow character for tabs.
                source.push_str(&line.replace('→', "\t"));
                source.push('\n');
            }
            for line in input.by_ref().take_while(|&line| line != fence) {
                html.push_str(&line.replace('→', "\t"));
                html.push('\n');
            }
            if EXTENSIONS.contains(&section) {
                examples.push(Example {
                    id,
                    section,
                    source,
                    html,
                });
            }
        }
    }
    examples
}

static CHECKBOX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"<input (?P<attrs>(?:(?:type="checkbox"|checked=""|disabled="")[ \t]*)+)/?>[ \t\n]*"#,
    )
    .unwrap()
});
static BETWEEN_TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r">[\t ]*\n[\t\n ]*<").unwrap());

fn normalized_html(html: &str) -> String {
    let html = CHECKBOX.replace_all(html, |parts: &Captures<'_>| {
        let attrs = &parts["attrs"];
        if attrs.matches("type=\"checkbox\"").count() != 1
            || attrs.matches("disabled=\"\"").count() != 1
        {
            return parts[0].to_owned();
        }
        if attrs.contains("checked=\"\"") {
            "<input type=\"checkbox\" disabled=\"\" checked=\"\">".into()
        } else {
            "<input type=\"checkbox\" disabled=\"\">".into()
        }
    });
    // cmark and pulldown place line breaks differently between table elements.
    BETWEEN_TAGS
        .replace_all(&html, "><")
        .trim()
        .replace("&quot;", "\"")
}

fn known_differences() -> BTreeMap<usize, (&'static str, &'static str)> {
    include_str!("fixtures/gfm-differences.tsv")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut fields = line.splitn(3, '\t');
            (
                fields.next().unwrap().parse().unwrap(),
                (fields.next().unwrap(), fields.next().unwrap()),
            )
        })
        .collect()
}

#[test]
#[ignore = "requires the pinned cmark-gfm extensions corpus; run scripts/test-markup-corpora.sh"]
fn gfm_tables_strikethrough_and_tasks() {
    let path = env::var_os("SORANE_GFM_EXTENSIONS").expect("run scripts/test-markup-corpora.sh");
    let corpus = fs::read_to_string(path).unwrap();
    let examples = selected_examples(&corpus);
    assert_eq!(examples.len(), 21);
    assert!(
        EXTENSIONS
            .iter()
            .all(|section| examples.iter().any(|example| example.section == *section))
    );
    let mut differences = known_differences();
    let mut failures = Vec::new();
    let mut matched = 0;
    let mut tracked = 0;
    for example in examples {
        let document = render(&example.source, &RenderOptions::default()).unwrap();
        let actual = normalized_html(&document.html);
        let expected = normalized_html(&example.html);
        match (actual == expected, differences.remove(&example.id)) {
            (true, None) => matched += 1,
            (true, Some((_, reason))) => failures.push(format!("{} matches now; remove the known difference ({reason})", example.id)),
            (false, Some((hash, _))) if support::fingerprint(&actual) == hash => tracked += 1,
            (false, approved) => failures.push(format!("{} ({}) hash {} / approved {approved:?}\ninput: {:?}\nexpected: {expected}\nactual: {actual}", example.id, example.section, support::fingerprint(&actual), example.source)),
        }
    }
    assert!(
        differences.is_empty(),
        "unmatched corpus expectations: {differences:?}"
    );
    eprintln!("GFM extensions: {matched} matched, {tracked} approved differences");
    assert!(
        failures.is_empty(),
        "{} GFM differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

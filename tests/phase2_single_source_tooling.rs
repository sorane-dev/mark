// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{
    Audience, HeadingIds, LintOptions, ProjectConfig, RenderOptions, lint_workspace, sarif_log,
};

#[test]
fn project_config_profiles_merge_and_validate() {
    let valid = r#"
theme = "auto"
theme_light = "themes/light.yaml"
theme_dark = "themes/dark.yaml"
include_dir = "shared/includes"
vars_files = ["vars/common.yaml"]
cache_dir = ".sorane-cache"

[options]
heading_ids = "docs"
highlight_code = true

[lint.rules]
generic-link-text = "off"

[standalone]
print_styles = false

[chunks]
max_chars = 1500
overlap_chars = 100
expand_structured_fences = true

[profiles.slides]
theme = "themes/slides.yaml"
vars_files = ["vars/slides.yaml"]

[profiles.slides.options]
audience = "external"
targets = ["slides"]
preserve_speaker_notes = true

[profiles.slides.lint.rules]
heading-level-skip = "off"

[profiles.slides.chunks]
overlap_chars = 50
"#;

    let cfg = ProjectConfig::from_toml(valid).expect("valid config with profiles");
    assert_eq!(cfg.include_dir.as_deref(), Some("shared/includes"));
    assert_eq!(cfg.vars_files, vec!["vars/common.yaml"]);
    assert_eq!(cfg.chunks.as_ref().unwrap().max_chars, Some(1500));

    let slides = cfg
        .resolve_profile("slides")
        .expect("resolve slides profile");
    assert_eq!(slides.theme.as_deref(), Some("themes/slides.yaml"));
    assert_eq!(slides.theme_light, None);
    assert_eq!(slides.theme_dark, None);
    assert_eq!(slides.include_dir.as_deref(), Some("shared/includes"));
    assert_eq!(
        slides.vars_files,
        vec!["vars/common.yaml", "vars/slides.yaml"]
    );

    let opts = slides.options.expect("merged options");
    assert_eq!(opts.heading_ids, HeadingIds::Docs);
    assert!(opts.highlight_code);
    assert_eq!(opts.audience, Some(Audience::External));
    assert_eq!(opts.targets, vec!["slides"]);
    assert!(opts.preserve_speaker_notes);

    let lint = slides.lint.expect("merged lint");
    assert!(lint.rules.contains_key("generic-link-text"));
    assert!(lint.rules.contains_key("heading-level-skip"));

    let chunks = slides.chunks.expect("merged chunks");
    assert_eq!(chunks.max_chars, Some(1500));
    assert_eq!(chunks.overlap_chars, 50);
    assert!(chunks.expand_structured_fences);
    assert!(!slides.standalone.unwrap().print_styles);

    let err = cfg.resolve_profile("missing").unwrap_err().to_string();
    assert!(err.contains("unknown profile 'missing'"), "{err}");

    assert!(
        ProjectConfig::from_toml(
            r#"
[profiles.bad]
theme = "a.yaml"
theme_tokens_css = "a.css"
theme_tokens_json = "a.json"
"#
        )
        .is_err()
    );
    assert!(
        ProjectConfig::from_toml(
            r#"
[profiles.bad]
theme_tokens_css = "a.css"
"#
        )
        .is_err()
    );
}

#[test]
fn lint_workspace_validates_cross_file_policies_includes_and_cycles() {
    let policies_md = concat!(
        "# Policies\n\n",
        "```policy\n",
        "id: P-1\n",
        "title: Cloud First Policy\n",
        "brief: Adopt cloud-native infrastructure.\n",
        "```\n\n",
        "```policy-list\n",
        "- id: P-2\n",
        "  title: Zero Trust Access\n",
        "```\n",
    );
    let snippet_md = "Shared compliance reminder.\n";
    let guide_md = concat!(
        "# Deployment Guide\n\n",
        "Follow @policy:P-1 and {{include:snippets/notice.md}}.\n\n",
        ":::include snippets/notice.md\n\n",
        "```policy-refs\n",
        "- P-2\n",
        "```\n",
    );

    let clean = lint_workspace(
        &[
            ("policies.md", policies_md),
            ("snippets/notice.md", snippet_md),
            ("guide.md", guide_md),
        ],
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .expect("workspace lint runs cleanly");
    assert_eq!(clean.summary.errors, 0, "{:?}", clean.files);
    assert_eq!(clean.summary.warnings, 0, "{:?}", clean.files);

    // Cross-file duplicate policy ID and unresolved policy references
    let dup_report = lint_workspace(
        &[
            ("policies.md", policies_md),
            (
                "more.md",
                concat!(
                    "# More Policies\n\n",
                    "```policy\n",
                    "id: P-1\n",
                    "title: Duplicate Policy\n",
                    "```\n\n",
                    "Missing @policy:NOPE.\n\n",
                    "```policy-refs\n",
                    "- MISSING-REF\n",
                    "```\n\n",
                    ":::include missing/snippet.md\n",
                ),
            ),
        ],
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .expect("workspace lint duplicate/unresolved");
    let more_issues = &dup_report.files[1].report.issues;
    assert!(
        more_issues
            .iter()
            .any(|i| i.rule == "duplicate-policy-id" && i.message.contains("policies.md")),
        "{more_issues:?}"
    );
    assert_eq!(
        more_issues
            .iter()
            .filter(|i| i.rule == "unresolved-policy-ref")
            .count(),
        2,
        "{more_issues:?}"
    );
    assert!(
        more_issues.iter().any(|i| i.rule == "unresolved-include"),
        "{more_issues:?}"
    );

    // Cyclic include detection (A -> B -> A and self-include C -> C)
    let cycle_report = lint_workspace(
        &[
            ("a.md", "# A\n\n:::include b.md\n"),
            ("b.md", "# B\n\n{{include:a.md}}\n"),
            ("c.md", "# C\n\n:::include c.md\n"),
        ],
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .expect("workspace lint cycle check");
    let cycle_count: usize = cycle_report
        .files
        .iter()
        .flat_map(|f| f.report.issues.iter())
        .filter(|i| i.rule == "circular-include")
        .count();
    assert!(cycle_count >= 2, "{:?}", cycle_report.files);

    let sarif_pairs: Vec<(&str, &sorane_mark::LintReport)> = cycle_report
        .files
        .iter()
        .map(|f| (f.path.as_str(), &f.report))
        .collect();
    let sarif = sarif_log(&sarif_pairs);
    let sarif_text = serde_json::to_string(&sarif).unwrap();
    assert!(sarif_text.contains("circular-include"), "{sarif_text}");
    assert!(
        sarif_text.contains("Include directives form a dependency cycle"),
        "{sarif_text}"
    );
}

mod cli_tests {
    use std::{
        env, fs,
        path::PathBuf,
        process::Command,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = env::temp_dir().join(format!(
                "sorane-mark-{label}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cli_profile_resolves_vars_includes_chunks_and_workspace_lint() {
        let temp = TempDir::new("phase2-cli");
        let root = &temp.0;
        fs::create_dir_all(root.join("inc")).unwrap();
        fs::create_dir_all(root.join("vars")).unwrap();

        fs::write(
            root.join("inc/tip.md"),
            "---\ntitle: Ignored\n---\nTip body.\n",
        )
        .unwrap();
        fs::write(
            root.join("vars/common.yaml"),
            "product: Mark\nedition: Standard\n",
        )
        .unwrap();
        fs::write(root.join("vars/slides.yaml"), "edition: Slides\n").unwrap();
        fs::write(
            root.join("sorane-mark.toml"),
            r#"
include_dir = "inc"
vars_files = ["vars/common.yaml"]

[options]
heading_ids = "docs"

[chunks]
max_chars = 800
overlap_chars = 30
expand_structured_fences = true

[profiles.slides]
vars_files = ["vars/slides.yaml"]

[profiles.slides.options]
targets = ["slides"]
preserve_speaker_notes = true
"#,
        )
        .unwrap();

        let doc = root.join("doc.md");
        fs::write(
            &doc,
            concat!(
                "# {{vars.product}} ({{vars.edition}})\n\n",
                ":::only doc\nDoc-only block.\n:::\n\n",
                ":::only slides\nSlides-only block.\n:::\n\n",
                ":::notes\nSpeaker note kept.\n:::\n\n",
                "{{include:tip.md}}\n",
            ),
        )
        .unwrap();

        let resolved = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .args(["--profile", "slides", "--resolved-markdown"])
            .arg(&doc)
            .output()
            .unwrap();
        assert!(
            resolved.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&resolved.stderr)
        );
        let md = String::from_utf8(resolved.stdout).unwrap();
        assert!(md.contains("Mark (Slides)"), "{md}");
        assert!(md.contains("Slides-only block."), "{md}");
        assert!(!md.contains("Doc-only block."), "{md}");
        assert!(md.contains("Speaker note kept."), "{md}");
        assert!(md.contains("Tip body."), "{md}");

        let chunks = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .args(["--profile", "slides", "--chunks-json"])
            .arg(&doc)
            .output()
            .unwrap();
        assert!(
            chunks.status.success(),
            "stderr: {}",
            String::from_utf8_lossy(&chunks.stderr)
        );
        let chunks_json: serde_json::Value = serde_json::from_slice(&chunks.stdout).unwrap();
        assert!(
            !chunks_json["chunks"].as_array().unwrap().is_empty(),
            "{chunks_json}"
        );

        let unknown_profile = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .args(["--profile", "nonexistent"])
            .arg(&doc)
            .output()
            .unwrap();
        assert!(!unknown_profile.status.success());

        // Cross-file workspace lint directory test
        let ws = root.join("ws");
        fs::create_dir_all(&ws).unwrap();
        fs::write(
            ws.join("policies.md"),
            "# Catalog\n\n```policy\nid: POL-9\ntitle: Audit Trail\n```\n",
        )
        .unwrap();
        fs::write(
            ws.join("handbook.md"),
            "# Handbook\n\nComply with @policy:POL-9 and :::include snippet.md\n",
        )
        .unwrap();
        fs::write(ws.join("snippet.md"), "# Snippet\n\nDetails here.\n").unwrap();

        let clean_lint = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .args(["--no-config", "--lint", "--deny-warnings"])
            .arg(&ws)
            .output()
            .unwrap();
        assert!(
            clean_lint.status.success(),
            "stdout: {}\nstderr: {}",
            String::from_utf8_lossy(&clean_lint.stdout),
            String::from_utf8_lossy(&clean_lint.stderr)
        );

        // Introduce circular include across workspace files
        fs::write(ws.join("a.md"), "# A\n\n:::include b.md\n").unwrap();
        fs::write(ws.join("b.md"), "# B\n\n:::include a.md\n").unwrap();
        let bad_lint = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .args(["--no-config", "--lint"])
            .arg(&ws)
            .output()
            .unwrap();
        assert!(!bad_lint.status.success());
        let lint_out = String::from_utf8_lossy(&bad_lint.stdout);
        assert!(lint_out.contains("circular-include"), "{lint_out}");
    }
}

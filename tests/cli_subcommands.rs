// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "standard-fences")]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("sorane-mark-{prefix}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn sorane_render() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sorane-render"))
}

#[test]
fn help_overview_and_topics_succeed() {
    let out = sorane_render().arg("help").output().expect("run help");
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).expect("utf8");
    assert!(stdout.contains("Task-oriented commands:"));
    assert!(stdout.contains("sorane-render init"));
    assert!(stdout.contains("Usage: sorane-render"));

    for topic in ["init", "render", "lint", "spec", "slides", "ai", "schema"] {
        let out = sorane_render()
            .args(["help", topic])
            .output()
            .expect("run topic help");
        assert!(out.status.success(), "help {topic} failed");
        let text = String::from_utf8(out.stdout).expect("utf8");
        assert!(
            text.contains(&format!("sorane-render {topic}")),
            "help {topic} missing usage: {text}"
        );
    }

    let bad = sorane_render()
        .args(["help", "nonexistent"])
        .output()
        .expect("run bad help");
    assert!(!bad.status.success());
}

#[test]
fn init_spec_template_lints_cleanly_and_extracts_specs() {
    let dir = TempDir::new("init-spec");
    let out = sorane_render()
        .args(["init", "--template", "spec"])
        .arg(dir.path())
        .output()
        .expect("run init spec");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(dir.path().join("sorane-mark.toml").exists());
    assert!(dir.path().join("spec/overview.md").exists());
    assert!(
        dir.path()
            .join(".github/workflows/sorane-spec-check.yml")
            .exists()
    );
    assert!(dir.path().join(".vscode/extensions.json").exists());

    // Refuses to overwrite without --force.
    let conflict = sorane_render()
        .args(["init", "--template", "spec"])
        .arg(dir.path())
        .output()
        .expect("run init conflict");
    assert!(!conflict.status.success());
    assert!(
        String::from_utf8_lossy(&conflict.stderr).contains("--force"),
        "stderr: {}",
        String::from_utf8_lossy(&conflict.stderr)
    );

    // Succeeds with --force.
    let forced = sorane_render()
        .args(["init", "--template", "spec", "--force"])
        .arg(dir.path())
        .output()
        .expect("run init force");
    assert!(forced.status.success());

    // Scaffolded project lints cleanly under its own config with --deny-warnings.
    let lint = sorane_render()
        .args(["lint", "--deny-warnings"])
        .arg(dir.path().join("spec"))
        .output()
        .expect("run lint on spec template");
    assert!(
        lint.status.success(),
        "lint failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );

    // `spec extract` works on generated overview.
    let extract = sorane_render()
        .args(["spec", "extract"])
        .arg(dir.path().join("spec/overview.md"))
        .output()
        .expect("run spec extract");
    assert!(
        extract.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&extract.stderr)
    );
    let ir: serde_json::Value =
        serde_json::from_slice(&extract.stdout).expect("valid spec IR json");
    assert!(ir.to_string().contains("REQ-AUTH-001"));

    // `spec verify` validates the embedded decision table.
    let verify = sorane_render()
        .args(["spec", "verify"])
        .arg(dir.path().join("spec/overview.md"))
        .output()
        .expect("run spec verify");
    assert!(
        verify.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&verify.stderr)
    );
    let verified: serde_json::Value =
        serde_json::from_slice(&verify.stdout).expect("valid decision verify json");
    assert!(verified.to_string().contains("DT-ACCESS-001"));
}

#[test]
fn init_gov_doc_enforces_audience_isolation_in_render_and_chunks() {
    let dir = TempDir::new("init-gov");
    let out = sorane_render()
        .args(["init", "-t", "gov-doc"])
        .arg(dir.path())
        .output()
        .expect("run init gov-doc");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let lint = sorane_render()
        .args(["lint", "--sarif", "--deny-warnings"])
        .arg(dir.path().join("docs"))
        .output()
        .expect("run gov lint sarif");
    assert!(
        lint.status.success(),
        "gov lint failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );
    let sarif: serde_json::Value = serde_json::from_slice(&lint.stdout).expect("valid sarif");
    assert_eq!(sarif["version"], "2.1.0");

    // Public profile strips internal-only heading and redacts inline secret.
    let public_html = sorane_render()
        .args(["render", "--profile", "public"])
        .arg(dir.path().join("docs/guide.md"))
        .output()
        .expect("render public gov-doc");
    assert!(
        public_html.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&public_html.stderr)
    );
    let html_str = String::from_utf8(public_html.stdout).expect("utf8");
    assert!(!html_str.contains("庁内確認手順"));
    assert!(!html_str.contains("内線 4321"));
    assert!(html_str.contains("[REDACTED]"));

    // Public RAG chunks also exclude internal-only sections.
    let chunks = sorane_render()
        .args(["ai", "chunks", "--profile", "public"])
        .arg(dir.path().join("docs/guide.md"))
        .output()
        .expect("ai chunks public");
    assert!(
        chunks.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&chunks.stderr)
    );
    let jsonl = String::from_utf8(chunks.stdout).expect("utf8");
    assert!(!jsonl.contains("庁内確認手順"));
    assert!(!jsonl.contains("内線 4321"));
    assert!(jsonl.lines().count() >= 1);

    // Internal profile retains internal content.
    let internal_html = sorane_render()
        .args(["render", "--profile", "internal"])
        .arg(dir.path().join("docs/guide.md"))
        .output()
        .expect("render internal gov-doc");
    assert!(internal_html.status.success());
    let internal_str = String::from_utf8(internal_html.stdout).expect("utf8");
    assert!(internal_str.contains("庁内確認手順"));
    assert!(internal_str.contains("内線 4321"));
}

#[test]
fn init_book_and_slides_templates_work_end_to_end() {
    let book_dir = TempDir::new("init-book");
    let out = sorane_render()
        .args(["init", "--template", "book"])
        .arg(book_dir.path())
        .output()
        .expect("init book");
    assert!(out.status.success());
    let lint = sorane_render()
        .args(["lint", "--deny-warnings"])
        .arg(book_dir.path().join("book"))
        .output()
        .expect("lint book");
    assert!(
        lint.status.success(),
        "book lint failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );

    let slides_dir = TempDir::new("init-slides");
    let out = sorane_render()
        .args(["init", "--template", "slides"])
        .arg(slides_dir.path())
        .output()
        .expect("init slides");
    assert!(out.status.success());
    let deck = sorane_render()
        .args(["slides", "--html", "--brand", "Sorane"])
        .arg(slides_dir.path().join("slides/deck.md"))
        .output()
        .expect("render slides");
    assert!(
        deck.status.success(),
        "slides failed: {}",
        String::from_utf8_lossy(&deck.stderr)
    );
    let html = String::from_utf8(deck.stdout).expect("utf8");
    assert!(html.contains("Architecture Review"));
    assert!(html.contains("Sorane"));
}

#[test]
fn schema_ai_and_spec_diff_subcommands_work() {
    let schema = sorane_render()
        .args(["schema", "config"])
        .output()
        .expect("schema config");
    assert!(schema.status.success());
    let parsed: serde_json::Value = serde_json::from_slice(&schema.stdout).expect("schema json");
    assert_eq!(
        parsed["$id"],
        "https://sorane.dev/schemas/sorane-mark.toml.schema.json"
    );

    let dir = TempDir::new("spec-diff");
    let before = dir.path().join("before.md");
    let after = dir.path().join("after.md");
    fs::write(
        &before,
        "---\ntitle: API Spec\n---\n\n:::requirement id=REQ-1\nClients MUST send TLS 1.3.\n:::\n",
    )
    .expect("write before");
    fs::write(
        &after,
        "---\ntitle: API Spec\n---\n\n:::requirement id=REQ-2\nClients MAY send HTTP.\n:::\n",
    )
    .expect("write after");

    let diff = sorane_render()
        .args(["spec", "diff", "--markdown", "--fail-on-breaking"])
        .arg(&before)
        .arg(&after)
        .output()
        .expect("spec diff");
    // Removing REQ-1 is a breaking change -> exits non-zero with markdown report.
    assert!(!diff.status.success());
    let md = String::from_utf8(diff.stdout).expect("utf8");
    assert!(md.contains("REQ-1"));

    let ai_md = sorane_render()
        .args(["ai", "markdown"])
        .arg(&before)
        .output()
        .expect("ai markdown");
    assert!(ai_md.status.success());
    let text = String::from_utf8(ai_md.stdout).expect("utf8");
    assert!(text.contains("TLS 1.3"));
}

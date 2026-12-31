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
            std::env::temp_dir().join(format!("sorane-ref-{prefix}-{}-{id}", std::process::id()));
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

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn sorane_render() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sorane-render"))
}

#[test]
fn workflow_1_verifiable_spec_suite_builds_and_verifies() {
    let wf = repo_root().join("examples/reference-workflows/verifiable-spec-suite");
    let out_dir = TempDir::new("wf1");

    let lint = sorane_render()
        .current_dir(&wf)
        .args([
            "lint",
            "--profile",
            "standards",
            "--deny-warnings",
            "01-overview.md",
            "02-access-policy.md",
        ])
        .output()
        .expect("lint wf1");
    assert!(
        lint.status.success(),
        "wf1 lint failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );

    let verify = sorane_render()
        .current_dir(&wf)
        .args(["spec", "verify", "02-access-policy.md"])
        .output()
        .expect("verify wf1");
    assert!(verify.status.success());
    let report: serde_json::Value = serde_json::from_slice(&verify.stdout).expect("verify json");
    assert_eq!(report["ok"], true);
    assert_eq!(report["tests_passed"], 3);

    let suite = sorane_render()
        .current_dir(&wf)
        .args(["spec", "suite", "spec-suite.toml", "--out-dir"])
        .arg(out_dir.path())
        .output()
        .expect("build spec suite");
    assert!(
        suite.status.success(),
        "spec suite failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&suite.stdout),
        String::from_utf8_lossy(&suite.stderr)
    );
    assert!(out_dir.path().join("publication.json").exists());
    assert!(out_dir.path().join("spec-ir.json").exists());
    assert!(out_dir.path().join("spec-suite.json").exists());
    assert!(out_dir.path().join("llms.txt").exists());
    let suite_meta: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out_dir.path().join("spec-suite.json")).unwrap())
            .expect("spec-suite.json");
    assert!(suite_meta.to_string().contains("token.schema.json"));
}

#[test]
fn workflow_2_audience_safe_rag_blocks_all_internal_and_secret_leaks() {
    let wf = repo_root().join("examples/reference-workflows/audience-safe-rag");

    let lint = sorane_render()
        .current_dir(&wf)
        .args(["lint", "--sarif", "--deny-warnings", "docs/"])
        .output()
        .expect("lint wf2");
    assert!(
        lint.status.success(),
        "wf2 lint failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );

    let public_html = sorane_render()
        .current_dir(&wf)
        .args([
            "render",
            "--profile",
            "public",
            "--standalone",
            "docs/service-guide.md",
        ])
        .output()
        .expect("render wf2 public");
    assert!(public_html.status.success());
    let html = String::from_utf8(public_html.stdout).expect("utf8");
    assert!(!html.contains("庁内障害対応ランブック"));
    assert!(!html.contains("ops.internal.example"));
    assert!(!html.contains("03-5555-0199"));
    assert!(!html.contains("sorane_demo_secret_token_9876543210"));
    assert!(html.contains("[REDACTED]"));

    let public_ai = sorane_render()
        .current_dir(&wf)
        .args([
            "ai",
            "markdown",
            "--profile",
            "public",
            "docs/service-guide.md",
        ])
        .output()
        .expect("ai markdown wf2 public");
    assert!(public_ai.status.success());
    let ai_md = String::from_utf8(public_ai.stdout).expect("utf8");
    assert!(!ai_md.contains("庁内障害対応ランブック"));
    assert!(!ai_md.contains("03-5555-0199"));
    assert!(!ai_md.contains("sorane_demo_secret_token_9876543210"));

    let public_chunks = sorane_render()
        .current_dir(&wf)
        .args([
            "ai",
            "chunks",
            "--profile",
            "public",
            "docs/service-guide.md",
        ])
        .output()
        .expect("chunks wf2 public");
    assert!(public_chunks.status.success());
    let jsonl = String::from_utf8(public_chunks.stdout).expect("utf8");
    assert!(!jsonl.contains("庁内障害対応ランブック"));
    assert!(!jsonl.contains("ops.internal.example"));
    assert!(!jsonl.contains("03-5555-0199"));
    let mut chunk_count = 0usize;
    for line in jsonl.lines() {
        let obj: serde_json::Value = serde_json::from_str(line).expect("chunk jsonl line");
        let text = obj["text"].as_str().expect("chunk text");
        assert!(
            !text.contains("sorane_demo_secret_token_9876543210"),
            "chunk text leaked dotenv secret: {text}"
        );
        chunk_count += 1;
    }
    assert!(chunk_count >= 1);

    let internal_html = sorane_render()
        .current_dir(&wf)
        .args([
            "render",
            "--profile",
            "internal",
            "--standalone",
            "docs/service-guide.md",
        ])
        .output()
        .expect("render wf2 internal");
    assert!(internal_html.status.success());
    let internal = String::from_utf8(internal_html.stdout).expect("utf8");
    assert!(internal.contains("庁内障害対応ランブック"));
    assert!(internal.contains("03-5555-0199"));
    // Even in internal mode, literal API key in dotenv preview remains masked by default.
    assert!(!internal.contains("sorane_demo_secret_token_9876543210"));
}

#[test]
fn workflow_3_jp_single_source_publishing_generates_webpub_and_slides() {
    let wf = repo_root().join("examples/reference-workflows/jp-single-source-publishing");
    let out_dir = TempDir::new("wf3");

    let lint = sorane_render()
        .current_dir(&wf)
        .args([
            "lint",
            "--profile",
            "gov-accessible",
            "--deny-warnings",
            "manuscript/",
            "slides/",
        ])
        .output()
        .expect("lint wf3");
    assert!(
        lint.status.success(),
        "wf3 lint failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );

    let book = sorane_render()
        .current_dir(&wf)
        .args(["render", "--vivliostyle", "--out-dir"])
        .arg(out_dir.path())
        .arg("manuscript/")
        .output()
        .expect("render wf3 book");
    assert!(
        book.status.success(),
        "wf3 book failed: {}",
        String::from_utf8_lossy(&book.stderr)
    );
    assert!(out_dir.path().join("publication.json").exists());

    let slides = sorane_render()
        .current_dir(&wf)
        .args([
            "slides",
            "--html",
            "--theme",
            "light",
            "--brand",
            "Sorane Docs",
            "--doc-id",
            "PUB-2026-01",
            "slides/briefing.md",
        ])
        .output()
        .expect("render wf3 slides");
    assert!(
        slides.status.success(),
        "slides failed: {}",
        String::from_utf8_lossy(&slides.stderr)
    );
    let deck_html = String::from_utf8(slides.stdout).expect("utf8");
    assert!(deck_html.contains("デジタル手続ガイドライン"));
    assert!(deck_html.contains("PUB-2026-01"));
}

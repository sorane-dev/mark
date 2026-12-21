// SPDX-License-Identifier: MIT OR Apache-2.0

use std::process::Command;

use sorane_mark::{DiskFenceCache, FenceCache};

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_temp_dir(name: &str) -> TempDirGuard {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sorane-mark-{name}-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    TempDirGuard(dir)
}

#[test]
fn disk_fence_cache_persists_validates_keys_and_clears() {
    let tmp = make_temp_dir("disk-cache");
    let cache_dir = tmp.0.join("cache");
    let unrelated = cache_dir.join("keep.txt");

    {
        let mut cache = DiskFenceCache::open(&cache_dir).unwrap();
        assert_eq!(cache.dir(), cache_dir.as_path());
        std::fs::write(&unrelated, "keep").unwrap();

        assert_eq!(cache.get("deadbeef01"), None);
        assert_eq!(cache.misses(), 1);
        assert_eq!(cache.hits(), 0);

        cache.insert("deadbeef01".into(), "<svg>cached</svg>".into());
        assert!(cache_dir.join("de/deadbeef01.html").is_file());

        cache.insert("../escape".into(), "bad".into());
        cache.insert("nested/key".into(), "bad".into());
        cache.insert(String::new(), "bad".into());
        assert_eq!(cache.get("../escape"), None);
        assert!(!tmp.0.join("escape.html").exists());
    }

    let mut reopened = DiskFenceCache::open(&cache_dir).unwrap();
    assert_eq!(
        reopened.get("deadbeef01").as_deref(),
        Some("<svg>cached</svg>")
    );
    assert_eq!(reopened.hits(), 1);
    assert_eq!(reopened.misses(), 0);

    reopened.clear().unwrap();
    assert_eq!(reopened.hits(), 0);
    assert_eq!(reopened.misses(), 0);
    assert_eq!(reopened.get("deadbeef01"), None);
    assert_eq!(std::fs::read_to_string(&unrelated).unwrap(), "keep");
}

#[test]
fn cli_cache_dir_and_config_cache_reuse_fences_and_validate_conflicts() {
    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let tmp = make_temp_dir("cli-cache");
    let doc_path = tmp.0.join("doc.md");
    std::fs::write(
        &doc_path,
        "# Cached Doc\n\n```qr\nhttps://sorane.dev\n```\n",
    )
    .unwrap();

    let cache_dir = tmp.0.join("cli-cache");
    let first = Command::new(bin)
        .args(["--no-config", "--cache-dir"])
        .arg(&cache_dir)
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(cache_dir.is_dir());
    let has_cached_html = std::fs::read_dir(&cache_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|shard| shard.path().is_dir());
    assert!(has_cached_html, "expected shard subdir inside cache_dir");

    let second = Command::new(bin)
        .args(["--no-config", "--cache-dir"])
        .arg(&cache_dir)
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(second.status.success());
    assert_eq!(first.stdout, second.stdout);

    let cfg_path = tmp.0.join("sorane-mark.toml");
    let skipped_cache = tmp.0.join("skipped-cache");
    std::fs::write(&cfg_path, "cache_dir = \"skipped-cache\"\n").unwrap();
    let out_dir = tmp.0.join("out");
    let no_cache_out = Command::new(bin)
        .arg("--config")
        .arg(&cfg_path)
        .arg("--no-cache")
        .arg("--out-dir")
        .arg(&out_dir)
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(
        no_cache_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&no_cache_out.stderr)
    );
    assert!(!skipped_cache.exists());

    let cfg_cache_out = Command::new(bin)
        .arg("--config")
        .arg(&cfg_path)
        .arg("--out-dir")
        .arg(tmp.0.join("out2"))
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(cfg_cache_out.status.success());
    assert!(skipped_cache.is_dir());

    let conflict = Command::new(bin)
        .args(["--no-config", "--cache-dir"])
        .arg(&cache_dir)
        .arg("--no-cache")
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(!conflict.status.success());

    let lint_conflict = Command::new(bin)
        .args(["--no-config", "--cache-dir"])
        .arg(&cache_dir)
        .arg("--lint")
        .arg(&doc_path)
        .output()
        .unwrap();
    assert!(!lint_conflict.status.success());
}

#[test]
fn release_workflow_covers_targets_checksums_and_npm_packaging() {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let release_yml = std::fs::read_to_string(manifest_dir.join(".github/workflows/release.yml"))
        .expect("release workflow exists");
    for target in [
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "x86_64-apple-darwin",
        "x86_64-pc-windows-msvc",
    ] {
        assert!(release_yml.contains(target), "missing target {target}");
    }
    assert!(release_yml.contains("SHA256SUMS.txt"));
    assert!(release_yml.contains("gh release create"));
    assert!(release_yml.contains("ENABLE_NPM_PUBLISH"));
    assert!(release_yml.contains("npm publish --provenance --access public"));
    assert!(!release_yml.contains("sorane-mark-* *.tgz"));
    assert!(release_yml.contains("--remap-path-prefix"));
    assert!(release_yml.contains("scripts/check-binary-paths.sh"));

    let ci_yml = std::fs::read_to_string(manifest_dir.join(".github/workflows/ci.yml"))
        .expect("ci workflow exists");
    assert!(ci_yml.contains("--remap-path-prefix"));
    assert!(ci_yml.contains("scripts/check-binary-paths.sh"));
}

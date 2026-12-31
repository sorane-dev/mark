// SPDX-License-Identifier: MIT OR Apache-2.0

//! Architectural invariant tests guarding ADR-001 crate-split readiness and security boundaries.

use std::{
    fs,
    path::{Path, PathBuf},
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn walk_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            walk_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn all_crate_and_binary_roots_forbid_unsafe_code() {
    let root = repo_root();
    let entrypoints = [
        "src/lib.rs",
        "src/bin/sorane-render.rs",
        "src/bin/sorane-preview.rs",
        "src/bin/sorane-lsp.rs",
        "src/bin/sorane-mcp.rs",
    ];
    for rel in entrypoints {
        let src = fs::read_to_string(root.join(rel))
            .unwrap_or_else(|e| panic!("failed to read {rel}: {e}"));
        assert!(
            src.contains("#![forbid(unsafe_code)]"),
            "{rel} must enforce #![forbid(unsafe_code)]"
        );
    }
}

#[test]
fn core_references_to_spec_module_stay_confined_to_known_seam_files() {
    // ADR-001 Stage B readiness: keep core -> spec coupling strictly limited to the
    // four documented dispatch seams so `src/spec/` remains cleanly extractable.
    let root = repo_root();
    let src_dir = root.join("src");
    let mut files = Vec::new();
    walk_rs_files(&src_dir, &mut files);

    let allowed_seams = [
        "src/analysis/spec_extract.rs",
        "src/chunk/text.rs",
        "src/fence.rs",
    ];

    let mut unexpected = Vec::new();
    for path in files {
        let rel = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "src/spec.rs"
            || rel.starts_with("src/spec/")
            || rel == "src/lib.rs"
            || rel.starts_with("src/bin/")
            || allowed_seams.contains(&rel.as_str())
        {
            continue;
        }
        let body = fs::read_to_string(&path).expect("read rs file");
        if body.contains("crate::spec::") {
            unexpected.push(rel);
        }
    }

    assert!(
        unexpected.is_empty(),
        "new direct `crate::spec::` dependencies violate ADR-001 seam confinement: {unexpected:?}"
    );
}

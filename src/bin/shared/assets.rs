// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::BTreeMap,
    fs,
    io::Read as _,
    path::{Path, PathBuf},
    sync::Mutex,
};

use sorane_mark::{AssetResolver, is_safe_relative_asset_path, resolve_document_assets};

use super::CliResult;

const MAX_CLI_FENCE_SRC_BYTES: usize = 512 * 1024;

struct FsAssetResolver {
    root: PathBuf,
    canon_root: PathBuf,
    loaded_paths: Mutex<Vec<PathBuf>>,
}

impl AssetResolver for FsAssetResolver {
    fn read_utf8(&self, rel_path: &str) -> Result<Option<String>, String> {
        let Some(safe_rel) = is_safe_relative_asset_path(rel_path) else {
            return Ok(None);
        };
        let candidate = self.root.join(&safe_rel);
        let Ok(canon) = fs::canonicalize(&candidate) else {
            return Ok(None);
        };
        if !canon.starts_with(&self.canon_root) || !canon.is_file() {
            return Ok(None);
        }
        let file = fs::File::open(&canon)
            .map_err(|err| format!("failed to open {}: {err}", candidate.display()))?;
        let mut buf = Vec::new();
        file.take((MAX_CLI_FENCE_SRC_BYTES as u64).saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|err| format!("failed to read {}: {err}", candidate.display()))?;
        if buf.len() > MAX_CLI_FENCE_SRC_BYTES {
            return Err(format!(
                "external fence asset {} exceeds {MAX_CLI_FENCE_SRC_BYTES} bytes",
                candidate.display()
            ));
        }
        let text = String::from_utf8(buf).map_err(|err| {
            format!(
                "external fence asset {} is not UTF-8: {err}",
                candidate.display()
            )
        })?;
        if let Ok(mut paths) = self.loaded_paths.lock() {
            paths.push(canon);
        }
        Ok(Some(text))
    }
}

/// Resolve root-confined external fence `src="..."` assets referenced in `source`,
/// inserting loaded contents into `includes` and returning the canonical paths read.
pub(crate) fn resolve_fence_src_assets(
    source: &str,
    base_dir: &Path,
    includes: &mut BTreeMap<String, String>,
) -> CliResult<Vec<PathBuf>> {
    if !source.contains("src=") || !base_dir.is_dir() {
        return Ok(Vec::new());
    }
    let Ok(canon_root) = fs::canonicalize(base_dir) else {
        return Ok(Vec::new());
    };
    let resolver = FsAssetResolver {
        root: base_dir.to_path_buf(),
        canon_root,
        loaded_paths: Mutex::new(Vec::new()),
    };
    let loaded = resolve_document_assets(source, &resolver)?;
    for (key, val) in loaded.includes {
        includes.entry(key).or_insert(val);
    }
    let mut watched = resolver
        .loaded_paths
        .into_inner()
        .unwrap_or_else(|p| p.into_inner());
    watched.sort();
    watched.dedup();
    Ok(watched)
}

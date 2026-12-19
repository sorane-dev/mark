// SPDX-License-Identifier: MIT OR Apache-2.0

//! Host-agnostic local asset loading (`vars_file`, `vars_files`, `:::include`, `{{include:...}}`)
//! and upward `sorane-mark.toml` discovery.

use std::{
    collections::{BTreeMap, HashSet},
    error::Error,
    fmt,
};

use serde_json::Value;

use crate::{MetadataFormat, parse_metadata};

const MAX_INCLUDE_DEPTH: usize = 8;
const MAX_TOTAL_ASSET_BYTES: usize = 4 * 1024 * 1024;
#[cfg(not(target_arch = "wasm32"))]
const MAX_SINGLE_FILE_BYTES: u64 = 2 * 1024 * 1024;

/// Error returned while reading or validating document assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetError(String);

impl AssetError {
    /// Construct an [`AssetError`] with a human-readable message.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for AssetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for AssetError {}

/// Virtual or filesystem-backed UTF-8 asset loader used by [`resolve_document_assets`].
pub trait AssetResolver {
    /// Read a safe relative asset path as UTF-8, or return `Ok(None)` if not found.
    fn read_utf8(&self, rel_path: &str) -> Result<Option<String>, String>;
}

/// Variables and Markdown include snippets loaded for a source document.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct LoadedAssets {
    pub vars: BTreeMap<String, Value>,
    pub includes: BTreeMap<String, String>,
}

/// Validate and normalize a relative asset path (`vars_file`, `:::include`, `{{include:...}}`).
///
/// Strips any leading `./` segments and rejects empty strings, absolute paths,
/// parent traversal (`..`), backslashes, control characters, and URI/drive colons.
pub fn is_safe_relative_asset_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed
            .chars()
            .any(|c| c.is_ascii_control() || c == '\\' || c == ':')
    {
        return None;
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        match seg {
            "" | "." => continue,
            ".." => return None,
            other => parts.push(other),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Resolve front matter `vars_file`/`vars_files` and recursive `:::include`/`{{include:...}}`
/// snippets for `source` using a caller-supplied [`AssetResolver`].
pub fn resolve_document_assets(
    source: &str,
    resolver: &dyn AssetResolver,
) -> Result<LoadedAssets, AssetError> {
    let mut assets = LoadedAssets::default();
    let mut total_bytes = 0usize;

    let (meta, fm_end) =
        crate::metadata::front_matter(source).map_err(|err| AssetError::new(err.to_string()))?;
    if let Some(meta) = meta {
        let mut var_paths = Vec::new();
        for key in ["vars_file", "vars_files"] {
            if let Some(val) = meta.values.get(key) {
                match val {
                    Value::String(s) => var_paths.push(s.as_str()),
                    Value::Array(arr) => {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                var_paths.push(s);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for raw_path in var_paths {
            let Some(rel) = is_safe_relative_asset_path(raw_path) else {
                continue;
            };
            let Some(content) = resolver.read_utf8(&rel).map_err(AssetError::new)? else {
                continue;
            };
            total_bytes = total_bytes.saturating_add(content.len());
            if total_bytes > MAX_TOTAL_ASSET_BYTES {
                return Err(AssetError::new("resolved assets exceed 4 MiB limit"));
            }
            let ext = rel
                .rsplit('.')
                .next()
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            let parsed: Option<BTreeMap<String, Value>> = match ext.as_str() {
                "json" => serde_json::from_str(&content).ok(),
                "toml" => parse_metadata(&content, MetadataFormat::Toml)
                    .ok()
                    .map(|m| m.values),
                _ => parse_metadata(&content, MetadataFormat::Yaml)
                    .ok()
                    .map(|m| m.values),
            };
            if let Some(map) = parsed {
                for (k, v) in map {
                    assets.vars.insert(k, v);
                }
            }
        }
    }

    let body = &source[fm_end..];
    let mut visited = HashSet::new();
    collect_includes_recursive(
        body,
        resolver,
        0,
        &mut visited,
        &mut assets.includes,
        &mut total_bytes,
    )?;

    Ok(assets)
}

fn collect_includes_recursive(
    source: &str,
    resolver: &dyn AssetResolver,
    depth: usize,
    visited: &mut HashSet<String>,
    includes: &mut BTreeMap<String, String>,
    total_bytes: &mut usize,
) -> Result<(), AssetError> {
    if depth >= MAX_INCLUDE_DEPTH
        || (!source.contains(":::")
            && !source.contains("{{include:")
            && !source.contains("{{ include:"))
    {
        return Ok(());
    }
    let mut fence = crate::util::MarkdownFenceScanner::default();
    for line in source.lines() {
        let stripped = line.trim_end_matches(['\r', '\n']);
        if matches!(
            fence.step(stripped),
            crate::util::FenceState::Inside
                | crate::util::FenceState::Opened
                | crate::util::FenceState::Closed
        ) {
            continue;
        }
        let trimmed = stripped.trim();
        if let Some(raw_path) = extract_block_include_path(trimmed) {
            load_include_entry(raw_path, resolver, depth, visited, includes, total_bytes)?;
        }
        let mut rest = trimmed;
        while let Some(pos) = rest.find("{{") {
            let after = &rest[pos + 2..];
            let Some(close) = after.find("}}") else {
                break;
            };
            let inside = after[..close].trim();
            if let Some(raw_path) = inside.strip_prefix("include:") {
                let path = raw_path.trim();
                load_include_entry(path, resolver, depth, visited, includes, total_bytes)?;
            }
            rest = &after[close + 2..];
        }
    }
    Ok(())
}

fn extract_block_include_path(trimmed: &str) -> Option<&str> {
    if !trimmed.starts_with(":::") {
        return None;
    }
    let after = trimmed.trim_start_matches(':').trim_start();
    let rest = after
        .strip_prefix("include")
        .or_else(|| after.strip_prefix("INCLUDE"))?;
    let path = rest.strip_prefix(char::is_whitespace)?.trim();
    let path = path
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| path.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(path);
    (!path.is_empty()).then_some(path)
}

fn load_include_entry(
    raw_path: &str,
    resolver: &dyn AssetResolver,
    depth: usize,
    visited: &mut HashSet<String>,
    includes: &mut BTreeMap<String, String>,
    total_bytes: &mut usize,
) -> Result<(), AssetError> {
    let Some(rel) = is_safe_relative_asset_path(raw_path) else {
        return Ok(());
    };
    if !visited.insert(rel.clone()) {
        return Ok(());
    }
    let Some(content) = resolver.read_utf8(&rel).map_err(AssetError::new)? else {
        return Ok(());
    };
    *total_bytes = total_bytes.saturating_add(content.len());
    if *total_bytes > MAX_TOTAL_ASSET_BYTES {
        return Err(AssetError::new("resolved assets exceed 4 MiB limit"));
    }
    let nested = content.clone();
    includes.insert(raw_path.trim().to_owned(), content.clone());
    includes.entry(rel).or_insert(content);
    collect_includes_recursive(&nested, resolver, depth + 1, visited, includes, total_bytes)
}

/// Filesystem-backed [`AssetResolver`] confined strictly to a root directory.
#[cfg(not(target_arch = "wasm32"))]
pub struct FsAssetResolver {
    base_dir: std::path::PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl FsAssetResolver {
    /// Create a confined resolver rooted at `base_dir`.
    pub fn new(base_dir: impl Into<std::path::PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl AssetResolver for FsAssetResolver {
    fn read_utf8(&self, rel_path: &str) -> Result<Option<String>, String> {
        use std::fs;

        let Some(clean) = is_safe_relative_asset_path(rel_path) else {
            return Ok(None);
        };
        let Ok(base_canon) = fs::canonicalize(&self.base_dir) else {
            return Ok(None);
        };
        let candidate = base_canon.join(&clean);
        let Ok(meta) = fs::symlink_metadata(&candidate) else {
            return Ok(None);
        };
        if !meta.file_type().is_file() && !meta.file_type().is_symlink() {
            return Ok(None);
        }
        let Ok(canon) = fs::canonicalize(&candidate) else {
            return Ok(None);
        };
        if !canon.starts_with(&base_canon) {
            return Err(format!("asset path escapes base directory: {rel_path}"));
        }
        let real_meta = fs::metadata(&canon).map_err(|e| e.to_string())?;
        if !real_meta.is_file() {
            return Ok(None);
        }
        if real_meta.len() > MAX_SINGLE_FILE_BYTES {
            return Err(format!("asset file exceeds 2 MiB limit: {rel_path}"));
        }
        fs::read_to_string(&canon)
            .map(Some)
            .map_err(|e| e.to_string())
    }
}

/// Discover and parse the nearest `sorane-mark.toml` (or `.sorane-mark.toml`) walking upward
/// from `start_dir`, stopping at `.git`, `HOME`/`USERPROFILE`, temp directory, or UID boundary.
#[cfg(not(target_arch = "wasm32"))]
pub fn discover_project_config(
    start_dir: &std::path::Path,
) -> Result<Option<(std::path::PathBuf, crate::ProjectConfig)>, crate::ConfigError> {
    use std::{env, fs, path::PathBuf};

    let abs_start = if start_dir.is_absolute() {
        start_dir.to_path_buf()
    } else {
        match env::current_dir() {
            Ok(cwd) => cwd.join(start_dir),
            Err(_) => return Ok(None),
        }
    };
    let mut dir = if abs_start.is_file() {
        match abs_start.parent() {
            Some(parent) => parent.to_path_buf(),
            None => return Ok(None),
        }
    } else {
        abs_start
    };
    let raw_temp = env::temp_dir();
    let canon_temp = fs::canonicalize(&raw_temp).ok();
    let home_dir = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    #[cfg(unix)]
    let expected_uid = {
        use std::os::unix::fs::MetadataExt as _;
        fs::metadata(&dir)
            .ok()
            .or_else(|| dir.parent().and_then(|p| fs::metadata(p).ok()))
            .map(|m| m.uid())
    };

    loop {
        if dir.parent().is_none() || dir == raw_temp {
            break;
        }
        if let Some(ref ct) = canon_temp
            && (dir == *ct || fs::canonicalize(&dir).ok().as_deref() == Some(ct.as_path()))
        {
            break;
        }
        #[cfg(unix)]
        if let Some(uid) = expected_uid {
            use std::os::unix::fs::MetadataExt as _;
            if fs::metadata(&dir).ok().is_some_and(|m| m.uid() != uid) {
                break;
            }
        }
        for name in ["sorane-mark.toml", ".sorane-mark.toml"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                let text = fs::read_to_string(&candidate).map_err(|e| {
                    crate::ConfigError::new(format!("{}: {e}", candidate.display()))
                })?;
                let cfg = crate::ProjectConfig::from_toml(&text)?;
                return Ok(Some((candidate, cfg)));
            }
        }
        if dir.join(".git").exists() || home_dir.as_deref().is_some_and(|home| dir == home) {
            break;
        }
        if !dir.pop() {
            break;
        }
    }
    Ok(None)
}

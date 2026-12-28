// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    fs,
    path::{Path, PathBuf},
};

use sorane_mark::ProjectConfig;

use super::{
    CliResult,
    paths::{is_markdown_file, is_skipped_dir_name, normalize_display_path, parent_dir_or_dot},
};

pub(crate) struct LoadedProjectConfig {
    pub(crate) config: ProjectConfig,
    pub(crate) dir: PathBuf,
}

impl LoadedProjectConfig {
    pub(crate) fn resolve_confined_path(&self, raw: &str) -> CliResult<PathBuf> {
        use std::path::Component;

        if raw.trim().is_empty() {
            return Err("configuration path cannot be empty".into());
        }
        let candidate = Path::new(raw);
        if candidate.is_absolute() {
            return Err(format!("configuration path cannot be absolute: {raw}").into());
        }
        let mut rel = PathBuf::new();
        let mut depth = 0usize;
        for comp in candidate.components() {
            match comp {
                Component::Normal(part) => {
                    rel.push(part);
                    depth += 1;
                }
                Component::CurDir => {}
                Component::ParentDir => {
                    if depth == 0 {
                        return Err(
                            format!("configuration path escapes project directory: {raw}").into(),
                        );
                    }
                    rel.pop();
                    depth -= 1;
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(format!("configuration path cannot be rooted: {raw}").into());
                }
            }
        }
        let base_canon = fs::canonicalize(&self.dir)?;
        let joined = self.dir.join(&rel);
        for anc in joined.ancestors() {
            if fs::symlink_metadata(anc).is_ok() {
                let canon = fs::canonicalize(anc)?;
                if !canon.starts_with(&base_canon) {
                    return Err(format!(
                        "configuration path escapes project directory via symlink: {raw}"
                    )
                    .into());
                }
                break;
            }
        }
        Ok(joined)
    }

    pub(crate) fn apply_profile(&self, profile: Option<&str>) -> CliResult<Self> {
        match profile {
            Some(name) => Ok(Self {
                config: self.config.resolve_profile(name)?,
                dir: self.dir.clone(),
            }),
            None => Ok(Self {
                config: self.config.clone(),
                dir: self.dir.clone(),
            }),
        }
    }
}

pub(crate) fn load_project_config_with_profile(
    explicit: Option<&Path>,
    no_config: bool,
    profile: Option<&str>,
    start_dir: &Path,
) -> CliResult<Option<LoadedProjectConfig>> {
    let loaded = load_project_config(explicit, no_config, start_dir)?;
    match (loaded, profile) {
        (Some(cfg), Some(name)) => Ok(Some(cfg.apply_profile(Some(name))?)),
        (None, Some(name)) => {
            Err(format!("--profile '{name}' requires a sorane-mark.toml configuration file").into())
        }
        (other, None) => Ok(other),
    }
}

pub(crate) fn load_vars_file(
    path: &Path,
    vars: &mut std::collections::BTreeMap<String, serde_json::Value>,
) -> CliResult<()> {
    let raw_vars = fs::read_to_string(path)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let map: std::collections::BTreeMap<String, serde_json::Value> = match ext.as_deref() {
        Some("json") => serde_json::from_str(&raw_vars)?,
        Some("toml") => {
            sorane_mark::parse_metadata(&raw_vars, sorane_mark::MetadataFormat::Toml)?.values
        }
        _ => sorane_mark::parse_metadata(&raw_vars, sorane_mark::MetadataFormat::Yaml)?.values,
    };
    for (k, v) in map {
        vars.insert(k, v);
    }
    Ok(())
}

const MAX_INCLUDE_DIR_DEPTH: usize = 16;
const MAX_INCLUDE_DIR_FILES: usize = 2048;
const MAX_INCLUDE_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_INCLUDE_TOTAL_BYTES: usize = 32 * 1024 * 1024;

pub(crate) fn load_includes_from_dir(
    root: &Path,
    dir: &Path,
    includes: &mut std::collections::BTreeMap<String, String>,
) -> CliResult<()> {
    let mut total_bytes = 0usize;
    load_includes_from_dir_bounded(root, dir, includes, 0, &mut total_bytes)
}

fn load_includes_from_dir_bounded(
    root: &Path,
    dir: &Path,
    includes: &mut std::collections::BTreeMap<String, String>,
    depth: usize,
    total_bytes: &mut usize,
) -> CliResult<()> {
    if depth >= MAX_INCLUDE_DIR_DEPTH
        || includes.len() >= MAX_INCLUDE_DIR_FILES
        || *total_bytes >= MAX_INCLUDE_TOTAL_BYTES
    {
        return Ok(());
    }
    let read_dir = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(err) if dir != root => {
            eprintln!(
                "warning: skipping unreadable include directory {}: {err}",
                dir.display()
            );
            return Ok(());
        }
        Err(err) => return Err(err.into()),
    };
    let mut entries = Vec::new();
    for item in read_dir {
        match item {
            Ok(entry) => entries.push(entry),
            Err(err) => {
                eprintln!(
                    "warning: skipping unreadable include entry in {}: {err}",
                    dir.display()
                );
            }
        }
    }
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if includes.len() >= MAX_INCLUDE_DIR_FILES || *total_bytes >= MAX_INCLUDE_TOTAL_BYTES {
            break;
        }
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(err) => {
                eprintln!(
                    "warning: skipping unreadable include {}: {err}",
                    path.display()
                );
                continue;
            }
        };
        if file_type.is_dir() {
            if !is_skipped_dir_name(&entry.file_name()) {
                load_includes_from_dir_bounded(root, &path, includes, depth + 1, total_bytes)?;
            }
        } else if file_type.is_file() && is_markdown_file(&path) {
            if fs::metadata(&path)
                .map(|m| m.len() > MAX_INCLUDE_FILE_BYTES)
                .unwrap_or(true)
            {
                continue;
            }
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let key = normalize_display_path(rel);
            let content = match fs::read_to_string(&path) {
                Ok(content) => content,
                Err(err) => {
                    eprintln!(
                        "warning: skipping unreadable include {}: {err}",
                        path.display()
                    );
                    continue;
                }
            };
            if content.len() as u64 > MAX_INCLUDE_FILE_BYTES
                || total_bytes.saturating_add(content.len()) > MAX_INCLUDE_TOTAL_BYTES
            {
                continue;
            }
            *total_bytes = total_bytes.saturating_add(content.len());
            includes.entry(key).or_insert(content);
        }
    }
    Ok(())
}

pub(crate) fn load_project_config(
    explicit: Option<&Path>,
    no_config: bool,
    start_dir: &Path,
) -> CliResult<Option<LoadedProjectConfig>> {
    if no_config {
        return Ok(None);
    }
    match explicit {
        Some(path) => {
            if !path.is_file() {
                return Err(format!("config file not found: {}", path.display()).into());
            }
            let text = fs::read_to_string(path)?;
            let config = ProjectConfig::from_toml(&text)?;
            let dir = parent_dir_or_dot(path).to_path_buf();
            Ok(Some(LoadedProjectConfig { config, dir }))
        }
        None => {
            let Some((config_path, config)) = sorane_mark::discover_project_config(start_dir)?
            else {
                return Ok(None);
            };
            let dir = parent_dir_or_dot(&config_path).to_path_buf();
            Ok(Some(LoadedProjectConfig { config, dir }))
        }
    }
}

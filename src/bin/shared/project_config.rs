// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use sorane_mark::ProjectConfig;

pub(crate) struct LoadedProjectConfig {
    pub(crate) config: ProjectConfig,
    pub(crate) dir: PathBuf,
}

impl LoadedProjectConfig {
    #[allow(dead_code)]
    pub(crate) fn resolve_path(&self, raw: &str) -> PathBuf {
        let candidate = Path::new(raw);
        if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.dir.join(candidate)
        }
    }

    #[allow(dead_code)]
    pub(crate) fn resolve_confined_path(
        &self,
        raw: &str,
    ) -> Result<PathBuf, Box<dyn Error + Send + Sync>> {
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

    #[allow(dead_code)]
    pub(crate) fn apply_profile(
        &self,
        profile: Option<&str>,
    ) -> Result<Self, Box<dyn Error + Send + Sync>> {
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

#[allow(dead_code)]
pub(crate) fn load_project_config_with_profile(
    explicit: Option<&Path>,
    no_config: bool,
    profile: Option<&str>,
    start_dir: &Path,
) -> Result<Option<LoadedProjectConfig>, Box<dyn Error + Send + Sync>> {
    let loaded = load_project_config(explicit, no_config, start_dir)?;
    match (loaded, profile) {
        (Some(cfg), Some(name)) => Ok(Some(cfg.apply_profile(Some(name))?)),
        (None, Some(name)) => {
            Err(format!("--profile '{name}' requires a sorane-mark.toml configuration file").into())
        }
        (other, None) => Ok(other),
    }
}

#[allow(dead_code)]
pub(crate) fn load_vars_file(
    path: &Path,
    vars: &mut std::collections::BTreeMap<String, serde_json::Value>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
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

#[allow(dead_code)]
fn is_skipped_include_dir(name: &std::ffi::OsStr) -> bool {
    let lossy = name.to_string_lossy();
    lossy.starts_with('.') || matches!(lossy.as_ref(), "target" | "node_modules")
}

#[allow(dead_code)]
fn is_markdown_include_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

#[allow(dead_code)]
fn normalize_include_key(rel: &Path) -> String {
    let replaced = rel.to_string_lossy().replace('\\', "/");
    replaced.strip_prefix("./").unwrap_or(&replaced).to_string()
}

#[allow(dead_code)]
pub(crate) fn load_includes_from_dir(
    root: &Path,
    dir: &Path,
    includes: &mut std::collections::BTreeMap<String, String>,
) -> Result<(), Box<dyn Error + Send + Sync>> {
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
            if !is_skipped_include_dir(&entry.file_name()) {
                load_includes_from_dir(root, &path, includes)?;
            }
        } else if file_type.is_file() && is_markdown_include_file(&path) {
            let rel = path.strip_prefix(root).unwrap_or(&path);
            let key = normalize_include_key(rel);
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
            includes
                .entry(key.clone())
                .or_insert_with(|| content.clone());
            includes.entry(format!("./{key}")).or_insert(content);
        }
    }
    Ok(())
}

pub(crate) fn load_project_config(
    explicit: Option<&Path>,
    no_config: bool,
    start_dir: &Path,
) -> Result<Option<LoadedProjectConfig>, Box<dyn Error + Send + Sync>> {
    if no_config {
        return Ok(None);
    }
    let config_path = match explicit {
        Some(path) => {
            if !path.is_file() {
                return Err(format!("config file not found: {}", path.display()).into());
            }
            path.to_path_buf()
        }
        None => {
            let Some(found) = find_config_upward(start_dir) else {
                return Ok(None);
            };
            found
        }
    };
    let text = fs::read_to_string(&config_path)?;
    let config = ProjectConfig::from_toml(&text)?;
    let dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    Ok(Some(LoadedProjectConfig { config, dir }))
}

fn find_config_upward(start_dir: &Path) -> Option<PathBuf> {
    let abs_start = if start_dir.is_absolute() {
        start_dir.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(start_dir)
    };
    let mut dir = if abs_start.is_file() {
        abs_start.parent()?.to_path_buf()
    } else {
        abs_start
    };
    let raw_temp = std::env::temp_dir();
    let canon_temp = fs::canonicalize(&raw_temp).ok();
    let home_dir = std::env::var_os("HOME").map(PathBuf::from);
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
                return Some(candidate);
            }
        }
        if dir.join(".git").exists() || home_dir.as_deref().is_some_and(|home| dir == home) {
            break;
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

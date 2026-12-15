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
    loop {
        for name in ["sorane-mark.toml", ".sorane-mark.toml"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

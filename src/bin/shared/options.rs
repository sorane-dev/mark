// SPDX-License-Identifier: MIT OR Apache-2.0

use std::path::{Path, PathBuf};

use sorane_mark::RenderOptions;

use super::{
    CliResult,
    project_config::{LoadedProjectConfig, load_vars_file},
};

pub(crate) fn parse_targets_arg(raw: &str, out: &mut Vec<String>) {
    for part in raw.split(',') {
        let t = part.trim().to_ascii_lowercase();
        if !t.is_empty() && !out.contains(&t) {
            out.push(t);
        }
    }
}

pub(crate) fn validate_common_flag_conflicts(
    has_config: bool,
    no_config: bool,
    has_profile: bool,
    has_cache_dir: bool,
    no_cache: bool,
) -> CliResult<()> {
    if has_config && no_config {
        return Err("--config and --no-config cannot be used together".into());
    }
    if has_profile && no_config {
        return Err("--profile and --no-config cannot be used together".into());
    }
    if has_cache_dir && no_cache {
        return Err("--cache-dir and --no-cache cannot be used together".into());
    }
    Ok(())
}

pub(crate) fn resolve_cache_dir(
    no_cache: bool,
    cli_cache_dir: Option<&Path>,
    loaded_cfg: Option<&LoadedProjectConfig>,
) -> CliResult<Option<PathBuf>> {
    if no_cache {
        Ok(None)
    } else if let Some(dir) = cli_cache_dir {
        Ok(Some(dir.to_path_buf()))
    } else {
        loaded_cfg
            .and_then(|loaded| loaded.config.cache_dir.as_deref().map(|dir| (loaded, dir)))
            .map(|(loaded, dir)| loaded.resolve_confined_path(dir))
            .transpose()
    }
}

pub(crate) fn resolve_include_dir(
    cli_include_dir: Option<&Path>,
    loaded_cfg: Option<&LoadedProjectConfig>,
) -> CliResult<Option<PathBuf>> {
    match cli_include_dir {
        Some(dir) => Ok(Some(dir.to_path_buf())),
        None => loaded_cfg
            .and_then(|loaded| {
                loaded
                    .config
                    .include_dir
                    .as_deref()
                    .map(|dir| (loaded, dir))
            })
            .map(|(loaded, dir)| loaded.resolve_confined_path(dir))
            .transpose(),
    }
}

fn assemble_render_options_inner<E>(
    cli_options: Option<RenderOptions>,
    loaded_cfg: Option<&LoadedProjectConfig>,
    highlight: bool,
    cli_targets: &[String],
    cli_vars_files: &[PathBuf],
    mut on_vars_err: impl FnMut(String) -> Result<(), E>,
) -> Result<RenderOptions, E> {
    let has_cli_options = cli_options.is_some();
    let mut options = cli_options
        .or_else(|| loaded_cfg.and_then(|c| c.config.options.clone()))
        .unwrap_or_default();
    if highlight {
        options.highlight_code = true;
    }
    if !cli_targets.is_empty() {
        options.targets = cli_targets.to_vec();
    }
    let cli_opts_vars = has_cli_options.then(|| std::mem::take(&mut options.vars));
    if let Some(loaded) = loaded_cfg {
        for raw_path in &loaded.config.vars_files {
            match loaded.resolve_confined_path(raw_path) {
                Ok(vars_path) => {
                    if let Err(err) = load_vars_file(&vars_path, &mut options.vars) {
                        on_vars_err(format!(
                            "failed to load vars file {}: {err}",
                            vars_path.display()
                        ))?;
                    }
                }
                Err(err) => {
                    on_vars_err(format!("invalid vars path '{raw_path}': {err}"))?;
                }
            }
        }
    }
    if let Some(cli_vars) = cli_opts_vars {
        options.vars.extend(cli_vars);
    }
    for vars_path in cli_vars_files {
        if let Err(err) = load_vars_file(vars_path, &mut options.vars) {
            on_vars_err(format!(
                "failed to load CLI vars file {}: {err}",
                vars_path.display()
            ))?;
        }
    }
    Ok(options)
}

pub(crate) fn assemble_render_options(
    cli_options: Option<RenderOptions>,
    loaded_cfg: Option<&LoadedProjectConfig>,
    highlight: bool,
    cli_targets: &[String],
    cli_vars_files: &[PathBuf],
) -> CliResult<RenderOptions> {
    assemble_render_options_inner(
        cli_options,
        loaded_cfg,
        highlight,
        cli_targets,
        cli_vars_files,
        |msg| Err(msg.into()),
    )
}

pub(crate) fn assemble_render_options_with_warnings(
    cli_options: Option<RenderOptions>,
    loaded_cfg: Option<&LoadedProjectConfig>,
    highlight: bool,
    cli_targets: &[String],
    cli_vars_files: &[PathBuf],
    mut on_warn: impl FnMut(String),
) -> RenderOptions {
    match assemble_render_options_inner(
        cli_options,
        loaded_cfg,
        highlight,
        cli_targets,
        cli_vars_files,
        |msg| -> Result<(), std::convert::Infallible> {
            on_warn(msg);
            Ok(())
        },
    ) {
        Ok(options) => options,
        Err(never) => match never {},
    }
}

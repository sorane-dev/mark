// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{ffi::OsString, path::PathBuf};

use crate::cli_support::{CliResult, options};

pub(super) const USAGE: &str =
    "Usage: sorane-preview [--watch] [--editor-sync] [--workspace DIR] [--no-open] [--highlight] [--config FILE | --no-config] [--profile NAME] [--options FILE]
                      [--target T] [--vars FILE] [--include-dir DIR]
                      [--cache-dir DIR | --no-cache]
                      [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]]
                      ([--] FILE | --zed-file)
Serve a snapshot on loopback until Ctrl+C. With --watch, reload saved changes. With --editor-sync, accept POST /sync and push SSE /events.";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct CliArgs {
    pub(super) watch: bool,
    pub(super) editor_sync: bool,
    pub(super) workspace_dir: Option<PathBuf>,
    pub(super) launch: bool,
    pub(super) highlight: bool,
    pub(super) input: PathBuf,
    pub(super) config_file: Option<PathBuf>,
    pub(super) no_config: bool,
    pub(super) profile: Option<String>,
    pub(super) targets: Vec<String>,
    pub(super) vars_files: Vec<PathBuf>,
    pub(super) include_dir: Option<PathBuf>,
    pub(super) cache_dir: Option<PathBuf>,
    pub(super) no_cache: bool,
    pub(super) options_file: Option<PathBuf>,
    pub(super) theme_file: Option<PathBuf>,
    pub(super) token_file: Option<(bool, PathBuf)>,
}

#[derive(Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub(super) enum ParsedArgs {
    Help,
    Run(CliArgs),
}

pub(super) fn parse_args<I>(args: I, zed_file: Option<OsString>) -> CliResult<ParsedArgs>
where
    I: IntoIterator<Item = OsString>,
{
    let mut watch = false;
    let mut editor_sync = false;
    let mut workspace_dir = None;
    let mut launch = true;
    let mut highlight = false;
    let mut input = None;
    let mut flags = true;
    let mut config_file = None;
    let mut no_config = false;
    let mut profile: Option<String> = None;
    let mut targets: Vec<String> = Vec::new();
    let mut vars_files: Vec<PathBuf> = Vec::new();
    let mut include_dir: Option<PathBuf> = None;
    let mut cache_dir = None;
    let mut no_cache = false;
    let mut options_file = None;
    let mut theme_file = None;
    let mut token_file = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.to_str().filter(|_| flags) {
            Some("--") => flags = false,
            Some("--zed-file") if input.is_none() => {
                input = Some(PathBuf::from(zed_file.clone().ok_or("ZED_FILE is unset")?));
            }
            Some("--config") if config_file.is_none() => {
                config_file = Some(PathBuf::from(
                    iter.next().ok_or("--config requires a file")?,
                ));
            }
            Some("--no-config") => no_config = true,
            Some("--profile") if profile.is_none() => {
                let raw = iter.next().ok_or("--profile requires a profile name")?;
                let name = raw
                    .to_str()
                    .ok_or("--profile must be UTF-8")?
                    .trim()
                    .to_string();
                if name.is_empty() {
                    return Err("--profile requires a non-empty profile name".into());
                }
                profile = Some(name);
            }
            Some("--target") => {
                let raw = iter.next().ok_or("--target requires a target name")?;
                let s = raw.to_str().ok_or("--target must be UTF-8")?;
                options::parse_targets_arg(s, &mut targets);
            }
            Some("--vars") => {
                vars_files.push(PathBuf::from(
                    iter.next().ok_or("--vars requires a YAML or JSON file")?,
                ));
            }
            Some("--include-dir") if include_dir.is_none() => {
                include_dir = Some(PathBuf::from(
                    iter.next().ok_or("--include-dir requires a directory")?,
                ));
            }
            Some("--workspace") if workspace_dir.is_none() => {
                workspace_dir = Some(PathBuf::from(
                    iter.next().ok_or("--workspace requires a directory")?,
                ));
                editor_sync = true;
            }
            Some("--cache-dir") if cache_dir.is_none() => {
                cache_dir = Some(PathBuf::from(
                    iter.next().ok_or("--cache-dir requires a directory")?,
                ));
            }
            Some("--no-cache") => no_cache = true,
            Some("--options") if options_file.is_none() => {
                options_file = Some(PathBuf::from(iter.next().ok_or(USAGE)?));
            }
            Some("--theme") if theme_file.is_none() => {
                theme_file = Some(PathBuf::from(iter.next().ok_or("--theme requires a file")?));
            }
            Some(flag @ ("--theme-tokens-css" | "--theme-tokens-json")) => {
                if token_file.is_some() {
                    return Err("pass only one external theme token file".into());
                }
                let file = PathBuf::from(iter.next().ok_or("theme token option requires a file")?);
                token_file = Some((flag == "--theme-tokens-css", file));
            }
            Some("--watch") => watch = true,
            Some("--editor-sync") => editor_sync = true,
            Some("--no-open") => launch = false,
            Some("--highlight") => highlight = true,
            Some("-h" | "--help") => return Ok(ParsedArgs::Help),
            Some(s) if s.starts_with('-') => return Err(USAGE.into()),
            _ if input.is_none() => input = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    options::validate_common_flag_conflicts(
        config_file.is_some(),
        no_config,
        profile.is_some(),
        cache_dir.is_some(),
        no_cache,
    )?;
    if theme_file.is_none() && token_file.is_some() {
        return Err("external theme tokens require --theme".into());
    }
    let input = input.ok_or(USAGE)?;
    Ok(ParsedArgs::Run(CliArgs {
        watch,
        editor_sync,
        workspace_dir,
        launch,
        highlight,
        input,
        config_file,
        no_config,
        profile,
        targets,
        vars_files,
        include_dir,
        cache_dir,
        no_cache,
        options_file,
        theme_file,
        token_file,
    }))
}

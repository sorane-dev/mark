// SPDX-License-Identifier: MIT OR Apache-2.0

mod actions;
mod fences;
mod helpers;
mod navigation;
mod protocol;
mod server;
mod symbols;
mod utf16;
mod workspace;

use std::{
    env,
    error::Error,
    fs,
    io::{self, BufReader, BufWriter},
    process::ExitCode,
};

use sorane_mark::{LintOptions, RenderOptions};

use server::Server;

const USAGE: &str = "Usage: sorane-lsp [--config FILE | --no-config] [--profile NAME] [--options FILE] [--lint-config FILE] [--target T] [--vars FILE] [--include-dir DIR]";

pub(crate) fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("sorane-lsp: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let mut config_file: Option<std::path::PathBuf> = None;
    let mut no_config = false;
    let mut profile: Option<String> = None;
    let mut targets: Vec<String> = Vec::new();
    let mut vars_files: Vec<std::path::PathBuf> = Vec::new();
    let mut include_dir: Option<std::path::PathBuf> = None;
    let mut cli_render_options: Option<RenderOptions> = None;
    let mut lint_options: Option<LintOptions> = None;

    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            Some("--config") => {
                let file = args.next().ok_or("--config requires a file")?;
                config_file = Some(std::path::PathBuf::from(file));
            }
            Some("--no-config") => no_config = true,
            Some("--profile") => {
                let raw = args.next().ok_or("--profile requires a profile name")?;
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
                let raw = args.next().ok_or("--target requires a target name")?;
                let s = raw.to_str().ok_or("--target must be UTF-8")?;
                for part in s.split(',') {
                    let t = part.trim().to_ascii_lowercase();
                    if !t.is_empty() && !targets.contains(&t) {
                        targets.push(t);
                    }
                }
            }
            Some("--vars") => {
                let file = args.next().ok_or("--vars requires a YAML or JSON file")?;
                vars_files.push(std::path::PathBuf::from(file));
            }
            Some("--include-dir") => {
                let dir = args.next().ok_or("--include-dir requires a directory")?;
                include_dir = Some(std::path::PathBuf::from(dir));
            }
            Some("--options") => {
                let file = args.next().ok_or("--options requires a file")?;
                cli_render_options = Some(serde_json::from_str(&fs::read_to_string(file)?)?);
            }
            Some("--lint-config") => {
                let file = args.next().ok_or("--lint-config requires a file")?;
                lint_options = Some(serde_json::from_str(&fs::read_to_string(file)?)?);
            }
            Some(flag) => {
                return Err(format!("unexpected argument {flag}\n{USAGE}").into());
            }
            None => {
                return Err(format!("non-UTF-8 argument\n{USAGE}").into());
            }
        }
    }
    if config_file.is_some() && no_config {
        return Err("--config and --no-config cannot be used together".into());
    }
    if profile.is_some() && no_config {
        return Err("--profile and --no-config cannot be used together".into());
    }
    let cwd = env::current_dir()?;
    let loaded = if config_file.is_some() || no_config {
        crate::project_config::load_project_config_with_profile(
            config_file.as_deref(),
            no_config,
            profile.as_deref(),
            &cwd,
        )
        .map_err(|err| -> Box<dyn Error> { err })?
    } else if let Some(base_cfg) = crate::project_config::load_project_config(None, false, &cwd)
        .map_err(|err| -> Box<dyn Error> { err })?
    {
        Some(
            base_cfg
                .apply_profile(profile.as_deref())
                .map_err(|err| -> Box<dyn Error> { err })?,
        )
    } else {
        None
    };

    let cfg_ref = loaded.as_ref().map(|c| &c.config);
    let mut render_options = cli_render_options
        .clone()
        .or_else(|| cfg_ref.and_then(|c| c.options.clone()))
        .unwrap_or_default();
    if !targets.is_empty() {
        render_options.targets = targets.clone();
    }
    let cli_opts_vars = cli_render_options
        .as_ref()
        .map(|_| std::mem::take(&mut render_options.vars));
    if let Some(loaded_cfg) = loaded.as_ref() {
        for raw_path in &loaded_cfg.config.vars_files {
            let vars_path = loaded_cfg
                .resolve_confined_path(raw_path)
                .map_err(|err| -> Box<dyn Error> { err })?;
            crate::project_config::load_vars_file(&vars_path, &mut render_options.vars)
                .map_err(|err| -> Box<dyn Error> { err })?;
        }
    }
    if let Some(cli_vars) = cli_opts_vars {
        render_options.vars.extend(cli_vars);
    }
    for vars_path in &vars_files {
        crate::project_config::load_vars_file(vars_path, &mut render_options.vars)
            .map_err(|err| -> Box<dyn Error> { err })?;
    }
    let has_cli_include_dir = include_dir.is_some();
    let eff_include_dir = match include_dir {
        Some(dir) => Some(dir),
        None => loaded
            .as_ref()
            .and_then(|loaded_cfg| {
                loaded_cfg
                    .config
                    .include_dir
                    .as_deref()
                    .map(|d| (loaded_cfg, d))
            })
            .map(|(loaded_cfg, d)| loaded_cfg.resolve_confined_path(d))
            .transpose()
            .map_err(|err| -> Box<dyn Error> { err })?,
    };
    if let Some(dir) = &eff_include_dir
        && dir.is_dir()
    {
        crate::project_config::load_includes_from_dir(dir, dir, &mut render_options.includes)
            .map_err(|err| -> Box<dyn Error> { err })?;
    }
    let has_cli_lint_config = lint_options.is_some();
    let lint_options = lint_options
        .or_else(|| cfg_ref.and_then(|c| c.lint.clone()))
        .unwrap_or_default();

    let startup = server::StartupConfig {
        allow_workspace_config: loaded.is_none() && config_file.is_none() && !no_config,
        profile,
        cli_options: cli_render_options,
        cli_targets: targets,
        cli_vars_files: vars_files,
        has_cli_include_dir,
        has_cli_lint_config,
    };

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut server = Server::new_with_startup(render_options, lint_options, startup);

    while let Some(msg) = protocol::read_message(&mut reader)? {
        match msg {
            protocol::IncomingMessage::ParseError(message) => {
                let err = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": message }
                });
                protocol::write_message(&mut writer, &err)?;
            }
            protocol::IncomingMessage::Valid(message) => {
                for outgoing in server.handle_message(message) {
                    protocol::write_message(&mut writer, &outgoing)?;
                }
                if let Some(code) = server.exit_code {
                    return Ok(code);
                }
            }
        }
    }

    Ok(server.exit_code.unwrap_or(ExitCode::SUCCESS))
}

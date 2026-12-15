// SPDX-License-Identifier: MIT OR Apache-2.0

mod actions;
mod fences;
mod helpers;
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

const USAGE: &str =
    "Usage: sorane-lsp [--config FILE | --no-config] [--options FILE] [--lint-config FILE]";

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
    let mut render_options: Option<RenderOptions> = None;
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
            Some("--options") => {
                let file = args.next().ok_or("--options requires a file")?;
                render_options = Some(serde_json::from_str(&fs::read_to_string(file)?)?);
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
    let cwd = env::current_dir()?;
    let loaded =
        crate::project_config::load_project_config(config_file.as_deref(), no_config, &cwd)
            .map_err(|err| -> Box<dyn Error> { err })?;
    let cfg_ref = loaded.as_ref().map(|c| &c.config);
    let render_options = render_options
        .or_else(|| cfg_ref.and_then(|c| c.options.clone()))
        .unwrap_or_default();
    let lint_options = lint_options
        .or_else(|| cfg_ref.and_then(|c| c.lint.clone()))
        .unwrap_or_default();

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = BufWriter::new(stdout.lock());
    let mut server = Server::new(render_options, lint_options);

    while let Some(message) = protocol::read_message(&mut reader)? {
        for outgoing in server.handle_message(message) {
            protocol::write_message(&mut writer, &outgoing)?;
        }
        if let Some(code) = server.exit_code {
            return Ok(code);
        }
    }

    Ok(server.exit_code.unwrap_or(ExitCode::SUCCESS))
}

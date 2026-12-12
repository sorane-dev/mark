// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{env, error::Error, fs, io, process::ExitCode};

use sorane_markup::{PreviewFormat, RenderOptions, preview, render};

const USAGE: &str = "Usage: sorane-render [--format markdown|json|jsonl|yaml|toml|csv|tsv|xml] [--json] [--options FILE] [FILE|-]";

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let mut json = false;
    let mut format = None;
    let mut options = RenderOptions::default();
    let mut input = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("--json") => json = true,
            Some("--format") => {
                let name = args.next().ok_or("--format requires a name")?;
                let name = name.to_str().ok_or("format name must be UTF-8")?;
                format = match name {
                    "markdown" => None,
                    _ => Some(
                        PreviewFormat::from_name(name)
                            .ok_or_else(|| format!("unknown format {name}"))?,
                    ),
                };
            }
            Some("--options") => {
                let file = args.next().ok_or("--options requires a file")?;
                options = serde_json::from_str(&fs::read_to_string(file)?)?;
            }
            Some(flag) if flag.starts_with('-') && flag != "-" => {
                return Err(format!("unexpected argument {flag}\n{USAGE}").into());
            }
            _ if input.is_none() => input = Some(arg),
            _ => return Err(format!("expected a single input file\n{USAGE}").into()),
        }
    }
    let source = match input {
        Some(file) if file != "-" => fs::read_to_string(file)?,
        _ => io::read_to_string(io::stdin().lock())?,
    };
    if let Some(format) = format {
        let result = preview(&source, format)?;
        if json {
            println!("{}", serde_json::to_string(&result)?);
        } else {
            print!("{}", result.html);
        }
    } else {
        let document = render(&source, &options)?;
        if json {
            println!("{}", serde_json::to_string(&document)?);
        } else {
            print!("{}", document.html);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sorane-render: {error}");
            ExitCode::FAILURE
        }
    }
}

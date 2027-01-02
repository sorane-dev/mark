// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{ffi::OsString, fs, io as std_io, path::Path, process::ExitCode};

use sorane_mark::{InputDialect, translate_dialect};

use super::io::{collect_inputs, write_file_atomic_no_symlink};
use crate::cli_support::CliResult;

#[derive(Debug, Clone)]
pub(super) struct MigrateArgs {
    pub(super) from: InputDialect,
    pub(super) in_place: bool,
    pub(super) check: bool,
    pub(super) inputs: Vec<OsString>,
}

pub(super) fn parse_migrate_args(args: Vec<OsString>) -> CliResult<Option<MigrateArgs>> {
    let mut from = InputDialect::Auto;
    let mut in_place = false;
    let mut check = false;
    let mut inputs = Vec::new();
    let mut iter = args.into_iter();
    let mut positional_only = false;

    while let Some(arg) = iter.next() {
        if positional_only {
            inputs.push(arg);
            continue;
        }
        match arg.to_str() {
            Some("-h" | "--help") => return Ok(None),
            Some("--") => positional_only = true,
            Some("--in-place" | "-i") => in_place = true,
            Some("--check") => check = true,
            Some("--from") => {
                let raw = iter.next().ok_or("--from requires a dialect name")?;
                let name = raw.to_str().ok_or("--from dialect name must be UTF-8")?;
                from = InputDialect::parse(name).ok_or_else(|| {
                    format!(
                        "unknown --from dialect {name:?}; expected one of: canonical, auto, legacy-v1, vfm, zenn, myst, obsidian, aozora, gfm-alerts"
                    )
                })?;
            }
            Some(flag) if flag.starts_with("--from=") => {
                let name = &flag["--from=".len()..];
                from = InputDialect::parse(name).ok_or_else(|| {
                    format!(
                        "unknown --from dialect {name:?}; expected one of: canonical, auto, legacy-v1, vfm, zenn, myst, obsidian, aozora, gfm-alerts"
                    )
                })?;
            }
            Some(flag) if flag.starts_with('-') && flag != "-" => {
                return Err(format!("unknown `migrate` flag {flag:?}").into());
            }
            _ => inputs.push(arg),
        }
    }

    if in_place && check {
        return Err("`migrate` does not allow --in-place and --check together".into());
    }

    Ok(Some(MigrateArgs {
        from,
        in_place,
        check,
        inputs,
    }))
}

pub(super) fn run_migrate(args: &MigrateArgs) -> CliResult<ExitCode> {
    let stdin_mode =
        args.inputs.is_empty() || (args.inputs.len() == 1 && args.inputs[0].as_os_str() == "-");
    if stdin_mode {
        if args.in_place {
            return Err("--in-place cannot be used with stdin".into());
        }
        let source = std_io::read_to_string(std_io::stdin().lock())?;
        let res = translate_dialect(&source, args.from);
        if args.check {
            if res.changed {
                eprintln!("stdin: needs migration ({})", res.applied.join(", "));
                return Ok(ExitCode::FAILURE);
            }
            return Ok(ExitCode::SUCCESS);
        }
        print!("{}", res.text);
        return Ok(ExitCode::SUCCESS);
    }

    if args.inputs.iter().any(|p| p.as_os_str() == "-") {
        return Err("'-' cannot be combined with file or directory inputs".into());
    }

    let items = collect_inputs(&args.inputs)?;
    if !args.in_place && !args.check && items.len() > 1 {
        return Err(
            "multiple files require --in-place or --check (otherwise stdout output is ambiguous)"
                .into(),
        );
    }

    let mut changed_count = 0usize;
    for item in &items {
        let source = fs::read_to_string(&item.path)?;
        let res = translate_dialect(&source, args.from);
        if args.check {
            if res.changed {
                changed_count += 1;
                eprintln!(
                    "{}: needs migration ({})",
                    item.display_path,
                    res.applied.join(", ")
                );
            }
        } else if args.in_place {
            if res.changed {
                changed_count += 1;
                write_file_atomic_no_symlink(Path::new(&item.path), res.text.as_bytes())?;
            }
        } else {
            print!("{}", res.text);
        }
    }

    if args.check && changed_count > 0 {
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}

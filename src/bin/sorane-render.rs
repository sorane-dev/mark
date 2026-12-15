// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{env, error::Error, fs, io, process::ExitCode};

use serde::{Deserialize, Serialize};
use sorane_mark::{
    ChunkOptions, LintOptions, PreviewFormat, RenderOptions, ResolveOptions, StandaloneOptions,
    Theme, ThemeTokenSource, analyze, chunk, lint, preview, render, render_fence,
    render_fence_with_theme, render_standalone, render_with_theme, resolve_markdown, select_body,
};

const USAGE: &str = "Usage: sorane-render [--format markdown|json|jsonl|yaml|toml|csv|tsv|xml] [--json] [--options FILE]\n                     [--theme FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [FILE|-]";

#[derive(Deserialize)]
struct FenceInput {
    info: String,
    source: String,
}

#[derive(Serialize)]
struct FenceOutput {
    html: Option<String>,
    error: Option<String>,
}

fn run() -> Result<ExitCode, Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let mut json = false;
    let mut fences_json = false;
    let mut select_json = false;
    let mut analyze_json = false;
    let mut chunks_json = false;
    let mut max_chunk_chars: Option<usize> = None;
    let mut max_heading_level: Option<u8> = None;
    let mut resolved_markdown = false;
    let mut keep_front_matter = false;
    let mut standalone = false;
    let mut no_print_styles = false;
    let mut lint_mode = false;
    let mut lint_json = false;
    let mut deny_warnings = false;
    let mut lint_config = None;
    let mut trace_targets = None;
    let mut format = None;
    let mut options = RenderOptions::default();
    let mut has_options = false;
    let mut theme_file = None;
    let mut token_file = None;
    let mut input = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!(
                    "{USAGE}\n       sorane-render --standalone [--no-print-styles] [--options FILE] [--theme FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [FILE|-]\n       sorane-render --select-json [--options FILE] [FILE|-]\n       sorane-render --analyze-json [--options FILE] [FILE|-]\n       sorane-render --chunks-json [--max-chunk-chars N] [--max-heading-level 1..6] [--options FILE] [FILE|-]\n       sorane-render --resolved-markdown [--keep-front-matter] [--options FILE] [FILE|-]\n       sorane-render [--lint | --lint-json] [--lint-config FILE] [--deny-warnings] [--options FILE] [FILE|-]\n       sorane-render --check-traceability TARGETS.json [--options FILE] [FILE|-]\n       sorane-render --fences-json [--theme FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [FILE|-]"
                );
                return Ok(ExitCode::SUCCESS);
            }
            Some("--json") => json = true,
            Some("--select-json") => select_json = true,
            Some("--analyze-json") => analyze_json = true,
            Some("--chunks-json") => chunks_json = true,
            Some("--max-chunk-chars") => {
                let raw = args
                    .next()
                    .ok_or("--max-chunk-chars requires a positive integer")?;
                let val = raw
                    .to_str()
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|&n| n > 0)
                    .ok_or("--max-chunk-chars requires a positive integer")?;
                max_chunk_chars = Some(val);
            }
            Some("--max-heading-level") => {
                let raw = args
                    .next()
                    .ok_or("--max-heading-level requires an integer 1..=6")?;
                let val = raw
                    .to_str()
                    .and_then(|s| s.parse::<u8>().ok())
                    .filter(|&n| (1..=6).contains(&n))
                    .ok_or("--max-heading-level requires an integer 1..=6")?;
                max_heading_level = Some(val);
            }
            Some("--resolved-markdown") => resolved_markdown = true,
            Some("--keep-front-matter") => keep_front_matter = true,
            Some("--standalone") => standalone = true,
            Some("--no-print-styles") => no_print_styles = true,
            Some("--lint") => lint_mode = true,
            Some("--lint-json") => lint_json = true,
            Some("--deny-warnings") => deny_warnings = true,
            Some("--lint-config") => {
                lint_config = Some(args.next().ok_or("--lint-config requires a file")?);
            }
            Some("--check-traceability") => {
                trace_targets = Some(
                    args.next()
                        .ok_or("--check-traceability requires TARGETS.json")?,
                );
            }
            Some("--fences-json") => fences_json = true,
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
                has_options = true;
            }
            Some("--theme") => theme_file = Some(args.next().ok_or("--theme requires a file")?),
            Some(flag @ ("--theme-tokens-css" | "--theme-tokens-json")) => {
                if token_file.is_some() {
                    return Err("pass only one external theme token file".into());
                }
                let file = args.next().ok_or("theme token option requires a file")?;
                token_file = Some((flag == "--theme-tokens-css", file));
            }
            Some(flag) if flag.starts_with('-') && flag != "-" => {
                return Err(format!("unexpected argument {flag}\n{USAGE}").into());
            }
            _ if input.is_none() => input = Some(arg),
            _ => return Err(format!("expected a single input file\n{USAGE}").into()),
        }
    }
    let linting = lint_mode || lint_json;
    if lint_mode && lint_json {
        return Err("pass either --lint or --lint-json".into());
    }
    if (lint_config.is_some() || deny_warnings) && !linting {
        return Err("--lint-config and --deny-warnings require --lint or --lint-json".into());
    }
    if (max_chunk_chars.is_some() || max_heading_level.is_some()) && !chunks_json {
        return Err("--max-chunk-chars and --max-heading-level require --chunks-json".into());
    }
    if keep_front_matter && !resolved_markdown {
        return Err("--keep-front-matter requires --resolved-markdown".into());
    }
    if no_print_styles && !standalone {
        return Err("--no-print-styles requires --standalone".into());
    }
    let has_theme = theme_file.is_some() || token_file.is_some();
    if let Some(targets) = trace_targets {
        if format.is_some()
            || fences_json
            || select_json
            || analyze_json
            || chunks_json
            || resolved_markdown
            || standalone
            || linting
            || json
            || has_theme
        {
            return Err(
                "--check-traceability takes a fence body, targets and --options only".into(),
            );
        }
        traceability(input, targets, &options)?;
        return Ok(ExitCode::SUCCESS);
    }
    if select_json
        && (format.is_some()
            || fences_json
            || analyze_json
            || chunks_json
            || resolved_markdown
            || standalone
            || linting
            || json
            || has_theme)
    {
        return Err("--select-json takes Markdown and --options only".into());
    }
    if analyze_json
        && (format.is_some()
            || fences_json
            || chunks_json
            || resolved_markdown
            || standalone
            || linting
            || json
            || has_theme)
    {
        return Err("--analyze-json takes Markdown and --options only".into());
    }
    if chunks_json
        && (format.is_some()
            || fences_json
            || resolved_markdown
            || standalone
            || linting
            || json
            || has_theme)
    {
        return Err("--chunks-json takes Markdown and --options only".into());
    }
    if resolved_markdown
        && (format.is_some() || fences_json || standalone || linting || json || has_theme)
    {
        return Err("--resolved-markdown takes Markdown and --options only".into());
    }
    if standalone && (format.is_some() || fences_json || linting || json) {
        return Err(
            "--standalone cannot be combined with --format, --fences-json, --lint, or --json"
                .into(),
        );
    }
    if linting && (format.is_some() || fences_json || json || has_theme) {
        return Err("--lint and --lint-json take Markdown and --options only".into());
    }
    if fences_json && (format.is_some() || has_options) {
        return Err("--fences-json cannot be combined with --format or --options".into());
    }
    let theme = match (theme_file, token_file) {
        (None, Some(_)) => return Err("external theme tokens require --theme".into()),
        (Some(_), _) if format.is_some() => {
            return Err("--theme applies to Markdown documents or fences".into());
        }
        (Some(file), tokens) => {
            let yaml = fs::read_to_string(file)?;
            let tokens = tokens
                .map(|(css, file)| fs::read_to_string(file).map(|text| (css, text)))
                .transpose()?;
            let input = tokens.as_ref().map(|(css, text)| {
                if *css {
                    ThemeTokenSource::Css(text)
                } else {
                    ThemeTokenSource::Dtcg(text)
                }
            });
            Some(Theme::from_yaml_with_tokens(&yaml, input)?)
        }
        (None, None) => None,
    };
    let lint_options: LintOptions = match lint_config {
        Some(file) => serde_json::from_str(&fs::read_to_string(file)?)?,
        None => LintOptions::default(),
    };
    let source = match input {
        Some(file) if file != "-" => fs::read_to_string(file)?,
        _ => io::read_to_string(io::stdin().lock())?,
    };
    if select_json {
        println!(
            "{}",
            serde_json::to_string(&select_body(&source, &options)?)?
        );
    } else if analyze_json {
        println!("{}", serde_json::to_string(&analyze(&source, &options)?)?);
    } else if chunks_json {
        let chunk_options = ChunkOptions {
            max_chars: max_chunk_chars,
            max_heading_level: max_heading_level.unwrap_or(6),
            include_code_in_text: true,
        };
        println!(
            "{}",
            serde_json::to_string(&chunk(&source, &options, &chunk_options)?)?
        );
    } else if resolved_markdown {
        let resolve_options = ResolveOptions {
            include_front_matter: keep_front_matter,
            normalize_blank_lines: true,
        };
        print!("{}", resolve_markdown(&source, &options, &resolve_options)?);
    } else if standalone {
        let standalone_options = StandaloneOptions {
            print_styles: !no_print_styles,
            ..StandaloneOptions::default()
        };
        print!(
            "{}",
            render_standalone(&source, &options, theme.as_ref(), &standalone_options)?
        );
    } else if linting {
        let report = lint(&source, &options, &lint_options)?;
        if lint_json {
            println!("{}", serde_json::to_string(&report)?);
        } else {
            for issue in &report.issues {
                println!(
                    "{}:{} {} [{}] {}",
                    issue.line, issue.column, issue.severity, issue.rule, issue.message
                );
            }
        }
        if report.has_errors() || (deny_warnings && report.has_warnings()) {
            return Ok(ExitCode::FAILURE);
        }
    } else if fences_json {
        let fences: Vec<FenceInput> = serde_json::from_str(&source)?;
        let output: Vec<FenceOutput> = fences
            .iter()
            .map(|fence| {
                let output = match &theme {
                    Some(theme) => render_fence_with_theme(&fence.source, &fence.info, theme),
                    None => render_fence(&fence.source, &fence.info),
                };
                match output.transpose() {
                    Ok(html) => FenceOutput { html, error: None },
                    Err(error) => FenceOutput {
                        html: None,
                        error: Some(error.to_string()),
                    },
                }
            })
            .collect();
        println!("{}", serde_json::to_string(&output)?);
    } else if let Some(format) = format {
        let result = preview(&source, format)?;
        if json {
            println!("{}", serde_json::to_string(&result)?);
        } else {
            print!("{}", result.html);
        }
    } else if let Some(theme) = theme {
        let result = render_with_theme(&source, &options, &theme)?;
        if json {
            println!("{}", serde_json::to_string(&result)?);
        } else {
            print!(
                "<style>\n{}</style>\n{}",
                result.stylesheet.css, result.document.html
            );
        }
    } else {
        let document = render(&source, &options)?;
        if json {
            println!("{}", serde_json::to_string(&document)?);
        } else {
            print!("{}", document.html);
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn traceability(
    input: Option<std::ffi::OsString>,
    targets: std::ffi::OsString,
    options: &RenderOptions,
) -> Result<(), Box<dyn Error>> {
    #[cfg(feature = "specifications")]
    {
        let targets = serde_json::from_str(&fs::read_to_string(targets)?)?;
        let source = match input {
            Some(file) if file != "-" => fs::read_to_string(file)?,
            _ => io::read_to_string(io::stdin().lock())?,
        };
        let report = sorane_mark::check_traceability(&source, &targets, options)?;
        println!("{}", serde_json::to_string(&report)?);
        Ok(())
    }
    #[cfg(not(feature = "specifications"))]
    {
        let _ = (input, targets, options);
        Err("--check-traceability requires the specifications feature".into())
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("sorane-render: {error}");
            ExitCode::FAILURE
        }
    }
}

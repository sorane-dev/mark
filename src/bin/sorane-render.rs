// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::HashSet,
    env,
    error::Error,
    ffi::OsString,
    fs, io,
    path::{Component, Path, PathBuf},
    process::ExitCode,
};

use serde::{Deserialize, Serialize};
use sorane_mark::{
    ChunkOptions, LintOptions, LintReport, LintSummary, MemoryFenceCache, PreviewFormat,
    RenderExtensions, RenderOptions, ResolveOptions, StandaloneOptions, Theme, ThemeTokenSource,
    analyze, chunk, lint, preview, render, render_fence, render_fence_with_theme,
    render_standalone, render_standalone_with_extensions, render_with_extensions,
    render_with_theme, render_with_theme_and_extensions, resolve_markdown, sarif_log, select_body,
};

const USAGE: &str = "Usage: sorane-render [--format markdown|json|jsonl|yaml|toml|csv|tsv|xml] [--json] [--options FILE]\n                     [--theme FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [--out-dir DIR] [FILE|DIR|- ...]";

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

struct BatchInput {
    path: PathBuf,
    display_path: String,
    rel_out: PathBuf,
}

#[derive(Serialize)]
struct BatchLintFile<'a> {
    path: &'a str,
    issues: &'a [sorane_mark::LintIssue],
    summary: LintSummary,
}

#[derive(Serialize)]
struct BatchLintSummary {
    files: usize,
    errors: usize,
    warnings: usize,
    infos: usize,
}

#[derive(Serialize)]
struct BatchLintOutput<'a> {
    files: Vec<BatchLintFile<'a>>,
    summary: BatchLintSummary,
}

#[derive(Serialize)]
struct BatchChunkFile<'a> {
    path: &'a str,
    #[serde(flatten)]
    chunks: sorane_mark::DocumentChunks,
}

fn is_markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

fn is_skipped_dir_name(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|s| s.starts_with('.') || matches!(s, "target" | "node_modules"))
}

fn normalize_display_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    raw.strip_prefix("./").unwrap_or(&raw).to_owned()
}

fn sanitize_rel_components(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        if let Component::Normal(seg) = component {
            out.push(seg);
        }
    }
    out
}

fn walk_markdown_dir(
    dir: &Path,
    base: &Path,
    prefix: Option<&Path>,
    out: &mut Vec<(PathBuf, String, PathBuf, bool)>,
) -> Result<(), Box<dyn Error>> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<std::result::Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            if !is_skipped_dir_name(&entry.file_name()) {
                walk_markdown_dir(&path, base, prefix, out)?;
            }
        } else if file_type.is_file() && is_markdown_file(&path) {
            let rel = path.strip_prefix(base).unwrap_or(&path);
            let rel_out = match prefix {
                Some(p) => p.join(rel),
                None => rel.to_path_buf(),
            };
            let display_path = normalize_display_path(&path);
            out.push((path, display_path, rel_out, true));
        }
    }
    Ok(())
}

fn collect_inputs(inputs: &[OsString]) -> Result<Vec<BatchInput>, Box<dyn Error>> {
    let multi = inputs.len() > 1;
    let mut raw: Vec<(PathBuf, String, PathBuf, bool)> = Vec::new();
    for arg in inputs {
        let path = PathBuf::from(arg);
        let meta = fs::metadata(&path)?;
        if meta.is_dir() {
            let prefix = if multi {
                path.file_name()
                    .filter(|name| *name != "." && *name != "..")
                    .map(PathBuf::from)
            } else {
                None
            };
            walk_markdown_dir(&path, &path, prefix.as_deref(), &mut raw)?;
        } else if meta.is_file() {
            let file_name = path
                .file_name()
                .map(PathBuf::from)
                .unwrap_or_else(|| sanitize_rel_components(&path));
            raw.push((
                path.clone(),
                normalize_display_path(&path),
                file_name,
                false,
            ));
        } else {
            return Err(format!("expected a regular file or directory: {}", path.display()).into());
        }
    }
    if raw.is_empty() {
        return Err("no Markdown files found".into());
    }

    let mut file_name_counts: std::collections::HashMap<PathBuf, usize> =
        std::collections::HashMap::new();
    for (_, _, rel, from_dir) in &raw {
        if !from_dir {
            *file_name_counts.entry(rel.clone()).or_insert(0) += 1;
        }
    }

    let collected = raw
        .into_iter()
        .map(|(path, display_path, rel_out, from_dir)| {
            let final_rel = if !from_dir && file_name_counts.get(&rel_out).copied().unwrap_or(0) > 1
            {
                let sanitized = sanitize_rel_components(&path);
                if sanitized.as_os_str().is_empty() {
                    rel_out
                } else {
                    sanitized
                }
            } else {
                rel_out
            };
            BatchInput {
                path,
                display_path,
                rel_out: final_rel,
            }
        })
        .collect();
    Ok(collected)
}

fn with_html_ext(rel: &Path) -> PathBuf {
    rel.with_extension("html")
}

fn with_suffix(rel: &Path, suffix: &str) -> PathBuf {
    let mut out = rel.to_path_buf();
    let stem = rel
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_owned());
    out.set_file_name(format!("{stem}{suffix}"));
    out
}

fn write_batch_file(out_dir: &Path, rel: &Path, content: &str) -> Result<(), Box<dyn Error>> {
    let dest = out_dir.join(rel);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(dest, content)?;
    Ok(())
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
    let mut lint_sarif = false;
    let mut deny_warnings = false;
    let mut lint_config = None;
    let mut trace_targets = None;
    let mut format = None;
    let mut options = RenderOptions::default();
    let mut has_options = false;
    let mut theme_file = None;
    let mut token_file = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut inputs: Vec<OsString> = Vec::new();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!(
                    "{USAGE}\n       sorane-render --standalone [--no-print-styles] [--options FILE] [--theme FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --select-json [--options FILE] [FILE|-]\n       sorane-render --analyze-json [--options FILE] [FILE|-]\n       sorane-render --chunks-json [--max-chunk-chars N] [--max-heading-level 1..6] [--options FILE] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --resolved-markdown [--keep-front-matter] [--options FILE] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render [--lint | --lint-json | --lint-sarif] [--lint-config FILE] [--deny-warnings] [--options FILE] [FILE|DIR|- ...]\n       sorane-render --check-traceability TARGETS.json [--options FILE] [FILE|-]\n       sorane-render --fences-json [--theme FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [FILE|-]"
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
            Some("--lint-sarif") => lint_sarif = true,
            Some("--deny-warnings") => deny_warnings = true,
            Some("--lint-config") => {
                lint_config = Some(args.next().ok_or("--lint-config requires a file")?);
            }
            Some("--out-dir") => {
                out_dir = Some(PathBuf::from(
                    args.next().ok_or("--out-dir requires a directory")?,
                ));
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
            _ => inputs.push(arg),
        }
    }
    let lint_mode_count = usize::from(lint_mode) + usize::from(lint_json) + usize::from(lint_sarif);
    if lint_mode_count > 1 {
        return Err("pass either --lint or --lint-json (or --lint-sarif)".into());
    }
    let linting = lint_mode_count > 0;
    if (lint_config.is_some() || deny_warnings) && !linting {
        return Err(
            "--lint-config and --deny-warnings require --lint or --lint-json (or --lint-sarif)"
                .into(),
        );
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
    if out_dir.is_some()
        && (linting
            || format.is_some()
            || fences_json
            || select_json
            || analyze_json
            || trace_targets.is_some()
            || json)
    {
        return Err(
            "--out-dir applies to --standalone, --chunks-json, --resolved-markdown, or HTML outputs only"
                .into(),
        );
    }
    if inputs.len() > 1 && inputs.iter().any(|p| p == "-") {
        return Err("'-' (stdin) cannot be combined with multiple inputs".into());
    }
    if out_dir.is_some() && (inputs.is_empty() || (inputs.len() == 1 && inputs[0] == "-")) {
        return Err(
            "--out-dir requires input files or directories (cannot read from stdin)".into(),
        );
    }

    let has_theme = theme_file.is_some() || token_file.is_some();
    if let Some(targets) = trace_targets {
        if inputs.len() > 1 {
            return Err("--check-traceability takes a single input file".into());
        }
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
        traceability(inputs.into_iter().next(), targets, &options)?;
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
        return Err(
            "--lint, --lint-json, and --lint-sarif take Markdown and --options only".into(),
        );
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

    let is_batch = out_dir.is_some()
        || inputs.len() > 1
        || (inputs.len() == 1 && inputs[0] != "-" && Path::new(&inputs[0]).is_dir());

    if is_batch {
        if format.is_some() || fences_json || select_json || analyze_json || json {
            return Err(
                "multi-file/directory inputs support --lint, --lint-json, --lint-sarif, --chunks-json, or --out-dir outputs only"
                    .into(),
            );
        }
        let batch_inputs = collect_inputs(&inputs)?;
        if linting {
            let mut results: Vec<(String, LintReport)> = Vec::with_capacity(batch_inputs.len());
            let mut total_errors = 0usize;
            let mut total_warnings = 0usize;
            let mut total_infos = 0usize;
            for item in &batch_inputs {
                let source = fs::read_to_string(&item.path)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                let report = lint(&source, &options, &lint_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                total_errors += report.summary.errors;
                total_warnings += report.summary.warnings;
                total_infos += report.summary.infos;
                results.push((item.display_path.clone(), report));
            }
            if lint_sarif {
                let pairs: Vec<(&str, &LintReport)> = results
                    .iter()
                    .map(|(path, report)| (path.as_str(), report))
                    .collect();
                println!("{}", serde_json::to_string(&sarif_log(&pairs))?);
            } else if lint_json {
                let files: Vec<BatchLintFile<'_>> = results
                    .iter()
                    .map(|(path, report)| BatchLintFile {
                        path: path.as_str(),
                        issues: &report.issues,
                        summary: report.summary,
                    })
                    .collect();
                let output = BatchLintOutput {
                    files,
                    summary: BatchLintSummary {
                        files: results.len(),
                        errors: total_errors,
                        warnings: total_warnings,
                        infos: total_infos,
                    },
                };
                println!("{}", serde_json::to_string(&output)?);
            } else {
                for (path, report) in &results {
                    for issue in &report.issues {
                        println!(
                            "{path}:{}:{} {} [{}] {}",
                            issue.line, issue.column, issue.severity, issue.rule, issue.message
                        );
                    }
                }
            }
            if total_errors > 0 || (deny_warnings && total_warnings > 0) {
                return Ok(ExitCode::FAILURE);
            }
            return Ok(ExitCode::SUCCESS);
        }

        if chunks_json && out_dir.is_none() {
            let chunk_options = ChunkOptions {
                max_chars: max_chunk_chars,
                max_heading_level: max_heading_level.unwrap_or(6),
                include_code_in_text: true,
            };
            let mut files = Vec::with_capacity(batch_inputs.len());
            for item in &batch_inputs {
                let source = fs::read_to_string(&item.path)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                let chunks = chunk(&source, &options, &chunk_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                files.push(BatchChunkFile {
                    path: item.display_path.as_str(),
                    chunks,
                });
            }
            println!(
                "{}",
                serde_json::to_string(&serde_json::json!({ "files": files }))?
            );
            return Ok(ExitCode::SUCCESS);
        }

        let Some(ref out_dir) = out_dir else {
            return Err(
                "multi-file/directory export requires --out-dir DIR (or --lint / --lint-json / --lint-sarif / --chunks-json)"
                    .into(),
            );
        };

        let mut destinations = Vec::with_capacity(batch_inputs.len());
        let mut seen_dests = HashSet::new();
        for item in &batch_inputs {
            let rel = if chunks_json {
                with_suffix(&item.rel_out, ".chunks.json")
            } else if resolved_markdown {
                item.rel_out.clone()
            } else {
                with_html_ext(&item.rel_out)
            };
            if !seen_dests.insert(rel.clone()) {
                return Err(format!(
                    "multiple inputs map to the same output path {}",
                    rel.display()
                )
                .into());
            }
            destinations.push(rel);
        }

        let mut cache = MemoryFenceCache::new();
        for (item, rel_dest) in batch_inputs.iter().zip(destinations.iter()) {
            let source = fs::read_to_string(&item.path)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
            let rendered = if chunks_json {
                let chunk_options = ChunkOptions {
                    max_chars: max_chunk_chars,
                    max_heading_level: max_heading_level.unwrap_or(6),
                    include_code_in_text: true,
                };
                let chunks = chunk(&source, &options, &chunk_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                serde_json::to_string(&chunks)?
            } else if resolved_markdown {
                let resolve_options = ResolveOptions {
                    include_front_matter: keep_front_matter,
                    normalize_blank_lines: true,
                };
                resolve_markdown(&source, &options, &resolve_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?
            } else if standalone {
                let standalone_options = StandaloneOptions {
                    print_styles: !no_print_styles,
                    ..StandaloneOptions::default()
                };
                let mut extensions = RenderExtensions::new().with_cache(&mut cache);
                render_standalone_with_extensions(
                    &source,
                    &options,
                    theme.as_ref(),
                    &standalone_options,
                    &mut extensions,
                )
                .map_err(|err| format!("{}: {err}", item.display_path))?
            } else if let Some(ref theme) = theme {
                let mut extensions = RenderExtensions::new().with_cache(&mut cache);
                let result =
                    render_with_theme_and_extensions(&source, &options, theme, &mut extensions)
                        .map_err(|err| format!("{}: {err}", item.display_path))?;
                format!(
                    "<style>\n{}</style>\n{}",
                    result.stylesheet.css, result.document.html
                )
            } else {
                let mut extensions = RenderExtensions::new().with_cache(&mut cache);
                let doc = render_with_extensions(&source, &options, &mut extensions)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                doc.html
            };
            write_batch_file(out_dir, rel_dest, &rendered)?;
        }
        return Ok(ExitCode::SUCCESS);
    }

    let single_input = inputs.into_iter().next();
    let single_uri = match &single_input {
        Some(file) if file != "-" => normalize_display_path(Path::new(file)),
        _ => "<stdin>".to_owned(),
    };
    let source = match single_input {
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
        if lint_sarif {
            println!(
                "{}",
                serde_json::to_string(&sarif_log(&[(&single_uri, &report)]))?
            );
        } else if lint_json {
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

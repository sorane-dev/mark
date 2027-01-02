// SPDX-License-Identifier: MIT OR Apache-2.0

mod batch;
mod cli;
mod init;
mod io;
mod migrate;
mod spec_suite;
mod subcommand;

use std::{
    env,
    ffi::OsString,
    fs, io as std_io,
    path::{Path, PathBuf},
    process::ExitCode,
};

use serde::{Deserialize, Serialize};
use sorane_mark::{
    DiskFenceCache, FootnoteMode, LintOptions, RenderExtensions, RenderOptions, ResolveOptions,
    analyze, build_spec_graph, chunk, diff_specs, diff_specs_to_markdown, export_ai_markdown,
    export_typst, extract_specs, fix_lint, generate_llms_full_txt_from_exported, generate_llms_txt,
    lint, llms_entry_from_source, preview, render_fence, render_fence_with_theme,
    render_slide_deck_html, resolve_markdown, sarif_log, select_body, spec_graph_to_mermaid,
    spec_graph_to_svg,
};

use crate::cli_support::{
    CliResult, options, paths, project_config,
    theme::{LoadedTheme, resolve_loaded_theme},
};
use batch::{BatchConfig, run_batch};
use cli::{ParsedCli, parse_args};
use io::{
    format_fragment_output, source_may_have_includes, with_local_includes,
    write_file_atomic_no_symlink,
};
use subcommand::{DispatchOutcome, HelpTopic, normalize_args, print_help};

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

fn traceability(
    input: Option<OsString>,
    targets: OsString,
    options: &RenderOptions,
) -> CliResult<()> {
    #[cfg(feature = "spec-core")]
    {
        let targets = serde_json::from_str(&fs::read_to_string(targets)?)?;
        let source = match input {
            Some(file) if file != "-" => fs::read_to_string(file)?,
            _ => std_io::read_to_string(std_io::stdin().lock())?,
        };
        let report = sorane_mark::check_traceability(&source, &targets, options)?;
        println!("{}", serde_json::to_string(&report)?);
        Ok(())
    }
    #[cfg(not(feature = "spec-core"))]
    {
        let _ = (input, targets, options);
        Err("--check-traceability requires the specifications feature".into())
    }
}

#[cfg(feature = "spec-core")]
fn extract_law_source(raw: &str, options: &RenderOptions) -> String {
    if let Ok(analysis) = analyze(raw, options) {
        for fence in analysis.fences {
            let lang = fence
                .info
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(
                lang.as_str(),
                "law" | "egov-law" | "law-provision" | "akoma-ntoso" | "akn"
            ) {
                return fence.source;
            }
        }
    }
    raw.to_owned()
}

fn run() -> CliResult<ExitCode> {
    let forwarded = match normalize_args(env::args_os().skip(1))? {
        DispatchOutcome::Help(topic) => {
            print_help(topic);
            return Ok(ExitCode::SUCCESS);
        }
        DispatchOutcome::Init(init_args) => {
            init::run_init(&init_args)?;
            return Ok(ExitCode::SUCCESS);
        }
        DispatchOutcome::Migrate(migrate_args) => {
            return migrate::run_migrate(&migrate_args);
        }
        DispatchOutcome::Forward(args) => args,
    };
    let args = match parse_args(forwarded)? {
        ParsedCli::Help => {
            print_help(HelpTopic::Overview);
            return Ok(ExitCode::SUCCESS);
        }
        ParsedCli::Run(cli) => cli,
    };
    if let Some(target) = args.schema {
        let schema = sorane_mark::json_schema(target);
        println!("{}", serde_json::to_string_pretty(&schema)?);
        return Ok(ExitCode::SUCCESS);
    }
    if args.fences_markdown {
        print!("{}", sorane_mark::fence_catalog_markdown());
        return Ok(ExitCode::SUCCESS);
    }
    if args.lint_rules_markdown {
        print!("{}", sorane_mark::lint_rules_markdown());
        return Ok(ExitCode::SUCCESS);
    }
    args.validate_pre_config()?;

    let start_dir = args.start_dir();
    let loaded_cfg = project_config::load_project_config_with_profile(
        args.config_file.as_deref(),
        args.no_config,
        args.profile.as_deref(),
        &start_dir,
    )?;
    let cfg_ref = loaded_cfg.as_ref().map(|c| &c.config);
    let eff_cache_dir = options::resolve_cache_dir(
        args.no_cache,
        args.cache_dir.as_deref(),
        loaded_cfg.as_ref(),
    )?;
    let eff_include_dir =
        options::resolve_include_dir(args.include_dir.as_deref(), loaded_cfg.as_ref())?;
    let mut options = options::assemble_render_options(
        args.cli_options.clone(),
        loaded_cfg.as_ref(),
        args.highlight,
        &args.cli_targets,
        &args.vars_files,
    )?;
    if args.source_lines {
        options.emit_source_lines = true;
    }
    if args.inline_footnotes {
        options.footnotes = FootnoteMode::InlinePaged;
    }
    if args.sectionize {
        options.sectionize = true;
    }
    if args.allow_safe_html {
        options.allow_safe_html = true;
    }
    if let Some(dialect) = args.dialect {
        options.dialect = dialect;
    }
    if args.needs_includes()
        && let Some(dir) = &eff_include_dir
    {
        project_config::load_includes_from_dir(dir, dir, &mut options.includes)?;
    }
    let base_standalone = cfg_ref
        .and_then(|c| c.standalone.clone())
        .unwrap_or_default();
    let base_chunks = cfg_ref.and_then(|c| c.chunks.clone()).unwrap_or_default();
    let base_llms = cfg_ref.and_then(|c| c.llms.clone()).unwrap_or_default();

    if let Some(ref targets) = args.trace_targets {
        args.validate_trace_flags()?;
        traceability(args.inputs.first().cloned(), targets.clone(), &options)?;
        return Ok(ExitCode::SUCCESS);
    }
    args.validate_post_config()?;

    if args.diff_any() {
        let before_src = fs::read_to_string(&args.inputs[0])?;
        let after_src = fs::read_to_string(&args.inputs[1])?;
        let report = diff_specs(&before_src, &after_src, &options)?;
        if args.diff_markdown {
            print!("{}", diff_specs_to_markdown(&report));
        } else {
            println!("{}", serde_json::to_string(&report)?);
        }
        if args.fail_on_breaking && report.has_breaking_changes {
            return Ok(ExitCode::FAILURE);
        }
        return Ok(ExitCode::SUCCESS);
    }

    if args.law_amendment {
        #[cfg(feature = "spec-core")]
        {
            let before_raw = fs::read_to_string(&args.inputs[0])?;
            let after_raw = fs::read_to_string(&args.inputs[1])?;
            let before_law = extract_law_source(&before_raw, &options);
            let after_law = extract_law_source(&after_raw, &options);
            let yaml = sorane_mark::diff_laws_to_amendment(&before_law, &after_law)?;
            print!("{yaml}");
            return Ok(ExitCode::SUCCESS);
        }
        #[cfg(not(feature = "spec-core"))]
        {
            return Err("--law-amendment requires the specifications feature".into());
        }
    }

    if let Some(ref format_name) = args.export_law_xml {
        #[cfg(feature = "spec-core")]
        {
            let fmt: sorane_mark::LawXmlFormat = format_name.parse()?;
            let raw = match args.inputs.first().map(OsString::as_os_str) {
                Some(file) if file != "-" => fs::read_to_string(file)?,
                _ => std_io::read_to_string(std_io::stdin().lock())?,
            };
            let law_src = extract_law_source(&raw, &options);
            let xml = sorane_mark::export_law_xml(&law_src, fmt)?;
            print!("{xml}");
            return Ok(ExitCode::SUCCESS);
        }
        #[cfg(not(feature = "spec-core"))]
        {
            let _ = format_name;
            return Err("--export-law-xml requires the specifications feature".into());
        }
    }

    if args.xml2rfc {
        let single_file = args
            .inputs
            .first()
            .filter(|file| file.as_os_str() != "-")
            .map(PathBuf::from);
        let raw = match single_file.as_deref() {
            Some(file) => fs::read_to_string(file)?,
            None => std_io::read_to_string(std_io::stdin().lock())?,
        };
        if source_may_have_includes(&raw) {
            options = with_local_includes(
                &options,
                single_file.as_deref(),
                &raw,
                eff_include_dir.as_deref(),
            )?;
        }
        let xml = sorane_mark::export_xml2rfc_v3(&raw, &options)?;
        print!("{xml}");
        return Ok(ExitCode::SUCCESS);
    }

    let chunks_any = args.chunks_any();
    let llms_any = args.llms_any();
    let linting = args.linting();
    let allow_config_theme = !linting
        && !args.select_json
        && !args.analyze_json
        && !args.extract_specs_json
        && !args.verify_decisions_json
        && !args.diff_any()
        && !args.law_amendment
        && args.export_law_xml.is_none()
        && !args.spec_graph_any()
        && !chunks_any
        && !args.resolved_markdown
        && !args.ai_markdown
        && !args.typst
        && (!llms_any || args.standalone || args.md_mirrors)
        && args.format.is_none();
    let theme = resolve_loaded_theme(
        args.theme_file.as_deref(),
        args.theme_light_file.as_deref(),
        args.theme_dark_file.as_deref(),
        args.token_file.as_ref(),
        allow_config_theme.then_some(loaded_cfg.as_ref()).flatten(),
        true,
    )?;
    if args.fences_json && theme.is_dual() {
        return Err("--fences-json does not support dual themes".into());
    }
    let mut lint_options: LintOptions = match &args.lint_config {
        Some(file) => serde_json::from_str(&fs::read_to_string(file)?)?,
        None => cfg_ref.and_then(|c| c.lint.clone()).unwrap_or_default(),
    };
    if let Some(profile) = args.lint_profile {
        lint_options.profile = Some(profile);
    }

    let effective_jobs = args
        .jobs
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
        })
        .max(1);

    if let Some(ref suite_path) = args.spec_suite {
        let out_dir = args
            .out_dir
            .as_deref()
            .ok_or("--spec-suite requires --out-dir DIR")?;
        return spec_suite::run_spec_suite(&spec_suite::SpecSuiteRunConfig {
            suite_path,
            out_dir,
            args: &args,
            base_options: &options,
            base_standalone: &base_standalone,
            base_llms: &base_llms,
            theme: &theme,
            eff_cache_dir: eff_cache_dir.as_deref(),
            eff_include_dir: eff_include_dir.as_deref(),
        });
    }

    let is_batch = !args.slides_html
        && (args.out_dir.is_some()
            || args.inputs.len() > 1
            || (args.inputs.len() == 1
                && args.inputs[0] != "-"
                && Path::new(&args.inputs[0]).is_dir()));

    if is_batch {
        return run_batch(&BatchConfig {
            args: &args,
            options: &options,
            lint_options: &lint_options,
            base_standalone: &base_standalone,
            base_chunks: &base_chunks,
            base_llms: &base_llms,
            base_publication: cfg_ref.and_then(|c| c.publication.as_ref()),
            theme: &theme,
            eff_cache_dir: eff_cache_dir.as_deref(),
            eff_include_dir: eff_include_dir.as_deref(),
            effective_jobs,
        });
    }

    let single_input = args.inputs.first().cloned();
    let single_uri = match &single_input {
        Some(file) if file != "-" => paths::normalize_display_path(Path::new(file)),
        _ => "<stdin>".to_owned(),
    };
    let single_path = single_input
        .as_ref()
        .filter(|file| *file != "-")
        .map(PathBuf::from);
    let source = match single_input.as_deref() {
        Some(file) if file != "-" => fs::read_to_string(file)?,
        _ => std_io::read_to_string(std_io::stdin().lock())?,
    };
    if args.needs_includes() && source_may_have_includes(&source) {
        options = with_local_includes(
            &options,
            single_path.as_deref(),
            &source,
            eff_include_dir.as_deref(),
        )?;
    }
    if args.select_json {
        println!(
            "{}",
            serde_json::to_string(&select_body(&source, &options)?)?
        );
    } else if args.analyze_json {
        println!("{}", serde_json::to_string(&analyze(&source, &options)?)?);
    } else if args.extract_specs_json {
        println!(
            "{}",
            serde_json::to_string(&extract_specs(&source, &options)?)?
        );
    } else if args.verify_decisions_json {
        #[cfg(feature = "spec-core")]
        {
            let report = sorane_mark::verify_decision_tables(&source, &options)?;
            println!("{}", serde_json::to_string(&report)?);
            if !report.ok {
                return Ok(ExitCode::FAILURE);
            }
        }
        #[cfg(not(feature = "spec-core"))]
        {
            return Err("--verify-decisions-json requires the specifications feature".into());
        }
    } else if args.spec_graph_any() {
        let graph = build_spec_graph(&[(single_uri.as_str(), source.as_str())], &options)?;
        if args.spec_graph_json {
            println!("{}", serde_json::to_string(&graph)?);
        } else if args.spec_graph_mermaid {
            print!("{}", spec_graph_to_mermaid(&graph));
        } else if args.spec_graph_svg {
            print!("{}", spec_graph_to_svg(&graph));
        }
    } else if chunks_any {
        let doc_id = base_chunks
            .doc_id
            .clone()
            .or_else(|| (single_uri != "<stdin>").then(|| single_uri.clone()));
        let chunk_options = args.chunk_options(&base_chunks, doc_id);
        let doc_chunks = chunk(&source, &options, &chunk_options)?;
        if args.chunks_jsonl {
            for ch in doc_chunks.chunks {
                println!("{}", serde_json::to_string(&ch)?);
            }
        } else {
            println!("{}", serde_json::to_string(&doc_chunks)?);
        }
    } else if args.ai_markdown {
        let ai_md_options = args.ai_markdown_options(&base_llms);
        let doc = export_ai_markdown(&source, &options, &ai_md_options)?;
        print!("{}", doc.markdown);
    } else if args.llms_txt {
        let llms_options = args.llms_options(&base_llms);
        let rel_path = single_path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document.md".to_owned());
        let (entry, _) = llms_entry_from_source(&rel_path, &source, &options, &llms_options)?;
        print!("{}", generate_llms_txt(&[entry], &llms_options));
    } else if args.llms_full_txt {
        let llms_options = args.llms_options(&base_llms);
        let rel_path = single_path
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document.md".to_owned());
        let (entry, doc) = llms_entry_from_source(&rel_path, &source, &options, &llms_options)?;
        print!(
            "{}",
            generate_llms_full_txt_from_exported(&[(entry, doc.markdown)], &llms_options)
        );
    } else if args.resolved_markdown {
        let resolve_options = ResolveOptions {
            include_front_matter: args.keep_front_matter,
            normalize_blank_lines: true,
            ..ResolveOptions::default()
        };
        print!("{}", resolve_markdown(&source, &options, &resolve_options)?);
    } else if args.typst {
        print!(
            "{}",
            export_typst(&source, &options, &args.typst_options())?
        );
    } else if args.standalone {
        let standalone_options = args.standalone_options(&base_standalone);
        let renderer = theme.configure_renderer(&options);
        let html = if let Some(ref dir) = eff_cache_dir {
            let mut cache = DiskFenceCache::open(dir)?;
            let mut extensions = RenderExtensions::new().with_cache(&mut cache);
            renderer.render_standalone_with_extensions(
                &source,
                &standalone_options,
                &mut extensions,
            )?
        } else {
            renderer.render_standalone(&source, &standalone_options)?
        };
        print!("{html}");
    } else if linting {
        let report = if args.fix_mode {
            let file = single_input
                .as_deref()
                .filter(|p| *p != "-")
                .ok_or("--fix requires a file path (cannot modify stdin)")?;
            let fixed = fix_lint(&source, &options, &lint_options)?;
            if !fixed.applied.is_empty() {
                write_file_atomic_no_symlink(Path::new(file), fixed.source.as_bytes())?;
                eprintln!("Fixed {} issue(s) in {single_uri}", fixed.applied.len());
            }
            fixed.remaining
        } else {
            lint(&source, &options, &lint_options)?
        };
        if args.lint_sarif {
            println!(
                "{}",
                serde_json::to_string(&sarif_log(&[(&single_uri, &report)]))?
            );
        } else if args.lint_json {
            println!("{}", serde_json::to_string(&report)?);
        } else {
            for issue in &report.issues {
                println!(
                    "{}:{} {} [{}] {}",
                    issue.line, issue.column, issue.severity, issue.rule, issue.message
                );
            }
        }
        if report.has_errors() || (args.deny_warnings && report.has_warnings()) {
            return Ok(ExitCode::FAILURE);
        }
    } else if args.slides_any() {
        let single_theme = match &theme {
            LoadedTheme::Single(t) => Some(t),
            LoadedTheme::None | LoadedTheme::Dual { .. } => None,
        };
        if theme.is_dual() {
            return Err("--slides-json / --slides-html does not support dual themes".into());
        }
        let deck_opts = args.slides_options();
        let rendered = render_slide_deck_html(&source, &options, &deck_opts, single_theme)?;
        if args.slides_json {
            println!("{}", serde_json::to_string(&rendered)?);
        } else if let Some(ref out_dir) = args.out_dir {
            fs::create_dir_all(out_dir)?;
            write_file_atomic_no_symlink(&out_dir.join("index.html"), rendered.html.as_bytes())?;
            write_file_atomic_no_symlink(&out_dir.join("slides.css"), rendered.css.as_bytes())?;
            write_file_atomic_no_symlink(&out_dir.join("slides.js"), rendered.js.as_bytes())?;
        } else {
            print!("{}", rendered.html);
        }
    } else if args.fences_json {
        let fences: Vec<FenceInput> = serde_json::from_str(&source)?;
        let output: Vec<FenceOutput> = fences
            .iter()
            .map(|fence| {
                let output = match &theme {
                    LoadedTheme::Single(theme) => {
                        render_fence_with_theme(&fence.source, &fence.info, theme)
                    }
                    LoadedTheme::None | LoadedTheme::Dual { .. } => {
                        render_fence(&fence.source, &fence.info)
                    }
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
    } else if let Some(format) = args.format {
        let result = preview(&source, format)?;
        if args.json {
            println!("{}", serde_json::to_string(&result)?);
        } else {
            print!("{}", result.html);
        }
    } else {
        let renderer = theme.configure_renderer(&options);
        let rendered = if let Some(ref dir) = eff_cache_dir {
            let mut cache = DiskFenceCache::open(dir)?;
            let mut extensions = RenderExtensions::new().with_cache(&mut cache);
            renderer.render_with_extensions(&source, &mut extensions)?
        } else {
            renderer.render(&source)?
        };
        if args.json {
            println!("{}", serde_json::to_string(&rendered)?);
        } else {
            print!("{}", format_fragment_output(&rendered));
        }
    }
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("sorane-render: {error}");
            ExitCode::FAILURE
        }
    }
}

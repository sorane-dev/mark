// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use sorane_mark::{ChunkOptions, PreviewFormat, RenderOptions};

use crate::cli_support::{CliResult, options};

pub(super) const USAGE: &str = "Usage: sorane-render [--config FILE | --no-config] [--profile NAME] [--format markdown|json|jsonl|yaml|toml|csv|tsv|xml] [--json] [--options FILE] [--highlight]\n                     [--cache-dir DIR | --no-cache] [--jobs N] [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [--theme-light FILE] [--theme-dark FILE] [--out-dir DIR] [FILE|DIR|- ...]";

pub(super) struct CliArgs {
    pub(super) json: bool,
    pub(super) fences_json: bool,
    pub(super) select_json: bool,
    pub(super) analyze_json: bool,
    pub(super) chunks_json: bool,
    pub(super) chunks_jsonl: bool,
    pub(super) max_chunk_chars: Option<usize>,
    pub(super) max_heading_level: Option<u8>,
    pub(super) chunk_overlap: Option<usize>,
    pub(super) attach_footnotes: bool,
    pub(super) repeat_table_headers: bool,
    pub(super) expand_fences: bool,
    pub(super) resolved_markdown: bool,
    pub(super) keep_front_matter: bool,
    pub(super) standalone: bool,
    pub(super) no_print_styles: bool,
    pub(super) config_file: Option<PathBuf>,
    pub(super) no_config: bool,
    pub(super) profile: Option<String>,
    pub(super) cache_dir: Option<PathBuf>,
    pub(super) no_cache: bool,
    pub(super) lint_mode: bool,
    pub(super) lint_json: bool,
    pub(super) lint_sarif: bool,
    pub(super) fix_mode: bool,
    pub(super) deny_warnings: bool,
    pub(super) lint_config: Option<OsString>,
    pub(super) trace_targets: Option<OsString>,
    pub(super) format: Option<PreviewFormat>,
    pub(super) cli_options: Option<RenderOptions>,
    pub(super) has_options: bool,
    pub(super) highlight: bool,
    pub(super) cli_targets: Vec<String>,
    pub(super) vars_files: Vec<PathBuf>,
    pub(super) include_dir: Option<PathBuf>,
    pub(super) theme_file: Option<PathBuf>,
    pub(super) theme_light_file: Option<PathBuf>,
    pub(super) theme_dark_file: Option<PathBuf>,
    pub(super) token_file: Option<(bool, PathBuf)>,
    pub(super) out_dir: Option<PathBuf>,
    pub(super) jobs: Option<usize>,
    pub(super) inputs: Vec<OsString>,
}

pub(super) enum ParsedCli {
    Help,
    Run(Box<CliArgs>),
}

impl CliArgs {
    pub(super) fn chunks_any(&self) -> bool {
        self.chunks_json || self.chunks_jsonl
    }

    pub(super) fn linting(&self) -> bool {
        self.lint_mode || self.lint_json || self.lint_sarif
    }

    pub(super) fn has_cli_theme(&self) -> bool {
        self.theme_file.is_some()
            || self.theme_light_file.is_some()
            || self.theme_dark_file.is_some()
            || self.token_file.is_some()
    }

    pub(super) fn needs_includes(&self) -> bool {
        self.format.is_none() && !self.fences_json
    }

    pub(super) fn start_dir(&self) -> PathBuf {
        self.inputs
            .iter()
            .find(|p| *p != "-")
            .map(PathBuf::from)
            .or_else(|| self.out_dir.clone())
            .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }

    pub(super) fn chunk_options(
        &self,
        base: &ChunkOptions,
        doc_id: Option<String>,
    ) -> ChunkOptions {
        ChunkOptions {
            max_chars: self.max_chunk_chars.or(base.max_chars),
            max_heading_level: self.max_heading_level.unwrap_or(base.max_heading_level),
            include_code_in_text: base.include_code_in_text,
            overlap_chars: self.chunk_overlap.unwrap_or(base.overlap_chars),
            attach_referenced_footnotes: self.attach_footnotes || base.attach_referenced_footnotes,
            repeat_table_headers: self.repeat_table_headers || base.repeat_table_headers,
            expand_structured_fences: self.expand_fences || base.expand_structured_fences,
            doc_id,
        }
    }

    pub(super) fn validate_pre_config(&self) -> CliResult<()> {
        let chunks_any = self.chunks_any();
        let lint_mode_count = usize::from(self.lint_mode)
            + usize::from(self.lint_json)
            + usize::from(self.lint_sarif);
        if lint_mode_count > 1 {
            return Err("pass either --lint or --lint-json (or --lint-sarif)".into());
        }
        let linting = lint_mode_count > 0;
        options::validate_common_flag_conflicts(
            self.config_file.is_some(),
            self.no_config,
            self.profile.is_some(),
            self.cache_dir.is_some(),
            self.no_cache,
        )?;
        if self.cache_dir.is_some()
            && (linting
                || self.format.is_some()
                || self.fences_json
                || self.select_json
                || self.analyze_json
                || chunks_any
                || self.resolved_markdown
                || self.trace_targets.is_some())
        {
            return Err(
                "--cache-dir applies to HTML, --json, --standalone, or --out-dir outputs only"
                    .into(),
            );
        }
        if (self.lint_config.is_some() || self.deny_warnings) && !linting {
            return Err(
                "--lint-config and --deny-warnings require --lint or --lint-json (or --lint-sarif)"
                    .into(),
            );
        }
        if self.fix_mode && !linting {
            return Err("--fix requires --lint, --lint-json, or --lint-sarif".into());
        }
        if self.fix_mode && (self.inputs.is_empty() || self.inputs.iter().any(|p| p == "-")) {
            return Err("--fix requires file or directory paths (cannot modify stdin)".into());
        }
        if (self.max_chunk_chars.is_some()
            || self.max_heading_level.is_some()
            || self.chunk_overlap.is_some()
            || self.attach_footnotes
            || self.repeat_table_headers
            || self.expand_fences)
            && !chunks_any
        {
            return Err(
                "--max-chunk-chars, --max-heading-level, --chunk-overlap, --attach-footnotes, --repeat-table-headers, and --expand-fences require --chunks-json or --chunks-jsonl"
                    .into(),
            );
        }
        if self.chunks_json && self.chunks_jsonl {
            return Err("pass either --chunks-json or --chunks-jsonl".into());
        }
        if self.keep_front_matter && !self.resolved_markdown {
            return Err("--keep-front-matter requires --resolved-markdown".into());
        }
        if self.no_print_styles && !self.standalone {
            return Err("--no-print-styles requires --standalone".into());
        }
        if self.out_dir.is_some()
            && (linting
                || self.chunks_jsonl
                || self.format.is_some()
                || self.fences_json
                || self.select_json
                || self.analyze_json
                || self.trace_targets.is_some()
                || self.json)
        {
            return Err(
                "--out-dir applies to --standalone, --chunks-json, --resolved-markdown, or HTML outputs only"
                    .into(),
            );
        }
        if self.inputs.len() > 1 && self.inputs.iter().any(|p| p == "-") {
            return Err("'-' (stdin) cannot be combined with multiple inputs".into());
        }
        if self.out_dir.is_some()
            && (self.inputs.is_empty() || (self.inputs.len() == 1 && self.inputs[0] == "-"))
        {
            return Err(
                "--out-dir requires input files or directories (cannot read from stdin)".into(),
            );
        }

        let is_auto_spec = |p: &Path| p.to_str() == Some("auto") && !p.exists();
        if self.theme_file.as_deref().is_some_and(&is_auto_spec) && self.token_file.is_some() {
            return Err("external theme tokens cannot be combined with --theme auto".into());
        }
        if (self.theme_light_file.is_some() || self.theme_dark_file.is_some())
            && self.theme_file.as_deref().is_some_and(|p| !is_auto_spec(p))
        {
            return Err(
                "--theme-light and --theme-dark cannot be combined with a single --theme".into(),
            );
        }
        if (self.theme_light_file.is_some() || self.theme_dark_file.is_some())
            && self.token_file.is_some()
        {
            return Err("external theme tokens require a single --theme FILE".into());
        }
        if self.highlight && (self.format.is_some() || self.fences_json) {
            return Err("--highlight applies to Markdown documents only".into());
        }
        Ok(())
    }

    pub(super) fn validate_trace_flags(&self) -> CliResult<()> {
        if self.inputs.len() > 1 {
            return Err("--check-traceability takes a single input file".into());
        }
        if self.format.is_some()
            || self.fences_json
            || self.select_json
            || self.analyze_json
            || self.chunks_any()
            || self.resolved_markdown
            || self.standalone
            || self.linting()
            || self.json
            || self.has_cli_theme()
        {
            return Err(
                "--check-traceability takes a fence body, targets and --options only".into(),
            );
        }
        Ok(())
    }

    pub(super) fn validate_post_config(&self) -> CliResult<()> {
        let chunks_any = self.chunks_any();
        let linting = self.linting();
        let has_theme = self.has_cli_theme();
        if self.select_json
            && (self.format.is_some()
                || self.fences_json
                || self.analyze_json
                || chunks_any
                || self.resolved_markdown
                || self.standalone
                || linting
                || self.json
                || has_theme)
        {
            return Err("--select-json takes Markdown and --options only".into());
        }
        if self.analyze_json
            && (self.format.is_some()
                || self.fences_json
                || chunks_any
                || self.resolved_markdown
                || self.standalone
                || linting
                || self.json
                || has_theme)
        {
            return Err("--analyze-json takes Markdown and --options only".into());
        }
        if chunks_any
            && (self.format.is_some()
                || self.fences_json
                || self.resolved_markdown
                || self.standalone
                || linting
                || self.json
                || has_theme)
        {
            return Err("--chunks-json / --chunks-jsonl take Markdown and --options only".into());
        }
        if self.resolved_markdown
            && (self.format.is_some()
                || self.fences_json
                || self.standalone
                || linting
                || self.json
                || has_theme)
        {
            return Err("--resolved-markdown takes Markdown and --options only".into());
        }
        if self.standalone && (self.format.is_some() || self.fences_json || linting || self.json) {
            return Err(
                "--standalone cannot be combined with --format, --fences-json, --lint, or --json"
                    .into(),
            );
        }
        if linting && (self.format.is_some() || self.fences_json || self.json || has_theme) {
            return Err(
                "--lint, --lint-json, and --lint-sarif take Markdown and --options only".into(),
            );
        }
        if self.fences_json && (self.format.is_some() || self.has_options) {
            return Err("--fences-json cannot be combined with --format or --options".into());
        }

        if self.theme_file.is_none() && self.token_file.is_some() {
            return Err("external theme tokens require --theme".into());
        }
        if (self.theme_file.is_some()
            || self.theme_light_file.is_some()
            || self.theme_dark_file.is_some())
            && self.format.is_some()
        {
            return Err("--theme applies to Markdown documents or fences".into());
        }
        Ok(())
    }
}

pub(super) fn print_usage() {
    println!(
        "{USAGE}\n       sorane-render --standalone [--no-print-styles] [--highlight] [--config FILE | --no-config] [--profile NAME] [--cache-dir DIR | --no-cache] [--jobs N] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [--theme-light FILE] [--theme-dark FILE] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --select-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --analyze-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --chunks-json|--chunks-jsonl [--max-chunk-chars N] [--chunk-overlap N] [--max-heading-level 1..6] [--attach-footnotes] [--repeat-table-headers] [--expand-fences] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --resolved-markdown [--keep-front-matter] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render [--lint | --lint-json | --lint-sarif] [--fix] [--lint-config FILE] [--deny-warnings] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|DIR|- ...]\n       sorane-render --check-traceability TARGETS.json [--options FILE] [FILE|-]\n       sorane-render --fences-json [--theme light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [FILE|-]"
    );
}

pub(super) fn parse_args(args: impl IntoIterator<Item = OsString>) -> CliResult<ParsedCli> {
    let mut args = args.into_iter();
    let mut json = false;
    let mut fences_json = false;
    let mut select_json = false;
    let mut analyze_json = false;
    let mut chunks_json = false;
    let mut chunks_jsonl = false;
    let mut max_chunk_chars: Option<usize> = None;
    let mut max_heading_level: Option<u8> = None;
    let mut chunk_overlap: Option<usize> = None;
    let mut attach_footnotes = false;
    let mut repeat_table_headers = false;
    let mut expand_fences = false;
    let mut resolved_markdown = false;
    let mut keep_front_matter = false;
    let mut standalone = false;
    let mut no_print_styles = false;
    let mut config_file: Option<PathBuf> = None;
    let mut no_config = false;
    let mut profile: Option<String> = None;
    let mut cache_dir: Option<PathBuf> = None;
    let mut no_cache = false;
    let mut lint_mode = false;
    let mut lint_json = false;
    let mut lint_sarif = false;
    let mut fix_mode = false;
    let mut deny_warnings = false;
    let mut lint_config = None;
    let mut trace_targets = None;
    let mut format = None;
    let mut cli_options: Option<RenderOptions> = None;
    let mut has_options = false;
    let mut highlight = false;
    let mut cli_targets: Vec<String> = Vec::new();
    let mut vars_files: Vec<PathBuf> = Vec::new();
    let mut include_dir: Option<PathBuf> = None;
    let mut theme_file: Option<PathBuf> = None;
    let mut theme_light_file: Option<PathBuf> = None;
    let mut theme_dark_file: Option<PathBuf> = None;
    let mut token_file = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut jobs: Option<usize> = None;
    let mut inputs: Vec<OsString> = Vec::new();
    let mut flags = true;

    while let Some(arg) = args.next() {
        match arg.to_str().filter(|_| flags) {
            Some("--") => flags = false,
            Some("-h" | "--help") => return Ok(ParsedCli::Help),
            Some("--json") => json = true,
            Some("--select-json") => select_json = true,
            Some("--analyze-json") => analyze_json = true,
            Some("--chunks-json") => chunks_json = true,
            Some("--chunks-jsonl") => chunks_jsonl = true,
            Some("--attach-footnotes") => attach_footnotes = true,
            Some("--repeat-table-headers") => repeat_table_headers = true,
            Some("--expand-fences") => expand_fences = true,
            Some("--chunk-overlap") => {
                let raw = args
                    .next()
                    .ok_or("--chunk-overlap requires a non-negative integer")?;
                let val = raw
                    .to_str()
                    .and_then(|s| s.parse::<usize>().ok())
                    .ok_or("--chunk-overlap requires a non-negative integer")?;
                chunk_overlap = Some(val);
            }
            Some("--target") => {
                let raw = args.next().ok_or("--target requires a target name")?;
                let s = raw.to_str().ok_or("--target must be UTF-8")?;
                options::parse_targets_arg(s, &mut cli_targets);
            }
            Some("--vars") => {
                vars_files.push(PathBuf::from(
                    args.next().ok_or("--vars requires a YAML or JSON file")?,
                ));
            }
            Some("--include-dir") => {
                include_dir = Some(PathBuf::from(
                    args.next().ok_or("--include-dir requires a directory")?,
                ));
            }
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
            Some("--highlight") => highlight = true,
            Some("--config") => {
                config_file = Some(PathBuf::from(
                    args.next().ok_or("--config requires a file")?,
                ));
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
            Some("--cache-dir") => {
                cache_dir = Some(PathBuf::from(
                    args.next().ok_or("--cache-dir requires a directory")?,
                ));
            }
            Some("--no-cache") => no_cache = true,
            Some("--jobs") => {
                let raw = args.next().ok_or("--jobs requires a positive integer")?;
                let val = raw
                    .to_str()
                    .and_then(|s| s.parse::<usize>().ok())
                    .filter(|&n| n > 0)
                    .ok_or("--jobs requires a positive integer")?;
                jobs = Some(val);
            }
            Some("--lint") => lint_mode = true,
            Some("--lint-json") => lint_json = true,
            Some("--lint-sarif") => lint_sarif = true,
            Some("--fix") => fix_mode = true,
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
                cli_options = Some(serde_json::from_str(&fs::read_to_string(file)?)?);
                has_options = true;
            }
            Some("--theme") => {
                theme_file = Some(PathBuf::from(args.next().ok_or("--theme requires a file")?));
            }
            Some("--theme-light") => {
                theme_light_file = Some(PathBuf::from(
                    args.next().ok_or("--theme-light requires a file")?,
                ));
            }
            Some("--theme-dark") => {
                theme_dark_file = Some(PathBuf::from(
                    args.next().ok_or("--theme-dark requires a file")?,
                ));
            }
            Some(flag @ ("--theme-tokens-css" | "--theme-tokens-json")) => {
                if token_file.is_some() {
                    return Err("pass only one external theme token file".into());
                }
                let file = PathBuf::from(args.next().ok_or("theme token option requires a file")?);
                token_file = Some((flag == "--theme-tokens-css", file));
            }
            Some(flag) if flag.starts_with('-') && flag != "-" => {
                return Err(format!("unexpected argument {flag}\n{USAGE}").into());
            }
            _ => inputs.push(arg),
        }
    }

    Ok(ParsedCli::Run(Box::new(CliArgs {
        json,
        fences_json,
        select_json,
        analyze_json,
        chunks_json,
        chunks_jsonl,
        max_chunk_chars,
        max_heading_level,
        chunk_overlap,
        attach_footnotes,
        repeat_table_headers,
        expand_fences,
        resolved_markdown,
        keep_front_matter,
        standalone,
        no_print_styles,
        config_file,
        no_config,
        profile,
        cache_dir,
        no_cache,
        lint_mode,
        lint_json,
        lint_sarif,
        fix_mode,
        deny_warnings,
        lint_config,
        trace_targets,
        format,
        cli_options,
        has_options,
        highlight,
        cli_targets,
        vars_files,
        include_dir,
        theme_file,
        theme_light_file,
        theme_dark_file,
        token_file,
        out_dir,
        jobs,
        inputs,
    })))
}

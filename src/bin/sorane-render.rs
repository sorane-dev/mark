// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    env,
    error::Error,
    ffi::OsString,
    fs, io,
    path::{Component, Path, PathBuf},
    process::ExitCode,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use pulldown_cmark::{Event, Parser, Tag};
use serde::{Deserialize, Serialize};
#[path = "shared/project_config.rs"]
mod project_config;

use sorane_mark::{
    ChunkOptions, DiskFenceCache, DocumentChunks, FenceCache, LintOptions, LintReport, LintSummary,
    MemoryFenceCache, PreviewFormat, RenderExtensions, RenderOptions, RenderedDocument, Renderer,
    ResolveOptions, StandaloneOptions, Theme, ThemeTokenSource, analyze, chunk, fix_lint, lint,
    lint_workspace_with_known_paths, preview, render_fence, render_fence_with_theme,
    resolve_markdown, sarif_log, select_body,
};

const USAGE: &str = "Usage: sorane-render [--config FILE | --no-config] [--profile NAME] [--format markdown|json|jsonl|yaml|toml|csv|tsv|xml] [--json] [--options FILE] [--highlight]\n                     [--cache-dir DIR | --no-cache] [--jobs N] [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [--theme-light FILE] [--theme-dark FILE] [--out-dir DIR] [FILE|DIR|- ...]";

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
    let mut dir_name_counts: HashMap<String, usize> = HashMap::new();
    let mut metas: Vec<(PathBuf, fs::Metadata)> = Vec::with_capacity(inputs.len());
    for arg in inputs {
        let path = PathBuf::from(arg);
        let meta = fs::metadata(&path)?;
        if meta.is_dir()
            && multi
            && let Some(name) = path
                .file_name()
                .filter(|name| *name != "." && *name != "..")
        {
            *dir_name_counts
                .entry(name.to_string_lossy().to_ascii_lowercase())
                .or_insert(0) += 1;
        }
        metas.push((path, meta));
    }

    let mut raw: Vec<(PathBuf, String, PathBuf, bool)> = Vec::new();
    for (path, meta) in metas {
        if meta.is_dir() {
            let prefix = if multi {
                let base = path
                    .file_name()
                    .filter(|name| *name != "." && *name != "..");
                let collides = base.is_some_and(|name| {
                    dir_name_counts
                        .get(&name.to_string_lossy().to_ascii_lowercase())
                        .copied()
                        .unwrap_or(0)
                        > 1
                });
                if collides {
                    let sanitized = sanitize_rel_components(&path);
                    if sanitized.as_os_str().is_empty() {
                        base.map(PathBuf::from)
                    } else {
                        Some(sanitized)
                    }
                } else {
                    base.map(PathBuf::from)
                }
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

    let explicit_stem_key = |rel: &Path| -> String {
        rel.file_stem()
            .unwrap_or(rel.as_os_str())
            .to_string_lossy()
            .to_ascii_lowercase()
    };
    let mut file_name_counts: HashMap<String, usize> = HashMap::new();
    for (_, _, rel, from_dir) in &raw {
        if !from_dir {
            *file_name_counts.entry(explicit_stem_key(rel)).or_insert(0) += 1;
        }
    }

    let collected = raw
        .into_iter()
        .map(|(path, display_path, rel_out, from_dir)| {
            let final_rel = if !from_dir
                && file_name_counts
                    .get(&explicit_stem_key(&rel_out))
                    .copied()
                    .unwrap_or(0)
                    > 1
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

static ATOMIC_WRITE_SEQ: AtomicUsize = AtomicUsize::new(0);

fn write_file_atomic_no_symlink(dest: &Path, content: &[u8]) -> Result<(), Box<dyn Error>> {
    use std::io::Write as _;

    if fs::symlink_metadata(dest).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(format!("refusing to write through symlink: {}", dest.display()).into());
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let seq = ATOMIC_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("output");
    let tmp = parent.join(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    let written = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(content)?;
        file.flush()?;
        Ok(())
    })();
    if let Err(err) = written {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    if let Err(err) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

fn write_batch_file(out_dir: &Path, rel: &Path, content: &str) -> Result<(), Box<dyn Error>> {
    if rel
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(format!("invalid batch output relative path: {}", rel.display()).into());
    }
    let dest = out_dir.join(rel);
    if fs::symlink_metadata(&dest).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(format!("refusing to access symlink destination: {}", dest.display()).into());
    }
    if let Ok(existing) = fs::read(&dest)
        && existing == content.as_bytes()
    {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    write_file_atomic_no_symlink(&dest, content.as_bytes())
}

fn normalize_ws_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let is_abs = replaced.starts_with('/');
    let mut stack: Vec<&str> = Vec::new();
    for part in replaced.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if let Some(&top) = stack.last()
                    && top != ".."
                {
                    stack.pop();
                } else if !is_abs {
                    stack.push("..");
                }
            }
            _ => stack.push(part),
        }
    }
    let joined = stack.join("/");
    if is_abs { format!("/{joined}") } else { joined }
}

fn resolve_ws_path(from_file: &str, rel_target: &str) -> String {
    let norm_from = normalize_ws_path(from_file);
    let replaced = rel_target.trim().replace('\\', "/");
    if replaced.starts_with('/') {
        return normalize_ws_path(&replaced);
    }
    let base_dir = match norm_from.rfind('/') {
        Some(pos) => &norm_from[..pos],
        None => "",
    };
    if base_dir.is_empty() {
        normalize_ws_path(&replaced)
    } else {
        normalize_ws_path(&format!("{base_dir}/{replaced}"))
    }
}

fn collect_existing_markdown_targets(
    entries: &[(String, PathBuf, String)],
    options: &RenderOptions,
) -> Result<HashSet<String>, Box<dyn Error>> {
    let mut existing = HashSet::new();
    for (display_path, fs_path, source) in entries {
        let parent = fs_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let body_text: Cow<'_, str> = if source.contains("{{") || source.contains(":::") {
            select_body(source, options)?.text
        } else {
            Cow::Borrowed(source)
        };
        let may_have_md_link = body_text
            .as_bytes()
            .windows(3)
            .any(|w| w.eq_ignore_ascii_case(b".md"))
            || body_text
                .as_bytes()
                .windows(9)
                .any(|w| w.eq_ignore_ascii_case(b".markdown"));
        if may_have_md_link {
            for event in Parser::new(body_text.as_ref()) {
                let Event::Start(Tag::Link { dest_url, .. }) = event else {
                    continue;
                };
                let trimmed = dest_url.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                let before_hash = trimmed.split_once('#').map_or(trimmed, |(p, _)| p);
                let path_part = before_hash
                    .split_once('?')
                    .map_or(before_hash, |(p, _)| p)
                    .trim();
                if path_part.is_empty() {
                    continue;
                }
                let before_slash = path_part.split('/').next().unwrap_or("");
                if before_slash.contains(':') {
                    continue;
                }
                let lower = path_part.to_ascii_lowercase();
                if !(lower.ends_with(".md") || lower.ends_with(".markdown")) {
                    continue;
                }
                if parent.join(path_part).is_file() {
                    existing.insert(resolve_ws_path(display_path, path_part));
                }
            }
        }
        let mut fence_char: Option<u8> = None;
        for line in source.lines() {
            let trimmed = line.trim_start();
            if let Some(fc) = fence_char {
                if trimmed.bytes().take_while(|&b| b == fc).count() >= 3
                    && trimmed.bytes().all(|b| b == fc || b.is_ascii_whitespace())
                {
                    fence_char = None;
                }
                continue;
            }
            if trimmed.starts_with("```") {
                fence_char = Some(b'`');
                continue;
            }
            if trimmed.starts_with("~~~") {
                fence_char = Some(b'~');
                continue;
            }
            if let Some(after_colons) = trimmed.strip_prefix(":::") {
                let rest = after_colons.trim();
                if let Some(path_part) = rest.strip_prefix("include").and_then(|s| {
                    let s = s.trim_start();
                    (!s.is_empty()).then(|| s.split_whitespace().next().unwrap_or(""))
                }) && !path_part.is_empty()
                    && parent.join(path_part).is_file()
                {
                    existing.insert(resolve_ws_path(display_path, path_part));
                }
            }
            let mut search = line;
            while let Some(pos) = search.find("{{") {
                let after = &search[pos + 2..];
                let Some(end) = after.find("}}") else {
                    break;
                };
                let inner = after[..end].trim();
                if let Some(inc) = inner.strip_prefix("include:") {
                    let path_part = inc.trim();
                    if !path_part.is_empty() && parent.join(path_part).is_file() {
                        existing.insert(resolve_ws_path(display_path, path_part));
                    }
                }
                search = &after[end + 2..];
            }
        }
    }
    Ok(existing)
}

fn run() -> Result<ExitCode, Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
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
    let mut vars_files: Vec<OsString> = Vec::new();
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
            Some("-h" | "--help") => {
                println!(
                    "{USAGE}\n       sorane-render --standalone [--no-print-styles] [--highlight] [--config FILE | --no-config] [--profile NAME] [--cache-dir DIR | --no-cache] [--jobs N] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [--theme-light FILE] [--theme-dark FILE] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --select-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --analyze-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --chunks-json|--chunks-jsonl [--max-chunk-chars N] [--chunk-overlap N] [--max-heading-level 1..6] [--attach-footnotes] [--repeat-table-headers] [--expand-fences] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --resolved-markdown [--keep-front-matter] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render [--lint | --lint-json | --lint-sarif] [--fix] [--lint-config FILE] [--deny-warnings] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|DIR|- ...]\n       sorane-render --check-traceability TARGETS.json [--options FILE] [FILE|-]\n       sorane-render --fences-json [--theme light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [FILE|-]"
                );
                return Ok(ExitCode::SUCCESS);
            }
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
                for part in s.split(',') {
                    let t = part.trim().to_ascii_lowercase();
                    if !t.is_empty() && !cli_targets.contains(&t) {
                        cli_targets.push(t);
                    }
                }
            }
            Some("--vars") => {
                vars_files.push(args.next().ok_or("--vars requires a YAML or JSON file")?);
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

    let chunks_any = chunks_json || chunks_jsonl;
    let lint_mode_count = usize::from(lint_mode) + usize::from(lint_json) + usize::from(lint_sarif);
    if lint_mode_count > 1 {
        return Err("pass either --lint or --lint-json (or --lint-sarif)".into());
    }
    let linting = lint_mode_count > 0;
    if config_file.is_some() && no_config {
        return Err("--config and --no-config cannot be used together".into());
    }
    if profile.is_some() && no_config {
        return Err("--profile and --no-config cannot be used together".into());
    }
    if cache_dir.is_some() && no_cache {
        return Err("--cache-dir and --no-cache cannot be used together".into());
    }
    if cache_dir.is_some()
        && (linting
            || format.is_some()
            || fences_json
            || select_json
            || analyze_json
            || chunks_any
            || resolved_markdown
            || trace_targets.is_some())
    {
        return Err(
            "--cache-dir applies to HTML, --json, --standalone, or --out-dir outputs only".into(),
        );
    }
    if (lint_config.is_some() || deny_warnings) && !linting {
        return Err(
            "--lint-config and --deny-warnings require --lint or --lint-json (or --lint-sarif)"
                .into(),
        );
    }
    if fix_mode && !linting {
        return Err("--fix requires --lint, --lint-json, or --lint-sarif".into());
    }
    if fix_mode && (inputs.is_empty() || inputs.iter().any(|p| p == "-")) {
        return Err("--fix requires file or directory paths (cannot modify stdin)".into());
    }
    if (max_chunk_chars.is_some()
        || max_heading_level.is_some()
        || chunk_overlap.is_some()
        || attach_footnotes
        || repeat_table_headers
        || expand_fences)
        && !chunks_any
    {
        return Err(
            "--max-chunk-chars, --max-heading-level, --chunk-overlap, --attach-footnotes, --repeat-table-headers, and --expand-fences require --chunks-json or --chunks-jsonl"
                .into(),
        );
    }
    if chunks_json && chunks_jsonl {
        return Err("pass either --chunks-json or --chunks-jsonl".into());
    }
    if keep_front_matter && !resolved_markdown {
        return Err("--keep-front-matter requires --resolved-markdown".into());
    }
    if no_print_styles && !standalone {
        return Err("--no-print-styles requires --standalone".into());
    }
    if out_dir.is_some()
        && (linting
            || chunks_jsonl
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

    let is_auto_spec = |p: &Path| p.to_str() == Some("auto") && !p.exists();
    if theme_file.as_deref().is_some_and(&is_auto_spec) && token_file.is_some() {
        return Err("external theme tokens cannot be combined with --theme auto".into());
    }
    if (theme_light_file.is_some() || theme_dark_file.is_some())
        && theme_file.as_deref().is_some_and(|p| !is_auto_spec(p))
    {
        return Err(
            "--theme-light and --theme-dark cannot be combined with a single --theme".into(),
        );
    }
    if (theme_light_file.is_some() || theme_dark_file.is_some()) && token_file.is_some() {
        return Err("external theme tokens require a single --theme FILE".into());
    }
    if highlight && (format.is_some() || fences_json) {
        return Err("--highlight applies to Markdown documents only".into());
    }

    let has_theme = theme_file.is_some()
        || theme_light_file.is_some()
        || theme_dark_file.is_some()
        || token_file.is_some();
    let start_dir = inputs
        .iter()
        .find(|p| *p != "-")
        .map(PathBuf::from)
        .or_else(|| out_dir.clone())
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let loaded_cfg = project_config::load_project_config_with_profile(
        config_file.as_deref(),
        no_config,
        profile.as_deref(),
        &start_dir,
    )
    .map_err(|err| -> Box<dyn Error> { err })?;
    let cfg_ref = loaded_cfg.as_ref().map(|c| &c.config);
    let eff_cache_dir: Option<PathBuf> = if no_cache {
        None
    } else if let Some(dir) = cache_dir {
        Some(dir)
    } else {
        loaded_cfg
            .as_ref()
            .and_then(|loaded| loaded.config.cache_dir.as_deref().map(|dir| (loaded, dir)))
            .map(|(loaded, dir)| loaded.resolve_confined_path(dir))
            .transpose()
            .map_err(|err| -> Box<dyn Error> { err })?
    };
    let eff_include_dir: Option<PathBuf> = match include_dir {
        Some(dir) => Some(dir),
        None => loaded_cfg
            .as_ref()
            .and_then(|loaded| {
                loaded
                    .config
                    .include_dir
                    .as_deref()
                    .map(|dir| (loaded, dir))
            })
            .map(|(loaded, dir)| loaded.resolve_confined_path(dir))
            .transpose()
            .map_err(|err| -> Box<dyn Error> { err })?,
    };
    let mut options = cli_options
        .or_else(|| cfg_ref.and_then(|c| c.options.clone()))
        .unwrap_or_default();
    if highlight {
        options.highlight_code = true;
    }
    if !cli_targets.is_empty() {
        options.targets = cli_targets;
    }
    let cli_opts_vars = has_options.then(|| std::mem::take(&mut options.vars));
    if let Some(loaded) = loaded_cfg.as_ref() {
        for raw_path in &loaded.config.vars_files {
            let vars_path = loaded
                .resolve_confined_path(raw_path)
                .map_err(|err| -> Box<dyn Error> { err })?;
            project_config::load_vars_file(&vars_path, &mut options.vars)
                .map_err(|err| -> Box<dyn Error> { err })?;
        }
    }
    if let Some(cli_vars) = cli_opts_vars {
        options.vars.extend(cli_vars);
    }
    for vars_file in vars_files {
        project_config::load_vars_file(Path::new(&vars_file), &mut options.vars)
            .map_err(|err| -> Box<dyn Error> { err })?;
    }
    let needs_includes = format.is_none() && !fences_json;
    if needs_includes && let Some(dir) = &eff_include_dir {
        project_config::load_includes_from_dir(dir, dir, &mut options.includes)
            .map_err(|err| -> Box<dyn Error> { err })?;
    }
    let base_standalone = cfg_ref
        .and_then(|c| c.standalone.clone())
        .unwrap_or_default();
    let base_chunks = cfg_ref.and_then(|c| c.chunks.clone()).unwrap_or_default();

    if let Some(targets) = trace_targets {
        if inputs.len() > 1 {
            return Err("--check-traceability takes a single input file".into());
        }
        if format.is_some()
            || fences_json
            || select_json
            || analyze_json
            || chunks_any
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
            || chunks_any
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
            || chunks_any
            || resolved_markdown
            || standalone
            || linting
            || json
            || has_theme)
    {
        return Err("--analyze-json takes Markdown and --options only".into());
    }
    if chunks_any
        && (format.is_some()
            || fences_json
            || resolved_markdown
            || standalone
            || linting
            || json
            || has_theme)
    {
        return Err("--chunks-json / --chunks-jsonl take Markdown and --options only".into());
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

    if theme_file.is_none() && token_file.is_some() {
        return Err("external theme tokens require --theme".into());
    }
    if (theme_file.is_some() || theme_light_file.is_some() || theme_dark_file.is_some())
        && format.is_some()
    {
        return Err("--theme applies to Markdown documents or fences".into());
    }
    let allow_config_theme = !linting
        && !select_json
        && !analyze_json
        && !chunks_any
        && !resolved_markdown
        && format.is_none();
    let theme = resolve_loaded_theme(
        theme_file,
        theme_light_file,
        theme_dark_file,
        token_file,
        allow_config_theme.then_some(loaded_cfg.as_ref()).flatten(),
    )?;
    if fences_json && matches!(theme, LoadedTheme::Dual { .. }) {
        return Err("--fences-json does not support dual themes".into());
    }
    let lint_options: LintOptions = match lint_config {
        Some(file) => serde_json::from_str(&fs::read_to_string(file)?)?,
        None => cfg_ref.and_then(|c| c.lint.clone()).unwrap_or_default(),
    };

    let effective_jobs = jobs
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
        })
        .max(1);

    let is_batch = out_dir.is_some()
        || inputs.len() > 1
        || (inputs.len() == 1 && inputs[0] != "-" && Path::new(&inputs[0]).is_dir());

    if is_batch {
        if format.is_some() || fences_json || select_json || analyze_json || json {
            return Err(
                "multi-file/directory inputs support --lint, --lint-json, --lint-sarif, --chunks-json, --chunks-jsonl, or --out-dir outputs only"
                    .into(),
            );
        }
        let batch_inputs = collect_inputs(&inputs)?;
        if linting {
            let mut file_entries: Vec<(String, PathBuf, String)> =
                Vec::with_capacity(batch_inputs.len());
            for item in &batch_inputs {
                let mut source = fs::read_to_string(&item.path)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                if fix_mode {
                    let fixed = fix_lint(&source, &options, &lint_options)
                        .map_err(|err| format!("{}: {err}", item.display_path))?;
                    if !fixed.applied.is_empty() {
                        write_file_atomic_no_symlink(&item.path, fixed.source.as_bytes())
                            .map_err(|err| format!("{}: {err}", item.display_path))?;
                        eprintln!(
                            "Fixed {} issue(s) in {}",
                            fixed.applied.len(),
                            item.display_path
                        );
                        source = fixed.source;
                    }
                }
                file_entries.push((item.display_path.clone(), item.path.clone(), source));
            }
            let existing_paths = collect_existing_markdown_targets(&file_entries, &options)?;
            let ws_pairs: Vec<(&str, &str)> = file_entries
                .iter()
                .map(|(path, _, src)| (path.as_str(), src.as_str()))
                .collect();
            let ws_report = lint_workspace_with_known_paths(
                &ws_pairs,
                &existing_paths,
                &options,
                &lint_options,
            )?;
            if lint_sarif {
                let pairs: Vec<(&str, &LintReport)> = ws_report
                    .files
                    .iter()
                    .map(|f| (f.path.as_str(), &f.report))
                    .collect();
                println!("{}", serde_json::to_string(&sarif_log(&pairs))?);
            } else if lint_json {
                let files: Vec<BatchLintFile<'_>> = ws_report
                    .files
                    .iter()
                    .map(|f| BatchLintFile {
                        path: f.path.as_str(),
                        issues: &f.report.issues,
                        summary: f.report.summary,
                    })
                    .collect();
                let output = BatchLintOutput {
                    files,
                    summary: BatchLintSummary {
                        files: ws_report.files.len(),
                        errors: ws_report.summary.errors,
                        warnings: ws_report.summary.warnings,
                        infos: ws_report.summary.infos,
                    },
                };
                println!("{}", serde_json::to_string(&output)?);
            } else {
                for file in &ws_report.files {
                    for issue in &file.report.issues {
                        println!(
                            "{}:{}:{} {} [{}] {}",
                            file.path,
                            issue.line,
                            issue.column,
                            issue.severity,
                            issue.rule,
                            issue.message
                        );
                    }
                }
            }
            if ws_report.summary.errors > 0 || (deny_warnings && ws_report.summary.warnings > 0) {
                return Ok(ExitCode::FAILURE);
            }
            return Ok(ExitCode::SUCCESS);
        }

        let local_includes = eff_include_dir
            .is_none()
            .then(|| LocalIncludeCache::new(&options));
        let worker_count = effective_jobs.min(batch_inputs.len()).max(1);

        if chunks_any && out_dir.is_none() {
            let chunk_one = |item: &BatchInput| -> Result<DocumentChunks, String> {
                let source = fs::read_to_string(&item.path)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                let file_options = match &local_includes {
                    Some(include_cache) => include_cache
                        .options_for(&item.path, &source)
                        .map_err(|err| format!("{}: {err}", item.display_path))?,
                    None => BatchOptions::Base(&options),
                };
                let chunk_options = ChunkOptions {
                    max_chars: max_chunk_chars.or(base_chunks.max_chars),
                    max_heading_level: max_heading_level.unwrap_or(base_chunks.max_heading_level),
                    include_code_in_text: base_chunks.include_code_in_text,
                    overlap_chars: chunk_overlap.unwrap_or(base_chunks.overlap_chars),
                    attach_referenced_footnotes: attach_footnotes
                        || base_chunks.attach_referenced_footnotes,
                    repeat_table_headers: repeat_table_headers || base_chunks.repeat_table_headers,
                    expand_structured_fences: expand_fences || base_chunks.expand_structured_fences,
                    doc_id: Some(item.display_path.clone()),
                };
                chunk(&source, file_options.as_ref(), &chunk_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))
            };

            let chunk_results: Vec<Result<DocumentChunks, String>> = if worker_count == 1 {
                batch_inputs.iter().map(chunk_one).collect()
            } else {
                let next_idx = AtomicUsize::new(0);
                let slots: Vec<Mutex<Option<Result<DocumentChunks, String>>>> =
                    (0..batch_inputs.len()).map(|_| Mutex::new(None)).collect();
                std::thread::scope(|scope| {
                    for _ in 0..worker_count {
                        scope.spawn(|| {
                            loop {
                                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                                if idx >= batch_inputs.len() {
                                    break;
                                }
                                let res = chunk_one(&batch_inputs[idx]);
                                *slots[idx].lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
                            }
                        });
                    }
                });
                slots
                    .into_iter()
                    .map(|slot| {
                        slot.into_inner()
                            .unwrap_or_else(|e| e.into_inner())
                            .expect("all batch items processed")
                    })
                    .collect()
            };

            let mut files = Vec::with_capacity(batch_inputs.len());
            for (item, doc_chunks_res) in batch_inputs.iter().zip(chunk_results) {
                let doc_chunks = doc_chunks_res?;
                if chunks_jsonl {
                    for ch in doc_chunks.chunks {
                        println!("{}", serde_json::to_string(&ch)?);
                    }
                } else {
                    files.push(BatchChunkFile {
                        path: item.display_path.as_str(),
                        chunks: doc_chunks,
                    });
                }
            }
            if chunks_json {
                println!(
                    "{}",
                    serde_json::to_string(&serde_json::json!({ "files": files }))?
                );
            }
            return Ok(ExitCode::SUCCESS);
        }

        let Some(ref out_dir) = out_dir else {
            return Err(
                "multi-file/directory export requires --out-dir DIR (or --lint / --lint-json / --lint-sarif / --chunks-json / --chunks-jsonl)"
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
            let dest_key = rel
                .to_string_lossy()
                .replace('\\', "/")
                .to_ascii_lowercase();
            if !seen_dests.insert(dest_key) {
                return Err(format!(
                    "multiple inputs map to the same output path {}",
                    rel.display()
                )
                .into());
            }
            destinations.push(rel);
        }

        let mut created_dirs = HashSet::new();
        for rel_dest in &destinations {
            let dest = out_dir.join(rel_dest);
            if let Some(parent) = dest.parent()
                && created_dirs.insert(parent.to_path_buf())
            {
                fs::create_dir_all(parent)?;
            }
        }

        let standalone_options = StandaloneOptions {
            print_styles: if no_print_styles {
                false
            } else {
                base_standalone.print_styles
            },
            ..base_standalone.clone()
        };
        const BATCH_MEMORY_CACHE_MAX_ENTRIES: usize = 2048;
        let cache = Mutex::new(match eff_cache_dir {
            Some(ref dir) => CliCache::Disk(DiskFenceCache::open(dir)?),
            None => CliCache::Memory(MemoryFenceCache::with_max_entries(
                BATCH_MEMORY_CACHE_MAX_ENTRIES,
            )),
        });

        let render_one = |item: &BatchInput, rel_dest: &Path| -> Result<(), String> {
            let source = fs::read_to_string(&item.path)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
            let file_options = match &local_includes {
                Some(include_cache) => include_cache
                    .options_for(&item.path, &source)
                    .map_err(|err| format!("{}: {err}", item.display_path))?,
                None => BatchOptions::Base(&options),
            };
            let rendered = if chunks_json {
                let chunk_options = ChunkOptions {
                    max_chars: max_chunk_chars.or(base_chunks.max_chars),
                    max_heading_level: max_heading_level.unwrap_or(base_chunks.max_heading_level),
                    include_code_in_text: base_chunks.include_code_in_text,
                    overlap_chars: chunk_overlap.unwrap_or(base_chunks.overlap_chars),
                    attach_referenced_footnotes: attach_footnotes
                        || base_chunks.attach_referenced_footnotes,
                    repeat_table_headers: repeat_table_headers || base_chunks.repeat_table_headers,
                    expand_structured_fences: expand_fences || base_chunks.expand_structured_fences,
                    doc_id: Some(item.display_path.clone()),
                };
                let chunks = chunk(&source, file_options.as_ref(), &chunk_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                serde_json::to_string(&chunks).map_err(|err| err.to_string())?
            } else if resolved_markdown {
                let resolve_options = ResolveOptions {
                    include_front_matter: keep_front_matter,
                    normalize_blank_lines: true,
                };
                resolve_markdown(&source, file_options.as_ref(), &resolve_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?
            } else if standalone {
                let mut cache_ref = &cache;
                let mut extensions = RenderExtensions::new().with_cache(&mut cache_ref);
                configure_renderer(file_options.as_ref(), &theme)
                    .render_standalone_with_extensions(
                        &source,
                        &standalone_options,
                        &mut extensions,
                    )
                    .map_err(|err| format!("{}: {err}", item.display_path))?
            } else {
                let mut cache_ref = &cache;
                let mut extensions = RenderExtensions::new().with_cache(&mut cache_ref);
                let doc = configure_renderer(file_options.as_ref(), &theme)
                    .render_with_extensions(&source, &mut extensions)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                format_fragment_output(&doc)
            };
            write_batch_file(out_dir, rel_dest, &rendered)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
            Ok(())
        };

        if worker_count == 1 {
            for (item, rel_dest) in batch_inputs.iter().zip(destinations.iter()) {
                render_one(item, rel_dest)?;
            }
        } else {
            let next_idx = AtomicUsize::new(0);
            let results: Vec<Mutex<Option<Result<(), String>>>> =
                (0..batch_inputs.len()).map(|_| Mutex::new(None)).collect();
            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    scope.spawn(|| {
                        loop {
                            let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                            if idx >= batch_inputs.len() {
                                break;
                            }
                            let res = render_one(&batch_inputs[idx], &destinations[idx]);
                            *results[idx].lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
                        }
                    });
                }
            });
            for slot in results {
                if let Some(Err(err)) = slot.into_inner().unwrap_or_else(|e| e.into_inner()) {
                    return Err(err.into());
                }
            }
        }
        return Ok(ExitCode::SUCCESS);
    }

    let single_input = inputs.into_iter().next();
    let single_uri = match &single_input {
        Some(file) if file != "-" => normalize_display_path(Path::new(file)),
        _ => "<stdin>".to_owned(),
    };
    let single_path = single_input
        .as_ref()
        .filter(|file| *file != "-")
        .map(PathBuf::from);
    let source = match single_input.as_deref() {
        Some(file) if file != "-" => fs::read_to_string(file)?,
        _ => io::read_to_string(io::stdin().lock())?,
    };
    if needs_includes
        && eff_include_dir.is_none()
        && source_may_have_includes(&source)
        && let Some(path) = single_path.as_deref()
    {
        options = with_local_includes(&options, Some(path))?;
    }
    if select_json {
        println!(
            "{}",
            serde_json::to_string(&select_body(&source, &options)?)?
        );
    } else if analyze_json {
        println!("{}", serde_json::to_string(&analyze(&source, &options)?)?);
    } else if chunks_any {
        let chunk_options = ChunkOptions {
            max_chars: max_chunk_chars.or(base_chunks.max_chars),
            max_heading_level: max_heading_level.unwrap_or(base_chunks.max_heading_level),
            include_code_in_text: base_chunks.include_code_in_text,
            overlap_chars: chunk_overlap.unwrap_or(base_chunks.overlap_chars),
            attach_referenced_footnotes: attach_footnotes
                || base_chunks.attach_referenced_footnotes,
            repeat_table_headers: repeat_table_headers || base_chunks.repeat_table_headers,
            expand_structured_fences: expand_fences || base_chunks.expand_structured_fences,
            doc_id: base_chunks
                .doc_id
                .or_else(|| (single_uri != "<stdin>").then(|| single_uri.clone())),
        };
        let doc_chunks = chunk(&source, &options, &chunk_options)?;
        if chunks_jsonl {
            for ch in doc_chunks.chunks {
                println!("{}", serde_json::to_string(&ch)?);
            }
        } else {
            println!("{}", serde_json::to_string(&doc_chunks)?);
        }
    } else if resolved_markdown {
        let resolve_options = ResolveOptions {
            include_front_matter: keep_front_matter,
            normalize_blank_lines: true,
        };
        print!("{}", resolve_markdown(&source, &options, &resolve_options)?);
    } else if standalone {
        let standalone_options = StandaloneOptions {
            print_styles: if no_print_styles {
                false
            } else {
                base_standalone.print_styles
            },
            ..base_standalone
        };
        let renderer = configure_renderer(&options, &theme);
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
        let report = if fix_mode {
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
    } else if let Some(format) = format {
        let result = preview(&source, format)?;
        if json {
            println!("{}", serde_json::to_string(&result)?);
        } else {
            print!("{}", result.html);
        }
    } else {
        let renderer = configure_renderer(&options, &theme);
        let rendered = if let Some(ref dir) = eff_cache_dir {
            let mut cache = DiskFenceCache::open(dir)?;
            let mut extensions = RenderExtensions::new().with_cache(&mut cache);
            renderer.render_with_extensions(&source, &mut extensions)?
        } else {
            renderer.render(&source)?
        };
        if json {
            println!("{}", serde_json::to_string(&rendered)?);
        } else {
            print!("{}", format_fragment_output(&rendered));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn configure_renderer<'a>(options: &'a RenderOptions, theme: &'a LoadedTheme) -> Renderer<'a> {
    let base = Renderer::with_options(options);
    match theme {
        LoadedTheme::Single(theme) => base.theme(theme),
        LoadedTheme::Dual { light, dark } => base.theme_pair(light, dark),
        LoadedTheme::None => base,
    }
}

fn format_fragment_output(rendered: &RenderedDocument) -> String {
    match &rendered.stylesheet {
        Some(stylesheet) => format!(
            "<style>\n{}</style>\n{}",
            stylesheet.css, rendered.document.html
        ),
        None => rendered.document.html.clone(),
    }
}

fn input_include_dir(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    Some(dir.to_path_buf())
}

fn source_may_have_includes(source: &str) -> bool {
    source.contains(":::") || source.contains("include:")
}

enum BatchOptions<'a> {
    Base(&'a RenderOptions),
    Shared(Arc<RenderOptions>),
}

impl AsRef<RenderOptions> for BatchOptions<'_> {
    fn as_ref(&self) -> &RenderOptions {
        match self {
            Self::Base(opts) => opts,
            Self::Shared(opts) => opts.as_ref(),
        }
    }
}

struct LocalIncludeCache<'a> {
    base: &'a RenderOptions,
    dirs: Mutex<HashMap<PathBuf, Option<Arc<RenderOptions>>>>,
}

impl<'a> LocalIncludeCache<'a> {
    fn new(base: &'a RenderOptions) -> Self {
        Self {
            base,
            dirs: Mutex::new(HashMap::new()),
        }
    }

    fn options_for(
        &self,
        input_path: &Path,
        source: &str,
    ) -> Result<BatchOptions<'a>, Box<dyn Error>> {
        if !source_may_have_includes(source) {
            return Ok(BatchOptions::Base(self.base));
        }
        let Some(dir) = input_include_dir(input_path) else {
            return Ok(BatchOptions::Base(self.base));
        };
        if let Some(cached) = self
            .dirs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&dir)
        {
            return Ok(match cached {
                Some(arc) => BatchOptions::Shared(Arc::clone(arc)),
                None => BatchOptions::Base(self.base),
            });
        }
        let mut local = BTreeMap::new();
        if dir.is_dir() {
            project_config::load_includes_from_dir(&dir, &dir, &mut local)
                .map_err(|err| -> Box<dyn Error> { err })?;
        }
        let next = if local.is_empty() {
            None
        } else {
            let mut merged = self.base.clone();
            for (key, val) in local {
                merged.includes.entry(key).or_insert(val);
            }
            Some(Arc::new(merged))
        };
        let mut guard = self.dirs.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(dir).or_insert(next);
        Ok(match entry {
            Some(arc) => BatchOptions::Shared(Arc::clone(arc)),
            None => BatchOptions::Base(self.base),
        })
    }
}

enum CliCache {
    Memory(MemoryFenceCache),
    Disk(DiskFenceCache),
}

impl FenceCache for CliCache {
    fn get(&mut self, key: &str) -> Option<String> {
        match self {
            Self::Memory(cache) => cache.get(key),
            Self::Disk(cache) => cache.get(key),
        }
    }

    fn insert(&mut self, key: String, html: String) {
        match self {
            Self::Memory(cache) => cache.insert(key, html),
            Self::Disk(cache) => cache.insert(key, html),
        }
    }
}

enum LoadedTheme {
    None,
    Single(Theme),
    Dual { light: Theme, dark: Theme },
}

fn resolve_config_theme_spec(
    loaded: &project_config::LoadedProjectConfig,
    raw: &str,
) -> Result<PathBuf, Box<dyn Error>> {
    let resolved = loaded
        .resolve_confined_path(raw)
        .map_err(|err| -> Box<dyn Error> { err })?;
    if !resolved.exists() && matches!(raw, "light" | "dark" | "auto") {
        Ok(PathBuf::from(raw))
    } else {
        Ok(resolved)
    }
}

fn load_single_theme(
    spec: &Path,
    token_file: Option<(bool, PathBuf)>,
) -> Result<Theme, Box<dyn Error>> {
    if !spec.exists() {
        match spec.to_str() {
            Some("light") => {
                if token_file.is_some() {
                    return Err(
                        "external theme tokens cannot be combined with built-in \"light\" preset"
                            .into(),
                    );
                }
                return Ok(Theme::light());
            }
            Some("dark") => {
                if token_file.is_some() {
                    return Err(
                        "external theme tokens cannot be combined with built-in \"dark\" preset"
                            .into(),
                    );
                }
                return Ok(Theme::dark());
            }
            _ => {}
        }
    }
    let yaml = fs::read_to_string(spec)?;
    let tokens = token_file
        .map(|(css, file)| fs::read_to_string(file).map(|text| (css, text)))
        .transpose()?;
    let input = tokens.as_ref().map(|(css, text)| {
        if *css {
            ThemeTokenSource::Css(text)
        } else {
            ThemeTokenSource::Dtcg(text)
        }
    });
    Ok(Theme::from_yaml_with_tokens(&yaml, input)?)
}

fn resolve_loaded_theme(
    theme_file: Option<PathBuf>,
    theme_light_file: Option<PathBuf>,
    theme_dark_file: Option<PathBuf>,
    token_file: Option<(bool, PathBuf)>,
    loaded_cfg: Option<&project_config::LoadedProjectConfig>,
) -> Result<LoadedTheme, Box<dyn Error>> {
    let is_auto = theme_file
        .as_deref()
        .is_some_and(|p| p.to_str() == Some("auto") && !p.exists());
    if is_auto || theme_light_file.is_some() || theme_dark_file.is_some() {
        if token_file.is_some() {
            return Err("external theme tokens cannot be combined with dual themes".into());
        }
        let cfg_light = loaded_cfg
            .and_then(|c| c.config.theme_light.as_deref().map(|r| (c, r)))
            .map(|(c, r)| resolve_config_theme_spec(c, r))
            .transpose()?;
        let cfg_dark = loaded_cfg
            .and_then(|c| c.config.theme_dark.as_deref().map(|r| (c, r)))
            .map(|(c, r)| resolve_config_theme_spec(c, r))
            .transpose()?;
        let light = match theme_light_file.or(cfg_light) {
            Some(spec) => load_single_theme(&spec, None)?,
            None => Theme::light(),
        };
        let dark = match theme_dark_file.or(cfg_dark) {
            Some(spec) => load_single_theme(&spec, None)?,
            None => Theme::dark(),
        };
        return Ok(LoadedTheme::Dual { light, dark });
    }
    if let Some(spec) = theme_file {
        return Ok(LoadedTheme::Single(load_single_theme(&spec, token_file)?));
    }
    if let Some(loaded) = loaded_cfg {
        let cfg_theme_spec = loaded
            .config
            .theme
            .as_deref()
            .map(|raw| resolve_config_theme_spec(loaded, raw))
            .transpose()?;
        let cfg_is_auto = loaded.config.theme.as_deref() == Some("auto")
            && cfg_theme_spec.as_deref() == Some(Path::new("auto"));
        if cfg_is_auto || loaded.config.theme_light.is_some() || loaded.config.theme_dark.is_some()
        {
            if loaded.config.theme_tokens_css.is_some() || loaded.config.theme_tokens_json.is_some()
            {
                return Err("external theme tokens cannot be combined with dual themes".into());
            }
            let light = match loaded.config.theme_light.as_deref() {
                Some(raw) => load_single_theme(&resolve_config_theme_spec(loaded, raw)?, None)?,
                None => Theme::light(),
            };
            let dark = match loaded.config.theme_dark.as_deref() {
                Some(raw) => load_single_theme(&resolve_config_theme_spec(loaded, raw)?, None)?,
                None => Theme::dark(),
            };
            return Ok(LoadedTheme::Dual { light, dark });
        }
        if let Some(spec) = cfg_theme_spec {
            let tokens = if let Some(ref css) = loaded.config.theme_tokens_css {
                Some((
                    true,
                    loaded
                        .resolve_confined_path(css)
                        .map_err(|err| -> Box<dyn Error> { err })?,
                ))
            } else {
                loaded
                    .config
                    .theme_tokens_json
                    .as_deref()
                    .map(|json| {
                        loaded
                            .resolve_confined_path(json)
                            .map(|path| (false, path))
                            .map_err(|err| -> Box<dyn Error> { err })
                    })
                    .transpose()?
            };
            return Ok(LoadedTheme::Single(load_single_theme(&spec, tokens)?));
        }
    }
    Ok(LoadedTheme::None)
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

fn with_local_includes(
    base: &RenderOptions,
    input_file: Option<&Path>,
) -> Result<RenderOptions, Box<dyn Error>> {
    let Some(parent) = input_file.and_then(|p| p.parent()) else {
        return Ok(base.clone());
    };
    let dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let mut cloned = base.clone();
    if dir.is_dir() {
        project_config::load_includes_from_dir(dir, dir, &mut cloned.includes)
            .map_err(|err| -> Box<dyn Error> { err })?;
    }
    Ok(cloned)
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

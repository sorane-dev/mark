// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use serde::Serialize;
use sorane_mark::{
    ChunkOptions, DiskFenceCache, DocumentChunks, ExtractedSpecsDocument, LintOptions, LintReport,
    LintSummary, LlmsEntry, LlmsOptions, MemoryFenceCache, RenderExtensions, RenderOptions,
    ResolveOptions, StandaloneOptions, build_spec_graph, chunk, extract_specs, fix_lint,
    generate_llms_full_txt_from_exported, generate_llms_txt, lint_workspace_with_known_paths,
    llms_entry_from_source, resolve_markdown, sarif_log, spec_graph_to_mermaid, spec_graph_to_svg,
};

use super::{
    cli::CliArgs,
    io::{
        BatchInput, BatchOptions, CliCache, LocalIncludeCache, collect_existing_markdown_targets,
        collect_inputs, format_fragment_output, with_html_ext, with_suffix, write_batch_file,
        write_file_atomic_no_symlink,
    },
};
use crate::cli_support::{CliResult, theme::LoadedTheme};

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
    chunks: DocumentChunks,
}

#[derive(Serialize)]
struct BatchSpecsFile<'a> {
    path: &'a str,
    #[serde(flatten)]
    specs: ExtractedSpecsDocument,
}

pub(super) struct BatchConfig<'a> {
    pub(super) args: &'a CliArgs,
    pub(super) options: &'a RenderOptions,
    pub(super) lint_options: &'a LintOptions,
    pub(super) base_standalone: &'a StandaloneOptions,
    pub(super) base_chunks: &'a ChunkOptions,
    pub(super) base_llms: &'a LlmsOptions,
    pub(super) theme: &'a LoadedTheme,
    pub(super) eff_cache_dir: Option<&'a Path>,
    pub(super) eff_include_dir: Option<&'a Path>,
    pub(super) effective_jobs: usize,
}

type LlmsExportPair = (LlmsEntry, String);
type WorkerSlot<T> = Mutex<Option<Result<T, String>>>;

fn rel_path_forward_slashes(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

pub(super) fn run_batch(cfg: &BatchConfig<'_>) -> CliResult<ExitCode> {
    let args = cfg.args;
    if args.format.is_some()
        || args.fences_json
        || args.select_json
        || args.analyze_json
        || args.json
    {
        return Err(
            "multi-file/directory inputs support --lint, --lint-json, --lint-sarif, --chunks-json, --chunks-jsonl, --llms-txt, --llms-full-txt, or --out-dir outputs only"
                .into(),
        );
    }
    let batch_inputs = collect_inputs(&args.inputs)?;
    if args.linting() {
        let mut file_entries: Vec<(String, PathBuf, String)> =
            Vec::with_capacity(batch_inputs.len());
        for item in &batch_inputs {
            let mut source = fs::read_to_string(&item.path)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
            if args.fix_mode {
                let fixed = fix_lint(&source, cfg.options, cfg.lint_options)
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
        let existing_paths = collect_existing_markdown_targets(&file_entries, cfg.options)?;
        let ws_pairs: Vec<(&str, &str)> = file_entries
            .iter()
            .map(|(path, _, src)| (path.as_str(), src.as_str()))
            .collect();
        let ws_report = lint_workspace_with_known_paths(
            &ws_pairs,
            &existing_paths,
            cfg.options,
            cfg.lint_options,
        )?;
        if args.lint_sarif {
            let pairs: Vec<(&str, &LintReport)> = ws_report
                .files
                .iter()
                .map(|f| (f.path.as_str(), &f.report))
                .collect();
            println!("{}", serde_json::to_string(&sarif_log(&pairs))?);
        } else if args.lint_json {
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
        if ws_report.summary.errors > 0 || (args.deny_warnings && ws_report.summary.warnings > 0) {
            return Ok(ExitCode::FAILURE);
        }
        return Ok(ExitCode::SUCCESS);
    }

    let local_includes = cfg
        .eff_include_dir
        .is_none()
        .then(|| LocalIncludeCache::new(cfg.options));
    let worker_count = cfg.effective_jobs.min(batch_inputs.len()).max(1);

    if args.spec_graph_any() {
        let mut loaded = Vec::with_capacity(batch_inputs.len());
        for item in &batch_inputs {
            let source = fs::read_to_string(&item.path)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
            loaded.push((item.display_path.as_str(), source));
        }
        let pairs: Vec<(&str, &str)> = loaded
            .iter()
            .map(|(path, source)| (*path, source.as_str()))
            .collect();
        let graph = build_spec_graph(&pairs, cfg.options)?;
        if args.spec_graph_json {
            println!("{}", serde_json::to_string(&graph)?);
        } else if args.spec_graph_mermaid {
            print!("{}", spec_graph_to_mermaid(&graph));
        } else if args.spec_graph_svg {
            print!("{}", spec_graph_to_svg(&graph));
        }
        return Ok(ExitCode::SUCCESS);
    }

    if args.extract_specs_json && args.out_dir.is_none() {
        let extract_one = |item: &BatchInput| -> Result<ExtractedSpecsDocument, String> {
            let source = fs::read_to_string(&item.path)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
            let file_options = match &local_includes {
                Some(include_cache) => include_cache
                    .options_for(&item.path, &source)
                    .map_err(|err| format!("{}: {err}", item.display_path))?,
                None => BatchOptions::Base(cfg.options),
            };
            extract_specs(&source, file_options.as_ref())
                .map_err(|err| format!("{}: {err}", item.display_path))
        };

        let extract_results: Vec<Result<ExtractedSpecsDocument, String>> = if worker_count == 1 {
            batch_inputs.iter().map(extract_one).collect()
        } else {
            let next_idx = AtomicUsize::new(0);
            let slots: Vec<WorkerSlot<ExtractedSpecsDocument>> =
                (0..batch_inputs.len()).map(|_| Mutex::new(None)).collect();
            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    scope.spawn(|| {
                        loop {
                            let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                            if idx >= batch_inputs.len() {
                                break;
                            }
                            let res = extract_one(&batch_inputs[idx]);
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
        for (item, spec_res) in batch_inputs.iter().zip(extract_results) {
            files.push(BatchSpecsFile {
                path: item.display_path.as_str(),
                specs: spec_res?,
            });
        }
        println!(
            "{}",
            serde_json::to_string(&serde_json::json!({ "files": files }))?
        );
        return Ok(ExitCode::SUCCESS);
    }

    if args.chunks_any() && args.out_dir.is_none() {
        let chunk_one = |item: &BatchInput| -> Result<DocumentChunks, String> {
            let source = fs::read_to_string(&item.path)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
            let file_options = match &local_includes {
                Some(include_cache) => include_cache
                    .options_for(&item.path, &source)
                    .map_err(|err| format!("{}: {err}", item.display_path))?,
                None => BatchOptions::Base(cfg.options),
            };
            let chunk_options =
                args.chunk_options(cfg.base_chunks, Some(item.display_path.clone()));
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
            if args.chunks_jsonl {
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
        if args.chunks_json {
            println!(
                "{}",
                serde_json::to_string(&serde_json::json!({ "files": files }))?
            );
        }
        return Ok(ExitCode::SUCCESS);
    }

    let llms_any = args.llms_any();
    let llms_options = args.llms_options(cfg.base_llms);

    if llms_any && args.out_dir.is_none() {
        let export_one = |item: &BatchInput| -> Result<(LlmsEntry, String), String> {
            let source = fs::read_to_string(&item.path)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
            let file_options = match &local_includes {
                Some(include_cache) => include_cache
                    .options_for(&item.path, &source)
                    .map_err(|err| format!("{}: {err}", item.display_path))?,
                None => BatchOptions::Base(cfg.options),
            };
            let rel_url = rel_path_forward_slashes(&item.rel_out);
            let (entry, doc) =
                llms_entry_from_source(&rel_url, &source, file_options.as_ref(), &llms_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
            Ok((entry, doc.markdown))
        };

        let export_results: Vec<Result<LlmsExportPair, String>> = if worker_count == 1 {
            batch_inputs.iter().map(export_one).collect()
        } else {
            let next_idx = AtomicUsize::new(0);
            let slots: Vec<WorkerSlot<LlmsExportPair>> =
                (0..batch_inputs.len()).map(|_| Mutex::new(None)).collect();
            std::thread::scope(|scope| {
                for _ in 0..worker_count {
                    scope.spawn(|| {
                        loop {
                            let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                            if idx >= batch_inputs.len() {
                                break;
                            }
                            let res = export_one(&batch_inputs[idx]);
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

        let mut items = Vec::with_capacity(batch_inputs.len());
        for res in export_results {
            items.push(res?);
        }
        if args.llms_txt {
            let entries: Vec<LlmsEntry> = items.into_iter().map(|(e, _)| e).collect();
            print!("{}", generate_llms_txt(&entries, &llms_options));
        } else {
            print!(
                "{}",
                generate_llms_full_txt_from_exported(&items, &llms_options)
            );
        }
        return Ok(ExitCode::SUCCESS);
    }

    let Some(ref out_dir) = args.out_dir else {
        return Err(
            "multi-file/directory export requires --out-dir DIR (or --lint / --lint-json / --lint-sarif / --extract-specs-json / --chunks-json / --chunks-jsonl / --llms-txt / --llms-full-txt)"
                .into(),
        );
    };

    let write_primary_files = args.extract_specs_json
        || args.chunks_json
        || args.ai_markdown
        || args.resolved_markdown
        || args.standalone
        || args.md_mirrors
        || args.has_cli_theme()
        || args.highlight
        || !llms_any;

    struct ItemDests {
        primary: Option<PathBuf>,
        mirror: Option<PathBuf>,
    }

    let mut item_dests = Vec::with_capacity(batch_inputs.len());
    let mut seen_dests = HashSet::new();
    let mut register_dest = |rel: &Path| -> CliResult<()> {
        let dest_key = rel
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase();
        if !seen_dests.insert(dest_key) {
            return Err(format!(
                "multiple outputs map to the same output path {}",
                rel.display()
            )
            .into());
        }
        Ok(())
    };

    for item in &batch_inputs {
        let primary = if write_primary_files {
            let rel = if args.extract_specs_json {
                with_suffix(&item.rel_out, ".specs.json")
            } else if args.chunks_json {
                with_suffix(&item.rel_out, ".chunks.json")
            } else if args.ai_markdown || args.resolved_markdown {
                item.rel_out.clone()
            } else {
                with_html_ext(&item.rel_out)
            };
            register_dest(&rel)?;
            Some(rel)
        } else {
            None
        };
        let mirror = if args.md_mirrors {
            let rel = item.rel_out.clone();
            register_dest(&rel)?;
            Some(rel)
        } else {
            None
        };
        item_dests.push(ItemDests { primary, mirror });
    }
    if args.llms_txt {
        register_dest(Path::new("llms.txt"))?;
    }
    if args.llms_full_txt {
        register_dest(Path::new("llms-full.txt"))?;
    }

    let mut created_dirs = HashSet::new();
    for dest_pair in &item_dests {
        for rel_dest in [dest_pair.primary.as_deref(), dest_pair.mirror.as_deref()]
            .into_iter()
            .flatten()
        {
            let dest = out_dir.join(rel_dest);
            if let Some(parent) = dest.parent()
                && created_dirs.insert(parent.to_path_buf())
            {
                fs::create_dir_all(parent)?;
            }
        }
    }

    let standalone_options = StandaloneOptions {
        print_styles: if args.no_print_styles {
            false
        } else {
            cfg.base_standalone.print_styles
        },
        embed_json_ld: if args.no_json_ld {
            false
        } else {
            cfg.base_standalone.embed_json_ld
        },
        ..cfg.base_standalone.clone()
    };
    const BATCH_MEMORY_CACHE_MAX_ENTRIES: usize = 2048;
    let cache = Mutex::new(match cfg.eff_cache_dir {
        Some(dir) => CliCache::Disk(DiskFenceCache::open(dir)?),
        None => CliCache::Memory(MemoryFenceCache::with_max_entries(
            BATCH_MEMORY_CACHE_MAX_ENTRIES,
        )),
    });

    let render_one = |item: &BatchInput,
                      dests: &ItemDests|
     -> Result<Option<(LlmsEntry, String)>, String> {
        let source = fs::read_to_string(&item.path)
            .map_err(|err| format!("{}: {err}", item.display_path))?;
        let file_options = match &local_includes {
            Some(include_cache) => include_cache
                .options_for(&item.path, &source)
                .map_err(|err| format!("{}: {err}", item.display_path))?,
            None => BatchOptions::Base(cfg.options),
        };

        let mut exported_pair: Option<(LlmsEntry, String)> = None;
        let rel_url = rel_path_forward_slashes(&item.rel_out);

        if let Some(ref primary_dest) = dests.primary {
            let rendered = if args.extract_specs_json {
                let specs = extract_specs(&source, file_options.as_ref())
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                serde_json::to_string(&specs).map_err(|err| err.to_string())?
            } else if args.chunks_json {
                let chunk_options =
                    args.chunk_options(cfg.base_chunks, Some(item.display_path.clone()));
                let chunks = chunk(&source, file_options.as_ref(), &chunk_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                serde_json::to_string(&chunks).map_err(|err| err.to_string())?
            } else if args.ai_markdown {
                let (entry, doc) =
                    llms_entry_from_source(&rel_url, &source, file_options.as_ref(), &llms_options)
                        .map_err(|err| format!("{}: {err}", item.display_path))?;
                let md = doc.markdown;
                if llms_any {
                    exported_pair = Some((entry, md.clone()));
                }
                md
            } else if args.resolved_markdown {
                let resolve_options = ResolveOptions {
                    include_front_matter: args.keep_front_matter,
                    normalize_blank_lines: true,
                };
                resolve_markdown(&source, file_options.as_ref(), &resolve_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?
            } else if args.standalone {
                let mut cache_ref = &cache;
                let mut extensions = RenderExtensions::new().with_cache(&mut cache_ref);
                cfg.theme
                    .configure_renderer(file_options.as_ref())
                    .render_standalone_with_extensions(
                        &source,
                        &standalone_options,
                        &mut extensions,
                    )
                    .map_err(|err| format!("{}: {err}", item.display_path))?
            } else {
                let mut cache_ref = &cache;
                let mut extensions = RenderExtensions::new().with_cache(&mut cache_ref);
                let doc = cfg
                    .theme
                    .configure_renderer(file_options.as_ref())
                    .render_with_extensions(&source, &mut extensions)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                format_fragment_output(&doc)
            };
            write_batch_file(out_dir, primary_dest, &rendered)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
        }

        if dests.mirror.is_some() || (llms_any && exported_pair.is_none()) {
            let (entry, doc) =
                llms_entry_from_source(&rel_url, &source, file_options.as_ref(), &llms_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
            if let Some(ref mirror_dest) = dests.mirror {
                write_batch_file(out_dir, mirror_dest, &doc.markdown)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
            }
            if llms_any {
                exported_pair = Some((entry, doc.markdown));
            }
        }

        Ok(exported_pair)
    };

    let export_results: Vec<Result<Option<LlmsExportPair>, String>> = if worker_count == 1 {
        batch_inputs
            .iter()
            .zip(item_dests.iter())
            .map(|(item, dests)| render_one(item, dests))
            .collect()
    } else {
        let next_idx = AtomicUsize::new(0);
        let results: Vec<WorkerSlot<Option<LlmsExportPair>>> =
            (0..batch_inputs.len()).map(|_| Mutex::new(None)).collect();
        std::thread::scope(|scope| {
            for _ in 0..worker_count {
                scope.spawn(|| {
                    loop {
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        if idx >= batch_inputs.len() {
                            break;
                        }
                        let res = render_one(&batch_inputs[idx], &item_dests[idx]);
                        *results[idx].lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
                    }
                });
            }
        });
        results
            .into_iter()
            .map(|slot| {
                slot.into_inner()
                    .unwrap_or_else(|e| e.into_inner())
                    .expect("all batch items processed")
            })
            .collect()
    };

    let mut llms_items = Vec::with_capacity(batch_inputs.len());
    for res in export_results {
        if let Some(pair) = res? {
            llms_items.push(pair);
        }
    }

    if args.llms_txt {
        let entries: Vec<LlmsEntry> = llms_items.iter().map(|(e, _)| e.clone()).collect();
        write_batch_file(
            out_dir,
            Path::new("llms.txt"),
            &generate_llms_txt(&entries, &llms_options),
        )?;
    }
    if args.llms_full_txt {
        write_batch_file(
            out_dir,
            Path::new("llms-full.txt"),
            &generate_llms_full_txt_from_exported(&llms_items, &llms_options),
        )?;
    }
    Ok(ExitCode::SUCCESS)
}

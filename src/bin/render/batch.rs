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
    ChunkOptions, DiskFenceCache, Document, DocumentChunks, ExtractedSpecsDocument, FootnoteMode,
    LintOptions, LintReport, LintSummary, LlmsEntry, LlmsOptions, MemoryFenceCache,
    PublicationConfig, PublicationEntry, PublicationTocChapter, RenderExtensions, RenderOptions,
    ResolveOptions, StandaloneOptions, TOC_ENTRY_PLACEHOLDER, build_shared_publication_css,
    build_spec_graph, chunk, export_typst, extract_chapter_publication_meta, extract_specs,
    extract_toc_headings, find_auto_toc_insert_index, fix_lint,
    generate_llms_full_txt_from_exported, generate_llms_txt, generate_publication_toc_html,
    generate_vivliostyle_config, generate_webpub_manifest, lint_workspace_with_known_paths,
    llms_entry_from_source, resolve_markdown, resolve_publication_documents, sarif_log,
    should_include_chapter_in_toc, spec_graph_to_mermaid, spec_graph_to_svg,
    standalone_html_from_document,
};

use super::{
    cli::CliArgs,
    io::{
        BatchInput, CliCache, LocalIncludeCache, collect_existing_markdown_targets, collect_inputs,
        format_fragment_output, resolve_fence_src_assets, with_html_ext, with_suffix,
        write_batch_file, write_file_atomic_no_symlink,
    },
};
use crate::cli_support::{CliResult, paths, theme::LoadedTheme};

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
    pub(super) base_publication: Option<&'a PublicationConfig>,
    pub(super) theme: &'a LoadedTheme,
    pub(super) eff_cache_dir: Option<&'a Path>,
    pub(super) eff_include_dir: Option<&'a Path>,
    pub(super) effective_jobs: usize,
}

type LlmsExportPair = (LlmsEntry, String);
type WorkerSlot<T> = Mutex<Option<Result<T, String>>>;

struct PubChapterExport {
    source: String,
    options: RenderOptions,
    doc: Document,
    primary_dest: PathBuf,
    chapter_standalone: StandaloneOptions,
    display_path: String,
    entry: PublicationEntry,
    doc_lang: Option<String>,
}

struct ItemExport {
    llms: Option<LlmsExportPair>,
    pub_entry: Option<(PublicationEntry, PublicationTocChapter, Option<String>)>,
    pub_chapter: Option<PubChapterExport>,
}

fn rel_path_forward_slashes(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

fn reorder_by_publication_entries(
    inputs: &mut Vec<BatchInput>,
    declared: &[String],
) -> Option<usize> {
    if declared.is_empty() || inputs.len() <= 1 {
        return None;
    }
    let mut used = vec![false; inputs.len()];
    let mut ordered = Vec::with_capacity(inputs.len());
    let mut toc_slot: Option<usize> = None;
    for raw in declared {
        let needle = raw.trim().replace('\\', "/");
        if needle == TOC_ENTRY_PLACEHOLDER {
            if toc_slot.is_none() {
                toc_slot = Some(ordered.len());
            }
            continue;
        }
        let needle = needle.strip_prefix("./").unwrap_or(&needle);
        if needle.is_empty() {
            continue;
        }
        let suffix = format!("/{needle}");
        if let Some(pos) = inputs.iter().enumerate().position(|(idx, item)| {
            if used[idx] {
                return false;
            }
            let rel = rel_path_forward_slashes(&item.rel_out);
            let rel = rel.strip_prefix("./").unwrap_or(&rel);
            let disp = item.display_path.replace('\\', "/");
            rel == needle || disp == needle || disp.ends_with(&suffix)
        }) {
            used[pos] = true;
            ordered.push(pos);
        }
    }
    for (idx, &taken) in used.iter().enumerate() {
        if !taken {
            ordered.push(idx);
        }
    }
    let old = std::mem::take(inputs);
    let mut slots: Vec<Option<BatchInput>> = old.into_iter().map(Some).collect();
    for idx in ordered {
        if let Some(item) = slots[idx].take() {
            inputs.push(item);
        }
    }
    toc_slot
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
            "multi-file/directory inputs support --lint, --lint-json, --lint-sarif, --chunks-json, --chunks-jsonl, --llms-txt, --llms-full-txt, --vivliostyle, --typst, or --out-dir outputs only"
                .into(),
        );
    }
    let mut batch_inputs = collect_inputs(&args.inputs)?;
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
        let mut lint_render_opts = cfg.options.clone();
        for (_, path, src) in &file_entries {
            if let Some(inc_dir) = cfg.eff_include_dir {
                resolve_fence_src_assets(src, inc_dir, &mut lint_render_opts.includes)?;
            }
            if path.parent().is_some() {
                resolve_fence_src_assets(
                    src,
                    paths::parent_dir_or_dot(path),
                    &mut lint_render_opts.includes,
                )?;
            }
        }
        let existing_paths = collect_existing_markdown_targets(&file_entries, &lint_render_opts)?;
        let ws_pairs: Vec<(&str, &str)> = file_entries
            .iter()
            .map(|(path, _, src)| (path.as_str(), src.as_str()))
            .collect();
        let ws_report = lint_workspace_with_known_paths(
            &ws_pairs,
            &existing_paths,
            &lint_render_opts,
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

    let local_includes = LocalIncludeCache::new(cfg.options, cfg.eff_include_dir);
    let worker_count = cfg.effective_jobs.min(batch_inputs.len()).max(1);

    if args.spec_graph_any() {
        let mut graph_opts = cfg.options.clone();
        let mut loaded = Vec::with_capacity(batch_inputs.len());
        for item in &batch_inputs {
            let source = fs::read_to_string(&item.path)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
            if let Some(inc_dir) = cfg.eff_include_dir {
                resolve_fence_src_assets(&source, inc_dir, &mut graph_opts.includes)?;
            }
            if item.path.parent().is_some() {
                resolve_fence_src_assets(
                    &source,
                    paths::parent_dir_or_dot(&item.path),
                    &mut graph_opts.includes,
                )?;
            }
            loaded.push((item.display_path.as_str(), source));
        }
        let pairs: Vec<(&str, &str)> = loaded
            .iter()
            .map(|(path, source)| (*path, source.as_str()))
            .collect();
        let graph = build_spec_graph(&pairs, &graph_opts)?;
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
            let file_options = local_includes
                .options_for(&item.path, &source)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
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
            let file_options = local_includes
                .options_for(&item.path, &source)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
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
            let file_options = local_includes
                .options_for(&item.path, &source)
                .map_err(|err| format!("{}: {err}", item.display_path))?;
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

    let mut explicit_toc_slot: Option<usize> = None;
    let pub_cfg = if args.vivliostyle {
        let mut p = cfg.base_publication.cloned().unwrap_or_default();
        if let Some(ref size) = args.page_size {
            p.size = Some(size.clone());
        }
        if let Some(ref margin) = args.page_margin {
            p.margin = Some(margin.clone());
        }
        if let Some(mode) = args.writing_mode {
            p.writing_mode = mode;
        }
        if args.spread {
            p.spread = true;
        }
        if args.inline_footnotes {
            p.inline_footnotes = true;
        }
        if args.sectionize {
            p.sectionize = true;
        }
        if args.allow_safe_html {
            p.allow_safe_html = true;
        }
        if args.target_counter_pages {
            p.target_counter_pages = true;
        }
        explicit_toc_slot = reorder_by_publication_entries(&mut batch_inputs, &p.entries);
        Some(p)
    } else {
        None
    };

    let write_primary_files = args.extract_specs_json
        || args.chunks_json
        || args.ai_markdown
        || args.resolved_markdown
        || args.standalone
        || args.vivliostyle
        || args.typst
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
            } else if args.typst {
                with_suffix(&item.rel_out, ".typ")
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
    let write_pub_toc = pub_cfg
        .as_ref()
        .is_some_and(|p| batch_inputs.len() > 1 && p.toc);
    if pub_cfg.is_some() {
        register_dest(Path::new("sorane-mark.css"))?;
        register_dest(Path::new("publication.json"))?;
        register_dest(Path::new("vivliostyle.config.js"))?;
        if write_pub_toc {
            register_dest(Path::new("toc.html"))?;
        }
    }

    let mut created_dirs = HashSet::new();
    for dest_pair in &item_dests {
        for rel_dest in [dest_pair.primary.as_deref(), dest_pair.mirror.as_deref()]
            .into_iter()
            .flatten()
        {
            let rel_parent = rel_dest.parent().unwrap_or_else(|| Path::new(""));
            if created_dirs.insert(rel_parent.to_path_buf()) {
                super::io::ensure_confined_batch_dir(out_dir, rel_parent)?;
            }
        }
    }

    let standalone_options = args.standalone_options(cfg.base_standalone);
    let typst_options = args.typst_options();
    const BATCH_MEMORY_CACHE_MAX_ENTRIES: usize = 2048;
    let cache = Mutex::new(match cfg.eff_cache_dir {
        Some(dir) => CliCache::Disk(DiskFenceCache::open(dir)?),
        None => CliCache::Memory(MemoryFenceCache::with_max_entries(
            BATCH_MEMORY_CACHE_MAX_ENTRIES,
        )),
    });

    let defer_multi_pub = pub_cfg.is_some() && batch_inputs.len() > 1;

    let render_one = |item: &BatchInput, dests: &ItemDests| -> Result<ItemExport, String> {
        let source = fs::read_to_string(&item.path)
            .map_err(|err| format!("{}: {err}", item.display_path))?;
        let file_options = local_includes
            .options_for(&item.path, &source)
            .map_err(|err| format!("{}: {err}", item.display_path))?;

        let mut exported_pair: Option<LlmsExportPair> = None;
        let mut pub_entry: Option<(PublicationEntry, PublicationTocChapter, Option<String>)> = None;
        let mut pub_chapter: Option<PubChapterExport> = None;
        let rel_url = rel_path_forward_slashes(&item.rel_out);

        if let Some(ref primary_dest) = dests.primary {
            let rendered_opt: Option<String> = if args.extract_specs_json {
                let specs = extract_specs(&source, file_options.as_ref())
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                Some(serde_json::to_string(&specs).map_err(|err| err.to_string())?)
            } else if args.chunks_json {
                let chunk_options =
                    args.chunk_options(cfg.base_chunks, Some(item.display_path.clone()));
                let chunks = chunk(&source, file_options.as_ref(), &chunk_options)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                Some(serde_json::to_string(&chunks).map_err(|err| err.to_string())?)
            } else if args.typst {
                Some(
                    export_typst(&source, file_options.as_ref(), &typst_options)
                        .map_err(|err| format!("{}: {err}", item.display_path))?,
                )
            } else if args.ai_markdown {
                let (entry, doc) =
                    llms_entry_from_source(&rel_url, &source, file_options.as_ref(), &llms_options)
                        .map_err(|err| format!("{}: {err}", item.display_path))?;
                let md = doc.markdown;
                if llms_any {
                    exported_pair = Some((entry, md.clone()));
                }
                Some(md)
            } else if args.resolved_markdown {
                let resolve_options = ResolveOptions {
                    include_front_matter: args.keep_front_matter,
                    normalize_blank_lines: true,
                    ..ResolveOptions::default()
                };
                Some(
                    resolve_markdown(&source, file_options.as_ref(), &resolve_options)
                        .map_err(|err| format!("{}: {err}", item.display_path))?,
                )
            } else if let Some(ref pcfg) = pub_cfg {
                let mut chapter_opts = file_options.as_ref().clone();
                if pcfg.inline_footnotes {
                    chapter_opts.footnotes = FootnoteMode::InlinePaged;
                }
                if pcfg.sectionize {
                    chapter_opts.sectionize = true;
                }
                if pcfg.allow_safe_html {
                    chapter_opts.allow_safe_html = true;
                }
                let depth = primary_dest.parent().map_or(0, |p| {
                    p.components()
                        .filter(|c| matches!(c, std::path::Component::Normal(_)))
                        .count()
                });
                let rel_css = format!("{}sorane-mark.css", "../".repeat(depth));
                let mut sheets = Vec::with_capacity(1 + standalone_options.stylesheets.len());
                sheets.push(rel_css);
                sheets.extend(standalone_options.stylesheets.iter().cloned());
                let chapter_standalone = StandaloneOptions {
                    writing_mode: pcfg.writing_mode,
                    embed_base_css: false,
                    layout_styles: false,
                    print_styles: false,
                    print_link_urls: false,
                    stylesheets: sheets,
                    ..standalone_options.clone()
                };
                let mut cache_ref = &cache;
                let mut extensions = RenderExtensions::new().with_cache(&mut cache_ref);
                let rendered = cfg
                    .theme
                    .configure_renderer(&chapter_opts)
                    .render_with_extensions(&source, &mut extensions)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                let doc = rendered.document;
                let title = doc
                    .metadata
                    .as_ref()
                    .and_then(|m| m.values.get("title"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .or_else(|| {
                        doc.headings
                            .iter()
                            .find(|h| h.level == 1)
                            .map(|h| h.text.trim().to_owned())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or_else(|| {
                        item.rel_out
                            .file_stem()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Chapter".to_owned())
                    });
                let doc_lang = doc
                    .metadata
                    .as_ref()
                    .and_then(|m| m.values.get("lang"))
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let html_url = rel_path_forward_slashes(primary_dest);
                let entry = PublicationEntry {
                    url: html_url.clone(),
                    title: title.clone(),
                    rel: None,
                };
                if defer_multi_pub {
                    pub_chapter = Some(PubChapterExport {
                        source: source.clone(),
                        options: chapter_opts,
                        doc,
                        primary_dest: primary_dest.clone(),
                        chapter_standalone,
                        display_path: item.display_path.clone(),
                        entry,
                        doc_lang,
                    });
                    None
                } else {
                    let ch_meta = doc
                        .metadata
                        .as_ref()
                        .map(extract_chapter_publication_meta)
                        .unwrap_or_default();
                    let include_in_toc =
                        should_include_chapter_in_toc(&html_url, &doc.html, &ch_meta);
                    let toc_headings = extract_toc_headings(&doc.html, &doc.headings);
                    pub_entry = Some((
                        entry,
                        PublicationTocChapter {
                            url: html_url,
                            title,
                            rel: None,
                            matter: ch_meta.matter,
                            include_in_toc,
                            headings: toc_headings,
                        },
                        doc_lang,
                    ));
                    Some(standalone_html_from_document(
                        &doc,
                        None,
                        &chapter_standalone,
                    ))
                }
            } else if args.standalone {
                let mut cache_ref = &cache;
                let mut extensions = RenderExtensions::new().with_cache(&mut cache_ref);
                Some(
                    cfg.theme
                        .configure_renderer(file_options.as_ref())
                        .render_standalone_with_extensions(
                            &source,
                            &standalone_options,
                            &mut extensions,
                        )
                        .map_err(|err| format!("{}: {err}", item.display_path))?,
                )
            } else {
                let mut cache_ref = &cache;
                let mut extensions = RenderExtensions::new().with_cache(&mut cache_ref);
                let doc = cfg
                    .theme
                    .configure_renderer(file_options.as_ref())
                    .render_with_extensions(&source, &mut extensions)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
                Some(format_fragment_output(&doc))
            };
            if let Some(rendered) = rendered_opt {
                write_batch_file(out_dir, primary_dest, &rendered)
                    .map_err(|err| format!("{}: {err}", item.display_path))?;
            }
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

        Ok(ItemExport {
            llms: exported_pair,
            pub_entry,
            pub_chapter,
        })
    };

    let export_results: Vec<Result<ItemExport, String>> = if worker_count == 1 {
        batch_inputs
            .iter()
            .zip(item_dests.iter())
            .map(|(item, dests)| render_one(item, dests))
            .collect()
    } else {
        let next_idx = AtomicUsize::new(0);
        let results: Vec<WorkerSlot<ItemExport>> =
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
    let mut pub_entries: Vec<PublicationEntry> = Vec::new();
    let mut pub_chapters: Vec<PubChapterExport> = Vec::new();
    let mut toc_chapters: Vec<PublicationTocChapter> = Vec::new();
    let mut first_chapter_lang: Option<String> = None;
    for res in export_results {
        let exported = res?;
        if let Some(pair) = exported.llms {
            llms_items.push(pair);
        }
        if let Some((entry, toc_ch, lang)) = exported.pub_entry {
            if first_chapter_lang.is_none() {
                first_chapter_lang = lang;
            }
            pub_entries.push(entry);
            toc_chapters.push(toc_ch);
        }
        if let Some(chapter) = exported.pub_chapter {
            if first_chapter_lang.is_none() {
                first_chapter_lang.clone_from(&chapter.doc_lang);
            }
            pub_chapters.push(chapter);
        }
    }

    if !pub_chapters.is_empty() {
        let mut docs: Vec<Document> = Vec::with_capacity(pub_chapters.len());
        let mut rest = Vec::with_capacity(pub_chapters.len());
        for ch in pub_chapters {
            docs.push(ch.doc);
            rest.push((
                ch.source,
                ch.options,
                ch.primary_dest,
                ch.chapter_standalone,
                ch.display_path,
                ch.entry,
            ));
        }
        let chapter_specs: Vec<(&str, &str, &RenderOptions)> = rest
            .iter()
            .map(|(src, opts, _, _, _, entry)| (entry.url.as_str(), src.as_str(), opts))
            .collect();
        resolve_publication_documents(&chapter_specs, &mut docs)?;
        for ((_, _, primary_dest, chapter_standalone, display_path, entry), doc) in
            rest.into_iter().zip(docs)
        {
            let html = standalone_html_from_document(&doc, None, &chapter_standalone);
            write_batch_file(out_dir, &primary_dest, &html)
                .map_err(|err| format!("{display_path}: {err}"))?;
            let ch_meta = doc
                .metadata
                .as_ref()
                .map(extract_chapter_publication_meta)
                .unwrap_or_default();
            let include_in_toc = should_include_chapter_in_toc(&entry.url, &doc.html, &ch_meta);
            let toc_headings = extract_toc_headings(&doc.html, &doc.headings);
            toc_chapters.push(PublicationTocChapter {
                url: entry.url.clone(),
                title: entry.title.clone(),
                rel: entry.rel.clone(),
                matter: ch_meta.matter,
                include_in_toc,
                headings: toc_headings,
            });
            pub_entries.push(entry);
        }
    }

    if let Some(ref pcfg) = pub_cfg {
        let pub_lang = pcfg
            .lang
            .clone()
            .or(first_chapter_lang)
            .unwrap_or_else(|| "en".to_owned());
        let shared_standalone = StandaloneOptions {
            page_size: pcfg.size.clone(),
            page_margin: pcfg.margin.clone(),
            writing_mode: pcfg.writing_mode,
            spread: pcfg.spread,
            print_link_urls: if args.no_print_link_urls {
                false
            } else {
                cfg.base_standalone.print_link_urls
            },
            target_counter_pages: pcfg.target_counter_pages || args.target_counter_pages,
            paged_footnotes_css: pcfg.inline_footnotes,
            heading_numbers: pcfg.heading_numbers,
            heading_number_depth: pcfg.heading_number_depth,
            heading_number_style: pcfg.heading_number_style.clone(),
            chapter_counter_style: pcfg.chapter_counter_style.clone(),
            appendix_counter_style: pcfg.appendix_counter_style.clone(),
            frontmatter_roman_pages: pcfg.frontmatter_roman_pages,
            prepress: pcfg.prepress.clone(),
            ..standalone_options.clone()
        };
        let theme_css = cfg.theme.stylesheet_css();
        let shared_css =
            build_shared_publication_css(theme_css.as_deref(), &shared_standalone, &pub_lang);
        write_batch_file(out_dir, Path::new("sorane-mark.css"), &shared_css)?;

        let mut manifest_entries = pub_entries;
        if write_pub_toc {
            let toc_title = pcfg.toc_title.clone().unwrap_or_else(|| {
                if pub_lang.to_ascii_lowercase().starts_with("ja") {
                    "目次".to_owned()
                } else {
                    "Contents".to_owned()
                }
            });
            let toc_html = generate_publication_toc_html(
                &toc_title,
                &pub_lang,
                &toc_chapters,
                &["sorane-mark.css".to_owned()],
                pcfg.writing_mode,
                pcfg.toc_depth,
            );
            write_batch_file(out_dir, Path::new("toc.html"), &toc_html)?;
            let insert_idx = explicit_toc_slot
                .unwrap_or_else(|| find_auto_toc_insert_index(&toc_chapters))
                .min(manifest_entries.len());
            manifest_entries.insert(
                insert_idx,
                PublicationEntry {
                    url: "toc.html".to_owned(),
                    title: toc_title,
                    rel: Some("contents".to_owned()),
                },
            );
        }

        let resources = vec!["sorane-mark.css".to_owned()];
        let manifest = generate_webpub_manifest(pcfg, &manifest_entries, &resources);
        let manifest_json = format!("{}\n", serde_json::to_string_pretty(&manifest)?);
        write_batch_file(out_dir, Path::new("publication.json"), &manifest_json)?;

        let viv_cfg = generate_vivliostyle_config(pcfg, &manifest_entries, Some("sorane-mark.css"));
        write_batch_file(out_dir, Path::new("vivliostyle.config.js"), &viv_cfg)?;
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

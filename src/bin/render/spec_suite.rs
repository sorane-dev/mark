// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
    process::ExitCode,
};

use serde::Serialize;
use sorane_mark::{
    DiskFenceCache, Document, ExtractedSpecsDocument, FootnoteMode, GlossaryTerm, LlmsEntry,
    LlmsOptions, MemoryFenceCache, PublicationEntry, PublicationTocChapter, RenderExtensions,
    RenderOptions, SpecSuiteAttachment, SpecSuiteManifest, StandaloneOptions,
    build_shared_publication_css, extract_chapter_publication_meta, extract_specs,
    extract_toc_headings, find_auto_toc_insert_index, generate_llms_txt,
    generate_publication_toc_html, generate_vivliostyle_config, generate_webpub_manifest,
    is_safe_relative_asset_path, llms_entry_from_source, resolve_publication_documents,
    should_include_chapter_in_toc, standalone_html_from_document,
};

use super::{
    cli::CliArgs,
    io::{CliCache, ensure_confined_batch_dir, source_may_have_includes, write_batch_file},
};
use crate::cli_support::{
    CliResult, assets::resolve_fence_src_assets, paths, project_config, theme::LoadedTheme,
};

#[derive(Serialize)]
struct SuiteSpecsFile {
    component: String,
    path: String,
    #[serde(flatten)]
    specs: ExtractedSpecsDocument,
}

#[derive(Serialize)]
struct SuiteSpecIr {
    schema_version: &'static str,
    suite_id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    files: Vec<SuiteSpecsFile>,
}

struct PreparedSuiteChapter {
    component_id: String,
    source: String,
    options: RenderOptions,
    doc: Document,
    primary_dest: PathBuf,
    chapter_standalone: StandaloneOptions,
    display_path: String,
    entry: PublicationEntry,
    doc_lang: Option<String>,
    llms_entry: LlmsEntry,
    specs: ExtractedSpecsDocument,
}

fn resolve_confined_manifest_file(
    manifest_dir: &Path,
    canon_manifest_dir: &Path,
    rel: &str,
    label: &str,
) -> CliResult<PathBuf> {
    let Some(safe_rel) = is_safe_relative_asset_path(rel) else {
        return Err(format!("spec-suite {label} path {rel:?} must be a safe relative path").into());
    };
    let candidate = manifest_dir.join(&safe_rel);
    let canon = fs::canonicalize(&candidate)
        .map_err(|err| format!("failed to resolve spec-suite {label} {rel:?}: {err}"))?;
    if !canon.starts_with(canon_manifest_dir) || !canon.is_file() {
        return Err(format!(
            "spec-suite {label} {rel:?} escapes manifest directory or is not a regular file"
        )
        .into());
    }
    Ok(canon)
}

fn load_glossary_file(path: &Path, glossary: &mut BTreeMap<String, GlossaryTerm>) -> CliResult<()> {
    let mut raw_map = BTreeMap::new();
    project_config::load_vars_file(path, &mut raw_map)?;
    for (id, value) in raw_map {
        let term: GlossaryTerm = serde_json::from_value(value)
            .map_err(|err| format!("invalid glossary term {id:?} in {}: {err}", path.display()))?;
        glossary.insert(id, term);
    }
    Ok(())
}

pub(super) struct SpecSuiteRunConfig<'a> {
    pub(super) suite_path: &'a Path,
    pub(super) out_dir: &'a Path,
    pub(super) args: &'a CliArgs,
    pub(super) base_options: &'a RenderOptions,
    pub(super) base_standalone: &'a StandaloneOptions,
    pub(super) base_llms: &'a LlmsOptions,
    pub(super) theme: &'a LoadedTheme,
    pub(super) eff_cache_dir: Option<&'a Path>,
    pub(super) eff_include_dir: Option<&'a Path>,
}

pub(super) fn run_spec_suite(cfg: &SpecSuiteRunConfig<'_>) -> CliResult<ExitCode> {
    let raw_manifest = fs::read_to_string(cfg.suite_path).map_err(|err| {
        format!(
            "failed to read spec-suite manifest {}: {err}",
            cfg.suite_path.display()
        )
    })?;
    let suite = SpecSuiteManifest::from_toml(&raw_manifest)?;

    let manifest_dir = paths::parent_dir_or_dot(cfg.suite_path);
    let canon_manifest_dir = fs::canonicalize(manifest_dir).map_err(|err| {
        format!(
            "failed to canonicalize spec-suite manifest directory {}: {err}",
            manifest_dir.display()
        )
    })?;

    let mut suite_opts = cfg.base_options.clone();
    let cli_vars = std::mem::take(&mut suite_opts.vars);
    for raw_vars in &suite.shared_vars {
        let vars_path = resolve_confined_manifest_file(
            manifest_dir,
            &canon_manifest_dir,
            raw_vars,
            "shared_vars",
        )?;
        project_config::load_vars_file(&vars_path, &mut suite_opts.vars).map_err(|err| {
            format!(
                "failed to load spec-suite shared_vars {}: {err}",
                vars_path.display()
            )
        })?;
    }
    for (k, v) in cli_vars {
        suite_opts.vars.insert(k, v);
    }
    for raw_glossary in &suite.shared_glossary {
        let glossary_path = resolve_confined_manifest_file(
            manifest_dir,
            &canon_manifest_dir,
            raw_glossary,
            "shared_glossary",
        )?;
        load_glossary_file(&glossary_path, &mut suite_opts.glossary)?;
    }

    let mut pub_cfg = suite.to_publication_config();
    if let Some(ref size) = cfg.args.page_size {
        pub_cfg.size = Some(size.clone());
    }
    if let Some(ref margin) = cfg.args.page_margin {
        pub_cfg.margin = Some(margin.clone());
    }
    if let Some(mode) = cfg.args.writing_mode {
        pub_cfg.writing_mode = mode;
    }
    if cfg.args.spread {
        pub_cfg.spread = true;
    }
    if cfg.args.allow_safe_html {
        pub_cfg.allow_safe_html = true;
    }
    if cfg.args.target_counter_pages {
        pub_cfg.target_counter_pages = true;
    }

    let flattened = suite.flatten_chapters();
    let standalone_options = cfg.args.standalone_options(cfg.base_standalone);
    let mut llms_options = cfg.args.llms_options(cfg.base_llms);
    if cfg.args.site_title.is_none() {
        llms_options.title = suite.title.clone();
    }

    const SUITE_MEMORY_CACHE_MAX_ENTRIES: usize = 2048;
    let mut cache = match cfg.eff_cache_dir {
        Some(dir) => CliCache::Disk(DiskFenceCache::open(dir)?),
        None => CliCache::Memory(MemoryFenceCache::with_max_entries(
            SUITE_MEMORY_CACHE_MAX_ENTRIES,
        )),
    };

    let mut seen_dests = HashSet::new();
    let mut created_dirs = HashSet::new();
    for ch in &flattened {
        let rel = PathBuf::from(&ch.output_url);
        let key = ch.output_url.to_ascii_lowercase();
        if key == "attachments" || key.starts_with("attachments/") {
            return Err(format!(
                "spec-suite chapter output {} collides with reserved attachments/ directory",
                ch.output_url
            )
            .into());
        }
        if !seen_dests.insert(key) {
            return Err(format!(
                "multiple spec-suite chapters map to the same output path {}",
                ch.output_url
            )
            .into());
        }
        let rel_parent = rel.parent().unwrap_or_else(|| Path::new(""));
        if created_dirs.insert(rel_parent.to_path_buf()) {
            ensure_confined_batch_dir(cfg.out_dir, rel_parent)?;
        }
    }
    for reserved in [
        "sorane-mark.css",
        "publication.json",
        "vivliostyle.config.js",
        "toc.html",
        "llms.txt",
        "spec-ir.json",
        "spec-suite.json",
        "attachments",
    ] {
        if !seen_dests.insert(reserved.to_owned()) {
            return Err(format!(
                "spec-suite chapter output collides with generated file {reserved}"
            )
            .into());
        }
    }

    let mut prepared: Vec<PreparedSuiteChapter> = Vec::with_capacity(flattened.len());
    let mut discovered_src_assets: Vec<(String, PathBuf, PathBuf)> = Vec::new();
    for ch in flattened {
        let comp_root = manifest_dir.join(&ch.component_root);
        let canon_comp_root = fs::canonicalize(&comp_root).map_err(|err| {
            format!(
                "failed to resolve component {:?} root {:?}: {err}",
                ch.component_id, ch.component_root
            )
        })?;
        if !canon_comp_root.is_dir() {
            return Err(format!(
                "component {:?} root {:?} is not a directory",
                ch.component_id, ch.component_root
            )
            .into());
        }
        let chapter_path = comp_root.join(&ch.source_path);
        let canon_chapter = fs::canonicalize(&chapter_path).map_err(|err| {
            format!(
                "failed to resolve component {:?} chapter {:?}: {err}",
                ch.component_id, ch.source_path
            )
        })?;
        if !canon_chapter.starts_with(&canon_comp_root) || !canon_chapter.is_file() {
            return Err(format!(
                "component {:?} chapter {:?} escapes component root or is not a regular file",
                ch.component_id, ch.source_path
            )
            .into());
        }
        let source = fs::read_to_string(&canon_chapter)
            .map_err(|err| format!("{}:{}: {err}", ch.component_id, ch.source_path))?;

        let mut chapter_opts = suite_opts.clone();
        if pub_cfg.inline_footnotes {
            chapter_opts.footnotes = FootnoteMode::InlinePaged;
        }
        if pub_cfg.sectionize {
            chapter_opts.sectionize = true;
        }
        if pub_cfg.allow_safe_html {
            chapter_opts.allow_safe_html = true;
        }
        let chapter_dir = paths::parent_dir_or_dot(&canon_chapter);
        if source_may_have_includes(&source) {
            if cfg.eff_include_dir.is_none() && chapter_dir.is_dir() {
                let mut local = BTreeMap::new();
                project_config::load_includes_from_dir(chapter_dir, chapter_dir, &mut local)?;
                for (k, v) in local {
                    chapter_opts.includes.entry(k).or_insert(v);
                }
            }
            if let Some(inc_dir) = cfg.eff_include_dir {
                for p in resolve_fence_src_assets(&source, inc_dir, &mut chapter_opts.includes)? {
                    discovered_src_assets.push((ch.component_id.clone(), inc_dir.to_path_buf(), p));
                }
            }
            for p in resolve_fence_src_assets(&source, chapter_dir, &mut chapter_opts.includes)? {
                discovered_src_assets.push((ch.component_id.clone(), canon_comp_root.clone(), p));
            }
            for p in
                resolve_fence_src_assets(&source, &canon_comp_root, &mut chapter_opts.includes)?
            {
                discovered_src_assets.push((ch.component_id.clone(), canon_comp_root.clone(), p));
            }
            for p in
                resolve_fence_src_assets(&source, &canon_manifest_dir, &mut chapter_opts.includes)?
            {
                discovered_src_assets.push((
                    ch.component_id.clone(),
                    canon_manifest_dir.clone(),
                    p,
                ));
            }
        }

        let primary_dest = PathBuf::from(&ch.output_url);
        let depth = primary_dest.parent().map_or(0, |p| {
            p.components()
                .filter(|c| matches!(c, Component::Normal(_)))
                .count()
        });
        let rel_css = format!("{}sorane-mark.css", "../".repeat(depth));
        let mut sheets = Vec::with_capacity(1 + standalone_options.stylesheets.len());
        sheets.push(rel_css);
        sheets.extend(standalone_options.stylesheets.iter().cloned());
        let chapter_standalone = StandaloneOptions {
            writing_mode: pub_cfg.writing_mode,
            embed_base_css: false,
            layout_styles: false,
            print_styles: false,
            print_link_urls: false,
            stylesheets: sheets,
            ..standalone_options.clone()
        };

        let display_path = format!("{}/{}", ch.component_id, ch.source_path);
        let mut extensions = RenderExtensions::new().with_cache(&mut cache);
        let rendered = cfg
            .theme
            .configure_renderer(&chapter_opts)
            .render_with_extensions(&source, &mut extensions)
            .map_err(|err| format!("{display_path}: {err}"))?;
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
                primary_dest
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
        let entry = PublicationEntry {
            url: ch.output_url.clone(),
            title,
            rel: None,
        };
        let (llms_entry, _) =
            llms_entry_from_source(&ch.output_url, &source, &chapter_opts, &llms_options)
                .map_err(|err| format!("{display_path}: {err}"))?;
        let specs = extract_specs(&source, &chapter_opts)
            .map_err(|err| format!("{display_path}: {err}"))?;

        prepared.push(PreparedSuiteChapter {
            component_id: ch.component_id,
            source,
            options: chapter_opts,
            doc,
            primary_dest,
            chapter_standalone,
            display_path,
            entry,
            doc_lang,
            llms_entry,
            specs,
        });
    }

    let first_chapter_lang = prepared.iter().find_map(|c| c.doc_lang.clone());
    let mut docs: Vec<Document> = Vec::with_capacity(prepared.len());
    let mut meta = Vec::with_capacity(prepared.len());
    for ch in prepared {
        docs.push(ch.doc);
        meta.push((
            ch.component_id,
            ch.source,
            ch.options,
            ch.primary_dest,
            ch.chapter_standalone,
            ch.display_path,
            ch.entry,
            ch.llms_entry,
            ch.specs,
        ));
    }

    if docs.len() > 1 {
        let chapter_specs: Vec<(&str, &str, &RenderOptions)> = meta
            .iter()
            .map(|(_, src, opts, _, _, _, entry, _, _)| (entry.url.as_str(), src.as_str(), opts))
            .collect();
        resolve_publication_documents(&chapter_specs, &mut docs)?;
    }

    let mut pub_entries = Vec::with_capacity(meta.len());
    let mut toc_chapters = Vec::with_capacity(meta.len());
    let mut llms_entries = Vec::with_capacity(meta.len());
    let mut spec_files = Vec::with_capacity(meta.len());
    for (
        (
            component_id,
            _,
            _,
            primary_dest,
            chapter_standalone,
            display_path,
            entry,
            llms_entry,
            specs,
        ),
        doc,
    ) in meta.into_iter().zip(docs)
    {
        let html = standalone_html_from_document(&doc, None, &chapter_standalone);
        write_batch_file(cfg.out_dir, &primary_dest, &html)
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
        spec_files.push(SuiteSpecsFile {
            component: component_id,
            path: entry.url.clone(),
            specs,
        });
        pub_entries.push(entry);
        llms_entries.push(llms_entry);
    }

    let pub_lang = pub_cfg
        .lang
        .clone()
        .or(first_chapter_lang)
        .unwrap_or_else(|| "en".to_owned());
    let shared_standalone = StandaloneOptions {
        page_size: pub_cfg.size.clone(),
        page_margin: pub_cfg.margin.clone(),
        writing_mode: pub_cfg.writing_mode,
        spread: pub_cfg.spread,
        print_link_urls: if cfg.args.no_print_link_urls {
            false
        } else {
            cfg.base_standalone.print_link_urls
        },
        target_counter_pages: pub_cfg.target_counter_pages || cfg.args.target_counter_pages,
        paged_footnotes_css: pub_cfg.inline_footnotes,
        watermark: standalone_options
            .watermark
            .clone()
            .or_else(|| suite.watermark.clone()),
        classification: standalone_options
            .classification
            .clone()
            .or_else(|| suite.classification.clone()),
        header: standalone_options
            .header
            .clone()
            .or_else(|| suite.header.clone()),
        footer: standalone_options
            .footer
            .clone()
            .or_else(|| suite.footer.clone()),
        cover_page: standalone_options.cover_page || suite.cover_page,
        ..standalone_options
    };
    let theme_css = cfg.theme.stylesheet_css();
    let shared_css =
        build_shared_publication_css(theme_css.as_deref(), &shared_standalone, &pub_lang);
    write_batch_file(cfg.out_dir, Path::new("sorane-mark.css"), &shared_css)?;

    let mut manifest_entries = pub_entries;
    if pub_cfg.toc && manifest_entries.len() > 1 {
        let toc_title = pub_cfg.toc_title.clone().unwrap_or_else(|| {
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
            pub_cfg.writing_mode,
            pub_cfg.toc_depth,
        );
        write_batch_file(cfg.out_dir, Path::new("toc.html"), &toc_html)?;
        let insert_idx = find_auto_toc_insert_index(&toc_chapters).min(manifest_entries.len());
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
    let manifest = generate_webpub_manifest(&pub_cfg, &manifest_entries, &resources);
    let manifest_json = format!("{}\n", serde_json::to_string_pretty(&manifest)?);
    write_batch_file(cfg.out_dir, Path::new("publication.json"), &manifest_json)?;

    let viv_cfg = generate_vivliostyle_config(&pub_cfg, &manifest_entries, Some("sorane-mark.css"));
    write_batch_file(cfg.out_dir, Path::new("vivliostyle.config.js"), &viv_cfg)?;

    let llms_txt = generate_llms_txt(&llms_entries, &llms_options);
    write_batch_file(cfg.out_dir, Path::new("llms.txt"), &llms_txt)?;

    let spec_ir = SuiteSpecIr {
        schema_version: "sorane-mark/spec-ir/v1",
        suite_id: suite.id.clone(),
        title: suite.title.clone(),
        version: suite.version.clone(),
        files: spec_files,
    };
    let spec_ir_json = format!("{}\n", serde_json::to_string_pretty(&spec_ir)?);
    write_batch_file(cfg.out_dir, Path::new("spec-ir.json"), &spec_ir_json)?;

    let mut staged_attachments: Vec<SpecSuiteAttachment> = Vec::new();
    let mut seen_canon_sources: HashSet<PathBuf> = HashSet::new();
    let mut seen_staged_dests: HashSet<String> = HashSet::new();

    staged_attachments.push(SpecSuiteAttachment::from_bytes(
        "spec-ir.json",
        spec_ir_json.as_bytes(),
        Some("application/json"),
        Some("Data"),
        Some("Machine-readable specification IR (sorane-mark/spec-ir/v1)".to_owned()),
    ));
    seen_staged_dests.insert("spec-ir.json".to_owned());

    const MAX_SUITE_ATTACHMENT_BYTES: u64 = 16 * 1024 * 1024;
    let mut stage_file = |canon_src: PathBuf,
                          dest_rel: String,
                          explicit_mime: Option<&str>,
                          explicit_rel: Option<&str>,
                          desc: Option<String>|
     -> CliResult<()> {
        if !seen_canon_sources.insert(canon_src.clone()) {
            return Ok(());
        }
        let dest_key = dest_rel.to_ascii_lowercase();
        if !seen_staged_dests.insert(dest_key) {
            return Ok(());
        }
        let meta = fs::metadata(&canon_src).map_err(|err| {
            format!(
                "failed to stat spec-suite attachment {}: {err}",
                canon_src.display()
            )
        })?;
        if !meta.is_file() {
            return Err(format!(
                "spec-suite attachment {} is not a regular file",
                canon_src.display()
            )
            .into());
        }
        if meta.len() > MAX_SUITE_ATTACHMENT_BYTES {
            return Err(format!(
                "spec-suite attachment {} exceeds {MAX_SUITE_ATTACHMENT_BYTES} bytes",
                canon_src.display()
            )
            .into());
        }
        let bytes = fs::read(&canon_src).map_err(|err| {
            format!(
                "failed to read spec-suite attachment {}: {err}",
                canon_src.display()
            )
        })?;
        let dest_path = PathBuf::from(&dest_rel);
        let parent = dest_path.parent().unwrap_or_else(|| Path::new(""));
        ensure_confined_batch_dir(cfg.out_dir, parent)?;
        fs::write(cfg.out_dir.join(&dest_path), &bytes).map_err(|err| {
            format!(
                "failed to write staged attachment {}: {err}",
                dest_path.display()
            )
        })?;
        staged_attachments.push(SpecSuiteAttachment::from_bytes(
            dest_rel,
            &bytes,
            explicit_mime,
            explicit_rel,
            desc,
        ));
        Ok(())
    };

    for raw_spec in &suite.attachments {
        let mut parts = raw_spec.splitn(3, ':');
        let raw_path = parts.next().unwrap_or("").trim();
        let explicit_mime = parts.next().map(str::trim).filter(|s| !s.is_empty());
        let explicit_desc = parts
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        if raw_path.is_empty() || raw_path == "spec-ir.json" {
            continue;
        }
        let Some(safe_rel) = is_safe_relative_asset_path(raw_path) else {
            return Err(format!(
                "spec-suite attachment path {raw_path:?} must be a safe relative path"
            )
            .into());
        };
        let canon = resolve_confined_manifest_file(
            manifest_dir,
            &canon_manifest_dir,
            raw_path,
            "attachment",
        )?;
        let dest_rel = format!("attachments/suite/{safe_rel}");
        stage_file(canon, dest_rel, explicit_mime, None, explicit_desc)?;
    }

    for comp in &suite.components {
        if comp.schemas.is_empty() {
            continue;
        }
        let comp_root_str = comp
            .root
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(".");
        let comp_root = manifest_dir.join(comp_root_str);
        let canon_comp_root = fs::canonicalize(&comp_root).map_err(|err| {
            format!(
                "failed to resolve component {:?} root {:?}: {err}",
                comp.id, comp_root_str
            )
        })?;
        for raw_schema in &comp.schemas {
            let Some(safe_rel) = is_safe_relative_asset_path(raw_schema) else {
                return Err(format!(
                    "component {:?} schema path {raw_schema:?} must be a safe relative path",
                    comp.id
                )
                .into());
            };
            let candidate = comp_root.join(&safe_rel);
            let canon = fs::canonicalize(&candidate).map_err(|err| {
                format!(
                    "failed to resolve component {:?} schema {raw_schema:?}: {err}",
                    comp.id
                )
            })?;
            if !canon.starts_with(&canon_comp_root) || !canon.is_file() {
                return Err(format!(
                    "component {:?} schema {raw_schema:?} escapes component root or is not a regular file",
                    comp.id
                )
                .into());
            }
            let dest_rel = format!("attachments/{}/{safe_rel}", comp.id);
            let desc = format!("Component {} schema ({safe_rel})", comp.id);
            stage_file(canon, dest_rel, None, Some("Source"), Some(desc))?;
        }
    }

    for (comp_id, base_root, canon_src) in discovered_src_assets {
        let rel_part = canon_src
            .strip_prefix(&base_root)
            .ok()
            .or_else(|| canon_src.strip_prefix(&canon_manifest_dir).ok())
            .and_then(|p| is_safe_relative_asset_path(&p.to_string_lossy()))
            .unwrap_or_else(|| {
                canon_src
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "asset".to_owned())
            });
        let dest_rel = format!("attachments/{comp_id}/src/{rel_part}");
        let desc = format!("Embedded fence source ({comp_id}: {rel_part})");
        stage_file(canon_src, dest_rel, None, Some("Source"), Some(desc))?;
    }

    let suite_plan = suite.to_typeset_plan_json_with_attachments(&staged_attachments);
    let suite_plan_json = format!("{}\n", serde_json::to_string_pretty(&suite_plan)?);
    write_batch_file(cfg.out_dir, Path::new("spec-suite.json"), &suite_plan_json)?;

    Ok(ExitCode::SUCCESS)
}

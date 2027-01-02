// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use sorane_mark::{
    AiMarkdownOptions, ChunkOptions, LlmsOptions, PreviewFormat, RenderOptions, StandaloneOptions,
    TypstExportOptions, WritingMode,
};

use crate::cli_support::{CliResult, options};

mod parse;
mod validate;

pub(super) use parse::{parse_args, print_usage};

pub(super) const USAGE: &str = "Usage: sorane-render [--config FILE | --no-config] [--profile NAME] [--dialect DIALECT] [--format markdown|json|jsonl|yaml|toml|csv|tsv|xml] [--json] [--options FILE] [--highlight] [--source-lines] [--inline-footnotes] [--sectionize] [--allow-safe-html]\n                     [--cache-dir DIR | --no-cache] [--jobs N] [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [--theme-light FILE] [--theme-dark FILE] [--out-dir DIR] [FILE|DIR|- ...]";

pub(super) struct CliArgs {
    pub(super) json: bool,
    pub(super) fences_json: bool,
    pub(super) slides_json: bool,
    pub(super) slides_html: bool,
    pub(super) slides_css_href: Option<String>,
    pub(super) slides_js_href: Option<String>,
    pub(super) slides_extra_css: Vec<String>,
    pub(super) slides_brand: Option<String>,
    pub(super) slides_doc_id: Option<String>,
    pub(super) slides_classification: Option<String>,
    pub(super) slides_status: Option<String>,
    pub(super) slides_draft: bool,
    pub(super) slides_home_href: Option<String>,
    pub(super) slides_home_label: Option<String>,
    pub(super) slides_doc_href: Option<String>,
    pub(super) slides_doc_label: Option<String>,
    pub(super) slides_edit_href: Option<String>,
    pub(super) slides_edit_label: Option<String>,
    pub(super) slides_pdf_href: Option<String>,
    pub(super) slides_pdf_label: Option<String>,
    pub(super) select_json: bool,
    pub(super) analyze_json: bool,
    pub(super) extract_specs_json: bool,
    pub(super) verify_decisions_json: bool,
    pub(super) diff_json: bool,
    pub(super) diff_markdown: bool,
    pub(super) fail_on_breaking: bool,
    pub(super) export_law_xml: Option<String>,
    pub(super) law_amendment: bool,
    pub(super) spec_graph_json: bool,
    pub(super) spec_graph_mermaid: bool,
    pub(super) spec_graph_svg: bool,
    pub(super) chunks_json: bool,
    pub(super) chunks_jsonl: bool,
    pub(super) max_chunk_chars: Option<usize>,
    pub(super) max_heading_level: Option<u8>,
    pub(super) chunk_overlap: Option<usize>,
    pub(super) attach_footnotes: bool,
    pub(super) repeat_table_headers: bool,
    pub(super) expand_fences: bool,
    pub(super) resolved_markdown: bool,
    pub(super) ai_markdown: bool,
    pub(super) no_expand_fences: bool,
    pub(super) keep_layout_containers: bool,
    pub(super) md_mirrors: bool,
    pub(super) llms_txt: bool,
    pub(super) llms_full_txt: bool,
    pub(super) site_title: Option<String>,
    pub(super) site_summary: Option<String>,
    pub(super) base_url: Option<String>,
    pub(super) keep_front_matter: bool,
    pub(super) standalone: bool,
    pub(super) no_print_styles: bool,
    pub(super) no_json_ld: bool,
    pub(super) page_size: Option<String>,
    pub(super) page_margin: Option<String>,
    pub(super) writing_mode: Option<WritingMode>,
    pub(super) typesetting_profile: Option<sorane_mark::typesetting::Profile>,
    pub(super) spread: bool,
    pub(super) no_print_link_urls: bool,
    pub(super) target_counter_pages: bool,
    pub(super) no_layout_styles: bool,
    pub(super) no_embed_base_css: bool,
    pub(super) css_layer: bool,
    pub(super) stylesheets: Vec<String>,
    pub(super) title_page: bool,
    pub(super) inline_footnotes: bool,
    pub(super) sectionize: bool,
    pub(super) allow_safe_html: bool,
    pub(super) dialect: Option<sorane_mark::InputDialect>,
    pub(super) vivliostyle: bool,
    pub(super) typst: bool,
    pub(super) typst_paper: Option<String>,
    pub(super) no_preamble: bool,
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
    pub(super) lint_profile: Option<sorane_mark::LintProfile>,
    pub(super) trace_targets: Option<OsString>,
    pub(super) format: Option<PreviewFormat>,
    pub(super) cli_options: Option<RenderOptions>,
    pub(super) has_options: bool,
    pub(super) highlight: bool,
    pub(super) source_lines: bool,
    pub(super) cli_targets: Vec<String>,
    pub(super) vars_files: Vec<PathBuf>,
    pub(super) include_dir: Option<PathBuf>,
    pub(super) theme_file: Option<PathBuf>,
    pub(super) theme_light_file: Option<PathBuf>,
    pub(super) theme_dark_file: Option<PathBuf>,
    pub(super) token_file: Option<(bool, PathBuf)>,
    pub(super) out_dir: Option<PathBuf>,
    pub(super) jobs: Option<usize>,
    pub(super) schema: Option<sorane_mark::SchemaTarget>,
    pub(super) fences_markdown: bool,
    pub(super) lint_rules_markdown: bool,
    pub(super) xml2rfc: bool,
    pub(super) spec_suite: Option<PathBuf>,
    pub(super) inputs: Vec<OsString>,
}

pub(super) enum ParsedCli {
    Help,
    Run(Box<CliArgs>),
}

impl CliArgs {
    pub(super) fn slides_any(&self) -> bool {
        self.slides_json || self.slides_html
    }

    pub(super) fn slides_options(&self) -> sorane_mark::SlideDeckHtmlOptions {
        let mut opts = sorane_mark::SlideDeckHtmlOptions::default();
        if let Some(ref v) = self.slides_css_href {
            opts.css_href = v.clone();
        }
        if let Some(ref v) = self.slides_js_href {
            opts.js_href = v.clone();
        }
        opts.extra_stylesheets = self.slides_extra_css.clone();
        opts.brand = self.slides_brand.clone();
        opts.doc_id = self.slides_doc_id.clone();
        opts.classification = self.slides_classification.clone();
        opts.status = self.slides_status.clone();
        opts.draft = self.slides_draft;
        opts.home_href = self.slides_home_href.clone();
        opts.home_label = self.slides_home_label.clone();
        opts.document_href = self.slides_doc_href.clone();
        opts.document_label = self.slides_doc_label.clone();
        opts.edit_href = self.slides_edit_href.clone();
        opts.edit_label = self.slides_edit_label.clone();
        opts.pdf_href = self.slides_pdf_href.clone();
        opts.pdf_label = self.slides_pdf_label.clone();
        opts
    }

    pub(super) fn diff_any(&self) -> bool {
        self.diff_json || self.diff_markdown
    }

    pub(super) fn spec_graph_any(&self) -> bool {
        self.spec_graph_json || self.spec_graph_mermaid || self.spec_graph_svg
    }

    pub(super) fn chunks_any(&self) -> bool {
        self.chunks_json || self.chunks_jsonl
    }

    pub(super) fn ai_export_any(&self) -> bool {
        self.ai_markdown || self.md_mirrors || self.llms_txt || self.llms_full_txt
    }

    pub(super) fn llms_any(&self) -> bool {
        self.llms_txt || self.llms_full_txt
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
            .or_else(|| self.spec_suite.clone())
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

    pub(super) fn ai_markdown_options(&self, base: &LlmsOptions) -> AiMarkdownOptions {
        AiMarkdownOptions {
            include_front_matter: self.keep_front_matter || base.ai_markdown.include_front_matter,
            expand_structured_fences: !self.no_expand_fences
                && base.ai_markdown.expand_structured_fences,
            strip_layout_containers: !self.keep_layout_containers
                && base.ai_markdown.strip_layout_containers,
            normalize_blank_lines: base.ai_markdown.normalize_blank_lines,
            strict_public_gate: base.ai_markdown.strict_public_gate,
        }
    }

    pub(super) fn llms_options(&self, base: &LlmsOptions) -> LlmsOptions {
        let mut opts = base.clone();
        if let Some(ref title) = self.site_title {
            opts.title = title.clone();
        }
        if let Some(ref summary) = self.site_summary {
            opts.summary = Some(summary.clone());
        }
        if let Some(ref base_url) = self.base_url {
            opts.base_url = Some(base_url.clone());
        }
        opts.ai_markdown = self.ai_markdown_options(base);
        opts
    }

    pub(super) fn has_paged_media_flag(&self) -> bool {
        self.page_size.is_some()
            || self.page_margin.is_some()
            || self.writing_mode.is_some()
            || self.typesetting_profile.is_some()
            || self.spread
            || self.no_print_link_urls
            || self.target_counter_pages
            || self.no_layout_styles
            || self.no_embed_base_css
            || self.css_layer
            || !self.stylesheets.is_empty()
            || self.title_page
    }

    pub(super) fn standalone_options(&self, base: &StandaloneOptions) -> StandaloneOptions {
        let mut opts = base.clone();
        if self.no_print_styles {
            opts.print_styles = false;
        }
        if self.no_json_ld {
            opts.embed_json_ld = false;
        }
        if let Some(ref size) = self.page_size {
            opts.page_size = Some(size.clone());
        }
        if let Some(ref margin) = self.page_margin {
            opts.page_margin = Some(margin.clone());
        }
        if let Some(profile) = self.typesetting_profile {
            opts.typesetting = Some(sorane_mark::typesetting::Settings::new(profile));
        }
        if let Some(mode) = self.writing_mode {
            if let Some(s) = &mut opts.typesetting {
                s.writing_mode = Some(mode);
            }
            opts.writing_mode = mode;
        }
        if self.spread {
            opts.spread = true;
        }
        if self.no_print_link_urls {
            opts.print_link_urls = false;
        }
        if self.target_counter_pages {
            opts.target_counter_pages = true;
        }
        if self.no_layout_styles {
            opts.layout_styles = false;
        }
        if self.no_embed_base_css {
            opts.embed_base_css = false;
        }
        if self.css_layer {
            opts.css_layer = true;
        }
        if !self.stylesheets.is_empty() {
            opts.stylesheets.extend(self.stylesheets.iter().cloned());
        }
        if self.title_page {
            opts.include_title_page = true;
        }
        if self.inline_footnotes {
            opts.paged_footnotes_css = true;
        }
        opts
    }

    pub(super) fn typst_options(&self) -> TypstExportOptions {
        TypstExportOptions {
            include_preamble: !self.no_preamble,
            paper: self.typst_paper.clone(),
            ..TypstExportOptions::default()
        }
    }
}

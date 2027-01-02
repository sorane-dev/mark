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

    pub(super) fn validate_pre_config(&self) -> CliResult<()> {
        if self.diff_json && self.diff_markdown {
            return Err("pass either --diff or --diff-markdown".into());
        }
        if self.fail_on_breaking && !self.diff_any() {
            return Err("--fail-on-breaking requires --diff or --diff-markdown".into());
        }
        let special_mode_count = usize::from(self.diff_any())
            + usize::from(self.law_amendment)
            + usize::from(self.export_law_xml.is_some());
        if special_mode_count > 1 {
            return Err(
                "pass at most one of --diff/--diff-markdown, --law-amendment, or --export-law-xml"
                    .into(),
            );
        }
        if (self.diff_any() || self.law_amendment)
            && (self.inputs.len() != 2
                || self
                    .inputs
                    .iter()
                    .any(|p| p == "-" || Path::new(p).is_dir()))
        {
            return Err(
                "--diff, --diff-markdown, and --law-amendment require exactly two file paths"
                    .into(),
            );
        }
        if self.export_law_xml.is_some()
            && (self.inputs.len() > 1
                || self
                    .inputs
                    .first()
                    .is_some_and(|p| p != "-" && Path::new(p).is_dir()))
        {
            return Err("--export-law-xml takes a single input file or stdin".into());
        }
        let spec_graph_count = usize::from(self.spec_graph_json)
            + usize::from(self.spec_graph_mermaid)
            + usize::from(self.spec_graph_svg);
        if spec_graph_count > 1 {
            return Err(
                "pass at most one of --spec-graph-json, --spec-graph-mermaid, or --spec-graph-svg"
                    .into(),
            );
        }
        let spec_graph_any = spec_graph_count > 0;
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
        let pure_ai_or_llms = self.ai_markdown
            || (self.llms_any()
                && !self.standalone
                && !self.md_mirrors
                && !self.has_cli_theme()
                && !self.highlight);
        if self.cache_dir.is_some()
            && (linting
                || self.format.is_some()
                || self.fences_json
                || self.select_json
                || self.analyze_json
                || self.extract_specs_json
                || self.verify_decisions_json
                || self.diff_any()
                || self.law_amendment
                || self.export_law_xml.is_some()
                || spec_graph_any
                || chunks_any
                || self.resolved_markdown
                || self.typst
                || pure_ai_or_llms
                || self.trace_targets.is_some())
        {
            return Err(
                "--cache-dir applies to HTML, --json, --standalone, or --out-dir outputs only"
                    .into(),
            );
        }
        if (self.lint_config.is_some() || self.lint_profile.is_some() || self.deny_warnings)
            && !linting
        {
            return Err(
                "--lint-config, --lint-profile, and --deny-warnings require --lint or --lint-json (or --lint-sarif)"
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
        if self.keep_front_matter
            && !(self.resolved_markdown || self.ai_markdown || self.md_mirrors)
        {
            return Err(
                "--keep-front-matter requires --resolved-markdown, --ai-markdown, or --md-mirrors"
                    .into(),
            );
        }
        if (self.no_expand_fences || self.keep_layout_containers) && !self.ai_export_any() {
            return Err(
                "--no-expand-fences and --keep-layout-containers require --ai-markdown, --md-mirrors, --llms-txt, or --llms-full-txt"
                    .into(),
            );
        }
        if (self.site_title.is_some() || self.site_summary.is_some() || self.base_url.is_some())
            && !self.llms_any()
        {
            return Err(
                "--site-title, --site-summary, and --base-url require --llms-txt or --llms-full-txt"
                    .into(),
            );
        }
        if self.md_mirrors && self.out_dir.is_none() {
            return Err("--md-mirrors requires --out-dir DIR".into());
        }
        if self.md_mirrors
            && (self.ai_markdown
                || self.resolved_markdown
                || chunks_any
                || linting
                || self.format.is_some()
                || self.fences_json
                || self.select_json
                || self.analyze_json
                || self.extract_specs_json
                || self.verify_decisions_json
                || spec_graph_any
                || self.json)
        {
            return Err(
                "--md-mirrors cannot be combined with --ai-markdown, --resolved-markdown, --chunks-*, --lint*, --format, --fences-json, --select-json, --analyze-json, or --json"
                    .into(),
            );
        }
        if self.llms_txt && self.llms_full_txt && self.out_dir.is_none() {
            return Err("--llms-txt and --llms-full-txt together require --out-dir DIR".into());
        }
        if self.no_print_styles
            && !self.standalone
            && !self.vivliostyle
            && self.spec_suite.is_none()
        {
            return Err(
                "--no-print-styles requires --standalone, --vivliostyle, or --spec-suite".into(),
            );
        }
        if self.no_json_ld && !self.standalone && !self.vivliostyle && self.spec_suite.is_none() {
            return Err(
                "--no-json-ld requires --standalone, --vivliostyle, or --spec-suite".into(),
            );
        }
        if self.has_paged_media_flag()
            && !self.standalone
            && !self.vivliostyle
            && self.spec_suite.is_none()
        {
            return Err(
                "paged-media flags (--page-size, --page-margin, --writing-mode, --spread, --no-print-link-urls, --target-counter-pages, --no-layout-styles, --no-embed-base-css, --css-layer, --stylesheet, --title-page) require --standalone, --vivliostyle, or --spec-suite"
                    .into(),
            );
        }
        if self.vivliostyle && self.out_dir.is_none() {
            return Err("--vivliostyle / --webpub requires --out-dir DIR".into());
        }
        if self.spec_suite.is_some() && self.out_dir.is_none() {
            return Err("--spec-suite requires --out-dir DIR".into());
        }
        if self.spec_suite.is_some() && !self.inputs.is_empty() {
            return Err("--spec-suite does not accept positional input files".into());
        }
        if (self.typst_paper.is_some() || self.no_preamble) && !self.typst {
            return Err("--typst-paper and --no-preamble require --typst".into());
        }
        if self.out_dir.is_some()
            && !self.slides_html
            && (linting
                || spec_graph_any
                || self.chunks_jsonl
                || self.format.is_some()
                || self.fences_json
                || self.slides_json
                || self.select_json
                || self.analyze_json
                || self.verify_decisions_json
                || self.trace_targets.is_some()
                || self.json)
        {
            return Err(
                "--out-dir applies to --standalone, --slides-html, --vivliostyle, --spec-suite, --typst, --extract-specs-json, --chunks-json, --resolved-markdown, --ai-markdown, --md-mirrors, --llms-txt, --llms-full-txt, or HTML outputs only"
                    .into(),
            );
        }
        if self.inputs.len() > 1 && self.inputs.iter().any(|p| p == "-") {
            return Err("'-' (stdin) cannot be combined with multiple inputs".into());
        }
        if self.out_dir.is_some()
            && self.spec_suite.is_none()
            && !self.slides_html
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
            || self.extract_specs_json
            || self.verify_decisions_json
            || self.spec_graph_any()
            || self.chunks_any()
            || self.resolved_markdown
            || self.ai_export_any()
            || self.standalone
            || self.vivliostyle
            || self.typst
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
        let ai_export_any = self.ai_export_any();
        let llms_any = self.llms_any();
        let linting = self.linting();
        let has_theme = self.has_cli_theme();
        let spec_graph_any = self.spec_graph_any();
        if (self.diff_any() || self.law_amendment || self.export_law_xml.is_some())
            && (self.out_dir.is_some()
                || self.format.is_some()
                || self.fences_json
                || self.select_json
                || self.analyze_json
                || self.extract_specs_json
                || self.verify_decisions_json
                || spec_graph_any
                || chunks_any
                || self.resolved_markdown
                || ai_export_any
                || self.standalone
                || linting
                || self.json
                || has_theme
                || self.trace_targets.is_some())
        {
            return Err(
                "--diff, --diff-markdown, --law-amendment, and --export-law-xml cannot be combined with other output modes"
                    .into(),
            );
        }
        if self.verify_decisions_json
            && (self.inputs.len() > 1
                || self
                    .inputs
                    .first()
                    .is_some_and(|p| p != "-" && Path::new(p).is_dir()))
        {
            return Err("--verify-decisions-json takes a single input file".into());
        }
        if self.select_json
            && (self.format.is_some()
                || self.fences_json
                || self.analyze_json
                || self.extract_specs_json
                || self.verify_decisions_json
                || spec_graph_any
                || chunks_any
                || self.resolved_markdown
                || ai_export_any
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
                || self.extract_specs_json
                || self.verify_decisions_json
                || spec_graph_any
                || chunks_any
                || self.resolved_markdown
                || ai_export_any
                || self.standalone
                || linting
                || self.json
                || has_theme)
        {
            return Err("--analyze-json takes Markdown and --options only".into());
        }
        if self.extract_specs_json
            && (self.format.is_some()
                || self.fences_json
                || self.verify_decisions_json
                || spec_graph_any
                || chunks_any
                || self.resolved_markdown
                || ai_export_any
                || self.standalone
                || linting
                || self.json
                || has_theme)
        {
            return Err("--extract-specs-json takes Markdown and --options only".into());
        }
        if self.verify_decisions_json
            && (self.format.is_some()
                || self.fences_json
                || spec_graph_any
                || chunks_any
                || self.resolved_markdown
                || ai_export_any
                || self.standalone
                || linting
                || self.json
                || has_theme)
        {
            return Err("--verify-decisions-json takes Markdown and --options only".into());
        }
        if spec_graph_any
            && (self.format.is_some()
                || self.fences_json
                || chunks_any
                || self.resolved_markdown
                || ai_export_any
                || self.standalone
                || linting
                || self.json
                || has_theme)
        {
            return Err("--spec-graph-* takes Markdown and --options only".into());
        }
        if chunks_any
            && (self.format.is_some()
                || self.fences_json
                || self.resolved_markdown
                || ai_export_any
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
                || self.ai_markdown
                || self.md_mirrors
                || self.standalone
                || linting
                || self.json
                || has_theme)
        {
            return Err(
                "--resolved-markdown cannot be combined with --ai-markdown, --md-mirrors, --standalone, --lint, --format, --fences-json, --json, or themes"
                    .into(),
            );
        }
        if self.ai_markdown
            && (self.format.is_some()
                || self.fences_json
                || self.standalone
                || linting
                || self.json
                || has_theme
                || self.highlight)
        {
            return Err(
                "--ai-markdown cannot be combined with --standalone, --lint, --format, --fences-json, --json, --highlight, or themes"
                    .into(),
            );
        }
        if llms_any
            && (self.format.is_some()
                || self.fences_json
                || self.extract_specs_json
                || self.verify_decisions_json
                || spec_graph_any
                || linting
                || self.json
                || self.trace_targets.is_some())
        {
            return Err(
                "--llms-txt and --llms-full-txt cannot be combined with --format, --fences-json, --lint, --json, or --check-traceability"
                    .into(),
            );
        }
        if llms_any
            && (self.standalone || self.resolved_markdown || self.ai_markdown)
            && self.out_dir.is_none()
        {
            return Err(
                "combining --llms-txt or --llms-full-txt with --standalone, --resolved-markdown, or --ai-markdown requires --out-dir DIR"
                    .into(),
            );
        }
        if self.standalone
            && (self.format.is_some()
                || self.fences_json
                || self.ai_markdown
                || linting
                || self.json)
        {
            return Err(
                "--standalone cannot be combined with --format, --fences-json, --ai-markdown, --lint, or --json"
                    .into(),
            );
        }
        if self.vivliostyle
            && (self.typst
                || self.spec_suite.is_some()
                || linting
                || chunks_any
                || self.ai_markdown
                || self.resolved_markdown
                || self.extract_specs_json
                || spec_graph_any
                || self.json
                || self.format.is_some()
                || self.fences_json
                || self.select_json
                || self.analyze_json
                || self.verify_decisions_json
                || self.diff_any()
                || self.law_amendment
                || self.export_law_xml.is_some())
        {
            return Err(
                "--vivliostyle / --webpub cannot be combined with --spec-suite, --typst, --lint*, --chunks-*, --ai-markdown, --resolved-markdown, --extract-specs-json, --spec-graph-*, --json, --format, --fences-json, --select-json, --analyze-json, --verify-decisions-json, --diff*, --law-amendment, or --export-law-xml"
                    .into(),
            );
        }
        if self.spec_suite.is_some()
            && (self.typst
                || self.xml2rfc
                || linting
                || chunks_any
                || self.ai_markdown
                || self.resolved_markdown
                || self.extract_specs_json
                || spec_graph_any
                || self.json
                || self.format.is_some()
                || self.fences_json
                || self.select_json
                || self.analyze_json
                || self.verify_decisions_json
                || self.diff_any()
                || self.law_amendment
                || self.export_law_xml.is_some())
        {
            return Err(
                "--spec-suite cannot be combined with --typst, --xml2rfc, --lint*, --chunks-*, --ai-markdown, --resolved-markdown, --extract-specs-json, --spec-graph-*, --json, --format, --fences-json, --select-json, --analyze-json, --verify-decisions-json, --diff*, --law-amendment, or --export-law-xml"
                    .into(),
            );
        }
        if self.typst
            && (self.standalone
                || self.vivliostyle
                || linting
                || chunks_any
                || self.ai_markdown
                || self.resolved_markdown
                || llms_any
                || self.md_mirrors
                || self.extract_specs_json
                || spec_graph_any
                || self.json
                || self.format.is_some()
                || self.fences_json
                || self.select_json
                || self.analyze_json
                || self.verify_decisions_json
                || self.diff_any()
                || self.law_amendment
                || self.export_law_xml.is_some())
        {
            return Err(
                "--typst cannot be combined with --standalone, --vivliostyle, --lint*, --chunks-*, --ai-markdown, --resolved-markdown, --llms-*, --md-mirrors, --extract-specs-json, --spec-graph-*, --json, --format, --fences-json, --select-json, --analyze-json, --verify-decisions-json, --diff*, --law-amendment, or --export-law-xml"
                    .into(),
            );
        }
        if linting
            && (self.format.is_some() || self.fences_json || self.json || has_theme || llms_any)
        {
            return Err(
                "--lint, --lint-json, and --lint-sarif take Markdown and --options only".into(),
            );
        }
        if self.slides_json && self.slides_html {
            return Err("pass either --slides-json or --slides-html".into());
        }
        if self.slides_any()
            && (self.format.is_some()
                || self.fences_json
                || self.standalone
                || self.vivliostyle
                || self.spec_suite.is_some()
                || self.typst
                || self.xml2rfc
                || linting
                || chunks_any
                || self.resolved_markdown
                || ai_export_any
                || self.select_json
                || self.analyze_json
                || self.extract_specs_json
                || self.verify_decisions_json
                || spec_graph_any
                || self.diff_any()
                || self.law_amendment
                || self.export_law_xml.is_some()
                || self.json)
        {
            return Err(
                "--slides-json / --slides-html cannot be combined with other output modes".into(),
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
        "{USAGE}\n       sorane-render --standalone [--no-print-styles] [--no-json-ld] [--page-size SIZE] [--page-margin MARGIN] [--writing-mode horizontal|vertical] [--typesetting-profile NAME] [--spread] [--no-print-link-urls] [--target-counter-pages] [--no-layout-styles] [--no-embed-base-css] [--css-layer] [--stylesheet HREF]... [--title-page] [--inline-footnotes] [--sectionize] [--highlight] [--source-lines] [--config FILE | --no-config] [--profile NAME] [--cache-dir DIR | --no-cache] [--jobs N] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [--theme-light FILE] [--theme-dark FILE] [--md-mirrors] [--llms-txt] [--llms-full-txt] [--site-title TITLE] [--site-summary TEXT] [--base-url URL] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --vivliostyle|--webpub --out-dir DIR [--page-size SIZE] [--page-margin MARGIN] [--writing-mode horizontal|vertical] [--typesetting-profile NAME] [--spread] [--no-print-link-urls] [--target-counter-pages] [--stylesheet HREF]... [--title-page] [--inline-footnotes] [--sectionize] [--config FILE | --no-config] [--profile NAME] [--theme auto|light|dark|FILE] [--jobs N] [FILE|DIR ...]\n       sorane-render --spec-suite FILE --out-dir DIR [--page-size SIZE] [--page-margin MARGIN] [--writing-mode horizontal|vertical] [--spread] [--theme auto|light|dark|FILE] [--config FILE | --no-config] [--profile NAME] [--vars FILE]...\n       sorane-render --typst [--typst-paper PAPER] [--no-preamble] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --xml2rfc [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --schema config|options|lint|spec-suite\n       sorane-render --select-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --analyze-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --extract-specs-json [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --verify-decisions-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --diff|--diff-markdown [--fail-on-breaking] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] BEFORE.md AFTER.md\n       sorane-render --law-amendment [--config FILE | --no-config] [--profile NAME] [--options FILE] BEFORE AFTER\n       sorane-render --export-law-xml egov|akoma-ntoso [--config FILE | --no-config] [--profile NAME] [--options FILE] [FILE|-]\n       sorane-render --spec-graph-json|--spec-graph-mermaid|--spec-graph-svg [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|DIR|- ...]\n       sorane-render --chunks-json|--chunks-jsonl [--max-chunk-chars N] [--chunk-overlap N] [--max-heading-level 1..6] [--attach-footnotes] [--repeat-table-headers] [--expand-fences] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --resolved-markdown [--keep-front-matter] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --ai-markdown [--keep-front-matter] [--no-expand-fences] [--keep-layout-containers] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render [--llms-txt] [--llms-full-txt] [--site-title TITLE] [--site-summary TEXT] [--base-url URL] [--no-expand-fences] [--keep-layout-containers] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render [--lint | --lint-json | --lint-sarif] [--fix] [--lint-config FILE] [--lint-profile gov-accessible|agent-skill|madr|standards] [--deny-warnings] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|DIR|- ...]\n       sorane-render --check-traceability TARGETS.json [--options FILE] [FILE|-]\n       sorane-render --fences-json [--theme light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [FILE|-]\n       sorane-render --fences-markdown\n       sorane-render --lint-rules-markdown"
    );
}

pub(super) fn parse_args(args: impl IntoIterator<Item = OsString>) -> CliResult<ParsedCli> {
    let mut args = args.into_iter();
    let mut json = false;
    let mut fences_json = false;
    let mut slides_json = false;
    let mut slides_html = false;
    let mut slides_css_href: Option<String> = None;
    let mut slides_js_href: Option<String> = None;
    let mut slides_extra_css: Vec<String> = Vec::new();
    let mut slides_brand: Option<String> = None;
    let mut slides_doc_id: Option<String> = None;
    let mut slides_classification: Option<String> = None;
    let mut slides_status: Option<String> = None;
    let mut slides_draft = false;
    let mut slides_home_href: Option<String> = None;
    let mut slides_home_label: Option<String> = None;
    let mut slides_doc_href: Option<String> = None;
    let mut slides_doc_label: Option<String> = None;
    let mut slides_edit_href: Option<String> = None;
    let mut slides_edit_label: Option<String> = None;
    let mut slides_pdf_href: Option<String> = None;
    let mut slides_pdf_label: Option<String> = None;
    let mut select_json = false;
    let mut analyze_json = false;
    let mut extract_specs_json = false;
    let mut verify_decisions_json = false;
    let mut diff_json = false;
    let mut diff_markdown = false;
    let mut fail_on_breaking = false;
    let mut export_law_xml: Option<String> = None;
    let mut law_amendment = false;
    let mut spec_graph_json = false;
    let mut spec_graph_mermaid = false;
    let mut spec_graph_svg = false;
    let mut chunks_json = false;
    let mut chunks_jsonl = false;
    let mut max_chunk_chars: Option<usize> = None;
    let mut max_heading_level: Option<u8> = None;
    let mut chunk_overlap: Option<usize> = None;
    let mut attach_footnotes = false;
    let mut repeat_table_headers = false;
    let mut expand_fences = false;
    let mut resolved_markdown = false;
    let mut ai_markdown = false;
    let mut no_expand_fences = false;
    let mut keep_layout_containers = false;
    let mut md_mirrors = false;
    let mut llms_txt = false;
    let mut llms_full_txt = false;
    let mut site_title: Option<String> = None;
    let mut site_summary: Option<String> = None;
    let mut base_url: Option<String> = None;
    let mut keep_front_matter = false;
    let mut standalone = false;
    let mut no_print_styles = false;
    let mut no_json_ld = false;
    let mut page_size: Option<String> = None;
    let mut page_margin: Option<String> = None;
    let mut writing_mode: Option<WritingMode> = None;
    let mut typesetting_profile = None;
    let mut spread = false;
    let mut no_print_link_urls = false;
    let mut target_counter_pages = false;
    let mut no_layout_styles = false;
    let mut no_embed_base_css = false;
    let mut css_layer = false;
    let mut stylesheets: Vec<String> = Vec::new();
    let mut title_page = false;
    let mut inline_footnotes = false;
    let mut sectionize = false;
    let mut allow_safe_html = false;
    let mut dialect: Option<sorane_mark::InputDialect> = None;
    let mut vivliostyle = false;
    let mut typst = false;
    let mut typst_paper: Option<String> = None;
    let mut no_preamble = false;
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
    let mut lint_profile: Option<sorane_mark::LintProfile> = None;
    let mut trace_targets = None;
    let mut format = None;
    let mut cli_options: Option<RenderOptions> = None;
    let mut has_options = false;
    let mut highlight = false;
    let mut source_lines = false;
    let mut cli_targets: Vec<String> = Vec::new();
    let mut vars_files: Vec<PathBuf> = Vec::new();
    let mut include_dir: Option<PathBuf> = None;
    let mut theme_file: Option<PathBuf> = None;
    let mut theme_light_file: Option<PathBuf> = None;
    let mut theme_dark_file: Option<PathBuf> = None;
    let mut token_file = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut jobs: Option<usize> = None;
    let mut schema: Option<sorane_mark::SchemaTarget> = None;
    let mut fences_markdown = false;
    let mut lint_rules_markdown = false;
    let mut xml2rfc = false;
    let mut spec_suite: Option<PathBuf> = None;
    let mut inputs: Vec<OsString> = Vec::new();
    let mut flags = true;

    while let Some(arg) = args.next() {
        match arg.to_str().filter(|_| flags) {
            Some("--") => flags = false,
            Some("-h" | "--help") => return Ok(ParsedCli::Help),
            Some("--json") => json = true,
            Some("--select-json") => select_json = true,
            Some("--analyze-json") => analyze_json = true,
            Some("--extract-specs-json") => extract_specs_json = true,
            Some("--verify-decisions-json") => verify_decisions_json = true,
            Some("--diff") => diff_json = true,
            Some("--diff-markdown") => diff_markdown = true,
            Some("--fail-on-breaking") => fail_on_breaking = true,
            Some("--law-amendment") => law_amendment = true,
            Some("--export-law-xml") => {
                let raw = args
                    .next()
                    .ok_or("--export-law-xml requires egov or akoma-ntoso")?;
                let val = raw
                    .to_str()
                    .ok_or("--export-law-xml format must be UTF-8")?
                    .to_owned();
                export_law_xml = Some(val);
            }
            Some("--xml2rfc") => xml2rfc = true,
            Some("--spec-suite") => {
                spec_suite = Some(PathBuf::from(
                    args.next()
                        .ok_or("--spec-suite requires a TOML manifest file")?,
                ));
            }
            Some("--fences-markdown") => fences_markdown = true,
            Some("--lint-rules-markdown") => lint_rules_markdown = true,
            Some("--spec-graph-json") => spec_graph_json = true,
            Some("--spec-graph-mermaid") => spec_graph_mermaid = true,
            Some("--spec-graph-svg") => spec_graph_svg = true,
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
            Some("--ai-markdown") => ai_markdown = true,
            Some("--no-expand-fences") => no_expand_fences = true,
            Some("--keep-layout-containers") => keep_layout_containers = true,
            Some("--md-mirrors") => md_mirrors = true,
            Some("--llms-txt") => llms_txt = true,
            Some("--llms-full-txt") => llms_full_txt = true,
            Some("--site-title") => {
                let raw = args.next().ok_or("--site-title requires a title")?;
                let val = raw.to_str().ok_or("--site-title must be UTF-8")?.to_owned();
                site_title = Some(val);
            }
            Some("--site-summary") => {
                let raw = args.next().ok_or("--site-summary requires text")?;
                let val = raw
                    .to_str()
                    .ok_or("--site-summary must be UTF-8")?
                    .to_owned();
                site_summary = Some(val);
            }
            Some("--base-url") => {
                let raw = args.next().ok_or("--base-url requires a URL")?;
                let val = raw.to_str().ok_or("--base-url must be UTF-8")?.to_owned();
                base_url = Some(val);
            }
            Some("--keep-front-matter") => keep_front_matter = true,
            Some("--standalone") => standalone = true,
            Some("--no-print-styles") => no_print_styles = true,
            Some("--no-json-ld") => no_json_ld = true,
            Some("--page-size") => {
                let raw = args.next().ok_or("--page-size requires a CSS page size")?;
                let val = raw
                    .to_str()
                    .ok_or("--page-size must be UTF-8")?
                    .trim()
                    .to_owned();
                if val.is_empty() {
                    return Err("--page-size requires a non-empty value".into());
                }
                page_size = Some(val);
            }
            Some("--page-margin") => {
                let raw = args
                    .next()
                    .ok_or("--page-margin requires a CSS margin value")?;
                let val = raw
                    .to_str()
                    .ok_or("--page-margin must be UTF-8")?
                    .trim()
                    .to_owned();
                if val.is_empty() {
                    return Err("--page-margin requires a non-empty value".into());
                }
                page_margin = Some(val);
            }
            Some("--typesetting-profile") => {
                let v = args.next().ok_or("--typesetting-profile requires a name")?;
                typesetting_profile = Some(v.to_str().ok_or("invalid profile name")?.parse()?);
            }
            Some("--writing-mode") => {
                let raw = args
                    .next()
                    .ok_or("--writing-mode requires horizontal or vertical")?;
                let val = raw.to_str().ok_or("--writing-mode must be UTF-8")?;
                writing_mode = Some(match val.trim().to_ascii_lowercase().as_str() {
                    "horizontal" => WritingMode::Horizontal,
                    "vertical" => WritingMode::Vertical,
                    other => {
                        return Err(format!(
                            "unknown --writing-mode {other:?} (expected horizontal or vertical)"
                        )
                        .into());
                    }
                });
            }
            Some("--spread") => spread = true,
            Some("--no-print-link-urls") => no_print_link_urls = true,
            Some("--target-counter-pages") => target_counter_pages = true,
            Some("--no-layout-styles") => no_layout_styles = true,
            Some("--no-embed-base-css") => no_embed_base_css = true,
            Some("--css-layer") => css_layer = true,
            Some("--stylesheet") => {
                let raw = args.next().ok_or("--stylesheet requires an HREF")?;
                let val = raw
                    .to_str()
                    .ok_or("--stylesheet must be UTF-8")?
                    .trim()
                    .to_owned();
                if val.is_empty() {
                    return Err("--stylesheet requires a non-empty HREF".into());
                }
                stylesheets.push(val);
            }
            Some("--title-page") => title_page = true,
            Some("--inline-footnotes") => inline_footnotes = true,
            Some("--sectionize") => sectionize = true,
            Some("--allow-safe-html") => allow_safe_html = true,
            Some("--dialect") => {
                let raw = args.next().ok_or("--dialect requires a dialect name")?;
                let name = raw.to_str().ok_or("--dialect must be UTF-8")?;
                dialect = Some(sorane_mark::InputDialect::parse(name).ok_or_else(|| {
                    format!(
                        "unknown --dialect {name:?}; expected one of: canonical, auto, legacy-v1, vfm, zenn, myst, obsidian, aozora, gfm-alerts"
                    )
                })?);
            }
            Some(flag) if flag.starts_with("--dialect=") => {
                let name = &flag["--dialect=".len()..];
                dialect = Some(sorane_mark::InputDialect::parse(name).ok_or_else(|| {
                    format!(
                        "unknown --dialect {name:?}; expected one of: canonical, auto, legacy-v1, vfm, zenn, myst, obsidian, aozora, gfm-alerts"
                    )
                })?);
            }
            Some("--vivliostyle" | "--webpub") => vivliostyle = true,
            Some("--typst") => typst = true,
            Some("--typst-paper") => {
                let raw = args.next().ok_or("--typst-paper requires a paper name")?;
                let val = raw
                    .to_str()
                    .ok_or("--typst-paper must be UTF-8")?
                    .trim()
                    .to_owned();
                if val.is_empty() {
                    return Err("--typst-paper requires a non-empty paper name".into());
                }
                typst_paper = Some(val);
            }
            Some("--no-preamble") => no_preamble = true,
            Some("--highlight") => highlight = true,
            Some("--source-lines") => source_lines = true,
            Some("--schema") => {
                let raw = args
                    .next()
                    .ok_or("--schema requires config, options, lint, or spec-suite")?;
                let name = raw.to_str().ok_or("--schema target must be UTF-8")?;
                schema = Some(sorane_mark::SchemaTarget::from_name(name).ok_or_else(|| {
                    format!(
                        "unknown --schema target {name:?} (expected config, options, lint, or spec-suite)"
                    )
                })?);
            }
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
            Some("--lint-profile") => {
                let raw = args.next().ok_or(
                    "--lint-profile requires a profile name (gov-accessible, agent-skill, madr)",
                )?;
                let name = raw.to_str().ok_or("--lint-profile must be UTF-8")?;
                lint_profile =
                    Some(sorane_mark::LintProfile::from_name(name).ok_or_else(|| {
                        format!(
                            "unknown --lint-profile {name:?} (expected gov-accessible, agent-skill, or madr)"
                        )
                    })?);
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
            Some("--slides-json") => slides_json = true,
            Some("--slides-html") => slides_html = true,
            Some("--slides-css-href") => {
                slides_css_href = Some(
                    args.next()
                        .ok_or("--slides-css-href requires an HREF")?
                        .to_str()
                        .ok_or("--slides-css-href must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-js-href") => {
                slides_js_href = Some(
                    args.next()
                        .ok_or("--slides-js-href requires an HREF")?
                        .to_str()
                        .ok_or("--slides-js-href must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-extra-css") => {
                slides_extra_css.push(
                    args.next()
                        .ok_or("--slides-extra-css requires an HREF")?
                        .to_str()
                        .ok_or("--slides-extra-css must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-brand") => {
                slides_brand = Some(
                    args.next()
                        .ok_or("--slides-brand requires a value")?
                        .to_str()
                        .ok_or("--slides-brand must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-doc-id") => {
                slides_doc_id = Some(
                    args.next()
                        .ok_or("--slides-doc-id requires a value")?
                        .to_str()
                        .ok_or("--slides-doc-id must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-classification") => {
                slides_classification = Some(
                    args.next()
                        .ok_or("--slides-classification requires a value")?
                        .to_str()
                        .ok_or("--slides-classification must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-status") => {
                slides_status = Some(
                    args.next()
                        .ok_or("--slides-status requires a value")?
                        .to_str()
                        .ok_or("--slides-status must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-draft") => slides_draft = true,
            Some("--slides-home-href") => {
                slides_home_href = Some(
                    args.next()
                        .ok_or("--slides-home-href requires an HREF")?
                        .to_str()
                        .ok_or("--slides-home-href must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-home-label") => {
                slides_home_label = Some(
                    args.next()
                        .ok_or("--slides-home-label requires a label")?
                        .to_str()
                        .ok_or("--slides-home-label must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-doc-href") => {
                slides_doc_href = Some(
                    args.next()
                        .ok_or("--slides-doc-href requires an HREF")?
                        .to_str()
                        .ok_or("--slides-doc-href must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-doc-label") => {
                slides_doc_label = Some(
                    args.next()
                        .ok_or("--slides-doc-label requires a label")?
                        .to_str()
                        .ok_or("--slides-doc-label must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-edit-href") => {
                slides_edit_href = Some(
                    args.next()
                        .ok_or("--slides-edit-href requires an HREF")?
                        .to_str()
                        .ok_or("--slides-edit-href must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-edit-label") => {
                slides_edit_label = Some(
                    args.next()
                        .ok_or("--slides-edit-label requires a label")?
                        .to_str()
                        .ok_or("--slides-edit-label must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-pdf-href") => {
                slides_pdf_href = Some(
                    args.next()
                        .ok_or("--slides-pdf-href requires an HREF")?
                        .to_str()
                        .ok_or("--slides-pdf-href must be UTF-8")?
                        .to_owned(),
                );
            }
            Some("--slides-pdf-label") => {
                slides_pdf_label = Some(
                    args.next()
                        .ok_or("--slides-pdf-label requires a label")?
                        .to_str()
                        .ok_or("--slides-pdf-label must be UTF-8")?
                        .to_owned(),
                );
            }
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
        slides_json,
        slides_html,
        slides_css_href,
        slides_js_href,
        slides_extra_css,
        slides_brand,
        slides_doc_id,
        slides_classification,
        slides_status,
        slides_draft,
        slides_home_href,
        slides_home_label,
        slides_doc_href,
        slides_doc_label,
        slides_edit_href,
        slides_edit_label,
        slides_pdf_href,
        slides_pdf_label,
        select_json,
        analyze_json,
        extract_specs_json,
        verify_decisions_json,
        diff_json,
        diff_markdown,
        fail_on_breaking,
        export_law_xml,
        law_amendment,
        spec_graph_json,
        spec_graph_mermaid,
        spec_graph_svg,
        chunks_json,
        chunks_jsonl,
        max_chunk_chars,
        max_heading_level,
        chunk_overlap,
        attach_footnotes,
        repeat_table_headers,
        expand_fences,
        resolved_markdown,
        ai_markdown,
        no_expand_fences,
        keep_layout_containers,
        md_mirrors,
        llms_txt,
        llms_full_txt,
        site_title,
        site_summary,
        base_url,
        keep_front_matter,
        standalone,
        no_print_styles,
        no_json_ld,
        page_size,
        page_margin,
        writing_mode,
        typesetting_profile,
        spread,
        no_print_link_urls,
        target_counter_pages,
        no_layout_styles,
        no_embed_base_css,
        css_layer,
        stylesheets,
        title_page,
        inline_footnotes,
        sectionize,
        allow_safe_html,
        dialect,
        vivliostyle,
        typst,
        typst_paper,
        no_preamble,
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
        lint_profile,
        trace_targets,
        format,
        cli_options,
        has_options,
        highlight,
        source_lines,
        cli_targets,
        vars_files,
        include_dir,
        theme_file,
        theme_light_file,
        theme_dark_file,
        token_file,
        out_dir,
        jobs,
        schema,
        fences_markdown,
        lint_rules_markdown,
        xml2rfc,
        spec_suite,
        inputs,
    })))
}

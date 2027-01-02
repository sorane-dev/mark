// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pre-config and post-config CLI flag conflict and traceability validation.

use super::*;

impl CliArgs {
    pub(crate) fn validate_pre_config(&self) -> CliResult<()> {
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

    pub(crate) fn validate_trace_flags(&self) -> CliResult<()> {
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

    pub(crate) fn validate_post_config(&self) -> CliResult<()> {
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

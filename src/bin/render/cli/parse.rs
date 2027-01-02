// SPDX-License-Identifier: MIT OR Apache-2.0

//! Command-line argument parser and usage text for `sorane-render`.

use super::*;

pub(crate) fn print_usage() {
    println!(
        "{USAGE}\n       sorane-render --standalone [--no-print-styles] [--no-json-ld] [--page-size SIZE] [--page-margin MARGIN] [--writing-mode horizontal|vertical] [--typesetting-profile NAME] [--spread] [--no-print-link-urls] [--target-counter-pages] [--no-layout-styles] [--no-embed-base-css] [--css-layer] [--stylesheet HREF]... [--title-page] [--inline-footnotes] [--sectionize] [--highlight] [--source-lines] [--config FILE | --no-config] [--profile NAME] [--cache-dir DIR | --no-cache] [--jobs N] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [--theme-light FILE] [--theme-dark FILE] [--md-mirrors] [--llms-txt] [--llms-full-txt] [--site-title TITLE] [--site-summary TEXT] [--base-url URL] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --vivliostyle|--webpub --out-dir DIR [--page-size SIZE] [--page-margin MARGIN] [--writing-mode horizontal|vertical] [--typesetting-profile NAME] [--spread] [--no-print-link-urls] [--target-counter-pages] [--stylesheet HREF]... [--title-page] [--inline-footnotes] [--sectionize] [--config FILE | --no-config] [--profile NAME] [--theme auto|light|dark|FILE] [--jobs N] [FILE|DIR ...]\n       sorane-render --spec-suite FILE --out-dir DIR [--page-size SIZE] [--page-margin MARGIN] [--writing-mode horizontal|vertical] [--spread] [--theme auto|light|dark|FILE] [--config FILE | --no-config] [--profile NAME] [--vars FILE]...\n       sorane-render --typst [--typst-paper PAPER] [--no-preamble] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --xml2rfc [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --schema config|options|lint|spec-suite\n       sorane-render --select-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --analyze-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --extract-specs-json [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --verify-decisions-json [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|-]\n       sorane-render --diff|--diff-markdown [--fail-on-breaking] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] BEFORE.md AFTER.md\n       sorane-render --law-amendment [--config FILE | --no-config] [--profile NAME] [--options FILE] BEFORE AFTER\n       sorane-render --export-law-xml egov|akoma-ntoso [--config FILE | --no-config] [--profile NAME] [--options FILE] [FILE|-]\n       sorane-render --spec-graph-json|--spec-graph-mermaid|--spec-graph-svg [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|DIR|- ...]\n       sorane-render --chunks-json|--chunks-jsonl [--max-chunk-chars N] [--chunk-overlap N] [--max-heading-level 1..6] [--attach-footnotes] [--repeat-table-headers] [--expand-fences] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --resolved-markdown [--keep-front-matter] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render --ai-markdown [--keep-front-matter] [--no-expand-fences] [--keep-layout-containers] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render [--llms-txt] [--llms-full-txt] [--site-title TITLE] [--site-summary TEXT] [--base-url URL] [--no-expand-fences] [--keep-layout-containers] [--jobs N] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [--out-dir DIR] [FILE|DIR|- ...]\n       sorane-render [--lint | --lint-json | --lint-sarif] [--fix] [--lint-config FILE] [--lint-profile gov-accessible|agent-skill|madr|standards] [--deny-warnings] [--config FILE | --no-config] [--profile NAME] [--options FILE] [--target T] [--vars FILE] [--include-dir DIR] [FILE|DIR|- ...]\n       sorane-render --check-traceability TARGETS.json [--options FILE] [FILE|-]\n       sorane-render --fences-json [--theme light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]] [FILE|-]\n       sorane-render --fences-markdown\n       sorane-render --lint-rules-markdown"
    );
}

pub(crate) fn parse_args(args: impl IntoIterator<Item = OsString>) -> CliResult<ParsedCli> {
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

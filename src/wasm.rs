// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
use crate::{Document, FenceError, RenderOptions, Theme, render_fence, render_fence_with_theme};

#[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum SplitFenceValue {
    Html(String),
    Error { error: String },
}

#[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
pub(crate) fn render_document_with_fence_results_json(
    source: &str,
    results_json: &str,
    options: &RenderOptions,
    theme: Option<&Theme>,
) -> Result<Document, String> {
    let mut results: std::collections::HashMap<String, Option<SplitFenceValue>> =
        serde_json::from_str(results_json).map_err(|error| error.to_string())?;
    let mut render_fences = |key: &str, offset: usize, src: &str, info: &str| {
        let parsed_info = crate::fence::fence_info(info);
        let language = parsed_info.map_or("", |(lang, _)| lang);
        let is_module_fence = parsed_info
            .and_then(|(lang, attrs)| crate::fence::FenceModule::for_parts(lang, attrs))
            .is_some();
        let entry = results
            .remove(key)
            .or_else(|| results.remove(&offset.to_string()));
        if let Some(entry) = entry {
            match entry {
                Some(SplitFenceValue::Html(html)) => return Some(Ok(html)),
                Some(SplitFenceValue::Error { error }) => {
                    let (err_lang, message) = error
                        .split_once(" fence: ")
                        .map(|(l, m)| (l.to_owned(), m.to_owned()))
                        .unwrap_or_else(|| (language.into(), error));
                    return Some(Err(FenceError {
                        language: err_lang,
                        message,
                    }));
                }
                None if is_module_fence => {
                    return Some(Err(FenceError {
                        language: language.into(),
                        message: "fence module did not render the source".into(),
                    }));
                }
                None => {}
            }
        } else if is_module_fence {
            return Some(Err(FenceError {
                language: language.into(),
                message: "fence module did not render the source".into(),
            }));
        }
        match theme {
            Some(theme) => render_fence_with_theme(src, info, theme),
            None => render_fence(src, info),
        }
    };
    crate::render::document_with_keys(source, options, &mut render_fences)
        .map_err(|error| error.to_string())
}

#[cfg(all(feature = "wasm-fences", target_arch = "wasm32"))]
mod bindings {
    use wasm_bindgen::prelude::*;

    fn js_err(error: impl std::fmt::Display) -> JsError {
        JsError::new(&error.to_string())
    }

    #[cfg(any(feature = "wasm", feature = "spec-core"))]
    fn parse_opt_json<T: serde::de::DeserializeOwned + Default>(
        raw: Option<String>,
    ) -> Result<T, JsError> {
        match raw {
            Some(json) => serde_json::from_str(&json).map_err(js_err),
            None => Ok(T::default()),
        }
    }

    #[cfg(any(feature = "wasm", feature = "spec-core"))]
    fn to_json<T: serde::Serialize>(value: &T) -> Result<String, JsError> {
        serde_json::to_string(value).map_err(js_err)
    }

    #[cfg(any(feature = "wasm", feature = "spec-core"))]
    fn options(options_json: Option<String>) -> Result<crate::RenderOptions, JsError> {
        parse_opt_json(options_json)
    }

    /// Check a traceability fence against host-supplied source files.
    #[cfg(feature = "spec-core")]
    #[wasm_bindgen]
    pub fn check_traceability_json(
        source: &str,
        targets_json: &str,
        options_json: Option<String>,
    ) -> Result<String, JsError> {
        let targets = serde_json::from_str(targets_json).map_err(js_err)?;
        let report =
            crate::check_traceability(source, &targets, &options(options_json)?).map_err(js_err)?;
        to_json(&report)
    }

    /// Extract typed structured specifications from Markdown using the specifications module.
    #[cfg(feature = "spec-core")]
    #[wasm_bindgen]
    pub fn extract_specs_json(
        source: &str,
        options_json: Option<String>,
    ) -> Result<String, JsError> {
        let report = crate::extract_specs(source, &options(options_json)?).map_err(js_err)?;
        to_json(&report)
    }

    /// Build a cross-document specification dependency graph from `[{path, source}]` JSON.
    #[cfg(feature = "spec-core")]
    #[wasm_bindgen]
    pub fn build_spec_graph_json(
        files_json: &str,
        options_json: Option<String>,
    ) -> Result<String, JsError> {
        #[derive(serde::Deserialize)]
        struct FileInput {
            path: String,
            source: String,
        }
        let entries: Vec<FileInput> = serde_json::from_str(files_json).map_err(js_err)?;
        let pairs: Vec<(&str, &str)> = entries
            .iter()
            .map(|e| (e.path.as_str(), e.source.as_str()))
            .collect();
        let graph = crate::build_spec_graph(&pairs, &options(options_json)?).map_err(js_err)?;
        to_json(&graph)
    }

    /// Verify decision tables against FEEL static checks and linked test vectors.
    #[cfg(feature = "spec-core")]
    #[wasm_bindgen]
    pub fn verify_decision_tables_json(
        source: &str,
        options_json: Option<String>,
    ) -> Result<String, JsError> {
        let report =
            crate::verify_decision_tables(source, &options(options_json)?).map_err(js_err)?;
        to_json(&report)
    }

    /// Compare two Markdown documents semantically and return the JSON diff report.
    #[cfg(feature = "spec-core")]
    #[wasm_bindgen]
    pub fn diff_specs_json(
        before: &str,
        after: &str,
        options_json: Option<String>,
    ) -> Result<String, JsError> {
        let report = crate::diff_specs(before, after, &options(options_json)?).map_err(js_err)?;
        to_json(&report)
    }

    /// Export a legal document (e-Gov XML, Akoma Ntoso XML, or YAML/JSON) as `egov` or `akoma-ntoso` XML.
    #[cfg(feature = "spec-core")]
    #[wasm_bindgen]
    pub fn export_law_xml(source: &str, format: &str) -> Result<String, JsError> {
        let fmt: crate::LawXmlFormat = format.parse().map_err(js_err)?;
        crate::export_law_xml(source, fmt).map_err(js_err)
    }

    /// Diff two legal documents and emit YAML compatible with the `amendment` fence.
    #[cfg(feature = "spec-core")]
    #[wasm_bindgen]
    pub fn diff_laws_to_amendment_yaml(before: &str, after: &str) -> Result<String, JsError> {
        crate::diff_laws_to_amendment(before, after).map_err(js_err)
    }

    #[cfg(feature = "wasm")]
    mod document {
        use super::{js_err, options, parse_opt_json, to_json};
        use crate::fence::FenceModule;
        use crate::{PreviewFormat, Theme, ThemeTokenSource, preview, render};
        use wasm_bindgen::prelude::*;

        /// Render to the same JSON representation as `sorane-render --json`.
        #[wasm_bindgen]
        pub fn render_json(source: &str, options_json: Option<String>) -> Result<String, JsError> {
            let document = render(source, &options(options_json)?).map_err(js_err)?;
            to_json(&document)
        }

        /// Select the body and its source map without running fence renderers.
        #[wasm_bindgen]
        pub fn select_body_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let body = crate::select_body(source, &options(options_json)?).map_err(js_err)?;
            to_json(&body)
        }

        /// Analyze document structure without rendering fence payloads.
        #[wasm_bindgen]
        pub fn analyze_json(source: &str, options_json: Option<String>) -> Result<String, JsError> {
            let analysis = crate::analyze(source, &options(options_json)?).map_err(js_err)?;
            to_json(&analysis)
        }

        /// Lint a Markdown document and return the JSON report.
        #[wasm_bindgen]
        pub fn lint_json(
            source: &str,
            options_json: Option<String>,
            lint_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let lint_options: crate::LintOptions = parse_opt_json(lint_options_json)?;
            let report =
                crate::lint(source, &options(options_json)?, &lint_options).map_err(js_err)?;
            to_json(&report)
        }

        /// Split the selected document edition into structured chunks as JSON.
        #[wasm_bindgen]
        pub fn chunks_json(
            source: &str,
            options_json: Option<String>,
            chunk_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let chunk_options: crate::ChunkOptions = parse_opt_json(chunk_options_json)?;
            let chunks =
                crate::chunk(source, &options(options_json)?, &chunk_options).map_err(js_err)?;
            to_json(&chunks)
        }

        /// Export edition-filtered, variable-expanded Markdown.
        #[wasm_bindgen]
        pub fn resolve_markdown(
            source: &str,
            options_json: Option<String>,
            resolve_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let resolve_options: crate::ResolveOptions = parse_opt_json(resolve_options_json)?;
            crate::resolve_markdown(source, &options(options_json)?, &resolve_options)
                .map_err(js_err)
        }

        /// Export AI-ready normalized Markdown, title, description, and token count as JSON.
        #[wasm_bindgen]
        pub fn export_ai_markdown_json(
            source: &str,
            options_json: Option<String>,
            ai_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let ai_options: crate::AiMarkdownOptions = parse_opt_json(ai_options_json)?;
            let exported = crate::export_ai_markdown(source, &options(options_json)?, &ai_options)
                .map_err(js_err)?;
            to_json(&exported)
        }

        /// Format a `llms.txt` index from JSON-encoded `LlmsEntry` items.
        #[wasm_bindgen]
        pub fn generate_llms_txt(
            entries_json: &str,
            llms_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let entries: Vec<crate::LlmsEntry> =
                serde_json::from_str(entries_json).map_err(js_err)?;
            let llms_options: crate::LlmsOptions = parse_opt_json(llms_options_json)?;
            Ok(crate::generate_llms_txt(&entries, &llms_options))
        }

        /// Render a complete standalone HTML5 document with embedded CSS.
        #[wasm_bindgen]
        pub fn render_standalone_html(
            source: &str,
            options_json: Option<String>,
            standalone_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let standalone: crate::StandaloneOptions = parse_opt_json(standalone_options_json)?;
            crate::render_standalone(source, &options(options_json)?, None, &standalone)
                .map_err(js_err)
        }

        /// Wrap an already rendered JSON document (e.g. from split Wasm) into standalone HTML5.
        #[wasm_bindgen]
        pub fn wrap_standalone_html(
            document_json: &str,
            theme_css: Option<String>,
            standalone_options_json: Option<String>,
        ) -> Result<String, JsError> {
            #[derive(serde::Deserialize)]
            struct DocView {
                html: String,
                #[serde(default)]
                metadata: Option<MetaView>,
                #[serde(default)]
                headings: Vec<HeadingView>,
                #[serde(default)]
                fences: Vec<FenceView>,
            }
            #[derive(serde::Deserialize)]
            struct MetaView {
                #[serde(default)]
                values: std::collections::BTreeMap<String, serde_json::Value>,
            }
            #[derive(serde::Deserialize)]
            struct HeadingView {
                #[serde(default)]
                level: u8,
                #[serde(default)]
                id: String,
                #[serde(default)]
                text: String,
            }
            #[derive(serde::Deserialize)]
            struct FenceView {
                #[serde(default)]
                language: String,
                #[serde(default)]
                info: String,
                #[serde(default)]
                source: String,
            }

            let doc: DocView = serde_json::from_str(document_json).map_err(js_err)?;
            let standalone: crate::StandaloneOptions = parse_opt_json(standalone_options_json)?;
            let metadata = doc.metadata.map(|m| crate::Metadata {
                format: crate::MetadataFormat::Yaml,
                values: m.values,
            });
            let headings: Vec<crate::Heading> = doc
                .headings
                .into_iter()
                .map(|h| crate::Heading {
                    level: h.level,
                    id: h.id,
                    text: h.text,
                })
                .collect();
            let fences: Vec<crate::Fence> = doc
                .fences
                .into_iter()
                .map(|f| crate::Fence {
                    language: f.language,
                    info: f.info,
                    source: f.source,
                })
                .collect();
            Ok(crate::export::output::standalone_html_parts(
                &doc.html,
                metadata.as_ref(),
                &headings,
                &fences,
                theme_css.as_deref(),
                &standalone,
            ))
        }

        /// A validated theme shared by stylesheet generation and lazy fence modules.
        #[wasm_bindgen]
        pub struct CompiledTheme(Theme);

        #[wasm_bindgen]
        impl CompiledTheme {
            #[wasm_bindgen(constructor)]
            pub fn new(
                yaml: &str,
                css_tokens: Option<String>,
                dtcg_tokens: Option<String>,
            ) -> Result<Self, JsError> {
                let source = match (css_tokens.as_deref(), dtcg_tokens.as_deref()) {
                    (Some(_), Some(_)) => {
                        return Err(JsError::new("pass one external token source"));
                    }
                    (Some(css), None) => Some(ThemeTokenSource::Css(css)),
                    (None, Some(dtcg)) => Some(ThemeTokenSource::Dtcg(dtcg)),
                    (None, None) => None,
                };
                Theme::from_yaml_with_tokens(yaml, source)
                    .map(Self)
                    .map_err(js_err)
            }

            /// Resolved tokens for fence modules, independent of the theme's source format.
            pub fn fence_tokens_json(&self) -> Option<String> {
                let mut colors = serde_json::Map::new();
                let chart = self.0.chart_colors();
                if !chart.is_empty() {
                    colors.insert("chart".into(), serde_json::json!(chart));
                }
                for role in ["surface", "text", "primary", "surface_subtle"] {
                    if let Some(value) = self.0.color(role) {
                        colors.insert(role.into(), serde_json::Value::String(value.to_owned()));
                    }
                }
                (!colors.is_empty()).then(|| serde_json::json!({"colors": colors}).to_string())
            }

            /// Render a document with built-in fences and preserve exact metadata numbers in JSON.
            pub fn render_json(
                &self,
                source: &str,
                options_json: Option<String>,
            ) -> Result<String, JsError> {
                let options = options(options_json)?;
                let document =
                    crate::render_with_theme(source, &options, &self.0).map_err(js_err)?;
                to_json(&document)
            }

            /// Render a standalone fence with this compiled theme.
            pub fn fence_html(&self, source: &str, info: &str) -> Result<Option<String>, JsError> {
                super::fence_html_impl(source, info, Some(&self.0))
            }

            /// Render with trusted lazy fence results and preserve exact metadata numbers in JSON.
            pub fn render_with_fences_json(
                &self,
                source: &str,
                results_json: &str,
                options_json: Option<String>,
            ) -> Result<String, JsError> {
                let document =
                    document_with_fences(source, results_json, options_json, Some(&self.0))?;
                let result = crate::dual_theme::theme_document(document, &self.0);
                to_json(&result)
            }

            /// Render a complete standalone HTML5 document styled with this compiled theme.
            pub fn render_standalone_html(
                &self,
                source: &str,
                options_json: Option<String>,
                standalone_options_json: Option<String>,
            ) -> Result<String, JsError> {
                let standalone: crate::StandaloneOptions = parse_opt_json(standalone_options_json)?;
                crate::render_standalone(
                    source,
                    &options(options_json)?,
                    Some(&self.0),
                    &standalone,
                )
                .map_err(js_err)
            }
        }

        /// Collect external renderer requests with their UTF-8 source offsets.
        #[wasm_bindgen]
        pub fn fence_requests_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let requests =
                crate::render::fence_requests(source, &options(options_json)?).map_err(js_err)?;
            to_json(&requests)
        }

        /// Collect all fenced blocks (module-backed and plain) for custom JS fence hooks.
        #[wasm_bindgen]
        pub fn all_fence_requests_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let requests = crate::render::all_fence_requests(source, &options(options_json)?)
                .map_err(js_err)?;
            to_json(&requests)
        }

        /// Compute a deterministic cache key for a fence and optional theme token JSON.
        #[wasm_bindgen]
        pub fn fence_cache_key(
            source: &str,
            info: &str,
            theme_tokens_json: Option<String>,
        ) -> String {
            crate::ext::fence_cache_key_with_tokens(source, info, theme_tokens_json.as_deref())
        }

        /// Render a document with HTML produced by trusted, matching fence modules.
        #[wasm_bindgen]
        pub fn render_with_fences_json(
            source: &str,
            results_json: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let document = document_with_fences(source, results_json, options_json, None)?;
            to_json(&document)
        }

        fn document_with_fences(
            source: &str,
            results_json: &str,
            options_json: Option<String>,
            theme: Option<&Theme>,
        ) -> Result<crate::Document, JsError> {
            let options = options(options_json)?;
            super::super::render_document_with_fence_results_json(
                source,
                results_json,
                &options,
                theme,
            )
            .map_err(js_err)
        }

        /// Identify the lazy-loaded module for a fence, if any.
        #[wasm_bindgen]
        pub fn fence_module(info: &str) -> Option<String> {
            let module = FenceModule::for_info(info)?;
            Some(module.name().to_owned())
        }

        /// Return the embedded YAML source for a built-in theme preset (`"light"` or `"dark"`).
        #[wasm_bindgen]
        pub fn builtin_theme_yaml(name: &str) -> Option<String> {
            Theme::builtin_yaml(name).map(str::to_owned)
        }

        /// Render structured data to the same JSON as `sorane-render --format FORMAT --json`.
        #[wasm_bindgen]
        pub fn preview_json(source: &str, format: &str) -> Result<String, JsError> {
            let format = PreviewFormat::from_name(format)
                .ok_or_else(|| JsError::new(&format!("unknown format {format}")))?;
            let preview = preview(source, format).map_err(js_err)?;
            to_json(&preview)
        }

        /// Return structured capability metadata for a fence info string, or `undefined` if unknown.
        #[wasm_bindgen]
        pub fn fence_capabilities_json(info: &str) -> Option<String> {
            let caps = crate::fence_capabilities(info)?;
            serde_json::to_string(&caps).ok()
        }

        /// Render a recognized built-in fence into structured blocks JSON, optionally using theme YAML.
        #[wasm_bindgen]
        pub fn render_fence_blocks_json(
            source: &str,
            info: &str,
            theme_yaml: Option<String>,
        ) -> Result<Option<String>, JsError> {
            let rendered = match theme_yaml {
                Some(yaml) => {
                    let theme = Theme::from_yaml(&yaml).map_err(js_err)?;
                    crate::render_fence_blocks_with_theme(source, info, &theme)
                }
                None => crate::render_fence_blocks(source, info),
            };
            match rendered {
                None => Ok(None),
                Some(Ok(doc)) => to_json(&doc).map(Some),
                Some(Err(err)) => Err(js_err(err)),
            }
        }

        /// Detect the most appropriate lint profile name from source content and optional file path.
        #[wasm_bindgen]
        pub fn detect_lint_profile(source: &str, file_path: Option<String>) -> Option<String> {
            crate::LintProfile::detect(source, file_path.as_deref())
                .map(|profile| profile.as_str().to_owned())
        }

        /// Extract structured CriticMarkup changes from the selected document edition as JSON.
        #[wasm_bindgen]
        pub fn extract_critic_markup_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let changes =
                crate::extract_critic_markup(source, &options(options_json)?).map_err(js_err)?;
            to_json(&changes)
        }

        /// Return the block-level source map JSON for the selected document edition.
        #[wasm_bindgen]
        pub fn source_map_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let map = crate::source_map(source, &options(options_json)?).map_err(js_err)?;
            to_json(&map)
        }

        /// Export a soraneMark document as a pure-Rust Typst (`.typ`) source string.
        #[wasm_bindgen]
        pub fn export_typst(
            source: &str,
            options_json: Option<String>,
            typst_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let typst_options: crate::TypstExportOptions = parse_opt_json(typst_options_json)?;
            crate::export_typst(source, &options(options_json)?, &typst_options).map_err(js_err)
        }

        /// Build a W3C / Vivliostyle Web Publication Manifest (`publication.json`) as JSON.
        #[wasm_bindgen]
        pub fn generate_webpub_manifest_json(
            config_json: &str,
            entries_json: &str,
            resources_json: &str,
        ) -> Result<String, JsError> {
            let config: crate::PublicationConfig =
                serde_json::from_str(config_json).map_err(js_err)?;
            let entries: Vec<crate::PublicationEntry> =
                serde_json::from_str(entries_json).map_err(js_err)?;
            let resources: Vec<String> = serde_json::from_str(resources_json).map_err(js_err)?;
            let manifest = crate::generate_webpub_manifest(&config, &entries, &resources);
            to_json(&manifest)
        }

        /// Export a soraneMark document as RFC 7991 xml2rfc v3 XML.
        #[wasm_bindgen]
        pub fn export_xml2rfc_v3(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            crate::export_xml2rfc_v3(source, &options(options_json)?).map_err(js_err)
        }

        /// Return the Markdown catalog table of all registered built-in fence languages.
        #[wasm_bindgen]
        pub fn fence_catalog_markdown() -> String {
            crate::fence_catalog_markdown()
        }

        /// Return the Markdown catalog table of all documented lint rules.
        #[wasm_bindgen]
        pub fn lint_rules_markdown() -> String {
            crate::lint_rules_markdown()
        }

        /// Return the Draft 2020-12 JSON Schema for `config`, `options`, `lint`, or `spec-suite`.
        #[wasm_bindgen]
        pub fn json_schema_json(target: &str) -> Result<String, JsError> {
            let schema_target = crate::SchemaTarget::from_name(target)
                .ok_or_else(|| JsError::new(&format!("unknown schema target {target}")))?;
            let schema = crate::json_schema(schema_target);
            to_json(&schema)
        }

        /// Split a Markdown slide deck body into lightweight `SlideSpan` byte ranges as JSON.
        #[wasm_bindgen]
        pub fn split_slides_json(
            body: &str,
            heading_divider_json: Option<String>,
        ) -> Result<String, JsError> {
            let heading_divider: Vec<u8> = parse_opt_json(heading_divider_json)?;
            let spans = crate::split_slides(body, &heading_divider);
            to_json(&spans)
        }

        /// Parse a Marp-compatible Markdown deck into structured `SlideDeckIr` JSON.
        #[wasm_bindgen]
        pub fn parse_slide_deck_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let deck = crate::parse_slide_deck(source, &options(options_json)?).map_err(js_err)?;
            to_json(&deck)
        }
    }

    /// Render a single fence as HTML, or return no result for an unknown language.
    #[wasm_bindgen]
    pub fn fence_html(source: &str, info: &str) -> Result<Option<String>, JsError> {
        fence_html_impl(source, info, None)
    }

    /// Render a fence with the resolved color tokens produced by the core module.
    #[cfg(any(
        feature = "diagrams",
        feature = "plantuml",
        feature = "maps",
        feature = "spec-core",
        feature = "grammars",
        feature = "canvases",
        feature = "browser-mockups"
    ))]
    #[wasm_bindgen]
    pub fn themed_fence_html(
        source: &str,
        info: &str,
        tokens: &str,
    ) -> Result<Option<String>, JsError> {
        let theme = crate::Theme::from_chart_tokens_json(tokens).map_err(js_err)?;
        fence_html_impl(source, info, Some(&theme))
    }

    fn fence_html_impl(
        source: &str,
        info: &str,
        theme: Option<&crate::Theme>,
    ) -> Result<Option<String>, JsError> {
        #[cfg(not(feature = "wasm"))]
        let output = crate::fence::render_module_fence(source, info, theme);
        #[cfg(feature = "wasm")]
        let output = match theme {
            Some(theme) => crate::render_fence_with_theme(source, info, theme),
            None => crate::render_fence(source, info),
        };
        output.transpose().map_err(js_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_wasm_render_disambiguates_included_fences_and_supports_legacy_keys_and_themes() {
        let mut options = RenderOptions::default();
        options.includes.insert(
            "inc.md".into(),
            "```mermaid\ngraph TD; A-->B\n```\n\n```mermaid\ngraph TD; C-->D\n```\n".into(),
        );
        let source = "{{include:inc.md}}\n\n```prompt\nhello\n```\n";

        let mut keys = Vec::new();
        crate::render::document_with_keys(source, &options, &mut |key, offset, _src, info| {
            if info.starts_with("mermaid") {
                keys.push((key.to_owned(), offset));
                Some(Ok(String::new()))
            } else {
                None
            }
        })
        .expect("key collection should succeed");
        assert_eq!(keys.len(), 2);
        assert!(keys[0].0.starts_with("pos:"));
        assert!(keys[1].0.starts_with("pos:"));
        assert_ne!(keys[0].0, keys[1].0);
        assert_eq!(keys[0].1, keys[1].1);

        let results_json = serde_json::json!({
            keys[0].0.as_str(): "<div id=\"first\">1</div>",
            keys[1].0.as_str(): "<div id=\"second\">2</div>",
        })
        .to_string();
        let theme = Theme::dark();
        let doc =
            render_document_with_fence_results_json(source, &results_json, &options, Some(&theme))
                .expect("keyed split render with theme should succeed");
        assert!(doc.html.contains("<div id=\"first\">1</div>"));
        assert!(doc.html.contains("<div id=\"second\">2</div>"));
        assert!(doc.html.contains("<figure class=\"prompt-preview\">"));

        let legacy_src = "```mermaid\ngraph TD; X-->Y\n```\n";
        let legacy_doc = render_document_with_fence_results_json(
            legacy_src,
            r#"{"0":"<div id=\"legacy\">ok</div>"}"#,
            &RenderOptions::default(),
            None,
        )
        .expect("legacy numeric offset key should remain supported");
        assert!(legacy_doc.html.contains("<div id=\"legacy\">ok</div>"));

        let err_results = serde_json::json!({
            "pos:0": { "error": "mermaid fence: syntax error" }
        })
        .to_string();
        let err_doc = render_document_with_fence_results_json(
            legacy_src,
            &err_results,
            &RenderOptions::default(),
            None,
        )
        .expect("error payload should produce diagnostic rather than failing render");
        assert!(
            err_doc
                .diagnostics
                .iter()
                .any(|d| d.message.as_deref() == Some("mermaid fence: syntax error"))
        );
    }
}

/// Minimal render-only WebAssembly surface (`--no-default-features --features wasm-lite`).
///
/// Omits lint, spec analysis, Typst, xml2rfc, WebPub, and JSON Schema entry points so
/// link-time optimization (`wasm-release` + `wasm-opt -Oz`) eliminates unused subsystems
/// for lightweight browser viewers.
#[cfg(all(feature = "wasm-lite", not(feature = "wasm"), target_arch = "wasm32"))]
mod lite_bindings {
    use wasm_bindgen::prelude::*;

    fn js_err(error: impl std::fmt::Display) -> JsError {
        JsError::new(&error.to_string())
    }

    fn parse_options(options_json: Option<String>) -> Result<crate::RenderOptions, JsError> {
        match options_json {
            Some(ref raw) if !raw.trim().is_empty() => serde_json::from_str(raw).map_err(js_err),
            _ => Ok(crate::RenderOptions::default()),
        }
    }

    /// Render Markdown to a sanitized HTML fragment string.
    #[wasm_bindgen]
    pub fn render_html(source: &str, options_json: Option<String>) -> Result<String, JsError> {
        let doc = crate::render(source, &parse_options(options_json)?).map_err(js_err)?;
        Ok(doc.html)
    }

    /// Render Markdown to the standard `Document` JSON payload.
    #[wasm_bindgen]
    pub fn render_json(source: &str, options_json: Option<String>) -> Result<String, JsError> {
        let doc = crate::render(source, &parse_options(options_json)?).map_err(js_err)?;
        serde_json::to_string(&doc).map_err(js_err)
    }

    /// Return built-in theme YAML preset (`"light"` or `"dark"`).
    #[wasm_bindgen]
    pub fn builtin_theme_yaml(name: &str) -> Option<String> {
        crate::Theme::builtin_yaml(name).map(str::to_owned)
    }
}

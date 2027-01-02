// SPDX-License-Identifier: MIT OR Apache-2.0

mod commands;
mod completions;
mod diagnostics;
mod hover_def;

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    process::ExitCode,
};

use serde::Deserialize;
use serde_json::{Value, json};
use sorane_mark::{Audience, LintOptions, MemoryFenceCache, RenderOptions};

use super::{
    actions, codelens,
    helpers::*,
    navigation, semantic_tokens, symbols,
    utf16::{Range, Utf16Index},
    workspace::{WorkspaceDoc, WorkspaceIndex},
};

#[derive(Default, Clone)]
pub(crate) struct StartupConfig {
    pub(crate) allow_workspace_config: bool,
    pub(crate) profile: Option<String>,
    pub(crate) cli_options: Option<RenderOptions>,
    pub(crate) cli_targets: Vec<String>,
    pub(crate) cli_vars_files: Vec<PathBuf>,
    pub(crate) has_cli_include_dir: bool,
    pub(crate) has_cli_lint_config: bool,
    pub(crate) cli_lint_profile: Option<sorane_mark::LintProfile>,
}

pub(crate) struct Server {
    render_options: RenderOptions,
    lint_options: LintOptions,
    startup: StartupConfig,
    documents: HashMap<String, String>,
    workspace: WorkspaceIndex,
    active_profile: Option<String>,
    config_root: Option<PathBuf>,
    available_profiles: Vec<String>,
    configured_vars_paths: Vec<PathBuf>,
    configured_include_dir: Option<PathBuf>,
    preview_cache: MemoryFenceCache,
    shutting_down: bool,
    pub(crate) exit_code: Option<ExitCode>,
}

impl Server {
    pub(crate) fn new_with_startup(
        render_options: RenderOptions,
        lint_options: LintOptions,
        startup: StartupConfig,
    ) -> Self {
        let active_profile = startup.profile.clone();
        Self {
            render_options,
            lint_options,
            startup,
            documents: HashMap::new(),
            workspace: WorkspaceIndex::new(),
            active_profile,
            config_root: None,
            available_profiles: Vec::new(),
            configured_vars_paths: Vec::new(),
            configured_include_dir: None,
            preview_cache: MemoryFenceCache::with_max_entries(256),
            shutting_down: false,
            exit_code: None,
        }
    }

    fn load_workspace_config(&mut self, root: &std::path::Path, profile_override: Option<&str>) {
        self.config_root = Some(root.to_path_buf());
        let base_cfg = match crate::cli_support::project_config::load_project_config(
            None, false, root,
        ) {
            Ok(Some(cfg)) => cfg,
            Ok(None) => {
                self.available_profiles.clear();
                if let Some(profile) = profile_override {
                    eprintln!(
                        "sorane-lsp: warning: --profile '{profile}' requires a sorane-mark.toml configuration file"
                    );
                }
                return;
            }
            Err(err) => {
                eprintln!("sorane-lsp: warning: failed to load project config: {err}");
                return;
            }
        };
        let mut profiles: Vec<String> = base_cfg.config.profiles.keys().cloned().collect();
        profiles.sort();
        self.available_profiles = profiles;
        let loaded = match base_cfg.apply_profile(profile_override) {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!("sorane-lsp: warning: failed to resolve profile: {err}");
                return;
            }
        };
        self.active_profile = profile_override.map(str::to_owned);
        self.configured_vars_paths = loaded
            .config
            .vars_files
            .iter()
            .filter_map(|raw| loaded.resolve_confined_path(raw).ok())
            .collect();
        self.configured_include_dir = loaded
            .config
            .include_dir
            .as_deref()
            .and_then(|raw| loaded.resolve_confined_path(raw).ok());
        let mut options = crate::cli_support::options::assemble_render_options_with_warnings(
            self.startup.cli_options.clone(),
            Some(&loaded),
            false,
            &self.startup.cli_targets,
            &self.startup.cli_vars_files,
            |msg| eprintln!("sorane-lsp: warning: {msg}"),
        );
        if self.startup.has_cli_include_dir {
            for (k, v) in std::mem::take(&mut self.render_options.includes) {
                options.includes.insert(k, v);
            }
        } else if let Some(ref raw_dir) = loaded.config.include_dir {
            match loaded.resolve_confined_path(raw_dir) {
                Ok(dir) if dir.is_dir() => {
                    if let Err(err) = crate::cli_support::project_config::load_includes_from_dir(
                        &dir,
                        &dir,
                        &mut options.includes,
                    ) {
                        eprintln!(
                            "sorane-lsp: warning: failed to load include_dir {}: {err}",
                            dir.display()
                        );
                    }
                }
                Ok(_) => {}
                Err(err) => {
                    eprintln!("sorane-lsp: warning: invalid include_dir '{raw_dir}': {err}");
                }
            }
        }
        self.render_options = options;
        if !self.startup.has_cli_lint_config
            && let Some(lint_cfg) = loaded.config.lint
        {
            self.lint_options = lint_cfg;
        }
        if let Some(profile) = self.startup.cli_lint_profile {
            self.lint_options.profile = Some(profile);
        }
    }

    pub(crate) fn handle_message(&mut self, msg: Value) -> Vec<Value> {
        let id = msg.get("id").cloned();
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            return Vec::new();
        };
        if self.shutting_down && method != "exit" {
            return match id {
                Some(req_id) => vec![json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": { "code": -32600, "message": "server is shutting down" }
                })],
                None => Vec::new(),
            };
        }
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => {
                let roots = extract_initialize_roots(&params);
                if self.startup.allow_workspace_config && !roots.is_empty() {
                    let profile = self.active_profile.clone();
                    self.load_workspace_config(&roots[0], profile.as_deref());
                } else if !roots.is_empty() {
                    self.config_root = Some(roots[0].clone());
                }
                if let Some(init_opts) = params.get("initializationOptions") {
                    self.apply_settings(init_opts);
                }
                self.workspace.set_roots(roots, &self.render_options);
                let result = json!({
                    "capabilities": {
                        "positionEncoding": "utf-16",
                        "textDocumentSync": {
                            "openClose": true,
                            "change": 2,
                            "save": { "includeText": false }
                        },
                        "documentSymbolProvider": true,
                        "workspaceSymbolProvider": true,
                        "completionProvider": {
                            "triggerCharacters": ["#", "@", "[", "{", ":", "/", "(", "`", "=", ","]
                        },
                        "definitionProvider": true,
                        "referencesProvider": true,
                        "renameProvider": {
                            "prepareProvider": true
                        },
                        "documentLinkProvider": {
                            "resolveProvider": false
                        },
                        "foldingRangeProvider": true,
                        "inlayHintProvider": true,
                        "hoverProvider": true,
                        "semanticTokensProvider": {
                            "legend": semantic_tokens::legend(),
                            "full": true,
                            "range": false
                        },
                        "codeLensProvider": {
                            "resolveProvider": false
                        },
                        "codeActionProvider": {
                            "codeActionKinds": ["quickfix", "source.fixAll", "source.fixAll.soraneMark"]
                        },
                        "documentFormattingProvider": true,
                        "executeCommandProvider": {
                            "commands": [
                                "sorane.fixAll",
                                "sorane.setProfile",
                                "sorane.verifyDecisions",
                                "sorane.specGraph"
                            ]
                        }
                    },
                    "serverInfo": {
                        "name": "sorane-lsp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                });
                respond(id, result)
            }
            "initialized" => Vec::new(),
            "shutdown" => {
                self.shutting_down = true;
                respond(id, Value::Null)
            }
            "exit" => {
                self.exit_code = Some(if self.shutting_down {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                });
                Vec::new()
            }
            "workspace/didChangeConfiguration" => {
                if let Some(settings) = params.get("settings") {
                    let target = settings.get("soraneMark").unwrap_or(settings);
                    self.apply_settings(target);
                }
                self.workspace.reanalyze_all(&self.render_options);
                self.documents
                    .iter()
                    .map(|(uri, text)| self.publish_diagnostics(uri, text))
                    .collect()
            }
            "workspace/didChangeWorkspaceFolders" => {
                if let Some(event) = params.get("event") {
                    let added = parse_folder_paths(event.get("added"));
                    let removed = parse_folder_paths(event.get("removed"));
                    self.workspace.apply_folder_changes(
                        added,
                        removed,
                        &self.documents,
                        &self.render_options,
                    );
                }
                Vec::new()
            }
            "textDocument/didOpen" => {
                let Some(doc) = params.get("textDocument") else {
                    return Vec::new();
                };
                let (Some(uri), Some(text)) = (
                    doc.get("uri").and_then(Value::as_str),
                    doc.get("text").and_then(Value::as_str),
                ) else {
                    return Vec::new();
                };
                self.documents.insert(uri.to_owned(), text.to_owned());
                self.workspace.upsert_open(uri, text, &self.render_options);
                vec![self.publish_diagnostics(uri, text)]
            }
            "textDocument/didChange" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return Vec::new();
                };
                let Some(changes) = params.get("contentChanges").and_then(Value::as_array) else {
                    return Vec::new();
                };
                let mut text = self.documents.get(uri).cloned().unwrap_or_default();
                let mut applied = false;
                let mut can_borrow_cached = true;
                for change in changes {
                    let Some(replacement) = change.get("text").and_then(Value::as_str) else {
                        eprintln!("sorane-lsp: ignoring didChange without text for {uri}");
                        return Vec::new();
                    };
                    if let Some(range_val) = change.get("range").filter(|v| !v.is_null()) {
                        if !self.documents.contains_key(uri) {
                            eprintln!(
                                "sorane-lsp: ignoring incremental didChange for unopened {uri}"
                            );
                            return Vec::new();
                        }
                        let Ok(range) = serde_json::from_value::<Range>(range_val.clone()) else {
                            eprintln!("sorane-lsp: ignoring malformed didChange range for {uri}");
                            return Vec::new();
                        };
                        if range.start.line > range.end.line
                            || (range.start.line == range.end.line
                                && range.start.character > range.end.character)
                        {
                            eprintln!("sorane-lsp: ignoring inverted didChange range for {uri}");
                            return Vec::new();
                        }
                        let start;
                        let end;
                        if can_borrow_cached
                            && let Some(cached) =
                                self.workspace.get(uri).filter(|d| d.text == text.as_str())
                        {
                            let idx = cached.utf16_index();
                            start = idx.position_to_byte(range.start);
                            end = idx.position_to_byte(range.end).max(start);
                        } else {
                            let idx = Utf16Index::new(&text);
                            start = idx.position_to_byte(range.start);
                            end = idx.position_to_byte(range.end).max(start);
                        }
                        text.replace_range(start..end, replacement);
                        can_borrow_cached = false;
                    } else {
                        text = replacement.to_owned();
                        can_borrow_cached = false;
                    }
                    applied = true;
                }
                if !applied {
                    return Vec::new();
                }
                self.workspace.upsert_open(uri, &text, &self.render_options);
                let diag = self.publish_diagnostics(uri, &text);
                self.documents.insert(uri.to_owned(), text);
                vec![diag]
            }
            "textDocument/didSave" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return Vec::new();
                };
                if let Some(text) = params.get("text").and_then(Value::as_str) {
                    self.documents.insert(uri.to_owned(), text.to_owned());
                    self.workspace.upsert_open(uri, text, &self.render_options);
                }
                match self.documents.get(uri) {
                    Some(text) => vec![self.publish_diagnostics(uri, text)],
                    None => Vec::new(),
                }
            }
            "textDocument/didClose" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return Vec::new();
                };
                self.documents.remove(uri);
                self.workspace.on_close(uri, &self.render_options);
                vec![json!({
                    "jsonrpc": "2.0",
                    "method": "textDocument/publishDiagnostics",
                    "params": {
                        "uri": uri,
                        "diagnostics": []
                    }
                })]
            }
            "textDocument/documentSymbol" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return invalid_params(id, "missing textDocument.uri");
                };
                let symbols = self
                    .documents
                    .get(uri)
                    .map(|text| {
                        let cached = self.workspace.get(uri).filter(|d| d.text == text.as_str());
                        let index = cached.map(WorkspaceDoc::utf16_index);
                        symbols::document_symbols(
                            text,
                            &self.render_options,
                            cached.and_then(|d| d.analysis.as_ref()),
                            index.as_ref(),
                        )
                    })
                    .unwrap_or_default();
                respond(id, json!(symbols))
            }
            "workspace/symbol" => {
                let query = params
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let symbols = symbols::workspace_symbols(&self.workspace, query);
                respond(id, json!(symbols))
            }
            "textDocument/completion" => {
                let Some((uri, position)) = text_doc_position(&params) else {
                    return invalid_params(id, "missing textDocument.uri or position");
                };
                let items = self
                    .documents
                    .get(uri)
                    .map(|text| self.completions(uri, text, position))
                    .unwrap_or_default();
                respond(id, json!(items))
            }
            "textDocument/definition" => {
                let Some((uri, position)) = text_doc_position(&params) else {
                    return invalid_params(id, "missing textDocument.uri or position");
                };
                let location = self
                    .documents
                    .get(uri)
                    .and_then(|text| self.definition(uri, text, position));
                respond(id, location.unwrap_or(Value::Null))
            }
            "textDocument/hover" => {
                let Some((uri, position)) = text_doc_position(&params) else {
                    return invalid_params(id, "missing textDocument.uri or position");
                };
                let hover = self
                    .documents
                    .get(uri)
                    .and_then(|text| self.hover(uri, text, position));
                respond(id, hover.unwrap_or(Value::Null))
            }
            "textDocument/codeAction" => {
                let Some((uri, range, only)) = code_action_params(&params) else {
                    return invalid_params(id, "missing textDocument.uri or range");
                };
                let items = self
                    .documents
                    .get(uri)
                    .map(|text| {
                        let cached = self.workspace.get(uri).filter(|d| d.text == text.as_str());
                        let index = cached.map(WorkspaceDoc::utf16_index);
                        actions::code_actions(
                            uri,
                            text,
                            range,
                            only.as_deref(),
                            &self.render_options,
                            &self.lint_options,
                            cached.and_then(|d| d.analysis.as_ref()),
                            index.as_ref(),
                        )
                    })
                    .unwrap_or_default();
                respond(id, json!(items))
            }
            "textDocument/references" => {
                let Some((uri, position)) = text_doc_position(&params) else {
                    return invalid_params(id, "missing textDocument.uri or position");
                };
                let include_declaration = params
                    .get("context")
                    .and_then(|c| c.get("includeDeclaration"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let locs = navigation::references(
                    &self.documents,
                    &self.workspace,
                    uri,
                    position,
                    include_declaration,
                    &self.render_options,
                );
                respond(id, json!(locs))
            }
            "textDocument/prepareRename" => {
                let Some((uri, position)) = text_doc_position(&params) else {
                    return invalid_params(id, "missing textDocument.uri or position");
                };
                let res = navigation::prepare_rename(
                    &self.documents,
                    &self.workspace,
                    uri,
                    position,
                    &self.render_options,
                );
                respond(id, res.unwrap_or(Value::Null))
            }
            "textDocument/rename" => {
                let Some((uri, position)) = text_doc_position(&params) else {
                    return invalid_params(id, "missing textDocument.uri or position");
                };
                let Some(new_name) = params.get("newName").and_then(Value::as_str) else {
                    return invalid_params(id, "missing newName");
                };
                match navigation::rename(
                    &self.documents,
                    &self.workspace,
                    uri,
                    position,
                    new_name,
                    &self.render_options,
                ) {
                    Ok(edit) => respond(id, edit),
                    Err(msg) => invalid_params(id, &msg),
                }
            }
            "textDocument/inlayHint" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return invalid_params(id, "missing textDocument.uri");
                };
                let range = params
                    .get("range")
                    .and_then(|r| serde_json::from_value::<Range>(r.clone()).ok());
                let hints = navigation::inlay_hints(
                    &self.documents,
                    &self.workspace,
                    uri,
                    range,
                    &self.render_options,
                );
                respond(id, json!(hints))
            }
            "textDocument/documentLink" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return invalid_params(id, "missing textDocument.uri");
                };
                let links = navigation::document_links(
                    &self.documents,
                    &self.workspace,
                    uri,
                    &self.render_options,
                );
                respond(id, json!(links))
            }
            "textDocument/foldingRange" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return invalid_params(id, "missing textDocument.uri");
                };
                let ranges = navigation::folding_ranges(&self.documents, uri);
                respond(id, json!(ranges))
            }
            "textDocument/formatting" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return invalid_params(id, "missing textDocument.uri");
                };
                let options = params.get("options");
                let edits = self
                    .documents
                    .get(uri)
                    .map(|text| {
                        let cached = self.workspace.get(uri).filter(|d| d.text == text.as_str());
                        let index = cached.map(WorkspaceDoc::utf16_index);
                        super::formatting::format_document_edits(text, options, index.as_ref())
                    })
                    .unwrap_or_default();
                respond(id, json!(edits))
            }
            "textDocument/semanticTokens/full" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return invalid_params(id, "missing textDocument.uri");
                };
                let tokens = semantic_tokens::semantic_tokens_full(
                    &self.documents,
                    &self.workspace,
                    uri,
                    &self.render_options,
                );
                respond(id, tokens)
            }
            "textDocument/codeLens" => {
                let Some(uri) = params
                    .get("textDocument")
                    .and_then(|d| d.get("uri"))
                    .and_then(Value::as_str)
                else {
                    return invalid_params(id, "missing textDocument.uri");
                };
                let lenses = codelens::code_lenses(
                    &self.documents,
                    &self.workspace,
                    uri,
                    &self.render_options,
                );
                respond(id, json!(lenses))
            }
            "workspace/didChangeWatchedFiles" => {
                let mut reload_config = false;
                let mut changed = false;
                if let Some(changes) = params.get("changes").and_then(Value::as_array) {
                    for entry in changes {
                        let Some(uri) = entry.get("uri").and_then(Value::as_str) else {
                            continue;
                        };
                        let change_type = entry.get("type").and_then(Value::as_u64).unwrap_or(2);
                        if is_config_or_data_uri(
                            uri,
                            &self.configured_vars_paths,
                            self.configured_include_dir.as_deref(),
                        ) {
                            reload_config = true;
                            continue;
                        }
                        if self.workspace.handle_watched_file_change(
                            uri,
                            change_type,
                            &self.documents,
                            &self.render_options,
                        ) {
                            changed = true;
                        }
                    }
                }
                if reload_config
                    && let Some(root) = self
                        .config_root
                        .clone()
                        .or_else(|| self.workspace.roots().first().cloned())
                {
                    let active = self.active_profile.clone();
                    self.load_workspace_config(&root, active.as_deref());
                    self.workspace.reanalyze_all(&self.render_options);
                    changed = true;
                }
                if changed {
                    self.documents
                        .iter()
                        .map(|(uri, text)| self.publish_diagnostics(uri, text))
                        .collect()
                } else {
                    Vec::new()
                }
            }
            "workspace/executeCommand" => self.execute_command(id, &params),
            "sorane/renderPreview" => self.handle_render_preview(id, &params),
            "sorane/setProfile" => self.handle_set_profile(id, &params),
            "sorane/listProfiles" => self.handle_list_profiles(id),
            "sorane/specGraph" => self.handle_spec_graph(id, &params),
            _ => {
                if let Some(id) = id {
                    vec![json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32601,
                            "message": format!("method not found: {method}")
                        }
                    })]
                } else {
                    Vec::new()
                }
            }
        }
    }

    fn apply_settings(&mut self, value: &Value) {
        if value.is_null() {
            return;
        }
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct ClientSettingsPatch {
            options: Option<RenderOptionsPatch>,
            lint: Option<LintOptionsPatch>,
        }
        #[derive(Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct RenderOptionsPatch {
            heading_ids: Option<sorane_mark::HeadingIds>,
            #[serde(deserialize_with = "deserialize_some_option")]
            audience: Option<Option<Audience>>,
            #[serde(deserialize_with = "deserialize_some_option")]
            manual_profile: Option<Option<sorane_mark::ManualProfile>>,
            critic_markup: Option<sorane_mark::CriticMarkup>,
            bibliographies: Option<BTreeMap<String, String>>,
            csl_styles: Option<BTreeMap<String, String>>,
            glossary: Option<BTreeMap<String, sorane_mark::GlossaryTerm>>,
            note_links: Option<BTreeMap<String, sorane_mark::NoteLink>>,
            image_links: Option<BTreeMap<String, String>>,
            highlight_code: Option<bool>,
            targets: Option<Vec<String>>,
            preserve_speaker_notes: Option<bool>,
            vars: Option<BTreeMap<String, Value>>,
            includes: Option<BTreeMap<String, String>>,
            emit_source_lines: Option<bool>,
            footnotes: Option<sorane_mark::FootnoteMode>,
            sectionize: Option<bool>,
            edition_containers: Option<sorane_mark::EditionContainerMode>,
            hard_line_breaks: Option<bool>,
            dialect: Option<sorane_mark::InputDialect>,
        }
        #[derive(Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct LintOptionsPatch {
            #[serde(deserialize_with = "deserialize_some_option")]
            profile: Option<Option<sorane_mark::LintProfile>>,
            rules: Option<BTreeMap<String, sorane_mark::RuleLevel>>,
            include_render_diagnostics: Option<bool>,
            check_fences: Option<bool>,
            custom_secret_patterns: Option<Vec<String>>,
        }
        fn deserialize_some_option<'de, T, D>(
            deserializer: D,
        ) -> Result<Option<Option<T>>, D::Error>
        where
            T: Deserialize<'de>,
            D: serde::Deserializer<'de>,
        {
            Option::<T>::deserialize(deserializer).map(Some)
        }

        match serde_json::from_value::<ClientSettingsPatch>(value.clone()) {
            Ok(settings) => {
                if let Some(patch) = settings.options {
                    if let Some(heading_ids) = patch.heading_ids {
                        self.render_options.heading_ids = heading_ids;
                    }
                    if let Some(audience) = patch.audience {
                        self.render_options.audience = audience;
                    }
                    if let Some(manual_profile) = patch.manual_profile {
                        self.render_options.manual_profile = manual_profile;
                    }
                    if let Some(critic_markup) = patch.critic_markup {
                        self.render_options.critic_markup = critic_markup;
                    }
                    if let Some(bibliographies) = patch.bibliographies {
                        self.render_options.bibliographies.extend(bibliographies);
                    }
                    if let Some(csl_styles) = patch.csl_styles {
                        self.render_options.csl_styles.extend(csl_styles);
                    }
                    if let Some(glossary) = patch.glossary {
                        self.render_options.glossary.extend(glossary);
                    }
                    if let Some(note_links) = patch.note_links {
                        self.render_options.note_links.extend(note_links);
                    }
                    if let Some(image_links) = patch.image_links {
                        self.render_options.image_links.extend(image_links);
                    }
                    if let Some(highlight_code) = patch.highlight_code {
                        self.render_options.highlight_code = highlight_code;
                    }
                    if let Some(targets) = patch.targets {
                        self.render_options.targets = targets;
                    }
                    if let Some(preserve) = patch.preserve_speaker_notes {
                        self.render_options.preserve_speaker_notes = preserve;
                    }
                    if let Some(vars) = patch.vars {
                        self.render_options.vars.extend(vars);
                    }
                    if let Some(includes) = patch.includes {
                        self.render_options.includes.extend(includes);
                    }
                    if let Some(emit_source_lines) = patch.emit_source_lines {
                        self.render_options.emit_source_lines = emit_source_lines;
                    }
                    if let Some(footnotes) = patch.footnotes {
                        self.render_options.footnotes = footnotes;
                    }
                    if let Some(sectionize) = patch.sectionize {
                        self.render_options.sectionize = sectionize;
                    }
                    if let Some(edition_containers) = patch.edition_containers {
                        self.render_options.edition_containers = edition_containers;
                    }
                    if let Some(hard_line_breaks) = patch.hard_line_breaks {
                        self.render_options.hard_line_breaks = hard_line_breaks;
                    }
                    if let Some(dialect) = patch.dialect {
                        self.render_options.dialect = dialect;
                    }
                }
                if let Some(lint_patch) = settings.lint {
                    if let Some(profile) = lint_patch.profile {
                        self.lint_options.profile = profile;
                    }
                    if let Some(rules) = lint_patch.rules {
                        self.lint_options.rules.extend(rules);
                    }
                    if let Some(include_diag) = lint_patch.include_render_diagnostics {
                        self.lint_options.include_render_diagnostics = include_diag;
                    }
                    if let Some(check_fences) = lint_patch.check_fences {
                        self.lint_options.check_fences = check_fences;
                    }
                    if let Some(patterns) = lint_patch.custom_secret_patterns {
                        self.lint_options.custom_secret_patterns = patterns;
                    }
                }
            }
            Err(error) => {
                eprintln!("sorane-lsp: ignoring invalid client settings: {error}");
            }
        }
    }
}

fn is_config_or_data_uri(
    uri: &str,
    vars_paths: &[PathBuf],
    include_dir: Option<&std::path::Path>,
) -> bool {
    if uri.ends_with("/sorane-mark.toml")
        || uri.ends_with("/.sorane-mark.toml")
        || uri.ends_with("\\sorane-mark.toml")
        || uri.ends_with("\\.sorane-mark.toml")
    {
        return true;
    }
    let Some(path) = super::workspace::uri_to_path(uri) else {
        return false;
    };
    let norm = super::workspace::normalize_lexical(&path);
    if vars_paths.iter().any(|vp| vp == &norm) {
        return true;
    }
    if let Some(inc_dir) = include_dir
        && norm.starts_with(inc_dir)
    {
        return true;
    }
    false
}

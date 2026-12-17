// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::PathBuf,
    process::ExitCode,
    sync::LazyLock,
};

use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::VecDeque;

use sorane_mark::{
    Audience, DocumentAnalysis, LinkKind, LintError, LintIssue, LintOptions, LintSeverity,
    RenderOptions, RuleLevel, analyze, extract_policies_from_fences, lint, parse_policy_refs_fence,
};

use super::{
    actions,
    fences::{fence_completions, fence_hover},
    helpers::*,
    navigation, symbols,
    utf16::{Position, Range, Utf16Index},
    workspace::{
        WorkspaceDoc, WorkspaceIndex, doc_title, relative_path_between, target_has_fragment,
        uri_to_path,
    },
};

static BYTE_OFFSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bbyte (\d+)\b").expect("byte offset pattern"));

#[derive(Default, Clone)]
pub(crate) struct StartupConfig {
    pub(crate) allow_workspace_config: bool,
    pub(crate) profile: Option<String>,
    pub(crate) cli_options: Option<RenderOptions>,
    pub(crate) cli_targets: Vec<String>,
    pub(crate) cli_vars_files: Vec<PathBuf>,
    pub(crate) has_cli_include_dir: bool,
    pub(crate) has_cli_lint_config: bool,
}

pub(crate) struct Server {
    render_options: RenderOptions,
    lint_options: LintOptions,
    startup: StartupConfig,
    documents: HashMap<String, String>,
    workspace: WorkspaceIndex,
    shutting_down: bool,
    pub(crate) exit_code: Option<ExitCode>,
}

impl Server {
    #[allow(dead_code)]
    pub(crate) fn new(render_options: RenderOptions, lint_options: LintOptions) -> Self {
        Self::new_with_startup(render_options, lint_options, StartupConfig::default())
    }

    pub(crate) fn new_with_startup(
        render_options: RenderOptions,
        lint_options: LintOptions,
        startup: StartupConfig,
    ) -> Self {
        Self {
            render_options,
            lint_options,
            startup,
            documents: HashMap::new(),
            workspace: WorkspaceIndex::new(),
            shutting_down: false,
            exit_code: None,
        }
    }

    fn load_workspace_config(&mut self, root: &std::path::Path) {
        let base_cfg = match crate::project_config::load_project_config(None, false, root) {
            Ok(Some(cfg)) => cfg,
            Ok(None) => {
                if let Some(ref profile) = self.startup.profile {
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
        let loaded = match base_cfg.apply_profile(self.startup.profile.as_deref()) {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!("sorane-lsp: warning: failed to resolve profile: {err}");
                return;
            }
        };
        let mut options = match self.startup.cli_options.clone() {
            Some(cli) => cli,
            None => loaded.config.options.clone().unwrap_or_default(),
        };
        if !self.startup.cli_targets.is_empty() {
            options.targets = self.startup.cli_targets.clone();
        }
        let cli_opts_vars = self
            .startup
            .cli_options
            .as_ref()
            .map(|_| std::mem::take(&mut options.vars));
        for raw_path in &loaded.config.vars_files {
            match loaded.resolve_confined_path(raw_path) {
                Ok(vars_path) => {
                    if let Err(err) =
                        crate::project_config::load_vars_file(&vars_path, &mut options.vars)
                    {
                        eprintln!(
                            "sorane-lsp: warning: failed to load vars file {}: {err}",
                            vars_path.display()
                        );
                    }
                }
                Err(err) => {
                    eprintln!("sorane-lsp: warning: invalid vars path '{raw_path}': {err}");
                }
            }
        }
        if let Some(cli_vars) = cli_opts_vars {
            options.vars.extend(cli_vars);
        }
        for vars_path in &self.startup.cli_vars_files {
            if let Err(err) = crate::project_config::load_vars_file(vars_path, &mut options.vars) {
                eprintln!(
                    "sorane-lsp: warning: failed to load CLI vars file {}: {err}",
                    vars_path.display()
                );
            }
        }
        if self.startup.has_cli_include_dir {
            for (k, v) in std::mem::take(&mut self.render_options.includes) {
                options.includes.insert(k, v);
            }
        } else if let Some(ref raw_dir) = loaded.config.include_dir {
            match loaded.resolve_confined_path(raw_dir) {
                Ok(dir) if dir.is_dir() => {
                    if let Err(err) = crate::project_config::load_includes_from_dir(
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
                    self.load_workspace_config(&roots[0]);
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
                        "codeActionProvider": {
                            "codeActionKinds": ["quickfix"]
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
            glossary: Option<BTreeMap<String, sorane_mark::GlossaryTerm>>,
            note_links: Option<BTreeMap<String, sorane_mark::NoteLink>>,
            image_links: Option<BTreeMap<String, String>>,
            highlight_code: Option<bool>,
            targets: Option<Vec<String>>,
            preserve_speaker_notes: Option<bool>,
            vars: Option<BTreeMap<String, Value>>,
            includes: Option<BTreeMap<String, String>>,
        }
        #[derive(Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct LintOptionsPatch {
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
                }
                if let Some(lint_patch) = settings.lint {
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

    fn publish_diagnostics(&self, uri: &str, text: &str) -> Value {
        let cached = self.workspace.get(uri).filter(|d| d.text == text);
        let index = cached
            .map(WorkspaceDoc::utf16_index)
            .unwrap_or_else(|| Utf16Index::new(text));
        let mut lint_result = lint(text, &self.render_options, &self.lint_options);
        if let Ok(ref mut report) = lint_result
            && self.workspace.len() >= 2
            && let Some(doc) = cached
        {
            let dup_sev = effective_rule_severity(
                &self.lint_options,
                "duplicate-policy-id",
                LintSeverity::Error,
            );
            let has_local_dups = doc.policy_ids.len() < doc.policies.len();

            report.issues.retain(|issue| {
                if issue.rule == "render-diagnostic"
                    && let Some((_, rest)) = issue
                        .message
                        .rsplit_once("unresolved cross-reference @policy:")
                    && self.workspace.has_policy(rest.trim())
                {
                    return false;
                }
                if issue.rule == "unresolved-policy-ref" {
                    return false;
                }
                if issue.rule == "duplicate-policy-id" && dup_sev.is_some() && has_local_dups {
                    return false;
                }
                if issue.rule == "unresolved-include"
                    && doc.include_refs.iter().any(|(inc_path, s, e)| {
                        *s >= issue.start
                            && *e <= issue.end
                            && (has_host_include(&self.render_options, inc_path)
                                || self
                                    .workspace
                                    .resolve_include_rel(&doc.rel_path, inc_path)
                                    .is_some())
                    })
                {
                    return false;
                }
                true
            });

            let mut added = false;
            if let Some(severity) = dup_sev
                && !doc.policies.is_empty()
            {
                let mut first_local = has_local_dups.then(std::collections::HashMap::new);
                for (item, span) in &doc.policies {
                    if let Some((first_doc, _, first_span)) =
                        self.workspace.first_policy_def(&item.id)
                        && first_doc.uri != doc.uri
                    {
                        report.issues.push(LintIssue {
                            rule: "duplicate-policy-id".to_owned(),
                            severity,
                            start: span.start,
                            end: span.end,
                            line: span.line,
                            column: span.column,
                            message: format!(
                                "duplicate policy id {:?} (first defined in {:?} at line {})",
                                item.id, first_doc.rel_path, first_span.line
                            ),
                        });
                        added = true;
                    } else if let Some(ref mut seen_local) = first_local {
                        if let Some(&first_line) = seen_local.get(item.id.as_str()) {
                            report.issues.push(LintIssue {
                                rule: "duplicate-policy-id".to_owned(),
                                severity,
                                start: span.start,
                                end: span.end,
                                line: span.line,
                                column: span.column,
                                message: format!(
                                    "duplicate policy id {:?} (first defined at line {first_line})",
                                    item.id
                                ),
                            });
                            added = true;
                        } else {
                            seen_local.insert(item.id.as_str(), span.line);
                        }
                    }
                }
            }

            let broken_rel_sev = effective_rule_severity(
                &self.lint_options,
                "broken-relative-link",
                LintSeverity::Error,
            );
            let broken_frag_sev = effective_rule_severity(
                &self.lint_options,
                "broken-fragment-link",
                LintSeverity::Error,
            );
            let ref_sev = effective_rule_severity(
                &self.lint_options,
                "unresolved-policy-ref",
                LintSeverity::Error,
            );
            if let Some(ref analysis) = doc.analysis {
                if let Some(severity) = ref_sev {
                    for fence in &analysis.fences {
                        if fence.language == "policy-refs"
                            && let Ok(ref_ids) = parse_policy_refs_fence(&fence.source)
                        {
                            for id in ref_ids {
                                if !self.workspace.has_policy(&id) {
                                    report.issues.push(LintIssue {
                                        rule: "unresolved-policy-ref".to_owned(),
                                        severity,
                                        start: fence.span.start,
                                        end: fence.span.end,
                                        line: fence.span.line,
                                        column: fence.span.column,
                                        message: format!(
                                            "unresolved policy reference {id:?} in policy-refs fence"
                                        ),
                                    });
                                    added = true;
                                }
                            }
                        }
                    }
                    for link in &analysis.links {
                        if link.kind == LinkKind::CrossRef
                            && let Some(id) = link.target.strip_prefix("policy:")
                            && !self.workspace.has_policy(id)
                        {
                            report.issues.push(LintIssue {
                                rule: "unresolved-policy-ref".to_owned(),
                                severity,
                                start: link.span.start,
                                end: link.span.end,
                                line: link.span.line,
                                column: link.span.column,
                                message: format!("unresolved inline policy reference @policy:{id}"),
                            });
                            added = true;
                        }
                    }
                }

                if broken_rel_sev.is_some() || broken_frag_sev.is_some() {
                    for link in &analysis.links {
                        let target = link.target.trim();
                        if target.is_empty() {
                            continue;
                        }
                        match link.kind {
                            LinkKind::Markdown => {
                                if target.starts_with('#') || has_uri_scheme(target) {
                                    continue;
                                }
                                let (path_part, frag_part) = split_md_link_target(target);
                                if path_part.is_empty()
                                    || path_part.starts_with('/')
                                    || !is_markdown_path(path_part)
                                {
                                    continue;
                                }
                                let (resolved, _) = self
                                    .workspace
                                    .resolve_markdown_link_rel(&doc.rel_path, path_part);
                                if let Some(target_doc) = resolved {
                                    if let Some(frag) = frag_part
                                        && let Some(severity) = broken_frag_sev
                                        && !target_has_fragment(target_doc, frag, false)
                                    {
                                        report.issues.push(LintIssue {
                                            rule: "broken-fragment-link".to_owned(),
                                            severity,
                                            start: link.span.start,
                                            end: link.span.end,
                                            line: link.span.line,
                                            column: link.span.column,
                                            message: format!(
                                                "fragment target \"#{frag}\" does not exist in {:?}",
                                                target_doc.rel_path
                                            ),
                                        });
                                        added = true;
                                    }
                                } else if let Some(severity) = broken_rel_sev {
                                    report.issues.push(LintIssue {
                                        rule: "broken-relative-link".to_owned(),
                                        severity,
                                        start: link.span.start,
                                        end: link.span.end,
                                        line: link.span.line,
                                        column: link.span.column,
                                        message: format!(
                                            "relative link target {:?} does not exist in workspace",
                                            link.target
                                        ),
                                    });
                                    added = true;
                                }
                            }
                            LinkKind::WikiNote => {
                                let (note_part, frag_part) =
                                    link.target
                                        .split_once('#')
                                        .map_or((target, None), |(n, f)| {
                                            let frag = f.trim();
                                            (n.trim(), (!frag.is_empty()).then_some(frag))
                                        });
                                if note_part.is_empty() {
                                    continue;
                                }
                                let note_lower = note_part.to_lowercase();
                                let note_key_no_ext = note_lower
                                    .strip_suffix(".markdown")
                                    .or_else(|| note_lower.strip_suffix(".md"))
                                    .unwrap_or(&note_lower);
                                if self.render_options.note_links.contains_key(&note_lower)
                                    || self.render_options.note_links.contains_key(note_key_no_ext)
                                    || self.render_options.note_links.contains_key(note_part)
                                {
                                    continue;
                                }
                                if let Some(target_doc) =
                                    self.workspace.resolve_wikilink_for_lint(note_part)
                                {
                                    if let Some(frag) = frag_part
                                        && let Some(severity) = broken_frag_sev
                                        && !target_has_fragment(target_doc, frag, true)
                                    {
                                        report.issues.push(LintIssue {
                                            rule: "broken-fragment-link".to_owned(),
                                            severity,
                                            start: link.span.start,
                                            end: link.span.end,
                                            line: link.span.line,
                                            column: link.span.column,
                                            message: format!(
                                                "fragment target \"#{frag}\" does not exist in [[{note_part}]]"
                                            ),
                                        });
                                        added = true;
                                    }
                                } else if let Some(severity) = broken_rel_sev {
                                    report.issues.push(LintIssue {
                                        rule: "broken-relative-link".to_owned(),
                                        severity,
                                        start: link.span.start,
                                        end: link.span.end,
                                        line: link.span.line,
                                        column: link.span.column,
                                        message: format!(
                                            "wiki note target [[{note_part}]] does not exist in workspace"
                                        ),
                                    });
                                    added = true;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }

            if let Some(severity) =
                effective_rule_severity(&self.lint_options, "circular-include", LintSeverity::Error)
            {
                for (inc_path, s, e) in &doc.include_refs {
                    if has_host_include(&self.render_options, inc_path) {
                        continue;
                    }
                    if let Some(target_doc) =
                        self.workspace.resolve_include_rel(&doc.rel_path, inc_path)
                        && has_circular_include_to(
                            &self.workspace,
                            &self.render_options,
                            target_doc,
                            &doc.uri,
                        )
                    {
                        let span_pos = index.span_to_range(*s, *e);
                        report.issues.push(LintIssue {
                            rule: "circular-include".to_owned(),
                            severity,
                            start: *s,
                            end: *e,
                            line: span_pos.start.line as usize + 1,
                            column: span_pos.start.character as usize + 1,
                            message: format!("circular include detected involving {inc_path:?}"),
                        });
                        added = true;
                    }
                }
            }

            if added {
                report.issues.sort_by(|a, b| {
                    a.start
                        .cmp(&b.start)
                        .then_with(|| a.end.cmp(&b.end))
                        .then_with(|| a.rule.cmp(&b.rule))
                        .then_with(|| a.message.cmp(&b.message))
                });
            }
        }
        let diagnostics: Vec<Value> = match lint_result {
            Ok(report) => report
                .issues
                .into_iter()
                .map(|issue| {
                    let severity = match issue.severity {
                        LintSeverity::Error => 1,
                        LintSeverity::Warning => 2,
                        LintSeverity::Info => 3,
                    };
                    json!({
                        "range": index.diagnostic_range(issue.start, issue.end),
                        "severity": severity,
                        "source": "soraneMark",
                        "code": issue.rule,
                        "message": issue.message
                    })
                })
                .collect(),
            Err(LintError::Metadata(error)) => {
                let offset = BYTE_OFFSET
                    .captures(&error.message)
                    .and_then(|caps| caps[1].parse::<usize>().ok())
                    .unwrap_or(0);
                vec![json!({
                    "range": index.diagnostic_range(offset, offset),
                    "severity": 1,
                    "source": "soraneMark",
                    "code": "metadata-error",
                    "message": error.to_string()
                })]
            }
            Err(LintError::InvalidPattern { message, .. }) => vec![json!({
                "range": index.diagnostic_range(0, 0),
                "severity": 1,
                "source": "soraneMark",
                "code": "invalid-pattern",
                "message": message
            })],
        };
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": diagnostics
            }
        })
    }

    fn completions(&self, uri: &str, text: &str, position: Position) -> Vec<Value> {
        let cached = self.workspace.get(uri).filter(|d| d.text == text);
        let index = cached
            .map(WorkspaceDoc::utf16_index)
            .unwrap_or_else(|| Utf16Index::new(text));
        let cursor = index.position_to_byte(position);
        let line_start = text[..cursor].rfind(['\r', '\n']).map_or(0, |pos| pos + 1);
        let prefix = &text[line_start..cursor];
        if let Some(items) = fence_completions(text, cursor) {
            return items;
        }
        let owned_analysis;
        let analysis = if let Some(doc) = cached {
            doc.analysis.as_ref()
        } else {
            owned_analysis = analyze(text, &self.render_options).ok();
            owned_analysis.as_ref()
        };

        if let Some(partial) = target_directive_completion_context(prefix) {
            let mut targets = BTreeSet::new();
            for t in &self.render_options.targets {
                let norm = t.trim().to_ascii_lowercase();
                if !norm.is_empty() {
                    targets.insert(norm);
                }
            }
            if let Some(analysis) = analysis
                && let Some(meta) = analysis.metadata.as_ref()
                && let Some(val) = meta.values.get("targets")
            {
                match val {
                    Value::Array(arr) => {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                let norm = s.trim().to_ascii_lowercase();
                                if !norm.is_empty() {
                                    targets.insert(norm);
                                }
                            }
                        }
                    }
                    Value::String(s) => {
                        for part in s.split(',') {
                            let norm = part.trim().to_ascii_lowercase();
                            if !norm.is_empty() {
                                targets.insert(norm);
                            }
                        }
                    }
                    _ => {}
                }
            }
            if cached.is_none() {
                extract_target_tokens_from_source(text, &mut targets);
            }
            for doc in self.workspace.docs() {
                targets.extend(doc.targets.iter().cloned());
            }
            for preset in [
                "doc", "slides", "summary", "full", "rag", "internal", "external", "web", "print",
            ] {
                targets.insert(preset.to_owned());
            }
            let partial_lower = partial.to_ascii_lowercase();
            return targets
                .into_iter()
                .filter(|t| t.starts_with(&partial_lower))
                .map(|t| {
                    json!({
                        "label": t,
                        "kind": 12,
                        "detail": "publication target"
                    })
                })
                .collect();
        }

        if let Some(partial) = include_completion_context(prefix) {
            let current_dir = self
                .workspace
                .get(uri)
                .and_then(|d| d.path.as_ref())
                .and_then(|p| p.parent().map(PathBuf::from))
                .or_else(|| uri_to_path(uri).and_then(|p| p.parent().map(PathBuf::from)));
            let mut seen = HashSet::new();
            let mut items = Vec::new();
            for doc in self.workspace.docs() {
                if doc.uri == uri {
                    continue;
                }
                let rel = match (&current_dir, &doc.path) {
                    (Some(from_dir), Some(to_file)) => relative_path_between(from_dir, to_file),
                    _ => doc.rel_path.clone(),
                };
                if !rel.starts_with(partial) || !seen.insert(rel.clone()) {
                    continue;
                }
                let mut item = json!({
                    "label": rel,
                    "kind": 17,
                    "detail": doc.rel_path
                });
                if let Some(title) = doc_title(doc) {
                    item["documentation"] = json!(title);
                }
                items.push(item);
            }
            for key in self.render_options.includes.keys() {
                if !partial.starts_with("./") && key.starts_with("./") {
                    continue;
                }
                if !key.starts_with(partial) || !seen.insert(key.clone()) {
                    continue;
                }
                items.push(json!({
                    "label": key,
                    "kind": 17,
                    "detail": "host include"
                }));
            }
            return items;
        }

        if let Some(partial) = directive_name_completion_context(prefix) {
            let partial_lower = partial.to_ascii_lowercase();
            const DIRECTIVES: &[(&str, &str)] = &[
                ("tabs", "CSS-only tab container (contains :::tab)"),
                ("tab", "Tab panel inside :::tabs"),
                ("steps", "Step-by-step numbered guide"),
                ("columns", "Multi-column grid (2..4, ratio=, align=)"),
                ("column", "Explicit column container inside :::columns"),
                ("columnbreak", "Divider between columns inside :::columns"),
                ("cards", "Responsive card grid (2..4, cols=)"),
                ("card", "Card panel with optional title inside :::cards"),
                ("lead", "Lead hero / intro typography container"),
                ("center", "Centered block container"),
                ("align", "Aligned block container (left | center | right)"),
                ("details", "Collapsible <details> disclosure container"),
                ("tip", "Tip callout container"),
                ("note", "Note callout container"),
                ("info", "Info callout container"),
                ("warning", "Warning callout container"),
                ("caution", "Caution callout container"),
                ("danger", "Danger callout container"),
                ("only", "Include block only for listed targets"),
                ("exclude", "Exclude block for listed targets"),
                ("slide-only", "Include block only for slides/pptx targets"),
                ("summary-only", "Include block only for summary target"),
                ("rag-only", "Include block only for rag target"),
                (
                    "handout",
                    "Keep in handout/doc editions, omit in slides-only",
                ),
                ("doc-only", "Keep in doc editions, omit in slides-only"),
                (
                    "notes",
                    "Speaker notes container (preserved via preserve_speaker_notes)",
                ),
                (
                    "speaker-notes",
                    "Alias for :::notes speaker notes container",
                ),
                ("internal-only", "Include only in internal audience edition"),
                (
                    "redacted",
                    "Mask with [REDACTED] in external audience edition",
                ),
                (
                    "instructor-only",
                    "Include only in instructor manual profile",
                ),
                (
                    "answer",
                    "Replace with [ 解答欄 ] in student manual profile",
                ),
                ("include", "Inline another Markdown file cleanly"),
                ("toc", "Insert generated table of contents"),
                ("bibliography", "Place resolved bibliography at this point"),
            ];
            return DIRECTIVES
                .iter()
                .filter(|&&(name, _)| name.starts_with(&partial_lower))
                .map(|&(name, detail)| {
                    json!({
                        "label": name,
                        "kind": 14,
                        "detail": detail,
                        "insertText": name
                    })
                })
                .collect();
        }

        if is_policy_refs_body_context(text, cursor) {
            let mut seen = HashSet::new();
            let mut items = Vec::new();
            for (doc, policy, _) in self.workspace.all_policies() {
                if seen.insert(policy.id.clone()) {
                    items.push(json!({
                        "label": policy.id,
                        "kind": 18,
                        "detail": format!("{} ({})", policy.title, doc.rel_path),
                        "documentation": {
                            "kind": "markdown",
                            "value": format_policy_hover(policy, Some(&doc.rel_path))
                        }
                    }));
                }
            }
            if let Some(doc) = cached {
                for (policy, _) in &doc.policies {
                    if seen.insert(policy.id.clone()) {
                        items.push(json!({
                            "label": policy.id,
                            "kind": 18,
                            "detail": policy.title,
                            "documentation": {
                                "kind": "markdown",
                                "value": format_policy_hover(policy, None)
                            }
                        }));
                    }
                }
            } else if let Some(analysis) = analysis {
                for (policy, _) in extract_policies_from_fences(&analysis.fences) {
                    if seen.insert(policy.id.clone()) {
                        items.push(json!({
                            "label": policy.id,
                            "kind": 18,
                            "detail": policy.title,
                            "documentation": {
                                "kind": "markdown",
                                "value": format_policy_hover(&policy, None)
                            }
                        }));
                    }
                }
            }
            return items;
        }

        if is_unclosed_prefix(prefix, "[[term:", &["]]", "|"]) {
            return self
                .render_options
                .glossary
                .iter()
                .map(|(id, term)| {
                    let mut item = json!({
                        "label": id,
                        "kind": 21,
                        "detail": term.title
                    });
                    if let Some(desc) = &term.description {
                        item["documentation"] = json!(desc);
                    }
                    item
                })
                .collect();
        }

        if is_unclosed_prefix(prefix, "](#", &[")", " ", "\t"])
            || is_unclosed_prefix(prefix, "[[#", &["]]", "|"])
        {
            let mut items = Vec::new();
            if let Some(analysis) = analysis {
                collect_anchor_completions(analysis, None, &mut items);
            }
            return items;
        }

        if let Some(wiki_pos) = prefix.rfind("[[") {
            let tail = &prefix[wiki_pos + 2..];
            if !tail.contains("]]") && !tail.contains('|') {
                if let Some((raw_note, _)) = tail.split_once('#') {
                    let note = raw_note.trim();
                    let mut items = Vec::new();
                    if let Some(target_doc) = self.workspace.resolve_wikilink(uri, note)
                        && let Some(target_analysis) = &target_doc.analysis
                    {
                        collect_anchor_completions(
                            target_analysis,
                            Some(&target_doc.rel_path),
                            &mut items,
                        );
                    }
                    if let Some(note_link) = self.render_options.note_links.get(note) {
                        for (heading, id) in &note_link.headings {
                            items.push(json!({
                                "label": id,
                                "kind": 18,
                                "detail": format!("{}: {}", note_link.href, heading)
                            }));
                        }
                    }
                    return items;
                }

                let mut items = Vec::new();
                let mut seen = HashSet::new();
                for (key, note) in &self.render_options.note_links {
                    seen.insert(key.clone());
                    items.push(json!({
                        "label": key,
                        "kind": 17,
                        "detail": note.href
                    }));
                }
                for doc in self.workspace.docs() {
                    if doc.uri == uri || !seen.insert(doc.rel_stem.clone()) {
                        continue;
                    }
                    let mut item = json!({
                        "label": doc.rel_stem,
                        "kind": 17,
                        "detail": doc.rel_path
                    });
                    if let Some(title) = doc_title(doc) {
                        item["documentation"] = json!(title);
                    }
                    items.push(item);
                }
                return items;
            }
        }

        if let Some(var_start) = prefix.rfind("{{")
            && !prefix[var_start + 2..].contains("}}")
        {
            let typed = &prefix[var_start + 2..];
            let include_short = !typed.trim_start().starts_with("vars.");
            let mut items = Vec::new();
            if let Some(vars) = self.merged_vars(analysis) {
                let mut pairs = Vec::new();
                flatten_vars(&vars, String::new(), &mut pairs);
                for (path, val) in pairs {
                    items.push(json!({
                        "label": format!("vars.{path}"),
                        "kind": 6,
                        "detail": val
                    }));
                    if include_short {
                        items.push(json!({
                            "label": path,
                            "kind": 6,
                            "detail": val
                        }));
                    }
                }
            }
            return items;
        }

        if is_citation_context(prefix) {
            let keys = self.collect_citation_keys(analysis);
            return keys
                .into_iter()
                .map(|(key, detail)| {
                    json!({
                        "label": key,
                        "kind": 18,
                        "detail": detail
                    })
                })
                .collect();
        }

        if is_crossref_context(prefix) {
            let mut items = Vec::new();
            if let Some(analysis) = analysis {
                for label in &analysis.labels {
                    if label.id.starts_with("fig:")
                        || label.id.starts_with("tbl:")
                        || label.id.starts_with("eq:")
                        || label.id.starts_with("sec:")
                    {
                        items.push(json!({
                            "label": label.id,
                            "kind": 18,
                            "detail": format!("line {}", label.span.line)
                        }));
                    }
                }
            }
            let mut seen_policies = HashSet::new();
            for (doc, policy, _) in self.workspace.all_policies() {
                if seen_policies.insert(policy.id.clone()) {
                    items.push(json!({
                        "label": format!("policy:{}", policy.id),
                        "kind": 18,
                        "detail": format!("{} ({})", policy.title, doc.rel_path),
                        "documentation": {
                            "kind": "markdown",
                            "value": format_policy_hover(policy, Some(&doc.rel_path))
                        }
                    }));
                }
            }
            if let Some(doc) = cached {
                for (policy, _) in &doc.policies {
                    if seen_policies.insert(policy.id.clone()) {
                        items.push(json!({
                            "label": format!("policy:{}", policy.id),
                            "kind": 18,
                            "detail": policy.title,
                            "documentation": {
                                "kind": "markdown",
                                "value": format_policy_hover(policy, None)
                            }
                        }));
                    }
                }
            } else if let Some(analysis) = analysis {
                for (policy, _) in extract_policies_from_fences(&analysis.fences) {
                    if seen_policies.insert(policy.id.clone()) {
                        items.push(json!({
                            "label": format!("policy:{}", policy.id),
                            "kind": 18,
                            "detail": policy.title,
                            "documentation": {
                                "kind": "markdown",
                                "value": format_policy_hover(&policy, None)
                            }
                        }));
                    }
                }
            }
            return items;
        }

        if is_unclosed_prefix(prefix, "](", &[")", " ", "\t"])
            && let Some(link_open) = prefix.rfind("](")
        {
            let tail = &prefix[link_open + 2..];
            if let Some((raw_path, _)) = tail.split_once('#') {
                let mut items = Vec::new();
                if let Some(target_doc) = self.workspace.resolve_relative_link(uri, raw_path)
                    && let Some(target_analysis) = &target_doc.analysis
                {
                    collect_anchor_completions(
                        target_analysis,
                        Some(&target_doc.rel_path),
                        &mut items,
                    );
                }
                return items;
            }
            if !tail.contains("://") && !tail.starts_with("mailto:") {
                let current_dir = self
                    .workspace
                    .get(uri)
                    .and_then(|d| d.path.as_ref())
                    .and_then(|p| p.parent().map(PathBuf::from))
                    .or_else(|| uri_to_path(uri).and_then(|p| p.parent().map(PathBuf::from)));
                let mut items = Vec::new();
                for doc in self.workspace.docs() {
                    if doc.uri == uri {
                        continue;
                    }
                    let rel = match (&current_dir, &doc.path) {
                        (Some(from_dir), Some(to_file)) => relative_path_between(from_dir, to_file),
                        _ => doc.rel_path.clone(),
                    };
                    let mut item = json!({
                        "label": rel,
                        "kind": 17,
                        "detail": doc.rel_path
                    });
                    if let Some(title) = doc_title(doc) {
                        item["documentation"] = json!(title);
                    }
                    items.push(item);
                }
                return items;
            }
        }

        Vec::new()
    }

    fn definition(&self, uri: &str, text: &str, position: Position) -> Option<Value> {
        let cached = self.workspace.get(uri).filter(|d| d.text == text);
        let index = cached
            .map(WorkspaceDoc::utf16_index)
            .unwrap_or_else(|| Utf16Index::new(text));
        let cursor = index.position_to_byte(position);
        let owned_analysis;
        let analysis = if let Some(doc) = cached {
            doc.analysis.as_ref()
        } else {
            owned_analysis = analyze(text, &self.render_options).ok();
            owned_analysis.as_ref()
        };

        if let Some(analysis) = analysis
            && let Some(link) = analysis
                .links
                .iter()
                .find(|l| span_contains(&l.span, cursor))
        {
            match link.kind {
                LinkKind::Markdown => {
                    if let Some(frag) = link.target.strip_prefix('#') {
                        if frag.is_empty() {
                            return None;
                        }
                        let target_span = find_anchor_span(analysis, frag)?;
                        return Some(json!({
                            "uri": uri,
                            "range": index.span_to_range(target_span.start, target_span.end)
                        }));
                    }
                    let target_doc = self.workspace.resolve_relative_link(uri, &link.target)?;
                    let frag = link
                        .target
                        .split_once('#')
                        .map(|(_, f)| f)
                        .filter(|f| !f.is_empty());
                    return Some(doc_target_location(target_doc, frag));
                }
                LinkKind::WikiHeading => {
                    let target_span = analysis
                        .headings
                        .iter()
                        .find(|h| h.id == link.target || h.text.eq_ignore_ascii_case(&link.target))
                        .map(|h| h.span.clone())?;
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(target_span.start, target_span.end)
                    }));
                }
                LinkKind::WikiNote => {
                    let (note_part, frag) = link
                        .target
                        .split_once('#')
                        .map_or((link.target.as_str(), None), |(n, f)| {
                            (n, (!f.is_empty()).then_some(f))
                        });
                    let target_doc = self.workspace.resolve_wikilink(uri, note_part)?;
                    return Some(doc_target_location(target_doc, frag));
                }
                LinkKind::CrossRef => {
                    if let Some(policy_id) = link.target.strip_prefix("policy:") {
                        if let Some((target_doc, _, span)) = self.workspace.find_policy(policy_id) {
                            return Some(json!({
                                "uri": target_doc.uri,
                                "range": target_doc.utf16_index().span_to_range(span.start, span.end)
                            }));
                        }
                        let span = if let Some(doc) = cached {
                            doc.policy_ids
                                .contains(policy_id)
                                .then(|| doc.policies.iter().find(|(item, _)| item.id == policy_id))
                                .flatten()?
                                .1
                                .clone()
                        } else {
                            extract_policies_from_fences(&analysis.fences)
                                .into_iter()
                                .find(|(item, _)| item.id == policy_id)?
                                .1
                        };
                        return Some(json!({
                            "uri": uri,
                            "range": index.span_to_range(span.start, span.end)
                        }));
                    }
                    let target_span = find_anchor_span(analysis, &link.target)?;
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(target_span.start, target_span.end)
                    }));
                }
                LinkKind::MystRef => {
                    let target_span = find_anchor_span(analysis, &link.target)?;
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(target_span.start, target_span.end)
                    }));
                }
                _ => return None,
            }
        }

        if let Some((ref_id, _, _)) = policy_ref_id_at(text, cursor) {
            if let Some((target_doc, _, span)) = self.workspace.find_policy(&ref_id) {
                return Some(json!({
                    "uri": target_doc.uri,
                    "range": target_doc.utf16_index().span_to_range(span.start, span.end)
                }));
            }
            if let Some(doc) = cached {
                if let Some((_, span)) = doc
                    .policy_ids
                    .contains(&ref_id)
                    .then(|| doc.policies.iter().find(|(item, _)| item.id == ref_id))
                    .flatten()
                {
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(span.start, span.end)
                    }));
                }
            } else if let Some(analysis) = analysis
                && let Some((_, span)) = extract_policies_from_fences(&analysis.fences)
                    .into_iter()
                    .find(|(item, _)| item.id == ref_id)
            {
                return Some(json!({
                    "uri": uri,
                    "range": index.span_to_range(span.start, span.end)
                }));
            }
        }

        if let Some((inc_path, _, _)) = include_target_at(text, cursor)
            && let Some(target_doc) = self.workspace.resolve_include(uri, &inc_path)
        {
            return Some(doc_target_location(target_doc, None));
        }

        if let Some(analysis) = analysis {
            for footnote in &analysis.footnotes {
                if footnote
                    .references
                    .iter()
                    .any(|span| span_contains(span, cursor))
                    && let Some(def) = footnote.defined.first()
                {
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(def.start, def.end)
                    }));
                }
            }

            if let Some((_, key, _)) = placeholder_at(text, cursor)
                && let Some(vars) = analysis
                    .metadata
                    .as_ref()
                    .and_then(|m| m.values.get("vars"))
                && lookup_var(vars, key).is_some()
            {
                let (start, end) = find_var_definition_span(text, key);
                return Some(json!({
                    "uri": uri,
                    "range": index.span_to_range(start, end)
                }));
            }
        }

        None
    }

    fn hover(&self, uri: &str, text: &str, position: Position) -> Option<Value> {
        let cached = self.workspace.get(uri).filter(|d| d.text == text);
        let index = cached
            .map(WorkspaceDoc::utf16_index)
            .unwrap_or_else(|| Utf16Index::new(text));
        let cursor = index.position_to_byte(position);
        let owned_analysis;
        let analysis = if let Some(doc) = cached {
            doc.analysis.as_ref()
        } else {
            owned_analysis = analyze(text, &self.render_options).ok();
            owned_analysis.as_ref()
        };

        if let Some(analysis) = analysis
            && let Some(link) = analysis
                .links
                .iter()
                .find(|l| span_contains(&l.span, cursor))
        {
            let range = index.span_to_range(link.span.start, link.span.end);
            let value = match link.kind {
                LinkKind::Term => match self.render_options.glossary.get(&link.target) {
                    Some(term) => {
                        let mut md = format!("**{}**", term.title);
                        if let Some(desc) = &term.description {
                            md.push_str(&format!("\n\n{desc}"));
                        }
                        md.push_str(&format!("\n\nLink: `{}`", term.href));
                        md
                    }
                    None => format!("Unknown glossary term: `{}`", link.target),
                },
                LinkKind::Markdown => {
                    if let Some(frag) = link.target.strip_prefix('#') {
                        if frag.is_empty() {
                            return None;
                        }
                        describe_anchor(analysis, frag)?
                    } else {
                        let target_doc = self.workspace.resolve_relative_link(uri, &link.target)?;
                        let frag = link
                            .target
                            .split_once('#')
                            .map(|(_, f)| f)
                            .filter(|f| !f.is_empty());
                        describe_workspace_target(target_doc, frag)
                    }
                }
                LinkKind::WikiHeading => analysis
                    .headings
                    .iter()
                    .find(|h| h.id == link.target || h.text.eq_ignore_ascii_case(&link.target))
                    .map(|h| {
                        format!(
                            "**Heading (h{})**: {} (`#{}`)\n\nLine {}",
                            h.level, h.text, h.id, h.span.line
                        )
                    })?,
                LinkKind::WikiNote => {
                    let (note_part, frag) = link
                        .target
                        .split_once('#')
                        .map_or((link.target.as_str(), None), |(n, f)| {
                            (n, (!f.is_empty()).then_some(f))
                        });
                    let target_doc = self.workspace.resolve_wikilink(uri, note_part)?;
                    describe_workspace_target(target_doc, frag)
                }
                LinkKind::CrossRef => {
                    if let Some(policy_id) = link.target.strip_prefix("policy:") {
                        if let Some((target_doc, item, _)) = self.workspace.find_policy(policy_id) {
                            format_policy_hover(item, Some(&target_doc.rel_path))
                        } else if let Some(doc) = cached {
                            let (item, _) = doc
                                .policy_ids
                                .contains(policy_id)
                                .then(|| doc.policies.iter().find(|(item, _)| item.id == policy_id))
                                .flatten()?;
                            format_policy_hover(item, None)
                        } else {
                            let (item, _) = extract_policies_from_fences(&analysis.fences)
                                .into_iter()
                                .find(|(item, _)| item.id == policy_id)?;
                            format_policy_hover(&item, None)
                        }
                    } else {
                        describe_anchor(analysis, &link.target)?
                    }
                }
                LinkKind::MystRef => describe_anchor(analysis, &link.target)?,
                LinkKind::Citation => {
                    let known = self.collect_citation_keys(Some(analysis));
                    let keys = citation_keys_from_raw(&link.target);
                    let lines: Vec<String> = keys
                        .into_iter()
                        .map(|key| match known.get(key) {
                            Some(detail) => format!("- `@{key}`: {detail}"),
                            None => format!("- `@{key}`: unresolved citation"),
                        })
                        .collect();
                    format!("**Citations**\n\n{}", lines.join("\n"))
                }
                _ => return None,
            };
            return Some(json!({
                "contents": {
                    "kind": "markdown",
                    "value": value
                },
                "range": range
            }));
        }

        if let Some((ref_id, start, end)) = policy_ref_id_at(text, cursor) {
            let md = if let Some((target_doc, item, _)) = self.workspace.find_policy(&ref_id) {
                Some(format_policy_hover(item, Some(&target_doc.rel_path)))
            } else if let Some(doc) = cached {
                doc.policy_ids
                    .contains(&ref_id)
                    .then(|| doc.policies.iter().find(|(item, _)| item.id == ref_id))
                    .flatten()
                    .map(|(item, _)| format_policy_hover(item, None))
            } else {
                analysis.and_then(|a| {
                    extract_policies_from_fences(&a.fences)
                        .into_iter()
                        .find(|(item, _)| item.id == ref_id)
                        .map(|(item, _)| format_policy_hover(&item, None))
                })
            };
            if let Some(value) = md {
                return Some(json!({
                    "contents": {
                        "kind": "markdown",
                        "value": value
                    },
                    "range": index.span_to_range(start, end)
                }));
            }
        }

        if let Some((inc_path, start, end)) = include_target_at(text, cursor) {
            let md = if let Some(target_doc) = self.workspace.resolve_include(uri, &inc_path) {
                let header = describe_workspace_target(target_doc, None);
                let snippet: String = target_doc
                    .text
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .take(5)
                    .collect::<Vec<_>>()
                    .join("\n");
                if snippet.is_empty() {
                    header
                } else {
                    format!("{header}\n\n```markdown\n{snippet}\n```")
                }
            } else if let Some(raw) = self.render_options.includes.get(&inc_path).or_else(|| {
                self.render_options
                    .includes
                    .get(inc_path.strip_prefix("./").unwrap_or(&inc_path))
            }) {
                let snippet: String = raw
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .take(5)
                    .collect::<Vec<_>>()
                    .join("\n");
                if snippet.is_empty() {
                    format!("**Include** `{inc_path}`")
                } else {
                    format!("**Include** `{inc_path}`\n\n```markdown\n{snippet}\n```")
                }
            } else {
                String::new()
            };
            if !md.is_empty() {
                return Some(json!({
                    "contents": {
                        "kind": "markdown",
                        "value": md
                    },
                    "range": index.span_to_range(start, end)
                }));
            }
        }

        if let Some((doc_md, start, end)) = directive_hover_at(text, cursor) {
            return Some(json!({
                "contents": {
                    "kind": "markdown",
                    "value": doc_md
                },
                "range": index.span_to_range(start, end)
            }));
        }

        if let Some(analysis) = analysis {
            for footnote in &analysis.footnotes {
                if let Some(ref_span) = footnote
                    .references
                    .iter()
                    .find(|span| span_contains(span, cursor))
                    && let Some(def) = footnote.defined.first()
                {
                    let snippet = text.get(def.start..def.end).unwrap_or("").trim();
                    return Some(json!({
                        "contents": {
                            "kind": "markdown",
                            "value": format!("**Footnote `[^{}]`** (line {})\n\n{}", footnote.label, def.line, snippet)
                        },
                        "range": index.span_to_range(ref_span.start, ref_span.end)
                    }));
                }
            }
        }

        if let Some((span, key, _)) = placeholder_at(text, cursor)
            && let Some(vars) = self.merged_vars(analysis)
            && let Some(value) = lookup_var(&vars, key)
        {
            return Some(json!({
                "contents": {
                    "kind": "markdown",
                    "value": format!("**Front matter variable** `{{{key}}}`\n\nValue: `{value}`")
                },
                "range": index.span_to_range(span.start, span.end)
            }));
        }

        if let Some(h) = fence_hover(text, cursor, &index) {
            return Some(h);
        }

        None
    }

    fn merged_vars(&self, analysis: Option<&DocumentAnalysis>) -> Option<Value> {
        let mut map = serde_json::Map::new();
        for (k, v) in &self.render_options.vars {
            map.insert(k.clone(), v.clone());
        }
        if let Some(Value::Object(fm_vars)) = analysis
            .and_then(|a| a.metadata.as_ref())
            .and_then(|m| m.values.get("vars"))
        {
            for (k, v) in fm_vars {
                map.insert(k.clone(), v.clone());
            }
        }
        (!map.is_empty()).then_some(Value::Object(map))
    }

    fn collect_citation_keys(
        &self,
        analysis: Option<&DocumentAnalysis>,
    ) -> BTreeMap<String, String> {
        let mut keys = BTreeMap::new();
        if let Some(analysis) = analysis {
            for fence in &analysis.fences {
                match fence.language.as_str() {
                    "bib" | "bibtex" => {
                        extract_bibtex_keys(&fence.source, "inline BibTeX", &mut keys)
                    }
                    "csl-json" => extract_csl_keys(&fence.source, "inline CSL-JSON", &mut keys),
                    _ => {}
                }
            }
        }
        for (path, content) in &self.render_options.bibliographies {
            match path.rsplit('.').next() {
                Some("bib" | "bibtex") => {
                    extract_bibtex_keys(content, &format!("bibliography {path}"), &mut keys);
                }
                Some("json") => {
                    extract_csl_keys(content, &format!("bibliography {path}"), &mut keys);
                }
                _ => {}
            }
        }
        keys
    }
}

fn effective_rule_severity(
    options: &LintOptions,
    rule: &str,
    default: LintSeverity,
) -> Option<LintSeverity> {
    match options.rules.get(rule) {
        Some(RuleLevel::Off) => None,
        Some(RuleLevel::Info) => Some(LintSeverity::Info),
        Some(RuleLevel::Warning) => Some(LintSeverity::Warning),
        Some(RuleLevel::Error) => Some(LintSeverity::Error),
        None => Some(default),
    }
}

fn has_host_include(render_options: &RenderOptions, inc_path: &str) -> bool {
    render_options.includes.contains_key(inc_path)
        || inc_path
            .strip_prefix("./")
            .is_some_and(|trimmed| render_options.includes.contains_key(trimmed))
}

fn has_circular_include_to(
    workspace: &WorkspaceIndex,
    render_options: &RenderOptions,
    start: &WorkspaceDoc,
    target_uri: &str,
) -> bool {
    const MAX_VISITED: usize = 256;
    if start.uri == target_uri {
        return true;
    }
    let mut visited = HashSet::new();
    visited.insert(start.uri.as_str());
    let mut queue = VecDeque::new();
    queue.push_back(start);
    while let Some(cur) = queue.pop_front() {
        for (inc_path, _, _) in &cur.include_refs {
            if has_host_include(render_options, inc_path) {
                continue;
            }
            let Some(next) = workspace.resolve_include_rel(&cur.rel_path, inc_path) else {
                continue;
            };
            if next.uri == target_uri {
                return true;
            }
            if visited.len() < MAX_VISITED && visited.insert(next.uri.as_str()) {
                queue.push_back(next);
            }
        }
    }
    false
}

fn split_md_link_target(target: &str) -> (&str, Option<&str>) {
    let (before_frag, frag) = match target.split_once('#') {
        Some((p, f)) => (p, (!f.is_empty()).then_some(f)),
        None => (target, None),
    };
    let path_only = before_frag.split_once('?').map_or(before_frag, |(p, _)| p);
    (path_only, frag)
}

fn has_uri_scheme(target: &str) -> bool {
    if target.starts_with("//") {
        return true;
    }
    match target.split_once(':') {
        Some((scheme, _)) => {
            !scheme.is_empty()
                && scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        }
        None => false,
    }
}

fn is_markdown_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".md") || lower.ends_with(".markdown")
}

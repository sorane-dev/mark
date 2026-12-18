// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;

use serde_json::{Value, json};
use sorane_mark::{
    BASE_CSS, RenderExtensions, RenderOptions, Renderer, Theme, build_spec_graph, fix_lint,
    spec_graph_to_mermaid, spec_graph_to_svg,
};

use super::{
    super::{
        helpers::respond,
        utf16::Utf16Index,
        workspace::{WorkspaceDoc, uri_to_path},
    },
    Server,
};

impl Server {
    pub(super) fn execute_command(&mut self, id: Option<Value>, params: &Value) -> Vec<Value> {
        let Some(command) = params.get("command").and_then(Value::as_str) else {
            return invalid_params_msg(id, "missing command");
        };
        let args = params
            .get("arguments")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        match command {
            "sorane.fixAll" => {
                let Some(uri) = args.first().and_then(Value::as_str) else {
                    return invalid_params_msg(id, "sorane.fixAll requires [uri]");
                };
                let Some(text) = self.documents.get(uri) else {
                    return respond(id, json!({ "applied": 0, "edit": { "changes": {} } }));
                };
                let Ok(fixed) = fix_lint(text, &self.render_options, &self.lint_options) else {
                    return respond(id, json!({ "applied": 0, "edit": { "changes": {} } }));
                };
                if fixed.applied.is_empty() || fixed.source == *text {
                    return respond(id, json!({ "applied": 0, "edit": { "changes": {} } }));
                }
                let index = self
                    .workspace
                    .get(uri)
                    .filter(|d| d.text == text.as_str())
                    .map(WorkspaceDoc::utf16_index)
                    .unwrap_or_else(|| Utf16Index::new(text));
                let end = index.byte_to_position(text.len());
                let applied = fixed.applied.len();
                respond(
                    id,
                    json!({
                        "applied": applied,
                        "edit": {
                            "changes": {
                                uri: [{
                                    "range": {
                                        "start": { "line": 0, "character": 0 },
                                        "end": end
                                    },
                                    "newText": fixed.source
                                }]
                            }
                        }
                    }),
                )
            }
            "sorane.setProfile" => {
                let opts = args.first().unwrap_or(&Value::Null);
                self.handle_set_profile(id, opts)
            }
            "sorane.verifyDecisions" => {
                let Some(uri) = args.first().and_then(Value::as_str) else {
                    return invalid_params_msg(id, "sorane.verifyDecisions requires [uri]");
                };
                #[cfg(feature = "specifications")]
                {
                    let Some(text) = self.doc_text(uri) else {
                        return respond(id, json!({ "supported": true, "ok": true, "tables": [] }));
                    };
                    match sorane_mark::verify_decision_tables(&text, &self.render_options) {
                        Ok(report) => {
                            respond(id, serde_json::to_value(report).unwrap_or(Value::Null))
                        }
                        Err(err) => respond(id, json!({ "ok": false, "error": err.to_string() })),
                    }
                }
                #[cfg(not(feature = "specifications"))]
                {
                    let _ = uri;
                    respond(id, json!({ "supported": false }))
                }
            }
            "sorane.specGraph" => {
                let opts = args.first().unwrap_or(&Value::Null);
                self.handle_spec_graph(id, opts)
            }
            _ => invalid_params_msg(id, &format!("unknown command: {command}")),
        }
    }

    pub(super) fn handle_list_profiles(&self, id: Option<Value>) -> Vec<Value> {
        respond(
            id,
            json!({
                "activeProfile": self.active_profile,
                "availableProfiles": self.available_profiles,
                "audience": self.render_options.audience,
                "manualProfile": self.render_options.manual_profile,
                "targets": self.render_options.targets,
            }),
        )
    }

    pub(super) fn handle_set_profile(&mut self, id: Option<Value>, params: &Value) -> Vec<Value> {
        if let Some(profile_val) = params.get("profile") {
            let next_profile = if profile_val.is_null() {
                None
            } else if let Some(s) = profile_val.as_str() {
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_owned())
                }
            } else {
                return invalid_params_msg(id, "profile must be string or null");
            };
            self.active_profile = next_profile.clone();
            if let Some(root) = self.config_root.clone() {
                self.load_workspace_config(&root, next_profile.as_deref());
            }
        }
        if let Some(aud_val) = params.get("audience") {
            if aud_val.is_null() {
                self.render_options.audience = None;
            } else if let Ok(aud) = serde_json::from_value::<sorane_mark::Audience>(aud_val.clone())
            {
                self.render_options.audience = Some(aud);
            } else {
                return invalid_params_msg(id, "invalid audience value");
            }
        }
        if let Some(mp_val) = params.get("manualProfile") {
            if mp_val.is_null() {
                self.render_options.manual_profile = None;
            } else if let Ok(mp) =
                serde_json::from_value::<sorane_mark::ManualProfile>(mp_val.clone())
            {
                self.render_options.manual_profile = Some(mp);
            } else {
                return invalid_params_msg(id, "invalid manualProfile value");
            }
        }
        if let Some(targets_val) = params.get("targets") {
            if targets_val.is_null() {
                self.render_options.targets.clear();
            } else if let Ok(targets) = serde_json::from_value::<Vec<String>>(targets_val.clone()) {
                self.render_options.targets = targets;
            } else {
                return invalid_params_msg(id, "targets must be an array of strings or null");
            }
        }

        self.workspace.reanalyze_all(&self.render_options);
        let mut messages = respond(
            id,
            json!({
                "activeProfile": self.active_profile,
                "availableProfiles": self.available_profiles,
                "audience": self.render_options.audience,
                "manualProfile": self.render_options.manual_profile,
                "targets": self.render_options.targets,
            }),
        );
        for (uri, text) in &self.documents {
            messages.push(self.publish_diagnostics(uri, text));
        }
        messages
    }

    pub(super) fn handle_spec_graph(&self, id: Option<Value>, params: &Value) -> Vec<Value> {
        let format = params
            .get("format")
            .and_then(Value::as_str)
            .unwrap_or("json")
            .to_ascii_lowercase();
        let pairs: Vec<(String, String)> = self
            .workspace
            .docs()
            .map(|d| (d.rel_path.clone(), d.text.clone()))
            .collect();
        let borrowed: Vec<(&str, &str)> = pairs
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        let graph = match build_spec_graph(&borrowed, &self.render_options) {
            Ok(g) => g,
            Err(err) => {
                return respond(id, json!({ "error": err.to_string() }));
            }
        };
        let payload = match format.as_str() {
            "mermaid" => json!({ "format": "mermaid", "content": spec_graph_to_mermaid(&graph) }),
            "svg" => json!({ "format": "svg", "content": spec_graph_to_svg(&graph) }),
            _ => json!({ "format": "json", "graph": graph }),
        };
        respond(id, payload)
    }

    pub(super) fn handle_render_preview(
        &mut self,
        id: Option<Value>,
        params: &Value,
    ) -> Vec<Value> {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|d| d.get("uri"))
            .and_then(Value::as_str)
        else {
            return invalid_params_msg(id, "missing textDocument.uri");
        };
        let Some(text) = self.doc_text(uri) else {
            return respond(id, json!({ "error": format!("document not found: {uri}") }));
        };

        let mut opts: RenderOptions = self.render_options.clone();
        opts.emit_source_lines = params
            .get("emitSourceLines")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if let Some(hl) = params.get("highlight").and_then(Value::as_bool) {
            opts.highlight_code = hl;
        }
        if let Some(aud_val) = params.get("audience") {
            if aud_val.is_null() {
                opts.audience = None;
            } else if let Ok(aud) = serde_json::from_value::<sorane_mark::Audience>(aud_val.clone())
            {
                opts.audience = Some(aud);
            }
        }
        if let Some(mp_val) = params.get("manualProfile") {
            if mp_val.is_null() {
                opts.manual_profile = None;
            } else if let Ok(mp) =
                serde_json::from_value::<sorane_mark::ManualProfile>(mp_val.clone())
            {
                opts.manual_profile = Some(mp);
            }
        }
        if let Some(targets_val) = params.get("targets")
            && let Ok(targets) = serde_json::from_value::<Vec<String>>(targets_val.clone())
        {
            opts.targets = targets;
        }

        // Supplement host includes with workspace Markdown docs for unsaved preview accuracy.
        for wdoc in self.workspace.docs() {
            opts.includes
                .entry(wdoc.rel_path.clone())
                .or_insert_with(|| wdoc.text.clone());
        }

        let theme_mode = params
            .get("theme")
            .and_then(Value::as_str)
            .unwrap_or("auto")
            .to_ascii_lowercase();
        let light = Theme::light();
        let dark = Theme::dark();
        let renderer = match theme_mode.as_str() {
            "light" => Renderer::with_options(&opts).theme(&light),
            "dark" => Renderer::with_options(&opts).theme(&dark),
            _ => Renderer::with_options(&opts).theme_pair(&light, &dark),
        };
        let mut extensions = RenderExtensions::new().with_cache(&mut self.preview_cache);
        let rendered = match renderer.render_with_extensions(&text, &mut extensions) {
            Ok(doc) => doc,
            Err(err) => {
                return respond(id, json!({ "error": err.to_string() }));
            }
        };

        let mut available_targets = BTreeSet::new();
        for t in &opts.targets {
            let norm = t.trim().to_ascii_lowercase();
            if !norm.is_empty() {
                available_targets.insert(norm);
            }
        }
        if let Some(doc) = self.workspace.get(uri) {
            available_targets.extend(doc.targets.iter().cloned());
        }
        if let Some(meta) = rendered.document.metadata.as_ref() {
            crate::cli_support::paths::extract_metadata_targets(meta, &mut available_targets);
        }
        crate::cli_support::paths::extract_target_tokens_from_source(&text, &mut available_targets);

        let file_name =
            uri_to_path(uri).and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        let title = rendered
            .document
            .metadata
            .as_ref()
            .and_then(|m| m.values.get("title"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                rendered
                    .document
                    .headings
                    .first()
                    .map(|h| h.text.as_str())
                    .filter(|s| !s.trim().is_empty())
            })
            .or(file_name.as_deref())
            .unwrap_or("Document")
            .to_owned();

        let theme_css = rendered
            .stylesheet
            .as_ref()
            .map(|s| s.css.as_str())
            .unwrap_or("");
        let wrapped_html = match rendered.stylesheet.as_ref() {
            Some(sheet) => format!(
                "<div class=\"{}\">\n{}</div>\n",
                sheet.class_name, rendered.document.html
            ),
            None => rendered.document.html,
        };

        respond(
            id,
            json!({
                "html": wrapped_html,
                "baseCss": BASE_CSS,
                "themeCss": theme_css,
                "title": title,
                "headings": rendered.document.headings,
                "availableTargets": available_targets.into_iter().collect::<Vec<_>>(),
                "diagnostics": rendered.document.diagnostics,
                "activeProfile": self.active_profile,
                "activeAudience": opts.audience,
                "activeTargets": opts.targets,
            }),
        )
    }

    fn doc_text(&self, uri: &str) -> Option<String> {
        if let Some(text) = self.documents.get(uri) {
            return Some(text.clone());
        }
        if let Some(doc) = self.workspace.get(uri) {
            return Some(doc.text.clone());
        }
        None
    }
}

fn invalid_params_msg(id: Option<Value>, message: &str) -> Vec<Value> {
    match id {
        Some(req_id) => vec![json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "error": { "code": -32602, "message": message }
        })],
        None => Vec::new(),
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    process::ExitCode,
    sync::LazyLock,
};

use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use sorane_mark::{
    DocumentAnalysis, LabelKind, LinkKind, LintError, LintOptions, LintSeverity, RenderOptions,
    TextSpan, analyze, lint,
};

use super::{
    actions,
    utf16::{Position, Range, Utf16Index},
    workspace::{
        WorkspaceDoc, WorkspaceIndex, doc_title, percent_decode, relative_path_between, uri_to_path,
    },
};

static BYTE_OFFSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bbyte (\d+)\b").expect("byte offset pattern"));
static BIBTEX_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)@[A-Za-z]+\s*\{\s*([A-Za-z0-9_.-]+)\s*,").expect("bibtex entry pattern")
});
static VAR_PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{[ \t]*([^\s{}:]+)[ \t]*\}\}").expect("var pattern"));

#[derive(Default, Deserialize)]
#[serde(default)]
struct ClientSettings {
    options: Option<RenderOptions>,
    lint: Option<LintOptions>,
}

pub(crate) struct Server {
    render_options: RenderOptions,
    lint_options: LintOptions,
    documents: HashMap<String, String>,
    workspace: WorkspaceIndex,
    shutting_down: bool,
    pub(crate) exit_code: Option<ExitCode>,
}

impl Server {
    pub(crate) fn new(render_options: RenderOptions, lint_options: LintOptions) -> Self {
        Self {
            render_options,
            lint_options,
            documents: HashMap::new(),
            workspace: WorkspaceIndex::new(),
            shutting_down: false,
            exit_code: None,
        }
    }

    pub(crate) fn handle_message(&mut self, msg: Value) -> Vec<Value> {
        let id = msg.get("id").cloned();
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            return Vec::new();
        };
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => {
                if let Some(init_opts) = params.get("initializationOptions") {
                    self.apply_settings(init_opts);
                }
                let roots = extract_initialize_roots(&params);
                self.workspace.set_roots(roots, &self.render_options);
                let result = json!({
                    "capabilities": {
                        "positionEncoding": "utf-16",
                        "textDocumentSync": {
                            "openClose": true,
                            "change": 1,
                            "save": { "includeText": false }
                        },
                        "documentSymbolProvider": true,
                        "workspaceSymbolProvider": true,
                        "completionProvider": {
                            "triggerCharacters": ["#", "@", "[", "{", ":", "/", "("]
                        },
                        "definitionProvider": true,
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
                let Some(text) = params
                    .get("contentChanges")
                    .and_then(Value::as_array)
                    .and_then(|changes| changes.last())
                    .and_then(|change| change.get("text"))
                    .and_then(Value::as_str)
                else {
                    return Vec::new();
                };
                self.documents.insert(uri.to_owned(), text.to_owned());
                self.workspace.upsert_open(uri, text, &self.render_options);
                vec![self.publish_diagnostics(uri, text)]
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
                    .map(|text| self.document_symbols(text))
                    .unwrap_or_default();
                respond(id, json!(symbols))
            }
            "workspace/symbol" => {
                let query = params
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let symbols = self.workspace_symbols(query);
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
                        actions::code_actions(
                            uri,
                            text,
                            range,
                            only.as_deref(),
                            &self.render_options,
                            &self.lint_options,
                        )
                    })
                    .unwrap_or_default();
                respond(id, json!(items))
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
        match serde_json::from_value::<ClientSettings>(value.clone()) {
            Ok(settings) => {
                if let Some(options) = settings.options {
                    self.render_options = options;
                }
                if let Some(lint_options) = settings.lint {
                    self.lint_options = lint_options;
                }
            }
            Err(error) => {
                eprintln!("sorane-lsp: ignoring invalid client settings: {error}");
            }
        }
    }

    fn publish_diagnostics(&self, uri: &str, text: &str) -> Value {
        let index = Utf16Index::new(text);
        let diagnostics: Vec<Value> = match lint(text, &self.render_options, &self.lint_options) {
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

    fn document_symbols(&self, text: &str) -> Vec<Value> {
        let Ok(analysis) = analyze(text, &self.render_options) else {
            return Vec::new();
        };
        let index = Utf16Index::new(text);

        struct Node {
            level: u8,
            name: String,
            detail: String,
            range: Range,
            selection_range: Range,
            children: Vec<Node>,
        }

        impl Node {
            fn into_value(self) -> Value {
                let children: Vec<Value> =
                    self.children.into_iter().map(Node::into_value).collect();
                json!({
                    "name": self.name,
                    "detail": self.detail,
                    "kind": 15,
                    "range": self.range,
                    "selectionRange": self.selection_range,
                    "children": children
                })
            }
        }

        let mut roots: Vec<Node> = Vec::new();
        let mut stack: Vec<Node> = Vec::new();
        for heading in analysis.headings {
            let name = if heading.text.is_empty() {
                format!("#{}", heading.id)
            } else {
                heading.text
            };
            let node = Node {
                level: heading.level,
                name,
                detail: format!("#{}", heading.id),
                range: index.span_to_range(
                    heading.span.start,
                    heading.section_end.max(heading.span.end),
                ),
                selection_range: index.span_to_range(heading.span.start, heading.span.end),
                children: Vec::new(),
            };
            while stack.last().is_some_and(|top| top.level >= node.level) {
                let popped = stack.pop().unwrap();
                match stack.last_mut() {
                    Some(parent) => parent.children.push(popped),
                    None => roots.push(popped),
                }
            }
            stack.push(node);
        }
        while let Some(popped) = stack.pop() {
            match stack.last_mut() {
                Some(parent) => parent.children.push(popped),
                None => roots.push(popped),
            }
        }
        roots.into_iter().map(Node::into_value).collect()
    }

    fn workspace_symbols(&self, raw_query: &str) -> Vec<Value> {
        let query = raw_query.trim().to_lowercase();
        let mut items = Vec::new();
        for doc in self.workspace.docs() {
            let Some(analysis) = &doc.analysis else {
                continue;
            };
            let index = Utf16Index::new(&doc.text);
            for heading in &analysis.headings {
                let name = if heading.text.trim().is_empty() {
                    format!("#{}", heading.id)
                } else {
                    heading.text.clone()
                };
                if query.is_empty()
                    || name.to_lowercase().contains(&query)
                    || heading.id.to_lowercase().contains(&query)
                {
                    items.push(json!({
                        "name": name,
                        "kind": 15,
                        "containerName": doc.rel_path,
                        "location": {
                            "uri": doc.uri,
                            "range": index.span_to_range(heading.span.start, heading.span.end)
                        }
                    }));
                    if items.len() >= 500 {
                        return items;
                    }
                }
            }
            for label in &analysis.labels {
                if label.kind == LabelKind::Heading
                    && analysis
                        .headings
                        .iter()
                        .any(|h| h.span.start == label.span.start && h.span.end == label.span.end)
                {
                    continue;
                }
                if query.is_empty() || label.id.to_lowercase().contains(&query) {
                    items.push(json!({
                        "name": label.id,
                        "kind": 18,
                        "containerName": doc.rel_path,
                        "location": {
                            "uri": doc.uri,
                            "range": index.span_to_range(label.span.start, label.span.end)
                        }
                    }));
                    if items.len() >= 500 {
                        return items;
                    }
                }
            }
        }
        items
    }

    fn completions(&self, uri: &str, text: &str, position: Position) -> Vec<Value> {
        let index = Utf16Index::new(text);
        let cursor = index.position_to_byte(position);
        let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
        let prefix = &text[line_start..cursor];
        let analysis = analyze(text, &self.render_options).ok();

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
            if let Some(analysis) = &analysis {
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
            if let Some(vars) = analysis
                .as_ref()
                .and_then(|a| a.metadata.as_ref())
                .and_then(|m| m.values.get("vars"))
            {
                let mut pairs = Vec::new();
                flatten_vars(vars, String::new(), &mut pairs);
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
            let keys = self.collect_citation_keys(analysis.as_ref());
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
            if let Some(analysis) = &analysis {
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
        let index = Utf16Index::new(text);
        let cursor = index.position_to_byte(position);
        let analysis = analyze(text, &self.render_options).ok()?;

        if let Some(link) = analysis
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
                        let target_span = find_anchor_span(&analysis, frag)?;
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
                LinkKind::CrossRef | LinkKind::MystRef => {
                    let target_span = find_anchor_span(&analysis, &link.target)?;
                    return Some(json!({
                        "uri": uri,
                        "range": index.span_to_range(target_span.start, target_span.end)
                    }));
                }
                _ => return None,
            }
        }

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

        None
    }

    fn hover(&self, uri: &str, text: &str, position: Position) -> Option<Value> {
        let index = Utf16Index::new(text);
        let cursor = index.position_to_byte(position);
        let analysis = analyze(text, &self.render_options).ok()?;

        if let Some(link) = analysis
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
                        describe_anchor(&analysis, frag)?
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
                LinkKind::CrossRef | LinkKind::MystRef => describe_anchor(&analysis, &link.target)?,
                LinkKind::Citation => {
                    let known = self.collect_citation_keys(Some(&analysis));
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

        if let Some((span, key, _)) = placeholder_at(text, cursor)
            && let Some(vars) = analysis
                .metadata
                .as_ref()
                .and_then(|m| m.values.get("vars"))
            && let Some(value) = lookup_var(vars, key)
        {
            return Some(json!({
                "contents": {
                    "kind": "markdown",
                    "value": format!("**Front matter variable** `{{{key}}}`\n\nValue: `{value}`")
                },
                "range": index.span_to_range(span.start, span.end)
            }));
        }

        None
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

fn respond(id: Option<Value>, result: Value) -> Vec<Value> {
    match id {
        Some(id) => vec![json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result
        })],
        None => Vec::new(),
    }
}

fn invalid_params(id: Option<Value>, message: &str) -> Vec<Value> {
    match id {
        Some(id) => vec![json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32602,
                "message": message
            }
        })],
        None => Vec::new(),
    }
}

fn text_doc_position(params: &Value) -> Option<(&str, Position)> {
    let uri = params
        .get("textDocument")
        .and_then(|d| d.get("uri"))
        .and_then(Value::as_str)?;
    let position = serde_json::from_value(params.get("position")?.clone()).ok()?;
    Some((uri, position))
}

fn span_contains(span: &TextSpan, offset: usize) -> bool {
    span.start <= offset && offset <= span.end
}

fn is_unclosed_prefix(prefix: &str, open: &str, closers: &[&str]) -> bool {
    let Some(pos) = prefix.rfind(open) else {
        return false;
    };
    let tail = &prefix[pos + open.len()..];
    !closers.iter().any(|closer| tail.contains(closer))
}

fn is_citation_context(prefix: &str) -> bool {
    let Some(open) = prefix.rfind('[') else {
        return false;
    };
    let tail = &prefix[open + 1..];
    if tail.contains(']') {
        return false;
    }
    let Some(at_pos) = tail.rfind('@') else {
        return false;
    };
    let before_at = &tail[..at_pos];
    let after_at = &tail[at_pos + 1..];
    (before_at.is_empty() || before_at.trim_end().ends_with(';'))
        && after_at
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn is_crossref_context(prefix: &str) -> bool {
    let Some(at_pos) = prefix.rfind('@') else {
        return false;
    };
    if at_pos > 0 {
        let prev = prefix[..at_pos].chars().next_back().unwrap_or(' ');
        if prev == '[' || prev.is_alphanumeric() {
            return false;
        }
    }
    let after = &prefix[at_pos + 1..];
    after
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
}

fn flatten_vars(value: &Value, prefix: String, out: &mut Vec<(String, String)>) {
    let Some(obj) = value.as_object() else {
        return;
    };
    for (key, child) in obj {
        let next = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}.{key}")
        };
        match child {
            Value::Object(_) => flatten_vars(child, next, out),
            Value::String(s) if !s.contains(['\r', '\n']) => out.push((next, s.clone())),
            Value::Number(n) => out.push((next, n.to_string())),
            Value::Bool(b) => out.push((next, if *b { "true" } else { "false" }.into())),
            _ => {}
        }
    }
}

fn lookup_var(vars: &Value, key: &str) -> Option<String> {
    let path = key.strip_prefix("vars.").unwrap_or(key);
    let value = path
        .split('.')
        .try_fold(vars, |node, part| node.as_object()?.get(part))?;
    match value {
        Value::String(s) if !s.contains(['\r', '\n']) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "true" } else { "false" }.into()),
        _ => None,
    }
}

fn placeholder_at(text: &str, offset: usize) -> Option<(std::ops::Range<usize>, &str, bool)> {
    for caps in VAR_PLACEHOLDER.captures_iter(text) {
        let whole = caps.get(0)?;
        if whole.start() <= offset && offset <= whole.end() {
            let key = caps.get(1)?.as_str();
            return Some((whole.range(), key, key.starts_with("vars.")));
        }
    }
    None
}

fn find_var_definition_span(text: &str, key: &str) -> (usize, usize) {
    let path = key.strip_prefix("vars.").unwrap_or(key);
    let parts: Vec<&str> = path.split('.').collect();
    let fm_end = front_matter_end(text).unwrap_or(0);
    let fm = &text[..fm_end];

    let mut search_from = 0usize;
    let mut found = None;
    for part in std::iter::once("vars").chain(parts) {
        if let Some(pos) = find_key_line(fm, search_from, part) {
            search_from = pos + part.len();
            found = Some((pos, pos + part.len()));
        } else {
            break;
        }
    }
    found.unwrap_or((0, fm.lines().next().map_or(0, str::len)))
}

fn front_matter_end(text: &str) -> Option<usize> {
    let mut offset = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let first_line = text[offset..].split_inclusive('\n').next()?;
    let trimmed = first_line.trim_end_matches(['\r', '\n']);
    let close = match trimmed {
        "---" => &["---", "..."][..],
        "+++" => &["+++"][..],
        _ => return None,
    };
    offset += first_line.len();
    for line in text[offset..].split_inclusive('\n') {
        let end = offset + line.len();
        if close.contains(&line.trim_end_matches(['\r', '\n'])) {
            return Some(end);
        }
        offset = end;
    }
    None
}

fn find_key_line(fm: &str, search_from: usize, key: &str) -> Option<usize> {
    let mut offset = 0usize;
    for line in fm.split_inclusive('\n') {
        let line_end = offset + line.len();
        if line_end > search_from {
            let trimmed = line.trim_start();
            let indent = line.len() - trimmed.len();
            if let Some(after) = trimmed.strip_prefix(key) {
                let after_ws = after.trim_start();
                if after_ws.starts_with(':') || after_ws.starts_with('=') {
                    return Some(offset + indent);
                }
            } else if let Some(table) = trimmed.strip_prefix('[')
                && let Some(header) = table.split(']').next()
                && header.split('.').any(|seg| seg.trim() == key)
            {
                return Some(offset + indent);
            }
        }
        offset = line_end;
    }
    None
}

fn extract_bibtex_keys(source: &str, detail: &str, out: &mut BTreeMap<String, String>) {
    for caps in BIBTEX_ENTRY.captures_iter(source) {
        out.entry(caps[1].to_owned())
            .or_insert_with(|| detail.to_owned());
    }
}

fn extract_csl_keys(source: &str, detail: &str, out: &mut BTreeMap<String, String>) {
    let Ok(val) = serde_json::from_str::<Value>(source) else {
        return;
    };
    let entries = if let Some(arr) = val.as_array() {
        arr.as_slice()
    } else if let Some(arr) = val.get("items").and_then(Value::as_array) {
        arr.as_slice()
    } else {
        return;
    };
    for entry in entries {
        if let Some(id) = entry.get("id").and_then(Value::as_str) {
            let title = entry
                .get("title")
                .and_then(Value::as_str)
                .map_or_else(|| detail.to_owned(), |t| format!("{detail}: {t}"));
            out.entry(id.to_owned()).or_insert(title);
        }
    }
}

fn citation_keys_from_raw(raw: &str) -> Vec<&str> {
    raw.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .map_or_else(Vec::new, |inner| {
            inner
                .split(';')
                .filter_map(|part| {
                    let key = part.trim().strip_prefix('@')?;
                    Some(key.split(',').next().unwrap_or(key).trim())
                })
                .collect()
        })
}

fn find_anchor_span(analysis: &DocumentAnalysis, raw_target: &str) -> Option<TextSpan> {
    let decoded = percent_decode(raw_target);
    for candidate in [raw_target, decoded.as_str()] {
        if let Some(heading) = analysis.headings.iter().find(|h| h.id == candidate) {
            return Some(heading.span.clone());
        }
        if let Some(label) = analysis.labels.iter().find(|l| l.id == candidate) {
            return Some(label.span.clone());
        }
        if let Some(num) = candidate
            .strip_prefix("sorane-fn-")
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|&n| n >= 1)
            && let Some(span) = ordered_footnote_def(analysis, num - 1)
        {
            return Some(span);
        }
    }
    None
}

fn ordered_footnote_def(analysis: &DocumentAnalysis, idx: usize) -> Option<TextSpan> {
    let mut ordered: Vec<&sorane_mark::AnalyzedFootnote> = analysis.footnotes.iter().collect();
    ordered.sort_by_key(|f| {
        let first_ref = f.references.first().map_or(usize::MAX, |s| s.start);
        let first_def = f.defined.first().map_or(usize::MAX, |s| s.start);
        (first_ref, first_def)
    });
    ordered.get(idx)?.defined.first().cloned()
}

fn describe_anchor(analysis: &DocumentAnalysis, raw_target: &str) -> Option<String> {
    let decoded = percent_decode(raw_target);
    for candidate in [raw_target, decoded.as_str()] {
        if let Some(heading) = analysis.headings.iter().find(|h| h.id == candidate) {
            return Some(format!(
                "**Heading (h{})**: {} (`#{}`)\n\nLine {}",
                heading.level, heading.text, heading.id, heading.span.line
            ));
        }
        if let Some(label) = analysis.labels.iter().find(|l| l.id == candidate) {
            return Some(format!(
                "**Label**: `{}`\n\nLine {}",
                label.id, label.span.line
            ));
        }
    }
    None
}

fn extract_initialize_roots(params: &Value) -> Vec<PathBuf> {
    if let Some(folders) = params.get("workspaceFolders").and_then(Value::as_array) {
        let paths: Vec<PathBuf> = folders
            .iter()
            .filter_map(|folder| folder.get("uri").and_then(Value::as_str))
            .filter_map(uri_to_path)
            .collect();
        if !paths.is_empty() {
            return paths;
        }
    }
    if let Some(root_path) = params
        .get("rootUri")
        .and_then(Value::as_str)
        .and_then(uri_to_path)
    {
        return vec![root_path];
    }
    if let Some(root_path) = params.get("rootPath").and_then(Value::as_str) {
        return vec![PathBuf::from(root_path)];
    }
    Vec::new()
}

fn parse_folder_paths(value: Option<&Value>) -> Vec<PathBuf> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("uri").and_then(Value::as_str))
                .filter_map(uri_to_path)
                .collect()
        })
        .unwrap_or_default()
}

fn code_action_params(params: &Value) -> Option<(&str, Range, Option<Vec<String>>)> {
    let uri = params
        .get("textDocument")
        .and_then(|d| d.get("uri"))
        .and_then(Value::as_str)?;
    let range = serde_json::from_value(params.get("range")?.clone()).ok()?;
    let only = params
        .get("context")
        .and_then(|c| c.get("only"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        });
    Some((uri, range, only))
}

fn collect_anchor_completions(
    analysis: &DocumentAnalysis,
    file_prefix: Option<&str>,
    items: &mut Vec<Value>,
) {
    let mut seen = HashSet::new();
    for heading in &analysis.headings {
        if seen.insert(heading.id.clone()) {
            let detail = match file_prefix {
                Some(path) => format!("{path}: h{}: {}", heading.level, heading.text),
                None => format!("h{}: {}", heading.level, heading.text),
            };
            items.push(json!({
                "label": heading.id,
                "kind": 18,
                "detail": detail
            }));
        }
    }
    for label in &analysis.labels {
        if seen.insert(label.id.clone()) {
            let detail = match file_prefix {
                Some(path) => format!("{path}: label"),
                None => "label".to_owned(),
            };
            items.push(json!({
                "label": label.id,
                "kind": 18,
                "detail": detail
            }));
        }
    }
}

fn find_workspace_anchor(analysis: &DocumentAnalysis, frag: &str) -> Option<TextSpan> {
    find_anchor_span(analysis, frag).or_else(|| {
        let decoded = percent_decode(frag);
        analysis
            .headings
            .iter()
            .find(|h| h.text.eq_ignore_ascii_case(frag) || h.text.eq_ignore_ascii_case(&decoded))
            .map(|h| h.span.clone())
    })
}

fn doc_target_location(doc: &WorkspaceDoc, frag: Option<&str>) -> Value {
    let range = if let Some(frag) = frag
        && let Some(analysis) = &doc.analysis
        && let Some(span) = find_workspace_anchor(analysis, frag)
    {
        Utf16Index::new(&doc.text).span_to_range(span.start, span.end)
    } else {
        Range {
            start: Position {
                line: 0,
                character: 0,
            },
            end: Position {
                line: 0,
                character: 0,
            },
        }
    };
    json!({
        "uri": doc.uri,
        "range": range
    })
}

fn describe_workspace_target(doc: &WorkspaceDoc, frag: Option<&str>) -> String {
    let title = doc_title(doc);
    let mut md = match title {
        Some(title) => format!("**{title}** (`{}`)", doc.rel_path),
        None => format!("`{}`", doc.rel_path),
    };
    if let Some(frag) = frag {
        let detail = doc.analysis.as_ref().and_then(|analysis| {
            describe_anchor(analysis, frag).or_else(|| {
                let decoded = percent_decode(frag);
                analysis
                    .headings
                    .iter()
                    .find(|h| {
                        h.text.eq_ignore_ascii_case(frag) || h.text.eq_ignore_ascii_case(&decoded)
                    })
                    .map(|h| {
                        format!(
                            "**Heading (h{})**: {} (`#{}`)\n\nLine {}",
                            h.level, h.text, h.id, h.span.line
                        )
                    })
            })
        });
        match detail {
            Some(info) => md.push_str(&format!("\n\n{info}")),
            None => md.push_str(&format!("\n\nTarget fragment: `#{frag}`")),
        }
    }
    md
}

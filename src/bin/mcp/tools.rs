// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::{Value, json};
use sorane_mark::{
    AiMarkdownOptions, Audience, ChunkOptions, LintOptions, LintProfile, RenderOptions,
    StandaloneOptions, build_spec_graph, chunk, diff_specs, diff_specs_to_markdown,
    export_ai_markdown, extract_specs, fence_catalog_markdown, lint, lint_workspace, render,
    render_standalone, sarif_log, spec_graph_to_mermaid,
};

use super::ServerConfig;

pub(super) fn tool_definitions() -> Value {
    json!([
        {
            "name": "sorane_render",
            "description": "Render Markdown with Sorane extensions into HTML (fragment or standalone), structured metadata, heading IDs, and diagnostics. Runs offline with zero script execution.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": "Inline UTF-8 Markdown content." },
                    "path": { "type": "string", "description": "Relative file path within --root (used when source is omitted)." },
                    "audience": { "type": "string", "enum": ["external", "internal"], "description": "Audience boundary (overridden if server was started with --audience)." },
                    "standalone": { "type": "boolean", "description": "When true, return a complete standalone HTML document." },
                    "highlight": { "type": "boolean", "description": "Enable syntax highlighting for fenced code blocks." }
                }
            }
        },
        {
            "name": "sorane_lint",
            "description": "Lint Markdown for broken links, heading hierarchy, secret leaks, fence errors, and domain rules (gov-accessible, agent-skill, madr, standards). Optionally returns SARIF 2.1.0.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string", "description": "Inline UTF-8 Markdown content." },
                    "path": { "type": "string", "description": "Relative file path within --root (used when source is omitted)." },
                    "profile": { "type": "string", "enum": ["gov-accessible", "agent-skill", "madr", "standards"] },
                    "audience": { "type": "string", "enum": ["external", "internal"] },
                    "sarif": { "type": "boolean", "description": "Return SARIF 2.1.0 JSON instead of native lint report JSON." }
                }
            }
        },
        {
            "name": "sorane_extract_specs",
            "description": "Extract typed semantic specification IR (requirements, decision tables, API/schema entities, cross-references, compliance controls) from Markdown.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string" },
                    "path": { "type": "string" },
                    "audience": { "type": "string", "enum": ["external", "internal"] }
                }
            }
        },
        {
            "name": "sorane_verify_decisions",
            "description": "Statically check FEEL decision tables in Markdown and execute embedded test_cases.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string" },
                    "path": { "type": "string" },
                    "audience": { "type": "string", "enum": ["external", "internal"] }
                }
            }
        },
        {
            "name": "sorane_diff_specs",
            "description": "Semantically diff two Markdown specification revisions and flag breaking changes (removed/tightened requirements, schema or policy breaks).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "before": { "type": "string", "description": "Inline baseline Markdown." },
                    "after": { "type": "string", "description": "Inline updated Markdown." },
                    "before_path": { "type": "string", "description": "Relative path under --root for baseline Markdown." },
                    "after_path": { "type": "string", "description": "Relative path under --root for updated Markdown." },
                    "format": { "type": "string", "enum": ["json", "markdown"], "description": "Output format (default: json)." },
                    "audience": { "type": "string", "enum": ["external", "internal"] }
                }
            }
        },
        {
            "name": "sorane_spec_graph",
            "description": "Build a cross-document specification dependency graph across multiple Markdown files.",
            "inputSchema": {
                "type": "object",
                "required": ["files"],
                "properties": {
                    "files": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["path"],
                            "properties": {
                                "path": { "type": "string" },
                                "source": { "type": "string" }
                            }
                        }
                    },
                    "format": { "type": "string", "enum": ["json", "mermaid"], "description": "Output format (default: json)." },
                    "audience": { "type": "string", "enum": ["external", "internal"] }
                }
            }
        },
        {
            "name": "sorane_ai_markdown",
            "description": "Export normalized, audience-filtered, secret-masked AI-ready Markdown with structured fence expansion and token estimate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string" },
                    "path": { "type": "string" },
                    "audience": { "type": "string", "enum": ["external", "internal"] },
                    "keep_front_matter": { "type": "boolean" },
                    "expand_structured_fences": { "type": "boolean" }
                }
            }
        },
        {
            "name": "sorane_chunk",
            "description": "Split Markdown into audience-isolated RAG chunks with optional table header repetition, footnote attachment, overlap, and fence expansion.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": { "type": "string" },
                    "path": { "type": "string" },
                    "audience": { "type": "string", "enum": ["external", "internal"] },
                    "max_chars": { "type": "integer", "minimum": 64 },
                    "overlap_chars": { "type": "integer", "minimum": 0 },
                    "max_heading_level": { "type": "integer", "minimum": 1, "maximum": 6 },
                    "repeat_table_headers": { "type": "boolean" },
                    "attach_referenced_footnotes": { "type": "boolean" },
                    "expand_structured_fences": { "type": "boolean" },
                    "doc_id": { "type": "string" }
                }
            }
        },
        {
            "name": "sorane_fence_catalog",
            "description": "Return the built-in soraneMark fence catalog (optionally filtered by substring query).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Case-insensitive filter string." }
                }
            }
        },
        {
            "name": "sorane_list_files",
            "description": "List Markdown files strictly confined inside the configured --root directory (skips symlinks, .git, target, node_modules).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "subdir": { "type": "string", "description": "Optional relative subdirectory inside --root." },
                    "prefix": { "type": "string", "description": "Optional path prefix filter." }
                }
            }
        },
        {
            "name": "sorane_lint_workspace",
            "description": "Lint multiple Markdown files together including cross-file relative links, anchors, wiki links, includes, secrets, and domain profiles. Accepts either inline `files` or reads from `--root`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "files": {
                        "type": "array",
                        "description": "Optional inline array of {path, source} objects.",
                        "items": {
                            "type": "object",
                            "required": ["path", "source"],
                            "properties": {
                                "path": { "type": "string" },
                                "source": { "type": "string" }
                            }
                        }
                    },
                    "paths": {
                        "type": "array",
                        "description": "Optional explicit relative paths under --root.",
                        "items": { "type": "string" }
                    },
                    "subdir": { "type": "string", "description": "Optional subdirectory under --root to scan when files and paths are omitted." },
                    "profile": { "type": "string", "enum": ["gov-accessible", "agent-skill", "madr", "standards"] },
                    "audience": { "type": "string", "enum": ["external", "internal"] },
                    "sarif": { "type": "boolean", "description": "Return SARIF 2.1.0 JSON instead of native WorkspaceLintReport JSON." }
                }
            }
        }
    ])
}

fn ok_text(text: String) -> Value {
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    })
}

fn err_text(message: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": message.into() }],
        "isError": true
    })
}

fn resolve_source(
    config: &ServerConfig,
    args: &Value,
    source_key: &str,
    path_key: &str,
) -> Result<(String, String), String> {
    if let Some(src) = args.get(source_key).and_then(Value::as_str) {
        let label = args
            .get(path_key)
            .and_then(Value::as_str)
            .unwrap_or("<inline>")
            .to_owned();
        return Ok((src.to_owned(), label));
    }
    if let Some(rel) = args.get(path_key).and_then(Value::as_str) {
        let src = config.read_confined_file(rel)?;
        return Ok((src, rel.to_owned()));
    }
    Err(format!("provide either '{source_key}' or '{path_key}'"))
}

fn build_render_options(config: &ServerConfig, args: &Value) -> Result<RenderOptions, String> {
    let mut opts = RenderOptions::default();
    if let Some(raw) = args.get("audience").and_then(Value::as_str) {
        opts.audience = Some(match raw {
            "external" => Audience::External,
            "internal" => Audience::Internal,
            other => {
                return Err(format!(
                    "invalid audience '{other}'; expected 'external' or 'internal'"
                ));
            }
        });
    }
    // Server-level --audience always takes precedence to guarantee an agent cannot bypass it.
    if let Some(forced) = config.forced_audience {
        opts.audience = Some(forced);
    }
    if args
        .get("highlight")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        opts.highlight_code = true;
    }
    Ok(opts)
}

fn parse_lint_profile(name: &str) -> Result<LintProfile, String> {
    match name {
        "gov-accessible" => Ok(LintProfile::GovAccessible),
        "agent-skill" => Ok(LintProfile::AgentSkill),
        "madr" => Ok(LintProfile::Madr),
        "standards" => Ok(LintProfile::Standards),
        other => Err(format!(
            "unknown lint profile '{other}'; expected one of: gov-accessible, agent-skill, madr, standards"
        )),
    }
}

pub(super) fn call_tool(config: &ServerConfig, name: &str, args: &Value) -> Value {
    match dispatch(config, name, args) {
        Ok(text) => ok_text(text),
        Err(msg) => err_text(msg),
    }
}

fn dispatch(config: &ServerConfig, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "sorane_render" => {
            let (source, _) = resolve_source(config, args, "source", "path")?;
            let opts = build_render_options(config, args)?;
            if args
                .get("standalone")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                let html = render_standalone(&source, &opts, None, &StandaloneOptions::default())
                    .map_err(|e| e.to_string())?;
                Ok(html)
            } else {
                let doc = render(&source, &opts).map_err(|e| e.to_string())?;
                serde_json::to_string(&doc).map_err(|e| e.to_string())
            }
        }
        "sorane_lint" => {
            let (source, label) = resolve_source(config, args, "source", "path")?;
            let opts = build_render_options(config, args)?;
            let mut lint_opts = LintOptions::default();
            if let Some(profile) = args.get("profile").and_then(Value::as_str) {
                lint_opts.profile = Some(parse_lint_profile(profile)?);
            }
            let report = lint(&source, &opts, &lint_opts).map_err(|e| e.to_string())?;
            if args.get("sarif").and_then(Value::as_bool).unwrap_or(false) {
                let sarif = sarif_log(&[(label.as_str(), &report)]);
                serde_json::to_string(&sarif).map_err(|e| e.to_string())
            } else {
                serde_json::to_string(&report).map_err(|e| e.to_string())
            }
        }
        "sorane_extract_specs" => {
            let (source, _) = resolve_source(config, args, "source", "path")?;
            let opts = build_render_options(config, args)?;
            let extracted = extract_specs(&source, &opts).map_err(|e| e.to_string())?;
            serde_json::to_string(&extracted).map_err(|e| e.to_string())
        }
        "sorane_verify_decisions" => {
            #[cfg(feature = "spec-core")]
            {
                let (source, _) = resolve_source(config, args, "source", "path")?;
                let opts = build_render_options(config, args)?;
                let report = sorane_mark::verify_decision_tables(&source, &opts)
                    .map_err(|e| e.to_string())?;
                serde_json::to_string(&report).map_err(|e| e.to_string())
            }
            #[cfg(not(feature = "spec-core"))]
            {
                Err("sorane_verify_decisions requires the `spec-core` feature".to_owned())
            }
        }
        "sorane_diff_specs" => {
            let (before, _) = resolve_source(config, args, "before", "before_path")?;
            let (after, _) = resolve_source(config, args, "after", "after_path")?;
            let opts = build_render_options(config, args)?;
            let report = diff_specs(&before, &after, &opts).map_err(|e| e.to_string())?;
            match args.get("format").and_then(Value::as_str).unwrap_or("json") {
                "markdown" => Ok(diff_specs_to_markdown(&report)),
                "json" => serde_json::to_string(&report).map_err(|e| e.to_string()),
                other => Err(format!(
                    "unknown format '{other}'; expected 'json' or 'markdown'"
                )),
            }
        }
        "sorane_spec_graph" => {
            let items = args
                .get("files")
                .and_then(Value::as_array)
                .ok_or("missing required array 'files'")?;
            if items.is_empty() {
                return Err("'files' must contain at least one entry".to_owned());
            }
            let opts = build_render_options(config, args)?;
            let mut owned: Vec<(String, String)> = Vec::with_capacity(items.len());
            for item in items {
                let path = item
                    .get("path")
                    .and_then(Value::as_str)
                    .ok_or("each item in 'files' requires a string 'path'")?;
                let src = match item.get("source").and_then(Value::as_str) {
                    Some(s) => s.to_owned(),
                    None => config.read_confined_file(path)?,
                };
                owned.push((path.to_owned(), src));
            }
            let refs: Vec<(&str, &str)> = owned
                .iter()
                .map(|(p, s)| (p.as_str(), s.as_str()))
                .collect();
            let graph = build_spec_graph(&refs, &opts).map_err(|e| e.to_string())?;
            match args.get("format").and_then(Value::as_str).unwrap_or("json") {
                "mermaid" => Ok(spec_graph_to_mermaid(&graph)),
                "json" => serde_json::to_string(&graph).map_err(|e| e.to_string()),
                other => Err(format!(
                    "unknown format '{other}'; expected 'json' or 'mermaid'"
                )),
            }
        }
        "sorane_ai_markdown" => {
            let (source, _) = resolve_source(config, args, "source", "path")?;
            let opts = build_render_options(config, args)?;
            let mut ai_opts = AiMarkdownOptions::default();
            if let Some(keep) = args.get("keep_front_matter").and_then(Value::as_bool) {
                ai_opts.include_front_matter = keep;
            }
            if let Some(expand) = args
                .get("expand_structured_fences")
                .and_then(Value::as_bool)
            {
                ai_opts.expand_structured_fences = expand;
            }
            let exported =
                export_ai_markdown(&source, &opts, &ai_opts).map_err(|e| e.to_string())?;
            serde_json::to_string(&exported).map_err(|e| e.to_string())
        }
        "sorane_chunk" => {
            let (source, label) = resolve_source(config, args, "source", "path")?;
            let opts = build_render_options(config, args)?;
            let mut chunk_opts = ChunkOptions::default();
            if let Some(n) = args.get("max_chars").and_then(Value::as_u64) {
                chunk_opts.max_chars = Some(n as usize);
            }
            if let Some(n) = args.get("overlap_chars").and_then(Value::as_u64) {
                chunk_opts.overlap_chars = n as usize;
            }
            if let Some(n) = args.get("max_heading_level").and_then(Value::as_u64) {
                let level = u8::try_from(n).map_err(|_| "invalid max_heading_level")?;
                if !(1..=6).contains(&level) {
                    return Err("max_heading_level must be between 1 and 6".to_owned());
                }
                chunk_opts.max_heading_level = level;
            }
            if let Some(b) = args.get("repeat_table_headers").and_then(Value::as_bool) {
                chunk_opts.repeat_table_headers = b;
            }
            if let Some(b) = args
                .get("attach_referenced_footnotes")
                .and_then(Value::as_bool)
            {
                chunk_opts.attach_referenced_footnotes = b;
            }
            if let Some(b) = args
                .get("expand_structured_fences")
                .and_then(Value::as_bool)
            {
                chunk_opts.expand_structured_fences = b;
            }
            chunk_opts.doc_id = args
                .get("doc_id")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| (label != "<inline>").then_some(label));
            let chunks = chunk(&source, &opts, &chunk_opts).map_err(|e| e.to_string())?;
            serde_json::to_string(&chunks).map_err(|e| e.to_string())
        }
        "sorane_fence_catalog" => {
            let catalog = fence_catalog_markdown();
            if let Some(query) = args.get("query").and_then(Value::as_str) {
                let needle = query.trim().to_ascii_lowercase();
                if needle.is_empty() {
                    return Ok(catalog);
                }
                let mut filtered = String::new();
                for line in catalog.lines() {
                    if line.starts_with('#')
                        || line.starts_with("| ---")
                        || line.starts_with("| Canonical")
                        || line.to_ascii_lowercase().contains(&needle)
                    {
                        filtered.push_str(line);
                        filtered.push('\n');
                    }
                }
                Ok(filtered)
            } else {
                Ok(catalog)
            }
        }
        "sorane_list_files" => {
            let subdir = args.get("subdir").and_then(Value::as_str);
            let mut files = config.list_confined_markdown_files(subdir)?;
            if let Some(prefix) = args.get("prefix").and_then(Value::as_str) {
                files.retain(|p| p.starts_with(prefix));
            }
            serde_json::to_string(&json!({
                "count": files.len(),
                "files": files,
            }))
            .map_err(|e| e.to_string())
        }
        "sorane_lint_workspace" => {
            let opts = build_render_options(config, args)?;
            let mut lint_opts = LintOptions::default();
            if let Some(profile) = args.get("profile").and_then(Value::as_str) {
                lint_opts.profile = Some(parse_lint_profile(profile)?);
            }
            let owned: Vec<(String, String)> =
                if let Some(items) = args.get("files").and_then(Value::as_array) {
                    let mut list = Vec::with_capacity(items.len());
                    for item in items {
                        let path = item
                            .get("path")
                            .and_then(Value::as_str)
                            .ok_or("each item in 'files' requires a string 'path'")?;
                        let src = item
                            .get("source")
                            .and_then(Value::as_str)
                            .ok_or("each item in 'files' requires a string 'source'")?;
                        list.push((path.to_owned(), src.to_owned()));
                    }
                    list
                } else {
                    let explicit_paths: Option<Vec<String>> = args
                        .get("paths")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .map(|v| {
                                    v.as_str()
                                        .map(str::to_owned)
                                        .ok_or_else(|| "'paths' entries must be strings".to_owned())
                                })
                                .collect::<Result<Vec<_>, _>>()
                        })
                        .transpose()?;
                    let subdir = args.get("subdir").and_then(Value::as_str);
                    config.read_workspace_markdown(explicit_paths.as_deref(), subdir)?
                };
            if owned.is_empty() {
                return Err("no Markdown files found to lint".to_owned());
            }
            let refs: Vec<(&str, &str)> = owned
                .iter()
                .map(|(p, s)| (p.as_str(), s.as_str()))
                .collect();
            let report = lint_workspace(&refs, &opts, &lint_opts).map_err(|e| e.to_string())?;
            if args.get("sarif").and_then(Value::as_bool).unwrap_or(false) {
                let pairs: Vec<(&str, &sorane_mark::LintReport)> = report
                    .files
                    .iter()
                    .map(|f| (f.path.as_str(), &f.report))
                    .collect();
                let sarif = sarif_log(&pairs);
                serde_json::to_string(&sarif).map_err(|e| e.to_string())
            } else {
                serde_json::to_string(&report).map_err(|e| e.to_string())
            }
        }
        other => Err(format!("unknown tool '{other}'")),
    }
}

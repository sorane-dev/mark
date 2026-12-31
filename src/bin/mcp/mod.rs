// SPDX-License-Identifier: MIT OR Apache-2.0

mod tools;

use std::{
    env, fs,
    io::{self, BufRead, Write},
    path::{Component, Path, PathBuf},
    process::ExitCode,
};

use serde::Deserialize;
use serde_json::{Value, json};
use sorane_mark::Audience;

const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_WALK_DEPTH: usize = 32;
const MAX_WORKSPACE_FILES: usize = 1024;
const MAX_WORKSPACE_TOTAL_BYTES: usize = 32 * 1024 * 1024;
const PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Debug, Clone)]
pub(super) struct ServerConfig {
    /// Optional root directory for reading files via `path` tool arguments.
    /// When `None`, filesystem reads are disabled completely (in-memory only).
    pub(super) root: Option<PathBuf>,
    /// Optional forced audience boundary overriding document front matter and per-call options.
    pub(super) forced_audience: Option<Audience>,
}

impl ServerConfig {
    pub(super) fn read_confined_file(&self, rel: &str) -> Result<String, String> {
        let root = self.root.as_ref().ok_or_else(|| {
            "file reading is disabled; pass `source` inline or start sorane-mcp with `--root DIR`"
                .to_owned()
        })?;
        let candidate = Path::new(rel);
        if candidate.is_absolute()
            || candidate.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(format!("path '{rel}' escapes configured root"));
        }
        let canonical_root = fs::canonicalize(root)
            .map_err(|e| format!("failed to resolve configured root: {e}"))?;
        let joined = canonical_root.join(candidate);
        let canonical =
            fs::canonicalize(&joined).map_err(|e| format!("failed to resolve '{rel}': {e}"))?;
        if !canonical.starts_with(&canonical_root) {
            return Err(format!("path '{rel}' escapes configured root"));
        }
        let meta = fs::metadata(&canonical).map_err(|e| format!("failed to stat '{rel}': {e}"))?;
        if !meta.is_file() {
            return Err(format!("path '{rel}' is not a regular file"));
        }
        if meta.len() > MAX_FILE_BYTES {
            return Err(format!(
                "file '{rel}' exceeds maximum allowed size ({MAX_FILE_BYTES} bytes)"
            ));
        }
        fs::read_to_string(&canonical).map_err(|e| format!("failed to read '{rel}': {e}"))
    }

    pub(super) fn list_confined_markdown_files(
        &self,
        subdir: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let root = self.root.as_ref().ok_or_else(|| {
            "workspace listing is disabled; start sorane-mcp with `--root DIR`".to_owned()
        })?;
        let canonical_root = fs::canonicalize(root)
            .map_err(|e| format!("failed to resolve configured root: {e}"))?;
        let start_dir = match subdir.map(str::trim).filter(|s| !s.is_empty() && *s != ".") {
            Some(rel) => {
                let candidate = Path::new(rel);
                if candidate.is_absolute()
                    || candidate.components().any(|c| {
                        matches!(
                            c,
                            Component::ParentDir | Component::RootDir | Component::Prefix(_)
                        )
                    })
                {
                    return Err(format!("subdir '{rel}' escapes configured root"));
                }
                let canonical = fs::canonicalize(canonical_root.join(candidate))
                    .map_err(|e| format!("failed to resolve subdir '{rel}': {e}"))?;
                if !canonical.starts_with(&canonical_root) {
                    return Err(format!("subdir '{rel}' escapes configured root"));
                }
                if !canonical.is_dir() {
                    return Err(format!("subdir '{rel}' is not a directory"));
                }
                canonical
            }
            None => canonical_root.clone(),
        };

        let mut files = Vec::new();
        walk_markdown_confined(&canonical_root, &start_dir, 0, &mut files)?;
        files.sort();
        Ok(files)
    }

    pub(super) fn read_workspace_markdown(
        &self,
        paths: Option<&[String]>,
        subdir: Option<&str>,
    ) -> Result<Vec<(String, String)>, String> {
        let rel_paths = match paths {
            Some(list) if !list.is_empty() => {
                if list.len() > MAX_WORKSPACE_FILES {
                    return Err(format!(
                        "workspace file list exceeds limit ({MAX_WORKSPACE_FILES} files)"
                    ));
                }
                list.to_vec()
            }
            _ => self.list_confined_markdown_files(subdir)?,
        };
        let mut total_bytes = 0usize;
        let mut out = Vec::with_capacity(rel_paths.len());
        for rel in rel_paths {
            let content = self.read_confined_file(&rel)?;
            total_bytes = total_bytes.saturating_add(content.len());
            if total_bytes > MAX_WORKSPACE_TOTAL_BYTES {
                return Err(format!(
                    "workspace total size exceeds limit ({MAX_WORKSPACE_TOTAL_BYTES} bytes)"
                ));
            }
            out.push((rel, content));
        }
        Ok(out)
    }
}

fn walk_markdown_confined(
    canonical_root: &Path,
    dir: &Path,
    depth: usize,
    out: &mut Vec<String>,
) -> Result<(), String> {
    if depth > MAX_WALK_DEPTH {
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("failed to read directory: {e}"))?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    entries.sort();

    for path in entries {
        if out.len() >= MAX_WORKSPACE_FILES {
            break;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(name, ".git" | "target" | "node_modules" | ".sorane-cache") {
                continue;
            }
            walk_markdown_confined(canonical_root, &path, depth + 1, out)?;
        } else if meta.is_file() {
            let is_md = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown"));
            if is_md && let Ok(rel) = path.strip_prefix(canonical_root) {
                let norm = rel.to_string_lossy().replace('\\', "/");
                out.push(norm);
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

fn parse_cli() -> Result<Option<ServerConfig>, String> {
    let mut root: Option<PathBuf> = None;
    let mut forced_audience: Option<Audience> = None;
    let mut args = env::args_os().skip(1);

    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!(
                    "sorane-mcp — Pure-Rust offline Model Context Protocol (MCP) server for soraneMark\n\n\
                     Usage: sorane-mcp [--root DIR] [--audience external|internal]\n\n\
                     Options:\n  \
                       --root DIR                 Allow tools to read Markdown files strictly confined within DIR\n  \
                       --audience external|internal  Force audience boundary across all tool calls (recommended: external)\n  \
                       -h, --help                 Show this help message"
                );
                return Ok(None);
            }
            Some("--root") => {
                let raw = args.next().ok_or("--root requires a directory path")?;
                let path = PathBuf::from(raw);
                if !path.is_dir() {
                    return Err(format!(
                        "--root path '{}' does not exist or is not a directory",
                        path.display()
                    ));
                }
                root = Some(path);
            }
            Some("--audience") => {
                let raw = args
                    .next()
                    .ok_or("--audience requires external or internal")?;
                let value = raw.to_str().ok_or("--audience value must be valid UTF-8")?;
                forced_audience = Some(match value {
                    "external" => Audience::External,
                    "internal" => Audience::Internal,
                    other => {
                        return Err(format!(
                            "unknown --audience '{other}'; expected 'external' or 'internal'"
                        ));
                    }
                });
            }
            Some(flag) => return Err(format!("unexpected argument '{flag}'")),
            None => return Err("non-UTF-8 argument".to_owned()),
        }
    }

    Ok(Some(ServerConfig {
        root,
        forced_audience,
    }))
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn rpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    })
}

fn handle_request(config: &ServerConfig, req: JsonRpcRequest) -> Option<Value> {
    let is_notification = req.id.is_none();
    let id = req.id.unwrap_or(Value::Null);

    match req.method.as_str() {
        "initialize" => {
            if is_notification {
                return None;
            }
            let client_version = req
                .params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL_VERSION);
            let negotiated = if client_version.is_empty() {
                PROTOCOL_VERSION
            } else {
                client_version
            };
            Some(rpc_result(
                id,
                json!({
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "sorane-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": "Offline, deterministic Markdown publishing, linting, semantic specification extraction, FEEL decision verification, and audience-safe RAG chunking powered by sorane-mark."
                }),
            ))
        }
        "notifications/initialized" | "notifications/cancelled" => None,
        "ping" => {
            if is_notification {
                None
            } else {
                Some(rpc_result(id, json!({})))
            }
        }
        "tools/list" => {
            if is_notification {
                return None;
            }
            Some(rpc_result(
                id,
                json!({ "tools": tools::tool_definitions() }),
            ))
        }
        "tools/call" => {
            if is_notification {
                return None;
            }
            let Some(name) = req.params.get("name").and_then(Value::as_str) else {
                return Some(rpc_error(id, -32602, "missing tool name in params.name"));
            };
            let arguments = req
                .params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let outcome = tools::call_tool(config, name, &arguments);
            Some(rpc_result(id, outcome))
        }
        other => {
            if is_notification {
                None
            } else {
                Some(rpc_error(id, -32601, format!("method not found: {other}")))
            }
        }
    }
}

fn read_bounded_line<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> io::Result<Option<usize>> {
    buf.clear();
    let mut total = 0usize;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if total == 0 {
                return Ok(None);
            }
            return Ok(Some(total));
        }
        let newline_pos = available.iter().position(|&b| b == b'\n');
        let take = newline_pos.map_or(available.len(), |idx| idx + 1);
        if total + take > MAX_MESSAGE_BYTES {
            // Drain until newline or EOF so the stream stays synchronized.
            let mut drained = take;
            reader.consume(take);
            if newline_pos.is_none() {
                loop {
                    let rem = reader.fill_buf()?;
                    if rem.is_empty() {
                        break;
                    }
                    if let Some(pos) = rem.iter().position(|&b| b == b'\n') {
                        reader.consume(pos + 1);
                        break;
                    }
                    let n = rem.len();
                    drained = drained.saturating_add(n);
                    reader.consume(n);
                }
            }
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("JSON-RPC message exceeded {MAX_MESSAGE_BYTES} bytes ({drained}+ bytes)"),
            ));
        }
        buf.extend_from_slice(&available[..take]);
        reader.consume(take);
        total += take;
        if newline_pos.is_some() {
            return Ok(Some(total));
        }
    }
}

pub(crate) fn main() -> ExitCode {
    let config = match parse_cli() {
        Ok(Some(cfg)) => cfg,
        Ok(None) => return ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("sorane-mcp: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = io::BufWriter::new(stdout.lock());
    let mut line_buf = Vec::new();

    loop {
        match read_bounded_line(&mut reader, &mut line_buf) {
            Ok(None) => break,
            Ok(Some(_)) => {
                let text = match std::str::from_utf8(&line_buf) {
                    Ok(s) => s.trim(),
                    Err(_) => {
                        let err = rpc_error(Value::Null, -32700, "invalid UTF-8 input");
                        if writeln!(writer, "{err}").is_err() || writer.flush().is_err() {
                            return ExitCode::FAILURE;
                        }
                        continue;
                    }
                };
                if text.is_empty() {
                    continue;
                }
                let response = match serde_json::from_str::<JsonRpcRequest>(text) {
                    Ok(req) => handle_request(&config, req),
                    Err(e) => Some(rpc_error(Value::Null, -32700, format!("parse error: {e}"))),
                };
                if let Some(resp) = response
                    && (writeln!(writer, "{resp}").is_err() || writer.flush().is_err())
                {
                    return ExitCode::FAILURE;
                }
            }
            Err(e) => {
                let err = rpc_error(Value::Null, -32600, e.to_string());
                if writeln!(writer, "{err}").is_err() || writer.flush().is_err() {
                    return ExitCode::FAILURE;
                }
            }
        }
    }

    ExitCode::SUCCESS
}

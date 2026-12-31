// SPDX-License-Identifier: MIT OR Apache-2.0

mod args;
mod html;
mod pdf_export;
mod snapshot;
#[cfg(test)]
mod tests;

use std::{
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

use serde::Deserialize;
use sorane_mark::{DiskFenceCache, RenderOptions};
use subtle::ConstantTimeEq;
use tiny_http::{Header, Method, Response, Server};
use zeroize::{Zeroize, Zeroizing};

use args::{ParsedArgs, USAGE, parse_args};
use html::{build_page_html_mode, build_preview_css};
use snapshot::{Snapshot, is_markdown_preview_path, parse_document_query};

use crate::cli_support::{CliResult, options, paths, project_config, theme};

const MAX_SYNC_BODY_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Default)]
struct SyncState {
    seq: u64,
    scroll_seq: u64,
    scroll_line: Option<usize>,
    shutdown: bool,
}

type SyncHub = Arc<(Mutex<SyncState>, Condvar)>;

struct SseReader {
    hub: SyncHub,
    last_seq: u64,
    last_scroll_seq: u64,
    buf: Vec<u8>,
    pos: usize,
    sent_header: bool,
}

impl SseReader {
    fn new(hub: SyncHub) -> Self {
        let (seq, scroll_seq) = {
            let guard = hub.0.lock().unwrap_or_else(|p| p.into_inner());
            (guard.seq, guard.scroll_seq)
        };
        Self {
            hub,
            last_seq: seq,
            last_scroll_seq: scroll_seq,
            buf: Vec::new(),
            pos: 0,
            sent_header: false,
        }
    }
}

impl Read for SseReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos < self.buf.len() {
            let n = (self.buf.len() - self.pos).min(out.len());
            out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
            self.pos += n;
            return Ok(n);
        }
        self.buf.clear();
        self.pos = 0;

        if !self.sent_header {
            self.sent_header = true;
            self.buf.extend_from_slice(b": connected\n\n");
        } else {
            let mut guard = self.hub.0.lock().unwrap_or_else(|p| p.into_inner());
            if guard.shutdown {
                return Ok(0);
            }
            if guard.seq == self.last_seq && guard.scroll_seq == self.last_scroll_seq {
                let (next_guard, _) = self
                    .hub
                    .1
                    .wait_timeout(guard, Duration::from_secs(15))
                    .unwrap_or_else(|p| p.into_inner());
                guard = next_guard;
            }
            if guard.shutdown {
                return Ok(0);
            }
            let mut emitted = false;
            if guard.seq != self.last_seq {
                self.last_seq = guard.seq;
                self.buf.extend_from_slice(
                    format!("event: update\ndata: {{\"seq\":{}}}\n\n", self.last_seq).as_bytes(),
                );
                emitted = true;
            }
            if guard.scroll_seq != self.last_scroll_seq {
                self.last_scroll_seq = guard.scroll_seq;
                if let Some(line) = guard.scroll_line {
                    self.buf.extend_from_slice(
                        format!("event: scroll\ndata: {{\"line\":{line}}}\n\n").as_bytes(),
                    );
                    emitted = true;
                }
            }
            if !emitted {
                self.buf.extend_from_slice(b": ping\n\n");
            }
        }

        let n = self.buf.len().min(out.len());
        out[..n].copy_from_slice(&self.buf[..n]);
        self.pos = n;
        Ok(n)
    }
}

#[derive(Deserialize)]
struct SyncPayload {
    path: Option<String>,
    text: Option<String>,
    line: Option<usize>,
}

fn resolve_sync_path(workspace_canon: &Path, raw: &str) -> Result<PathBuf, &'static str> {
    let candidate = Path::new(raw);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        workspace_canon.join(candidate)
    };
    let canon = fs::canonicalize(&joined).map_err(|_| "sync path does not exist")?;
    if !canon.starts_with(workspace_canon) {
        return Err("sync path outside workspace");
    }
    if !canon.is_file() {
        return Err("sync path is not a regular file");
    }
    Ok(canon)
}

fn secret() -> CliResult<Zeroizing<String>> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)?;
    let value = u128::from_le_bytes(bytes);
    bytes.zeroize();
    Ok(Zeroizing::new(format!("{value:032x}")))
}

pub(super) fn ct_token_eq(expected: &str, actual: &str) -> bool {
    bool::from(expected.as_bytes().ct_eq(actual.as_bytes()))
}

pub(super) fn split_capability_route<'a>(
    req_path: &'a str,
    expected_token: &str,
) -> Option<&'a str> {
    let stripped = req_path.strip_prefix('/')?;
    let (candidate, rest) = stripped.split_once('/')?;
    if ct_token_eq(expected_token, candidate) {
        Some(rest)
    } else {
        None
    }
}

pub(super) fn is_allowed_origin(origin: Option<&str>, host: &str) -> bool {
    match origin {
        None => true,
        Some(val) => {
            let expected = format!("http://{host}");
            val.trim() == expected
        }
    }
}

pub(super) fn build_preview_csp(nonce: &str) -> String {
    format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'self'; img-src data:; connect-src 'self'; frame-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"
    )
}

pub(super) fn prefers_markdown(accept: Option<&str>) -> bool {
    let Some(header) = accept else {
        return false;
    };
    let mut md_q = 0.0_f32;
    let mut html_q = 0.0_f32;
    for raw_item in header.split(',') {
        let mut parts = raw_item.split(';');
        let Some(media_type) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let mut q = 1.0_f32;
        for param in parts {
            let trimmed = param.trim();
            if let Some((k, v)) = trimmed.split_once('=')
                && k.trim().eq_ignore_ascii_case("q")
            {
                let parsed = v.trim().parse::<f32>();
                q = match parsed {
                    Ok(val) if val.is_finite() && (0.0..=1.0).contains(&val) => val,
                    _ => 0.0,
                };
                break;
            }
        }
        if media_type.eq_ignore_ascii_case("text/markdown")
            || media_type.eq_ignore_ascii_case("text/x-markdown")
        {
            md_q = md_q.max(q);
        } else if media_type.eq_ignore_ascii_case("text/html")
            || media_type.eq_ignore_ascii_case("application/xhtml+xml")
        {
            html_q = html_q.max(q);
        }
    }
    md_q > 0.0 && md_q >= html_q
}

pub(crate) fn run() -> CliResult<()> {
    let parsed = match parse_args(env::args_os().skip(1), env::var_os("ZED_FILE"))? {
        ParsedArgs::Help => {
            println!("{USAGE}");
            return Ok(());
        }
        ParsedArgs::Run(cli) => cli,
    };
    if !fs::metadata(&parsed.input)?.is_file() {
        return Err("expected a regular file".into());
    }
    let start_dir = paths::parent_dir_or_dot(&parsed.input);
    let workspace_root = parsed
        .workspace_dir
        .clone()
        .unwrap_or_else(|| start_dir.to_path_buf());
    let workspace_canon = fs::canonicalize(&workspace_root)?;
    let loaded_cfg = project_config::load_project_config_with_profile(
        parsed.config_file.as_deref(),
        parsed.no_config,
        parsed.profile.as_deref(),
        start_dir,
    )?;
    let cli_options = parsed
        .options_file
        .as_ref()
        .map(|path| -> CliResult<RenderOptions> { Ok(serde_json::from_slice(&fs::read(path)?)?) })
        .transpose()?;
    let mut options = options::assemble_render_options(
        cli_options,
        loaded_cfg.as_ref(),
        parsed.highlight,
        &parsed.targets,
        &parsed.vars_files,
    )?;
    if parsed.allow_safe_html {
        options.allow_safe_html = true;
    }
    let theme = theme::resolve_loaded_theme(
        parsed.theme_file.as_deref(),
        None,
        None,
        parsed.token_file.as_ref(),
        loaded_cfg.as_ref(),
        false,
    )?;
    let eff_cache_dir = options::resolve_cache_dir(
        parsed.no_cache,
        parsed.cache_dir.as_deref(),
        loaded_cfg.as_ref(),
    )?;
    let eff_include_dir =
        options::resolve_include_dir(parsed.include_dir.as_deref(), loaded_cfg.as_ref())?;

    let mut active_input = parsed.input.clone();
    let mut has_overlay = false;
    let include_watch_for = |input: &Path| -> Option<(PathBuf, bool)> {
        if is_markdown_preview_path(input) {
            if let Some(ref dir) = eff_include_dir {
                Some((dir.clone(), true))
            } else {
                Some((paths::parent_dir_or_dot(input).to_path_buf(), false))
            }
        } else {
            None
        }
    };

    let disk_cache = match eff_cache_dir {
        Some(dir) => Some(DiskFenceCache::open(dir)?),
        None => None,
    };
    let mut snapshot = Snapshot::with_cache(disk_cache);
    let initial_watch = include_watch_for(&active_input);
    snapshot.update_with_includes(
        &active_input,
        initial_watch.as_ref().map(|(d, e)| (d.as_path(), *e)),
        &options,
        &theme,
    );
    let server = Server::http("127.0.0.1:0")?;
    let host = server.server_addr().to_string();
    let token = secret()?;
    let root = format!("/{}/", token.as_str());
    let publication = parsed
        .publication_checker
        .as_ref()
        .zip(parsed.publication_policy.as_ref())
        .map(|(checker, policy)| pdf_export::PublicationCheck {
            checker: checker.clone(),
            policy: policy.clone(),
        });
    let pdf_config = pdf_export::PdfExportConfig {
        typeset_bin: parsed.typeset_bin.clone(),
        page_size: parsed.pdf_page_size.clone(),
        writing_mode: parsed.pdf_writing_mode.clone(),
        standard: parsed.pdf_standard.clone(),
        attachments: parsed.pdf_attachments.clone(),
        fonts: parsed.pdf_fonts.clone(),
    };
    let nonce = secret()?;
    let page = build_page_html_mode(
        parsed.watch,
        parsed.editor_sync,
        publication.is_some(),
        nonce.as_str(),
        theme.as_ref(),
    );
    let stylesheet = build_preview_css(theme.as_ref());
    let policy = build_preview_csp(nonce.as_str());
    let hub: SyncHub = Arc::new((Mutex::new(SyncState::default()), Condvar::new()));
    let url = format!("http://{host}{root}");
    println!("{url}");
    eprintln!("Serving {} until Ctrl+C", parsed.input.display());
    if parsed.launch
        && let Err(err) = open::that(&url)
    {
        eprintln!("Unable to launch browser ({err}). Open the URL above.");
    }

    for mut req in server.incoming_requests() {
        let header = |name: &'static str| {
            req.headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
        };
        let host_ok = {
            let mut hosts = req.headers().iter().filter(|h| h.field.equiv("Host"));
            hosts.next().is_some_and(|h| h.value.as_str() == host) && hosts.next().is_none()
        };
        let (req_path, req_query) = req.url().split_once('?').unwrap_or((req.url(), ""));
        let method = req.method().clone();
        if !host_ok || !is_allowed_origin(header("Origin"), &host) {
            let _ = req.respond(Response::from_string("").with_status_code(403));
            continue;
        }
        let Some(route) = split_capability_route(req_path, token.as_str()) else {
            let status = if method == Method::Get { 404 } else { 403 };
            let _ = req.respond(Response::from_string("").with_status_code(status));
            continue;
        };
        if route == "events" && method == Method::Get {
            const MAX_SSE_CLIENTS: usize = 32;
            static ACTIVE_SSE: std::sync::atomic::AtomicUsize =
                std::sync::atomic::AtomicUsize::new(0);
            let prev = ACTIVE_SSE.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            if prev >= MAX_SSE_CLIENTS {
                ACTIVE_SSE.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                let _ = req.respond(Response::from_string("").with_status_code(503));
                continue;
            }
            struct SseGuard;
            impl Drop for SseGuard {
                fn drop(&mut self) {
                    ACTIVE_SSE.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
                }
            }
            let reader = SseReader::new(Arc::clone(&hub));
            let headers = [
                ("Content-Type", "text/event-stream; charset=utf-8"),
                ("Cache-Control", "no-cache"),
                ("X-Content-Type-Options", "nosniff"),
                ("Referrer-Policy", "no-referrer"),
                ("Content-Security-Policy", policy.as_str()),
            ]
            .into_iter()
            .filter_map(|(k, v)| Header::from_bytes(k, v).ok())
            .collect();
            let res = Response::new(tiny_http::StatusCode(200), headers, reader, None, None);
            std::thread::spawn(move || {
                let _guard = SseGuard;
                let _ = req.respond(res);
            });
            continue;
        }
        let add_opt_header = |mut res: Response<std::io::Cursor<Vec<u8>>>,
                              key: &str,
                              val: &str|
         -> Response<std::io::Cursor<Vec<u8>>> {
            if let Ok(h) = Header::from_bytes(key, val) {
                res.add_header(h);
            }
            res
        };
        let mut response = if route == "sync" && method == Method::Post {
            let content_type_ok = header("Content-Type").is_some_and(|v| {
                v.trim()
                    .to_ascii_lowercase()
                    .starts_with("application/json")
            });
            let cross_site = header("Sec-Fetch-Site")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("cross-site"));
            if !parsed.editor_sync || !content_type_ok || cross_site {
                Response::from_string("").with_status_code(403)
            } else {
                let mut body = Vec::new();
                let read_res = req
                    .as_reader()
                    .take(MAX_SYNC_BODY_BYTES + 1)
                    .read_to_end(&mut body);
                if read_res.is_err() || body.len() as u64 > MAX_SYNC_BODY_BYTES {
                    add_opt_header(
                        Response::from_string("{\"error\":\"sync payload too large\"}")
                            .with_status_code(413),
                        "Content-Type",
                        "application/json",
                    )
                } else {
                    match serde_json::from_slice::<SyncPayload>(&body) {
                        Ok(payload) => {
                            let path_check = match payload.path.as_deref() {
                                Some(raw) => resolve_sync_path(&workspace_canon, raw).map(Some),
                                None => Ok(None),
                            };
                            match path_check {
                                Err(msg) => add_opt_header(
                                    Response::from_string(
                                        serde_json::json!({ "error": msg }).to_string(),
                                    )
                                    .with_status_code(403),
                                    "Content-Type",
                                    "application/json",
                                ),
                                Ok(new_path) => {
                                    let mut doc_changed = false;
                                    if let Some(p) = new_path
                                        && p != active_input
                                    {
                                        active_input = p;
                                        doc_changed = true;
                                    }
                                    let watch_owned = include_watch_for(&active_input);
                                    let watch_ref =
                                        watch_owned.as_ref().map(|(d, e)| (d.as_path(), *e));
                                    if let Some(text) = payload.text {
                                        has_overlay = true;
                                        snapshot.update_from_overlay(
                                            &active_input,
                                            &text,
                                            watch_ref,
                                            &options,
                                            &theme,
                                        );
                                        doc_changed = true;
                                    } else if doc_changed {
                                        has_overlay = false;
                                        snapshot.update_with_includes(
                                            &active_input,
                                            watch_ref,
                                            &options,
                                            &theme,
                                        );
                                    }
                                    let seq = {
                                        let mut guard =
                                            hub.0.lock().unwrap_or_else(|p| p.into_inner());
                                        if doc_changed {
                                            guard.seq += 1;
                                        }
                                        if let Some(line) = payload.line {
                                            guard.scroll_line = Some(line);
                                            guard.scroll_seq += 1;
                                        }
                                        hub.1.notify_all();
                                        guard.seq
                                    };
                                    add_opt_header(
                                        Response::from_string(
                                            serde_json::json!({ "ok": true, "seq": seq })
                                                .to_string(),
                                        ),
                                        "Content-Type",
                                        "application/json",
                                    )
                                }
                            }
                        }
                        Err(err) => add_opt_header(
                            Response::from_string(
                                serde_json::json!({ "error": err.to_string() }).to_string(),
                            )
                            .with_status_code(400),
                            "Content-Type",
                            "application/json",
                        ),
                    }
                }
            }
        } else if method != Method::Get {
            Response::from_string("").with_status_code(403)
        } else if route == "preview.css" {
            add_opt_header(
                Response::from_string(stylesheet.clone()),
                "Content-Type",
                "text/css; charset=utf-8",
            )
        } else if route.is_empty() {
            if prefers_markdown(header("Accept")) {
                let view = parse_document_query(req_query);
                if parsed.watch && !has_overlay {
                    let watch_owned = include_watch_for(&active_input);
                    let watch_ref = watch_owned.as_ref().map(|(d, e)| (d.as_path(), *e));
                    snapshot.update_with_includes(&active_input, watch_ref, &options, &theme);
                }
                match snapshot.render_markdown_for_view(&active_input, &options, &view) {
                    Ok((md, tokens, tag)) => {
                        if header("If-None-Match") == Some(&tag) {
                            let res = add_opt_header(
                                Response::from_string("").with_status_code(304),
                                "Vary",
                                "Accept",
                            );
                            add_opt_header(res, "ETag", &tag)
                        } else {
                            let res = Response::from_string(md);
                            let res =
                                add_opt_header(res, "Content-Type", "text/markdown; charset=utf-8");
                            let res = add_opt_header(res, "Vary", "Accept");
                            let res = add_opt_header(res, "X-Markdown-Tokens", &tokens.to_string());
                            add_opt_header(res, "ETag", &tag)
                        }
                    }
                    Err(err) => {
                        let res = Response::from_string(err).with_status_code(500);
                        let res = add_opt_header(res, "Content-Type", "text/plain; charset=utf-8");
                        add_opt_header(res, "Vary", "Accept")
                    }
                }
            } else {
                let res = add_opt_header(
                    Response::from_string(page.clone()),
                    "Content-Type",
                    "text/html; charset=utf-8",
                );
                add_opt_header(res, "Vary", "Accept")
            }
        } else if route == "document" {
            let view = parse_document_query(req_query);
            if parsed.watch && !has_overlay {
                let watch_owned = include_watch_for(&active_input);
                let watch_ref = watch_owned.as_ref().map(|(d, e)| (d.as_path(), *e));
                snapshot.update_with_includes(&active_input, watch_ref, &options, &theme);
            }
            let (body, tag) = snapshot.render_for_view(&active_input, &options, &theme, &view);
            if header("If-None-Match") == Some(&tag) {
                Response::from_string("").with_status_code(304)
            } else {
                let res = add_opt_header(
                    Response::from_string(body),
                    "Content-Type",
                    "application/json",
                );
                add_opt_header(res, "ETag", &tag)
            }
        } else if route == "layout.json"
            || route == "export.pdf"
            || (route == "export-public.pdf" && publication.is_some())
        {
            let check = publication
                .as_ref()
                .filter(|_| route == "export-public.pdf");
            if parsed.watch && !has_overlay {
                let watch_owned = include_watch_for(&active_input);
                let watch_ref = watch_owned.as_ref().map(|(d, e)| (d.as_path(), *e));
                snapshot.update_with_includes(&active_input, watch_ref, &options, &theme);
            }
            let (view, q_page_size, q_writing_mode) = pdf_export::parse_pdf_query(req_query);
            match pdf_export::resolve_typeset_binary(pdf_config.typeset_bin.as_deref()) {
                None => add_opt_header(
                    Response::from_string(
                        serde_json::json!({
                            "error": "sorane-typeset binary not found; build it with `cargo build -p sorane-typeset --features cli` or pass --typeset-bin PATH"
                        })
                        .to_string(),
                    )
                    .with_status_code(503),
                    "Content-Type",
                    "application/json",
                ),
                Some(bin) => {
                    let eff_page_size = q_page_size
                        .as_deref()
                        .or(pdf_config.page_size.as_deref());
                    let eff_wm = pdf_export::resolve_writing_mode(
                        q_writing_mode
                            .as_deref()
                            .or(pdf_config.writing_mode.as_deref()),
                    );
                    match snapshot.render_standalone_html_for_view(
                        &active_input,
                        &options,
                        &theme,
                        &view,
                        pdf_export::PdfPageStyle {
                            size: eff_page_size,
                            writing_mode: eff_wm,
                            checked: check.is_some(),
                        },
                    ) {
                        Ok((html, _)) if route == "layout.json" => {
                            match pdf_export::layout_report(&bin, &html, &pdf_config) {
                                Ok(bytes) => {
                                    let res = add_opt_header(
                                        Response::from_data(bytes),
                                        "Content-Type",
                                        "application/json",
                                    );
                                    add_opt_header(res, "Cache-Control", "no-store")
                                }
                                Err(e) => Response::from_string(e).with_status_code(500),
                            }
                        }
                        Ok((html, title)) => {
                            match pdf_export::export_standalone_html_to_pdf(
                                &bin,
                                &html,
                                title.as_deref(),
                                &pdf_config,
                                check,
                            ) {
                                Ok(pdf_bytes) => {
                                    let filename = if check.is_some() {
                                        "document-public.pdf".to_owned()
                                    } else {
                                        pdf_export::sanitize_pdf_filename(&active_input)
                                    };
                                    let res = add_opt_header(
                                        Response::from_data(pdf_bytes),
                                        "Content-Type",
                                        "application/pdf",
                                    );
                                    add_opt_header(
                                        res,
                                        "Content-Disposition",
                                        &format!("attachment; filename=\"{filename}\""),
                                    )
                                }
                                Err(err) => add_opt_header(
                                    Response::from_string(err).with_status_code(500),
                                    "Content-Type",
                                    "text/plain; charset=utf-8",
                                ),
                            }
                        }
                        Err(err) => add_opt_header(
                            Response::from_string(err).with_status_code(500),
                            "Content-Type",
                            "text/plain; charset=utf-8",
                        ),
                    }
                }
            }
        } else {
            Response::from_string("").with_status_code(404)
        };
        for (key, value) in [
            ("Cache-Control", "no-store"),
            ("Referrer-Policy", "no-referrer"),
            ("X-Content-Type-Options", "nosniff"),
            ("Content-Security-Policy", policy.as_str()),
        ] {
            if let Ok(h) = Header::from_bytes(key, value) {
                response.add_header(h);
            }
        }
        if let Err(e) = req.respond(response) {
            eprintln!("Preview connection: {e}");
        }
    }
    let mut guard = hub.0.lock().unwrap_or_else(|p| p.into_inner());
    guard.shutdown = true;
    hub.1.notify_all();
    Ok(())
}

#[cfg(test)]
pub(super) fn resolve_sync_path_for_test(
    workspace_canon: &Path,
    raw: &str,
) -> Result<PathBuf, &'static str> {
    resolve_sync_path(workspace_canon, raw)
}

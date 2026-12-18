// SPDX-License-Identifier: MIT OR Apache-2.0

mod args;
mod html;
mod snapshot;
#[cfg(test)]
mod tests;

use std::{env, fs, path::PathBuf};

use sorane_mark::{DiskFenceCache, RenderOptions};
use tiny_http::{Header, Method, Response, Server};

use args::{ParsedArgs, USAGE, parse_args};
use html::build_page_html_mode;
use snapshot::{Snapshot, is_markdown_preview_path, parse_document_query};

use crate::cli_support::{CliResult, options, paths, project_config, theme};

fn secret() -> CliResult<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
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
    let options = options::assemble_render_options(
        cli_options,
        loaded_cfg.as_ref(),
        parsed.highlight,
        &parsed.targets,
        &parsed.vars_files,
    )?;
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
    let include_watch_owned: Option<(PathBuf, bool)> = if is_markdown_preview_path(&parsed.input) {
        if let Some(dir) = eff_include_dir {
            Some((dir, true))
        } else {
            Some((start_dir.to_path_buf(), false))
        }
    } else {
        None
    };
    let include_watch = include_watch_owned
        .as_ref()
        .map(|(dir, explicit)| (dir.as_path(), *explicit));

    let disk_cache = match eff_cache_dir {
        Some(dir) => Some(DiskFenceCache::open(dir)?),
        None => None,
    };
    let mut snapshot = Snapshot::with_cache(disk_cache);
    snapshot.update_with_includes(&parsed.input, include_watch, &options, &theme);
    let server = Server::http("127.0.0.1:0")?;
    let host = server.server_addr().to_string();
    let root = format!("/{}/", secret()?);
    let data = format!("{root}document");
    let nonce = secret()?;
    let page = build_page_html_mode(parsed.watch, &nonce, theme.as_ref());
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; img-src data:; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"
    );
    let url = format!("http://{host}{root}");
    println!("{url}");
    eprintln!("Serving {} until Ctrl+C", parsed.input.display());
    if parsed.launch
        && let Err(err) = open::that(&url)
    {
        eprintln!("Unable to launch browser ({err}). Open the URL above.");
    }

    for req in server.incoming_requests() {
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
        let mut response = if req.method() != &Method::Get || !host_ok {
            Response::from_string("").with_status_code(403)
        } else if req_path == root {
            if prefers_markdown(header("Accept")) {
                let view = parse_document_query(req_query);
                if parsed.watch {
                    snapshot.update_with_includes(&parsed.input, include_watch, &options, &theme);
                }
                match snapshot.render_markdown_for_view(&parsed.input, &options, &view) {
                    Ok((md, tokens, tag)) => {
                        if header("If-None-Match") == Some(&tag) {
                            let mut res = Response::from_string("").with_status_code(304);
                            res.add_header(Header::from_bytes("Vary", "Accept").unwrap());
                            if let Ok(etag) = Header::from_bytes("ETag", tag) {
                                res.add_header(etag);
                            }
                            res
                        } else {
                            let mut res = Response::from_string(md)
                                .with_header(
                                    Header::from_bytes(
                                        "Content-Type",
                                        "text/markdown; charset=utf-8",
                                    )
                                    .unwrap(),
                                )
                                .with_header(Header::from_bytes("Vary", "Accept").unwrap())
                                .with_header(
                                    Header::from_bytes("X-Markdown-Tokens", tokens.to_string())
                                        .unwrap(),
                                );
                            if let Ok(etag) = Header::from_bytes("ETag", tag) {
                                res.add_header(etag);
                            }
                            res
                        }
                    }
                    Err(err) => Response::from_string(err)
                        .with_status_code(500)
                        .with_header(
                            Header::from_bytes("Content-Type", "text/plain; charset=utf-8")
                                .unwrap(),
                        )
                        .with_header(Header::from_bytes("Vary", "Accept").unwrap()),
                }
            } else {
                Response::from_string(page.clone())
                    .with_header(
                        Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap(),
                    )
                    .with_header(Header::from_bytes("Vary", "Accept").unwrap())
            }
        } else if req_path == data {
            let view = parse_document_query(req_query);
            if parsed.watch {
                snapshot.update_with_includes(&parsed.input, include_watch, &options, &theme);
            }
            let (body, tag) = snapshot.render_for_view(&parsed.input, &options, &theme, &view);
            if header("If-None-Match") == Some(&tag) {
                Response::from_string("").with_status_code(304)
            } else {
                let mut res = Response::from_string(body)
                    .with_header(Header::from_bytes("Content-Type", "application/json").unwrap());
                if let Ok(etag) = Header::from_bytes("ETag", tag) {
                    res.add_header(etag);
                }
                res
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
            response.add_header(Header::from_bytes(key, value).unwrap());
        }
        if let Err(e) = req.respond(response) {
            eprintln!("Preview connection: {e}");
        }
    }
    Ok(())
}

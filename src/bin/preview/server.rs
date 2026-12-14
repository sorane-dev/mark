// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{PreviewFormat, RenderOptions, preview, render};
use std::{
    env,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};
use tiny_http::{Header, Method, Response, Server};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const USAGE: &str =
    "Usage: sorane-preview [--watch] [--no-open] [--options FILE] ([--] FILE | --zed-file)
Serve a snapshot on loopback until Ctrl+C. With --watch, reload saved changes.";

fn render_file(path: &Path, options: &RenderOptions) -> Result<(String, String)> {
    let source = fs::read_to_string(path)?;
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if let Some(format) = PreviewFormat::from_name(&ext) {
        return Ok((preview(&source, format)?.html, String::new()));
    }
    let doc = render(&source, options)?;
    let warnings = doc
        .diagnostics
        .iter()
        .map(|d| format!("{:?} (byte {})", d.kind, d.offset))
        .collect::<Vec<_>>()
        .join(", ");
    Ok((doc.html, warnings))
}

#[derive(Default)]
struct Snapshot {
    stamp: Option<(SystemTime, u64)>,
    revision: u64,
    json: String,
}

impl Snapshot {
    fn update(&mut self, path: &Path, options: &RenderOptions) {
        let stamp = fs::metadata(path)
            .and_then(|m| Ok((m.modified()?, m.len())))
            .ok();
        if stamp.is_some() && stamp == self.stamp {
            return;
        }
        self.stamp = stamp;
        let (html, message) = match render_file(path, options) {
            Ok((html, message)) => (Some(html), message),
            Err(e) => {
                // Retry transient read failures even if the timestamp hasn't changed.
                if e.is::<io::Error>() {
                    self.stamp = None;
                }
                (None, e.to_string())
            }
        };
        let json = serde_json::json!({
            "name": path.file_name().unwrap_or_default().to_string_lossy(),
            "html": html, "message": message
        })
        .to_string();
        if json != self.json {
            self.revision += 1;
            self.json = json;
        }
    }
}

fn secret() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

pub fn run() -> Result<()> {
    let mut watch = false;
    let mut launch = true;
    let mut input = None;
    let mut flags = true;
    let mut options_file = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str().filter(|_| flags) {
            Some("--") => flags = false,
            Some("--zed-file") if input.is_none() => {
                input = Some(PathBuf::from(
                    env::var_os("ZED_FILE").ok_or("ZED_FILE is unset")?,
                ));
            }
            Some("--options") if options_file.is_none() => {
                options_file = Some(PathBuf::from(args.next().ok_or(USAGE)?));
            }
            Some("--watch") => watch = true,
            Some("--no-open") => launch = false,
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some(s) if s.starts_with('-') => return Err(USAGE.into()),
            _ if input.is_none() => input = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    let path = input.ok_or(USAGE)?;
    if !fs::metadata(&path)?.is_file() {
        return Err("expected a regular file".into());
    }
    let options = match options_file {
        Some(path) => serde_json::from_slice(&fs::read(path)?)?,
        None => RenderOptions::default(),
    };
    let mut snapshot = Snapshot::default();
    snapshot.update(&path, &options);
    let server = Server::http("127.0.0.1:0")?;
    let host = server.server_addr().to_string();
    let root = format!("/{}/", secret()?);
    let data = format!("{root}document");
    let nonce = secret()?;
    let page = include_str!("index.html")
        .replace("{{watch}}", if watch { "true" } else { "false" })
        .replace("{{nonce}}", &nonce)
        .replace("{{css}}", include_str!("../../../assets/sorane-mark.css"));
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; img-src data:; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"
    );
    let url = format!("http://{host}{root}");
    println!("{url}");
    eprintln!("Serving {} until Ctrl+C", path.display());
    if launch && let Err(err) = open::that(&url) {
        eprintln!("Unable to launch browser ({err}). Open the URL above.");
    }

    for req in server.incoming_requests() {
        let header = |name: &'static str| {
            req.headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
        };
        let mut response = if req.method() != &Method::Get || header("Host") != Some(&host) {
            Response::from_string("").with_status_code(403)
        } else if req.url() == root {
            Response::from_string(page.clone()).with_header(
                Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap(),
            )
        } else if req.url() == data {
            if watch {
                snapshot.update(&path, &options);
            }
            let tag = format!("\"{}\"", snapshot.revision);
            if header("If-None-Match") == Some(&tag) {
                Response::from_string("").with_status_code(304)
            } else {
                Response::from_string(snapshot.json.clone())
                    .with_header(Header::from_bytes("Content-Type", "application/json").unwrap())
                    .with_header(Header::from_bytes("ETag", tag).unwrap())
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

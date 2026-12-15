// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{
    MemoryFenceCache, PreviewFormat, RenderExtensions, RenderOptions, Theme, ThemeTokenSource,
    preview, render_with_extensions, render_with_theme_and_extensions,
};
use std::{
    env,
    error::Error,
    ffi::OsString,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};
use tiny_http::{Header, Method, Response, Server};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const USAGE: &str =
    "Usage: sorane-preview [--watch] [--no-open] [--config FILE | --no-config] [--options FILE]
                      [--theme FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]]
                      ([--] FILE | --zed-file)
Serve a snapshot on loopback until Ctrl+C. With --watch, reload saved changes.";

#[derive(Debug, PartialEq, Eq)]
struct CliArgs {
    watch: bool,
    launch: bool,
    input: PathBuf,
    config_file: Option<PathBuf>,
    no_config: bool,
    options_file: Option<PathBuf>,
    theme_file: Option<PathBuf>,
    token_file: Option<(bool, PathBuf)>,
}

#[derive(Debug, PartialEq, Eq)]
enum ParsedArgs {
    Help,
    Run(CliArgs),
}

fn parse_args<I>(args: I, zed_file: Option<OsString>) -> Result<ParsedArgs>
where
    I: IntoIterator<Item = OsString>,
{
    let mut watch = false;
    let mut launch = true;
    let mut input = None;
    let mut flags = true;
    let mut config_file = None;
    let mut no_config = false;
    let mut options_file = None;
    let mut theme_file = None;
    let mut token_file = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.to_str().filter(|_| flags) {
            Some("--") => flags = false,
            Some("--zed-file") if input.is_none() => {
                input = Some(PathBuf::from(zed_file.clone().ok_or("ZED_FILE is unset")?));
            }
            Some("--config") if config_file.is_none() => {
                config_file = Some(PathBuf::from(
                    iter.next().ok_or("--config requires a file")?,
                ));
            }
            Some("--no-config") => no_config = true,
            Some("--options") if options_file.is_none() => {
                options_file = Some(PathBuf::from(iter.next().ok_or(USAGE)?));
            }
            Some("--theme") if theme_file.is_none() => {
                theme_file = Some(PathBuf::from(iter.next().ok_or("--theme requires a file")?));
            }
            Some(flag @ ("--theme-tokens-css" | "--theme-tokens-json")) => {
                if token_file.is_some() {
                    return Err("pass only one external theme token file".into());
                }
                let file = PathBuf::from(iter.next().ok_or("theme token option requires a file")?);
                token_file = Some((flag == "--theme-tokens-css", file));
            }
            Some("--watch") => watch = true,
            Some("--no-open") => launch = false,
            Some("-h" | "--help") => return Ok(ParsedArgs::Help),
            Some(s) if s.starts_with('-') => return Err(USAGE.into()),
            _ if input.is_none() => input = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    if config_file.is_some() && no_config {
        return Err("--config and --no-config cannot be used together".into());
    }
    if theme_file.is_none() && token_file.is_some() {
        return Err("external theme tokens require --theme".into());
    }
    let input = input.ok_or(USAGE)?;
    Ok(ParsedArgs::Run(CliArgs {
        watch,
        launch,
        input,
        config_file,
        no_config,
        options_file,
        theme_file,
        token_file,
    }))
}

fn load_theme(
    theme_file: Option<&Path>,
    token_file: Option<&(bool, PathBuf)>,
) -> Result<Option<Theme>> {
    let Some(file) = theme_file else {
        if token_file.is_some() {
            return Err("external theme tokens require --theme".into());
        }
        return Ok(None);
    };
    let yaml = fs::read_to_string(file)?;
    let tokens = token_file
        .as_ref()
        .map(|(css, path)| fs::read_to_string(path).map(|text| (*css, text)))
        .transpose()?;
    let source = tokens.as_ref().map(|(css, text)| {
        if *css {
            ThemeTokenSource::Css(text)
        } else {
            ThemeTokenSource::Dtcg(text)
        }
    });
    Ok(Some(Theme::from_yaml_with_tokens(&yaml, source)?))
}

fn render_file(
    path: &Path,
    options: &RenderOptions,
    theme: Option<&Theme>,
    cache: &mut MemoryFenceCache,
) -> Result<(String, String)> {
    let source = fs::read_to_string(path)?;
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if let Some(format) = PreviewFormat::from_name(&ext) {
        let html = preview(&source, format)?.html;
        let html = match theme {
            Some(theme) => format!(
                "<div class=\"{}\">\n{html}</div>\n",
                theme.stylesheet().class_name
            ),
            None => html,
        };
        return Ok((html, String::new()));
    }
    let mut extensions = RenderExtensions::new().with_cache(cache);
    let doc = match theme {
        Some(theme) => {
            render_with_theme_and_extensions(&source, options, theme, &mut extensions)?.document
        }
        None => render_with_extensions(&source, options, &mut extensions)?,
    };
    let warnings = doc
        .diagnostics
        .iter()
        .map(|d| match d.message.as_deref() {
            Some(msg) if !msg.is_empty() => format!("{:?} (byte {}): {msg}", d.kind, d.offset),
            _ => format!("{:?} (byte {})", d.kind, d.offset),
        })
        .collect::<Vec<_>>()
        .join(", ");
    Ok((doc.html, warnings))
}

struct Snapshot {
    stamp: Option<(SystemTime, u64)>,
    revision: u64,
    json: String,
    cache: MemoryFenceCache,
}

impl Snapshot {
    fn new() -> Self {
        Self {
            stamp: None,
            revision: 0,
            json: String::new(),
            cache: MemoryFenceCache::with_max_entries(256),
        }
    }

    fn update(&mut self, path: &Path, options: &RenderOptions, theme: Option<&Theme>) {
        let stamp = fs::metadata(path)
            .and_then(|m| Ok((m.modified()?, m.len())))
            .ok();
        if stamp.is_some() && stamp == self.stamp {
            return;
        }
        self.stamp = stamp;
        let (html, message) = match render_file(path, options, theme, &mut self.cache) {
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

fn build_page_html(watch: bool, nonce: &str, theme: Option<&Theme>) -> String {
    let theme_dark = theme.is_some_and(Theme::is_dark);
    let theme_css = match theme {
        None => String::new(),
        Some(theme) => {
            let mut css = theme.stylesheet().css;
            css.push_str("\n:root {\n");
            if let Some(v) = theme.color("surface") {
                let _ = writeln!(css, "  --preview-bg: {v};");
            }
            if let Some(v) = theme.color("text") {
                let _ = writeln!(css, "  --preview-fg: {v};");
            }
            if let Some(v) = theme.color("surface_subtle") {
                let _ = writeln!(css, "  --preview-chrome-bg: {v};");
            }
            if let Some(v) = theme.color("primary") {
                let _ = writeln!(css, "  --preview-accent: {v};");
            }
            if let Some(v) = theme.color("text_muted") {
                let _ = writeln!(css, "  --preview-chrome-muted: {v};");
            }
            if let Some(v) = theme.color("link").or_else(|| theme.color("primary")) {
                let _ = writeln!(css, "  --preview-link: {v};");
            }
            if let Some(v) = theme
                .color("code_background")
                .or_else(|| theme.color("surface_subtle"))
            {
                let _ = writeln!(css, "  --preview-code-bg: {v};");
            }
            if theme_dark {
                css.push_str("  --preview-chrome-border: #334155;\n");
                css.push_str("  --preview-table-border: #334155;\n");
                css.push_str("  --preview-quote-border: #475569;\n");
                css.push_str("  --preview-notice: #fbbf24;\n");
            } else {
                css.push_str("  --preview-chrome-border: #dae4e9;\n");
                css.push_str("  --preview-table-border: #cfdae0;\n");
                css.push_str("  --preview-quote-border: #a7bec8;\n");
                css.push_str("  --preview-notice: #953d08;\n");
            }
            css.push_str("}\n");
            css
        }
    };
    include_str!("index.html")
        .replace("{{watch}}", if watch { "true" } else { "false" })
        .replace("{{nonce}}", nonce)
        .replace("{{theme_dark}}", if theme_dark { "true" } else { "false" })
        .replace("{{css}}", include_str!("../../../assets/sorane-mark.css"))
        .replace("{{theme_css}}", &theme_css)
}

fn secret() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

pub fn run() -> Result<()> {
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
    let start_dir = parsed
        .input
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let loaded_cfg = crate::project_config::load_project_config(
        parsed.config_file.as_deref(),
        parsed.no_config,
        start_dir,
    )?;
    let cfg_ref = loaded_cfg.as_ref().map(|c| &c.config);
    let options = match parsed.options_file {
        Some(ref path) => serde_json::from_slice(&fs::read(path)?)?,
        None => cfg_ref.and_then(|c| c.options.clone()).unwrap_or_default(),
    };
    let (eff_theme, eff_tokens): (Option<PathBuf>, Option<(bool, PathBuf)>) =
        match parsed.theme_file {
            Some(path) => (Some(path), parsed.token_file),
            None => match loaded_cfg.as_ref().and_then(|loaded| {
                loaded
                    .config
                    .theme
                    .as_deref()
                    .map(|t| (loaded, loaded.resolve_path(t)))
            }) {
                Some((loaded, theme_path)) => {
                    let tokens = if let Some(ref css) = loaded.config.theme_tokens_css {
                        Some((true, loaded.resolve_path(css)))
                    } else {
                        loaded
                            .config
                            .theme_tokens_json
                            .as_deref()
                            .map(|json| (false, loaded.resolve_path(json)))
                    };
                    (Some(theme_path), tokens)
                }
                None => (None, None),
            },
        };
    let theme = load_theme(eff_theme.as_deref(), eff_tokens.as_ref())?;
    let mut snapshot = Snapshot::new();
    snapshot.update(&parsed.input, &options, theme.as_ref());
    let server = Server::http("127.0.0.1:0")?;
    let host = server.server_addr().to_string();
    let root = format!("/{}/", secret()?);
    let data = format!("{root}document");
    let nonce = secret()?;
    let page = build_page_html(parsed.watch, &nonce, theme.as_ref());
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
        let mut response = if req.method() != &Method::Get || header("Host") != Some(&host) {
            Response::from_string("").with_status_code(403)
        } else if req.url() == root {
            Response::from_string(page.clone()).with_header(
                Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap(),
            )
        } else if req.url() == data {
            if parsed.watch {
                snapshot.update(&parsed.input, &options, theme.as_ref());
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn os_args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn parse_args_supports_theme_and_tokens() {
        let parsed = parse_args(
            os_args(&[
                "--watch",
                "--no-open",
                "--theme",
                "assets/themes/dads.yaml",
                "--theme-tokens-css",
                "tokens.css",
                "doc.md",
            ]),
            None,
        )
        .unwrap();
        assert_eq!(
            parsed,
            ParsedArgs::Run(CliArgs {
                watch: true,
                launch: false,
                input: PathBuf::from("doc.md"),
                config_file: None,
                no_config: false,
                options_file: None,
                theme_file: Some(PathBuf::from("assets/themes/dads.yaml")),
                token_file: Some((true, PathBuf::from("tokens.css"))),
            })
        );

        let dtcg = parse_args(
            os_args(&[
                "--theme",
                "theme.yaml",
                "--theme-tokens-json",
                "tokens.json",
                "--zed-file",
            ]),
            Some(OsString::from("note.md")),
        )
        .unwrap();
        assert_eq!(
            dtcg,
            ParsedArgs::Run(CliArgs {
                watch: false,
                launch: true,
                input: PathBuf::from("note.md"),
                config_file: None,
                no_config: false,
                options_file: None,
                theme_file: Some(PathBuf::from("theme.yaml")),
                token_file: Some((false, PathBuf::from("tokens.json"))),
            })
        );
    }

    #[test]
    fn parse_args_rejects_invalid_theme_flag_combinations() {
        assert!(parse_args(os_args(&["--theme-tokens-css", "a.css", "doc.md"]), None).is_err());
        assert!(
            parse_args(
                os_args(&["--theme", "a.yaml", "--theme", "b.yaml", "doc.md"]),
                None
            )
            .is_err()
        );
        assert!(
            parse_args(
                os_args(&[
                    "--theme",
                    "a.yaml",
                    "--theme-tokens-css",
                    "a.css",
                    "--theme-tokens-json",
                    "a.json",
                    "doc.md"
                ]),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn snapshot_update_reuses_fence_cache_when_prose_changes() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let file = env::temp_dir().join(format!("sorane-preview-cache-{unique}.md"));
        let _cleanup = Cleanup(&file);

        fs::write(&file, "# One\n\n```qr\nhttps://sorane.dev\n```\n").unwrap();
        let mut snapshot = Snapshot::new();
        let options = RenderOptions::default();
        snapshot.update(&file, &options, None);
        assert_eq!(snapshot.revision, 1);
        assert_eq!(snapshot.cache.misses(), 1);
        assert_eq!(snapshot.cache.hits(), 0);

        fs::write(
            &file,
            "# Two\n\nExtra prose line.\n\n```qr\nhttps://sorane.dev\n```\n",
        )
        .unwrap();
        snapshot.update(&file, &options, None);
        assert_eq!(snapshot.revision, 2);
        assert!(snapshot.cache.hits() >= 1);
        assert!(snapshot.json.contains("Two"));
    }

    #[test]
    fn build_page_html_injects_theme_chrome_and_preserves_header_selectors() {
        let unthemed = build_page_html(false, "abc123", None);
        assert!(unthemed.contains(r#"data-bg="auto" data-theme-dark="false""#));
        assert!(unthemed.contains(r#"class="bg-toggle""#));
        assert!(unthemed.contains("<b>soraneMark</b><span></span>"));
        assert!(unthemed.contains("</div><small></small></header>"));
        assert_eq!(unthemed.matches("<header>").count(), 1);

        let dark = Theme::from_yaml(include_str!("../../../assets/themes/dark.yaml")).unwrap();
        let themed = build_page_html(true, "def456", Some(&dark));
        assert!(themed.contains(r#"data-bg="auto" data-theme-dark="true""#));
        assert!(themed.contains("--preview-bg: #0f172a;"));
        assert!(themed.contains(&dark.stylesheet().class_name));
    }

    struct Cleanup<'a>(&'a Path);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0);
        }
    }
}

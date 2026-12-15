// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{
    DiskFenceCache, FenceCache, MemoryFenceCache, PreviewFormat, RenderExtensions, RenderOptions,
    Theme, ThemeTokenSource, preview, render_with_extensions, render_with_theme_and_extensions,
    render_with_theme_pair_and_extensions,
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
    "Usage: sorane-preview [--watch] [--no-open] [--highlight] [--config FILE | --no-config] [--options FILE]
                      [--cache-dir DIR | --no-cache]
                      [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]]
                      ([--] FILE | --zed-file)
Serve a snapshot on loopback until Ctrl+C. With --watch, reload saved changes.";

#[derive(Debug, PartialEq, Eq)]
struct CliArgs {
    watch: bool,
    launch: bool,
    highlight: bool,
    input: PathBuf,
    config_file: Option<PathBuf>,
    no_config: bool,
    cache_dir: Option<PathBuf>,
    no_cache: bool,
    options_file: Option<PathBuf>,
    theme_file: Option<PathBuf>,
    token_file: Option<(bool, PathBuf)>,
}

#[derive(Debug, PartialEq, Eq)]
enum ParsedArgs {
    Help,
    Run(CliArgs),
}

enum PreviewTheme {
    Single(Theme),
    Dual { light: Theme, dark: Theme },
}

fn parse_args<I>(args: I, zed_file: Option<OsString>) -> Result<ParsedArgs>
where
    I: IntoIterator<Item = OsString>,
{
    let mut watch = false;
    let mut launch = true;
    let mut highlight = false;
    let mut input = None;
    let mut flags = true;
    let mut config_file = None;
    let mut no_config = false;
    let mut cache_dir = None;
    let mut no_cache = false;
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
            Some("--cache-dir") if cache_dir.is_none() => {
                cache_dir = Some(PathBuf::from(
                    iter.next().ok_or("--cache-dir requires a directory")?,
                ));
            }
            Some("--no-cache") => no_cache = true,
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
            Some("--highlight") => highlight = true,
            Some("-h" | "--help") => return Ok(ParsedArgs::Help),
            Some(s) if s.starts_with('-') => return Err(USAGE.into()),
            _ if input.is_none() => input = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    if config_file.is_some() && no_config {
        return Err("--config and --no-config cannot be used together".into());
    }
    if cache_dir.is_some() && no_cache {
        return Err("--cache-dir and --no-cache cannot be used together".into());
    }
    if theme_file.is_none() && token_file.is_some() {
        return Err("external theme tokens require --theme".into());
    }
    let input = input.ok_or(USAGE)?;
    Ok(ParsedArgs::Run(CliArgs {
        watch,
        launch,
        highlight,
        input,
        config_file,
        no_config,
        cache_dir,
        no_cache,
        options_file,
        theme_file,
        token_file,
    }))
}

fn load_single_theme(spec: &Path, token_file: Option<&(bool, PathBuf)>) -> Result<Theme> {
    if !spec.exists() {
        match spec.to_str() {
            Some("light") => {
                if token_file.is_some() {
                    return Err(
                        "external theme tokens cannot be combined with built-in \"light\" preset"
                            .into(),
                    );
                }
                return Ok(Theme::light());
            }
            Some("dark") => {
                if token_file.is_some() {
                    return Err(
                        "external theme tokens cannot be combined with built-in \"dark\" preset"
                            .into(),
                    );
                }
                return Ok(Theme::dark());
            }
            _ => {}
        }
    }
    let yaml = fs::read_to_string(spec)?;
    let tokens = token_file
        .map(|(css, path)| fs::read_to_string(path).map(|text| (*css, text)))
        .transpose()?;
    let source = tokens.as_ref().map(|(css, text)| {
        if *css {
            ThemeTokenSource::Css(text)
        } else {
            ThemeTokenSource::Dtcg(text)
        }
    });
    Ok(Theme::from_yaml_with_tokens(&yaml, source)?)
}

fn load_preview_theme(
    cli_theme: Option<&Path>,
    token_file: Option<&(bool, PathBuf)>,
    loaded_cfg: Option<&crate::project_config::LoadedProjectConfig>,
) -> Result<Option<PreviewTheme>> {
    if let Some(file) = cli_theme {
        if !file.exists() && file.to_str() == Some("auto") {
            if token_file.is_some() {
                return Err("external theme tokens cannot be combined with --theme auto".into());
            }
            return Ok(Some(PreviewTheme::Dual {
                light: Theme::light(),
                dark: Theme::dark(),
            }));
        }
        return Ok(Some(PreviewTheme::Single(load_single_theme(
            file, token_file,
        )?)));
    }
    if token_file.is_some() {
        return Err("external theme tokens require --theme".into());
    }
    let Some(loaded) = loaded_cfg else {
        return Ok(None);
    };
    let resolve_spec = |raw: &str| {
        let resolved = loaded.resolve_path(raw);
        if !resolved.exists() && matches!(raw, "light" | "dark" | "auto") {
            PathBuf::from(raw)
        } else {
            resolved
        }
    };
    if loaded.config.theme.as_deref() == Some("auto")
        || loaded.config.theme_light.is_some()
        || loaded.config.theme_dark.is_some()
    {
        let light = match loaded.config.theme_light.as_deref() {
            Some(path) => load_single_theme(&resolve_spec(path), None)?,
            None => Theme::light(),
        };
        let dark = match loaded.config.theme_dark.as_deref() {
            Some(path) => load_single_theme(&resolve_spec(path), None)?,
            None => Theme::dark(),
        };
        return Ok(Some(PreviewTheme::Dual { light, dark }));
    }
    let Some(raw) = loaded.config.theme.as_deref() else {
        return Ok(None);
    };
    let spec = resolve_spec(raw);
    let tokens = if let Some(ref css) = loaded.config.theme_tokens_css {
        Some((true, loaded.resolve_path(css)))
    } else {
        loaded
            .config
            .theme_tokens_json
            .as_deref()
            .map(|json| (false, loaded.resolve_path(json)))
    };
    Ok(Some(PreviewTheme::Single(load_single_theme(
        &spec,
        tokens.as_ref(),
    )?)))
}

struct LayeredCache {
    mem: MemoryFenceCache,
    disk: Option<DiskFenceCache>,
}

impl LayeredCache {
    fn new(disk: Option<DiskFenceCache>) -> Self {
        Self {
            mem: MemoryFenceCache::with_max_entries(256),
            disk,
        }
    }

    #[cfg(test)]
    fn hits(&self) -> usize {
        self.mem.hits()
    }

    #[cfg(test)]
    fn misses(&self) -> usize {
        self.mem.misses()
    }
}

impl FenceCache for LayeredCache {
    fn get(&mut self, key: &str) -> Option<String> {
        if let Some(html) = self.mem.get(key) {
            return Some(html);
        }
        if let Some(ref mut disk) = self.disk
            && let Some(html) = disk.get(key)
        {
            self.mem.insert(key.to_owned(), html.clone());
            return Some(html);
        }
        None
    }

    fn insert(&mut self, key: String, html: String) {
        self.mem.insert(key.clone(), html.clone());
        if let Some(ref mut disk) = self.disk {
            disk.insert(key, html);
        }
    }
}

fn render_file(
    path: &Path,
    options: &RenderOptions,
    theme: Option<&PreviewTheme>,
    cache: &mut LayeredCache,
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
            Some(PreviewTheme::Single(theme)) => format!(
                "<div class=\"{}\">\n{html}</div>\n",
                theme.stylesheet().class_name
            ),
            Some(PreviewTheme::Dual { light, dark }) => format!(
                "<div class=\"{}\">\n{html}</div>\n",
                Theme::dual_stylesheet(light, dark).class_name
            ),
            None => html,
        };
        return Ok((html, String::new()));
    }
    let mut extensions = RenderExtensions::new().with_cache(cache);
    let doc = match theme {
        Some(PreviewTheme::Single(theme)) => {
            render_with_theme_and_extensions(&source, options, theme, &mut extensions)?.document
        }
        Some(PreviewTheme::Dual { light, dark }) => {
            render_with_theme_pair_and_extensions(&source, options, light, dark, &mut extensions)?
                .document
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
    cache: LayeredCache,
}

impl Snapshot {
    #[cfg(test)]
    fn new() -> Self {
        Self::with_cache(None)
    }

    fn with_cache(disk: Option<DiskFenceCache>) -> Self {
        Self {
            stamp: None,
            revision: 0,
            json: String::new(),
            cache: LayeredCache::new(disk),
        }
    }

    fn update(&mut self, path: &Path, options: &RenderOptions, theme: Option<&PreviewTheme>) {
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

#[derive(Clone, Copy)]
enum PreviewThemeRef<'a> {
    Single(&'a Theme),
    Dual { light: &'a Theme, dark: &'a Theme },
}

impl PreviewTheme {
    fn as_ref(&self) -> PreviewThemeRef<'_> {
        match self {
            Self::Single(theme) => PreviewThemeRef::Single(theme),
            Self::Dual { light, dark } => PreviewThemeRef::Dual { light, dark },
        }
    }
}

fn write_preview_root_vars(css: &mut String, selector: &str, theme: &Theme, indent: &str) {
    let _ = writeln!(css, "{indent}{selector} {{");
    if let Some(v) = theme.color("surface") {
        let _ = writeln!(css, "{indent}  --preview-bg: {v};");
    }
    if let Some(v) = theme.color("text") {
        let _ = writeln!(css, "{indent}  --preview-fg: {v};");
    }
    if let Some(v) = theme.color("surface_subtle") {
        let _ = writeln!(css, "{indent}  --preview-chrome-bg: {v};");
    }
    if let Some(v) = theme.color("primary") {
        let _ = writeln!(css, "{indent}  --preview-accent: {v};");
    }
    if let Some(v) = theme.color("text_muted") {
        let _ = writeln!(css, "{indent}  --preview-chrome-muted: {v};");
    }
    if let Some(v) = theme.color("link").or_else(|| theme.color("primary")) {
        let _ = writeln!(css, "{indent}  --preview-link: {v};");
    }
    if let Some(v) = theme
        .color("code_background")
        .or_else(|| theme.color("surface_subtle"))
    {
        let _ = writeln!(css, "{indent}  --preview-code-bg: {v};");
    }
    if theme.is_dark() {
        css.push_str(indent);
        css.push_str("  --preview-chrome-border: #334155;\n");
        css.push_str(indent);
        css.push_str("  --preview-table-border: #334155;\n");
        css.push_str(indent);
        css.push_str("  --preview-quote-border: #475569;\n");
        css.push_str(indent);
        css.push_str("  --preview-notice: #fbbf24;\n");
    } else {
        css.push_str(indent);
        css.push_str("  --preview-chrome-border: #dae4e9;\n");
        css.push_str(indent);
        css.push_str("  --preview-table-border: #cfdae0;\n");
        css.push_str(indent);
        css.push_str("  --preview-quote-border: #a7bec8;\n");
        css.push_str(indent);
        css.push_str("  --preview-notice: #953d08;\n");
    }
    let _ = writeln!(css, "{indent}}}");
}

#[cfg(test)]
fn build_page_html(watch: bool, nonce: &str, theme: Option<&Theme>) -> String {
    build_page_html_mode(watch, nonce, theme.map(PreviewThemeRef::Single))
}

fn build_page_html_mode(watch: bool, nonce: &str, theme: Option<PreviewThemeRef<'_>>) -> String {
    let theme_dark = matches!(theme, Some(PreviewThemeRef::Single(t)) if t.is_dark());
    let theme_css = match theme {
        None => String::new(),
        Some(PreviewThemeRef::Single(theme)) => {
            let mut css = theme.stylesheet().css;
            css.push('\n');
            write_preview_root_vars(&mut css, ":root", theme, "");
            css
        }
        Some(PreviewThemeRef::Dual { light, dark }) => {
            let mut css = Theme::dual_stylesheet(light, dark).css;
            css.push('\n');
            write_preview_root_vars(&mut css, ":root", light, "");
            css.push_str("@media (prefers-color-scheme: dark) {\n");
            write_preview_root_vars(&mut css, "html[data-bg=\"auto\"]", dark, "  ");
            css.push_str(
                "  html[data-bg=\"grid\"] { --grid-base: #0f172a; --grid-tile: #1e293b; }\n",
            );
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
    let mut options = match parsed.options_file {
        Some(ref path) => serde_json::from_slice(&fs::read(path)?)?,
        None => cfg_ref.and_then(|c| c.options.clone()).unwrap_or_default(),
    };
    if parsed.highlight {
        options.highlight_code = true;
    }
    let theme = load_preview_theme(
        parsed.theme_file.as_deref(),
        parsed.token_file.as_ref(),
        loaded_cfg.as_ref(),
    )?;
    let eff_cache_dir = if parsed.no_cache {
        None
    } else if let Some(ref dir) = parsed.cache_dir {
        Some(dir.clone())
    } else {
        loaded_cfg.as_ref().and_then(|loaded| {
            loaded
                .config
                .cache_dir
                .as_deref()
                .map(|dir| loaded.resolve_path(dir))
        })
    };
    let disk_cache = match eff_cache_dir {
        Some(dir) => Some(DiskFenceCache::open(dir)?),
        None => None,
    };
    let mut snapshot = Snapshot::with_cache(disk_cache);
    snapshot.update(&parsed.input, &options, theme.as_ref());
    let server = Server::http("127.0.0.1:0")?;
    let host = server.server_addr().to_string();
    let root = format!("/{}/", secret()?);
    let data = format!("{root}document");
    let nonce = secret()?;
    let page = build_page_html_mode(
        parsed.watch,
        &nonce,
        theme.as_ref().map(PreviewTheme::as_ref),
    );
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
                "--highlight",
                "--cache-dir",
                ".sorane-cache",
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
                highlight: true,
                input: PathBuf::from("doc.md"),
                config_file: None,
                no_config: false,
                cache_dir: Some(PathBuf::from(".sorane-cache")),
                no_cache: false,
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
                highlight: false,
                input: PathBuf::from("note.md"),
                config_file: None,
                no_config: false,
                cache_dir: None,
                no_cache: false,
                options_file: None,
                theme_file: Some(PathBuf::from("theme.yaml")),
                token_file: Some((false, PathBuf::from("tokens.json"))),
            })
        );
    }

    #[test]
    fn parse_args_rejects_invalid_theme_flag_combinations() {
        assert!(parse_args(os_args(&["--theme-tokens-css", "a.css", "doc.md"]), None).is_err());
        assert!(parse_args(os_args(&["--cache-dir", "c", "--no-cache", "doc.md"]), None).is_err());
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

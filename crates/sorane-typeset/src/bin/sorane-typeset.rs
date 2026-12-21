// SPDX-License-Identifier: MIT OR Apache-2.0

//! Standalone Pure Rust CSS Paged Media CLI (`sorane-typeset`).
//!
//! Converts Markdown (`.md` / `.markdown`), HTML5 (`.html` / `.htm`), or W3C / Vivliostyle
//! Web Publications (`publication.json` / directory) directly into deterministic PDF bytes
//! without a browser engine.

use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use sorane_mark::typesetting::{Profile, Settings};
use sorane_mark::{FootnoteMode, HeadingIds, RenderOptions, StandaloneOptions, WritingMode};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    layout::{DrawItem, FragmentTree, PageFragment, SemanticTag, TableCellTag, paginate_document},
    pdf::{PdfOptions, render_pdf},
    prepare_document,
    wasm::parse_pdf_standard,
    webpub::render_webpub_directory_to_pdf,
};

const USAGE: &str = "\
Usage: sorane-typeset [check] [OPTIONS] [INPUT]

INPUT may be a Markdown file (.md/.markdown), HTML file (.html/.htm),
a legislative manuscript (.law.json), a publication.json manifest,
a WebPub directory, or '-' for stdin (default: '-').

Mode & Output:
      --from markdown|html|webpub|legislation   Override input format detection
      --part NAME                   Legislative paper: outline, bill, reason, comparison, references
      --webpub                      Alias for --from webpub
  -o, --out FILE                    Write PDF to FILE (or '-' for stdout; default: '-')
      --profile NAME                Japanese typesetting profile (jp-general, jp-government,
                                    jp-diet-bill, jp-amendment, jp-gazette, jp-book, jp-report)
      check                         JSON report instead of PDF, fail on layout errors
      --strict-layout               Reject layout errors, unresolved links or nonconvergence
      --layout-report FILE          Write page and cross-reference diagnostics as JSON
      --dump-ir FILE                Write paginated FragmentTree JSON to FILE

Fonts (explicit by default for deterministic output):
      --font-regular PATH[:INDEX]
      --font-bold PATH[:INDEX]
      --font-italic PATH[:INDEX]
      --font-bold-italic PATH[:INDEX]
      --font-mono PATH[:INDEX]
      --font-cjk PATH[:INDEX]
      --font-family SPEC            Register named font family (repeatable):
                                    NAME[:bold|:italic|:bold-italic|:WEIGHT[:italic]]=PATH[:INDEX]
      --auto-fonts                  Probe common Linux/macOS font paths at CLI boundary

Markdown / Standalone options:
      --page-size SIZE              CSS @page size (e.g. A4, A5, B5)
      --page-margin MARGIN          CSS @page margin (e.g. '18mm 16mm')
      --writing-mode horizontal|vertical
      --spread                      Enable left/right spread CSS
      --title-page                  Generate a title page from front matter / H1
      --inline-footnotes            Render paged footnotes inline
      --sectionize                  Wrap heading sections in <section>
      --target-counter-pages        Emit target-counter(..., pages) CSS rules
      --highlight                   Enable syntax highlighting in code blocks
      --no-print-styles             Omit print stylesheets in standalone HTML

CSS & PDF options:
      --extra-css FILE              Append extra stylesheet (repeatable)
      --title TEXT                  PDF metadata title
      --lang LANG                   PDF metadata RFC 3066 language tag
      --no-tagged                   Disable Tagged PDF (/StructTreeRoot)
      --no-links                    Disable clickable PDF link annotations
      --pdf-standard default|pdf-a2b|pdf-ua1|pdf-a2b-ua1
  -h, --help                        Print this help message
  -V, --version                     Print version
";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputMode {
    Markdown,
    Legislation,
    Html,
    WebPub,
}

#[derive(Debug, Clone)]
struct FontArg {
    role: FontRole,
    spec: String,
}

#[derive(Debug, Clone)]
struct NamedFontArg {
    family: String,
    weight: u16,
    italic: bool,
    spec: String,
}

#[derive(Debug)]
struct CliConfig {
    input: String,
    mode: Option<InputMode>,
    part: Option<String>,
    out: String,
    dump_ir: Option<PathBuf>,
    layout_report: Option<PathBuf>,
    strict_layout: bool,
    fonts: Vec<FontArg>,
    named_fonts: Vec<NamedFontArg>,
    auto_fonts: bool,
    extra_css: Vec<PathBuf>,
    page_size: Option<String>,
    page_margin: Option<String>,
    writing_mode: Option<WritingMode>,
    profile: Option<Profile>,
    check: bool,
    spread: bool,
    title_page: bool,
    inline_footnotes: bool,
    sectionize: bool,
    target_counter_pages: bool,
    highlight: bool,
    no_print_styles: bool,
    pdf: PdfOptions,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            input: "-".to_owned(),
            mode: None,
            part: None,
            out: "-".to_owned(),
            dump_ir: None,
            layout_report: None,
            strict_layout: false,
            fonts: Vec::new(),
            named_fonts: Vec::new(),
            auto_fonts: false,
            extra_css: Vec::new(),
            page_size: None,
            page_margin: None,
            writing_mode: None,
            profile: None,
            check: false,
            spread: false,
            title_page: false,
            inline_footnotes: false,
            sectionize: false,
            target_counter_pages: false,
            highlight: false,
            no_print_styles: false,
            pdf: PdfOptions::default(),
        }
    }
}

fn next_value(args: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<String, String> {
    let raw = args
        .next()
        .ok_or_else(|| format!("{flag} requires a value"))?;
    raw.into_string()
        .map_err(|_| format!("{flag} value must be valid UTF-8"))
}

fn parse_mode(raw: &str) -> Result<InputMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "markdown" | "md" => Ok(InputMode::Markdown),
        "legislation" => Ok(InputMode::Legislation),
        "html" | "htm" => Ok(InputMode::Html),
        "webpub" | "publication" => Ok(InputMode::WebPub),
        other => Err(format!(
            "unknown --from mode {other:?}; expected markdown, html, legislation or webpub"
        )),
    }
}

fn parse_writing_mode(raw: &str) -> Result<WritingMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "horizontal" | "horizontal-tb" => Ok(WritingMode::Horizontal),
        "vertical" | "vertical-rl" => Ok(WritingMode::Vertical),
        other => Err(format!(
            "unknown --writing-mode {other:?}; expected horizontal or vertical"
        )),
    }
}

fn parse_args<I>(iter: I) -> Result<Option<CliConfig>, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut cfg = CliConfig::default();
    let mut saw_input = false;
    let mut args = iter.into_iter().peekable();
    let mut positional_only = false;
    if args.peek().is_some_and(|v| v == "check") {
        args.next();
        cfg.check = true;
        cfg.strict_layout = true;
    }

    while let Some(raw) = args.next() {
        let s = raw
            .to_str()
            .ok_or_else(|| format!("argument is not valid UTF-8: {}", raw.to_string_lossy()))?;

        if positional_only || (!s.starts_with('-') || s == "-") {
            if saw_input {
                return Err(format!("unexpected extra positional argument: {s}"));
            }
            cfg.input = s.to_owned();
            saw_input = true;
            continue;
        }

        match s {
            "--" => positional_only = true,
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("sorane-typeset {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--from" => {
                let val = next_value(&mut args, "--from")?;
                cfg.mode = Some(parse_mode(&val)?);
            }
            "--part" => cfg.part = Some(next_value(&mut args, s)?),
            "--webpub" => cfg.mode = Some(InputMode::WebPub),
            "-o" | "--out" => {
                cfg.out = next_value(&mut args, s)?;
            }
            "--profile" | "--typesetting-profile" => {
                cfg.profile = Some(next_value(&mut args, s)?.parse()?)
            }
            "--strict-layout" => cfg.strict_layout = true,
            "--layout-report" => {
                cfg.layout_report = Some(PathBuf::from(next_value(&mut args, s)?));
            }
            "--dump-ir" => {
                cfg.dump_ir = Some(PathBuf::from(next_value(&mut args, "--dump-ir")?));
            }
            "--font-regular" => cfg.fonts.push(FontArg {
                role: FontRole::Regular,
                spec: next_value(&mut args, s)?,
            }),
            "--font-bold" => cfg.fonts.push(FontArg {
                role: FontRole::Bold,
                spec: next_value(&mut args, s)?,
            }),
            "--font-italic" => cfg.fonts.push(FontArg {
                role: FontRole::Italic,
                spec: next_value(&mut args, s)?,
            }),
            "--font-bold-italic" => cfg.fonts.push(FontArg {
                role: FontRole::BoldItalic,
                spec: next_value(&mut args, s)?,
            }),
            "--font-mono" => cfg.fonts.push(FontArg {
                role: FontRole::Mono,
                spec: next_value(&mut args, s)?,
            }),
            "--font-cjk" => cfg.fonts.push(FontArg {
                role: FontRole::CjkFallback,
                spec: next_value(&mut args, s)?,
            }),
            "--font-family" => {
                let raw = next_value(&mut args, "--font-family")?;
                cfg.named_fonts.push(parse_named_font_arg(&raw)?);
            }
            "--auto-fonts" => cfg.auto_fonts = true,
            "--extra-css" => {
                cfg.extra_css
                    .push(PathBuf::from(next_value(&mut args, "--extra-css")?));
            }
            "--page-size" => cfg.page_size = Some(next_value(&mut args, "--page-size")?),
            "--page-margin" => cfg.page_margin = Some(next_value(&mut args, "--page-margin")?),
            "--writing-mode" => {
                let val = next_value(&mut args, "--writing-mode")?;
                cfg.writing_mode = Some(parse_writing_mode(&val)?);
            }
            "--spread" => cfg.spread = true,
            "--title-page" => cfg.title_page = true,
            "--inline-footnotes" => cfg.inline_footnotes = true,
            "--sectionize" => cfg.sectionize = true,
            "--target-counter-pages" => cfg.target_counter_pages = true,
            "--highlight" => cfg.highlight = true,
            "--no-print-styles" => cfg.no_print_styles = true,
            "--title" => cfg.pdf.title = Some(next_value(&mut args, "--title")?),
            "--lang" => cfg.pdf.lang = Some(next_value(&mut args, "--lang")?),
            "--no-tagged" => cfg.pdf.tagged = false,
            "--no-links" => cfg.pdf.enable_links = false,
            "--pdf-standard" => {
                let val = next_value(&mut args, "--pdf-standard")?;
                cfg.pdf.standard = parse_pdf_standard(&val)?;
            }
            other => return Err(format!("unknown option: {other}\n\n{USAGE}")),
        }
    }

    if cfg.check && cfg.out != "-" {
        return Err("check does not write PDF; use --layout-report FILE".into());
    }
    if let Some(report) = &cfg.layout_report
        && (report == Path::new(&cfg.out)
            || Some(report) == cfg.dump_ir.as_ref()
            || report == Path::new(&cfg.input)
            || report == Path::new("-"))
    {
        return Err("--layout-report requires its own output file".into());
    }
    Ok(Some(cfg))
}

fn parse_font_spec(spec: &str) -> Result<(PathBuf, u32), String> {
    if let Some((path, idx_str)) = spec.rsplit_once(':')
        && !path.is_empty()
        && !idx_str.is_empty()
        && idx_str.chars().all(|c| c.is_ascii_digit())
    {
        let idx = idx_str
            .parse::<u32>()
            .map_err(|e| format!("invalid font face index in {spec:?}: {e}"))?;
        return Ok((PathBuf::from(path), idx));
    }
    Ok((PathBuf::from(spec), 0))
}

fn load_auto_fonts(bundle: &mut FontBundle) {
    let candidates: &[(FontRole, &[(&str, u32)])] = &[
        (
            FontRole::Regular,
            &[
                ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
                (
                    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                    0,
                ),
                ("/System/Library/Fonts/Helvetica.ttc", 0),
                (r"C:\Windows\Fonts\segoeui.ttf", 0),
                (r"C:\Windows\Fonts\arial.ttf", 0),
            ],
        ),
        (
            FontRole::Bold,
            &[
                ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0),
                (
                    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
                    0,
                ),
                ("/System/Library/Fonts/Helvetica.ttc", 1),
                (r"C:\Windows\Fonts\segoeuib.ttf", 0),
                (r"C:\Windows\Fonts\arialbd.ttf", 0),
            ],
        ),
        (
            FontRole::Italic,
            &[
                (
                    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Oblique.ttf",
                    0,
                ),
                (
                    "/usr/share/fonts/truetype/liberation/LiberationSans-Italic.ttf",
                    0,
                ),
                ("/System/Library/Fonts/Supplemental/Arial Italic.ttf", 0),
                (r"C:\Windows\Fonts\segoeuii.ttf", 0),
                (r"C:\Windows\Fonts\ariali.ttf", 0),
            ],
        ),
        (
            FontRole::BoldItalic,
            &[
                (
                    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-BoldOblique.ttf",
                    0,
                ),
                (
                    "/usr/share/fonts/truetype/liberation/LiberationSans-BoldItalic.ttf",
                    0,
                ),
                (
                    "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf",
                    0,
                ),
                (r"C:\Windows\Fonts\segoeuiz.ttf", 0),
                (r"C:\Windows\Fonts\arialbi.ttf", 0),
            ],
        ),
        (
            FontRole::Mono,
            &[
                ("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", 0),
                (
                    "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
                    0,
                ),
                ("/System/Library/Fonts/Menlo.ttc", 0),
                (r"C:\Windows\Fonts\consola.ttf", 0),
            ],
        ),
        (
            FontRole::CjkFallback,
            &[
                ("/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf", 0),
                ("/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc", 0),
                ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
                ("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", 0),
                ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
                (r"C:\Windows\Fonts\YuGothR.ttc", 0),
                (r"C:\Windows\Fonts\yugothic.ttf", 0),
                (r"C:\Windows\Fonts\meiryo.ttc", 0),
                (r"C:\Windows\Fonts\msgothic.ttc", 0),
            ],
        ),
    ];

    for (role, paths) in candidates {
        for (path, face_index) in *paths {
            let p = Path::new(path);
            if p.is_file()
                && let Ok(bytes) = fs::read(p)
                && bundle.add_font(*role, bytes, *face_index).is_ok()
            {
                break;
            }
        }
    }
}

fn parse_named_font_arg(raw: &str) -> Result<NamedFontArg, String> {
    let Some((lhs, rhs)) = raw.split_once('=') else {
        return Err(format!(
            "invalid --font-family {raw:?}; expected NAME[:bold|:italic|:bold-italic|:WEIGHT[:italic]]=PATH[:INDEX]"
        ));
    };
    let spec = rhs.trim();
    if spec.is_empty() {
        return Err(format!("missing font path in --font-family {raw:?}"));
    }
    let mut parts = lhs.split(':');
    let family = parts.next().unwrap_or("").trim();
    if family.is_empty() {
        return Err(format!("missing font family name in --font-family {raw:?}"));
    }
    let mut weight = 400_u16;
    let mut italic = false;
    for mod_tok in parts {
        let m = mod_tok.trim().to_ascii_lowercase();
        match m.as_str() {
            "" | "regular" | "normal" => {}
            "bold" => weight = 700,
            "italic" | "oblique" => italic = true,
            "bold-italic" | "bold_italic" | "bolditalic" => {
                weight = 700;
                italic = true;
            }
            num if num.chars().all(|c| c.is_ascii_digit()) => {
                let w = num
                    .parse::<u16>()
                    .map_err(|e| format!("invalid font weight in --font-family {raw:?}: {e}"))?;
                weight = w.clamp(100, 900);
            }
            other => {
                return Err(format!(
                    "unknown font style modifier {other:?} in --font-family {raw:?}"
                ));
            }
        }
    }
    Ok(NamedFontArg {
        family: family.to_owned(),
        weight,
        italic,
        spec: spec.to_owned(),
    })
}

fn load_fonts(cfg: &CliConfig) -> Result<FontBundle, String> {
    let mut bundle = FontBundle::new();
    for entry in &cfg.fonts {
        let (path, face_index) = parse_font_spec(&entry.spec)?;
        let bytes =
            fs::read(&path).map_err(|e| format!("failed to read font {}: {e}", path.display()))?;
        bundle
            .add_font(entry.role, bytes, face_index)
            .map_err(|e| format!("failed to load font {}:{face_index}: {e}", path.display()))?;
    }
    for entry in &cfg.named_fonts {
        let (path, face_index) = parse_font_spec(&entry.spec)?;
        let bytes =
            fs::read(&path).map_err(|e| format!("failed to read font {}: {e}", path.display()))?;
        bundle
            .add_named_font(&entry.family, entry.weight, entry.italic, bytes, face_index)
            .map_err(|e| {
                format!(
                    "failed to load named font {:?} from {}:{face_index}: {e}",
                    entry.family,
                    path.display()
                )
            })?;
    }
    if cfg.auto_fonts && bundle.is_empty() {
        load_auto_fonts(&mut bundle);
    }
    if bundle.is_empty() {
        return Err(
            "no fonts loaded; pass explicit --font-regular/--font-bold/--font-cjk/--font-family flags (or opt into --auto-fonts)"
                .to_owned(),
        );
    }
    Ok(bundle)
}

fn detect_mode(input: &str, explicit: Option<InputMode>) -> InputMode {
    if let Some(m) = explicit {
        return m;
    }
    if input == "-" {
        return InputMode::Markdown;
    }
    if input.ends_with(".law.json") {
        return InputMode::Legislation;
    }
    let path = Path::new(input);
    if path.is_dir() {
        return InputMode::WebPub;
    }
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("publication.json"))
    {
        return InputMode::WebPub;
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html" | "htm" | "xhtml") => InputMode::Html,
        Some("json") => InputMode::WebPub,
        _ => InputMode::Markdown,
    }
}

fn read_input_text(input: &str) -> Result<String, String> {
    if input == "-" {
        let mut buf = String::new();
        io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| format!("failed to read stdin: {e}"))?;
        Ok(buf)
    } else {
        fs::read_to_string(input).map_err(|e| format!("failed to read input {input}: {e}"))
    }
}

fn write_output(out: &str, bytes: &[u8]) -> Result<(), String> {
    if out == "-" {
        let mut stdout = io::stdout().lock();
        stdout
            .write_all(bytes)
            .map_err(|e| format!("failed to write PDF to stdout: {e}"))?;
        stdout
            .flush()
            .map_err(|e| format!("failed to flush stdout: {e}"))
    } else {
        fs::write(out, bytes).map_err(|e| format!("failed to write PDF to {out}: {e}"))
    }
}

fn unresolved_fragments<'a>(page: &'a PageFragment, tree: &FragmentTree) -> BTreeSet<&'a str> {
    page.items
        .iter()
        .filter_map(|item| {
            let DrawItem::TextRun {
                href: Some(href), ..
            } = &item.item
            else {
                return None;
            };
            let id = href.strip_prefix('#')?;
            (!tree.anchors.contains_key(id)).then_some(id)
        })
        .collect()
}

fn write_layout_report(
    path: Option<&Path>,
    tree: &FragmentTree,
    profile: Option<&str>,
) -> Result<(), String> {
    let pages: Vec<_> = tree
        .pages
        .iter()
        .map(|page| {
            let content_items = page
                .items
                .iter()
                .filter(|item| {
                    !matches!(
                        item.tag,
                        SemanticTag::Artifact
                            | SemanticTag::StructuredTableCell(TableCellTag { repeated: true, .. })
                    )
                })
                .count();
            serde_json::json!({
                "page": page.page_number,
                "display_page": page.display_page_number,
                "name": page.page_name,
                "size_pt": page.size,
                "content_items": content_items,
                "unresolved_fragments": unresolved_fragments(page, tree),
            })
        })
        .collect();
    let report = serde_json::json!({
        "version": 1, "profile":profile, "diagnostics":tree.diagnostics,
        "pages": pages,
        "outlines": tree.outlines,
        "anchors": tree.anchors,
        "convergence": tree.convergence,
    });
    let json = serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?;
    let Some(path) = path else {
        return write_output("-", &json);
    };
    fs::write(path, json).map_err(|error| {
        format!(
            "failed to write layout report to {}: {error}",
            path.display()
        )
    })
}

fn run() -> Result<(), String> {
    let Some(cfg) = parse_args(env::args_os().skip(1))? else {
        return Ok(());
    };
    let fonts = load_fonts(&cfg)?;

    let mut owned_css: Vec<String> = Vec::with_capacity(cfg.extra_css.len());
    let mode = detect_mode(&cfg.input, cfg.mode);
    let mut profile = cfg.profile.map(|p| p.name().to_string());
    if matches!(mode, InputMode::Html | InputMode::WebPub)
        && let Some(p) = cfg.profile
    {
        let mut settings = Settings::new(p);
        settings.writing_mode = cfg.writing_mode;
        owned_css.push(settings.css());
    }
    for css_path in &cfg.extra_css {
        let text = fs::read_to_string(css_path)
            .map_err(|e| format!("failed to read CSS {}: {e}", css_path.display()))?;
        owned_css.push(text);
    }
    let css_refs: Vec<&str> = owned_css.iter().map(String::as_str).collect();

    if cfg.part.is_some() && mode != InputMode::Legislation {
        return Err("--part requires legislation input".into());
    }
    let (tree, pdf_bytes) = match mode {
        InputMode::WebPub => {
            let input_path = Path::new(&cfg.input);
            let dir = if input_path.is_dir() {
                input_path
            } else {
                input_path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."))
            };
            render_webpub_directory_to_pdf(dir, &css_refs, &fonts, &cfg.pdf)
                .map_err(|e| e.to_string())?
        }
        InputMode::Html | InputMode::Legislation | InputMode::Markdown => {
            let source = read_input_text(&cfg.input)?;
            let html = match mode {
                InputMode::Legislation => sorane_mark::legislation::render_with_profile(
                    &source,
                    cfg.part.as_deref(),
                    cfg.profile,
                    cfg.writing_mode,
                )?,
                InputMode::Markdown => {
                    let render_opts = RenderOptions {
                        heading_ids: HeadingIds::Docs,
                        footnotes: if cfg.inline_footnotes {
                            FootnoteMode::InlinePaged
                        } else {
                            FootnoteMode::Endnotes
                        },
                        sectionize: cfg.sectionize,
                        highlight_code: cfg.highlight,
                        ..RenderOptions::default()
                    };
                    let mut standalone_opts = StandaloneOptions {
                        print_styles: !cfg.no_print_styles,
                        page_size: cfg.page_size.clone(),
                        page_margin: cfg.page_margin.clone(),
                        writing_mode: cfg.writing_mode.unwrap_or_default(),
                        typesetting: cfg.profile.map(Settings::new),
                        spread: cfg.spread,
                        target_counter_pages: cfg.target_counter_pages,
                        paged_footnotes_css: cfg.inline_footnotes,
                        include_title_page: cfg.title_page,
                        ..StandaloneOptions::default()
                    };
                    let rendered = sorane_mark::Renderer::with_options(&render_opts)
                        .render(&source)
                        .map_err(|e| format!("failed to render Markdown: {e}"))?;
                    if let Some(ref meta) = rendered.document.metadata {
                        Settings::from_metadata(meta)?;
                        standalone_opts.apply_metadata(meta);
                    }
                    if let Some(mode) = cfg.writing_mode {
                        standalone_opts.writing_mode = mode;
                        if let Some(s) = &mut standalone_opts.typesetting {
                            s.writing_mode = Some(mode);
                        }
                    }
                    rendered.standalone_html(&standalone_opts)
                }
                InputMode::Html => source,
                InputMode::WebPub => unreachable!(),
            };
            let doc = prepare_document(&html, &css_refs);
            if let Some(name) = doc
                .box_tree
                .get(doc.box_tree.root)
                .style
                .custom_properties
                .get("--sorane-typesetting-profile")
            {
                profile = Some(name.trim().to_string());
            }
            let augmented;
            let effective_fonts = if doc.stylesheet.font_faces.is_empty() {
                &fonts
            } else {
                augmented = fonts.with_stylesheet_font_faces(&doc.stylesheet);
                &augmented
            };
            let tree = paginate_document(&doc, effective_fonts).map_err(|e| e.to_string())?;
            let mut effective_pdf = cfg.pdf.clone();
            if effective_pdf.lang.is_none() {
                effective_pdf.lang = doc.lang.clone();
            }
            if cfg.strict_layout && effective_pdf.title.is_none() {
                effective_pdf.title = doc.dom.title();
            }
            let pdf_bytes = if cfg.check {
                Vec::new()
            } else {
                render_pdf(&tree, effective_fonts, &effective_pdf).map_err(|e| e.to_string())?
            };
            (tree, pdf_bytes)
        }
    };

    if let Some(ir_path) = &cfg.dump_ir {
        let json = serde_json::to_string_pretty(&tree)
            .map_err(|e| format!("failed to serialize FragmentTree JSON: {e}"))?;
        fs::write(ir_path, json)
            .map_err(|e| format!("failed to write IR to {}: {e}", ir_path.display()))?;
    }

    if cfg.check || cfg.layout_report.is_some() {
        write_layout_report(cfg.layout_report.as_deref(), &tree, profile.as_deref())?;
    }
    if cfg.strict_layout {
        if let Some(issue) = tree.diagnostics.iter().find(|d| d.severity == "error") {
            return Err(format!(
                "{} on page {}: {}",
                issue.code, issue.page, issue.message
            ));
        }
        if !tree.convergence.converged {
            return Err("pagination did not converge".to_owned());
        }
        if let Some(page) = tree
            .pages
            .iter()
            .find(|page| !unresolved_fragments(page, &tree).is_empty())
        {
            return Err(format!("unresolved PDF link on page {}", page.page_number));
        }
    }
    if cfg.check {
        return Ok(());
    }
    write_output(&cfg.out, &pdf_bytes)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

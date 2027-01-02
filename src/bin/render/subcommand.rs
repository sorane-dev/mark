// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{ffi::OsString, path::Path};

use super::{
    init::{InitArgs, parse_init_args},
    migrate::{MigrateArgs, parse_migrate_args},
};
use crate::cli_support::CliResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HelpTopic {
    Overview,
    Init,
    Render,
    Lint,
    Migrate,
    Spec,
    Slides,
    Ai,
    Schema,
}

impl HelpTopic {
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "init" => Some(Self::Init),
            "render" => Some(Self::Render),
            "lint" => Some(Self::Lint),
            "migrate" => Some(Self::Migrate),
            "spec" => Some(Self::Spec),
            "slides" => Some(Self::Slides),
            "ai" => Some(Self::Ai),
            "schema" => Some(Self::Schema),
            _ => None,
        }
    }
}

pub(super) enum DispatchOutcome {
    Help(HelpTopic),
    Init(InitArgs),
    Migrate(MigrateArgs),
    Forward(Vec<OsString>),
}

fn is_help_flag(arg: &OsString) -> bool {
    matches!(arg.to_str(), Some("-h" | "--help"))
}

fn push_str(out: &mut Vec<OsString>, value: &str) {
    out.push(OsString::from(value));
}

fn has_help_flag(args: &[OsString]) -> bool {
    args.iter().any(is_help_flag)
}

pub(super) fn normalize_args(
    args: impl IntoIterator<Item = OsString>,
) -> CliResult<DispatchOutcome> {
    let raw: Vec<OsString> = args.into_iter().collect();
    let Some(first) = raw.first().and_then(|s| s.to_str()) else {
        return Ok(DispatchOutcome::Forward(raw));
    };

    if matches!(first, "-h" | "--help") {
        return Ok(DispatchOutcome::Help(HelpTopic::Overview));
    }

    if first == "help" {
        if raw.len() == 1 {
            return Ok(DispatchOutcome::Help(HelpTopic::Overview));
        }
        if raw.len() == 2
            && let Some(topic_str) = raw[1].to_str()
        {
            if let Some(topic) = HelpTopic::from_name(topic_str) {
                return Ok(DispatchOutcome::Help(topic));
            }
            return Err(format!(
                "unknown help topic '{topic_str}'; expected one of: init, render, lint, migrate, spec, slides, ai, schema"
            )
            .into());
        }
        // Fall through if a file literally named "help" is passed with extra arguments.
    }

    // If invoked with a single argument that matches an existing local file/directory
    // (e.g. `sorane-render slides` when `./slides/` exists), preserve legacy rendering behavior.
    // Whenever subcommand arguments/flags follow (e.g. `sorane-render slides --html slides/deck.md`),
    // dispatch as the task-oriented subcommand.
    let rest = &raw[1..];
    if rest.is_empty() && Path::new(first).exists() {
        return Ok(DispatchOutcome::Forward(raw));
    }

    match first {
        "init" => match parse_init_args(rest.to_vec())? {
            Some(init_args) => Ok(DispatchOutcome::Init(init_args)),
            None => Ok(DispatchOutcome::Help(HelpTopic::Init)),
        },
        "migrate" => match parse_migrate_args(rest.to_vec())? {
            Some(migrate_args) => Ok(DispatchOutcome::Migrate(migrate_args)),
            None => Ok(DispatchOutcome::Help(HelpTopic::Migrate)),
        },
        "render" => {
            if has_help_flag(rest) {
                return Ok(DispatchOutcome::Help(HelpTopic::Render));
            }
            Ok(DispatchOutcome::Forward(rest.to_vec()))
        }
        "lint" => {
            if has_help_flag(rest) {
                return Ok(DispatchOutcome::Help(HelpTopic::Lint));
            }
            Ok(DispatchOutcome::Forward(translate_lint(rest)))
        }
        "spec" => {
            if rest.is_empty() || has_help_flag(rest) {
                return Ok(DispatchOutcome::Help(HelpTopic::Spec));
            }
            Ok(DispatchOutcome::Forward(translate_spec(rest)?))
        }
        "slides" => {
            if has_help_flag(rest) {
                return Ok(DispatchOutcome::Help(HelpTopic::Slides));
            }
            Ok(DispatchOutcome::Forward(translate_slides(rest)))
        }
        "ai" => {
            if rest.is_empty() || has_help_flag(rest) {
                return Ok(DispatchOutcome::Help(HelpTopic::Ai));
            }
            Ok(DispatchOutcome::Forward(translate_ai(rest)?))
        }
        "schema" => {
            if rest.is_empty() || has_help_flag(rest) {
                return Ok(DispatchOutcome::Help(HelpTopic::Schema));
            }
            let mut out = Vec::with_capacity(rest.len() + 1);
            push_str(&mut out, "--schema");
            out.extend_from_slice(rest);
            Ok(DispatchOutcome::Forward(out))
        }
        _ => Ok(DispatchOutcome::Forward(raw)),
    }
}

fn translate_lint(rest: &[OsString]) -> Vec<OsString> {
    let mut mode_flag: Option<&'static str> = None;
    let mut out = Vec::with_capacity(rest.len() + 1);
    let mut i = 0;
    while i < rest.len() {
        match rest[i].to_str() {
            Some("--sarif" | "--lint-sarif") => mode_flag = Some("--lint-sarif"),
            Some("--json" | "--lint-json") => mode_flag = Some("--lint-json"),
            Some("--lint") => mode_flag = Some("--lint"),
            Some("--profile") => {
                // In `sorane-render lint`, allow `--profile gov-accessible|agent-skill|madr|standards`
                // as an ergonomic alias for `--lint-profile`, while forwarding project config
                // profiles (e.g. `public`/`internal`) to `--profile`.
                if let Some(next) = rest.get(i + 1).and_then(|s| s.to_str())
                    && matches!(
                        next,
                        "gov-accessible" | "agent-skill" | "madr" | "standards"
                    )
                {
                    push_str(&mut out, "--lint-profile");
                    out.push(rest[i + 1].clone());
                    i += 2;
                    continue;
                }
                out.push(rest[i].clone());
            }
            _ => out.push(rest[i].clone()),
        }
        i += 1;
    }
    let mut final_args = Vec::with_capacity(out.len() + 1);
    push_str(&mut final_args, mode_flag.unwrap_or("--lint"));
    final_args.extend(out);
    final_args
}

fn translate_spec(rest: &[OsString]) -> CliResult<Vec<OsString>> {
    let sub = rest[0]
        .to_str()
        .ok_or("`sorane-render spec` subcommand must be UTF-8")?;
    let tail = &rest[1..];
    let mut out = Vec::with_capacity(tail.len() + 2);

    match sub {
        "extract" => {
            push_str(&mut out, "--extract-specs-json");
            out.extend_from_slice(tail);
        }
        "verify" => {
            push_str(&mut out, "--verify-decisions-json");
            out.extend_from_slice(tail);
        }
        "diff" => {
            let mut format_flag = "--diff";
            let mut forwarded = Vec::with_capacity(tail.len());
            for arg in tail {
                match arg.to_str() {
                    Some("--markdown" | "--diff-markdown") => format_flag = "--diff-markdown",
                    Some("--json" | "--diff") => format_flag = "--diff",
                    _ => forwarded.push(arg.clone()),
                }
            }
            push_str(&mut out, format_flag);
            out.extend(forwarded);
        }
        "graph" => {
            let mut format_flag = "--spec-graph-json";
            let mut forwarded = Vec::with_capacity(tail.len());
            for arg in tail {
                match arg.to_str() {
                    Some("--mermaid" | "--spec-graph-mermaid") => {
                        format_flag = "--spec-graph-mermaid";
                    }
                    Some("--svg" | "--spec-graph-svg") => format_flag = "--spec-graph-svg",
                    Some("--json" | "--spec-graph-json") => format_flag = "--spec-graph-json",
                    _ => forwarded.push(arg.clone()),
                }
            }
            push_str(&mut out, format_flag);
            out.extend(forwarded);
        }
        "suite" => {
            push_str(&mut out, "--spec-suite");
            out.extend_from_slice(tail);
        }
        "law-xml" => {
            push_str(&mut out, "--export-law-xml");
            out.extend_from_slice(tail);
        }
        "law-amendment" => {
            push_str(&mut out, "--law-amendment");
            out.extend_from_slice(tail);
        }
        "trace" => {
            push_str(&mut out, "--check-traceability");
            out.extend_from_slice(tail);
        }
        _ => {
            return Err(format!(
                "unknown `spec` action '{sub}'; expected one of: extract, verify, diff, graph, suite, law-xml, law-amendment, trace"
            )
            .into());
        }
    }
    Ok(out)
}

fn translate_slides(rest: &[OsString]) -> Vec<OsString> {
    let mut mode_flag: Option<&'static str> = None;
    let mut forwarded = Vec::with_capacity(rest.len());

    for arg in rest {
        match arg.to_str() {
            Some("--html" | "--slides-html") => mode_flag = Some("--slides-html"),
            Some("--json" | "--slides-json") => mode_flag = Some("--slides-json"),
            Some("--css-href") => push_str(&mut forwarded, "--slides-css-href"),
            Some("--js-href") => push_str(&mut forwarded, "--slides-js-href"),
            Some("--extra-css") => push_str(&mut forwarded, "--slides-extra-css"),
            Some("--brand") => push_str(&mut forwarded, "--slides-brand"),
            Some("--doc-id") => push_str(&mut forwarded, "--slides-doc-id"),
            Some("--classification") => push_str(&mut forwarded, "--slides-classification"),
            Some("--status") => push_str(&mut forwarded, "--slides-status"),
            Some("--draft") => push_str(&mut forwarded, "--slides-draft"),
            Some("--home-href") => push_str(&mut forwarded, "--slides-home-href"),
            Some("--home-label") => push_str(&mut forwarded, "--slides-home-label"),
            Some("--doc-href") => push_str(&mut forwarded, "--slides-doc-href"),
            Some("--doc-label") => push_str(&mut forwarded, "--slides-doc-label"),
            Some("--edit-href") => push_str(&mut forwarded, "--slides-edit-href"),
            Some("--edit-label") => push_str(&mut forwarded, "--slides-edit-label"),
            Some("--pdf-href") => push_str(&mut forwarded, "--slides-pdf-href"),
            Some("--pdf-label") => push_str(&mut forwarded, "--slides-pdf-label"),
            _ => forwarded.push(arg.clone()),
        }
    }

    let mut out = Vec::with_capacity(forwarded.len() + 1);
    push_str(&mut out, mode_flag.unwrap_or("--slides-html"));
    out.extend(forwarded);
    out
}

fn translate_ai(rest: &[OsString]) -> CliResult<Vec<OsString>> {
    let sub = rest[0]
        .to_str()
        .ok_or("`sorane-render ai` subcommand must be UTF-8")?;
    let tail = &rest[1..];
    let mut out = Vec::with_capacity(tail.len() + 2);

    match sub {
        "markdown" | "md" => {
            push_str(&mut out, "--ai-markdown");
            out.extend_from_slice(tail);
        }
        "chunks" | "chunk" => {
            let mut format_flag = "--chunks-jsonl";
            let mut forwarded = Vec::with_capacity(tail.len());
            for arg in tail {
                match arg.to_str() {
                    Some("--json" | "--chunks-json") => format_flag = "--chunks-json",
                    Some("--jsonl" | "--chunks-jsonl") => format_flag = "--chunks-jsonl",
                    _ => forwarded.push(arg.clone()),
                }
            }
            push_str(&mut out, format_flag);
            out.extend(forwarded);
        }
        "llms-txt" | "llms" => {
            let mut flag = "--llms-txt";
            let mut forwarded = Vec::with_capacity(tail.len());
            for arg in tail {
                match arg.to_str() {
                    Some("--full" | "--llms-full-txt") => flag = "--llms-full-txt",
                    Some("--llms-txt") => flag = "--llms-txt",
                    _ => forwarded.push(arg.clone()),
                }
            }
            push_str(&mut out, flag);
            out.extend(forwarded);
        }
        _ => {
            return Err(format!(
                "unknown `ai` action '{sub}'; expected one of: markdown, chunks, llms-txt"
            )
            .into());
        }
    }
    Ok(out)
}

pub(super) fn print_help(topic: HelpTopic) {
    match topic {
        HelpTopic::Overview => {
            println!(
                "sorane-render — Pure-Rust, offline-deterministic Markdown publishing & specification engine\n\n\
                 Task-oriented commands:\n  \
                   sorane-render init [--template spec|book|gov-doc|slides] [--force] [DIR]\n  \
                   sorane-render render [OPTIONS] [FILE|DIR|- ...]\n  \
                   sorane-render lint [--sarif|--json] [--profile NAME] [--fix] [--deny-warnings] [FILE|DIR|- ...]\n  \
                   sorane-render migrate [--from DIALECT] [--in-place|-i] [--check] [FILE|DIR|- ...]\n  \
                   sorane-render spec <extract|verify|diff|graph|suite|law-xml|law-amendment|trace> [OPTIONS]\n  \
                   sorane-render slides [--html|--json] [OPTIONS] [FILE|-]\n  \
                   sorane-render ai <markdown|chunks|llms-txt> [OPTIONS] [FILE|DIR|- ...]\n  \
                   sorane-render schema <config|options|lint|spec-suite>\n  \
                   sorane-render help [COMMAND]\n\n\
                 Run `sorane-render help <COMMAND>` for focused options. All flat legacy flags remain supported:\n"
            );
            super::cli::print_usage();
        }
        HelpTopic::Init => {
            println!(
                "Usage: sorane-render init [--template spec|book|gov-doc|slides] [--force] [DIR]\n\n\
                 Create a ready-to-run soraneMark project with sorane-mark.toml, starter Markdown,\n\
                 editor recommendations, and CI workflows (when applicable).\n\n\
                 Templates:\n  \
                   spec     Normative specification with RFC 2119 rules, requirements, Mermaid, and FEEL decision table (default)\n  \
                   book     Single-source multi-chapter book/manual with numbering, index, sidenotes, and ruby\n  \
                   gov-doc  Accessible public/internal document with DADS theme, gov-accessible lint, and audience isolation\n  \
                   slides   Strict-CSP 16:9 HTML slide deck starter\n\n\
                 Options:\n  \
                   -t, --template NAME  Template to generate (spec, book, gov-doc, slides)\n  \
                       --force          Overwrite existing files in the target directory"
            );
        }
        HelpTopic::Render => {
            println!(
                "Usage: sorane-render render [OPTIONS] [FILE|DIR|- ...]\n\n\
                 Render Markdown to HTML fragments, standalone HTML, WebPub/Vivliostyle, Typst, XML2RFC, or JSON.\n\n\
                 Common options:\n  \
                   --standalone              Emit complete HTML document with print styles & JSON-LD\n  \
                   --theme auto|light|dark|FILE\n  \
                   --dialect DIALECT         Pre-translate legacy/external syntax (canonical, auto, legacy-v1, vfm, zenn, myst, obsidian, aozora, gfm-alerts)\n  \
                   --highlight               Enable syntax highlighting\n  \
                   --profile NAME            Apply a named [profiles.<NAME>] from sorane-mark.toml\n  \
                   --vivliostyle|--webpub    Emit multi-chapter publication bundle\n  \
                   --typst                   Export Typst markup\n  \
                   --xml2rfc                 Export IETF xml2rfc v3 XML\n  \
                   --out-dir DIR             Write rendered output into DIR"
            );
        }
        HelpTopic::Lint => {
            println!(
                "Usage: sorane-render lint [--sarif|--json] [--profile NAME] [--fix] [--deny-warnings] [FILE|DIR|- ...]\n\n\
                 Validate Markdown links, headings, fences, secrets, accessibility, and specification rules.\n\n\
                 Options:\n  \
                   --sarif                  Emit SARIF 2.1.0 JSON for CI / GitHub Code Scanning\n  \
                   --json                   Emit structured diagnostic JSON\n  \
                   --profile NAME           Lint profile (gov-accessible|agent-skill|madr|standards) or config profile\n  \
                   --lint-profile NAME      Explicitly select lint profile\n  \
                   --fix                    Apply safe automated fixes in place\n  \
                   --deny-warnings          Exit non-zero on warnings as well as errors"
            );
        }
        HelpTopic::Migrate => {
            println!(
                "Usage: sorane-render migrate [--from DIALECT] [--in-place|-i] [--check] [FILE|DIR|- ...]\n\n\
                 Translate legacy soraneMark v1 or external Markdown dialects (Aozora, Zenn, MyST,\n\
                 GFM/Obsidian alerts, Obsidian wiki links, VFM) into canonical soraneMark v2 Markdown.\n\n\
                 Options:\n  \
                       --from DIALECT   Source dialect: auto (default), legacy-v1, vfm, zenn, myst, obsidian, aozora, gfm-alerts\n  \
                   -i, --in-place       Rewrite modified files in place atomically\n  \
                       --check          Exit non-zero if any input requires migration (do not modify files)"
            );
        }
        HelpTopic::Spec => {
            println!(
                "Usage: sorane-render spec <ACTION> [OPTIONS]\n\n\
                 Actions:\n  \
                   extract [FILE|DIR|- ...]                         Extract semantic specification IR JSON\n  \
                   verify [FILE|-]                                  Verify FEEL decision tables\n  \
                   diff [--markdown|--json] [--fail-on-breaking] BEFORE AFTER\n  \
                   graph [--json|--mermaid|--svg] [FILE|DIR|- ...]  Build cross-document specification graph\n  \
                   suite FILE --out-dir DIR                         Build multi-repository [spec-suite] bundle\n  \
                   law-xml <egov|akoma-ntoso> [FILE|-]              Export Japanese e-Gov or Akoma Ntoso XML\n  \
                   law-amendment BEFORE AFTER                       Generate law amendment YAML diff\n  \
                   trace TARGETS.json [FILE|-]                      Check requirement traceability"
            );
        }
        HelpTopic::Slides => {
            println!(
                "Usage: sorane-render slides [--html|--json] [OPTIONS] [FILE|-]\n\n\
                 Render Markdown into a Strict-CSP 16:9 interactive HTML slide deck or structured JSON.\n\n\
                 Options:\n  \
                   --html                   Emit Strict-CSP 16:9 HTML slide deck (default)\n  \
                   --json                   Emit parsed slide deck JSON\n  \
                   --brand TEXT             Deck brand header\n  \
                   --doc-id ID              Document identifier badge\n  \
                   --classification TEXT    Classification label\n  \
                   --status TEXT            Document status label\n  \
                   --draft                  Mark deck with draft styling"
            );
        }
        HelpTopic::Ai => {
            println!(
                "Usage: sorane-render ai <ACTION> [OPTIONS] [FILE|DIR|- ...]\n\n\
                 Actions:\n  \
                   markdown [--keep-front-matter] [--no-expand-fences] [FILE|DIR|- ...]\n  \
                   chunks [--jsonl|--json] [--max-chunk-chars N] [--chunk-overlap N] [--repeat-table-headers] [FILE|DIR|- ...]\n  \
                   llms-txt [--full] [--site-title TITLE] [--base-url URL] [FILE|DIR|- ...]"
            );
        }
        HelpTopic::Schema => {
            println!(
                "Usage: sorane-render schema <config|options|lint|spec-suite>\n\n\
                 Print the Draft 2020-12 JSON Schema for the requested soraneMark contract."
            );
        }
    }
}

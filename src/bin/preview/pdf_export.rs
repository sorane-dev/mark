// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    env,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use sorane_mark::WritingMode;

use super::snapshot::{DocumentViewOverride, parse_document_query};

pub(super) struct PdfPageStyle<'a> {
    pub(super) size: Option<&'a str>,
    pub(super) writing_mode: WritingMode,
    pub(super) checked: bool,
}

pub(super) struct PublicationCheck {
    pub(super) checker: PathBuf,
    pub(super) policy: PathBuf,
}

pub(super) struct PdfExportConfig {
    pub(super) typeset_bin: Option<PathBuf>,
    pub(super) page_size: Option<String>,
    pub(super) writing_mode: Option<String>,
    pub(super) standard: Option<String>,
    pub(super) attachments: Vec<String>,
    pub(super) fonts: Vec<(String, PathBuf)>,
}

fn typeset_exe_name() -> &'static str {
    if cfg!(windows) {
        "sorane-typeset.exe"
    } else {
        "sorane-typeset"
    }
}

pub(super) fn resolve_typeset_binary(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return p.is_file().then(|| p.to_path_buf());
    }
    let name = typeset_exe_name();
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub(super) fn parse_pdf_query(
    query: &str,
) -> (DocumentViewOverride, Option<String>, Option<String>) {
    let view = parse_document_query(query);
    let mut page_size = None;
    let mut writing_mode = None;
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if val.is_empty() {
            continue;
        }
        if key.eq_ignore_ascii_case("page_size") || key.eq_ignore_ascii_case("pageSize") {
            let cleaned: String = val
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            if !cleaned.is_empty() {
                page_size = Some(cleaned);
            }
        } else if key.eq_ignore_ascii_case("writing_mode")
            || key.eq_ignore_ascii_case("writingMode")
        {
            if val.eq_ignore_ascii_case("vertical") {
                writing_mode = Some("vertical".to_owned());
            } else if val.eq_ignore_ascii_case("horizontal") {
                writing_mode = Some("horizontal".to_owned());
            }
        }
    }
    (view, page_size, writing_mode)
}

pub(super) fn resolve_writing_mode(raw: Option<&str>) -> WritingMode {
    match raw {
        Some(v) if v.trim().eq_ignore_ascii_case("vertical") => WritingMode::Vertical,
        _ => WritingMode::Horizontal,
    }
}

pub(super) fn sanitize_pdf_filename(input: &Path) -> String {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("document");
    let cleaned: String = stem
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let base = if cleaned.is_empty() {
        "document"
    } else {
        &cleaned
    };
    format!("{base}.pdf")
}

fn typeset_command(bin: &Path, config: &PdfExportConfig, report: bool) -> Command {
    let mut cmd = Command::new(bin);
    if report {
        cmd.arg("check");
    }
    cmd.args(["--from", "html", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if config.fonts.is_empty() {
        cmd.arg("--auto-fonts");
    } else {
        for (flag, path) in &config.fonts {
            cmd.arg(flag).arg(path);
        }
    }
    cmd
}

fn run_typesetter(mut cmd: Command, html: &str) -> Result<std::process::Output, String> {
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to launch typesetter: {e}"))?;
    let stdin = child.stdin.take();
    let html_bytes = html.as_bytes();
    std::thread::scope(|s| {
        let writer = stdin.map(|mut pipe| s.spawn(move || pipe.write_all(html_bytes)));
        let output = child.wait_with_output();
        let write_res = writer.map(|h| {
            h.join()
                .map_err(|_| std::io::Error::other("stdin writer thread panicked"))
                .and_then(|r| r)
        });
        let output = output.map_err(|e| format!("failed waiting for sorane-typeset: {e}"))?;
        if let Some(Err(e)) = write_res
            && output.status.success()
        {
            return Err(format!("failed writing HTML to sorane-typeset stdin: {e}"));
        }
        Ok(output)
    })
}

pub(super) fn layout_report(
    bin: &Path,
    html: &str,
    config: &PdfExportConfig,
) -> Result<Vec<u8>, String> {
    let output = run_typesetter(typeset_command(bin, config, true), html)?;
    // check intentionally exits non-zero on findings. The structured report
    // remains useful; never pass arbitrary process stdout through as JSON.
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Layout check failed. Check the typesetter version and fonts.")?;
    if !report["pages"].is_array() || !report["diagnostics"].is_array() {
        return Err("Invalid layout report".into());
    }
    serde_json::to_vec(&report).map_err(|e| e.to_string())
}

pub(super) fn build_export_args(
    title: Option<&str>,
    config: &PdfExportConfig,
    checked: bool,
) -> Vec<String> {
    let mut args = vec!["-o".to_owned(), "-".to_owned()];
    if let Some(t) = title.filter(|s| !checked && !s.trim().is_empty()) {
        let clean: String = t.chars().filter(|c| !c.is_control()).collect();
        if !clean.trim().is_empty() {
            args.push(format!("--title={clean}"));
        }
    }
    if checked {
        args.push("--pdf-standard".to_owned());
        args.push("pdf-ua1".to_owned());
        args.push("--strict-layout".to_owned());
    } else if let Some(std_name) = config.standard.as_deref() {
        args.push("--pdf-standard".to_owned());
        args.push(std_name.to_owned());
    }
    for spec in &config.attachments {
        let clean: String = spec.chars().filter(|c| !c.is_control()).collect();
        if !clean.trim().is_empty() {
            args.push("--attach".to_owned());
            args.push(clean);
        }
    }
    args
}

pub(super) fn export_standalone_html_to_pdf(
    bin: &Path,
    html: &str,
    title: Option<&str>,
    config: &PdfExportConfig,
    check: Option<&PublicationCheck>,
) -> Result<Vec<u8>, String> {
    let mut cmd = typeset_command(bin, config, false);
    cmd.args(build_export_args(title, config, check.is_some()));
    let output = run_typesetter(cmd, html)?;
    if !output.status.success() {
        if check.is_some() {
            return Err("Public PDF composition failed.".to_owned());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.trim();
        return Err(if msg.is_empty() {
            format!("sorane-typeset exited with status {}", output.status)
        } else {
            format!("sorane-typeset failed: {msg}")
        });
    }
    if !output.stdout.starts_with(b"%PDF-") {
        return Err("sorane-typeset returned non-PDF output".to_owned());
    }
    if let Some(check) = check {
        check.verify(html, &output.stdout)?;
    }
    Ok(output.stdout)
}

impl PublicationCheck {
    fn verify(&self, html: &str, pdf: &[u8]) -> Result<(), String> {
        let mut child = Command::new("python3")
            .arg(&self.checker)
            .arg("--policy")
            .arg(&self.policy)
            .arg("--stdin-bundle")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Could not launch the publication checker.".to_owned())?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Could not open checker input stream.".to_owned())?;
        let bundle = serde_json::json!({"html": html, "pdf": STANDARD.encode(pdf)});
        let sent = serde_json::to_writer(&mut stdin, &bundle);
        drop(stdin);
        let status = child.wait();
        match (sent, status) {
            (Ok(()), Ok(status)) if status.success() => Ok(()),
            (_, Ok(status)) if status.code() == Some(1) => {
                Err("Publication policy checks failed.".to_owned())
            }
            _ => Err("Could not complete the public PDF inspection.".to_owned()),
        }
    }
}

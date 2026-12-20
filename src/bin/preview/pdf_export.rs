// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    env,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use sorane_mark::WritingMode;

use super::snapshot::{DocumentViewOverride, parse_document_query};

pub(super) struct PdfExportConfig {
    pub(super) typeset_bin: Option<PathBuf>,
    pub(super) page_size: Option<String>,
    pub(super) writing_mode: Option<String>,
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

pub(super) fn export_standalone_html_to_pdf(
    bin: &Path,
    html: &str,
    title: Option<&str>,
    config: &PdfExportConfig,
) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new(bin);
    cmd.args(["--from", "html", "-", "-o", "-"])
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
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        cmd.arg("--title").arg(t);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to launch {}: {e}", bin.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(html.as_bytes())
            .map_err(|e| format!("failed writing HTML to sorane-typeset stdin: {e}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("failed waiting for sorane-typeset: {e}"))?;
    if !output.status.success() {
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
    Ok(output.stdout)
}

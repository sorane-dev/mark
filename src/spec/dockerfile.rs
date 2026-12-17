// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashMap, fmt::Write as _};

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::config::{mask_secret_if_sensitive, parse_mask_attr};
use super::{MAX_SPEC_ROWS, Rendered, attribute, nonempty_attr, render_disclosure_view};

const MAX_STAGES: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Severity {
    Info,
    Medium,
    High,
}

impl Severity {
    fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

struct StageInfo {
    index: usize,
    label: String,
    alias: String,
    base_image: String,
    user: String,
    ports: Vec<String>,
    healthcheck: String,
    instruction_count: usize,
}

struct ParsedInstruction {
    line_no: usize,
    stage_index: usize,
    stage_label: String,
    keyword: String,
    args_display: String,
    notes: Vec<String>,
}

struct Finding {
    title: String,
    severity: Severity,
    stage_index: usize,
    stage: String,
    detail: String,
}

pub(super) fn render(source: &str, language: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let mask = parse_mask_attr(attrs)?;
    let stage_filter = attribute(attrs, "stage");
    let custom_title = nonempty_attr(attrs, "title");

    let logical = parse_logical_lines(source)?;
    if logical.is_empty() {
        return Err("expected at least one Dockerfile instruction".into());
    }

    let mut stages: Vec<StageInfo> = Vec::new();
    let mut stage_alias_idx: HashMap<String, usize> = HashMap::new();
    let mut instructions: Vec<ParsedInstruction> = Vec::new();
    let mut findings: Vec<Finding> = Vec::new();
    let mut masked_count = 0usize;

    for (line_no, raw_stmt) in logical {
        if instructions.len() >= MAX_SPEC_ROWS {
            return Err("Dockerfile exceeds 1024 instructions".into());
        }
        let trimmed = raw_stmt.trim();
        let (kw_raw, rest) = split_keyword_args(trimmed);
        let keyword = kw_raw.to_ascii_uppercase();
        if !is_known_instruction(&keyword) {
            return Err(format!(
                "line {line_no}: unknown Dockerfile instruction '{kw_raw}'"
            ));
        }

        if stages.is_empty() && keyword != "FROM" && keyword != "ARG" {
            return Err(format!(
                "line {line_no}: Dockerfile must start with FROM (or global ARG), found '{keyword}'"
            ));
        }

        let mut notes = Vec::new();
        let mut args_display = crate::util::truncate_within(rest.trim(), 120);

        match keyword.as_str() {
            "FROM" => {
                if stages.len() >= MAX_STAGES {
                    return Err("Dockerfile exceeds 128 build stages".into());
                }
                let (image, alias) = parse_from_args(rest)
                    .ok_or_else(|| format!("line {line_no}: invalid FROM instruction '{rest}'"))?;
                let stage_index = stages.len() + 1;
                let stage_label = if alias.is_empty() {
                    format!("#{stage_index}")
                } else {
                    format!("#{stage_index} ({alias})")
                };

                let inherited_idx = if stage_alias_idx.is_empty() {
                    None
                } else {
                    stage_alias_idx.get(&image.to_ascii_lowercase()).copied()
                };
                if !image.eq_ignore_ascii_case("scratch")
                    && inherited_idx.is_none()
                    && !image.starts_with('$')
                    && is_unpinned_image(&image)
                {
                    notes.push("unpinned base image".into());
                    findings.push(Finding {
                        title: "Unpinned base image".into(),
                        severity: Severity::Medium,
                        stage_index,
                        stage: stage_label.clone(),
                        detail: format!(
                            "Base image '{image}' uses :latest or omits an explicit tag/digest"
                        ),
                    });
                }

                if !alias.is_empty() {
                    stage_alias_idx.insert(alias.to_ascii_lowercase(), stages.len());
                }

                let inherited = inherited_idx.map(|idx| &stages[idx]);
                let user = inherited.map_or_else(String::new, |st| st.user.clone());
                let ports = inherited.map_or_else(Vec::new, |st| st.ports.clone());
                let healthcheck = inherited.map_or_else(String::new, |st| st.healthcheck.clone());

                stages.push(StageInfo {
                    index: stage_index,
                    label: stage_label,
                    alias,
                    base_image: image,
                    user,
                    ports,
                    healthcheck,
                    instruction_count: 1,
                });
            }
            "ARG" | "ENV" => {
                let (stage_index, stage_label) = stages
                    .last()
                    .map_or_else(|| (0, "global".into()), |st| (st.index, st.label.clone()));
                let (rendered_args, secret_found) =
                    inspect_and_mask_assignments(&keyword, rest, mask, &mut masked_count);
                args_display = crate::util::truncate_within(&rendered_args, 120);
                if secret_found {
                    notes.push("sensitive key".into());
                    findings.push(Finding {
                        title: format!("Secret in {keyword}"),
                        severity: Severity::High,
                        stage_index,
                        stage: stage_label,
                        detail: format!(
                            "Secret value baked into image layer via {keyword}; use runtime mounts or BuildKit secrets"
                        ),
                    });
                }
                if let Some(st) = stages.last_mut() {
                    st.instruction_count += 1;
                }
            }
            "USER" => {
                if let Some(st) = stages.last_mut() {
                    st.instruction_count += 1;
                    let user_tok = rest.split_whitespace().next().unwrap_or("").to_owned();
                    st.user = user_tok;
                }
            }
            "EXPOSE" => {
                if let Some(st) = stages.last_mut() {
                    st.instruction_count += 1;
                    for port in rest.split_whitespace() {
                        st.ports.push(port.to_owned());
                    }
                }
            }
            "HEALTHCHECK" => {
                if let Some(st) = stages.last_mut() {
                    st.instruction_count += 1;
                    st.healthcheck = if rest.trim().eq_ignore_ascii_case("NONE") {
                        "NONE".into()
                    } else {
                        "Configured".into()
                    };
                }
            }
            "ADD" => {
                if let Some(st) = stages.last_mut() {
                    st.instruction_count += 1;
                    let (has_checksum, sources) = parse_add_args(rest);
                    if sources
                        .iter()
                        .any(|s| s.starts_with("http://") || s.starts_with("https://"))
                    {
                        if !has_checksum {
                            notes.push("remote URL ADD".into());
                            findings.push(Finding {
                                title: "Remote ADD without checksum".into(),
                                severity: Severity::High,
                                stage_index: st.index,
                                stage: st.label.clone(),
                                detail: "ADD fetches a remote URL without checksum verification"
                                    .into(),
                            });
                        }
                    } else if !sources.iter().any(|s| is_archive_name(s)) {
                        notes.push("prefer COPY".into());
                        findings.push(Finding {
                            title: "Prefer COPY over ADD".into(),
                            severity: Severity::Info,
                            stage_index: st.index,
                            stage: st.label.clone(),
                            detail: "Prefer COPY over ADD for non-archive local files".into(),
                        });
                    }
                }
            }
            "RUN" => {
                if let Some(st) = stages.last_mut() {
                    st.instruction_count += 1;
                    let lower = rest.to_ascii_lowercase();
                    if pipes_remote_download_to_shell(&lower) {
                        notes.push("curl/wget | sh".into());
                        findings.push(Finding {
                            title: "Remote script piped to shell".into(),
                            severity: Severity::High,
                            stage_index: st.index,
                            stage: st.label.clone(),
                            detail: "Pipes remote download directly into shell".into(),
                        });
                    }
                    if lower.contains("apt-get upgrade") || lower.contains("apk upgrade") {
                        notes.push("package upgrade".into());
                        findings.push(Finding {
                            title: "Unpinned OS package upgrade".into(),
                            severity: Severity::Info,
                            stage_index: st.index,
                            stage: st.label.clone(),
                            detail: "Avoid apt-get/apk upgrade in image layers to keep builds reproducible".into(),
                        });
                    }
                }
            }
            "MAINTAINER" => {
                if let Some(st) = stages.last_mut() {
                    st.instruction_count += 1;
                    notes.push("deprecated".into());
                    findings.push(Finding {
                        title: "Deprecated MAINTAINER".into(),
                        severity: Severity::Info,
                        stage_index: st.index,
                        stage: st.label.clone(),
                        detail: "Deprecated MAINTAINER instruction; use LABEL org.opencontainers.image.authors".into(),
                    });
                }
            }
            _ => {
                if let Some(st) = stages.last_mut() {
                    st.instruction_count += 1;
                }
            }
        }

        let (stage_index, stage_label) = stages
            .last()
            .map_or_else(|| (0, "global".into()), |st| (st.index, st.label.clone()));
        instructions.push(ParsedInstruction {
            line_no,
            stage_index,
            stage_label,
            keyword,
            args_display,
            notes,
        });
    }

    if stages.is_empty() {
        return Err("Dockerfile requires at least one FROM instruction".into());
    }

    if let Some(final_stage) = stages.last()
        && !final_stage.base_image.eq_ignore_ascii_case("scratch")
    {
        let label = &final_stage.label;
        let runs_as_root = final_stage.user.is_empty()
            || final_stage.user.eq_ignore_ascii_case("root")
            || final_stage.user == "0"
            || final_stage.user.starts_with("0:")
            || final_stage
                .user
                .as_bytes()
                .get(..5)
                .is_some_and(|head| head.eq_ignore_ascii_case(b"root:"));
        if runs_as_root {
            findings.push(Finding {
                title: "Final stage runs as root".into(),
                severity: Severity::High,
                stage_index: final_stage.index,
                stage: label.clone(),
                detail: "Add a non-root USER in the final image stage".into(),
            });
        }
        if final_stage.healthcheck.is_empty() {
            findings.push(Finding {
                title: "Missing HEALTHCHECK".into(),
                severity: Severity::Info,
                stage_index: final_stage.index,
                stage: label.clone(),
                detail: "No HEALTHCHECK instruction in final stage".into(),
            });
        }
    }

    let matched_stages: Vec<bool> = std::iter::once(false)
        .chain(stages.iter().map(|st| {
            let Some(ref want) = stage_filter else {
                return true;
            };
            st.index.to_string() == *want
                || (!st.alias.is_empty() && st.alias.eq_ignore_ascii_case(want))
        }))
        .collect();

    let stage_entries: Vec<Entry> = stages
        .iter()
        .filter(|st| matched_stages[st.index])
        .map(|st| Entry {
            name: st.label.clone(),
            cells: vec![
                Cell::Text(st.base_image.clone()),
                Cell::Text(if st.user.is_empty() {
                    "(root)".into()
                } else {
                    st.user.clone()
                }),
                Cell::Text(st.ports.join(", ")),
                Cell::Text(if st.healthcheck.is_empty() {
                    "(none)".into()
                } else {
                    st.healthcheck.clone()
                }),
                Cell::Text(st.instruction_count.to_string()),
            ],
        })
        .collect();

    let inst_entries: Vec<Entry> = instructions
        .iter()
        .filter(|ins| match &stage_filter {
            None => true,
            Some(want) => {
                matched_stages
                    .get(ins.stage_index)
                    .copied()
                    .unwrap_or(false)
                    || ins.stage_label.eq_ignore_ascii_case(want)
            }
        })
        .map(|ins| Entry {
            name: format!("L{}", ins.line_no),
            cells: vec![
                Cell::Text(ins.stage_label.clone()),
                Cell::Text(ins.keyword.clone()),
                Cell::Text(ins.args_display.clone()),
                Cell::Text(ins.notes.join("; ")),
            ],
        })
        .collect();

    let finding_entries: Vec<Entry> = findings
        .iter()
        .filter(|f| match &stage_filter {
            None => true,
            Some(want) => {
                matched_stages.get(f.stage_index).copied().unwrap_or(false)
                    || f.stage.eq_ignore_ascii_case(want)
                    || f.stage.strip_prefix('#').is_some_and(|s| {
                        s == want
                            || s.strip_prefix(want.as_str())
                                .is_some_and(|rest| rest.starts_with(' '))
                    })
            }
        })
        .map(|f| Entry {
            name: f.title.clone(),
            cells: vec![
                Cell::Text(f.severity.label().into()),
                Cell::Text(f.stage.clone()),
                Cell::Text(f.detail.clone()),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    if !stage_entries.is_empty() {
        sections.push(Section {
            title: "Stages".into(),
            columns: vec![
                "Stage".into(),
                "Base image".into(),
                "User".into(),
                "Ports".into(),
                "Healthcheck".into(),
                "Instructions".into(),
            ],
            entries: stage_entries,
        });
    }
    if !inst_entries.is_empty() {
        sections.push(Section {
            title: "Instructions".into(),
            columns: vec![
                "#".into(),
                "Stage".into(),
                "Instruction".into(),
                "Arguments".into(),
                "Notes".into(),
            ],
            entries: inst_entries,
        });
    }
    if !finding_entries.is_empty() {
        sections.push(Section {
            title: "Audit findings".into(),
            columns: vec![
                "Finding".into(),
                "Severity".into(),
                "Stage".into(),
                "Detail".into(),
            ],
            entries: finding_entries,
        });
    }

    let final_stage = stages.last().expect("at least one stage");
    let stages_str = stages.len().to_string();
    let final_user = if final_stage.user.is_empty() {
        if final_stage.base_image.eq_ignore_ascii_case("scratch") {
            "(scratch)"
        } else {
            "(root)"
        }
    } else {
        final_stage.user.as_str()
    };
    let inst_count_str = instructions.len().to_string();
    let findings_str = if findings.is_empty() {
        String::new()
    } else {
        format!("{} issues", findings.len())
    };
    let masked_str = if masked_count > 0 {
        format!("{masked_count} sensitive values")
    } else {
        String::new()
    };

    let title = custom_title.unwrap_or_else(|| {
        if language == "containerfile" {
            "Containerfile".into()
        } else {
            "Dockerfile".into()
        }
    });

    let overview = [
        ("Stages", stages_str.as_str()),
        ("Final Base", final_stage.base_image.as_str()),
        ("Final User", final_user),
        ("Instructions", inst_count_str.as_str()),
        ("Findings", findings_str.as_str()),
        ("Masked", masked_str.as_str()),
    ];

    Ok(render_disclosure_view(
        layout,
        &RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang: "dockerfile",
            source_label: source_label_for_lang(language),
            include_source,
        },
        &overview,
        &sections,
    ))
}

fn parse_logical_lines(source: &str) -> Result<Vec<(usize, String)>, String> {
    let mut escape_char = '\\';
    let mut seen_instruction = false;
    let mut lines_out = Vec::new();

    let mut current_line_no = 0usize;
    let mut current_buf = String::new();
    let mut heredoc_ends = std::collections::VecDeque::new();

    for (idx, raw) in source.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw.strip_suffix('\r').unwrap_or(raw);

        if let Some(marker) = heredoc_ends.front() {
            if line.trim() == marker {
                heredoc_ends.pop_front();
            }
            continue;
        }

        let trimmed = line.trim();
        if current_buf.is_empty() {
            if trimmed.is_empty() {
                continue;
            }
            if let Some(comment_body) = trimmed.strip_prefix('#') {
                if !seen_instruction
                    && let Some((dir_k, dir_v)) = comment_body.trim().split_once('=')
                    && dir_k.trim().eq_ignore_ascii_case("escape")
                {
                    let val = dir_v.trim();
                    let mut chars = val.chars();
                    if let (Some(ch), None) = (chars.next(), chars.next())
                        && matches!(ch, '\\' | '`')
                    {
                        escape_char = ch;
                    } else {
                        return Err(format!(
                            "line {line_no}: invalid # escape directive '{val}'"
                        ));
                    }
                }
                continue;
            }
            seen_instruction = true;
            current_line_no = line_no;
        } else if trimmed.starts_with('#') {
            continue;
        }

        let trimmed_end = line.trim_end();
        if let Some(before_escape) = trimmed_end.strip_suffix(escape_char) {
            current_buf.push_str(before_escape);
            current_buf.push(' ');
        } else {
            current_buf.push_str(line);
            let completed = std::mem::take(&mut current_buf);
            heredoc_ends.extend(find_heredoc_markers(&completed));
            lines_out.push((current_line_no, completed));
        }
    }

    if !current_buf.is_empty() {
        heredoc_ends.extend(find_heredoc_markers(&current_buf));
        lines_out.push((current_line_no, current_buf));
    }
    if let Some(marker) = heredoc_ends.front() {
        return Err(format!("unclosed heredoc '{marker}' in Dockerfile"));
    }

    Ok(lines_out)
}

fn find_heredoc_markers(stmt: &str) -> Vec<String> {
    let (kw, _) = split_keyword_args(stmt.trim());
    if !kw.eq_ignore_ascii_case("RUN") && !kw.eq_ignore_ascii_case("COPY") {
        return Vec::new();
    }
    let mut markers = Vec::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let bytes = stmt.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_double {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if in_single {
            if b == b'\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if b == b'\'' {
            in_single = true;
            i += 1;
            continue;
        }
        if b == b'"' {
            in_double = true;
            i += 1;
            continue;
        }
        if b == b'<' {
            let lt_count = bytes[i..].iter().take_while(|&&x| x == b'<').count();
            if lt_count == 2 {
                let mut j = i + 2;
                if bytes.get(j) == Some(&b'-') {
                    j += 1;
                }
                let quote = match bytes.get(j) {
                    Some(&q @ (b'\'' | b'"')) => {
                        j += 1;
                        Some(q)
                    }
                    Some(&b'\\') => {
                        j += 1;
                        None
                    }
                    _ => None,
                };
                let start = j;
                while j < bytes.len() {
                    let c = bytes[j];
                    if let Some(q) = quote {
                        if c == q {
                            break;
                        }
                    } else if c.is_ascii_whitespace() {
                        break;
                    }
                    j += 1;
                }
                if j > start {
                    let tag = &stmt[start..j];
                    if tag
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
                    {
                        markers.push(tag.to_owned());
                        i = if quote.is_some() && j < bytes.len() {
                            j + 1
                        } else {
                            j
                        };
                        continue;
                    }
                }
            }
            i += lt_count;
            continue;
        }
        i += 1;
    }
    markers
}

fn split_keyword_args(stmt: &str) -> (&str, &str) {
    match stmt.find(char::is_whitespace) {
        Some(idx) => (&stmt[..idx], stmt[idx..].trim_start()),
        None => (stmt, ""),
    }
}

fn is_known_instruction(kw: &str) -> bool {
    matches!(
        kw,
        "FROM"
            | "ARG"
            | "ENV"
            | "RUN"
            | "COPY"
            | "ADD"
            | "EXPOSE"
            | "WORKDIR"
            | "USER"
            | "VOLUME"
            | "LABEL"
            | "CMD"
            | "ENTRYPOINT"
            | "HEALTHCHECK"
            | "STOPSIGNAL"
            | "SHELL"
            | "ONBUILD"
            | "MAINTAINER"
    )
}

fn parse_from_args(rest: &str) -> Option<(String, String)> {
    let mut tokens = rest.split_whitespace().peekable();
    while let Some(tok) = tokens.peek() {
        if tok.starts_with("--") {
            tokens.next();
        } else {
            break;
        }
    }
    let image = tokens.next()?.to_owned();
    let alias = match (tokens.next(), tokens.next()) {
        (Some(as_kw), Some(name)) if as_kw.eq_ignore_ascii_case("AS") => name.to_owned(),
        _ => String::new(),
    };
    Some((image, alias))
}

fn is_unpinned_image(image: &str) -> bool {
    if image.contains("@sha256:") {
        return false;
    }
    let last_segment = image.rsplit('/').next().unwrap_or(image);
    match last_segment.split_once(':') {
        None => true,
        Some((_, tag)) => tag.is_empty() || tag.eq_ignore_ascii_case("latest"),
    }
}

fn inspect_and_mask_assignments(
    keyword: &str,
    rest: &str,
    mask: bool,
    masked_count: &mut usize,
) -> (String, bool) {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return (String::new(), false);
    }

    // Legacy `ENV KEY VALUE` syntax when no unquoted `=` precedes whitespace.
    let pairs = parse_env_pairs(trimmed, keyword == "ENV");
    if pairs.is_empty() && keyword == "ENV" {
        let (key, val) = split_keyword_args(trimmed);
        if !key.is_empty() {
            let unquoted = trim_matching_quotes(val);
            let (masked_val, sensitive) = mask_secret_if_sensitive(key, unquoted, true);
            if sensitive {
                let shown = if mask {
                    *masked_count += 1;
                    masked_val.as_str()
                } else {
                    val
                };
                return (format!("{key} {shown}"), true);
            }
        }
        return (trimmed.to_owned(), false);
    }

    if pairs.is_empty() {
        return (trimmed.to_owned(), false);
    }

    let mut out = String::new();
    let mut any_secret = false;
    for (idx, (key, val, had_equals)) in pairs.into_iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        if had_equals {
            let unquoted = trim_matching_quotes(val);
            let (masked_val, sensitive) = mask_secret_if_sensitive(key, unquoted, true);
            if sensitive {
                any_secret = true;
                let shown = if mask {
                    *masked_count += 1;
                    masked_val.as_str()
                } else {
                    val
                };
                let _ = write!(out, "{key}={shown}");
            } else {
                let _ = write!(out, "{key}={val}");
            }
        } else {
            out.push_str(key);
        }
    }
    (out, any_secret)
}

fn parse_env_pairs(input: &str, allow_legacy_env: bool) -> Vec<(&str, &str, bool)> {
    let mut out = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() {
            let Some(ch) = input[i..].chars().next() else {
                break;
            };
            if ch.is_whitespace() {
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len() {
            let Some(ch) = input[i..].chars().next() else {
                break;
            };
            if ch.is_whitespace() || ch == '=' {
                break;
            }
            i += ch.len_utf8();
        }
        let key = &input[key_start..i];
        if bytes.get(i) == Some(&b'=') {
            i += 1;
            let val_start = i;
            let mut quote: Option<char> = None;
            while i < bytes.len() {
                let Some(ch) = input[i..].chars().next() else {
                    break;
                };
                if ch == '\\' && i + 1 < bytes.len() {
                    let next_len = input[i + 1..].chars().next().map_or(0, char::len_utf8);
                    i += 1 + next_len;
                    continue;
                }
                if let Some(q) = quote {
                    if ch == q {
                        quote = None;
                    }
                    i += ch.len_utf8();
                } else if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                    i += 1;
                } else if ch.is_whitespace() {
                    break;
                } else {
                    i += ch.len_utf8();
                }
            }
            let val = &input[val_start..i];
            out.push((key, val, true));
        } else {
            if allow_legacy_env && out.is_empty() && i < bytes.len() {
                // First token had no `=`: legacy `ENV KEY VAL` if remaining tokens exist.
                return Vec::new();
            }
            out.push((key, "", false));
        }
    }
    out
}

fn trim_matching_quotes(val: &str) -> &str {
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        &val[1..val.len() - 1]
    } else {
        val
    }
}

fn parse_add_args(rest: &str) -> (bool, Vec<String>) {
    let mut has_checksum = false;
    let mut cur = rest.trim_start();
    while cur.starts_with("--") {
        let tok_end = cur.find(char::is_whitespace).unwrap_or(cur.len());
        let flag = &cur[..tok_end];
        if let Some((k, v)) = flag.split_once('=')
            && k.eq_ignore_ascii_case("--checksum")
            && !v.trim().is_empty()
        {
            has_checksum = true;
        }
        cur = cur[tok_end..].trim_start();
    }
    if cur.starts_with('[')
        && let Ok(mut arr) = serde_json::from_str::<Vec<String>>(cur)
    {
        if arr.len() > 1 {
            arr.pop();
        }
        return (has_checksum, arr);
    }
    let mut tokens: Vec<String> = cur
        .split_whitespace()
        .filter(|tok| !tok.starts_with("--"))
        .map(str::to_owned)
        .collect();
    if tokens.len() > 1 {
        tokens.pop();
    }
    (has_checksum, tokens)
}

fn is_archive_name(src: &str) -> bool {
    const ARCHIVE_EXTS: &[&str] = &[
        ".tar", ".tar.gz", ".tgz", ".tar.bz2", ".tar.xz", ".gz", ".bz2", ".xz",
    ];
    let bytes = src.as_bytes();
    ARCHIVE_EXTS.iter().any(|ext| {
        bytes.len() >= ext.len()
            && bytes[bytes.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes())
    })
}

fn pipes_remote_download_to_shell(lower_cmd: &str) -> bool {
    let bytes = lower_cmd.as_bytes();
    let mut cmd_segments = Vec::new();
    let mut seg_start = 0usize;
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if b == b'\\' && quote != Some(b'\'') {
            escaped = true;
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            i += 1;
            continue;
        }
        if b == b';' {
            cmd_segments.push(&lower_cmd[seg_start..i]);
            i += 1;
            seg_start = i;
        } else if (b == b'&' || b == b'|') && bytes.get(i + 1) == Some(&b) {
            cmd_segments.push(&lower_cmd[seg_start..i]);
            i += 2;
            seg_start = i;
        } else {
            i += 1;
        }
    }
    cmd_segments.push(&lower_cmd[seg_start..]);

    for seg in cmd_segments {
        let mut stages = Vec::new();
        let s_bytes = seg.as_bytes();
        let mut st_start = 0usize;
        let mut j = 0usize;
        let mut q: Option<u8> = None;
        let mut esc = false;
        while j < s_bytes.len() {
            let b = s_bytes[j];
            if esc {
                esc = false;
                j += 1;
                continue;
            }
            if b == b'\\' && q != Some(b'\'') {
                esc = true;
                j += 1;
                continue;
            }
            if let Some(cur_q) = q {
                if b == cur_q {
                    q = None;
                }
                j += 1;
                continue;
            }
            if b == b'"' || b == b'\'' {
                q = Some(b);
                j += 1;
                continue;
            }
            if b == b'|' {
                stages.push(&seg[st_start..j]);
                j += 1;
                st_start = j;
            } else {
                j += 1;
            }
        }
        stages.push(&seg[st_start..]);

        for pair in stages.windows(2) {
            let lhs_has_fetcher = pair[0]
                .split_whitespace()
                .any(|tok| matches!(tok, "curl" | "wget"));
            let rhs_exe = pair[1].split_whitespace().next().unwrap_or("");
            if lhs_has_fetcher
                && matches!(
                    rhs_exe,
                    "sh" | "bash" | "/bin/sh" | "/bin/bash" | "dash" | "ash" | "zsh" | "/bin/zsh"
                )
            {
                return true;
            }
        }
    }
    false
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, fmt::Write as _};

use crate::{
    Theme,
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{
        Cell, Entry, Layout, RenderConfig, append_source_disclosure, parse_include_source,
        render_disclosure_view, render_source_only, source_label_for_lang,
    },
    fence::{DiagramImage, render_image},
    inline::escape,
    util::truncate_chars,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, bool_attr,
    findings_section, findings_summary_count, findings_to_extract, nonempty_attr, push_finding,
    push_section,
};

// ============================================================================
// 1. WireGuard (`wireguard preview` / `wg preview`)
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum WgLayout {
    Table,
    Tree,
    Diagram,
    Source,
}

impl WgLayout {
    fn parse(attrs: &str) -> Result<Self, String> {
        match attribute(attrs, "layout").as_deref() {
            None | Some("table") => Ok(Self::Table),
            Some("tree") => Ok(Self::Tree),
            Some("diagram" | "svg") => Ok(Self::Diagram),
            Some("source") => Ok(Self::Source),
            Some(_) => Err("expected layout=table, tree, diagram, svg, or source".into()),
        }
    }
}

struct WgPeer {
    label: String,
    public_key: String,
    allowed_ips: String,
    endpoint: String,
    keepalive: String,
    has_psk: bool,
}

struct ParsedWireGuard {
    address: String,
    listen_port: String,
    dns: String,
    interface_entries: Vec<Entry>,
    peers: Vec<WgPeer>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render_wireguard(source: &str, attrs: &str, theme: Option<&Theme>) -> Rendered {
    let layout = WgLayout::parse(attrs)?;
    let include_source = parse_include_source(attrs)?;
    let mask = bool_attr(attrs, "mask", true)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "WireGuard configuration".into());

    let parsed = parse_wireguard(source, mask)?;
    let redacted_src;
    let display_source = if mask {
        redacted_src = redact_wireguard_source(source);
        redacted_src.as_str()
    } else {
        source
    };

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source: display_source,
        source_lang: "ini",
        source_label: source_label_for_lang("wireguard"),
        include_source,
    };

    match layout {
        WgLayout::Source => Ok(render_source_only(&config)),
        WgLayout::Diagram => {
            let svg = render_wg_svg(&parsed, theme)?;
            let mut html = render_image(source, "wireguard", attrs, DiagramImage::Svg(svg))?;
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        WgLayout::Table | WgLayout::Tree => {
            let mut sections = Vec::new();
            push_section(
                &mut sections,
                "Interface",
                &["Directive", "Value"],
                parsed.interface_entries,
            );
            let peer_entries: Vec<Entry> = parsed
                .peers
                .iter()
                .map(|p| Entry {
                    name: p.label.clone(),
                    cells: vec![
                        Cell::Text(truncate_chars(&p.public_key, 24)),
                        Cell::Text(if p.allowed_ips.is_empty() {
                            "—".into()
                        } else {
                            p.allowed_ips.clone()
                        }),
                        Cell::Text(if p.endpoint.is_empty() {
                            "—".into()
                        } else {
                            p.endpoint.clone()
                        }),
                        Cell::Text(
                            if p.has_psk {
                                "Configured (masked)"
                            } else {
                                "None"
                            }
                            .into(),
                        ),
                        Cell::Text(if p.keepalive.is_empty() {
                            "—".into()
                        } else {
                            format!("{}s", p.keepalive)
                        }),
                    ],
                })
                .collect();
            push_section(
                &mut sections,
                "Peers",
                &[
                    "Peer",
                    "PublicKey",
                    "AllowedIPs",
                    "Endpoint",
                    "PresharedKey",
                    "Keepalive",
                ],
                peer_entries,
            );
            if let Some(sec) =
                findings_section("Static security audits", "Section", &parsed.findings)
            {
                sections.push(sec);
            }

            let peer_count = parsed.peers.len().to_string();
            let finding_summary = findings_summary_count(parsed.findings.len());
            let mut overview = Vec::new();
            if !parsed.address.is_empty() {
                overview.push(("Address", parsed.address.as_str()));
            }
            if !parsed.listen_port.is_empty() {
                overview.push(("ListenPort", parsed.listen_port.as_str()));
            }
            if !parsed.dns.is_empty() {
                overview.push(("DNS", parsed.dns.as_str()));
            }
            overview.push(("Peers", peer_count.as_str()));
            if !finding_summary.is_empty() {
                overview.push(("Audits", finding_summary.as_str()));
            }
            let disc = if layout == WgLayout::Tree {
                Layout::Tree
            } else {
                Layout::Table
            };
            Ok(render_disclosure_view(disc, &config, &overview, &sections))
        }
    }
}

pub(super) fn render_wireguard_svg(
    source: &str,
    attrs: &str,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    if WgLayout::parse(attrs)? != WgLayout::Diagram {
        return Ok(None);
    }
    let parsed = parse_wireguard(source, true)?;
    render_wg_svg(&parsed, theme).map(Some)
}

pub(super) fn extract_wireguard(source: &str) -> SpecBlockExtraction {
    let Ok(parsed) = parse_wireguard(source, true) else {
        return SpecBlockExtraction::default();
    };
    let entities = parsed
        .peers
        .iter()
        .map(|p| ExtractedEntity {
            kind: "wireguard-peer".into(),
            id: p.label.clone(),
            anchor: None,
            label: Some(p.allowed_ips.clone()),
            references: if p.endpoint.is_empty() {
                Vec::new()
            } else {
                vec![p.endpoint.clone()]
            },
        })
        .collect();
    SpecBlockExtraction {
        title: Some("WireGuard configuration".into()),
        entities,
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_wireguard(source: &str, mask: bool) -> Result<ParsedWireGuard, String> {
    let mut section: Option<String> = None;
    let mut address = String::new();
    let mut listen_port = String::new();
    let mut dns = String::new();
    let mut has_private_key = false;
    let mut interface_entries = Vec::new();
    let mut peers: Vec<WgPeer> = Vec::new();
    let mut findings = Vec::new();
    let mut seen_pubkeys = HashSet::new();
    let mut last_comment = String::new();

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(comment) = trimmed.strip_prefix('#') {
            last_comment = comment.trim().to_owned();
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let sec_name = trimmed[1..trimmed.len() - 1].trim();
            if sec_name.eq_ignore_ascii_case("Interface") {
                section = Some("Interface".into());
            } else if sec_name.eq_ignore_ascii_case("Peer") {
                if peers.len() >= MAX_SPEC_ROWS {
                    return Err("WireGuard config exceeds 1024 peers".into());
                }
                let label = if last_comment.is_empty() {
                    format!("Peer #{}", peers.len() + 1)
                } else {
                    std::mem::take(&mut last_comment)
                };
                peers.push(WgPeer {
                    label,
                    public_key: String::new(),
                    allowed_ips: String::new(),
                    endpoint: String::new(),
                    keepalive: String::new(),
                    has_psk: false,
                });
                section = Some("Peer".into());
            } else {
                return Err(format!(
                    "line {line_no}: unknown WireGuard section '[{sec_name}]'"
                ));
            }
            continue;
        }
        last_comment.clear();
        let Some((raw_k, raw_v)) = trimmed.split_once('=') else {
            return Err(format!(
                "line {line_no}: expected 'Key = Value' in WireGuard config"
            ));
        };
        let k = raw_k.trim();
        let v = raw_v.trim();
        match section.as_deref() {
            Some("Interface") => {
                let shown = if k.eq_ignore_ascii_case("PrivateKey") {
                    has_private_key = true;
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "PrivateKey present in WireGuard config",
                        "Interface.PrivateKey",
                        "WireGuard PrivateKey detected; masked by default",
                    );
                    if mask {
                        "<redacted>".to_owned()
                    } else {
                        v.to_owned()
                    }
                } else {
                    if k.eq_ignore_ascii_case("Address") {
                        address = v.to_owned();
                    } else if k.eq_ignore_ascii_case("ListenPort") {
                        listen_port = v.to_owned();
                    } else if k.eq_ignore_ascii_case("DNS") {
                        dns = v.to_owned();
                    }
                    v.to_owned()
                };
                interface_entries.push(Entry {
                    name: k.to_owned(),
                    cells: vec![Cell::Text(shown)],
                });
            }
            Some("Peer") => {
                let peer = peers.last_mut().expect("peer initialized");
                if k.eq_ignore_ascii_case("PublicKey") {
                    peer.public_key = v.to_owned();
                    if !seen_pubkeys.insert(v.to_owned()) {
                        push_finding(
                            &mut findings,
                            Severity::High,
                            "Duplicate peer PublicKey",
                            &peer.label,
                            "Multiple [Peer] sections share the same PublicKey",
                        );
                    }
                } else if k.eq_ignore_ascii_case("PresharedKey") {
                    peer.has_psk = true;
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "PresharedKey embedded in config",
                        &peer.label,
                        "WireGuard PresharedKey detected; masked by default",
                    );
                } else if k.eq_ignore_ascii_case("AllowedIPs") {
                    peer.allowed_ips = v.to_owned();
                    if v.contains("0.0.0.0/0") || v.contains("::/0") {
                        push_finding(
                            &mut findings,
                            Severity::Info,
                            "Full-tunnel default route (0.0.0.0/0 or ::/0)",
                            &peer.label,
                            format!(
                                "Peer '{}' routes all traffic via AllowedIPs = {v}",
                                peer.label
                            ),
                        );
                    }
                } else if k.eq_ignore_ascii_case("Endpoint") {
                    peer.endpoint = v.to_owned();
                } else if k.eq_ignore_ascii_case("PersistentKeepalive") {
                    peer.keepalive = v.to_owned();
                }
            }
            _ => {
                return Err(format!(
                    "line {line_no}: WireGuard directive outside [Interface] or [Peer]"
                ));
            }
        }
    }

    if interface_entries.is_empty() && peers.is_empty() {
        return Err("expected [Interface] or [Peer] section in WireGuard config".into());
    }
    if !has_private_key && !interface_entries.is_empty() {
        push_finding(
            &mut findings,
            Severity::Info,
            "Interface missing PrivateKey",
            "Interface",
            "Interface block does not specify PrivateKey (expected if injected externally)",
        );
    }
    for p in &peers {
        if p.public_key.is_empty() {
            push_finding(
                &mut findings,
                Severity::High,
                "Peer missing PublicKey",
                &p.label,
                format!("Peer '{}' has no PublicKey", p.label),
            );
        }
        if p.allowed_ips.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Peer missing AllowedIPs",
                &p.label,
                format!("Peer '{}' has no AllowedIPs routing prefix", p.label),
            );
        }
    }

    Ok(ParsedWireGuard {
        address,
        listen_port,
        dns,
        interface_entries,
        peers,
        findings,
    })
}

fn redact_wireguard_source(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        if let Some((k, _)) = line.split_once('=')
            && (k.trim().eq_ignore_ascii_case("PrivateKey")
                || k.trim().eq_ignore_ascii_case("PresharedKey"))
        {
            out.push_str(k.trim_end());
            out.push_str(" = <redacted>\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn render_wg_svg(parsed: &ParsedWireGuard, theme: Option<&Theme>) -> Result<String, String> {
    if parsed.peers.len() > 24 {
        return Err("WireGuard diagram supports at most 24 peers".into());
    }
    let text_color = theme.and_then(|t| t.color("text")).unwrap_or("#1f2937");
    let muted = theme.and_then(|t| t.color("muted")).unwrap_or("#6b7280");
    let accent = theme
        .and_then(|t| t.color("primary"))
        .or_else(|| theme.and_then(|t| t.chart_colors().first().map(String::as_str)))
        .unwrap_or("#2563eb");
    let surface = theme
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#f8fafc");
    let border = theme.and_then(|t| t.color("border")).unwrap_or("#cbd5e1");

    let pad = 24usize;
    let hub_w = 200usize;
    let hub_h = 64usize;
    let peer_w = 240usize;
    let peer_h = 56usize;
    let gap_x = 80usize;
    let gap_y = 16usize;
    let peer_rows = parsed.peers.len().max(1);
    let total_peer_h = peer_rows * peer_h + peer_rows.saturating_sub(1) * gap_y;
    let width = pad * 2 + hub_w + gap_x + peer_w;
    let height = pad * 2 + total_peer_h.max(hub_h);

    let hub_x = pad;
    let hub_y = (height - hub_h) / 2;
    let peer_x = pad + hub_w + gap_x;

    let mut svg = String::new();
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" style=\"background:transparent;font-family:ui-sans-serif,system-ui,sans-serif\">"
    );

    // Hub box
    let hub_sub = if parsed.address.is_empty() {
        "WireGuard Interface".to_owned()
    } else {
        truncate_chars(&parsed.address, 26)
    };
    let _ = writeln!(
        svg,
        "<g><rect x=\"{hub_x}\" y=\"{hub_y}\" width=\"{hub_w}\" height=\"{hub_h}\" rx=\"10\" fill=\"{surface}\" stroke=\"{accent}\" stroke-width=\"2\"/>"
    );
    let _ = writeln!(
        svg,
        "<text x=\"{}\" y=\"{}\" font-size=\"12\" font-weight=\"700\" fill=\"{text_color}\">Local Interface</text>",
        hub_x + 14,
        hub_y + 26
    );
    let _ = writeln!(
        svg,
        "<text x=\"{}\" y=\"{}\" font-size=\"10.5\" fill=\"{muted}\">{}</text></g>",
        hub_x + 14,
        hub_y + 46,
        escape(&hub_sub)
    );

    // Peers & links
    for (i, peer) in parsed.peers.iter().enumerate() {
        let py = pad + i * (peer_h + gap_y);
        let x1 = hub_x + hub_w;
        let y1 = hub_y + hub_h / 2;
        let x2 = peer_x;
        let y2 = py + peer_h / 2;
        let mid = (x1 + x2) / 2;
        let dash = if peer.has_psk {
            ""
        } else {
            " stroke-dasharray=\"5 3\""
        };
        let _ = writeln!(
            svg,
            "<path d=\"M {x1} {y1} C {mid} {y1}, {mid} {y2}, {x2} {y2}\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"1.6\"{dash}/>"
        );
        let title_lbl = truncate_chars(&peer.label, 24);
        let sub = if !peer.allowed_ips.is_empty() {
            truncate_chars(&peer.allowed_ips, 30)
        } else {
            truncate_chars(&peer.endpoint, 30)
        };
        let _ = writeln!(
            svg,
            "<g><rect x=\"{peer_x}\" y=\"{py}\" width=\"{peer_w}\" height=\"{peer_h}\" rx=\"8\" fill=\"{surface}\" stroke=\"{border}\" stroke-width=\"1.5\"/>"
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"12\" font-weight=\"700\" fill=\"{text_color}\">{}</text>",
            peer_x + 12,
            py + 22,
            escape(&title_lbl)
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"10\" fill=\"{muted}\">{}</text></g>",
            peer_x + 12,
            py + 40,
            escape(&sub)
        );
    }

    svg.push_str("</svg>");
    Ok(svg)
}

// ============================================================================
// 2. OpenSSH Client Config (`ssh-config preview`)
// ============================================================================

struct SshHostBlock {
    pattern: String,
    hostname: String,
    user: String,
    port: String,
    proxy_jump: String,
    identity_file: String,
    extra: Vec<String>,
}

struct ParsedSshConfig {
    hosts: Vec<SshHostBlock>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render_ssh_config(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let host_filter = attribute(attrs, "host");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "SSH client configuration".into());

    let parsed = parse_ssh_config(source)?;
    let view = spec_layout.view(&title, source, "ssh-config", "ssh-config");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let entries: Vec<Entry> = parsed
        .hosts
        .iter()
        .filter(|h| {
            host_filter.as_deref().is_none_or(|f| {
                h.pattern
                    .to_ascii_lowercase()
                    .contains(&f.to_ascii_lowercase())
            })
        })
        .map(|h| Entry {
            name: h.pattern.clone(),
            cells: vec![
                Cell::Text(or_dash(&h.hostname)),
                Cell::Text(or_dash(&h.user)),
                Cell::Text(if h.port.is_empty() {
                    "22".into()
                } else {
                    h.port.clone()
                }),
                Cell::Text(or_dash(&h.proxy_jump)),
                Cell::Text(or_dash(&h.identity_file)),
                Cell::Text(if h.extra.is_empty() {
                    "—".into()
                } else {
                    h.extra.join("; ")
                }),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Host blocks",
        &[
            "Host",
            "HostName",
            "User",
            "Port",
            "ProxyJump",
            "IdentityFile",
            "Options",
        ],
        entries,
    );
    if let Some(sec) = findings_section("Static hardening audits", "Host", &parsed.findings) {
        sections.push(sec);
    }

    let host_count = parsed.hosts.len().to_string();
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = vec![("Host blocks", host_count.as_str())];
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract_ssh_config(source: &str) -> SpecBlockExtraction {
    let Ok(parsed) = parse_ssh_config(source) else {
        return SpecBlockExtraction::default();
    };
    let entities = parsed
        .hosts
        .iter()
        .map(|h| ExtractedEntity {
            kind: "ssh-host".into(),
            id: h.pattern.clone(),
            anchor: None,
            label: (!h.hostname.is_empty()).then_some(h.hostname.clone()),
            references: if h.proxy_jump.is_empty() {
                Vec::new()
            } else {
                vec![h.proxy_jump.clone()]
            },
        })
        .collect();
    SpecBlockExtraction {
        title: Some("SSH client configuration".into()),
        entities,
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_ssh_config(source: &str) -> Result<ParsedSshConfig, String> {
    let mut hosts: Vec<SshHostBlock> = Vec::new();
    let mut findings = Vec::new();
    let mut directive_count = 0usize;

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        directive_count += 1;
        if directive_count > MAX_SPEC_ROWS {
            return Err("SSH config exceeds 1024 directives".into());
        }
        let (key, val) = split_ssh_kv(line).ok_or_else(|| {
            format!("line {line_no}: expected 'Keyword Value' in ssh_config, found '{line}'")
        })?;
        let lower = key.to_ascii_lowercase();
        if lower == "host" || lower == "match" {
            let label = if lower == "match" {
                format!("Match {val}")
            } else {
                val.to_owned()
            };
            hosts.push(SshHostBlock {
                pattern: label,
                hostname: String::new(),
                user: String::new(),
                port: String::new(),
                proxy_jump: String::new(),
                identity_file: String::new(),
                extra: Vec::new(),
            });
            continue;
        }
        if hosts.is_empty() {
            hosts.push(SshHostBlock {
                pattern: "(global)".into(),
                hostname: String::new(),
                user: String::new(),
                port: String::new(),
                proxy_jump: String::new(),
                identity_file: String::new(),
                extra: Vec::new(),
            });
        }
        let cur = hosts.last_mut().expect("host block");
        let vl = val.to_ascii_lowercase();
        match lower.as_str() {
            "hostname" => cur.hostname = val.to_owned(),
            "user" => cur.user = val.to_owned(),
            "port" => cur.port = val.to_owned(),
            "proxyjump" => cur.proxy_jump = val.to_owned(),
            "identityfile" => cur.identity_file = val.to_owned(),
            "forwardagent" => {
                cur.extra.push(format!("ForwardAgent={val}"));
                if vl == "yes" {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "SSH agent forwarding enabled",
                        &cur.pattern,
                        "ForwardAgent yes exposes local SSH agent sockets to the remote host",
                    );
                }
            }
            "stricthostkeychecking" => {
                cur.extra.push(format!("StrictHostKeyChecking={val}"));
                if vl == "no" || vl == "off" {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Host key verification disabled",
                        &cur.pattern,
                        "StrictHostKeyChecking no disables MITM protection",
                    );
                }
            }
            "userknownhostsfile" => {
                cur.extra.push(format!("UserKnownHostsFile={val}"));
                if vl == "/dev/null" {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Known hosts discarded (/dev/null)",
                        &cur.pattern,
                        "UserKnownHostsFile /dev/null prevents host key pinning",
                    );
                }
            }
            "ciphers" | "macs" | "kexalgorithms" | "hostkeyalgorithms" => {
                cur.extra.push(format!("{key}={val}"));
                if vl.contains("cbc")
                    || vl.contains("sha1")
                    || vl.contains("arcfour")
                    || vl.contains("3des")
                    || vl.contains("group1-")
                    || vl.contains("ssh-dss")
                {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Legacy/weak SSH cryptography",
                        &cur.pattern,
                        format!("{key} includes deprecated/weak algorithm(s): {val}"),
                    );
                }
            }
            _ => cur.extra.push(format!("{key}={val}")),
        }
    }

    if hosts.is_empty() {
        return Err("expected at least one SSH config directive".into());
    }
    Ok(ParsedSshConfig { hosts, findings })
}

fn split_ssh_kv(line: &str) -> Option<(&str, &str)> {
    let idx = line.find(|c: char| c.is_whitespace() || c == '=')?;
    let key = line[..idx].trim();
    let val = line[idx + 1..].trim_start_matches([' ', '\t', '=']).trim();
    (!key.is_empty() && !val.is_empty()).then_some((key, val))
}

fn or_dash(s: &str) -> String {
    if s.is_empty() {
        "—".into()
    } else {
        s.to_owned()
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use base64::{Engine, engine::general_purpose::STANDARD};

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{Cell, Entry, Layout},
};

use super::{
    AuditFinding, Rendered, Severity, SpecLayout, bool_attr, findings_section,
    findings_summary_count, findings_to_extract, nonempty_attr, push_finding, push_section,
};

const MAX_PEM_BLOCKS: usize = 32;
const MAX_ASN1_DEPTH: usize = 32;

/// SHA-256 helper reusing `crate::util::Sha256` for X.509 fingerprints and SD-JWT digests.
pub(super) fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hasher = crate::util::Sha256::new();
    hasher.update(data);
    hasher.finalize()
}

fn hex_colon(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            s.push(':');
        }
        let _ = write!(s, "{b:02X}");
    }
    s
}

struct PemBlock {
    label: String,
    der: Vec<u8>,
}

struct ParsedCert {
    version: u8,
    serial: String,
    sig_alg_oid: String,
    sig_alg_name: String,
    issuer: String,
    subject: String,
    not_before: String,
    not_after: String,
    not_before_sort: Option<i64>,
    not_after_sort: Option<i64>,
    spki_desc: String,
    rsa_bits: Option<usize>,
    is_ca: Option<bool>,
    path_len: Option<u64>,
    key_usage: Vec<String>,
    ext_key_usage: Vec<String>,
    sans: Vec<String>,
    fingerprint: String,
}

struct ParsedCsr {
    version: u8,
    subject: String,
    spki_desc: String,
    rsa_bits: Option<usize>,
    sig_alg_oid: String,
    sig_alg_name: String,
    sans: Vec<String>,
    fingerprint: String,
}

enum InspectedBlock {
    Certificate(ParsedCert),
    Csr(ParsedCsr),
    PublicKey {
        label: String,
        spki_desc: String,
        fingerprint: String,
    },
    PrivateKey {
        label: String,
        byte_len: usize,
    },
    Unknown {
        label: String,
        byte_len: usize,
        fingerprint: String,
    },
}

struct ParsedPemDocument {
    blocks: Vec<InspectedBlock>,
    findings: Vec<AuditFinding>,
    has_private_key: bool,
}

pub(super) fn render(source: &str, language: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let mask = bool_attr(attrs, "mask", true)?;
    let default_title = match language {
        "csr" => "PKCS#10 CSR inspection",
        "pem" => "PEM / X.509 inspection",
        _ => "X.509 certificate inspection",
    };
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| default_title.into());

    let parsed = parse_pem_document(source, language)?;
    let masked_source;
    let display_source = if mask && parsed.has_private_key {
        masked_source = redact_private_key_pem(source);
        masked_source.as_str()
    } else {
        source
    };

    let view = spec_layout.view(&title, display_source, "pem", language);
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    let mut cert_entries = Vec::new();
    let mut csr_entries = Vec::new();
    let mut ext_entries = Vec::new();
    let mut key_entries = Vec::new();

    for (idx, block) in parsed.blocks.iter().enumerate() {
        let label_idx = format!("#{}", idx + 1);
        match block {
            InspectedBlock::Certificate(cert) => {
                let name = if cert.subject.is_empty() {
                    format!("Certificate {label_idx}")
                } else {
                    cert.subject.clone()
                };
                cert_entries.push(Entry {
                    name: name.clone(),
                    cells: vec![
                        Cell::Text(format!("v{}", cert.version)),
                        Cell::Text(cert.issuer.clone()),
                        Cell::Text(format!("{} → {}", cert.not_before, cert.not_after)),
                        Cell::Text(cert.spki_desc.clone()),
                        Cell::Text(cert.sig_alg_name.clone()),
                        Cell::Text(cert.serial.clone()),
                        Cell::Text(cert.fingerprint.clone()),
                    ],
                });
                let ca_text = match (cert.is_ca, cert.path_len) {
                    (Some(true), Some(n)) => format!("CA:TRUE (pathlen:{n})"),
                    (Some(true), None) => "CA:TRUE".into(),
                    (Some(false), _) => "CA:FALSE".into(),
                    (None, _) => "—".into(),
                };
                let ku = if cert.key_usage.is_empty() {
                    "—".into()
                } else {
                    cert.key_usage.join(", ")
                };
                let eku = if cert.ext_key_usage.is_empty() {
                    "—".into()
                } else {
                    cert.ext_key_usage.join(", ")
                };
                let san = if cert.sans.is_empty() {
                    "—".into()
                } else {
                    cert.sans.join(", ")
                };
                ext_entries.push(Entry {
                    name,
                    cells: vec![
                        Cell::Text(ca_text),
                        Cell::Text(ku),
                        Cell::Text(eku),
                        Cell::Text(san),
                    ],
                });
            }
            InspectedBlock::Csr(csr) => {
                let name = if csr.subject.is_empty() {
                    format!("CSR {label_idx}")
                } else {
                    csr.subject.clone()
                };
                let san = if csr.sans.is_empty() {
                    "—".into()
                } else {
                    csr.sans.join(", ")
                };
                csr_entries.push(Entry {
                    name,
                    cells: vec![
                        Cell::Text(format!("v{}", csr.version)),
                        Cell::Text(csr.spki_desc.clone()),
                        Cell::Text(csr.sig_alg_name.clone()),
                        Cell::Text(san),
                        Cell::Text(csr.fingerprint.clone()),
                    ],
                });
            }
            InspectedBlock::PublicKey {
                label,
                spki_desc,
                fingerprint,
                ..
            } => {
                key_entries.push(Entry {
                    name: format!("{label} ({label_idx})"),
                    cells: vec![
                        Cell::Text("Public key".into()),
                        Cell::Text(spki_desc.clone()),
                        Cell::Text(fingerprint.clone()),
                    ],
                });
            }
            InspectedBlock::PrivateKey { label, byte_len } => {
                key_entries.push(Entry {
                    name: format!("{label} ({label_idx})"),
                    cells: vec![
                        Cell::Text("PRIVATE KEY (redacted)".into()),
                        Cell::Text(format!("{byte_len} DER bytes")),
                        Cell::Text("<redacted>".into()),
                    ],
                });
            }
            InspectedBlock::Unknown {
                label,
                byte_len,
                fingerprint,
            } => {
                key_entries.push(Entry {
                    name: format!("{label} ({label_idx})"),
                    cells: vec![
                        Cell::Text("PEM block".into()),
                        Cell::Text(format!("{byte_len} DER bytes")),
                        Cell::Text(fingerprint.clone()),
                    ],
                });
            }
        }
    }

    push_section(
        &mut sections,
        "Certificates",
        &[
            "Subject",
            "Version",
            "Issuer",
            "Validity (UTC)",
            "Public key",
            "Signature algorithm",
            "Serial",
            "SHA-256 fingerprint",
        ],
        cert_entries,
    );
    push_section(
        &mut sections,
        "X.509 extensions",
        &[
            "Subject",
            "BasicConstraints",
            "KeyUsage",
            "ExtKeyUsage",
            "SAN",
        ],
        ext_entries,
    );
    push_section(
        &mut sections,
        "Certificate signing requests (CSR)",
        &[
            "Subject",
            "Version",
            "Public key",
            "Signature algorithm",
            "Requested SAN",
            "SHA-256 fingerprint",
        ],
        csr_entries,
    );
    push_section(
        &mut sections,
        "Keys & PEM blocks",
        &["Block", "Kind", "Details", "SHA-256 fingerprint"],
        key_entries,
    );
    if let Some(sec) = findings_section("Static security audits", "Subject", &parsed.findings) {
        sections.push(sec);
    }

    let block_count = parsed.blocks.len().to_string();
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = vec![("PEM blocks", block_count.as_str())];
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract(source: &str, language: &str) -> SpecBlockExtraction {
    let Ok(parsed) = parse_pem_document(source, language) else {
        return SpecBlockExtraction::default();
    };
    let mut entities = Vec::new();
    for (idx, block) in parsed.blocks.iter().enumerate() {
        match block {
            InspectedBlock::Certificate(cert) => {
                entities.push(ExtractedEntity {
                    kind: "certificate".into(),
                    id: if cert.serial.is_empty() {
                        format!("cert-{}", idx + 1)
                    } else {
                        cert.serial.clone()
                    },
                    anchor: None,
                    label: Some(cert.subject.clone()),
                    references: cert.sans.clone(),
                });
            }
            InspectedBlock::Csr(csr) => {
                entities.push(ExtractedEntity {
                    kind: "csr".into(),
                    id: format!("csr-{}", idx + 1),
                    anchor: None,
                    label: Some(csr.subject.clone()),
                    references: csr.sans.clone(),
                });
            }
            _ => {}
        }
    }
    SpecBlockExtraction {
        title: Some("X.509 / PEM inspection".into()),
        entities,
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_pem_document(source: &str, language: &str) -> Result<ParsedPemDocument, String> {
    let raw_blocks = parse_pem_blocks(source, language)?;
    let mut blocks = Vec::with_capacity(raw_blocks.len());
    let mut findings = Vec::new();
    let mut has_private_key = false;

    for (idx, pem) in raw_blocks.into_iter().enumerate() {
        let upper = pem.label.to_ascii_uppercase();
        let block_id = format!("Block #{} ({})", idx + 1, pem.label);
        if upper.contains("PRIVATE KEY") {
            has_private_key = true;
            push_finding(
                &mut findings,
                Severity::High,
                "Private key embedded in document",
                &block_id,
                "PEM private key material detected; redacted by default and should never be published in Markdown",
            );
            blocks.push(InspectedBlock::PrivateKey {
                label: pem.label,
                byte_len: pem.der.len(),
            });
            continue;
        }
        let fingerprint = hex_colon(&sha256(&pem.der));
        if upper == "CERTIFICATE" || upper == "X509 CERTIFICATE" || upper == "TRUSTED CERTIFICATE" {
            let cert = parse_x509_cert(&pem.der, fingerprint)?;
            audit_certificate(&cert, &mut findings);
            blocks.push(InspectedBlock::Certificate(cert));
        } else if upper == "CERTIFICATE REQUEST" || upper == "NEW CERTIFICATE REQUEST" {
            let csr = parse_pkcs10_csr(&pem.der, fingerprint)?;
            audit_csr(&csr, &mut findings);
            blocks.push(InspectedBlock::Csr(csr));
        } else if upper == "PUBLIC KEY" {
            let (spki_desc, rsa_bits) = parse_spki(&pem.der)?;
            if let Some(bits) = rsa_bits
                && bits < 2048
            {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Weak RSA public key",
                    &block_id,
                    format!("RSA key size is {bits} bits (< 2048 bits)"),
                );
            }
            blocks.push(InspectedBlock::PublicKey {
                label: pem.label,
                spki_desc,
                fingerprint,
            });
        } else {
            blocks.push(InspectedBlock::Unknown {
                label: pem.label,
                byte_len: pem.der.len(),
                fingerprint,
            });
        }
    }

    Ok(ParsedPemDocument {
        blocks,
        findings,
        has_private_key,
    })
}

fn parse_pem_blocks(source: &str, language: &str) -> Result<Vec<PemBlock>, String> {
    let mut blocks = Vec::new();
    let mut current_label: Option<String> = None;
    let mut current_b64 = String::new();

    for raw_line in source.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("-----BEGIN ")
            && let Some(label) = rest.strip_suffix("-----")
        {
            if current_label.is_some() {
                return Err("nested or unclosed PEM -----BEGIN block".into());
            }
            let label = label.trim();
            if label.is_empty() {
                return Err("empty PEM block label".into());
            }
            current_label = Some(label.to_owned());
            current_b64.clear();
            continue;
        }
        if let Some(rest) = line.strip_prefix("-----END ")
            && let Some(end_label) = rest.strip_suffix("-----")
        {
            let Some(start_label) = current_label.take() else {
                return Err("unexpected PEM -----END without matching -----BEGIN".into());
            };
            if start_label != end_label.trim() {
                return Err(format!(
                    "mismatched PEM header '{start_label}' and footer '{}'",
                    end_label.trim()
                ));
            }
            let der = STANDARD
                .decode(current_b64.as_bytes())
                .map_err(|e| format!("invalid base64 in PEM block '{start_label}': {e}"))?;
            if der.is_empty() {
                return Err(format!("empty PEM block '{start_label}'"));
            }
            blocks.push(PemBlock {
                label: start_label,
                der,
            });
            if blocks.len() > MAX_PEM_BLOCKS {
                return Err(format!("PEM input exceeds {MAX_PEM_BLOCKS} blocks"));
            }
            current_b64.clear();
            continue;
        }
        if current_label.is_some() {
            // Skip legacy PEM headers such as Proc-Type / DEK-Info
            if line.contains(':') {
                continue;
            }
            current_b64.push_str(line);
        }
    }

    if let Some(unclosed) = current_label {
        return Err(format!("unclosed PEM block '{unclosed}'"));
    }

    if blocks.is_empty() {
        // Fallback: allow raw single Base64 DER without PEM armor
        let compact: String = source.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.is_empty() {
            return Err("expected PEM or Base64 DER certificate/CSR".into());
        }
        let der = STANDARD
            .decode(compact.as_bytes())
            .map_err(|_| "expected PEM (-----BEGIN ...-----) or Base64 DER input".to_owned())?;
        let label = if language == "csr" {
            "CERTIFICATE REQUEST"
        } else {
            "CERTIFICATE"
        };
        blocks.push(PemBlock {
            label: label.to_owned(),
            der,
        });
    }

    Ok(blocks)
}

fn redact_private_key_pem(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut in_private = false;
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("-----BEGIN ")
            && let Some(label) = rest.strip_suffix("-----")
            && label.to_ascii_uppercase().contains("PRIVATE KEY")
        {
            in_private = true;
            out.push_str(line);
            out.push('\n');
            out.push_str("<redacted private key material>\n");
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("-----END ")
            && let Some(label) = rest.strip_suffix("-----")
            && in_private
            && label.to_ascii_uppercase().contains("PRIVATE KEY")
        {
            in_private = false;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if !in_private {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn audit_certificate(cert: &ParsedCert, findings: &mut Vec<AuditFinding>) {
    let subject = if cert.subject.is_empty() {
        cert.serial.as_str()
    } else {
        cert.subject.as_str()
    };
    if is_weak_sig_oid(&cert.sig_alg_oid) {
        push_finding(
            findings,
            Severity::High,
            "Deprecated weak signature algorithm",
            subject,
            format!(
                "Certificate uses weak signature algorithm {}",
                cert.sig_alg_name
            ),
        );
    }
    if let Some(note) = pqc_oid_note(&cert.sig_alg_oid) {
        push_finding(
            findings,
            Severity::Info,
            "Post-quantum signature algorithm",
            subject,
            note,
        );
    }
    if let Some(bits) = cert.rsa_bits
        && bits < 2048
    {
        push_finding(
            findings,
            Severity::High,
            "Weak RSA key length",
            subject,
            format!("RSA public key is {bits} bits (minimum recommended is 2048 bits)"),
        );
    }
    if cert.version < 3 {
        push_finding(
            findings,
            Severity::Medium,
            "Legacy X.509 certificate version",
            subject,
            format!(
                "Certificate is X.509 v{} (v3 required for standard extensions)",
                cert.version
            ),
        );
    }
    if let (Some(nb), Some(na)) = (cert.not_before_sort, cert.not_after_sort) {
        if na <= nb {
            push_finding(
                findings,
                Severity::High,
                "Invalid validity window",
                subject,
                format!(
                    "notAfter ({}) is not after notBefore ({})",
                    cert.not_after, cert.not_before
                ),
            );
        } else if !cert.is_ca.unwrap_or(false) && (na - nb) > 398 * 86_400 {
            push_finding(
                findings,
                Severity::Info,
                "Long leaf certificate validity",
                subject,
                format!(
                    "Validity period spans {} days (> 398-day CA/B Forum public TLS limit)",
                    (na - nb) / 86_400
                ),
            );
        }
    }
    if !cert.subject.is_empty() && cert.subject == cert.issuer {
        if cert.is_ca == Some(true) {
            push_finding(
                findings,
                Severity::Info,
                "Self-signed CA certificate",
                subject,
                "Subject matches Issuer with CA:TRUE (root trust anchor)",
            );
        } else {
            push_finding(
                findings,
                Severity::Medium,
                "Self-signed non-CA certificate",
                subject,
                "Subject matches Issuer without CA:TRUE",
            );
        }
    }
    if cert.is_ca != Some(true) && cert.sans.is_empty() {
        push_finding(
            findings,
            Severity::Medium,
            "Missing Subject Alternative Name (SAN)",
            subject,
            "Leaf certificate has no subjectAltName extension (modern TLS clients ignore CN)",
        );
    }
}

fn audit_csr(csr: &ParsedCsr, findings: &mut Vec<AuditFinding>) {
    let subject = if csr.subject.is_empty() {
        "CSR"
    } else {
        csr.subject.as_str()
    };
    if is_weak_sig_oid(&csr.sig_alg_oid) {
        push_finding(
            findings,
            Severity::High,
            "Deprecated weak CSR signature algorithm",
            subject,
            format!("CSR uses weak signature algorithm {}", csr.sig_alg_name),
        );
    }
    if let Some(note) = pqc_oid_note(&csr.sig_alg_oid) {
        push_finding(
            findings,
            Severity::Info,
            "Post-quantum CSR algorithm",
            subject,
            note,
        );
    }
    if let Some(bits) = csr.rsa_bits
        && bits < 2048
    {
        push_finding(
            findings,
            Severity::High,
            "Weak RSA key length in CSR",
            subject,
            format!("Requested RSA public key is {bits} bits (< 2048 bits)"),
        );
    }
}

// --- Minimal bounded ASN.1 DER decoder ---

#[derive(Clone, Copy)]
struct DerNode<'a> {
    tag: u8,
    content: &'a [u8],
}

fn read_tlv<'a>(input: &'a [u8], depth: usize) -> Result<(DerNode<'a>, &'a [u8]), String> {
    if depth > MAX_ASN1_DEPTH {
        return Err("ASN.1 DER nesting exceeds 32 levels".into());
    }
    if input.len() < 2 {
        return Err("truncated ASN.1 DER element".into());
    }
    let tag = input[0];
    if tag & 0x1F == 0x1F {
        return Err("unsupported high-tag-number ASN.1 element".into());
    }
    let len_byte = input[1];
    let (len, header_len) = if len_byte & 0x80 == 0 {
        (usize::from(len_byte), 2usize)
    } else {
        let count = usize::from(len_byte & 0x7F);
        if count == 0 || count > 4 {
            return Err("invalid or unsupported ASN.1 DER length encoding".into());
        }
        if input.len() < 2 + count {
            return Err("truncated ASN.1 DER length".into());
        }
        let mut len = 0usize;
        for &b in &input[2..2 + count] {
            len = (len << 8) | usize::from(b);
        }
        (len, 2 + count)
    };
    let end = header_len
        .checked_add(len)
        .ok_or_else(|| "ASN.1 DER length overflow".to_owned())?;
    if end > input.len() {
        return Err("ASN.1 DER element exceeds input bounds".into());
    }
    Ok((
        DerNode {
            tag,
            content: &input[header_len..end],
        },
        &input[end..],
    ))
}

fn expect_seq<'a>(input: &'a [u8], depth: usize) -> Result<(DerNode<'a>, &'a [u8]), String> {
    let (node, rest) = read_tlv(input, depth)?;
    if node.tag != 0x30 {
        return Err(format!(
            "expected ASN.1 SEQUENCE (0x30), found 0x{:02X}",
            node.tag
        ));
    }
    Ok((node, rest))
}

fn parse_x509_cert(der: &[u8], fingerprint: String) -> Result<ParsedCert, String> {
    let (cert_seq, _) = expect_seq(der, 0)?;
    let (tbs_seq, rest) = expect_seq(cert_seq.content, 1)?;
    let (sig_alg_seq, _) = expect_seq(rest, 1)?;
    let (sig_alg_oid, _) = parse_alg_id(sig_alg_seq.content)?;

    let mut cur = tbs_seq.content;
    // Optional [0] EXPLICIT version (default v1 = 0)
    let version = if cur.first() == Some(&0xA0) {
        let (ver_ctx, next) = read_tlv(cur, 2)?;
        cur = next;
        let (ver_int, _) = read_tlv(ver_ctx.content, 3)?;
        let raw_v = ver_int.content.last().copied().unwrap_or(0);
        raw_v.saturating_add(1)
    } else {
        1
    };

    // serialNumber INTEGER
    let (serial_node, next) = read_tlv(cur, 2)?;
    if serial_node.tag != 0x02 {
        return Err("expected X.509 serialNumber INTEGER".into());
    }
    cur = next;
    let serial = hex_colon(serial_node.content);

    // signature AlgorithmIdentifier
    let (tbs_sig_alg, next) = expect_seq(cur, 2)?;
    cur = next;
    let (tbs_sig_oid, _) = parse_alg_id(tbs_sig_alg.content)?;
    let effective_sig_oid = if sig_alg_oid.is_empty() {
        tbs_sig_oid
    } else {
        sig_alg_oid
    };
    let sig_alg_name = oid_display_name(&effective_sig_oid);

    // issuer Name
    let (issuer_seq, next) = expect_seq(cur, 2)?;
    cur = next;
    let issuer = parse_name(issuer_seq.content)?;

    // validity SEQUENCE { notBefore, notAfter }
    let (val_seq, next) = expect_seq(cur, 2)?;
    cur = next;
    let (nb_node, val_rest) = read_tlv(val_seq.content, 3)?;
    let (na_node, _) = read_tlv(val_rest, 3)?;
    let (not_before, not_before_sort) = parse_asn1_time(nb_node)?;
    let (not_after, not_after_sort) = parse_asn1_time(na_node)?;

    // subject Name
    let (subj_seq, next) = expect_seq(cur, 2)?;
    cur = next;
    let subject = parse_name(subj_seq.content)?;

    // subjectPublicKeyInfo SEQUENCE
    let (spki_node, next) = expect_seq(cur, 2)?;
    cur = next;
    let (spki_desc, rsa_bits) = parse_spki_inner(spki_node.content)?;

    // Optional fields: [1] issuerUniqueID, [2] subjectUniqueID, [3] EXPLICIT extensions
    let mut is_ca = None;
    let mut path_len = None;
    let mut key_usage = Vec::new();
    let mut ext_key_usage = Vec::new();
    let mut sans = Vec::new();

    while !cur.is_empty() {
        let (opt_node, next) = read_tlv(cur, 2)?;
        cur = next;
        if opt_node.tag == 0xA3 {
            let (ext_seq, _) = expect_seq(opt_node.content, 3)?;
            parse_extensions(
                ext_seq.content,
                &mut is_ca,
                &mut path_len,
                &mut key_usage,
                &mut ext_key_usage,
                &mut sans,
            )?;
        }
    }

    Ok(ParsedCert {
        version,
        serial,
        sig_alg_oid: effective_sig_oid,
        sig_alg_name,
        issuer,
        subject,
        not_before,
        not_after,
        not_before_sort,
        not_after_sort,
        spki_desc,
        rsa_bits,
        is_ca,
        path_len,
        key_usage,
        ext_key_usage,
        sans,
        fingerprint,
    })
}

fn parse_pkcs10_csr(der: &[u8], fingerprint: String) -> Result<ParsedCsr, String> {
    let (csr_seq, _) = expect_seq(der, 0)?;
    let (info_seq, rest) = expect_seq(csr_seq.content, 1)?;
    let (sig_alg_seq, _) = expect_seq(rest, 1)?;
    let (sig_alg_oid, _) = parse_alg_id(sig_alg_seq.content)?;
    let sig_alg_name = oid_display_name(&sig_alg_oid);

    let (ver_node, next) = read_tlv(info_seq.content, 2)?;
    let version = ver_node
        .content
        .last()
        .copied()
        .unwrap_or(0)
        .saturating_add(1);
    let (subj_seq, next) = expect_seq(next, 2)?;
    let subject = parse_name(subj_seq.content)?;
    let (spki_seq, mut attr_cur) = expect_seq(next, 2)?;
    let (spki_desc, rsa_bits) = parse_spki_inner(spki_seq.content)?;

    let mut sans = Vec::new();
    if !attr_cur.is_empty()
        && let Ok((attrs_ctx, _)) = read_tlv(attr_cur, 2)
        && attrs_ctx.tag == 0xA0
    {
        attr_cur = attrs_ctx.content;
        while !attr_cur.is_empty() {
            let Ok((attr_seq, next_attr)) = expect_seq(attr_cur, 3) else {
                break;
            };
            attr_cur = next_attr;
            if let Ok((oid_node, vals_rest)) = read_tlv(attr_seq.content, 4)
                && oid_node.tag == 0x06
                && decode_oid(oid_node.content).as_deref() == Ok("1.2.840.113549.1.9.14")
                && let Ok((set_node, _)) = read_tlv(vals_rest, 4)
                && let Ok((ext_seq, _)) = expect_seq(set_node.content, 5)
            {
                let mut dummy_ca = None;
                let mut dummy_pl = None;
                let mut dummy_ku = Vec::new();
                let mut dummy_eku = Vec::new();
                let _ = parse_extensions(
                    ext_seq.content,
                    &mut dummy_ca,
                    &mut dummy_pl,
                    &mut dummy_ku,
                    &mut dummy_eku,
                    &mut sans,
                );
            }
        }
    }

    Ok(ParsedCsr {
        version,
        subject,
        spki_desc,
        rsa_bits,
        sig_alg_oid,
        sig_alg_name,
        sans,
        fingerprint,
    })
}

fn parse_spki(der: &[u8]) -> Result<(String, Option<usize>), String> {
    let (seq, _) = expect_seq(der, 0)?;
    parse_spki_inner(seq.content)
}

fn parse_spki_inner(seq_content: &[u8]) -> Result<(String, Option<usize>), String> {
    let (alg_seq, rest) = expect_seq(seq_content, 3)?;
    let (alg_oid, param_oid) = parse_alg_id(alg_seq.content)?;
    let (bit_str, _) = read_tlv(rest, 3)?;
    if bit_str.tag != 0x03 || bit_str.content.is_empty() {
        return Err("expected BIT STRING in SubjectPublicKeyInfo".into());
    }
    let key_bytes = &bit_str.content[1..];
    if alg_oid == "1.2.840.113549.1.1.1" {
        // rsaEncryption: inner SEQUENCE { modulus INTEGER, publicExponent INTEGER }
        let bits = expect_seq(key_bytes, 4)
            .ok()
            .and_then(|(rsa_seq, _)| read_tlv(rsa_seq.content, 5).ok())
            .filter(|(n, _)| n.tag == 0x02)
            .map(|(n, _)| {
                let trimmed = match n.content.first() {
                    Some(0x00) => &n.content[1..],
                    _ => n.content,
                };
                trimmed.len() * 8
            });
        let desc = match bits {
            Some(b) => format!("RSA ({b} bits)"),
            None => "RSA".into(),
        };
        Ok((desc, bits))
    } else if alg_oid == "1.2.840.10045.2.1" {
        let curve = param_oid
            .as_deref()
            .map(oid_display_name)
            .unwrap_or_else(|| "unknown curve".into());
        Ok((format!("EC ({curve})"), None))
    } else {
        Ok((oid_display_name(&alg_oid), None))
    }
}

fn parse_alg_id(content: &[u8]) -> Result<(String, Option<String>), String> {
    let (oid_node, rest) = read_tlv(content, 4)?;
    if oid_node.tag != 0x06 {
        return Err("expected OID in AlgorithmIdentifier".into());
    }
    let oid = decode_oid(oid_node.content)?;
    let param_oid = if !rest.is_empty()
        && let Ok((param_node, _)) = read_tlv(rest, 4)
        && param_node.tag == 0x06
    {
        decode_oid(param_node.content).ok()
    } else {
        None
    };
    Ok((oid, param_oid))
}

fn parse_name(mut cur: &[u8]) -> Result<String, String> {
    let mut parts = Vec::new();
    while !cur.is_empty() {
        let (rdn_set, next) = read_tlv(cur, 3)?;
        cur = next;
        let mut set_cur = rdn_set.content;
        while !set_cur.is_empty() {
            let (atv, next_atv) = expect_seq(set_cur, 4)?;
            set_cur = next_atv;
            let (oid_node, val_rest) = read_tlv(atv.content, 5)?;
            let (val_node, _) = read_tlv(val_rest, 5)?;
            let oid = decode_oid(oid_node.content)?;
            let key = rdn_oid_short(&oid);
            let value = String::from_utf8_lossy(val_node.content);
            parts.push(format!("{key}={value}"));
        }
    }
    Ok(parts.join(", "))
}

fn parse_extensions(
    mut cur: &[u8],
    is_ca: &mut Option<bool>,
    path_len: &mut Option<u64>,
    key_usage: &mut Vec<String>,
    ext_key_usage: &mut Vec<String>,
    sans: &mut Vec<String>,
) -> Result<(), String> {
    while !cur.is_empty() {
        let (ext_seq, next) = expect_seq(cur, 4)?;
        cur = next;
        let (oid_node, mut ext_rest) = read_tlv(ext_seq.content, 5)?;
        if oid_node.tag != 0x06 {
            continue;
        }
        let oid = decode_oid(oid_node.content)?;
        // Optional critical BOOLEAN
        if ext_rest.first() == Some(&0x01) {
            let (_, after_crit) = read_tlv(ext_rest, 5)?;
            ext_rest = after_crit;
        }
        let Ok((oct, _)) = read_tlv(ext_rest, 5) else {
            continue;
        };
        if oct.tag != 0x04 {
            continue;
        }
        match oid.as_str() {
            "2.5.29.19" => {
                // BasicConstraints ::= SEQUENCE { cA BOOLEAN DEFAULT FALSE, pathLenConstraint INTEGER OPTIONAL }
                if let Ok((bc_seq, _)) = expect_seq(oct.content, 6) {
                    let mut c = bc_seq.content;
                    let mut ca_val = false;
                    if let Ok((first, rest)) = read_tlv(c, 7) {
                        if first.tag == 0x01 {
                            ca_val = first.content.first().copied().unwrap_or(0) != 0;
                            c = rest;
                        }
                        if !c.is_empty()
                            && let Ok((pl, _)) = read_tlv(c, 7)
                            && pl.tag == 0x02
                        {
                            let mut val = 0u64;
                            for &b in pl.content {
                                val = (val << 8) | u64::from(b);
                            }
                            *path_len = Some(val);
                        }
                    }
                    *is_ca = Some(ca_val);
                }
            }
            "2.5.29.15" => {
                // KeyUsage ::= BIT STRING
                if let Ok((bs, _)) = read_tlv(oct.content, 6)
                    && bs.tag == 0x03
                    && bs.content.len() >= 2
                {
                    let unused = usize::from(bs.content[0]);
                    let bytes = &bs.content[1..];
                    const NAMES: [&str; 9] = [
                        "digitalSignature",
                        "contentCommitment",
                        "keyEncipherment",
                        "dataEncipherment",
                        "keyAgreement",
                        "keyCertSign",
                        "cRLSign",
                        "encipherOnly",
                        "decipherOnly",
                    ];
                    let total_bits = bytes.len() * 8 - unused.min(7);
                    for (bit_idx, name) in NAMES.iter().enumerate() {
                        if bit_idx < total_bits {
                            let byte = bytes[bit_idx / 8];
                            let mask = 0x80u8 >> (bit_idx % 8);
                            if (byte & mask) != 0 {
                                key_usage.push((*name).to_owned());
                            }
                        }
                    }
                }
            }
            "2.5.29.37" => {
                // ExtKeyUsageSyntax ::= SEQUENCE OF KeyPurposeId
                if let Ok((eku_seq, _)) = expect_seq(oct.content, 6) {
                    let mut c = eku_seq.content;
                    while !c.is_empty() {
                        let Ok((eku_oid, next_eku)) = read_tlv(c, 7) else {
                            break;
                        };
                        c = next_eku;
                        if eku_oid.tag == 0x06
                            && let Ok(s) = decode_oid(eku_oid.content)
                        {
                            ext_key_usage.push(oid_display_name(&s));
                        }
                    }
                }
            }
            "2.5.29.17" => {
                // SubjectAltName ::= GeneralNames (SEQUENCE OF GeneralName)
                if let Ok((san_seq, _)) = expect_seq(oct.content, 6) {
                    let mut c = san_seq.content;
                    while !c.is_empty() {
                        let Ok((gn, next_gn)) = read_tlv(c, 7) else {
                            break;
                        };
                        c = next_gn;
                        match gn.tag {
                            0x81 => {
                                sans.push(format!("email:{}", String::from_utf8_lossy(gn.content)))
                            }
                            0x82 => {
                                sans.push(format!("DNS:{}", String::from_utf8_lossy(gn.content)))
                            }
                            0x86 => {
                                sans.push(format!("URI:{}", String::from_utf8_lossy(gn.content)))
                            }
                            0x87 if gn.content.len() == 4 => sans.push(format!(
                                "IP:{}.{}.{}.{}",
                                gn.content[0], gn.content[1], gn.content[2], gn.content[3]
                            )),
                            0x87 if gn.content.len() == 16 => {
                                let groups: Vec<String> = gn
                                    .content
                                    .as_chunks::<2>()
                                    .0
                                    .iter()
                                    .map(|p| format!("{:x}", u16::from_be_bytes(*p)))
                                    .collect();
                                sans.push(format!("IP:{}", groups.join(":")));
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_asn1_time(node: DerNode<'_>) -> Result<(String, Option<i64>), String> {
    let raw =
        std::str::from_utf8(node.content).map_err(|_| "invalid UTF-8 in ASN.1 time".to_owned())?;
    let (year, rest): (i32, &str) = match node.tag {
        0x17 => {
            // UTCTime: YYMMDDHHMMSSZ
            if raw.len() < 12 {
                return Ok((raw.to_owned(), None));
            }
            let yy: i32 = raw[0..2].parse().unwrap_or(0);
            let y = if yy >= 50 { 1900 + yy } else { 2000 + yy };
            (y, &raw[2..])
        }
        0x18 => {
            // GeneralizedTime: YYYYMMDDHHMMSSZ
            if raw.len() < 14 {
                return Ok((raw.to_owned(), None));
            }
            let y: i32 = raw[0..4].parse().unwrap_or(0);
            (y, &raw[4..])
        }
        _ => return Ok((raw.to_owned(), None)),
    };
    let month: u32 = rest.get(0..2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let day: u32 = rest.get(2..4).and_then(|s| s.parse().ok()).unwrap_or(1);
    let hour: u32 = rest.get(4..6).and_then(|s| s.parse().ok()).unwrap_or(0);
    let min: u32 = rest.get(6..8).and_then(|s| s.parse().ok()).unwrap_or(0);
    let sec: u32 = rest.get(8..10).and_then(|s| s.parse().ok()).unwrap_or(0);
    let formatted = format!("{year:04}-{month:02}-{day:02} {hour:02}:{min:02}:{sec:02} UTC");
    let epoch = civil_to_unix_secs(year, month, day, hour, min, sec);
    Ok((formatted, epoch))
}

fn civil_to_unix_secs(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    min: u32,
    sec: u32,
) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + u64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + (doe as i64) - 719_468;
    Some(days * 86_400 + i64::from(hour) * 3_600 + i64::from(min) * 60 + i64::from(sec))
}

fn decode_oid(bytes: &[u8]) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("empty ASN.1 OBJECT IDENTIFIER".into());
    }
    let first = u64::from(bytes[0]);
    let (a, b) = if first < 40 {
        (0, first)
    } else if first < 80 {
        (1, first - 40)
    } else {
        (2, first - 80)
    };
    let mut out = format!("{a}.{b}");
    let mut i = 1;
    while i < bytes.len() {
        let mut val = 0u64;
        let mut count = 0usize;
        loop {
            if i >= bytes.len() {
                return Err("truncated ASN.1 OID arc".into());
            }
            let byte = bytes[i];
            i += 1;
            count += 1;
            if count > 9 {
                return Err("ASN.1 OID arc exceeds 64 bits".into());
            }
            val = (val << 7) | u64::from(byte & 0x7F);
            if (byte & 0x80) == 0 {
                break;
            }
        }
        let _ = write!(out, ".{val}");
    }
    Ok(out)
}

fn rdn_oid_short(oid: &str) -> &str {
    match oid {
        "2.5.4.3" => "CN",
        "2.5.4.6" => "C",
        "2.5.4.7" => "L",
        "2.5.4.8" => "ST",
        "2.5.4.10" => "O",
        "2.5.4.11" => "OU",
        "2.5.4.5" => "serialNumber",
        "1.2.840.113549.1.9.1" => "emailAddress",
        "0.9.2342.19200300.100.1.25" => "DC",
        other => other,
    }
}

fn is_weak_sig_oid(oid: &str) -> bool {
    matches!(
        oid,
        "1.2.840.113549.1.1.4"   // md5WithRSAEncryption
            | "1.2.840.113549.1.1.5" // sha1WithRSAEncryption
            | "1.2.840.10045.4.1"    // ecdsa-with-SHA1
            | "1.2.840.10040.4.3" // dsa-with-sha1
    )
}

fn pqc_oid_note(oid: &str) -> Option<&'static str> {
    match oid {
        "2.16.840.1.101.3.4.3.17" => {
            Some("Post-quantum ML-DSA-44 (FIPS 204 / RFC 9881, NIST Level 2)")
        }
        "2.16.840.1.101.3.4.3.18" => {
            Some("Post-quantum ML-DSA-65 (FIPS 204 / RFC 9881, NIST Level 3)")
        }
        "2.16.840.1.101.3.4.3.19" => {
            Some("Post-quantum ML-DSA-87 (FIPS 204 / RFC 9881, NIST Level 5)")
        }
        "2.16.840.1.101.3.4.3.20"
        | "2.16.840.1.101.3.4.3.21"
        | "2.16.840.1.101.3.4.3.22"
        | "2.16.840.1.101.3.4.3.23"
        | "2.16.840.1.101.3.4.3.24"
        | "2.16.840.1.101.3.4.3.25"
        | "2.16.840.1.101.3.4.3.26"
        | "2.16.840.1.101.3.4.3.27"
        | "2.16.840.1.101.3.4.3.28"
        | "2.16.840.1.101.3.4.3.29"
        | "2.16.840.1.101.3.4.3.30"
        | "2.16.840.1.101.3.4.3.31" => Some("Post-quantum SLH-DSA (FIPS 205 / RFC 9909)"),
        "2.16.840.1.101.3.4.4.1" | "2.16.840.1.101.3.4.4.2" | "2.16.840.1.101.3.4.4.3" => {
            Some("Post-quantum ML-KEM (FIPS 203 / RFC 9935)")
        }
        _ => None,
    }
}

fn oid_display_name(oid: &str) -> String {
    match oid {
        // Signature algorithms
        "1.2.840.113549.1.1.4" => "md5WithRSAEncryption".into(),
        "1.2.840.113549.1.1.5" => "sha1WithRSAEncryption".into(),
        "1.2.840.113549.1.1.11" => "sha256WithRSAEncryption".into(),
        "1.2.840.113549.1.1.12" => "sha384WithRSAEncryption".into(),
        "1.2.840.113549.1.1.13" => "sha512WithRSAEncryption".into(),
        "1.2.840.113549.1.1.10" => "RSASSA-PSS".into(),
        "1.2.840.10045.4.1" => "ecdsa-with-SHA1".into(),
        "1.2.840.10045.4.3.2" => "ecdsa-with-SHA256".into(),
        "1.2.840.10045.4.3.3" => "ecdsa-with-SHA384".into(),
        "1.2.840.10045.4.3.4" => "ecdsa-with-SHA512".into(),
        "1.3.101.112" => "Ed25519".into(),
        "1.3.101.113" => "Ed448".into(),
        // Curves
        "1.2.840.10045.3.1.7" => "P-256 (secp256r1)".into(),
        "1.3.132.0.34" => "P-384 (secp384r1)".into(),
        "1.3.132.0.35" => "P-521 (secp521r1)".into(),
        // PQC (FIPS 203/204/205)
        "2.16.840.1.101.3.4.3.17" => "ML-DSA-44".into(),
        "2.16.840.1.101.3.4.3.18" => "ML-DSA-65".into(),
        "2.16.840.1.101.3.4.3.19" => "ML-DSA-87".into(),
        "2.16.840.1.101.3.4.3.20" => "SLH-DSA-SHA2-128s".into(),
        "2.16.840.1.101.3.4.3.21" => "SLH-DSA-SHA2-128f".into(),
        "2.16.840.1.101.3.4.3.22" => "SLH-DSA-SHA2-192s".into(),
        "2.16.840.1.101.3.4.3.23" => "SLH-DSA-SHA2-192f".into(),
        "2.16.840.1.101.3.4.3.24" => "SLH-DSA-SHA2-256s".into(),
        "2.16.840.1.101.3.4.3.25" => "SLH-DSA-SHA2-256f".into(),
        "2.16.840.1.101.3.4.3.26" => "SLH-DSA-SHAKE-128s".into(),
        "2.16.840.1.101.3.4.3.27" => "SLH-DSA-SHAKE-128f".into(),
        "2.16.840.1.101.3.4.3.28" => "SLH-DSA-SHAKE-192s".into(),
        "2.16.840.1.101.3.4.3.29" => "SLH-DSA-SHAKE-192f".into(),
        "2.16.840.1.101.3.4.3.30" => "SLH-DSA-SHAKE-256s".into(),
        "2.16.840.1.101.3.4.3.31" => "SLH-DSA-SHAKE-256f".into(),
        "2.16.840.1.101.3.4.4.1" => "ML-KEM-512".into(),
        "2.16.840.1.101.3.4.4.2" => "ML-KEM-768".into(),
        "2.16.840.1.101.3.4.4.3" => "ML-KEM-1024".into(),
        // Extended Key Usage
        "1.3.6.1.5.5.7.3.1" => "serverAuth".into(),
        "1.3.6.1.5.5.7.3.2" => "clientAuth".into(),
        "1.3.6.1.5.5.7.3.3" => "codeSigning".into(),
        "1.3.6.1.5.5.7.3.4" => "emailProtection".into(),
        "1.3.6.1.5.5.7.3.8" => "timeStamping".into(),
        "1.3.6.1.5.5.7.3.9" => "OCSPSigning".into(),
        other => other.to_owned(),
    }
}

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

mod der;
mod oids;

use der::{parse_pkcs10_csr, parse_spki, parse_x509_cert};
use oids::{is_weak_sig_oid, pqc_oid_note};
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

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    if let Some(summary) = super::summarize_masked_view(render(source, "pem", "preview")) {
        return Some(summary);
    }
    if source.contains("PRIVATE KEY-----") {
        return Some(String::from(
            "[PEM / X.509 inspection]\n- Private key material redacted by default",
        ));
    }
    None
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

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bounded XML decoding, DTD-safe parsing, stylesheet discovery, and XMLDSig metadata inspection.

use std::borrow::Cow;

use encoding_rs::{EUC_JP, ISO_2022_JP, SHIFT_JIS, UTF_16BE, UTF_16LE};
use roxmltree::{Document, Node, ParsingOptions};

use crate::{
    error::GovXmlError,
    ir::{SignatureReference, SignatureSummary},
};

/// Default maximum XML payload size accepted by inspection and rendering (16 MiB).
pub const DEFAULT_MAX_XML_BYTES: usize = 16 * 1024 * 1024;
/// Default maximum XML node count passed to `roxmltree`.
pub const DEFAULT_MAX_XML_NODES: u32 = 65_536;
/// Default maximum flattened leaf fields collected into a [`crate::GovDocument`].
pub const DEFAULT_MAX_FIELDS: usize = 500;

const XMLDSIG_NS: &str = "http://www.w3.org/2000/09/xmldsig#";
const XADES_NS_PREFIX: &str = "http://uri.etsi.org/01903/";

/// Decode raw XML bytes into UTF-8 text.
///
/// Honors UTF-8/UTF-16 BOMs and `<?xml ... encoding="..."?>` declarations
/// (including `Shift_JIS`, `CP932`, `MS932`, `Windows-31J`, `EUC-JP`, `ISO-2022-JP`,
/// `UTF-16LE`, `UTF-16BE`). Falls back to UTF-8, ISO-2022-JP escape detection, or Shift_JIS.
pub fn decode_xml_bytes(data: &[u8]) -> String {
    if let Some(rest) = data.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        if let Ok(s) = std::str::from_utf8(rest) {
            return s.to_owned();
        }
        return SHIFT_JIS.decode(rest).0.into_owned();
    }
    if let Some(rest) = data.strip_prefix(&[0xFF, 0xFE]) {
        return UTF_16LE.decode_without_bom_handling(rest).0.into_owned();
    }
    if let Some(rest) = data.strip_prefix(&[0xFE, 0xFF]) {
        return UTF_16BE.decode_without_bom_handling(rest).0.into_owned();
    }

    if let Some(declared) = sniff_xml_declared_encoding(data) {
        let lower = declared.to_ascii_lowercase();
        match lower.as_str() {
            "utf-8" | "utf8" => {
                if let Ok(s) = std::str::from_utf8(data) {
                    return s.to_owned();
                }
            }
            "shift_jis" | "shift-jis" | "sjis" | "cp932" | "ms932" | "windows-31j" | "x-sjis"
            | "csshiftjis" => {
                return SHIFT_JIS.decode(data).0.into_owned();
            }
            "euc-jp" | "euc_jp" | "xeucjp" | "x-euc-jp" => {
                return EUC_JP.decode(data).0.into_owned();
            }
            "iso-2022-jp" | "csiso2022jp" => {
                return ISO_2022_JP.decode(data).0.into_owned();
            }
            "utf-16le" => return UTF_16LE.decode_without_bom_handling(data).0.into_owned(),
            "utf-16be" => return UTF_16BE.decode_without_bom_handling(data).0.into_owned(),
            "utf-16" => return UTF_16LE.decode(data).0.into_owned(),
            _ => {
                if let Some(enc) = encoding_rs::Encoding::for_label(lower.as_bytes()) {
                    return enc.decode(data).0.into_owned();
                }
            }
        }
    }

    if let Ok(s) = std::str::from_utf8(data) {
        return s.to_owned();
    }
    if data
        .windows(3)
        .any(|w| w == b"\x1b$B" || w == b"\x1b(B" || w == b"\x1b$@" || w == b"\x1b$(")
    {
        return ISO_2022_JP.decode(data).0.into_owned();
    }
    SHIFT_JIS.decode(data).0.into_owned()
}

/// Decode a UTF-8 or Shift_JIS text prefix purely for lightweight format sniffing.
pub(crate) fn sniff_head(data: &[u8], max_bytes: usize) -> String {
    let slice = &data[..data.len().min(max_bytes)];
    let slice = slice.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(slice);
    if let Ok(s) = std::str::from_utf8(slice) {
        return s.to_owned();
    }
    if let Some(declared) = sniff_xml_declared_encoding(slice) {
        let lower = declared.to_ascii_lowercase();
        if lower == "euc-jp" || lower == "euc_jp" {
            return EUC_JP.decode(slice).0.into_owned();
        }
    }
    SHIFT_JIS.decode(slice).0.into_owned()
}

/// Return true if raw bytes begin with an optional UTF-8 BOM and whitespace followed by `<`.
pub(crate) fn looks_like_xml(data: &[u8]) -> bool {
    let rest = data.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(data);
    rest.iter()
        .copied()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| b == b'<')
}

/// Extract the `encoding` attribute from an `<?xml ...?>` declaration in the first 256 ASCII bytes.
fn sniff_xml_declared_encoding(data: &[u8]) -> Option<String> {
    let head = &data[..data.len().min(256)];
    let start_pos = head.iter().position(|b| !b.is_ascii_whitespace())?;
    let rest = &head[start_pos..];
    if !rest.starts_with(b"<?xml") {
        return None;
    }
    let after_decl = rest.get(5..)?;
    if !after_decl.first().is_some_and(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let end_rel = after_decl.windows(2).position(|w| w == b"?>")?;
    let decl = std::str::from_utf8(&after_decl[..end_rel]).ok()?;
    parse_pseudo_attr(decl, "encoding")
}

/// Parse a pseudo-attribute such as `encoding="Shift_JIS"` or `href='notice.xsl'` from an XML PI.
pub(crate) fn parse_pseudo_attr(pi_body: &str, name: &str) -> Option<String> {
    let bytes = pi_body.as_bytes();
    let name_bytes = name.as_bytes();
    let mut i = 0;
    while i + name_bytes.len() < bytes.len() {
        let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace();
        if prev_ok && bytes[i..].len() >= name_bytes.len() {
            let candidate = &bytes[i..i + name_bytes.len()];
            if candidate.eq_ignore_ascii_case(name_bytes) {
                let mut pos = i + name_bytes.len();
                while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                if bytes.get(pos) == Some(&b'=') {
                    pos += 1;
                    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                        pos += 1;
                    }
                    let quote = *bytes.get(pos)?;
                    if quote == b'"' || quote == b'\'' {
                        pos += 1;
                        let value_start = pos;
                        let rel_end = bytes[value_start..].iter().position(|&b| b == quote)?;
                        return Some(
                            pi_body[value_start..value_start + rel_end]
                                .trim()
                                .to_owned(),
                        );
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Strip an external-only `<!DOCTYPE ...>` declaration while leaving any declaration
/// containing an internal DTD subset (`[`) intact so `roxmltree` rejects it.
pub fn strip_external_doctype(xml: &str) -> Cow<'_, str> {
    let Some(rel) = find_doctype_start(xml) else {
        return Cow::Borrowed(xml);
    };
    let rest = &xml[rel..];
    let mut in_quote: Option<u8> = None;
    let bytes = rest.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        match in_quote {
            Some(q) if b == q => in_quote = None,
            Some(_) => {}
            None => match b {
                b'"' | b'\'' => in_quote = Some(b),
                b'[' => return Cow::Borrowed(xml),
                b'>' => {
                    let end = rel + idx + 1;
                    let mut out = String::with_capacity(xml.len() - (end - rel));
                    out.push_str(&xml[..rel]);
                    out.push_str(&xml[end..]);
                    return Cow::Owned(out);
                }
                _ => {}
            },
        }
    }
    Cow::Borrowed(xml)
}

fn find_doctype_start(xml: &str) -> Option<usize> {
    let bytes = xml.as_bytes();
    let mut i = 0;
    while i + 9 <= bytes.len() {
        if bytes[i] == b'<' {
            if bytes[i..].starts_with(b"<!--") {
                if let Some(end) = bytes[i + 4..].windows(3).position(|w| w == b"-->") {
                    i += 4 + end + 3;
                    continue;
                }
                return None;
            }
            if bytes[i..].starts_with(b"<!DOCTYPE")
                && bytes.get(i + 9).is_some_and(|b| b.is_ascii_whitespace())
            {
                return Some(i);
            }
            if bytes[i..].starts_with(b"<?") {
                if let Some(end) = bytes[i + 2..].windows(2).position(|w| w == b"?>") {
                    i += 2 + end + 2;
                    continue;
                }
                return None;
            }
            if !bytes[i..].starts_with(b"<!") {
                return None;
            }
        }
        i += 1;
    }
    None
}

/// Parse XML safely with DTDs disabled and a hard node budget.
///
/// External-only `<!DOCTYPE ... SYSTEM "...">` declarations are stripped prior to parsing,
/// while declarations containing internal subsets (`<!DOCTYPE ... [ ... ]>`) are rejected.
pub fn parse_xml_safe(xml: &str, max_nodes: u32) -> Result<Document<'_>, GovXmlError> {
    if xml.len() > DEFAULT_MAX_XML_BYTES {
        return Err(GovXmlError::SizeLimit(format!(
            "XML exceeds {DEFAULT_MAX_XML_BYTES} bytes"
        )));
    }
    let clean = strip_external_doctype(xml);
    // Keep the borrowed path whenever possible; for owned stripped XML we must reject via
    // a helper or parse from the owned string in callers. Here we handle external DOCTYPE
    // seamlessly by checking Cow::Borrowed vs Owned.
    match clean {
        Cow::Borrowed(s) => Document::parse_with_options(
            s,
            ParsingOptions {
                allow_dtd: false,
                nodes_limit: max_nodes,
                ..ParsingOptions::default()
            },
        )
        .map_err(|e| GovXmlError::XmlParse(e.to_string())),
        Cow::Owned(_) => Err(GovXmlError::XmlParse(
            "caller must call strip_external_doctype before parse_xml_safe when an external DOCTYPE is present".into(),
        )),
    }
}

/// Parse XML strictly from an already-stripped `&str` with DTDs disabled and a node budget.
pub(crate) fn parse_xml_stripped(xml: &str, max_nodes: u32) -> Result<Document<'_>, GovXmlError> {
    if xml.len() > DEFAULT_MAX_XML_BYTES {
        return Err(GovXmlError::SizeLimit(format!(
            "XML exceeds {DEFAULT_MAX_XML_BYTES} bytes"
        )));
    }
    Document::parse_with_options(
        xml,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: max_nodes,
            ..ParsingOptions::default()
        },
    )
    .map_err(|e| GovXmlError::XmlParse(e.to_string()))
}

/// Extract the `href` target of the first non-alternate XSL `<?xml-stylesheet ...?>`
/// processing instruction in the XML prolog.
///
/// Scanning stops at the first element start tag so body content, CDATA, and comments are
/// ignored. Fragment references (`#...`), protocol-relative URLs (`//...`), and external URI
/// schemes (e.g., `http:`, `https:`, `file:`, `javascript:`) are rejected.
pub fn extract_stylesheet_href(xml: &str) -> Option<String> {
    let xml = xml.strip_prefix('\u{FEFF}').unwrap_or(xml);
    let bytes = xml.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'<' {
            return None;
        }
        if bytes[i..].starts_with(b"<!--") {
            let end = bytes[i + 4..].windows(3).position(|w| w == b"-->")?;
            i += 4 + end + 3;
            continue;
        }
        if bytes[i..].starts_with(b"<!DOCTYPE")
            && bytes.get(i + 9).is_some_and(|b| b.is_ascii_whitespace())
        {
            let mut j = i + 9;
            let mut quote: Option<u8> = None;
            let mut bracket_depth = 0usize;
            while j < bytes.len() {
                let b = bytes[j];
                match quote {
                    Some(q) if b == q => quote = None,
                    Some(_) => {}
                    None => match b {
                        b'"' | b'\'' => quote = Some(b),
                        b'[' => bracket_depth += 1,
                        b']' => bracket_depth = bracket_depth.saturating_sub(1),
                        b'>' if bracket_depth == 0 => {
                            j += 1;
                            break;
                        }
                        _ => {}
                    },
                }
                j += 1;
            }
            if j == bytes.len() && bytes.last() != Some(&b'>') {
                return None;
            }
            i = j;
            continue;
        }
        if bytes[i..].starts_with(b"<?") {
            let end_rel = bytes[i + 2..].windows(2).position(|w| w == b"?>")?;
            let pi_content = &xml[i + 2..i + 2 + end_rel];
            if let Some(after) = pi_content.strip_prefix("xml-stylesheet")
                && after
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_whitespace())
            {
                let is_alternate = parse_pseudo_attr(after, "alternate")
                    .is_some_and(|v| v.eq_ignore_ascii_case("yes"));
                let is_xsl = match parse_pseudo_attr(after, "type") {
                    Some(t) => {
                        let l = t.to_ascii_lowercase();
                        l.contains("xsl") || l.contains("xslt")
                    }
                    None => true,
                };
                if !is_alternate
                    && is_xsl
                    && let Some(href) = parse_pseudo_attr(after, "href")
                    && is_safe_relative_stylesheet_href(&href)
                {
                    return Some(href);
                }
            }
            i += 2 + end_rel + 2;
            continue;
        }
        // Any other `<` starts the root element or unexpected markup; stop scanning prolog.
        return None;
    }
    None
}

fn is_safe_relative_stylesheet_href(href: &str) -> bool {
    let trimmed = href.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
        return false;
    }
    if let Some((scheme, _)) = trimmed.split_once(':')
        && let Some(&first) = scheme.as_bytes().first()
        && first.is_ascii_alphabetic()
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return false;
    }
    true
}

/// Inspect `<Signature>` elements for XMLDSig / XAdES metadata without cryptographic verification.
pub fn inspect_signature_summaries(doc: &Document<'_>) -> Vec<SignatureSummary> {
    let mut out = Vec::new();
    for sig in doc
        .descendants()
        .filter(|n| is_xmldsig_or_local(*n, "Signature"))
    {
        let id = sig.attribute("Id").map(str::to_owned);
        let c14n_method = first_desc_attr(sig, "CanonicalizationMethod", "Algorithm");
        let signature_method = first_desc_attr(sig, "SignatureMethod", "Algorithm");
        let x509_subject_name = first_desc_text(sig, "X509SubjectName");
        let x509_cert_b64 = first_desc_text(sig, "X509Certificate");
        let has_x509_certificate = x509_cert_b64.is_some()
            || sig
                .descendants()
                .any(|n| is_xmldsig_or_local(n, "X509Certificate"));
        let x509_cert = x509_cert_b64
            .as_deref()
            .and_then(crate::x509::parse_x509_base64);

        let references = sig
            .descendants()
            .filter(|n| is_xmldsig_or_local(*n, "Reference"))
            .map(|r| SignatureReference {
                uri: r.attribute("URI").map(str::to_owned),
                digest_method: first_desc_attr(r, "DigestMethod", "Algorithm"),
                transforms: r
                    .descendants()
                    .filter(|n| is_xmldsig_or_local(*n, "Transform"))
                    .filter_map(|n| n.attribute("Algorithm").map(str::to_owned))
                    .collect(),
            })
            .collect();

        let xades_node = sig.descendants().find(|n| {
            n.is_element()
                && n.tag_name()
                    .namespace()
                    .is_some_and(|ns| ns.starts_with(XADES_NS_PREFIX))
        });
        let has_xades = xades_node.is_some();
        let xades_signing_time = sig
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "SigningTime")
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let xades_has_signing_certificate = sig.descendants().any(|n| {
            n.is_element()
                && matches!(
                    n.tag_name().name(),
                    "SigningCertificate" | "SigningCertificateV2"
                )
        });
        let xades_has_timestamp = sig.descendants().any(|n| {
            n.is_element()
                && matches!(
                    n.tag_name().name(),
                    "SignatureTimeStamp" | "EncapsulatedTimeStamp"
                )
        });

        out.push(SignatureSummary {
            id,
            c14n_method,
            signature_method,
            references,
            x509_subject_name,
            has_x509_certificate,
            x509_cert,
            has_xades,
            xades_signing_time,
            xades_has_signing_certificate,
            xades_has_timestamp,
            verified: false,
        });
    }
    out
}

fn is_xmldsig_or_local(node: Node<'_, '_>, local: &str) -> bool {
    node.is_element()
        && node.tag_name().name() == local
        && node
            .tag_name()
            .namespace()
            .is_none_or(|ns| ns == XMLDSIG_NS)
}

fn first_desc_attr(node: Node<'_, '_>, local: &str, attr: &str) -> Option<String> {
    node.descendants()
        .find(|n| is_xmldsig_or_local(*n, local))
        .and_then(|n| n.attribute(attr))
        .map(str::to_owned)
}

fn first_desc_text(node: Node<'_, '_>, local: &str) -> Option<String> {
    node.descendants()
        .find(|n| is_xmldsig_or_local(*n, local))
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Escape text or attribute values for XML / SVG output, dropping illegal XML 1.0 control chars.
pub fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\n' | '\r' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

/// Escape text or attribute values for HTML output.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Escape text for safe inclusion inside a Markdown table cell.
pub fn escape_md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace(['\r', '\n'], " ")
}

/// Return a direct child element by local name.
pub(crate) fn child_by_local<'a, 'i>(node: Node<'a, 'i>, local: &str) -> Option<Node<'a, 'i>> {
    node.children()
        .find(|n| n.is_element() && n.tag_name().name() == local)
}

/// Return trimmed text of the first direct child matching `local`.
pub(crate) fn child_text<'a>(node: Node<'a, '_>, local: &str) -> Option<&'a str> {
    child_by_local(node, local)
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Return trimmed text of the first descendant element matching any local name in `names`.
pub(crate) fn first_descendant_text(node: Node<'_, '_>, names: &[&str]) -> Option<String> {
    node.descendants()
        .find(|n| n.is_element() && names.contains(&n.tag_name().name()))
        .map(collect_text)
        .filter(|s| !s.is_empty())
}

/// Collect and trim all descendant text inside an element.
pub(crate) fn collect_text(node: Node<'_, '_>) -> String {
    let mut out = String::new();
    for d in node.descendants() {
        if d.is_text()
            && let Some(t) = d.text()
        {
            out.push_str(t);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Format a short algorithm label from a URI (e.g., `...#rsa-sha256` -> `rsa-sha256`).
pub fn short_algorithm_name(uri: &str) -> &str {
    uri.rsplit(['#', '/']).next().unwrap_or(uri)
}

/// Truncate a string cleanly at `max_chars` Unicode scalar values.
pub(crate) fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

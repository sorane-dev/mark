// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use super::{
    MAX_ASN1_DEPTH, ParsedCert, ParsedCsr, hex_colon,
    oids::{oid_display_name, rdn_oid_short},
};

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

pub(super) fn parse_x509_cert(der: &[u8], fingerprint: String) -> Result<ParsedCert, String> {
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

pub(super) fn parse_pkcs10_csr(der: &[u8], fingerprint: String) -> Result<ParsedCsr, String> {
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

pub(super) fn parse_spki(der: &[u8]) -> Result<(String, Option<usize>), String> {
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
    if !raw.is_ascii() {
        return Ok((raw.to_owned(), None));
    }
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

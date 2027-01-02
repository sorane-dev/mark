// SPDX-License-Identifier: MIT OR Apache-2.0

use std::borrow::Cow;

pub(crate) fn default_true() -> bool {
    true
}

#[cfg(any(feature = "diagrams", feature = "spec-core"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IsoDateError {
    Format,
    Month,
    Day,
}

#[cfg(any(feature = "diagrams", feature = "spec-core"))]
pub(crate) fn parse_iso_date(raw: &str) -> Result<(i64, u32, u32), IsoDateError> {
    let bytes = raw.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return Err(IsoDateError::Format);
    }
    let year: i64 = raw[..4].parse().map_err(|_| IsoDateError::Format)?;
    let month: u32 = raw[5..7].parse().map_err(|_| IsoDateError::Month)?;
    let day: u32 = raw[8..10].parse().map_err(|_| IsoDateError::Day)?;
    if !(1..=12).contains(&month) {
        return Err(IsoDateError::Month);
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1..=max_day).contains(&day) {
        return Err(IsoDateError::Day);
    }
    Ok((year, month, day))
}

#[cfg(any(feature = "diagrams", feature = "spec-core"))]
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(feature = "spec-core")]
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

pub(crate) fn find_html_tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in text.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

pub(crate) fn truncate_within(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return if text.is_empty() {
            String::new()
        } else {
            "…".to_owned()
        };
    }
    let mut ci = text.char_indices();
    if let Some((cut, _)) = ci.nth(max_chars - 1)
        && ci.next().is_some()
    {
        let mut out = String::with_capacity(cut + '…'.len_utf8());
        out.push_str(&text[..cut]);
        out.push('…');
        return out;
    }
    text.to_owned()
}

pub(crate) fn collapse_whitespace(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for word in raw.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

pub(crate) fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

pub(crate) fn unescape_html_basic(raw: &str) -> Cow<'_, str> {
    if !raw.contains('&') {
        return Cow::Borrowed(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + 1..];
        if let Some(semi) = after.find(';')
            && semi <= 6
        {
            let replacement = match &after[..semi] {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" | "#39" | "#x27" | "#X27" => Some('\''),
                _ => None,
            };
            if let Some(ch) = replacement {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    Cow::Owned(out)
}

pub(crate) fn truncate_single_line(raw: &str, max_chars: usize) -> String {
    let collapsed = collapse_whitespace(raw);
    if collapsed.is_empty() {
        String::new()
    } else {
        truncate_chars(&collapsed, max_chars)
    }
}

pub(crate) fn has_japanese(text: &str) -> bool {
    text.chars()
        .any(|ch| matches!(ch, 'ぁ'..='ヿ' | '一'..='鿿'))
}

pub(crate) fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
    let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
    let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
    Some((r, g, b))
}

pub(crate) fn hex_luma(hex: &str) -> Option<f64> {
    let (r, g, b) = parse_hex_rgb(hex)?;
    Some(0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b))
}

pub(crate) struct Fnv1a64(u64);

impl Fnv1a64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;

    pub(crate) const fn new() -> Self {
        Self(Self::OFFSET)
    }

    pub(crate) fn update_byte(&mut self, byte: u8) {
        self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(Self::PRIME);
    }

    pub(crate) fn update(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.update_byte(byte);
        }
    }

    pub(crate) fn update_len_prefixed(&mut self, bytes: &[u8]) {
        self.update(&(bytes.len() as u64).to_le_bytes());
        self.update(bytes);
    }

    pub(crate) const fn finish(self) -> u64 {
        self.0
    }
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(crate) fn percent_decode_lenient(input: &str) -> String {
    let bytes = input.as_bytes();
    if !bytes.contains(&b'%') {
        return input.to_owned();
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

#[cfg(feature = "spec-core")]
pub(crate) fn percent_decode_strict(input: &str) -> Option<Cow<'_, str>> {
    if !input.as_bytes().contains(&b'%') {
        return Some(Cow::Borrowed(input));
    }
    let mut output = Vec::with_capacity(input.len());
    let mut bytes = input.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hi = hex_nibble(bytes.next()?)?;
            let lo = hex_nibble(bytes.next()?)?;
            output.push((hi << 4) | lo);
        } else {
            output.push(byte);
        }
    }
    String::from_utf8(output).ok().map(Cow::Owned)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FenceState {
    Outside,
    Opened,
    Inside,
    Closed,
}

#[derive(Default)]
pub(crate) struct MarkdownFenceScanner {
    active: Option<(u8, usize)>,
}

impl MarkdownFenceScanner {
    pub(crate) fn step(&mut self, stripped_line: &str) -> FenceState {
        let trimmed = stripped_line.trim_start_matches(' ');
        let leading_spaces = stripped_line.len() - trimmed.len();
        if let Some((marker, min_width)) = self.active {
            if leading_spaces <= 3 {
                let width = trimmed.bytes().take_while(|&b| b == marker).count();
                if width >= min_width && trimmed[width..].trim().is_empty() {
                    self.active = None;
                    return FenceState::Closed;
                }
            }
            return FenceState::Inside;
        }
        if leading_spaces <= 3
            && let Some(&marker @ (b'`' | b'~')) = trimmed.as_bytes().first()
        {
            let width = trimmed.bytes().take_while(|&b| b == marker).count();
            if width >= 3 && (marker != b'`' || !trimmed[width..].contains('`')) {
                self.active = Some((marker, width));
                return FenceState::Opened;
            }
        }
        FenceState::Outside
    }
}

pub(crate) struct Sha256 {
    state: [u32; 8],
    len_bytes: u64,
    buffer: [u8; 64],
    buf_len: usize,
}

impl Sha256 {
    const H0: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    pub(crate) fn new() -> Self {
        Self {
            state: Self::H0,
            len_bytes: 0,
            buffer: [0; 64],
            buf_len: 0,
        }
    }

    pub(crate) fn update(&mut self, mut data: &[u8]) {
        self.len_bytes = self.len_bytes.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let need = 64 - self.buf_len;
            if data.len() < need {
                self.buffer[self.buf_len..self.buf_len + data.len()].copy_from_slice(data);
                self.buf_len += data.len();
                return;
            }
            self.buffer[self.buf_len..64].copy_from_slice(&data[..need]);
            let block = self.buffer;
            Self::compress(&mut self.state, &block);
            self.buf_len = 0;
            data = &data[need..];
        }
        while data.len() >= 64 {
            let (block, rest) = data.split_at(64);
            Self::compress(&mut self.state, block.try_into().expect("64-byte slice"));
            data = rest;
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    pub(crate) fn finalize(mut self) -> [u8; 32] {
        let total_bits = self.len_bytes.wrapping_mul(8);
        self.buffer[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buffer[self.buf_len..64].fill(0);
            let block = self.buffer;
            Self::compress(&mut self.state, &block);
            self.buf_len = 0;
        }
        self.buffer[self.buf_len..56].fill(0);
        self.buffer[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let block = self.buffer;
        Self::compress(&mut self.state, &block);

        let mut out = [0u8; 32];
        for (idx, word) in self.state.iter().enumerate() {
            out[idx * 4..(idx + 1) * 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (dst, chunk) in w[..16].iter_mut().zip(block.as_chunks::<4>().0) {
            *dst = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for (&k, &word) in Self::K.iter().zip(w.iter()) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(word);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::{
        FenceState, Fnv1a64, MarkdownFenceScanner, Sha256, has_japanese, hex_luma, parse_hex_rgb,
        percent_decode_lenient,
    };

    fn sha256_hex(chunks: &[&[u8]]) -> String {
        let mut hasher = Sha256::new();
        for chunk in chunks {
            hasher.update(chunk);
        }
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(64);
        for byte in digest {
            let _ = write!(hex, "{byte:02x}");
        }
        hex
    }

    #[test]
    fn sha256_matches_fips_180_4_vectors() {
        assert_eq!(
            sha256_hex(&[b""]),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(&[b"abc"]),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(&[b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"]),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            sha256_hex(&[b"ab", b"c"]),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(&[&[b'a'; 55], &[b'b'; 10]]),
            sha256_hex(&[&[&[b'a'; 55][..], &[b'b'; 10][..]].concat()])
        );
    }

    #[test]
    fn fnv1a64_and_hex_color_helpers_behave_accurately() {
        let mut h = Fnv1a64::new();
        h.update(b"hello");
        h.update_byte(b':');
        h.update_len_prefixed(b"world");
        assert_ne!(h.finish(), Fnv1a64::new().finish());
        assert_eq!(Fnv1a64::new().finish(), 0xcbf2_9ce4_8422_2325);

        assert_eq!(parse_hex_rgb("#0f172a"), Some((0x0f, 0x17, 0x2a)));
        assert_eq!(parse_hex_rgb("#fff"), None);
        assert!(hex_luma("#000000") == Some(0.0));
        assert!(hex_luma("#ffffff").is_some_and(|v| v > 254.0));
    }

    #[test]
    fn percent_decode_japanese_and_fence_scanner_basics() {
        assert_eq!(percent_decode_lenient("a%20b%zz"), "a b%zz");
        assert_eq!(percent_decode_lenient("%ff"), "%ff");
        assert!(has_japanese("テスト"));
        assert!(!has_japanese("hello world"));

        let mut scanner = MarkdownFenceScanner::default();
        assert_eq!(scanner.step("   ```rust"), FenceState::Opened);
        assert_eq!(scanner.step("```not closing"), FenceState::Inside);
        assert_eq!(scanner.step("~~~"), FenceState::Inside);
        assert_eq!(scanner.step("   ```  "), FenceState::Closed);
        assert_eq!(scanner.step("```rust `backtick"), FenceState::Outside);
        assert_eq!(scanner.step("    ```rust"), FenceState::Outside);
    }

    #[cfg(feature = "spec-core")]
    #[test]
    fn spec_gated_util_helpers() {
        use std::borrow::Cow;

        use super::{IsoDateError, parse_iso_date, percent_decode_strict, truncate_within};

        assert_eq!(truncate_within("abc", 3), "abc");
        assert_eq!(truncate_within("abcd", 3), "ab…");
        assert_eq!(truncate_within("abc", 0), "…");
        assert_eq!(truncate_within("", 0), "");

        assert_eq!(percent_decode_strict("plain"), Some(Cow::Borrowed("plain")));
        assert_eq!(
            percent_decode_strict("a~1b%20c"),
            Some(Cow::Owned("a~1b c".to_owned()))
        );
        assert_eq!(percent_decode_strict("%2g"), None);
        assert_eq!(percent_decode_strict("%ff"), None);

        assert_eq!(parse_iso_date("2024-02-29"), Ok((2024, 2, 29)));
        assert_eq!(parse_iso_date("2025-02-29"), Err(IsoDateError::Day));
        assert_eq!(parse_iso_date("2025-13-01"), Err(IsoDateError::Month));
        assert_eq!(parse_iso_date("+024-01-01"), Err(IsoDateError::Format));
    }
}

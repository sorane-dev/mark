// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::inline::escape;
use std::fmt::Write;

/// Identify a packet using an explicit bit ruler and render its fields.
/// Other drawings continue through the general ASCII renderer.
pub(crate) fn packet(source: &str) -> Option<Result<String, String>> {
    let lines: Vec<&str> = source.lines().collect();
    let ruler = lines.iter().position(|line| {
        let digits: Vec<_> = line.split_whitespace().collect();
        digits.len() >= 8
            && digits
                .iter()
                .enumerate()
                .all(|(i, token)| token.len() == 1 && token.as_bytes()[0] == b'0' + (i % 10) as u8)
    })?;
    let bit_count = lines[ruler].split_whitespace().count();
    if !(8..=64).contains(&bit_count) {
        return None;
    }
    let data = &lines[ruler + 1..];
    let borders: Vec<usize> = data
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            let trimmed = line.trim();
            (trimmed.starts_with('+')
                && trimmed.ends_with('+')
                && trimmed.chars().all(|ch| matches!(ch, '+' | '-' | '=')))
            .then_some(index)
        })
        .collect();
    if borders.len() < 2 {
        return None;
    }
    let width = data[borders[0]].trim().chars().count();
    if width != bit_count * 2 + 1
        || borders
            .iter()
            .any(|&i| data[i].trim().chars().count() != width)
    {
        return Some(Err("packet borders do not match the bit ruler".into()));
    }
    let mut rows = Vec::new();
    for pair in borders.windows(2) {
        let mut bands = Vec::new();
        for line in &data[pair[0] + 1..pair[1]] {
            let text = line.trim();
            if text.is_empty() {
                continue;
            }
            let chars: Vec<char> = text.chars().collect();
            if chars.len() != width || chars.first() != Some(&'|') || chars.last() != Some(&'|') {
                return Some(Err("packet field row does not match its border".into()));
            }
            bands.push(chars);
        }
        if bands.is_empty() {
            continue;
        }
        let separators: Vec<usize> = bands[0]
            .iter()
            .enumerate()
            .filter_map(|(i, ch)| (*ch == '|').then_some(i))
            .collect();
        if separators.iter().any(|i| i % 2 != 0)
            || bands
                .iter()
                .any(|row| separators.iter().any(|&i| row[i] != '|'))
        {
            return Some(Err("packet field boundaries do not align to bits".into()));
        }
        let mut fields = Vec::new();
        for positions in separators.windows(2) {
            let (start, end) = (positions[0], positions[1]);
            let label = bands
                .iter()
                .map(|row| row[start + 1..end].iter().collect::<String>())
                .map(|line| line.trim().to_owned())
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            fields.push((start / 2, end / 2, label));
        }
        rows.push(fields);
    }
    if rows.is_empty() {
        return Some(Err("packet has no field rows".into()));
    }
    let height = 38 + rows.len() * 54;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"688\" height=\"{height}\" viewBox=\"0 0 688 {height}\"><rect width=\"688\" height=\"{height}\" fill=\"white\"/>"
    );
    for bit in 0..bit_count {
        let x = 24.0 + 640.0 * (bit as f64 + 0.5) / bit_count as f64;
        write!(svg, "<text x=\"{x:.2}\" y=\"23\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"10\">{}</text>", bit % 10).unwrap();
    }
    for (row, fields) in rows.iter().enumerate() {
        let y = 32 + row * 54;
        for (start, end, label) in fields {
            let x = 24.0 + 640.0 * *start as f64 / bit_count as f64;
            let width = 640.0 * (end - start) as f64 / bit_count as f64;
            let center = x + width / 2.0;
            let size = if label.chars().count() as f64 * 7.0 > width {
                9
            } else {
                13
            };
            write!(svg, "<g><title>{} ({} bits)</title><rect x=\"{x:.2}\" y=\"{y}\" width=\"{width:.2}\" height=\"46\" fill=\"#eff6ff\" stroke=\"#2563eb\"/><text x=\"{center:.2}\" y=\"{}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"{size}\">{}</text></g>", escape(label),end-start,y+21,escape(label)).unwrap();
            write!(svg, "<text x=\"{center:.2}\" y=\"{}\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"10\" fill=\"#475569\">{} bits</text>", y+36, end-start).unwrap();
        }
    }
    svg.push_str("</svg>");
    Some(Ok(svg))
}

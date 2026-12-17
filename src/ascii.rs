// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write;

use serde::Deserialize;

use crate::{fence::attribute, inline::escape, metadata::parse_yaml, theme::color_literal};

#[derive(Deserialize)]
struct PacketSpec {
    #[serde(default)]
    title: Option<String>,
    #[serde(default, alias = "width")]
    bits: Option<usize>,
    #[serde(default)]
    msb: Option<bool>,
    #[serde(default, alias = "bit_order", alias = "order")]
    order: Option<String>,
    #[serde(default, alias = "registers", alias = "segments")]
    fields: Vec<FieldSpec>,
}

#[derive(Deserialize)]
struct FieldSpec {
    #[serde(alias = "label")]
    name: String,
    #[serde(default, alias = "size", alias = "width")]
    bits: Option<usize>,
    #[serde(default)]
    start: Option<usize>,
    #[serde(default)]
    end: Option<usize>,
    #[serde(default)]
    range: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default, alias = "description")]
    note: Option<String>,
}

struct ParsedField {
    name: String,
    start: usize,
    end: usize,
    color: Option<String>,
    note: Option<String>,
}

struct ThemeColors<'a> {
    stroke: &'a str,
    fill: &'a str,
    ink: &'a str,
    muted: &'a str,
    accents: &'a [String],
}

fn theme_colors(theme: Option<&crate::Theme>) -> ThemeColors<'_> {
    ThemeColors {
        stroke: theme.and_then(|t| t.color("primary")).unwrap_or("#2563eb"),
        fill: theme
            .and_then(|t| t.color("surface_subtle"))
            .unwrap_or("#eff6ff"),
        ink: theme.and_then(|t| t.color("text")).unwrap_or("#0f172a"),
        muted: theme
            .and_then(|t| t.color("text_muted"))
            .unwrap_or("#475569"),
        accents: theme.map_or(&[], crate::Theme::chart_colors),
    }
}

/// Identify a packet using an explicit bit ruler and render its fields.
/// Other drawings continue through the general ASCII renderer.
pub(crate) fn packet(source: &str, theme: Option<&crate::Theme>) -> Option<Result<String, String>> {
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
            || bands[1..].iter().any(|row| {
                row.iter()
                    .enumerate()
                    .any(|(i, &ch)| (ch == '|') != (bands[0][i] == '|'))
            })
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
    let palette = theme_colors(theme);
    let height = 38 + rows.len() * 54;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"688\" height=\"{height}\" viewBox=\"0 0 688 {height}\">"
    );
    for bit in 0..bit_count {
        let x = 24.0 + 640.0 * (bit as f64 + 0.5) / bit_count as f64;
        write!(
            svg,
            "<text x=\"{x:.2}\" y=\"23\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"10\" fill=\"{}\">{}</text>",
            escape(palette.ink),
            bit % 10
        )
        .unwrap();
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
            write!(
                svg,
                "<g><title>{} ({} bits)</title><rect x=\"{x:.2}\" y=\"{y}\" width=\"{width:.2}\" height=\"46\" fill=\"{}\" stroke=\"{}\"/><text x=\"{center:.2}\" y=\"{}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"{size}\" fill=\"{}\">{}</text></g>",
                escape(label),
                end - start,
                escape(palette.fill),
                escape(palette.stroke),
                y + 21,
                escape(palette.ink),
                escape(label)
            )
            .unwrap();
            write!(
                svg,
                "<text x=\"{center:.2}\" y=\"{}\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"10\" fill=\"{}\">{} bits</text>",
                y + 36,
                escape(palette.muted),
                end - start
            )
            .unwrap();
        }
    }
    svg.push_str("</svg>");
    Some(Ok(svg))
}

/// Render structured packet / bitfield specs from ASCII bit-rulers, YAML/JSON, or compact bit-range DSL.
pub(crate) fn structured_packet(
    source: &str,
    _language: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    if let Some(rfc) = packet(source, theme) {
        return rfc;
    }

    let attr_bits = match attribute(attrs, "bits") {
        Some(raw) => Some(
            raw.trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid packet bits attribute {raw}"))?,
        ),
        None => None,
    };
    let attr_msb = match attribute(attrs, "msb").as_deref() {
        None => None,
        Some("true") => Some(true),
        Some("false") => Some(false),
        Some(other) => return Err(format!("expected msb=true or false, got {other}")),
    };

    let (title, bits_opt, msb_opt, fields) = if looks_like_structured_mapping(source) {
        parse_structured_mapping(source)?
    } else {
        parse_packet_dsl(source)?
    };

    let bits_per_row = bits_opt.or(attr_bits).unwrap_or(32);
    if !(4..=64).contains(&bits_per_row) {
        return Err("packet bit width must be between 4 and 64".into());
    }
    let msb = msb_opt.or(attr_msb).unwrap_or(false);

    if fields.is_empty() || fields.len() > 256 {
        return Err("packet diagrams require 1–256 fields".into());
    }

    let max_end = fields.iter().map(|f| f.end).max().unwrap_or(0);
    if max_end >= 2_048 {
        return Err("packet diagram exceeds 2048-bit limit".into());
    }

    let mut ordered: Vec<(usize, usize, &str)> = fields
        .iter()
        .map(|f| (f.start, f.end, f.name.as_str()))
        .collect();
    ordered.sort_by_key(|&(start, end, _)| (start, end));
    for pair in ordered.windows(2) {
        if pair[1].0 <= pair[0].1 {
            return Err(format!(
                "overlapping bit ranges between '{}' ({}-{}) and '{}' ({}-{})",
                pair[0].2, pair[0].0, pair[0].1, pair[1].2, pair[1].0, pair[1].1
            ));
        }
    }

    let num_rows = (max_end / bits_per_row) + 1;
    let palette = theme_colors(theme);
    let left_pad = 24.0_f64;
    let inner_w = 640.0_f64;
    let svg_w = 688_u32;
    let title_text = title.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let top_y = if title_text.is_some() { 54.0 } else { 32.0 };
    let row_stride = 56.0_f64;
    let box_h = 46.0_f64;
    let total_h = (top_y + num_rows as f64 * row_stride + 12.0).ceil() as u32;

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{svg_w}\" height=\"{total_h}\" viewBox=\"0 0 {svg_w} {total_h}\">"
    );
    if let Some(heading) = title_text {
        write!(
            svg,
            "<text x=\"{:.2}\" y=\"22\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"15\" font-weight=\"bold\" fill=\"{}\">{}</text>",
            left_pad + inner_w / 2.0,
            escape(palette.ink),
            escape(heading)
        )
        .unwrap();
    }

    let col_w = inner_w / bits_per_row as f64;
    let ruler_y = top_y - 10.0;
    for col in 0..bits_per_row {
        let bit_num = if msb { bits_per_row - 1 - col } else { col };
        let x = left_pad + (col as f64 + 0.5) * col_w;
        write!(
            svg,
            "<text x=\"{x:.2}\" y=\"{ruler_y:.2}\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"10\" fill=\"{}\">{bit_num}</text>",
            escape(palette.ink)
        )
        .unwrap();
        if bits_per_row >= 8 && bit_num.is_multiple_of(8) {
            let line_x = if msb {
                left_pad + (col + 1) as f64 * col_w
            } else {
                left_pad + col as f64 * col_w
            };
            write!(
                svg,
                "<line x1=\"{line_x:.2}\" y1=\"{:.2}\" x2=\"{line_x:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"1\" stroke-dasharray=\"2,2\" opacity=\"0.45\"/>",
                top_y - 4.0,
                top_y,
                escape(palette.stroke)
            )
            .unwrap();
        }
    }

    for (idx, field) in fields.iter().enumerate() {
        let start_row = field.start / bits_per_row;
        let end_row = field.end / bits_per_row;
        let bit_len = field.end - field.start + 1;
        let box_fill = field.color.as_deref().unwrap_or(palette.fill);
        let accent = if field.color.is_none() && !palette.accents.is_empty() {
            Some(palette.accents[idx % palette.accents.len()].as_str())
        } else {
            None
        };
        let mut tooltip = format!(
            "{} (bits {}-{}, {} bits)",
            field.name, field.start, field.end, bit_len
        );
        if let Some(ref note) = field.note {
            write!(tooltip, " — {note}").unwrap();
        }

        for row in start_row..=end_row {
            let row_base = row * bits_per_row;
            let seg_start = field.start.max(row_base);
            let seg_end = field.end.min(row_base + bits_per_row - 1);
            let seg_bits = seg_end - seg_start + 1;

            let (left_col, right_col) = if msb {
                (
                    bits_per_row - 1 - (seg_end % bits_per_row),
                    bits_per_row - 1 - (seg_start % bits_per_row),
                )
            } else {
                (seg_start % bits_per_row, seg_end % bits_per_row)
            };

            let x = left_pad + left_col as f64 * col_w;
            let width = (right_col - left_col + 1) as f64 * col_w;
            let y = top_y + row as f64 * row_stride;
            let center = x + width / 2.0;

            let label_text = if row == start_row {
                field.name.as_str()
            } else {
                "…"
            };
            let font_size = if label_text.chars().count() as f64 * 7.2 > width {
                9
            } else {
                12
            };

            svg.push_str("<g>");
            write!(svg, "<title>{}</title>", escape(&tooltip)).unwrap();
            write!(
                svg,
                "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{width:.2}\" height=\"{box_h:.2}\" rx=\"2\" fill=\"{}\" stroke=\"{}\" stroke-width=\"1.2\"/>",
                escape(box_fill),
                escape(palette.stroke)
            )
            .unwrap();
            if let Some(stripe) = accent {
                write!(
                    svg,
                    "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{width:.2}\" height=\"3\" fill=\"{}\"/>",
                    escape(stripe)
                )
                .unwrap();
            }
            write!(
                svg,
                "<text x=\"{center:.2}\" y=\"{:.2}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"{font_size}\" fill=\"{}\">{}</text>",
                y + 21.0,
                escape(palette.ink),
                escape(label_text)
            )
            .unwrap();
            let bit_label = if seg_bits == 1 {
                "1 bit".to_owned()
            } else {
                format!("{seg_bits} bits")
            };
            let sub_size = if bit_label.len() as f64 * 6.0 > width {
                8
            } else {
                10
            };
            write!(
                svg,
                "<text x=\"{center:.2}\" y=\"{:.2}\" text-anchor=\"middle\" font-family=\"monospace\" font-size=\"{sub_size}\" fill=\"{}\">{bit_label}</text>",
                y + 36.0,
                escape(palette.muted)
            )
            .unwrap();
            svg.push_str("</g>");
        }
    }

    svg.push_str("</svg>");
    Ok(svg)
}

type ParsedPacketTuple = (
    Option<String>,
    Option<usize>,
    Option<bool>,
    Vec<ParsedField>,
);

fn looks_like_structured_mapping(source: &str) -> bool {
    let trimmed = source.trim_start();
    if trimmed.starts_with('{') {
        return true;
    }
    source.lines().any(|line| {
        let t = line.trim_start();
        t.starts_with("fields:") || t.starts_with("registers:") || t.starts_with("segments:")
    })
}

fn parse_structured_mapping(source: &str) -> Result<ParsedPacketTuple, String> {
    let spec: PacketSpec = parse_yaml(source).map_err(|error| error.to_string())?;
    let msb = match spec.msb {
        Some(flag) => Some(flag),
        None => match spec.order.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(raw)
                if raw.eq_ignore_ascii_case("msb") || raw.eq_ignore_ascii_case("msb-first") =>
            {
                Some(true)
            }
            Some(raw)
                if raw.eq_ignore_ascii_case("lsb") || raw.eq_ignore_ascii_case("lsb-first") =>
            {
                Some(false)
            }
            Some(other) => return Err(format!("unsupported bit order {other}")),
        },
    };
    let mut cursor = 0usize;
    let mut fields = Vec::with_capacity(spec.fields.len());
    for field in spec.fields {
        let name = field.name.trim().to_owned();
        if name.is_empty() {
            return Err("packet fields require non-empty names".into());
        }
        let color = match field
            .color
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            Some(raw) if raw.eq_ignore_ascii_case("slate") => Some("#475569".into()),
            Some(raw) => {
                Some(color_literal(raw).ok_or_else(|| format!("unsupported field color {raw}"))?)
            }
            None => None,
        };
        let (start, end) = if let Some(range) = field.range.as_deref() {
            let (s, e) = parse_bit_range_pair(range)?;
            cursor = e
                .checked_add(1)
                .ok_or_else(|| "bit offset overflow".to_owned())?;
            (s, e)
        } else if let (Some(s), Some(e)) = (field.start, field.end) {
            if s > e {
                return Err(format!("invalid bit range {s}..={e} for {name}"));
            }
            cursor = e
                .checked_add(1)
                .ok_or_else(|| "bit offset overflow".to_owned())?;
            (s, e)
        } else if let Some(width) = field.bits {
            if width == 0 {
                return Err(format!("field '{name}' bit width must be positive"));
            }
            let s = field.start.unwrap_or(cursor);
            let e = s
                .checked_add(width - 1)
                .ok_or_else(|| "bit offset overflow".to_owned())?;
            cursor = e
                .checked_add(1)
                .ok_or_else(|| "bit offset overflow".to_owned())?;
            (s, e)
        } else if let Some(s) = field.start {
            cursor = s
                .checked_add(1)
                .ok_or_else(|| "bit offset overflow".to_owned())?;
            (s, s)
        } else {
            return Err(format!("field '{name}' requires bits, start/end, or range"));
        };
        fields.push(ParsedField {
            name,
            start,
            end,
            color,
            note: field
                .note
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty()),
        });
    }
    Ok((spec.title, spec.bits, msb, fields))
}

fn parse_packet_dsl(source: &str) -> Result<ParsedPacketTuple, String> {
    let mut title = None;
    let mut bits = None;
    let mut msb = None;
    let mut cursor = 0usize;
    let mut fields = Vec::new();
    let mut started = false;

    for raw_line in source.lines() {
        let stripped = strip_dsl_comment(raw_line).trim();
        if stripped.is_empty() {
            continue;
        }
        if !started && (stripped == "packet-beta" || stripped == "packet" || stripped == "bitfield")
        {
            started = true;
            continue;
        }
        started = true;

        if let Some(rest) = stripped
            .strip_prefix("title:")
            .or_else(|| stripped.strip_prefix("title "))
        {
            let value = unquote_label(rest.trim());
            if !value.is_empty() {
                title = Some(value);
            }
            continue;
        }
        if let Some(rest) = stripped
            .strip_prefix("bits:")
            .or_else(|| stripped.strip_prefix("bits "))
            .or_else(|| stripped.strip_prefix("width:"))
            .or_else(|| stripped.strip_prefix("width "))
        {
            bits = Some(
                rest.trim()
                    .parse::<usize>()
                    .map_err(|_| format!("invalid bits declaration '{stripped}'"))?,
            );
            continue;
        }
        if let Some(rest) = stripped
            .strip_prefix("msb:")
            .or_else(|| stripped.strip_prefix("msb "))
        {
            msb = match rest.trim() {
                "true" => Some(true),
                "false" => Some(false),
                other => return Err(format!("expected msb true/false, got {other}")),
            };
            continue;
        }

        let (range_part, label_part) = stripped
            .split_once(':')
            .ok_or_else(|| format!("expected '<bits>: \"label\"' in '{stripped}'"))?;
        let name = unquote_label(label_part.trim());
        if name.is_empty() {
            return Err("packet fields require non-empty labels".into());
        }
        let spec = range_part.trim();
        let (start, end) = if let Some(width_str) = spec.strip_prefix('+') {
            let width: usize = width_str
                .trim()
                .parse()
                .map_err(|_| format!("invalid bit width '{spec}'"))?;
            if width == 0 {
                return Err(format!("field '{name}' bit width must be positive"));
            }
            let end = cursor
                .checked_add(width - 1)
                .ok_or_else(|| "bit offset overflow".to_owned())?;
            let start = cursor;
            cursor = end
                .checked_add(1)
                .ok_or_else(|| "bit offset overflow".to_owned())?;
            (start, end)
        } else {
            let (s, e) = parse_bit_range_pair(spec)?;
            cursor = e
                .checked_add(1)
                .ok_or_else(|| "bit offset overflow".to_owned())?;
            (s, e)
        };
        fields.push(ParsedField {
            name,
            start,
            end,
            color: None,
            note: None,
        });
    }

    Ok((title, bits, msb, fields))
}

fn parse_bit_range_pair(spec: &str) -> Result<(usize, usize), String> {
    let trimmed = spec.trim();
    if let Some((a, b)) = trimmed.split_once('-') {
        let start: usize = a
            .trim()
            .parse()
            .map_err(|_| format!("invalid start bit in '{trimmed}'"))?;
        let end: usize = b
            .trim()
            .parse()
            .map_err(|_| format!("invalid end bit in '{trimmed}'"))?;
        if start > end {
            return Err(format!("expected start <= end in bit range '{trimmed}'"));
        }
        Ok((start, end))
    } else {
        let bit: usize = trimmed
            .parse()
            .map_err(|_| format!("invalid bit index '{trimmed}'"))?;
        Ok((bit, bit))
    }
}

fn strip_dsl_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut prev_percent = false;
    let bytes = line.as_bytes();
    for (idx, ch) in line.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            prev_percent = false;
            continue;
        }
        match ch {
            '"' | '\''
                if idx == 0
                    || bytes[idx - 1].is_ascii_whitespace()
                    || matches!(bytes[idx - 1], b':' | b',' | b'=') =>
            {
                quote = Some(ch);
                prev_percent = false;
            }
            '#' => return &line[..idx],
            '%' if prev_percent => return &line[..idx - 1],
            '%' => prev_percent = true,
            _ => prev_percent = false,
        }
    }
    line
}

fn unquote_label(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let q = match (bytes.first().copied(), bytes.last().copied()) {
        (Some(b'"'), Some(b'"')) if raw.len() >= 2 => '"',
        (Some(b'\''), Some(b'\'')) if raw.len() >= 2 => '\'',
        _ => return raw.trim().to_owned(),
    };
    let inner = &raw[1..raw.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && let Some(next) = chars.next()
        {
            if next == '\\' || next == q {
                out.push(next);
            } else {
                out.push('\\');
                out.push(next);
            }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

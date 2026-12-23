// SPDX-License-Identifier: MIT OR Apache-2.0

use super::WritingMode;
use super::paged_css::{
    sanitize_css_font_family, sanitize_css_length_or_number, sanitize_css_page_value,
    sanitize_design_system, sanitize_page_grid_label,
};
use crate::Metadata;

pub(crate) fn extract_string_from_metadata(metadata: &Metadata, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = metadata
            .values
            .get(*key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(val.to_owned());
        }
    }
    None
}

fn extract_nested_page_obj(
    metadata: &Metadata,
) -> Option<&serde_json::Map<String, serde_json::Value>> {
    metadata.values.get("page").and_then(|v| v.as_object())
}

fn extract_str_from_value(value: &serde_json::Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn extract_bool_from_keys(metadata: &Metadata, keys: &[&str]) -> Option<bool> {
    for key in keys {
        if let Some(val) = metadata.values.get(*key).and_then(|v| v.as_bool()) {
            return Some(val);
        }
    }
    None
}

pub(crate) fn extract_page_size_from_metadata(metadata: &Metadata) -> Option<String> {
    let page_obj = extract_nested_page_obj(metadata);
    let base = extract_string_from_metadata(metadata, &["size", "paper", "page"]).or_else(|| {
        page_obj.and_then(|obj| {
            ["size", "paper"]
                .iter()
                .find_map(|k| obj.get(*k).and_then(extract_str_from_value))
        })
    });
    let orientation = extract_string_from_metadata(metadata, &["orientation"]).or_else(|| {
        page_obj.and_then(|obj| obj.get("orientation").and_then(extract_str_from_value))
    });
    let orient_lower = orientation
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());
    let combined = match (base, orient_lower.as_deref()) {
        (Some(base), Some(orient @ ("landscape" | "portrait")))
            if !base.to_ascii_lowercase().contains("landscape")
                && !base.to_ascii_lowercase().contains("portrait") =>
        {
            format!("{base} {orient}")
        }
        (Some(base), _) => base,
        (None, Some(orient @ ("landscape" | "portrait"))) => orient.to_owned(),
        (None, _) => return None,
    };
    sanitize_css_page_value(&combined)
}

fn extract_margin_value(value: &serde_json::Value) -> Option<String> {
    if let Some(s) = value.as_str()
        && let Some(clean) = sanitize_css_page_value(s)
    {
        return Some(clean);
    }
    if let Some(obj) = value.as_object() {
        let pick = |side: &str, fallback: &str| -> Option<String> {
            match obj.get(side) {
                Some(v) => v.as_str().and_then(sanitize_css_page_value),
                None => Some(fallback.to_owned()),
            }
        };
        let has_any = ["top", "right", "bottom", "left"]
            .iter()
            .any(|side| obj.contains_key(*side));
        if has_any
            && let (Some(t), Some(r), Some(b), Some(l)) = (
                pick("top", "18mm"),
                pick("right", "16mm"),
                pick("bottom", "18mm"),
                pick("left", "16mm"),
            )
        {
            let combined = format!("{t} {r} {b} {l}");
            return sanitize_css_page_value(&combined);
        }
    }
    None
}

pub(crate) fn extract_page_margin_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["margins", "margin"] {
        if let Some(value) = metadata.values.get(key)
            && let Some(clean) = extract_margin_value(value)
        {
            return Some(clean);
        }
    }
    let page_obj = extract_nested_page_obj(metadata);
    if let Some(obj) = page_obj {
        for key in ["margins", "margin"] {
            if let Some(value) = obj.get(key)
                && let Some(clean) = extract_margin_value(value)
            {
                return Some(clean);
            }
        }
    }
    let pick_split = |keys: &[&str], nested_key: &str| -> Option<String> {
        for key in keys {
            if let Some(v) = metadata.values.get(*key).and_then(|v| v.as_str())
                && let Some(clean) = sanitize_css_page_value(v)
            {
                return Some(clean);
            }
        }
        page_obj
            .and_then(|obj| obj.get(nested_key))
            .and_then(|v| v.as_str())
            .and_then(sanitize_css_page_value)
    };
    let t = pick_split(&["margin_top", "margin-top"], "margin_top");
    let r = pick_split(&["margin_right", "margin-right"], "margin_right");
    let b = pick_split(&["margin_bottom", "margin-bottom"], "margin_bottom");
    let l = pick_split(&["margin_left", "margin-left"], "margin_left");
    if t.is_some() || r.is_some() || b.is_some() || l.is_some() {
        let combined = format!(
            "{} {} {} {}",
            t.as_deref().unwrap_or("18mm"),
            r.as_deref().unwrap_or("16mm"),
            b.as_deref().unwrap_or("18mm"),
            l.as_deref().unwrap_or("16mm"),
        );
        return sanitize_css_page_value(&combined);
    }
    None
}

fn parse_column_count_value(value: &serde_json::Value) -> Option<u8> {
    let raw = if let Some(n) = value.as_u64() {
        u8::try_from(n).ok()?
    } else if let Some(s) = value.as_str() {
        s.trim().parse::<u8>().ok()?
    } else {
        let obj = value.as_object()?;
        return obj.get("count").and_then(parse_column_count_value);
    };
    (1..=6).contains(&raw).then_some(raw)
}

pub(crate) fn extract_columns_from_metadata(metadata: &Metadata) -> Option<u8> {
    metadata
        .values
        .get("columns")
        .and_then(parse_column_count_value)
        .or_else(|| {
            extract_nested_page_obj(metadata)
                .and_then(|obj| obj.get("columns"))
                .and_then(parse_column_count_value)
        })
}

pub(crate) fn extract_column_separator_from_metadata(metadata: &Metadata) -> Option<bool> {
    if let Some(b) = extract_bool_from_keys(
        metadata,
        &[
            "column_separator",
            "column-separator",
            "column_rule",
            "column-rule",
        ],
    ) {
        return Some(b);
    }
    if let Some(obj) = extract_nested_page_obj(metadata) {
        for key in [
            "column_separator",
            "column-separator",
            "column_rule",
            "column-rule",
        ] {
            if let Some(b) = obj.get(key).and_then(|v| v.as_bool()) {
                return Some(b);
            }
        }
    }
    if let Some(obj) = metadata.values.get("columns").and_then(|v| v.as_object()) {
        for key in ["separator", "rule"] {
            if let Some(b) = obj.get(key).and_then(|v| v.as_bool()) {
                return Some(b);
            }
        }
    }
    None
}

pub(crate) fn extract_header_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["header", "running_header"]).or_else(|| {
        extract_nested_page_obj(metadata)
            .and_then(|obj| obj.get("header"))
            .and_then(extract_str_from_value)
    })
}

pub(crate) fn extract_footer_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["footer", "running_footer"]).or_else(|| {
        extract_nested_page_obj(metadata)
            .and_then(|obj| obj.get("footer"))
            .and_then(extract_str_from_value)
    })
}

pub(crate) fn extract_watermark_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["watermark"]).or_else(|| {
        extract_nested_page_obj(metadata)
            .and_then(|obj| obj.get("watermark"))
            .and_then(extract_str_from_value)
    })
}

pub(super) fn tlp_color(label: &str) -> Option<&'static str> {
    match label {
        "TLP:RED" => Some("#ff2b2b"),
        "TLP:AMBER" | "TLP:AMBER+STRICT" => Some("#ffc000"),
        "TLP:GREEN" => Some("#33ff00"),
        "TLP:CLEAR" => Some("#fff"),
        _ => None,
    }
}

pub(crate) fn extract_classification_from_metadata(metadata: &Metadata) -> Option<String> {
    if let Some(val) = extract_string_from_metadata(
        metadata,
        &[
            "機密区分",
            "sensitivity",
            "classification",
            "confidentiality",
            "security_classification",
        ],
    ) {
        return Some(val);
    }
    if let Some(tlp) = extract_string_from_metadata(metadata, &["tlp"]) {
        let upper = tlp.to_ascii_uppercase();
        let label = if upper.starts_with("TLP:") {
            upper
        } else {
            format!("TLP:{upper}")
        };
        if tlp_color(&label).is_some()
            && let Some(restrictions) =
                extract_string_from_metadata(metadata, &["tlp_restrictions"])
        {
            return Some(format!("{label} — {restrictions}"));
        }
        return Some(label);
    }
    None
}

pub(crate) fn extract_spread_from_metadata(metadata: &Metadata) -> Option<bool> {
    extract_bool_from_keys(
        metadata,
        &[
            "even_and_odd_headers",
            "even-and-odd-headers",
            "spread",
            "facing_pages",
            "different_odd_and_even",
        ],
    )
}

pub(crate) fn extract_writing_mode_from_metadata(metadata: &Metadata) -> Option<WritingMode> {
    let raw = extract_string_from_metadata(
        metadata,
        &[
            "writing_mode",
            "writing-mode",
            "direction",
            "text_direction",
        ],
    )?;
    match raw.to_ascii_lowercase().as_str() {
        "vertical" | "vertical-rl" | "tategaki" | "rl" | "tb-rl" => Some(WritingMode::Vertical),
        "horizontal" | "horizontal-tb" | "yokogaki" | "lr" | "lr-tb" => {
            Some(WritingMode::Horizontal)
        }
        _ => None,
    }
}

fn format_json_number(n: f64) -> Option<String> {
    if !n.is_finite() || n <= 0.0 {
        return None;
    }
    if (n - n.round()).abs() < 1e-6 {
        Some(format!("{}", n.round() as i64))
    } else {
        let s = format!("{n:.3}");
        Some(s.trim_end_matches('0').trim_end_matches('.').to_owned())
    }
}

fn extract_pitch_value(value: &serde_json::Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        return sanitize_css_length_or_number(s, true);
    }
    if let Some(n) = value.as_f64() {
        let num = format_json_number(n)?;
        if n >= 6.0 {
            return Some(format!("{num}pt"));
        }
        return Some(num);
    }
    None
}

fn extract_indent_value(value: &serde_json::Value, default_em: &str) -> Option<String> {
    match value {
        serde_json::Value::Bool(true) => Some(default_em.to_owned()),
        serde_json::Value::Bool(false) => None,
        serde_json::Value::String(s) => sanitize_css_length_or_number(s, false),
        serde_json::Value::Number(n) => {
            let num = format_json_number(n.as_f64()?)?;
            Some(format!("{num}em"))
        }
        _ => None,
    }
}

pub(crate) fn extract_design_system_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["design_system", "design-system"])
        .and_then(|s| sanitize_design_system(&s))
}

pub(crate) fn extract_font_family_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(metadata, &["font_family", "font-family", "font"])
        .and_then(|s| sanitize_css_font_family(&s))
}

pub(crate) fn extract_east_asian_font_from_metadata(metadata: &Metadata) -> Option<String> {
    extract_string_from_metadata(
        metadata,
        &["east_asian_font", "east-asian-font", "cjk_font"],
    )
    .and_then(|s| sanitize_css_font_family(&s))
}

pub(crate) fn extract_font_size_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["font_size", "font-size"] {
        if let Some(val) = metadata.values.get(key) {
            if let Some(s) = val.as_str()
                && let Some(clean) = sanitize_css_length_or_number(s, false)
            {
                return Some(clean);
            }
            if let Some(n) = val.as_f64()
                && let Some(num) = format_json_number(n)
            {
                return Some(format!("{num}pt"));
            }
        }
    }
    None
}

pub(crate) fn extract_page_grid_from_metadata(
    metadata: &Metadata,
) -> Option<(String, Option<String>)> {
    for key in ["page_grid", "page-grid"] {
        let Some(val) = metadata.values.get(key) else {
            continue;
        };
        match val {
            serde_json::Value::Bool(true) => return Some(("lines".to_owned(), None)),
            serde_json::Value::String(s) => {
                if let Some(label) = sanitize_page_grid_label(s) {
                    return Some((label, None));
                }
            }
            serde_json::Value::Object(obj) => {
                let pitch = obj.get("line_pitch").and_then(extract_pitch_value);
                let chars = obj
                    .get("chars_per_line")
                    .and_then(|v| v.as_u64())
                    .filter(|&n| n > 0 && n <= 200);
                let lines = obj
                    .get("lines_per_page")
                    .and_then(|v| v.as_u64())
                    .filter(|&n| n > 0 && n <= 200);
                let grid_type = obj
                    .get("type")
                    .and_then(|v| v.as_str())
                    .and_then(sanitize_page_grid_label);
                let label = match (chars, lines, grid_type) {
                    (Some(c), Some(l), _) => format!("{c}x{l}"),
                    (_, _, Some(t)) => t,
                    _ => "lines".to_owned(),
                };
                return Some((label, pitch));
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn extract_line_height_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["page_line_pitch", "page-line-pitch", "line_pitch"] {
        if let Some(val) = metadata.values.get(key)
            && let Some(clean) = extract_pitch_value(val)
        {
            return Some(clean);
        }
    }
    for key in ["line_height", "line-height"] {
        if let Some(val) = metadata.values.get(key) {
            if let Some(s) = val.as_str()
                && let Some(clean) = sanitize_css_length_or_number(s, true)
            {
                return Some(clean);
            }
            if let Some(n) = val.as_f64()
                && let Some(num) = format_json_number(n)
            {
                return Some(num);
            }
        }
    }
    if let Some(page_obj) = extract_nested_page_obj(metadata)
        && let Some(val) = page_obj.get("line_pitch")
        && let Some(clean) = extract_pitch_value(val)
    {
        return Some(clean);
    }
    if let Some((_, pitch)) = extract_page_grid_from_metadata(metadata) {
        return pitch.or_else(|| Some("1.75".to_owned()));
    }
    None
}

pub(crate) fn extract_indent_paragraphs_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["indent_paragraphs", "indent-paragraphs"] {
        if let Some(val) = metadata.values.get(key)
            && let Some(clean) = extract_indent_value(val, "1em")
        {
            return Some(clean);
        }
    }
    None
}

pub(crate) fn extract_hanging_indent_from_metadata(metadata: &Metadata) -> Option<String> {
    for key in ["hanging_indent", "hanging-indent"] {
        if let Some(val) = metadata.values.get(key)
            && let Some(clean) = extract_indent_value(val, "1.5em")
        {
            return Some(clean);
        }
    }
    None
}

pub(crate) fn extract_cover_from_metadata(metadata: &Metadata) -> Option<bool> {
    let val = metadata.values.get("cover")?;
    match val {
        serde_json::Value::Bool(b) => Some(*b),
        serde_json::Value::Object(obj) => {
            Some(obj.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true))
        }
        _ => None,
    }
}

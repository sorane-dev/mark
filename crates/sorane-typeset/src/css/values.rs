// SPDX-License-Identifier: MIT OR Apache-2.0

//! Typed CSS value parsers for lengths, page sizes, `content`, `string-set`, counters, and `var()`.

use std::collections::BTreeMap;

use cssparser::{Parser, ParserInput, Token};
use serde::Serialize;

/// CSS length or percentage value used in logical and physical box geometry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum LengthPercentage {
    /// Points (`1pt = 1/72in`).
    Pt(f32),
    /// CSS reference pixels (`1px = 1/96in`).
    Px(f32),
    /// Millimeters (`1in = 25.4mm`).
    Mm(f32),
    /// Centimeters (`1in = 2.54cm`).
    Cm(f32),
    /// Inches (`1in = 72pt`).
    In(f32),
    /// Quarter-millimeters (`1in = 101.6q`, standard Japanese typesetting unit).
    Q(f32),
    /// Relative to the element's computed `font-size`.
    Em(f32),
    /// Relative to the root element's computed `font-size`.
    Rem(f32),
    /// Approximate advance width of `0` (modeled as `0.5em`).
    Ch(f32),
    /// Percentage relative to the containing block axis or font-size.
    Percent(f32),
    /// Unitless zero (`0`).
    Zero,
    /// Keyword `auto`.
    Auto,
}

impl LengthPercentage {
    /// Convert this value to typographic points (`pt`), if resolvable with the given bases.
    pub fn to_pt(
        self,
        font_size_pt: f32,
        root_font_size_pt: f32,
        percent_basis_pt: Option<f32>,
    ) -> Option<f32> {
        match self {
            Self::Pt(v) => Some(v),
            Self::Px(v) => Some(v * 72.0 / 96.0),
            Self::Mm(v) => Some(v * 72.0 / 25.4),
            Self::Cm(v) => Some(v * 72.0 / 2.54),
            Self::In(v) => Some(v * 72.0),
            Self::Q(v) => Some(v * 72.0 / 101.6),
            Self::Em(v) => Some(v * font_size_pt),
            Self::Rem(v) => Some(v * root_font_size_pt),
            Self::Ch(v) => Some(v * font_size_pt * 0.5),
            Self::Percent(v) => percent_basis_pt.map(|basis| basis * (v / 100.0)),
            Self::Zero => Some(0.0),
            Self::Auto => None,
        }
    }
}

/// Parse a single CSS `<length-percentage> | auto` token string.
pub fn parse_length_percentage(raw: &str) -> Option<LengthPercentage> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("auto") {
        return Some(LengthPercentage::Auto);
    }
    let mut input = ParserInput::new(trimmed);
    let mut parser = Parser::new(&mut input);
    let val = parse_length_token(&mut parser)?;
    if parser.next().is_ok() {
        return None;
    }
    Some(val)
}

fn parse_length_token(parser: &mut Parser<'_, '_>) -> Option<LengthPercentage> {
    match parser.next().ok()? {
        Token::Ident(ident) if ident.eq_ignore_ascii_case("auto") => Some(LengthPercentage::Auto),
        Token::Number { value, .. } if *value == 0.0 => Some(LengthPercentage::Zero),
        Token::Percentage { unit_value, .. } => {
            Some(LengthPercentage::Percent(*unit_value * 100.0))
        }
        Token::Dimension { value, unit, .. } => {
            let v = *value;
            match unit.to_ascii_lowercase().as_str() {
                "pt" => Some(LengthPercentage::Pt(v)),
                "px" => Some(LengthPercentage::Px(v)),
                "mm" => Some(LengthPercentage::Mm(v)),
                "cm" => Some(LengthPercentage::Cm(v)),
                "in" => Some(LengthPercentage::In(v)),
                "q" => Some(LengthPercentage::Q(v)),
                "em" => Some(LengthPercentage::Em(v)),
                "rem" => Some(LengthPercentage::Rem(v)),
                "ch" => Some(LengthPercentage::Ch(v)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Parse a 1–4 value box shorthand (`margin`, `padding`) into `[top, right, bottom, left]`.
pub fn parse_box_shorthand_4(raw: &str) -> Option<[LengthPercentage; 4]> {
    let mut input = ParserInput::new(raw.trim());
    let mut parser = Parser::new(&mut input);
    let mut vals = Vec::with_capacity(4);
    while !parser.is_exhausted() {
        vals.push(parse_length_token(&mut parser)?);
        if vals.len() > 4 {
            return None;
        }
    }
    match vals.as_slice() {
        [a] => Some([*a, *a, *a, *a]),
        [v, h] => Some([*v, *h, *v, *h]),
        [t, h, b] => Some([*t, *h, *b, *h]),
        [t, r, b, l] => Some([*t, *r, *b, *l]),
        _ => None,
    }
}

/// Parse a 1–2 value logical axis shorthand (`margin-block`, `padding-inline`) into `[start, end]`.
pub fn parse_box_shorthand_2(raw: &str) -> Option<[LengthPercentage; 2]> {
    let mut input = ParserInput::new(raw.trim());
    let mut parser = Parser::new(&mut input);
    let mut vals = Vec::with_capacity(2);
    while !parser.is_exhausted() {
        vals.push(parse_length_token(&mut parser)?);
        if vals.len() > 2 {
            return None;
        }
    }
    match vals.as_slice() {
        [a] => Some([*a, *a]),
        [s, e] => Some([*s, *e]),
        _ => None,
    }
}

/// Evaluate simple `calc(a + b)` or `calc(a - b)` expressions into typographic points (`pt`).
pub fn eval_calc_pt(raw: &str, font_size_pt: f32, root_font_size_pt: f32) -> Option<f32> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix("calc(")
        .or_else(|| trimmed.strip_prefix("CALC("))?
        .strip_suffix(')')?
        .trim();
    let mut input = ParserInput::new(inner);
    let mut parser = Parser::new(&mut input);
    let first = parse_length_token(&mut parser)?.to_pt(font_size_pt, root_font_size_pt, None)?;
    let mut acc = first;
    while !parser.is_exhausted() {
        let op = match parser.next().ok()? {
            Token::Delim('+') => 1.0_f32,
            Token::Delim('-') => -1.0_f32,
            _ => return None,
        };
        let rhs = parse_length_token(&mut parser)?.to_pt(font_size_pt, root_font_size_pt, None)?;
        acc += op * rhs;
    }
    Some(acc)
}

/// Physical orientation keyword for `@page { size: ... }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PageOrientation {
    /// Height >= width.
    Portrait,
    /// Width >= height.
    Landscape,
}

/// Resolved physical page dimensions in typographic points (`pt`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PageSize {
    /// Physical page width in points.
    pub width_pt: f32,
    /// Physical page height in points.
    pub height_pt: f32,
}

impl PageSize {
    /// Standard ISO A4 portrait (`210mm × 297mm`).
    pub const A4: Self = Self {
        width_pt: 210.0 * 72.0 / 25.4,
        height_pt: 297.0 * 72.0 / 25.4,
    };

    /// Return this size adjusted to match `orientation`.
    pub fn with_orientation(self, orientation: PageOrientation) -> Self {
        let (min_d, max_d) = if self.width_pt <= self.height_pt {
            (self.width_pt, self.height_pt)
        } else {
            (self.height_pt, self.width_pt)
        };
        match orientation {
            PageOrientation::Portrait => Self {
                width_pt: min_d,
                height_pt: max_d,
            },
            PageOrientation::Landscape => Self {
                width_pt: max_d,
                height_pt: min_d,
            },
        }
    }
}

/// Parsed `@page { size: ... }` specification prior to inheritance merging.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum PageSizeSpec {
    /// `size: auto`
    Auto,
    /// Orientation-only (`size: landscape` or `size: portrait`).
    OrientationOnly(PageOrientation),
    /// Explicit physical page width and height in points.
    Explicit {
        /// Width in typographic points.
        width_pt: f32,
        /// Height in typographic points.
        height_pt: f32,
    },
}

fn named_page_size_mm(name: &str) -> Option<(f32, f32)> {
    match name.to_ascii_lowercase().as_str() {
        "a3" => Some((297.0, 420.0)),
        "a4" => Some((210.0, 297.0)),
        "a5" => Some((148.0, 210.0)),
        "a6" => Some((105.0, 148.0)),
        "b4" | "jis-b4" => Some((257.0, 364.0)),
        "b5" | "jis-b5" => Some((182.0, 257.0)),
        "letter" => Some((215.9, 279.4)),
        "legal" => Some((215.9, 355.6)),
        _ => None,
    }
}

/// Parse a CSS `@page` `size` descriptor value.
pub fn parse_page_size(raw: &str) -> Option<PageSizeSpec> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("auto") {
        return Some(PageSizeSpec::Auto);
    }

    let mut input = ParserInput::new(trimmed);
    let mut parser = Parser::new(&mut input);
    let mut named: Option<(f32, f32)> = None;
    let mut orient: Option<PageOrientation> = None;
    let mut lengths: Vec<f32> = Vec::new();

    while !parser.is_exhausted() {
        let state = parser.state();
        match parser.next().ok()? {
            Token::Ident(id) => {
                let lower = id.to_ascii_lowercase();
                match lower.as_str() {
                    "portrait" => orient = Some(PageOrientation::Portrait),
                    "landscape" => orient = Some(PageOrientation::Landscape),
                    "auto" => return Some(PageSizeSpec::Auto),
                    other => {
                        named = Some(named_page_size_mm(other)?);
                    }
                }
            }
            _ => {
                parser.reset(&state);
                let lp = parse_length_token(&mut parser)?;
                let pt = lp.to_pt(12.0, 12.0, None)?;
                lengths.push(pt);
            }
        }
    }

    if let Some((w_mm, h_mm)) = named {
        let mut size = PageSize {
            width_pt: w_mm * 72.0 / 25.4,
            height_pt: h_mm * 72.0 / 25.4,
        };
        if let Some(o) = orient {
            size = size.with_orientation(o);
        }
        return Some(PageSizeSpec::Explicit {
            width_pt: size.width_pt,
            height_pt: size.height_pt,
        });
    }

    match lengths.as_slice() {
        [w] => Some(PageSizeSpec::Explicit {
            width_pt: *w,
            height_pt: *w,
        }),
        [w, h] => Some(PageSizeSpec::Explicit {
            width_pt: *w,
            height_pt: *h,
        }),
        [] => orient.map(PageSizeSpec::OrientationOnly),
        _ => None,
    }
}

/// One component of a parsed CSS `content` or `string-set` expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ContentItem {
    /// Literal quoted string text.
    Text(String),
    /// `attr(name [url])` reference.
    Attr {
        /// Attribute name.
        name: String,
        /// Whether the `url` type modifier was specified.
        as_url: bool,
    },
    /// `string(name [, policy])` running-string reference.
    StringRef {
        /// Named string identifier.
        name: String,
        /// Policy keyword (`first`, `start`, `last`, `first-except`).
        policy: String,
    },
    /// `counter(name [, style])` reference.
    Counter {
        /// Counter identifier.
        name: String,
        /// Optional counter style keyword.
        style: Option<String>,
    },
    /// `counters(name, separator [, style])` reference.
    Counters {
        /// Counter identifier.
        name: String,
        /// Separator string between nested counter values.
        separator: String,
        /// Optional counter style keyword.
        style: Option<String>,
    },
    /// `target-counter(target, counter [, style])` cross-reference.
    TargetCounter {
        /// Raw target expression (typically `attr(href url)`).
        target: String,
        /// Target counter identifier (typically `page`).
        counter: String,
        /// Optional counter style keyword.
        style: Option<String>,
    },
    /// `target-text(target [, content])` cross-reference.
    TargetText {
        /// Raw target expression.
        target: String,
        /// Content keyword (defaults to `content`).
        content: String,
    },
    /// `leader(pattern)` (e.g. `'.'`, `'dotted'`).
    Leader {
        /// Repeating pattern string.
        pattern: String,
    },
    /// `element(name [, policy])` running element reference.
    Element {
        /// Running element identifier.
        name: String,
        /// Policy keyword (`first`, `start`, `last`, `first-except`).
        policy: String,
    },
    /// `content(text)` reference inside `string-set`.
    ContentText,
}

/// Parsed CSS `content` property value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ContentValue {
    /// `content: normal`
    Normal,
    /// `content: none`
    None,
    /// Ordered list of generated content items.
    Items(Vec<ContentItem>),
}

/// Parse a CSS `content` declaration value into a [`ContentValue`].
pub fn parse_content_value(raw: &str) -> ContentValue {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("normal") {
        return ContentValue::Normal;
    }
    if trimmed.eq_ignore_ascii_case("none") {
        return ContentValue::None;
    }
    let items = parse_content_items(trimmed);
    if items.is_empty() {
        ContentValue::Normal
    } else {
        ContentValue::Items(items)
    }
}

fn parse_content_items(raw: &str) -> Vec<ContentItem> {
    let mut input = ParserInput::new(raw);
    let mut parser = Parser::new(&mut input);
    parse_content_items_from_parser(&mut parser)
}

fn parse_content_items_from_parser(parser: &mut Parser<'_, '_>) -> Vec<ContentItem> {
    let mut items = Vec::new();
    while !parser.is_exhausted() {
        let Ok(token) = parser.next() else {
            break;
        };
        match token.clone() {
            Token::QuotedString(s) => items.push(ContentItem::Text(s.to_string())),
            Token::Function(name) => {
                let fn_name = name.to_ascii_lowercase();
                let item = parser.parse_nested_block(|nested| {
                    Ok::<Option<ContentItem>, cssparser::ParseError<'_, ()>>(parse_content_fn(
                        &fn_name, nested,
                    ))
                });
                if let Ok(Some(parsed)) = item {
                    items.push(parsed);
                }
            }
            _ => {}
        }
    }
    items
}

fn split_top_level_commas(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut escape = false;
    let mut start = 0usize;

    for (idx, ch) in raw.char_indices() {
        if let Some(q) = quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(raw[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = raw[start..].trim();
    if !tail.is_empty() || !parts.is_empty() {
        parts.push(tail);
    }
    parts
}

fn unquote_css_str(raw: &str) -> String {
    let t = raw.trim();
    t.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| t.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(t)
        .to_owned()
}

fn consume_remaining_raw(parser: &mut Parser<'_, '_>) -> String {
    let start = parser.position();
    while parser.next().is_ok() {}
    parser.slice_from(start).trim().to_owned()
}

fn parse_content_fn(name: &str, nested: &mut Parser<'_, '_>) -> Option<ContentItem> {
    let inner = consume_remaining_raw(nested);
    match name {
        "attr" => {
            let mut toks = inner.split_whitespace();
            let attr_name = toks.next()?.to_owned();
            let as_url = toks.next().is_some_and(|t| t.eq_ignore_ascii_case("url"));
            Some(ContentItem::Attr {
                name: attr_name,
                as_url,
            })
        }
        "string" => {
            let args = split_top_level_commas(&inner);
            let sname = args.first()?.trim().to_owned();
            let policy = args
                .get(1)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "first".to_owned());
            Some(ContentItem::StringRef {
                name: sname,
                policy,
            })
        }
        "counter" => {
            let args = split_top_level_commas(&inner);
            let cname = args.first()?.trim().to_owned();
            let style = args
                .get(1)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            Some(ContentItem::Counter { name: cname, style })
        }
        "counters" => {
            let args = split_top_level_commas(&inner);
            let cname = args.first()?.trim().to_owned();
            let separator = args.get(1).map(|s| unquote_css_str(s)).unwrap_or_default();
            let style = args
                .get(2)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            Some(ContentItem::Counters {
                name: cname,
                separator,
                style,
            })
        }
        "target-counter" => {
            let args = split_top_level_commas(&inner);
            let target = args.first()?.trim().to_owned();
            let counter = args.get(1)?.trim().to_owned();
            let style = args
                .get(2)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            Some(ContentItem::TargetCounter {
                target,
                counter,
                style,
            })
        }
        "target-text" => {
            let args = split_top_level_commas(&inner);
            let target = args.first()?.trim().to_owned();
            let content = args
                .get(1)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "content".to_owned());
            Some(ContentItem::TargetText { target, content })
        }
        "leader" => Some(ContentItem::Leader {
            pattern: unquote_css_str(&inner),
        }),
        "element" => {
            let args = split_top_level_commas(&inner);
            let ename = args.first()?.split_whitespace().next()?.to_owned();
            let policy = args
                .get(1)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "first".to_owned());
            Some(ContentItem::Element {
                name: ename,
                policy,
            })
        }
        "content" => Some(ContentItem::ContentText),
        _ => None,
    }
}

/// One entry in a CSS GCPM `string-set` declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StringSetEntry {
    /// Named string identifier (e.g. `doc-title`).
    pub name: String,
    /// Ordered content items capturing the string value.
    pub value: Vec<ContentItem>,
}

/// Parse a CSS `string-set` declaration value.
pub fn parse_string_set(raw: &str) -> Vec<StringSetEntry> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let mut entries = Vec::new();
    for segment in split_top_level_commas(trimmed) {
        let mut input = ParserInput::new(segment);
        let mut parser = Parser::new(&mut input);
        let Ok(Token::Ident(name)) = parser.next().cloned() else {
            continue;
        };
        let value = parse_content_items_from_parser(&mut parser);
        if !value.is_empty() {
            entries.push(StringSetEntry {
                name: name.to_string(),
                value,
            });
        }
    }
    entries
}

/// One `(name, value)` pair in `counter-reset` or `counter-increment`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CounterOp {
    /// Counter identifier (e.g. `page`, `footnote`).
    pub name: String,
    /// Integer operand.
    pub value: i32,
}

/// Parse `counter-reset` (default `0`) or `counter-increment` (default `1`).
pub fn parse_counter_ops(raw: &str, default_value: i32) -> Vec<CounterOp> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let mut ops = Vec::new();
    let toks: Vec<&str> = trimmed.split_whitespace().collect();
    let mut i = 0;
    while i < toks.len() {
        let name = toks[i];
        i += 1;
        let value = if i < toks.len() {
            if let Ok(n) = toks[i].parse::<i32>() {
                i += 1;
                n
            } else {
                default_value
            }
        } else {
            default_value
        };
        ops.push(CounterOp {
            name: name.to_owned(),
            value,
        });
    }
    ops
}

/// Expand CSS `var(--name[, fallback])` references using `custom_props` (depth limit 16).
pub fn resolve_vars(raw: &str, custom_props: &BTreeMap<String, String>) -> String {
    if raw.windows_ignore_ascii_case_find("var(").is_none() {
        return raw.to_owned();
    }
    resolve_vars_depth(raw, custom_props, 0)
}

fn resolve_vars_depth(raw: &str, custom_props: &BTreeMap<String, String>, depth: usize) -> String {
    if depth >= 16 {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut cursor = 0usize;
    let bytes = raw.as_bytes();

    while cursor < bytes.len() {
        let remaining = &raw[cursor..];
        let Some(pos) = remaining
            .windows_ignore_ascii_case_find("var(")
            .or_else(|| remaining.find("VAR("))
        else {
            out.push_str(remaining);
            break;
        };
        out.push_str(&remaining[..pos]);
        let args_start = cursor + pos + 4;
        let Some(close_rel) = find_matching_paren(&raw[args_start..]) else {
            out.push_str(&remaining[pos..]);
            break;
        };
        let args = &raw[args_start..args_start + close_rel];
        let parts = split_top_level_commas(args);
        let var_name = parts.first().copied().unwrap_or("").trim();
        let fallback = if parts.len() > 1 {
            parts[1..].join(", ")
        } else {
            String::new()
        };
        if let Some(val) = custom_props.get(var_name) {
            out.push_str(&resolve_vars_depth(val, custom_props, depth + 1));
        } else if !fallback.is_empty() {
            out.push_str(&resolve_vars_depth(&fallback, custom_props, depth + 1));
        }
        cursor = args_start + close_rel + 1;
    }
    out
}

trait FindAsciiCi {
    fn windows_ignore_ascii_case_find(&self, needle: &str) -> Option<usize>;
}

impl FindAsciiCi for str {
    fn windows_ignore_ascii_case_find(&self, needle: &str) -> Option<usize> {
        let nb = needle.as_bytes();
        self.as_bytes()
            .windows(nb.len())
            .position(|w| w.eq_ignore_ascii_case(nb))
    }
}

fn find_matching_paren(raw: &str) -> Option<usize> {
    let mut depth = 1usize;
    let mut quote: Option<char> = None;
    let mut escape = false;
    for (idx, ch) in raw.char_indices() {
        if let Some(q) = quote {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

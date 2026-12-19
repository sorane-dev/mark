// SPDX-License-Identifier: MIT OR Apache-2.0

//! CSS Paged Media / GCPM stylesheet parser built on `cssparser`.

pub mod selector;
pub mod values;

use cssparser::{Parser, ParserInput, Token};
use serde::Serialize;

/// Raw CSS property declaration preserving exact source value text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RawDeclaration {
    /// ASCII-lowercased property name (or exact `--custom-prop` name).
    pub name: String,
    /// Trimmed raw value text (without trailing `!important`).
    pub value: String,
    /// Whether `!important` was specified.
    pub important: bool,
}

/// Parsed style rule with selector list, declarations, optional `@layer`, and source order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StyleRule {
    /// Parsed selector list.
    pub selectors: selector::SelectorList,
    /// Declarations in source order.
    pub declarations: Vec<RawDeclaration>,
    /// Enclosing `@layer` name, if any.
    pub layer: Option<String>,
    /// Monotonic source order index within the merged stylesheet.
    pub source_order: usize,
}

/// Page pseudo-class qualifier on an `@page` rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PagePseudo {
    /// `:first`
    First,
    /// `:left`
    Left,
    /// `:right`
    Right,
    /// `:blank`
    Blank,
}

/// All 16 standard CSS Paged Media margin box types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum MarginBoxType {
    /// `@top-left-corner`
    TopLeftCorner,
    /// `@top-left`
    TopLeft,
    /// `@top-center`
    TopCenter,
    /// `@top-right`
    TopRight,
    /// `@top-right-corner`
    TopRightCorner,
    /// `@right-top`
    RightTop,
    /// `@right-middle`
    RightMiddle,
    /// `@right-bottom`
    RightBottom,
    /// `@bottom-right-corner`
    BottomRightCorner,
    /// `@bottom-right`
    BottomRight,
    /// `@bottom-center`
    BottomCenter,
    /// `@bottom-left`
    BottomLeft,
    /// `@bottom-left-corner`
    BottomLeftCorner,
    /// `@left-bottom`
    LeftBottom,
    /// `@left-middle`
    LeftMiddle,
    /// `@left-top`
    LeftTop,
}

impl MarginBoxType {
    /// Map a lowercased at-rule name (without leading `@`) to a [`MarginBoxType`].
    pub fn from_at_name(name: &str) -> Option<Self> {
        match name {
            "top-left-corner" => Some(Self::TopLeftCorner),
            "top-left" => Some(Self::TopLeft),
            "top-center" => Some(Self::TopCenter),
            "top-right" => Some(Self::TopRight),
            "top-right-corner" => Some(Self::TopRightCorner),
            "right-top" => Some(Self::RightTop),
            "right-middle" => Some(Self::RightMiddle),
            "right-bottom" => Some(Self::RightBottom),
            "bottom-right-corner" => Some(Self::BottomRightCorner),
            "bottom-right" => Some(Self::BottomRight),
            "bottom-center" => Some(Self::BottomCenter),
            "bottom-left" => Some(Self::BottomLeft),
            "bottom-left-corner" => Some(Self::BottomLeftCorner),
            "left-bottom" => Some(Self::LeftBottom),
            "left-middle" => Some(Self::LeftMiddle),
            "left-top" => Some(Self::LeftTop),
            _ => None,
        }
    }
}

/// Nested margin box rule inside `@page`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MarginBoxRule {
    /// Which of the 16 margin boxes this rule targets.
    pub box_type: MarginBoxType,
    /// Declarations inside the margin box.
    pub declarations: Vec<RawDeclaration>,
}

/// Parsed `@page` rule with optional name, pseudos, margin boxes, and `@footnote` area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PageRule {
    /// Optional named page identifier (e.g. `landscape`, `sorane-sec-1`).
    pub page_name: Option<String>,
    /// Page pseudo-class qualifiers (`:first`, `:left`, `:right`, `:blank`).
    pub pseudos: Vec<PagePseudo>,
    /// Page box declarations (`size`, `margin`, `background-image`, etc.).
    pub declarations: Vec<RawDeclaration>,
    /// Nested margin box rules.
    pub margin_boxes: Vec<MarginBoxRule>,
    /// Nested `@footnote { ... }` declarations, if present.
    pub footnote_area: Option<Vec<RawDeclaration>>,
    /// Monotonic source order index.
    pub source_order: usize,
}

/// Parsed `@font-face` rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FontFaceRule {
    /// Descriptor declarations.
    pub declarations: Vec<RawDeclaration>,
}

/// Parsed `@counter-style` rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CounterStyleRule {
    /// Counter style identifier.
    pub name: String,
    /// Descriptor declarations.
    pub declarations: Vec<RawDeclaration>,
}

/// Parsed CSS Paged Media stylesheet AST.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Stylesheet {
    /// Declared `@layer` order (earlier layers have lower priority).
    pub layer_order: Vec<String>,
    /// Flattened style rules matching print media.
    pub style_rules: Vec<StyleRule>,
    /// `@page` rules in source order.
    pub page_rules: Vec<PageRule>,
    /// `@font-face` rules in source order.
    pub font_faces: Vec<FontFaceRule>,
    /// `@counter-style` rules in source order.
    pub counter_styles: Vec<CounterStyleRule>,
}

impl Stylesheet {
    /// Append another stylesheet after `self`, adjusting `source_order` monotonically.
    pub fn merge(&mut self, other: Self) {
        let base_order = self
            .style_rules
            .iter()
            .map(|r| r.source_order)
            .chain(self.page_rules.iter().map(|r| r.source_order))
            .max()
            .map_or(0, |m| m + 1);

        for name in other.layer_order {
            if !self.layer_order.contains(&name) {
                self.layer_order.push(name);
            }
        }
        for mut rule in other.style_rules {
            rule.source_order += base_order;
            self.style_rules.push(rule);
        }
        for mut page in other.page_rules {
            page.source_order += base_order;
            self.page_rules.push(page);
        }
        self.font_faces.extend(other.font_faces);
        self.counter_styles.extend(other.counter_styles);
    }
}

/// Parse a CSS stylesheet string for print / Paged Media layout.
pub fn parse_stylesheet(css: &str) -> Stylesheet {
    let mut sheet = Stylesheet::default();
    let mut seq = 0usize;
    let mut input = ParserInput::new(css);
    let mut parser = Parser::new(&mut input);
    parse_rule_list(&mut parser, None, &mut sheet, &mut seq);
    sheet
}

/// Parse an HTML element's inline `style` attribute into raw declarations.
pub fn parse_inline_style(style_attr: &str) -> Vec<RawDeclaration> {
    let mut input = ParserInput::new(style_attr);
    let mut parser = Parser::new(&mut input);
    let mut decls = Vec::new();
    parse_declarations(&mut parser, &mut decls);
    decls
}

fn register_layer(sheet: &mut Stylesheet, name: &str) {
    let trimmed = name.trim();
    if !trimmed.is_empty() && !sheet.layer_order.iter().any(|l| l == trimmed) {
        sheet.layer_order.push(trimmed.to_owned());
    }
}

fn media_matches_print(prelude: &str) -> bool {
    let p = prelude.trim().to_ascii_lowercase();
    if p.is_empty() {
        return true;
    }
    p.split(',').any(|query| {
        let q = query.trim();
        if q.is_empty() || q == "all" || q == "print" {
            return true;
        }
        if q.contains("screen")
            || q.contains("prefers-color-scheme: dark")
            || q.contains("prefers-color-scheme:dark")
            || q.contains("max-width")
            || q.contains("min-width")
        {
            return false;
        }
        q.contains("prefers-color-scheme: light")
            || q.contains("prefers-color-scheme:light")
            || q.starts_with("print ")
    })
}

fn parse_rule_list(
    parser: &mut Parser<'_, '_>,
    active_layer: Option<&str>,
    sheet: &mut Stylesheet,
    seq: &mut usize,
) {
    while !parser.is_exhausted() {
        let prelude_start = parser.position();
        let state = parser.state();
        match parser.next() {
            Ok(Token::AtKeyword(kw)) => {
                let name = kw.to_ascii_lowercase();
                let p_start = parser.position();
                let prelude_end;
                let mut has_block = false;
                loop {
                    let before = parser.position();
                    match parser.next() {
                        Ok(Token::Semicolon) | Err(_) => {
                            prelude_end = before;
                            break;
                        }
                        Ok(Token::CurlyBracketBlock) => {
                            prelude_end = before;
                            has_block = true;
                            break;
                        }
                        Ok(
                            Token::ParenthesisBlock
                            | Token::SquareBracketBlock
                            | Token::Function(_),
                        ) => {
                            let _ = parser.parse_nested_block(|nested| {
                                while nested.next().is_ok() {}
                                Ok::<(), cssparser::ParseError<'_, ()>>(())
                            });
                        }
                        Ok(_) => {}
                    }
                }
                let prelude = slice_between(parser, p_start, prelude_end)
                    .trim()
                    .to_owned();
                if !has_block {
                    if name == "layer" {
                        for layer_name in prelude.split(',') {
                            register_layer(sheet, layer_name);
                        }
                    }
                    continue;
                }
                let _ = parser.parse_nested_block(|nested| {
                    match name.as_str() {
                        "media" => {
                            if media_matches_print(&prelude) {
                                parse_rule_list(nested, active_layer, sheet, seq);
                            } else {
                                while nested.next().is_ok() {}
                            }
                        }
                        "layer" => {
                            let layer_name = prelude.trim();
                            let owned_layer = if layer_name.is_empty() {
                                active_layer.map(str::to_owned)
                            } else {
                                register_layer(sheet, layer_name);
                                Some(layer_name.to_owned())
                            };
                            parse_rule_list(nested, owned_layer.as_deref(), sheet, seq);
                        }
                        "page" => {
                            let (page_name, pseudos) = parse_page_prelude(&prelude);
                            let mut page_rule = PageRule {
                                page_name,
                                pseudos,
                                declarations: Vec::new(),
                                margin_boxes: Vec::new(),
                                footnote_area: None,
                                source_order: *seq,
                            };
                            *seq += 1;
                            parse_page_block(nested, &mut page_rule);
                            sheet.page_rules.push(page_rule);
                        }
                        "font-face" => {
                            let mut decls = Vec::new();
                            parse_declarations(nested, &mut decls);
                            sheet.font_faces.push(FontFaceRule {
                                declarations: decls,
                            });
                        }
                        "counter-style" => {
                            let mut decls = Vec::new();
                            parse_declarations(nested, &mut decls);
                            sheet.counter_styles.push(CounterStyleRule {
                                name: prelude.trim().to_owned(),
                                declarations: decls,
                            });
                        }
                        _ => while nested.next().is_ok() {},
                    }
                    Ok::<(), cssparser::ParseError<'_, ()>>(())
                });
            }
            Ok(Token::CurlyBracketBlock) => {
                // Empty selector block — consume safely.
                let _ = parser.parse_nested_block(|nested| {
                    while nested.next().is_ok() {}
                    Ok::<(), cssparser::ParseError<'_, ()>>(())
                });
            }
            Ok(_) => {
                parser.reset(&state);
                let sel_end;
                let mut has_block = false;
                loop {
                    let before = parser.position();
                    match parser.next() {
                        Ok(Token::CurlyBracketBlock) => {
                            sel_end = before;
                            has_block = true;
                            break;
                        }
                        Ok(Token::Semicolon) | Err(_) => {
                            sel_end = before;
                            break;
                        }
                        Ok(
                            Token::ParenthesisBlock
                            | Token::SquareBracketBlock
                            | Token::Function(_),
                        ) => {
                            let _ = parser.parse_nested_block(|nested| {
                                while nested.next().is_ok() {}
                                Ok::<(), cssparser::ParseError<'_, ()>>(())
                            });
                        }
                        Ok(_) => {}
                    }
                }
                if !has_block {
                    continue;
                }
                let raw_sel = slice_between(parser, prelude_start, sel_end)
                    .trim()
                    .to_owned();
                let mut decls = Vec::new();
                let _ = parser.parse_nested_block(|nested| {
                    parse_declarations(nested, &mut decls);
                    Ok::<(), cssparser::ParseError<'_, ()>>(())
                });
                let selectors = selector::parse_selector_list(&raw_sel);
                if !selectors.0.is_empty() && !decls.is_empty() {
                    sheet.style_rules.push(StyleRule {
                        selectors,
                        declarations: decls,
                        layer: active_layer.map(str::to_owned),
                        source_order: *seq,
                    });
                    *seq += 1;
                }
            }
            Err(_) => break,
        }
    }
}

fn slice_between<'a>(
    parser: &Parser<'a, '_>,
    start: cssparser::SourcePosition,
    end: cssparser::SourcePosition,
) -> &'a str {
    let from_start = parser.slice_from(start);
    let len = end.byte_index().saturating_sub(start.byte_index());
    from_start.get(..len).unwrap_or(from_start)
}

fn parse_page_prelude(raw: &str) -> (Option<String>, Vec<PagePseudo>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (None, Vec::new());
    }
    let mut name = None;
    let mut pseudos = Vec::new();
    let mut rest = trimmed;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            let len = after_colon
                .find(|c: char| c.is_ascii_whitespace() || c == ':')
                .unwrap_or(after_colon.len());
            let p = &after_colon[..len];
            match p.to_ascii_lowercase().as_str() {
                "first" => pseudos.push(PagePseudo::First),
                "left" => pseudos.push(PagePseudo::Left),
                "right" => pseudos.push(PagePseudo::Right),
                "blank" => pseudos.push(PagePseudo::Blank),
                _ => {}
            }
            rest = &after_colon[len..];
        } else {
            let len = rest
                .find(|c: char| c.is_ascii_whitespace() || c == ':')
                .unwrap_or(rest.len());
            let ident = &rest[..len];
            if !ident.is_empty() && name.is_none() {
                name = Some(ident.to_owned());
            }
            rest = &rest[len..];
        }
    }
    (name, pseudos)
}

fn parse_page_block(parser: &mut Parser<'_, '_>, page_rule: &mut PageRule) {
    while !parser.is_exhausted() {
        let state = parser.state();
        match parser.next() {
            Ok(Token::Semicolon) => continue,
            Ok(Token::AtKeyword(kw)) => {
                let name = kw.to_ascii_lowercase();
                let mut has_block = false;
                loop {
                    match parser.next() {
                        Ok(Token::CurlyBracketBlock) => {
                            has_block = true;
                            break;
                        }
                        Ok(Token::Semicolon) | Err(_) => break,
                        Ok(_) => {}
                    }
                }
                if !has_block {
                    continue;
                }
                let mut decls = Vec::new();
                let _ = parser.parse_nested_block(|nested| {
                    parse_declarations(nested, &mut decls);
                    Ok::<(), cssparser::ParseError<'_, ()>>(())
                });
                if name == "footnote" {
                    page_rule
                        .footnote_area
                        .get_or_insert_with(Vec::new)
                        .extend(decls);
                } else if let Some(box_type) = MarginBoxType::from_at_name(&name) {
                    page_rule.margin_boxes.push(MarginBoxRule {
                        box_type,
                        declarations: decls,
                    });
                }
            }
            Ok(_) => {
                parser.reset(&state);
                if let Some(decl) = parse_single_declaration(parser) {
                    page_rule.declarations.push(decl);
                }
            }
            Err(_) => break,
        }
    }
}

fn parse_declarations(parser: &mut Parser<'_, '_>, out: &mut Vec<RawDeclaration>) {
    while !parser.is_exhausted() {
        let state = parser.state();
        if matches!(parser.next(), Ok(Token::Semicolon)) {
            continue;
        }
        parser.reset(&state);
        if let Some(decl) = parse_single_declaration(parser) {
            out.push(decl);
        }
    }
}

fn parse_single_declaration(parser: &mut Parser<'_, '_>) -> Option<RawDeclaration> {
    let raw_name = match parser.next() {
        Ok(Token::Ident(ident)) => ident.to_string(),
        Ok(Token::Semicolon) | Err(_) => return None,
        Ok(_) => {
            consume_until_semicolon(parser);
            return None;
        }
    };
    let name = if raw_name.starts_with("--") {
        raw_name
    } else {
        raw_name.to_ascii_lowercase()
    };
    if !matches!(parser.next(), Ok(Token::Colon)) {
        consume_until_semicolon(parser);
        return None;
    }

    let val_start = parser.position();
    let val_end;
    loop {
        let before = parser.position();
        match parser.next() {
            Ok(Token::Semicolon) | Err(_) => {
                val_end = before;
                break;
            }
            Ok(
                Token::CurlyBracketBlock
                | Token::ParenthesisBlock
                | Token::SquareBracketBlock
                | Token::Function(_),
            ) => {
                let _ = parser.parse_nested_block(|nested| {
                    while nested.next().is_ok() {}
                    Ok::<(), cssparser::ParseError<'_, ()>>(())
                });
            }
            Ok(_) => {}
        }
    }

    let raw_val = slice_between(parser, val_start, val_end).trim();
    let (value, important) = strip_important(raw_val);
    if value.is_empty() && !name.starts_with("--") {
        return None;
    }
    Some(RawDeclaration {
        name,
        value: value.to_owned(),
        important,
    })
}

fn consume_until_semicolon(parser: &mut Parser<'_, '_>) {
    loop {
        match parser.next() {
            Ok(Token::Semicolon) | Err(_) => break,
            Ok(
                Token::CurlyBracketBlock
                | Token::ParenthesisBlock
                | Token::SquareBracketBlock
                | Token::Function(_),
            ) => {
                let _ = parser.parse_nested_block(|nested| {
                    while nested.next().is_ok() {}
                    Ok::<(), cssparser::ParseError<'_, ()>>(())
                });
            }
            Ok(_) => {}
        }
    }
}

fn strip_important(raw: &str) -> (&str, bool) {
    let trimmed = raw.trim();
    if let Some(prefix) = trimmed.strip_suffix("important")
        && prefix.trim_end().ends_with('!')
    {
        let without_bang = prefix.trim_end().strip_suffix('!').unwrap_or(prefix);
        return (without_bang.trim_end(), true);
    }
    if let Some(prefix) = trimmed
        .len()
        .checked_sub("important".len())
        .filter(|&i| trimmed.is_char_boundary(i) && trimmed[i..].eq_ignore_ascii_case("important"))
        .map(|i| &trimmed[..i])
        && let Some(without_bang) = prefix.trim_end().strip_suffix('!')
    {
        return (without_bang.trim_end(), true);
    }
    (trimmed, false)
}

// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, BTreeSet};

use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, Parser, ParserInput, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, StyleSheetParser,
};
use serde_json::Value;

use super::ThemeError;

/// A local source of external color tokens. The caller supplies its contents.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum ThemeTokenSource<'a> {
    /// Custom properties in top-level `:root` rules of a compiled stylesheet.
    Css(&'a str),
    /// Color tokens and aliases in a Design Tokens Community Group JSON file.
    Dtcg(&'a str),
}

pub(super) enum Tokens {
    Css(BTreeMap<String, String>),
    Dtcg(Value),
}

impl Tokens {
    pub(super) fn parse(source: ThemeTokenSource<'_>) -> Result<Self, ThemeError> {
        let text = match source {
            ThemeTokenSource::Css(text) | ThemeTokenSource::Dtcg(text) => text,
        };
        if text.len() > 2 * 1024 * 1024 {
            return Err(ThemeError::new("external tokens exceed 2 MiB"));
        }
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        match source {
            ThemeTokenSource::Css(_) => {
                let mut input = ParserInput::new(text);
                let mut parser = Parser::new(&mut input);
                let mut root = RootProperties(BTreeMap::new());
                for _ in StyleSheetParser::new(&mut parser, &mut root) {}
                if root.0.is_empty() {
                    return Err(ThemeError::new(
                        "expected custom properties in a top-level :root rule",
                    ));
                }
                Ok(Self::Css(root.0))
            }
            ThemeTokenSource::Dtcg(_) => {
                let value: Value = serde_json::from_str(text).map_err(|error| {
                    ThemeError::new(format!("invalid DTCG token JSON: {error}"))
                })?;
                if !value.is_object() {
                    return Err(ThemeError::new("DTCG token JSON must be an object"));
                }
                Ok(Self::Dtcg(value))
            }
        }
    }

    pub(super) fn color<'a>(&'a self, reference: &'a str) -> Option<String> {
        match self {
            Self::Css(properties) => {
                css_color(properties, reference, &mut BTreeSet::new(), &mut 128)
            }
            Self::Dtcg(tree) => dtcg_color(tree, reference),
        }
    }
}

fn dtcg_color<'a>(tree: &'a Value, mut reference: &'a str) -> Option<String> {
    let mut visited = BTreeSet::new();
    while visited.len() < 64 && visited.insert(reference) {
        let path = reference.strip_prefix('{')?.strip_suffix('}')?;
        let token = path
            .split('.')
            .try_fold(tree, |value, key| value.get(key))?;
        let value = token.get("$value")?;
        let Some(text) = value.as_str() else {
            return srgb(value);
        };
        if let Some(color) = color_literal(text) {
            return Some(color);
        }
        reference = text;
    }
    None
}

fn css_color<'a>(
    properties: &'a BTreeMap<String, String>,
    text: &'a str,
    active: &mut BTreeSet<&'a str>,
    remaining: &mut u8,
) -> Option<String> {
    *remaining = remaining.checked_sub(1)?;
    if let Some(color) = color_literal(text) {
        return Some(color);
    }
    let trimmed = text.trim();
    let args = (trimmed.len() >= 5
        && trimmed.is_char_boundary(4)
        && trimmed[..4].eq_ignore_ascii_case("var(")
        && trimmed.ends_with(')'))
    .then(|| &trimmed[4..trimmed.len() - 1])?;
    let (name, fallback) = args
        .split_once(',')
        .map_or((args, None), |(name, value)| (name, Some(value)));
    let name = name.trim();
    let value = if active.insert(name) {
        let color = properties
            .get(name)
            .and_then(|value| css_color(properties, value, active, remaining));
        active.remove(name);
        color
    } else {
        None
    };
    value.or_else(|| {
        fallback.and_then(|fallback| css_color(properties, fallback, active, remaining))
    })
}

pub(crate) fn color_literal(text: &str) -> Option<String> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if let Ok((r, g, b, 1.0)) = cssparser::color::parse_hash_color(digits.as_bytes()) {
        return Some(format!("#{r:02x}{g:02x}{b:02x}"));
    }
    let (r, g, b) = cssparser::color::parse_named_color(&text.to_ascii_lowercase()).ok()?;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

fn srgb(value: &Value) -> Option<String> {
    if value.get("colorSpace")?.as_str()? != "srgb"
        || value
            .get("alpha")
            .is_some_and(|alpha| alpha.as_f64() != Some(1.0))
    {
        return None;
    }
    let [r, g, b] = value.get("components")?.as_array()?.as_slice() else {
        return None;
    };
    let channel = |value: &Value| {
        let value = value.as_f64()?;
        (0.0..=1.0)
            .contains(&value)
            .then(|| (value * 255.0).round() as u8)
    };
    Some(format!(
        "#{:02x}{:02x}{:02x}",
        channel(r)?,
        channel(g)?,
        channel(b)?
    ))
}

struct RootProperties(BTreeMap<String, String>);

impl<'i> QualifiedRuleParser<'i> for RootProperties {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = ();

    fn parse_prelude(&mut self, input: &mut Parser<'i, '_>) -> Result<(), ParseError<'i, ()>> {
        input.expect_colon()?;
        input.expect_ident_matching("root")?;
        input.expect_exhausted()?;
        Ok(())
    }

    fn parse_block(
        &mut self,
        _: (),
        _: &ParserState,
        input: &mut Parser<'i, '_>,
    ) -> Result<(), ParseError<'i, ()>> {
        self.0
            .extend(RuleBodyParser::new(input, &mut Property).filter_map(Result::ok));
        Ok(())
    }
}

impl<'i> AtRuleParser<'i> for RootProperties {
    type Prelude = ();
    type AtRule = ();
    type Error = ();
}

struct Property;

impl<'i> DeclarationParser<'i> for Property {
    type Declaration = (String, String);
    type Error = ();

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i, '_>,
        _: &ParserState,
    ) -> Result<Self::Declaration, ParseError<'i, ()>> {
        if !name.starts_with("--") {
            return Err(input.new_custom_error(()));
        }
        let start = input.position();
        while input.next_including_whitespace().is_ok() {}
        Ok((name.to_string(), input.slice_from(start).trim().to_owned()))
    }
}

impl<'i> AtRuleParser<'i> for Property {
    type Prelude = ();
    type AtRule = (String, String);
    type Error = ();
}

impl<'i> QualifiedRuleParser<'i> for Property {
    type Prelude = ();
    type QualifiedRule = (String, String);
    type Error = ();
}

impl<'i> RuleBodyItemParser<'i, (String, String), ()> for Property {
    fn parse_declarations(&self) -> bool {
        true
    }
    fn parse_qualified(&self) -> bool {
        false
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "grammars")]
use railroad::{
    Choice, Comment, Empty, End, LabeledBox, Node as Track, NonTerminal, Optional, Repeat,
    Sequence, Start, Terminal, VerticalGrid,
};

#[cfg(feature = "grammars")]
use crate::fence::attribute;

#[cfg(feature = "grammars")]
use super::{
    MAX_NESTING_DEPTH, MAX_RAILROAD_NODES, finalize_railroad, parse_grammar_options,
    render_grammar_source,
};

#[cfg(feature = "grammars")]
const MAX_EBNF_RULES: usize = 256;

#[cfg(feature = "grammars")]
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Ident(String),
    Literal(String),
    Special(String),
    CharClass(String),
    Def,     // = or ::=
    Pipe,    // | or /
    Comma,   // ,
    Semi,    // ;
    LParen,  // (
    RParen,  // )
    LBrack,  // [
    RBrack,  // ]
    LBrace,  // {
    RBrace,  // }
    Star,    // *
    Plus,    // +
    Quest,   // ?
    Minus,   // -
    Newline, // significant for W3C-style rules without `;`
}

#[cfg(feature = "grammars")]
#[derive(Debug, Clone)]
enum Expr {
    Empty,
    Terminal(String),
    NonTerminal(String),
    Special(String),
    Sequence(Vec<Expr>),
    Choice(Vec<Expr>),
    Optional(Box<Expr>),
    ZeroOrMore(Box<Expr>),
    OneOrMore(Box<Expr>),
    Except(Box<Expr>, Box<Expr>),
}

#[cfg(feature = "grammars")]
struct EbnfRule {
    name: String,
    expr: Expr,
}

#[cfg(feature = "grammars")]
pub(super) fn render(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
    svg_only: bool,
) -> Result<String, String> {
    let options = parse_grammar_options(attrs)?;
    let tokens = tokenize(source)?;
    let rules = parse_rules(&tokens)?;
    if rules.is_empty() {
        return Err("expected at least one EBNF rule".into());
    }

    let selections: Option<Vec<String>> = attribute(attrs, "rule").map(|raw| {
        raw.split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect()
    });
    if selections.as_ref().is_some_and(Vec::is_empty) {
        return Err("no matching EBNF rule".into());
    }

    let mut diagrams = Vec::new();
    let mut budget = MAX_RAILROAD_NODES;
    for rule in rules.into_iter().filter(|rule| {
        selections.as_ref().is_none_or(|selected| {
            selected
                .iter()
                .any(|wanted| rule.name.eq_ignore_ascii_case(wanted))
        })
    }) {
        let body = build_track(&rule.expr, &mut budget, 0)?;
        let line = Sequence::<Box<dyn Track>>::new(vec![Box::new(Start), body, Box::new(End)]);
        diagrams.push(LabeledBox::new(line, Comment::new(rule.name)));
    }
    if diagrams.is_empty() {
        return Err("no matching EBNF rule".into());
    }

    if options.layout_source {
        return Ok(render_grammar_source(source, attrs, "ebnf", "EBNF grammar"));
    }

    finalize_railroad(
        VerticalGrid::new(diagrams),
        "EBNF diagram is too large; select a rule with rule=",
        source,
        "ebnf",
        "EBNF source",
        attrs,
        theme,
        options.show_source,
        svg_only,
    )
}

#[cfg(feature = "grammars")]
fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut depth = 0usize;

    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '\r' => i += 1,
            '\n' => {
                out.push(Token::Newline);
                i += 1;
            }
            // ISO comment (* ... *)
            '(' if i + 1 < chars.len() && chars[i + 1] == '*' => {
                i += 2;
                let mut closed = false;
                while i + 1 < chars.len() {
                    if chars[i] == '*' && chars[i + 1] == ')' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return Err("unterminated EBNF (* ... *) comment".into());
                }
            }
            // C-style comment /* ... */ or // ...
            '/' if i + 1 < chars.len() && chars[i + 1] == '*' => {
                i += 2;
                let mut closed = false;
                while i + 1 < chars.len() {
                    if chars[i] == '*' && chars[i + 1] == '/' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return Err("unterminated EBNF /* ... */ comment".into());
                }
            }
            '/' if i + 1 < chars.len() && chars[i + 1] == '/' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            ':' if i + 2 < chars.len() && chars[i + 1] == ':' && chars[i + 2] == '=' => {
                out.push(Token::Def);
                i += 3;
            }
            ':' if i + 1 < chars.len() && chars[i + 1] == '=' => {
                out.push(Token::Def);
                i += 2;
            }
            '=' => {
                out.push(Token::Def);
                i += 1;
            }
            '|' | '/' => {
                out.push(Token::Pipe);
                i += 1;
            }
            ',' => {
                out.push(Token::Comma);
                i += 1;
            }
            ';' => {
                out.push(Token::Semi);
                i += 1;
            }
            '(' => {
                depth += 1;
                if depth > MAX_NESTING_DEPTH {
                    return Err("EBNF groups exceed 32 levels".into());
                }
                out.push(Token::LParen);
                i += 1;
            }
            ')' => {
                depth = depth.saturating_sub(1);
                out.push(Token::RParen);
                i += 1;
            }
            '{' => {
                depth += 1;
                if depth > MAX_NESTING_DEPTH {
                    return Err("EBNF groups exceed 32 levels".into());
                }
                out.push(Token::LBrace);
                i += 1;
            }
            '}' => {
                depth = depth.saturating_sub(1);
                out.push(Token::RBrace);
                i += 1;
            }
            '[' => {
                // Distinguish W3C character class `[a-zA-Z0-9]` from ISO optional `[ expr ]`.
                if let Some((class_text, next_i)) = try_scan_w3c_char_class(&chars, i) {
                    out.push(Token::CharClass(class_text));
                    i = next_i;
                } else {
                    depth += 1;
                    if depth > MAX_NESTING_DEPTH {
                        return Err("EBNF groups exceed 32 levels".into());
                    }
                    out.push(Token::LBrack);
                    i += 1;
                }
            }
            ']' => {
                depth = depth.saturating_sub(1);
                out.push(Token::RBrack);
                i += 1;
            }
            '*' => {
                out.push(Token::Star);
                i += 1;
            }
            '+' => {
                out.push(Token::Plus);
                i += 1;
            }
            '-' => {
                out.push(Token::Minus);
                i += 1;
            }
            '?' => {
                // ISO special sequence `? ... ?` vs W3C optional suffix `?`
                if let Some((special, next_i)) = try_scan_iso_special(&chars, i, out.last()) {
                    out.push(Token::Special(special));
                    i = next_i;
                } else {
                    out.push(Token::Quest);
                    i += 1;
                }
            }
            '"' | '\'' => {
                let quote = c;
                i += 1;
                let mut lit = String::new();
                let mut closed = false;
                while i < chars.len() {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        lit.push(chars[i + 1]);
                        i += 2;
                    } else if chars[i] == quote {
                        i += 1;
                        closed = true;
                        break;
                    } else {
                        lit.push(chars[i]);
                        i += 1;
                    }
                }
                if !closed {
                    return Err("unterminated EBNF string literal".into());
                }
                out.push(Token::Literal(lit));
            }
            '#' if i + 1 < chars.len() && (chars[i + 1] == 'x' || chars[i + 1] == 'X') => {
                let start = i;
                i += 2;
                while i < chars.len() && chars[i].is_ascii_hexdigit() {
                    i += 1;
                }
                let text: String = chars[start..i].iter().collect();
                if text.len() <= 2 {
                    return Err("invalid EBNF hex character literal".into());
                }
                out.push(Token::Literal(text));
            }
            '<' => {
                // BNF-style `<non-terminal>`
                i += 1;
                let mut name = String::new();
                let mut closed = false;
                while i < chars.len() && chars[i] != '\n' {
                    if chars[i] == '>' {
                        i += 1;
                        closed = true;
                        break;
                    }
                    name.push(chars[i]);
                    i += 1;
                }
                let trimmed = name.trim();
                if !closed || trimmed.is_empty() {
                    return Err("unterminated EBNF <non-terminal>".into());
                }
                out.push(Token::Ident(trimmed.to_owned()));
            }
            _ if is_ident_start(c) => {
                let start = i;
                i += 1;
                while i < chars.len() && is_ident_cont(chars[i]) {
                    i += 1;
                }
                let ident: String = chars[start..i].iter().collect();
                out.push(Token::Ident(ident));
            }
            other => {
                return Err(format!("unexpected character '{other}' in EBNF grammar"));
            }
        }
    }

    Ok(out)
}

#[cfg(feature = "grammars")]
fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

#[cfg(feature = "grammars")]
fn is_ident_cont(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

#[cfg(feature = "grammars")]
fn try_scan_w3c_char_class(chars: &[char], start: usize) -> Option<(String, usize)> {
    // Heuristic: W3C character classes like `[a-z]`, `[^0-9]`, `[#x20-#x7E]` contain no spaces
    // around inner tokens and usually contain `-`, `^`, or `#x`.
    let mut i = start + 1;
    if i >= chars.len() || chars[i] == ']' {
        return None;
    }
    let mut has_class_cue = chars[i] == '^';
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' || c == '"' || c == '\'' || c == '(' || c == '{' {
            return None;
        }
        if c == ']' {
            let inner: String = chars[start + 1..i].iter().collect();
            if has_class_cue || (inner.len() <= 8 && !inner.contains(' ') && !inner.contains(',')) {
                return Some((format!("[{inner}]"), i + 1));
            }
            return None;
        }
        if c == '-' || (c == '#' && i + 1 < chars.len() && chars[i + 1] == 'x') {
            has_class_cue = true;
        }
        i += 1;
    }
    None
}

#[cfg(feature = "grammars")]
fn try_scan_iso_special(
    chars: &[char],
    start: usize,
    prev: Option<&Token>,
) -> Option<(String, usize)> {
    // If previous token can take a postfix `?`, treat `?` as W3C optional modifier unless followed by space + text + `?`.
    let prev_is_atom = matches!(
        prev,
        Some(
            Token::Ident(_)
                | Token::Literal(_)
                | Token::CharClass(_)
                | Token::RParen
                | Token::RBrack
                | Token::RBrace
        )
    );
    let mut i = start + 1;
    if prev_is_atom && (i >= chars.len() || chars[i] != ' ') {
        return None;
    }
    let mut text = String::new();
    while i < chars.len() && chars[i] != '\n' {
        if chars[i] == '?' {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some((trimmed.to_owned(), i + 1));
            }
            return None;
        }
        text.push(chars[i]);
        i += 1;
    }
    None
}

#[cfg(feature = "grammars")]
struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
}

#[cfg(feature = "grammars")]
impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn peek_non_newline(&self) -> Option<(usize, &Token)> {
        let mut p = self.pos;
        while let Some(tok) = self.tokens.get(p) {
            if *tok != Token::Newline {
                return Some((p, tok));
            }
            p += 1;
        }
        None
    }

    fn skip_newlines(&mut self) {
        while matches!(self.peek(), Some(Token::Newline)) {
            self.pos += 1;
        }
    }

    fn is_rule_start_ahead(&self) -> bool {
        let Some((idx, tok)) = self.peek_non_newline() else {
            return false;
        };
        if !matches!(tok, Token::Ident(_)) {
            return false;
        }
        // Check if next non-newline token is Def (`=` or `::=`)
        let q = idx + 1;
        if let Some(t) = self.tokens.get(q) {
            return *t == Token::Def;
        }
        false
    }

    fn parse_rules(&mut self) -> Result<Vec<EbnfRule>, String> {
        let mut rules = Vec::new();
        loop {
            self.skip_newlines();
            while matches!(self.peek(), Some(Token::Semi)) {
                self.pos += 1;
                self.skip_newlines();
            }
            let Some(tok) = self.peek() else {
                break;
            };
            let Token::Ident(name) = tok else {
                return Err(format!("expected EBNF rule name, found {tok:?}"));
            };
            let name = name.clone();
            self.pos += 1;
            if self.peek() != Some(&Token::Def) {
                return Err(format!("expected '=' or '::=' after EBNF rule '{name}'"));
            }
            self.pos += 1;
            let expr = self.parse_choice(0)?;
            if matches!(self.peek(), Some(Token::Semi)) {
                self.pos += 1;
            }
            rules.push(EbnfRule { name, expr });
            if rules.len() > MAX_EBNF_RULES {
                return Err("EBNF grammar exceeds 256 rules".into());
            }
        }
        Ok(rules)
    }

    fn parse_choice(&mut self, depth: usize) -> Result<Expr, String> {
        if depth > MAX_NESTING_DEPTH {
            return Err("EBNF expression nesting exceeds 32 levels".into());
        }
        let mut branches = vec![self.parse_sequence(depth)?];
        loop {
            let saved = self.pos;
            self.skip_newlines();
            if matches!(self.peek(), Some(Token::Pipe)) {
                self.pos += 1;
                self.skip_newlines();
                branches.push(self.parse_sequence(depth)?);
            } else {
                self.pos = saved;
                break;
            }
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap_or(Expr::Empty))
        } else {
            Ok(Expr::Choice(branches))
        }
    }

    fn parse_sequence(&mut self, depth: usize) -> Result<Expr, String> {
        let mut items = Vec::new();
        loop {
            let saved = self.pos;
            if matches!(self.peek(), Some(Token::Comma)) {
                self.pos += 1;
                self.skip_newlines();
            } else if matches!(self.peek(), Some(Token::Newline)) {
                // Inside parens/brackets/braces, newlines continue; at top level, stop if a new rule starts.
                if depth == 0 && self.is_rule_start_ahead() {
                    break;
                }
                self.skip_newlines();
                if matches!(self.peek(), Some(Token::Pipe | Token::Semi) | None) {
                    self.pos = saved;
                    break;
                }
            }
            match self.peek() {
                None
                | Some(
                    Token::Semi
                    | Token::Pipe
                    | Token::RParen
                    | Token::RBrack
                    | Token::RBrace
                    | Token::Def,
                ) => break,
                _ => {
                    if depth == 0 && self.is_rule_start_ahead() {
                        break;
                    }
                    items.push(self.parse_exception(depth)?);
                }
            }
        }
        match items.len() {
            0 => Ok(Expr::Empty),
            1 => Ok(items.pop().unwrap_or(Expr::Empty)),
            _ => Ok(Expr::Sequence(items)),
        }
    }

    fn parse_exception(&mut self, depth: usize) -> Result<Expr, String> {
        let mut lhs = self.parse_postfix(depth)?;
        if matches!(self.peek(), Some(Token::Minus)) {
            self.pos += 1;
            let rhs = self.parse_postfix(depth)?;
            lhs = Expr::Except(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_postfix(&mut self, depth: usize) -> Result<Expr, String> {
        let mut expr = self.parse_primary(depth)?;
        let mut postfix_depth = depth;
        loop {
            match self.peek() {
                Some(Token::Star) => {
                    postfix_depth += 1;
                    if postfix_depth > MAX_NESTING_DEPTH {
                        return Err("EBNF expression exceeds maximum nesting depth".to_owned());
                    }
                    self.pos += 1;
                    expr = Expr::ZeroOrMore(Box::new(expr));
                }
                Some(Token::Plus) => {
                    postfix_depth += 1;
                    if postfix_depth > MAX_NESTING_DEPTH {
                        return Err("EBNF expression exceeds maximum nesting depth".to_owned());
                    }
                    self.pos += 1;
                    expr = Expr::OneOrMore(Box::new(expr));
                }
                Some(Token::Quest) => {
                    postfix_depth += 1;
                    if postfix_depth > MAX_NESTING_DEPTH {
                        return Err("EBNF expression exceeds maximum nesting depth".to_owned());
                    }
                    self.pos += 1;
                    expr = Expr::Optional(Box::new(expr));
                }
                _ => break,
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self, depth: usize) -> Result<Expr, String> {
        let tok = self
            .peek()
            .cloned()
            .ok_or_else(|| "unexpected end of EBNF expression".to_owned())?;
        match tok {
            Token::Literal(s) => {
                self.pos += 1;
                Ok(Expr::Terminal(format!("\"{s}\"")))
            }
            Token::CharClass(c) => {
                self.pos += 1;
                Ok(Expr::Terminal(c))
            }
            Token::Ident(name) => {
                self.pos += 1;
                Ok(Expr::NonTerminal(name))
            }
            Token::Special(text) => {
                self.pos += 1;
                Ok(Expr::Special(text))
            }
            Token::LParen => {
                self.pos += 1;
                let inner = self.parse_choice(depth + 1)?;
                self.skip_newlines();
                if self.peek() != Some(&Token::RParen) {
                    return Err("unclosed '(' in EBNF expression".into());
                }
                self.pos += 1;
                Ok(inner)
            }
            Token::LBrack => {
                self.pos += 1;
                let inner = self.parse_choice(depth + 1)?;
                self.skip_newlines();
                if self.peek() != Some(&Token::RBrack) {
                    return Err("unclosed '[' in EBNF expression".into());
                }
                self.pos += 1;
                Ok(Expr::Optional(Box::new(inner)))
            }
            Token::LBrace => {
                self.pos += 1;
                let inner = self.parse_choice(depth + 1)?;
                self.skip_newlines();
                if self.peek() != Some(&Token::RBrace) {
                    return Err("unclosed '{' in EBNF expression".into());
                }
                self.pos += 1;
                Ok(Expr::ZeroOrMore(Box::new(inner)))
            }
            other => Err(format!("unexpected token {other:?} in EBNF expression")),
        }
    }
}

#[cfg(feature = "grammars")]
fn parse_rules(tokens: &[Token]) -> Result<Vec<EbnfRule>, String> {
    let mut parser = Parser { tokens, pos: 0 };
    parser.parse_rules()
}

#[cfg(feature = "grammars")]
fn build_track(expr: &Expr, budget: &mut usize, depth: usize) -> Result<Box<dyn Track>, String> {
    if depth > MAX_NESTING_DEPTH {
        return Err("EBNF expression nesting exceeds 32 levels".into());
    }
    *budget = budget
        .checked_sub(1)
        .ok_or("EBNF diagram exceeds 1024 grammar nodes")?;
    Ok(match expr {
        Expr::Empty => Box::new(Empty),
        Expr::Terminal(s) => Box::new(Terminal::new(s.clone())),
        Expr::NonTerminal(s) => Box::new(NonTerminal::new(s.clone())),
        Expr::Special(s) => Box::new(Comment::new(format!("? {s} ?"))),
        Expr::Sequence(items) => {
            let mut nodes = Vec::with_capacity(items.len());
            for item in items {
                nodes.push(build_track(item, budget, depth + 1)?);
            }
            Box::new(Sequence::new(nodes))
        }
        Expr::Choice(items) => {
            let mut nodes = Vec::with_capacity(items.len());
            for item in items {
                nodes.push(build_track(item, budget, depth + 1)?);
            }
            Box::new(Choice::new(nodes))
        }
        Expr::Optional(inner) => Box::new(Optional::new(build_track(inner, budget, depth + 1)?)),
        Expr::ZeroOrMore(inner) => Box::new(Optional::new(Repeat::new(
            build_track(inner, budget, depth + 1)?,
            Empty,
        ))),
        Expr::OneOrMore(inner) => {
            Box::new(Repeat::new(build_track(inner, budget, depth + 1)?, Empty))
        }
        Expr::Except(lhs, rhs) => {
            let l = build_track(lhs, budget, depth + 1)?;
            let r = build_track(rhs, budget, depth + 1)?;
            Box::new(Sequence::<Box<dyn Track>>::new(vec![
                l,
                Box::new(Comment::new("except".to_owned())),
                r,
            ]))
        }
    })
}

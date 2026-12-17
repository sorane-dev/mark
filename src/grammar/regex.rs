// SPDX-License-Identifier: MIT OR Apache-2.0

use railroad::{
    Choice, Comment, Diagram, Empty, End, LabeledBox, Node as Track, NonTerminal, Optional,
    Sequence, Start, Terminal, VerticalGrid,
};

use crate::{
    disclosure::{RenderConfig, render_source_only, source_label_for_lang},
    fence::{DiagramImage, attribute, nonempty_attr, render_image},
    inline::escape,
};

use super::railroad_theme_css;

const MAX_REGEX_BYTES: usize = 4_096;
const MAX_NESTING_DEPTH: usize = 32;
const MAX_RAILROAD_NODES: usize = 1_024;

pub(super) fn render(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
    svg_only: bool,
) -> Result<String, String> {
    let layout_source = match attribute(attrs, "layout").as_deref() {
        None | Some("diagram") => false,
        Some("source") => true,
        Some(_) => return Err("expected layout=diagram or source".into()),
    };
    let show_source = match attribute(attrs, "source").as_deref() {
        None | Some("full") => true,
        Some("none") => false,
        Some(_) => return Err("expected source=full or none".into()),
    };

    let trimmed = source.trim();
    if trimmed.is_empty() {
        return Err("regex pattern is empty".into());
    }
    if trimmed.len() > MAX_REGEX_BYTES {
        return Err("regex pattern exceeds 4 KiB".into());
    }
    let (pattern, flags) = split_delimited_pattern(trimmed);
    if pattern.is_empty() {
        return Err("regex pattern is empty".into());
    }

    if layout_source {
        let title = nonempty_attr(attrs, "alt");
        let config = RenderConfig {
            prefix: "spec",
            title: title.as_deref().unwrap_or("Regular expression"),
            source,
            source_lang: "regex",
            source_label: source_label_for_lang("regex"),
            include_source: true,
        };
        return Ok(render_source_only(&config));
    }

    let mut parser = Parser {
        chars: pattern.chars().collect(),
        pos: 0,
        depth: 0,
        next_group: 1,
        budget: MAX_RAILROAD_NODES,
    };
    let body = parser.parse_alternation()?;
    if parser.pos < parser.chars.len() {
        return Err("unmatched closing ')' in regex".into());
    }

    let line = Sequence::<Box<dyn Track>>::new(vec![Box::new(Start), body, Box::new(End)]);
    let root: Box<dyn Track> = if flags.is_empty() {
        Box::new(line)
    } else {
        Box::new(LabeledBox::new(
            line,
            Comment::new(format!("flags: {flags}")),
        ))
    };
    let grid = VerticalGrid::new(vec![root]);
    if grid.width() > 2400 || grid.height() > 6000 {
        return Err("regex railroad diagram exceeds maximum dimensions".into());
    }

    let mut diagram = Diagram::new(grid);
    diagram.add_css(&railroad_theme_css(theme));
    let svg = diagram.to_string();
    if svg_only {
        return Ok(svg);
    }

    let figure = render_image(source, "regex", attrs, DiagramImage::Svg(svg))?;
    if show_source {
        Ok(format!(
            "{figure}<details class=\"grammar-source\"><summary>Regex source</summary><pre tabindex=\"0\"><code class=\"language-regex\">{}</code></pre></details>\n",
            escape(source)
        ))
    } else {
        Ok(figure)
    }
}

fn split_delimited_pattern(trimmed: &str) -> (&str, &str) {
    if !trimmed.starts_with('/') {
        return (trimmed, "");
    }
    if let Some(slash) = trimmed.rfind('/')
        && slash > 0
        && !is_escaped(trimmed, slash)
        && is_valid_regex_flags(&trimmed[slash + 1..])
    {
        return (&trimmed[1..slash], &trimmed[slash + 1..]);
    }
    (trimmed, "")
}

fn is_valid_regex_flags(flags: &str) -> bool {
    let mut seen = 0u16;
    for b in flags.bytes() {
        let bit = match b {
            b'd' => 0,
            b'g' => 1,
            b'i' => 2,
            b'm' => 3,
            b's' => 4,
            b'u' => 5,
            b'v' => 6,
            b'y' => 7,
            b'x' => 8,
            b'U' => 9,
            b'a' => 10,
            _ => return false,
        };
        if (seen & (1 << bit)) != 0 {
            return false;
        }
        seen |= 1 << bit;
    }
    true
}

fn is_escaped(text: &str, idx: usize) -> bool {
    text.as_bytes()[..idx]
        .iter()
        .rev()
        .take_while(|&&b| b == b'\\')
        .count()
        % 2
        == 1
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    depth: usize,
    next_group: usize,
    budget: usize,
}

impl Parser {
    fn take_budget(&mut self) -> Result<(), String> {
        self.budget = self
            .budget
            .checked_sub(1)
            .ok_or("regex diagram exceeds 1024 grammar nodes")?;
        Ok(())
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        Some(ch)
    }

    fn parse_alternation(&mut self) -> Result<Box<dyn Track>, String> {
        self.take_budget()?;
        let mut branches = Vec::new();
        branches.push(self.parse_sequence()?);
        while self.peek() == Some('|') {
            self.pos += 1;
            branches.push(self.parse_sequence()?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().expect("single branch"))
        } else {
            Ok(Box::new(Choice::new(branches)))
        }
    }

    fn parse_sequence(&mut self) -> Result<Box<dyn Track>, String> {
        self.take_budget()?;
        let mut items: Vec<Box<dyn Track>> = Vec::new();
        let mut literal = String::new();

        while let Some(ch) = self.peek() {
            if matches!(ch, ')' | '|') {
                break;
            }
            if matches!(ch, '?' | '*' | '+' | '{') {
                return Err(format!("unexpected quantifier '{ch}' with no target"));
            }
            if is_plain_literal(ch) {
                let start = self.pos;
                self.pos += 1;
                if matches!(self.peek(), Some('?' | '*' | '+' | '{')) {
                    if !literal.is_empty() {
                        self.take_budget()?;
                        items.push(Box::new(Terminal::new(std::mem::take(&mut literal))));
                    }
                    let atom: Box<dyn Track> =
                        Box::new(Terminal::new(self.chars[start].to_string()));
                    self.take_budget()?;
                    items.push(self.maybe_quantify(atom)?);
                } else {
                    literal.push(ch);
                }
                continue;
            }

            if !literal.is_empty() {
                self.take_budget()?;
                items.push(Box::new(Terminal::new(std::mem::take(&mut literal))));
            }
            let atom = self.parse_atom()?;
            items.push(self.maybe_quantify(atom)?);
        }

        if !literal.is_empty() {
            self.take_budget()?;
            items.push(Box::new(Terminal::new(literal)));
        }

        match items.len() {
            0 => Ok(Box::new(Empty)),
            1 => Ok(items.pop().expect("single item")),
            _ => Ok(Box::new(Sequence::new(items))),
        }
    }

    fn parse_atom(&mut self) -> Result<Box<dyn Track>, String> {
        self.take_budget()?;
        match self.next().ok_or("unexpected end of regex")? {
            '.' => Ok(Box::new(NonTerminal::new("any char".into()))),
            '^' => Ok(Box::new(Comment::new("start".into()))),
            '$' => Ok(Box::new(Comment::new("end".into()))),
            '\\' => self.parse_escape(),
            '[' => self.parse_char_class(),
            '(' => self.parse_group(),
            other => Ok(Box::new(Terminal::new(other.to_string()))),
        }
    }

    fn parse_escape(&mut self) -> Result<Box<dyn Track>, String> {
        let escaped = self.next().ok_or("trailing backslash in regex")?;
        Ok(match escaped {
            'd' => Box::new(NonTerminal::new("digit".into())),
            'D' => Box::new(NonTerminal::new("non-digit".into())),
            'w' => Box::new(NonTerminal::new("word".into())),
            'W' => Box::new(NonTerminal::new("non-word".into())),
            's' => Box::new(NonTerminal::new("whitespace".into())),
            'S' => Box::new(NonTerminal::new("non-whitespace".into())),
            'b' => Box::new(Comment::new("word boundary".into())),
            'B' => Box::new(Comment::new("non-boundary".into())),
            'n' => Box::new(NonTerminal::new("LF (\\n)".into())),
            'r' => Box::new(NonTerminal::new("CR (\\r)".into())),
            't' => Box::new(NonTerminal::new("TAB (\\t)".into())),
            'p' | 'P' if self.peek() == Some('{') => {
                let negated = escaped == 'P';
                let name = self.read_braced()?;
                let prefix = if negated { "not " } else { "" };
                Box::new(NonTerminal::new(format!("{prefix}{name}")))
            }
            'x' => {
                let code = self.read_hex(2)?;
                Box::new(Terminal::new(format!("\\x{code}")))
            }
            'u' if self.peek() == Some('{') => {
                let code = self.read_braced()?;
                if !code.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("expected hexadecimal digit in regex \\u{...} escape".into());
                }
                Box::new(Terminal::new(format!("\\u{{{code}}}")))
            }
            'u' => {
                let code = self.read_hex(4)?;
                Box::new(Terminal::new(format!("\\u{code}")))
            }
            '1'..='9' => Box::new(NonTerminal::new(format!("backref #{escaped}"))),
            other => Box::new(Terminal::new(other.to_string())),
        })
    }

    fn read_braced(&mut self) -> Result<String, String> {
        if self.next() != Some('{') {
            return Err("expected '{' in regex escape".into());
        }
        let mut out = String::new();
        while let Some(ch) = self.next() {
            if ch == '}' {
                if out.is_empty() {
                    return Err("empty '{}' in regex escape".into());
                }
                return Ok(out);
            }
            out.push(ch);
        }
        Err("unclosed '{' in regex escape".into())
    }

    fn read_hex(&mut self, count: usize) -> Result<String, String> {
        let mut out = String::with_capacity(count);
        for _ in 0..count {
            let ch = self
                .next()
                .filter(char::is_ascii_hexdigit)
                .ok_or("expected hexadecimal digit in regex escape")?;
            out.push(ch);
        }
        Ok(out)
    }

    fn parse_char_class(&mut self) -> Result<Box<dyn Track>, String> {
        let mut negated = false;
        if self.peek() == Some('^') {
            negated = true;
            self.pos += 1;
        }
        let mut raw = String::new();
        let mut first = true;
        while let Some(ch) = self.next() {
            if ch == ']' && !first {
                let label = if negated {
                    format!("none of [{raw}]")
                } else {
                    format!("one of [{raw}]")
                };
                return Ok(Box::new(NonTerminal::new(label)));
            }
            first = false;
            if ch == '[' && matches!(self.peek(), Some(':' | '=' | '.')) {
                let delim = self.next().expect("checked peek");
                raw.push('[');
                raw.push(delim);
                let mut closed = false;
                while let Some(inner) = self.next() {
                    raw.push(inner);
                    if inner == delim && self.peek() == Some(']') {
                        raw.push(self.next().expect("checked peek"));
                        closed = true;
                        break;
                    }
                }
                if !closed {
                    return Err("unclosed POSIX bracket expression in regex character class".into());
                }
            } else if ch == '\\' {
                let escaped = self.next().ok_or("trailing backslash in character class")?;
                raw.push('\\');
                raw.push(escaped);
            } else {
                raw.push(ch);
            }
        }
        Err("unclosed '[' character class in regex".into())
    }

    fn parse_group(&mut self) -> Result<Box<dyn Track>, String> {
        self.depth += 1;
        if self.depth > MAX_NESTING_DEPTH {
            return Err("regex groups exceed 32 levels".into());
        }
        let label = self.read_group_prefix()?;
        let inner = self.parse_alternation()?;
        if self.next() != Some(')') {
            return Err("unclosed '(' group in regex".into());
        }
        self.depth -= 1;
        Ok(match label {
            Some(text) => Box::new(LabeledBox::new(inner, Comment::new(text))),
            None => inner,
        })
    }

    fn read_group_prefix(&mut self) -> Result<Option<String>, String> {
        if self.peek() != Some('?') {
            let id = self.next_group;
            self.next_group += 1;
            return Ok(Some(format!("group #{id}")));
        }
        self.pos += 1;
        match self.peek() {
            Some(':') => {
                self.pos += 1;
                Ok(None)
            }
            Some('=') => {
                self.pos += 1;
                Ok(Some("lookahead".into()))
            }
            Some('!') => {
                self.pos += 1;
                Ok(Some("negative lookahead".into()))
            }
            Some('P') => {
                self.pos += 1;
                if self.next() != Some('<') {
                    return Err("expected '<' after '(?P' in regex".into());
                }
                let name = self.read_until('>')?;
                self.next_group += 1;
                Ok(Some(format!("group: {name}")))
            }
            Some('<') => {
                self.pos += 1;
                match self.peek() {
                    Some('=') => {
                        self.pos += 1;
                        Ok(Some("lookbehind".into()))
                    }
                    Some('!') => {
                        self.pos += 1;
                        Ok(Some("negative lookbehind".into()))
                    }
                    _ => {
                        let name = self.read_until('>')?;
                        self.next_group += 1;
                        Ok(Some(format!("group: {name}")))
                    }
                }
            }
            _ => {
                let mut flags = String::new();
                while let Some(ch) = self.peek() {
                    if ch == ':' {
                        self.pos += 1;
                        return Ok(Some(format!("flags: {flags}")));
                    }
                    if ch == ')' {
                        if flags.is_empty() {
                            return Err("empty inline flags '(?)' in regex".into());
                        }
                        return Ok(Some(format!("inline flags: {flags}")));
                    }
                    if ch.is_ascii_alphanumeric() || ch == '-' {
                        flags.push(ch);
                        self.pos += 1;
                    } else {
                        return Err(format!("unsupported regex group prefix '(?{flags}{ch}'"));
                    }
                }
                Err("unclosed '(?' group in regex".into())
            }
        }
    }

    fn read_until(&mut self, delimiter: char) -> Result<String, String> {
        let mut out = String::new();
        while let Some(ch) = self.next() {
            if ch == delimiter {
                if out.is_empty() {
                    return Err("empty group name in regex".into());
                }
                return Ok(out);
            }
            out.push(ch);
        }
        Err("unclosed group name in regex".into())
    }

    fn maybe_quantify(&mut self, node: Box<dyn Track>) -> Result<Box<dyn Track>, String> {
        let Some(ch) = self.peek() else {
            return Ok(node);
        };
        let (min, max) = match ch {
            '?' => {
                self.pos += 1;
                (0u32, Some(1u32))
            }
            '*' => {
                self.pos += 1;
                (0u32, None)
            }
            '+' => {
                self.pos += 1;
                (1u32, None)
            }
            '{' => self.parse_brace_quantifier()?,
            _ => return Ok(node),
        };
        let lazy = if self.peek() == Some('?') {
            self.pos += 1;
            " (lazy)"
        } else {
            ""
        };
        if matches!(self.peek(), Some('?' | '*' | '+' | '{')) {
            return Err("multiple quantifiers on a single regex atom".into());
        }
        self.take_budget()?;
        let repeated: Box<dyn Track> = match (min, max) {
            (0, Some(0)) => return Ok(Box::new(Empty)),
            (1, Some(1)) => return Ok(node),
            (0, Some(1)) if lazy.is_empty() => return Ok(Box::new(Optional::new(node))),
            (0, Some(1)) => {
                return Ok(Box::new(LabeledBox::new(
                    Optional::new(node),
                    Comment::new("lazy".into()),
                )));
            }
            (0, None) => Box::new(railroad::Repeat::new(
                node,
                Comment::new(format!("0 or more{lazy}")),
            )),
            (1, None) => Box::new(railroad::Repeat::new(
                node,
                Comment::new(format!("1 or more{lazy}")),
            )),
            (n, Some(m)) if n == m => Box::new(railroad::Repeat::new(
                node,
                Comment::new(format!("exactly {n}{lazy}")),
            )),
            (n, Some(m)) => Box::new(railroad::Repeat::new(
                node,
                Comment::new(format!("{n}–{m}{lazy}")),
            )),
            (n, None) => Box::new(railroad::Repeat::new(
                node,
                Comment::new(format!("at least {n}{lazy}")),
            )),
        };
        Ok(if min == 0 {
            Box::new(Optional::new(repeated))
        } else {
            repeated
        })
    }

    fn parse_brace_quantifier(&mut self) -> Result<(u32, Option<u32>), String> {
        let parse_count = |s: &str, msg: &str| {
            (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse::<u32>().ok())
                .flatten()
                .ok_or_else(|| msg.to_owned())
        };
        self.pos += 1; // '{'
        let mut raw = String::new();
        while let Some(ch) = self.next() {
            if ch == '}' {
                let (min, max) = match raw.split_once(',') {
                    Some((lo, "")) => {
                        let min = parse_count(lo, "invalid regex quantifier count")?;
                        (min, None)
                    }
                    Some((lo, hi)) => {
                        let min = parse_count(lo, "invalid regex quantifier lower bound")?;
                        let max = parse_count(hi, "invalid regex quantifier upper bound")?;
                        if max < min {
                            return Err("regex quantifier bounds are reversed".into());
                        }
                        (min, Some(max))
                    }
                    None => {
                        let exact = parse_count(&raw, "invalid regex quantifier count")?;
                        (exact, Some(exact))
                    }
                };
                return Ok((min, max));
            }
            raw.push(ch);
        }
        Err("unclosed '{' quantifier in regex".into())
    }
}

fn is_plain_literal(ch: char) -> bool {
    !matches!(
        ch,
        '.' | '^' | '$' | '\\' | '[' | '(' | ')' | '|' | '?' | '*' | '+' | '{'
    )
}

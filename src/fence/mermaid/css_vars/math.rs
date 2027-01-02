// SPDX-License-Identifier: MIT OR Apache-2.0

//! Bounded CSS `calc()`/`clamp()`/`min()`/`max()` evaluator and top-level token scanners.

use super::*;

pub(super) fn eval_math_expr(expr: &str, env: &[(&str, f64)], depth: usize) -> Option<f64> {
    if depth >= MAX_EXPR_DEPTH {
        return None;
    }
    let s = expr.trim();
    if let Some(inner) = strip_func_ci(s, "calc") {
        return eval_math_expr(inner, env, depth + 1);
    }
    if let Some(inner) = strip_func_ci(s, "clamp") {
        let parts = split_top_level_delim(inner, ',');
        if parts.len() != 3 {
            return None;
        }
        let lo = eval_math_expr(parts[0], env, depth + 1)?;
        let v = eval_math_expr(parts[1], env, depth + 1)?;
        let hi = eval_math_expr(parts[2], env, depth + 1)?;
        return Some(v.clamp(lo, hi));
    }
    if let Some(inner) = strip_func_ci(s, "min") {
        let parts = split_top_level_delim(inner, ',');
        let mut acc = f64::INFINITY;
        for p in parts {
            acc = acc.min(eval_math_expr(p, env, depth + 1)?);
        }
        return acc.is_finite().then_some(acc);
    }
    if let Some(inner) = strip_func_ci(s, "max") {
        let parts = split_top_level_delim(inner, ',');
        let mut acc = f64::NEG_INFINITY;
        for p in parts {
            acc = acc.max(eval_math_expr(p, env, depth + 1)?);
        }
        return acc.is_finite().then_some(acc);
    }
    let mut parser = MathParser {
        input: s,
        pos: 0,
        env,
        depth,
    };
    let val = parser.parse_add()?;
    parser.skip_ws();
    if parser.pos == parser.input.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

pub(super) struct MathParser<'a> {
    input: &'a str,
    pos: usize,
    env: &'a [(&'a str, f64)],
    depth: usize,
}

impl<'a> MathParser<'a> {
    fn skip_ws(&mut self) {
        while let Some(b) = self.input.as_bytes().get(self.pos) {
            if b.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.input.as_bytes().get(self.pos).copied()
    }

    fn parse_add(&mut self) -> Option<f64> {
        let mut left = self.parse_mul()?;
        loop {
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    left += self.parse_mul()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    left -= self.parse_mul()?;
                }
                _ => return Some(left),
            }
        }
    }

    fn parse_mul(&mut self) -> Option<f64> {
        let mut left = self.parse_unary()?;
        loop {
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    left *= self.parse_unary()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let right = self.parse_unary()?;
                    if right == 0.0 {
                        return None;
                    }
                    left /= right;
                }
                _ => return Some(left),
            }
        }
    }

    fn parse_unary(&mut self) -> Option<f64> {
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.pos += 1;
                Some(-self.parse_unary()?)
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Option<f64> {
        if self.depth >= MAX_EXPR_DEPTH {
            return None;
        }
        self.skip_ws();
        let bytes = self.input.as_bytes();
        let ch = *bytes.get(self.pos)?;
        if ch == b'(' {
            self.pos += 1;
            self.depth += 1;
            let val = self.parse_add()?;
            self.depth -= 1;
            if self.peek() != Some(b')') {
                return None;
            }
            self.pos += 1;
            return Some(val);
        }
        if ch.is_ascii_alphabetic() {
            let start = self.pos;
            while self.pos < bytes.len()
                && (bytes[self.pos].is_ascii_alphanumeric() || bytes[self.pos] == b'_')
            {
                self.pos += 1;
            }
            let ident = &self.input[start..self.pos];
            if bytes.get(self.pos) == Some(&b'(') {
                let arg_start = self.pos + 1;
                let close_rel = find_matching_paren(&self.input[arg_start..])?;
                let call = &self.input[start..arg_start + close_rel + 1];
                self.pos = arg_start + close_rel + 1;
                return eval_math_expr(call, self.env, self.depth + 1);
            }
            return self
                .env
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(ident))
                .map(|(_, v)| *v);
        }
        // Parse number (including scientific notation like 1e9, optional `deg` or `%` suffix).
        let start = self.pos;
        while self.pos < bytes.len()
            && (bytes[self.pos].is_ascii_digit() || bytes[self.pos] == b'.')
        {
            self.pos += 1;
        }
        if self.pos < bytes.len() && matches!(bytes[self.pos], b'e' | b'E') {
            self.pos += 1;
            if self.pos < bytes.len() && matches!(bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            while self.pos < bytes.len() && bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.pos == start {
            return None;
        }
        let num: f64 = self.input[start..self.pos].parse().ok()?;
        // Consume optional unit suffix (`%`, `deg`).
        if self.input[self.pos..].starts_with('%') {
            self.pos += 1;
        } else if self.input[self.pos..].len() >= 3
            && self.input[self.pos..self.pos + 3].eq_ignore_ascii_case("deg")
        {
            self.pos += 3;
        }
        Some(num)
    }
}

pub(super) fn parse_percent(tok: &str) -> Option<f64> {
    let p = tok.trim().strip_suffix('%')?;
    let v: f64 = p.trim().parse().ok()?;
    (v.is_finite() && (0.0..=100.0).contains(&v)).then_some(v / 100.0)
}

pub(super) fn strip_func_ci<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let rest = strip_prefix_ci(s, name)?;
    let rest = rest.strip_prefix('(')?;
    let close = find_matching_paren(rest)?;
    (close + 1 == rest.len()).then_some(&rest[..close])
}

pub(super) fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    crate::util::strip_prefix_ci(s, prefix)
}

pub(super) fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    (0..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

pub(super) fn find_matching_paren(s: &str) -> Option<usize> {
    let mut depth = 1usize;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => {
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

pub(super) fn split_first_top_level_comma(s: &str) -> (&str, Option<&str>) {
    let mut depth = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => return (&s[..idx], Some(&s[idx + 1..])),
            _ => {}
        }
    }
    (s, None)
}

pub(super) fn split_top_level_delim(s: &str, delim: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut start = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if matches!(b, b'"' | b'\'') => quote = Some(b),
            None if b == b'(' => depth += 1,
            None if b == b')' => depth = depth.saturating_sub(1),
            None if depth == 0 && b as char == delim => {
                out.push(&s[start..idx]);
                start = idx + 1;
            }
            None => {}
        }
    }
    out.push(&s[start..]);
    out
}

pub(super) fn split_top_level_slash(s: &str) -> (&str, Option<&str>) {
    let mut depth = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b'/' if depth == 0 => return (&s[..idx], Some(&s[idx + 1..])),
            _ => {}
        }
    }
    (s, None)
}

pub(super) fn split_first_top_level_token(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    let mut depth = 0usize;
    for (idx, b) in s.bytes().enumerate() {
        match b {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            _ if depth == 0 && b.is_ascii_whitespace() => return Some((&s[..idx], &s[idx..])),
            _ => {}
        }
    }
    Some((s, ""))
}

pub(super) fn split_top_level_ws(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s.trim();
    while !rest.is_empty() {
        if let Some((tok, tail)) = split_first_top_level_token(rest) {
            out.push(tok);
            rest = tail.trim_start();
        } else {
            break;
        }
    }
    out
}

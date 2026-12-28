// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{cmp::Ordering, collections::BTreeSet};

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum FeelValue {
    Number(f64),
    Bool(bool),
    Str(String),
    Null,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CmpOp {
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum UnaryTest {
    Any,
    Not(Box<UnaryTest>),
    Or(Vec<UnaryTest>),
    Cmp(CmpOp, FeelValue),
    Interval {
        low: f64,
        low_inc: bool,
        high: f64,
        high_inc: bool,
    },
    Eq(FeelValue),
}

fn norm_num(n: f64) -> f64 {
    if n == 0.0 { 0.0 } else { n }
}

pub(super) fn unquote(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    if bytes.len() < 2 {
        return None;
    }
    let quote = bytes[0];
    if (quote != b'"' && quote != b'\'') || bytes[bytes.len() - 1] != quote {
        return None;
    }
    let inner = &raw[1..raw.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

pub(super) fn parse_feel_value(raw: &str) -> FeelValue {
    let trimmed = raw.trim();
    if trimmed == "null" {
        return FeelValue::Null;
    }
    if trimmed == "true" {
        return FeelValue::Bool(true);
    }
    if trimmed == "false" {
        return FeelValue::Bool(false);
    }
    if let Some(unquoted) = unquote(trimmed) {
        return FeelValue::Str(unquoted);
    }
    if let Ok(n) = trimmed.parse::<f64>()
        && n.is_finite()
    {
        return FeelValue::Number(norm_num(n));
    }
    FeelValue::Str(trimmed.to_owned())
}

pub(super) fn json_to_feel_value(val: &Value) -> FeelValue {
    match val {
        Value::Null => FeelValue::Null,
        Value::Bool(b) => FeelValue::Bool(*b),
        Value::Number(n) => n
            .as_f64()
            .filter(|x| x.is_finite())
            .map(|x| FeelValue::Number(norm_num(x)))
            .unwrap_or(FeelValue::Null),
        Value::String(s) => {
            if let Some(unquoted) = unquote(s.trim()) {
                FeelValue::Str(unquoted)
            } else {
                FeelValue::Str(s.clone())
            }
        }
        other => FeelValue::Str(other.to_string()),
    }
}

pub(super) fn feel_values_equal(a: &FeelValue, b: &FeelValue) -> bool {
    match (a, b) {
        (FeelValue::Null, FeelValue::Null) => true,
        (FeelValue::Bool(x), FeelValue::Bool(y)) => x == y,
        (FeelValue::Number(x), FeelValue::Number(y)) => {
            (x - y).abs() <= 1e-12 * x.abs().max(y.abs()).max(1.0)
        }
        (FeelValue::Str(x), FeelValue::Str(y)) => x == y,
        _ => false,
    }
}

fn split_top_level_commas(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let bytes = input.as_bytes();
    let mut start = 0usize;
    let mut depth_paren = 0usize;
    let mut depth_bracket = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;

    for (idx, &b) in bytes.iter().enumerate() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => depth_paren += 1,
            b')' => depth_paren = depth_paren.saturating_sub(1),
            b'[' => depth_bracket += 1,
            b']' => depth_bracket = depth_bracket.saturating_sub(1),
            b',' if depth_paren == 0 && depth_bracket == 0 => {
                parts.push(&input[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&input[start..]);
    parts
}

fn strip_balanced_not(input: &str) -> Option<&str> {
    let trimmed = input.trim();
    let prefix = trimmed.get(..3)?;
    if !prefix.eq_ignore_ascii_case("not") {
        return None;
    }
    let after_not = trimmed[3..].trim_start();
    if !after_not.starts_with('(') {
        return None;
    }
    let bytes = after_not.as_bytes();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (idx, &b) in bytes.iter().enumerate() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if idx + 1 == bytes.len() {
                        return Some(&after_not[1..idx]);
                    }
                    return None;
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_interval(term: &str) -> Option<UnaryTest> {
    let bytes = term.as_bytes();
    if bytes.len() < 5 {
        return None;
    }
    let low_inc = match bytes[0] {
        b'[' => true,
        b'(' | b']' => false,
        _ => return None,
    };
    let high_inc = match bytes[bytes.len() - 1] {
        b']' => true,
        b')' | b'[' => false,
        _ => return None,
    };
    let inner = term[1..term.len() - 1].trim();
    let (low_raw, high_raw) = inner.split_once("..")?;
    let low = low_raw.trim().parse::<f64>().ok()?;
    let high = high_raw.trim().parse::<f64>().ok()?;
    if !low.is_finite() || !high.is_finite() {
        return None;
    }
    Some(UnaryTest::Interval {
        low: norm_num(low),
        low_inc,
        high: norm_num(high),
        high_inc,
    })
}

const MAX_FEEL_DEPTH: usize = 32;

pub(super) fn parse_unary_test(raw: &str) -> UnaryTest {
    parse_unary_test_depth(raw, 0)
}

fn parse_unary_test_depth(raw: &str, depth: usize) -> UnaryTest {
    if depth >= MAX_FEEL_DEPTH {
        return UnaryTest::Any;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "-" || trimmed == "*" {
        return UnaryTest::Any;
    }
    let parts = split_top_level_commas(trimmed);
    if parts.len() > 1 {
        let mut items = Vec::with_capacity(parts.len());
        for part in parts {
            let parsed = parse_unary_test_depth(part, depth + 1);
            if matches!(parsed, UnaryTest::Any) && part.trim().is_empty() {
                continue;
            }
            match parsed {
                UnaryTest::Or(nested) => items.extend(nested),
                other => items.push(other),
            }
        }
        return match items.len() {
            0 => UnaryTest::Any,
            1 => items.pop().unwrap_or(UnaryTest::Any),
            _ => UnaryTest::Or(items),
        };
    }

    if let Some(inner) = strip_balanced_not(trimmed) {
        return UnaryTest::Not(Box::new(parse_unary_test_depth(inner, depth + 1)));
    }
    if let Some(interval) = parse_interval(trimmed) {
        return interval;
    }
    for (op_str, op) in [
        ("<=", Some(CmpOp::Le)),
        (">=", Some(CmpOp::Ge)),
        ("<", Some(CmpOp::Lt)),
        (">", Some(CmpOp::Gt)),
    ] {
        if let Some(rhs) = trimmed.strip_prefix(op_str)
            && let Some(op) = op
        {
            return UnaryTest::Cmp(op, parse_feel_value(rhs));
        }
    }
    if let Some(rhs) = trimmed.strip_prefix("!=") {
        return UnaryTest::Not(Box::new(UnaryTest::Eq(parse_feel_value(rhs))));
    }
    if let Some(rhs) = trimmed
        .strip_prefix("==")
        .or_else(|| trimmed.strip_prefix('='))
    {
        return UnaryTest::Eq(parse_feel_value(rhs));
    }
    UnaryTest::Eq(parse_feel_value(trimmed))
}

pub(super) fn eval_unary_test(test: &UnaryTest, val: &FeelValue) -> bool {
    eval_unary_test_depth(test, val, 0)
}

fn eval_unary_test_depth(test: &UnaryTest, val: &FeelValue, depth: usize) -> bool {
    if depth >= MAX_FEEL_DEPTH {
        return false;
    }
    match test {
        UnaryTest::Any => true,
        UnaryTest::Not(inner) => !eval_unary_test_depth(inner, val, depth + 1),
        UnaryTest::Or(items) => items
            .iter()
            .any(|t| eval_unary_test_depth(t, val, depth + 1)),
        UnaryTest::Eq(target) => feel_values_equal(target, val),
        UnaryTest::Cmp(op, target) => match (val, target) {
            (FeelValue::Number(v), FeelValue::Number(t)) => match op {
                CmpOp::Lt => v < t,
                CmpOp::Le => v <= t,
                CmpOp::Gt => v > t,
                CmpOp::Ge => v >= t,
            },
            (FeelValue::Str(v), FeelValue::Str(t)) => match op {
                CmpOp::Lt => v < t,
                CmpOp::Le => v <= t,
                CmpOp::Gt => v > t,
                CmpOp::Ge => v >= t,
            },
            _ => false,
        },
        UnaryTest::Interval {
            low,
            low_inc,
            high,
            high_inc,
        } => match val {
            FeelValue::Number(v) => {
                let low_ok = if *low_inc { v >= low } else { v > low };
                let high_ok = if *high_inc { v <= high } else { v < high };
                low_ok && high_ok
            }
            _ => false,
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum LowerBound {
    NegInf,
    Closed(f64),
    Open(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum UpperBound {
    Open(f64),
    Closed(f64),
    PosInf,
}

impl LowerBound {
    fn cmp_bounds(self, other: Self) -> Ordering {
        match (self, other) {
            (Self::NegInf, Self::NegInf) => Ordering::Equal,
            (Self::NegInf, _) => Ordering::Less,
            (_, Self::NegInf) => Ordering::Greater,
            (Self::Closed(a), Self::Closed(b)) | (Self::Open(a), Self::Open(b)) => a.total_cmp(&b),
            (Self::Closed(a), Self::Open(b)) => match a.total_cmp(&b) {
                Ordering::Equal => Ordering::Less,
                ord => ord,
            },
            (Self::Open(a), Self::Closed(b)) => match a.total_cmp(&b) {
                Ordering::Equal => Ordering::Greater,
                ord => ord,
            },
        }
    }

    fn max(self, other: Self) -> Self {
        if self.cmp_bounds(other) == Ordering::Greater {
            self
        } else {
            other
        }
    }
}

impl UpperBound {
    fn cmp_bounds(self, other: Self) -> Ordering {
        match (self, other) {
            (Self::PosInf, Self::PosInf) => Ordering::Equal,
            (Self::PosInf, _) => Ordering::Greater,
            (_, Self::PosInf) => Ordering::Less,
            (Self::Open(a), Self::Open(b)) | (Self::Closed(a), Self::Closed(b)) => a.total_cmp(&b),
            (Self::Open(a), Self::Closed(b)) => match a.total_cmp(&b) {
                Ordering::Equal => Ordering::Less,
                ord => ord,
            },
            (Self::Closed(a), Self::Open(b)) => match a.total_cmp(&b) {
                Ordering::Equal => Ordering::Greater,
                ord => ord,
            },
        }
    }

    fn max(self, other: Self) -> Self {
        if self.cmp_bounds(other) == Ordering::Greater {
            self
        } else {
            other
        }
    }

    fn min(self, other: Self) -> Self {
        if self.cmp_bounds(other) == Ordering::Less {
            self
        } else {
            other
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct NumInterval {
    low: LowerBound,
    high: UpperBound,
}

impl NumInterval {
    fn is_non_empty(low: LowerBound, high: UpperBound) -> bool {
        match (low, high) {
            (LowerBound::NegInf, _) | (_, UpperBound::PosInf) => true,
            (LowerBound::Closed(a), UpperBound::Closed(b)) => a <= b,
            (LowerBound::Closed(a), UpperBound::Open(b))
            | (LowerBound::Open(a), UpperBound::Closed(b))
            | (LowerBound::Open(a), UpperBound::Open(b)) => a < b,
        }
    }

    fn touch_or_overlap(high: UpperBound, low: LowerBound) -> bool {
        match (high, low) {
            (UpperBound::PosInf, _) | (_, LowerBound::NegInf) => true,
            (UpperBound::Closed(a), LowerBound::Closed(b))
            | (UpperBound::Closed(a), LowerBound::Open(b))
            | (UpperBound::Open(a), LowerBound::Closed(b)) => a >= b,
            (UpperBound::Open(a), LowerBound::Open(b)) => a > b,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct NumSet {
    pub(super) intervals: Vec<NumInterval>,
}

impl NumSet {
    pub(super) fn empty() -> Self {
        Self {
            intervals: Vec::new(),
        }
    }

    pub(super) fn all() -> Self {
        Self {
            intervals: vec![NumInterval {
                low: LowerBound::NegInf,
                high: UpperBound::PosInf,
            }],
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.intervals.is_empty()
    }

    fn is_all(&self) -> bool {
        self.intervals.len() == 1
            && self.intervals[0].low == LowerBound::NegInf
            && self.intervals[0].high == UpperBound::PosInf
    }

    fn from_normalized(mut items: Vec<NumInterval>) -> Self {
        items.retain(|iv| NumInterval::is_non_empty(iv.low, iv.high));
        items.sort_by(|a, b| a.low.cmp_bounds(b.low));
        let mut merged: Vec<NumInterval> = Vec::with_capacity(items.len());
        for iv in items {
            if let Some(last) = merged.last_mut()
                && NumInterval::touch_or_overlap(last.high, iv.low)
            {
                last.high = last.high.max(iv.high);
            } else {
                merged.push(iv);
            }
        }
        Self { intervals: merged }
    }

    pub(super) fn union(&self, other: &Self) -> Self {
        let mut combined = self.intervals.clone();
        combined.extend_from_slice(&other.intervals);
        Self::from_normalized(combined)
    }

    pub(super) fn intersect(&self, other: &Self) -> Self {
        let mut out = Vec::new();
        for a in &self.intervals {
            for b in &other.intervals {
                let low = a.low.max(b.low);
                let high = a.high.min(b.high);
                if NumInterval::is_non_empty(low, high) {
                    out.push(NumInterval { low, high });
                }
            }
        }
        Self::from_normalized(out)
    }

    pub(super) fn complement(&self) -> Self {
        let mut out = Vec::new();
        let mut cursor = LowerBound::NegInf;
        for iv in &self.intervals {
            let gap_high = match iv.low {
                LowerBound::NegInf => None,
                LowerBound::Closed(x) => Some(UpperBound::Open(x)),
                LowerBound::Open(x) => Some(UpperBound::Closed(x)),
            };
            if let Some(gh) = gap_high
                && NumInterval::is_non_empty(cursor, gh)
            {
                out.push(NumInterval {
                    low: cursor,
                    high: gh,
                });
            }
            match iv.high {
                UpperBound::PosInf => return Self::from_normalized(out),
                UpperBound::Closed(x) => cursor = LowerBound::Open(x),
                UpperBound::Open(x) => cursor = LowerBound::Closed(x),
            }
        }
        out.push(NumInterval {
            low: cursor,
            high: UpperBound::PosInf,
        });
        Self::from_normalized(out)
    }

    pub(super) fn difference(&self, other: &Self) -> Self {
        self.intersect(&other.complement())
    }

    pub(super) fn interior_gaps(&self) -> Vec<String> {
        let mut gaps = Vec::new();
        for pair in self.intervals.windows(2) {
            let left_high = pair[0].high;
            let right_low = pair[1].low;
            let gap_low = match left_high {
                UpperBound::Closed(x) => LowerBound::Open(x),
                UpperBound::Open(x) => LowerBound::Closed(x),
                UpperBound::PosInf => continue,
            };
            let gap_high = match right_low {
                LowerBound::Closed(x) => UpperBound::Open(x),
                LowerBound::Open(x) => UpperBound::Closed(x),
                LowerBound::NegInf => continue,
            };
            if NumInterval::is_non_empty(gap_low, gap_high) {
                gaps.push(format_gap(gap_low, gap_high));
            }
        }
        gaps
    }
}

fn format_gap(low: LowerBound, high: UpperBound) -> String {
    match (low, high) {
        (LowerBound::Closed(a), UpperBound::Closed(b)) if (a - b).abs() <= 1e-12 => {
            format!("= {}", trim_float(a))
        }
        _ => {
            let (lbr, lval) = match low {
                LowerBound::NegInf => ("(", "-inf".to_owned()),
                LowerBound::Closed(x) => ("[", trim_float(x)),
                LowerBound::Open(x) => ("(", trim_float(x)),
            };
            let (rval, rbr) = match high {
                UpperBound::PosInf => ("+inf".to_owned(), ")"),
                UpperBound::Closed(x) => (trim_float(x), "]"),
                UpperBound::Open(x) => (trim_float(x), ")"),
            };
            format!("{lbr}{lval}..{rval}{rbr}")
        }
    }
}

fn trim_float(v: f64) -> String {
    let v = norm_num(v);
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum StrSet {
    Exact(BTreeSet<String>),
    AllExcept(BTreeSet<String>),
}

impl StrSet {
    fn empty() -> Self {
        Self::Exact(BTreeSet::new())
    }

    fn all() -> Self {
        Self::AllExcept(BTreeSet::new())
    }

    fn is_empty(&self) -> bool {
        matches!(self, Self::Exact(s) if s.is_empty())
    }

    fn union(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Exact(a), Self::Exact(b)) => Self::Exact(a.union(b).cloned().collect()),
            (Self::AllExcept(a), Self::AllExcept(b)) => {
                Self::AllExcept(a.intersection(b).cloned().collect())
            }
            (Self::AllExcept(exc), Self::Exact(inc)) | (Self::Exact(inc), Self::AllExcept(exc)) => {
                Self::AllExcept(exc.difference(inc).cloned().collect())
            }
        }
    }

    fn intersect(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Exact(a), Self::Exact(b)) => Self::Exact(a.intersection(b).cloned().collect()),
            (Self::AllExcept(a), Self::AllExcept(b)) => {
                Self::AllExcept(a.union(b).cloned().collect())
            }
            (Self::AllExcept(exc), Self::Exact(inc)) | (Self::Exact(inc), Self::AllExcept(exc)) => {
                Self::Exact(inc.difference(exc).cloned().collect())
            }
        }
    }

    fn complement(&self) -> Self {
        match self {
            Self::Exact(s) => Self::AllExcept(s.clone()),
            Self::AllExcept(s) => Self::Exact(s.clone()),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Domain {
    pub(super) nums: NumSet,
    bools: u8,
    strs: StrSet,
    nulls: bool,
    pub(super) has_non_numeric: bool,
}

impl Domain {
    pub(super) fn from_test(test: &UnaryTest) -> Self {
        match test {
            UnaryTest::Any => Self {
                nums: NumSet::all(),
                bools: 0b11,
                strs: StrSet::all(),
                nulls: true,
                has_non_numeric: true,
            },
            UnaryTest::Not(inner) => {
                let d = Self::from_test(inner);
                Self {
                    nums: d.nums.complement(),
                    bools: 0b11 ^ d.bools,
                    strs: d.strs.complement(),
                    nulls: !d.nulls,
                    has_non_numeric: true,
                }
            }
            UnaryTest::Or(items) => {
                let mut acc = Self {
                    nums: NumSet::empty(),
                    bools: 0,
                    strs: StrSet::empty(),
                    nulls: false,
                    has_non_numeric: false,
                };
                for item in items {
                    let next = Self::from_test(item);
                    acc.nums = acc.nums.union(&next.nums);
                    acc.bools |= next.bools;
                    acc.strs = acc.strs.union(&next.strs);
                    acc.nulls |= next.nulls;
                    acc.has_non_numeric |= next.has_non_numeric;
                }
                acc
            }
            UnaryTest::Eq(FeelValue::Number(x)) => Self {
                nums: NumSet::from_normalized(vec![NumInterval {
                    low: LowerBound::Closed(*x),
                    high: UpperBound::Closed(*x),
                }]),
                bools: 0,
                strs: StrSet::empty(),
                nulls: false,
                has_non_numeric: false,
            },
            UnaryTest::Eq(FeelValue::Bool(b)) => Self {
                nums: NumSet::empty(),
                bools: if *b { 0b10 } else { 0b01 },
                strs: StrSet::empty(),
                nulls: false,
                has_non_numeric: true,
            },
            UnaryTest::Eq(FeelValue::Str(s)) => {
                let mut set = BTreeSet::new();
                set.insert(s.clone());
                Self {
                    nums: NumSet::empty(),
                    bools: 0,
                    strs: StrSet::Exact(set),
                    nulls: false,
                    has_non_numeric: true,
                }
            }
            UnaryTest::Eq(FeelValue::Null) => Self {
                nums: NumSet::empty(),
                bools: 0,
                strs: StrSet::empty(),
                nulls: true,
                has_non_numeric: true,
            },
            UnaryTest::Cmp(op, FeelValue::Number(x)) => {
                let iv = match op {
                    CmpOp::Lt => NumInterval {
                        low: LowerBound::NegInf,
                        high: UpperBound::Open(*x),
                    },
                    CmpOp::Le => NumInterval {
                        low: LowerBound::NegInf,
                        high: UpperBound::Closed(*x),
                    },
                    CmpOp::Gt => NumInterval {
                        low: LowerBound::Open(*x),
                        high: UpperBound::PosInf,
                    },
                    CmpOp::Ge => NumInterval {
                        low: LowerBound::Closed(*x),
                        high: UpperBound::PosInf,
                    },
                };
                Self {
                    nums: NumSet::from_normalized(vec![iv]),
                    bools: 0,
                    strs: StrSet::empty(),
                    nulls: false,
                    has_non_numeric: false,
                }
            }
            UnaryTest::Cmp(_, _) => Self {
                nums: NumSet::empty(),
                bools: 0,
                strs: StrSet::all(),
                nulls: false,
                has_non_numeric: true,
            },
            UnaryTest::Interval {
                low,
                low_inc,
                high,
                high_inc,
            } => Self {
                nums: NumSet::from_normalized(vec![NumInterval {
                    low: if *low_inc {
                        LowerBound::Closed(*low)
                    } else {
                        LowerBound::Open(*low)
                    },
                    high: if *high_inc {
                        UpperBound::Closed(*high)
                    } else {
                        UpperBound::Open(*high)
                    },
                }]),
                bools: 0,
                strs: StrSet::empty(),
                nulls: false,
                has_non_numeric: false,
            },
        }
    }

    pub(super) fn is_purely_numeric(&self) -> bool {
        !self.nums.is_empty() && !self.nums.is_all() && !self.has_non_numeric
    }

    pub(super) fn overlaps(&self, other: &Self) -> bool {
        !self.nums.intersect(&other.nums).is_empty()
            || (self.bools & other.bools) != 0
            || !self.strs.intersect(&other.strs).is_empty()
            || (self.nulls && other.nulls)
    }

    /// True if every value matched by `other` is also matched by `self`.
    pub(super) fn subsumes(&self, other: &Self) -> bool {
        other.nums.difference(&self.nums).is_empty()
            && (other.bools & !self.bools) == 0
            && other.strs.intersect(&self.strs.complement()).is_empty()
            && (!other.nulls || self.nulls)
    }

    pub(super) fn equivalent(&self, other: &Self) -> bool {
        self.subsumes(other) && other.subsumes(self)
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! CSS Counter Styles Level 3 (`@counter-style`) parser, registry, and formatter.

use std::collections::BTreeMap;

use cssparser::{Parser, ParserInput, Token};

use crate::css::CounterStyleRule;

/// Counter generation algorithm declared by the `system` descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CounterSystem {
    /// Cycles repeatedly through `symbols`.
    Cyclic,
    /// Uses `symbols` sequentially starting at the given first value.
    Fixed(i32),
    /// Cycles through `symbols` while repeating each symbol on subsequent passes.
    Symbolic,
    /// Bijective base-N encoding using `symbols` as digits.
    Alphabetic,
    /// Positional base-N encoding using `symbols` as digits (`0..N-1`).
    Numeric,
    /// Greedy descending sum using `additive-symbols`.
    Additive,
    /// Inherits descriptors from another counter style by name.
    Extends(String),
}

/// Parsed definition of a single `@counter-style` rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterStyleDef {
    /// Counter generation system.
    pub system: CounterSystem,
    /// Ordered symbol list (`symbols` descriptor).
    pub symbols: Vec<String>,
    /// Weighted symbol pairs sorted descending by weight (`additive-symbols` descriptor).
    pub additive_symbols: Vec<(i32, String)>,
    /// Negative sign `(prefix, suffix)` (`negative` descriptor).
    pub negative: (String, String),
    /// Marker prefix prepended in `list-style-type` (`prefix` descriptor).
    pub prefix: String,
    /// Marker suffix appended in `list-style-type` (`suffix` descriptor).
    pub suffix: String,
    /// Optional minimum width padding `(min_len, pad_symbol)` (`pad` descriptor).
    pub pad: Option<(usize, String)>,
    /// Optional inclusive value ranges (`None` bound represents `infinite`).
    pub range: Option<Vec<(Option<i32>, Option<i32>)>>,
    /// Fallback style name when `value` is out of range or unrepresentable.
    pub fallback: String,
}

impl Default for CounterStyleDef {
    fn default() -> Self {
        Self {
            system: CounterSystem::Symbolic,
            symbols: Vec::new(),
            additive_symbols: Vec::new(),
            negative: ("-".to_owned(), String::new()),
            prefix: String::new(),
            suffix: ". ".to_owned(),
            pad: None,
            range: None,
            fallback: "decimal".to_owned(),
        }
    }
}

/// Registry of author-defined `@counter-style` rules combined with CSS built-in styles.
#[derive(Debug, Clone, Default)]
pub struct CounterStyleRegistry {
    styles: BTreeMap<String, CounterStyleDef>,
}

const MAX_DEPTH: usize = 8;

const HIRAGANA: &[&str] = &[
    "あ", "い", "う", "え", "お", "か", "き", "く", "け", "こ", "さ", "し", "す", "せ", "そ", "た",
    "ち", "つ", "て", "と", "な", "に", "ぬ", "ね", "の", "は", "ひ", "ふ", "へ", "ほ", "ま", "み",
    "む", "め", "も", "や", "ゆ", "よ", "ら", "り", "る", "れ", "ろ", "わ", "ゐ", "ゑ", "を", "ん",
];

const KATAKANA: &[&str] = &[
    "ア", "イ", "ウ", "エ", "オ", "カ", "キ", "ク", "ケ", "コ", "サ", "シ", "ス", "セ", "ソ", "タ",
    "チ", "ツ", "テ", "ト", "ナ", "ニ", "ヌ", "ネ", "ノ", "ハ", "ヒ", "フ", "ヘ", "ホ", "マ", "ミ",
    "ム", "メ", "モ", "ヤ", "ユ", "ヨ", "ラ", "リ", "ル", "レ", "ロ", "ワ", "ヰ", "ヱ", "ヲ", "ン",
];

const HIRAGANA_IROHA: &[&str] = &[
    "い", "ろ", "は", "に", "ほ", "へ", "と", "ち", "り", "ぬ", "る", "を", "わ", "か", "よ", "た",
    "れ", "そ", "つ", "ね", "な", "ら", "む", "う", "ゐ", "の", "お", "く", "や", "ま", "け", "ふ",
    "こ", "え", "て", "あ", "さ", "き", "ゆ", "め", "み", "し", "ゑ", "ひ", "も", "せ", "す",
];

const KATAKANA_IROHA: &[&str] = &[
    "イ", "ロ", "ハ", "ニ", "ホ", "ヘ", "ト", "チ", "リ", "ヌ", "ル", "ヲ", "ワ", "カ", "ヨ", "タ",
    "レ", "ソ", "ツ", "ネ", "ナ", "ラ", "ム", "ウ", "ヰ", "ノ", "オ", "ク", "ヤ", "マ", "ケ", "フ",
    "コ", "エ", "テ", "ア", "サ", "キ", "ユ", "メ", "ミ", "シ", "ヱ", "ヒ", "モ", "セ", "ス",
];

impl CounterStyleRegistry {
    /// Build a registry from parsed stylesheet [`CounterStyleRule`] entries.
    ///
    /// Later rules with the same ASCII-lowercased name override earlier ones.
    pub fn from_rules(rules: &[CounterStyleRule]) -> Self {
        let mut styles = BTreeMap::new();
        for rule in rules {
            let name = rule.name.trim().to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            let mut def = CounterStyleDef::default();
            let mut saw_system = false;
            for decl in &rule.declarations {
                match decl.name.as_str() {
                    "system" => {
                        if let Some(sys) = parse_system(&decl.value) {
                            def.system = sys;
                            saw_system = true;
                        }
                    }
                    "symbols" => {
                        let syms = parse_symbols_list(&decl.value);
                        if !syms.is_empty() {
                            def.symbols = syms;
                        }
                    }
                    "additive-symbols" => {
                        let mut pairs = parse_additive_symbols(&decl.value);
                        pairs.sort_by_key(|a| std::cmp::Reverse(a.0));
                        if !pairs.is_empty() {
                            def.additive_symbols = pairs;
                        }
                    }
                    "negative" => {
                        let parts = parse_symbols_list(&decl.value);
                        if let Some(pre) = parts.first() {
                            let post = parts.get(1).cloned().unwrap_or_default();
                            def.negative = (pre.clone(), post);
                        }
                    }
                    "prefix" => {
                        if let Some(sym) = parse_single_symbol(&decl.value) {
                            def.prefix = sym;
                        }
                    }
                    "suffix" => {
                        if let Some(sym) = parse_single_symbol(&decl.value) {
                            def.suffix = sym;
                        }
                    }
                    "pad" => {
                        if let Some(pad) = parse_pad(&decl.value) {
                            def.pad = Some(pad);
                        }
                    }
                    "range" => {
                        def.range = parse_range(&decl.value);
                    }
                    "fallback" => {
                        let fb = decl.value.trim().to_ascii_lowercase();
                        if !fb.is_empty() {
                            def.fallback = fb;
                        }
                    }
                    _ => {}
                }
            }
            if !saw_system && !def.additive_symbols.is_empty() && def.symbols.is_empty() {
                def.system = CounterSystem::Additive;
            }
            styles.insert(name, def);
        }
        Self { styles }
    }

    /// Format a counter representation WITHOUT `prefix`/`suffix` (used by `counter()` /
    /// `counters()` / `target-counter()`).
    pub fn format_representation(&self, value: i32, style: Option<&str>) -> String {
        let name = style
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "decimal".to_owned());
        self.format_inner(value, &name, 0)
    }

    /// Format a list marker WITH `prefix`/`suffix` (used by `list-style-type`).
    pub fn format_marker(&self, value: i32, style: Option<&str>) -> String {
        let name = style
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "decimal".to_owned());
        if name == "none" {
            return String::new();
        }
        if let Some(def) = self.resolve_def(&name, 0) {
            let repr = self.format_with_def(value, &def, 0);
            if repr.is_empty() {
                return String::new();
            }
            return format!("{}{}{}", def.prefix, repr, def.suffix);
        }
        let repr = format_builtin_counter(value, &name);
        if repr.is_empty() {
            return String::new();
        }
        match name.as_str() {
            "disc" | "circle" | "square" => repr,
            _ => format!("{repr}."),
        }
    }

    fn resolve_def(&self, name: &str, depth: usize) -> Option<CounterStyleDef> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let def = self.styles.get(name)?.clone();
        if let CounterSystem::Extends(ref parent_name) = def.system {
            let parent_lower = parent_name.to_ascii_lowercase();
            let mut base = self
                .resolve_def(&parent_lower, depth + 1)
                .or_else(|| builtin_as_def(&parent_lower))?;
            if !def.symbols.is_empty() {
                base.symbols = def.symbols;
            }
            if !def.additive_symbols.is_empty() {
                base.additive_symbols = def.additive_symbols;
            }
            if def.negative != ("-".to_owned(), String::new()) {
                base.negative = def.negative;
            }
            if !def.prefix.is_empty() {
                base.prefix = def.prefix;
            }
            if def.suffix != ". " {
                base.suffix = def.suffix;
            }
            if def.pad.is_some() {
                base.pad = def.pad;
            }
            if def.range.is_some() {
                base.range = def.range;
            }
            if def.fallback != "decimal" {
                base.fallback = def.fallback;
            }
            return Some(base);
        }
        Some(def)
    }

    fn format_inner(&self, value: i32, name: &str, depth: usize) -> String {
        if depth >= MAX_DEPTH {
            return value.to_string();
        }
        if let Some(def) = self.resolve_def(name, depth) {
            return self.format_with_def(value, &def, depth);
        }
        format_builtin_counter(value, name)
    }

    fn format_with_def(&self, value: i32, def: &CounterStyleDef, depth: usize) -> String {
        if !in_range(value, def) {
            return self.format_inner(value, &def.fallback, depth + 1);
        }
        let use_negative = value < 0
            && matches!(
                def.system,
                CounterSystem::Symbolic
                    | CounterSystem::Alphabetic
                    | CounterSystem::Numeric
                    | CounterSystem::Additive
            );
        let mag = if use_negative {
            value.unsigned_abs()
        } else {
            value.max(0) as u32
        };

        let raw = match &def.system {
            CounterSystem::Cyclic => {
                if def.symbols.is_empty() {
                    None
                } else {
                    let n = def.symbols.len() as i32;
                    let idx = (value - 1).rem_euclid(n) as usize;
                    Some(def.symbols[idx].clone())
                }
            }
            CounterSystem::Fixed(first) => {
                let offset = i64::from(value) - i64::from(*first);
                if offset >= 0 && (offset as usize) < def.symbols.len() {
                    Some(def.symbols[offset as usize].clone())
                } else {
                    None
                }
            }
            CounterSystem::Symbolic => {
                if mag == 0 || def.symbols.is_empty() {
                    None
                } else {
                    let n = def.symbols.len();
                    let zero_based = (mag - 1) as usize;
                    let sym = &def.symbols[zero_based % n];
                    let repeat = (zero_based / n) + 1;
                    if repeat <= 64 {
                        Some(sym.repeat(repeat))
                    } else {
                        None
                    }
                }
            }
            CounterSystem::Alphabetic => {
                if mag == 0 || def.symbols.len() < 2 {
                    None
                } else {
                    Some(encode_alphabetic(mag, &def.symbols))
                }
            }
            CounterSystem::Numeric => {
                if def.symbols.len() < 2 {
                    None
                } else {
                    Some(encode_numeric(mag, &def.symbols))
                }
            }
            CounterSystem::Additive => {
                if def.additive_symbols.is_empty() {
                    None
                } else {
                    encode_additive(mag, &def.additive_symbols)
                }
            }
            CounterSystem::Extends(_) => None,
        };

        let Some(mut repr) = raw else {
            return self.format_inner(value, &def.fallback, depth + 1);
        };

        if let Some((min_len, ref pad_sym)) = def.pad
            && !pad_sym.is_empty()
        {
            let sign_len = if use_negative {
                def.negative.0.chars().count() + def.negative.1.chars().count()
            } else {
                0
            };
            let cur_len = repr.chars().count() + sign_len;
            if cur_len < min_len {
                let needed = min_len - cur_len;
                let mut padded = pad_sym.repeat(needed);
                padded.push_str(&repr);
                repr = padded;
            }
        }

        if use_negative {
            format!("{}{repr}{}", def.negative.0, def.negative.1)
        } else {
            repr
        }
    }
}

fn in_range(value: i32, def: &CounterStyleDef) -> bool {
    if let Some(ref ranges) = def.range {
        return ranges.iter().any(|&(lo, hi)| {
            let ge = lo.is_none_or(|min| value >= min);
            let le = hi.is_none_or(|max| value <= max);
            ge && le
        });
    }
    match def.system {
        CounterSystem::Symbolic | CounterSystem::Alphabetic => value >= 1,
        CounterSystem::Additive => value >= 0,
        CounterSystem::Cyclic
        | CounterSystem::Fixed(_)
        | CounterSystem::Numeric
        | CounterSystem::Extends(_) => true,
    }
}

fn encode_alphabetic(mut x: u32, symbols: &[String]) -> String {
    let base = symbols.len() as u32;
    let mut parts = Vec::new();
    while x > 0 {
        x -= 1;
        parts.push(symbols[(x % base) as usize].as_str());
        x /= base;
    }
    parts.into_iter().rev().collect()
}

fn encode_numeric(mut x: u32, symbols: &[String]) -> String {
    if x == 0 {
        return symbols[0].clone();
    }
    let base = symbols.len() as u32;
    let mut parts = Vec::new();
    while x > 0 {
        parts.push(symbols[(x % base) as usize].as_str());
        x /= base;
    }
    parts.into_iter().rev().collect()
}

fn encode_additive(value: u32, pairs: &[(i32, String)]) -> Option<String> {
    if value == 0 {
        return pairs.iter().find(|(w, _)| *w == 0).map(|(_, s)| s.clone());
    }
    let mut rem = i64::from(value);
    let mut out = String::new();
    let mut steps = 0usize;
    for (w, sym) in pairs {
        if *w <= 0 {
            continue;
        }
        let wi = i64::from(*w);
        while rem >= wi {
            out.push_str(sym);
            rem -= wi;
            steps += 1;
            if steps > 128 {
                return None;
            }
        }
    }
    (rem == 0).then_some(out)
}

fn builtin_as_def(name: &str) -> Option<CounterStyleDef> {
    match name {
        "decimal" => Some(CounterStyleDef {
            system: CounterSystem::Numeric,
            symbols: (0..=9).map(|d| d.to_string()).collect(),
            ..CounterStyleDef::default()
        }),
        "decimal-leading-zero" => Some(CounterStyleDef {
            system: CounterSystem::Numeric,
            symbols: (0..=9).map(|d| d.to_string()).collect(),
            pad: Some((2, "0".to_owned())),
            ..CounterStyleDef::default()
        }),
        "lower-alpha" | "lower-latin" => Some(CounterStyleDef {
            system: CounterSystem::Alphabetic,
            symbols: ('a'..='z').map(|c| c.to_string()).collect(),
            ..CounterStyleDef::default()
        }),
        "upper-alpha" | "upper-latin" => Some(CounterStyleDef {
            system: CounterSystem::Alphabetic,
            symbols: ('A'..='Z').map(|c| c.to_string()).collect(),
            ..CounterStyleDef::default()
        }),
        "cjk-decimal" => Some(CounterStyleDef {
            system: CounterSystem::Numeric,
            symbols: ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九']
                .iter()
                .map(|c| c.to_string())
                .collect(),
            ..CounterStyleDef::default()
        }),
        "hiragana" => Some(CounterStyleDef {
            system: CounterSystem::Alphabetic,
            symbols: HIRAGANA.iter().map(|s| (*s).to_owned()).collect(),
            ..CounterStyleDef::default()
        }),
        "katakana" => Some(CounterStyleDef {
            system: CounterSystem::Alphabetic,
            symbols: KATAKANA.iter().map(|s| (*s).to_owned()).collect(),
            ..CounterStyleDef::default()
        }),
        "hiragana-iroha" => Some(CounterStyleDef {
            system: CounterSystem::Alphabetic,
            symbols: HIRAGANA_IROHA.iter().map(|s| (*s).to_owned()).collect(),
            ..CounterStyleDef::default()
        }),
        "katakana-iroha" => Some(CounterStyleDef {
            system: CounterSystem::Alphabetic,
            symbols: KATAKANA_IROHA.iter().map(|s| (*s).to_owned()).collect(),
            ..CounterStyleDef::default()
        }),
        "disc" => Some(CounterStyleDef {
            system: CounterSystem::Cyclic,
            symbols: vec!["•".to_owned()],
            suffix: " ".to_owned(),
            ..CounterStyleDef::default()
        }),
        "circle" => Some(CounterStyleDef {
            system: CounterSystem::Cyclic,
            symbols: vec!["◦".to_owned()],
            suffix: " ".to_owned(),
            ..CounterStyleDef::default()
        }),
        "square" => Some(CounterStyleDef {
            system: CounterSystem::Cyclic,
            symbols: vec!["▪".to_owned()],
            suffix: " ".to_owned(),
            ..CounterStyleDef::default()
        }),
        _ => None,
    }
}

/// Format an integer counter value using CSS built-in counter style keywords.
pub fn format_builtin_counter(value: i32, style: &str) -> String {
    match style.trim().to_ascii_lowercase().as_str() {
        "" | "decimal" => value.to_string(),
        "decimal-leading-zero" => {
            if (0..10).contains(&value) {
                format!("0{value}")
            } else if (-9..0).contains(&value) {
                format!("-0{}", value.abs())
            } else {
                value.to_string()
            }
        }
        "lower-roman" => to_roman(value, false),
        "upper-roman" => to_roman(value, true),
        "lower-alpha" | "lower-latin" => to_alpha(value, false),
        "upper-alpha" | "upper-latin" => to_alpha(value, true),
        "cjk-decimal" => to_cjk_decimal(value),
        "japanese-informal" | "cjk-ideographic" | "simp-chinese-informal" => {
            to_japanese_informal(value)
        }
        "hiragana" if value >= 1 => encode_alphabetic(
            value as u32,
            &HIRAGANA.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
        ),
        "katakana" if value >= 1 => encode_alphabetic(
            value as u32,
            &KATAKANA.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(),
        ),
        "hiragana-iroha" if value >= 1 => encode_alphabetic(
            value as u32,
            &HIRAGANA_IROHA
                .iter()
                .map(|s| (*s).to_owned())
                .collect::<Vec<_>>(),
        ),
        "katakana-iroha" if value >= 1 => encode_alphabetic(
            value as u32,
            &KATAKANA_IROHA
                .iter()
                .map(|s| (*s).to_owned())
                .collect::<Vec<_>>(),
        ),
        "disc" => "•".to_owned(),
        "circle" => "◦".to_owned(),
        "square" => "▪".to_owned(),
        "none" => String::new(),
        _ => value.to_string(),
    }
}

fn to_roman(mut n: i32, upper: bool) -> String {
    if !(1..=3999).contains(&n) {
        return n.to_string();
    }
    const MAP: &[(i32, &str)] = &[
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for &(val, sym) in MAP {
        while n >= val {
            out.push_str(sym);
            n -= val;
        }
    }
    if upper { out.to_ascii_uppercase() } else { out }
}

fn to_alpha(n: i32, upper: bool) -> String {
    if n < 1 {
        return n.to_string();
    }
    let mut x = n as u32;
    let mut buf = Vec::new();
    while x > 0 {
        x -= 1;
        let ch = (if upper { b'A' } else { b'a' } + (x % 26) as u8) as char;
        buf.push(ch);
        x /= 26;
    }
    buf.into_iter().rev().collect()
}

fn to_cjk_decimal(n: i32) -> String {
    const DIGITS: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    n.to_string()
        .chars()
        .map(|c| c.to_digit(10).map_or(c, |d| DIGITS[d as usize]))
        .collect()
}

fn to_japanese_informal(n: i32) -> String {
    if n == 0 {
        return "〇".to_owned();
    }
    if !(1..=9999).contains(&n) {
        return n.to_string();
    }
    const DIGITS: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
    const UNITS: &[(i32, char)] = &[(1000, '千'), (100, '百'), (10, '十')];
    let mut rem = n;
    let mut out = String::new();
    for &(unit_val, unit_ch) in UNITS {
        let q = rem / unit_val;
        rem %= unit_val;
        if q > 0 {
            if q > 1 {
                out.push(DIGITS[q as usize]);
            }
            out.push(unit_ch);
        }
    }
    if rem > 0 {
        out.push(DIGITS[rem as usize]);
    }
    out
}

fn parse_system(raw: &str) -> Option<CounterSystem> {
    let mut toks = raw.split_whitespace();
    let first = toks.next()?.to_ascii_lowercase();
    match first.as_str() {
        "cyclic" => Some(CounterSystem::Cyclic),
        "fixed" => {
            let start = toks.next().and_then(|t| t.parse::<i32>().ok()).unwrap_or(1);
            Some(CounterSystem::Fixed(start))
        }
        "symbolic" => Some(CounterSystem::Symbolic),
        "alphabetic" => Some(CounterSystem::Alphabetic),
        "numeric" => Some(CounterSystem::Numeric),
        "additive" => Some(CounterSystem::Additive),
        "extends" => {
            let parent = toks.next()?.to_owned();
            Some(CounterSystem::Extends(parent))
        }
        _ => None,
    }
}

fn parse_symbols_list(raw: &str) -> Vec<String> {
    let mut input = ParserInput::new(raw);
    let mut parser = Parser::new(&mut input);
    let mut out = Vec::new();
    while let Ok(tok) = parser.next() {
        match tok {
            Token::QuotedString(s) => out.push(s.to_string()),
            Token::Ident(s) => out.push(s.to_string()),
            _ => {}
        }
    }
    out
}

fn parse_single_symbol(raw: &str) -> Option<String> {
    parse_symbols_list(raw).into_iter().next()
}

fn parse_additive_symbols(raw: &str) -> Vec<(i32, String)> {
    let mut pairs = Vec::new();
    for segment in raw.split(',') {
        let mut input = ParserInput::new(segment.trim());
        let mut parser = Parser::new(&mut input);
        let mut weight: Option<i32> = None;
        let mut symbol: Option<String> = None;
        while let Ok(tok) = parser.next() {
            match tok {
                Token::Number {
                    int_value: Some(n), ..
                } => {
                    if *n >= 0 {
                        weight = Some(*n);
                    }
                }
                Token::QuotedString(s) => symbol = Some(s.to_string()),
                Token::Ident(s) => symbol = Some(s.to_string()),
                _ => {}
            }
        }
        if let (Some(w), Some(sym)) = (weight, symbol) {
            pairs.push((w, sym));
        }
    }
    pairs
}

fn parse_pad(raw: &str) -> Option<(usize, String)> {
    let mut input = ParserInput::new(raw);
    let mut parser = Parser::new(&mut input);
    let mut min_len: Option<usize> = None;
    let mut sym: Option<String> = None;
    while let Ok(tok) = parser.next() {
        match tok {
            Token::Number {
                int_value: Some(n), ..
            } => {
                if *n >= 0 {
                    min_len = Some((*n as usize).min(32));
                }
            }
            Token::QuotedString(s) => sym = Some(s.to_string()),
            Token::Ident(s) => sym = Some(s.to_string()),
            _ => {}
        }
    }
    Some((min_len?, sym?))
}

fn parse_range(raw: &str) -> Option<Vec<(Option<i32>, Option<i32>)>> {
    if raw.trim().eq_ignore_ascii_case("auto") {
        return None;
    }
    let mut ranges = Vec::new();
    for segment in raw.split(',') {
        let toks: Vec<&str> = segment.split_whitespace().collect();
        if toks.len() < 2 {
            continue;
        }
        let parse_bound = |s: &str| -> Option<Option<i32>> {
            if s.eq_ignore_ascii_case("infinite") {
                Some(None)
            } else {
                s.parse::<i32>().ok().map(Some)
            }
        };
        if let (Some(lo), Some(hi)) = (parse_bound(toks[0]), parse_bound(toks[1])) {
            ranges.push((lo, hi));
        }
    }
    (!ranges.is_empty()).then_some(ranges)
}

// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure-Rust CSS selector parser, specificity calculator, and DOM matcher (zero MPL deps).

use serde::Serialize;

use crate::dom::{Dom, NodeId, NodeKind};

/// Selector specificity tuple `(id_count, class_attr_pseudo_count, type_pseudo_el_count)`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Specificity(pub u16, pub u16, pub u16);

impl Specificity {
    fn add(&mut self, other: Self) {
        self.0 = self.0.saturating_add(other.0);
        self.1 = self.1.saturating_add(other.1);
        self.2 = self.2.saturating_add(other.2);
    }
}

/// Combinator linking two adjacent compound selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Combinator {
    /// Descendant (`A B`).
    Descendant,
    /// Child (`A > B`).
    Child,
    /// Next sibling (`A + B`).
    NextSibling,
    /// Subsequent sibling (`A ~ B`).
    SubsequentSibling,
}

/// Supported CSS pseudo-elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PseudoElement {
    /// `::before`
    Before,
    /// `::after`
    After,
    /// `::marker`
    Marker,
    /// `::footnote-call`
    FootnoteCall,
    /// `::footnote-marker`
    FootnoteMarker,
    /// `::first-line`
    FirstLine,
    /// `::first-letter`
    FirstLetter,
}

/// Attribute comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AttrOp {
    /// `[attr]`
    Exists,
    /// `[attr="val"]`
    Exact,
    /// `[attr~="val"]`
    Includes,
    /// `[attr|="val"]`
    DashMatch,
    /// `[attr^="prefix"]`
    Prefix,
    /// `[attr$="suffix"]`
    Suffix,
    /// `[attr*="substr"]`
    Substring,
}

/// One simple selector inside a [`CompoundSelector`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum SimpleSelector {
    /// `*`
    Universal,
    /// Element local tag name (lowercased).
    Type(String),
    /// `#id`
    Id(String),
    /// `.class`
    Class(String),
    /// Attribute selector `[name op value]`.
    Attr {
        /// Attribute name (ASCII lowercased).
        name: String,
        /// Matching operator.
        op: AttrOp,
        /// Comparison value (empty for [`AttrOp::Exists`]).
        value: String,
        /// Whether `i` flag was specified.
        case_insensitive: bool,
    },
    /// `:root`
    Root,
    /// `:first-child`
    FirstChild,
    /// `:last-child`
    LastChild,
    /// `:only-child`
    OnlyChild,
    /// `:first-of-type`
    FirstOfType,
    /// `:last-of-type`
    LastOfType,
    /// `:nth-child(an+b)`
    NthChild {
        /// Coefficient `a`.
        a: i32,
        /// Offset `b`.
        b: i32,
    },
    /// `:empty`
    Empty,
    /// `:checked`
    Checked,
    /// `:not(...)`
    Not(SelectorList),
    /// `:is(...)`
    Is(SelectorList),
    /// `:where(...)` (zero specificity)
    Where(SelectorList),
    /// Interactive or non-print pseudo-classes (`:hover`, `:focus`, `:host`, etc.).
    NeverMatchInPrint,
}

/// Conjunction of simple selectors targeting a single element.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CompoundSelector {
    /// Simple selectors that must all match.
    pub simples: Vec<SimpleSelector>,
}

/// One complex selector (chain of compound selectors + optional trailing pseudo-element).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ComplexSelector {
    /// Ordered from leftmost to rightmost; combinator connects `parts[i]` to `parts[i+1]`.
    pub parts: Vec<(CompoundSelector, Option<Combinator>)>,
    /// Optional trailing pseudo-element.
    pub pseudo_element: Option<PseudoElement>,
    /// Precomputed CSS specificity.
    pub specificity: Specificity,
}

/// Comma-separated list of [`ComplexSelector`] values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SelectorList(pub Vec<ComplexSelector>);

/// Parse a comma-separated CSS selector list, skipping invalid individual selectors.
pub fn parse_selector_list(raw: &str) -> SelectorList {
    let mut out = Vec::new();
    for part in split_selector_list(raw) {
        if let Some(sel) = parse_complex_selector(part) {
            out.push(sel);
        }
    }
    SelectorList(out)
}

fn split_selector_list(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut paren = 0usize;
    let mut bracket = 0usize;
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
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            ',' if paren == 0 && bracket == 0 => {
                let slice = raw[start..idx].trim();
                if !slice.is_empty() {
                    parts.push(slice);
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = raw[start..].trim();
    if !tail.is_empty() {
        parts.push(tail);
    }
    parts
}

struct SelCursor<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> SelCursor<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_ws(&mut self) -> bool {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_whitespace() {
                self.pos += ch.len_utf8();
            } else if self.rest().starts_with("/*") {
                if let Some(end) = self.rest().find("*/") {
                    self.pos += end + 2;
                } else {
                    self.pos = self.src.len();
                }
            } else {
                break;
            }
        }
        self.pos > start
    }

    fn read_ident(&mut self) -> Option<String> {
        let mut out = String::new();
        while let Some(ch) = self.peek() {
            if ch == '\\' {
                self.bump();
                if let Some(esc) = self.bump() {
                    out.push(esc);
                }
            } else if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') || !ch.is_ascii() {
                out.push(ch);
                self.bump();
            } else {
                break;
            }
        }
        (!out.is_empty()).then_some(out)
    }

    fn read_balanced(&mut self, open: char, close: char) -> Option<&'a str> {
        if self.bump()? != open {
            return None;
        }
        let start = self.pos;
        let mut depth = 1usize;
        let mut quote: Option<char> = None;
        let mut escape = false;
        while let Some(ch) = self.bump() {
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
                c if c == open => depth += 1,
                c if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&self.src[start..self.pos - ch.len_utf8()]);
                    }
                }
                _ => {}
            }
        }
        None
    }
}

fn parse_complex_selector(raw: &str) -> Option<ComplexSelector> {
    let mut cur = SelCursor::new(raw.trim());
    let mut parts: Vec<(CompoundSelector, Option<Combinator>)> = Vec::new();
    let mut pseudo_element: Option<PseudoElement> = None;
    let mut specificity = Specificity::default();

    cur.skip_ws();
    while !cur.rest().is_empty() {
        let (compound, pe) = parse_compound_selector(&mut cur, &mut specificity)?;
        if pe.is_some() {
            pseudo_element = pe;
        }
        if compound.simples.is_empty() && pe.is_none() {
            return None;
        }
        let had_ws = cur.skip_ws();
        if cur.rest().is_empty() {
            parts.push((compound, None));
            break;
        }
        let comb = match cur.peek()? {
            '>' => {
                cur.bump();
                cur.skip_ws();
                Combinator::Child
            }
            '+' => {
                cur.bump();
                cur.skip_ws();
                Combinator::NextSibling
            }
            '~' => {
                cur.bump();
                cur.skip_ws();
                Combinator::SubsequentSibling
            }
            _ if had_ws => Combinator::Descendant,
            _ => return None,
        };
        parts.push((compound, Some(comb)));
    }

    if parts.is_empty() {
        return None;
    }
    Some(ComplexSelector {
        parts,
        pseudo_element,
        specificity,
    })
}

fn parse_compound_selector(
    cur: &mut SelCursor<'_>,
    spec: &mut Specificity,
) -> Option<(CompoundSelector, Option<PseudoElement>)> {
    let mut simples = Vec::new();
    let mut pseudo_element = None;

    while let Some(ch) = cur.peek() {
        match ch {
            '*' => {
                cur.bump();
                simples.push(SimpleSelector::Universal);
            }
            '#' => {
                cur.bump();
                let id = cur.read_ident()?;
                spec.0 = spec.0.saturating_add(1);
                simples.push(SimpleSelector::Id(id));
            }
            '.' => {
                cur.bump();
                let class = cur.read_ident()?;
                spec.1 = spec.1.saturating_add(1);
                simples.push(SimpleSelector::Class(class));
            }
            '[' => {
                let inner = cur.read_balanced('[', ']')?;
                let attr = parse_attr_selector(inner)?;
                spec.1 = spec.1.saturating_add(1);
                simples.push(attr);
            }
            ':' => {
                cur.bump();
                let double_colon = cur.peek() == Some(':');
                if double_colon {
                    cur.bump();
                }
                let name = cur.read_ident()?.to_ascii_lowercase();
                if double_colon
                    || matches!(
                        name.as_str(),
                        "before" | "after" | "first-line" | "first-letter"
                    )
                {
                    pseudo_element = match name.as_str() {
                        "before" => Some(PseudoElement::Before),
                        "after" => Some(PseudoElement::After),
                        "marker" => Some(PseudoElement::Marker),
                        "footnote-call" => Some(PseudoElement::FootnoteCall),
                        "footnote-marker" => Some(PseudoElement::FootnoteMarker),
                        "first-line" => Some(PseudoElement::FirstLine),
                        "first-letter" => Some(PseudoElement::FirstLetter),
                        _ => return None,
                    };
                    spec.2 = spec.2.saturating_add(1);
                    // Allow standalone `::footnote-call` without an element selector.
                    if simples.is_empty() {
                        simples.push(SimpleSelector::Universal);
                    }
                    continue;
                }
                let args = if cur.peek() == Some('(') {
                    Some(cur.read_balanced('(', ')')?)
                } else {
                    None
                };
                let (sel, add_spec) = parse_pseudo_class(&name, args)?;
                spec.add(add_spec);
                simples.push(sel);
            }
            c if c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~') => break,
            c if c.is_ascii_alphabetic() || matches!(c, '-' | '_') || !c.is_ascii() => {
                let tag = cur.read_ident()?.to_ascii_lowercase();
                spec.2 = spec.2.saturating_add(1);
                simples.push(SimpleSelector::Type(tag));
            }
            _ => return None,
        }
    }

    Some((CompoundSelector { simples }, pseudo_element))
}

fn parse_attr_selector(raw: &str) -> Option<SimpleSelector> {
    let mut cur = SelCursor::new(raw.trim());
    cur.skip_ws();
    let name = cur.read_ident()?.to_ascii_lowercase();
    cur.skip_ws();
    if cur.rest().is_empty() {
        return Some(SimpleSelector::Attr {
            name,
            op: AttrOp::Exists,
            value: String::new(),
            case_insensitive: false,
        });
    }
    let op = if cur.rest().starts_with("~=") {
        cur.pos += 2;
        AttrOp::Includes
    } else if cur.rest().starts_with("|=") {
        cur.pos += 2;
        AttrOp::DashMatch
    } else if cur.rest().starts_with("^=") {
        cur.pos += 2;
        AttrOp::Prefix
    } else if cur.rest().starts_with("$=") {
        cur.pos += 2;
        AttrOp::Suffix
    } else if cur.rest().starts_with("*=") {
        cur.pos += 2;
        AttrOp::Substring
    } else if cur.peek() == Some('=') {
        cur.bump();
        AttrOp::Exact
    } else {
        return None;
    };
    cur.skip_ws();
    let value = if let Some(q @ ('"' | '\'')) = cur.peek() {
        cur.bump();
        let mut s = String::new();
        while let Some(ch) = cur.bump() {
            if ch == '\\' {
                if let Some(esc) = cur.bump() {
                    s.push(esc);
                }
            } else if ch == q {
                break;
            } else {
                s.push(ch);
            }
        }
        s
    } else {
        cur.read_ident()?
    };
    cur.skip_ws();
    let case_insensitive = if let Some(flag) = cur.peek() {
        matches!(flag, 'i' | 'I')
    } else {
        false
    };
    Some(SimpleSelector::Attr {
        name,
        op,
        value,
        case_insensitive,
    })
}

fn max_specificity(list: &SelectorList) -> Specificity {
    list.0
        .iter()
        .map(|s| s.specificity)
        .max()
        .unwrap_or_default()
}

fn parse_pseudo_class(name: &str, args: Option<&str>) -> Option<(SimpleSelector, Specificity)> {
    match name {
        "root" => Some((SimpleSelector::Root, Specificity(0, 1, 0))),
        "first-child" => Some((SimpleSelector::FirstChild, Specificity(0, 1, 0))),
        "last-child" => Some((SimpleSelector::LastChild, Specificity(0, 1, 0))),
        "only-child" => Some((SimpleSelector::OnlyChild, Specificity(0, 1, 0))),
        "first-of-type" => Some((SimpleSelector::FirstOfType, Specificity(0, 1, 0))),
        "last-of-type" => Some((SimpleSelector::LastOfType, Specificity(0, 1, 0))),
        "empty" => Some((SimpleSelector::Empty, Specificity(0, 1, 0))),
        "checked" => Some((SimpleSelector::Checked, Specificity(0, 1, 0))),
        "nth-child" => {
            let (a, b) = parse_an_plus_b(args?)?;
            Some((SimpleSelector::NthChild { a, b }, Specificity(0, 1, 0)))
        }
        "not" => {
            let list = parse_selector_list(args?);
            let spec = max_specificity(&list);
            Some((SimpleSelector::Not(list), spec))
        }
        "is" => {
            let list = parse_selector_list(args?);
            let spec = max_specificity(&list);
            Some((SimpleSelector::Is(list), spec))
        }
        "where" => {
            let list = parse_selector_list(args?);
            Some((SimpleSelector::Where(list), Specificity(0, 0, 0)))
        }
        // Interactive/non-print pseudo-classes parse cleanly but never match during print cascade.
        "hover" | "focus" | "focus-visible" | "focus-within" | "active" | "visited" | "target"
        | "host" | "disabled" | "enabled" => {
            Some((SimpleSelector::NeverMatchInPrint, Specificity(0, 1, 0)))
        }
        _ => Some((SimpleSelector::NeverMatchInPrint, Specificity(0, 1, 0))),
    }
}

fn parse_an_plus_b(raw: &str) -> Option<(i32, i32)> {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_ascii_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if s == "odd" {
        return Some((2, 1));
    }
    if s == "even" {
        return Some((2, 0));
    }
    if let Ok(b) = s.parse::<i32>() {
        return Some((0, b));
    }
    let (a_str, b_str) = s.split_once('n')?;
    let a = match a_str {
        "" | "+" => 1,
        "-" => -1,
        other => other.parse::<i32>().ok()?,
    };
    let b = if b_str.is_empty() {
        0
    } else {
        b_str.parse::<i32>().ok()?
    };
    Some((a, b))
}

/// Return whether `node` matches `sel` (ignoring any trailing pseudo-element, which callers check).
pub fn matches_selector(dom: &Dom, node: NodeId, sel: &ComplexSelector) -> bool {
    if dom.element(node).is_none() || sel.parts.is_empty() {
        return false;
    }
    match_parts_from(dom, node, &sel.parts, sel.parts.len() - 1)
}

fn match_parts_from(
    dom: &Dom,
    node: NodeId,
    parts: &[(CompoundSelector, Option<Combinator>)],
    idx: usize,
) -> bool {
    if !matches_compound(dom, node, &parts[idx].0) {
        return false;
    }
    if idx == 0 {
        return true;
    }
    let comb = parts[idx - 1].1.unwrap_or(Combinator::Descendant);
    match comb {
        Combinator::Descendant => {
            let mut cur = dom.node(node).parent;
            while let Some(anc) = cur {
                if dom.element(anc).is_some() && match_parts_from(dom, anc, parts, idx - 1) {
                    return true;
                }
                cur = dom.node(anc).parent;
            }
            false
        }
        Combinator::Child => {
            let Some(parent) = dom.node(node).parent else {
                return false;
            };
            dom.element(parent).is_some() && match_parts_from(dom, parent, parts, idx - 1)
        }
        Combinator::NextSibling => {
            let Some((pos, sibs)) = dom.element_siblings(node) else {
                return false;
            };
            pos > 0 && match_parts_from(dom, sibs[pos - 1], parts, idx - 1)
        }
        Combinator::SubsequentSibling => {
            let Some((pos, sibs)) = dom.element_siblings(node) else {
                return false;
            };
            (0..pos)
                .rev()
                .any(|i| match_parts_from(dom, sibs[i], parts, idx - 1))
        }
    }
}

/// Return whether `node` matches every simple selector in `comp`.
pub fn matches_compound(dom: &Dom, node: NodeId, comp: &CompoundSelector) -> bool {
    let Some(el) = dom.element(node) else {
        return false;
    };
    comp.simples.iter().all(|simple| match simple {
        SimpleSelector::Universal => true,
        SimpleSelector::Type(tag) => el.tag == *tag,
        SimpleSelector::Id(id) => el.id.as_deref() == Some(id.as_str()),
        SimpleSelector::Class(class) => el.has_class(class),
        SimpleSelector::Attr {
            name,
            op,
            value,
            case_insensitive,
        } => {
            let Some(actual) = el.attr(name) else {
                return false;
            };
            let (a, b) = if *case_insensitive {
                (actual.to_ascii_lowercase(), value.to_ascii_lowercase())
            } else {
                (actual.to_owned(), value.clone())
            };
            match op {
                AttrOp::Exists => true,
                AttrOp::Exact => a == b,
                AttrOp::Includes => !b.is_empty() && a.split_whitespace().any(|tok| tok == b),
                AttrOp::DashMatch => a == b || a.starts_with(&format!("{b}-")),
                AttrOp::Prefix => !b.is_empty() && a.starts_with(&b),
                AttrOp::Suffix => !b.is_empty() && a.ends_with(&b),
                AttrOp::Substring => !b.is_empty() && a.contains(&b),
            }
        }
        SimpleSelector::Root => dom.document_element() == Some(node),
        SimpleSelector::FirstChild => dom.element_siblings(node).is_some_and(|(p, _)| p == 0),
        SimpleSelector::LastChild => dom
            .element_siblings(node)
            .is_some_and(|(p, s)| p + 1 == s.len()),
        SimpleSelector::OnlyChild => dom
            .element_siblings(node)
            .is_some_and(|(_, s)| s.len() == 1),
        SimpleSelector::FirstOfType => dom.element_siblings(node).is_some_and(|(p, s)| {
            !s[..p]
                .iter()
                .any(|&sib| dom.element(sib).is_some_and(|se| se.tag == el.tag))
        }),
        SimpleSelector::LastOfType => dom.element_siblings(node).is_some_and(|(p, s)| {
            !s[p + 1..]
                .iter()
                .any(|&sib| dom.element(sib).is_some_and(|se| se.tag == el.tag))
        }),
        SimpleSelector::NthChild { a, b } => dom.element_siblings(node).is_some_and(|(p, _)| {
            let idx = (p + 1) as i32;
            if *a == 0 {
                idx == *b
            } else {
                let diff = idx - *b;
                diff % *a == 0 && diff / *a >= 0
            }
        }),
        SimpleSelector::Empty => dom
            .node(node)
            .children
            .iter()
            .all(|&c| match &dom.node(c).kind {
                NodeKind::Comment(_) => true,
                NodeKind::Text(t) => t.is_empty(),
                _ => false,
            }),
        SimpleSelector::Checked => el.attr("checked").is_some(),
        SimpleSelector::Not(list) => !list.0.iter().any(|s| matches_selector(dom, node, s)),
        SimpleSelector::Is(list) | SimpleSelector::Where(list) => {
            list.0.iter().any(|s| matches_selector(dom, node, s))
        }
        SimpleSelector::NeverMatchInPrint => false,
    })
}

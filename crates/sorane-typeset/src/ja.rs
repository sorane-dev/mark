// SPDX-License-Identifier: MIT OR Apache-2.0

//! Japanese typography primitives: IVS cluster grouping, UAX #50 vertical orientation,
//! JLREQ kinsoku shori, hanging punctuation, and emphasis mark resolution.

use serde::Serialize;

use crate::style::{HangingPunctuation, LineBreak, TextOrientation};

/// Return whether `ch` is a Unicode Variation Selector (SVS `U+FE00..=U+FE0F` or IVS `U+E0100..=U+E01EF`).
pub fn is_variation_selector(ch: char) -> bool {
    matches!(ch as u32, 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

/// One base scalar value paired with an optional trailing variation selector (SVS/IVS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphemeCluster<'a> {
    /// Base Unicode scalar value.
    pub base: char,
    /// Optional trailing variation selector (`U+FE00..=U+FE0F` or `U+E0100..=U+E01EF`).
    pub selector: Option<char>,
    /// Verbatim UTF-8 slice covering `base` and `selector` (if present).
    pub slice: &'a str,
    /// Inclusive start byte offset in the source string.
    pub byte_start: usize,
    /// Exclusive end byte offset in the source string.
    pub byte_end: usize,
}

/// Group `text` into atomic base + optional variation-selector clusters.
///
/// Prevents IVS sequences such as `葛\u{E0100}` or `渡邉\u{E0100}` from being split
/// during font fallback selection or line breaking.
pub fn iter_ivs_clusters(text: &str) -> Vec<GraphemeCluster<'_>> {
    let mut out = Vec::new();
    let mut iter = text.char_indices().peekable();
    while let Some((start, ch)) = iter.next() {
        let mut end = start + ch.len_utf8();
        let mut selector = None;
        if let Some(&(_, next_ch)) = iter.peek()
            && is_variation_selector(next_ch)
        {
            selector = Some(next_ch);
            end += next_ch.len_utf8();
            iter.next();
        }
        out.push(GraphemeCluster {
            base: ch,
            selector,
            slice: &text[start..end],
            byte_start: start,
            byte_end: end,
        });
    }
    out
}

/// Simplified UAX #50 vertical glyph orientation classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum VerticalOrientation {
    /// Glyph renders upright with no substitution (`U`).
    Upright,
    /// Glyph renders upright using OpenType `vert` GSUB substitution (`Tu` / `Tr`).
    TransformedUpright,
    /// Glyph rotates 90 degrees clockwise sideways (`R`).
    Rotated,
}

/// Classify `ch` according to UAX #50 and CSS `text-orientation`.
pub fn vertical_orientation(ch: char, mode: TextOrientation) -> VerticalOrientation {
    match mode {
        TextOrientation::Sideways => return VerticalOrientation::Rotated,
        TextOrientation::Upright => return VerticalOrientation::Upright,
        TextOrientation::Mixed => {}
    }

    if is_transformed_upright(ch) {
        return VerticalOrientation::TransformedUpright;
    }

    let cp = ch as u32;
    let is_upright = matches!(
        cp,
        0x203C
            | 0x2047..=0x2049
            | 0x2E80..=0x303F
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0x31F0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x323AF
    );

    if is_upright {
        VerticalOrientation::Upright
    } else {
        VerticalOrientation::Rotated
    }
}

fn is_transformed_upright(ch: char) -> bool {
    matches!(
        ch,
        '「' | '」'
            | '『'
            | '』'
            | '（'
            | '）'
            | '［'
            | '］'
            | '｛'
            | '｝'
            | '〈'
            | '〉'
            | '《'
            | '》'
            | '【'
            | '】'
            | '〔'
            | '〕'
            | '〖'
            | '〗'
            | '〘'
            | '〙'
            | '〚'
            | '〛'
            | '、'
            | '。'
            | '，'
            | '．'
            | '・'
            | '：'
            | '；'
            | 'ー'
            | '〜'
            | '～'
            | '…'
            | '‥'
            | '―'
            | '—'
            | '–'
            | 'ぁ'
            | 'ぃ'
            | 'ぅ'
            | 'ぇ'
            | 'ぉ'
            | 'っ'
            | 'ゃ'
            | 'ゅ'
            | 'ょ'
            | 'ゎ'
            | 'ァ'
            | 'ィ'
            | 'ゥ'
            | 'ェ'
            | 'ォ'
            | 'ッ'
            | 'ャ'
            | 'ュ'
            | 'ョ'
            | 'ヮ'
            | 'ヵ'
            | 'ヶ'
    )
}

/// Return whether `ch` is prohibited at the start of a line (行頭禁則 / JLREQ cl-02..cl-05, etc.).
pub fn is_kinsoku_no_start(ch: char, mode: LineBreak) -> bool {
    if mode == LineBreak::Anywhere {
        return false;
    }
    if matches!(
        classify_jlreq(ch),
        JlreqCharClass::ClosingBracket | JlreqCharClass::CommaPeriod
    ) || ")]},.;:!?！？’”｣％‰℃°′″%".contains(ch)
    {
        return true;
    }
    if mode == LineBreak::Loose {
        return false;
    }
    if "・：；･ー々ゝゞヽヾ〻".contains(ch) {
        return true;
    }
    mode != LineBreak::Normal
        && ("ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶｧｨｩｪｫｯｬｭｮ".contains(ch)
            || ('ㇰ'..='ㇿ').contains(&ch))
}

/// Return whether `ch` is prohibited at the end of a line (行末禁則 / JLREQ opening brackets).
pub fn is_kinsoku_no_end(ch: char) -> bool {
    classify_jlreq(ch) == JlreqCharClass::OpeningBracket || "([{‘“｢￥¥＄$".contains(ch)
}

/// Return whether `(prev, next)` is an inseparable JLREQ pair (分離禁止文字).
pub fn is_inseparable_pair(prev: char, next: char) -> bool {
    matches!(prev, '０'..='９') && matches!(next, '０'..='９')
        || matches!(
            (prev, next),
            ('…', '…') | ('‥', '‥') | ('―', '―') | ('—', '—')
        )
}

/// Return whether trailing punctuation `ch` may hang past the line end under `policy`.
pub fn is_hanging_punctuation_end(ch: char, policy: HangingPunctuation) -> bool {
    matches!(
        policy,
        HangingPunctuation::AllowEnd | HangingPunctuation::ForceEnd | HangingPunctuation::Last
    ) && matches!(ch, '、' | '。' | '，' | '．')
}

/// JLREQ character class used for consecutive punctuation compression (約物詰め)
/// and CJK-Latin spacing (和欧間アキ).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JlreqCharClass {
    /// Opening brackets (`「『（［｛〈《【〔〖〘〚`).
    OpeningBracket,
    /// Closing brackets (`」』）］｝〉》】〕〗〙〛`).
    ClosingBracket,
    /// Comma / period fullwidth punctuation (`、。，．`).
    CommaPeriod,
    /// Centered dot / colon / semicolon (`・：；`).
    MiddleDot,
    /// Hiragana, Katakana, CJK ideographs, and iteration marks.
    FullwidthIdeograph,
    /// Latin, digits, symbols, whitespace, or other characters.
    Other,
}

/// Classify `ch` into a simplified [`JlreqCharClass`].
pub fn classify_jlreq(ch: char) -> JlreqCharClass {
    match ch {
        '「' | '『' | '（' | '［' | '｛' | '〈' | '《' | '【' | '〔' | '〖' | '〘' | '〚' => {
            JlreqCharClass::OpeningBracket
        }
        '」' | '』' | '）' | '］' | '｝' | '〉' | '》' | '】' | '〕' | '〗' | '〙' | '〛' => {
            JlreqCharClass::ClosingBracket
        }
        '、' | '。' | '，' | '．' => JlreqCharClass::CommaPeriod,
        '・' | '：' | '；' => JlreqCharClass::MiddleDot,
        '々' | 'ー' | 'ゝ' | 'ゞ' | 'ヽ' | 'ヾ' => JlreqCharClass::FullwidthIdeograph,
        _ => {
            let cp = ch as u32;
            if matches!(
                cp,
                0x3040..=0x309F
                    | 0x30A0..=0x30FF
                    | 0x31F0..=0x31FF
                    | 0x3400..=0x4DBF
                    | 0x4E00..=0x9FFF
                    | 0xF900..=0xFAFF
                    | 0x20000..=0x323AF
            ) {
                JlreqCharClass::FullwidthIdeograph
            } else {
                JlreqCharClass::Other
            }
        }
    }
}

/// Return vertical consecutive-punctuation compression in `em` units per JLREQ §3.1.4.
///
/// Negative values shorten the downward advance between `prev` and `next` (e.g. `-0.50` removes
/// a half-em gap between `」` and `「`).
pub fn vertical_yakumono_kerning_em(prev: char, next: char) -> f32 {
    use JlreqCharClass::{ClosingBracket, CommaPeriod, MiddleDot, OpeningBracket};
    match (classify_jlreq(prev), classify_jlreq(next)) {
        (ClosingBracket, CommaPeriod | OpeningBracket | ClosingBracket) => -0.50,
        (OpeningBracket, OpeningBracket) => -0.50,
        (CommaPeriod, OpeningBracket) => -0.50,
        (MiddleDot, OpeningBracket | ClosingBracket) | (ClosingBracket, MiddleDot) => -0.25,
        _ => 0.0,
    }
}

/// Return whether `ch` is a fullwidth opening bracket eligible for line-start half-width
/// kerning (行頭始め括弧半角起こし / JLREQ §3.1.5).
pub fn is_jlreq_opening_bracket(ch: char) -> bool {
    classify_jlreq(ch) == JlreqCharClass::OpeningBracket
}

/// Return the maximum ruby overhang allowed over adjacent base character `ch`, measured in
/// ruby-em units per JLREQ §3.3.3.
///
/// - Hiragana / Katakana / prolonged sound mark `'ー'`: `1.0` ruby-em (0.5 base-em)
/// - CJK ideographs / `'々'`: `0.5` ruby-em (0.25 base-em)
/// - Punctuation, brackets, Latin, whitespace, etc.: `0.0` (no overhang)
pub fn ruby_overhang_limit_ruby_em(ch: char) -> f32 {
    let cp = ch as u32;
    if matches!(
        cp,
        0x3040..=0x309F | 0x30A0..=0x30FF | 0x31F0..=0x31FF
    ) || ch == 'ー'
    {
        return 1.0;
    }
    if matches!(
        cp,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x323AF
    ) || ch == '々'
    {
        return 0.5;
    }
    0.0
}

/// Resolve a CSS `text-emphasis` property value into an emphasis mark glyph character.
pub fn parse_emphasis_mark(raw: &str) -> Option<char> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return None;
    }
    // Check quoted custom string mark (e.g. `"・"` or `'*'`).
    for quote in ['"', '\''] {
        if let Some(start) = trimmed.find(quote)
            && let Some(end) = trimmed[start + 1..].find(quote)
        {
            return trimmed[start + 1..start + 1 + end].chars().next();
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    let is_open = lower.split_whitespace().any(|t| t == "open");
    if lower.contains("double-circle") {
        return Some(if is_open { '◎' } else { '◉' });
    }
    if lower.contains("triangle") {
        return Some(if is_open { '△' } else { '▲' });
    }
    if lower.contains("circle") {
        return Some(if is_open { '○' } else { '●' });
    }
    if lower.contains("dot") {
        return Some(if is_open { '◦' } else { '•' });
    }
    if lower.contains("sesame") {
        return Some(if is_open { '﹆' } else { '﹅' });
    }
    Some(if is_open { '﹆' } else { '﹅' })
}

/// For each glyph boundary, count the preceding expandable gaps. A cumulative
/// count keeps emphasis marks aligned even when some gaps are locked.
pub(crate) fn justification_offsets<'a>(
    runs: impl Iterator<Item = (&'a str, &'a [crate::font::ShapedGlyph])>,
) -> Vec<usize> {
    let mut offsets = vec![0];
    let mut previous = None;
    let mut count = 0;
    for (ri, (text, glyphs)) in runs.enumerate() {
        for glyph in glyphs {
            let ch = text
                .get(glyph.cluster as usize..)
                .and_then(|s| s.chars().next());
            if let Some((run, cluster, prev)) = previous {
                if (run, cluster) != (ri, glyph.cluster)
                    && let (Some(a), Some(b)) = (prev, ch)
                    && !is_kinsoku_no_end(a)
                    && !is_kinsoku_no_start(b, LineBreak::Strict)
                    && !is_inseparable_pair(a, b)
                    && vertical_yakumono_kerning_em(a, b) == 0.0
                    && !(a.is_ascii_alphanumeric() && b.is_ascii_alphanumeric())
                {
                    count += 1;
                }
                offsets.push(count);
            }
            previous = Some((ri, glyph.cluster, ch));
        }
    }
    offsets.push(count);
    offsets
}

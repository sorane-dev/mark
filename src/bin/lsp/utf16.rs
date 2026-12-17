// SPDX-License-Identifier: MIT OR Apache-2.0

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Position {
    pub(crate) line: u32,
    pub(crate) character: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Range {
    pub(crate) start: Position,
    pub(crate) end: Position,
}

pub(crate) struct Utf16Index<'a> {
    source: &'a str,
    starts: Cow<'a, [usize]>,
}

pub(crate) fn compute_line_starts(source: &str) -> Vec<usize> {
    let bytes = source.as_bytes();
    let mut starts = vec![0];
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            i += if bytes.get(i + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            starts.push(i);
        } else if bytes[i] == b'\n' {
            i += 1;
            starts.push(i);
        } else {
            i += 1;
        }
    }
    starts
}

impl<'a> Utf16Index<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        Self {
            source,
            starts: Cow::Owned(compute_line_starts(source)),
        }
    }

    pub(crate) fn with_starts(source: &'a str, starts: &'a [usize]) -> Self {
        Self {
            source,
            starts: Cow::Borrowed(starts),
        }
    }

    pub(crate) fn byte_to_position(&self, offset: usize) -> Position {
        let offset = clamp_char_boundary(self.source, offset);
        let line_idx = self
            .starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let line_start = self.starts[line_idx];
        let character: usize = self.source[line_start..offset]
            .chars()
            .map(char::len_utf16)
            .sum();
        Position {
            line: line_idx as u32,
            character: character as u32,
        }
    }

    pub(crate) fn position_to_byte(&self, pos: Position) -> usize {
        let line_idx = (pos.line as usize).min(self.starts.len().saturating_sub(1));
        let line_start = self.starts[line_idx];
        let raw_end = self
            .starts
            .get(line_idx + 1)
            .copied()
            .unwrap_or(self.source.len());
        let line_end = trim_line_ending(&self.source[line_start..raw_end]) + line_start;
        let target = pos.character as usize;
        let mut utf16 = 0usize;
        for (byte_offset, ch) in self.source[line_start..line_end].char_indices() {
            if utf16 >= target {
                return line_start + byte_offset;
            }
            let width = ch.len_utf16();
            if utf16 + width > target {
                return line_start + byte_offset;
            }
            utf16 += width;
        }
        line_end
    }

    pub(crate) fn span_to_range(&self, start: usize, end: usize) -> Range {
        let start = clamp_char_boundary(self.source, start);
        let end = clamp_char_boundary(self.source, end.max(start));
        Range {
            start: self.byte_to_position(start),
            end: self.byte_to_position(end),
        }
    }

    pub(crate) fn diagnostic_range(&self, start: usize, end: usize) -> Range {
        let start = clamp_char_boundary(self.source, start);
        let mut end = clamp_char_boundary(self.source, end.max(start));
        if start == end
            && let Some(ch) = self.source[start..].chars().next()
            && ch != '\n'
            && ch != '\r'
        {
            end = start + ch.len_utf8();
        }
        Range {
            start: self.byte_to_position(start),
            end: self.byte_to_position(end),
        }
    }
}

fn trim_line_ending(line: &str) -> usize {
    let bytes = line.as_bytes();
    let mut len = bytes.len();
    if len > 0 && bytes[len - 1] == b'\n' {
        len -= 1;
    }
    if len > 0 && bytes[len - 1] == b'\r' {
        len -= 1;
    }
    len
}

fn clamp_char_boundary(source: &str, mut offset: usize) -> usize {
    if offset > source.len() {
        offset = source.len();
    }
    while offset > 0 && !source.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_ascii_japanese_emoji_and_crlf() {
        let doc = "abc\r\n日本語🦀x\r\nend";
        let idx = Utf16Index::new(doc);

        assert_eq!(
            idx.byte_to_position(0),
            Position {
                line: 0,
                character: 0
            }
        );
        // Line 1 starts after "abc\r\n" (5 bytes).
        let jp_start = 5;
        let crab_start = jp_start + "日本語".len();
        let x_start = crab_start + "🦀".len();
        assert_eq!(
            idx.byte_to_position(crab_start),
            Position {
                line: 1,
                character: 3
            }
        );
        assert_eq!(
            idx.byte_to_position(x_start),
            Position {
                line: 1,
                character: 5
            }
        );

        assert_eq!(
            idx.position_to_byte(Position {
                line: 1,
                character: 3
            }),
            crab_start
        );
        // Mid-surrogate snaps to start of emoji.
        assert_eq!(
            idx.position_to_byte(Position {
                line: 1,
                character: 4
            }),
            crab_start
        );
        assert_eq!(
            idx.position_to_byte(Position {
                line: 1,
                character: 5
            }),
            x_start
        );
        // Past end of CRLF line excludes \r\n.
        assert_eq!(
            idx.position_to_byte(Position {
                line: 1,
                character: 99
            }),
            x_start + 1
        );

        // Zero-width diagnostic expands by one character on non-EOL byte.
        assert_eq!(
            idx.diagnostic_range(crab_start, crab_start),
            Range {
                start: Position {
                    line: 1,
                    character: 3
                },
                end: Position {
                    line: 1,
                    character: 5
                }
            }
        );
    }

    #[test]
    fn maps_standalone_cr_and_mixed_line_endings() {
        let doc = "alpha\rbeta\r\ngamma\nδ🦀";
        let idx = Utf16Index::new(doc);

        assert_eq!(
            idx.byte_to_position(6),
            Position {
                line: 1,
                character: 0
            }
        );
        assert_eq!(
            idx.position_to_byte(Position {
                line: 1,
                character: 2
            }),
            8
        );
        assert_eq!(
            idx.byte_to_position(12),
            Position {
                line: 2,
                character: 0
            }
        );
        let emoji_start = "alpha\rbeta\r\ngamma\nδ".len();
        assert_eq!(
            idx.byte_to_position(emoji_start),
            Position {
                line: 3,
                character: 1
            }
        );
        assert_eq!(
            idx.position_to_byte(Position {
                line: 3,
                character: 3
            }),
            doc.len()
        );
        // Past end of standalone CR line excludes \r.
        assert_eq!(
            idx.position_to_byte(Position {
                line: 0,
                character: 99
            }),
            5
        );
    }
}

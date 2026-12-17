// SPDX-License-Identifier: MIT OR Apache-2.0

use std::io::{self, BufRead, Write};

use serde_json::Value;

const MAX_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_HEADER_LINE_BYTES: usize = 8 * 1024;
const MAX_HEADERS: usize = 32;

pub(crate) enum IncomingMessage {
    Valid(Value),
    ParseError(String),
}

fn read_bounded_line(reader: &mut impl BufRead, buf: &mut Vec<u8>) -> io::Result<usize> {
    buf.clear();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(buf.len());
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take_len = pos + 1;
            if buf.len() + take_len > MAX_HEADER_LINE_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "LSP header line exceeds 8 KiB",
                ));
            }
            buf.extend_from_slice(&available[..take_len]);
            reader.consume(take_len);
            return Ok(buf.len());
        }
        if buf.len() + available.len() > MAX_HEADER_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "LSP header line exceeds 8 KiB",
            ));
        }
        let n = available.len();
        buf.extend_from_slice(available);
        reader.consume(n);
    }
}

pub(crate) fn read_message(reader: &mut impl BufRead) -> io::Result<Option<IncomingMessage>> {
    let mut content_length: Option<usize> = None;
    let mut line_bytes = Vec::new();
    let mut saw_header = false;
    let mut header_count = 0usize;

    loop {
        let read = read_bounded_line(reader, &mut line_bytes)?;
        if read == 0 {
            if !saw_header {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "unexpected EOF inside LSP headers",
            ));
        }
        saw_header = true;
        let line = std::str::from_utf8(&line_bytes)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 LSP header line"))?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        header_count += 1;
        if header_count > MAX_HEADERS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "too many LSP headers",
            ));
        }
        if let Some((name, value)) = trimmed.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            if content_length.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "duplicate Content-Length header",
                ));
            }
            let parsed = value.trim().parse::<usize>().map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid Content-Length header: {error}"),
                )
            })?;
            content_length = Some(parsed);
        }
    }

    let length = content_length.ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "missing Content-Length header")
    })?;
    if length > MAX_MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("LSP message exceeds {MAX_MESSAGE_BYTES} bytes"),
        ));
    }

    let mut payload = vec![0u8; length];
    reader.read_exact(&mut payload)?;
    match serde_json::from_slice(&payload) {
        Ok(value) => Ok(Some(IncomingMessage::Valid(value))),
        Err(error) => Ok(Some(IncomingMessage::ParseError(format!(
            "invalid JSON-RPC payload: {error}"
        )))),
    }
}

pub(crate) fn write_message(writer: &mut impl Write, message: &Value) -> io::Result<()> {
    let payload = serde_json::to_vec(message).map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("failed to serialize JSON-RPC message: {error}"),
        )
    })?;
    write!(writer, "Content-Length: {}\r\n\r\n", payload.len())?;
    writer.write_all(&payload)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use std::io::BufReader;

    use super::*;

    #[test]
    fn read_message_enforces_header_limits_and_reports_parse_errors() {
        let oversized_header = format!(
            "X-Pad: {}\r\nContent-Length: 2\r\n\r\n{{}}",
            "a".repeat(9000)
        );
        let mut reader = BufReader::new(oversized_header.as_bytes());
        assert!(read_message(&mut reader).is_err());

        let too_many_headers = format!("{}Content-Length: 2\r\n\r\n{{}}", "X-A: 1\r\n".repeat(40));
        let mut reader = BufReader::new(too_many_headers.as_bytes());
        assert!(read_message(&mut reader).is_err());

        let duplicate_cl = "Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}";
        let mut reader = BufReader::new(duplicate_cl.as_bytes());
        assert!(read_message(&mut reader).is_err());

        let bad_json = "Content-Length: 3\r\n\r\n{{{";
        let mut reader = BufReader::new(bad_json.as_bytes());
        assert!(matches!(
            read_message(&mut reader).unwrap(),
            Some(IncomingMessage::ParseError(_))
        ));
    }
}

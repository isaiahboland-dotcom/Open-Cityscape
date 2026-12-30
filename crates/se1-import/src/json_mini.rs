//! Minimal self-contained RFC 8259 JSON parser and pretty-printer.

use std::fmt::Write as _;

use crate::{Error, Result};

/// Dynamic JSON value tree.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    pub fn as_object(&self) -> Option<&[(String, JsonValue)]> {
        match self {
            JsonValue::Object(entries) => Some(entries),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            JsonValue::Number(n) if n.is_finite() => {
                let r = *n as i64;
                if (r as f64 - n).abs() < f64::EPSILON {
                    Some(r)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            JsonValue::Number(n) if n.is_finite() && *n >= 0.0 => {
                let r = *n as u64;
                if (r as f64 - n).abs() < f64::EPSILON {
                    Some(r)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn err(&self, msg: impl Into<String>) -> Error {
        Error::new(self.pos, msg)
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next_byte(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn expect_literal(&mut self, lit: &[u8]) -> Result<()> {
        let start = self.pos;
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(Error::new(
                start,
                format!("expected literal '{}'", String::from_utf8_lossy(lit)),
            ))
        }
    }

    fn parse_hex4(&mut self) -> Result<u16> {
        let start = self.pos;
        let slice = self
            .bytes
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| Error::new(start, "incomplete \\uXXXX escape"))?;
        let s = std::str::from_utf8(slice)
            .map_err(|_| Error::new(start, "invalid UTF-8 in \\uXXXX escape"))?;
        let val = u16::from_str_radix(s, 16)
            .map_err(|_| Error::new(start, format!("invalid hex escape '\\u{s}'")))?;
        self.pos += 4;
        Ok(val)
    }

    fn parse_string(&mut self) -> Result<String> {
        let start = self.pos;
        if self.next_byte() != Some(b'"') {
            return Err(Error::new(start, "expected '\"'"));
        }
        let mut out = String::new();
        loop {
            let b = self
                .next_byte()
                .ok_or_else(|| Error::new(start, "unterminated string"))?;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self
                        .next_byte()
                        .ok_or_else(|| self.err("unterminated escape sequence"))?;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u1 = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&u1) {
                                // UTF-16 surrogate pair
                                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                    return Err(self.err("expected low surrogate \\uXXXX"));
                                }
                                self.pos += 2;
                                let u2 = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&u2) {
                                    return Err(self.err("invalid low surrogate code unit"));
                                }
                                let code =
                                    0x10000 + (((u1 as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                                let ch = char::from_u32(code)
                                    .ok_or_else(|| self.err("invalid Unicode scalar"))?;
                                out.push(ch);
                            } else if let Some(ch) = char::from_u32(u1 as u32) {
                                out.push(ch);
                            } else {
                                return Err(self.err("unpaired surrogate code unit"));
                            }
                        }
                        other => {
                            return Err(self.err(format!("invalid escape '\\{}'", other as char)));
                        }
                    }
                }
                0x00..=0x1F => {
                    return Err(self.err(format!("unescaped control character 0x{b:02X}")));
                }
                b if b < 0x80 => out.push(b as char),
                first => {
                    // Decode UTF-8 multibyte sequence.
                    let width = if (first & 0xE0) == 0xC0 {
                        2
                    } else if (first & 0xF0) == 0xE0 {
                        3
                    } else if (first & 0xF8) == 0xF0 {
                        4
                    } else {
                        return Err(self.err("invalid UTF-8 lead byte in string"));
                    };
                    let seq_start = self.pos - 1;
                    let seq_end = seq_start + width;
                    let slice = self
                        .bytes
                        .get(seq_start..seq_end)
                        .ok_or_else(|| Error::new(seq_start, "truncated UTF-8 sequence"))?;
                    let s = std::str::from_utf8(slice)
                        .map_err(|_| Error::new(seq_start, "invalid UTF-8 in string"))?;
                    out.push_str(s);
                    self.pos = seq_end;
                }
            }
        }
    }

    fn parse_number(&mut self) -> Result<f64> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
            }
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(Error::new(start, "invalid number")),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digit after decimal point"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.err("expected digit in exponent"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| Error::new(start, "invalid UTF-8 in number"))?;
        let val: f64 = s
            .parse()
            .map_err(|_| Error::new(start, format!("invalid number '{s}'")))?;
        if !val.is_finite() {
            return Err(Error::new(start, format!("non-finite number '{s}'")));
        }
        Ok(val)
    }

    fn parse_array(&mut self) -> Result<Vec<JsonValue>> {
        let start = self.pos;
        self.pos += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(items);
        }
        loop {
            self.skip_ws();
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.next_byte() {
                Some(b',') => continue,
                Some(b']') => return Ok(items),
                _ => return Err(Error::new(start, "expected ',' or ']' in array")),
            }
        }
    }

    fn parse_object(&mut self) -> Result<Vec<(String, JsonValue)>> {
        let start = self.pos;
        self.pos += 1; // '{'
        self.skip_ws();
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(entries);
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.err("expected string key in object"));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.next_byte() != Some(b':') {
                return Err(self.err("expected ':' after object key"));
            }
            self.skip_ws();
            let val = self.parse_value()?;
            entries.push((key, val));
            self.skip_ws();
            match self.next_byte() {
                Some(b',') => continue,
                Some(b'}') => return Ok(entries),
                _ => return Err(Error::new(start, "expected ',' or '}' in object")),
            }
        }
    }

    fn parse_value(&mut self) -> Result<JsonValue> {
        self.skip_ws();
        match self.peek() {
            Some(b'n') => {
                self.expect_literal(b"null")?;
                Ok(JsonValue::Null)
            }
            Some(b't') => {
                self.expect_literal(b"true")?;
                Ok(JsonValue::Bool(true))
            }
            Some(b'f') => {
                self.expect_literal(b"false")?;
                Ok(JsonValue::Bool(false))
            }
            Some(b'"') => Ok(JsonValue::Str(self.parse_string()?)),
            Some(b'[') => Ok(JsonValue::Array(self.parse_array()?)),
            Some(b'{') => Ok(JsonValue::Object(self.parse_object()?)),
            Some(b'-' | b'0'..=b'9') => Ok(JsonValue::Number(self.parse_number()?)),
            Some(b) => Err(self.err(format!("unexpected character '{}'", b as char))),
            None => Err(self.err("unexpected EOF while parsing JSON")),
        }
    }
}

/// Parses a JSON string into a [`JsonValue`].
pub fn parse_json(input: &str) -> Result<JsonValue> {
    let mut p = Parser::new(input);
    let val = p.parse_value()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(p.err("unexpected trailing content after JSON value"));
    }
    Ok(val)
}

/// Appends a properly escaped JSON string literal (including surrounding quotes).
pub fn write_json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn format_number(out: &mut String, n: f64) {
    if !n.is_finite() {
        out.push_str("null");
    } else if n.fract() == 0.0 && n.abs() < (u64::MAX as f64) {
        if n < 0.0 {
            let _ = write!(out, "{}", n as i64);
        } else {
            let _ = write!(out, "{}", n as u64);
        }
    } else {
        let _ = write!(out, "{n}");
    }
}

fn write_value_pretty(out: &mut String, val: &JsonValue, indent: usize) {
    match val {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(n) => format_number(out, *n),
        JsonValue::Str(s) => write_json_string(out, s),
        JsonValue::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            let all_primitives = items.iter().all(|v| {
                matches!(
                    v,
                    JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_)
                )
            });
            if all_primitives {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    write_value_pretty(out, item, indent);
                }
                out.push(']');
                return;
            }
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                for _ in 0..indent + 2 {
                    out.push(' ');
                }
                write_value_pretty(out, item, indent + 2);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..indent {
                out.push(' ');
            }
            out.push(']');
        }
        JsonValue::Object(entries) => {
            if entries.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for (i, (k, v)) in entries.iter().enumerate() {
                for _ in 0..indent + 2 {
                    out.push(' ');
                }
                write_json_string(out, k);
                out.push_str(": ");
                write_value_pretty(out, v, indent + 2);
                if i + 1 < entries.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..indent {
                out.push(' ');
            }
            out.push('}');
        }
    }
}

/// Serializes a [`JsonValue`] to pretty-printed JSON with a trailing newline.
#[allow(dead_code)]
pub fn to_json_pretty(val: &JsonValue) -> String {
    let mut out = String::new();
    write_value_pretty(&mut out, val, 0);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_json_round_trip_escapes_and_numbers() {
        let val = JsonValue::Object(vec![
            (
                "surface".to_string(),
                JsonValue::Str("\\\\Moebius\\Isi4 \"quoted\"".to_string()),
            ),
            ("flag".to_string(), JsonValue::Bool(true)),
            ("nothing".to_string(), JsonValue::Null),
            ("int".to_string(), JsonValue::Number(42.0)),
            ("neg".to_string(), JsonValue::Number(-0.375)),
            (
                "arr".to_string(),
                JsonValue::Array(vec![JsonValue::Number(0.0), JsonValue::Number(1.0)]),
            ),
        ]);
        let s = to_json_pretty(&val);
        let parsed = parse_json(&s).unwrap();
        assert_eq!(parsed, val);
    }

    #[test]
    fn test_json_scientific_and_unicode() {
        let parsed = parse_json(r#"{"e": 1.5e-3, "s": "a\nb\tc\/d\u0041"}"#).unwrap();
        assert!((parsed.get("e").unwrap().as_f64().unwrap() - 0.0015).abs() < 1e-12);
        assert_eq!(parsed.get("s").unwrap().as_str().unwrap(), "a\nb\tc/dA");
    }

    #[test]
    fn test_json_errors() {
        assert!(parse_json("").is_err());
        assert!(parse_json("{bad}").is_err());
        assert!(parse_json(r#"[1, 2,]"#).is_err());
        assert!(parse_json(r#"123 trailing"#).is_err());
        assert!(parse_json(r#""unterminated"#).is_err());
    }
}

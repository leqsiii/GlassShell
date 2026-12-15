//! Minimal, dependency-free, depth-limited JSON parser for GitHub API payloads.

use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(HashMap<String, JsonValue>),
}

impl JsonValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(n) if *n >= 0.0 => Some(*n as u64),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(a) => Some(a.as_slice()),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&HashMap<String, JsonValue>> {
        match self {
            Self::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.as_object().and_then(|o| o.get(key))
    }
}

pub fn parse_json(input: &str) -> Result<JsonValue, String> {
    let mut parser = Parser {
        bytes: input.as_bytes(),
        pos: 0,
    };
    let val = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos < parser.bytes.len() {
        return Err(format!("Unexpected trailing data at byte {}", parser.pos));
    }
    Ok(val)
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, String> {
        if depth > 64 {
            return Err("JSON nesting depth exceeded".to_string());
        }
        self.skip_ws();
        let Some(b) = self.peek() else {
            return Err("Unexpected end of JSON".to_string());
        };
        match b {
            b'n' => {
                self.expect_bytes(b"null")?;
                Ok(JsonValue::Null)
            }
            b't' => {
                self.expect_bytes(b"true")?;
                Ok(JsonValue::Bool(true))
            }
            b'f' => {
                self.expect_bytes(b"false")?;
                Ok(JsonValue::Bool(false))
            }
            b'"' => Ok(JsonValue::String(self.parse_string()?)),
            b'[' => self.parse_array(depth + 1),
            b'{' => self.parse_object(depth + 1),
            b'-' | b'0'..=b'9' => self.parse_number(),
            other => Err(format!(
                "Unexpected byte '{}' at {}",
                other as char, self.pos
            )),
        }
    }

    fn expect_bytes(&mut self, lit: &[u8]) -> Result<(), String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("Invalid literal at {}", self.pos))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.next() != Some(b'"') {
            return Err("Expected '\"'".to_string());
        }
        let mut out = String::new();
        while let Some(b) = self.next() {
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self.next().ok_or("Unterminated escape")?;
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
                            let code = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                if !self.bytes[self.pos..].starts_with(b"\\u") {
                                    return Err(
                                        "Unpaired UTF-16 high surrogate in JSON string".to_string()
                                    );
                                }
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err(format!(
                                        "Invalid UTF-16 low surrogate 0x{low:04X} following high surrogate"
                                    ));
                                }
                                let combined = 0x10000
                                    + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                let ch = char::from_u32(combined).ok_or_else(|| {
                                    "Invalid combined Unicode scalar value".to_string()
                                })?;
                                out.push(ch);
                            } else if (0xDC00..=0xDFFF).contains(&code) {
                                return Err(format!(
                                    "Unpaired UTF-16 low surrogate 0x{code:04X} in JSON string"
                                ));
                            } else if let Some(ch) = char::from_u32(code as u32) {
                                out.push(ch);
                            }
                        }
                        other => {
                            return Err(format!("Invalid escape \\{}", other as char));
                        }
                    }
                }
                byte if byte < 0x80 => out.push(byte as char),
                first => {
                    // Decode UTF-8 sequence starting at `first`
                    let start = self.pos - 1;
                    let width = if first & 0xE0 == 0xC0 {
                        2
                    } else if first & 0xF0 == 0xE0 {
                        3
                    } else if first & 0xF8 == 0xF0 {
                        4
                    } else {
                        return Err("Invalid UTF-8 byte in JSON string".to_string());
                    };
                    if start + width > self.bytes.len() {
                        return Err("Truncated UTF-8 in JSON string".to_string());
                    }
                    let slice = std::str::from_utf8(&self.bytes[start..start + width])
                        .map_err(|_| "Invalid UTF-8 in JSON string".to_string())?;
                    out.push_str(slice);
                    self.pos = start + width;
                }
            }
        }
        Err("Unterminated JSON string".to_string())
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("Truncated \\uXXXX escape".to_string());
        }
        let s = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "Invalid \\uXXXX".to_string())?;
        self.pos += 4;
        u16::from_str_radix(s, 16).map_err(|_| "Invalid hex in \\uXXXX".to_string())
    }

    fn parse_number(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while let Some(b'0'..=b'9') = self.peek() {
            self.pos += 1;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "Invalid number".to_string())?;
        let n = s
            .parse::<f64>()
            .map_err(|e| format!("Invalid number '{s}': {e}"))?;
        if !n.is_finite() {
            return Err(format!("JSON number overflow (non-finite): '{s}'"));
        }
        Ok(JsonValue::Number(n))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.pos += 1; // '['
        let mut arr = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(arr));
        }
        loop {
            arr.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.next() {
                Some(b',') => continue,
                Some(b']') => return Ok(JsonValue::Array(arr)),
                _ => return Err("Expected ',' or ']' in array".to_string()),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.pos += 1; // '{'
        let mut map = HashMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.next() != Some(b':') {
                return Err("Expected ':' in object".to_string());
            }
            let val = self.parse_value(depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.next() {
                Some(b',') => continue,
                Some(b'}') => return Ok(JsonValue::Object(map)),
                _ => return Err("Expected ',' or '}' in object".to_string()),
            }
        }
    }
}

fn push_escaped_json_string(s: &str, out: &mut String) {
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
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_json_pretty(val: &JsonValue, indent: usize, out: &mut String) {
    match val {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(n) => {
            if !n.is_finite() {
                out.push_str("null");
            } else if n.fract() == 0.0 && *n >= (i64::MIN as f64) && *n <= (i64::MAX as f64) {
                use std::fmt::Write;
                let _ = write!(out, "{}", *n as i64);
            } else {
                use std::fmt::Write;
                let _ = write!(out, "{n}");
            }
        }
        JsonValue::String(s) => push_escaped_json_string(s, out),
        JsonValue::Array(arr) => {
            if arr.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (i, item) in arr.iter().enumerate() {
                for _ in 0..(indent + 2) {
                    out.push(' ');
                }
                write_json_pretty(item, indent + 2, out);
                if i + 1 < arr.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..indent {
                out.push(' ');
            }
            out.push(']');
        }
        JsonValue::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push_str("{\n");
            for (i, k) in keys.iter().enumerate() {
                for _ in 0..(indent + 2) {
                    out.push(' ');
                }
                push_escaped_json_string(k, out);
                out.push_str(": ");
                if let Some(v) = map.get(*k) {
                    write_json_pretty(v, indent + 2, out);
                }
                if i + 1 < keys.len() {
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

/// Serializes any `JsonValue` into deterministic pretty-printed RFC 8259 JSON.
pub fn to_json_string_pretty(val: &JsonValue) -> String {
    let mut out = String::new();
    write_json_pretty(val, 0, &mut out);
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_json_roundtrip_handles_escapes_numbers_and_nested_values() {
        let mut inner = HashMap::new();
        inner.insert(
            "id".to_string(),
            JsonValue::String("clock\n\"test\"\\".to_string()),
        );
        inner.insert("order".to_string(), JsonValue::Number(2.0));
        inner.insert("enabled".to_string(), JsonValue::Bool(true));
        inner.insert("extra".to_string(), JsonValue::Null);
        let mut root = HashMap::new();
        root.insert("schema_version".to_string(), JsonValue::Number(1.0));
        root.insert(
            "modules".to_string(),
            JsonValue::Array(vec![JsonValue::Object(inner)]),
        );

        let val = JsonValue::Object(root);
        let serialized = to_json_string_pretty(&val);
        assert!(serialized.contains("\"schema_version\": 1"));
        assert!(serialized.contains("\"order\": 2"));
        let reparsed = parse_json(&serialized).unwrap();
        assert_eq!(val, reparsed);
    }

    #[test]
    fn parses_github_release_payload() {
        let src = r#"[
          {
            "tag_name": "v1.0.0",
            "prerelease": false,
            "draft": false,
            "published_at": "2026-12-06T12:00:00Z",
            "body": "Initial release\n\u2022 Portable ZIP",
            "assets": [
              {
                "name": "GlassShell-v1.0.0-Windows-x64-Portable.zip",
                "size": 2500000,
                "browser_download_url": "https://github.com/leqsiii/GlassShell/releases/download/v1.0.0/GlassShell-v1.0.0-Windows-x64-Portable.zip"
              }
            ]
          }
        ]"#;
        let val = parse_json(src).unwrap();
        let arr = val.as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(
            arr[0].get("tag_name").and_then(|v| v.as_str()),
            Some("v1.0.0")
        );
        assert_eq!(
            arr[0].get("prerelease").and_then(|v| v.as_bool()),
            Some(false)
        );
        let assets = arr[0].get("assets").unwrap().as_array().unwrap();
        assert_eq!(
            assets[0].get("size").and_then(|v| v.as_u64()),
            Some(2500000)
        );
    }

    #[test]
    fn json_surrogate_validation_decodes_valid_and_rejects_broken_pairs() {
        let ok = parse_json(r#""\uD83D\uDE00""#).unwrap();
        assert_eq!(ok.as_str(), Some("😀"));

        // Low surrogate < 0xDC00 (previously underflowed and panicked)
        assert!(parse_json(r#""\uD800\u0041""#).is_err());
        // Low surrogate > 0xDFFF
        assert!(parse_json(r#""\uD800\uE000""#).is_err());
        // Unpaired high surrogate
        assert!(parse_json(r#""\uD800""#).is_err());
        // Unpaired low surrogate
        assert!(parse_json(r#""\uDC00""#).is_err());
    }
}

//! Bounded JSON parser and serializer.
//!
//! The parser accepts strict JSON with hard limits on input size, nesting
//! depth, string length, object keys and node count. It rejects duplicate
//! object keys and non-finite numbers. Errors carry a byte offset.

use std::fmt;

/// Maximum accepted JSON input in bytes (1 MiB).
pub const MAX_INPUT_BYTES: usize = 1_048_576;
/// Maximum nesting depth.
pub const MAX_DEPTH: usize = 64;
/// Maximum decoded string length in bytes.
pub const MAX_STRING_BYTES: usize = 65_536;
/// Maximum number of values (nodes) in one document.
pub const MAX_NODES: usize = 200_000;
/// Maximum keys in one object.
pub const MAX_OBJECT_KEYS: usize = 256;
/// Maximum elements in one array.
pub const MAX_ARRAY_ELEMENTS: usize = 50_000;

/// JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Null.
    Null,
    /// Boolean.
    Bool(bool),
    /// Finite number.
    Number(f64),
    /// UTF-8 string.
    String(String),
    /// Array.
    Array(Vec<Value>),
    /// Object preserving insertion order.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// Type name for error messages.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "boolean",
            Self::Number(_) => "number",
            Self::String(_) => "string",
            Self::Array(_) => "array",
            Self::Object(_) => "object",
        }
    }

    /// Object lookup.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Self::Object(entries) => entries
                .iter()
                .find(|(candidate, _)| candidate == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// Mutable object lookup.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        match self {
            Self::Object(entries) => entries
                .iter_mut()
                .find(|(candidate, _)| candidate == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// Array element.
    pub fn index(&self, index: usize) -> Option<&Value> {
        match self {
            Self::Array(values) => values.get(index),
            _ => None,
        }
    }

    /// Number value.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    /// Integer value, if exactly representable.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Number(value)
                if value.fract() == 0.0
                    && *value >= i64::MIN as f64
                    && *value <= i64::MAX as f64 =>
            {
                Some(*value as i64)
            }
            _ => None,
        }
    }

    /// U32 identifier, rejecting negatives and non-integers.
    pub fn as_u32(&self) -> Option<u32> {
        self.as_i64().and_then(|value| u32::try_from(value).ok())
    }

    /// Boolean value.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// String value.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    /// Array value.
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    /// Object entries.
    pub fn as_object(&self) -> Option<&[(String, Value)]> {
        match self {
            Self::Object(entries) => Some(entries),
            _ => None,
        }
    }

    /// Builder for an object from key/value pairs.
    pub fn object(entries: impl IntoIterator<Item = (impl Into<String>, Value)>) -> Self {
        Self::Object(
            entries
                .into_iter()
                .map(|(key, value)| (key.into(), value))
                .collect(),
        )
    }

    /// Number constructor from an integer.
    pub fn int(value: i64) -> Self {
        Self::Number(value as f64)
    }

    /// Number constructor from a float; non-finite values become null.
    pub fn number(value: f64) -> Self {
        if value.is_finite() {
            Self::Number(value)
        } else {
            Self::Null
        }
    }
}

/// Parser or serializer error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    /// Byte offset in the input, or zero for serializer errors.
    pub offset: usize,
    /// Human-readable message.
    pub message: String,
}

impl JsonError {
    fn new(offset: usize, message: impl Into<String>) -> Self {
        Self {
            offset,
            message: message.into(),
        }
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "JSON error at byte {}: {}", self.offset, self.message)
    }
}

impl std::error::Error for JsonError {}

/// Parse a UTF-8 string as JSON.
pub fn parse(input: &str) -> Result<Value, JsonError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(JsonError::new(0, "input exceeds size limit"));
    }
    let mut parser = Parser {
        bytes: input.as_bytes(),
        input,
        position: 0,
        nodes: 0,
    };
    parser.skip_whitespace();
    let value = parser.parse_value(0)?;
    parser.skip_whitespace();
    if parser.position != parser.bytes.len() {
        return Err(JsonError::new(parser.position, "trailing data"));
    }
    Ok(value)
}

/// Parse bytes as UTF-8 JSON.
pub fn parse_bytes(input: &[u8]) -> Result<Value, JsonError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(JsonError::new(0, "input exceeds size limit"));
    }
    let text =
        std::str::from_utf8(input).map_err(|_| JsonError::new(0, "input is not valid UTF-8"))?;
    parse(text)
}

/// Serialize compactly.
pub fn to_string(value: &Value) -> String {
    let mut output = String::new();
    write_value(&mut output, value);
    output
}

/// Serialize with two-space indentation.
pub fn to_string_pretty(value: &Value) -> String {
    let mut output = String::new();
    write_pretty(&mut output, value, 0);
    output
}

fn indent(output: &mut String, depth: usize) {
    for _ in 0..depth {
        output.push_str("  ");
    }
}

fn write_pretty(output: &mut String, value: &Value, depth: usize) {
    match value {
        Value::Array(values) if !values.is_empty() => {
            output.push_str("[\n");
            for (index, entry) in values.iter().enumerate() {
                indent(output, depth + 1);
                write_pretty(output, entry, depth + 1);
                if index + 1 != values.len() {
                    output.push(',');
                }
                output.push('\n');
            }
            indent(output, depth);
            output.push(']');
        }
        Value::Object(entries) if !entries.is_empty() => {
            output.push_str("{\n");
            for (index, (key, entry)) in entries.iter().enumerate() {
                indent(output, depth + 1);
                write_string(output, key);
                output.push_str(": ");
                write_pretty(output, entry, depth + 1);
                if index + 1 != entries.len() {
                    output.push(',');
                }
                output.push('\n');
            }
            indent(output, depth);
            output.push('}');
        }
        _ => write_value(output, value),
    }
}

fn write_value(output: &mut String, value: &Value) {
    match value {
        Value::Null => output.push_str("null"),
        Value::Bool(true) => output.push_str("true"),
        Value::Bool(false) => output.push_str("false"),
        Value::Number(number) => {
            if number.is_finite() {
                if number.fract() == 0.0 && number.abs() < 9.0e15 {
                    output.push_str(&format!("{}", *number as i64));
                } else {
                    output.push_str(&format!("{number}"));
                }
            } else {
                output.push_str("null");
            }
        }
        Value::String(text) => write_string(output, text),
        Value::Array(values) => {
            output.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_value(output, value);
            }
            output.push(']');
        }
        Value::Object(entries) => {
            output.push('{');
            for (index, (key, value)) in entries.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_string(output, key);
                output.push(':');
                write_value(output, value);
            }
            output.push('}');
        }
    }
}

fn write_string(output: &mut String, text: &str) {
    output.push('"');
    for character in text.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{08}' => output.push_str("\\b"),
            '\u{0C}' => output.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                output.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => output.push(c),
        }
    }
    output.push('"');
}

struct Parser<'a> {
    bytes: &'a [u8],
    input: &'a str,
    position: usize,
    nodes: usize,
}

impl<'a> Parser<'a> {
    fn error<T>(&self, message: impl Into<String>) -> Result<T, JsonError> {
        Err(JsonError::new(self.position, message))
    }

    fn skip_whitespace(&mut self) {
        while let Some(byte) = self.bytes.get(self.position) {
            if matches!(byte, b' ' | b'\n' | b'\r' | b'\t') {
                self.position += 1;
            } else {
                break;
            }
        }
    }

    fn count_node(&mut self) -> Result<(), JsonError> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return self.error("too many values");
        }
        Ok(())
    }

    fn parse_value(&mut self, depth: usize) -> Result<Value, JsonError> {
        if depth > MAX_DEPTH {
            return self.error("maximum depth exceeded");
        }
        self.count_node()?;
        let byte = match self.bytes.get(self.position) {
            Some(byte) => *byte,
            None => return self.error("unexpected end of input"),
        };
        match byte {
            b'n' => {
                self.literal(b"null")?;
                Ok(Value::Null)
            }
            b't' => {
                self.literal(b"true")?;
                Ok(Value::Bool(true))
            }
            b'f' => {
                self.literal(b"false")?;
                Ok(Value::Bool(false))
            }
            b'"' => self.parse_string().map(Value::String),
            b'[' => self.parse_array(depth + 1),
            b'{' => self.parse_object(depth + 1),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => self.error("unexpected character"),
        }
    }

    fn literal(&mut self, expected: &[u8]) -> Result<(), JsonError> {
        if self.bytes[self.position..].starts_with(expected) {
            self.position += expected.len();
            Ok(())
        } else {
            self.error("invalid literal")
        }
    }

    fn parse_array(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.position += 1;
        self.skip_whitespace();
        let mut values = Vec::new();
        if self.bytes.get(self.position) == Some(&b']') {
            self.position += 1;
            return Ok(Value::Array(values));
        }
        loop {
            if values.len() >= MAX_ARRAY_ELEMENTS {
                return self.error("array too long");
            }
            self.skip_whitespace();
            values.push(self.parse_value(depth)?);
            self.skip_whitespace();
            match self.bytes.get(self.position) {
                Some(b',') => {
                    self.position += 1;
                }
                Some(b']') => {
                    self.position += 1;
                    break;
                }
                _ => return self.error("expected ',' or ']'"),
            }
        }
        Ok(Value::Array(values))
    }

    fn parse_object(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.position += 1;
        self.skip_whitespace();
        let mut entries: Vec<(String, Value)> = Vec::new();
        if self.bytes.get(self.position) == Some(&b'}') {
            self.position += 1;
            return Ok(Value::Object(entries));
        }
        loop {
            if entries.len() >= MAX_OBJECT_KEYS {
                return self.error("object has too many keys");
            }
            self.skip_whitespace();
            if self.bytes.get(self.position) != Some(&b'"') {
                return self.error("expected object key");
            }
            let key = self.parse_string()?;
            if entries.iter().any(|(candidate, _)| candidate == &key) {
                return self.error("duplicate object key");
            }
            self.skip_whitespace();
            if self.bytes.get(self.position) != Some(&b':') {
                return self.error("expected ':'");
            }
            self.position += 1;
            self.skip_whitespace();
            let value = self.parse_value(depth)?;
            entries.push((key, value));
            self.skip_whitespace();
            match self.bytes.get(self.position) {
                Some(b',') => {
                    self.position += 1;
                }
                Some(b'}') => {
                    self.position += 1;
                    break;
                }
                _ => return self.error("expected ',' or '}'"),
            }
        }
        Ok(Value::Object(entries))
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        self.position += 1;
        let mut output = String::new();
        loop {
            let byte = match self.bytes.get(self.position) {
                Some(byte) => *byte,
                None => return self.error("unterminated string"),
            };
            match byte {
                b'"' => {
                    self.position += 1;
                    return Ok(output);
                }
                b'\\' => {
                    self.position += 1;
                    self.parse_escape(&mut output)?;
                }
                0..=0x1f => return self.error("control character in string"),
                _ => {
                    let rest = &self.input[self.position..];
                    let character = match rest.chars().next() {
                        Some(character) => character,
                        None => return self.error("unterminated string"),
                    };
                    output.push(character);
                    self.position += character.len_utf8();
                }
            }
            if output.len() > MAX_STRING_BYTES {
                return self.error("string too long");
            }
        }
    }

    fn parse_escape(&mut self, output: &mut String) -> Result<(), JsonError> {
        let byte = match self.bytes.get(self.position) {
            Some(byte) => *byte,
            None => return self.error("unterminated escape"),
        };
        self.position += 1;
        match byte {
            b'"' => output.push('"'),
            b'\\' => output.push('\\'),
            b'/' => output.push('/'),
            b'b' => output.push('\u{08}'),
            b'f' => output.push('\u{0C}'),
            b'n' => output.push('\n'),
            b'r' => output.push('\r'),
            b't' => output.push('\t'),
            b'u' => {
                let first = self.parse_hex4()?;
                let codepoint = if (0xD800..=0xDBFF).contains(&first) {
                    if self.bytes.get(self.position) != Some(&b'\\')
                        || self.bytes.get(self.position + 1) != Some(&b'u')
                    {
                        return self.error("high surrogate without low surrogate");
                    }
                    self.position += 2;
                    let second = self.parse_hex4()?;
                    if !(0xDC00..=0xDFFF).contains(&second) {
                        return self.error("invalid low surrogate");
                    }
                    let combined =
                        0x10000 + (((first as u32 - 0xD800) << 10) | (second as u32 - 0xDC00));
                    match char::from_u32(combined) {
                        Some(character) => character,
                        None => return self.error("invalid unicode escape"),
                    }
                } else if (0xDC00..=0xDFFF).contains(&first) {
                    return self.error("unexpected low surrogate");
                } else {
                    match char::from_u32(first as u32) {
                        Some(character) => character,
                        None => return self.error("invalid unicode escape"),
                    }
                };
                output.push(codepoint);
            }
            _ => return self.error("invalid escape"),
        }
        Ok(())
    }

    fn parse_hex4(&mut self) -> Result<u16, JsonError> {
        if self.position + 4 > self.bytes.len() {
            return self.error("truncated unicode escape");
        }
        let mut value: u16 = 0;
        for _ in 0..4 {
            let byte = self.bytes[self.position];
            self.position += 1;
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return self.error("invalid hex digit"),
            };
            value = (value << 4) | digit as u16;
        }
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<Value, JsonError> {
        let start = self.position;
        if self.bytes.get(self.position) == Some(&b'-') {
            self.position += 1;
        }
        match self.bytes.get(self.position) {
            Some(b'0') => {
                self.position += 1;
                if matches!(self.bytes.get(self.position), Some(b'0'..=b'9')) {
                    return self.error("leading zero in number");
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.bytes.get(self.position), Some(b'0'..=b'9')) {
                    self.position += 1;
                }
            }
            _ => return self.error("invalid number"),
        }
        if self.bytes.get(self.position) == Some(&b'.') {
            self.position += 1;
            if !matches!(self.bytes.get(self.position), Some(b'0'..=b'9')) {
                return self.error("fraction requires digits");
            }
            while matches!(self.bytes.get(self.position), Some(b'0'..=b'9')) {
                self.position += 1;
            }
        }
        if matches!(self.bytes.get(self.position), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.bytes.get(self.position), Some(b'+' | b'-')) {
                self.position += 1;
            }
            if !matches!(self.bytes.get(self.position), Some(b'0'..=b'9')) {
                return self.error("exponent requires digits");
            }
            while matches!(self.bytes.get(self.position), Some(b'0'..=b'9')) {
                self.position += 1;
            }
        }
        let text = &self.input[start..self.position];
        let value: f64 = match text.parse() {
            Ok(value) => value,
            Err(_) => return self.error("invalid number"),
        };
        if !value.is_finite() {
            return self.error("number is not finite");
        }
        Ok(Value::Number(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_scalars_and_containers() {
        assert_eq!(parse("null").expect("json"), Value::Null);
        assert_eq!(parse("true").expect("json"), Value::Bool(true));
        assert_eq!(parse("-12.5e2").expect("json"), Value::Number(-1250.0));
        let value = parse(r#"{"a":[1,2,{"b":"x"}],"c":false}"#).expect("json");
        assert_eq!(
            value
                .get("a")
                .and_then(|a| a.index(0))
                .and_then(Value::as_f64),
            Some(1.0)
        );
        assert_eq!(
            value
                .get("a")
                .and_then(|a| a.index(2))
                .and_then(|o| o.get("b"))
                .and_then(Value::as_str),
            Some("x")
        );
        assert_eq!(value.get("c").and_then(Value::as_bool), Some(false));
    }

    #[test]
    fn string_escapes_decode_and_encode() {
        let value = parse(r#""a\nb\t\"c\"\\\u00e9\u2603""#).expect("json");
        assert_eq!(value.as_str(), Some("a\nb\t\"c\"\\é☃"));
        let encoded = to_string(&value);
        let round = parse(&encoded).expect("round");
        assert_eq!(round, value);
    }

    #[test]
    fn surrogate_pair_decodes() {
        let value = parse(r#""\ud83d\ude00""#).expect("json");
        assert_eq!(value.as_str(), Some("😀"));
    }

    #[test]
    fn rejects_malformed_documents() {
        let cases = [
            "",
            "{",
            "[1,",
            "{\"a\":}",
            "{\"a\" 1}",
            "[1 2]",
            "tru",
            "nul",
            "\"unterminated",
            "01",
            "1.",
            "1e",
            "+1",
            "--1",
            "{\"a\":1}x",
            "\"\\q\"",
            "\"\\ud800\"",
            "\"\\udc00\"",
            "[,]",
            "{\"a\":1,\"a\":2}",
            "\"\\u12\"",
            "\"a\u{0}b\"",
            "NaN",
            "Infinity",
        ];
        for case in cases {
            assert!(parse(case).is_err(), "should reject {case:?}");
        }
    }

    #[test]
    fn rejects_non_utf8() {
        assert!(parse_bytes(&[b'"', 0xff, b'"']).is_err());
    }

    #[test]
    fn depth_is_limited() {
        let deeply_nested = "[".repeat(MAX_DEPTH + 10);
        assert!(parse(&deeply_nested).is_err());
        let at_limit = format!("{}{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
        assert!(parse(&at_limit).is_ok());
    }

    #[test]
    fn size_is_limited() {
        let big = format!("\"{}\"", "x".repeat(MAX_INPUT_BYTES + 1));
        assert!(parse(&big).is_err());
        let big_string = format!("\"{}\"", "x".repeat(MAX_STRING_BYTES + 1));
        assert!(parse(&big_string).is_err());
    }

    #[test]
    fn nodes_are_limited() {
        let array = format!(
            "[{}]",
            std::iter::repeat("0")
                .take(MAX_NODES + 10)
                .collect::<Vec<_>>()
                .join(",")
        );
        // Input size limit usually catches this first; either way it must fail.
        assert!(parse(&array).is_err());
    }

    #[test]
    fn serializer_round_trips_and_escapes() {
        let value = Value::object([
            ("number", Value::number(1.25)),
            ("integer", Value::int(7)),
            ("text", Value::String("line\n\ttab\"quote\\".to_string())),
            ("array", Value::Array(vec![Value::Null, Value::Bool(true)])),
        ]);
        let encoded = to_string(&value);
        assert!(encoded.contains("line\\n"));
        assert_eq!(parse(&encoded).expect("round"), value);
        assert_eq!(to_string(&Value::number(f64::NAN)), "null");
        let pretty = to_string_pretty(&value);
        assert!(pretty.contains("\n  \"number\": 1.25"));
        assert_eq!(parse(&pretty).expect("pretty round trip"), value);
    }

    #[test]
    fn accessors_are_strict() {
        let value = parse(r#"{"u":4294967295,"neg":-1,"frac":1.5,"big":1e30}"#).expect("json");
        assert_eq!(value.get("u").and_then(Value::as_u32), Some(u32::MAX));
        assert_eq!(value.get("neg").and_then(Value::as_u32), None);
        assert_eq!(value.get("frac").and_then(Value::as_u32), None);
        assert_eq!(value.get("big").and_then(Value::as_i64), None);
        assert_eq!(value.type_name(), "object");
        assert!(Value::Null.as_object().is_none());
    }

    #[test]
    fn mutable_lookup() {
        let mut value = parse(r#"{"a":1}"#).expect("json");
        if let Some(entry) = value.get_mut("a") {
            *entry = Value::int(2);
        }
        assert_eq!(value.get("a").and_then(Value::as_i64), Some(2));
    }

    #[test]
    fn deterministic_thousand_malformed() {
        // Generate malformed documents deterministically and assert the parser
        // never panics and always returns either a value or a typed error.
        let alphabet = b"{}[],:\"\\ntf0123456789.eE+- xyz";
        let mut state = 0x1234_5678_9abc_def0u64;
        for _ in 0..1_000 {
            let mut document = String::new();
            for _ in 0..24 {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let index = (state as usize) % alphabet.len();
                document.push(alphabet[index] as char);
            }
            let _ = parse(&document);
        }
    }
}

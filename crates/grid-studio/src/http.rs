//! Minimal HTTP/1.1 request parsing and response writing.
//!
//! Only the subset needed by the Studio is supported: one request per
//! connection, `Content-Length` bodies, no chunked transfer encoding, no
//! upgrades. Header count, header bytes, request-target length and body size
//! are all bounded.

use std::io::{self, Read, Write};

use crate::json::{self, Value};

/// Maximum request head (request line plus headers) in bytes.
pub const MAX_HEAD_BYTES: usize = 32_768;
/// Maximum request-target length.
pub const MAX_TARGET_BYTES: usize = 4_096;
/// Maximum body size in bytes (2 MiB).
pub const MAX_BODY_BYTES: usize = 2_097_152;
/// Maximum header count.
pub const MAX_HEADERS: usize = 100;
/// Maximum method length.
pub const MAX_METHOD_BYTES: usize = 16;

/// HTTP error with a suggested status code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpError {
    /// Suggested response status.
    pub status: u16,
    /// Safe diagnostic message.
    pub message: String,
}

impl HttpError {
    fn new(status: u16, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {}: {}", self.status, self.message)
    }
}

impl std::error::Error for HttpError {}

/// Parsed request.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// Uppercase method.
    pub method: String,
    /// Path without query.
    pub path: String,
    /// Raw query string without `?`.
    pub query: String,
    /// Header pairs preserving order; names are lowercased.
    pub headers: Vec<(String, String)>,
    /// Body bytes.
    pub body: Vec<u8>,
}

impl Request {
    /// Case-insensitive header lookup.
    pub fn header(&self, name: &str) -> Option<&str> {
        let lowered = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(candidate, _)| candidate == &lowered)
            .map(|(_, value)| value.as_str())
    }

    /// Query parameter, percent-decoded.
    pub fn query_param(&self, name: &str) -> Option<String> {
        for pair in self.query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            if key == name {
                return Some(percent_decode(value));
            }
        }
        None
    }

    /// Parse the body as UTF-8 JSON.
    pub fn json_body(&self) -> Result<Value, HttpError> {
        if self.body.is_empty() {
            return Err(HttpError::new(400, "empty JSON body"));
        }
        if self.body.len() > json::MAX_INPUT_BYTES {
            return Err(HttpError::new(413, "JSON body too large"));
        }
        json::parse_bytes(&self.body).map_err(|error| HttpError::new(400, error.to_string()))
    }
}

/// Read one request from a stream.
pub fn read_request<R: Read>(reader: &mut R) -> Result<Request, HttpError> {
    let mut buffer = Vec::with_capacity(8_192);
    let mut chunk = [0u8; 4_096];
    let header_end;
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|error| HttpError::new(400, format!("read failed: {error}")))?;
        if read == 0 {
            return Err(HttpError::new(400, "connection closed before headers"));
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_HEAD_BYTES {
            return Err(HttpError::new(431, "request head too large"));
        }
        if let Some(position) = find_header_end(&buffer) {
            header_end = position;
            break;
        }
    }
    let head = std::str::from_utf8(&buffer[..header_end])
        .map_err(|_| HttpError::new(400, "request head is not UTF-8"))?;
    let mut lines = head.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| HttpError::new(400, "missing request line"))?;
    let mut parts = request_line.split(' ');
    let method = parts
        .next()
        .ok_or_else(|| HttpError::new(400, "missing method"))?;
    let target = parts
        .next()
        .ok_or_else(|| HttpError::new(400, "missing request target"))?;
    let version = parts
        .next()
        .ok_or_else(|| HttpError::new(400, "missing HTTP version"))?;
    if parts.next().is_some() {
        return Err(HttpError::new(400, "invalid request line"));
    }
    if method.len() > MAX_METHOD_BYTES
        || method.is_empty()
        || !method.bytes().all(|byte| byte.is_ascii_uppercase())
    {
        return Err(HttpError::new(405, "invalid method"));
    }
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(HttpError::new(505, "unsupported HTTP version"));
    }
    if target.len() > MAX_TARGET_BYTES || !target.starts_with('/') {
        return Err(HttpError::new(400, "invalid request target"));
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if headers.len() >= MAX_HEADERS {
            return Err(HttpError::new(431, "too many headers"));
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| HttpError::new(400, "malformed header"))?;
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(HttpError::new(400, "invalid header name"));
        }
        let value = value.trim();
        if value.len() > 8_192 || value.chars().any(|c| c.is_control()) {
            return Err(HttpError::new(400, "invalid header value"));
        }
        headers.push((name.to_ascii_lowercase(), value.to_string()));
    }
    if headers.iter().any(|(name, _)| name == "transfer-encoding") {
        return Err(HttpError::new(501, "transfer encoding not supported"));
    }
    let content_length = match headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .map(|(_, value)| value)
    {
        Some(value) => value
            .parse::<usize>()
            .map_err(|_| HttpError::new(400, "invalid content length"))?,
        None => 0,
    };
    if content_length > MAX_BODY_BYTES {
        return Err(HttpError::new(413, "body too large"));
    }
    let mut body = Vec::with_capacity(content_length);
    let already = buffer.len().saturating_sub(header_end + 4);
    if already > content_length {
        return Err(HttpError::new(400, "body exceeds content length"));
    }
    body.extend_from_slice(&buffer[header_end + 4..]);
    while body.len() < content_length {
        let read = reader
            .read(&mut chunk)
            .map_err(|error| HttpError::new(400, format!("body read failed: {error}")))?;
        if read == 0 {
            return Err(HttpError::new(400, "connection closed during body"));
        }
        body.extend_from_slice(&chunk[..read]);
        if body.len() > content_length {
            return Err(HttpError::new(400, "body exceeds content length"));
        }
    }
    Ok(Request {
        method: method.to_string(),
        path: path.to_string(),
        query: query.to_string(),
        headers,
        body,
    })
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

/// Response with an optional fixed body.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    /// Status code.
    pub status: u16,
    /// Content type.
    pub content_type: &'static str,
    /// Extra headers.
    pub headers: Vec<(String, String)>,
    /// Fixed body, or `None` for a streaming response.
    pub body: Option<Vec<u8>>,
}

impl Response {
    /// Construct a fixed response.
    pub fn new(status: u16, content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            status,
            content_type,
            headers: Vec::new(),
            body: Some(body),
        }
    }

    /// JSON response.
    pub fn json(status: u16, value: &Value) -> Self {
        Self::new(
            status,
            "application/json; charset=utf-8",
            json::to_string(value).into_bytes(),
        )
    }

    /// Plain text response.
    pub fn text(status: u16, text: impl Into<String>) -> Self {
        Self::new(
            status,
            "text/plain; charset=utf-8",
            text.into().into_bytes(),
        )
    }

    /// Error response with a JSON message.
    pub fn error(status: u16, message: impl Into<String>) -> Self {
        Self::json(
            status,
            &Value::object([
                ("error", Value::String(message.into())),
                ("status", Value::int(status as i64)),
            ]),
        )
    }

    /// Empty response.
    pub fn empty(status: u16) -> Self {
        Self::new(status, "text/plain; charset=utf-8", Vec::new())
    }

    /// Streaming response head (no Content-Length; connection closes).
    pub fn streaming(status: u16, content_type: &'static str) -> Self {
        Self {
            status,
            content_type,
            headers: vec![("Connection".to_string(), "close".to_string())],
            body: None,
        }
    }

    /// Add a header.
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Write status line, headers and (for fixed responses) body.
    pub fn write<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        self.write_head(writer)?;
        if let Some(body) = &self.body {
            writer.write_all(body)?;
        }
        writer.flush()
    }

    /// Write status line and headers only.
    pub fn write_head<W: Write>(&self, writer: &mut W) -> io::Result<()> {
        let mut head = String::with_capacity(256);
        head.push_str(&format!(
            "HTTP/1.1 {} {}\r\n",
            self.status,
            status_text(self.status)
        ));
        head.push_str(&format!("Content-Type: {}\r\n", self.content_type));
        if let Some(body) = &self.body {
            head.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        head.push_str("X-Content-Type-Options: nosniff\r\n");
        head.push_str("Cache-Control: no-store\r\n");
        head.push_str("Referrer-Policy: no-referrer\r\n");
        for (name, value) in &self.headers {
            head.push_str(name);
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
        if self.body.is_some() {
            head.push_str("Connection: close\r\n");
        }
        head.push_str("\r\n");
        writer.write_all(head.as_bytes())?;
        writer.flush()
    }
}

/// Standard reason phrase.
pub fn status_text(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Unknown",
    }
}

/// Decode `%XX` escapes and `+` in a query component.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                output.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let high = hex_value(bytes[index + 1]);
                let low = hex_value(bytes[index + 2]);
                match (high, low) {
                    (Some(high), Some(low)) => {
                        output.push((high << 4) | low);
                        index += 3;
                    }
                    _ => {
                        output.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                output.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn parse(bytes: &[u8]) -> Result<Request, HttpError> {
        read_request(&mut Cursor::new(bytes.to_vec()))
    }

    #[test]
    fn parses_get_and_query() {
        let request =
            parse(b"GET /api/state?token=abc%20d&x=1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
                .expect("request");
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/api/state");
        assert_eq!(request.query_param("token").as_deref(), Some("abc d"));
        assert_eq!(request.query_param("x").as_deref(), Some("1"));
        assert_eq!(request.header("HOST"), Some("127.0.0.1"));
        assert!(request.body.is_empty());
    }

    #[test]
    fn parses_json_post_body() {
        let raw = b"POST /api/control HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 7\r\n\r\n{\"a\":1}";
        let request = parse(raw).expect("request");
        assert_eq!(request.body, b"{\"a\":1}");
        assert_eq!(
            request
                .json_body()
                .expect("json")
                .get("a")
                .and_then(Value::as_i64),
            Some(1)
        );
    }

    #[test]
    fn rejects_bad_requests() {
        let cases: &[&[u8]] = &[
            b"",
            b"GET\r\n\r\n",
            b"get / HTTP/1.1\r\n\r\n",
            b"GET / HTTP/2.0\r\n\r\n",
            b"GET / HTTP/1.1\r\nBad Header: x\r\n\r\n",
            b"GET / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            b"GET / HTTP/1.1\r\nContent-Length: nope\r\n\r\n",
            b"GET / HTTP/1.1\r\nContent-Length: 5\r\n\r\nabc",
            b"GET relative HTTP/1.1\r\n\r\n",
        ];
        for case in cases {
            assert!(
                parse(case).is_err(),
                "should reject {:?}",
                String::from_utf8_lossy(case)
            );
        }
    }

    #[test]
    fn rejects_oversized_head_and_body() {
        let head = format!(
            "GET / HTTP/1.1\r\nX: {}\r\n\r\n",
            "a".repeat(MAX_HEAD_BYTES)
        );
        assert_eq!(parse(head.as_bytes()).expect_err("too big").status, 431);
        let request = format!(
            "POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY_BYTES + 1
        );
        assert_eq!(parse(request.as_bytes()).expect_err("too big").status, 413);
    }

    #[test]
    fn response_writes_headers_and_body() {
        let mut bytes = Vec::new();
        Response::json(200, &Value::object([("ok", Value::Bool(true))]))
            .write(&mut bytes)
            .expect("write");
        let text = String::from_utf8(bytes).expect("utf8");
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Length: 11\r\n"));
        assert!(text.ends_with("{\"ok\":true}"));
    }

    #[test]
    fn streaming_response_has_no_length() {
        let mut bytes = Vec::new();
        Response::streaming(200, "text/event-stream")
            .write_head(&mut bytes)
            .expect("write");
        let text = String::from_utf8(bytes).expect("utf8");
        assert!(!text.contains("Content-Length"));
        assert!(text.contains("Connection: close"));
    }

    #[test]
    fn percent_decoding_is_robust() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("a+b"), "a b");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%"), "%");
        assert_eq!(percent_decode("%ff"), "\u{fffd}");
    }

    #[test]
    fn status_texts_exist() {
        for code in [200, 400, 401, 404, 413, 500, 505] {
            assert_ne!(status_text(code), "Unknown");
        }
        assert_eq!(status_text(299), "Unknown");
    }
}

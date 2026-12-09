//! Transport-boundary tests: oversized and unsupported HTTP inputs are
//! rejected without killing the server.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use grid_model::demo;
use grid_studio::server::{start, ServerConfig, ServerHandle};

fn server() -> ServerHandle {
    start(
        demo::two_bus().expect("demo"),
        ServerConfig {
            port: 0,
            open_browser: false,
            token: Some("transport-token-0123456789abcdef".to_string()),
        },
    )
    .expect("server")
}

fn raw(handle: &ServerHandle, text: &str) -> String {
    let mut stream = TcpStream::connect(handle.addr()).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    stream.write_all(text.as_bytes()).expect("write");
    let mut response = String::new();
    let _ = stream.read_to_string(&mut response);
    response
}

fn state(handle: &ServerHandle) -> String {
    raw(
        handle,
        &format!(
            "GET /api/state HTTP/1.1\r\nX-Grid-Token: {}\r\n\r\n",
            handle.token()
        ),
    )
}

#[test]
fn oversized_head_is_rejected_with_431() {
    let handle = server();
    let response = raw(
        &handle,
        &format!(
            "GET / HTTP/1.1\r\nX-Padding: {}\r\n\r\n",
            "x".repeat(40_000)
        ),
    );
    assert!(response.starts_with("HTTP/1.1 431"), "{response}");
    assert!(state(&handle).starts_with("HTTP/1.1 200 OK"));
    handle.shutdown();
}

#[test]
fn oversized_declared_body_is_rejected_with_413() {
    let handle = server();
    let response = raw(
        &handle,
        "POST /api/solve HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n",
    );
    assert!(response.starts_with("HTTP/1.1 413"), "{response}");
    assert!(state(&handle).starts_with("HTTP/1.1 200 OK"));
    handle.shutdown();
}

#[test]
fn unsupported_transfer_and_versions_get_typed_statuses() {
    let handle = server();
    let chunked = raw(
        &handle,
        "POST /api/solve HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
    );
    assert!(chunked.starts_with("HTTP/1.1 501"), "{chunked}");
    let version = raw(&handle, "GET / HTTP/2.0\r\n\r\n");
    assert!(version.starts_with("HTTP/1.1 505"), "{version}");
    assert!(state(&handle).starts_with("HTTP/1.1 200 OK"));
    handle.shutdown();
}

#[test]
fn malformed_header_names_are_rejected() {
    let handle = server();
    let response = raw(&handle, "GET / HTTP/1.1\r\nBad Header: value\r\n\r\n");
    assert!(response.starts_with("HTTP/1.1 400"), "{response}");
    handle.shutdown();
}

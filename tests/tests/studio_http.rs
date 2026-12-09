//! Headless Studio session integration: authenticated API, scenario scripts,
//! network replacement and concurrent clients.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use grid_model::demo;
use grid_studio::json::{self, Value};
use grid_studio::network_json;
use grid_studio::server::{start, ServerConfig, ServerHandle};

fn server() -> ServerHandle {
    start(
        demo::three_bus().expect("demo"),
        ServerConfig {
            port: 0,
            open_browser: false,
            token: Some("integration-token-0123456789abcdef".to_string()),
        },
    )
    .expect("server")
}

fn request(
    handle: &ServerHandle,
    method: &str,
    path: &str,
    body: Option<&str>,
    authorize: bool,
) -> String {
    let mut stream = TcpStream::connect(handle.addr()).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let body = body.unwrap_or("");
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n",
        body.len()
    );
    if authorize {
        request.push_str(&format!("X-Grid-Token: {}\r\n", handle.token()));
    }
    if !body.is_empty() {
        request.push_str("Content-Type: application/json\r\n");
    }
    request.push_str("\r\n");
    request.push_str(body);
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    response
}

fn body(response: &str) -> &str {
    response
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("")
}

#[test]
fn authenticated_state_and_concurrent_readers() {
    let handle = server();
    assert!(handle.addr().ip().is_loopback());
    assert!(handle.token().len() >= 16);
    let unauthorized = request(&handle, "GET", "/api/state", None, false);
    assert!(unauthorized.starts_with("HTTP/1.1 401"));
    assert!(!unauthorized.contains(handle.token()));
    // Query-string auth is reserved for the SSE endpoint.
    let query_only = request(
        &handle,
        "GET",
        &format!("/api/state?token={}", handle.token()),
        None,
        false,
    );
    assert!(query_only.starts_with("HTTP/1.1 401"));
    let authorized = request(&handle, "GET", "/api/state", None, true);
    assert!(authorized.starts_with("HTTP/1.1 200 OK"));
    let state = json::parse(body(&authorized)).expect("state JSON");
    assert_eq!(
        state.get("format").and_then(Value::as_str),
        Some("grid-state/1")
    );

    let addr = handle.addr();
    let token = handle.token().to_string();
    let mut threads = Vec::new();
    for _ in 0..4 {
        let token = token.clone();
        threads.push(std::thread::spawn(move || {
            let mut stream = TcpStream::connect(addr).expect("connect");
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
            let request = format!("GET /api/state HTTP/1.1\r\nX-Grid-Token: {token}\r\n\r\n");
            stream.write_all(request.as_bytes()).expect("write");
            let mut response = String::new();
            stream.read_to_string(&mut response).expect("read");
            assert!(response.starts_with("HTTP/1.1 200 OK"));
        }));
    }
    for thread in threads {
        thread.join().expect("thread");
    }
    handle.shutdown();
}

#[test]
fn scenario_script_runs_over_http() {
    let handle = server();
    let network = network_json::to_string(&demo::three_bus().expect("demo"));
    let scenario = format!(
        r#"{{"format":"grid-scenario/1","network":{network},"steps":[
            {{"action":"trip_line","id":1}},
            {{"action":"dispatch","demand_mw":150}},
            {{"action":"frequency","load_step_mw":5,"duration_s":1,"dt_s":0.01}},
            {{"action":"contingency","include_generators":false,"max_contingencies":50}}
        ]}}"#
    );
    let response = request(&handle, "POST", "/api/scenario", Some(&scenario), true);
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    let state = json::parse(body(&response)).expect("state");
    let scenario = state.get("scenario").expect("scenario report");
    assert_eq!(scenario.get("errors").and_then(Value::as_i64), Some(0));
    assert_eq!(
        scenario
            .get("steps")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(4)
    );
    let dispatch = state.get("dispatch").expect("dispatch report");
    assert_eq!(
        dispatch.get("status").and_then(Value::as_str),
        Some("optimal")
    );
    assert!(state
        .get("frequency")
        .is_some_and(|value| !matches!(value, Value::Null)));
    assert!(state
        .get("contingency")
        .is_some_and(|value| !matches!(value, Value::Null)));
    handle.shutdown();
}

#[test]
fn network_replacement_validates_and_resets_studies() {
    let handle = server();
    let two_bus = network_json::to_string(&demo::two_bus().expect("demo"));
    let response = request(&handle, "POST", "/api/network", Some(&two_bus), true);
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    let state = json::parse(body(&response)).expect("state");
    assert_eq!(
        state
            .get("network")
            .and_then(|network| network.get("buses"))
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(2)
    );
    assert!(state
        .get("dispatch")
        .is_some_and(|value| matches!(value, Value::Null)));
    let invalid = r#"{"format":"grid-network/1","buses":[]}"#;
    let response = request(&handle, "POST", "/api/network", Some(invalid), true);
    assert!(response.starts_with("HTTP/1.1 400"));
    let still_alive = request(&handle, "GET", "/api/state", None, true);
    assert!(still_alive.starts_with("HTTP/1.1 200 OK"));
    handle.shutdown();
}

#[test]
fn malformed_control_body_is_rejected_without_killing_server() {
    let handle = server();
    let response = request(
        &handle,
        "POST",
        "/api/control",
        Some(r#"{"action":"trip_line","id":"one"}"#),
        true,
    );
    assert!(response.starts_with("HTTP/1.1 400"));
    let response = request(&handle, "GET", "/api/state", None, true);
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    handle.shutdown();
}

#[test]
fn demo_endpoint_and_static_assets_work_offline() {
    let handle = server();
    let index = request(&handle, "GET", "/", None, false);
    assert!(index.starts_with("HTTP/1.1 200 OK"));
    assert!(body(&index).contains("GRID"));
    let response = request(
        &handle,
        "POST",
        "/api/demo",
        Some(r#"{"name":"five_bus"}"#),
        true,
    );
    assert!(response.starts_with("HTTP/1.1 200 OK"));
    let state = json::parse(body(&response)).expect("state");
    assert_eq!(
        state
            .get("network")
            .and_then(|network| network.get("buses"))
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(5)
    );
    handle.shutdown();
}

//! Loopback HTTP/SSE server for the Studio.
//!
//! Security posture: bind only to IPv4 loopback, require a per-process random
//! bearer token on every API and event request, cap connections, request heads
//! and bodies, and never serve files from disk. Static assets are compiled in.

use std::fs::File;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use grid_model::Network;

use crate::assets;
use crate::http::{self, Request, Response};
use crate::json::Value;
use crate::network_json;
use crate::sse::{EventHub, SseEvent};
use crate::state::{ApiError, StudioState};

/// Maximum concurrent connections (including SSE streams).
pub const MAX_CONNECTIONS: usize = 32;
/// Accept-loop poll interval.
const ACCEPT_POLL: Duration = Duration::from_millis(5);
/// Socket read/write timeout.
const SOCKET_TIMEOUT: Duration = Duration::from_secs(10);
/// SSE heartbeat interval.
const SSE_HEARTBEAT: Duration = Duration::from_secs(10);

/// Server configuration.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Port; zero requests an ephemeral port.
    pub port: u16,
    /// Open the default browser after binding.
    pub open_browser: bool,
    /// Explicit token for tests; generated when absent.
    pub token: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: 0,
            open_browser: true,
            token: None,
        }
    }
}

/// Startup error.
#[derive(Debug)]
pub enum ServerError {
    /// Socket or thread setup failed.
    Io(std::io::Error),
    /// State or configuration was rejected.
    State(String),
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "server I/O: {error}"),
            Self::State(message) => write!(f, "server state: {message}"),
        }
    }
}

impl std::error::Error for ServerError {}

impl From<std::io::Error> for ServerError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

struct Shared {
    state: Mutex<StudioState>,
    hub: Mutex<EventHub>,
    token: String,
    running: Arc<AtomicBool>,
    active: AtomicUsize,
}

/// Running server handle.
pub struct ServerHandle {
    addr: SocketAddr,
    token: String,
    running: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl ServerHandle {
    /// Bound address.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Authentication token.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Authenticated launch URL.
    pub fn url(&self) -> String {
        format!("http://{}/?token={}", self.addr, self.token)
    }

    /// Ask the accept loop to stop. Handler threads finish independently.
    pub fn shutdown(&self) {
        self.running.store(false, Ordering::SeqCst);
    }

    /// Wait for the accept loop to exit. Call [`ServerHandle::shutdown`] from
    /// another owner to stop it, or terminate the process.
    pub fn wait(mut self) {
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }

    /// Shut down and wait for the accept loop to exit.
    pub fn shutdown_and_wait(mut self) {
        self.shutdown();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.shutdown();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Start the server on a background thread.
pub fn start(network: Network, config: ServerConfig) -> Result<ServerHandle, ServerError> {
    let state = StudioState::new(network).map_err(|error| ServerError::State(error.to_string()))?;
    let token = match config.token {
        Some(token) => {
            if token.len() < 16 || token.len() > 256 {
                return Err(ServerError::State(
                    "authentication token must be 16..=256 bytes".to_string(),
                ));
            }
            token
        }
        None => generate_token(),
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, config.port))?;
    listener.set_nonblocking(true)?;
    let addr = listener.local_addr()?;
    let running = Arc::new(AtomicBool::new(true));
    let shared = Arc::new(Shared {
        state: Mutex::new(state),
        hub: Mutex::new(EventHub::new()),
        token: token.clone(),
        running: Arc::clone(&running),
        active: AtomicUsize::new(0),
    });
    let accept_shared = Arc::clone(&shared);
    let join = thread::Builder::new()
        .name("grid-accept".to_string())
        .spawn(move || accept_loop(listener, accept_shared))
        .map_err(ServerError::Io)?;
    if config.open_browser {
        open_browser(&format!("http://{}/?token={}", addr, token));
    }
    Ok(ServerHandle {
        addr,
        token,
        running,
        join: Some(join),
    })
}

/// Run until the process is terminated.
pub fn run_blocking(network: Network, config: ServerConfig) -> Result<(), ServerError> {
    let handle = start(network, config)?;
    handle.wait();
    Ok(())
}

fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    while shared.running.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                if shared.active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                    let _ = stream.set_nodelay(true);
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
                    let mut bounded = stream;
                    let _ = Response::error(503, "connection limit reached").write(&mut bounded);
                    continue;
                }
                shared.active.fetch_add(1, Ordering::SeqCst);
                let handler_shared = Arc::clone(&shared);
                let guard_shared = Arc::clone(&shared);
                let spawn = thread::Builder::new()
                    .name("grid-http".to_string())
                    .stack_size(512 * 1024)
                    .spawn(move || {
                        let _guard = ActiveGuard(guard_shared);
                        let result = catch_unwind(AssertUnwindSafe(|| {
                            handle_connection(stream, handler_shared)
                        }));
                        if result.is_err() {
                            // The process stays alive and the socket closes.
                        }
                    });
                if spawn.is_err() {
                    shared.active.fetch_sub(1, Ordering::SeqCst);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_POLL);
            }
            Err(_) => {
                thread::sleep(ACCEPT_POLL);
            }
        }
    }
}

struct ActiveGuard(Arc<Shared>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

fn handle_connection(mut stream: TcpStream, shared: Arc<Shared>) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(SOCKET_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SOCKET_TIMEOUT));
    let request = match http::read_request(&mut stream) {
        Ok(request) => request,
        Err(error) => {
            let _ = Response::error(error.status, error.message).write(&mut stream);
            return;
        }
    };
    if request.path == "/events" {
        handle_events(stream, &shared, &request);
        return;
    }
    let response = route(&shared, &request);
    let _ = response.write(&mut stream);
}

fn handle_events(mut stream: TcpStream, shared: &Arc<Shared>, request: &Request) {
    if request.method != "GET" {
        let _ = Response::error(405, "events require GET").write(&mut stream);
        return;
    }
    if !authorized(shared, request, true) {
        let _ = Response::error(401, "missing or invalid token").write(&mut stream);
        return;
    }
    let subscription = {
        let mut hub = lock_hub(shared);
        hub.subscribe()
    };
    let Some((id, receiver)) = subscription else {
        let _ = Response::error(503, "too many event subscribers").write(&mut stream);
        return;
    };
    let response = secure(
        Response::streaming(200, "text/event-stream")
            .with_header("X-Accel-Buffering", "no"),
    );
    if response.write_head(&mut stream).is_err() {
        let mut hub = lock_hub(shared);
        hub.unsubscribe(id);
        return;
    }
    let revision = {
        let state = lock_state(shared);
        state.revision()
    };
    let initial = SseEvent::new("state", format!("{{\"revision\":{revision}}}"));
    if stream.write_all(initial.frame().as_bytes()).is_err() {
        let mut hub = lock_hub(shared);
        hub.unsubscribe(id);
        return;
    }
    let _ = stream.flush();
    loop {
        if !shared.running.load(Ordering::SeqCst) {
            break;
        }
        match receiver.recv_timeout(SSE_HEARTBEAT) {
            Ok(frame) => {
                if stream.write_all(frame.as_bytes()).is_err() {
                    break;
                }
                let _ = stream.flush();
            }
            Err(RecvTimeoutError::Timeout) => {
                if stream
                    .write_all(b"event: ping\ndata: {}\n\n")
                    .is_err()
                {
                    break;
                }
                let _ = stream.flush();
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let mut hub = lock_hub(shared);
    hub.unsubscribe(id);
}

fn route(shared: &Arc<Shared>, request: &Request) -> Response {
    if request.method == "GET" {
        if let Some(asset) = assets::get(&request.path) {
            return secure(Response::new(
                200,
                asset.content_type,
                asset.content.as_bytes().to_vec(),
            ));
        }
    }
    if !request.path.starts_with("/api/") {
        return secure(Response::error(404, "not found"));
    }
    if !authorized(shared, request, false) {
        return secure(
            Response::error(401, "missing or invalid token")
                .with_header("WWW-Authenticate", "Bearer"),
        );
    }
    if !matches!(request.method.as_str(), "GET" | "POST") {
        return secure(
            Response::error(405, "method not allowed").with_header("Allow", "GET, POST"),
        );
    }
    if !known_api(&request.path) {
        return secure(Response::error(404, "unknown API endpoint"));
    }
    if request.method == "GET" && request.path != "/api/state" {
        return secure(Response::error(405, "method not allowed").with_header("Allow", "POST"));
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/api/state") => {
            let state = lock_state(shared);
            secure(Response::json(200, &state.state_value()))
        }
        ("POST", "/api/solve") => mutate(shared, |state| state.solve_now()),
        ("POST", "/api/reset") => mutate(shared, |state| state.reset()),
        ("POST", "/api/control") => match parse_body(request) {
            Ok(body) => mutate(shared, move |state| state.apply_control(&body)),
            Err(response) => response,
        },
        ("POST", "/api/dispatch") => match parse_body(request) {
            Ok(body) => mutate(shared, move |state| state.dispatch_from_json(&body)),
            Err(response) => response,
        },
        ("POST", "/api/contingency") => match parse_body(request) {
            Ok(body) => mutate(shared, move |state| state.contingency_from_json(&body)),
            Err(response) => response,
        },
        ("POST", "/api/frequency") => match parse_body(request) {
            Ok(body) => mutate(shared, move |state| state.frequency_from_json(&body)),
            Err(response) => response,
        },
        ("POST", "/api/network") => match parse_body(request) {
            Ok(body) => {
                let document = body.get("network").unwrap_or(&body);
                match network_json::from_value(document) {
                    Ok(network) => mutate(shared, move |state| state.replace_network(network)),
                    Err(error) => secure(Response::error(400, error.to_string())),
                }
            }
            Err(response) => response,
        },
        ("POST", "/api/scenario") => match parse_body(request) {
            Ok(body) => mutate(shared, move |state| state.run_scenario_json(&body)),
            Err(response) => response,
        },
        ("POST", "/api/demo") => match parse_body(request) {
            Ok(body) => {
                let name = body
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("three_bus")
                    .to_string();
                mutate(shared, move |state| state.load_demo(&name))
            }
            Err(response) => response,
        },
        _ => secure(Response::error(404, "unknown API endpoint")),
    }
}

fn known_api(path: &str) -> bool {
    matches!(
        path,
        "/api/state"
            | "/api/solve"
            | "/api/reset"
            | "/api/control"
            | "/api/dispatch"
            | "/api/contingency"
            | "/api/frequency"
            | "/api/network"
            | "/api/scenario"
            | "/api/demo"
    )
}

fn mutate<F>(shared: &Arc<Shared>, action: F) -> Response
where
    F: FnOnce(&mut StudioState) -> Result<(), ApiError>,
{
    let result = {
        let mut state = lock_state(shared);
        match action(&mut state) {
            Ok(()) => Ok(state.state_value()),
            Err(error) => Err(error),
        }
    };
    match result {
        Ok(value) => {
            broadcast(shared);
            secure(Response::json(200, &value))
        }
        Err(error) => secure(Response::error(error.status(), error.to_string())),
    }
}

fn parse_body(request: &Request) -> Result<Value, Response> {
    if let Some(content_type) = request.header("content-type") {
        if !content_type
            .to_ascii_lowercase()
            .starts_with("application/json")
        {
            return Err(secure(Response::error(
                415,
                "content type must be application/json",
            )));
        }
    }
    match request.json_body() {
        Ok(value) => Ok(value),
        Err(error) => Err(secure(Response::error(error.status, error.message))),
    }
}

fn broadcast(shared: &Arc<Shared>) {
    let revision = {
        let state = lock_state(shared);
        state.revision()
    };
    let event = SseEvent::new("state", format!("{{\"revision\":{revision}}}"));
    let mut hub = lock_hub(shared);
    hub.broadcast(&event);
}

fn secure(response: Response) -> Response {
    response.with_header(
        "Content-Security-Policy",
        "default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    )
}

fn authorized(shared: &Shared, request: &Request, allow_query: bool) -> bool {
    let supplied = request
        .header("x-grid-token")
        .or_else(|| {
            request
                .header("authorization")
                .and_then(|value| value.strip_prefix("Bearer "))
        })
        .map(str::to_string)
        .or_else(|| {
            if allow_query {
                request.query_param("token")
            } else {
                None
            }
        });
    match supplied {
        Some(token) => constant_time_eq(token.as_bytes(), shared.token.as_bytes()),
        None => false,
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right) {
        difference |= a ^ b;
    }
    difference == 0
}

fn lock_state(shared: &Shared) -> std::sync::MutexGuard<'_, StudioState> {
    shared
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_hub(shared: &Shared) -> std::sync::MutexGuard<'_, EventHub> {
    shared
        .hub
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    if let Ok(mut file) = File::open("/dev/urandom") {
        if file.read_exact(&mut bytes).is_ok() {
            return encode_hex(&bytes);
        }
    }
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15)
        ^ (std::process::id() as u64).rotate_left(17)
        ^ 0xd1b5_4a32_d192_ed03;
    if seed == 0 {
        seed = 0x1234_5678_9abc_def0;
    }
    for chunk in bytes.chunks_mut(8) {
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        let value = z.to_le_bytes();
        for (index, byte) in chunk.iter_mut().enumerate() {
            *byte = value[index];
        }
    }
    encode_hex(&bytes)
}

fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn open_browser(url: &str) {
    let spawn = if cfg!(target_os = "macos") {
        Command::new("open").arg(url).spawn()
    } else if cfg!(target_os = "windows") {
        Command::new("cmd").args(["/C", "start", "", url]).spawn()
    } else {
        Command::new("xdg-open").arg(url).spawn()
    };
    let _ = spawn;
}

#[cfg(test)]
mod tests {
    use super::*;
    use grid_model::demo;

    fn test_server() -> ServerHandle {
        start(
            demo::three_bus().expect("demo"),
            ServerConfig {
                port: 0,
                open_browser: false,
                token: Some("test-token-0123456789abcdef".to_string()),
            },
        )
        .expect("server")
    }

    fn raw_request(handle: &ServerHandle, raw: &str) -> String {
        let mut stream = TcpStream::connect(handle.addr()).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        stream.write_all(raw.as_bytes()).expect("write");
        let mut response = String::new();
        let _ = stream.read_to_string(&mut response);
        response
    }

    fn get(handle: &ServerHandle, path: &str, token: Option<&str>) -> String {
        let mut raw = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
        if let Some(token) = token {
            raw.push_str(&format!("X-Grid-Token: {token}\r\n"));
        }
        raw.push_str("\r\n");
        raw_request(handle, &raw)
    }

    fn post(handle: &ServerHandle, path: &str, body: &str) -> String {
        raw_request(
            handle,
            &format!(
                "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Grid-Token: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                handle.token(),
                body.len(),
                body
            ),
        )
    }

    fn body(response: &str) -> &str {
        response.split_once("\r\n\r\n").map(|(_, body)| body).unwrap_or("")
    }

    fn read_until(stream: &mut TcpStream, needle: &str) -> String {
        let mut output = String::new();
        let mut buffer = [0u8; 2048];
        for _ in 0..20 {
            match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    output.push_str(&String::from_utf8_lossy(&buffer[..read]));
                    if output.contains(needle) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        output
    }

    #[test]
    fn serves_index_and_assets_without_external_links() {
        let handle = test_server();
        let response = get(&handle, "/", None);
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(body(&response).contains("GRID"));
        assert!(response.contains("Content-Security-Policy"));
        assert!(!body(&response).contains("cdn."));
        let css = get(&handle, "/app.css", None);
        assert!(css.starts_with("HTTP/1.1 200 OK"));
        assert!(css.contains("text/css"));
        let missing = get(&handle, "/nope", None);
        assert!(missing.starts_with("HTTP/1.1 404"));
        handle.shutdown();
    }

    #[test]
    fn api_requires_token_constant_time_comparison() {
        let handle = test_server();
        let unauthorized = get(&handle, "/api/state", None);
        assert!(unauthorized.starts_with("HTTP/1.1 401"));
        let wrong = get(&handle, "/api/state", Some("wrong-token-0123456789"));
        assert!(wrong.starts_with("HTTP/1.1 401"));
        let authorized = get(&handle, "/api/state", Some(handle.token()));
        assert!(authorized.starts_with("HTTP/1.1 200 OK"));
        let parsed = crate::json::parse(body(&authorized)).expect("state JSON");
        assert_eq!(
            parsed
                .get("network")
                .and_then(|network| network.get("buses"))
                .and_then(Value::as_array)
                .map(<[Value]>::len),
            Some(3)
        );
        handle.shutdown();
    }

    #[test]
    fn control_mutates_and_returns_state() {
        let handle = test_server();
        let response = post(
            &handle,
            "/api/control",
            r#"{"action":"trip_line","id":1}"#,
        );
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{}", response);
        let state = crate::json::parse(body(&response)).expect("state");
        let line = state
            .get("network")
            .and_then(|network| network.get("lines"))
            .and_then(Value::as_array)
            .and_then(|lines| lines.iter().find(|line| line.get("id").and_then(Value::as_i64) == Some(1)))
            .expect("line 1");
        assert_eq!(line.get("status").and_then(Value::as_str), Some("open"));
        let state_after = get(&handle, "/api/state", Some(handle.token()));
        assert!(body(&state_after).contains("\"open\""));
        handle.shutdown();
    }

    #[test]
    fn malformed_requests_are_rejected_cleanly() {
        let handle = test_server();
        let bad = raw_request(&handle, "not http\r\n\r\n");
        assert!(bad.starts_with("HTTP/1.1 400"));
        let bad_json = post(&handle, "/api/control", "{not json");
        assert!(bad_json.starts_with("HTTP/1.1 400"));
        let wrong_method = raw_request(
            &handle,
            &format!(
                "PUT /api/state HTTP/1.1\r\nX-Grid-Token: {}\r\n\r\n",
                handle.token()
            ),
        );
        assert!(wrong_method.starts_with("HTTP/1.1 405"));
        let unknown = get(&handle, "/api/nope", Some(handle.token()));
        assert!(unknown.starts_with("HTTP/1.1 404"));
        // Server remains alive after malformed traffic.
        let alive = get(&handle, "/api/state", Some(handle.token()));
        assert!(alive.starts_with("HTTP/1.1 200 OK"));
        handle.shutdown();
    }

    #[test]
    fn json_content_type_is_enforced() {
        let handle = test_server();
        let response = raw_request(
            &handle,
            &format!(
                "POST /api/control HTTP/1.1\r\nX-Grid-Token: {}\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\n{{}}",
                handle.token()
            ),
        );
        assert!(response.starts_with("HTTP/1.1 415"));
        handle.shutdown();
    }

    #[test]
    fn demo_loading_works() {
        let handle = test_server();
        let response = post(&handle, "/api/demo", r#"{"name":"five_bus"}"#);
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        let state = crate::json::parse(body(&response)).expect("state");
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

    #[test]
    fn sse_stream_sends_revision_events() {
        let handle = test_server();
        let mut stream = TcpStream::connect(handle.addr()).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        stream
            .write_all(
                format!(
                    "GET /events?token={} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                    handle.token()
                )
                .as_bytes(),
            )
            .expect("write");
        let head = read_until(&mut stream, "event: state");
        assert!(head.contains("text/event-stream"));
        assert!(head.contains("event: state"));
        let response = post(&handle, "/api/solve", "{}");
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        let event = read_until(&mut stream, "event: state");
        assert!(event.contains("event: state") || event.contains("event: ping"));
        handle.shutdown();
    }

    #[test]
    fn token_generation_is_hex_and_unique_length() {
        let first = generate_token();
        let second = generate_token();
        assert_eq!(first.len(), 64);
        assert!(first.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }
}

# Server internals

The Studio server is a small HTTP/1.1 and SSE implementation over
`std::net::TcpListener`. It is designed for one local user, not as a general web
server.

## Lifecycle

1. `StudioState::new` validates and solves the initial network, creates the
   protection engine and breaker panel, and records startup.
2. The token is generated (or supplied by tests) and minimally checked.
3. `TcpListener::bind((127.0.0.1, port))` runs; port 0 selects an ephemeral port.
4. The listener is set non-blocking; an accept thread polls every 5 ms.
5. The browser is opened if configured, and the launch URL is returned/printed.
6. `ServerHandle` owns the accept thread. `shutdown` sets an atomic flag;
   `wait` joins; `Drop` performs both.

Handler threads are detached and tracked by an atomic active-connection counter.
They exit when their connection closes or the read/write timeout fires.

## Limits

| Resource | Limit |
|---|---|
| Bind address | IPv4 loopback only |
| Concurrent connections | 32 |
| Request head | 32 KiB |
| Request target | 4 KiB |
| Headers | 100 |
| Body | 2 MiB |
| JSON document | 1 MiB |
| SSE subscribers | 16 |
| SSE channel | 64 frames |
| Connection read/write timeout | 10 s |
| Accept poll | 5 ms |

Requests over the connection cap receive a bounded 503. SSE subscribers over the
cap receive 503. A slow subscriber that fills its channel is evicted on the next
broadcast. Every connection handles exactly one request (HTTP/1.1
`Connection: close`).

## Request handling

- Parse a request head and `Content-Length` body with bounded reads.
- Reject chunked transfer encoding.
- Serve a fixed embedded-asset allow-list or route an API path.
- Require a constant-time token match for API and SSE.
- For API mutations, take the state mutex, invoke one session action, render the
  full state while still holding the lock, release it, then broadcast a revision.
- Write a fixed response with security headers and close.

Static assets are served before authentication because they contain no state.
CSP still applies.

## Concurrency and locks

There are two mutexes: `StudioState` and `EventHub`. They are never held in
reverse order simultaneously:

- mutation: lock state, release, lock hub, broadcast;
- SSE: lock hub to subscribe/unsubscribe, release; lock state for the initial
  revision, release.

Poisoned locks are recovered with `into_inner`; a panic in a handler is caught at
the thread boundary so the process survives, though a panic remains a bug.

## SSE

The handler writes the response head, sends the current revision, then blocks on
the bounded channel with a 10 s timeout. Timeouts write a `ping`. Shutdown or a
failed write ends the stream and unsubscribes. The browser reconnects on failure.

## Security

See [`SECURITY.md`](../SECURITY.md). The server does not spawn processes from
requests, serve files from disk, enable CORS, accept query tokens for APIs, or
provide TLS. It is loopback-only by construction.

## Testing

Server unit tests cover request parsing, headers, body limits, token checks,
status codes, JSON content type, control mutation, SSE framing and token
generation. Integration tests start a real server and exercise authentication,
concurrency, scenarios, replacement and asset serving. The Playwright script
exercises the server through Chromium.

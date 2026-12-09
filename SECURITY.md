# Security

Grid is a local, single-user simulator. Its security goal is to avoid exposing
power-network state or a control surface to other origins or non-loopback
clients while keeping the browser UI dependency-free.

## Threat model

In scope:

- a web page in another origin trying to read state or trip equipment;
- another process on the local machine guessing the API;
- malformed network, JSON, HTTP or query input causing a panic, unbounded
  allocation or arbitrary command execution;
- accidental network fetches or telemetry;
- path traversal or serving files outside the embedded assets.

Out of scope:

- an attacker who can read the process memory or the launch URL;
- a compromised browser or operating system;
- multi-user authorization or tenancy;
- TLS termination and remote access (the server refuses non-loopback binds);
- denial of service by the same user running the process.

## Controls

- **Loopback bind:** `127.0.0.1` only, ephemeral port by default.
- **Bearer token:** 256 bits from `/dev/urandom` (fallback PRNG if the device is
  unavailable), sent as `X-Grid-Token`, `Authorization: Bearer`, or `?token=`
  only for SSE. Comparison is byte-wise constant-time.
- **Token handling:** the browser stores it in `sessionStorage` and removes it
  from the visible URL with `history.replaceState`. Responses use
  `Referrer-Policy: no-referrer`.
- **No CORS:** no `Access-Control-Allow-Origin`; custom-header fetches from other
  origins cannot read responses.
- **CSP:** default/script/style/connect restricted to `self`; images `self` and
  data; no frames, forms, base changes or inline script.
- **No external assets:** HTML/CSS/JS are compiled into the binary with
  `include_str!`; no fonts, CDN, analytics or outbound runtime requests.
- **Fixed asset allow-list:** the server has no filesystem serving path.
- **Bounded parsing:** JSON 1 MiB, depth 64, 200k values, 65,536-byte strings,
  256 keys; HTTP head 32 KiB, body 2 MiB, 100 headers; duplicate keys rejected.
- **Bounded state:** model capacities and tighter Studio limits; SSE channels
  hold 64 frames, subscribers 16, connections 32; slow subscribers are dropped.
- **Typography and markup:** browser rendering uses `textContent`; dynamic HTML
  injection is checked by tests.
- **No unsafe:** every crate has `#![forbid(unsafe_code)]`.
- **No shell execution from requests:** the only process spawn is the optional
  browser opener at launch.
- **Safe errors:** API errors do not echo secrets or filesystem paths.

## Residual risks

- The launch URL contains the token. If another process can read terminal
  scrollback, process listings or browser history before the client cleans the
  URL, it may obtain the token. This is acceptable for a local single-user tool;
  `GRID_NO_OPEN=1` plus manual URL handling is available for test environments.
- Any local process that obtains the token can operate the simulated grid. The
  grid is a model, not a physical control system.
- Static assets are unauthenticated; they contain no state.
- The server uses HTTP on loopback, not TLS.
- `catch_unwind` keeps the process alive around a request panic, but a panic in
  a library call is still a bug and is treated as a test failure. The malformed
  suites exist to prevent this path.

## Reporting

This is an educational simulator without a production security programme. If
you find a concrete vulnerability, open an issue on the public repository with
reproduction steps and avoid including live tokens.

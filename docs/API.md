# Studio HTTP API

The Studio is a local web application. The server binds only to IPv4 loopback
and requires an authentication token. It never loads files from disk for web
requests and makes no outbound network requests.

## Launch and authentication

On launch Grid chooses an ephemeral port, generates a 256-bit token (64 hex
characters, from `/dev/urandom` with a deterministic fallback), opens:

```
http://127.0.0.1:<port>/?token=<token>
```

The browser client stores the token in `sessionStorage`, removes it from the
address bar, and sends it on every API request as:

```
X-Grid-Token: <token>
```

`Authorization: Bearer <token>` is also accepted. API query-string tokens are
**not** accepted; the SSE endpoint alone allows `?token=` because `EventSource`
cannot set headers. Static assets (`/`, `/app.css`, the JavaScript files) are
public but contain no state and make no external requests.

The server sets `Content-Security-Policy`, `X-Content-Type-Options: nosniff`,
`Cache-Control: no-store`, `Referrer-Policy: no-referrer` and closes every
connection after one response. Read/write timeouts are 10 s. At most 32
connections and 16 SSE subscribers are accepted.

## Endpoints

All API responses are JSON. Mutating endpoints return the complete new state
document (`grid-state/1`).

| Method | Path | Body | Effect |
|---|---|---|---|
| GET | `/api/state` | — | current full state |
| POST | `/api/solve` | `{}` | re-solve and run protection cascade |
| POST | `/api/reset` | `{}` | restore the baseline scenario |
| POST | `/api/control` | action object | operator action |
| POST | `/api/dispatch` | dispatch options | economic dispatch |
| POST | `/api/contingency` | N-1 options | contingency study |
| POST | `/api/frequency` | frequency options | frequency study |
| POST | `/api/network` | network document or `{"network": …}` | replace scenario |
| POST | `/api/demo` | `{"name":"three_bus"}` | load a built-in network |
| POST | `/api/scenario` | `grid-scenario/1` | run a step script |
| GET | `/events?token=…` | — | SSE revision stream |

Unknown API paths return 404. Unknown methods on known paths return 405. A
missing or wrong token returns 401. Unsupported content types return 415. Parse
and validation failures return 400. State conflicts (already open, no converged
flow for frequency) return 409.

## Control actions

```json
{"action": "trip_line",           "id": 1}
{"action": "close_line",          "id": 1}
{"action": "trip_transformer",    "id": 0}
{"action": "close_transformer",   "id": 0}
{"action": "trip_generator",      "id": 1}
{"action": "close_generator",     "id": 1}
{"action": "set_load",            "id": 0, "p_mw": 120, "q_mvar": 30}
{"action": "set_generator",       "id": 0, "p_mw": 80}
{"action": "set_bus_kind",        "id": 1, "kind": "pq"}
```

Trips and closes go through the breaker panel. `set_bus_kind` accepts `pq`,
`pv` or `slack`; network validation still requires exactly one slack. Mutations
increment the revision and broadcast an SSE notification.

## Dispatch options

```json
{
  "demand_mw": 150,
  "reserve_up_mw": 50,
  "reserve_down_mw": 20
}
```

Demand defaults to current online load. Reserve defaults to zero. The report is
stored under `dispatch` in the state.

## Contingency options

```json
{
  "include_generators": true,
  "loading_limit_percent": 100,
  "max_contingencies": 100
}
```

At most 200 for the Studio UI; the library supports 500 by default and 5,000 as
a hard maximum.

## Frequency options

```json
{
  "load_step_mw": 20,
  "trip_generator": 1,
  "duration_s": 20,
  "dt_s": 0.02,
  "damping_pu": 1.0
}
```

`trip_generator` is optional and simulated at uniform frequency only; it does
not mutate the steady-state network. The latest trace is stored under
`frequency`. A frequency study requires a converged current load flow.

## Network replacement

The body may be a complete `grid-network/1` document or it may be wrapped:

```json
{"network": { "format": "grid-network/1", … }}
```

The Studio limits scenarios to 300 buses, 2,000 lines, 500 transformers, 500
generators and 2,000 loads so a state document and browser frame remain
bounded. Replacement resets dispatch, contingency and frequency reports but
keeps the event log.

## Server-Sent Events

`GET /events?token=…` returns `text/event-stream`. The initial and subsequent
`state` events contain only:

```
event: state
data: {"revision":42}
```

The browser fetches `/api/state` when the revision increases, coalescing bursts.
This keeps per-subscriber buffering bounded (64 frames) and prevents a large
state document from being duplicated to 16 clients. A `ping` event is sent every
10 s. A subscriber whose bounded channel is full is removed rather than slowing
the server; the browser reconnects automatically.

## State document

Top-level keys:

```
format        "grid-state/1"
revision      monotonic integer
clock_s       logical operations clock
auto_protection
network       grid-network/1 document
summary       counts and online totals
solve_options
solve         status, iterations, residuals, per-bus results
solve_error   string or null
flows         branch flows and losses, or null
protection    relay list and timer
breakers      device positions
dispatch      last report or null
contingency   last report or null
frequency     last trace (decimated to ≤ 600 samples) or null
scenario      last script report or null
events        most recent 200 events
```

## Examples

```sh
TOKEN=…   # from the launch URL

curl -s -H "X-Grid-Token: $TOKEN" http://127.0.0.1:PORT/api/state

curl -s -X POST -H "X-Grid-Token: $TOKEN" -H "Content-Type: application/json" \
  -d '{"action":"trip_line","id":1}' http://127.0.0.1:PORT/api/control

curl -s -X POST -H "X-Grid-Token: $TOKEN" -H "Content-Type: application/json" \
  --data-binary @examples/scenario_trip_frequency.json \
  http://127.0.0.1:PORT/api/scenario

curl -N "http://127.0.0.1:PORT/events?token=$TOKEN"
```

The CLI commands are for development, scripting and tests. The product itself is
the browser Studio and has no command-line interaction requirement.

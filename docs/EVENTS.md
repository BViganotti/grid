# Events, revisions and live updates

## Event log

The event log is a fixed-capacity FIFO (default 1,000; the API renders the most
recent 200). Messages are truncated to 240 bytes on a character boundary. Every
event has a logical time in seconds, a category and a message. The Studio clock
advances by 0.5 s per operation or protection evaluation; it is a deterministic
operations clock, not wall time.

Categories:

| Kind | Emitted for |
|---|---|
| `operator` | scenario/operator actions that are not trips or load changes |
| `load_step` | load demand changes |
| `generator_trip` | generator breaker opened |
| `line_trip` | line or transformer breaker opened |
| `line_close` | line or transformer breaker closed |
| `protection` | relay operation, failed protection evaluation or system relay |
| `load_flow` | each solve attempt, with status/iterations/mismatch |
| `frequency` | frequency study summary |
| `dispatch` | dispatch summary |
| `contingency` | N-1 summary |
| `info` | startup, synchronisation, reset, scenario completion |

Only measured facts are logged. A non-converged solve logs its status and
residual; it never logs "converged". A relay trip logs the measured value,
threshold and elapsed time.

## Revision numbers

`StudioState.revision` starts at 1 and increments on every successful mutation or
study. A failed request does not increment. The revision is included in every
state document and in the SSE notification.

## SSE protocol

`GET /events?token=…`:

```
event: state
data: {"revision":3}

event: ping
data: {}

event: state
data: {"revision":4}
```

The initial event is sent on connect. Subsequent state events are emitted after
mutations. They deliberately carry **only the revision**, not the full state.
The browser coalesces bursts for 35 ms and fetches `/api/state` when the
revision is newer than what it has. This keeps per-client memory bounded and
avoids duplicating a potentially large state document to 16 subscribers.

A subscriber has a bounded channel of 64 frames. If the browser is too slow and
the channel fills, the server removes it; `EventSource` reconnects with backoff,
after which the client detects a revision gap and refetches. `ping` every 10 s
keeps intermediaries and browsers aware the stream is alive.

## API response semantics

Mutating API calls return the complete new state synchronously. The UI applies
it immediately and also receives the SSE revision. The client ignores an SSE
revision lower than the current one, so an older queued event cannot roll back
the UI.

A failed mutation returns an error status and does not broadcast. Protection
cascades may emit several events and increment revision only after the final
recompute; the revision still changes atomically from the client’s perspective
because state is serialized by the server lock.

## Scenario logs

`grid-scenario/1` returns a per-step report with the action, `ok` flag, error
string and revision after the step. Scenario start/finish is also recorded in the
event log. If `stop_on_error` is false, later steps continue and the report shows
all errors; a failed step is never converted into a successful result.

## Retention

The event log is in memory only. Restarting the Studio creates a fresh log.
There is no database, file persistence or telemetry. This is intentional for a
local single-user simulator.

# Studio guide

The Studio is a single-page local application. It is served by the Rust binary
on `127.0.0.1`, uses embedded original HTML/CSS/JavaScript and opens the default
browser. There is no terminal workflow.

## Layout

- **Assets** (left): buses, branches, generators and loads. Select any item to
  inspect it. Open branches are struck through; coloured dots indicate voltage,
  loading or service state.
- **One-line diagram** (centre): live bus voltages, angles, branch loading and
  active flow. Green is within limits, amber is near a limit, red is a
  violation. Slack bars have a blue marker; transformers show two winding
  circles; generators and loads have symbols and MW labels.
- **KPIs**: frequency, load, generation, losses, voltage range and maximum
  loading.
- **Workbench** (below): event log, frequency study, economic dispatch, N-1,
  diagnostics and scenario JSON.
- **Inspector** (right): selected element details and actions, plus system
  statistics.

## Operator workflow

1. Select a line in the diagram or asset list.
2. Press **Trip breaker**. The Studio posts the control action, re-solves,
   evaluates protection, records events and pushes a revision to the browser.
3. Watch voltages, flows and loading update. If protection trips more
   equipment, those events appear in the event log.
4. Select **Close breaker** to restore the line if it is safe to do so.

Generators have **Trip generator** and **Synchronise**. Tripping the only
generator on a PV bus converts that bus to PQ before the next solve. Loads have
±10 % demand actions. A non-slack bus can be switched between PV voltage hold
and PQ fixed injection when a generator is available.

## Studies

- **Frequency**: choose a load step, optional generator trip (simulation only),
  duration and step. The chart shows frequency with a nominal reference line;
  the summary reports nadir, final frequency, maximum RoCoF and duration.
- **Dispatch**: enter demand and reserve requirements. The table reports unit
  output, marginal cost, production cost and headroom; the summary reports
  lambda, served demand, cost and reserve position.
- **N-1**: choose loading limit and whether to include generator outages. Each
  row is a contingency with classification, minimum voltage, maximum loading
  and the first violation.
- **Diagnostics**: solver status, iterations, mismatch, residual chart,
  Q-limited buses, voltage violations and protection relay count/timer.

## Scenario JSON

The **Scenario** tab can export the current `grid-network/1` network, paste and
validate a replacement, or load the built-in three- and five-bus demos.
`grid-scenario/1` scripts are executed through the HTTP API and documented in
[`FORMATS.md`](FORMATS.md).

## Live updates

The browser opens one SSE connection. The server sends only revision numbers;
the client fetches the full state once per burst. If the connection drops, the
browser reconnects automatically and refetches when it comes back. A toast
reports API errors; the connection badge shows live, reconnecting or
unauthorized.

## Security posture

The launch URL contains a random bearer token. The client removes it from the
address bar after storing it in `sessionStorage` and sends it on API requests.
The server binds loopback only and applies CSP, no-sniff, no-store and referrer
policies. No external asset is loaded. The token is not printed by the UI.

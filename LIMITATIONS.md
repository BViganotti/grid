# Limitations

Grid is explicit about what it does not model. Nothing below is approximated
silently in a way that changes a reported result.

## Power system model

- **Balanced positive sequence only.** One complex voltage per bus; no
  zero-sequence, negative-sequence, unbalanced loads or single-phase faults.
- **Steady state plus uniform frequency.** No electromagnetic transients,
  switching surges, travelling waves or rotor-angle stability network solution.
  The frequency model shares one frequency across all online generators.
- **No mutual coupling** between parallel lines or phases, no earth wires, no
  line transposition models.
- **Lines must share a nominal voltage level** within 2 %. Different levels
  require a transformer.
- **Transformers** are two-winding, no magnetising branch, no winding
  connection/zero-sequence data, no tap changer dynamics, no saturation.
- **Loads are constant power.** ZIP/voltage-dependent load and frequency-sensitive
  load beyond a scalar damping coefficient are not modelled.
- **Generator reactive limits** are aggregated per bus and enforced by PV-to-PQ
  switching. Individual unit reactive allocation is not solved.
- **Slack bus convention.** The slack bus is an angle reference and can absorb
  or inject arbitrary power. If its generator is removed in a contingency, the
  bus still behaves as an external-grid equivalent; this is a convention, not a
  claim that physical generation remains.
- **Generator at a PQ bus** contributes scheduled MW and zero scheduled reactive
  power. This arrangement is explicit but uncommon.

## Numerics

- The Newton Jacobian is dense and solved by LU. The hard limit is **300 buses**.
  Larger networks are rejected explicitly, not reduced or approximated.
- No sparse iterative linear solver, preconditioner or continuation power flow.
- Convergence is tolerance- and iteration-bounded. Difficult cases can fail;
  they are reported with status and residuals.
- The Y-bus uses each bus's nominal voltage as its base. The transformer
  voltage-base ratio is assumed to match the connected bus nominals.
- Flat start by default; warm start is only used across reactive-limit
  restarts.

## Dynamics

- Uniform frequency, reduced-order governor, no network frequency propagation.
- No exciter/AVR, power-system stabiliser, turbine reheat, boiler, steam
  pressure, AGC, secondary frequency control or inertial response emulation.
- No under-frequency load shedding, auto-reclosing, synch-check, protection
  coordination, fuse saving or arc models.
- Protection uses definite-time thresholds only (no inverse-time curves,
  directional elements, distance zones, differential protection or CT/VT
  saturation).
- Frequency studies are a separate simulation: tripping a generator inside the
  frequency request does not mutate the steady-state network.
- Breaker failure, stuck breakers and multi-element cascades beyond three
  Studio protection rounds are not modelled.

## Dispatch and contingencies

- Economic dispatch is single-period, quadratic, convex, with box limits. No
  unit commitment, ramp, minimum up/down, startup cost, network constraints or
  co-optimised reserves.
- Demand excludes network losses unless the caller includes them. Dispatch
  reports do not iterate losses into the demand target.
- Flat marginal-cost segments have a non-unique optimum; Grid uses a documented
  deterministic tie-break.
- N-1 is first-order and non-corrective: no redispatch, topology switching or
  operator response during the contingency. No N-2 or cascading analysis.
- Islanding is detected topologically. A case is `islanded` when any island has
  no slack; the unpowered buses are counted but not solved.
- Contingency enumeration is bounded (500 by default, 5,000 hard maximum).

## Studio and delivery

- Single local user. No multi-user, persistence, database or CRDT. State lives
  in memory and resets when the process exits.
- HTTP only on loopback; no TLS. The bearer token protects API/SSE access, but
  static assets are unauthenticated and the token initially appears in the
  launch URL (the browser client removes it from the address bar).
- No outbound network access, external fonts, CDN, images or telemetry.
- No CI/CD by requirement. Verification is local and documented.
- The UI state is capped below model limits (300 buses etc.) so browser
  documents stay bounded.
- One request per connection, no keep-alive, chunked uploads, WebSockets or
  compression. SSE streams terminate when the connection closes.
- Browser support is current evergreen Chromium/Firefox/Safari class browsers
  with Canvas, SVG and EventSource. No legacy support matrix is claimed.

## Things Grid deliberately is not

Grid is not a database, a CRDT, a crash-analysis tool, an observability product,
a SCADA connector, a market simulator, a generic graph editor or a CLI product.
It has no database schema, replication, telemetry ingestion or terminal-only
workflow.

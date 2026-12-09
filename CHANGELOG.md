# Changelog

All notable changes to Grid are recorded here. Versions use semantic versioning.

## [0.1.0] — 2026-12-09

The first complete vertical of the local browser power-grid operations
simulator. Standard library only; no CI.

### Added — model

- Cargo workspace with `grid-model`, `grid-solver`, `grid-dynamics`,
  `grid-dispatch`, `grid-studio`, plus integration tests, fuzz and benchmark
  packages. No external crates.
- Typed bus/line/transformer/generator/load identifiers with hard capacities.
- Balanced positive-sequence model in engineering units: buses (slack/PV/PQ),
  lines with charging and ratings, two-winding transformers with tap and phase
  shift, shunts, generators with inertia/droop/cost, constant-power loads.
- Bounded element validation, duplicate/reference checks, voltage-level
  compatibility, exactly-one-slack validation and one-line layout positions.
- Incremental mutation of branch status, generator/load service, load demand,
  generator schedule, bus kind and voltage setpoint.
- Topology snapshots with islands, slack reference detection, radiality and
  online generation/load/capacity/inertia totals.
- Built-in two-bus, three-bus and five-bus example networks.

### Added — solver

- Complex arithmetic and dense LU with partial pivoting, singularity detection
  and typed errors.
- System base, per-unit line/transformer conversion, injection aggregation and
  sparse ordered Y-bus assembly.
- Newton–Raphson polar load flow with PV/PQ handling, damped/capped steps,
  residual history, explicit status and bounded Q-limit switching.
- Branch flows, currents, losses, shunt accounting, loading percentages and
  system balance residuals derived only from converged voltages.
- Independent Gauss–Seidel reference tests, analytic loss/current checks,
  1,000 randomized explicit-outcome networks and 1,000 malformed inputs.

### Added — dynamics and protection

- Uniform-frequency swing equation with per-generator inertia, load damping and
  RK4 integration; bounded steps and samples.
- First-order governors with droop, deadband, limits and time constant.
- Equilibrium initialisation from solved load flow and loss allocation.
- Kinetic-energy/work accounting and energy-conservation tests.
- Definite-time under/over-voltage, over-current, overload and
  under/over-frequency relays with timers, one-shot operation and validation.
- Breaker panel for branches and generators with conflicts and network status
  synchronisation.
- Standard relay set and Studio protection cascade with event logging.

### Added — dispatch and contingencies

- Deterministic convex economic dispatch via lambda bisection, box limits,
  flat-segment tie-break, costs, served/unserved/over-generation reporting.
- Up/down reserve assessment with per-unit contributions and explicit
  shortfalls.
- N-1 enumeration, island detection, generator-outage PV-to-PQ handling,
  voltage/loading violations and secure/violation/islanded/not-converged/invalid
  classification.
- N-1 report with base-case violations, counts and deterministic ordering.

### Added — Studio and UI

- Embedded loopback HTTP/1.1 server with random bearer token, constant-time
  comparison, CSP/no-sniff/no-store/referrer headers, connection/body/header
  bounds and slow-client eviction.
- Bounded strict JSON parser/serializer, pretty output and `grid-network/1`
  mapping with defaults and strict optional types.
- API for state, controls, solve, reset, dispatch, contingency, frequency,
  network replacement, demos and `grid-scenario/1` scripts.
- SSE revision notifications with client-side coalesced state fetch.
- Original embedded HTML/CSS/JS Studio: live SVG one-line diagram, asset lists,
  inspector, breaker/generator/load controls, KPI strip, frequency chart,
  residual chart, event log, dispatch and N-1 tables, scenario editor, toasts.
- Automatic browser launch on macOS, Linux and Windows; no terminal workflow.
- Playwright acceptance script covering trip, event log, frequency, dispatch,
  N-1 and five-bus demo.

### Added — delivery

- README, architecture, model, load-flow, dynamics, dispatch, API, format,
  testing, coverage, benchmark, UI, security, reproducibility, design and
  glossary documentation.
- MIT license, limitations, examples and this changelog.
- Deterministic fuzz harness with CLI and benchmark suite with real wall-clock
  measurements.
- Reproducible LLVM coverage script and measured report.
- Final verification record with build, test, fuzz, coverage, benchmark and
  Playwright evidence.
- 229 workspace tests at release-candidate time.

### Notes

- No CI workflows exist by requirement.
- No external power-flow oracle, database, CRDT, crash-analysis or observability
  component is used or targeted.

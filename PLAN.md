# Grid — Implementation Plan

Status: ready for one-shot implementation.

## Mission

Grid is a local browser power-grid operations simulator: build buses, lines,
generators and loads; solve AC load flow; trip lines; watch voltage, flow and
frequency; and run protection and dispatch scenarios.

No database, no CRDT, no crash analysis, no observability, no CLI product.

## Product shape

- `grid-model`: buses, lines, transformers, generators, loads, one-line diagrams.
- `grid-solver`: Newton–Raphson AC load flow, sparse-ish linear solves.
- `grid-dynamics`: frequency/transient model and protection logic.
- `grid-dispatch`: economic dispatch and reserve scenarios.
- `grid-studio`: local loopback HTTP/SSE Studio with embedded assets.
- `examples/`: grids and scenarios.
- `tests/`, `fuzz/`, `bench/`.

The user-facing product is the Studio and the library. A CLI may exist only for
tests, benchmarks and batch scenarios.

## Scope

### In v1
- Bus/line/transformer/generator/load models.
- Per-unit system and admittance matrix.
- Newton–Raphson AC load flow with convergence diagnostics.
- Voltage, angle, active/reactive flow, losses.
- Frequency/transient model with inertia and governor response.
- Over/under-voltage and over-current protection, breaker logic.
- Economic dispatch and reserve checks.
- One-line diagram, live values, plots, event log.
- N-1 contingency analysis.
- Deterministic seeds and scenarios.

### Out of v1
- Full electromagnetic transients, three-phase unbalanced networks, market
  simulation, real SCADA data.
- External power-flow solvers.
- Databases, CRDTs, crash analysis, observability.

## Architecture

```
grid/
  Cargo.toml
  crates/
    grid-model/
      src/bus.rs
      src/line.rs
      src/transformer.rs
      src/generator.rs
    grid-solver/
      src/per_unit.rs
      src/admittance.rs
      src/newton.rs
      src/linear.rs
    grid-dynamics/
      src/frequency.rs
      src/governor.rs
      src/protection.rs
    grid-dispatch/
      src/dispatch.rs
      src/reserve.rs
    grid-studio/
      src/server.rs
      src/json.rs
      src/assets.rs
  assets/
  examples/
  tests/ fuzz/ bench/
```

Rust std only. Own JSON, HTTP/SSE, linear solver, plots and UI assets.

## LOC budget (target 16–18k)

| Module | LOC |
|---|---:|
| Model/per-unit | 1,800 |
| Admittance/linear solver | 2,000 |
| Newton load flow | 1,800 |
| Frequency/protection | 2,200 |
| Dispatch/reserve | 1,400 |
| Studio server/API | 1,200 |
| UI/diagram/plots | 2,300 |
| Tests/fuzz/bench | 1,700 |

## Milestones and commit ranges

### P0 Scaffold (commits 1–8)
Cargo workspace, test harness, README, LICENSE, Makefile, no CI, no crates.

### P1 Model and per-unit (commits 9–20)
Buses/lines/generators/loads → per-unit → admittance matrix → injection model.

### P2 Load flow (commits 21–36)
Linear solver → Newton–Raphson → convergence → voltage/angle → flows/losses →
3-bus/5-bus tests.

### P3 Dynamics and protection (commits 37–52)
Frequency/inertia → governor → breaker/protection → trip scenarios → response
invariants.

### P4 Dispatch and contingencies (commits 53–64)
Economic dispatch → reserve → N-1 analysis → scenario scripts.

### P5 Studio (commits 65–78)
HTTP/JSON/SSE → embedded assets → one-line diagram → live values → plots →
breaker controls → event log.

### P6 Hardening (commits 79–94)
1,000 grids → conservation/convergence → malformed grids → benchmarks → docs →
FINAL_REPORT.

## Testing

- 3-bus and 5-bus analytic cases match expected voltages/flows.
- Power balance/Kirchhoff laws within tolerance.
- N-1 contingencies classify correctly.
- Frequency response conserves energy; protection trips at thresholds.
- 1,000 randomized grids converge or fail explicitly, never silently.
- 1,000 malformed grids fail cleanly.
- Studio Playwright trips a line and observes the response.

## Acceptance criteria

- Build zero warnings; tests pass.
- Load flow/analytic cases pass.
- Conservation and protection invariants pass.
- Studio runs the full flow.
- No external crates; no external solver; no CI; no CLI-only product.

## Risks and fallbacks

- Power systems are deep: document the positive-sequence balanced model and its
  limits.
- Convergence: report residuals and failure; never fake a solution.
- Protection logic: explicit thresholds and tests.

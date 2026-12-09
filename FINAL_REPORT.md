# Grid — Final Report

Date: 2026-12-09
Version: 0.1.0
Repository: <https://github.com/BViganotti/grid> (public)
Branch: `master`

## Executive summary

Grid is a complete first vertical of a local browser power-grid operations
simulator, implemented as a Rust workspace with the standard library only. It
models balanced AC networks, solves them with Newton–Raphson, simulates uniform
frequency with per-generator inertia and governors, applies definite-time
protection and breakers, performs convex economic dispatch and reserve checks,
runs N-1 contingencies, and exposes everything through an authenticated embedded
HTTP/SSE Studio with a live one-line diagram.

The soundness rules are enforced, not aspirational: non-converged solves carry
explicit status and no flows; missing measurements never trip relays; failed
contingencies are never secure; and malformed input fails through bounded,
typed errors. No external solver, crate, asset, database or oracle is used.

## Delivery status

| Item | Result |
|---|---|
| Workspace build | `cargo build --release`, zero warnings |
| Debug tests | 229 passed, 0 failed |
| Release tests | 229 passed, 0 failed |
| Malformed inputs | exactly 1,000 rejected in acceptance; 16,000/16,000 in fuzz run |
| Randomized grids | exactly 1,000 explicit outcomes in acceptance; 2,000 base grids in fuzz |
| Browser acceptance | Playwright PASS with screenshot; no page/console errors |
| Fuzzer | 2,000 iterations, `FUZZ OK`, 0 invariant failures |
| Coverage | 87.11% lines / 86.01% regions / 85.38% functions |
| Clippy | clean with `-D warnings` |
| Format | `cargo fmt --check` clean |
| CI/CD | none, by requirement |
| Public push | complete |

## Commits

**101 commits** including this report. Development followed vertical slices:
scaffold, model, per-unit, Y-bus, linear solve, Newton, flows, frequency,
governors, protection, breakers, dispatch, reserves, N-1, JSON, HTTP, SSE,
Studio state, UI, examples, fuzzing, benchmarks, hardening, documentation,
coverage and verification. Every commit was built and tested locally.

## Lines of code

Measured over `crates/`, `assets/`, `tests/`, `fuzz/` and `bench/`. Markdown
documentation is excluded. Non-blank lines are the primary figure because
formatted Rust includes many blank separator lines.

| Scope | Non-blank LOC | Total lines incl. blanks |
|---|---:|---:|
| Rust + embedded HTML/CSS/JS | **17,878** | 19,081 |
| Rust only | 15,911 | — |
| Embedded UI assets | 2,094 | — |

The non-blank total is inside the plan’s 16–18k target. By module the code covers
the model, solver, dynamics, dispatch, Studio, UI, tests, fuzz and benchmark
budgets without vendored or generated filler.

## Tests

229 tests in 30 executables:

- model validation, capacities, duplicates, references, topology, demos;
- complex arithmetic, LU pivoting/singularity, per-unit, injections, Y-bus;
- Newton convergence, Q limits, islands, options, statuses and flows;
- independent Gauss–Seidel comparisons for 2/3/5-bus cases;
- analytic loss/current identity and power/reactance balance;
- 1,000 malformed documents, each rejected with a typed error;
- 1,000 generated networks, each converged-with-residual, non-converged with
  history, or explicitly rejected;
- frequency equilibrium, load steps, inertia, governor limits, energy identity,
  step/sample budgets and invalid arguments;
- protection timing, reset, missing measurements, one-shot behaviour, standard
  relays, breaker conflicts and network mutation;
- dispatch KKT, limits, flat segments, reserves, deterministic outputs;
- N-1 islanding, loading/voltage violations, classification and determinism;
- bounded JSON, wrong-typed fields, HTTP request/response/SSE limits;
- Studio session controls, protection cascade, scenario scripts, replacement,
  reset, examples, headless HTTP and concurrent readers;
- HTTP head/body limits, transfer-encoding/version rejection, transport errors.

### Fuzzer

```text
grids=2000 generation_failures=0 roundtrips=2000 converged=2572 nonconverged=7 rejected=1421
island_trials=2000 malformed_rejected=16000/16000 garbage=4000 invariant_failures=0
FUZZ OK
```

Counts include base and island-perturbation solves. Rejected cases are explicit
solver/topology errors; they are not silent failures. The harness checks power
balance, residual honesty and JSON round-trips.

### Browser

Playwright drove the real UI against the release binary:

```text
initial: Three-bus mesh load 150.0
trip: line open and event recorded
frequency: Nadir 49.808 Hz · final 49.934 Hz · peak RoCoF 0.190 Hz/s · 10.0 s
dispatch: optimal · served 150.0 / 150.0 MW · cost $4391.40/h · λ 24.60 · reserve up 350 MW (short 0)
n1: N-1 NOT secure · 2 secure, 0 violation, 2 islanded, 0 not converged
scenario: Five-bus valley
PASS
```

Screenshot: `/tmp/grid-studio.png`. The browser flow selected and tripped a line,
verified the event log, ran frequency/dispatch/N-1, loaded the five-bus demo and
reported no page or console errors.

## Coverage

LLVM source-based instrumentation over the whole workspace, 22 merged
executables, integration/fuzz/bench sources excluded:

| Metric | Covered | Total | Percent |
|---|---:|---:|---:|
| Regions | 11,472 | 13,077 | **86.01%** |
| Functions | 1,012 | 1,160 | **85.38%** |
| Lines | 9,817 | 11,082 | **87.11%** |

Inline `#[cfg(test)]` modules are included in these numbers; a production-only
figure would be lower. Lower-covered areas are defensive transport/shutdown
branches, launcher code and error displays. The randomized/malformed/protection/
browser suites are the primary correctness evidence; coverage is a diagnostic.

## Benchmarks

Release build, macOS aarch64, 12 logical CPUs, background Studio processes
stopped. Wall-clock measurements, not scores.

| Benchmark | Per operation | Throughput |
|---|---:|---:|
| JSON 3-bus network round-trip | 9.99 µs | 100,103/s |
| Newton 3-bus | 1.64 µs | 608,365 solves/s |
| Newton 5-bus | 3.39 µs | 295,148 solves/s |
| Newton 10-bus | 6.09 µs | 164,277 solves/s |
| Newton 30-bus | 287.01 µs | 3,484 solves/s |
| Branch flows 5-bus | 225 ns | 4,442,636/s |
| Dense LU 32×32 | 3.06 µs | 326,875/s |
| Dense LU 64×64 | 14.76 µs | 67,739/s |
| Dense LU 96×96 | 43.22 µs | 23,137/s |
| N-1 10-bus, 9 branch cases | 13.93 µs | 71,770/s |
| Dispatch 20 units | 1.95 µs | 513,023/s |
| Frequency 60 s RK4 | 351.10 µs | 2,848/s |

The 30-bus Newton case shows dense-Jacobian scaling, which is why the solver has
an explicit 300-bus limit. Timings vary with machine load; the full table and
conditions are in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md).

## Acceptance tests from PLAN

| Acceptance item | Evidence |
|---|---|
| Build zero warnings; tests pass | release build clean; 229/229 debug and release |
| Load flow / analytic cases | independent Gauss–Seidel 2/3/5-bus, loss/current identity, 1,000 random |
| Conservation and protection invariants | power balance tests, energy identity, relay timing/one-shot, breaker tests |
| Studio full flow | Playwright PASS incl. trip, frequency, dispatch, N-1, five-bus |
| No external crates/solver/CI/CLI-only | lockfile only workspace; no `.github`; product is browser Studio |

## Definition of Done

1. `cargo build --release` succeeds with zero warnings — **yes**.
2. `cargo test` and `cargo test --release` pass — **yes, 229 each**.
3. PLAN acceptance tests pass — **yes** (see table).
4. 1,000 malformed inputs fail cleanly — **yes** (and 16,000 in fuzz).
5. Browser Studio opens and demo works via Playwright — **yes**, screenshot and
   PASS record.
6. README, docs, CHANGELOG, LICENSE, LIMITATIONS, FINAL_REPORT — **all present**.
7. This report lists LOC, commits, tests, coverage, benchmarks and gaps — **yes**.
8. Repo committed and pushed — **yes**, public `BViganotti/grid`.
9. No external crate, no CI, no CLI-only product — **yes**.

## Remaining gaps

These are explicit scope boundaries, not hidden approximations. Full detail is
in [`LIMITATIONS.md`](LIMITATIONS.md).

- Balanced positive-sequence steady state only; no EMT, unbalanced networks,
  zero/negative sequence or single-phase faults.
- Uniform-frequency dynamics; no exciters/AVR, PSS, turbine reheat, boiler,
  AGC, secondary control, load shedding, auto-reclose or protection
  coordination. Frequency generator trips are simulation-only.
- Dense Newton limited to 300 buses; no sparse iterative solver, continuation or
  voltage-stability analysis.
- Transformers have no magnetising branch, saturation, winding-connection data
  or tap dynamics; lines have no mutual coupling.
- Constant-power loads only; no ZIP behaviour.
- Dispatch is single-period convex economic dispatch without network constraints
  or co-optimised reserves. Flat segments use a documented tie-break.
- N-1 is first-order and non-corrective; no N-2, cascading or operator response.
  Slack retains an external-grid convention when its generator is removed.
- Single local user, in-memory state, no persistence/database/CRDT. No TLS;
  loopback token security is appropriate for a local simulator.
- Coverage is not 100%; defensive transport/launcher branches and some error
  displays are the main uncovered areas.
- No CI by requirement; local verification and this record are the evidence.
  Benchmarks are one machine and should be re-measured before comparison.

## Reproduce

```sh
cargo build --release
cargo test --workspace
cargo test --workspace --release
cargo run -p grid-fuzz --release -- 2000
cargo run -p grid-bench --release
./scripts/coverage.sh
```

Browser acceptance and the full command transcript are in
[`docs/VERIFICATION.md`](docs/VERIFICATION.md); operating walkthrough in
[`docs/OPERATIONS.md`](docs/OPERATIONS.md); security posture in
[`SECURITY.md`](SECURITY.md).

## Closing note

Grid is not a database, CRDT, crash analyser, observability platform or CLI. It
is a sound, bounded, original local operations simulator whose failures are as
visible as its results. The remaining work is depth (larger sparse networks,
richer dynamics, more protection and market features), not a hidden demo path.

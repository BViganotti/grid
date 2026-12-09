# Verification record

Date: 2026-12-09
Host: macOS aarch64 (Apple silicon), 12 logical CPUs
Toolchain: Rust stable 1.100.1

This record captures the final local verification of the repository. Commands
were run from a clean working tree; background Studio instances were stopped
before performance measurements. No CI is used.

## Build

```sh
cargo build --release
```

Result: success, **zero warnings**.

## Tests

```sh
cargo test --workspace
cargo test --workspace --release
```

Result: **229 tests passed, 0 failed** in both profiles, across 30 test
executables (unit, integration, examples and fuzz/benchmark invariants).

Included:

- 3/5-bus Newton vs. independent Gauss–Seidel;
- analytic radial loss/current identity;
- exactly 1,000 malformed documents rejected;
- exactly 1,000 randomized grids with explicit converged/non-converged/error
  outcomes;
- power balance, Q limits, islands, dispatch KKT, reserve, N-1, frequency
  energy, governor, protection timing, breakers, JSON/HTTP/SSE, Studio session,
  scenario scripts, examples and HTTP transport limits.

## Fuzzing

```sh
cargo run -p grid-fuzz --release -- 2000
```

Observed:

```
grids=2000 generation_failures=0 roundtrips=2000 converged=2572 nonconverged=7 rejected=1421
island_trials=2000 malformed_rejected=16000/16000 garbage=4000 invariant_failures=0
FUZZ OK
```

The counts include the islanding perturbation solves in addition to the base
grid solves. No malformed document was accepted and no invariant failed.

## Browser acceptance

```sh
GRID_NO_OPEN=1 GRID_PORT=8900 ./target/release/grid-studio
NODE_PATH=<playwright> node scripts/playwright_studio.cjs "<printed URL>"
```

Observed:

```
initial: Three-bus mesh load 150.0
trip: line open and event recorded
frequency: Nadir 49.808 Hz · final 49.934 Hz · peak RoCoF 0.190 Hz/s · 10.0 s
dispatch: optimal · served 150.0 / 150.0 MW · cost $4391.40/h · λ 24.60 · reserve up 350 MW (short 0)
n1: N-1 NOT secure · 2 secure, 0 violation, 2 islanded, 0 not converged
scenario: Five-bus valley
screenshot: /tmp/grid-studio.png
PASS
```

No page errors or console errors were reported. The script tripped a line,
verified the event log, ran frequency, dispatch and N-1 studies, and loaded the
five-bus demo.

## Coverage

```sh
./scripts/coverage.sh
```

| Metric | Covered | Total | Percent |
|---|---:|---:|---:|
| Regions | 11,472 | 13,077 | **86.01%** |
| Functions | 1,012 | 1,160 | **85.38%** |
| Lines | 9,817 | 11,082 | **87.11%** |

22 instrumented executables were merged. Integration tests, fuzz and benchmark
sources are excluded; inline unit-test modules inside library source are
included.

## Benchmarks

```sh
cargo run -p grid-bench --release
```

Final clean run (macOS aarch64, 12 logical CPUs, after stopping Studio
processes):

| Benchmark | Per operation |
|---|---:|
| JSON 3-bus round-trip | 9.99 µs |
| Newton 3-bus | 1.64 µs |
| Newton 5-bus | 3.39 µs |
| Newton 10-bus | 6.09 µs |
| Newton 30-bus | 287.01 µs |
| Branch flows 5-bus | 225 ns |
| Dense LU 32×32 | 3.06 µs |
| Dense LU 64×64 | 14.76 µs |
| Dense LU 96×96 | 43.22 µs |
| N-1 10-bus (9 branches) | 13.93 µs |
| Dispatch 20 units | 1.95 µs |
| Frequency 60 s RK4 | 351.10 µs |

Full table and interpretation: [`BENCHMARKS.md`](BENCHMARKS.md).

## Size

Non-blank source lines, measured with `grep -v '^\\s*$'` over Rust, HTML, CSS and
JavaScript in `crates/`, `assets/`, `tests/`, `fuzz/` and `bench/`:

| Scope | Non-blank LOC |
|---|---:|
| Rust + embedded UI | **17,878** |
| Rust only | 15,911 |
| Embedded assets | 2,094 |

Total including blank lines (formatted source) is 19,081. The non-blank total
is within the plan's 16–18k target.

## Policy checks

- `Cargo.lock` contains only workspace packages; no registry crate is used.
- No `.github/workflows` or other CI configuration.
- All crates use `#![forbid(unsafe_code)]`.
- No external assets, CDNs, fonts, analytics or runtime network calls.
- `cargo clippy --workspace --all-targets -- -D warnings` passes.
- `cargo fmt --all -- --check` passes.
- MIT license, README, changelog, examples, docs, limitations and fuzz/bench
  harnesses are present.
- Static assets are compiled into the binary; the server binds only
  `127.0.0.1`.

## Repository

Public remote: `https://github.com/BViganotti/grid`. The release history is on
the default branch with each vertical slice committed separately and pushed.

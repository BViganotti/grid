# Benchmarks

All numbers below are measured wall-clock results, not estimates or scores.
They come from `cargo run -p grid-bench --release` on the development machine
described below. Your machine and thermal state will differ.

## Environment

- macOS, aarch64 (Apple silicon)
- 12 logical CPUs visible to the process
- Rust stable 1.100.1, release profile: opt-level 3, LTO, one codegen unit
- Standard library only

## Measured results

Measured 2026-12-09 after stopping background Studio instances:

| Benchmark | Iterations | Total | Per operation | Throughput |
|---|---:|---:|---:|---:|
| JSON network round-trip, 3-bus | 2,000 | 19.98 ms | 9.99 µs | 100,103 roundtrips/s |
| Newton load flow, 3-bus | 1,000 | 1.64 ms | 1.64 µs | 608,365 solves/s |
| Newton load flow, 5-bus | 1,000 | 3.39 ms | 3.39 µs | 295,148 solves/s |
| Newton load flow, 10-bus | 1,000 | 6.09 ms | 6.09 µs | 164,277 solves/s |
| Newton load flow, 30-bus | 200 | 57.40 ms | 287.01 µs | 3,484 solves/s |
| Branch flows, 5-bus | 5,000 | 1.13 ms | 225 ns | 4,442,636 flow sets/s |
| Dense LU, 32×32 | 400 | 1.22 ms | 3.06 µs | 326,875 solves/s |
| Dense LU, 64×64 | 400 | 5.91 ms | 14.76 µs | 67,739 solves/s |
| Dense LU, 96×96 | 100 | 4.32 ms | 43.22 µs | 23,137 solves/s |
| N-1 study, 10-bus radial | 20 | 278.67 µs | 13.93 µs | 71,770 studies/s |
| Economic dispatch, 20 units | 2,000 | 3.90 ms | 1.95 µs | 513,023 dispatches/s |
| Frequency simulation, 60 s RK4 | 50 | 17.55 ms | 351.10 µs | 2,848 simulations/s |

## Interpretation

- The 30-bus Newton case is much slower than the 10-bus case because the
  Jacobian is dense and LU cost grows cubically. The solver is bounded at 300
  buses and reports the limit explicitly.
- The N-1 study uses a 10-bus radial network with nine branch contingencies and
  no generators included. Each contingency re-solves and checks flows.
- The frequency simulation integrates 3,000 RK4 steps (60 s at 20 ms) after a
  10 MW load step.
- Throughput columns are iterations divided by measured total time; they are not
  adjusted for warm-up or background load.
- Small cases are dominated by setup and allocation, not arithmetic.

## Reproduce

```sh
cargo run -p grid-bench --release
```

The benchmark source is `bench/src/lib.rs`. The machine-readable result struct
is not a scoring system; it exists for regression spotting and honest reporting.

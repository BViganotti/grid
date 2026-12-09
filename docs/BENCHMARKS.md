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

| Benchmark | Iterations | Total | Per operation | Throughput |
|---|---:|---:|---:|---:|
| JSON network round-trip, 3-bus | 2,000 | 12.70 ms | 6.35 µs | 157,513 roundtrips/s |
| Newton load flow, 3-bus | 1,000 | 1.37 ms | 1.37 µs | 729,084 solves/s |
| Newton load flow, 5-bus | 1,000 | 2.77 ms | 2.77 µs | 361,440 solves/s |
| Newton load flow, 10-bus | 1,000 | 4.86 ms | 4.86 µs | 205,557 solves/s |
| Newton load flow, 30-bus | 200 | 58.50 ms | 292.52 µs | 3,419 solves/s |
| Branch flows, 5-bus | 5,000 | 1.13 ms | 225 ns | 4,436,884 flow sets/s |
| Dense LU, 32×32 | 400 | 1.26 ms | 3.16 µs | 316,331 solves/s |
| Dense LU, 64×64 | 400 | 6.32 ms | 15.79 µs | 63,340 solves/s |
| Dense LU, 96×96 | 100 | 4.55 ms | 45.49 µs | 21,981 solves/s |
| N-1 study, 10-bus radial | 20 | 311.54 µs | 15.58 µs | 64,197 studies/s |
| Economic dispatch, 20 units | 2,000 | 4.14 ms | 2.07 µs | 483,345 dispatches/s |
| Frequency simulation, 60 s RK4 | 50 | 18.44 ms | 368.85 µs | 2,711 simulations/s |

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

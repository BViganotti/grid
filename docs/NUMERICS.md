# Numerics

Grid uses IEEE-754 `f64` throughout. This document records the tolerances and
numerical choices so results can be interpreted rather than treated as exact.

## Load flow

- Convergence metric: maximum absolute bus power mismatch in per unit.
- Default tolerance: `1e-8` pu (about `1e-6` MW on a 100 MVA base).
- Typical demo mismatch after convergence: `1e-10` to `1e-15` pu.
- Angle updates are capped at 0.5 rad and voltage updates at 0.2 pu per
  iteration; damping defaults to 1.0.
- A voltage below 0.05 or above 3.0 pu, or any non-finite state, terminates the
  attempt.
- Residual history records every iteration of the final attempt. `max_mismatch`
  is the final residual, not the worst one; `worst_mismatch` exposes the maximum.

The Jacobian is dense. LU uses partial pivoting with a relative threshold of
`1e-13` times the largest absolute matrix entry. A pivot at or below it is
reported singular. There is no iterative refinement.

## Per-unit conversion

Base impedance, admittance and current use the bus nominal kV and system MVA
base. Conversions are ordinary `f64` operations; no decimal or rational
arithmetic is used. Validation ranges keep values away from overflow and
underflow extremes, but a pathological network can still cause a numerical
failure, which is reported.

## Power balance

Flows are computed from solved complex voltages:

```
S = V · conj(I) · S_base
```

The reported balance residual is `generation − load − branch loss − shunt
consumption`. Tests require real residual below `1e-5` MW and reactive residual
below `1e-4` MVAr on converged cases. This is a consistency check of the
solution and flow formulas, not a claim of exact arithmetic.

## Frequency integration

- Classical RK4 with fixed step.
- Valid `dt`: 0.0001–1.0 s.
- Governor and swing derivatives are evaluated in MW, seconds and per unit.
- Mechanical power is clamped to generator limits after each step.
- Frequency at or below 1 Hz is rejected as a non-finite/failed state.
- Kinetic energy is `H_sys · S_base · (1+ω)²` MJ.
- Rate of change of frequency in a trace is a backward difference between
  recorded samples; decimation can lower the apparent peak slightly.
- The energy test uses zero damping and disabled governor response so the
  identity `ΔKE = ∫(Pm−Pe)·ω dt` is exact up to RK4 truncation; tolerance is
  `1e-6` MJ over a 3 s window.

## Dispatch bisection

- Demand tolerance default `1e-6` MW.
- Lambda interval stop when width `< 1e-12`, or iteration cap.
- Incremental costs and costs are evaluated directly from coefficients.
- Flat segments (`c=0`) are not differentiable; the deterministic residual
  adjustment is documented in [`DISPATCH.md`](DISPATCH.md).
- Reserve sums are ordinary `f64` additions; shortfalls below `1e-9` are treated
  as met.

## Contingencies

Each contingency is an independent solve from a cloned network. There is no
warm start from the base case in v1, which avoids path-dependent results but
costs performance. Violations compare `f64` values directly; limits are taken
from the model.

## Determinism

- Ordered vectors and sorted Y-bus rows; no hash-map iteration in output paths.
- Fixed seeds for generated tests and fuzzing.
- No random numbers in solver, dispatch, dynamics or protection.
- Transcendental functions (`sin`, `cos`, `atan2`, `hypot`) come from the
  platform libm. Cross-platform last-bit differences are possible; tests compare
  with tolerances, not bit patterns, except deterministic within-build checks.
- Thread scheduling does not affect a single solve; the Studio serializes
  mutations behind one state lock.

## Reporting

A number is never promoted from a failed attempt. If a solve fails, status and
residuals are shown, flows are absent, and downstream studies refuse to run or
classify the case as non-converged. No nominal-voltage placeholder is substituted.

# Architecture

Grid is a single workspace of small, dependency-free crates. Data flows in one
direction: the model describes equipment, the solver computes a steady state,
dynamics and dispatch consume solver results, and the Studio exposes the whole
thing over loopback HTTP.

```
assets (HTML/CSS/JS) ──include_str!──┐
                                     v
network JSON ── parser ──> grid-model ──> grid-solver ──> grid-studio ──> browser
                              │                │              ^
                              └──> grid-dynamics ────────────┤
                              └──> grid-dispatch ────────────┘
```

## Crates

### `grid-model`

Owns identifiers, physical units, element structs, bounded builders and
topology. The model stores engineering units (MW, MVAr, kV, ohms, siemens) and
never silently converts. Validation returns typed errors and never panics.
Identifiers are dense `u32` newtypes; collections are vectors with hard caps.
The model has no knowledge of solvers, JSON or HTTP.

### `grid-solver`

Owns complex arithmetic, the system base, per-unit conversion, Y-bus assembly,
dense LU with partial pivoting and Newton–Raphson. The solver returns explicit
status: convergence, maximum iterations, singular Jacobian, Q-limit cycling or
invalid input. A non-converged result is always labelled and never used as if
it were a solution. Branch flows are computed from the solved voltages, not
from assumptions.

### `grid-dynamics`

Owns the uniform-frequency model. Generators contribute inertia and governor
droop; the swing equation integrates frequency with RK4; protection relays
observe voltage, current, loading and frequency, accumulate definite-time
delays and operate breakers. All state transitions are deterministic and
recorded as events.

### `grid-dispatch`

Owns merit-order/equal-incremental-cost economic dispatch using bisection on
the system lambda, reserve accounting, N-1 enumeration, island detection and
contingency classification. It calls the solver for each contingency; results
that fail to converge are reported as such, not hidden.

### `grid-studio`

Owns the loopback server, authentication token, bounded JSON parser/serializer,
API and embedded assets. The server binds only to `127.0.0.1`, requires the
token on every API and SSE request, limits request sizes, and drops slow SSE
subscribers rather than growing memory without bound. The browser UI is
original HTML/CSS/JS with no external resources.

## Determinism

- Ordered vectors instead of hash maps determine all iteration order.
- No randomness except the authentication token and documented random grid
  generation in the fuzz harness; the latter takes an explicit seed.
- Floating-point tolerances are centralised in the solver options and
  documented.

## Failure philosophy

Every public operation that can fail returns `Result` or an explicit status.
Parsers enforce length, depth, count and numeric-finiteness limits. No code
path relies on `unwrap` for user input. Panics are reserved for invariant
violations that tests prove unreachable; the fuzz harness checks this.

## Threading

The Studio owns shared state behind a mutex. Each HTTP connection is handled by
one bounded thread. SSE subscribers receive events through bounded channels and
are removed when they fall behind. Solves are serialized by the state lock,
which keeps operations atomic and deterministic.

# Design decisions

These are the trade-offs behind Grid's shape. The target is a sound local
operations simulator, not a general power-systems framework.

## Standard library only

No crate is used at build or runtime. This eliminates supply-chain and internet
risk and forces explicit ownership of every parser, solver and server. The cost
is that JSON, HTTP, SSE, charts and the linear solver are maintained here. Each
is bounded and tested because it is in the trusted path.

## Positive-sequence balanced model

One complex voltage per bus keeps the model, UI and tests comprehensible. It
also means results are only valid for balanced planning/operations studies.
Unbalanced or electromagnetic behaviour is declared out of scope rather than
approximated with hidden assumptions.

## Explicit units, per-unit at the solver boundary

Operators and JSON use MW, MVAr, kV, ohm, siemens and Hz. The solver converts
once using a documented system base. This avoids unit bugs leaking into the UI
and makes analytic tests readable.

## Sparse Y-bus, dense Jacobian

Y-bus storage scales with branches and is the right representation for network
injection. The Newton Jacobian is dense because the supported size is small
(≤ 300 buses) and a robust partial-pivoting LU is easier to verify than an
unproven sparse iterative path. The limit is explicit; it is not a silent
performance cliff.

## Never fake a solve

A load-flow result always carries status and residual history. Branch flows are
only computed from a converged state. If reactive-limit switching, singular
Jacobians or iteration budgets fail, the failure is labelled. The Studio shows
the error instead of substituting nominal voltages. This is the central
soundness rule of the project.

## Flat start, warm restart only when justified

Flat start is deterministic and adequate for small networks. Warm starts are
used only across PV-to-PQ restarts where the previous state is physically close.
No hidden "last good solution" is used to make a diverged case look converged.

## Uniform frequency

A single global frequency with per-generator inertia and governor lag captures
primary response and RoCoF at low complexity. It deliberately does not attempt
inter-area modes, voltage stability or EMT. Energy accounting and governor
limits are tested so the simplification is at least internally consistent.

## Definite-time protection

Definite-time thresholds with explicit delays and timers are auditable. Inverse
curves, coordination and directional elements would require more settings and
test oracles; they are absent. Missing measurements never trip. Relays operate
once until reset. Breakers are the only component that mutates network status.

## Deterministic dispatch tie-breaking

Quadratic convex costs give a unique interior solution found by lambda
bisection. Flat marginal segments do not; Grid resolves them with a documented,
deterministic rule and does not claim uniqueness. Reserve is assessed separately
and shortfalls are reported rather than silently co-optimised.

## First-order N-1 without corrective actions

A contingency is a single outage followed by a solve. No redispatch or switching
occurs during the case. This is honest first-order analysis; labelling it
"secure" requires convergence and no voltage/loading violation. Islanding is
topological and explicit. Cascading is out of scope.

## Studio as an embedded loopback app

The product is a browser app because one-line diagrams, charts and tables are
natural there. The binary embeds original assets, binds loopback, uses a random
token and opens the browser. There is no CLI workflow and no database. State is
in memory; restarting resets the study. API and SSE exist so the UI is testable
headlessly and scenario scripts are reproducible.

## Bounded everything

Every parser, collection, stream and simulation has a hard cap. A slow SSE
client is evicted; a long JSON string is rejected; an oversized network is
refused with an error. Memory safety is not enough: a local tool should not be
able to consume arbitrary memory from a malformed document.

## No CI and no vendored code

Verification is local and documented. Every commit is expected to build and
pass tests, but the repository intentionally omits CI workflows per the project
requirements. No third-party source is vendored; the assets and algorithms are
original implementations.

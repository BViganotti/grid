# AC load flow

Grid solves the balanced AC power-flow equations with Newton–Raphson in polar
coordinates. The implementation is internal and uses no external solver or
oracle.

## Bus admittance matrix

The sparse Y-bus is assembled in `grid-solver/src/admittance.rs`. Lines
contribute series admittance plus half of their charging susceptance at each
terminal. Transformers contribute the tap block described in
[`MODEL.md`](MODEL.md). Bus shunts add `g + jb` to the diagonal.

Rows are sorted `(column, Complex)` lists. Storage is proportional to branches,
not buses squared. The Newton Jacobian itself is dense because the supported
problem size is bounded.

## Equations

For bus `i` with voltage magnitude `V_i` and angle `θ_i`:

```
P_i = V_i Σ_j V_j (G_ij cos θ_ij + B_ij sin θ_ij)
Q_i = V_i Σ_j V_j (G_ij sin θ_ij − B_ij cos θ_ij)
θ_ij = θ_i − θ_j
Y_ij = G_ij + jB_ij
```

Specified active injection is online generation minus online load. Specified
reactive injection is negative load reactive power except at PV/slack buses,
where reactive power is solved.

## Unknowns and mismatches

- Slack: `V` and `θ` fixed.
- PV: `P` and `V` fixed, `θ` unknown, `Q` solved.
- PQ: `P` and `Q` fixed, `V` and `θ` unknown.

The mismatch vector is:

```
ΔP_i = P_i^calc − P_i^spec        for every non-slack bus
ΔQ_i = Q_i^calc − Q_i^spec        for every PQ bus
```

Initial state is a flat start: PV/slack magnitudes at their setpoints, PQ
magnitudes at 1.0 pu, all angles zero. After a reactive-limit restart the
previous voltage vector is used as a warm start.

## Jacobian

The dense Jacobian uses the standard polar derivatives:

```
H_ij = V_i V_j (G_ij sin θ_ij − B_ij cos θ_ij)      i ≠ j
H_ii = −Q_i − B_ii V_i²
N_ij = V_i (G_ij cos θ_ij + B_ij sin θ_ij)          i ≠ j
N_ii = P_i / V_i + G_ii V_i
M_ij = −V_i V_j (G_ij cos θ_ij + B_ij sin θ_ij)     i ≠ j
M_ii = P_i − G_ii V_i²
L_ij = V_i (G_ij sin θ_ij − B_ij cos θ_ij)          i ≠ j
L_ii = Q_i / V_i − B_ii V_i
```

The linear system is `J · Δx = −mismatch`. Updates may be damped and are
limited per iteration to 0.5 rad and 0.2 pu by default. A voltage outside
0.05–3.0 pu or any non-finite state ends the attempt with `numerical_failure`.

## Convergence

The residual is the largest absolute mismatch in per unit. Convergence requires
`residual ≤ tolerance` (default `1e-8`). Every attempt returns its residual
history. The Newton loop has a hard iteration cap and never reports
`converged` above tolerance.

Statuses:

| Status | Meaning |
|---|---|
| `converged` | residual within tolerance |
| `max_iterations` | iteration budget exhausted |
| `singular_jacobian` | LU pivot below the relative threshold |
| `numerical_failure` | non-finite or extreme state |
| `q_limit_cycle` | reactive switching exceeded its budget |

A non-converged result still carries the last voltage state and diagnostics,
but branch flows are refused with `SolverError::NotConverged`. This prevents a
failed solve from being presented as an operating point.

## Reactive limits

After a converged attempt, each PV bus's solved generator Q is compared with the
aggregate limits. A violation fixes net reactive injection at the limit and
switches that bus to PQ for a new warm-started solve. The number of switches is
bounded; exceeding the budget yields `q_limit_cycle`. A PV bus with no online
generator is rejected before iteration because it has no reactive source.

## Branch flows

Flows are computed from the solved complex voltages, never from schedules.

For a line with series admittance `y` and total charging `b`:

```
I_from = (V_from − V_to) y + j(b/2) V_from
I_to   = (V_to − V_from) y + j(b/2) V_to
S_from = V_from conj(I_from) · S_base
S_to   = V_to   conj(I_to)   · S_base
loss   = S_from + S_to
```

For a transformer the tap currents are:

```
I_from = (y/|t|²) V_from − (y/conj(t)) V_to
I_to   = −(y/t) V_from + y V_to
```

Currents are converted with the sending-bus current base. Loading is the larger
terminal apparent power divided by the branch MVA rating. Bus shunts are
included in the system loss total, so:

```
generation − load − branch loss − shunt consumption ≈ 0
```

The residual is exposed in `FlowResult::balance_residual_mw` and checked in
tests.

## Limits

The Newton solver accepts at most **300 buses** (600 equations) because the
Jacobian is dense and solved with LU. The model can hold more, but the Studio
rejects scenarios above 300 buses and the solver returns `too_many_buses`
explicitly. A sparse iterative linear solver is future work, not silently
approximated.

Dense LU uses partial pivoting and a relative pivot tolerance of `1e-13` times
the largest matrix entry. Singular or non-finite systems return typed errors.

## Testing

- A two-bus radial case is checked against an analytic loss/current identity.
- Three- and five-bus networks are checked against an independent
  Gauss–Seidel implementation in `tests/src/reference.rs`.
- Power balance is checked on every converged randomized network.
- One thousand randomized networks are solved; each either converges with a
  validated residual or fails explicitly.
- Reactive-limit, islanding, option, singular and non-convergence paths have
  dedicated tests.

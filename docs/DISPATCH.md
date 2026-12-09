# Dispatch and N-1 contingencies

## Economic dispatch

Each online generator has a convex quadratic cost:

```
C_i(P) = a_i + b_i P + c_i P²
dC_i/dP = b_i + 2 c_i P
```

For an unconstrained interior solution every unit has the same incremental cost
`λ`. With box limits `P_min ≤ P ≤ P_max`, the supply of unit `i` at a trial
lambda is:

```
P_i(λ) = clamp((λ − b_i) / (2 c_i), P_min, P_max)      when c_i > 0
```

Total supply is monotone in lambda. Grid bisects between the minimum and maximum
incremental costs until the demand residual is within tolerance (default
`1e-6` MW) or the lambda interval is tiny. The result reports the system lambda,
unit outputs, marginal costs, headroom, footroom, cost, served demand, unserved
demand and over-generation.

### Flat marginal segments

When `c_i = 0`, the supply curve is a step at `λ = b_i` and the optimum is not
unique. Grid resolves the residual deterministically at the flat price using
unit order and limits. The result is feasible and consistent; it does not claim
a unique solution. This is the only place where a tie-break is used.

### Infeasible demand

- Demand above online capacity: all units dispatch to `P_max`, status
  `demand_above_capacity`, and `unserved_mw` is reported.
- Demand below aggregate minimum: all units dispatch to `P_min`, status
  `demand_below_minimum`, and `overgeneration_mw` is reported.
- No online units: `no_generators` error.
- Bisection cannot close the residual: status `non_convergent`, with the
  residual in the error where applicable.

No result is rounded to hide infeasibility.

## Reserves

Reserve is assessed independently from optimisation:

```
up   = Σ max(P_max − P, 0)
down = Σ max(P − P_min, 0)
```

A requirement has up and down MW. The report lists each online unit's
contribution, totals, explicit shortfalls and whether both requirements are met.
Dispatch returns `reserve_shortfall` when energy is feasible but reserve is not.
Reserve is not co-optimised with energy in v1; the shortfall is reported rather
than hidden.

## N-1 analysis

`enumerate` produces targets in deterministic order: in-service lines,
in-service transformers, then online generators. A study is bounded by
`max_contingencies` (default 500); exceeding it returns `too_many_contingencies`.

For each contingency Grid clones the network, removes the element and then:

1. Rebuilds topology. If any island has no slack reference, classification is
   `islanded` with the number of unpowered buses. No fake voltages are produced.
2. Solves load flow with the same options as the base case. A non-converged
   attempt is `not_converged`; an invalid formulation is `invalid`.
3. Computes flows and checks every bus against its own voltage limits and every
   in-service branch against the study loading limit.
4. Classifies `secure` only when the solve converged and there are no
   violations; otherwise `violation` with a bounded list of violations.

The report includes base-case voltages, loading, violations and whether the base
is secure, plus counts by classification and an `n1_secure` flag. A secure base
is not assumed: base violations are displayed.

### Generator outages

When a generator outage leaves a PV bus with no online generator, that bus is
converted to PQ for the contingency case because it can no longer hold voltage.
A slack bus retains its external-grid angle reference convention even if its
generator is removed; this is a documented v1 limitation, not a claim that the
grid has another physical source.

### Violations

Voltage violations use the bus's configured `vmin`/`vmax`. Branch violations
use terminal apparent power divided by rating. Violations carry a structured
target (bus or branch), measured value, limit and a human-readable message.
At most 128 violations are recorded per contingency.

## Scenario scripts

`grid-scenario/1` documents sequence control actions and studies through the
same session code used by the Studio. Steps run in order, at most 64 per
request. `stop_on_error` defaults to true. Each step reports `ok`, `error` and
revision; a failed step never becomes a successful study result. See
[`API.md`](API.md) and [`examples/`](../examples).

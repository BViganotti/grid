# Model and per-unit conventions

Grid models a **balanced, positive-sequence** power system. One complex
voltage per bus represents all three phases; no zero- or negative-sequence
quantities exist in v1. This is the standard planning/operations approximation
and is the single most important scope boundary in the project.

## Engineering units

The model stores what an operator enters. Per-unit conversion happens only in
the solver.

| Quantity | Unit | Notes |
|---|---|---|
| Bus nominal voltage | kV | line-to-line |
| Line resistance, reactance | ohm | total three-phase series impedance |
| Line charging | siemens | total, split equally at terminals |
| Transformer rating | MVA | three-phase |
| Transformer impedance | per unit | on the transformer's own rating |
| Generator active power | MW | three-phase |
| Generator reactive power | MVAr | positive is injection |
| Load active/reactive power | MW / MVAr | positive is consumption |
| Frequency | Hz | nominal and simulated |
| Inertia constant H | s | on the generator MVA rating |

Capacities are hard and checked when elements are added:
2,000 buses, 8,000 lines, 2,000 transformers, 2,000 generators and 8,000 loads.
Every floating-point field must be finite and inside a documented interval.
Names are at most 64 bytes and may not contain control characters.

## System base

A `SystemBase` contains the three-phase MVA base and nominal frequency. For a
bus with nominal line-to-line voltage `V_kv`:

```
Z_base = V_kv² / S_base          [ohm]
Y_base = 1 / Z_base              [S]
I_base = S_base / (√3 · V_kv)    [kA]
```

The solver chooses each bus's own nominal voltage as its voltage base. A line
therefore converts its ohms using the sending bus. This is exact when both
terminals share a voltage level, which the model enforces within 2 %. Lines
between different nominal levels are rejected; use a transformer.

## Buses

A bus has an identifier, name, nominal kV, role and optional operating data:

- `Slack`: voltage magnitude and angle are fixed. Exactly one is required.
- `PV`: active power and voltage magnitude are fixed; reactive power floats.
- `PQ`: active and reactive injections are fixed; voltage floats.

Voltage limits default to 0.90–1.10 pu. A shunt conductance (MW at 1 pu) and
shunt susceptance (MVAr at 1 pu) may be attached. **Positive susceptance is
capacitive**, so it injects reactive power. The solver's shunt admittance is
`Y = g + jb` with `g = shunt_mw/S_base`, `b = shunt_mvar/S_base`; the power
drawn by the shunt is `|V|² conj(Y)`, which is negative reactive consumption
for positive `b`.

An optional normalised `(x, y)` position in `[0,1]²` controls diagram layout.
Missing positions are laid out by the browser.

## Lines

A line is a series impedance `r + jx` with total charging susceptance `b` and
a thermal rating in MVA. The model requires `r ≥ 0`, finite `x`, non-zero
impedance magnitude, `b ≥ 0` and a positive rating. Self-loops are rejected.
Lines may be in service or open; open lines are removed from the Y-bus but keep
their settings.

Per unit:

```
z_pu = (r + jx) / Z_base
y    = 1 / z_pu
b_pu = b_siemens · Z_base
```

The charging susceptance is split equally between the two terminal shunts.

## Transformers

Two-winding transformers store rated MVA, series impedance magnitude and
resistance in per unit on the **rated** base, a from-side tap ratio and a phase
shift. Validation requires `r ≤ z`, `0.5 ≤ tap ≤ 2.0` and
`|shift| ≤ 60°`.

The impedance moves to the system base with:

```
z_sys = (r_pu + jx_pu) · (S_base / S_rated)
t     = tap · exp(j·shift)
```

With series admittance `y = 1/z_sys`, the standard from-side tap admittance
block is:

```
Y_ff = y / |t|²
Y_ft = -y / conj(t)
Y_tf = -y / t
Y_tt = y
```

A positive tap raises the from-side voltage setpoint relative to the to side;
a positive phase shift advances the from side. No magnetising branch or
winding connection data is modelled.

## Generators

Each generator has a connection bus, scheduled MW, P limits, Q limits, rated
MVA, service state, inertia `H`, percent droop, governor time constant and a
convex quadratic cost `a + bP + cP²`. Coefficients are non-negative.

At a PV or slack bus the scheduled MW fixes the active injection. At a PQ bus a
generator contributes its scheduled MW and zero scheduled reactive power; this
uncommon arrangement is explicit rather than silently inferred. Reactive
limits are aggregated per bus and enforced by PV-to-PQ switching.

## Loads

Loads are constant-power `P + jQ`. Active demand must be non-negative; reactive
demand may be negative to represent a leading load. Service state is explicit.
Voltage-dependent ZIP loads are not implemented (see `LIMITATIONS.md`).

## Networks

A network also has a name, MVA base and nominal frequency (10–100 Hz). The
builder rejects duplicate identifiers, unknown bus references, self-loops,
voltage-mismatched lines and invalid numeric values. Validation additionally
requires exactly one slack bus.

Topology is recomputed on demand from in-service lines and transformers. It
reports connected islands, whether each island has a slack reference, online
generation/load totals and whether every island is a tree. Islands without a
slack are legal in the model but cannot be solved; the solver reports them
explicitly rather than pretending to energise them.

## Determinism

Collections are ordered vectors. There are no hash maps in model traversal and
no randomness. Given the same network and options, results are bit-for-bit
repeatable on the same build.

# Dynamics and protection

Grid's dynamic model is reduced-order and **uniform-frequency**: every online
generator shares one frequency. It is not an electromagnetic transient or
three-phase stability program. Within that scope the equations are explicit,
energy is accounted for, and results are never fabricated.

## Frequency state

For online generators `i`, the system inertia constant is:

```
H_sys = Σ H_i · S_rated_i / S_base        [s]
```

The swing equation with per-unit frequency deviation `ω = (f − f_nom)/f_nom` is:

```
2 H_sys dω/dt = (P_mech − P_elec − D·ω·S_base) / S_base
```

where `P_mech` is the sum of online mechanical powers in MW, `P_elec` is
electrical demand plus solved losses in MW and `D` is load damping in per-unit
power per per-unit frequency deviation. Multiplying through gives the form used
in code:

```
dω/dt = (P_mech − P_elec − D·ω·S_base) / (2·H_sys·S_base)
```

The kinetic energy stored at frequency deviation `ω` is
`H_sys·S_base·(1+ω)²` MJ. With zero damping and fixed mechanical/electrical
power, the change in kinetic energy equals `∫(P_mech−P_elec)·(1+ω) dt`, which a
test verifies numerically.

If online inertia is zero or all generators are offline, frequency is
undefined and the simulator returns `zero_inertia`/`no_generators`.

## Governors

Each generator owns a first-order governor:

```
target = P_ref − (ω / R) · S_rated        subject to deadband and limits
dP_mech/dt = (target − P_mech) / τ
```

- `R` is droop in per unit (`droop_percent / 100`). `R = 0` disables droop.
- The deadband is in hertz; frequency error inside it produces no response.
- The target and mechanical state are clamped to `[P_min, P_max]`.
- `P_ref` starts at the solved or supplied equilibrium output, so a balanced
  initial state has zero derivative.
- Positive `ω` (over-frequency) reduces mechanical power.

This captures primary frequency response (droop, deadband, lag, limits) but not
boiler/turbine reheat, steam pressure, AGC or secondary control.

## Equilibrium initialisation

`FrequencySimulator::from_load_flow` distributes each bus's solved generation
among generators at that bus in proportion to their scheduled MW (equal shares
when all schedules are zero). Electrical demand is online load plus branch and
shunt losses from `FlowResult`. The resulting total generation equals demand at
the initial operating point, so the frequency derivative starts near zero.
The allocation convention is documented because the load-flow result stores
bus-level, not unit-level, solved output.

## Integration

The state `[ω, P_mech_1 … P_mech_n]` is integrated with classical RK4 at a fixed
step. Hard limits:

- duration ≤ 3,600 s;
- `0.0001 ≤ dt ≤ 1.0` s;
- at most 200,000 steps per call;
- at most 100,000 stored samples.

The final state is always sampled. A frequency at or below 1 Hz, any non-finite
state or invalid arguments return a typed error. Traces expose minimum,
maximum, final frequency, maximum RoCoF estimated from adjacent samples and
mechanical-minus-electrical work.

## Protection

Relays are definite-time and observe a measurement snapshot:

| Function | Unit | Operates when |
|---|---|---|
| under-voltage | pu | `V < threshold` |
| over-voltage | pu | `V > threshold` |
| over-current | kA | `I > threshold` |
| under-frequency | Hz | `f < threshold` |
| over-frequency | Hz | `f > threshold` |
| overload | % | loading > threshold |

Thresholds and delays are validated. Each relay has a timer that accumulates
while the quantity is beyond the threshold and resets when it recovers or the
measurement is missing. When the timer reaches the delay, the relay operates
**once** until the engine is reset. Missing measurements never operate a relay.

The standard relay set covers the first 128 buses (under/over voltage), first
64 lines (overload and over-current at 120 % of rated current), plus system
under/over-frequency relays at nominal ± 1 Hz. It is a starting point, not a
coordination study.

## Breakers

A `BreakerPanel` owns one breaker per line, transformer and generator, initialised
from network status. Tripping or closing a breaker mutates the network:

- line → status open/in service;
- transformer → status open/in service;
- generator → service offline/online.

Already-open or already-closed operations are typed conflicts. The panel can
resynchronise from the network if status is changed elsewhere. Bus and system
relays have no breaker; a system under-frequency operation is logged, but load
shedding is not modelled.

## Studio cascade

After every operator action the Studio re-solves, then evaluates standard
protection with a 0.5 s step. Any breaker operation triggers another solve, up
to three protection rounds. Every trip and solve attempt is recorded in the
event log. If a trip islands the network without a slack, the solve error is
shown; the Studio does not invent a voltage for the island.

## Limitations

- Uniform frequency, no inter-area oscillation or voltage/frequency coupling.
- No exciter, AVR, PSS, turbine reheat, boiler, AGC or governor deadband
  hysteresis.
- No under-frequency load shedding, auto-reclose or protection coordination.
- Generator reactive limits act on steady-state load flow, not dynamics.
- Frequency studies are independent of the network's steady-state mutation:
  tripping a generator inside a frequency study does not change the Studio's
  network state.

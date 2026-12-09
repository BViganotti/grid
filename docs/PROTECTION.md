# Protection reference

Protection is modelled as definite-time relays plus breakers. Values are taken
from the latest converged load flow, not from schedules. Frequency relays use
the frequency supplied to the measurement snapshot.

## Relay timing

For each evaluation with step `dt`:

```
if measurement exists and threshold is exceeded:
    timer += dt
    if timer + epsilon >= delay: operate once
else:
    timer = 0
```

- A relay operates at most once until the engine is reset.
- If a relay is disabled, it neither accumulates nor operates.
- Missing measurements reset the timer; they never trip.
- The comparison epsilon is `1e-12` to make exact-delay tests stable.
- The Studio uses a 0.5 s evaluation step, so a 0.5 s relay can operate on the
  first post-event solve.

## Standard set

`ProtectionEngine::standard(network)` builds:

| Target | Function | Threshold | Delay |
|---|---|---|---|
| each of first 128 buses | under-voltage | bus `vmin` | 0.5 s |
| each of first 128 buses | over-voltage | bus `vmax` | 0.5 s |
| each of first 64 lines | overload | 100 % | 3.0 s |
| each of first 64 lines | over-current | 120 % of rated current | 2.0 s |
| system | under-frequency | nominal − 1 Hz | 0.5 s |
| system | over-frequency | nominal + 1 Hz | 0.5 s |

Rated current is `rating_mva / (√3 · from_bus_kv)` in kA. The standard set is a
demonstration starting point, not coordinated protection. It is bounded so the
relay count stays below 1,024 on large networks.

Voltage relays target buses. Buses do not have breakers in v1; the Studio logs a
voltage relay operation but cannot open a bus. Branch overload/over-current
relays target lines (and can target transformers), and generator/line targets can
be opened by the breaker panel. System frequency operations are logged; load
shedding is not implemented.

## Measurement snapshot

`Measurements` contains:

- bus voltage magnitudes in pu;
- branch current magnitude in kA (larger terminal);
- branch loading percentage;
- system frequency in Hz.

`Measurements::from_results` builds the snapshot from a converged `LoadFlow` and
`FlowResult`. Branch measurements are keyed by `BranchRef` (`line` or
`transformer`). Lookup is linear and deterministic.

## Breakers

One breaker exists per line, transformer and generator. States are `closed` and
`open`; invalid transitions are typed conflicts. Closing is always allowed by
the breaker panel itself; the following solve may reveal that the network is
unsafe or islanded. The Studio does not add hidden interlock logic beyond the
electrical checks.

## Extending protection

When adding a relay function:

1. Add the kind, unit, validation range and comparison direction.
2. Define which target and measurement it consumes.
3. Add a timer/one-shot test and a missing-measurement test.
4. Ensure the renderer and API expose the unit and threshold safely.
5. Document whether it can be applied to a breaker.

Do not reuse a threshold unit across different functions without converting.
Do not operate a relay from a non-converged flow.

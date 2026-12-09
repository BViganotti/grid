# Operations walkthrough

This walkthrough uses the built-in three-bus demo and reports values observed in
the Studio/API on the development machine. Small differences from solver
tolerances or a different sequence of actions are normal.

## 1. Start

```sh
cargo run -p grid-studio --release
```

The browser opens the three-bus 230 kV, 100 MVA, 50 Hz network. The initial
load flow converges in three Newton iterations with mismatch around `6e-11`:

| Bus | Voltage | Angle | Generation |
|---|---|---|---|
| North (slack) | 1.0200 pu | 0.00° | 70.78 MW / 34.6 MVAr |
| Mid (PV) | 1.0100 pu | −0.04° | 80.0 MW / −28.97 MVAr |
| South (PQ) | 1.0011 pu | −2.73° | 0 |

Line loadings are 13.3 %, 42.4 % and 34.8 %; total real loss is 0.778 MW and the
power-balance residual is at numerical noise. The 12 MVAr bus shunt at South is
capacitive.

## 2. Trip the mid–south line

Select **Mid-South** and press **Trip breaker**. The network remains connected
through North–South and North–Mid. The re-solve gives:

- South voltage falls to about **0.9802 pu** (still above the 0.9 pu limit);
- North–South loading rises to about **78.7 %** and carries roughly 152 MW;
- the event log records the operator trip and a converged solve.

No protection relay operates because no standard threshold is exceeded. Opening
another line that isolates the Mid bus produces an explicit
`island_without_reference` solve error instead of fabricated voltages.

## 3. Frequency study

Open **Frequency**, use a +20 MW load step, 20 s duration and 0.02 s step. In the
three-bus demo with a tripped mid–south line, the observed nadir was about
**49.81 Hz** with final recovery near **49.93 Hz** and peak RoCoF around
**0.19 Hz/s**. The chart marks the nadir and nominal frequency; mechanical power
rises as governors respond.

Tripping a generator in the frequency form is a uniform-frequency simulation
only. It does not mutate the steady-state network.

## 4. Economic dispatch

Open **Dispatch**, request 150 MW with 50 MW up and 20 MW down reserve. The
three-bus fleet (cheap 200 MW mid unit with `b=22`, costlier 300 MW north unit
with `b=28`) dispatches to a shared incremental cost, reports total cost and
shows headroom. If the reserve requirement exceeds aggregate headroom, status
becomes `reserve_shortfall` and the shortfall is shown in MW.

## 5. N-1

Open **N-1** and include generators. On the intact three-bus network, branch
outages that isolate the mid bus are `islanded`; generator outages remain
solvable because the slack bus keeps its external-grid reference and a PV bus
without generation is switched to PQ. Base-case voltage/loading violations are
reported separately from contingency counts. A non-converged case is never
counted secure.

## 6. Scenario scripts

The API can run the shipped scripts:

```sh
curl -X POST -H "X-Grid-Token: $TOKEN" -H "Content-Type: application/json" \
  --data-binary @examples/scenario_trip_frequency.json \
  http://127.0.0.1:PORT/api/scenario
```

Steps execute in order and the returned `scenario.steps` reports success or the
error for each step. `scenario_islanding.json` opens the two lines that isolate
the mid bus; the subsequent solve is unsolved and `solve_error` is populated.

## 7. Reset

**Reset** restores the baseline scenario (the last network loaded, including a
demo loaded from the Scenario tab) and clears dispatch, N-1 and frequency
reports. The event log is retained and the reset itself is logged.

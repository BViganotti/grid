# Scenario cookbook

A `grid-scenario/1` document can replace the network and run up to 64 ordered
steps through the Studio API. Every example here is accepted by
`POST /api/scenario`; missing fields use the same defaults as the Studio forms.

## Trip a line, then solve

```json
{
  "format": "grid-scenario/1",
  "steps": [
    {"action": "trip_line", "id": 1},
    {"action": "solve"}
  ]
}
```

If the outage islands a bus without a slack, `solve` still succeeds as a command
but the state has `solve.status = "not_solved"`, `solve_error` populated and no
flows. The scenario step reports `ok: true`; inspect the resulting state, not
just the step flag.

## Load change

```json
{"format":"grid-scenario/1","steps":[
  {"action":"set_load","id":0,"p_mw":120,"q_mvar":30}
]}
```

`p_mw` must be non-negative; `q_mvar` may be negative. Invalid values produce a
400 response and no mutation.

## Generator schedule and bus role

```json
{"format":"grid-scenario/1","steps":[
  {"action":"set_generator","id":1,"p_mw":90},
  {"action":"trip_generator","id":1},
  {"action":"set_bus_kind","id":1,"kind":"pq"}
]}
```

Tripping the only generator on a PV bus normally converts it to PQ automatically
before the solve. Explicit role changes are useful for studies but must preserve
exactly one slack.

## Frequency study

```json
{"format":"grid-scenario/1","steps":[
  {"action":"frequency","load_step_mw":20,"duration_s":20,"dt_s":0.02,"damping_pu":1.0}
]}
```

The generator-trip field is optional and simulation-only:

```json
{"action":"frequency","load_step_mw":0,"trip_generator":1,"duration_s":10,"dt_s":0.01}
```

A frequency step requires a converged current load flow; otherwise it returns a
conflict error.

## Dispatch and reserve

```json
{"format":"grid-scenario/1","steps":[
  {"action":"dispatch","demand_mw":150,"reserve_up_mw":50,"reserve_down_mw":20}
]}
```

Infeasible demand is a successful dispatch with an explicit status
(`demand_above_capacity`) and unserved MW, not an API error.

## N-1

```json
{"format":"grid-scenario/1","steps":[
  {"action":"contingency","include_generators":true,"loading_limit_percent":100,"max_contingencies":100}
]}
```

Non-converged or islanded cases remain in the report with their status; they are
never reported secure.

## Replace the network first

```json
{
  "format": "grid-scenario/1",
  "network": { "format": "grid-network/1", "buses": [], "…": "…" },
  "stop_on_error": true,
  "steps": [{"action": "solve"}]
}
```

The Studio validates the network and its Studio size limits before replacing the
baseline. A rejected replacement leaves the previous session untouched.

## Continue after errors

```json
{
  "format": "grid-scenario/1",
  "stop_on_error": false,
  "steps": [
    {"action": "trip_line", "id": 99},
    {"action": "solve"}
  ]
}
```

The first step is `ok: false` with `unknown line L99`, the second still runs, and
the report has `errors: 1`, `stopped_early: false`. With the default
`stop_on_error`, only the failing step is recorded.

## Shipped examples

- `examples/scenario_trip_frequency.json`: trip, dispatch, frequency, N-1.
- `examples/scenario_islanding.json`: isolate the mid bus; the final state is
  explicitly unsolved.
- `examples/README.md`: curl commands.

## Limits

- At most 64 steps.
- Nested `reset` and `scenario` actions are rejected to avoid recursion.
- Each step uses the same bounded parsers and model limits as the UI.
- A scenario response is a full state document plus `scenario`; large networks
  are bounded by the Studio’s 300-bus limit.

# Data formats

All formats are JSON, parsed by Grid's bounded parser (`MAX_INPUT_BYTES` 1 MiB,
depth 64, 200,000 values, 65,536-byte strings, 256 object keys). Duplicate
object keys are rejected. Numbers must be finite. Unknown fields are ignored;
wrong-typed optional fields are rejected rather than silently defaulted.

## `grid-network/1`

Required top-level `format` must equal `grid-network/1`. Required `buses` array.
Other arrays default to empty. Defaults are shown in parentheses.

```json
{
  "format": "grid-network/1",
  "name": "Three-bus mesh",          // "Untitled network"
  "base_mva": 100,                    // 100
  "frequency_hz": 50,                 // 50
  "buses": [...],
  "lines": [...],
  "transformers": [...],
  "generators": [...],
  "loads": [...]
}
```

Exactly one bus must have `kind: "slack"`, and the network must pass model
validation (unique IDs, known references, finite ranges, etc.).

### Bus

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | u32 | required | unique bus ID |
| `name` | string | `Bus <id>` | display name, ≤ 64 bytes |
| `kv` | number | required | nominal line-to-line kV |
| `kind` | string | `"pq"` | `slack`, `pv`, `pq` |
| `vm_setpoint` | number | `1.0` | pu, used by slack/PV |
| `vmin`, `vmax` | number | `0.9`, `1.1` | operating limits |
| `shunt_mw` | number | `0` | conductance at 1 pu |
| `shunt_mvar` | number | `0` | susceptance at 1 pu, positive capacitive |
| `x`, `y` | number | absent | diagram position in `[0,1]`; both required |

### Line

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | u32 | required | unique line ID |
| `name` | string | `Line <id>` | display name |
| `from`, `to` | u32 | required | bus IDs, not equal |
| `r_ohm`, `x_ohm` | number | required | series impedance |
| `b_siemens` | number | `0` | total charging susceptance |
| `rating_mva` | number | `100` | thermal rating |
| `status` | string | `"in_service"` | `in_service` or `open` |

### Transformer

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | u32 | required | unique transformer ID |
| `name` | string | `Transformer <id>` | display name |
| `from`, `to` | u32 | required | bus IDs |
| `rated_mva` | number | required | rated base |
| `z_pu`, `r_pu` | number | required | own-base impedance |
| `tap` | number | `1.0` | from-side tap |
| `shift_deg` | number | `0` | phase shift |
| `status` | string | `"in_service"` | `in_service` or `open` |

### Generator

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | u32 | required | unique generator ID |
| `name` | string | `Generator <id>` | display name |
| `bus` | u32 | required | connection bus |
| `p_mw` | number | required | scheduled MW |
| `pmax_mw` | number | required | maximum MW |
| `pmin_mw` | number | `0` | minimum MW |
| `qmin_mvar`, `qmax_mvar` | number | `∓0.5·pmax` | reactive limits |
| `rated_mva` | number | `max(pmax,1)` | rating |
| `in_service` | bool | `true` | service state |
| `inertia_h` | number | `4.0` | H in seconds |
| `droop_percent` | number | `5.0` | governor droop |
| `governor_tau_s` | number | `2.0` | governor lag |
| `cost` | object | all zero | `{a,b,c}` quadratic cost |

### Load

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | u32 | required | unique load ID |
| `name` | string | `Load <id>` | display name |
| `bus` | u32 | required | connection bus |
| `p_mw` | number | required | active demand, ≥ 0 |
| `q_mvar` | number | `0` | reactive demand |
| `in_service` | bool | `true` | service state |

## `grid-scenario/1`

```json
{
  "format": "grid-scenario/1",
  "network": { "format": "grid-network/1", "...": "..." },
  "stop_on_error": true,
  "steps": [
    {"action": "trip_line", "id": 1},
    {"action": "dispatch", "demand_mw": 150},
    {"action": "frequency", "load_step_mw": 20, "duration_s": 20, "dt_s": 0.02},
    {"action": "contingency", "include_generators": true},
    {"action": "solve"}
  ]
}
```

- `network` is optional. If present it replaces the current scenario first.
- `steps` is required, at most 64.
- A step whose `action` is `solve`, `dispatch`, `contingency` or `frequency`
  invokes that study; every other action is passed to the control dispatcher.
- `reset` and nested `scenario` steps are rejected.
- `stop_on_error` defaults to true. Errors are always recorded per step; they
  are never converted into a successful result.

The response is the normal state document plus `scenario`:

```json
{
  "format": "grid-scenario/1",
  "steps": [
    {"index": 0, "action": "trip_line", "ok": true, "revision": 3, "error": null}
  ],
  "errors": 0,
  "stopped_early": false,
  "revision": 8
}
```

## `grid-state/1`

The state document is an API projection, not a persistence format. Its top-level
keys and meaning are listed in [`API.md`](API.md). Key shapes:

- `network`: full `grid-network/1` document.
- `summary`: counts, online generation/load/capacity, inertia.
- `solve.buses[]`: bus, kind, `vm_pu`, `va_rad`, `va_deg`, injections,
  generation, load, `voltage_ok`, `q_limited`.
- `flows.branches[]`: branch `{kind,id}`, terminal P/Q, losses, currents,
  rating, loading.
- `dispatch.generators[]`: unit output, marginal cost, cost, headroom.
- `contingency.results[]`: target, status, violations, voltages, loading.
- `frequency.samples[]`: decimated time/frequency/mechanical/electrical trace.

A non-converged solve still renders its status, residual history and last
voltage state, but `flows` is null and `solve_error` explains why.

## Versioning

The format strings are strict. A new incompatible document shape will use a new
version string; Grid rejects unknown versions instead of guessing. Optional
fields may be added in a compatible way, while wrong types remain errors.

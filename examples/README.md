# Examples

All files are original Grid scenarios. They use the embedded formats and have
no external references.

| File | Contents |
|---|---|
| `two_bus.json` | Radial analytic example, 110 kV |
| `three_bus.json` | Meshed 230 kV network with slack and PV generation |
| `five_bus.json` | 110/230 kV network with a transformer, three generators and three loads |
| `scenario_trip_frequency.json` | Trip a line, dispatch, simulate a load step with a generator trip, then run N-1 |
| `scenario_islanding.json` | Open the two lines that isolate the mid bus and solve; demonstrates explicit island failure |

## Load a network

The Studio's **Scenario** tab accepts a `grid-network/1` document directly.
The HTTP API accepts the same document at `POST /api/network`:

```sh
curl -X POST \
  -H "X-Grid-Token: $GRID_TOKEN" \
  -H "Content-Type: application/json" \
  --data-binary @examples/five_bus.json \
  http://127.0.0.1:PORT/api/network
```

## Run a scenario script

`grid-scenario/1` documents contain an optional network and an ordered list of
steps. Steps are control actions (`trip_line`, `set_load`, ...) or studies
(`solve`, `dispatch`, `frequency`, `contingency`). At most 64 steps run per
request. `stop_on_error` defaults to true.

```sh
curl -X POST \
  -H "X-Grid-Token: $GRID_TOKEN" \
  -H "Content-Type: application/json" \
  --data-binary @examples/scenario_trip_frequency.json \
  http://127.0.0.1:PORT/api/scenario
```

The response includes a per-step report under `scenario` with `ok`, `error`,
`revision`, plus the final state. Scenario errors do not fabricate a successful
study; the failing step is labelled.

The commands above are development/API examples only. Normal use is the
browser Studio; there is no product CLI.

## Validation

`tests/tests/examples.rs` parses every file, solves the network examples and
executes the scripts through the same session API used by the Studio.

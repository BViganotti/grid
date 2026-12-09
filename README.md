# Grid

**Grid** is a local browser power-grid operations simulator written in Rust with
no external crates. Build a balanced network of buses, lines, transformers,
generators and loads; solve AC load flow with Newton–Raphson; trip equipment;
watch voltage, flow and frequency respond; run protection, economic dispatch and
N-1 studies — all in a live one-line diagram served from an embedded loopback
server.

Grid is intentionally **not** a database, CRDT, crash analyser, observability
platform or terminal UI. The product is the Studio that opens in your browser.

## Quick start

Requirements: stable Rust and a current browser. No npm, no database, no network
access at build or run time.

```sh
cargo run -p grid-studio --release
```

The launcher binds `127.0.0.1` on an ephemeral port, prints the authenticated
URL, opens the default browser and serves until terminated. All operation
happens in the Studio. Environment variables for development/testing:

- `GRID_PORT=<port>` binds a fixed port (closed if unavailable);
- `GRID_NO_OPEN=1` suppresses browser launch.

## What you can do

- Inspect buses, branches, generators and loads on a live SVG one-line diagram.
- Trip and close lines/transformers, trip and synchronise generators, adjust
  load demand and switch PV/PQ voltage control.
- Watch Newton diagnostics: status, iterations, mismatch, residual history,
  Q-limited buses and voltage violations.
- Run a frequency study with load steps and simulated generator trips; see
  nadir, final frequency, RoCoF and governor response.
- Run convex economic dispatch with reserve requirements and explicit
  shortfalls.
- Run deterministic N-1 analysis with islanding, voltage and overload
  classification.
- Load `grid-network/1` JSON, export the current network and run
  `grid-scenario/1` scripts through the API.
- Follow every solve, protection operation, study and operator action in the
  event log.

## Soundness rules

- No fabricated convergence: every solve carries status and residual history;
  branch flows are refused for non-converged states.
- No fabricated protection: missing measurements never trip; relays are
  definite-time and one-shot until reset.
- No fabricated contingency results: failed cases are `not_converged` or
  `invalid`, never `secure`.
- Bounded memory and parsing; malformed input returns typed errors.
- Positive-sequence, balanced model with a documented 300-bus dense-solver
  limit. See [limitations](LIMITATIONS.md).

## Workspace

| Crate | Purpose |
|---|---|
| `grid-model` | Network elements, validation, engineering units, topology |
| `grid-solver` | Complex arithmetic, dense LU, per-unit, Y-bus, Newton, flows |
| `grid-dynamics` | Frequency, governors, protection, breakers, events |
| `grid-dispatch` | Economic dispatch, reserves, N-1 contingency analysis |
| `grid-studio` | Bounded JSON, HTTP/SSE server, API, session, embedded UI |
| `grid-tests` | Cross-crate acceptance, reference solver and property tests |
| `grid-fuzz` | Deterministic random-grid and malformed-input harness |
| `grid-bench` | Wall-clock benchmarks using only `std::time` |

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Model and per-unit conventions](docs/MODEL.md)
- [AC load flow](docs/LOADFLOW.md)
- [Dynamics and protection](docs/DYNAMICS.md)
- [Dispatch and N-1](docs/DISPATCH.md)
- [Studio API](docs/API.md)
- [Data formats](docs/FORMATS.md)
- [UI guide](docs/UI.md)
- [Testing and hardening](docs/TESTING.md)
- [Coverage](docs/COVERAGE.md)
- [Benchmarks](docs/BENCHMARKS.md)
- [Security](SECURITY.md)
- [Verification record](docs/VERIFICATION.md)
- [Reproducibility](docs/REPRODUCIBILITY.md)
- [Design decisions](docs/DESIGN.md)
- [Glossary](docs/GLOSSARY.md)
- [Limitations](LIMITATIONS.md)

## Examples

`examples/` contains three `grid-network/1` networks and two
`grid-scenario/1` scripts (trip + dispatch + frequency + N-1, and an islanding
case). See [`examples/README.md`](examples/README.md).

## Build and verify

```sh
cargo build --release            # zero warnings
cargo test --workspace           # unit + acceptance + fuzz invariants
cargo test --workspace --release
cargo run -p grid-fuzz --release -- 2000
cargo run -p grid-bench --release
./scripts/coverage.sh            # needs llvm-tools-preview
```

The suite includes 1,000 deterministic randomized grids and exactly 1,000
malformed documents. Browser acceptance is scripted with Playwright in
`scripts/playwright_studio.cjs` (development-only, not a project dependency).

There is no CI/CD by design. The Makefile exposes local equivalents:
`make build`, `make test`, `make test-release`, `make bench`, `make fuzz`,
`make loc`.

## License

MIT. See [LICENSE](LICENSE).

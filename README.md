# Grid

Grid is a local browser power-grid operations simulator written in Rust with
no external crates. Build a balanced positive-sequence network of buses,
lines, transformers, generators and loads; solve AC load flow with
Newton–Raphson; trip equipment; watch frequency, voltage and flows respond;
run protection, economic dispatch and N-1 contingency studies — all in a
one-line diagram served from an embedded loopback HTTP/SSE server.

Grid is intentionally **not** a database, CRDT, crash analyser, observability
platform or terminal UI. The product is the Studio that opens in your browser.

```
cargo run -p grid-studio --release
```

The process binds `127.0.0.1` on an ephemeral port, prints the single
authenticated URL, and opens your default browser. There is no terminal
workflow: every operation happens in the Studio.

## Features

- Balanced per-unit AC network model (buses, lines, transformers, shunts,
  generators, loads, ratings, status).
- Dense Newton–Raphson load flow with PV/PQ switching and explicit
  convergence diagnostics; no fabricated solutions.
- Branch flows, losses, loading percentages and system totals derived from
  solved complex voltages.
- Uniform-frequency dynamics: swing equation, generator inertia, governor
  droop, load damping, RK4 integration and energy accounting.
- Protection engine: over/under-voltage, over-current, branch overload,
  under/over-frequency, definite-time delays and breaker lockout.
- Deterministic economic dispatch with quadratic costs, limits and
  spinning-reserve checks.
- N-1 contingency analysis with island detection and secure/violation
  classification.
- Embedded Studio: SVG one-line diagram, live values, strip charts, event log,
  breaker controls, dispatch and contingency panels.
- Bounded parsers and fuzz harness; malformed input fails cleanly.
- Examples, integration tests, benchmarks and documentation.

## Workspace

| Crate | Purpose |
|---|---|
| `grid-model` | Network elements, validation, units, topology, JSON-free model |
| `grid-solver` | Complex arithmetic, dense linear solve, per-unit, Y-bus, Newton–Raphson, flows |
| `grid-dynamics` | Frequency, governors, protection, breakers, event simulation |
| `grid-dispatch` | Economic dispatch, reserves, N-1 contingency analysis |
| `grid-studio` | Bounded JSON, HTTP/SSE server, API, embedded UI assets |
| `grid-tests` | Cross-crate acceptance and property tests |
| `grid-fuzz` | Deterministic malformed-input and random-grid harness |
| `grid-bench` | Wall-clock benchmarks using only `std::time` |

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Model and per-unit conventions](docs/MODEL.md)
- [Load flow](docs/LOADFLOW.md)
- [Dynamics and protection](docs/DYNAMICS.md)
- [Dispatch and contingencies](docs/DISPATCH.md)
- [Studio API](docs/API.md)
- [Limitations](LIMITATIONS.md)

## Build and test

```sh
cargo build --release
cargo test
cargo test --release
cargo run -p grid-bench --release
cargo run -p grid-fuzz --release -- 2000
```

No CI/CD is used, by design. No network access is required at build or run
time. Assets are compiled into the binary with `include_str!`.

## License

MIT. See [LICENSE](LICENSE).

# FAQ

### Is Grid a SCADA or a real-grid controller?

No. It is a local operations simulator with a physical model. It has no field
devices, protocols, telemetry, authentication for multiple users or persistence.
The UI uses the language of operations because that is the domain being learned
and tested.

### Why no external crates?

The requirement is standard library only. That removes supply-chain and runtime
network risk and keeps the trusted surface auditable. The cost is maintaining a
bounded JSON parser, HTTP/SSE server, linear solver and UI assets in-repo.

### Why is the solver limited to 300 buses?

The Newton Jacobian is dense and solved by LU. Beyond that size, dense cost and
memory dominate. A sparse iterative solver would be a different engineering
trade-off and is not silently faked. Networks above the limit are rejected with
a typed error.

### Why not use a sparse solve for the Jacobian?

The Y-bus itself is sparse, but the supported size is small. A well-tested dense
pivot solve is easier to reason about with the available time. Sparse iterative
methods introduce preconditioning and convergence questions that would need
their own test programme and failure semantics.

### Why does a line trip sometimes say `islanded` instead of showing voltages?

A radial branch outage can separate a load bus from the only slack. There is no
angle reference and no source in that island, so no AC solution exists. Grid
reports the island and unpowered buses rather than inventing a voltage.

### Why is the frequency generator trip separate from the steady-state network?

The frequency model is uniform-frequency and validates primary response; it does
not re-solve voltages during the transient. Mutating the steady-state network
inside a frequency request would blur which result is being reported. Trip the
network generator with a control action, then study frequency separately.

### Why no load shedding on under-frequency?

It is not implemented. System frequency relay operations are logged, but v1 does
not choose feeders to shed. `LIMITATIONS.md` records this.

### Why does dispatch not iterate network losses?

It is a single-period economic dispatch with an explicit demand input. If you
want to account for losses, include them in the demand or run a study based on
solved flows. Co-optimising dispatch with AC network constraints is out of scope.

### Why is a flat-cost dispatch result not unique?

With zero quadratic cost, the marginal cost is constant over a range. Any
allocation within limits at that price is optimal. Grid uses a documented
deterministic tie-break and reports a feasible result rather than pretending a
unique solution exists.

### Why is there no CI?

The project requirements explicitly forbid CI/CD. Local commands and the release
checklist are the verification mechanism. Every commit in the history was built
and tested locally.

### Why is there a token in the launch URL?

The browser needs an initial secret to authenticate subsequent requests. The
client moves it to `sessionStorage` and removes it from the visible address bar.
Another local process that observes the URL before cleanup could obtain it; this
is a documented local-tool trade-off. `GRID_NO_OPEN=1` is available if you do not
want the browser opened automatically.

### Can I use Grid without the browser?

The libraries and API are headless and tested. `cargo test` exercises the model,
solver, dynamics, dispatch and HTTP server without a browser. A dedicated CLI is
intentionally not the product; small batch tools live in `fuzz` and `bench`.

### Why does coverage not reach 100%?

Many branches are defensive transport, launcher or error-display paths. Coverage
is a diagnostic. The randomized, analytic, malformed and browser acceptance
tests are the primary correctness evidence. Uncovered lines are reviewed rather
than padded with superficial tests.

### How do I add my own network?

Paste a `grid-network/1` document in the Scenario tab and press **Validate &
load**, or POST it to `/api/network`. See `docs/FORMATS.md` for every field and
`examples/` for complete documents.

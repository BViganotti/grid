# Contributing

Grid is a standard-library-only Rust workspace. Contributions must preserve the
soundness rules and the local, browser-first product shape.

## Ground rules

- No external crates, vendored code, CDN, external fonts/assets or runtime
  internet access.
- Every crate keeps `#![forbid(unsafe_code)]`.
- No `.github/workflows` or other CI configuration.
- Every parser and collection has a hard limit. New input paths need limits.
- Never report convergence, protection operation or a secure contingency
  without the measured evidence. Failures must be typed and visible.
- The product is the browser Studio. A CLI may exist only for tests, benchmarks
  or batch scenarios; do not turn Grid into a terminal-only tool.
- Do not introduce database, CRDT, crash-analysis or observability scope.

## Development loop

```sh
cargo build
cargo test --workspace
cargo test --workspace --release
cargo run -p grid-fuzz --release -- 1000
```

Before a change is complete:

- add or update unit tests beside the code;
- add an acceptance test in `tests/tests/` when behaviour crosses crates;
- extend the fuzz corpus when adding a parser or input surface;
- keep `cargo build --release` warning-free;
- update the relevant document and `CHANGELOG.md` under Unreleased;
- if a limitation is unavoidable, write it in `LIMITATIONS.md` rather than
  hiding it.

## Style

- Match the surrounding module layout: element/validation code in the model,
  numerics in the solver, orchestration in Studio, acceptance in `tests/`.
- Prefer explicit status enums over sentinel values.
- Validate before mutating; return typed errors; avoid `unwrap` on user input.
- Use `textContent`/DOM construction for browser data, never dynamic HTML.
- Keep deterministic ordering; avoid hash-map iteration where output order
  matters.
- Comments should explain physical conventions and non-obvious invariants, not
  restate the code.

## Commit and delivery

- Commit each vertical slice with a buildable, test-passing state.
- Keep the workspace lockfile updated.
- Push regularly when a remote exists.
- Do not add CI. Verification evidence belongs in docs and the final report.

## Adding a new physics feature

1. Define the model data and validation.
2. Define units and per-unit conversion.
3. Write an independent or analytic test before trusting the implementation.
4. Add explicit failure paths and result diagnostics.
5. Expose it through the solver/dynamics/dispatch API without breaking the
   existing status semantics.
6. Add Studio rendering only after the headless result is tested.
7. Document the model and its limitations.

## Reporting issues

Include the scenario JSON, the exact command or UI steps, expected and observed
status/residual, and the platform/compiler version. Do not include live tokens.

## License

By contributing you agree that your work is licensed under the repository's MIT
license.

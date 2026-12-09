# Coverage

Coverage is measured with Rust's LLVM source-based instrumentation over the
entire workspace test suite. It is a diagnostic, not a correctness claim.

## Method

```sh
rustup component add llvm-tools-preview
./scripts/coverage.sh
```

The script:

1. rebuilds the workspace with `-C instrument-coverage` in
   `target/coverage-build`;
2. runs `cargo test --workspace` with one `.profraw` per process;
3. merges profiles with the toolchain's `llvm-profdata`;
4. reports with the toolchain's `llvm-cov`, excluding integration-test, fuzz and
   benchmark source files.

## Result

Measured on the development machine (macOS aarch64, Rust 1.100.1) with 22
instrumented test executables:

| Metric | Covered | Total | Percent |
|---|---:|---:|---:|
| Regions | 11,472 | 13,077 | **86.01%** |
| Functions | 1,012 | 1,160 | **85.38%** |
| Lines | 9,817 | 11,082 | **87.11%** |

These figures include inline `#[cfg(test)]` modules inside library source, so
they are higher than a production-only measurement would be. They exclude
`tests/`, `fuzz/` and `bench/` sources. The report is reproducible with the
script; machine and instrumentation versions will move the number slightly.

## Modules with lower coverage

- `grid-studio/src/state.rs` and `server.rs`: many error, shutdown, slow-client
  and browser-launch branches. Core paths, headless HTTP and Playwright are
  covered; rare transport failures are defensive.
- `grid-solver/src/error.rs`: display/conversion branches; the underlying
  conditions are tested elsewhere.
- `grid-studio/src/main.rs`: launcher process, exercised by Playwright/manual
  runs but not by `cargo test`.
- Dense LU singularity paths: covered by malformed and singular tests, but not
  every pivot arrangement.

Coverage is not used to justify untested behaviour. The randomized and
malformed suites exercise failure outcomes directly.

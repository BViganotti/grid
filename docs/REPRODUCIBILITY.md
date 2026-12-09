# Reproducibility

## Toolchain

- Rust stable, edition 2021, `rust-version = 1.75` in the workspace.
- `rust-toolchain.toml` pins the stable channel and requests rustfmt and clippy.
- No external crates are used by any workspace crate. `Cargo.lock` is committed
  and contains only workspace packages.

## Build

```sh
cargo build --release
```

The release profile enables opt-level 3, LTO, one codegen unit and `panic=abort`.
The build must complete with zero warnings. No build script downloads anything;
the browser assets are `include_str!` includes.

## Test

```sh
cargo test --workspace
cargo test --workspace --release
```

Tests use fixed seeds:

- malformed acceptance: `0xfeed_face_dead_beef`
- randomized grids: `0x5eed_1234_abcd_9876`
- fuzz default: `0x9e3779b97f4a7c15`
- fuzz test seeds: explicit constants in each test

The same source, compiler and seeds produce the same generated networks and the
same convergence outcomes. Floating-point results are deterministic for a given
build and platform; cross-platform last-bit differences are possible because
transcendental libm implementations can differ. Tests use tolerances, not bit
comparisons, except for deterministic scheduling values within one build.

## Fuzz

```sh
cargo run -p grid-fuzz --release -- 2000
cargo run -p grid-fuzz --release -- 2000 0x1234
```

The second argument is the seed. The harness prints counts and exits non-zero on
any invariant failure. It uses a SplitMix64 generator and does not read system
randomness.

## Benchmarks

```sh
cargo run -p grid-bench --release
```

Results are wall-clock and machine-dependent. Record the CPU, OS, compiler and
load conditions when comparing runs. The suite does not assert performance
thresholds or use synthetic scores.

## Coverage

```sh
rustup component add llvm-tools-preview
./scripts/coverage.sh
```

The full text report is written to `target/coverage/report.txt`. Coverage is
source-based LLVM instrumentation. See [`docs/COVERAGE.md`](docs/COVERAGE.md).

## Browser acceptance

Development-only Playwright:

```sh
GRID_NO_OPEN=1 GRID_PORT=8877 cargo run -p grid-studio --release
# copy the printed URL
npm install --no-save playwright
npx playwright install chromium
node scripts/playwright_studio.cjs "$GRID_URL"
```

The script fails on any page error or console error and writes
`/tmp/grid-studio.png`. Playwright is not a project dependency and is not needed
to build, test or run Grid.

## No CI

There is intentionally no `.github/workflows` or other CI configuration. The
Makefile exposes local equivalents: `make build`, `make test`,
`make test-release`, `make bench`, `make fuzz`, `make loc`.

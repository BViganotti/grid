# Release checklist

Grid has no CI. A release is a local, repeatable checklist. Do not publish if a
step fails or is skipped without documenting why.

## 1. Version and metadata

- [ ] Bump `workspace.package.version` in the root `Cargo.toml`.
- [ ] Update `CHANGELOG.md` with the dated version and a complete summary.
- [ ] Confirm `LICENSE` copyright line is current.
- [ ] Confirm `README.md` commands still match the build.
- [ ] Confirm `LIMITATIONS.md` reflects any new scope decisions.

## 2. Dependency and policy audit

- [ ] `Cargo.lock` contains only workspace packages (no registry crates).
- [ ] `rg 'extern crate|unsafe' crates` has no forbidden use; every crate has
      `#![forbid(unsafe_code)]`.
- [ ] No `.github/workflows` or other CI configuration exists.
- [ ] No vendored source, external font, CDN URL, analytics or telemetry.
- [ ] No database/CRDT/crash-analysis scope has slipped in.
- [ ] `PUSH.md` is only present if no remote exists (it should not be needed when
      the public remote is configured).

## 3. Build and tests

```sh
cargo build --release
cargo test --workspace
cargo test --workspace --release
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

All must pass. The release build must have zero warnings. Record the exact test
count from the output.

## 4. Hardening

```sh
cargo run -p grid-fuzz --release -- 2000
```

- [ ] Exit status zero.
- [ ] `malformed_rejected` equals all malformed/garbage attempts.
- [ ] `invariant_failures = 0`.
- [ ] Grid count and converged/nonconverged/rejected classification sum correctly.

## 5. Performance snapshot

```sh
cargo run -p grid-bench --release | tee /tmp/grid-bench.txt
```

- [ ] Results are plausible and not fabricated.
- [ ] Update `docs/BENCHMARKS.md` only with a new measured run, including
      environment and date.
- [ ] Do not assert performance regressions/improvements without repeated runs.

## 6. Coverage

```sh
./scripts/coverage.sh
```

- [ ] Confirm the total and note that inline tests are included.
- [ ] Update `docs/COVERAGE.md` and `FINAL_REPORT.md` if the number materially
      changes.
- [ ] Do not chase 100%; review uncovered failure paths instead.

## 7. Browser acceptance

```sh
GRID_NO_OPEN=1 GRID_PORT=8877 cargo run -p grid-studio --release
node scripts/playwright_studio.cjs "http://127.0.0.1:8877/?token=..."
```

- [ ] Script prints PASS.
- [ ] No page or console errors.
- [ ] Screenshot shows the one-line diagram, KPIs and inspector populated.
- [ ] Trip, frequency, dispatch, N-1 and five-bus load all exercised.
- [ ] Manual smoke: open the printed URL in a real browser and confirm the token
      disappears from the address bar.

## 8. Documentation and report

- [ ] README links resolve.
- [ ] `FINAL_REPORT.md` lists LOC, commit count, test count, coverage, benchmark
      numbers and remaining gaps.
- [ ] `docs/COVERAGE.md`, `docs/BENCHMARKS.md`, `docs/OPERATIONS.md` match the
      current code and measured values.
- [ ] Event/API/format docs match endpoint names and payloads.

## 9. Commit and push

- [ ] Every commit builds and tests (history was developed that way; do not
      squash vertical slices).
- [ ] Push the branch and tags if any.
- [ ] Verify `git status` is clean.
- [ ] Verify the GitHub repository is public and the default branch is current.
- [ ] Confirm at least 90 commits (target 100+).

## 10. Final smoke after push

- [ ] Clone the public repository into a temporary directory.
- [ ] `cargo build --release` and `cargo test --workspace` from the clone.
- [ ] Launch the Studio from the clone and complete one trip/solve cycle.
- [ ] Archive any release notes.

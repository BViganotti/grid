#!/usr/bin/env bash
# Source-based coverage using Rust's LLVM instrumentation.
# Requires: rustup component add llvm-tools-preview
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
COVERAGE_DIR="$ROOT/target/coverage"
BUILD_DIR="$ROOT/target/coverage-build"
rm -rf "$COVERAGE_DIR" "$BUILD_DIR"
mkdir -p "$COVERAGE_DIR"

TOOLCHAIN_BIN="$(dirname "$(find "$HOME/.rustup/toolchains" -name llvm-profdata 2>/dev/null | head -1)")"
if [ -z "${TOOLCHAIN_BIN:-}" ] || [ ! -x "$TOOLCHAIN_BIN/llvm-cov" ]; then
  echo "llvm-tools not found; run: rustup component add llvm-tools-preview" >&2
  exit 1
fi

echo "instrumenting workspace tests..."
CARGO_TARGET_DIR="$BUILD_DIR" \
RUSTFLAGS="-C instrument-coverage" \
LLVM_PROFILE_FILE="$COVERAGE_DIR/grid-%p-%m.profraw" \
  cargo test --workspace

echo "merging profiles..."
"$TOOLCHAIN_BIN/llvm-profdata" merge -sparse "$COVERAGE_DIR"/*.profraw \
  -o "$COVERAGE_DIR/grid.profdata"

echo "collecting objects..."
OBJECTS=()
while IFS= read -r candidate; do
  if file "$candidate" | grep -Eq 'Mach-O.*executable|ELF.*executable'; then
    OBJECTS+=(--object="$candidate")
  fi
done < <(find "$BUILD_DIR/debug/build" -type f -perm -u+x 2>/dev/null)

if [ "${#OBJECTS[@]}" -eq 0 ]; then
  echo "no instrumented executables found" >&2
  exit 1
fi

echo "reporting..."
"$TOOLCHAIN_BIN/llvm-cov" report \
  --instr-profile="$COVERAGE_DIR/grid.profdata" \
  "${OBJECTS[@]}" \
  --ignore-filename-regex='target/|/tests/|/fuzz/|/bench/' \
  | tee "$COVERAGE_DIR/report.txt"

echo
echo "full report: $COVERAGE_DIR/report.txt"

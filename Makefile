# Grid developer tasks. No external dependencies, no CI.
.PHONY: all build release test test-release fmt fmt-check lint run bench fuzz coverage examples verify clean loc

all: build test

build:
	cargo build

release:
	cargo build --release

test:
	cargo test

test-release:
	cargo test --release

fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

lint:
	cargo clippy --all-targets -- -D warnings

run:
	cargo run -p grid-studio --release

bench:
	cargo run -p grid-bench --release

fuzz:
	cargo run -p grid-fuzz --release -- 2000

coverage:
	./scripts/coverage.sh

examples:
	cargo run -p grid-bench --release -- --write-examples examples

verify: build test test-release fuzz

clean:
	cargo clean

loc:
	@find crates assets tests fuzz bench -type f \( -name '*.rs' -o -name '*.js' -o -name '*.css' -o -name '*.html' \) -exec cat {} + | wc -l

# Keeps this repo small: everything big lives in target/, and target/ is
# pure regenerable cache. `make tidy` prunes the fast-growing parts without
# forcing a full rebuild; `make clean` reclaims everything.

.PHONY: ci test fixtures bench fmt clippy clean tidy size

ci:
	cargo xtask ci

test:
	cargo xtask test

fixtures:
	cargo xtask fixtures

bench:
	cargo xtask bench

fmt:
	cargo fmt --all

clippy:
	cargo clippy --workspace --all-targets -- -D warnings

# Drop incremental + old artifacts, keep dependency build cache (rebuilds stay fast).
tidy:
	rm -rf target/debug/incremental target/debug/incremental-* target/flycheck0

# Reclaim everything (folder drops back to ~5 MB). Next build is a full one.
clean:
	cargo clean

# Show what is using space. Fails if target/ grew past 2 GB.
size:
	du -sh . target 2>/dev/null || true
	@sz=$$(du -sm target 2>/dev/null | cut -f1); \
	if [ -n "$$sz" ] && [ "$$sz" -ge 2048 ]; then \
		echo "target/ is $$sz MB — run 'make tidy' or 'make clean'" >&2; exit 1; \
	fi

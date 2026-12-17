# Picture Disc: plain Python 3.11+, no dependencies, and its Rust port (docs/rust.md):
# a Cargo workspace beside it until cutover. Heavy runs go through `LOWPRIO_HERE=1 lowprio make check`.
PY ?= python3
CARGO ?= cargo

.PHONY: test check rust

# The run tests need cores: PICTURE_DISC_CORES, or <work folder>/cores. Without them they skip.
test:
	$(PY) -m unittest discover -s tests

# The Rust half: formatting, lints as errors, and its tests (live core tests skip without cores).
rust:
	$(CARGO) fmt --check
	$(CARGO) clippy --locked --all-targets -- -D warnings
	$(CARGO) test --locked --release

# What CI and the pre-push check run.
check: test rust
	$(PY) scripts/check-repo
	$(PY) scripts/check-verdicts
	$(PY) -m compileall -q picturedisc

# Picture Disc: a Cargo workspace (docs/rust.md, "Crates and build"). Heavy runs go through
# `LOWPRIO_HERE=1 lowprio make check`.
CARGO ?= cargo

.PHONY: test check

# The live tests need cores: PICTURE_DISC_CORES, or <work folder>/cores. Without them they skip.
test:
	$(CARGO) test --locked --release

# What CI and the pre-push check run: formatting, lints as errors, the tests (the no-games
# rule is one, crates/disc/tests/repo.rs), and the rules run again over the work folder's
# takes with verdicts.
check:
	$(CARGO) fmt --check
	$(CARGO) clippy --locked --all-targets -- -D warnings
	$(CARGO) test --locked --release
	./picture-disc verdicts replay

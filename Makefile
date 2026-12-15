# Picture Disc: plain Python 3.11+, no dependencies.
PY ?= python3

.PHONY: test check

# The run tests need cores: PICTURE_DISC_CORES, or <work folder>/cores. Without them they skip.
test:
	$(PY) -m unittest discover -s tests

# What CI and the pre-push check run.
check: test
	$(PY) scripts/check-repo
	$(PY) scripts/check-verdicts
	$(PY) -m compileall -q picturedisc

# The frames repository's own check: every list parses and holds together.
# It runs Picture Disc's own checks, from a checkout beside this one.
PICTURE_DISC ?= ../picture-disc

.PHONY: check

check:
	$(PICTURE_DISC)/picture-disc takedown --check takedowns.tsv
	@set -- verdicts/*.tsv; if [ -e "$$1" ]; then $(PICTURE_DISC)/picture-disc verdicts check "$$@"; fi
	@! git ls-files 2>/dev/null | grep -iE '\.(png|tar|gz|zip|7z)$$' || { echo "pictures and archives go in releases, never in git"; exit 1; }

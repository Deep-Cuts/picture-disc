# Verdicts

`<system>.tsv`, one line per verdict on a take, in Picture Disc's verdict
format 1 (its docs/design.md section 8 and docs/review.md):

```
# Picture Disc verdicts, format 1: system, sha1, kind, take, verdict, reason, ref, day
nes	<40 hex>	snap	<16 hex>	bad	story	#4	2027-01-05
```

`ref` is the issue a line came from, which is the reporter's credit; it is
empty for the owner's own review. `make check` runs `picture-disc verdicts
check` over every list.

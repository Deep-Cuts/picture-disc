# Vision Title and Junk-Snap Auditor

`scripts/vision-audit` audits automated `suggestions.tsv` picks on badged contact sheets without reshuffling already-good gameplay frames. It keeps `=` as the default for both title and gameplay, so an auditor only records actual corrections.

## Sheet layout

Each contact sheet shows games for one system (`zx` or `c64`). Each game starts with a dark blue bar (`GAME <num>: <filename>`), followed by 1 or 2 rows of up to 16 candidate screenshots (`A`..`P`). The colored label strip sits ABOVE each thumbnail so it never covers the top row of game pixels:

- `[T]` (green): current rule pick for Title.
- `[G1]`..`[G4]` (blue): current rule picks for Gameplay, in rank order.
- `[T-alt]` / `[G-alt]` (amber): other kept takes not currently picked.
- `[rej]` (grey): rejected takes (`blank`, `boot`, and `unstable` are skipped).

## Output format

Write one line per game to your assigned picks TSV, no header, 4 tab-separated columns:

```text
<game_num>\t<title_action>\t<snap_action>\t<needs>
```

Examples:

```text
12	=	=	no
13	F	=	no
14	C	BDEF	no
15	A	-	yes
```

- `<title_action>`: `=` to keep `[T]` (only valid when `[T]` exists), a single letter `A`..`P` to replace Title, or `-` only if every picture is junk.
- `<snap_action>`: `=` to keep `[G1]`..`[G4]` in order (if you promoted one of `[G1]`..`[G4]` to Title, `=` drops it from Gameplay automatically without reshuffling the rest), 1 to 4 distinct letters `A`..`P` with no separator, or `-` for none.
- `<needs>`: `yes` whenever none of the chosen Gameplay images shows real active play (even if story/intro art or menus were used to fill Gameplay slots, or Gameplay is `-`), else `no`.
- Never repeat the resolved Title letter inside `<snap_action>`.

## Title rules

Always inspect `[T]` strictly by eye; never rubber-stamp bad rule picks.

1. Pick the best complete, un-faded title screen or loading art showing the game's name as a logo matching the filename in the blue header bar (not a cracker crew logo or another game).
2. If no logo exists, pick a clean named menu, credits page, or key art (NOT a dense plain-text wall of controls/instructions or a `Y/N` prompt).
3. When no real title screen is possible (for example, a snapshot starting straight in play, or only a plain-text instructions wall before play), **any clean gameplay image (including a duplicate gameplay image from `[G-alt]` or `[rej]`) is fine for Title**. Prefer a clean duplicate or extra gameplay frame from `[G-alt]` or `[rej]` for Title when available so Gameplay can still keep 4 images; otherwise promote a clean representative opening gameplay frame (such as `[G1]`) to Title and pad Gameplay up to 4 from remaining clean frames if available. Never leave Title as `-` when clean gameplay frames exist; write `-` only if every single picture is junk.
4. **Never replace clean gameplay with a bare keyboard/joystick controls diagram or a copyright-only box** unless the screen displays a true game title logo.
5. Write `=` when `[T]` is already the best available Title.

## Gameplay rules (conservative junk-snap audit)

Target **4 images** in Gameplay whenever 4 distinct clean frames exist.

**Default is `=`.** When 4 good, distinct gameplay frames are already picked, do NOT swap or reorder `[G1]`..`[G4]` just to pick a slightly different moment of the same scene.

Override `<snap_action>` with explicit letters when:
1. One or more of `[G1]`..`[G4]` is genuinely broken or junk: completely black/empty frame, cracker intro, trainer menu, BASIC listing or error footer, `LOADING` banner, half-drawn/garbled screen, or identical duplicate.
2. Fewer than 4 Gameplay images are currently set (including when promoting one of `[G1]`..`[G4]` to Title reduces the count below 4) and distinct, clean frames sit in `[G-alt]` or `[rej]`: prefer distinct real gameplay frames first, and when shy on gameplay, pad remaining slots up to 4 with clean distinct in-game screens (menus, maps, selects, high scores) or **story/intro art pictures**.

**Story pictures can pad Gameplay when shy on real play, but do NOT qualify as gameplay.** If none of the chosen Gameplay images shows real active play, set `<needs>` to `yes`.

## Never Title, Never Gameplay

- **Commodore 64:** cracker crew intros/logos/greetings/readmes, `"cracked by"` or crew `"presents"` screens, trainer cheat menus (`UNLIMITED LIVES Y/N`), blue `READY.` screens, disk directories, `LOADING` / `LOADING GAME` / `INSERT DISK`, cartridge freezer splashes, uniform repeated-character decrunch fills, striped/PETSCII garbage, blank or completely black frames.
- **ZX Spectrum:** BASIC program listings (`10 REM ...`), BASIC footers (`0 OK, 0:1`, `9 STOP statement`, `Scroll?`, `(C) 1982 Sinclair Research`), tape `Program:` / `Bytes:` / `STOP THE TAPE` screens, cracker/copier screens, dense plain-text instructions/controls walls when art or gameplay exists, blank or striped/half-drawn frames.

## Commands

```bash
# Build badged contact sheets (needs Pillow; never reads verdicts.tsv)
uv run --with pillow python3 scripts/vision-audit sheets \
  --work "$WORK" --system c64 --list "$WORK/review/c64-100-d.txt" \
  --out /tmp/audit/c64 --batches 2 --cap 16

# Validate one batch picks TSV (stdlib only)
python3 scripts/vision-audit lint --dir /tmp/audit/c64 --batch b1 --picks /tmp/audit/picks/c64-b1.tsv

# Merge validated picks into suggestions.tsv (runs `picture-disc verdicts check` first)
python3 scripts/vision-audit apply --dir /tmp/audit/c64 \
  --picks /tmp/audit/picks/c64-b1.tsv /tmp/audit/picks/c64-b2.tsv \
  --work "$WORK" --merge

# Score baseline vs audited suggestions against verdicts.tsv after review
python3 scripts/vision-audit score --work "$WORK" --list "$WORK/review/c64-100-d.txt" \
  --baseline "$WORK/review/c64-100-d.rules.tsv" --audited "$WORK/review/c64-100-d.vision.tsv"
```

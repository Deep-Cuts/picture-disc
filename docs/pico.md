# Sega Pico (`pico`)

Core: `picodrive` (libretro/picodrive, pinned in `cores/cores.toml`). **Non-commercial**,
approved for capture only (2026-12-28).

- No BIOS. Dumps: `.md`; No-Intro list "Sega - PICO". A `.md` alone is read as the Mega
  Drive's, so capture with `--system pico`.
- The red button is RetroPad B and the pen's is A. Start lifts and lowers the pen, so it
  starts nothing, and B is the start button. R turns the storybook's page, which is how many
  games reach a new scene, so the system presses it in turn with the buttons (`mash`).
- The core's storyware overlays are not used: there are no pages to draw them from.

Measured 2026-12-28 on the desktop, 6 dumps: 6 of 6 captured, 41 s CPU a dump median (most
52 s), 580 MB peak, 7.2 takes a dump.

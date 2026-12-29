# Picture Disc

Deterministic headless libretro frame capture in Rust (GB, GBC, NES, C64, ZX Spectrum, DOS), keyed by dump SHA-1.

## Commands

- `./picture-disc --help`: builds whatever changed and runs the binary from this checkout.
- `make test`: `cargo test --locked --release` (live tests need `PICTURE_DISC_CORES` or `<work folder>/cores`, otherwise they skip).
- `make check`: `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked --release`, and `./picture-disc verdicts replay`.
- `cargo install --locked --path crates/disc`: install `picture-disc` on `PATH`.
- `./picture-disc cores build`: build pinned libretro cores from `cores/cores.toml` with patches in `cores/patches`.

## Key docs

- `docs/design.md`: architecture and overall plan.
- `docs/setup.md`: building Picture Disc, core pins, and dependencies.
- `docs/batches.md`: lists, scan, batch capture, and running on Switchyard places.
- `docs/picking.md`: frame picking rules and rejection reasons.
- `docs/missing-pictures.md`: known causes of missing titles or gameplay.
- Per-system notes: `docs/c64.md`, `docs/zx.md`, `docs/dos.md`, `docs/gb.md`, `docs/nes.md`.
- `docs/formulas.md`: capture formulas, the automatic search, complete and excluded games.
- `docs/hand.md`: playing games further by hand.
- `docs/server.md`: optional `picture-disc serve` Studio server and Liner Notes sibling setup.

## Switchyard and `lowprio`

- `.yard.toml` defines `[remote]` Docker runs on Switchyard places with `$YARD_VOLUME_ROMS` mounted read-only and `outputs = ["work"]`.
- Any desktop-bound build or batch capture reading local `/scratch/picture-disc` or `/mnt/pd-roms` must run via `LOWPRIO_HERE=1 lowprio ...`, which queues locally on Switchyard via `yard exec --here` (logged, memory-checked, and serialized on the main line).
- Never run heavy `cargo` builds, `make check`, or batch capture loops bare on this desktop.

# Core patches

Patches to the pinned cores (`cores/cores.toml`), in a folder per source
repository: `vice/` is libretro/vice-libretro, which both `vice_x64sc` and
`vice_x64` are built from. A core is built with the patches its table in
`cores.toml` lists, in that order, and no others: `vice_x64sc` with
`vice/0001`, `vice_x64` with none.

**Licence.** Each patch changes a core's source, so it carries that core's
licence, not this repository's MIT licence: everything under `vice/` is
GPL-2.0-or-later, as VICE is. Keeping them here, in the open, is what lets a
core built with them be handed on with its source.

**Building.** `picture-disc-rs cores build` applies them to a checkout at the
pin with `git apply`, after checking each file against the sha256 in
`cores.toml`, and records their names and sha256s in the build record, where
a capture finds them for its recipe (`core_patches`). `--unpatched` leaves
them out. `scripts/build-cores` (Python, until cutover) applies none.

**Adding one.** `changes_frames = false` means a capture gives the same
frames with the patch and without, shown by `picture-disc-rs dev purity`
between the two builds on the system's proof set. A patch that changes frames
makes another pin. A patch a recipe has named is never edited, since its
sha256 is in the recipe: a fix to it is a new patch on top.
[docs/vice-patches.md](../../docs/vice-patches.md) says how each was checked
and what it saves.

- `vice/0001-audio-video-enable.patch`: VICE answers
  `RETRO_ENVIRONMENT_GET_AUDIO_VIDEO_ENABLE`. Frames the frontend won't read
  aren't rendered, and sound it won't hear isn't made; what a game can read,
  and every frame that is drawn, stays the same.

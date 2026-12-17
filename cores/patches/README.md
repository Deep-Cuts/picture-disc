# Core patches

Patches to the pinned cores (`cores/cores.toml`), one folder per core, applied
in name order with `git apply` to a checkout at the pin.

**Licence.** Each patch changes a core's source, so it carries that core's
licence, not this repository's MIT licence: everything under `vice/` is
GPL-2.0-or-later, as VICE is. Keeping them here, in the open, is what lets a
core built with them be handed on with its source.

**Status.** Prototypes. `scripts/build-cores` applies none of them and no system
runs a patched core. [docs/vice-patches.md](../../docs/vice-patches.md) says
what each one does, what it saved and how it was checked, and how a build
would apply them and record them in the build record.

- `vice/0001-audio-video-enable.patch`: VICE answers
  `RETRO_ENVIRONMENT_GET_AUDIO_VIDEO_ENABLE`. Frames the frontend won't read
  aren't rendered, and sound it won't hear isn't made; what a game can read
  stays the same.

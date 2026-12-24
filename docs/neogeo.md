# The Neo Geo

Added 2026-12-23 with the other systems the review board had listed as not
started. This note keeps how a Neo Geo game runs and what the first games
showed.

## How a Neo Geo game runs

- **Geolith at its pin** (BSD-3-Clause). FinalBurn Neo and the MAME 2003
  cores run the library's sets as they are, but both forbid commercial use,
  so neither is pinned here (design section 5).
- **Geolith reads TerraOnion's `.neo`, not a MAME set.** lithogen
  (BSD-3-Clause, pinned by commit in `docker/yard.Dockerfile`) makes one from
  a set: it finds the set by its zip's name, takes each ROM by name or CRC32,
  and undoes the encryption MAME's Neo Geo cart devices undo at load. On a
  place, `scripts/library-run neogeo` runs it over rime's `neogeo` folder into
  a `neo/` folder of the place's checkout before each chunk (ignored by git), then batches that folder. The
  `.neo` files are never kept: lithogen makes the same bytes from the same set,
  so each dump's sha1 is the same every time. `neogeo.zip` is the BIOS, which
  lithogen passes over.
- **A dump's sha1 is its `.neo`'s**, not its MAME zip's: the file the core
  ran is the one a verifier needs.
- **The home console's BIOS** (`geolith_system_type` `aes`): `aes.zip` from a
  recent MAME set, which rime's RetroBIOS tree (`bios-retrobios/SNK/Neo Geo`)
  holds and `run::bios_dirs` searches. The arcade BIOS would want coins.
- **The pad flow**, as the other consoles: Start starts, RetroPad B is the
  Neo Geo's A (its first button), A is its B. Select is the coin, never
  pressed (`no_select`).
- **4:3** (`aspect`): the 320 by 224 picture is scaled to its display aspect.

## The first games (2026-12-23)

Seven sets from rime's library, on the desktop: Art of Fighting, Metal Slug,
King of Fighters '98, Pulstar, Garou, 2020 Super Baseball and Samurai
Shodown. All seven gave a title and four gameplay takes. A dump took a median
13.4 s of CPU (74 s for the two whose play the search had to find), 395 MB at
most. States repeat (`dev repeats` on Metal Slug: 6 of 6).

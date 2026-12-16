# Picture Disc frames

Title screens and gameplay frames of old games, captured by
[Picture Disc](https://github.com/Deep-Cuts/picture-disc). It runs each game
headless from a verified dump, picks the frames by rule, and every frame is
looked at by a person before it goes out. Each one is keyed by the sha1 of
the dump it came from, so anyone with the same file can make the same frame
again and check it.

This repository holds text: the verdicts on takes, the known bad screens and
the takedown list. The pictures are only in its releases.

## Credit

Every frame carries this line inside its PNG:

> Captured by Picture Disc from a verified dump, nes sha1:<40 hex>. The game
> belongs to its publisher.

We claim no rights in these frames; each game and its screens belong to
their publisher. They are published for identification and history, with
credit, and taken down on request.

## Getting them

Only the latest release keeps its pictures, so fetch from these addresses:

```
https://github.com/Deep-Cuts/picture-disc-frames/releases/latest/download/index.tsv.gz
https://github.com/Deep-Cuts/picture-disc-frames/releases/latest/download/nes.tar
https://github.com/Deep-Cuts/picture-disc-frames/releases/latest/download/SHA256SUMS
```

| Asset | What it holds |
|---|---|
| `index.tsv.gz` | One line per take |
| `recipes.tsv.gz` | Each recipe the index names, by id, as JSON: the core, its commit, options and presses |
| `<system>.tar` | The system's PNGs, as `<system>/<sha1>/<take>.png` |
| `takedowns.tsv` | The takedown list the release honoured |
| `CREDITS.md` | The cores and dump lists behind the frames, and the licence |
| `SHA256SUMS` | Every other asset |

Untar every system into one folder and gunzip the index beside them, and you
have the layout Liner Notes reads (`index.tsv` and `<system>/<sha1>/<take>.png`).

The index, format 1, tab-separated:

```
# Picture Disc index, format 1: system, sha1, list, kind, rank, take, width, height, bytes, frame, recipe, by, day
nes	<40 hex>	no-intro	title	1	<16 hex>	256	240	1697	210	<12 hex>	owner	2027-01-03
```

`kind` is `title` or `snap` (gameplay), and rank 1 is the one to show when you
show one. `list` is the public dump list that names the dump (No-Intro,
Redump, TOSEC or libretro's homebrew list); join the sha1 to a game's name
through that list, since nothing here carries names. A take id is the first 16
hex digits of the sha256 of its width, height and RGB pixels, so it's the same
on every machine. For a game with several dumps, Liner Notes shows the
best-region dump that has takes.

`frame` counts frames from power-on: run the dump on the core the take's
recipe names, built at its commit, with the recipe's options, pressing what
its `inputs` say (`[frame, button, frames held]`), and that frame is the take.

## Sending frames

Have a dump nobody has frames of, or a better frame of one? Run
`picture-disc capture --share FILE` on your own copy and paste the file it
writes into a [frames for a dump](../../issues/new?template=frames-for-a-dump.yml)
issue. It holds frame numbers and recipes, never a picture. The frames are
made again here from the owner's own copy of the same dump; when every take
matches, they are credited to your GitHub login in the index's `by` column,
and they are looked at like every other take before a release.

## A wrong frame

Open a [wrong frame](../../issues/new?template=wrong-frame.yml) issue with the
dump's sha1, the take and what's wrong. Pull requests aren't taken: each issue
is read, checked and turned into a line in `verdicts/<system>.tsv` by hand,
with the issue number as your credit. The frame stays out of every release
after that.

## Takedowns

If you hold the rights to a game and want its frames gone, open a
[takedown](../../issues/new?template=takedown.yml) issue, or write to the
address on the [Deep-Cuts organization page](https://github.com/Deep-Cuts).
Say which game, which system and who holds the rights. Every dump of that game
goes on `takedowns.tsv`, a release without them is cut the same day, and the
older release's pictures are deleted with it. A frame on the list stays out of
every later release. The code is untouched by any of this, since no frame
lives in its repository.

## Licence

The text in this repository and in each release (the index, recipes, verdicts,
screens, takedowns, credits and sums) is dedicated to the public domain under
[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/). The frames get
no licence from us.

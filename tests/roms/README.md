# Test ROMs

Freely licensed homebrew games, kept to test the runner. Each folder holds
the game as its author released it, its `LICENSE`, a `SOURCE` file (where it
came from, the tag, the sha1) and, for GPL games, GitHub's archive of the
tagged source, since the GPL asks for the source beside the binary. The DOS
games are FreeDOS's packages as its repository serves them, which carry
their sources inside (`SOURCE/`), and the Reconstruction of ZZT's release zip.
One file is made here from another: `snakez80` is Snake's tape (MIT) as a
.z80 snapshot, made by `crates/disc/tests/zxsnap/mod.rs`, as its `SOURCE` says.

Nothing else may go here, and `make check` fails on a ROM, disk, tape or
BIOS file anywhere else in the repository.

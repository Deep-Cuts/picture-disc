"""The pinned cores (cores/cores.toml) and what a built core says about itself.

`scripts/build-cores` builds each core at its pinned commit and leaves
three files in the cores folder: `<core>_libretro.so`, its licence as
`<core>_libretro.LICENSE`, and `<core>_libretro.json`, the build's record
(repo, commit, licence, the .so's sha256, compiler). A core from anywhere
else (a RetroArch install, the buildbot) has no record, so its commit is
unknown and the recipe says so; the .so's sha256 is in the recipe either way.
"""

from __future__ import annotations

import hashlib
import json
import tomllib
from pathlib import Path

PINS = Path(__file__).resolve().parent.parent / "cores" / "cores.toml"
FIELDS = {"systems", "repo", "commit", "committed", "licence", "licence_file", "make", "output", "note"}


def pins(path: Path = PINS) -> dict[str, dict]:
    """Core name -> its pin. Raises ValueError on a malformed table, so a typo
    can't quietly build or record the wrong thing."""
    with open(path, "rb") as f:
        data = tomllib.load(f)
    for name, pin in data.items():
        if not isinstance(pin, dict):
            raise ValueError(f"{name}: not a table")
        unknown = set(pin) - FIELDS
        missing = FIELDS - {"note"} - set(pin)
        if unknown or missing:
            raise ValueError(f"{name}: unknown {sorted(unknown)}, missing {sorted(missing)}")
        commit = pin["commit"]
        if not (isinstance(commit, str) and len(commit) == 40 and all(c in "0123456789abcdef" for c in commit)):
            raise ValueError(f"{name}: commit is 40 lower-case hex digits")
        if pin["output"] != f"{name}_libretro.so":
            raise ValueError(f"{name}: output is {name}_libretro.so")
        if not (isinstance(pin["make"], list) and pin["make"] and all(isinstance(a, str) for a in pin["make"])):
            raise ValueError(f"{name}: make is a list of strings")
    return data


def sha256(path: str | Path) -> str:
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def record_path(so: str | Path) -> Path:
    """`<core>_libretro.so` -> `<core>_libretro.json`."""
    so = Path(so)
    return so.with_name(so.name.removesuffix(".so") + ".json")


def record(so: str | Path, digest: str | None = None) -> dict | None:
    """The build record beside a core, when there is one and it is this very file
    (its sha256 matches); else None."""
    try:
        rec = json.loads(record_path(so).read_text())
    except (OSError, ValueError):
        return None
    if not isinstance(rec, dict) or rec.get("sha256") != (digest or sha256(so)):
        return None
    return rec


def commit(so: str | Path, digest: str | None = None) -> str | None:
    """The commit this core was built from, when its build record says so."""
    rec = record(so, digest)
    return rec.get("commit") if rec else None

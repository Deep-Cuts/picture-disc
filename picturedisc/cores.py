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
import re
import tomllib
from pathlib import Path

PINS = Path(__file__).resolve().parent.parent / "cores" / "cores.toml"
FIELDS = {"systems", "repo", "commit", "committed", "licence", "licence_file", "make", "output", "note", "patches"}
PATCH_FIELDS = {"file", "sha256", "changes_frames"}


def pins(path: Path = PINS) -> dict[str, dict]:
    """Core name -> its pin. Raises ValueError on a malformed table, so a typo
    can't quietly build or record the wrong thing."""
    with open(path, "rb") as f:
        data = tomllib.load(f)
    for name, pin in data.items():
        if not isinstance(pin, dict):
            raise ValueError(f"{name}: not a table")
        unknown = set(pin) - FIELDS
        missing = FIELDS - {"note", "patches"} - set(pin)
        if unknown or missing:
            raise ValueError(f"{name}: unknown {sorted(unknown)}, missing {sorted(missing)}")
        commit = pin["commit"]
        if not (isinstance(commit, str) and len(commit) == 40 and all(c in "0123456789abcdef" for c in commit)):
            raise ValueError(f"{name}: commit is 40 lower-case hex digits")
        if pin["output"] != f"{name}_libretro.so":
            raise ValueError(f"{name}: output is {name}_libretro.so")
        if not (isinstance(pin["make"], list) and pin["make"] and all(isinstance(a, str) for a in pin["make"])):
            raise ValueError(f"{name}: make is a list of strings")
        if not patches_ok(pin.get("patches", [])):
            raise ValueError(f"{name}: a patch is its file (<folder>/<name>.patch), sha256 and changes_frames")
    return data


def patches_ok(patches) -> bool:
    """Whether a pin's patches are well formed, each under a name of its own."""
    return (isinstance(patches, list)
            and all(isinstance(p, dict) and set(p) == PATCH_FIELDS and isinstance(p["changes_frames"], bool)
                    and isinstance(p["file"], str) and p["file"].endswith(".patch")
                    and isinstance(p["sha256"], str) and re.fullmatch("[0-9a-f]{64}", p["sha256"]) for p in patches)
            and len({p["file"].rsplit("/", 1)[-1] for p in patches}) == len(patches))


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


def recipe_patches(so: str | Path, digest: str | None = None) -> dict:
    """What a recipe says of the patches in this core: `core_patches`, each one's name and
    the first 12 hex digits of its sha256, as its build record lists them; nothing for a
    core built without any (`picture-disc-rs cores build` applies cores.toml's)."""
    rec = record(so, digest)
    patches = rec.get("patches") if rec else None
    return {"core_patches": [{"name": p["name"], "sha256": p["sha256"][:12]} for p in patches]} if patches else {}


def at_pin(pin: dict | None, commit: str | None, patches: list | None = None) -> bool:
    """Whether a core built from `commit` with `patches` (a build record's, or a recipe's
    core_patches) gives the pin's frames: the pinned commit, every patch one the pin lists,
    and none missing that changes frames. A patch that keeps frames may be there or not."""
    if pin is None or commit != pin["commit"]:
        return False
    if not isinstance(patches or [], list):
        return False
    found = set()
    for p in patches or []:
        name, sha = (p.get("name"), p.get("sha256")) if isinstance(p, dict) else (None, None)
        k = next((k for k, q in enumerate(pin.get("patches", []))
                  if q["file"].rsplit("/", 1)[-1] == name and isinstance(sha, str) and len(sha) >= 12
                  and q["sha256"].startswith(sha)), None)
        if k is None:
            return False
        found.add(k)
    return all(k in found for k, q in enumerate(pin.get("patches", [])) if q["changes_frames"])

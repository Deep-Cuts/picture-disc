"""Gameplay candidates and their scores, by rule (design section 6). No core here.

Everything works on a run's samples: every 6th frame's measures (bg, detail,
colours, diff, as frames.measures gives them) and its signature, the screen's
colour at every SIG-th pixel each way, starting half a step in. The
signature is what screens are compared by: the title against a candidate, a
probe against the untouched boot, a poke against its other half. Its colours
are numbered in the order a run first sees them, so a signature is a small
array, cheap to keep for every sample of a run and to save as a test fixture.
Starting half a step in matters: the consoles draw in 8 by 8 tiles, and a
point on each tile's corner misses most letters (Thwaite's Start, from a
page of text to a menu, changed 3% of such a grid and 11% of this one).

A candidate is a moving, non-blank sample far from the title with the
title's fixed part gone (local-capture.md section 4). On a line of play with
input (the played line after Start, a walk, a script) it must also answer
the pad: a poke holds Right for about a second, then Left from the same
state, and the two screens must differ. A title, a story page, a cutscene
or an attract demo runs the same whatever is held; play doesn't. Ranking
more than one take, the variety rule and rule rejects are phase 4
(df52098b); this picks one gameplay frame.
"""

from __future__ import annotations

import base64
import json
import lzma
import operator
from array import array
from dataclasses import dataclass

SIG = 4             # signature: every 4th pixel each way, from the 2nd (GB 40x36, NES 64x60, C64 96x68)
BLANK_SNAP = 0.95   # bg at or over this is a blank gameplay sample
APART = 0.30        # a candidate differs from the title in this share of the signature or more
LOGO = 0.70         # ... and matches the title's fixed part in less than this share of it
LOGO_HOLD = 3.0     # seconds: the title's fixed part held one colour this long around the title
LOGO_MIN = 0.02     # a fixed part under this share of the screen is too small to judge by
MOVE_LOW, MOVE_HIGH = 0.002, 0.5   # a moving sample's diff
STILL = 0.03        # a still sample's diff (the still fallbacks)
POKES = 24          # pokes at most, best candidate first; one that fails rules out its second


@dataclass(frozen=True)
class Sample:
    frame: int
    bg: float
    detail: float
    colours: int
    diff: float
    sig: array      # colour numbers, row by row (see signature)

    def blank(self, limit: float = BLANK_SNAP) -> bool:
        return self.bg >= limit


def signature(pixels: list[int], width: int, height: int, palette: dict[int, int],
              step: int = SIG) -> array:
    """The colour at every `step`-th pixel each way, from half a step in, row by row, each
    as its number in `palette` (colour -> number, grown as new colours turn up)."""
    half = step // 2
    out = array("I")
    for y in range(half, height, step):
        for c in pixels[y * width + half:(y + 1) * width:step]:
            n = palette.get(c)
            if n is None:
                n = palette[c] = len(palette)
            out.append(n)
    return out


def differ(a, b) -> float:
    """Share of signature cells that differ (1.0 when the sizes don't match)."""
    if len(a) != len(b) or not a:
        return 1.0
    return sum(map(operator.ne, a, b)) / len(a)


def near(samples: list[Sample], i: int, frames: int) -> list[Sample]:
    """The samples within `frames` of sample i, either side, i included."""
    f = samples[i].frame
    lo = i
    while lo > 0 and samples[lo - 1].frame >= f - frames:
        lo -= 1
    hi = i
    while hi + 1 < len(samples) and samples[hi + 1].frame <= f + frames:
        hi += 1
    return samples[lo:hi + 1]


def logo(samples: list[Sample], i: int, fps: int) -> list[int]:
    """The title's fixed part: signature cells that keep the title's colour through
    LOGO_HOLD seconds of its screen (from the title on, then back before it for what a cut
    or a blank leaves short), less its most common colour (the logo and its words, not the
    sky). Empty when that leaves under LOGO_MIN of the screen."""
    def cut(s: Sample) -> bool:
        return s.blank() or s.diff > MOVE_HIGH
    span = round(LOGO_HOLD * fps)
    j = i
    while j + 1 < len(samples) and samples[j + 1].frame - samples[i].frame <= span and not cut(samples[j + 1]):
        j += 1
    left = span - (samples[j].frame - samples[i].frame)
    k = i
    while k > 0 and samples[i].frame - samples[k - 1].frame <= left and not cut(samples[k]) \
            and not samples[k - 1].blank():
        k -= 1
    title = samples[i].sig
    same = [s.sig for s in samples[k:j + 1]]
    counts: dict[int, int] = {}
    for c in title:
        counts[c] = counts.get(c, 0) + 1
    bg = max(counts, key=counts.get)
    cells = [n for n, c in enumerate(title) if c != bg and all(s[n] == c for s in same)]
    return cells if len(cells) >= LOGO_MIN * len(title) else []


def shows_logo(sig, title, cells: list[int]) -> bool:
    """Whether a screen still shows the title's fixed part (LOGO of its cells or more)."""
    if not cells or len(sig) != len(title):
        return False
    return sum(sig[k] == title[k] for k in cells) >= LOGO * len(cells)


@dataclass
class Candidate:
    line: str          # "boot", "played", "walk" or "script"
    index: int         # into that line's samples
    frame: int
    score: float
    moving: bool
    parts: dict        # the score's parts, for the report


def candidates(title: Sample | None, cells: list[int], lines: dict[str, list[Sample]], fps: int,
               after: dict[str, int] | None = None) -> list[Candidate]:
    """Every gameplay candidate on the lines, best first: moving ones, or, when no sample
    anywhere moves, the still fallback's (a puzzle, a board game). `after` gives each
    line's first frame that may count (the title's frame on the boot line)."""
    moving, still = [], []
    for name, samples in lines.items():
        first = (after or {}).get(name, 0)
        for i, s in enumerate(samples):
            if s.frame <= first or s.blank():
                continue
            around = near(samples, i, fps)
            if any(n.blank() for n in around):
                continue  # a fade or a cut on either side
            if title is not None and (differ(s.sig, title.sig) < APART
                                      or shows_logo(s.sig, title.sig, cells)):
                continue
            moves = sum(MOVE_LOW <= n.diff <= MOVE_HIGH for n in around) / len(around)
            colours = min(s.colours, 12) / 12
            cover = 1 - s.bg
            if moves >= 0.5:
                detail = min(s.detail / title.detail, 1.0) if title is not None and title.detail else 1.0
                parts = {"colours": round(colours, 3), "detail": round(detail, 3),
                         "motion": round(moves, 3), "coverage": round(cover, 3)}
                score = 0.35 * colours + 0.35 * detail + 0.2 * moves + 0.1 * cover
                moving.append(Candidate(name, i, s.frame, round(score, 4), True, parts))
            elif all(n.diff <= STILL for n in around[1:]):
                parts = {"colours": round(colours, 3), "coverage": round(cover, 3)}
                still.append(Candidate(name, i, s.frame, round(0.5 * colours + 0.5 * cover, 4),
                                       False, parts))
    ranked = moving or still
    ranked.sort(key=lambda c: (-c.score, c.frame))
    return ranked


def still_title(samples: list[Sample], fps: int, after: int = 0) -> int | None:
    """The still-run fallback (design section 6): the still, non-blank stretch (diff at most
    STILL) of a second or more with the most on screen, weighted by how long it holds
    (capped at 8 s). Returns the index of its most detailed sample, or None."""
    best, best_score = None, 0.0
    i = 0
    while i < len(samples):
        if samples[i].frame <= after or samples[i].blank(0.97):
            i += 1
            continue
        j = i
        while j + 1 < len(samples) and samples[j + 1].diff <= STILL and not samples[j + 1].blank(0.97):
            j += 1
        length = samples[j].frame - samples[i].frame
        if length >= fps:
            k = max(range(i, j + 1), key=lambda n: (samples[n].detail, -n))
            score = samples[k].detail * (1 - samples[k].bg) * min(length / fps, 8)
            if score > best_score:
                best, best_score = k, score
        i = j + 1
    return best


# -- fixtures: a run's samples as text ---------------------------------------------

def _squeeze(data: bytes) -> str:
    return base64.b64encode(lzma.compress(data, preset=6)).decode()


def pack(samples: list[Sample]) -> dict:
    """Samples as JSON-friendly text, xz-compressed and base64'd: the measures as rows,
    the signatures as one block (45 s of NES play is 10 to 18 KB)."""
    top = max((max(s.sig) for s in samples if len(s.sig)), default=0)
    width = 1 if top < 1 << 8 else 2 if top < 1 << 16 else 4
    raw = b"".join(b"".join(c.to_bytes(width, "big") for c in s.sig) for s in samples)
    rows = [[s.frame, s.bg, s.detail, s.colours, s.diff] for s in samples]
    return {"cells": len(samples[0].sig) if samples else 0, "width": width,
            "measures": _squeeze(json.dumps(rows, separators=(",", ":")).encode()),
            "sigs": _squeeze(raw)}


def unpack(data: dict) -> list[Sample]:
    width, n = data["width"], data["cells"]
    rows = json.loads(lzma.decompress(base64.b64decode(data["measures"])))
    raw = lzma.decompress(base64.b64decode(data["sigs"]))
    out = []
    for k, (frame, bg, detail, colours, diff) in enumerate(rows):
        chunk = raw[k * n * width:(k + 1) * n * width]
        sig = array("I", (int.from_bytes(chunk[c * width:(c + 1) * width], "big") for c in range(n)))
        out.append(Sample(frame, bg, detail, colours, diff, sig))
    return out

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
or an attract demo runs the same whatever is held; play doesn't.

Several takes (design section 7): every sample gets the facts the rules
read (its measures, a fade near it, how far it is from the title, how much
of the title's logo it shows, how much it moves), and a rendered take adds
its own (whether it renders again the same, how much of it is font glyphs,
its coarse signature, whether it answered a poke). `judge` turns facts into
reasons from the fixed list REASONS, and it is the only place a rule lives,
so the rules can be run again over a take's saved facts (scripts/check-verdicts).
pick.py walks the candidates best first and keeps up to two titles and four
gameplay takes by the variety rule.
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
FRAME_LINE = 0.5    # a straight run of fixed cells this share of the screen across or down is a frame, no logo
MOVE_LOW, MOVE_HIGH = 0.002, 0.5   # a moving sample's diff
STILL = 0.03        # a still sample's diff (the still fallbacks)
GOES_ON = 0.25      # moving play goes on moving: this share of the samples in the second after it move
BLINK = 0.10        # a screen holding still may change up to this much now and then (a blink),
BLINKS = 0.25       # ... in up to this share of the samples around it (steady)
POKES = 24          # pokes at most, best candidate first; one that fails rules out its second
BLANK_TITLE = 0.97  # bg at or over this is a blank title
SPARSE = 5          # ... unless the screen shows this many colours or more (sparse)

# Why a take is bad: one fixed list for the rules, the contact sheet, the issue form and
# the verdicts (design section 7). other is for people, and wrong too but for a crack intro (judge).
REASONS = ("blank", "fade", "title", "still", "duplicate", "unstable", "boot", "text", "story",
           "wrong", "other")
TITLES, SNAPS = 2, 4    # takes kept per dump: titles, gameplay
VARIETY = 0.20          # a kept take differs from every other of its kind in this share of what shows (apart)
GAP = 3.0               # ... and is this many seconds of game time from it, on the same line
PER_SOURCE = 2          # gameplay takes from one source (attract, played) while the other has more
REJECTS = 2             # rejected takes reported per kind and reason
TEXT_SHARE = 0.5        # a page of text: this share or more of its filled cells are glyphs
TEXT_MIN = 12           # ... and at least this many glyph cells (a few words)
# A title Start left (the `start` fact, the Start probe's) is a page of text only with
# this share or more: a console's title draws its logo in tiles, whose edges in one
# colour read as glyphs. Ninja Gaiden's title, its name in big letters over four lines of
# credits, was 63% glyphs and turned down for an intro scene; Hatris's copyright page is
# 98%, Final Fantasy's prologue 99% (2026-12-17). A title a walk found keeps TEXT_SHARE:
# 666's tutorial page, words in its own font, is 68%.
TITLE_TEXT_SHARE = 0.8
SCREEN_CELLS = 4        # a known bad screen matches with up to this many of 192 cells different
# A crack intro (04a34b6d): words only a cracker's screen says, or words it shares with a
# game's own screens (a publisher presents, a homebrew game's credits greet: Mistral
# Report's "Greets:") over raster bars rolling through the border (frames.bars), which a
# game's own title may have by themselves too.
CRACKED = ("CRACKED", "CRACKER", "CRACKERS", "CRACKING", "TRAINED", "TRAINER", "TRAINERS")
PRESENTED = ("PRESENTS", "PRESENT", "GREETINGS", "GREETS", "GREETZ")
BARS = 5                # colours striping the border that make raster bars


@dataclass(frozen=True)
class Sample:
    frame: int
    bg: float
    detail: float
    colours: int
    diff: float
    sig: array      # colour numbers, row by row (see signature)

    def blank(self) -> bool:
        """Blank as gameplay is (empty): a sparse screen of many colours isn't."""
        return empty(self.bg, self.colours, BLANK_SNAP)

    def blank_title(self) -> bool:
        """Blank as a title is: BLANK_TITLE of it one colour, however many others show. A
        loading page of a few words in a game's own font is sparse, and no title (Mirror
        Magic's, 2026-12-16)."""
        return self.bg >= BLANK_TITLE


def empty(bg: float, colours: int, limit: float) -> bool:
    """Whether a screen is blank: `limit` or more of it is its most common colour, and it shows
    fewer than SPARSE colours. A screen of many colours on a little of it is sparse, not blank:
    DOS Defender's ship and stars on dark grey are 99.7% one colour and 5 to 13 colours, a DOS
    prompt or a black screen 1 to 2 (2026-12-16)."""
    return bg >= limit and colours < SPARSE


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


def apart(a, b) -> float:
    """Share of the cells showing something that differ: cells where either signature isn't
    the colour most common across the two (the sky, a blank page) are counted, the rest
    not. Thwaite's missiles over a black sky change 2 to 6% of the whole grid in 40 s of
    play, but 20 to 30% of the cells with something on them (2026-12-15). 1.0 when the
    sizes don't match; 0.0 for two empty screens."""
    if len(a) != len(b) or not a:
        return 1.0
    counts: dict[int, int] = {}
    for c in a:
        counts[c] = counts.get(c, 0) + 1
    for c in b:
        counts[c] = counts.get(c, 0) + 1
    bg = max(counts, key=counts.get)
    shown = changed = 0
    for x, y in zip(a, b):
        if x != bg or y != bg:
            shown += 1
            changed += x != y
    return changed / shown if shown else 0.0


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


def logo(samples: list[Sample], i: int, fps: int, width: int | None = None,
         end: int | None = None) -> list[int]:
    """The title's fixed part: signature cells that keep the title's colour through
    LOGO_HOLD seconds of its screen (from the title on, then back before it for what a cut
    or a blank leaves short), less its most common colour (the logo and its words, not the
    sky). The screen ends at a cut, or at frame `end`: the press that left the title, on a
    line with presses (666's tutorial page gave way to its bike ride with 33% of the grid
    changed, no cut, so their common cells were all the "logo", 2026-12-16). Given the
    signature's `width`, less the frame lines too (frame_lines). Empty when that leaves
    under LOGO_MIN of the screen."""
    def cut(s: Sample) -> bool:
        return s.blank() or s.diff > MOVE_HIGH or (end is not None and s.frame >= end)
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
    if width:
        lines = frame_lines(cells, width, len(title) // width)
        cells = [n for n in cells if n not in lines]
    return cells if len(cells) >= LOGO_MIN * len(title) else []


def frame_lines(cells: list[int], width: int, height: int) -> set[int]:
    """The cells (of a signature `width` across and `height` down) on straight runs across
    or down FRAME_LINE of the screen or more: a frame drawn round the play area, which a
    game keeps on its title, its menus and its play alike, so it says nothing of which
    screen is the title (GLAZX, 2026-12-15: its logo cycles colours, so its red frame was
    all the title's fixed part, and every screen of play still showed it)."""
    on, out = set(cells), set()
    for along, across, step, length in ((height, width, 1, width), (width, height, width, height)):
        for a in range(along):
            first = a * (width if step == 1 else 1)
            run: list[int] = []
            for b in range(across):
                n = first + b * step
                if n in on:
                    run.append(n)
                    continue
                if len(run) >= FRAME_LINE * length:
                    out.update(run)
                run = []
            if len(run) >= FRAME_LINE * length:
                out.update(run)
    return out


def shows_logo(sig, title, cells: list[int]) -> bool:
    """Whether a screen still shows the title's fixed part (LOGO of its cells or more)."""
    if not cells or len(sig) != len(title):
        return False
    return sum(sig[k] == title[k] for k in cells) >= LOGO * len(cells)


def logo_share(sig, title, cells: list[int]) -> float | None:
    """The share of the title's fixed part a screen still shows (None with no fixed part)."""
    if not cells or len(sig) != len(title):
        return None
    return sum(sig[k] == title[k] for k in cells) / len(cells)


def is_text(facts: dict, kind: str = "snap") -> bool:
    """A page of text: most of what is on the screen is font glyphs (frames.text_page), or
    for a title the Start probe found nearly all of it (TITLE_TEXT_SHARE)."""
    glyphs, filled = facts.get("glyphs"), facts.get("filled")
    share = TITLE_TEXT_SHARE if kind == "title" and facts.get("start") else TEXT_SHARE
    return glyphs is not None and glyphs >= TEXT_MIN and glyphs >= share * filled


def intro_words(text: str) -> list[str]:
    """The words of a crack intro (CRACKED and PRESENTED) a screen's text says, in order,
    each once: what a take's `words` fact holds."""
    import re
    out: list[str] = []
    for m in re.finditer(r"[A-Z]+", text.upper()):
        if m.group() in CRACKED + PRESENTED and m.group() not in out:
            out.append(m.group())
    return out


def crack_intro(facts: dict) -> bool:
    """Whether a take is a crack intro: its text says a word of CRACKED, or one of PRESENTED
    over raster bars of BARS colours or more in the border."""
    words = facts.get("words") or ()
    return any(w in CRACKED for w in words) or \
        (facts.get("bars", 0) >= BARS and any(w in PRESENTED for w in words))


def known_screen(facts: dict, screens) -> str | None:
    """The name of the known bad screen this take matches, if any. `screens` is
    [(signature, name)], as read from screens/<system>.tsv."""
    from .frames import screens_apart
    sig = facts.get("screen")
    if not sig:
        return None
    return next((name for known, name in screens if screens_apart(sig, known) <= SCREEN_CELLS), None)


def judge(facts: dict, kind: str, screens=()) -> list[str]:
    """The reasons a take with these facts is bad, in REASONS order; empty when it passes.
    Facts a take doesn't have yet (a sample not rendered, a frame never poked) pass.
    `duplicate` depends on the other takes, so the walk in pick.py gives it, not this.
    A title that is a page of text is bad only when another title passes (`alone` false):
    some games' only title is a page of text (Libbet's). A gameplay take that answered a poke
    by something other than words moving (`plays`, DOS: pick.Session._words) isn't a page of
    words, however many it shows: ZZT plays on a board of them. A title that is a crack
    intro (crack_intro) is `wrong`, even when it is the only one: a cracked dump's intro is
    never the game's title. A gameplay take can't be one, as an intro ignores the pad."""
    out = []
    if kind == "title":
        if facts["bg"] >= BLANK_TITLE:
            out.append("blank")
    else:
        if empty(facts["bg"], facts.get("colours", 0), BLANK_SNAP):
            out.append("blank")
        if facts["fade"]:
            out.append("fade")
        logo = facts.get("logo")
        if facts.get("apart") is not None and (facts["apart"] < APART or (logo is not None and logo >= LOGO)):
            out.append("title")
        if (not facts["steady"]) if facts["fallback"] else \
                facts["moves"] < 0.5 or facts.get("goes_on", 1.0) < GOES_ON:
            out.append("still")
    if facts.get("repeats") is False:
        out.append("unstable")
    if known_screen(facts, screens) or facts.get("machine"):
        out.append("boot")
    if is_text(facts, kind) and (not facts.get("plays") if kind == "snap" else not facts.get("alone", False)):
        out.append("text")
    if kind == "snap" and facts.get("answers") is False:
        out.append("story")
    if kind == "title" and crack_intro(facts):
        out.append("wrong")
    return out


@dataclass
class Candidate:
    line: str          # "boot", "played", "walk" or "script"
    index: int         # into that line's samples
    frame: int
    score: float
    moving: bool
    parts: dict        # the score's parts, for the report
    facts: dict | None = None    # what the rules read (judge)
    reasons: tuple = ()          # the rules it fails, from REASONS


def judged(title: Sample | None, cells: list[int], lines: dict[str, list[Sample]], fps: int,
           after: dict[str, int] | None = None) -> list[Candidate]:
    """Every sample on the lines (after each line's `after` frame) with its facts, score and
    the reasons the sample rules give, best score first. Moving play is scored by colours,
    detail against the title's, motion and coverage; when no sample anywhere passes as
    moving play, the still fallback's score (colours and coverage) ranks a puzzle or a
    board game instead, and only screens that hold still pass."""
    rows = []
    for name, samples in lines.items():
        first = (after or {}).get(name, 0)
        for i, s in enumerate(samples):
            if s.frame <= first:
                continue
            around = near(samples, i, fps)
            later = [n for n in around if n.frame > s.frame]
            facts = {"bg": s.bg, "detail": s.detail, "colours": s.colours, "diff": s.diff,
                     "fade": any(n.blank() for n in around),
                     "moves": round(sum(MOVE_LOW <= n.diff <= MOVE_HIGH for n in around) / len(around), 4),
                     "steady": steady(around[1:]),
                     **({"goes_on": round(sum(MOVE_LOW <= n.diff <= MOVE_HIGH for n in later) / len(later), 4)}
                        if later else {})}
            if title is not None:
                facts["apart"] = apart(s.sig, title.sig)
                facts["logo"] = logo_share(s.sig, title.sig, cells)
            rows.append((name, i, s, facts))
    fallback = not any(not judge(dict(f, fallback=False), "snap") for *_, f in rows)
    out = []
    for name, i, s, facts in rows:
        facts["fallback"] = fallback
        colours = min(s.colours, 12) / 12
        cover = 1 - s.bg
        if fallback:
            parts = {"colours": round(colours, 3), "coverage": round(cover, 3)}
            score = 0.5 * colours + 0.5 * cover
        else:
            detail = min(s.detail / title.detail, 1.0) if title is not None and title.detail else 1.0
            parts = {"colours": round(colours, 3), "detail": round(detail, 3),
                     "motion": round(facts["moves"], 3), "coverage": round(cover, 3)}
            score = 0.35 * colours + 0.35 * detail + 0.2 * facts["moves"] + 0.1 * cover
        out.append(Candidate(name, i, s.frame, round(score, 4), not fallback, parts, facts,
                             tuple(judge(facts, "snap"))))
    out.sort(key=lambda c: (-c.score, c.frame))
    return out


def steady(around: list[Sample]) -> bool:
    """Whether a screen holds still through these samples (the ones within a second of it):
    no change over STILL, or one over it now and then (BLINKS of them at most), each no more
    than BLINK. A game waiting for a key often blinks something: 3D Dungeon's health bars
    swap with a picture of blood every 1.5 s, 5% of the screen, too little and too seldom to
    move and too much to hold still by STILL alone (2026-12-16)."""
    changes = [n.diff for n in around if n.diff > STILL]
    return all(d <= BLINK for d in changes) and len(changes) <= BLINKS * len(around)


def candidates(title: Sample | None, cells: list[int], lines: dict[str, list[Sample]], fps: int,
               after: dict[str, int] | None = None) -> list[Candidate]:
    """The gameplay candidates that pass the sample rules (blank, fade, title, still), best
    first: moving ones, or, when no sample anywhere moves, the still fallback's (a puzzle,
    a board game). `after` gives each line's first frame that may count (the title's frame
    on the boot line)."""
    return [c for c in judged(title, cells, lines, fps, after) if not c.reasons]


def still_title(samples: list[Sample], fps: int, after: int = 0) -> int | None:
    """The still-run fallback (design section 6): the still, non-blank stretch (diff at most
    STILL) of a second or more with the most on screen, weighted by how long it holds
    (capped at 8 s). Returns the index of its most detailed sample, or None."""
    best, best_score = None, 0.0
    i = 0
    while i < len(samples):
        if samples[i].frame <= after or samples[i].blank_title():
            i += 1
            continue
        j = i
        while j + 1 < len(samples) and samples[j + 1].diff <= STILL and not samples[j + 1].blank_title():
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
    lens = [len(s.sig) for s in samples]
    return {"cells": lens[0] if samples else 0, "width": width,
            # a DOS game's frames change size (text mode, graphics), and so its signatures
            **({"lens": lens} if len(set(lens)) > 1 else {}),
            "measures": _squeeze(json.dumps(rows, separators=(",", ":")).encode()),
            "sigs": _squeeze(raw)}


def unpack(data: dict) -> list[Sample]:
    width, n = data["width"], data["cells"]
    rows = json.loads(lzma.decompress(base64.b64decode(data["measures"])))
    raw = lzma.decompress(base64.b64decode(data["sigs"]))
    lens = data.get("lens") or [n] * len(rows)
    out, at = [], 0
    for (frame, bg, detail, colours, diff), m in zip(rows, lens):
        chunk = raw[at:at + m * width]
        at += m * width
        sig = array("I", (int.from_bytes(chunk[c * width:(c + 1) * width], "big") for c in range(m)))
        out.append(Sample(frame, bg, detail, colours, diff, sig))
    return out

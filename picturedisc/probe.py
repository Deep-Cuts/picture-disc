"""Finding the title screen (design section 6), and where play starts on a line with input.

A pad game: boot it untouched with a state every second, then try Start from
each second's state. The first second where Start leads somewhere the
untouched boot never goes is the title; the frame is the most detailed
non-blank sample in the second before the press, so a blinking PRESS START
is caught while it shows. When Start never acts, the still-run fallback
(takes.still_title) picks the steadiest full screen instead.

A walk or a script has no untouched boot to compare with: its presses are
fixed before the picking starts. There play is found first (a moving sample
that answers a poke, takes.py), then the title is the screen in the second
before a press that left it (`effect`): the first such press on a console,
the last before play on a computer, whose dumps often open on a crack intro
(title_from_presses). A walk that never reaches play stopped on a screen it
couldn't get past, most likely the title. That is how an animated title is
told from play: it moves, but it ignores the pad.

Everything here is decided from samples and from answers the caller gets by
running the core (`probe`, `poke`, `effect`), so the same decisions can be
replayed from a fixture with no core.
"""

from __future__ import annotations

from typing import Callable

from .takes import APART, MOVE_HIGH, MOVE_LOW, POKES, Sample, differ, near, still_title

PRESS = 6     # frames Start is held for
AFTER = 84    # frames run after letting go before comparing
LEFT = 0.08   # Start (or a press) left the title when the screens differ this much
# A screen Start lands on is one the boot reaches by itself when it is this close to one
# the boot shows later. Looser than LEFT: Link's Awakening's title sparkles and its waves
# roll, so the title Start skips the storm to was 0.098 from the one the boot shows a
# minute in (0.128 in its DX), and the storm was kept as the title (2026-12-17). Every
# screen Start really left a title for was 0.37 or more from all the boot showed later.
REACHED = 0.15


def best_before(samples: list[Sample], frame: int, fps: int) -> int | None:
    """The most detailed non-blank sample in the second up to `frame`."""
    window = [i for i, s in enumerate(samples) if frame - fps < s.frame <= frame and not s.blank_title()]
    return max(window, key=lambda i: (samples[i].detail, -i)) if window else None


def start_probe(boot: list[Sample], states: list[int], fps: int,
                probe: Callable[[int], tuple[int, ...]]) -> dict | None:
    """The first state frame t (a second in or later) where holding Start from t + 1
    leaves the title. `probe(t)` is the signature PRESS + AFTER frames after t with Start
    held for the first PRESS. Start left when that screen differs from the untouched boot's
    at the same frame by LEFT or more, and by REACHED or more from everything the boot
    shows later: a skipped logo or intro lands on a screen the boot reaches by itself."""
    at = {s.frame: i for i, s in enumerate(boot)}
    for t in states:
        if t < fps:
            continue
        end = t + PRESS + AFTER
        if end not in at:
            break
        title = best_before(boot, t, fps)
        if title is None:
            continue
        sig = probe(t)
        j = at[end]
        if differ(sig, boot[j].sig) < LEFT:
            continue
        if any(differ(sig, s.sig) < REACHED for s in boot[j + 1:]):
            continue
        return {"index": title, "frame": boot[title].frame, "state": t, "how": "probe"}
    return None


def moving(samples: list[Sample], i: int, fps: int) -> bool:
    """Non-blank with no blank sample within a second, and moving in half of them."""
    around = near(samples, i, fps)
    if any(n.blank() for n in around):
        return False
    return sum(MOVE_LOW <= n.diff <= MOVE_HIGH for n in around) >= len(around) / 2


def first_play(samples: list[Sample], presses: list[list], fps: int,
               poke: Callable[[int], bool], still: bool = False) -> int | None:
    """The first sample of play on a line with input: the earliest moving sample that
    answers a poke (`poke(i)`). Tried one and three seconds after each press is let go
    (and after the start, before any press), at most POKES times, so a long animated
    title costs a few pokes, not one a second. With `still`, the sample one and three
    seconds after is tried whether it moves or not, as long as it isn't blank: a game that
    waits for a key holds still in play (a 3D dungeon, a puzzle, an adventure). After a
    press, a sample showing the very screen a poke after an earlier press found not
    answering isn't poked: the press didn't take, and a walk's presses into a page that
    ignores them spent all of 666's pokes before its play (2026-12-16). The same screen
    after the same press is poked again: GLAZX's map menu answers 3 s after the key that
    showed it, not 1 s."""
    tried: set[int] = set()
    failed: list = []   # (signature, the press it followed) of each poke that didn't answer
    for begin in sorted({0} | {p[0] + p[2] for p in presses}):
        for offset in (fps, 3 * fps):
            i = next((i for i, s in enumerate(samples) if s.frame >= begin + offset
                      and (not s.blank() if still else moving(samples, i, fps))), None)
            if i is None or i in tried:
                continue
            if any(sig == samples[i].sig and after != begin for sig, after in failed):
                continue  # the very screen an earlier press left, which didn't answer: this press didn't take
            if len(tried) >= POKES:
                return None
            tried.add(i)
            if poke(i):
                return i
            failed.append((samples[i].sig, begin))
    return None


def pad_title(boot: list[Sample], states: list[int], fps: int,
              probe: Callable[[int], tuple[int, ...]]) -> dict | None:
    """A pad game's title: the Start probe, else the still-run fallback. `state` is the
    state frame play branches from: the probe's, or the first at or after a still title."""
    title = start_probe(boot, states, fps, probe)
    if title is None:
        i = still_title(boot, fps)
        if i is not None:
            t = min((f for f in states if f >= boot[i].frame), default=states[-1])
            title = {"index": i, "frame": boot[i].frame, "state": t, "how": "still"}
    return title


LEFT_MOST = 6   # screens left by presses looked at as titles (screens_left)


def screens_left(samples: list[Sample], presses: list[list], fps: int, play: int | None,
                 effect: Callable[[list], float | None], skip: int | None = None) -> list[dict]:
    """Every screen a press left before play (or before the walk's end), in order, at most
    LEFT_MOST: titles to look at beside the pick (System.titles_left). A DOS game's title
    follows its setup questions and comes before its menus, and which screen it is can't
    be told from the presses; the rules turn down the pages of text and the blank ones,
    and the first pictures left are kept. `skip` is the pick's own sample."""
    limit = samples[play].frame if play is not None else None
    out, seen = [], {skip}
    for p in sorted(presses):
        if limit is not None and p[0] >= limit:
            continue
        i = best_before(samples, p[0] - 1, fps)
        if i is None or i in seen:
            continue
        e = effect(p)
        if e is None or e < LEFT:
            continue
        seen.add(i)
        out.append({"index": i, "frame": samples[i].frame, "press": p[0], "how": "screen left"})
        if len(out) >= LEFT_MOST:
            break
    return out


def title_from_presses(samples: list[Sample], presses: list[list], fps: int, play: int | None,
                       effect: Callable[[list], float | None], first: bool) -> dict | None:
    """The title on a line with input: the screen in the second before a press that left
    it (`effect(press)`, the share of the screen that press changed, LEFT or more).

    A console opens on its title, so `first`: the first screen a press left. A computer's
    dump often opens on a crack intro, so not `first`: the last screen left before play,
    found from play back. A walk that never reached play stopped on a screen it couldn't
    get past, most likely an animated title: a computer's title is then the screen
    before its last press. When play came on with no press leaving a screen, the title
    is the screen before the last press made off play's screen (APART from it)."""
    limit = samples[play].frame if play is not None else None
    before = [p for p in sorted(presses) if limit is None or p[0] < limit]
    press, how = None, "last press"
    if first or play is not None:
        for p in (before if first else reversed(before)):
            if best_before(samples, p[0] - 1, fps) is None:
                continue
            e = effect(p)
            if e is not None and e >= LEFT:
                press, how = p, "first screen left" if first else "last screen left"
                break
    if press is None and play is not None:
        # No press left a screen: play came on by itself (an event loading from disk after
        # the menu's fire). Presses made in play already aren't the title's: the last press
        # on a screen APART from play's is (HesGames' event list, not its archer at rest).
        for p in reversed(before):
            i = best_before(samples, p[0] - 1, fps)
            if i is not None and differ(samples[i].sig, samples[play].sig) >= APART:
                press = p
                break
    if press is None and before:
        press = before[-1]
    if press is not None:
        i = best_before(samples, press[0] - 1, fps)
        if i is not None:
            return {"index": i, "frame": samples[i].frame, "press": press[0], "how": how}
    i = still_title(samples[:play] if play is not None else samples, fps)
    return None if i is None else {"index": i, "frame": samples[i].frame, "how": "still"}

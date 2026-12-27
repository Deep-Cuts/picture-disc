//! Finding the title screen (design section 6), and where play starts on a line with input.
//!
//! A pad game: boot it untouched with a state every second, then try Start from each second's
//! state. The first second where Start leads somewhere the untouched boot never goes is the
//! title; the frame is the most detailed non-blank sample in the second before the press, so a
//! blinking PRESS START is caught while it shows. When Start never acts, the still-run fallback
//! (takes::still_title) picks the steadiest full screen instead.
//!
//! A walk or a script has no untouched boot to compare with: its presses are fixed before the
//! picking starts. There play is found first (a moving sample that answers a poke, takes.rs),
//! then the title is the screen in the second before a press that left it (`effect`): the first
//! such press on a console, the last before play on a computer, whose dumps often open on a
//! crack intro (title_from_presses). A walk that never reaches play stopped on a screen it
//! couldn't get past, most likely the title. That is how an animated title is told from play: it
//! moves, but it ignores the pad.
//!
//! Everything here is decided from samples and from answers the caller gets by running the core
//! (`probe`, `poke`, `effect`), so the same decisions can be replayed from a fixture with no
//! core.

use std::collections::{BTreeSet, HashMap};

use crate::pick::{Error, Press};
use crate::takes::{apart, differ, most_detailed, near, still_title, still_title_for, Sample, APART, MOVE_HIGH, MOVE_LOW, POKES};

/// Frames Start is held for.
pub const PRESS: u64 = 6;
/// Frames run after letting go before comparing.
pub const AFTER: u64 = 84;
/// Frames from a coin to the Start after it, on a machine that takes coins (System.coin).
pub const COIN_LEAD: u64 = 30;
/// Start (or a press) left the title when the screens differ this much.
pub const LEFT: f64 = 0.08;
/// A screen Start lands on is one the boot reaches by itself when it is this close to one the
/// boot shows later. Looser than LEFT: Link's Awakening's title sparkles and its waves roll, so
/// the title Start skips the storm to was 0.098 from the one the boot shows a minute in (0.128
/// in its DX), and the storm was kept as the title (2026-12-17). Every screen Start really left
/// a title for was 0.37 or more from all the boot showed later.
pub const REACHED: f64 = 0.15;
/// Screens left by presses looked at as titles (screens_left).
pub const LEFT_MOST: usize = 6;

/// Where a title was found: its sample, its frame, how, the state frame play branches
/// from (a pad game's) and the press that left it (a line with presses).
#[derive(Clone, Debug, PartialEq)]
pub struct Title {
    pub index: usize,
    pub frame: u64,
    pub state: Option<u64>,
    pub press: Option<u64>,
    pub how: String,
}

impl Title {
    fn at(samples: &[Sample], index: usize, how: &str) -> Title {
        Title { index, frame: samples[index].frame, state: None, press: None, how: how.into() }
    }
}

/// The most detailed non-blank sample in the second up to `frame`, preferring settled non-partial frames.
pub fn best_before(samples: &[Sample], frame: i64, fps: u32) -> Option<usize> {
    best_before_for(samples, frame, fps, false)
}

/// Like `best_before`, accounting for vector displays.
pub fn best_before_for(samples: &[Sample], frame: i64, fps: u32, vector: bool) -> Option<usize> {
    let window: Vec<usize> = (0..samples.len())
        .filter(|&i| {
            let f = samples[i].frame as i64;
            frame - (fps as i64) < f && f <= frame && !samples[i].blank_title_for(vector)
        })
        .collect();
    if vector {
        let settled = |&i: &usize| {
            !crate::takes::mid_transition(samples, i)
                && samples[i].diff <= crate::takes::STILL_VECTOR
                && samples.get(i + 1).is_none_or(|n| n.diff <= crate::takes::STILL_VECTOR)
        };
        if let Some(best) = most_detailed(samples, window.iter().copied().filter(settled)) {
            return Some(best);
        }
    }
    most_detailed(samples, window.iter().copied().filter(|&i| !crate::takes::mid_transition(samples, i) && samples[i].diff <= 0.15))
        .or_else(|| most_detailed(samples, window.iter().copied().filter(|&i| !crate::takes::partial_draw(samples, i))))
        .or_else(|| most_detailed(samples, window))
}

/// The first state frame t (a second in or later) where holding Start from t + 1 leaves
/// the title. `probe(t)` is the signature PRESS + AFTER frames after t with Start held for
/// the first PRESS. Start left when that screen differs from the untouched boot's at the
/// same frame by LEFT or more, and by REACHED or more from everything the boot shows later.
pub fn start_probe(
    boot: &[Sample],
    states: &[u64],
    fps: u32,
    probe: &mut dyn FnMut(u64) -> Result<Vec<u32>, Error>,
) -> Result<Option<Title>, Error> {
    start_probe_for(boot, states, fps, false, probe)
}

/// Like `start_probe`, accounting for vector displays where screens are >95% black so comparisons
/// read drawn cells (`apart`) rather than whole-screen pixel share (`differ`).
pub fn start_probe_for(
    boot: &[Sample],
    states: &[u64],
    fps: u32,
    vector: bool,
    probe: &mut dyn FnMut(u64) -> Result<Vec<u32>, Error>,
) -> Result<Option<Title>, Error> {
    let cmp = |a: &[u32], b: &[u32]| if vector { apart(a, b) } else { differ(a, b) };
    let left = if vector { APART } else { LEFT };
    for &t in states {
        if t < fps as u64 {
            continue;
        }
        let end = t + PRESS + AFTER;
        // The boot's samples are in frame order, one a frame at most.
        let Ok(j) = boot.binary_search_by_key(&end, |s| s.frame) else { break };
        let Some(title) = best_before_for(boot, t as i64, fps, vector) else { continue };
        let sig = probe(t)?;
        if cmp(&sig, &boot[j].sig) < left {
            continue;
        }
        if boot[j + 1..].iter().any(|s| cmp(&sig, &s.sig) < REACHED) {
            continue;
        }
        let index = went_back_for(boot, &sig, t, fps, vector).unwrap_or(title);
        return Ok(Some(Title { state: Some(t), ..Title::at(boot, index, "probe") }));
    }
    Ok(None)
}

/// The title Start went back to from state t: the screen it landed on (`sig`), when the boot
/// showed it more than a second before t. A title whose Start leads to the first level, which
/// the demo after it shows as well, is passed over as a screen that skips ahead; then Start in
/// the demo goes back to the title, and the demo was kept as one (Fist of the North Star,
/// Bomberman, 2026-12-18). Read by what is drawn (takes::apart): a fade all but empty is like
/// every other sparse page (Pokemon's copyright). The most detailed sample that shows it.
fn went_back_for(boot: &[Sample], sig: &[u32], t: u64, fps: u32, vector: bool) -> Option<usize> {
    let before = boot.iter().take_while(|s| s.frame + (fps as u64) < t).count();
    most_detailed(boot, (0..before).filter(|&i| !boot[i].blank_title_for(vector) && apart(sig, &boot[i].sig) < REACHED))
}

/// Non-blank with no blank sample within a second, and moving in half of them.
pub fn moving(samples: &[Sample], i: usize, fps: u32) -> bool {
    let around = near(samples, i, fps as u64);
    if around.iter().any(Sample::blank) {
        return false;
    }
    2 * around.iter().filter(|n| (MOVE_LOW..=MOVE_HIGH).contains(&n.diff)).count() >= around.len()
}

/// Seconds between the presses that go through a game's menus, and how many (Session::menus).
pub const MENU_SECONDS: u64 = 4;
pub const MENU_PRESSES: u64 = 8;
/// Two samples this far apart or less, one after the other, show one screen (shown).
pub const SAME: f64 = 0.15;
/// A faded screen settles within this many seconds, if it does (settled),
pub const FADES: u64 = 4;
/// ... to one whose colours stand where its own do, in this share of what shows (redrawn).
pub const REDRAWN: f64 = 0.85;

/// Every screen a line held for a second or more, in order: its best sample. A screen is a run
/// of samples each SAME or less from the one before, so a title that blinks or twinkles is one
/// screen, and a fade, whose every step recolours it, none. The best sample is the most detailed
/// of those the screen came back to most (half as often as its commonest or more): the end of a
/// fade that changed little a step, and a blinking PRESS START while it shows.
pub fn shown(samples: &[Sample], fps: u32) -> Vec<(usize, u64)> {
    shown_for(samples, fps, false)
}

/// Like `shown`, accounting for vector displays where blank checks and screen boundaries read
/// drawn cells rather than whole-screen pixel share.
pub fn shown_for(samples: &[Sample], fps: u32, vector: bool) -> Vec<(usize, u64)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < samples.len() {
        let mut j = i;
        let same_next = |a: &[u32], b: &[u32]| if vector { apart(a, b) <= SAME } else { differ(a, b) <= SAME };
        while j + 1 < samples.len() && same_next(&samples[j].sig, &samples[j + 1].sig) {
            j += 1;
        }
        if samples[j].frame - samples[i].frame >= fps as u64 {
            let mut counts: HashMap<&[u32], usize> = HashMap::new();
            for s in samples[i..=j].iter().filter(|s| !s.blank_title_for(vector)) {
                *counts.entry(&s.sig).or_default() += 1;
            }
            let most = counts.values().copied().max().unwrap_or(0);
            if most == 1
                && !(i..=j)
                    .any(|k| !samples[k].blank_title_for(vector) && samples[k].diff <= 0.15 && !crate::takes::partial_draw(samples, k))
            {
                i = j + 1;
                continue;
            }
            let often = |k: &usize| !samples[*k].blank_title_for(vector) && 2 * counts[samples[*k].sig.as_slice()] >= most;
            let settled = |k: &usize| {
                !crate::takes::mid_transition(samples, *k) && samples[*k].diff <= 0.05 && samples.get(*k + 1).is_none_or(|n| n.diff <= 0.05)
            };
            let ok = |k: &usize| !crate::takes::mid_transition(samples, *k) && samples[*k].diff < 0.30;
            let picked = most_detailed(samples, (i..=j).filter(often).filter(settled))
                .or_else(|| most_detailed(samples, (i..=j).filter(often).filter(ok)));
            out.extend(picked.map(|k| (k, samples[j].frame - samples[i].frame)));
        }
        i = j + 1;
    }
    out
}

/// Whether two screens draw the same thing in other colours, as the steps of a fade do: each
/// colour of one stands where one colour of the other does. A fade merges colours near its end,
/// so either may be the one with more. Counted over what isn't the other's most common colour,
/// or an empty screen would be every screen faded out.
pub fn redrawn(a: &[u32], b: &[u32]) -> bool {
    let explains = |from: &[u32], to: &[u32]| {
        let mut pairs: HashMap<(u32, u32), usize> = HashMap::new();
        let mut each: HashMap<u32, usize> = HashMap::new();
        for (&x, &y) in from.iter().zip(to) {
            *pairs.entry((x, y)).or_default() += 1;
            *each.entry(y).or_default() += 1;
        }
        let mut best: HashMap<u32, usize> = HashMap::new();
        for (&(x, _), &n) in &pairs {
            let b = best.entry(x).or_default();
            *b = n.max(*b);
        }
        let (right, common) = (best.values().sum::<usize>(), each.values().copied().max().unwrap_or(0));
        let shows = to.len() - common;
        // Under LOGO_MIN of the screen shown is too little to tell by.
        shows as f64 >= crate::takes::LOGO_MIN * to.len() as f64 && (right - common) as f64 >= REDRAWN * shows as f64
    };
    a.len() == b.len() && (explains(b, a) || explains(a, b))
}

/// Where the screen at sample i settled: the next screen the line held (`shown`), when it
/// begins within FADES seconds and is this one faded in (redrawn).
pub fn settled(samples: &[Sample], shown: &[(usize, u64)], i: usize, fps: u32) -> usize {
    let until = samples[i].frame + FADES * fps as u64;
    let next = shown.iter().map(|&(k, _)| k).find(|&k| k > i && samples[k].frame <= until && redrawn(&samples[i].sig, &samples[k].sig));
    match next {
        Some(k) if !shown.iter().any(|&(k, _)| k == i) => k,
        _ => i,
    }
}

/// The first sample of play on a line with input: the earliest moving sample that answers a poke
/// (`poke(i)`). Tried one and three seconds after each press is let go (and after the start,
/// before any press), at most POKES times, so a long animated title costs a few pokes, not one a
/// second. With `still`, the sample one and three seconds after is tried whether it moves or
/// not, as long as it isn't blank: a game that waits for a key holds still in play (a 3D
/// dungeon, a puzzle, an adventure). After a press, a sample showing the very screen a poke
/// after an earlier press found not answering isn't poked: the press didn't take, and a walk's
/// presses into a page that ignores them spent all of 666's pokes before its play (2026-12-16).
/// The same screen after the same press is poked again: GLAZX's map menu answers 3 s after the
/// key that showed it, not 1 s.
pub fn first_play(
    samples: &[Sample],
    presses: &[Press],
    fps: u32,
    poke: &mut dyn FnMut(usize) -> Result<bool, Error>,
    still: bool,
) -> Result<Option<usize>, Error> {
    let mut tried: BTreeSet<usize> = BTreeSet::new();
    let mut failed: Vec<(&[u32], u64)> = Vec::new();
    let begins: BTreeSet<u64> = std::iter::once(0).chain(presses.iter().map(|p| p.frame + p.hold)).collect();
    for begin in begins {
        for offset in [fps as u64, 3 * fps as u64] {
            let found = (0..samples.len())
                .find(|&i| samples[i].frame >= begin + offset && if still { !samples[i].blank() } else { moving(samples, i, fps) });
            let Some(i) = found else { continue };
            if tried.contains(&i) {
                continue;
            }
            if failed.iter().any(|&(sig, after)| sig == samples[i].sig.as_slice() && after != begin) {
                continue;
            }
            if tried.len() >= POKES {
                return Ok(None);
            }
            tried.insert(i);
            if poke(i)? {
                return Ok(Some(i));
            }
            failed.push((&samples[i].sig, begin));
        }
    }
    Ok(None)
}

/// A pad game's title: the Start probe, else the still-run fallback. `state` is the state
/// frame play branches from: the probe's, or the first at or after a still title.
pub fn pad_title(
    boot: &[Sample],
    states: &[u64],
    fps: u32,
    probe: &mut dyn FnMut(u64) -> Result<Vec<u32>, Error>,
) -> Result<Option<Title>, Error> {
    pad_title_for(boot, states, fps, false, probe)
}

/// Like `pad_title`, accounting for vector displays.
pub fn pad_title_for(
    boot: &[Sample],
    states: &[u64],
    fps: u32,
    vector: bool,
    probe: &mut dyn FnMut(u64) -> Result<Vec<u32>, Error>,
) -> Result<Option<Title>, Error> {
    if let Some(t) = start_probe_for(boot, states, fps, vector, probe)? {
        return Ok(Some(t));
    }
    Ok(still_title_for(boot, fps, 0, vector).map(|i| {
        let t = states.iter().copied().filter(|&f| f >= boot[i].frame).min().unwrap_or(*states.last().expect("a boot has states"));
        Title { state: Some(t), ..Title::at(boot, i, "still") }
    }))
}

/// Every screen a press left before play (or before the walk's end), in order, at most
/// LEFT_MOST: titles to look at beside the pick (System.titles_left). A DOS game's title follows
/// its setup questions and comes before its menus, and which screen it is can't be told from the
/// presses; the rules turn down the pages of text and the blank ones, and the first pictures
/// left are kept. `skip` is the pick's own sample.
pub fn screens_left(
    samples: &[Sample],
    presses: &[Press],
    fps: u32,
    play: Option<usize>,
    effect: &mut dyn FnMut(&Press) -> Result<Option<f64>, Error>,
    skip: Option<usize>,
) -> Result<Vec<Title>, Error> {
    let limit = play.map(|p| samples[p].frame);
    let mut out = Vec::new();
    let mut seen: Vec<Option<usize>> = vec![skip];
    let mut sorted = presses.to_vec();
    sorted.sort();
    for p in &sorted {
        if limit.is_some_and(|l| p.frame >= l) {
            continue;
        }
        let Some(i) = best_before(samples, p.frame as i64 - 1, fps) else { continue };
        if seen.contains(&Some(i)) {
            continue;
        }
        match effect(p)? {
            Some(e) if e >= LEFT => {}
            _ => continue,
        }
        seen.push(Some(i));
        out.push(Title { press: Some(p.frame), ..Title::at(samples, i, "screen left") });
        if out.len() >= LEFT_MOST {
            break;
        }
    }
    Ok(out)
}

/// The share of a screen in the machine's own colours that makes it the machine's: its prompt, or
/// a program unpacking itself over it.
pub const MACHINES: f64 = 0.6;

/// Whether a sample shows the machine's own screen, by its colours.
pub fn machines(sample: &Sample, machine: &[u32]) -> bool {
    let sig = &sample.sig;
    !machine.is_empty() && sig.iter().filter(|c| machine.contains(c)).count() as f64 >= MACHINES * sig.len() as f64
}

/// The title on a walk that never reached play, on a machine with a screen of its own (the C64,
/// `machine` its colours' numbers). The screens the presses were made on, in order, hold a crack
/// intro, the machine's screen while the game unpacks, the title, then menus and play the pokes
/// didn't answer, and the title again when a game ends. The title is the first screen that
/// ignored a press (an intro goes at the first Space), after the last of the machine's own
/// screens and no later than the first screen that comes round again; when each press left its
/// screen, the last of those.
pub fn title_unplayed(samples: &[Sample], presses: &[Press], fps: u32, machine: &[u32]) -> Option<Title> {
    let mut sorted = presses.to_vec();
    sorted.sort();
    // The screens pressed on, one after another: (its sample, the first press made on it).
    let mut shown: Vec<(usize, Press)> = Vec::new();
    for p in sorted {
        let Some(i) = best_before(samples, p.frame as i64 - 1, fps) else { continue };
        if shown.last().is_none_or(|(j, _)| differ(&samples[*j].sig, &samples[i].sig) >= LEFT) {
            shown.push((i, p));
        }
    }
    let own = |i: usize| machines(&samples[i], machine);
    let again = |k: usize| shown[k + 1..].iter().skip(1).any(|(j, _)| differ(&samples[*j].sig, &samples[shown[k].0].sig) < LEFT);
    let end = (0..shown.len()).find(|&k| !own(shown[k].0) && again(k)).map_or(shown.len(), |k| k + 1);
    let begin = (0..end).rev().find(|&k| own(shown[k].0)).map_or(0, |k| k + 1);
    let mut last = None;
    for (i, p) in shown[begin..end].iter().filter(|(i, _)| samples[*i].colours >= 3) {
        let title = Title { press: Some(p.frame), ..Title::at(samples, *i, "screen that stayed") };
        // Within the walk's own JUDGE of letting go, as it decides whether a press took.
        let (from, until) = (p.frame + p.hold, p.frame + p.hold + (crate::walk::JUDGE * fps as f64) as u64);
        let left =
            samples.iter().filter(|s| from < s.frame && s.frame <= until).any(|s| differ(&s.sig, &samples[*i].sig) >= crate::walk::TOOK);
        if !left {
            return Some(title);
        }
        last = Some(Title { how: "last before play".into(), ..title });
    }
    last
}

/// Whether a sample shows a program unpacking: stripes down the border, the same on both sides
/// in most rows. `width` is the signature's.
pub(crate) fn unpacking(sig: &[u32], width: usize) -> bool {
    let rows: Vec<&[u32]> = sig.chunks_exact(width).collect();
    let alike = rows.iter().filter(|r| r[0] == r[width - 1]).count();
    let stripes: BTreeSet<u32> = rows.iter().map(|r| r[0]).collect();
    stripes.len() >= STRIPES && 2 * alike >= rows.len()
}

/// Colours down the border that make it stripes.
const STRIPES: usize = 6;
/// The share of the screen that changed by a sample, at least, in a load's noise: no screen a
/// press finds is as new as this.
const NOISE: f64 = 0.5;

/// The title on a walk past a crack intro (sample `intro`, crack.rs), up to play when there was
/// any. The presses made on it, and on the machine's screen after it, are put aside and the
/// title is chosen from the rest: as title_unplayed does, or, before play, the screen they
/// didn't leave. With no such press the game came on by itself, or went to play at the press
/// that left its title: the screen that held still in between.
pub fn title_past(
    samples: &[Sample],
    presses: &[Press],
    fps: u32,
    play: Option<usize>,
    intro: usize,
    machine: &[u32],
    width: Option<usize>,
) -> Option<Title> {
    let upto = play.unwrap_or(samples.len());
    // Less the border's sides: the next program may start on the intro's own picture.
    let inside = |sig: &[u32]| match width {
        Some(w) => sig.chunks_exact(w).flat_map(|r| &r[w / 6..w - w / 6]).copied().collect(),
        None => sig.to_vec(),
    };
    let before: Vec<u32> = inside(&samples[intro].sig);
    let game = |i: usize| {
        let s = &samples[i];
        let own = !machines(s, machine) && !width.is_some_and(|w| unpacking(&s.sig, w));
        let playing = play.is_some_and(|p| differ(&s.sig, &samples[p].sig) < APART);
        i > intro && i < upto && s.colours >= 3 && s.diff < NOISE && own && !playing && differ(&inside(&s.sig), &before) >= REACHED
    };
    let shown = |p: &Press| best_before(samples, p.frame as i64 - 1, fps);
    let mut rest: Vec<Press> = presses.iter().filter(|p| shown(p).is_some_and(game)).cloned().collect();
    rest.sort();
    let title = match play {
        None => title_unplayed(samples, &rest, fps, machine),
        Some(_) => rest.first().and_then(|p| Some(Title { press: Some(p.frame), ..Title::at(samples, shown(p)?, "screen that stayed") })),
    };
    title.or_else(|| {
        let own: Vec<usize> = (0..samples.len()).filter(|&i| game(i)).collect();
        let held: Vec<Sample> = own.iter().map(|&i| samples[i].clone()).collect();
        still_title(&held, fps, 0).map(|k| Title::at(samples, own[k], "still past an intro"))
    })
}

/// The title that was taken for play, on a walk past a crack intro with no other title: a title
/// that moves answers a poke, as fire leaves it. It is the screen of the first press made after
/// `play`, when that press left it for good; play is then to be found after it. Returns the
/// title and that press.
pub fn title_played(samples: &[Sample], presses: &[Press], fps: u32, play: usize) -> Option<(Title, Press)> {
    let press = presses.iter().filter(|p| p.frame > samples[play].frame).min()?;
    let i = best_before(samples, press.frame as i64 - 1, fps)?;
    let like = |s: &Sample| differ(&s.sig, &samples[i].sig) < APART;
    // Gone once the walk has judged the press, and for as long again.
    let judged = press.frame + press.hold + (crate::walk::JUDGE * fps as f64) as u64;
    let mut after = samples.iter().filter(|s| judged <= s.frame && s.frame <= 2 * judged - press.frame).peekable();
    let left = after.peek().is_some() && !after.any(like);
    (like(&samples[play]) && left).then(|| (Title { press: Some(press.frame), ..Title::at(samples, i, "screen left") }, press.clone()))
}

/// The title on a line with input: the screen in the second before a press that left it
/// (`effect(press)`, the share of the screen that press changed, LEFT or more). A console
/// opens on its title, so `first`: the first screen a press left. A computer's dump often
/// opens on a crack intro, so not `first`: the last screen left before play. A walk that
/// never reached play stopped on a screen it couldn't get past: the screen before its last
/// press. When play came on with no press leaving a screen, the title is the screen before
/// the last press made off play's screen (APART from it).
pub fn title_from_presses(
    samples: &[Sample],
    presses: &[Press],
    fps: u32,
    play: Option<usize>,
    effect: &mut dyn FnMut(&Press) -> Result<Option<f64>, Error>,
    first: bool,
) -> Result<Option<Title>, Error> {
    let limit = play.map(|p| samples[p].frame);
    let mut before: Vec<Press> = presses.iter().filter(|p| limit.is_none_or(|l| p.frame < l)).cloned().collect();
    before.sort();
    let (mut press, mut how) = (None, "last press");
    if first || play.is_some() {
        let order: Vec<&Press> = if first { before.iter().collect() } else { before.iter().rev().collect() };
        for p in order {
            if best_before(samples, p.frame as i64 - 1, fps).is_none() {
                continue;
            }
            if effect(p)?.is_some_and(|e| e >= LEFT) {
                press = Some(p.clone());
                how = if first { "first screen left" } else { "last screen left" };
                break;
            }
        }
    }
    // No press left a screen: play came on by itself (an event loading from disk after the
    // menu's fire). Presses made in play already aren't the title's: the last press on a screen
    // APART from play's is (HesGames' event list, not its archer at rest).
    if let (None, Some(play)) = (&press, play) {
        for p in before.iter().rev() {
            if let Some(i) = best_before(samples, p.frame as i64 - 1, fps) {
                if differ(&samples[i].sig, &samples[play].sig) >= APART {
                    press = Some(p.clone());
                    break;
                }
            }
        }
    }
    if press.is_none() {
        let shown = |p: &&Press| best_before(samples, p.frame as i64 - 1, fps).is_some();
        press = if first { before.iter().find(shown).or(before.last()).cloned() } else { before.last().cloned() };
        if first {
            how = "first press";
        }
    }
    if let Some(p) = press {
        if let Some(i) = best_before(samples, p.frame as i64 - 1, fps) {
            return Ok(Some(Title { press: Some(p.frame), ..Title::at(samples, i, how) }));
        }
    }
    let upto = play.unwrap_or(samples.len());
    Ok(still_title(&samples[..upto], fps, 0).map(|i| Title::at(samples, i, "still")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FPS: u32 = 60;

    fn sample(frame: u64, sig: Vec<u32>, diff: f64) -> Sample {
        Sample { frame, bg: 0.5, detail: 0.3, colours: 8, diff, sig }
    }

    fn cells(parts: &[(u32, usize)]) -> Vec<u32> {
        parts.iter().flat_map(|&(c, n)| std::iter::repeat_n(c, n)).collect()
    }

    /// A logo for two seconds, then the title for good.
    fn boot() -> Vec<Sample> {
        let (logo, title) = (cells(&[(1, 50), (0, 50)]), cells(&[(2, 50), (0, 50)]));
        (6..2401)
            .step_by(6)
            .map(|f| sample(f, if f <= 120 { logo.clone() } else { title.clone() }, if f == 6 || f == 126 { 1.0 } else { 0.0 }))
            .collect()
    }

    fn states() -> Vec<u64> {
        (0..2401).step_by(60).collect()
    }

    #[test]
    fn test_a_skipped_logo_isnt_the_title() {
        let boot = boot();
        let menu = cells(&[(3, 50), (0, 50)]);
        let title = start_probe(&boot, &states(), FPS, &mut |t| Ok(if t <= 120 { cells(&[(2, 50), (0, 50)]) } else { menu.clone() }))
            .unwrap()
            .unwrap();
        assert_eq!(title.state, Some(180));
        assert!(title.frame > 120);
    }

    #[test]
    fn test_start_in_a_demo_that_goes_back_to_the_title() {
        let (title, demo) = (cells(&[(1, 50), (0, 50)]), cells(&[(2, 50), (0, 50)]));
        let boot: Vec<Sample> =
            (6..2401).step_by(6).map(|f| sample(f, if f <= 1200 { title.clone() } else { demo.clone() }, 0.0)).collect();
        // Start on the title leads to the level the demo shows, and in the demo to the title.
        let found = start_probe(&boot, &states(), FPS, &mut |t| Ok(if t <= 1200 { demo.clone() } else { title.clone() })).unwrap().unwrap();
        assert!(found.frame <= 1200);
        assert!(found.state.unwrap() > 1200);
        // A fade all but empty isn't the sparse page that came before the title.
        let (page, full, fade) = (cells(&[(3, 6), (0, 94)]), cells(&[(1, 50), (0, 50)]), cells(&[(4, 2), (0, 98)]));
        let boot: Vec<Sample> = (6..2401).step_by(6).map(|f| sample(f, if f <= 120 { page.clone() } else { full.clone() }, 0.0)).collect();
        let found = start_probe(&boot, &states(), FPS, &mut |t| Ok(if t <= 120 { full.clone() } else { fade.clone() })).unwrap().unwrap();
        assert!(found.frame > 120);
    }

    #[test]
    fn test_a_walk_that_never_played_has_the_screen_that_stayed_for_title() {
        // An intro a key leaves, the machine's screen, the title a key doesn't leave, a menu.
        let screens = [cells(&[(1, 50), (0, 50)]), cells(&[(7, 90), (0, 10)]), cells(&[(2, 50), (0, 50)]), cells(&[(3, 50), (0, 50)])];
        let at = |f: u64| {
            if f <= 300 {
                0
            } else if f <= 600 {
                1
            } else if f <= 1200 {
                2
            } else {
                3
            }
        };
        let samples: Vec<Sample> = (6..1801).step_by(6).map(|f| sample(f, screens[at(f)].clone(), 0.0)).collect();
        let presses: Vec<Press> = [300, 700, 1200, 1500].map(|f| Press::new(f, "k:space", 6)).into();
        let title = title_unplayed(&samples, &presses, FPS, &[7]).unwrap();
        assert!((600..=700).contains(&title.frame));
        assert_eq!(title.how, "screen that stayed");
        // Every press left its screen: the last of them before one comes round again.
        let presses: Vec<Press> = [300, 1200].map(|f| Press::new(f, "k:space", 6)).into();
        let title = title_unplayed(&samples, &presses, FPS, &[7]).unwrap();
        assert!((1140..=1200).contains(&title.frame));
        assert_eq!(title.how, "last before play");
        assert!(machines(&samples[60], &[7]) && !machines(&samples[0], &[7]) && !machines(&samples[60], &[]));
    }

    #[test]
    fn test_a_screen_caught_fading_settles() {
        // Four steps of a fade from black, two colours merged in its first, then the title with
        // a line of it blinking.
        let step = |k: u32, blink: bool| {
            cells(&[(if k == 1 { 12 } else { 10 * k + 1 }, 30), (10 * k + 2, 20), (if blink { 0 } else { 10 * k + 2 }, 6), (0, 44)])
        };
        let boot: Vec<Sample> = (1..101)
            .map(|i| {
                let k = (i / 2 + 1).min(4) as u32;
                let blinks = i > 20 && i / 10 % 2 == 1;
                sample(6 * i, step(k, blinks), 0.0)
            })
            .map(|s| Sample { detail: if s.sig[52] == 0 { 0.2 } else { 0.3 }, ..s })
            .collect();
        let held = shown(&boot, FPS);
        assert_eq!(held.len(), 1);
        let k = settled(&boot, &held, 1, FPS);
        assert_eq!(boot[k].sig, step(4, false));
        assert_eq!(settled(&boot, &held, k, FPS), k);
        assert!(redrawn(&boot[1].sig, &boot[k].sig));
        // Another picture after it isn't it, nor is anything an empty screen faded out.
        let other = cells(&[(0, 25), (7, 25), (0, 10), (8, 40)]);
        assert!(!redrawn(&boot[1].sig, &other));
        assert!(!redrawn(&cells(&[(0, 100)]), &boot[k].sig) && !redrawn(&boot[k].sig, &cells(&[(0, 100)])));
    }

    #[test]
    fn the_title_past_an_intro() {
        // An intro a key leaves, the machine's screen, the title, then play.
        let screens = [cells(&[(1, 50), (0, 50)]), cells(&[(7, 90), (0, 10)]), cells(&[(2, 50), (0, 50)]), cells(&[(3, 50), (0, 50)])];
        let at = |f: u64| usize::from(f > 300) + usize::from(f > 600) + usize::from(f > 1200);
        let samples: Vec<Sample> = (6..1801).step_by(6).map(|f| sample(f, screens[at(f)].clone(), 0.0)).collect();
        let index = |f: u64| (f / 6 - 1) as usize;
        let past = |frames: &[u64], play: Option<u64>| {
            let presses: Vec<Press> = frames.iter().map(|&f| Press::new(f, "k:space", 6)).collect();
            title_past(&samples, &presses, FPS, play.map(index), index(240), &[7], None)
        };
        // The title ignored the press made on it.
        let title = past(&[300, 450, 900], Some(1260)).unwrap();
        assert!((840..=900).contains(&title.frame));
        assert_eq!((title.press, title.how.as_str()), (Some(900), "screen that stayed"));
        // No press on it: the screen that held still before play came on.
        let title = past(&[300], Some(1260)).unwrap();
        assert!((606..=1200).contains(&title.frame));
        assert_eq!(title.how, "still past an intro");
        // Play came straight after the intro and the machine's screen: no title was shown.
        assert!(past(&[300], Some(606)).is_none());
        // No play found: as for any walk without it.
        assert!((606..=1200).contains(&past(&[300, 900, 1500], None).unwrap().frame));
    }

    #[test]
    fn a_title_past_an_intro_that_was_taken_for_play() {
        // A title from 300, then a game from 900.
        let (title, game) = (cells(&[(2, 50), (0, 50)]), cells(&[(3, 50), (0, 50)]));
        let samples: Vec<Sample> =
            (6..1801).step_by(6).map(|f| sample(f, if f <= 900 { title.clone() } else { game.clone() }, 0.1)).collect();
        let presses = [300, 890, 1300].map(|f| Press::new(f, "b", 6));
        let found = |play: usize| title_played(&samples, &presses, FPS, play).map(|(t, p)| (t.frame, p.frame));
        // Play was found at 480: the press at 890 left that screen for good.
        let (shown, press) = found(79).unwrap();
        assert!((831..=889).contains(&shown) && press == 890);
        // In the game, the press at 1300 left nothing.
        assert!(found(160).is_none());
    }

    #[test]
    fn test_an_intro_skipped_to_a_title_that_sparkles_isnt_the_title() {
        let boot = boot();
        let sparkling = cells(&[(2, 40), (5, 10), (0, 50)]);
        let menu = cells(&[(3, 50), (0, 50)]);
        let title =
            start_probe(&boot, &states(), FPS, &mut |t| Ok(if t <= 120 { sparkling.clone() } else { menu.clone() })).unwrap().unwrap();
        assert_eq!(title.state, Some(180));
        assert!(title.frame > 120);
    }

    #[test]
    fn test_a_screen_is_poked_again_only_after_the_press_that_showed_it() {
        let presses = vec![Press::new(300, "k:1", 6), Press::new(900, "k:0", 6)];
        let (a, b) = (cells(&[(1, 50), (0, 50)]), cells(&[(2, 50), (0, 50)]));
        let samples: Vec<Sample> = (6..1501).step_by(6).map(|f| sample(f, if f < 306 { a.clone() } else { b.clone() }, 0.1)).collect();
        let first = |answers_from: u64| {
            let mut poked = Vec::new();
            let i = first_play(
                &samples,
                &presses,
                FPS,
                &mut |i| {
                    poked.push(samples[i].frame);
                    Ok(samples[i].frame >= answers_from)
                },
                false,
            )
            .unwrap();
            (i.map(|i| samples[i].frame), poked)
        };
        assert_eq!(first(480), (Some(486), vec![60, 180, 366, 486]));
        assert_eq!(first(1_000_000), (None, vec![60, 180, 366, 486]));
    }

    #[test]
    fn test_start_that_never_acts_falls_back_to_the_still_title() {
        let boot = boot();
        let title = pad_title(&boot, &states(), FPS, &mut |t| Ok(boot[(t / 6 + 14) as usize].sig.clone())).unwrap().unwrap();
        assert_eq!(title.how, "still");
        assert!(title.frame > 120);
        assert_eq!(title.state.unwrap() % 60, 0);
    }

    #[test]
    fn test_play_that_loads_by_itself_has_the_menu_before_it_for_title() {
        let (menu, event) = (cells(&[(3, 50), (0, 50)]), cells(&[(4, 80), (0, 20)]));
        let samples: Vec<Sample> =
            (6..1201).step_by(6).map(|f| sample(f, if f < 600 { menu.clone() } else { event.clone() }, 0.0)).collect();
        let presses = vec![Press::new(300, "b", 25), Press::new(700, "right", 30)];
        let play = samples.iter().position(|s| s.frame >= 760);
        let title = title_from_presses(&samples, &presses, FPS, play, &mut |_| Ok(Some(0.0)), false).unwrap().unwrap();
        assert!(title.frame < 300);
        assert_eq!(title.how, "last press");
    }

    #[test]
    fn test_shown_skips_unstable_and_partial_frames() {
        // Unique-sig noisy/decrunch run where every frame changes wildly -> skipped.
        let noisy: Vec<Sample> = (0..15)
            .map(|i| Sample {
                frame: (i as u64 + 1) * 6,
                bg: 0.5,
                detail: 0.4,
                colours: 8,
                diff: 0.4,
                sig: cells(&[((i % 5) as u32 + 1, 10), (0, 90)]),
            })
            .collect();
        assert!(shown(&noisy, FPS).is_empty());

        // Settled screen following a sharp cut picks a settled frame, never the cut frame.
        let pic = cells(&[(2, 50), (0, 50)]);
        let mut settled_run = vec![sample(6, cells(&[(1, 50), (0, 50)]), 0.0)];
        settled_run.push(Sample { frame: 12, bg: 0.5, detail: 0.9, colours: 8, diff: 0.8, sig: pic.clone() });
        for f in (18..=90).step_by(6) {
            settled_run.push(Sample { frame: f, bg: 0.5, detail: 0.3, colours: 8, diff: 0.0, sig: pic.clone() });
        }
        let picked = shown(&settled_run, FPS);
        assert_eq!(picked.len(), 1);
        assert!(settled_run[picked[0].0].frame >= 18, "should skip cut frame f=12, got f={}", settled_run[picked[0].0].frame);
    }
}

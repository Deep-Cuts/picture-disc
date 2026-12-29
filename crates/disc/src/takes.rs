//! Gameplay candidates and their scores, by rule (design section 6). No core here.
//!
//! Everything works on a run's samples: every 6th frame's measures (bg, detail, colours, diff,
//! as pixels.rs gives them) and its signature, the screen's colour at every SIG-th pixel each
//! way, starting half a step in. The signature is what screens are compared by: the title
//! against a candidate, a probe against the untouched boot, a poke against its other half. Its
//! colours are numbered in the order a run first sees them (pixels::Palette), so a signature is
//! a small array, cheap to keep for every sample of a run and to save as a test fixture.
//! Starting half a step in matters: the consoles draw in 8 by 8 tiles, and a point on each
//! tile's corner misses most letters (Thwaite's Start, from a page of text to a menu, changed 3%
//! of such a grid and 11% of this one).
//!
//! A candidate is a moving, non-blank sample far from the title with the title's fixed part
//! gone. On a line of play with input (the played line after Start, a walk, a script) it must
//! also answer the pad: a poke holds Right for about a second, then Left from the same state,
//! and the two screens must differ. A title, a story page, a cutscene or an attract demo runs
//! the same whatever is held; play doesn't.
//!
//! Several takes (design section 7): every sample gets the facts the rules read (its measures, a
//! fade near it, how far it is from the title, how much of the title's logo it shows, how much
//! it moves), and a rendered take adds its own (whether it renders again the same, how much of
//! it is font glyphs, its coarse signature, whether it answered a poke). `judge` turns facts
//! into reasons from the fixed list REASONS, and it is the only place a rule lives, so the rules
//! can be run again over a take's saved facts (`verdicts replay`). pick.rs walks the candidates
//! best first and keeps up to two titles and four gameplay takes by the variety rule.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use crate::json::{float, float_repr, round};
pub use crate::pixels::SIG;

/// What the rules read of a sample or a take, by name, in the order they were found
/// (Python's dict of facts).
pub type Facts = Map<String, Value>;

/// Why a take is bad: one fixed list for the rules, the contact sheet, the issue form and the
/// verdicts (design section 7). other is for people, and wrong too but for a crack intro
/// (judge).
pub const REASONS: [&str; 11] = ["blank", "fade", "title", "still", "duplicate", "unstable", "boot", "text", "story", "wrong", "other"];

/// bg at or over this is a blank gameplay sample.
pub const BLANK_SNAP: f64 = 0.95;
/// Seconds: the title's fixed part held one colour this long around the title.
pub const LOGO_HOLD: f64 = 3.0;
/// A fixed part under this share of the screen is too small to judge by.
pub const LOGO_MIN: f64 = 0.02;
/// ... and a screen matches the title's fixed part in this share of it or more.
pub const LOGO: f64 = 0.70;
/// A straight run of fixed cells this share of the screen across or down is a frame, no logo.
pub const FRAME_LINE: f64 = 0.5;
/// A moving sample's diff, from MOVE_LOW to MOVE_HIGH; past it is a cut.
pub const MOVE_LOW: f64 = 0.002;
/// A moving vector-display sample's diff: thin 1px lines cover ~1% of the screen, so sprites
/// moving across black change far fewer total grid cells than raster tiles.
pub const MOVE_LOW_VECTOR: f64 = 0.0004;
pub const MOVE_HIGH: f64 = 0.5;
/// A candidate differs from the title in this share of the signature or more.
pub const APART: f64 = 0.30;
/// A still sample's diff (the still fallbacks).
pub const STILL: f64 = 0.03;
/// A still vector-display sample's diff: keeps animated BIOS borders out of still_title while
/// accepting static vector title cards.
pub const STILL_VECTOR: f64 = 0.0005;
/// Moving play goes on moving: this share of the samples in the second after it move.
pub const GOES_ON: f64 = 0.25;
/// A screen holding still may change up to this much now and then (a blink),
pub const BLINK: f64 = 0.10;
/// ... in up to this share of the samples around it (steady).
pub const BLINKS: f64 = 0.25;
/// Pokes at most, best candidate first; one that fails rules out its second.
pub const POKES: usize = 24;
/// Takes kept per dump: titles, gameplay.
pub const TITLES: usize = 2;
/// ... and where every screen the menus led to is looked at (System.menus).
pub const TITLES_SHOWN: usize = 8;
pub const SNAPS: usize = 4;
/// A kept take differs from every other of its kind in this share of what shows (apart),
pub const VARIETY: f64 = 0.20;
/// ... and is this many seconds of game time from it, on the same line.
pub const GAP: f64 = 3.0;
/// Gameplay takes from one source (attract, played) while the other has more.
pub const PER_SOURCE: usize = 2;
/// Rejected takes reported per kind and reason.
pub const REJECTS: usize = 2;
/// A page of text: this share or more of its filled cells are glyphs,
pub const TEXT_SHARE: f64 = 0.5;
/// ... and at least this many glyph cells (a few words).
pub const TEXT_MIN: f64 = 12.0;
/// A title Start left (the `start` fact, the Start probe's) is a page of text only with this
/// share or more: a console's title draws its logo in tiles, whose edges in one colour read as
/// glyphs. Ninja Gaiden's title, its name in big letters over four lines of credits, was 63%
/// glyphs and turned down for an intro scene; Hatris's copyright page is 98%, Final Fantasy's
/// prologue 99% (2026-12-17). A title a walk found keeps TEXT_SHARE: 666's tutorial page, words
/// in its own font, is 68%.
pub const TITLE_TEXT_SHARE: f64 = 0.8;
/// A frame of play that answered the pad is a page of text only when this share of its filled
/// cells stand in words (pixels::Page), in this many rows or more: a board of tiles reads as
/// glyphs, and a score line is words too. Of 66 such frames of play marked by eye 64 fell
/// under the share, and 30 of 34 menus stayed over it (2026-12-18).
pub const LETTERS: f64 = 0.2;
pub const LINES: f64 = 4.0;
/// On a computer whose boot prompt and trainer menus answer the pad (a take with the `computer`
/// fact: the Amiga), a frame of play that answered is spared only when under this share of its
/// filled cells stand in words, or in fewer than COMPUTER_LINES rows. An AmigaDOS prompt is at
/// 8% on 3 rows, the tile games under 4%.
pub const COMPUTER_LETTERS: f64 = 0.05;
pub const COMPUTER_LINES: f64 = 3.0;
/// Text adventures by dump SHA-1. A take of one has the `parser` fact, and its frames of play
/// are never text: a page of words is what playing it looks like.
pub const PARSER_GAMES: &str = include_str!("parser-games.tsv");

pub fn parser_game(sha1: &str) -> bool {
    PARSER_GAMES.lines().any(|l| l.split_once('\t').is_some_and(|(known, _)| known == sha1))
}
/// A known bad screen matches with up to this many of 192 cells different.
pub const SCREEN_CELLS: usize = 4;
/// A crack intro (04a34b6d): words only a cracker's screen says, or words it shares with a
/// game's own screens (a publisher presents, a homebrew game's credits greet: Mistral Report's
/// "Greets:") over raster bars rolling through the border (pixels::bars), which a game's own
/// title may have by themselves too.
pub const CRACKED: [&str; 7] = ["CRACKED", "CRACKER", "CRACKERS", "CRACKING", "TRAINED", "TRAINER", "TRAINERS"];
/// Words a crack intro shares with a game's own screens, a crack intro's only over raster bars.
pub const PRESENTED: [&str; 5] = ["PRESENTS", "PRESENT", "GREETINGS", "GREETS", "GREETZ"];
/// Colours striping the border that make raster bars.
pub const BARS: f64 = 5.0;
/// bg at or over this is a blank title.
pub const BLANK_TITLE: f64 = 0.97;
/// bg at or over this is a blank title even with many colours.
pub const BLANK_TITLE_SPARSE: f64 = 0.99;
/// ... unless the screen shows this many colours or more (sparse).
pub const SPARSE: usize = 5;
/// ... or, for a title, this many colours or more.
pub const SPARSE_TITLE: usize = 4;

/// One sample of a run: its measures and its signature.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub frame: u64,
    pub bg: f64,
    pub detail: f64,
    pub colours: usize,
    pub diff: f64,
    pub sig: Vec<u32>,
}

impl Sample {
    /// Blank as gameplay is (empty): a sparse screen of many colours isn't.
    pub fn blank(&self) -> bool {
        empty(self.bg, self.colours, BLANK_SNAP)
    }

    /// Blank for gameplay, accounting for vector displays where lines on black are blank only
    /// when nothing is drawn (`colours < 2` or `bg >= 1.0`).
    pub fn blank_for(&self, vector: bool) -> bool {
        if vector {
            self.colours < 2 || self.bg >= 1.0
        } else {
            self.blank()
        }
    }

    /// Blank as a title is: BLANK_TITLE_SPARSE of it one colour, or BLANK_TITLE with fewer than
    /// SPARSE_TITLE colours, so sparse multicolour logos on black stay eligible.
    pub fn blank_title(&self) -> bool {
        self.bg >= BLANK_TITLE_SPARSE || (self.bg >= BLANK_TITLE && self.colours < SPARSE_TITLE)
    }

    /// Blank as a title is, accounting for vector displays.
    pub fn blank_title_for(&self, vector: bool) -> bool {
        if vector {
            self.colours < 2 || self.bg >= 1.0
        } else {
            self.blank_title()
        }
    }
}

/// Whether a screen is blank: `limit` or more of it is its most common colour, and it shows
/// fewer than SPARSE colours. A screen of many colours on a little of it is sparse, not blank:
/// DOS Defender's ship and stars on dark grey are 99.7% one colour and 5 to 13 colours, a DOS
/// prompt or a black screen 1 to 2 (2026-12-16).
pub fn empty(bg: f64, colours: usize, limit: f64) -> bool {
    bg >= limit && colours < SPARSE
}

/// Whether everything inside a margin of a sixteenth is one colour, in a signature `width`
/// cells across: a blank screen whose border or side bars kept it under BLANK_TITLE, or one
/// with only a score in its margins (17 first titles in the live folder, 2026-12-28).
pub fn framed_flat(sig: &[u32], width: usize) -> bool {
    let height = sig.len().checked_div(width).unwrap_or(0);
    let (mx, my) = ((width / 16).max(1), (height / 16).max(1));
    if width <= 2 * mx || height <= 2 * my {
        return false;
    }
    let mut inner = sig.chunks_exact(width).skip(my).take(height - 2 * my).flat_map(|r| &r[mx..width - mx]);
    let first = inner.next();
    inner.all(|c| Some(c) == first)
}

/// Share of signature cells that differ (1.0 when the sizes don't match).
pub fn differ(a: &[u32], b: &[u32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    crate::pixels::ne_count(a, b) as f64 / a.len() as f64
}

/// `new` in the colours of `old`: each of its colours becomes the one it most often lies on, each
/// of those taken once. A C64C or an NTSC machine draws the same screen in other shades, and a
/// title that cycles its colours or fades is the same screen in other colours.
pub fn recoloured(new: &[u32], old: &[u32]) -> Vec<u32> {
    let mut pairs: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for (&n, &o) in new.iter().zip(old) {
        *pairs.entry((n, o)).or_default() += 1;
    }
    let mut pairs: Vec<((u32, u32), usize)> = pairs.into_iter().collect();
    pairs.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
    let (mut to, mut taken) = (std::collections::HashMap::new(), BTreeSet::new());
    for ((n, o), _) in pairs {
        if !to.contains_key(&n) && taken.insert(o) {
            to.insert(n, o);
        }
    }
    let mut next = old.iter().copied().max().map_or(0, |m| m.saturating_add(1));
    new.iter()
        .map(|&n| {
            *to.entry(n).or_insert_with(|| {
                let c = next;
                next = next.saturating_add(1);
                c
            })
        })
        .collect()
}

/// `old` mapped onto `new`'s colours, many-to-one: each colour of `old` becomes the one it most
/// often lies on in `new`, modelling a fade or darkening where distinct bright colours collapse
/// into black. None when the sizes differ, the slice is empty, or fewer than `min(3, distinct)`
/// colours survive (so a flat screen cannot swallow a title).
pub fn faded(old: &[u32], new: &[u32]) -> Option<Vec<u32>> {
    if old.len() != new.len() || old.is_empty() {
        return None;
    }
    let old_distinct: BTreeSet<u32> = old.iter().copied().collect();
    let mut pairs: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for (&o, &n) in old.iter().zip(new) {
        *pairs.entry((o, n)).or_default() += 1;
    }
    let mut pairs: Vec<((u32, u32), usize)> = pairs.into_iter().collect();
    pairs.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
    let mut to = std::collections::HashMap::new();
    for ((o, n), _) in pairs {
        to.entry(o).or_insert(n);
    }
    let kept: BTreeSet<u32> = to.values().copied().collect();
    if kept.len() < old_distinct.len().min(3) {
        return None;
    }
    Some(old.iter().map(|o| to[o]).collect())
}

/// How far a sample is from the title, its colours left out: `apart` as it is, recoloured
/// one-to-one into the title's, and with the title faded many-to-one into the sample's, the less.
/// A title whose letters cycle colours (Castlevania III's) or that darkens before its story
/// (Zelda's) is the title, not play.
pub fn title_apart(sig: &[u32], title: &[u32]) -> f64 {
    let mut best = apart(sig, title).min(apart(&recoloured(sig, title), title));
    if let Some(m) = faded(title, sig) {
        best = best.min(apart(sig, &m));
    }
    best
}

/// The value most common across `parts`, a tie going to the one seen first (Python's
/// `max(counts, key=counts.get)` over a dict filled in that order).
fn most_common(parts: &[&[u32]]) -> u32 {
    let top = parts.iter().flat_map(|p| p.iter()).copied().max().unwrap_or(0) as usize;
    let mut counts = vec![0u32; top + 1];
    for p in parts {
        for &c in *p {
            counts[c as usize] += 1;
        }
    }
    let most = counts.iter().copied().max().unwrap_or(0);
    parts.iter().flat_map(|p| p.iter()).copied().find(|&c| counts[c as usize] == most).unwrap_or(0)
}

/// Share of the cells showing something that differ: cells where either signature isn't
/// the colour most common across the two (the sky, a blank page) are counted, the rest
/// not. 1.0 when the sizes don't match; 0.0 for two empty screens.
pub fn apart(a: &[u32], b: &[u32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let bg = most_common(&[a, b]);
    let (mut shown, mut changed) = (0u32, 0u32);
    for (&x, &y) in a.iter().zip(b) {
        shown += (x != bg || y != bg) as u32;
        changed += (x != y) as u32;
    }
    if shown > 0 {
        changed as f64 / shown as f64
    } else {
        0.0
    }
}

/// Whether sample `i` is a strict partial subset of a nearby sample (within ~0.7 s): a screen
/// mid-draw (e.g. painted top-down, line-by-line, or by scanline) or mid-clear/mid-wipe, where a
/// neighbor holds at least 15% more non-background cells while >= 80% of `i`'s drawn cells stay in
/// place. Scrolling gameplay moves drawn cells instead of growing them in place from background.
pub fn partial_draw(samples: &[Sample], i: usize) -> bool {
    let Some(cur) = samples.get(i) else { return false };
    let n = cur.sig.len();
    if n == 0 {
        return false;
    }
    let lo = i.saturating_sub(5);
    let hi = (i + 5).min(samples.len() - 1);
    for (j, other) in samples.iter().enumerate().take(hi + 1).skip(lo) {
        if j == i || other.sig.len() != n || other.frame.abs_diff(cur.frame) > 36 {
            continue;
        }
        let bg = most_common(&[&other.sig]);
        let (mut i_drawn, mut j_drawn, mut same_drawn) = (0usize, 0usize, 0usize);
        for (&a, &b) in cur.sig.iter().zip(&other.sig) {
            let a_on = a != bg;
            let b_on = b != bg;
            i_drawn += usize::from(a_on);
            j_drawn += usize::from(b_on);
            same_drawn += usize::from(a_on && a == b);
        }
        if j_drawn >= i_drawn + (0.15 * n as f64).ceil() as usize && (i_drawn == 0 || same_drawn * 5 >= i_drawn * 4) {
            return true;
        }
    }
    false
}

/// Whether sample `i` sits on a hard cut, wipe, decrunch, or progressive draw.
pub fn mid_transition(samples: &[Sample], i: usize) -> bool {
    let Some(cur) = samples.get(i) else { return false };
    cur.diff > MOVE_HIGH || samples.get(i + 1).is_some_and(|n| n.diff > MOVE_HIGH) || partial_draw(samples, i)
}

/// The samples within `frames` of sample i, either side, i included.
pub fn near(samples: &[Sample], i: usize, frames: u64) -> &[Sample] {
    let f = samples[i].frame;
    let mut lo = i;
    while lo > 0 && samples[lo - 1].frame + frames >= f {
        lo -= 1;
    }
    let mut hi = i;
    while hi + 1 < samples.len() && samples[hi + 1].frame <= f + frames {
        hi += 1;
    }
    &samples[lo..=hi]
}

/// The title's fixed part: signature cells that keep the title's colour through
/// LOGO_HOLD seconds of its screen (from the title on, then back before it for what a cut
/// or a blank leaves short), less its most common colour. The screen ends at a cut, or at
/// frame `end`. Given the signature's `width`, less the frame lines too (frame_lines).
/// Empty when that leaves under LOGO_MIN of the screen.
pub fn logo(samples: &[Sample], i: usize, fps: u32, width: Option<usize>, end: Option<u64>) -> Vec<usize> {
    logo_for(samples, i, fps, width, end, false)
}

/// Like `logo`, accounting for vector displays where only empty screens count as blank cuts.
pub fn logo_for(samples: &[Sample], i: usize, fps: u32, width: Option<usize>, end: Option<u64>, vector: bool) -> Vec<usize> {
    let cut = |s: &Sample| s.blank_for(vector) || s.diff > MOVE_HIGH || end.is_some_and(|e| s.frame >= e);
    let span = (LOGO_HOLD * fps as f64).round_ties_even() as i64;
    let frame = |n: usize| samples[n].frame as i64;
    let mut j = i;
    while j + 1 < samples.len() && frame(j + 1) - frame(i) <= span && !cut(&samples[j + 1]) {
        j += 1;
    }
    let left = span - (frame(j) - frame(i));
    let mut k = i;
    while k > 0 && frame(i) - frame(k - 1) <= left && !cut(&samples[k]) && !samples[k - 1].blank_for(vector) {
        k -= 1;
    }
    let title = &samples[i].sig;
    let bg = most_common(&[title]);
    let same = &samples[k..=j];
    let mut cells: Vec<usize> =
        (0..title.len()).filter(|&n| title[n] != bg && same.iter().all(|s| s.sig.get(n) == Some(&title[n]))).collect();
    if let Some(w) = width.filter(|&w| w > 0) {
        let lines = frame_lines(&cells, w, title.len() / w);
        cells.retain(|n| !lines.contains(n));
    }
    let enough = if vector { cells.len() >= 4 } else { (cells.len() as f64) >= LOGO_MIN * title.len() as f64 };
    if enough {
        cells
    } else {
        Vec::new()
    }
}

/// The cells (of a signature `width` across and `height` down) on straight runs across or down
/// FRAME_LINE of the screen or more: a frame drawn round the play area, which a game keeps on
/// its title, its menus and its play alike, so it says nothing of which screen is the title
/// (GLAZX, 2026-12-15: its logo cycles colours, so its red frame was all the title's fixed part,
/// and every screen of play still showed it).
pub fn frame_lines(cells: &[usize], width: usize, height: usize) -> BTreeSet<usize> {
    let on: BTreeSet<usize> = cells.iter().copied().collect();
    let mut out = BTreeSet::new();
    for (along, across, step, length) in [(height, width, 1, width), (width, height, width, height)] {
        for a in 0..along {
            let first = a * if step == 1 { width } else { 1 };
            let mut run: Vec<usize> = Vec::new();
            for b in 0..across {
                let n = first + b * step;
                if on.contains(&n) {
                    run.push(n);
                    continue;
                }
                if run.len() as f64 >= FRAME_LINE * length as f64 {
                    out.extend(run.iter().copied());
                }
                run.clear();
            }
            if run.len() as f64 >= FRAME_LINE * length as f64 {
                out.extend(run);
            }
        }
    }
    out
}

/// Whether a screen still shows the title's fixed part (LOGO of its cells or more).
pub fn shows_logo(sig: &[u32], title: &[u32], cells: &[usize]) -> bool {
    if cells.is_empty() || sig.len() != title.len() {
        return false;
    }
    cells.iter().filter(|&&k| sig[k] == title[k]).count() as f64 >= LOGO * cells.len() as f64
}

/// The share of the title's fixed part a screen still shows (None with no fixed part).
pub fn logo_share(sig: &[u32], title: &[u32], cells: &[usize]) -> Option<f64> {
    if cells.is_empty() || sig.len() != title.len() {
        return None;
    }
    Some(cells.iter().filter(|&&k| sig[k] == title[k]).count() as f64 / cells.len() as f64)
}

/// Best exact-colour match of the title's fixed `cells` shifted horizontally or vertically by up
/// to half the screen (a title scrolling off on boot, such as Super Mario Bros.). Requires at least
/// 40% of `cells` and `LOGO_MIN` of the screen to stay in bounds.
pub fn shifted_logo_share(sig: &[u32], title: &[u32], cells: &[usize], width: usize) -> Option<f64> {
    if cells.is_empty() || sig.len() != title.len() || width == 0 || !sig.len().is_multiple_of(width) {
        return None;
    }
    let w = width as isize;
    let h = (sig.len() / width) as isize;
    let min_vis = (cells.len() * 2).div_ceil(5).max((LOGO_MIN * sig.len() as f64).ceil() as usize);
    let coords: Vec<(isize, isize, u32)> = cells.iter().map(|&k| ((k % width) as isize, (k / width) as isize, title[k])).collect();
    let mut best: Option<f64> = None;
    let mut check = |dx: isize, dy: isize| {
        let (mut vis, mut eq) = (0usize, 0usize);
        for &(x, y, c) in &coords {
            let (nx, ny) = (x + dx, y + dy);
            if (0..w).contains(&nx) && (0..h).contains(&ny) {
                vis += 1;
                eq += usize::from(sig[(ny * w + nx) as usize] == c);
            }
        }
        if vis >= min_vis {
            let share = eq as f64 / vis as f64;
            best = Some(best.map_or(share, |b| b.max(share)));
        }
    };
    for dx in -(w / 2)..=(w / 2) {
        if dx != 0 {
            check(dx, 0);
        }
    }
    for dy in -(h / 2)..=(h / 2) {
        if dy != 0 {
            check(0, dy);
        }
    }
    best
}

// -- the rules ---------------------------------------------------------------------------

/// Python's truth of a fact: missing, null, false, 0, "" and empty lists are false.
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// What the rules read facts from: a run's (Facts) or a report's saved ones (a JSON
/// object, for verdicts).
pub trait Fields {
    fn field(&self, key: &str) -> Option<&Value>;
}

impl Fields for Value {
    fn field(&self, key: &str) -> Option<&Value> {
        self.get(key)
    }
}

impl Fields for Facts {
    fn field(&self, key: &str) -> Option<&Value> {
        self.get(key)
    }
}

/// How likely a screen a pad game held is its title (System.menus), from what menu_titles and
/// its render say of it: Start left it, the untouched boot came back to it or held it five
/// seconds, it came right behind the first screen's menu and not after the game's own, it is
/// busy, and it isn't words. The weights are set by hand near a fit to 88 Game Boy Color games
/// marked by eye (2026-12-19): the title came first in 50 of them, where the Start probe's pick
/// was right in 41, and was among the first TITLES_SHOWN in every one.
pub fn title_score(facts: &Facts) -> f64 {
    let n = |key: &str| num(facts, key);
    let mut score = 4.0 * n("detail").unwrap_or(0.0);
    score -= 2.5 * (n("glyphs").unwrap_or(0.0) / n("filled").unwrap_or(0.0).max(1.0)).min(1.0);
    let (left, times) = (truthy(facts.get("left")), n("times").unwrap_or(0.0));
    if left {
        score += 2.0;
    }
    if times > 1.0 {
        score += 1.5;
    }
    if n("held").unwrap_or(0.0) >= 5.0 {
        score += 0.5;
    }
    if !left && times == 0.0 {
        score += 1.2;
    }
    match n("menu") {
        Some(0.0) => score + 0.6,
        Some(m) if m > 1.0 => score - 0.8,
        _ => score,
    }
}

/// A number fact (true and false as 1 and 0, as Python compares them), None when it is
/// missing or null.
pub fn num<F: Fields + ?Sized>(facts: &F, key: &str) -> Option<f64> {
    match facts.field(key)? {
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        v => v.as_f64(),
    }
}

/// A page of text: most of what is on the screen is font glyphs (pixels::text_page), or for
/// a title the Start probe found nearly all of it (TITLE_TEXT_SHARE).
pub fn is_text<F: Fields + ?Sized>(facts: &F, kind: &str) -> bool {
    // Monochrome 1px vector strokes on black fill 4..=40 pixels of almost every 8x8 cell they
    // cross, reading as raster glyphs on gameplay and titles alike.
    if truthy(facts.field("vector")) || (kind == "snap" && truthy(facts.field("parser"))) {
        return false;
    }
    // Play on a tiled board reads as glyphs: a frame of play is text only when it has words to
    // read, LETTERS of its cells in LINES rows or more.
    if let ("snap", true, Some(letters)) = (kind, truthy(facts.field("answers")), num(facts, "letters")) {
        let (least, rows) = if truthy(facts.field("computer")) { (COMPUTER_LETTERS, COMPUTER_LINES) } else { (LETTERS, LINES) };
        if letters < least * num(facts, "filled").unwrap_or(0.0) || num(facts, "lines").unwrap_or(0.0) < rows {
            return false;
        }
    }
    let share = if kind == "title" && truthy(facts.field("start")) { TITLE_TEXT_SHARE } else { TEXT_SHARE };
    match num(facts, "glyphs") {
        Some(glyphs) => glyphs >= TEXT_MIN && glyphs >= share * num(facts, "filled").unwrap_or(0.0),
        None => false,
    }
}

/// The words of a crack intro (CRACKED and PRESENTED) a screen's text says, in order, each
/// once: what a take's `words` fact holds.
pub fn intro_words(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let upper = text.to_uppercase();
    for word in upper.split(|c: char| !c.is_ascii_uppercase()).filter(|w| !w.is_empty()) {
        if (CRACKED.contains(&word) || PRESENTED.contains(&word)) && !out.iter().any(|w| w == word) {
            out.push(word.to_string());
        }
    }
    out
}

/// Whether a take is a crack intro: its text says a word of CRACKED, or one of PRESENTED
/// over raster bars of BARS colours or more in the border, or what the machine's memory says
/// makes it one (crack::intro).
pub fn crack_intro<F: Fields + ?Sized>(facts: &F) -> bool {
    let words: Vec<&str> =
        facts.field("words").and_then(Value::as_array).map_or(Vec::new(), |a| a.iter().filter_map(Value::as_str).collect());
    if crate::crack::intro(facts) {
        return true;
    }
    words.iter().any(|w| CRACKED.contains(w)) || (num(facts, "bars").unwrap_or(0.0) >= BARS && words.iter().any(|w| PRESENTED.contains(w)))
}

/// The name of the known bad screen this take matches, if any: `screens` is
/// [(signature, name)], as read from screens/<system>.tsv. A signature written `<signature>~N`
/// matches with up to N cells apart instead of SCREEN_CELLS: a screen with a clock on it.
pub fn known_screen<'a, F: Fields + ?Sized>(facts: &F, screens: &'a [(String, String)]) -> Option<&'a str> {
    let sig = facts.field("screen").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    let near = |known: &str| {
        let (known, cells) = known.split_once('~').and_then(|(k, n)| Some((k, n.parse().ok()?))).unwrap_or((known, SCREEN_CELLS));
        crate::pixels::screens_apart(sig, known) <= cells
    };
    screens.iter().find(|(known, _)| near(known)).map(|(_, name)| name.as_str())
}

/// The reasons a take with these facts is bad, in REASONS order; empty when it passes. Facts a
/// take doesn't have yet (a sample not rendered, a frame never poked) pass. `duplicate` depends
/// on the other takes, so the walk in pick.rs gives it, not this. A title that is a page of text
/// is bad only when another title passes (`alone` false): some games' only title is a page of
/// text (Libbet's). A gameplay take that answered a poke by something other than words moving
/// (`plays`, DOS: Session::words) isn't a page of words, however many it shows: ZZT plays on a
/// board of them. A title that is a crack intro (crack_intro) is `wrong`, even when it is the
/// only one: a cracked dump's intro is never the game's title. A gameplay take is one only by
/// what memory says (crack::intro), and a screen that a joystick was seen to play on isn't blank
/// for being nearly all one colour (`sparse`, Walk.sparse): a game may say such words, but an intro left running
/// answers the pad in its menu or by its scroller.
pub fn judge<F: Fields + ?Sized>(facts: &F, kind: &str, screens: &[(String, String)]) -> Vec<&'static str> {
    let mut out = Vec::new();
    let bg = num(facts, "bg").unwrap_or(0.0);
    let vector = truthy(facts.field("vector"));
    if kind == "title" {
        if vector {
            if bg >= 1.0 || num(facts, "colours").unwrap_or(0.0) < 2.0 {
                out.push("blank");
            }
        } else if truthy(facts.field("flat"))
            || bg >= BLANK_TITLE_SPARSE
            || (bg >= BLANK_TITLE && num(facts, "colours").unwrap_or(0.0) < SPARSE_TITLE as f64)
        {
            out.push("blank");
        }
    } else {
        let sparse = truthy(facts.field("sparse"));
        if vector {
            if (bg >= 1.0 || num(facts, "colours").unwrap_or(0.0) < 2.0) && !sparse {
                out.push("blank");
            }
        } else if bg >= BLANK_SNAP && num(facts, "colours").unwrap_or(0.0) < SPARSE as f64 && !sparse {
            out.push("blank");
        }
        if truthy(facts.field("fade")) && !sparse {
            out.push("fade");
        }
        let logo = num(facts, "logo");
        if let Some(apart) = num(facts, "apart") {
            if apart < APART || logo.is_some_and(|l| l >= LOGO) {
                out.push("title");
            }
        }
        let still = if truthy(facts.field("fallback")) {
            !truthy(facts.field("steady"))
        } else {
            num(facts, "moves").unwrap_or(1.0) < 0.5 || num(facts, "goes_on").unwrap_or(1.0) < GOES_ON
        };
        if still {
            out.push("still");
        }
    }
    if facts.field("repeats") == Some(&Value::Bool(false)) {
        out.push("unstable");
    }
    if known_screen(facts, screens).is_some() || truthy(facts.field("machine")) {
        out.push("boot");
    }
    let words_ok = if kind == "snap" { !truthy(facts.field("plays")) } else { !truthy(facts.field("alone")) };
    if is_text(facts, kind) && words_ok {
        out.push("text");
    }
    if kind == "snap" && facts.field("answers") == Some(&Value::Bool(false)) {
        out.push("story");
    }
    if truthy(facts.field("noise"))
        || truthy(facts.field("utility"))
        || kind == "title" && (crack_intro(facts) || truthy(facts.field("title_prompt")))
        || kind == "snap" && crate::crack::intro(facts)
    {
        out.push("wrong");
    }
    out
}

/// A gameplay candidate: a sample on a line, its score and the facts the rules read.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// "boot", "played", "walk" or "script"
    pub line: String,
    /// into that line's samples
    pub index: usize,
    pub frame: u64,
    pub score: f64,
    pub moving: bool,
    /// the score's parts, for the report
    pub parts: Facts,
    pub facts: Facts,
    /// the rules it fails, from REASONS
    pub reasons: Vec<&'static str>,
}

fn moves(n: &Sample) -> bool {
    (MOVE_LOW..=MOVE_HIGH).contains(&n.diff)
}

/// Every sample on the lines (after each line's `after` frame) with its facts, score and
/// the reasons the sample rules give, best score first. Moving play is scored by colours,
/// detail against the title's, motion and coverage; when no sample anywhere passes as
/// moving play, the still fallback's score (colours and coverage) ranks a puzzle or a
/// board game instead, and only screens that hold still pass.
pub fn judged(
    title: Option<&Sample>,
    cells: &[usize],
    lines: &[(&str, &[Sample])],
    fps: u32,
    after: &BTreeMap<String, u64>,
) -> Vec<Candidate> {
    judged_with(title, cells, lines, fps, after, None)
}

/// Like `judged`, also checking `title_apart` (and `shifted_logo_share` when `width` is known)
/// only on the untouched `boot` line, while lines with input keep exact `apart`.
pub fn judged_with(
    title: Option<&Sample>,
    cells: &[usize],
    lines: &[(&str, &[Sample])],
    fps: u32,
    after: &BTreeMap<String, u64>,
    width: Option<usize>,
) -> Vec<Candidate> {
    judged_for(title, cells, lines, fps, after, width, false)
}

/// Like `judged_with`, also setting vector-display blank/fade/text rules when `vector` is true.
pub fn judged_for(
    title: Option<&Sample>,
    cells: &[usize],
    lines: &[(&str, &[Sample])],
    fps: u32,
    after: &BTreeMap<String, u64>,
    width: Option<usize>,
    vector: bool,
) -> Vec<Candidate> {
    let mut rows: Vec<(&str, usize, &Sample, Facts)> = Vec::new();
    for &(name, samples) in lines {
        let first = after.get(name).copied().unwrap_or(0);
        for (i, s) in samples.iter().enumerate() {
            if s.frame <= first {
                continue;
            }
            let around = near(samples, i, fps as u64);
            let later: Vec<&Sample> = around.iter().filter(|n| n.frame > s.frame).collect();
            let mut facts = Facts::new();
            facts.insert("bg".into(), float(s.bg));
            facts.insert("detail".into(), float(s.detail));
            facts.insert("colours".into(), s.colours.into());
            facts.insert("diff".into(), float(s.diff));
            if vector {
                facts.insert("vector".into(), true.into());
            }
            let partial = partial_draw(samples, i);
            facts.insert("fade".into(), (around.iter().any(|n| n.blank_for(vector)) || mid_transition(samples, i)).into());
            if partial {
                facts.insert("partial".into(), true.into());
            }
            let is_moving = |n: &Sample| {
                if vector {
                    (MOVE_LOW_VECTOR..=MOVE_HIGH).contains(&n.diff)
                } else {
                    moves(n)
                }
            };
            facts.insert("moves".into(), float(round(around.iter().filter(|n| is_moving(n)).count() as f64 / around.len() as f64, 4)));
            facts.insert("steady".into(), steady(&around[1..]).into());
            if !later.is_empty() {
                facts.insert("goes_on".into(), float(round(later.iter().filter(|n| is_moving(n)).count() as f64 / later.len() as f64, 4)));
            }
            if let Some(t) = title {
                let d = if name == "boot" { title_apart(&s.sig, &t.sig) } else { apart(&s.sig, &t.sig) };
                facts.insert("apart".into(), float(d));
                let mut logo = logo_share(&s.sig, &t.sig, cells);
                if name == "boot" {
                    if let Some(w) = width {
                        if let Some(shifted) = shifted_logo_share(&s.sig, &t.sig, cells, w) {
                            logo = Some(logo.map_or(shifted, |l| l.max(shifted)));
                        }
                    }
                }
                facts.insert("logo".into(), logo.map_or(Value::Null, float));
            }
            rows.push((name, i, s, facts));
        }
    }
    let fallback = !rows.iter().any(|(.., f)| {
        let mut f = f.clone();
        f.insert("fallback".into(), false.into());
        judge(&f, "snap", &[]).is_empty()
    });
    let mut out = Vec::with_capacity(rows.len());
    for (name, i, s, mut facts) in rows {
        facts.insert("fallback".into(), fallback.into());
        let colours = s.colours.min(12) as f64 / 12.0;
        let cover = 1.0 - s.bg;
        let mut parts = Facts::new();
        let score = if fallback {
            parts.insert("colours".into(), float(round(colours, 3)));
            parts.insert("coverage".into(), float(round(cover, 3)));
            0.5 * colours + 0.5 * cover
        } else {
            let detail = match title {
                Some(t) if t.detail != 0.0 => (s.detail / t.detail).min(1.0),
                _ => 1.0,
            };
            let motion = num(&facts, "moves").unwrap_or(0.0);
            parts.insert("colours".into(), float(round(colours, 3)));
            parts.insert("detail".into(), float(round(detail, 3)));
            parts.insert("motion".into(), float(round(motion, 3)));
            parts.insert("coverage".into(), float(round(cover, 3)));
            0.35 * colours + 0.35 * detail + 0.2 * motion + 0.1 * cover
        };
        let reasons = judge(&facts, "snap", &[]);
        out.push(Candidate {
            line: name.to_string(),
            index: i,
            frame: s.frame,
            score: round(score, 4),
            moving: !fallback,
            parts,
            facts,
            reasons,
        });
    }
    out.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal).then(a.frame.cmp(&b.frame)));
    out
}

/// The gameplay candidates that pass the sample rules (blank, fade, title, still), best first:
/// moving ones, or, when no sample anywhere moves, the still fallback's (a puzzle, a board
/// game). `after` gives each line's first frame that may count (the title's frame on the boot
/// line).
pub fn candidates(
    title: Option<&Sample>,
    cells: &[usize],
    lines: &[(&str, &[Sample])],
    fps: u32,
    after: &BTreeMap<String, u64>,
) -> Vec<Candidate> {
    judged(title, cells, lines, fps, after).into_iter().filter(|c| c.reasons.is_empty()).collect()
}

/// Whether a screen holds still through these samples (the ones within a second of it): no
/// change over STILL, or one over it now and then (BLINKS of them at most), each no more than
/// BLINK. A game waiting for a key often blinks something: 3D Dungeon's health bars swap with a
/// picture of blood every 1.5 s, 5% of the screen, too little and too seldom to move and too
/// much to hold still by STILL alone (2026-12-16).
pub fn steady(around: &[Sample]) -> bool {
    let changes: Vec<f64> = around.iter().map(|n| n.diff).filter(|&d| d > STILL).collect();
    changes.iter().all(|&d| d <= BLINK) && changes.len() as f64 <= BLINKS * around.len() as f64
}

/// The sample with the most detail among `indices`, the first on a tie.
pub fn most_detailed(samples: &[Sample], indices: impl IntoIterator<Item = usize>) -> Option<usize> {
    let mut best: Option<usize> = None;
    for i in indices {
        if best.is_none_or(|b| samples[i].detail > samples[b].detail) {
            best = Some(i);
        }
    }
    best
}

/// The still-run fallback (design section 6): the still, non-blank stretch (diff at most
/// STILL) of a second or more with the most on screen, weighted by how long it holds
/// (capped at 8 s). Returns the index of its most detailed sample, or None.
pub fn still_title(samples: &[Sample], fps: u32, after: u64) -> Option<usize> {
    still_title_for(samples, fps, after, false)
}

/// Like `still_title`, accounting for vector displays.
pub fn still_title_for(samples: &[Sample], fps: u32, after: u64, vector: bool) -> Option<usize> {
    let still = if vector { STILL_VECTOR } else { STILL };
    let (mut best, mut best_score) = (None, 0.0);
    let mut i = 0;
    while i < samples.len() {
        if samples[i].frame <= after || samples[i].blank_title_for(vector) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < samples.len() && samples[j + 1].diff <= still && !samples[j + 1].blank_title_for(vector) {
            j += 1;
        }
        let length = samples[j].frame - samples[i].frame;
        if length >= fps as u64 {
            let k = most_detailed(samples, (i..=j).filter(|&k| !mid_transition(samples, k) && samples[k].diff <= still))
                .or_else(|| most_detailed(samples, (i..=j).filter(|&k| !partial_draw(samples, k))))
                .unwrap_or_else(|| most_detailed(samples, i..=j).expect("a stretch has samples"));
            let score = samples[k].detail * (1.0 - samples[k].bg) * (length as f64 / fps as f64).min(8.0);
            if score > best_score {
                best = Some(k);
                best_score = score;
            }
        }
        i = j + 1;
    }
    best
}

// -- fixtures: a run's samples as text -------------------------------------------------

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Base64 with padding, as base64.b64encode.
pub fn b64encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(B64[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Base64 back to bytes, as base64.b64decode (which skips nothing: a bad character is an error).
pub fn b64decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut n, mut bits) = (0u32, 0);
    for &b in text.trim_end_matches('=').as_bytes() {
        let v = B64.iter().position(|&c| c == b).ok_or_else(|| format!("not base64: {:?}", b as char))? as u32;
        n = n << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    Ok(out)
}

fn squeeze(data: &[u8]) -> String {
    use std::io::Write;
    let mut e = xz2::write::XzEncoder::new(Vec::new(), 6);
    e.write_all(data).expect("xz into memory");
    b64encode(&e.finish().expect("xz into memory"))
}

fn unsqueeze(text: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut out = Vec::new();
    xz2::read::XzDecoder::new(&b64decode(text)?[..]).read_to_end(&mut out).map_err(|e| format!("not xz: {e}"))?;
    Ok(out)
}

/// A measure as json.dumps writes it: an int stays an int, a float is Python's repr.
fn measure(x: f64, ints: bool) -> String {
    if ints {
        format!("{}", x as i64)
    } else {
        float_repr(x)
    }
}

/// Samples as JSON-friendly text, xz-compressed and base64'd: the measures as rows, the
/// signatures as one block. With `ints`, the measures are written as ints
/// (a fixture's probes, whose measures are all 0).
pub fn pack(samples: &[Sample], ints: bool) -> Value {
    let top = samples.iter().filter_map(|s| s.sig.iter().max()).max().copied().unwrap_or(0);
    let width = if top < 1 << 8 {
        1
    } else if top < 1 << 16 {
        2
    } else {
        4
    };
    let mut raw = Vec::new();
    for s in samples {
        for c in &s.sig {
            raw.extend_from_slice(&c.to_be_bytes()[4 - width..]);
        }
    }
    let rows: Vec<String> = samples
        .iter()
        .map(|s| format!("[{},{},{},{},{}]", s.frame, measure(s.bg, ints), measure(s.detail, ints), s.colours, measure(s.diff, ints)))
        .collect();
    let lens: Vec<usize> = samples.iter().map(|s| s.sig.len()).collect();
    let mut out = Facts::new();
    out.insert("cells".into(), lens.first().copied().unwrap_or(0).into());
    out.insert("width".into(), width.into());
    if lens.iter().collect::<BTreeSet<_>>().len() > 1 {
        out.insert("lens".into(), lens.iter().map(|&n| Value::from(n)).collect());
    }
    out.insert("measures".into(), squeeze(format!("[{}]", rows.join(",")).as_bytes()).into());
    out.insert("sigs".into(), squeeze(&raw).into());
    Value::Object(out)
}

/// Samples back from `pack`.
pub fn unpack(data: &Value) -> Result<Vec<Sample>, String> {
    let width = data["width"].as_u64().ok_or("packed samples without a width")? as usize;
    let n = data["cells"].as_u64().unwrap_or(0) as usize;
    let rows: Value = serde_json::from_slice(&unsqueeze(data["measures"].as_str().ok_or("no measures")?)?).map_err(|e| e.to_string())?;
    let rows = rows.as_array().ok_or("measures aren't rows")?;
    let raw = unsqueeze(data["sigs"].as_str().ok_or("no signatures")?)?;
    let lens: Vec<usize> = match data.get("lens").and_then(Value::as_array).filter(|l| !l.is_empty()) {
        Some(l) => l.iter().map(|v| v.as_u64().unwrap_or(0) as usize).collect(),
        None => vec![n; rows.len()],
    };
    let mut out = Vec::with_capacity(rows.len());
    let mut at = 0;
    for (row, m) in rows.iter().zip(lens) {
        let f = |k: usize| row.get(k).and_then(Value::as_f64).ok_or_else(|| format!("a bad row: {row}"));
        let chunk = raw.get(at..at + m * width).ok_or("signatures shorter than their rows")?;
        at += m * width;
        let sig = chunk.chunks(width).map(|c| c.iter().fold(0u32, |n, &b| n << 8 | b as u32)).collect();
        out.push(Sample { frame: f(0)? as u64, bg: f(1)?, detail: f(2)?, colours: f(3)? as usize, diff: f(4)?, sig });
    }
    Ok(out)
}

#[cfg(test)]
mod tests;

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
pub const MOVE_HIGH: f64 = 0.5;
/// A candidate differs from the title in this share of the signature or more.
pub const APART: f64 = 0.30;
/// A still sample's diff (the still fallbacks).
pub const STILL: f64 = 0.03;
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

    /// Blank as a title is: BLANK_TITLE_SPARSE of it one colour, or BLANK_TITLE with fewer than
    /// SPARSE_TITLE colours, so sparse multicolour logos on black stay eligible.
    pub fn blank_title(&self) -> bool {
        self.bg >= BLANK_TITLE_SPARSE || (self.bg >= BLANK_TITLE && self.colours < SPARSE_TITLE)
    }
}

/// Whether a screen is blank: `limit` or more of it is its most common colour, and it shows
/// fewer than SPARSE colours. A screen of many colours on a little of it is sparse, not blank:
/// DOS Defender's ship and stars on dark grey are 99.7% one colour and 5 to 13 colours, a DOS
/// prompt or a black screen 1 to 2 (2026-12-16).
pub fn empty(bg: f64, colours: usize, limit: f64) -> bool {
    bg >= limit && colours < SPARSE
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
    let cut = |s: &Sample| s.blank() || s.diff > MOVE_HIGH || end.is_some_and(|e| s.frame >= e);
    let span = (LOGO_HOLD * fps as f64).round_ties_even() as i64;
    let frame = |n: usize| samples[n].frame as i64;
    let mut j = i;
    while j + 1 < samples.len() && frame(j + 1) - frame(i) <= span && !cut(&samples[j + 1]) {
        j += 1;
    }
    let left = span - (frame(j) - frame(i));
    let mut k = i;
    while k > 0 && frame(i) - frame(k - 1) <= left && !cut(&samples[k]) && !samples[k - 1].blank() {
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
    if (cells.len() as f64) >= LOGO_MIN * title.len() as f64 {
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
    // Play on a tiled board reads as glyphs: a frame of play is text only when it has words to
    // read, LETTERS of its cells in LINES rows or more.
    if let ("snap", true, Some(letters)) = (kind, truthy(facts.field("answers")), num(facts, "letters")) {
        if letters < LETTERS * num(facts, "filled").unwrap_or(0.0) || num(facts, "lines").unwrap_or(0.0) < LINES {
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
/// [(signature, name)], as read from screens/<system>.tsv.
pub fn known_screen<'a, F: Fields + ?Sized>(facts: &F, screens: &'a [(String, String)]) -> Option<&'a str> {
    let sig = facts.field("screen").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    screens.iter().find(|(known, _)| crate::pixels::screens_apart(sig, known) <= SCREEN_CELLS).map(|(_, name)| name.as_str())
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
    if kind == "title" {
        if bg >= BLANK_TITLE_SPARSE || (bg >= BLANK_TITLE && num(facts, "colours").unwrap_or(0.0) < SPARSE_TITLE as f64) {
            out.push("blank");
        }
    } else {
        let sparse = truthy(facts.field("sparse"));
        if bg >= BLANK_SNAP && num(facts, "colours").unwrap_or(0.0) < SPARSE as f64 && !sparse {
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
            let partial = partial_draw(samples, i);
            facts.insert("fade".into(), (around.iter().any(Sample::blank) || mid_transition(samples, i)).into());
            if partial {
                facts.insert("partial".into(), true.into());
            }
            facts.insert("moves".into(), float(round(around.iter().filter(|n| moves(n)).count() as f64 / around.len() as f64, 4)));
            facts.insert("steady".into(), steady(&around[1..]).into());
            if !later.is_empty() {
                facts.insert("goes_on".into(), float(round(later.iter().filter(|n| moves(n)).count() as f64 / later.len() as f64, 4)));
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
    let (mut best, mut best_score) = (None, 0.0);
    let mut i = 0;
    while i < samples.len() {
        if samples[i].frame <= after || samples[i].blank_title() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < samples.len() && samples[j + 1].diff <= STILL && !samples[j + 1].blank_title() {
            j += 1;
        }
        let length = samples[j].frame - samples[i].frame;
        if length >= fps as u64 {
            let k = most_detailed(samples, (i..=j).filter(|&k| !mid_transition(samples, k) && samples[k].diff <= STILL))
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
mod tests {
    use super::*;

    const FPS: u32 = 60;

    fn sample(frame: u64, sig: Vec<u32>, diff: f64) -> Sample {
        Sample { frame, bg: 0.5, detail: 0.3, colours: 8, diff, sig }
    }

    #[test]
    fn test_counts_only_what_shows() {
        let mut a = vec![0u32; 90];
        a.extend([1; 10]);
        let mut b = vec![0u32; 90];
        b.extend([1; 7]);
        b.extend([2; 3]);
        assert!((differ(&a, &b) - 0.03).abs() < 1e-9);
        assert!((apart(&a, &b) - 0.3).abs() < 1e-9);
        assert_eq!(apart(&[0; 4], &[0; 4]), 0.0);
        assert_eq!(apart(&a, &[1]), 1.0);
    }

    #[test]
    fn apart_ties_to_the_colour_seen_first() {
        // 1 and 2 show as often; 1 first, so it is the sky and only the cells off it count.
        let (a, b) = ([1, 1, 2, 2], [2, 1, 2, 1]);
        assert_eq!(apart(&a, &b), 2.0 / 3.0);
    }

    #[test]
    fn test_logo_is_the_fixed_part_less_the_background() {
        let samples: Vec<Sample> = (6..600)
            .step_by(6)
            .map(|f| {
                let mut sig = vec![3; 10];
                sig.extend([4; 10]);
                sig.extend((0..20).map(|k| (f as u32 / 6 + k) % 5 + 5));
                sig.extend([0; 60]);
                sample(f, sig, 0.05)
            })
            .collect();
        assert_eq!(logo(&samples, 20, FPS, None, None), (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn test_a_frame_round_the_screen_isnt_the_logo() {
        let (w, h) = (16usize, 12usize);
        let frame: BTreeSet<usize> = (0..w * h).filter(|n| [0, h - 1].contains(&(n / w)) || [0, w - 1].contains(&(n % w))).collect();
        let logo_cells: BTreeSet<usize> = [4, 5].iter().flat_map(|r| (5..10).map(move |c| r * w + c)).collect();
        let title = |colour: u32| -> Vec<u32> {
            (0..w * h)
                .map(|n| {
                    if frame.contains(&n) {
                        2
                    } else if logo_cells.contains(&n) {
                        colour
                    } else {
                        0
                    }
                })
                .collect()
        };
        let both: Vec<usize> = frame.union(&logo_cells).copied().collect();
        assert_eq!(frame_lines(&both, w, h), frame);
        let held: Vec<Sample> = (6..600).step_by(6).map(|f| sample(f, title(3), 0.05)).collect();
        assert_eq!(logo(&held, 20, FPS, Some(w), None), logo_cells.iter().copied().collect::<Vec<_>>());
        assert_eq!(logo(&held, 20, FPS, None, None), both);
        let cycling: Vec<Sample> = (6..600).step_by(6).map(|f| sample(f, title(3 + (f as u32 / 6) % 4), 0.05)).collect();
        assert_eq!(logo(&cycling, 20, FPS, Some(w), None), Vec::<usize>::new());
        assert_eq!(logo(&cycling, 20, FPS, None, None), frame.iter().copied().collect::<Vec<_>>());
    }

    #[test]
    fn test_rules() {
        let title = sample(60, cells(&[(1, 40), (9, 60)]), 0.0);
        let moving = |frames: std::ops::Range<u64>, head: u32| -> Vec<Sample> {
            let sig = |f: u64| [vec![head; 40], (0..60).map(|k| ((f / 6 + k) % 7) as u32).collect()].concat();
            frames.step_by(6).map(|f| sample(f, sig(f), 0.1)).collect()
        };
        let fade = (1206..1261).step_by(6).map(|f| Sample { bg: 1.0, colours: 1, ..sample(f, vec![0; 100], 0.5) }).collect();
        // Play, a fade, play again, then the title's logo back over moving play.
        let played = [moving(600..1201, 5), fade, moving(1266..1801, 5), moving(1806..2401, 1)].concat();
        let logo: Vec<usize> = (0..40).collect();
        let ranked =
            |after: &[(String, u64)]| candidates(Some(&title), &logo, &[("played", &played)], FPS, &after.iter().cloned().collect());
        let all = ranked(&[]);
        let frames: BTreeSet<u64> = all.iter().map(|c| c.frame).collect();
        assert!(frames.contains(&600));
        assert!(frames.iter().all(|f| (600..=1140).contains(f) || (1326..=1800).contains(f)), "{frames:?}");
        assert!(all.iter().all(|c| c.moving));
        let later = ranked(&[("played".into(), 1500)]);
        assert!(!later.is_empty() && later.iter().all(|c| c.frame > 1500));
    }

    #[test]
    fn test_a_blink_now_and_then_holds_still() {
        // A dungeon view's health bars blink, 5% of the screen every 1.5 s: steady. A screen
        // changing that much every other sample, or once by a cut, isn't.
        let holds = |diffs: &[f64]| steady(&diffs.iter().enumerate().map(|(k, d)| sample(6 * k as u64, vec![0], *d)).collect::<Vec<_>>());
        let once = |d: f64| [vec![0.0; 6], vec![d], vec![0.0; 9]].concat();
        assert!(holds(&once(0.048)));
        assert!(holds(&[0.0; 16]));
        assert!(!holds(&[0.0, 0.048].repeat(8)));
        assert!(!holds(&once(0.4)));
    }

    #[test]
    fn test_still_title_takes_the_longest_detailed_screen() {
        let at = |f: u64, c: u32, detail: f64, diff: f64| Sample { detail, ..sample(f, vec![c; 10], diff) };
        let mut samples: Vec<Sample> = (6..300).step_by(6).map(|f| at(f, 1, 0.1, 0.0)).collect();
        samples.extend((300..900).step_by(6).map(|f| at(f, 2, 0.4, if f == 300 { 0.2 } else { 0.0 })));
        assert!(samples[still_title(&samples, FPS, 0).unwrap()].frame >= 300);
    }

    #[test]
    fn test_reasons_are_one_fixed_list() {
        assert_eq!(REASONS, ["blank", "fade", "title", "still", "duplicate", "unstable", "boot", "text", "story", "wrong", "other"]);
    }

    fn cells(parts: &[(u32, usize)]) -> Vec<u32> {
        parts.iter().flat_map(|&(c, n)| std::iter::repeat_n(c, n)).collect()
    }

    #[test]
    fn near_takes_the_samples_either_side() {
        let samples: Vec<Sample> = (6..120).step_by(6).map(|f| sample(f, vec![0], 0.0)).collect();
        let got: Vec<u64> = near(&samples, 5, 12).iter().map(|s| s.frame).collect();
        assert_eq!(got, vec![24, 30, 36, 42, 48]);
        assert_eq!(near(&samples, 0, 12).len(), 3);
    }

    #[test]
    fn a_title_in_other_colours_is_the_title() {
        let title = [0, 0, 1, 2, 2, 0, 3, 0];
        let cycled = [0, 0, 2, 3, 3, 0, 1, 0]; // its letters' colours moved round
        assert!(apart(&cycled, &title) >= APART);
        assert_eq!(title_apart(&cycled, &title), 0.0);
        // Darkening merges background and shadow while keeping distinct foreground colours.
        let bright = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4];
        let darkened = [5, 5, 5, 5, 5, 5, 5, 5, 6, 6, 7, 7];
        assert!(apart(&darkened, &bright) >= APART);
        assert!(apart(&recoloured(&darkened, &bright), &bright) >= APART);
        assert_eq!(title_apart(&darkened, &bright), 0.0);
        // A collapse to fewer than 3 distinct colours is ignored by faded().
        let flat = [9; 12];
        assert_eq!(faded(&bright, &flat), None);
        let play = [1, 1, 0, 0, 2, 2, 3, 3];
        assert!(title_apart(&play, &title) >= APART);
    }

    #[test]
    fn title_apart_only_applies_to_boot_lines() {
        let moving = |sig: Vec<u32>| -> Vec<Sample> { (6..120).step_by(6).map(|f| sample(f, sig.clone(), 0.05)).collect() };
        // On boot, a colour-cycled or darkened copy of the title is still rejected as "title".
        let title_boot = sample(6, cells(&[(0, 40), (1, 20), (2, 20), (3, 20)]), 0.0);
        let cycled = moving(cells(&[(0, 40), (2, 20), (3, 20), (1, 20)]));
        let darkened = moving(cells(&[(5, 60), (6, 20), (7, 20)]));
        for samples in [&cycled, &darkened] {
            let res = judged(Some(&title_boot), &[], &[("boot", samples)], FPS, &BTreeMap::new());
            let at = res.iter().find(|c| c.frame == 60).expect("a candidate");
            assert!(at.reasons.contains(&"title"), "{:?}", at.reasons);
        }
        // On walk, a border changing colour over a distinct playfield stays apart == 1.0.
        let title_walk = sample(6, cells(&[(0, 50), (2, 40), (3, 10)]), 0.0);
        let play_walk = moving(cells(&[(0, 50), (1, 40), (4, 10)]));
        let res = judged(Some(&title_walk), &[], &[("walk", &play_walk)], FPS, &BTreeMap::new());
        let at = res.iter().find(|c| c.frame == 60).expect("a candidate");
        assert_eq!(at.facts["apart"], 1.0);
        assert!(!at.reasons.contains(&"title"), "{:?}", at.reasons);
    }

    #[test]
    fn recoloured_assigns_dense_ids_to_extra_colours() {
        let old = [0, 0, 1, 1];
        let new = [2, 3, 4, 5];
        let mapped = recoloured(&new, &old);
        assert!(mapped.iter().all(|&c| c <= 4), "{mapped:?}");
        let d = title_apart(&new, &old);
        assert!(d.is_finite() && (0.0..=1.0).contains(&d), "{d}");
    }

    #[test]
    fn shifted_logo_catches_scrolling_title() {
        let (w, h) = (16usize, 12usize);
        let mut title = vec![0u32; w * h];
        let mut cells = Vec::new();
        for y in 2..6 {
            for x in 4..12 {
                let c = 1 + ((x + y) % 3) as u32;
                title[y * w + x] = c;
                cells.push(y * w + x);
            }
        }
        let mut scrolled = vec![0u32; w * h];
        for y in 2..6 {
            for x in 4..12 {
                if x >= 6 {
                    scrolled[y * w + x - 6] = title[y * w + x];
                }
            }
        }
        assert!(logo_share(&scrolled, &title, &cells).unwrap() < LOGO);
        assert_eq!(shifted_logo_share(&scrolled, &title, &cells, w), Some(1.0));
        let play = vec![4u32; w * h];
        assert_eq!(shifted_logo_share(&play, &title, &cells, w), Some(0.0));
    }

    #[test]
    fn logo_shares() {
        let title = [1, 2, 3, 4];
        assert!(shows_logo(&[1, 2, 3, 0], &title, &[0, 1, 2, 3]));
        assert!(!shows_logo(&[1, 2, 0, 0], &title, &[0, 1, 2, 3]));
        assert_eq!(logo_share(&[1, 2, 0, 0], &title, &[0, 1, 2, 3]), Some(0.5));
        assert_eq!(logo_share(&[1], &title, &[0]), None);
    }

    // -- judge -------------------------------------------------

    fn facts(base: Value, more: Value) -> Facts {
        let mut f = base.as_object().expect("an object").clone();
        f.extend(more.as_object().expect("an object").clone());
        f
    }

    fn snap(more: Value) -> Vec<&'static str> {
        let base = serde_json::json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.05, "fade": false, "moves": 0.8,
                                     "steady": false, "fallback": false, "apart": 0.6, "logo": 0.1});
        judge(&facts(base, more), "snap", &[])
    }

    fn title(more: Value) -> Vec<&'static str> {
        judge(&facts(serde_json::json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.0}), more), "title", &[])
    }

    #[test]
    fn each_rule() {
        use serde_json::json;
        assert!(snap(json!({})).is_empty());
        assert!(snap(json!({"answers": true, "repeats": true, "glyphs": 20, "filled": 200})).is_empty());
        assert_eq!(snap(json!({"bg": 0.96, "colours": 2})), ["blank"]);
        assert_eq!(snap(json!({"fade": true})), ["fade"]);
        assert_eq!(snap(json!({"apart": 0.2})), ["title"]);
        assert_eq!(snap(json!({"logo": 0.8})), ["title"]);
        assert_eq!(snap(json!({"moves": 0.3})), ["still"]);
        assert_eq!(snap(json!({"repeats": false})), ["unstable"]);
        assert_eq!(snap(json!({"glyphs": 60, "filled": 80})), ["text"]);
        // A board of tiles reads as glyphs; words are what makes a page, once the pad is answered.
        assert!(snap(json!({"answers": true, "glyphs": 60, "filled": 80, "letters": 10, "lines": 5})).is_empty());
        assert!(snap(json!({"answers": true, "glyphs": 60, "filled": 80, "letters": 40, "lines": 3})).is_empty());
        assert_eq!(snap(json!({"answers": true, "glyphs": 60, "filled": 80, "letters": 40, "lines": 4})), ["text"]);
        assert_eq!(snap(json!({"glyphs": 60, "filled": 80, "letters": 10, "lines": 5})), ["text"]);
        assert_eq!(snap(json!({"answers": false})), ["story"]);
        let sig = "123".repeat(192);
        let f = facts(json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.05, "moves": 0.8, "apart": 0.6}), json!({"screen": sig}));
        assert_eq!(judge(&f, "snap", &[(sig, "READY".into())]), ["boot"]);
        // A sparse screen of many colours passes BLANK_TITLE until BLANK_TITLE_SPARSE.
        let sparse = Sample { frame: 6, bg: 0.98, detail: 0.01, colours: 13, diff: 0.0, sig: vec![0; 4] };
        assert!(!sparse.blank() && !sparse.blank_title());
        let bare = Sample { frame: 6, bg: 0.992, detail: 0.01, colours: 13, diff: 0.0, sig: vec![0; 4] };
        assert!(bare.blank_title());
        assert!(snap(json!({"bg": 0.9975, "colours": SPARSE})).is_empty());
        assert_eq!(snap(json!({"bg": 0.9975, "colours": SPARSE - 1})), ["blank"]);
        assert!(title(json!({"bg": 0.98, "colours": 13})).is_empty());
        assert_eq!(title(json!({"bg": 0.98, "colours": SPARSE_TITLE - 1})), ["blank"]);
        // Play that stops moving after it; the still fallback; a board of words a poke moved.
        assert_eq!(snap(json!({"goes_on": 0.1})), ["still"]);
        assert!(snap(json!({"goes_on": 0.3})).is_empty());
        assert!(snap(json!({"goes_on": 0.0, "steady": true, "fallback": true})).is_empty());
        assert!(snap(json!({"moves": 0.1, "steady": true, "fallback": true})).is_empty());
        assert_eq!(snap(json!({"moves": 0.1, "steady": false, "fallback": true})), ["still"]);
        assert!(snap(json!({"glyphs": 191, "filled": 208, "plays": true})).is_empty());
        assert_eq!(title(json!({"glyphs": 191, "filled": 208, "plays": true, "alone": false})), ["text"]);
        assert!(snap(json!({"glyphs": 11, "filled": 11})).is_empty());
    }

    #[test]
    fn titles() {
        use serde_json::json;
        assert!(title(json!({})).is_empty());
        assert_eq!(title(json!({"bg": 0.992})), ["blank"]);
        assert_eq!(title(json!({"bg": 0.98, "colours": 3})), ["blank"]);
        // A page of text is a title when it is the only one (Libbet's), or when Start left it
        // and it is drawn in tiles (Ninja Gaiden's), else not (Hatris's copyright page).
        assert!(title(json!({"glyphs": 146, "filled": 146, "alone": true})).is_empty());
        assert_eq!(title(json!({"glyphs": 146, "filled": 146, "alone": false})), ["text"]);
        assert_eq!(snap(json!({"glyphs": 153, "filled": 241})), ["text"]);
        assert_eq!(title(json!({"glyphs": 153, "filled": 241, "alone": false})), ["text"]);
        assert!(title(json!({"glyphs": 153, "filled": 241, "alone": false, "start": true})).is_empty());
        assert_eq!(title(json!({"glyphs": 131, "filled": 134, "alone": false, "start": true})), ["text"]);
    }

    #[test]
    fn a_crack_intro_is_a_wrong_title() {
        use serde_json::json;
        assert_eq!(intro_words("BERT PROUDLY PRESENTS\nZONE 7\nGREETINGS TO ALL PIRATES! greetings"), ["PRESENTS", "GREETINGS"]);
        assert!(intro_words("CRACK DOWN\nPRESENTLY").is_empty());
        for (words, bars, wrong) in [
            (json!(["CRACKED"]), 0, true),
            (json!(["TRAINER"]), 0, true),
            (json!(["PRESENTS"]), 8, true),
            (json!(["GREETINGS"]), 5, true),
            (json!(["PRESENTS"]), 2, false),
            (json!(["PRESENTS"]), 0, false),
            (json!(["GREETS"]), 1, false),
            (json!([]), 8, false),
        ] {
            let got = title(json!({"words": words, "bars": bars, "alone": true}));
            assert_eq!(got, if wrong { vec!["wrong"] } else { vec![] }, "{words} {bars}");
        }
        assert!(snap(json!({"words": ["GREETINGS"], "bars": 8})).is_empty());
    }

    #[test]
    fn play_that_stops_moving_after_it() {
        let samples: Vec<Sample> = (6..600)
            .step_by(6)
            .map(|f| Sample {
                frame: f,
                bg: 0.5,
                detail: 0.3,
                colours: 8,
                diff: if f <= 300 { 0.05 } else { 0.0 },
                sig: vec![(f % 7) as u32; 4],
            })
            .collect();
        let got = judged(None, &[], &[("walk", &samples)], 60, &BTreeMap::new());
        let at = |f: u64| got.iter().find(|c| c.frame == f).expect("a candidate").facts.clone();
        assert_eq!(at(240)["goes_on"], 1.0);
        assert_eq!(at(300)["goes_on"], 0.0);
        assert!(!at(594).contains_key("goes_on"));
    }

    // -- judge over a report's saved facts (verdicts) ---------------------------------------

    /// A gameplay take every rule passes.
    fn snap_value() -> Value {
        serde_json::json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.05, "fade": false, "moves": 0.8,
               "steady": false, "fallback": false, "apart": 0.6, "logo": 0.1})
    }

    fn with(base: Value, more: Value) -> Value {
        let mut b = base;
        for (k, v) in more.as_object().unwrap() {
            b[k] = v.clone();
        }
        b
    }

    #[test]
    fn judges_from_the_facts() {
        use serde_json::json;
        let snap = snap_value;
        assert!(judge(&snap(), "snap", &[]).is_empty());
        assert_eq!(judge(&with(snap(), json!({"bg": 0.96, "colours": 2})), "snap", &[]), ["blank"]);
        assert!(judge(&with(snap(), json!({"bg": 0.997, "colours": 9})), "snap", &[]).is_empty());
        assert_eq!(judge(&with(snap(), json!({"fade": true})), "snap", &[]), ["fade"]);
        assert_eq!(judge(&with(snap(), json!({"apart": 0.1})), "snap", &[]), ["title"]);
        assert_eq!(judge(&with(snap(), json!({"logo": 0.8})), "snap", &[]), ["title"]);
        assert_eq!(judge(&with(snap(), json!({"moves": 0.2})), "snap", &[]), ["still"]);
        assert_eq!(judge(&with(snap(), json!({"goes_on": 0.1})), "snap", &[]), ["still"]);
        assert!(judge(&with(snap(), json!({"fallback": true, "steady": true, "moves": 0.0})), "snap", &[]).is_empty());
        assert_eq!(judge(&with(snap(), json!({"repeats": false})), "snap", &[]), ["unstable"]);
        assert!(judge(&with(snap(), json!({"repeats": null})), "snap", &[]).is_empty());
        assert_eq!(judge(&with(snap(), json!({"machine": "READY."})), "snap", &[]), ["boot"]);
        assert_eq!(judge(&with(snap(), json!({"glyphs": 50, "filled": 60})), "snap", &[]), ["text"]);
        assert!(judge(&with(snap(), json!({"glyphs": 50, "filled": 60, "plays": true})), "snap", &[]).is_empty());
        assert_eq!(judge(&with(snap(), json!({"answers": false})), "snap", &[]), ["story"]);
        let title = json!({"bg": 0.5, "detail": 0.3, "colours": 8, "diff": 0.0});
        assert!(judge(&title, "title", &[]).is_empty());
        assert_eq!(judge(&with(title.clone(), json!({"bg": 0.992})), "title", &[]), ["blank"]);
        assert_eq!(judge(&with(title.clone(), json!({"bg": 0.98, "colours": 3})), "title", &[]), ["blank"]);
        assert_eq!(judge(&with(title.clone(), json!({"glyphs": 50, "filled": 60})), "title", &[]), ["text"]);
        assert!(judge(&with(title.clone(), json!({"glyphs": 50, "filled": 60, "alone": true})), "title", &[]).is_empty());
        assert!(judge(&with(title.clone(), json!({"glyphs": 70, "filled": 100, "start": true})), "title", &[]).is_empty());
        assert_eq!(judge(&with(title.clone(), json!({"words": ["PRESENTS"], "bars": 6})), "title", &[]), ["wrong"]);
    }

    #[test]
    fn known_screens() {
        use crate::pixels::screens_apart;
        use serde_json::json;
        let a = "1".repeat(3 * 192);
        let mut b = a.clone();
        b.replace_range(0..15, &"2".repeat(15)); // five cells
        let screens = vec![(a.clone(), "READY prompt".to_string())];
        assert_eq!(screens_apart(&a, &b), 5);
        assert_eq!(screens_apart(&a, "12"), 192);
        assert_eq!(known_screen(&json!({"screen": a}), &screens), Some("READY prompt"));
        assert_eq!(known_screen(&json!({"screen": b}), &screens), None);
        assert_eq!(known_screen(&json!({"screen": ""}), &screens), None);
        assert_eq!(judge(&with(snap_value(), json!({"screen": a})), "snap", &screens), ["boot"]);
    }

    #[test]
    fn partial_draw_and_mid_transition_detect_incomplete_frames() {
        let mk = |frame: u64, sig: Vec<u32>, diff: f64| Sample { frame, bg: 0.5, detail: 0.2, colours: 4, diff, sig };
        let mut half = vec![0u32; 100];
        let mut full = vec![0u32; 100];
        half[..20].fill(1);
        full[..20].fill(1);
        full[20..45].fill(2);
        let samples = vec![mk(6, half, 0.2), mk(12, full.clone(), 0.25), mk(18, full.clone(), 0.0), mk(24, full, 0.0)];
        assert!(partial_draw(&samples, 0));
        assert!(mid_transition(&samples, 0));
        assert!(!partial_draw(&samples, 2));
        assert!(!mid_transition(&samples, 2));

        // Scrolling content (drawn cells shift rather than growing in place) is not partial_draw.
        let mut s1 = vec![0u32; 100];
        let mut s2 = vec![0u32; 100];
        s1[..20].fill(1);
        s2[30..70].fill(1);
        let scroll = vec![mk(6, s1, 0.4), mk(12, s2, 0.4)];
        assert!(!partial_draw(&scroll, 0));

        // Cut/wipe boundary with diff > MOVE_HIGH flags both sides of the cut.
        let cut = vec![mk(6, vec![1; 100], 0.0), mk(12, vec![2; 100], 0.8), mk(18, vec![2; 100], 0.0)];
        assert!(mid_transition(&cut, 0));
        assert!(mid_transition(&cut, 1));
        assert!(!mid_transition(&cut, 2));
    }

    #[test]
    fn blank_title_allows_sparse_multicolour_and_noise_is_wrong() {
        use serde_json::json;
        let mk = |bg: f64, colours: usize| Sample { frame: 6, bg, detail: 0.05, colours, diff: 0.0, sig: vec![0; 10] };
        assert!(!mk(0.976, 16).blank_title());
        assert!(!mk(0.978, 4).blank_title());
        assert!(mk(0.976, 3).blank_title());
        assert!(mk(0.992, 16).blank_title());
        let title = json!({"bg": 0.976, "detail": 0.03, "colours": 16, "diff": 0.0});
        assert!(judge(&title, "title", &[]).is_empty());
        assert!(judge(&with(title.clone(), json!({"colours": 4})), "title", &[]).is_empty());
        assert_eq!(judge(&with(title.clone(), json!({"colours": 3})), "title", &[]), ["blank"]);
        assert_eq!(judge(&with(title.clone(), json!({"bg": 0.992})), "title", &[]), ["blank"]);
        assert_eq!(judge(&with(snap_value(), json!({"noise": true})), "snap", &[]), ["wrong"]);
        assert_eq!(judge(&with(title.clone(), json!({"utility": true})), "title", &[]), ["wrong"]);
        assert_eq!(judge(&with(snap_value(), json!({"utility": true})), "snap", &[]), ["wrong"]);
        assert_eq!(judge(&with(title, json!({"title_prompt": true})), "title", &[]), ["wrong"]);
        assert!(judge(&with(snap_value(), json!({"title_prompt": true})), "snap", &[]).is_empty());
    }
}

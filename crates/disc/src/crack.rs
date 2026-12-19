//! Crack intros on the C64, told by the machine's memory (Waybill 956a109d).
//!
//! About one kept title in six was a crackers' intro, the screen a cracked dump opens on. Most
//! intros draw their own letters, in two rows, in sprites or over raster bars, and the walk's
//! reader (walk::c64_text) reads none of that. But the text they show is in memory as plain
//! letters, scroller and all: CRACKED BY, GREETINGS TO, and the names of other crews. `said`
//! finds those words anywhere in memory, whatever charset draws them.
//!
//! The words stay in memory after the intro has gone, under the game's own title too. So what
//! counts is when they came: `Heard` keeps which of them were there on each screen of the walk,
//! and the screen they came with is the intro, while a title after it was reached past another
//! picture that had them (`came`). Where that can't tell, `shown` looks for the text itself on
//! the picture: a row of cells whose shapes repeat as the letters of the words' own text do,
//! which needs no font.

use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use serde_json::{Map, Value};

use crate::takes::{differ, num, truthy, Fields, Sample};

/// The words, and what each counts for: 2 for a cracker's own words and a crew's name, 1 for a
/// word or a name a game may say too. INTRO takes more than any one of them.
pub const WORDS: [(&str, u32); 59] = [
    ("CRACKED", 2),
    ("CRACKING", 2),
    ("CRACKRIGHT", 2),
    ("CRACKERS", 1),
    ("CRACKER", 1),
    ("TRAINED", 2),
    ("TRAINER", 2),
    ("BROKEN BY", 2),
    ("INTRO BY", 2),
    ("GREETINGS", 2),
    ("GREETZ", 2),
    ("GREETS", 2),
    ("PROUDLY PRESENTS", 1),
    ("SUPPLIED BY", 1),
    ("IMPORTED BY", 1),
    ("RELEASED BY", 1),
    ("CALL OUR", 1),
    ("SWAPPING", 1),
    ("LAMERS", 1),
    ("DUDES", 1),
    ("UNLIMITED LIVES", 1),
    ("UNLIMITED ENERGY", 1),
    ("UNLIMITED TIME", 1),
    ("INFINITE LIVES", 1),
    ("INFINITE ENERGY", 1),
    ("INFINITE TIME", 1),
    ("ENDLESS LIVES", 1),
    ("ENDLESS ENERGY", 1),
    ("ENDLESS TIME", 1),
    ("LEVEL SKIP", 1),
    ("1001 CREW", 1),
    ("AVANTGARDE", 1),
    ("BEASTIE BOYS", 2),
    ("CHROMANCE", 2),
    ("DISCOVERY", 1),
    ("DOMINATORS", 2),
    ("DYNAMIC DUO", 2),
    ("DYTEC", 2),
    ("EAGLE SOFT", 2),
    ("EAGLESOFT", 2),
    ("F4CG", 2),
    ("FAIRLIGHT", 2),
    ("GENESIS PROJECT", 2),
    ("HITMEN", 1),
    ("HOTLINE", 1),
    ("IKARI", 2),
    ("ILLUSION", 1),
    ("LAXITY", 2),
    ("LEGEND", 1),
    ("MOTIV 8", 2),
    ("MOTIV8", 2),
    ("ONSLAUGHT", 2),
    ("PAPILLONS", 2),
    ("SCG", 1),
    ("TALENT", 1),
    ("TRANSCOM", 2),
    ("TRIAD", 2),
    ("TRIANGLE", 1),
    ("TRSI", 2),
];

/// Frames between two looks at memory for the words (half a second).
pub const LISTEN: u64 = 30;
/// The fewest cells in a row read as a piece of the words' text (shown).
const LEAST: usize = 11;
/// The cells of a row compared at once.
const ROW: usize = 20;
/// Different letters a row must hold to be read, so a row of tiles isn't, and how many cells
/// must repeat one met before: a row of shapes all different fits any text without repeats.
const LETTERS: usize = 7;
const REPEATS: usize = 4;

/// A byte of memory as the letter it would draw, in PETSCII or as a screen code, reversed or
/// not: one table does for both, as the codes of one's letters are no character in the other.
/// 0 where it is neither a letter, a digit nor a mark.
const fn letter(b: u8) -> u8 {
    match b & 0x7F {
        c @ 1..=26 => c + 64,
        c @ 0x41..=0x5A => c,
        c @ 0x61..=0x7A => c - 32,
        c @ 0x20..=0x3F => c,
        _ => 0,
    }
}

static LETTER: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut b = 0;
    while b < 256 {
        t[b] = letter(b as u8);
        b += 1;
    }
    t
};

/// Memory as the letters it would draw.
fn text(ram: &[u8]) -> Vec<u8> {
    ram.iter().map(|&b| LETTER[b as usize]).collect()
}

/// Whether `word` stands at `i`, a word by itself.
fn stands(t: &[u8], i: usize, word: &str) -> bool {
    let w = word.as_bytes();
    let free = |c: Option<&u8>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
    t[i..].starts_with(w) && free(t.get(i + w.len())) && (i == 0 || free(t.get(i - 1)))
}

/// The WORDS memory holds, a bit each in their order.
pub fn said(ram: &[u8]) -> u64 {
    let t = text(ram);
    heard_in(&t)
}

fn heard_in(t: &[u8]) -> u64 {
    (0..t.len()).filter_map(|i| word_at(t, i)).fold(0, |out, k| out | 1 << k)
}

/// Which of the WORDS stands at `i`.
fn word_at(t: &[u8], i: usize) -> Option<usize> {
    // The words by their first letter.
    static FIRST: std::sync::LazyLock<[Vec<usize>; 128]> = std::sync::LazyLock::new(|| {
        let mut out: [Vec<usize>; 128] = std::array::from_fn(|_| Vec::new());
        for (k, (w, _)) in WORDS.iter().enumerate() {
            out[w.as_bytes()[0] as usize].push(k);
        }
        out
    });
    FIRST[t[i] as usize].iter().copied().find(|&k| stands(t, i, WORDS[k].0))
}

/// What a set of words counts for.
pub fn weight(words: u64) -> u32 {
    WORDS.iter().enumerate().filter(|(k, _)| words >> k & 1 == 1).map(|(_, w)| w.1).sum()
}

/// A set's words by name.
pub fn names(words: u64) -> Vec<&'static str> {
    WORDS.iter().enumerate().filter(|(k, _)| words >> k & 1 == 1).map(|(_, w)| w.0).collect()
}

/// A look at memory along a line.
#[derive(Clone, Debug)]
pub struct Look {
    pub frame: u64,
    /// The words it held (said).
    pub words: u64,
    /// One byte in PART of it, to tell what was written over (emptied).
    part: Rc<[u8]>,
}

/// One byte in this many is kept of a look at memory.
const PART: usize = 16;

impl Look {
    pub fn at(frame: u64, ram: &[u8]) -> Look {
        Look { frame, words: said(ram), part: ram.iter().step_by(PART).copied().collect() }
    }

    /// The share of memory that differs between two looks.
    fn apart(&self, other: &Look) -> f64 {
        let n = self.part.iter().zip(other.part.iter()).filter(|(a, b)| a != b).count();
        n as f64 / self.part.len().max(1) as f64
    }
}

/// The looks along a line, in order.
pub type Heard = Vec<Look>;

/// How the words memory holds on a screen came there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Came {
    /// The words there now.
    pub words: u64,
    /// Frames since most of them (by weight) first were.
    pub since: u64,
    /// Looks since then at another picture that stood: an intro shown before this screen.
    pub other: usize,
}

/// A picture stands when it changes less than this from one look to the next (a scroller, a
/// blink), and is another than the screen's when it differs this much from it.
pub const STANDS: f64 = 0.15;
/// An intro that moves all over never stands. It is another picture than a screen that does,
/// within STILL, when it differs this much from it and more than from itself a look before, for
/// this many looks: one alone is a screen being drawn.
const MOVING: f64 = 0.35;
const STILL: f64 = 0.02;
const MOVES: usize = 4;

/// How the words on the screen at sample `i` came, given what was heard along its line.
/// `machine` is the numbers of the machine's own colours: its screens, and a program unpacking
/// over them, aren't pictures, nor is a load's blank screen.
pub fn came(samples: &[Sample], heard: &[Look], i: usize, words: u64, machine: &[u32]) -> Came {
    let frame = samples[i].frame;
    let enough = weight(words).div_ceil(2);
    let before: Vec<&Look> = heard.iter().filter(|l| l.frame <= frame && weight(l.words & words) >= enough.max(1)).collect();
    let since = before.first().map_or(0, |l| frame - l.frame);
    let stood = before.iter().filter(|l| another(samples, i, l.frame, machine)).count();
    let moved = before.iter().filter(|l| moved(samples, i, l.frame, machine)).count();
    Came { words, since, other: if moved >= MOVES { stood + moved } else { stood } }
}

/// Whether the screen at `frame` was another picture than sample `i`'s, and stood.
fn another(samples: &[Sample], i: usize, frame: u64, machine: &[u32]) -> bool {
    let at = |f: u64| samples.binary_search_by_key(&f, |s| s.frame).ok().map(|k| &samples[k]);
    let (Some(a), Some(s)) = (frame.checked_sub(LISTEN).and_then(at), at(frame)) else { return false };
    let own = s.colours >= 3 && !crate::probe::machines(s, machine);
    own && differ(&a.sig, &s.sig) < STANDS && differ(&s.sig, &samples[i].sig) >= STANDS
}

/// Whether the screen at `frame` moved all over, and sample `i`'s, another, holds still.
fn moved(samples: &[Sample], i: usize, frame: u64, machine: &[u32]) -> bool {
    let at = |f: u64| samples.binary_search_by_key(&f, |s| s.frame).ok().map(|k| &samples[k]);
    let (Some(a), Some(s)) = (frame.checked_sub(LISTEN).and_then(at), at(frame)) else { return false };
    let from = samples.partition_point(|s| s.frame + LISTEN < samples[i].frame);
    let still = differ(&samples[from].sig, &samples[i].sig) < STILL;
    let (step, apart) = (differ(&a.sig, &s.sig), differ(&s.sig, &samples[i].sig));
    still && s.colours >= 3 && !crate::probe::machines(s, machine) && step >= STANDS && apart >= MOVING && apart > step
}

/// The share of memory written over when a program unpacks another, at least, and the share a
/// screen may change of it by itself.
const EMPTIED: f64 = 0.6;
const KEPT: f64 = 0.15;
/// Frames from one to the other, at most: unpacking takes a second or two, and a game loading
/// its next part from disk behind its title three or more.
const QUICK: u64 = 130;
/// Frames after a screen its program is written over in, at most.
pub const SOON: u64 = 1600;
/// The share of the screen that is one colour, at least, for a screen that is written over to be
/// taken for an intro: a loading picture of the game fills more of it.
const GROUND: f64 = 0.6;

/// What became of a screen's program when it was left (emptied).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Emptied {
    /// Written over: an intro, if the walk showed another title.
    Alone,
    /// Written over, with a cracker's own word in memory: an intro.
    Worded,
}

/// Whether the screen at sample `i` was written over soon after, memory and all, as a program
/// unpacking does: a crack intro is a program of its own that unpacks the game when it is left,
/// where a game's title is the game. Only the first picture that was: a title reached past an
/// intro may be a program of its own too, unless crackers' words came with it. With one of
/// those on a first picture it may take its time, loading the game from disk.
pub fn emptied(samples: &[Sample], heard: &[Look], i: usize, machine: &[u32]) -> Option<Emptied> {
    let frame = samples[i].frame;
    let n = heard.iter().rposition(|l| l.frame <= frame).filter(|_| samples[i].bg >= GROUND)?;
    let (now, after) = (&heard[n], &heard[n + 1..]);
    let over = after.iter().position(|l| now.apart(l) >= EMPTIED).filter(|&k| after[k].frame <= frame + SOON)?;
    let kept = after[..over].iter().rev().find(|l| now.apart(l) < KEPT).map_or(frame, |l| l.frame);
    let quick = after[over].frame - kept <= QUICK;
    let first = !heard[..n].iter().any(|l| now.apart(l) >= EMPTIED && another(samples, i, l.frame, machine));
    // Whether words there now that weigh this much came no longer ago than this.
    let came = |least: u32, frames: f64| {
        heard.iter().find(|l| weight(l.words & now.words) >= least).is_some_and(|l| frame.saturating_sub(l.frame) as f64 <= frames)
    };
    let intro = quick && (first || came(INTRO, BOTH)) || first && came(SHOWN, FRESH);
    intro.then(|| if came(SHOWN, BOTH) { Emptied::Worded } else { Emptied::Alone })
}

/// What a screen has of a crack intro.
pub struct Intro {
    pub came: Came,
    pub shown: String,
    pub offered: Option<&'static str>,
}

impl Intro {
    /// Add what it has to a take's facts, for `intro` to read.
    pub fn tell(&self, facts: &mut Map<String, Value>) {
        if let Some(words) = self.offered {
            facts.insert("offered".into(), words.into());
        }
        facts.insert("cracked".into(), names(self.came.words).into_iter().map(Value::from).collect());
        facts.insert("cracked_for".into(), self.came.since.into());
        facts.insert("cracked_before".into(), self.came.other.into());
        facts.insert("cracked_shown".into(), self.shown.as_str().into());
    }
}

/// What a trainer's menu offers and a famous intro says, looked for on the picture by the
/// letters that repeat, whether memory holds it or not.
const SAID: [&str; 11] = [
    "UNLIMITED LIVES",
    "UNLIMITED ENERGY",
    "UNLIMITED TIME",
    "INFINITE LIVES",
    "INFINITE ENERGY",
    "INFINITE TIME",
    "ENDLESS LIVES",
    "ENDLESS ENERGY",
    "ENDLESS TIME",
    "LEVEL TRAINER",
    "DEALER QUALITY SOFTWARE",
];

/// Which of SAID is on a picture, in whatever letters, after a space (UNLIMITED LIVES? has none
/// after it).
pub fn offered(pixels: &[u32], width: usize, height: usize) -> Option<&'static str> {
    if pixels.len() != width * height {
        return None;
    }
    let ink = ink(pixels, width);
    for y in 0..height.saturating_sub(7) {
        for wide in [8usize, 16] {
            for x in 0..wide {
                let cells = cells(&ink, width, x, y, wide);
                for from in (0..cells.len()).filter(|&k| cells[k] != 0 && (k == 0 || cells[k - 1] == 0)) {
                    let fits = |w: &&&str| {
                        let Some(row) = cells.get(from..from + w.len()) else { return false };
                        let spaced = row.iter().zip(w.bytes()).all(|(&c, b)| (c == 0) == (b == b' '));
                        spaced && spells(&numbered(row), w.as_bytes())
                    };
                    if let Some(w) = SAID.iter().find(fits) {
                        return Some(w);
                    }
                }
            }
        }
    }
    None
}

/// What an intro's words weigh, at least, when nothing but their coming with it says so.
const INTRO: u32 = 4;
/// What they weigh, at least, when a piece of their text is on it.
const SHOWN: u32 = 2;
/// Frames an intro's words have been in memory when the walk leaves it, at most: when nothing
/// but their coming with it says so, when their text is on it, and when both do. Under a game's
/// own title they have mostly been there longer.
const FRESH: f64 = 700.0;
const READ: f64 = 1000.0;
const BOTH: f64 = 1500.0;
/// Words a game's own author says too, to friends in the title's scroller: by themselves they
/// don't make what is read an intro.
const GREETS: [&str; 2] = ["GREETINGS", "GREETS"];
/// What a trainer's menu offers, and how much of it: a row read may stop before the one or
/// start after the other.
const CHEATS: [&str; 3] = [" LIVES", " ENERGY", " TIME"];
const ENDLESS: [&str; 3] = ["UNLIMITED", "INFINITE", "ENDLESS"];

/// Whether a take's facts make it a crack intro: crackers' words came with this screen, their
/// text is on it, it is a trainer's menu (UNLIMITED LIVES (Y/N)), or the pickers passed it over
/// as a program another was unpacked over (emptied) or as an intro come round again.
pub fn intro<F: Fields + ?Sized>(facts: &F) -> bool {
    let n = |key| num(facts, key);
    if facts.field("offered").is_some_and(|w| !w.is_null()) || truthy(facts.field("emptied")) || truthy(facts.field("again")) {
        return true;
    }
    let Some(words) = facts.field("cracked").and_then(Value::as_array) else { return false };
    let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
    let weight: u32 = words.iter().filter_map(|w| WORDS.iter().find(|(k, _)| k == w)).map(|w| w.1).sum();
    let shown = facts.field("cracked_shown").and_then(Value::as_str).unwrap_or("");
    let alone = n("cracked_before") == Some(0.0);
    let within = |frames: f64| n("cracked_for").is_some_and(|f| f <= frames);
    let read = !shown.is_empty();
    // A word by itself may be the game's own (1942's TRAINER MODE) or near its text in memory:
    // then it must be on the picture, but for a letter cut off with the row's end.
    let on = |w: &&str| [&w[1..], &w[..w.len() - 1]].iter().any(|w| shown.contains(w));
    let said = weight > SHOWN || words.iter().any(on);
    let cheats = |t: &str| CHEATS.iter().any(|c| t.contains(c));
    alone && within(FRESH) && weight >= INTRO
        || read && said && weight >= SHOWN && words.iter().any(|w| !GREETS.contains(w)) && within(if alone { BOTH } else { READ })
        || read && words.iter().any(|w| cheats(w)) && (within(READ) || cheats(shown) || ENDLESS.iter().any(|e| shown.contains(e)))
}

/// Letters either side of a word that are taken for its text: a scroller runs on for thousands,
/// and so does the game's own text beside one.
const NEAR: usize = 1500;

/// The pieces of text in memory round each of the words.
fn passages(t: &[u8]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for i in (0..t.len()).filter(|&i| word_at(t, i).is_some()) {
        let from = (i.saturating_sub(NEAR)..i).rev().find(|&k| t[k] == 0).map_or(i.saturating_sub(NEAR), |k| k + 1);
        let upto = (i + NEAR).min(t.len());
        let upto = (i..upto).find(|&k| t[k] == 0).unwrap_or(upto);
        match out.last_mut() {
            Some(last) if from <= last.end => last.end = last.end.max(upto),
            _ => out.push(from..upto),
        }
    }
    out
}

/// The text on the picture that memory holds round one of the words, as much of a row as was
/// read (ROW cells at most), in whatever letters: a row of cells with the same shape wherever
/// the text has the same character, and another where it has another. Cells are 8 pixels by 8,
/// or 16 wide; letters two rows high are read by one of them. Empty when no row does. What is
/// drawn is what isn't its line's commonest colour, so raster bars behind the text don't matter.
pub fn shown(ram: &[u8], pixels: &[u32], width: usize, height: usize) -> String {
    let t = text(ram);
    let passages = passages(&t);
    if passages.is_empty() || pixels.len() != width * height {
        return String::new();
    }
    let ink = ink(pixels, width);
    let mut best = 0..0;
    let mut seen: HashSet<Vec<u16>> = HashSet::new();
    for y in 0..height.saturating_sub(7) {
        for wide in [8usize, 16] {
            for x in 0..wide {
                for cells in pieces(&cells(&ink, width, x, y, wide)) {
                    let n = cells.len().min(ROW);
                    if n < LEAST || n <= best.len() {
                        continue;
                    }
                    for s in (0..cells.len() - n).step_by(4).chain([cells.len() - n]) {
                        let row = numbered(&cells[s..s + n]);
                        let different = row.iter().max().map_or(0, |&m| m as usize + 1);
                        if different < LETTERS || n - different < REPEATS || !seen.insert(row.clone()) {
                            continue;
                        }
                        let fits = |&k: &usize| spells(&row, &ram[k..k + n]) && worded(&t[k..k + n]);
                        if let Some(k) = passages.iter().find_map(|p| (p.start..(p.end + 1).saturating_sub(n)).find(fits)) {
                            best = k..k + n;
                            break;
                        }
                    }
                }
            }
        }
    }
    String::from_utf8_lossy(&t[best]).trim().into()
}

/// A row's cells in pieces, parted where three or more in a row are alike: the space round a
/// line of text, a border's side.
fn pieces(cells: &[u128]) -> Vec<&[u128]> {
    let (mut out, mut from, mut i) = (Vec::new(), 0, 0);
    while i < cells.len() {
        let same = cells[i..].iter().take_while(|&&c| c == cells[i]).count();
        if same >= 3 {
            out.push(&cells[from..i]);
            from = i + same;
        }
        i += same;
    }
    out.push(&cells[from..]);
    out.retain(|p| p.len() >= LEAST);
    out
}

/// Whether letters are a piece of text, not bytes that happen to be letters: most of them
/// letters and spaces, with more letters than spaces and LETTERS different ones.
fn worded(w: &[u8]) -> bool {
    let letters = w.iter().filter(|c| c.is_ascii_uppercase()).count();
    let spaces = w.iter().filter(|c| **c == b' ').count();
    let different = w.iter().filter(|c| c.is_ascii_uppercase()).collect::<HashSet<_>>().len();
    5 * (letters + spaces) >= 3 * w.len() && letters > spaces && different >= LETTERS
}

/// Which pixels aren't their line's commonest colour.
fn ink(pixels: &[u32], width: usize) -> Vec<bool> {
    let mut out = Vec::with_capacity(pixels.len());
    let mut tally = crate::pixels::Tally::default();
    for line in pixels.chunks(width) {
        tally.clear();
        tally.add_all(line);
        let ground = tally.most_common().map_or(0, |t| t.0);
        out.extend(line.iter().map(|&p| p != ground));
    }
    out
}

/// The shapes of the cells, `wide` pixels by 8, from (x, y) across the picture: a bit a pixel.
fn cells(ink: &[bool], width: usize, x: usize, y: usize, wide: usize) -> Vec<u128> {
    let n = (width - x) / wide;
    let mut out = vec![0u128; n];
    for r in 0..8 {
        let line = &ink[(y + r) * width + x..(y + r) * width + x + n * wide];
        for (c, part) in out.iter_mut().zip(line.chunks(wide)) {
            *c = part.iter().fold(*c, |m, &b| m << 1 | u128::from(b));
        }
    }
    out
}

/// Shapes by number, in the order met.
fn numbered(cells: &[u128]) -> Vec<u16> {
    let mut met: Vec<u128> = Vec::new();
    cells
        .iter()
        .map(|c| {
            met.iter().position(|m| m == c).unwrap_or_else(|| {
                met.push(*c);
                met.len() - 1
            }) as u16
        })
        .collect()
}

/// Whether a row of numbered shapes and as many characters repeat alike.
fn spells(row: &[u16], characters: &[u8]) -> bool {
    let (mut of_shape, mut of_character) = ([u16::MAX; 48], [u16::MAX; 256]);
    row.iter().zip(characters).all(|(&r, &c)| {
        let (a, b) = (&mut of_shape[r as usize], &mut of_character[c as usize]);
        if *a == u16::MAX && *b == u16::MAX {
            (*a, *b) = (c.into(), r);
        }
        *a == u16::from(c) && *b == r
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::takes::Facts;
    use serde_json::json;

    /// Memory of `size` bytes with a text at 0x1000, as screen codes or in PETSCII.
    fn memory(words: &str, codes: bool) -> Vec<u8> {
        let mut ram = vec![0u8; 0x2000];
        for (b, c) in ram[0x1000..].iter_mut().zip(words.bytes()) {
            *b = if codes && c.is_ascii_uppercase() { c - 64 } else { c };
        }
        ram
    }

    #[test]
    fn words_are_heard_in_either_encoding() {
        for codes in [false, true] {
            let said = said(&memory(" CRACKED BY IKARI, GREETINGS TO ALL ", codes));
            assert_eq!(names(said), ["CRACKED", "GREETINGS", "IKARI"]);
            assert_eq!(weight(said), 6);
        }
        // Reversed letters say the same; a word inside another one isn't heard.
        let reversed: Vec<u8> = memory("CRACKED BY", true).iter().map(|b| b | 0x80).collect();
        assert_eq!(names(said(&reversed)), ["CRACKED"]);
        assert_eq!(said(&memory("THE LEGENDARY TRIADS", false)), 0);
    }

    fn sample(frame: u64, colour: u32) -> Sample {
        Sample { frame, bg: 0.5, detail: 0.3, colours: 8, diff: 0.0, sig: vec![colour; 40] }
    }

    #[test]
    fn a_title_past_the_intro_has_another_picture_before_it() {
        let words = said(&memory("CRACKED BY IKARI", true));
        // The machine's screen to 300, the intro to 600, the game's title after it.
        let shows = |f: u64| if f < 300 { 1 } else { 2 + u32::from(f >= 600) };
        let samples: Vec<Sample> = (1..=150).map(|k| sample(6 * k, shows(6 * k))).collect();
        let cracked = memory("CRACKED BY IKARI", true);
        let heard: Heard = (1..=30).map(|k| Look::at(30 * k, if 30 * k >= 240 { &cracked } else { &[0; 0x2000] })).collect();
        let at = |f: u64| came(&samples, &heard, (f / 6 - 1) as usize, words, &[1]);
        assert_eq!(at(540), Came { words, since: 300, other: 0 });
        assert!(at(840).other > 5);
        assert_eq!(at(840).since, 600);
    }

    /// A row of 8 by 8 letters in a font of made-up shapes, at (16, 24) of a 384 by 64 picture.
    fn drawn(words: &str) -> Vec<u32> {
        let mut px = vec![0u32; 384 * 64];
        for (k, c) in words.bytes().enumerate().filter(|(_, c)| *c != b' ') {
            for bit in 0..64 {
                if (u64::from(c) + 7).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> bit & 1 == 1 {
                    px[(24 + bit / 8) * 384 + 16 + 8 * k + bit % 8] = 7;
                }
            }
        }
        px
    }

    #[test]
    fn text_is_found_in_a_font_of_its_own() {
        let ram = memory("      CRACKED BY THE SOUTHERN BOYS IN 1988", true);
        assert_eq!(shown(&ram, &drawn("CRACKED BY THE SOUTHERN BOYS"), 384, 64), "CRACKED BY THE SOU");
        assert_eq!(shown(&ram, &drawn("A GAME BY ANOTHER COMPANY NOW"), 384, 64), "");
        // A row of the same tile spells nothing.
        assert_eq!(shown(&ram, &drawn("AAAAAAAAAAAAAAAAAAAAAAAAAAAA"), 384, 64), "");
    }

    #[test]
    fn a_trainers_menu_is_read_without_memory() {
        assert_eq!(offered(&drawn("   UNLIMITED LIVES (Y/N)"), 384, 64), Some("UNLIMITED LIVES"));
        assert_eq!(offered(&drawn("F1 UNLIMITED ENERGY?"), 384, 64), Some("UNLIMITED ENERGY"));
        assert_eq!(offered(&drawn("   UNLIMITED LEVEL (Y/N)"), 384, 64), None);
        assert_eq!(offered(&drawn("   COMMODORE PRESENTS"), 384, 64), None);
    }

    #[test]
    fn an_intro_is_written_over_when_it_is_left() {
        // An intro to 600, the game's title to 1200, play; the game unpacks at 600.
        let shows = |f: u64| 2 + u32::from(f >= 600) + u32::from(f >= 1200);
        let mut samples: Vec<Sample> = (1..=300).map(|k| sample(6 * k, shows(6 * k))).collect();
        samples.iter_mut().for_each(|s| s.bg = 0.8);
        let heard: Heard = (1..=60).map(|k| Look::at(30 * k, &[u8::from(30 * k >= 600); 0x2000])).collect();
        assert_eq!(emptied(&samples, &heard, 80, &[1]), Some(Emptied::Alone));
        assert_eq!(emptied(&samples, &heard, 150, &[1]), None);
        // A title whose game loads the next part from disk: written over a little at a time.
        let slowly: Heard = (1..=60u64)
            .map(|k| Look::at(30 * k, &(0..0x2000).map(|b| u8::from(30 * k >= 600 && b < 0x200 * (k - 19))).collect::<Vec<_>>()))
            .collect();
        assert_eq!(emptied(&samples, &slowly, 80, &[1]), None);
        let words = memory("CRACKED BY NOBODY", true);
        let mut worded = slowly.clone();
        worded.iter_mut().filter(|l| l.frame < 600).for_each(|l| l.words = said(&words));
        assert_eq!(emptied(&samples, &worded, 80, &[1]), Some(Emptied::Worded));
        // A loading picture fills the screen.
        samples[80].bg = 0.3;
        assert_eq!(emptied(&samples, &heard, 80, &[1]), None);
        // Written over again after the title: the intro before it had been.
        let heard: Heard = (1..=60).map(|k| Look::at(30 * k, &[(30 * k / 600) as u8; 0x2000])).collect();
        assert_eq!(emptied(&samples, &heard, 150, &[1]), None);
    }

    #[test]
    fn the_facts_make_an_intro() {
        let facts = |words: serde_json::Value, since: u64, before: u64, shown: &str| -> Facts {
            let f = json!({"cracked": words, "cracked_for": since, "cracked_before": before, "cracked_shown": shown});
            f.as_object().expect("facts").clone()
        };
        let (both, by) = (json!(["CRACKED", "TRAINED"]), "BY THE SOUTHERN BOYS");
        assert!(intro(&facts(both.clone(), 300, 0, "")));
        // One word, another picture that had the words before it, or words that have been there long.
        assert!(!intro(&facts(json!(["CRACKED"]), 300, 0, "")));
        assert!(!intro(&facts(both.clone(), 300, 4, "")));
        assert!(!intro(&facts(both.clone(), 5000, 0, "")));
        // Their text on the picture says it whatever came before, unless it was long ago, and
        // by one word; greetings alone, or a menu of cheats gone by, don't.
        assert!(intro(&facts(both.clone(), 900, 4, by)));
        assert!(!intro(&facts(both, 5000, 4, by)));
        assert!(intro(&facts(json!(["CRACKED"]), 300, 0, "RACKED BY THE SOUTHE")));
        assert!(!intro(&facts(json!(["TRAINER"]), 300, 0, "CODING & GRAPHICS BY")));
        assert!(intro(&facts(json!(["UNLIMITED LIVES"]), 5000, 4, "UNLIMITED LIVES (Y/N")));
        assert!(intro(&facts(json!(["UNLIMITED LIVES"]), 5000, 4, "DO YA WANT UNLIMITED")));
        assert!(!intro(&facts(json!(["UNLIMITED LIVES"]), 5000, 4, by)));
        assert!(!intro(&facts(json!(["GREETINGS"]), 300, 0, by)));
        assert!(!intro(&Facts::new()));
    }
}

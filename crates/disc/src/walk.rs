//! The walker: presses its way through a computer game's intros and menus into play
//! (picturedisc/walk.py).
//!
//! A computer game (the C64 first) waits on keys a pad's Start can't give: space past a
//! crack intro, fire held long enough to notice, Return after a typed answer, a number from
//! a menu, F1 or F7, N or Y to a question. The walker tries a short list of such moves, one
//! at a time, reading the screen between them, and answers what the screen's text asks
//! first (`prompts`). The rules, their numbers and their reasons are walk.py's; this module
//! keeps its arithmetic and its order, so a walk presses the same keys on the same frames.
//!
//! The text is read from the machine's memory (`c64_text`: the C64's screen RAM, found by
//! matching it to the picture). In Python that was the dearest part of a C64 capture; here
//! each cell's ink is a 64-bit mask and every candidate 1 KB of memory is checked against
//! the masks, so a read costs microseconds.
//!
//! Python's regular expressions are kept as they are (fancy-regex: lookaheads and
//! backtracking as Python's `re` does them). Python's `$` outside multi-line mode also
//! matches before a newline that ends the text, so it is written `(?=\n?\z)` here.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::{json, Map, Value};

use crate::json::{float, round};
use crate::library::Dump;
use crate::pick::{Observer, Press};
use crate::pixels::Grid;

/// Seconds of the machine's own reset, its screen blank.
pub const EARLIEST: f64 = 3.0;
/// Share of the grid in the machine's own colours while it loads,
pub const MACHINE: f64 = 0.90;
/// with each of them covering this much of it.
pub const EACH: f64 = 0.25;
/// A striped border: two colours or more, each on this share of the border.
pub const STRIPES: f64 = 0.10;
/// Seconds after which the walk starts even if that screen never left.
pub const LATEST: f64 = 180.0;
/// A screen changing in no more than this share of the grid is still.
pub const SETTLED: f64 = 0.08;
/// A press took when the screen then came to differ this much from before it.
pub const TOOK: f64 = 0.15;
/// Seconds after letting go that a press has to show it took.
pub const JUDGE: f64 = 3.0;
/// Seconds without a still screen before pressing anyway.
pub const PATIENCE: f64 = 6.0;
/// Presses at most (a typed answer is one).
pub const MOST: usize = 24;
/// Share of the screen's cells its text has to match to be read as shown.
pub const SHOWN: f64 = 0.95;
/// Share of a screen's repeated characters that have to draw the same,
pub const SAME: f64 = 0.90;
/// leaving out at most this many rows that don't (a scroller: moving_rows),
pub const MOVING: usize = 2;
/// each with this many characters drawn otherwise or more.
pub const MOVED: usize = 3;
/// The fewest cells of repeated characters a screen is read by (same).
pub const FEW: usize = 6;
/// A screen this much one colour is flat (a fast loader blanks it whole),
pub const BLANK: f64 = 1.0;
/// and a walk whose screen stays flat this many seconds is stuck.
pub const STILL: f64 = 10.0;
/// Seconds of a picture that doesn't change at all, presses and all, to be stuck,
pub const FROZEN: f64 = 60.0;
/// with at least this many presses made into it.
pub const IGNORED: usize = 3;
/// Seconds a flat screen is waited out before pressing anyway.
pub const LOADING: f64 = 60.0;
/// Frames between the keys of a typed answer.
pub const GAP: u64 = 6;
/// Share of a text screen's characters that change when it moves on.
pub const REWORDED: f64 = 0.25;
/// Moves tried first again after they took.
pub const ANSWERS: [&str; 2] = ["k:n", "k:y"];
/// The frame a load is typed on: READY is up by then on a PAL or an NTSC C64.
pub const BOOT: u64 = 250;
/// RUN/STOP held over these frames stops the program autostart loads from a tape: its LOAD
/// waits on FOUND from frame 175 and it types RUN at 745 (a PAL C64, 2026-12-15).
pub const STOPPED: (u64, u64) = (200, 900);

/// A move: buttons ("k:space", a sequence "k:1,k:return", "2:up+2:left,...") and how many
/// frames each step is held.
pub type Move = (String, u64);

/// How a system's screen text is read (Walk.text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    /// The C64's screen RAM (c64_text).
    C64,
    /// DOS's text, read off the screen in the VGA card's font (dos.text): with task bd3c3826.
    Dos,
}

/// What a boot starts a dump with: the options it pins and the presses it makes.
pub type Booted = (Vec<(String, String)>, Vec<Press>);

/// How a dump the core would start wrong is started: the core options to pin and the inputs
/// that start it.
pub type Boot = fn(&str, &[u8]) -> Option<Booted>;

/// A system's moves and how its screen is read (walk.Walk).
#[derive(Clone, Debug)]
pub struct Walk {
    pub moves: Vec<Move>,
    pub options: Vec<(String, String)>,
    pub machine: Vec<u32>,
    pub text: Option<Reader>,
    pub retry: Vec<(String, String)>,
    pub retry_for: Vec<&'static str>,
    pub paper: Option<(usize, usize, usize, usize)>,
    pub shown: bool,
    pub said: &'static str,
    pub keyed: Vec<&'static str>,
    pub keyboard: bool,
    pub joystick: Vec<Move>,
    pub mouse: bool,
    pub boot: Option<Boot>,
}

/// (J)OYSTICK, then (G)AME: the (K)EY words a walk answers by default, best first.
pub const KEYED: [&str; 5] = ["JOYSTICK", "GAME", "PLAY", "START", "BEGIN"];

fn moves(list: &[(&str, u64)]) -> Vec<Move> {
    list.iter().map(|(b, h)| (b.to_string(), *h)).collect()
}

impl Walk {
    fn new(list: &[(&str, u64)]) -> Walk {
        Walk {
            moves: moves(list),
            options: Vec::new(),
            machine: Vec::new(),
            text: None,
            retry: Vec::new(),
            retry_for: Vec::new(),
            paper: None,
            shown: false,
            said: "",
            keyed: KEYED.to_vec(),
            keyboard: false,
            joystick: Vec::new(),
            mouse: false,
            boot: None,
        }
    }

    /// The walk for a dump with a joystick plugged in: its joystick moves first.
    pub fn plugged(&self) -> Walk {
        let mut w = self.clone();
        w.moves = self.joystick.iter().cloned().chain(self.moves.iter().cloned()).collect();
        w
    }
}

/// The walks of the systems that have one (walk.WALKS).
pub fn walk_of(system: &str) -> Option<Walk> {
    match system {
        // Fire (b) is held half a second because some games (Dirk's Escape) miss a short
        // tap. N comes before Y: a trainer asks "unlimited lives (Y/N)?". The second joystick
        // (2:b, the C64's port 1) comes last: port 1 shares the keyboard's lines.
        "c64" => Some(Walk {
            machine: vec![0x4436A9, 0x8274E8], // VICE's blue screen in its light blue border
            text: Some(Reader::C64),
            // A load that never ran or fell back to READY is walked again on a true 1541.
            retry: vec![("vice_drive_true_emulation".into(), "enabled".into())],
            retry_for: vec![".d64", ".g64", ".d71", ".d81", ".m3u"],
            boot: Some(c64_boot),
            ..Walk::new(&[
                ("k:space", 6),
                ("b", 25),
                ("k:return", 6),
                ("k:f1", 6),
                ("k:f7", 6),
                ("k:1", 6),
                ("k:n", 6),
                ("k:y", 6),
                ("2:b", 25),
            ])
        }),
        // Fuse's full border is 32 pixels each side and 24 above and below: grid cells 16
        // to 144 and 12 to 108 of the whole frame's 160 by 120.
        "zx" => Some(Walk {
            paper: Some((16, 12, 144, 108)),
            shown: true,
            ..Walk::new(&[
                ("k:space", 6),
                ("a", 25),
                ("k:return", 6),
                ("k:1", 6),
                ("k:0", 6),
                ("k:n", 6),
                ("k:y", 6),
                ("k:a", 6),
                ("k:2", 6),
            ])
        }),
        // DOS (docs/dos.md): never Escape, which quits more games than it skips intros.
        "dos" => Some(Walk {
            text: Some(Reader::Dos),
            said: DOS_SAID,
            keyed: vec!["VGA", "COLOR", "COLOUR", "KEYBOARD", "GAME", "PLAY", "START", "BEGIN"],
            keyboard: true,
            mouse: true,
            joystick: moves(&[("2:up+2:left,2:down+2:right,2:b", 12), ("2:b", 12)]),
            ..Walk::new(&[("k:space", 6), ("k:return", 6), ("k:1", 6), ("k:y", 6), ("k:n", 6), ("k:2", 6), ("k:right", 6)])
        }),
        _ => None,
    }
}

// -- Python's string helpers ---------------------------------------------------------------

/// Python's str.isspace() for one character: Rust's whitespace and the four separators
/// (0x1C to 0x1F) Python counts too.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python's str.strip().
pub fn py_strip(s: &str) -> &str {
    s.trim_matches(py_space)
}

fn py_rstrip(s: &str) -> &str {
    s.trim_end_matches(py_space)
}

/// Python's str.splitlines().
pub fn py_splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let end = match c {
            '\r' => {
                if let Some(&(_, '\n')) = it.peek() {
                    it.next();
                    i + 2
                } else {
                    i + 1
                }
            }
            '\n' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}' => i + c.len_utf8(),
            _ => continue,
        };
        out.push(&s[start..i]);
        start = end;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// Python's str.upper().
fn upper(s: &str) -> String {
    s.to_uppercase()
}

fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

fn rstrip_a0(b: &[u8]) -> &[u8] {
    let mut n = b.len();
    while n > 0 && b[n - 1] == 0xA0 {
        n -= 1;
    }
    &b[..n]
}

fn re(p: &str) -> Regex {
    Regex::new(p).expect("a pattern of walk.py's")
}

fn found(r: &Regex, s: &str) -> bool {
    r.is_match(s).unwrap_or(false)
}

/// Collapse runs of spaces and tabs to one space (re.sub(r"[ \t]+", " ", s)).
fn spaced(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    for c in s.chars() {
        if c == ' ' || c == '\t' {
            if !gap {
                out.push(' ');
            }
            gap = true;
        } else {
            out.push(c);
            gap = false;
        }
    }
    out
}

// -- reading the C64's screen ---------------------------------------------------------------

/// The C64's screen codes as letters: 0 is @, 1 to 26 A to Z, 32 to 63 as ASCII; the
/// lower-case set puts capitals at 65 to 90; 128 and up are the same, reversed.
const CODES: [u8; 128] = {
    let mut t = [b' '; 128];
    let mut c = 0;
    while c < 128 {
        t[c] = if c == 0 {
            b'@'
        } else if c <= 26 {
            c as u8 + 64
        } else if c <= 31 {
            b"[\\]^_"[c - 27]
        } else if c <= 63 || (65 <= c && c <= 90) {
            c as u8
        } else {
            b' '
        };
        c += 1;
    }
    t
};

/// VICE's text area, then the vertical scrolls.
const TOPS: [usize; 8] = [35, 36, 34, 37, 38, 39, 32, 33];

/// The text on the C64's screen, read from its memory and checked against the picture
/// (walk.c64_text). The screen can sit in any 1 KB of memory, and the VIC registers that
/// say which aren't in RAM, so every place is tried: the one shown is the one where each
/// space is a plain 8x8 cell of the picture and each other character isn't, in SHOWN of
/// the cells. Rows end in newlines. Empty when no place matches, or the frame isn't the
/// C64's 384 by 272.
pub fn c64_text(ram: Option<&[u8]>, width: usize, height: usize, rgb: &[u32]) -> String {
    let Some(ram) = ram else { return String::new() };
    if width != 384 || height != 272 || rgb.len() != width * height {
        return String::new();
    }
    for top in TOPS {
        if let Some(t) = text_at(ram, width, rgb, top, 32) {
            return t;
        }
    }
    let right = scrolled_right(width, rgb);
    if right != 0 {
        for top in TOPS {
            if let Some(t) = text_at(ram, width, rgb, top, 32 + right) {
                return t;
            }
        }
    }
    String::new()
}

/// The commonest colour of every 4th pixel of every 4th row (rows of `cols` pixels from
/// (left, top)), the first met among those as common (Python's max over a dict).
fn background(rgb: &[u32], width: usize, top: usize, left: usize, cols: usize) -> u32 {
    let mut counts: Vec<(u32, u32)> = Vec::new();
    let mut index: HashMap<u32, usize> = HashMap::new();
    for y in (0..200).step_by(4) {
        let row = &rgb[(top + y) * width + left..(top + y) * width + left + cols];
        for &v in row.iter().step_by(4) {
            match index.get(&v) {
                Some(&k) => counts[k].1 += 1,
                None => {
                    index.insert(v, counts.len());
                    counts.push((v, 1));
                }
            }
        }
    }
    let most = counts.iter().map(|c| c.1).max().unwrap_or(0);
    counts.iter().find(|c| c.1 == most).map_or(0, |c| c.0)
}

/// How many pixels (0 to 7) a text screen is moved right of VICE's usual place (the VIC's
/// horizontal scroll): the offset whose cells' first and last columns hold the fewest pixels
/// of anything but the background.
pub fn scrolled_right(width: usize, rgb: &[u32]) -> usize {
    const COLS: usize = 327;
    let back = background(rgb, width, 35, 32, COLS);
    let mut inked = [0u32; COLS];
    for y in 0..200 {
        let row = &rgb[(35 + y) * width + 32..(35 + y) * width + 32 + COLS];
        for (n, &v) in inked.iter_mut().zip(row) {
            *n += u32::from(v != back);
        }
    }
    if inked.iter().all(|&n| n == 0) {
        return 0;
    }
    let gaps: Vec<u32> = (0..8).map(|p| (p..p + 312).step_by(8).map(|x| inked[x] + inked[x + 7]).sum()).collect();
    (0..8).min_by_key(|&p| (gaps[p], p)).unwrap_or(0)
}

/// The screen's text when its 25 rows of 40 cells start at pixel (left, top), or None when
/// no 1 KB of memory matches the picture there, or nothing is drawn.
fn text_at(ram: &[u8], width: usize, rgb: &[u32], top: usize, left: usize) -> Option<String> {
    let back = background(rgb, width, top, left, 320);
    // Each cell's ink: which of its 64 pixels aren't the background, bit 63 first (the
    // order of Python's tuple). A cell with no ink is plain: all its pixels are the background.
    let mut shapes = [0u64; 1000];
    for (k, shape) in shapes.iter_mut().enumerate() {
        let (r, c) = (k / 40, k % 40);
        let mut m = 0u64;
        for y in r * 8..r * 8 + 8 {
            let at = (top + y) * width + left + c * 8;
            for &v in &rgb[at..at + 8] {
                m = (m << 1) | u64::from(v != back);
            }
        }
        *shape = m;
    }
    if shapes.iter().filter(|&&s| s != 0).count() < 10 {
        return None; // next to nothing drawn: nothing to read
    }
    let mut best: Option<&[u8]> = None;
    let mut most = SHOWN * 1000.0;
    let mut unread: Vec<usize> = Vec::new();
    for base in (0..0x10000).step_by(0x400) {
        if (0x1000..0x2000).contains(&base) || (0x9000..0xA000).contains(&base) {
            continue; // the VIC sees the font ROM there
        }
        let cells = &ram[base.min(ram.len())..(base + 1000).min(ram.len())];
        let n = cells.iter().zip(&shapes).filter(|(&ch, &sh)| blank(ch) == (sh == 0)).count();
        if n as f64 <= most {
            continue;
        }
        let skip = if same(cells, &shapes, &[]) >= SAME { Vec::new() } else { moving_rows(cells, &shapes) };
        if skip.len() <= MOVING && same(cells, &shapes, &skip) >= SAME {
            best = Some(cells);
            most = n as f64;
            unread = skip;
        }
    }
    let best = best?;
    let rows: Vec<String> = (0..25)
        .map(|r| {
            if unread.contains(&r) {
                return String::new();
            }
            let row = &best[(r * 40).min(best.len())..(r * 40 + 40).min(best.len())];
            let s: String = row.iter().map(|&ch| CODES[(ch & 0x7F) as usize] as char).collect();
            py_rstrip(&s).to_string()
        })
        .collect();
    Some(rows.join("\n"))
}

/// A space, plain or reversed.
fn blank(ch: u8) -> bool {
    matches!(ch & 0x7F, 32 | 96)
}

/// Each character shown (not a space), with how many cells draw it each way in the order
/// first met, leaving out the rows in `skip`.
fn shapes_of(cells: &[u8], shapes: &[u64], skip: &[usize]) -> Vec<(u8, Vec<(u64, usize)>)> {
    let mut by: Vec<(u8, Vec<(u64, usize)>)> = Vec::new();
    let mut slot = [usize::MAX; 256];
    for (i, (&ch, &sh)) in cells.iter().zip(shapes).enumerate() {
        if blank(ch) || skip.contains(&(i / 40)) {
            continue;
        }
        if slot[ch as usize] == usize::MAX {
            slot[ch as usize] = by.len();
            by.push((ch, Vec::new()));
        }
        let d = &mut by[slot[ch as usize]].1;
        match d.iter_mut().find(|(s, _)| *s == sh) {
            Some(e) => e.1 += 1,
            None => d.push((sh, 1)),
        }
    }
    by
}

/// The rows where MOVED cells or more draw a character other than as it is drawn
/// elsewhere: a scroller, whose row the program moved on after the picture was drawn.
pub fn moving_rows(cells: &[u8], shapes: &[u64]) -> Vec<usize> {
    let by = shapes_of(cells, shapes, &[]);
    let mut usual: [Option<u64>; 256] = [None; 256];
    for (ch, d) in &by {
        if d.iter().map(|e| e.1).sum::<usize>() > 1 {
            let most = d.iter().map(|e| e.1).max().unwrap_or(0);
            usual[*ch as usize] = d.iter().find(|e| e.1 == most).map(|e| e.0);
        }
    }
    let mut off: Vec<(usize, usize)> = Vec::new();
    for (i, (&ch, &sh)) in cells.iter().zip(shapes).enumerate() {
        if let Some(u) = usual[ch as usize] {
            if sh != u {
                match off.iter_mut().find(|(r, _)| *r == i / 40) {
                    Some(e) => e.1 += 1,
                    None => off.push((i / 40, 1)),
                }
            }
        }
    }
    off.into_iter().filter(|&(_, n)| n >= MOVED).map(|(r, _)| r).collect()
}

/// Share of the cells showing a character used more than once that draw it as the
/// character's commonest shape does, leaving out the rows in `skip`: near 1 for the screen,
/// low for memory that only happens to line up with it. Under 10 such cells it must draw
/// each alike in every one, and under FEW it isn't read.
pub fn same(cells: &[u8], shapes: &[u64], skip: &[usize]) -> f64 {
    let by = shapes_of(cells, shapes, skip);
    let (mut total, mut alike) = (0usize, 0usize);
    for (_, d) in &by {
        let n: usize = d.iter().map(|e| e.1).sum();
        if n > 1 {
            total += n;
            alike += d.iter().map(|e| e.1).max().unwrap_or(0);
        }
    }
    let share = if total > 0 { alike as f64 / total as f64 } else { 0.0 };
    if total >= 10 || (total >= FEW && share == 1.0) {
        share
    } else {
        0.0
    }
}

/// Whether a screen's text changed more than typing into it would: in REWORDED of the
/// places either shows a character, and in a few lines' worth at least.
pub fn reworded(before: &str, after: &str) -> bool {
    let a: Vec<Vec<char>> = before.split('\n').map(|r| r.chars().collect()).collect();
    let b: Vec<Vec<char>> = after.split('\n').map(|r| r.chars().collect()).collect();
    let width = a.iter().chain(&b).map(Vec::len).max().unwrap_or(0).max(40); // the C64's 40 columns, DOS's 80
    let (mut changed, mut shown) = (0usize, 0usize);
    for r in 0..a.len().max(b.len()) {
        for i in 0..width {
            let p = a.get(r).and_then(|x| x.get(i)).copied().unwrap_or(' ');
            let q = b.get(r).and_then(|x| x.get(i)).copied().unwrap_or(' ');
            if p != ' ' || q != ' ' {
                shown += 1;
                changed += usize::from(p != q);
            }
        }
    }
    changed as f64 >= 20f64.max(REWORDED * shown as f64)
}

/// The machine's own text on the C64: BASIC's READY, a load in progress or failed.
pub const C64_SAID: &str = r"(?m)\bREADY\.|SEARCHING FOR|^LOADING$|\?LOAD +ERROR|FILE NOT FOUND|PRESS PLAY ON TAPE|\?SYNTAX +ERROR";
/// DOS's own: its prompt, and the errors a program that couldn't start leaves.
pub const DOS_SAID: &str = r"^[A-Z]:\\[^>\n]*>|Bad command or file name|Illegal command|cannot be run in DOS mode|Abort, Retry, Fail|Not enough memory|Packed file is corrupt|Abnormal program termination|Runtime error|Load error|DPMI|Program too big";

static C64_SAID_RE: LazyLock<Regex> = LazyLock::new(|| re(C64_SAID));
static DOS_SAID_RE: LazyLock<Regex> = LazyLock::new(|| re(&format!("(?mi){DOS_SAID}")));

/// A game saying it needs a joystick (DOS Defender's "A joystick is required to play DOS
/// Defender!"): the capture walks it again with one plugged in (joystick_again).
static JOYSTICK_NEEDED: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\bJOYSTICK\b[^\n]*\b(?:REQUIRED|NEEDED|NOT (?:FOUND|DETECTED|CONNECTED|PRESENT|INSTALLED))|\b(?:REQUIRES|NEEDS|NO|CONNECT|PLUG IN|ATTACH) (?:A |AN |THE )?(?:ANALOG |GAME )?JOYSTICK",
    )
});

/// Whether a screen's text says the game needs a joystick.
pub fn joystick_said(text: &str) -> bool {
    found(&JOYSTICK_NEEDED, &upper(text))
}

/// Whether the screen's text is the machine's own (`said`, else the C64's). A walk that
/// ends there never got its program going.
pub fn machine_text(text: &str, said: &str) -> bool {
    if said.is_empty() {
        found(&C64_SAID_RE, text)
    } else if said == DOS_SAID {
        found(&DOS_SAID_RE, text)
    } else {
        found(&re(&format!("(?mi){said}")), text)
    }
}

/// The text a system's walk reads from a frame and the machine's memory ("" when it
/// reads none, or none is there).
pub fn read_text(reader: Reader, ram: Option<&[u8]>, width: usize, height: usize, rgb: &[u32]) -> String {
    match reader {
        Reader::C64 => c64_text(ram, width, height, rgb),
        // dos.text: with task bd3c3826, which ports DOS capture; run.rs refuses DOS walks until then.
        Reader::Dos => String::new(),
    }
}

// -- disks and tapes --------------------------------------------------------------------------

/// A 1541 disk image's sizes: 35 tracks (40 on some), with an error byte a sector on some.
pub const D64_SIZES: [usize; 4] = [174848, 175531, 196608, 197376];

/// The programs in a .d64's directory, in its order: (name, the address it loads at, how
/// many bytes it loads), followed along each file's chain of sectors. Empty for an image of
/// another size.
pub fn d64_programs(data: &[u8]) -> Vec<(String, u32, u32)> {
    if !D64_SIZES.contains(&data.len()) {
        return Vec::new();
    }
    let mut zones = vec![0usize];
    zones.extend([21; 17]);
    zones.extend([19; 7]);
    zones.extend([18; 6]);
    zones.extend([17; 10]);
    let sector = |t: usize, s: usize| -> Option<&[u8]> {
        if !(1 <= t && t < zones.len()) || s >= zones[t] {
            return None;
        }
        let at = (zones[1..t].iter().sum::<usize>() + s) * 256;
        (at + 256 <= data.len()).then(|| &data[at..at + 256])
    };
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let (mut t, mut s) = (18usize, 1usize);
    while t != 0 && !seen.contains(&(t, s)) {
        let Some(d) = sector(t, s) else { break };
        seen.insert((t, s));
        for e in (0..256).step_by(32) {
            let entry = &d[e..e + 32];
            if entry[2] & 0x87 != 0x82 {
                continue; // not a closed PRG
            }
            let name = latin1(rstrip_a0(&entry[5..21]));
            let (mut size, mut ft, mut fs) = (0usize, entry[3] as usize, entry[4] as usize);
            let mut chain = std::collections::HashSet::new();
            let first = sector(ft, fs);
            while ft != 0 && !chain.contains(&(ft, fs)) {
                let Some(b) = sector(ft, fs) else { break };
                chain.insert((ft, fs));
                size += if b[0] != 0 { 254 } else { (b[1] as usize).saturating_sub(1) };
                ft = b[0] as usize;
                fs = b[1] as usize;
            }
            if let Some(first) = first {
                if size >= 2 {
                    out.push((name, u32::from(first[2]) | u32::from(first[3]) << 8, (size - 2) as u32));
                }
            }
        }
        t = d[0] as usize;
        s = d[1] as usize;
    }
    out
}

/// A .d64's own name, from its header: "GAME DISK 2". Empty for an image of another size.
pub fn d64_name(data: &[u8]) -> String {
    if !D64_SIZES.contains(&data.len()) {
        return String::new();
    }
    let at = 357 * 256;
    py_strip(&latin1(rstrip_a0(&data[at + 0x90..at + 0xA0]))).to_string()
}

/// A .d64's id, the two characters after its name in the header ("S2").
pub fn d64_id(data: &[u8]) -> String {
    if !D64_SIZES.contains(&data.len()) {
        return String::new();
    }
    let at = 357 * 256;
    py_strip(&latin1(&data[at + 0xA2..at + 0xA4])).to_string()
}

fn side_word(word: &str) -> Option<usize> {
    match word {
        "one" | "i" | "a" => Some(1),
        "two" | "ii" | "b" => Some(2),
        "three" | "iii" | "c" => Some(3),
        "four" | "iv" | "d" => Some(4),
        _ => None,
    }
}

static SIDE_NAME: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:SIDE|DISK|DISC)\s*([1-9]|[A-D]|II|I)(?=\n?\z)"));
static SIDE_ID: LazyLock<Regex> = LazyLock::new(|| re(r"\AS([1-9])\z"));
static SIDE_END: LazyLock<Regex> = LazyLock::new(|| re(r"(?:^|[^0-9])([1-9])(?=\n?\z)"));

fn group1(r: &Regex, s: &str) -> Option<String> {
    r.captures(s).ok().flatten().and_then(|c| c.get(1).map(|g| g.as_str().to_string()))
}

/// Which side or disk of the game each of its images is, as a number ("2"): from the file's
/// name (side_of), else from a .d64's own name ("C.GAMES SIDE 3") or its id (S1), else from
/// a number that ends the file's name, else "" (the image's place decides).
pub fn disk_sides(disks: &[Dump]) -> Vec<String> {
    disks
        .iter()
        .map(|d| {
            if let Some((_, side)) = crate::library::side_of(&d.name) {
                return side.to_string();
            }
            let (name, ident) = (upper(&d64_name(&d.data)), upper(&d64_id(&d.data)));
            let plain = d.name.rsplit_once('.').map_or(d.name.as_str(), |(a, _)| a);
            let m = group1(&SIDE_NAME, &name).or_else(|| group1(&SIDE_ID, &ident)).or_else(|| group1(&SIDE_END, plain));
            m.and_then(|w| side_number(&w)).map_or(String::new(), |n| n.to_string())
        })
        .collect()
}

/// Script inputs that type `text` from frame `at`: a newline is Return, a quote 2 with
/// Shift held from a frame before.
pub fn typed(mut at: u64, text: &str) -> Vec<Press> {
    let mut out = Vec::new();
    for ch in text.chars() {
        if ch == '"' {
            out.push(Press::new(at, "k:shift", 8));
            out.push(Press::new(at + 1, "k:2", 6));
            at += 1;
        } else {
            let name = match ch {
                '\n' => "k:return".to_string(),
                ' ' => "k:space".to_string(),
                ',' => "k:comma".to_string(),
                c => format!("k:{}", c.to_lowercase()),
            };
            out.push(Press::new(at, &name, 6));
        }
        at += 6 + GAP;
    }
    out
}

fn typeable(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == ' ')
}

/// How to start a disk whose first program can't be loaded, which VICE's autostart takes
/// and crashes on (walk.c64_boot): autostart off, and LOAD"<the first program that can be
/// loaded>",8,1 typed at READY. A tape image whose game isn't its first program is started
/// by t64_boot. None for any other dump.
pub fn c64_boot(name: &str, data: &[u8]) -> Option<Booted> {
    let lower = name.to_lowercase();
    if lower.ends_with(".t64") {
        return t64_boot(data).filter(|i| !i.is_empty()).map(|i| (Vec::new(), i));
    }
    if !lower.ends_with(".d64") {
        return None;
    }
    let programs = d64_programs(data);
    let first = programs.first()?;
    if first.1 < 0x0400 || first.1 + first.2 <= 0x10000 {
        return None;
    }
    let loads = programs[1..].iter().find(|(_, at, size)| at + size <= 0x10000).map(|p| p.0.clone())?;
    if !typeable(&loads) {
        return None;
    }
    Some((vec![("vice_autostart".into(), "disabled".into())], typed(BOOT, &format!("LOAD\"{loads}\",8,1\n"))))
}

/// The programs on a .t64 tape image, in its directory's order: (name, the address it loads
/// at, how many bytes it loads). Empty for bytes that aren't one.
pub fn t64_programs(data: &[u8]) -> Vec<(String, u32, u32)> {
    if !data.starts_with(b"C64") || data.len() < 64 {
        return Vec::new();
    }
    let count = u16::from_le_bytes([data[34], data[35]]) as usize;
    let mut out = Vec::new();
    for i in 0..count {
        let (a, b) = (64 + 32 * i, 96 + 32 * i);
        if b > data.len() || data[a] == 0 {
            continue; // past the end, or a free slot
        }
        let entry = &data[a..b];
        let at = u32::from(u16::from_le_bytes([entry[2], entry[3]]));
        let end = u32::from(u16::from_le_bytes([entry[4], entry[5]]));
        let name = latin1(&entry[16..32]);
        out.push((name.trim_end_matches([' ', '\u{a0}']).to_string(), at, end.wrapping_sub(at) & 0xFFFF));
    }
    out
}

/// How to start a tape image whose first program isn't the game (walk.t64_boot): RUN/STOP
/// held over STOPPED stops the RUN autostart types, then LOAD (or LOAD"<its name>"), Space
/// to end the wait on FOUND and RUN. None for any other tape.
pub fn t64_boot(data: &[u8]) -> Option<Vec<Press>> {
    let programs = t64_programs(data);
    let starts: Vec<(usize, u32)> = programs.iter().enumerate().filter(|(_, p)| p.1 == 0x0801).map(|(i, p)| (i, p.2)).collect();
    if starts.len() < 2 {
        return None;
    }
    let biggest = starts.iter().map(|s| s.1).max()?;
    let game = starts.iter().find(|s| 2 * s.1 >= biggest)?.0;
    if game == 0 {
        return None;
    }
    let mut name = String::new();
    if game > 1 {
        let prefix: String = programs[game].0.chars().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == ' ').collect();
        name = py_rstrip(&prefix).to_string();
        if name.is_empty() || programs[1..game].iter().any(|p| p.0.starts_with(&name)) {
            return None; // the KERNAL loads the first program whose name starts so
        }
    }
    let load = typed(STOPPED.1 + 50, &if name.is_empty() { "LOAD\n".to_string() } else { format!("LOAD\"{name}\"\n") });
    let done = load.last()?.frame;
    let mut out = vec![Press::new(STOPPED.0, "k:escape", STOPPED.1 - STOPPED.0)];
    out.extend(load);
    out.push(Press::new(done + 60, "k:space", 6));
    out.extend(typed(done + 120, "RUN\n"));
    Some(out)
}

// -- what the screen asks ---------------------------------------------------------------------

const DISK_ASKED: &str = r"\b(?:INSERT|PUT IN|PLACE|USE|TURN TO|FLIP TO|NEEDS?)\b.{0,40}?\b(?:SIDE|DISK|DISC)\s*(?:NO\.?|NUMBER|#)?\s*([1-9]|[A-D]|ONE|TWO|THREE|FOUR|III|II|IV|I)(?![A-Z0-9])";
const DISK_TURNED: &str = r"\b(?:TURN|FLIP|REVERSE)\b.{0,16}?\b(?:DISK|DISC|DISKETTE)\b.{0,12}?\bOVER\b|\b(?:TURN|FLIP)\s+OVER\b.{0,16}?\b(?:DISK|DISC|DISKETTE)\b|\bFLIP\s+(?:THE\s+)?(?:DISK|DISC|DISKETTE|SIDES?)\b|\bOTHER\s+SIDE\b|\bCHANGE\s+(?:THE\s+)?(?:DISK|DISC|DISKETTE)\s+SIDE\b|\bCHANGE\s+SIDES?\b";
static DISK_ASKED_RE: LazyLock<Regex> = LazyLock::new(|| re(&format!("(?s){DISK_ASKED}")));
static DISK_TURNED_RE: LazyLock<Regex> = LazyLock::new(|| re(&format!("(?s){DISK_TURNED}")));

/// A side's or disk's name as a number: 2, B, TWO and II are 2. None for anything else.
pub fn side_number(word: &str) -> Option<usize> {
    let w = upper(py_strip(word));
    if !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()) {
        return w.parse::<usize>().ok().filter(|&n| n != 0);
    }
    side_word(&w.to_lowercase())
}

/// Which of a game's disk images (from 1) a screen's text asks to have put in, when it asks
/// for one that isn't: the image whose side is the one named, else the one in that place
/// when none of them says; for TURN THE DISK OVER, the next one. None when it asks for none,
/// for the one in, or for one the game hasn't got.
pub fn disk_asked(text: &str, disks: &[String], inserted: usize) -> Option<usize> {
    if disks.len() < 2 {
        return None;
    }
    let t = spaced(&upper(text));
    let want = if let Some(w) = group1(&DISK_ASKED_RE, &t) {
        side_number(&w).and_then(|n| {
            let named: Vec<usize> = disks.iter().enumerate().filter(|(_, s)| **s == n.to_string()).map(|(i, _)| i + 1).collect();
            if let Some(&first) = named.first() {
                Some(first)
            } else if n <= disks.len() && disks[n - 1].is_empty() {
                Some(n)
            } else {
                None
            }
        })
    } else if found(&DISK_TURNED_RE, &t) {
        Some(inserted % disks.len() + 1)
    } else {
        None
    };
    want.filter(|&w| w != inserted)
}

static YN: LazyLock<Regex> = LazyLock::new(|| re(r"Y/N|\bY OR N\b|\(Y\)|\bYES OR NO\b|\(Y,N\)"));
static ABOUT_DRIVE: LazyLock<Regex> = LazyLock::new(|| re(r"DISK|DRIVE|1541|SOUND|MUSIC"));
static PRESS_KEY: LazyLock<Regex> = LazyLock::new(|| {
    re(r#"\b(?:PRESS|HIT|TYPE|PUSH) +(?:THE +)?(?:KEY +)?(["'<(\[]?)(F[1-8]|[A-Z0-9])["'>)\]]?(?=[ .,!:;)\-]|\n?\z)( *\w*)"#)
});
static BRACKETED: LazyLock<Regex> = LazyLock::new(|| re(r"(?:\(([A-Z0-9])\)|\b([A-Z0-9])\))([A-Z]*)"));
static KEY_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^[ \t]*([A-Z0-9])[ \t]{2,}([A-Z]+)\b"));
static CARDS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    ["VGA", "SOUND ?BLASTER", "AD ?LIB"].iter().map(|card| re(&format!(r"(?m)^\s*\(?([1-9A-Z])\s*[).:=-]+\s*.*\b{card}\b"))).collect()
});
static TO_START: LazyLock<Regex> = LazyLock::new(|| re(r"\b(F[1-8]|\d)\s*(?:TO|FOR|[-=:.)])?\s*(?:START|BEGIN|PLAY\b|COMMENCE)"));
static FIRE: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:FIRE|TRIGGER)\b"));
static PORT_ONE: LazyLock<Regex> = LazyLock::new(|| re(r"PORT\s*(?:1(?!\d)|ONE\b)"));
static SPACE: LazyLock<Regex> = LazyLock::new(|| re(r"\bSPACE"));
static RETURN: LazyLock<Regex> = LazyLock::new(|| re(r"\bRETURN\b"));
static CLICK: LazyLock<Regex> = LazyLock::new(|| re(r"\bCLICK"));
static NAME: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:NAME|INITIALS)\b"));
static ENTER: LazyLock<Regex> = LazyLock::new(|| re(r"ENTER|TYPE|YOUR|INPUT"));
static HOW_MANY: LazyLock<Regex> = LazyLock::new(|| re(r"\bHOW (?:MANY|MUCH)\b"));
static ONE_PAREN: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*\(?1\)"));
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)\(1\s*-\s*\d\)|\b1\s*-\s*\d\b|^\s*\(?1\s*[.)]"));
static GO: LazyLock<Regex> = LazyLock::new(|| re(r"\A(?:(?:START|BEGIN|PLAY|COMMENCE)\b.*(?:GAME|PLAY)|START(?=\n?\z))"));
static ALNUM: LazyLock<Regex> = LazyLock::new(|| re(r"[A-Z0-9]"));
static CURSOR: LazyLock<Regex> = LazyLock::new(|| re(r"CRSR|CURSOR|RETURN"));

/// Python's str.rfind("\n", 0, end), with its reading of a negative end.
fn rfind_newline(t: &[u8], end: i64) -> i64 {
    let len = t.len() as i64;
    let end = if end < 0 { (end + len).max(0) } else { end.min(len) };
    t[..end as usize].iter().rposition(|&c| c == b'\n').map_or(-1, |i| i as i64)
}

/// The presses a screen's text asks for, in order (walk.prompts), each (buttons, hold) as in
/// Walk.moves; a move is listed more than once when it is to be tried more than once.
pub fn prompts(text: &str, keyed_words: &[&str], keyboard: bool, mouse: bool, disks: &[String], inserted: usize) -> Vec<Move> {
    let t = spaced(&upper(text));
    let mut out: Vec<Move> = Vec::new();
    fn add(out: &mut Vec<Move>, moves: &[(&str, u64)]) {
        for (b, h) in moves {
            let m = (b.to_string(), *h);
            if !out.contains(&m) {
                out.push(m);
            }
        }
    }
    if let Some(swap) = disk_asked(text, disks, inserted) {
        add(&mut out, &[(&format!("d:{swap}"), 6)]);
    }
    for m in YN.find_iter(&t).filter_map(Result::ok) {
        let b = t.as_bytes();
        let start = (rfind_newline(b, rfind_newline(b, rfind_newline(b, m.start() as i64))) + 1) as usize;
        // The question's line and the two above it; "" when the rfinds overshoot, as Python's
        // slice gives (a question on the first line: rfind's end of -1 reads to the last char).
        let line = t.get(start..m.end()).unwrap_or("");
        let (no, yes) = (("k:n,k:return", 6), ("k:y,k:return", 6));
        if found(&ABOUT_DRIVE, line) {
            add(&mut out, &[yes, no]);
        } else {
            add(&mut out, &[no, yes]);
        }
    }
    for c in PRESS_KEY.captures_iter(&t).filter_map(Result::ok) {
        let quoted = c.get(1).map_or("", |g| g.as_str());
        let key = c.get(2).map_or("", |g| g.as_str());
        let after = py_strip(c.get(3).map_or("", |g| g.as_str()));
        if key == "A" && quoted.is_empty() && after != "TO" && after != "FOR" {
            continue; // "press a key"
        }
        add(&mut out, &[(&format!("k:{}", key.to_lowercase()), 6)]);
    }
    // (J)OYSTICK, or as DOS games often wrote it, K)EYBOARD
    let mut keyed: HashMap<String, String> = HashMap::new();
    for c in BRACKETED.captures_iter(&t).filter_map(Result::ok) {
        let k = c.get(1).or_else(|| c.get(2)).map_or("", |g| g.as_str()).to_string();
        keyed.insert(format!("{k}{}", c.get(3).map_or("", |g| g.as_str())), k);
    }
    // or as a line of its own, the key set apart before the word (ZZT's "P  Play")
    for c in KEY_LINE.captures_iter(&upper(text)).filter_map(Result::ok) {
        keyed.entry(c[2].to_string()).or_insert_with(|| c[1].to_string());
    }
    for word in keyed_words {
        if let Some(k) = keyed.get(*word) {
            add(&mut out, &[(&format!("k:{}", k.to_lowercase()), 6)]);
        }
    }
    for card in CARDS.iter() {
        for c in card.captures_iter(&t).filter_map(Result::ok) {
            add(&mut out, &[(&format!("k:{}", c[1].to_lowercase()), 6)]);
        }
    }
    for c in TO_START.captures_iter(&t).filter_map(Result::ok) {
        add(&mut out, &[(&format!("k:{}", c[1].to_lowercase()), 6)]);
    }
    if found(&FIRE, &t) {
        // the C64's port 1 is pad 2
        if found(&PORT_ONE, &t) {
            add(&mut out, &[("2:b", 25), ("b", 25)]);
        } else {
            add(&mut out, &[("b", 25), ("2:b", 25)]);
        }
    }
    if found(&SPACE, &t) {
        add(&mut out, &[("k:space", 6)]);
    }
    if found(&RETURN, &t) {
        add(&mut out, &[("k:return", 6)]);
    }
    if mouse && found(&CLICK, &t) {
        add(&mut out, &[("m:click", 6)]);
    }
    if found(&NAME, &t) && found(&ENTER, &t) {
        add(&mut out, &[("k:a,k:a,k:a,k:return", 6)]);
    }
    if found(&HOW_MANY, &t) {
        add(&mut out, &[("k:1,k:0,k:return", 6)]);
    }
    if found(&ONE_PAREN, &t) {
        add(&mut out, &[("k:1", 6)]);
    }
    if found(&NUMBERED, &t) {
        add(&mut out, &[("k:1,k:return", 6)]);
    }
    let rows: Vec<&str> = t.split('\n').map(py_strip).collect();
    if let Some(go) = rows.iter().position(|r| found(&GO, r)) {
        // the menu's lines are the ones right above it, up to a gap or a rule
        let mut above = 0;
        while go > above && found(&ALNUM, rows[go - above - 1]) {
            above += 1;
        }
        let keys = keyboard || found(&CURSOR, &t);
        add(&mut out, &[if keys { ("k:return", 6) } else { ("b", 25) }]); // the cursor may be on it already
        let next: Move = if keys { ("k:down,k:return".into(), 6) } else { ("down,b".into(), 6) };
        out.extend(std::iter::repeat_n(next, above.min(8)));
    }
    out
}

// -- comparing grids -----------------------------------------------------------------------

/// Share of grid cells that differ between two grids of one size (1.0 when they don't match).
pub fn differ(a: &Grid, b: &Grid) -> f64 {
    let cells = a.width * a.height;
    if cells == 0 || a.height != b.height {
        return 1.0;
    }
    let mut n = 0usize;
    if a.width == b.width {
        n = crate::pixels::ne_count(&a.cells, &b.cells);
    } else {
        for y in 0..a.height {
            n += crate::pixels::ne_count(a.row(y), b.row(y));
        }
    }
    n as f64 / cells as f64
}

/// Share of the cells showing something on either grid that differ: a cell counts when
/// either grid has a colour there other than the colour most common across the two.
pub fn shown_apart(a: &Grid, b: &Grid) -> f64 {
    if a.height != b.height || (a.height > 0 && a.width != b.width) {
        return 1.0;
    }
    if a.cells.is_empty() && b.cells.is_empty() {
        return 0.0;
    }
    let mut counts: Vec<(u32, usize)> = Vec::new();
    let mut index: HashMap<u32, usize> = HashMap::new();
    for &c in a.cells.iter().chain(&b.cells) {
        match index.get(&c) {
            Some(&k) => counts[k].1 += 1,
            None => {
                index.insert(c, counts.len());
                counts.push((c, 1));
            }
        }
    }
    let most = counts.iter().map(|c| c.1).max().unwrap_or(0);
    let bg = counts.iter().find(|c| c.1 == most).map_or(0, |c| c.0);
    let (mut shown, mut changed) = (0usize, 0usize);
    for (&x, &y) in a.cells.iter().zip(&b.cells) {
        if x != bg || y != bg {
            shown += 1;
            changed += usize::from(x != y);
        }
    }
    if shown > 0 {
        changed as f64 / shown as f64
    } else {
        0.0
    }
}

// -- the walker ------------------------------------------------------------------------------

/// Fed every sample's grid in frame order by `observe`, which returns the presses to make
/// from the next frame on (walk.Walker). `inputs` is the walk so far, as script inputs; `log`
/// says why each press was made and whether it took; `ran` is whether the program was seen
/// leaving the machine's own screen.
pub struct Walker {
    moves: Vec<Move>,
    disks: Vec<String>,
    pub inserted: usize,
    read: bool,
    text: String,
    pub machine_said: bool,
    pub blank: bool,
    flat: Option<u64>,
    again: u32,
    moved: u64,
    pub frozen: bool,
    spent: HashMap<(Vec<Move>, Move), usize>,
    asked: Vec<Move>,
    machine: Vec<u32>,
    said: &'static str,
    keyed: Vec<&'static str>,
    keyboard: bool,
    mouse: bool,
    paper: Option<(usize, usize, usize, usize)>,
    shown: bool,
    fps: f64,
    pub inputs: Vec<Press>,
    pub log: Vec<Map<String, Value>>,
    next: usize,
    seen: VecDeque<(u64, Rc<Grid>)>,
    start: Option<u64>,
    pub ran: bool,
    last: Option<i64>,
    before: Option<Rc<Grid>>,
    from: i64,
    until: i64,
    change: f64,
    idle: f64,
}

impl Walker {
    /// `look` says the screen's text can be read (the core's memory and frame); `first` is
    /// what the dump was started with (Walk.boot); `disks` the sides of a game's disk
    /// images, when it has several (disk_sides).
    pub fn new(walk: &Walk, fps: f64, look: bool, first: &[Press], disks: &[String]) -> Walker {
        let mut machine = walk.machine.clone();
        machine.sort_unstable();
        machine.dedup();
        Walker {
            moves: walk.moves.clone(),
            disks: disks.to_vec(),
            inserted: 1,
            read: walk.text.is_some() && look,
            text: String::new(),
            machine_said: false,
            blank: false,
            flat: None,
            again: 0,
            moved: 0,
            frozen: false,
            spent: HashMap::new(),
            asked: Vec::new(),
            machine,
            said: walk.said,
            keyed: walk.keyed.clone(),
            keyboard: walk.keyboard,
            mouse: walk.mouse,
            paper: walk.paper,
            shown: walk.shown,
            fps,
            inputs: first.to_vec(),
            log: Vec::new(),
            next: 0,
            seen: VecDeque::new(),
            start: None,
            ran: false,
            last: first.iter().map(|p| (p.frame + p.hold) as i64).max(),
            before: None,
            from: 0,
            until: 0,
            change: 0.0,
            idle: 0.0,
        }
    }

    fn own(&self, grid: &Grid) -> bool {
        let cells = (grid.width * grid.height) as f64;
        let counts: Vec<usize> = self.machine.iter().map(|c| grid.cells.iter().filter(|&&v| v == *c).count()).collect();
        counts.iter().sum::<usize>() as f64 >= MACHINE * cells && counts.iter().copied().min().unwrap_or(0) as f64 >= EACH * cells
    }

    fn striped(&self, grid: &Grid) -> bool {
        let Some((x0, y0, x1, y1)) = self.paper else { return false };
        let mut counts: Vec<(u32, usize)> = Vec::new();
        for y in 0..grid.height {
            for (x, &c) in grid.row(y).iter().enumerate() {
                if !(x0 <= x && x < x1 && y0 <= y && y < y1) {
                    match counts.iter_mut().find(|e| e.0 == c) {
                        Some(e) => e.1 += 1,
                        None => counts.push((c, 1)),
                    }
                }
            }
        }
        let cells: usize = counts.iter().map(|e| e.1).sum();
        cells > 0 && counts.iter().filter(|e| e.1 as f64 >= STRIPES * cells as f64).count() >= 2
    }

    fn waiting(&self, grid: &Grid) -> bool {
        (!self.machine.is_empty() && self.own(grid)) || (self.paper.is_some() && self.striped(grid))
    }

    fn frames(&self, seconds: f64) -> i64 {
        (seconds * self.fps).round_ties_even() as i64
    }

    /// The newest grid at least `seconds` older than frame f.
    fn ago(&self, f: u64, seconds: f64) -> Option<Rc<Grid>> {
        let want = f as i64 - self.frames(seconds);
        let mut best = None;
        for (frame, g) in &self.seen {
            if *frame as i64 > want {
                break;
            }
            best = Some(g.clone());
        }
        best
    }

    /// Whether the walk ended where a program that never got going would: its last read of
    /// the screen was the machine's own text, the screen has been one flat colour for STILL
    /// seconds, or the picture hasn't changed at all for FROZEN seconds with IGNORED presses
    /// or more made into it.
    pub fn stuck(&self) -> bool {
        self.machine_said || self.blank || self.frozen
    }

    /// The report's `walk`: whether it ran, whether it is stuck, and its presses.
    pub fn report(&self) -> Value {
        json!({"ran": self.ran, "stuck": self.stuck(), "presses": self.log.iter().cloned().map(Value::Object).collect::<Vec<_>>()})
    }

    /// One sample: `grid` is what the measures read, `whole` the whole frame's when that is
    /// more (the striped border is looked for there), `text` reads the screen's text now.
    pub fn step(&mut self, f: u64, grid: &Rc<Grid>, whole: Option<&Grid>, text: &mut dyn FnMut() -> String) -> Vec<Press> {
        let (one, two) = (self.ago(f, 1.0), self.ago(f, 2.0));
        self.seen.push_back((f, grid.clone()));
        while (self.seen[0].0 as i64) < f as i64 - self.frames(3.0) {
            self.seen.pop_front();
        }
        // BLANK is all of it: every cell one colour.
        let flat = !grid.cells.is_empty() && grid.cells.iter().all(|&c| c == grid.cells[0]);
        self.flat = if flat { Some(self.flat.unwrap_or(f)) } else { None };
        let previous = if self.seen.len() > 1 { self.seen[self.seen.len() - 2].1.clone() } else { grid.clone() };
        if one.is_none() || differ(grid, &previous) > 0.0 {
            self.moved = f;
        }
        let fi = f as i64;
        if self.start.is_none() {
            if fi < self.frames(EARLIEST) {
                return Vec::new();
            }
            if fi < self.frames(LATEST) && self.waiting(whole.unwrap_or(grid)) {
                return Vec::new();
            }
            self.start = Some(f);
            self.ran = fi < self.frames(LATEST);
        }
        self.blank = self.flat.is_some_and(|fl| fi - fl as i64 >= self.frames(STILL));
        self.frozen = fi - self.moved as i64 >= self.frames(FROZEN)
            && self.log.iter().filter(|p| p["frame"].as_u64().unwrap_or(0) > self.moved).count() >= IGNORED;
        if self.log.len() >= MOST {
            return Vec::new();
        }
        if let Some(before) = self.before.clone() {
            // a press waiting for its verdict
            if fi >= self.from {
                let how = if self.shown { shown_apart(&before, grid) } else { differ(&before, grid) };
                self.change = self.change.max(how);
            }
            if fi < self.until {
                return Vec::new();
            }
            let mut took = self.change >= TOOK + self.idle;
            let mut reworded_ = false;
            if !took && self.read && !self.text.is_empty() {
                let now = text();
                took = reworded(&self.text, &now);
                reworded_ = took;
            }
            let last = self.log.last_mut().expect("a press made");
            if reworded_ {
                last.insert("reworded".into(), true.into());
            }
            last.insert("took".into(), took.into());
            last.insert("change".into(), float(round(self.change, 3)));
            if self.idle != 0.0 {
                last.insert("idle".into(), float(round(self.idle, 3)));
            }
            let (why, buttons, hold) = (
                last["why"].as_str().unwrap_or("").to_string(),
                last["buttons"].as_str().unwrap_or("").to_string(),
                last["hold"].as_u64().unwrap_or(0),
            );
            if took {
                // An answer that took is tried first again: a trainer asks its questions one
                // after another. Anything else starts the list over.
                let answer = why != "prompt" && ANSWERS.contains(&buttons.as_str());
                self.next = if answer && self.again < 2 { self.next } else { 0 };
                self.again = if answer { self.again + 1 } else { 0 };
                self.spent.clear();
            } else if why == "prompt" {
                *self.spent.entry((self.asked.clone(), (buttons, hold))).or_insert(0) += 1;
            } else {
                self.next = (self.next + 1) % self.moves.len();
            }
            self.before = None;
        }
        let since = fi - self.last.unwrap_or(self.start.expect("started") as i64);
        let settled = match (&one, &two) {
            (Some(o), Some(t)) => differ(grid, o) <= SETTLED && differ(grid, t) <= SETTLED,
            _ => false,
        };
        if !(settled && since >= self.frames(2.0)) && since < self.frames(PATIENCE) {
            return Vec::new();
        }
        if self.flat.is_some_and(|fl| fi - (fl as i64) < self.frames(LOADING)) {
            return Vec::new(); // a blank screen is a load more often than a question: wait it out
        }
        let mut why = if settled { "still" } else { "patience" };
        let (mut buttons, mut hold) = self.moves[self.next].clone();
        self.text = if self.read { text() } else { String::new() };
        self.machine_said = machine_text(&self.text, self.said);
        self.asked = if self.machine_said {
            Vec::new()
        } else {
            prompts(&self.text, &self.keyed, self.keyboard, self.mouse, &self.disks, self.inserted)
        };
        let mut tries: HashMap<&Move, usize> = HashMap::new();
        for m in &self.asked {
            let n = tries.entry(m).or_insert(0);
            *n += 1;
            if self.spent.get(&(self.asked.clone(), m.clone())).copied().unwrap_or(0) < *n {
                (buttons, hold) = m.clone();
                why = "prompt";
                break;
            }
        }
        let mut made = Vec::new();
        let mut at = f + 1;
        for step in buttons.split(',') {
            made.push(Press::new(at, step, hold));
            at += hold + GAP;
            if let Some(d) = step.split('+').find_map(|b| b.strip_prefix("d:")) {
                if let Ok(n) = d.parse() {
                    self.inserted = n;
                }
            }
        }
        self.inputs.extend(made.iter().cloned());
        let said: Vec<&str> = py_splitlines(&self.text).into_iter().map(py_strip).filter(|l| !l.is_empty()).collect();
        let said = said.join(" / ");
        let mut entry = Map::new();
        entry.insert("frame".into(), (f + 1).into());
        entry.insert("buttons".into(), buttons.into());
        entry.insert("hold".into(), hold.into());
        entry.insert("why".into(), why.into());
        entry.insert("took".into(), Value::Null);
        if !said.is_empty() {
            entry.insert("text".into(), said.chars().take(240).collect::<String>().into());
        }
        self.log.push(entry);
        let end = (made.last().expect("a step").frame + hold) as i64;
        self.last = Some(end);
        self.before = Some(grid.clone());
        self.change = 0.0;
        // On a system judged by what shows, what the screen did by itself in the seconds
        // before the press doesn't count for it (One-Way's menu cycling its title's colours).
        self.idle = if self.shown { self.seen.iter().map(|(_, g)| shown_apart(grid, g)).fold(0.0, f64::max) } else { 0.0 };
        self.from = end;
        self.until = end + self.frames(JUDGE);
        made
    }
}

impl Observer for Walker {
    fn observe(&mut self, f: u64, grid: &Rc<Grid>, whole: Option<&Grid>, text: &mut dyn FnMut() -> String) -> Vec<Press> {
        self.step(f, grid, whole, text)
    }

    fn wants_whole(&self) -> bool {
        self.paper.is_some()
    }
}

// -- walking again ----------------------------------------------------------------------------

/// Seconds more for a walk again on slower hardware: a true 1541 loads in a minute or more.
pub const RETRY_SECONDS: f64 = 120.0;

/// How far a walk got, to choose between two: not stuck first, then how many of its
/// presses took (batch.further).
pub fn further(report: &Value) -> (bool, usize) {
    let w = &report["walk"];
    let ran = crate::takes::truthy(w.get("ran"));
    let stuck = crate::takes::truthy(w.get("stuck"));
    let took = w["presses"].as_array().map_or(0, |p| p.iter().filter(|p| crate::takes::truthy(p.get("took"))).count());
    (ran && !stuck, took)
}

fn suffix_lower(path: &Path) -> String {
    path.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy().to_lowercase()))
}

/// Write a pin script under the work folder's scripts/ as Python does (a temporary name,
/// then renamed into place: batch jobs write it side by side).
fn write_pin(pin: &Path, script: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(pin.parent().expect("under scripts"))?;
    let tmp = pin.with_file_name(format!(
        "{}.{}.{:?}",
        pin.file_name().unwrap_or_default().to_string_lossy(),
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&tmp, crate::json::dumps(script, None))?;
    std::fs::rename(&tmp, pin)
}

/// For a walk that never got the program going (it never left the machine's loading screen,
/// or ended stuck), walk the dump once more with its system's retry options pinned (a true
/// 1541 for the C64) for RETRY_SECONDS longer, if it is a kind of dump they matter to
/// (batch.walk_again). `capture(folder, seconds, script)` runs that capture into a folder of
/// its own. Returns the report of the walk that got further, its frames left in `out` and
/// its walk noting how the other ended under "other"; a tie keeps the first.
pub fn walk_again(work: &Path, first: Value, path: &Path, out: &Path, seconds: f64, capture: &dyn Fn(&Path, f64, &Path) -> Value) -> Value {
    let Some(rules) = first["system"].as_str().and_then(walk_of) else { return first };
    let w = &first["walk"];
    let walked = w.as_object().is_some_and(|o| !o.is_empty());
    if !(first["ok"] == true && walked && !rules.retry.is_empty() && rules.retry_for.contains(&suffix_lower(path).as_str()))
        || !(!crate::takes::truthy(w.get("ran")) || crate::takes::truthy(w.get("stuck")))
    {
        return first;
    }
    let system = first["system"].as_str().unwrap_or_default().to_string();
    let pin = work.join("scripts").join(format!("retry-{system}.json"));
    let options = crate::json::object(rules.retry.iter().map(|(k, v)| (k.clone(), Value::from(v.as_str()))));
    if let Err(e) = write_pin(&pin, &json!({"options": options, "note": "a walk again: the first never got going"})) {
        eprintln!("walk again: can't write {}: {e}", pin.display());
        return first;
    }
    let side = out.with_file_name(format!("{}.again", out.file_name().unwrap_or_default().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&side);
    let again = capture(&side, seconds + RETRY_SECONDS, &pin);
    let again_walked = again.get("walk").is_some_and(|w| w.as_object().is_some_and(|o| !o.is_empty()));
    let (mut keep, other) = if again["ok"] == true && again_walked && further(&again) > further(&first) {
        let _ = std::fs::remove_dir_all(out);
        if side.is_dir() {
            let _ = std::fs::rename(&side, out);
        }
        (again, first)
    } else {
        let _ = std::fs::remove_dir_all(&side);
        (first, again)
    };
    let ow = &other["walk"];
    let opts = crate::json::object(rules.retry.iter().map(|(k, _)| {
        (k.clone(), other.get("recipe").and_then(|r| r.get("options")).and_then(|o| o.get(k)).cloned().unwrap_or(Value::Null))
    }));
    let note = json!({
        "ok": other["ok"] == true,
        "ran": ow.get("ran").cloned().unwrap_or(Value::Null),
        "stuck": ow.get("stuck").cloned().unwrap_or(Value::Null),
        "took": further(&other).1,
        "options": opts,
    });
    keep["walk"]["other"] = note;
    keep
}

/// Whether a capture ended on a screen asking for a joystick: a game that stopped at once
/// (`never ran`) or a walk that ended stuck there. Only for a system that can plug one in,
/// and only once (batch.wants_joystick).
pub fn wants_joystick(report: &Value) -> bool {
    let Some(system) = report["system"].as_str().and_then(crate::systems::get) else { return false };
    if system.joystick == 0 || crate::takes::truthy(report.get("recipe").and_then(|r| r.get("joystick"))) {
        return false;
    }
    let text = if report["ok"] != true {
        if report["error"] == "never ran" {
            report["text"].as_str().unwrap_or("").to_string()
        } else {
            String::new()
        }
    } else {
        let w = &report["walk"];
        if crate::takes::truthy(w.get("stuck")) {
            w["presses"].as_array().and_then(|p| p.last()).and_then(|p| p["text"].as_str()).unwrap_or("").to_string()
        } else {
            String::new()
        }
    };
    joystick_said(&text)
}

/// For a DOS game that stopped asking for a joystick, walk it once more with one plugged
/// in, keeping that report when it got further (batch.joystick_again).
pub fn joystick_again(work: &Path, first: Value, out: &Path, seconds: f64, capture: &dyn Fn(&Path, f64, &Path) -> Value) -> Value {
    if !wants_joystick(&first) {
        return first;
    }
    let system = first["system"].as_str().unwrap_or_default().to_string();
    let pin = work.join("scripts").join(format!("joystick-{system}.json"));
    if let Err(e) = write_pin(&pin, &json!({"joystick": true, "note": "walked again: the game asked for a joystick"})) {
        eprintln!("joystick again: can't write {}: {e}", pin.display());
        return first;
    }
    let side = out.with_file_name(format!("{}.again", out.file_name().unwrap_or_default().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&side);
    let mut again = capture(&side, seconds, &pin);
    if again["ok"] == true && (first["ok"] != true || further(&again) >= further(&first)) {
        let _ = std::fs::remove_dir_all(out);
        if side.is_dir() {
            let _ = std::fs::rename(&side, out);
        }
        if again.get("walk").is_some_and(|w| !w.is_null()) {
            let mut other = Map::new();
            other.insert("ok".into(), (first["ok"] == true).into());
            other.insert("joystick".into(), false.into());
            if first["ok"] != true {
                other.insert("error".into(), first["error"].clone());
            }
            again["walk"]["other"] = Value::Object(other);
        }
        return again;
    }
    let _ = std::fs::remove_dir_all(&side);
    first
}

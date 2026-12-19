//! The walker: presses its way through a computer game's intros and menus into play.
//!
//! A computer game (C64 first) waits on keys a pad's Start can't give: space past a crack intro,
//! fire held long enough to notice, Return after a typed answer, a number from a menu, F1 or F7,
//! N or Y to a question. The walker tries a short list of such moves, one at a time, reading the
//! screen between them:
//!
//! - A dump the core would start wrong is started by hand (Walk.boot): a C64 disk whose first
//!   program can't be loaded, which VICE's LOAD"*",8,1 takes, gets autostart turned off and the
//!   load of the first program that can be typed at READY (c64_boot); a tape image whose first
//!   program is a picture or an intro before the game gets that program stopped and the game
//!   loaded and run (t64_boot). The walker doesn't press until that is typed.
//! - It waits until the program runs: for EARLIEST (the screen is blank while the machine
//!   resets), then while MACHINE of the screen is in the machine's own colours and each of them
//!   covers EACH of it (the C64's READY and LOADING screen: blue in a light blue border; a
//!   game's menu all in that blue is not it), or while the border is striped (a Spectrum loading
//!   a tape: two colours or more, each on STRIPES of the border), up to LATEST. A key pressed
//!   while a game loads is typed into the keyboard buffer and spoils the RUN that starts it, a
//!   real 1541 load takes minutes, and Space stops a Spectrum's tape (BREAK).
//! - It presses when the screen has settled (no more than SETTLED of the grid changes over a
//!   second and over two), or when PATIENCE has gone by since the last press with nothing better
//!   to go on (a crack intro scrolls for ever).
//! - A press took when, within JUDGE of letting go, the screen came to differ from the one
//!   before the press in TOOK of the grid or more (on a system whose screens are mostly empty,
//!   TOOK of the cells showing something on either: a Spectrum game's first screen of play, a
//!   score and a ship on black, changed 5% of a title of stars and a logo; there TOOK more than
//!   the screen changed by itself in the seconds before, as a menu whose colours cycle does), or
//!   its text (below) was REWORDED. Then the list starts over from its first move (an N or Y
//!   that took is tried first again: a trainer asks one question after another); when it didn't,
//!   the next move is tried.
//! - It reads the screen's text from the machine's memory (Walk.text: the C64's screen RAM,
//!   found by matching it to the picture) and answers what it asks before going down the list
//!   (`prompts`): PRESS a key, F1 TO START, FIRE, Y/N, a name, a numbered menu, a START GAME
//!   line in a menu. A typed answer is its keys one after another, then Return.
//! - A flat screen (one colour) is waited out for LOADING before pressing: a fast loader blanks
//!   the screen while it reads the disk.
//! - It never decides it is in play: it stops after MOST presses. A press in play seldom does
//!   harm, while calling a moving title play stopped the walk on Zone 7's title (2026-12-15);
//!   telling the two apart is frame picking's job (design section 6).
//! - It is `stuck` when the program never got going: its last read was the machine's own text
//!   (READY, a load error), the screen stayed flat for STILL, or the picture froze for FROZEN
//!   with IGNORED presses made into it. The capture walks a stuck disk again with Walk.retry (a
//!   true 1541 for the C64).
//!
//! Every press is recorded as a script input (`run::Press`), so a walk is replayed by its recipe
//! without the walker. The design's general play policy (play.rs, phase 3) is for pads; this is
//! the per-system keyboard policy it leaves to each computer.
//!
//! How the text is read: each cell's ink is a 64-bit mask, and every candidate 1 KB of memory is
//! checked against the masks (`c64_text`), so a read costs microseconds.
//!
//! The patterns are fancy-regex's, for their lookaheads and backtracking. The recorded walks
//! were first made by Python's `re`, where `$` outside multi-line mode also matches before a
//! newline that ends the text, so it is written `(?=\n?\z)` here.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::{json, Map, Value};

use crate::json::{float, round};
use crate::library::Dump;
use crate::pick::{Observer, Press};
use crate::pixels::{Grid, Tally};

mod ask;
pub use ask::{disk_asked, prompts, side_number, spectrum};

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
/// On a walk that may end early (Walk.ends): how long the machine's prompt must wait unchanged
/// under nothing running for the walk to be over (READY_SECONDS), and any other screen of the
/// machine's (HUNG); how long a program must have left no word of the machine's on a screen in
/// the machine's colours to count as running (OWN_WORDS); how long a frozen screen, or a still
/// one after the last of MOST presses (still for QUIET first), is given before it is over.
/// None of 8,670 C64 walks kept a take from later than the last two allow (docs/c64-cost.md).
pub const READY_SECONDS: f64 = 10.0;
pub const HUNG: f64 = 30.0;
pub const OWN_WORDS: f64 = 3.0;
pub const SPENT: f64 = 20.0;
pub const QUIET: f64 = 5.0;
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
    /// DOS's text, read off the screen in the VGA card's font (dos::text).
    Dos,
    /// The Spectrum's, read off the screen in its ROM's font (zx::read).
    Zx,
}

/// What a boot starts a dump with: the options it pins and the presses it makes.
pub type Booted = (Vec<(String, String)>, Vec<Press>);

/// How a dump the core would start wrong is started: the core options to pin and the inputs
/// that start it.
pub type Boot = fn(&str, &[u8]) -> Option<Booted>;

/// A system's moves: (buttons, hold in frames), tried in order; the core options that make those
/// buttons the keys they stand for; the colours of the machine's own screen, shown while it
/// loads; how to read the screen's text from its memory; the core options to walk a dump again
/// with when it never got going, for the kinds of dump they matter to; and `paper`, the grid
/// cells (left, top, right, bottom) inside the border, whose border stripes while a tape loads.
#[derive(Clone, Debug)]
pub struct Walk {
    pub moves: Vec<Move>,
    pub options: Vec<(String, String)>,
    pub machine: Vec<u32>,
    pub text: Option<Reader>,
    pub retry: Vec<(String, String)>,
    /// The dumps (by suffix) those options change anything for.
    pub retry_for: Vec<&'static str>,
    pub paper: Option<(usize, usize, usize, usize)>,
    /// A press took by what changed of what shows (shown_apart), not of the grid.
    pub shown: bool,
    /// The machine's own text (machine_text), when not the C64's.
    pub said: &'static str,
    /// (K)EY words, best first (prompts).
    pub keyed: Vec<&'static str>,
    /// A menu's cursor is the keyboard's, never the joystick's (prompts).
    pub keyboard: bool,
    /// Moves tried first when a joystick is plugged in (System.joystick).
    pub joystick: Vec<Move>,
    /// A screen asking for a click gets one (prompts).
    pub mouse: bool,
    /// The walk may end before its length once nothing later could add a take (Walker.over).
    pub ends: bool,
    /// How to start a dump the core's own autostart would start wrong: given its name and bytes,
    /// the core options to pin and the inputs that start it, or None to leave it be.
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
            ends: false,
            boot: None,
        }
    }

    /// The walk for a dump with a joystick plugged in: its joystick moves first.
    pub fn plugged(&self) -> Walk {
        let mut w = self.clone();
        w.moves = self.joystick.iter().cloned().chain(self.moves.iter().cloned()).collect();
        w
    }

    /// Whether a screen is the machine's own: its text, with nothing on the screen outside the
    /// machine's colours (the C64's READY, a load's lines). No title, however still it stands. On
    /// the C64 so is a screen in those colours with next to nothing on it (a READY is too little
    /// for c64_text to find), and one with nothing on it in any.
    pub fn machine_screen(&self, text: &str, width: usize, rgb: &[u32]) -> bool {
        if self.said == DOS_SAID && crate::dos::banner(text) {
            return true;
        }
        let own = rgb.chunk_by(|a, b| a == b).all(|run| self.machine.contains(&run[0]));
        let cells = if self.text == Some(Reader::C64) { c64_cells(width, rgb) } else { None };
        own && machine_text(text, self.said) || cells.is_some_and(|n| n == 0 || own && n < SPARE)
    }
}

/// Under this many of the C64's cells drawn is next to nothing: a READY, what the walk typed
/// after it, a loader's one line.
const SPARE: usize = 40;

/// How many of the C64's characters have something drawn in them, leaving out the outermost, which
/// a narrowed border covers. None for a frame that isn't VICE's.
fn c64_cells(width: usize, rgb: &[u32]) -> Option<usize> {
    if width != 384 || rgb.len() != 384 * 272 {
        return None;
    }
    let (top, left) = (TOPS[0], 32);
    let back = background(rgb, width, top, left, 320);
    let drawn = |r: usize, c: usize| {
        (r * 8..r * 8 + 8).any(|y| {
            let at = (top + y) * width + left + c * 8;
            rgb[at..at + 8].iter().any(|&v| v != back)
        })
    };
    Some((1..24).flat_map(|r| (1..39).map(move |c| (r, c))).filter(|&(r, c)| drawn(r, c)).count())
}

/// The walks of the systems that have one.
pub fn walk_of(system: &str) -> Option<Walk> {
    match system {
        // Fire (b) is held half a second because some games (Dirk's Escape) miss a short
        // tap. N comes before Y: a trainer asks "unlimited lives (Y/N)?". The second joystick
        // (2:b, the C64's port 1) comes last: port 1 shares the keyboard's lines.
        "c64" => Some(Walk {
            machine: vec![0x4436A9, 0x8274E8], // VICE's blue screen in its light blue border
            text: Some(Reader::C64),
            // A load that never ran or fell back to READY is walked again on a true 1541:
            // slower (a disk load takes a minute or more), but some fast loaders need it.
            retry: vec![("vice_drive_true_emulation".into(), "enabled".into())],
            retry_for: vec![".d64", ".g64", ".d71", ".d81", ".m3u"],
            ends: true,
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
        // The 2026-12-11 run's keys, one at a time: Space (a title's "press space"), fire held
        // half a second (the Kempston's, on the pad's A: Fuse makes B Up), Enter (a menu's
        // start, RUN at BASIC's prompt), 1 (a menu's first choice, often the keyboard), 0 (a
        // menu's start, Sinclair fire), N and Y, A, 2. Fuse's full border is 32 pixels each side
        // and 24 above and below: grid cells 16 to 144 and 12 to 108 of the whole frame's 160 by
        // 120.
        "zx" => Some(Walk {
            paper: Some((16, 12, 144, 108)),
            shown: true,
            text: Some(Reader::Zx),
            said: crate::zx::BASIC_SAID,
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
        // DOS (docs/dos.md): Space and Enter (a title's "press any key", a menu's start), 1 (a
        // menu's first choice: often no sound, or the keyboard), Y and N, 2, then the right
        // arrow (ZZT starts a game paused until the player moves). Never Escape, which quits
        // more games than it skips intros. The text is read off the screen in the VGA card's
        // font (dos::text), and a prompt it names goes first: (C)OLOR, a menu's VGA.
        "dos" => Some(Walk {
            text: Some(Reader::Dos),
            said: DOS_SAID,
            keyed: vec!["VGA", "COLOR", "COLOUR", "KEYBOARD", "GAME", "PLAY", "START", "BEGIN"],
            keyboard: true,
            mouse: true,
            // With a joystick plugged in (a script's "joystick"): its calibration, the stick to
            // each corner and back to the middle, then button 1 (DOS Defender's "move joystick
            // around its full range, then center joystick and press button A", drawn in its own
            // font); then button 1 alone, a title's "press fire".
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
    Regex::new(p).expect("a pattern of the walker's")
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
/// The screen can sit in any 1 KB of memory, and the VIC registers that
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

/// Whether a screen's text changed more than typing into it would: in REWORDED of the places
/// either shows a character, and in a few lines' worth at least. A text screen that moves on (a
/// question answered, a page of an adventure) changes too few cells of the picture to count by
/// itself.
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
pub const C64_SAID: &str = r"(?m)\bREADY\.|SEARCHING FOR|^LOADING$|\?LOAD +ERROR|FILE NOT FOUND|PRESS PLAY ON TAPE|\?SYNTAX +ERROR|ACTION REPLAY V|DISK TURBO LOADER";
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

/// A BASIC error, which a program that failed leaves where the machine's words have scrolled off.
static C64_ERROR: LazyLock<Regex> = LazyLock::new(|| re(r"\?[A-Z' ]+ ERROR\b"));

/// Whether a screen's text ends at BASIC's prompt: nothing runs, and nothing will by itself.
fn at_ready(text: &str) -> bool {
    py_splitlines(text).into_iter().map(py_strip).rfind(|l| !l.is_empty()) == Some("READY.")
}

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
        Reader::Dos => crate::dos::text(rgb, width, height),
        Reader::Zx => crate::zx::read(rgb, width, height),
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

/// How to start a disk whose first program can't be loaded, which VICE's autostart (LOAD"*",8,1)
/// takes and crashes on: one that loads above the BASIC vectors and the stack ($0400 on) and
/// runs past the top of memory, so the load wraps round into the processor port at $0000 before
/// anything in it could take over. The Fall Guy's first file is the game's code, which a
/// one-block loader after it reads byte by byte; loaded, it runs from $FFA2 into page zero
/// (2026-12-15). One that loads lower may take over on the way (Mfla's first file, 68950 bytes
/// from $02BF, does). Autostart off, and LOAD"<the first program that can be loaded>",8,1 typed
/// at READY. None for any other dump, or when that program's name has a key the runner can't
/// type. A tape image whose game isn't its first program is started by t64_boot.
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

/// How to start a tape image whose first program isn't the game: one of several programs that
/// each start themselves (from $0801, BASIC's start), put on one tape by a cracker, where the
/// first program that is half the size of the biggest or more (the game, or its first part)
/// isn't the first on the tape. The one before it is a picture, docs or an intro; Super Off
/// Road's picture shows for ever, its processor spinning with interrupts off (2026-12-15), and a
/// tape's owner reset the machine and loaded on. With the tape image VICE presses play only for
/// its autostart, so that stays on: RUN/STOP held over STOPPED stops the RUN it types, then
/// LOAD, the next program on the tape (or LOAD"<its name>" when it is further on), Space to end
/// the wait on FOUND and RUN. None for any other tape, or when the game's name can't be typed or
/// names an earlier program too.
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
    let mut tally = Tally::default(); // a tie goes to the colour seen first, as in Python's Counter
    tally.add_all(&a.cells);
    tally.add_all(&b.cells);
    let bg = tally.most_common().map_or(0, |c| c.0);
    let (mut shown, mut changed) = (0u32, 0u32);
    for (&x, &y) in a.cells.iter().zip(&b.cells) {
        shown += u32::from((x != bg) | (y != bg));
        changed += u32::from(x != y); // differing cells are never both the background
    }
    if shown > 0 {
        changed as f64 / shown as f64
    } else {
        0.0
    }
}

// -- the walker ------------------------------------------------------------------------------

/// Fed every sample's grid in frame order by `observe`, which returns the presses to make
/// from the next frame on. `inputs` is the walk so far, as script inputs; `log`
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
    // Prompted presses that didn't take, each with the prompts it was one of: keyed by the
    // prompts and not the text, since a typed letter changes the text (a name field filling with
    // As). Cleared when a press takes.
    spent: HashMap<(Vec<Move>, Move), usize>,
    asked: Vec<Move>,
    machine: Vec<u32>,
    said: &'static str,
    keyed: Vec<&'static str>,
    keyboard: bool,
    mouse: bool,
    paper: Option<(usize, usize, usize, usize)>,
    shown: bool,
    ends: bool,
    /// Whether this is the walk on slower hardware (Walk.retry), which a load may keep still for
    /// longer than a walk that isn't: only an idle prompt ends it early.
    pub slow: bool,
    /// Nothing later can add a take: the walk ends here, not at its length.
    pub over: bool,
    // The machine's screen before the start, as text, and the frame it was first so; the frame
    // since which no word of the machine's has been on it; the frame the picture froze.
    words: (u64, String),
    own_words: Option<u64>,
    froze: Option<u64>,
    fps: f64,
    pub inputs: Vec<Press>,
    pub log: Vec<Map<String, Value>>,
    next: usize,
    seen: VecDeque<(u64, Rc<Grid>)>,
    start: Option<u64>,
    pub ran: bool,
    // The frame of the last press; the end of what the dump was started with, which the walker
    // doesn't press into (an NTSC C64's READY isn't seen as the machine's own).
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
            ends: walk.ends && look,
            slow: false,
            over: false,
            words: (0, String::new()),
            own_words: None,
            froze: None,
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

    /// Before the start, on the machine's own screen: whether a program is running there all the
    /// same (a text adventure in BASIC's colours has left none of the machine's words). Sets
    /// `over` when none will: the prompt idle, or on a walk that isn't `slow` any text hung.
    fn running(&mut self, f: u64, text: &mut dyn FnMut() -> String) -> bool {
        if !self.ends || f % self.frames(1.0).max(1) as u64 >= crate::run::SAMPLE {
            return false;
        }
        let now = text();
        if now.trim().is_empty() || machine_text(&now, self.said) || found(&C64_ERROR, &now) {
            self.own_words = None;
        } else {
            let since = *self.own_words.get_or_insert(f);
            if (f - since) as i64 >= self.frames(OWN_WORDS) {
                return true;
            }
        }
        if now != self.words.1 {
            self.words = (f, now);
            return false;
        }
        // What it was started with may still be typing (a tape stopped, then loaded by name).
        let same = f as i64 - (self.words.0 as i64).max(self.last.unwrap_or(0));
        let words = &self.words.1;
        self.over =
            !words.trim().is_empty() && (at_ready(words) && same >= self.frames(READY_SECONDS) || !self.slow && same >= self.frames(HUNG));
        false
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

    /// Whether the walk ended where a program that never got going would: its last read of the
    /// screen was the machine's own text, the screen has been one flat colour for STILL seconds
    /// (a fast loader's blank screen, a crash), or the picture hasn't changed at all for FROZEN
    /// seconds with IGNORED presses or more made into it (a loader hung on its picture; a still
    /// title no key leaves looks the same, and is only walked again for nothing). A walk that
    /// ran out of presses on a still screen isn't stuck.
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
            if fi < self.frames(LATEST) && self.waiting(whole.unwrap_or(grid)) && !self.running(f, text) {
                return Vec::new();
            }
            self.start = Some(f);
            self.ran = fi < self.frames(LATEST);
        }
        self.blank = self.flat.is_some_and(|fl| fi - fl as i64 >= self.frames(STILL));
        let ignored = self.log.iter().filter(|p| p["frame"].as_u64().unwrap_or(0) > self.moved).count() >= IGNORED;
        self.frozen = fi - self.moved as i64 >= self.frames(FROZEN) && ignored;
        self.froze = if self.frozen { self.froze.or(Some(f)) } else { None };
        if self.ends && !self.slow {
            let spent = self.frames(SPENT);
            // A screen that ignored IGNORED presses is given until it counts as frozen: a frozen
            // walk is walked again.
            let still = self.log.len() >= MOST
                && !ignored
                && fi - self.last.unwrap_or(0) >= spent
                && fi - self.moved as i64 >= spent + self.frames(QUIET);
            self.over = still || self.froze.is_some_and(|z| fi - z as i64 >= spent);
        }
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
            let asked = prompts(&self.text, &self.keyed, self.keyboard, self.mouse, &self.disks, self.inserted);
            if self.shown {
                spectrum(&self.text, asked)
            } else {
                asked
            }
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

    fn over(&self) -> bool {
        self.over
    }
}

// -- walking again ----------------------------------------------------------------------------

/// Seconds more for a walk again on slower hardware: a true 1541 loads in a minute or more.
pub const RETRY_SECONDS: f64 = 120.0;

/// How far a walk got, to choose between two: not stuck first, then how many of its
/// presses took (batch::further).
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
/// (batch::walk_again). `capture(folder, seconds, script)` runs that capture into a folder of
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
    // What the walk not kept cost, beside the kept one's own.
    if other["cpu"].is_object() && keep["cpu"].is_object() {
        keep["cpu"]["other"] = other["cpu"].clone();
    }
    keep
}

/// Whether a capture ended on a screen asking for a joystick: a game that stopped at once
/// (`never ran`) or a walk that ended stuck there. Only for a system that can plug one in,
/// and only once (batch::wants_joystick).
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

/// For a DOS game that stopped asking for a joystick (wants_joystick), walk it once more with
/// one plugged in (a script's "joystick", System.joystick), keeping that report when it got
/// further: it ran, and its walk got no less far (further). `capture(folder, seconds, script)`
/// runs that capture into a folder of its own.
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

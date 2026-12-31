//! Looking past a walk (System.explore): a computer game whose walk shows no play, or has no
//! title, is searched for them from the states the walk saved (docs/c64.md, "Looking past the
//! walk").
//!
//! The walk presses its way down one road. Here every screen it held is a place to start from,
//! and each is pressed on from with the keys its own words ask for, then with a list a person
//! would try: fire on both joysticks, space, Return, the function keys, a digit, Y and N, a
//! menu's other lines. What play is, is told as on the pads (search.rs, Answer), by either
//! joystick. An adventure typed at shows none of that: there play is a prompt that takes LOOK and
//! comes back (`parses`).
//!
//! `explored` decides the takes: gameplay from what the search found, and for a title every
//! screen the walk and the search held that isn't play, a crack intro or the machine's own.

use super::decide::{line_of, sparse, Asks, SHOWN};
use super::search::{played, wordy, Find, GOOD, SEARCHED, WATCH};
use super::*;
use crate::walk::{self, Move};

/// Finds followed at most, and the seconds each is played.
const FINDS: usize = 4;
/// What is typed on at an adventure's prompt after LOOK and N, for more of its pages: the things
/// held, the other ways, and a look about.
const COMMANDS: [&str; 6] = ["i\n", "s\n", "e\n", "w\n", "look\n", "examine\n"];
const FOLLOW: u64 = 24;
/// Looks at whether it plays on.
const LOOKS: u64 = 4;
/// Frames of the first look at whether a joystick does anything.
pub(super) const GLANCE: u64 = 24;
/// Frames a screen is given to settle after a press: at least, and at most; and at most while it
/// is blank or the machine's own, as a load leaves it.
pub(super) const SETTLE: (u64, u64) = (30, 180);
const LOADS: u64 = 1500;
/// ... which it has when this many samples running are alike.
pub(super) const ALIKE: usize = 3;
/// Two screens this far apart or more are two places.
pub(super) const ELSEWHERE: f64 = 0.20;
/// A screen that led to others waits this many turns for each,
const LED: usize = 6;
/// ... and one whose words changed, or that was come back to, is tried from the start again this
/// many times.
pub(super) const BACK: usize = 6;
/// Places the walk's line gives at most, the last ones.
const SEEDS: usize = 16;
/// Pokes a find's line gets.
const POKES: usize = 6;
/// Frames let go between the presses of one move.
const GAP: u64 = 10;
/// ... and one under this far from a screen of play is another moment of play.
pub(super) const LEVEL: f64 = 0.5;
/// Share of what a moving screen shows that is in another's colours for it to be the same one,
/// come round to elsewhere: a scroller, a swinging logo.
const KIN: f64 = 0.75;
/// Samples after a border's last change that it still counts as changing.
const RESTS: usize = 3;
/// Waits a blank screen gets, each of LOADS frames.
const WAITS: usize = 3;
/// ... until this many stayed blank: the rest get SOON only.
const VAIN: usize = 3;
pub(super) const SOON: u64 = 480;
/// Weight of the crackers' words (crack::weight) in memory that tells an intro by itself.
const CREWS: u32 = 4;
/// A screen this many screens down the road waits a turn longer for each (the Spectrum's).
const DEEP: usize = 4;
/// Boards followed at most when nothing plays.
const BOARDS: usize = 2;
/// Seconds of a walk that held no screen at all before a place is made there all the same.
pub(super) const RESTLESS: u64 = 4;
/// Characters drawn that fill a screen, of its 1,000 (litter).
const FULL: f64 = 800.0;
/// How a title was found that had been turned down as a crack's intro, and came back after play.
pub(super) const BACK_AGAIN: &str = "back after play";
/// Colours DOS's prompt shows at most, with what a game left above it.
const DOS_SHOWS: usize = 6;
/// Share of the characters drawn that are letters on a screen that says nothing, at most.
const UNREAD: f64 = 0.06;
/// Titles looked at on each line at most.
const LOOKED: usize = 12;

/// How a system is searched: what is pressed on a screen, and for how long in all.
pub(super) struct Ways {
    /// What is pressed on a screen after what its words ask for, in turn,
    pub(super) moves: &'static [(&'static str, u64)],
    /// ... and first on a page of words whose question can't be read.
    pub(super) pages: &'static [(&'static str, u64)],
    /// Frames a search runs at most over all its finds, and once it has found something.
    pub(super) budget: u64,
    pub(super) more: u64,
    /// The fire button of each of the system's hands.
    pub(super) fires: &'static [&'static str],
}

static C64: Ways = Ways { moves: &MOVES, pages: &PAGES, budget: 45_000, more: 9_000, fires: &["b", "2:b"] };

static APPLE: Ways =
    Ways { moves: &APPLE_MOVES, pages: &APPLE_PAGES, budget: 45_000, more: 9_000, fires: &["a", "k:space", "k:space", "k:space"] };

/// The ways of a system.
fn ways(system: &crate::systems::System) -> &'static Ways {
    if system.id == "apple2" {
        return &APPLE;
    }
    match system.font {
        "rom" => &spectrum::WAYS,
        "dos" => &pc::WAYS,
        _ => &C64,
    }
}

/// The fire button of a system's hand (falling back to hand 0).
pub(crate) fn fire_of(system: &crate::systems::System, hand: usize) -> &'static str {
    let fires = ways(system).fires;
    fires.get(hand).copied().unwrap_or(fires[0])
}

/// What is pressed on a C64's screen after what its words ask for, in turn.
const MOVES: [(&str, u64); 30] = [
    ("b", 20),
    ("k:space", 6),
    ("k:return", 6),
    ("k:f1", 6),
    ("k:f7", 6),
    ("down,b", 10),
    ("k:1", 6),
    ("k:f3", 6),
    ("k:f5", 6),
    ("2:b", 20),
    ("b+2:b", 20),
    ("2:up+2:left", 20),
    ("k:n", 6),
    ("k:y", 6),
    ("k:down,k:return", 6),
    ("k:1,k:return", 6),
    ("up,b", 10),
    ("right,b", 10),
    ("", 150),
    ("k:s,k:p,k:g,k:j,k:k", 6),
    ("k:a,k:return", 6),
    ("down,down,b", 10),
    ("b,b,b,b,b,b", 10),
    ("k:2", 6),
    ("2:down,2:b", 10),
    ("k:0", 6),
    ("k:b,k:c,k:d,k:e,k:l,k:m,k:t,k:x", 6),
    ("up+left", 20),
    ("2:up", 15),
    ("", 1500),
];

/// The same on an Apple II, which has no function keys: the joystick's buttons, the keys a title
/// or a menu takes, then the letters and digits a menu lists.
const APPLE_MOVES: [(&str, u64); 25] = [
    ("a", 20),
    ("k:space", 6),
    ("k:return", 6),
    ("b", 20),
    ("k:1", 6),
    ("k:n", 6),
    ("k:y", 6),
    ("k:a", 6),
    ("k:s", 6),
    ("k:p", 6),
    ("k:j", 6),
    ("k:k", 6),
    ("k:2", 6),
    ("k:1,k:return", 6),
    ("k:b", 6),
    ("k:g", 6),
    ("", 150),
    ("k:right", 6),
    ("k:right,k:return", 6),
    ("k:a,k:return", 6),
    ("k:n,k:return", 6),
    ("k:c,k:d,k:e,k:l,k:m,k:r", 6),
    ("k:3,k:4,k:5", 6),
    ("k:escape", 6),
    ("", 1500),
];

const APPLE_PAGES: [(&str, u64); 5] = [("k:space", 6), ("k:return", 6), ("k:n", 6), ("a", 20), ("k:y", 6)];

/// ... and first on a page of words: a trainer's.
const PAGES: [(&str, u64); 5] = [("k:space", 6), ("b", 20), ("k:n", 6), ("k:return", 6), ("k:y", 6)];

/// Where a search stands: the main line's state it left from, its own state and frame, the
/// presses between, the places they went through and the disk that is in.
#[derive(Clone)]
pub(super) struct At {
    pub(super) from: u64,
    pub(super) state: State,
    pub(super) frame: u64,
    pub(super) presses: Vec<Press>,
    pub(super) through: BTreeSet<usize>,
    pub(super) disk: usize,
}

pub(super) struct Place {
    ways: &'static Ways,
    pub(super) sig: Vec<u32>,
    pub(super) text: String,
    pub(super) last: At,
    /// Where it was first come to.
    pub(super) first: At,
    /// What led to it, tried on it first (a trainer asks one question after another), and what
    /// its words ask for.
    led_by: Option<Move>,
    pub(super) asks: Vec<Move>,
    pub(super) tried: usize,
    led: usize,
    pub(super) back: usize,
    pub(super) found: bool,
    pub(super) wordy: bool,
    pub(super) shows: bool,
    /// It never holds still.
    pub(super) moving: bool,
    /// Part of a crackers' intro, or led to by one while it moves: tried later.
    crew: bool,
    /// Blank, or the machine's own as it loads: only waited on.
    pub(super) dark: bool,
    /// The hand that moves something across on it, a step at a time, and whether it moves
    /// something else up or down too.
    pub(super) board: Option<(bool, usize)>,
    /// Whether it talks back was tried (spectrum.rs).
    pub(super) talked: bool,
    /// BASIC waited on it for an answer.
    pub(super) asked: bool,
    /// Cells of it that are a picture's (spectrum.rs).
    pub(super) drawn: usize,
    /// Other moments of the walk on it, looked at for play as well (spectrum.rs).
    pub(super) moments: Vec<At>,
}

impl Place {
    pub(super) fn new(ways: &'static Ways, sig: Vec<u32>, at: At, moving: bool, dark: bool) -> Place {
        Place {
            ways,
            sig,
            text: String::new(),
            first: at.clone(),
            last: at,
            led_by: None,
            asks: Vec::new(),
            tried: 0,
            led: 0,
            back: 0,
            found: false,
            wordy: false,
            shows: false,
            moving,
            crew: false,
            dark,
            board: None,
            talked: false,
            asked: false,
            drawn: 0,
            moments: Vec::new(),
        }
    }

    /// The turns a round on it takes.
    fn round(&self) -> usize {
        if self.dark {
            WAITS
        } else {
            usize::from(self.led_by.is_some())
                + self.asks.len()
                + self.ways.moves.len()
                + if self.wordy { self.ways.pages.len() } else { 0 }
        }
    }

    /// What its turn `t` presses.
    fn turn(&self, t: usize) -> (String, u64) {
        if self.dark {
            return (String::new(), GAP);
        }
        let pages: &[(&str, u64)] = if self.wordy { self.ways.pages } else { &[] };
        let rest = pages.iter().chain(self.ways.moves).map(|&(b, h)| (b.to_string(), h));
        self.led_by.iter().chain(&self.asks).cloned().chain(rest).nth(t).expect("a turn of the round")
    }
}

/// How far two screens show the same colours, leaving out each one's commonest.
fn kin(a: &[u32], b: &[u32]) -> f64 {
    let shares = |s: &[u32]| {
        let mut n: BTreeMap<u32, f64> = BTreeMap::new();
        s.iter().for_each(|&c| *n.entry(c).or_default() += 1.0);
        if let Some(most) = n.iter().max_by(|x, y| x.1.total_cmp(y.1)).map(|(&c, _)| c) {
            n.remove(&most);
        }
        let all: f64 = n.values().sum();
        n.values_mut().for_each(|v| *v /= all.max(1.0));
        n
    };
    let (a, b) = (shares(a), shares(b));
    a.iter().map(|(c, v)| v.min(*b.get(c).unwrap_or(&0.0))).sum()
}

/// A search over a walk's screens, kept between finds.
#[derive(Default)]
pub struct Quest {
    pub(super) places: Vec<Place>,
    /// Places of the walk's line not looked at yet, and those from before its title: a crack's
    /// intro and trainer, gone back to when nothing came of the rest.
    pub(super) fresh: Vec<usize>,
    pub(super) early: Vec<usize>,
    pub(super) title: u64,
    /// What the walk's title looks like (spectrum.rs).
    pub(super) front: Vec<u32>,
    seeded: bool,
    spent: u64,
    found: usize,
    boards: usize,
    /// Blank screens waited out for nothing.
    vain: usize,
    until: u64,
    disks: Vec<String>,
}

impl Quest {
    /// The frame the walk's title is on, 0 with none.
    pub fn past(&mut self, title: u64) {
        self.title = title;
    }

    pub fn new(disks: &[String]) -> Quest {
        Quest { disks: disks.to_vec(), ..Quest::default() }
    }
}

/// What a search over a walk's screens found: its line, and whether it is an adventure's page.
pub struct Played {
    pub find: Find,
    pub typed: bool,
}

/// How a screen looked after a press.
pub(super) enum Seen {
    /// Its signature, and whether it held still.
    Screen(Vec<u32>, bool),
    /// Still blank, or the machine's own with something running.
    Dark(Vec<u32>),
    /// The machine's own, with nothing running.
    Machine,
}

/// Whether a C64 waits at BASIC's prompt, by its memory: the cursor is on ($CC) and no line of a
/// program is being run ($3A).
fn at_prompt(ram: &[u8]) -> bool {
    ram.get(0xCC) == Some(&0) && ram.get(0x3A) == Some(&0xFF)
}

/// What may stand at a prompt that isn't an adventure's: a question with an answer of its own.
pub(super) static ASKED: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| {
    fancy_regex::Regex::new(r"HOW MANY|Y/N|\(J|NAME|NUMBER|PLAYER|TEAM|PASSWORD|CODE|LEVEL|CHOICE|REDO|READY|DISK|ERROR|\d")
        .expect("a pattern")
});

/// What an adventure says of a room, or to words it doesn't know.
pub(super) static ROOM: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| {
    let words = r"\b(?:YOU|I) (?:CAN|CAN ALSO) (?:SEE|GO)|\bYOU (?:ARE|AM) (?:IN|ON|AT|STANDING|BY|INSIDE|OUTSIDE)\b|\bYOU'RE (?:IN|ON|AT)\b|\b(?:I AM|I'M) (?:IN|ON|AT)\b|\bI (?:DON'T|DO NOT|CAN'T|CANNOT) (?:UNDERSTAND|KNOW|DO THAT)|\b(?:OBVIOUS|VISIBLE) (?:EXITS|ITEMS|OBJECTS)|\bEXITS? ?(?:ARE|:|LEAD)|\bWHAT (?:NOW|NEXT|SHALL I|SHOULD I|WILL YOU) ?(?:DO)?|\bTELL ME WHAT TO DO|\b(?:YOUR (?:ORDERS|COMMAND))\b|\b(?:ESTAS|ESTOY) (?:EN|ANTE|JUNTO)\b|\b(?:SALIDAS|QUE HAGO|TE ENCUENTRAS)\b|\b(?:DU BIST|ICH BIN) (?:IN|IM|AUF|AN|VOR)\b|\bAUSGAE?NGE\b|\b(?:TI TROVI|SEI IN|USCITE)\b";
    fancy_regex::Regex::new(words).expect("a pattern")
});

static CHOICE: std::sync::LazyLock<fancy_regex::Regex> =
    std::sync::LazyLock::new(|| fancy_regex::Regex::new(r"[\[(<]([A-Z0-9](?:/[A-Z0-9])*)[\])>]").expect("a pattern"));

/// A menu's line that starts the game, by the key before it ("B PLAY GAME", "F1 - START") or after
/// it ("START THE GAME  F1").
static STARTS: std::sync::LazyLock<[fancy_regex::Regex; 2]> = std::sync::LazyLock::new(|| {
    const GOES: &str = r"\b(?:PLAY|START|BEGIN|FINISH|RUN|LOAD|NEW|ONE|1) ?(?:THE )?(?:A )?(?:GAME|PLAYER|PLAY|NEW)?\b";
    [
        format!(r"(?m)^\W*(F[1357]|[A-Z0-9])(?:\W{{2,}}|[ .:=\-)>\]])\s*{GOES}"),
        format!(r"(?m)^\W*{GOES}.*?(?:\W{{2,}}|[:=\-(<\[])(F[1357]|[A-Z0-9])\W*$"),
    ]
    .map(|p| fancy_regex::Regex::new(&p).expect("a pattern"))
});

/// The keys a menu gives for starting the game.
pub(super) fn menu(text: &str) -> Vec<Move> {
    let text = text.to_uppercase();
    let found = STARTS.iter().flat_map(|r| r.captures_iter(&text).filter_map(Result::ok).map(|c| c[1].to_lowercase()).collect::<Vec<_>>());
    let mut out: Vec<Move> = Vec::new();
    for key in found {
        let m = (format!("k:{key}"), 6);
        if !out.contains(&m) && out.len() < 3 {
            out.push(m);
        }
    }
    out
}

/// The keys a question gives in brackets: [H]IGHSCORE OR [T]RAINER, (A/B).
pub(super) fn choices(text: &str) -> Vec<Move> {
    let text = text.to_uppercase();
    let found = CHOICE.captures_iter(&text).filter_map(Result::ok).flat_map(|c| c[1].split('/').map(str::to_lowercase).collect::<Vec<_>>());
    let keys: BTreeSet<String> = found.collect();
    keys.into_iter().take(4).map(|k| (format!("k:{k}"), 6)).collect()
}

/// The last line that says something, without the cursor.
pub(super) fn prompt(text: &str) -> String {
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("");
    line.trim_end_matches(['@', '_', ' ']).to_string()
}

pub(super) fn bytes(state: &State) -> Result<std::borrow::Cow<'_, [u8]>, Error> {
    state.bytes().map_err(|e| Error::Core(CoreError(e.to_string())))
}

impl<M: Machine> Session<M> {
    pub(super) fn back(&mut self, state: &State) -> Result<(), Error> {
        self.restore(&bytes(state)?)
    }

    /// The machine's state, written out: a search keeps hundreds. None where it has stopped, as a
    /// DOS game quits on a key and there is nothing left to save.
    pub(super) fn aside(&mut self) -> Result<Option<State>, Error> {
        let Ok(state) = self.core.save() else { return Ok(None) };
        self.spill.put(&state).map(Some).map_err(|e| Error::Other(format!("OSError: {e}")))
    }

    /// Whether the screen shows crackers' words, as an intro and a trainer's menu do; before the
    /// walk's title (`early`) it is enough that memory holds them.
    fn cracked(&mut self, early: bool) -> Result<bool, Error> {
        if !self.listens() {
            return Ok(false);
        }
        let s = self.screen(true)?;
        self.sampler.px = s.px;
        let (px, w, h) = (s.whole.expect("asked for whole"), s.width as usize, s.height as usize);
        let Some(ram) = self.core.ram() else { return Ok(false) };
        let weight = crate::crack::weight(crate::crack::said(ram));
        let said = weight > 0;
        Ok(early && weight >= CREWS
            || crate::crack::offered(&px, w, h).is_some()
            || said && !crate::crack::shown(ram, &px, w, h).is_empty())
    }

    /// An Apple II, whose text is read and whose screens are answered its own way.
    fn apple(&self) -> bool {
        self.system.id == "apple2"
    }

    pub(super) fn text(&self) -> String {
        screen_text(&self.core, walk::walk_of(self.system.id).and_then(|w| w.text))
    }

    /// Whether the machine's own screen is up, not a game's in its colours, or the stripes of a
    /// program that unpacks itself.
    fn owns(&mut self, sig: &[u32], machine: &[u32]) -> Result<bool, Error> {
        if self.sig_width().is_some_and(|w| probe::unpacking(sig, w)) {
            return Ok(true);
        }
        if self.system.font == "dos" {
            return Ok(sig_colours(sig) <= DOS_SHOWS && pc::at_prompt(&self.text()));
        }
        if !shows_machine(sig, machine) {
            return Ok(false);
        }
        let text = self.text();
        if walk::C64_ERROR.is_match(&text.to_uppercase()).unwrap_or(false) {
            return Ok(true);
        }
        let s = self.screen(true)?;
        self.sampler.px = s.px;
        let px = s.whole.expect("asked for whole");
        Ok(walk::walk_of(self.system.id).is_some_and(|w| w.machine_screen(&text, s.width as usize, &px)))
    }

    /// A signature's first and last column.
    fn border(&self, sig: &[u32]) -> Vec<u32> {
        let w = self.sig_width().unwrap_or(1).max(1);
        sig.chunks(w).flat_map(|row| [row[0], row[row.len() - 1]]).collect()
    }

    /// Run on until the screen holds still or its time is up: what it shows then, and the frames
    /// run. A blank screen or the machine's own, as a load leaves, is waited out for `loads`.
    fn rest(&mut self, machine: &[u32], loads: u64) -> Result<(Seen, u64), Error> {
        if self.reads_rom() {
            return self.rest_spectrum(loads);
        }
        let none = BTreeSet::new();
        let (mut n, mut alike, mut idle, mut restless) = (0, 0, 0, 0);
        let mut sig: Vec<u32> = Vec::new();
        loop {
            for k in 1..=SAMPLE {
                self.step(&none, k == SAMPLE)?;
            }
            n += SAMPLE;
            let now = self.sig()?;
            let empty = now.iter().all(|c| *c == now[0]);
            let own = self.owns(&now, machine)?;
            alike = if now == sig { alike + 1 } else { 0 };
            // A border that changes colour all the time is a load's, or a program's that unpacks
            // itself.
            let flickers = !sig.is_empty() && self.border(&now) != self.border(&sig);
            restless = if flickers { RESTS } else { restless.max(1) - 1 };
            sig = now;
            if own && n.is_multiple_of(30) {
                let over = self.system.font == "dos" || walk::at_ready(&self.text()) || self.apple() && walk::at_basic(&self.text());
                idle = if over { idle + 1 } else { 0 };
                if idle >= 3 {
                    return Ok((Seen::Machine, n));
                }
            }
            if empty || own {
                if n >= loads {
                    return Ok((Seen::Dark(sig), n));
                }
            } else if restless > 0 && n < loads.min(SOON) {
                continue;
            } else if n >= SETTLE.0 && alike >= ALIKE || n >= SETTLE.1 {
                return Ok((Seen::Screen(sig, alike >= ALIKE), n));
            }
        }
    }

    /// Whether a joystick does anything from a state, and which one plays.
    pub(super) fn plays_by(&mut self, state: &[u8]) -> Result<(bool, Option<usize>), Error> {
        let none = self.watch(state, "", GLANCE)?.pop();
        let mut any = Vec::new();
        for (h, hand) in self.system.hands.iter().enumerate() {
            for held in [hand[0], hand[2]] {
                let with = self.watch(state, held, GLANCE)?.pop();
                if with.zip(none.as_ref()).is_some_and(|(a, b)| a.data != b.data) {
                    any.push(h);
                    break;
                }
            }
        }
        if any.is_empty() {
            return Ok((false, None));
        }
        let a = self.answer_by(state, WATCH, &any)?;
        Ok((true, at_play(&a.value()).then_some(a.hand)))
    }

    /// The joystick that moves something across and something else up or down: a board's cursor,
    /// or a player who waits. A menu's only goes up and down, and a title goes on whatever is held.
    pub(super) fn boards(&mut self, state: &[u8]) -> Result<Option<(bool, usize)>, Error> {
        let Some(none) = self.glance(state, "")? else { return Ok(None) };
        for (h, hand) in self.system.hands.iter().enumerate() {
            let mut does = Vec::new();
            for held in hand {
                does.push(self.glance(state, held)?.map(|p| p.data).filter(|d| *d != none.data));
            }
            let mut ways: Vec<&Vec<u8>> = does.iter().flatten().collect();
            ways.sort();
            ways.dedup();
            let (across, down) = (does[..2].iter().any(Option::is_some), does[2..].iter().any(Option::is_some));
            // One thing whatever is held is a title going on.
            let all = does.iter().all(Option::is_some) && ways.len() == 1;
            if across && !all && (h == 0 || !self.types(state, h)?) {
                return Ok(Some((down && ways.len() > 1, h)));
            }
        }
        Ok(None)
    }

    /// The picture a first look ends on.
    fn glance(&mut self, state: &[u8], held: &str) -> Result<Option<super::search::Picture>, Error> {
        if self.reads_rom() {
            return self.end(state, held, GLANCE).map(Some);
        }
        Ok(self.watch(state, held, GLANCE)?.pop())
    }

    /// The places a walk's line gives: each screen it held for a second, at the last state of it.
    fn seed(&mut self, line: &Line, quest: &mut Quest) -> Result<(), Error> {
        let samples = line.samples.clone();
        let second = self.fps as u64;
        let mut held: Vec<(u64, usize)> = Vec::new();
        for (i, j) in stays(&samples) {
            let restless = samples[j].frame >= held.last().map_or(0, |h| h.0) + RESTLESS * second;
            if samples[j].frame - samples[i].frame >= second || restless {
                // Before the press that left it, after which nothing else would be taken.
                let (first, last) = (samples[i].frame, samples[j].frame);
                let mut left = line.pressed.range(first..=last).next_back().map(|(&f, _)| f);
                while let Some(f) = left.filter(|f| line.pressed.contains_key(&(f - 1))) {
                    left = Some(f - 1);
                }
                let before = |f: u64| line.states.range(first..f.max(first)).next_back().map(|(&f, _)| f);
                let state = left.and_then(before).or_else(|| before(last + 1));
                let at = state.and_then(|f| Some((f, *line.index.get(&(f / SAMPLE * SAMPLE))?)));
                let shows = |k: usize| samples[k].colours > 1;
                held.extend(at.filter(|&(f, k)| (k >= i || restless) && shows(k) && held.last().is_none_or(|h| h.0 < f)));
            }
        }
        let mut kept: Vec<(u64, usize)> = Vec::new();
        for (f, k) in held.into_iter().rev() {
            if kept.len() < SEEDS && kept.iter().all(|&(_, o)| apart(&samples[o].sig, &samples[k].sig) >= ELSEWHERE) {
                kept.push((f, k));
            }
        }
        for (f, k) in kept.into_iter().rev() {
            let disk = line.pressed.range(..=f).flat_map(|(_, b)| b).filter_map(|b| b.strip_prefix("d:")?.parse().ok()).next_back();
            let at = At {
                from: f,
                state: line.states[&f].clone(),
                frame: f,
                presses: Vec::new(),
                through: BTreeSet::new(),
                disk: disk.unwrap_or(1),
            };
            let list = if f < quest.title { &mut quest.early } else { &mut quest.fresh };
            list.push(quest.places.len());
            quest.places.push(Place::new(ways(self.system), samples[k].sig.clone(), at, false, false));
        }
        Ok(())
    }

    /// Search on over a walk's screens for the next one of play, and play on from it. With `reach`,
    /// once that is over, the furthest screen a joystick changed instead: a board or a table.
    pub fn quest(&mut self, main: &Line, quest: &mut Quest, reach: bool) -> Result<Option<Played>, Error> {
        let was = self.phase("search");
        let before = self.spent.get("search").copied().unwrap_or(0);
        let machine = self.machine_numbers();
        if !quest.seeded {
            quest.seeded = true;
            quest.until = ways(self.system).budget;
            if self.reads_rom() {
                self.seed_spectrum(main, quest)?;
            } else {
                self.seed(main, quest)?;
            }
        }
        let at = if reach {
            let rom = self.reads_rom().then(|| spectrum::furthest(quest));
            let left = |p: &&mut Place| p.board.is_some() && !p.found && !p.wordy;
            let k = match rom {
                Some(k) => k.map(|k| &mut quest.places[k]),
                None => quest.places.iter_mut().filter(left).max_by_key(|p| (p.board.map(|b| b.0), p.last.through.len())),
            }
            .filter(|_| quest.boards < BOARDS);
            k.map(|p| {
                quest.boards += 1;
                p.found = true;
                (if rom.is_some() { p.first.clone() } else { p.last.clone() }, p.board.map(|b| b.1))
            })
        } else if quest.found < FINDS {
            self.wander(quest, &machine)?
        } else {
            None
        };
        let out = match at {
            Some((at, hand)) => {
                quest.found += 1;
                let name = format!("{SEARCHED}{}", quest.found);
                let mut find = self.play_on(main, &name, at, hand)?;
                if reach && hand.is_none() {
                    // The line ends on the picture that is kept.
                    if spectrum::front(&self.text()) {
                        quest.spent += self.spent.get("search").copied().unwrap_or(0) - before;
                        quest.boards -= 1;
                        self.phase(was);
                        return self.quest(main, quest, reach);
                    }
                    find.share = 0.0;
                } else if hand.is_none() {
                    quest.found = FINDS; // an adventure has no other play
                }
                let now = self.spent.get("search").copied().unwrap_or(0) - before;
                if find.share >= GOOD {
                    quest.until = quest.until.min(quest.spent + now + ways(self.system).more);
                }
                Some(Played { find, typed: hand.is_none() })
            }
            None => None,
        };
        quest.spent += self.spent.get("search").copied().unwrap_or(0) - before;
        self.phase(was);
        Ok(out)
    }

    /// What a place shows now: its words, what they ask for, and whether it plays. A find is the
    /// state to play on from and the hand that plays, or no hand where a prompt takes words.
    fn look_at(&mut self, quest: &mut Quest, k: usize, at: &At) -> Result<Option<(At, Option<usize>)>, Error> {
        if self.reads_rom() {
            return self.look_spectrum(quest, k, at);
        }
        self.back(&at.state)?;
        self.step(&BTreeSet::new(), true)?;
        let (text, wordy) = (self.text(), self.wordy()?);
        let p = &mut quest.places[k];
        p.wordy = wordy;
        if p.text != text {
            if !p.moving && walk::reworded(&p.text, &text) && p.back < BACK {
                p.back += 1;
                p.tried = 0;
            }
            p.asks = menu(&text);
            let read = walk::prompts(&text, &walk::KEYED, false, false, &quest.disks, at.disk);
            if self.apple() {
                // The Apple II's own asks first: a catalog's programs, a prompt to type at.
                p.asks = walk::apple(&text, read);
            } else {
                p.asks.extend(read);
            }
            p.asks.truncate(8);
            for m in choices(&text) {
                if !p.asks.contains(&m) {
                    p.asks.push(m);
                }
            }
            if text.contains("RUN/STOP") || text.contains("RUNSTOP") {
                p.asks.push(("k:escape".into(), 6));
            }
            p.text = text;
        }
        if p.found {
            return Ok(None);
        }
        if wordy || ROOM.is_match(&p.text.to_uppercase()).unwrap_or(false) {
            let page = p.text.clone();
            if let Some(typed) = self.parses(at, &page)? {
                quest.places[k].found = true;
                return Ok(Some((typed, None)));
            }
        }
        if self.cracked(at.from < quest.title)? {
            quest.places[k].crew = true;
            return Ok(None);
        }
        let (any, hand) = self.plays_by(&bytes(&at.state)?)?;
        let p = &mut quest.places[k];
        p.shows |= any;
        if any && !wordy && hand.is_none() && (p.board.is_none() && p.tried.is_multiple_of(5)) {
            p.board = self.boards(&bytes(&at.state)?)?;
        }
        if wordy || hand.is_none() || p.text.lines().any(|l| l.trim() == "READY.") {
            return Ok(None);
        }
        // Port 1 types at BASIC's prompt, whatever letters that is drawn in.
        self.back(&at.state)?;
        if self.listens() && self.core.ram().is_some_and(at_prompt) {
            return Ok(None);
        }
        quest.places[k].found = true;
        Ok(Some((at.clone(), hand)))
    }

    /// The next screen of play, or None when the budget is spent.
    fn wander(&mut self, quest: &mut Quest, machine: &[u32]) -> Result<Option<(At, Option<usize>)>, Error> {
        let before = self.spent.get("search").copied().unwrap_or(0);
        let rom = self.reads_rom();
        while quest.spent + self.spent.get("search").copied().unwrap_or(0) - before < quest.until {
            // The walk's own screens first, the last one first.
            if let Some(k) = quest.fresh.pop() {
                let at = quest.places[k].last.clone();
                self.back(&at.state)?;
                self.step(&BTreeSet::new(), true)?;
                if self.reads_rom() && self.loads()? {
                    quest.places[k].dark = true;
                } else if self.owns(&quest.places[k].sig.clone(), machine)? {
                    quest.places[k].tried = usize::MAX;
                } else {
                    let more = std::mem::take(&mut quest.places[k].moments);
                    for at in std::iter::once(at).chain(more) {
                        if let Some(found) = self.look_at(quest, k, &at)? {
                            return Ok(Some(found));
                        }
                    }
                }
                continue;
            }
            let now = quest.spent + self.spent.get("search").copied().unwrap_or(0) - before;
            if now > quest.until / 2 && quest.found == 0 {
                quest.fresh.append(&mut quest.early);
            }
            let wait = |p: &Place| {
                if p.dark {
                    3 * p.tried
                } else {
                    p.tried + LED * (p.led + usize::from(p.crew)) + if rom { p.last.through.len() / DEEP } else { 0 }
                }
            };
            let left = (0..quest.places.len()).filter(|&k| quest.places[k].tried < quest.places[k].round() && !quest.early.contains(&k));
            let Some(k) = left.min_by_key(|&k| (wait(&quest.places[k]), std::cmp::Reverse(k))) else {
                if quest.early.is_empty() || quest.found > 0 {
                    break;
                }
                quest.fresh.append(&mut quest.early);
                continue;
            };
            let place = &mut quest.places[k];
            let mut at = place.last.clone();
            let (buttons, hold) = place.turn(place.tried);
            place.tried += 1;
            self.back(&at.state)?;
            for step in buttons.split(',') {
                let held = if step.is_empty() { BTreeSet::new() } else { keys(step) };
                if !step.is_empty() {
                    at.presses.push(Press::new(at.frame + 1, step, hold));
                }
                if let Some(d) = step.strip_prefix("d:").and_then(|d| d.parse().ok()) {
                    at.disk = d;
                }
                for _ in 0..hold {
                    self.step(&held, false)?;
                }
                for _ in 0..GAP {
                    self.step(&BTreeSet::new(), false)?;
                }
                at.frame += hold + GAP;
            }
            let (seen, n) = self.rest(machine, if quest.vain < VAIN { LOADS } else { SOON })?;
            at.frame += n;
            at.through.insert(k);
            let (sig, moving) = match seen {
                Seen::Machine => continue,
                Seen::Dark(sig) => {
                    let Some(state) = self.aside()? else { continue };
                    at.state = state;
                    let place = &mut quest.places[k];
                    if place.dark {
                        place.last = at;
                        quest.vain += usize::from(place.tried >= WAITS);
                    } else if quest.vain < VAIN {
                        place.led += 1;
                        quest.places.push(Place::new(ways(self.system), sig, at, false, true));
                    }
                    continue;
                }
                Seen::Screen(sig, still) => (sig, !still),
            };
            let Some(state) = self.aside()? else { continue };
            at.state = state;
            if quest.places[k].dark {
                quest.places[k].tried = WAITS;
            }
            // Words tell two menus apart where their pictures hardly differ.
            let text = if self.reads_rom() || self.apple() { self.text() } else { String::new() };
            let other = |p: &Place| !text.is_empty() && !(moving && p.moving) && walk::reworded(&p.text, &text);
            let same =
                |p: &Place| !p.dark && !other(p) && (apart(&p.sig, &sig) < ELSEWHERE || moving && p.moving && kin(&p.sig, &sig) >= KIN);
            let known = quest.places.iter().position(same);
            let here = match known {
                Some(j) if j != k => {
                    // Come back to with something done: a question answered, a mode chosen.
                    let p = &mut quest.places[j];
                    if at.through.contains(&j) && p.back < BACK {
                        p.back += 1;
                        p.tried = 0;
                        p.last = at;
                    }
                    continue;
                }
                Some(_) => {
                    quest.places[k].last = at.clone();
                    quest.places[k].moving |= moving;
                    k
                }
                None => {
                    quest.places[k].led += 1;
                    let mut place = Place::new(ways(self.system), sig, at.clone(), moving, false);
                    place.crew = moving && quest.places[k].crew;
                    place.led_by = (!moving && buttons.starts_with("k:")).then(|| (buttons.clone(), hold));
                    quest.places.push(place);
                    quest.places.len() - 1
                }
            };
            if let Some(found) = self.look_at(quest, here, &at)? {
                return Ok(Some(found));
            }
        }
        Ok(None)
    }

    /// Whether a page of words is an adventure's, whose prompt takes what is typed and comes back:
    /// the place after LOOK and N were typed there.
    pub(super) fn parses(&mut self, at: &At, page: &str) -> Result<Option<At>, Error> {
        let asks = |p: &str| p.is_empty() || p.len() > 32 || ASKED.is_match(&p.to_uppercase()).unwrap_or(true);
        let letters = |t: &str| t.chars().filter(char::is_ascii_alphabetic).count();
        // On an Apple II a page that says what to press, or to put a disk in, is no adventure's.
        let told = page.to_uppercase();
        if letters(page) < 20 || self.apple() && (told.contains("PRESS ") || told.contains("INSERT ")) {
            return Ok(None);
        }
        let mut now = at.clone();
        self.back(&at.state)?;
        let mut pages: Vec<String> = Vec::new();
        for typed in ["\n", "look\n", "n\n"] {
            for p in walk::typed(now.frame + 1, typed) {
                for f in now.frame + 1..p.frame + p.hold {
                    let held = if f >= p.frame { keys(&p.buttons) } else { BTreeSet::new() };
                    self.step(&held, false)?;
                }
                now.frame = p.frame + p.hold - 1;
                now.presses.push(p);
            }
            let (mut last, mut alike) = (String::new(), 0);
            for _ in 0..24 {
                for k in 1..=10 {
                    self.step(&BTreeSet::new(), k == 10)?;
                }
                now.frame += 10;
                let text = self.text();
                alike = if text == last { alike + 1 } else { 0 };
                last = text;
                if alike >= 5 {
                    break;
                }
            }
            if last.contains("REDO FROM")
                || last.to_uppercase().contains("INVALID")
                || asks(&prompt(&last))
                || self.system.font == "dos" && pc::at_prompt(&last)
                || pages.last().is_some_and(|p| prompt(p) != prompt(&last))
            {
                return Ok(None);
            }
            pages.push(last);
        }
        let room = ROOM.is_match(&pages[2].to_uppercase()).unwrap_or(false);
        let told = pages[1].to_uppercase().contains("LOOK") || pages[2].to_uppercase().contains("LOOK");
        let turns = told && pages[0] != pages[1] && pages[1] != pages[2];
        if !(turns || room) || letters(&pages[2]) < 60 {
            return self.parse_choice(at, page);
        }
        let Some(state) = self.aside()? else { return Ok(None) };
        now.state = state;
        Ok(Some(now))
    }

    /// A choice-menu text adventure whose bracketed single-letter options change the page.
    fn parse_choice(&mut self, at: &At, page: &str) -> Result<Option<At>, Error> {
        let letters = |t: &str| t.chars().filter(char::is_ascii_alphabetic).count();
        let opts = choices(page);
        if letters(page) < 60 || opts.len() < 2 {
            return Ok(None);
        }
        let mut now = at.clone();
        self.back(&at.state)?;
        let (btn, hold) = &opts[0];
        let p = Press::new(now.frame + 1, btn, *hold);
        for _f in now.frame + 1..p.frame + p.hold {
            self.step(&keys(&p.buttons), false)?;
        }
        now.frame = p.frame + p.hold - 1;
        now.presses.push(p);
        let (mut last, mut alike) = (String::new(), 0);
        for _ in 0..24 {
            for k in 1..=10 {
                self.step(&BTreeSet::new(), k == 10)?;
            }
            now.frame += 10;
            let text = self.text();
            alike = if text == last { alike + 1 } else { 0 };
            last = text;
            if alike >= 5 {
                break;
            }
        }
        if letters(&last) < 60
            || !walk::reworded(page, &last)
            || last.contains("REDO FROM")
            || last.to_uppercase().contains("INVALID")
            || walk::at_ready(&last)
        {
            return Ok(None);
        }
        let Some(state) = self.aside()? else { return Ok(None) };
        now.state = state;
        Ok(Some(now))
    }

    /// The line of a search's presses, played on from there: by a joystick, or a moment more of an
    /// adventure's page.
    fn play_on(&mut self, main: &Line, name: &str, at: At, hand: Option<usize>) -> Result<Find, Error> {
        let mut line = self.fork(main, at.from, name)?;
        line.pressed.retain(|&f, _| f <= at.from);
        for p in &at.presses {
            line.press(p.frame, &p.buttons, p.hold);
        }
        self.extend(&mut line, at.frame, None, None)?;
        let fps = self.fps as u64;
        let Some(hand) = hand else {
            // Only a page that speaks of a place has more behind other commands: a program that
            // asks for a number echoes them and asks again.
            self.back(&at.state)?;
            self.step(&BTreeSet::new(), true)?;
            let room = ROOM.is_match(&self.text().to_uppercase()).unwrap_or(false);
            let mut upto = at.frame + 2 * fps;
            for command in COMMANDS.iter().filter(|_| room) {
                let presses = walk::typed(upto + 1, command);
                for p in &presses {
                    line.press(p.frame, &p.buttons, p.hold);
                }
                upto = presses.last().map_or(upto, |p| p.frame + p.hold) + 4 * fps;
            }
            self.extend(&mut line, upto, None, None)?;
            return Ok(Find { line, from: at.frame, share: 1.0 });
        };
        let mut stick = Stick::new(self.fps, at.frame + 1, &self.system.hands[hand], ways(self.system).fires[hand]);
        let until = at.frame + FOLLOW * fps;
        self.extend(&mut line, until, Some(&mut stick), None)?;
        let mut on = 0;
        for k in 1..=LOOKS {
            let want = at.frame + k * FOLLOW * fps / (LOOKS + 1);
            if let Some(state) = line.states.range(want..).next().map(|(_, s)| s.clone()) {
                let state = bytes(&state)?;
                on += usize::from(at_play(&self.answer_by(&state, WATCH, &[hand])?.value()));
            }
        }
        Ok(Find { line, from: at.frame, share: on as f64 / LOOKS as f64 })
    }
}

/// Whether a screen's border was changing colour on sample `i`, as it does while a program loads
/// or unpacks itself.
pub(crate) fn flickers(samples: &[Sample], i: usize, width: usize) -> bool {
    let border = |s: &Sample| s.sig.chunks(width.max(1)).flat_map(|row| [row[0], row[row.len() - 1]]).collect::<Vec<u32>>();
    let at = border(&samples[i]);
    let off = |j: usize| samples.get(j).is_some_and(|s| 8 * at.iter().zip(border(s)).filter(|(a, b)| **a != *b).count() >= at.len());
    off(i + 1) && (i == 0 || off(i - 1))
}

/// Whether a screen is full of characters that say nothing, as a program is while it unpacks
/// into the screen's memory, or has the machine's own lines left on it. In two or three colours
/// with no letters drawn it is hardly ever a title: of 45 such screens one was (2026-12-19).
fn litter(facts: &Facts, own: bool) -> bool {
    let n = |k: &str| takes::num(facts, k).unwrap_or(0.0);
    let (glyphs, letters) = (n("glyphs"), n("letters"));
    let few = n("colours") <= 3.0;
    own && 5.0 * letters >= glyphs || few && (letters <= UNREAD * glyphs || glyphs >= FULL && (0.2..0.6).contains(&(letters / glyphs)))
}

/// The stretches of a line that stay one screen, moving or not: by samples, the first and last.
pub(super) fn stays(samples: &[Sample]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < samples.len() {
        let mut j = i;
        let goes_on = |j: usize| {
            apart(&samples[i].sig, &samples[j + 1].sig) < ELSEWHERE || differ(&samples[j].sig, &samples[j + 1].sig) <= probe::SAME
        };
        while j + 1 < samples.len() && goes_on(j) {
            j += 1;
        }
        out.push((i, j));
        i = j + 1;
    }
    out
}

/// Whether right or left moves anything: a menu over a moving picture only goes up and down. In
/// port 1 left has to: right and up are keys to the machine there, and left none.
fn crosses(moved: &Value) -> bool {
    let steps = |k: usize| moved["moved"][k][0].as_u64().unwrap_or(0);
    if moved["hand"] == 1 {
        return steps(1) > 1 && moved["moved"][1][1].as_u64().unwrap_or(0) > 1;
    }
    steps(0) + steps(1) > 0
}

/// Whether a screen that never holds still only went on a little out of step, whatever was held:
/// an intro, or a program that unpacks itself, that looks at the keys as it goes.
fn jolted(moved: &Value) -> bool {
    let m = |k: usize, i: usize| moved["moved"][k][i].as_f64().unwrap_or(0.0);
    let near = |i: usize, by: f64| (1..4).all(|k| (m(k, i) - m(0, i)).abs() <= by);
    let alone = moved["alone"].as_u64().unwrap_or(0);
    let port1_bleed =
        moved["hand"].as_u64() == Some(1) && alone >= 4 && m(0, 0) <= alone as f64 && near(0, 2.0) && near(1, 4.0) && near(2, 0.01);
    port1_bleed || alone >= WATCH / 2 && m(0, 2) >= 0.03 && near(0, 4.0) && near(1, 8.0) && near(2, 0.02)
}

/// Whether a joystick plays: it moves something, and not only up and down.
pub(crate) fn at_play(moved: &Value) -> bool {
    played(moved) && crosses(moved) && !jolted(moved)
}

/// How many colours a signature has.
fn sig_colours(sig: &[u32]) -> usize {
    sig.iter().collect::<BTreeSet<_>>().len()
}

/// Whether a signature shows the machine's own screen, by its colours.
fn shows_machine(sig: &[u32], machine: &[u32]) -> bool {
    !machine.is_empty() && sig.iter().filter(|c| machine.contains(c)).count() as f64 >= probe::MACHINES * sig.len() as f64
}

/// Plays with one joystick: a direction for a second and a half at a time, fire every half
/// second, and fire and Space alone when the picture has stopped.
struct Stick {
    fps: u64,
    start: u64,
    hand: &'static [&'static str; 4],
    fire: &'static str,
    next: u64,
    last: Option<Rc<Grid>>,
    still: u64,
    nudges: u64,
}

impl Stick {
    fn new(fps: u32, start: u64, hand: &'static [&'static str; 4], fire: &'static str) -> Stick {
        Stick { fps: fps as u64, start, hand, fire, next: start, last: None, still: 0, nudges: 0 }
    }
}

impl Observer for Stick {
    fn observe(&mut self, f: u64, grid: &Rc<Grid>, _whole: Option<&Grid>, _text: &mut dyn FnMut() -> String) -> Vec<Press> {
        let same = self.last.as_ref().is_some_and(|g| g.cells == grid.cells);
        self.still = if same { self.still + SAMPLE } else { 0 };
        self.last = Some(grid.clone());
        if f + 1 < self.start || f + 1 < self.next {
            return Vec::new();
        }
        if self.still >= 2 * self.fps {
            self.nudges += 1;
            self.still = 0;
            self.next = f + 1 + self.fps;
            return vec![Press::new(f + 1, if self.nudges.is_multiple_of(3) { "k:space" } else { self.fire }, 12)];
        }
        // Right twice as long as left, and up and down between.
        let turn = (f + 1 - self.start) / (self.fps * 3 / 2);
        let way = self.hand[[0, 3, 0, 2, 1][turn as usize % 5]];
        self.next = f + 1 + self.fps / 2;
        vec![Press::new(f + 1, way, self.fps / 2), Press::new(f + 1, self.fire, 8)]
    }
}

// -- deciding ----------------------------------------------------------------------------

/// Look past a walk whose takes show no play, or that has no title, for both. `sure` takes the
/// walk's word for the play it found and looks for no title: DOS's play answers the mouse as well
/// (Session::poke), and the titles found there were a board (Senet) and a game over (Zmiy).
#[allow(clippy::too_many_arguments)]
pub(super) fn explored(
    result: &mut Picked,
    mut lines: Lines,
    fps: u32,
    name: &str,
    oracle: &mut dyn Oracle,
    screens: &[(String, String)],
    machine: &[u32],
    width: Option<usize>,
    sure: bool,
) -> Result<(), Error> {
    if !oracle.explores() {
        return Ok(());
    }
    if sure && result.takes.iter().any(|t| t.kind == "snap") {
        return Ok(());
    }
    let (mut snaps, mut plays) = (0, 0);
    for t in result.takes.iter_mut().filter(|t| t.kind == "snap") {
        let Some(moved) = oracle.answer(&t.line, t.frame)? else { return Ok(()) };
        snaps += 1;
        plays += usize::from(at_play(&moved) && !wordy(&t.facts));
        t.facts.insert("moved".into(), moved);
    }
    let lacks = plays == 0 || plays * 2 < snaps;
    // Always populate `moved` on existing title takes and run `titles()` for non-DOS systems so
    // missed title screens are surfaced even when the walk already has playing snaps.
    // A title that plays is the game's first screen of play.
    for t in result.takes.iter_mut().filter(|t| t.kind == "title" && t.line != "loading") {
        if let Some(moved) = oracle.answer(&t.line, t.frame)? {
            t.facts.insert("moved".into(), moved);
        }
    }
    let mut found: Vec<Take> = Vec::new();
    let mut rejects: Vec<Take> = Vec::new();
    let mut ends: Vec<(String, u64)> = vec![(name.to_string(), u64::MAX)];
    let mut reach = false;
    let playing = |t: &&Take| t.kind == "snap" && t.facts.get("moved").is_some_and(at_play);
    if let Some(f) = result.takes.iter().filter(playing).map(|t| t.frame).min() {
        ends[0].1 = f;
    }
    // Where the walk's own title is, unless that is play.
    let title = result.takes.iter().find(|t| t.kind == "title" && !t.facts.get("moved").is_some_and(at_play)).map_or(0, |t| t.frame);
    loop {
        let next = if lacks { oracle.explore(reach, title)? } else { None };
        let Some((line, samples, from, share, typed)) = next else {
            if !lacks || reach || !found.is_empty() {
                break;
            }
            reach = true;
            continue;
        };
        lines.push((line.clone(), samples.clone()));
        let starts = samples[0].frame;
        ends.push((line.clone(), from));
        let mut every = takes::judged(None, &[], &[(&line, &samples)], fps, &BTreeMap::from([(line.clone(), from.saturating_sub(1))]));
        // A player who stands still is still at play: the joystick is asked instead.
        // So is one on a black sky with little on it.
        every.retain(|c| !width.is_some_and(|w| flickers(&samples, c.index, w)));
        for c in &mut every {
            let sparse = sparse(&c.facts);
            let transition = takes::mid_transition(&samples, c.index);
            c.reasons.retain(|r| *r != "still" && !(sparse && (*r == "blank" || (*r == "fade" && !transition))));
        }
        let mut walk = Walk::new(&lines, fps, screens, false);
        walk.asks = if typed || reach { Asks::Nothing } else { Asks::Play };
        walk.most_snaps = found.len() + takes::PER_SOURCE;
        walk.pokes = POKES;
        walk.sparse = !typed;
        walk.snaps = found;
        if typed {
            walk.pages(oracle, &line, &samples, from, 2 * fps as u64)?;
        } else {
            walk.snaps(oracle, &every)?;
            if !reach && !walk.snaps.iter().any(|t| t.line == line) {
                spectrum::plain(&mut walk, oracle, &line, &samples, from)?;
            }
        }
        for t in walk.snaps.iter_mut().filter(|t| t.line == line) {
            t.facts.insert("plays_on".into(), float(round(share, 2)));
            if reach {
                t.facts.insert("board".into(), true.into());
            }
            if typed {
                t.facts.insert("typed".into(), true.into());
            } else if let Some(moved) = oracle.answer(&t.line, t.frame)? {
                t.facts.insert("moved".into(), moved);
            }
        }
        // A board that no joystick changes anything on is a page after all.
        let dead = |t: &Take| t.facts.get("moved").is_some_and(|m| (0..4).all(|k| m["moved"][k][1] == 0));
        // Nor is a question BASIC waits at, or the title come back to.
        let asked = |t: &Take| !reach && t.facts.get("moved").is_some_and(|m| m["asks"] == true || m["front"] == true);
        let sigs: Vec<Vec<u32>> =
            result.takes.iter().filter(|t| t.kind == "title").map(|t| line_of(&lines, &t.line)[t.index].sig.clone()).collect();
        let rom = |t: &Take| typed || t.facts.get("moved").is_some_and(|m| m["slow"] == true);
        // ... or the one colour left when a screen is cleared.
        let bare = |t: &Take| reach && typed && samples[t.index].colours < 2;
        let shown = |t: &Take| reach && rom(t) && sigs.iter().any(|s| apart(s, &samples[t.index].sig) < takes::VARIETY);
        walk.snaps.retain(|t| t.line != line || !(reach && dead(t) || asked(t) || bare(t) || shown(t)));
        if from <= starts && walk.snaps.iter().any(|t| t.line == line) {
            // The walk itself was in play there.
            ends[0].1 = ends[0].1.min(from.saturating_sub(2 * fps as u64));
        }
        (found, rejects) = (walk.snaps, [rejects, walk.rejects].concat());
    }
    let on = |t: &Take| t.facts.get("plays_on").and_then(Value::as_f64).unwrap_or(0.0);
    let kept: BTreeSet<String> = result.takes.iter().map(|t| t.id().to_string()).collect();
    found.retain(|t| !kept.contains(t.id()));
    spectrum::unlike_titles(&mut found, &result.takes, &lines);
    // A Spectrum's page of words that moves comes after its picture of play.
    let page = |t: &Take| t.facts.get("moved").is_some_and(|m| m["slow"] == true) && wordy(&t.facts);
    found.sort_by(|a, b| page(a).cmp(&page(b)).then(on(b).total_cmp(&on(a))));
    found.truncate(takes::SNAPS);
    if !sure {
        titles(result, &lines, fps, &ends, &found, oracle, screens, machine, width)?;
    }
    let (front, back): (Vec<Take>, Vec<Take>) = found.into_iter().partition(|t| on(t) > 0.0);
    let first = result.takes.iter().position(|t| t.kind == "snap").unwrap_or(result.takes.len());
    result.takes.splice(first..first, front);
    result.takes.extend(back);
    let mut told: BTreeSet<String> = result.takes.iter().map(|t| t.id().to_string()).collect();
    result.rejects.retain(|t| !told.contains(t.id()));
    told.extend(result.rejects.iter().map(|t| t.id().to_string()));
    for t in rejects {
        if told.insert(t.id().to_string()) {
            result.rejects.push(t);
        }
    }
    if !sure {
        let moves = |t: &Take| t.facts.get("moved").is_some_and(at_play);
        fallback::rescue_snaps(result, &lines, oracle, &moves)?;
        fallback::title_fallback(result, &lines, oracle, screens)?;
        let promoted: BTreeSet<String> = result.takes.iter().map(|t| t.id().to_string()).collect();
        result.rejects.retain(|t| !promoted.contains(t.id()));
        for kind in ["title", "snap"] {
            for (rank, t) in result.takes.iter_mut().filter(|t| t.kind == kind).enumerate() {
                t.rank = rank + 1;
            }
        }
    }
    Ok(())
}

/// The other screens a title may be: every one the walk held, and each find's presses held on the
/// way to play, that isn't the machine's, a crack intro's, or play. The title there was stays
/// first, unless it plays.
#[allow(clippy::too_many_arguments)]
fn titles(
    result: &mut Picked,
    lines: &Lines,
    fps: u32,
    ends: &[(String, u64)],
    found: &[Take],
    oracle: &mut dyn Oracle,
    screens: &[(String, String)],
    machine: &[u32],
    width: Option<usize>,
) -> Result<(), Error> {
    let sig = |t: &Take| line_of(lines, &t.line)[t.index].sig.clone();
    // A joystick moves a title's logo or turns a loading picture's page too: a title is play only
    // when it looks like the play found.
    let moves = |t: &Take| t.facts.get("moved").is_some_and(at_play);
    let play: Vec<Vec<u32>> = found.iter().chain(result.takes.iter().filter(|t| t.kind == "snap" && moves(t))).map(sig).collect();
    let plays = |t: &Take| moves(t) && (t.kind == "snap" || play.iter().any(|p| apart(p, &sig(t)) < LEVEL));
    let seen: Vec<Vec<u32>> = play.iter().cloned().chain(result.takes.iter().filter(|t| t.kind == "title").map(sig)).collect();
    let mut kept: Vec<Take> = Vec::new();
    let some = result.takes.iter().any(|t| t.kind == "title" && !plays(t));
    for (restless, (name, end)) in [false, true].iter().flat_map(|r| ends.iter().map(move |e| (*r, e))) {
        if restless && (some || !kept.is_empty()) {
            break;
        }
        let samples = line_of(lines, name);
        let upto = samples.partition_point(|s| s.frame <= *end);
        let mut looked = 0;
        let shown = if restless {
            // Screens that flicker or move, the last ones first; pick the most settled frame in each run.
            let long = |&(i, j): &(usize, usize)| samples[j].frame - samples[i].frame >= fps as u64;
            let all = stays(&samples[..upto]).into_iter().rev().filter(long);
            all.filter_map(|(i, j)| {
                let best = (i..=j)
                    .filter(|&k| !samples[k].blank_title() && !takes::mid_transition(samples, k) && samples[k].diff < 0.30)
                    .min_by(|&a, &b| samples[a].diff.total_cmp(&samples[b].diff))?;
                Some((best, samples[j].frame - samples[i].frame))
            })
            .take(LOOKED)
            .collect()
        } else {
            let s = probe::shown(&samples[..upto], fps);
            if s.is_empty() && !some && kept.is_empty() {
                probe::shown(&samples[..upto], (fps / 2).max(1))
            } else {
                s
            }
        };
        for (index, held) in shown {
            let s = &samples[index];
            let near = |o: &[u32]| apart(o, &s.sig) < takes::VARIETY;
            let own = width.is_some_and(|w| probe::unpacking(&s.sig, w) || flickers(samples, index, w));
            if own
                || takes::mid_transition(samples, index)
                || s.colours < 2
                || seen.iter().any(|o| near(o))
                || kept.iter().any(|t| near(&sig(t)))
                || looked >= LOOKED
            {
                continue;
            }
            looked += 1;
            let mut facts = oracle.look(name, s.frame)?;
            facts.insert("bg".into(), float(s.bg));
            facts.insert("detail".into(), float(s.detail));
            facts.insert("colours".into(), s.colours.into());
            facts.insert("diff".into(), float(s.diff));
            facts.insert("held".into(), float(held as f64 / fps as f64));
            facts.insert("alone".into(), true.into());
            if litter(&facts, probe::machines(s, machine))
                || !judge(&facts, "title", screens).is_empty()
                || oracle.emptied(name, index).is_some()
            {
                continue;
            }
            let Some(moved) = oracle.answer(name, s.frame)? else { continue };
            if at_play(&moved) {
                continue;
            }
            facts.insert("moved".into(), moved);
            kept.push(Take {
                kind: "title",
                line: name.clone(),
                index,
                frame: s.frame,
                how: Some(SHOWN.into()),
                score: None,
                moving: None,
                parts: None,
                source: None,
                facts,
                rank: 0,
                reasons: Vec::new(),
            });
        }
    }
    let still_clean = |t: &Take| {
        takes::num(&t.facts, "diff").unwrap_or(1.0) <= 0.01 && t.facts.get("moved").and_then(|m| m["alone"].as_u64()).unwrap_or(0) == 0
    };
    let score = |t: &Take| {
        let base = takes::title_score(&t.facts);
        if still_clean(t) {
            base + 0.5
        } else {
            base
        }
    };
    kept.retain(|t| spectrum::named(t, fps));
    kept.sort_by(|a, b| score(b).total_cmp(&score(a)).then(a.frame.cmp(&b.frame)));
    let first_walk_snap = found
        .iter()
        .chain(result.takes.iter().filter(|t| t.kind == "snap" && moves(t)))
        .filter(|t| t.line == "walk")
        .map(|t| t.frame)
        .min()
        .unwrap_or(u64::MAX);
    let (pre_k, post_k): (Vec<Take>, Vec<Take>) = kept.into_iter().partition(|k| k.line != "walk" || k.frame <= first_walk_snap);
    let mut kept = [pre_k, post_k].concat();
    let there: BTreeSet<String> = result.takes.iter().chain(found).map(|t| t.id().to_string()).collect();
    kept.retain(|t| !there.contains(t.id()));
    let had: Vec<Take> = result.takes.iter().filter(|t| t.kind == "title").cloned().collect();
    result.takes.retain(|t| t.kind != "title");
    let animated = |t: &Take| t.facts.get("moved").and_then(|m| m["alone"].as_u64()).unwrap_or(0) > 0;
    let demote = |t: &Take| {
        plays(t)
            || animated(t)
            || fallback::demote_sparse_had(t, &kept)
            || (moves(t) && kept.iter().any(|k| k.frame < t.frame && !animated(k)))
            || (t.how.as_deref() == Some("screen that stayed")
                && kept.iter().any(|k| {
                    k.frame < t.frame
                        && takes::num(&k.facts, "diff").unwrap_or(1.0) <= 0.05
                        && k.facts.get("moved").and_then(|m| m["alone"].as_u64()).unwrap_or(0) == 0
                }))
    };
    let (late, first): (Vec<Take>, Vec<Take>) = had.into_iter().partition(demote);
    if first.is_empty() && kept.is_empty() && late.is_empty() {
        kept.extend(fallback::own_title(result, lines, fps, &moves));
    }
    kept.truncate(takes::TITLES_SHOWN.saturating_sub(first.len() + late.len()));
    let all = first.into_iter().chain(kept).chain(late);
    result.takes.splice(0..0, all);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(moves: Vec<Move>) -> Vec<String> {
        moves.into_iter().map(|m| m.0).collect()
    }

    #[test]
    fn test_a_menus_line_that_starts_the_game() {
        assert_eq!(pressed(menu("A  INSTRUCTIONS\nB  PLAY THE GAME\nF1 - START")), ["k:b", "k:f1"]);
        assert_eq!(pressed(menu("START THE GAME ... F3")), ["k:f3"]);
        assert!(menu("A LONG TIME AGO\nTHE GAME WAS LOST").is_empty());
    }

    #[test]
    fn test_the_keys_a_question_gives_in_brackets() {
        assert_eq!(pressed(choices("[H]IGHSCORESAVER OR [T]RAINERS ?")), ["k:h", "k:t"]);
        assert_eq!(pressed(choices("PLAY HIGHSCORE OR TRAINER GAME [H/T] ?")), ["k:h", "k:t"]);
        assert!(choices("(C) 1987 [SPACE]").len() <= 1);
    }

    #[test]
    fn test_play_by_what_each_direction_moves() {
        let on = |moved: [(u64, u64, f64); 4], alone: u64, hand: u64| {
            at_play(&json!({"moved": moved.map(|(s, p, a)| json!([s, p, a])), "alone": alone, "hand": hand}))
        };
        let still = (0, 0, 0.0);
        assert!(on([(90, 80, 0.01), (90, 80, 0.01), still, still], 95, 0));
        assert!(!on([still, still, (90, 80, 0.01), (90, 80, 0.01)], 95, 0), "a menu");
        // Typed into a page by port 1, whose right and up are keys.
        assert!(!on([(59, 20, 0.2), still, (59, 20, 0.2), still], 0, 1));
        // An intro, put a little out of step by any of them; a player does the same on little of it.
        assert!(!on([(94, 79, 0.139), (93, 78, 0.133), (94, 79, 0.139), (93, 78, 0.139)], 95, 0));
        assert!(on([(95, 95, 0.002), (95, 94, 0.002), (95, 95, 0.002), (94, 95, 0.002)], 95, 0));
        // Port 1 keyboard bleed on an animated loop: all four directions perturb similarly.
        assert!(!on([(4, 12, 0.024), (4, 12, 0.024), (4, 12, 0.024), (4, 12, 0.024)], 10, 1));
    }

    #[test]
    fn test_litter_on_a_screen_is_no_title() {
        let drawn = |glyphs: u64, letters: u64, colours: u64| {
            let facts = json!({"glyphs": glyphs, "letters": letters, "colours": colours});
            litter(facts.as_object().expect("a map"), false)
        };
        assert!(drawn(464, 0, 2), "stripes");
        assert!(drawn(722, 14, 3), "a program as it unpacks");
        assert!(drawn(953, 380, 2), "the same in letters");
        assert!(!drawn(230, 170, 2), "a page of words");
        assert!(!drawn(464, 0, 9), "a picture");
    }

    #[test]
    fn test_what_an_adventure_says() {
        let room = |t: &str| ROOM.is_match(t).expect("a pattern");
        assert!(room("YOU ARE STANDING IN A VILLAGE HUT") && room("WHAT NOW?") && room("I DON'T UNDERSTAND THAT"));
        assert!(!room("PRESS FIRE TO START"));
        assert!(ASKED.is_match("HOW MANY PLAYERS").expect("a pattern") && !ASKED.is_match("WHAT NOW?").expect("a pattern"));
    }
}

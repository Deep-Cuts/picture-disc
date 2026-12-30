//! Looking for play behind menus, name entry and story pages (System.search): a pad game whose
//! takes show no play is searched from its title's state for presses that lead to a screen that
//! answers the pad as play does (docs/gb.md).
//!
//! What tells play from a menu is how a held direction goes on (`Session::answer`): from one
//! state the screen is run on with nothing held and with each direction held. A menu's cursor
//! jumps and stays; a player, a sight or a scrolling level moves nearly every frame.
//!
//! The search (`Hunt`) keeps the screens it has reached, each with a state, and presses on from
//! the one tried least, newest first: A, Start, then the ways out of a menu of options or a name
//! entry. A press that stays on a screen goes on from where it left it, so a name fills up and a
//! cursor moves along. Everything is drawn from the game's own answers and fixed numbers, so a
//! search runs the same way each time, and what it found is a line with presses like any other.

use super::decide::Asks;
use super::*;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::{Read, Write};

/// Frames a direction is held for while the screen is watched.
pub const WATCH: u64 = 96;

/// How a screen goes on with a direction held, against nothing held from the same state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moved {
    /// Frames on which something the key changed changed again.
    pub steps: usize,
    /// Different places (the box round all the key changed) over those frames.
    pub places: usize,
    /// The share of the screen the key changed, at its most.
    pub area: f64,
}

/// What each of right, left, down and up does from a state, and how much moves with none held.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub moved: [Moved; 4],
    /// Which of the system's hands it was asked by (System.hands).
    pub hand: usize,
    /// Frames that differ from the one before with nothing held.
    pub alone: usize,
    /// Told as on a machine whose games may move a step every few frames (the Spectrum's BASIC).
    pub slow: bool,
    /// BASIC waits there for a line to be typed.
    pub asks: bool,
}

/// A key moves something when this many frames of WATCH change what it changed,
const STEPS: usize = 16;
/// ... over this many places,
const PLACES: usize = 16;
/// ... or with this share of the screen changed, a scroll's.
const SCROLLS: f64 = 0.25;
/// The same where a game may be slow.
const SLOW_STEPS: usize = 6;
const SLOW_PLACES: usize = 5;

impl Moved {
    fn plays(&self, slow: bool) -> bool {
        let (steps, places) = if slow { (SLOW_STEPS, SLOW_PLACES) } else { (STEPS, PLACES) };
        self.steps >= steps && (self.places >= places || self.area >= SCROLLS)
    }
}

impl Answer {
    /// Whether a held direction goes on moving something, as it does in play. Where all four do
    /// just the same, any key moves a page of credits or a story on.
    pub fn plays(&self) -> bool {
        self.moved.iter().any(|m| m.plays(self.slow)) && self.moved.iter().any(|m| *m != self.moved[0])
    }

    pub fn value(&self) -> Value {
        let m: Vec<Value> = self.moved.iter().map(|m| json!([m.steps, m.places, float(round(m.area, 3))])).collect();
        let mut out = json!({"moved": m, "alone": self.alone});
        if self.hand > 0 {
            out["hand"] = self.hand.into();
        }
        if self.slow {
            out["slow"] = true.into();
        }
        if self.asks {
            out["asks"] = true.into();
        }
        out
    }
}

/// A frame's pixels, row after row with nothing between, and the bytes of one.
#[derive(Clone)]
pub(super) struct Picture {
    pub(super) data: Vec<u8>,
    pub(super) row: usize,
    pub(super) pixel: usize,
    /// How far a channel of a pixel may be from another's and be the same: the noise of a
    /// dithered system (pixels::DITHER), else nothing.
    slack: u32,
}

impl Picture {
    fn of(fr: &Frame, slack: u32) -> Picture {
        let pixel = if fr.format == retro::PIXEL_XRGB8888 { 4 } else { 2 };
        let row = fr.width as usize * pixel;
        let data = (0..fr.height as usize).flat_map(|y| fr.data[y * fr.pitch..y * fr.pitch + row].iter().copied()).collect();
        // Channels are bytes of their own only in XRGB8888, which a dithered core draws.
        Picture { data, row, pixel, slack: if pixel == 4 { slack } else { 0 } }
    }

    /// Whether two of its pixels aren't the same.
    fn pixels_differ(&self, p: &[u8], q: &[u8]) -> bool {
        p != q && (self.slack == 0 || p.iter().zip(q).any(|(a, b)| u32::from(a.abs_diff(*b)) > self.slack))
    }

    /// Whether it is another picture than this one.
    fn differs(&self, other: &Picture) -> bool {
        self.data != other.data && (self.slack == 0 || self.apart(other).is_some())
    }

    /// The box round the pixels that differ from another picture, and how many do.
    fn apart(&self, other: &Picture) -> Option<([usize; 4], usize)> {
        if self.data.len() != other.data.len() {
            return Some(([0, 0, usize::MAX, usize::MAX], self.data.len() / self.pixel));
        }
        let (mut at, mut n) = (None::<[usize; 4]>, 0);
        for (y, (a, b)) in self.data.chunks_exact(self.row).zip(other.data.chunks_exact(self.row)).enumerate() {
            if a == b {
                continue;
            }
            for (x, (p, q)) in a.chunks_exact(self.pixel).zip(b.chunks_exact(self.pixel)).enumerate() {
                if self.pixels_differ(p, q) {
                    n += 1;
                    let [x0, y0, x1, y1] = at.unwrap_or([x, y, x, y]);
                    at = Some([x0.min(x), y0.min(y), x1.max(x), y1.max(y)]);
                }
            }
        }
        at.map(|b| (b, n))
    }

    /// Whether a pixel that differs from `before` differs from `alone` too.
    fn moved(&self, before: &Picture, alone: &Picture) -> bool {
        if self.data.len() != before.data.len() || self.data.len() != alone.data.len() {
            return true;
        }
        let rows = self.data.chunks_exact(self.row).zip(before.data.chunks_exact(self.row)).zip(alone.data.chunks_exact(self.row));
        rows.filter(|((a, b), c)| a != b && a != c).any(|((a, b), c)| {
            let k = self.pixel;
            a.chunks_exact(k)
                .zip(b.chunks_exact(k))
                .zip(c.chunks_exact(k))
                .any(|((p, q), r)| self.pixels_differ(p, q) && self.pixels_differ(p, r))
        })
    }
}

impl<M: Machine> Session<M> {
    pub(super) fn picture(&self) -> Result<Picture, Error> {
        let slack = if self.system.dithered { pixels::DITHER } else { 0 };
        self.core.with_frame(|fr| Picture::of(fr, slack)).ok_or_else(|| Error::Other("AttributeError: the core has shown no frame".into()))
    }

    /// The pictures of `frames` frames from a state with `held` held.
    pub(super) fn watch(&mut self, state: &[u8], held: &str, frames: u64) -> Result<Vec<Picture>, Error> {
        self.restore(state)?;
        let held = if held.is_empty() { BTreeSet::new() } else { keys(held) };
        (0..frames)
            .map(|_| {
                self.step(&held, true)?;
                self.picture()
            })
            .collect()
    }

    /// What the pad does to the screen from a state: by the first of the system's hands that
    /// plays, or else by the one that moves most.
    pub fn answer(&mut self, state: &[u8], frames: u64) -> Result<Answer, Error> {
        self.answer_by(state, frames, &(0..self.system.hands.len()).collect::<Vec<_>>())
    }

    /// The same by these hands only.
    pub(crate) fn answer_by(&mut self, state: &[u8], frames: u64, hands: &[usize]) -> Result<Answer, Error> {
        let none = self.watch(state, "", frames)?;
        if self.reads_rom() && spectrum::waits(&none) {
            return Ok(Answer { slow: true, asks: true, ..Answer::default() });
        }
        let steps = |a: &Answer| a.moved.iter().map(|m| m.steps).sum::<usize>();
        let mut best: Option<Answer> = None;
        for &hand in hands {
            let a = self.answer_of(state, frames, hand, &none)?;
            if a.plays() {
                if hand == 0 || a.slow || !self.types(state, hand)? {
                    return Ok(a);
                }
                continue;
            }
            if best.as_ref().is_none_or(|b| steps(&a) > steps(b)) {
                best = Some(a);
            }
        }
        Ok(best.unwrap_or_default())
    }

    /// Whether a joystick only types, as a C64's in port 1 does: up is the 1 key and right the 2
    /// key to the machine, so a question that takes typing fills with them.
    pub(super) fn types(&mut self, state: &[u8], hand: usize) -> Result<bool, Error> {
        let reader = crate::walk::walk_of(self.system.id).and_then(|w| w.text);
        let [right, _, _, up] = self.system.hands[hand];
        let mut texts = Vec::new();
        for held in ["", right, up] {
            self.watch(state, held, TYPED)?;
            texts.push(screen_text(&self.core, reader));
        }
        // The screen with more of the key's character on it and nothing else.
        let typed = |t: &str, c: char| {
            let rest = |t: &str| t.chars().filter(|k| k.is_alphanumeric() && *k != c).collect::<String>();
            let many = |t: &str| t.chars().filter(|&k| k == c).count();
            many(t) > many(&texts[0]) && rest(t) == rest(&texts[0])
        };
        Ok(typed(&texts[1], '2') || typed(&texts[2], '1'))
    }

    fn answer_of(&mut self, state: &[u8], frames: u64, hand: usize, none: &[Picture]) -> Result<Answer, Error> {
        let slow = self.reads_rom();
        let mut out = Answer { hand, slow, alone: none.windows(2).filter(|w| w[0].differs(&w[1])).count(), ..Answer::default() };
        let mut ends = Vec::new();
        for (held, m) in self.system.hands[hand].iter().zip(&mut out.moved) {
            let with = self.watch(state, held, frames)?;
            if slow && spectrum::idle(held, &with[with.len() - 1], none) {
                continue;
            }
            ends.extend(with.last().filter(|_| slow).cloned());
            let mut places = BTreeSet::new();
            let mut most = 0;
            for f in 1..with.len() {
                if with[f].moved(&with[f - 1], &none[f]) {
                    m.steps += 1;
                }
                if let Some((at, n)) = with[f].apart(&none[f]) {
                    places.insert(at);
                    most = most.max(n);
                }
            }
            m.places = places.len();
            m.area = most as f64 / (with[0].data.len() / with[0].pixel).max(1) as f64;
        }
        if slow && none.last().is_some_and(|n| spectrum::types(&ends, n)) {
            out.moved = Default::default();
        }
        Ok(out)
    }

    /// What the pad does from a frame on a line.
    pub fn answer_at(&mut self, line: &Line, frame: u64) -> Result<Value, Error> {
        let was = self.phase("search");
        self.goto(line, frame)?;
        if self.system.explore {
            // A cursor that goes one step a push waits for the stick to be let go.
            for _ in 0..LET_GO {
                self.step(&BTreeSet::new(), false)?;
            }
        }
        let Ok(state) = self.core.save() else {
            // The game has quit: nothing moves it.
            self.phase(was);
            return Ok(Answer::default().value());
        };
        let mut answer = self.answer(&state, WATCH)?.value();
        if self.reads_rom() && spectrum::front(&self.text()) {
            answer["front"] = true.into();
        }
        self.phase(was);
        Ok(answer)
    }
}

/// A press of a round: the buttons, the frames they are held and the frames let go after.
type Step = (&'static str, u64, u64);

const TAP_CONFIRM: Step = ("confirm", 6, 14);
const TAP_START: Step = ("start", 6, 14);

/// What is pressed on a screen, in turn: on through pages and menus, then past a menu whose way
/// on is another line or button, or a name entry's END, most often at the bottom right (including
/// grids that require at least one character before END or Start submits).
const ROUNDS: [&[Step]; 20] = [
    &[TAP_CONFIRM],
    &[TAP_START],
    &[("down", 6, 14), TAP_CONFIRM],
    &[TAP_CONFIRM, TAP_CONFIRM, TAP_CONFIRM, TAP_CONFIRM, TAP_CONFIRM, TAP_CONFIRM],
    &[TAP_START, TAP_START, TAP_START, TAP_START],
    &[("down", 90, 6), ("right", 90, 6), TAP_CONFIRM],
    &[("right", 6, 14), TAP_CONFIRM],
    &[("", 0, 180)],
    &[("up", 6, 14), TAP_CONFIRM],
    &[("down", 90, 6), TAP_CONFIRM, TAP_START],
    &[("select", 6, 14), TAP_CONFIRM],
    &[("down", 6, 14), ("down", 6, 14), TAP_CONFIRM],
    &[("left", 6, 14), TAP_CONFIRM],
    &[("other", 6, 14)],
    &[("right", 90, 6), TAP_CONFIRM, TAP_START],
    &[("down", 6, 14), TAP_START],
    &[("up", 6, 14), ("left", 6, 14), TAP_CONFIRM, TAP_CONFIRM],
    &[TAP_CONFIRM, ("left", 6, 14), ("up", 6, 14), TAP_CONFIRM],
    &[TAP_CONFIRM, ("down", 90, 6), ("right", 90, 6), TAP_CONFIRM],
    &[TAP_CONFIRM, TAP_START],
];

/// Resolve `ROUNDS` for a system's button mapping, skipping `select` hotkeys when `no_select` is
/// set, inserting `alt_buttons` right after the single start/confirm taps, and deduplicating.
fn rounds_for(system: &System) -> Vec<Vec<Step>> {
    let other = if system.confirm_button == "b" { "a" } else { "b" };
    let resolve = |button: &'static str| match button {
        "confirm" => system.confirm_button,
        "start" => system.start_button,
        "other" => other,
        b => b,
    };
    let mut out: Vec<Vec<Step>> = Vec::new();
    let push_unique = |out: &mut Vec<Vec<Step>>, round: Vec<Step>| {
        if !out.contains(&round) {
            out.push(round);
        }
    };
    for (idx, template) in ROUNDS.iter().enumerate() {
        if system.no_select && template.iter().any(|(b, _, _)| *b == "select") {
            continue;
        }
        // When confirm and start are the same button, the repeated start-tap round only duplicates
        // the repeated confirm-tap round right before it.
        if system.start_button == system.confirm_button && template.len() > 1 && template.iter().all(|(b, _, _)| *b == "start") {
            continue;
        }
        let resolved: Vec<Step> = template
            .iter()
            .flat_map(|&(b, h, t)| {
                let step = (resolve(b), h, t);
                // A coin before each Start.
                let coin = (step.0 == system.start_button && !system.coin.is_empty()).then_some((system.coin, 6, probe::COIN_LEAD - 6));
                coin.into_iter().chain([step])
            })
            .collect();
        push_unique(&mut out, resolved);
        if idx == 1 {
            for &alt in system.alt_buttons {
                push_unique(&mut out, vec![(alt, 6, 14)]);
            }
        }
    }
    out
}

/// Frames a screen is given to settle after a press: at least, and at most.
const SETTLE: (u64, u64) = (30, 240);
/// ... which it has when this many samples running are alike.
const ALIKE: usize = 3;
/// Two screens this far apart or more are two places in the game's menus.
const ELSEWHERE: f64 = 0.20;
/// Frames a search runs after it has found something, inside System.search_frames.
const MORE: u64 = 30_000;
/// A screen that led to others waits this many turns for each, so a story's pages aren't all
/// tried again,
const LED: usize = 8;
/// ... and one come back to is tried from the start again this many times.
const BACK: usize = 3;
/// Finds followed at most, and the seconds each is played.
pub const FINDS: usize = 8;
pub const FOLLOW: u64 = 30;
/// Furthest screens followed at most, when none plays.
const REACH: usize = 4;
/// A screen is words with this share of what it shows in words.
const WORDY: f64 = 0.15;
/// Seconds between the looks at whether it plays on, and the share of them that must for the
/// search to be near its end.
const LOOKS: usize = 3;
pub(super) const GOOD: f64 = 0.2;
/// Frames of the first look at whether the pad does anything.
pub(super) const GLANCE: u64 = 24;
/// Frames nothing is held before a take on a computer's line is asked what moves it.
const LET_GO: u64 = 4;
/// Frames a key is held to see whether it is typed.
const TYPED: u64 = 24;

/// A state packed small. A search holds two for every screen it reached, hundreds in all, and
/// blueMSX's are 4 MB of mostly zeros: held whole they filled the child's memory, and the core
/// crashed saving the next one (2026-12-29).
struct Packed(Vec<u8>);

impl Packed {
    fn new(state: &[u8]) -> Result<Packed, Error> {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::fast());
        z.write_all(state).and_then(|()| z.finish()).map(Packed).map_err(packing)
    }

    fn bytes(&self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        ZlibDecoder::new(&self.0[..]).read_to_end(&mut out).map_err(packing)?;
        Ok(out)
    }
}

fn packing(e: std::io::Error) -> Error {
    Error::Other(format!("OSError: {e}"))
}

/// Where a search stands: the state, its frame, the presses to it from the title's state, and
/// the places they went through.
#[derive(Clone)]
struct At {
    state: Rc<Packed>,
    frame: u64,
    presses: Vec<Press>,
    through: BTreeSet<usize>,
}

/// A screen the search reached: what it looked like, and its state after the presses to it.
struct Place {
    sig: Vec<u32>,
    /// The state and frame it was first reached in, and those after the presses made on it.
    first: At,
    last: At,
    tried: usize,
    /// New screens found from it, and the times it was come back to.
    led: usize,
    back: usize,
    /// It was found to play, and isn't looked at again.
    found: bool,
    /// It is a page of words: a menu, a name entry, a story.
    wordy: bool,
    /// The pad changes something on it.
    shows: bool,
}

impl Place {
    fn new(sig: Vec<u32>, at: At) -> Place {
        Place { sig, first: at.clone(), last: at, tried: 0, led: 0, back: 0, found: false, wordy: true, shows: false }
    }
}

/// A search from a title's state, kept between finds.
pub struct Hunt {
    from: u64,
    places: Vec<Place>,
    spent: u64,
    found: usize,
    /// Finds that are only the furthest screens it got to.
    reached: usize,
    /// The frames it stops at.
    pub until: u64,
}

impl Hunt {
    pub fn new(from: u64, frames: u64) -> Hunt {
        Hunt { from, places: Vec::new(), spent: 0, found: 0, reached: 0, until: frames }
    }
}

impl<M: Machine> Session<M> {
    /// Run on until the screen holds still or SETTLE is up: its signature and the frames run.
    fn settle(&mut self) -> Result<(Vec<u32>, u64), Error> {
        let none = BTreeSet::new();
        let (mut n, mut alike) = (0, 0);
        let mut sig: Vec<u32> = Vec::new();
        while n < SETTLE.1 && (n < SETTLE.0 || alike < ALIKE) {
            for k in 1..=SAMPLE {
                self.step(&none, k == SAMPLE)?;
            }
            n += SAMPLE;
            let now = self.sig()?;
            // A screen of one colour is between two screens.
            let empty = now.iter().all(|c| *c == now[0]);
            alike = if now == sig && !empty { alike + 1 } else { 0 };
            sig = now;
        }
        Ok((sig, n))
    }

    /// Whether the screen of a state is play: what the pad does to it goes on as play does.
    /// First whether the pad does anything.
    pub(super) fn plays(&mut self, state: &[u8]) -> Result<(bool, bool), Error> {
        let none = self.watch(state, "", GLANCE)?.pop();
        let mut any = false;
        for held in ["right", "down", "left", "up"] {
            let with = self.watch(state, held, GLANCE)?.pop();
            any |= with.zip(none.as_ref()).is_some_and(|(a, b)| a.differs(b));
        }
        Ok((any, any && self.answer(state, WATCH)?.plays()))
    }

    /// Search on from the boot's state for the next screen of play and play on from it (`follow`).
    /// With `reach`, once the search is over, the furthest screen the pad changed instead: a
    /// board or a table, which answers a step at a time as a menu does.
    pub fn hunt(&mut self, boot: &Line, hunt: &mut Hunt, reach: bool) -> Result<Option<Find>, Error> {
        let was = self.phase("search");
        let before = self.spent.get("search").copied().unwrap_or(0);
        let at = if reach {
            let left = |p: &&mut Place| !p.wordy && !p.found;
            let k = hunt.places.iter_mut().rev().filter(left).max_by_key(|p| p.shows).filter(|_| hunt.reached < REACH);
            k.map(|place| {
                hunt.reached += 1;
                place.found = true;
                place.last.clone()
            })
        } else if hunt.found < FINDS {
            self.seek(boot, hunt)?
        } else {
            None
        };
        let find = match at {
            Some(at) => {
                hunt.found += 1;
                let find = self.follow(boot, hunt, at)?;
                hunt.spent += self.spent.get("search").copied().unwrap_or(0) - before;
                if find.share >= GOOD {
                    hunt.until = hunt.until.min(hunt.spent + MORE);
                }
                Some(find)
            }
            None => None,
        };
        self.phase(was);
        Ok(find)
    }

    /// The next screen of play, or None when the budget is spent.
    fn seek(&mut self, boot: &Line, hunt: &mut Hunt) -> Result<Option<At>, Error> {
        let before = self.spent.get("search").copied().unwrap_or(0);
        if hunt.places.is_empty() {
            let state = boot.states.get(&hunt.from).ok_or_else(|| missing(hunt.from))?;
            let state = state.bytes().map_err(|e| Error::Core(CoreError(e.to_string())))?;
            self.restore(&state)?;
            let state = Rc::new(Packed::new(&state)?);
            let (sig, _) = self.settle()?;
            hunt.places.push(Place::new(sig, At { state, frame: hunt.from, presses: Vec::new(), through: BTreeSet::new() }));
        }
        let rounds = rounds_for(self.system);
        let start_first_diff = self.system.start_button != self.system.confirm_button;
        while hunt.spent + self.spent.get("search").copied().unwrap_or(0) - before < hunt.until {
            let wait = |p: &Place| p.tried + LED * p.led;
            let k = (0..hunt.places.len()).min_by_key(|&k| (wait(&hunt.places[k]), std::cmp::Reverse(k))).expect("a place");
            let place = &mut hunt.places[k];
            let turn = place.tried;
            place.tried += 1;
            // Once all the rounds were tried, again from where the screen was first reached.
            let At { state, frame: mut at, mut presses, mut through } =
                if turn > 0 && turn.is_multiple_of(rounds.len()) { place.first.clone() } else { place.last.clone() };
            // The title wants Start first when Start differs from the confirm button.
            let round = &rounds[(if k == 0 && rounds.len() > 1 && start_first_diff { turn + 1 } else { turn }) % rounds.len()];
            self.restore(&state.bytes()?)?;
            for &(buttons, hold, then) in round {
                if hold > 0 {
                    presses.push(Press::new(at + 1, buttons, hold));
                    let held = keys(buttons);
                    for _ in 0..hold {
                        self.step(&held, false)?;
                    }
                }
                for _ in 0..then {
                    self.step(&BTreeSet::new(), false)?;
                }
                at += hold + then;
            }
            let (sig, n) = self.settle()?;
            through.insert(k);
            let known = hunt.places.iter().position(|p| apart(&p.sig, &sig) < ELSEWHERE);
            let back = known.is_some_and(|j| through.contains(&j));
            let saved = self.core.save()?;
            let now = At { state: Rc::new(Packed::new(&saved)?), frame: at + n, presses, through };
            let here = match known {
                Some(j) if j != k => {
                    // Come back to with something done: a name entered, a mode chosen.
                    let p = &mut hunt.places[j];
                    if back && p.back < BACK {
                        p.back += 1;
                        p.tried = 0;
                        p.last = now;
                    }
                    continue;
                }
                Some(_) => {
                    hunt.places[k].last = now.clone();
                    k
                }
                None => {
                    hunt.places[k].led += 1;
                    hunt.places.push(Place::new(sig, now.clone()));
                    hunt.places.len() - 1
                }
            };
            hunt.places[here].wordy = self.wordy()?;
            if hunt.places[here].wordy || hunt.places[here].found {
                continue;
            }
            let (any, plays) = self.plays(&saved)?;
            let p = &mut hunt.places[here];
            p.shows |= any;
            if plays {
                p.found = true;
                return Ok(Some(now));
            }
        }
        Ok(None)
    }

    /// The line of a search's presses, played on from there for FOLLOW seconds.
    fn follow(&mut self, boot: &Line, hunt: &Hunt, At { frame: at, presses, .. }: At) -> Result<Find, Error> {
        let mut line = self.fork(boot, hunt.from, &format!("{SEARCHED}{}", hunt.found))?;
        for p in &presses {
            line.press(p.frame, &p.buttons, p.hold);
        }
        self.extend(&mut line, at, None, None)?;
        self.follow_on(line, at)
    }

    /// Play a line on from frame `at` for FOLLOW seconds, and say what share of the looks at it
    /// answer as play does.
    pub(super) fn follow_on(&mut self, mut line: Line, at: u64) -> Result<Find, Error> {
        let mut policy = Policy::new(self.fps, at + 1, SAMPLE, self.system.still_buttons(), self.system.confirm_button);
        self.extend(&mut line, at + FOLLOW * self.fps as u64, Some(&mut policy), None)?;
        let looks: Vec<State> = line.states.range(at + 1..).map(|(_, s)| s.clone()).step_by(LOOKS).collect();
        let mut played = 0;
        for state in &looks {
            let state = state.bytes().map_err(|e| Error::Core(CoreError(e.to_string())))?;
            played += usize::from(self.plays(&state)?.1);
        }
        Ok(Find { line, from: at, share: played as f64 / looks.len().max(1) as f64 })
    }

    /// Whether the machine is searched as a Spectrum is (spectrum.rs).
    pub(super) fn reads_rom(&self) -> bool {
        self.system.font == "rom"
    }

    /// Whether the screen is words: a menu, a name entry, a story page.
    pub(super) fn wordy(&mut self) -> Result<bool, Error> {
        if self.system.vector {
            return Ok(false);
        }
        let shot = self.shot()?;
        let page = pixels::page(&shot.rgb(1)?, shot.width as usize, shot.height as usize, self.sampler.tally());
        Ok(words(page.letters as f64, page.filled as f64, page.lines as f64))
    }
}

/// Whether letters in this many of the filled cells, on this many lines, make a page of words.
fn words(letters: f64, filled: f64, lines: f64) -> bool {
    letters >= WORDY * filled && lines >= 3.0
}

/// The same of a take's facts.
pub(crate) fn wordy(facts: &Facts) -> bool {
    let n = |key: &str| takes::num(facts, key).unwrap_or(0.0);
    words(n("letters"), n("filled"), n("lines"))
}

/// What a search found: the line that gets there and on, the frame it got there, and the share
/// of the looks at it since that answered as play does.
pub struct Find {
    pub line: Line,
    pub from: u64,
    pub share: f64,
}

/// The lines a search found are named this and a number.
pub const SEARCHED: &str = "searched";

/// What a frame's `moved` fact says: whether it answered the pad as play does.
pub fn played(moved: &Value) -> bool {
    let of =
        |m: &Value| Some(Moved { steps: m.get(0)?.as_u64()? as usize, places: m.get(1)?.as_u64()? as usize, area: m.get(2)?.as_f64()? });
    let slow = moved["slow"] == true;
    let said: Vec<Moved> = moved["moved"].as_array().into_iter().flatten().filter_map(of).collect();
    <[Moved; 4]>::try_from(said).is_ok_and(|moved| Answer { moved, slow, ..Answer::default() }.plays())
}

/// Look for play in a pad game (System.search) whose takes show none: the screens of play a
/// search finds, their takes before the ones there were.
pub(super) fn searched(
    result: &mut Picked,
    mut lines: Lines,
    fps: u32,
    branch: u64,
    oracle: &mut dyn Oracle,
    screens: &[(String, String)],
) -> Result<(), Error> {
    let (mut snaps, mut plays) = (0, 0);
    for t in result.takes.iter_mut().filter(|t| t.kind == "snap") {
        let Some(moved) = oracle.answer(&t.line, t.frame)? else { return Ok(()) };
        snaps += 1;
        plays += usize::from(played(&moved) && !wordy(&t.facts));
        t.facts.insert("moved".into(), moved);
    }
    // One of four may be a menu whose cursor runs on, so half must play.
    if plays > 0 && plays * 2 >= snaps {
        return Ok(());
    }
    let vector = oracle.vector();
    let title = result.title.as_ref().map(|t| {
        let of = line_of(&lines, result.title_line.as_deref().unwrap_or("boot"));
        (of[t.index].clone(), takes::logo_for(of, t.index, fps, None, t.press, vector))
    });
    let (tsample, cells) = title.map_or((None, Vec::new()), |(t, c)| (Some(t), c));
    let (mut found, mut rejects): (Vec<Take>, Vec<Take>) = (Vec::new(), Vec::new());
    let mut reach = false;
    let none = !result.takes.iter().any(|t| t.kind == "snap");
    loop {
        let Some((name, samples, from, share)) = oracle.search(branch, reach)? else {
            if reach || !found.is_empty() {
                break;
            }
            reach = true;
            continue;
        };
        lines.push((name.clone(), samples.clone()));
        let every =
            takes::judged_for(tsample.as_ref(), &cells, &[(&name, &samples)], fps, &BTreeMap::from([(name.clone(), from)]), None, vector);
        let mut walk = Walk::new(&lines, fps, screens, false);
        walk.asks = match reach {
            false => Asks::Play,
            true if none => Asks::Nothing,
            true => Asks::Differ,
        };
        walk.most_snaps = found.len() + takes::PER_SOURCE;
        walk.snaps = found;
        walk.snaps(oracle, &every)?;
        for t in walk.snaps.iter_mut().filter(|t| t.line == name) {
            t.facts.insert("plays_on".into(), float(round(share, 2)));
            if let Some(moved) = oracle.answer(&t.line, t.frame)? {
                t.facts.insert("moved".into(), moved);
            }
        }
        (found, rejects) = (walk.snaps, [rejects, walk.rejects].concat());
    }
    // A menu leads on to play, not back, so what was found last comes first; what didn't go on
    // as play, and the furthest screens, may be menus and come after the takes there were.
    let on = |t: &Take| t.facts.get("plays_on").and_then(Value::as_f64).unwrap_or(0.0);
    let kept: BTreeSet<String> = result.takes.iter().map(|t| t.id().to_string()).collect();
    found.retain(|t| !kept.contains(t.id()));
    if reach {
        found.truncate(takes::SNAPS);
    } else {
        found.sort_by(|a, b| (on(b) > 0.0, &b.line).cmp(&(on(a) > 0.0, &a.line)));
        found.truncate(takes::SNAPS);
    }
    let (front, back): (Vec<Take>, Vec<Take>) = found.into_iter().partition(|t| !reach && on(t) > 0.0);
    let first = result.takes.iter().position(|t| t.kind == "snap").unwrap_or(result.takes.len());
    result.takes.splice(first..first, front);
    result.takes.extend(back);
    for (rank, t) in result.takes.iter_mut().filter(|t| t.kind == "snap").enumerate() {
        t.rank = rank + 1;
    }
    let told: BTreeSet<String> = result.takes.iter().chain(&result.rejects).map(|t| t.id().to_string()).collect();
    result.rejects.extend(rejects.into_iter().filter(|t| !told.contains(t.id())));
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_held_state_packs_small_and_comes_back_whole() {
        // blueMSX's state: 4 MB, the machine's memory at the front and zeros after.
        let mut state = vec![0u8; 4 << 20];
        state[..600_000].iter_mut().enumerate().for_each(|(i, b)| *b = (i / 512 % 251) as u8);
        let packed = super::Packed::new(&state).unwrap();
        assert!(packed.0.len() < 128 << 10, "{}", packed.0.len());
        assert!(packed.bytes().unwrap() == state);
    }

    use super::*;
    use crate::systems;

    #[test]
    fn a_dithered_pictures_noise_is_no_movement() {
        let of = |px: &[u32], slack: u32| {
            let data: Vec<u8> = px.iter().flat_map(|p| p.to_le_bytes()).collect();
            Picture::of(&Frame { width: 4, height: 2, pitch: 16, format: retro::PIXEL_XRGB8888, aspect: 0.0, data: &data }, slack)
        };
        let drawn = [0x000000, 0x101010, 0x204060, 0x808080, 0x000000, 0x101010, 0x204060, 0x808080];
        let again = drawn.map(|p| p + 0x010001);
        let mut moved = again;
        moved[5] = 0xE02020;
        let (a, b, c) = (of(&drawn, pixels::DITHER), of(&again, pixels::DITHER), of(&moved, pixels::DITHER));
        assert!(!a.differs(&b) && a.apart(&b).is_none());
        assert_eq!(c.apart(&a), Some(([1, 1, 1, 1], 1)));
        assert!(c.moved(&b, &a) && !b.moved(&a, &a));
        // Without a slack every pixel of the next frame is another.
        assert!(of(&drawn, 0).differs(&of(&again, 0)));
        assert_eq!(of(&again, 0).apart(&of(&drawn, 0)), Some(([0, 0, 3, 1], 8)));
    }

    #[test]
    fn rounds_match_legacy_for_standard_pads() {
        for id in ["gb", "gbc", "nes", "pcengine"] {
            let rounds = rounds_for(systems::get(id).unwrap());
            assert_eq!(rounds.len(), 20, "{id}");
            assert_eq!(rounds[0], vec![("a", 6, 14)], "{id}");
            assert_eq!(rounds[1], vec![("start", 6, 14)], "{id}");
            assert_eq!(rounds[10], vec![("select", 6, 14), ("a", 6, 14)], "{id}");
            assert_eq!(rounds[13], vec![("b", 6, 14)], "{id}");
            assert_eq!(rounds[17], vec![("a", 6, 14), ("left", 6, 14), ("up", 6, 14), ("a", 6, 14)], "{id}");
            assert_eq!(rounds[19], vec![("a", 6, 14), ("start", 6, 14)], "{id}");
        }
    }

    #[test]
    fn rounds_resolve_confirm_alts_and_skip_select() {
        let ngpc = rounds_for(systems::get("ngpc").unwrap());
        assert_eq!(ngpc[0], vec![("b", 6, 14)]);
        assert_eq!(ngpc[1], vec![("start", 6, 14)]);
        assert_eq!(ngpc[2], vec![("down", 6, 14), ("b", 6, 14)]);
        assert!(ngpc.contains(&vec![("a", 6, 14)]));
        assert!(ngpc.contains(&vec![("b", 6, 14), ("left", 6, 14), ("up", 6, 14), ("b", 6, 14)]));
        assert!(!ngpc.iter().flatten().any(|(b, _, _)| *b == "select"));
        assert!(!ngpc.contains(&vec![("b", 6, 14); 4]));

        let gg = rounds_for(systems::get("gg").unwrap());
        assert_eq!(gg[0], vec![("b", 6, 14)]);
        assert_eq!(gg[1], vec![("start", 6, 14)]);
        assert!(gg.contains(&vec![("a", 6, 14)]));
        assert!(gg.contains(&vec![("b", 6, 14), ("start", 6, 14)]));
        assert!(!gg.iter().flatten().any(|(b, _, _)| *b == "select"));

        let jaguar = rounds_for(systems::get("jaguar").unwrap());
        assert_eq!(jaguar[0], vec![("b", 6, 14)]);
        assert_eq!(jaguar[1], vec![("a", 6, 14)]);
        assert_eq!(jaguar[2], vec![("y", 6, 14)]);
        assert_eq!(jaguar[3], vec![("start", 6, 14)]);
        assert!(!jaguar.iter().flatten().any(|(b, _, _)| *b == "select"));

        let a5200 = rounds_for(systems::get("a5200").unwrap());
        assert_eq!(a5200[0], vec![("a", 6, 14)]);
        assert_eq!(a5200[1], vec![("start", 6, 14)]);
        assert_eq!(a5200[2], vec![("r2", 6, 14)]);
        assert_eq!(a5200[3], vec![("r", 6, 14)]);
        assert_eq!(a5200[4], vec![("x", 6, 14)]);
        assert_eq!(a5200[5], vec![("y", 6, 14)]);
        assert!(!a5200.iter().flatten().any(|(b, _, _)| *b == "select"));

        for id in ["ws", "wsc", "lynx"] {
            let r = rounds_for(systems::get(id).unwrap());
            assert!(r.contains(&vec![("l", 6, 14)]), "{id}");
            assert!(r.contains(&vec![("r", 6, 14)]), "{id}");
            assert!(!r.iter().flatten().any(|(b, _, _)| *b == "select"), "{id}");
        }
    }
}

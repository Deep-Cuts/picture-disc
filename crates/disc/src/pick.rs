//! Running a game to pick its takes, by rule (design sections 6 and 7).
//!
//! The child (run.rs) hands over a loaded core. A pad game is booted untouched for its system's
//! seconds (40, a Game Boy's 75) with a state every second; the Start probe (probe.rs) finds the
//! title; a second line of play branches from the title's state, presses Start and plays 45
//! seconds by the reactive policy (play.rs). A walk or a script is one line with its own
//! presses. Gameplay candidates come from the attract demo (the untouched boot after the title)
//! and from the lines with input, where a candidate must also answer a poke (takes.rs).
//!
//! Nothing keeps frames: each line keeps its samples' measures and signatures and a state a
//! second, and the chosen frames are rendered again by restoring the nearest state and running
//! to them with the line's buttons. `Walk` goes down the candidates best first and keeps up to
//! two titles and four gameplay takes, by the rules (takes::judge) and the variety rule; a
//! rendered frame whose signature isn't its sample's is turned down as `unstable`. Titles come
//! from the probe, the screen Start leads to (`land`) and the still fallback, and on a Spectrum
//! tape from its loading screen (zx::Watch, caught on its own line, `catch`).
//!
//! The pickers ask a `Machine` (the libretro host, or a made-up game in the tests) through a
//! `Session`, and decide through an `Oracle`: the live one runs the session and records every
//! answer the core gave (probes, pokes, effects, looks), which `dev record-fixtures` writes out;
//! `replay`'s reads them back from such a fixture, so tests make the same decisions with no
//! core.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::rc::Rc;

use serde_json::{json, Map, Value};

use crate::json::{float, round};
use crate::pixels::{self, Grid, Palette, Sampler, View, SIG};
use crate::play::{Policy, PLAY_SECONDS};
use crate::probe::{self, Title, AFTER, LEFT, PRESS};
use crate::run::SAMPLE;
use crate::systems::System;
use crate::takes::{self, apart, differ, is_text, judge, Candidate, Facts, Sample};
use crate::zx;
use retro::{CoreError, Frame, Spill, State};

/// Frames a key is tapped for, against holding it (number keys), and a click held.
pub const TAP: u64 = 6;
/// Frames the mouse takes to a spot and back (Session::click).
pub const GLIDE: u64 = 4;
/// This much of where a pair's two lines differ a second on is new (Session::goes_on).
pub const MOVED: f64 = 0.25;
/// Share of pixels that differ between two screens that aren't one (Session::poke).
pub const OTHER_SCREEN: f64 = 0.5;
/// Lines that only hold titles, never gameplay: the screen Start led to, a tape's loading screen.
pub const TITLE_LINES: [&str; 3] = ["landing", "loading", "menus"];
const DIRECTIONS: [&str; 4] = ["up", "down", "left", "right"];

/// Why picking stopped: an answer a fixture lacks, the core, or
/// anything else.
#[derive(Debug)]
pub enum Error {
    Missing(String),
    Core(CoreError),
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Missing(s) => write!(f, "KeyError: {s}"),
            Error::Core(e) => write!(f, "{e}"),
            Error::Other(s) => write!(f, "{s}"),
        }
    }
}

impl From<CoreError> for Error {
    fn from(e: CoreError) -> Self {
        Error::Core(e)
    }
}

fn missing(what: impl fmt::Display) -> Error {
    Error::Missing(what.to_string())
}

/// A press: buttons ("a", "start", "k:1+right") held from `frame` for `hold` frames, a
/// script's [frame, buttons, hold]. Ordered as Python sorts those lists.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Press {
    pub frame: u64,
    pub buttons: String,
    pub hold: u64,
}

impl Press {
    pub fn new(frame: u64, buttons: &str, hold: u64) -> Press {
        Press { frame, buttons: buttons.to_string(), hold }
    }

    pub fn to_value(&self) -> Value {
        json!([self.frame, self.buttons, self.hold])
    }

    pub fn of_value(v: &Value) -> Option<Press> {
        Some(Press::new(v.get(0)?.as_u64()?, v.get(1)?.as_str()?, v.get(2)?.as_u64()?))
    }
}

/// Whether a poke's buttons are number keys (a Spectrum's cursor or Sinclair joystick),
/// which a menu reads as its choices.
pub fn numbers(buttons: &str) -> bool {
    buttons.split('+').any(|b| b.strip_prefix("k:").is_some_and(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_digit())))
}

fn keys(buttons: &str) -> BTreeSet<String> {
    buttons.split('+').map(String::from).collect()
}

/// The pairs a poke tries on a system: its own, with the joystick's right and left first
/// when one is plugged in.
pub fn pokes(system: &System, joystick: bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if joystick {
        out.push(("2:right".to_string(), "2:left".to_string()));
    }
    out.extend(system.pokes.iter().map(|(a, b)| (a.to_string(), b.to_string())));
    out
}

/// Where a gameplay take came from: the attract demo (the untouched boot) or play.
pub fn source(line: &str) -> &'static str {
    if line == "boot" {
        "attract"
    } else {
        "played"
    }
}

// -- the machine ------------------------------------------------------------------------

/// What the pickers run: the libretro host, or a made-up game in the tests.
pub trait Machine {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError>;
    /// Run frames nobody reads: with_frame waits for the next `run`.
    fn pass(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        self.run(frames, pressed)
    }
    fn save(&mut self) -> Result<Vec<u8>, CoreError>;
    fn restore(&mut self, state: &[u8]) -> Result<(), CoreError>;
    /// Frames run inside `restore` while reviving since the last call.
    fn take_revived(&mut self) -> u64 {
        0
    }
    /// The last frame, if any, to look at.
    fn with_frame<R>(&self, f: impl FnOnce(&Frame) -> R) -> Option<R>;
    /// The machine's main memory, in place, when the core shares it (the C64's walker
    /// reads the screen's text there).
    fn ram(&self) -> Option<&[u8]>;
    /// Its auxiliary memory, when the core shares it too (an Apple IIe's).
    fn aux(&self) -> Option<&[u8]> {
        None
    }
}

impl Machine for retro::Core {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        retro::Core::run(self, frames, pressed)
    }

    fn pass(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        retro::Core::pass(self, frames, pressed)
    }

    fn save(&mut self) -> Result<Vec<u8>, CoreError> {
        retro::Core::save(self)
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
        retro::Core::restore(self, state)
    }

    fn take_revived(&mut self) -> u64 {
        retro::Core::take_revived(self)
    }

    fn with_frame<R>(&self, f: impl FnOnce(&Frame) -> R) -> Option<R> {
        retro::Core::with_frame(self, f)
    }

    fn ram(&self) -> Option<&[u8]> {
        retro::Core::ram(self)
    }

    fn aux(&self) -> Option<&[u8]> {
        self.aux_ram()
    }
}

/// A frame kept whole, to compare with another or read later.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub pitch: usize,
    pub format: u32,
    pub data: Vec<u8>,
}

impl Shot {
    fn of(fr: &Frame) -> Shot {
        Shot { width: fr.width, height: fr.height, pitch: fr.pitch, format: fr.format, data: fr.data.to_vec() }
    }

    fn frame(&self) -> Frame<'_> {
        Frame { width: self.width, height: self.height, pitch: self.pitch, format: self.format, aspect: 0.0, data: &self.data }
    }

    fn rgb(&self, every: usize) -> Result<Vec<u32>, Error> {
        pixels::to_rgb(&self.frame(), every).map_err(Error::Other)
    }
}

// -- lines ------------------------------------------------------------------------------

/// One line of play from power-on: the buttons on each frame, its own samples (after
/// `start`), and the states saved on it (a parent's up to `start` included).
pub struct Line {
    pub name: String,
    pub start: u64,
    pub at: u64,
    pub pressed: BTreeMap<u64, BTreeSet<String>>,
    pub states: BTreeMap<u64, State>,
    pub grids: BTreeMap<u64, Option<Rc<Grid>>>,
    pub prev: Option<Rc<Grid>>,
    pub samples: Rc<Vec<Sample>>,
    pub index: HashMap<u64, usize>,
    /// The crackers' words memory held as it ran (crack.rs), on a system they are listened for.
    pub heard: crate::crack::Heard,
}

impl Line {
    pub fn new(name: &str) -> Line {
        Line {
            name: name.into(),
            start: 0,
            at: 0,
            pressed: BTreeMap::new(),
            states: BTreeMap::new(),
            grids: BTreeMap::new(),
            prev: None,
            samples: Rc::new(Vec::new()),
            index: HashMap::new(),
            heard: Vec::new(),
        }
    }

    /// A line holding a script's buttons from power-on.
    pub fn with_pressed(name: &str, pressed: BTreeMap<u64, BTreeSet<String>>) -> Line {
        Line { pressed, ..Line::new(name) }
    }

    pub fn press(&mut self, frame: u64, buttons: &str, hold: u64) {
        for g in frame..frame + hold {
            self.pressed.entry(g).or_default().extend(keys(buttons));
        }
    }

    /// The buttons as script inputs, [frame, button, hold], one per button and run.
    pub fn inputs(&self) -> Vec<Press> {
        let buttons: BTreeSet<&String> = self.pressed.values().flatten().collect();
        let mut out = Vec::new();
        for b in buttons {
            let frames: Vec<u64> = self.pressed.iter().filter(|(_, v)| v.contains(b)).map(|(&f, _)| f).collect();
            let (mut first, mut last) = (frames[0], frames[0]);
            for &f in &frames[1..] {
                if f == last + 1 {
                    last = f;
                    continue;
                }
                out.push(Press::new(first, b, last - first + 1));
                first = f;
                last = f;
            }
            out.push(Press::new(first, b, last - first + 1));
        }
        out.sort();
        out
    }
}

/// Sees every sample's grid on a line as it runs, and may press from the next frame on:
/// the pad policy, a walker.
pub trait Observer {
    /// The presses to make, given sample `f`'s grid and, when the measures read less than
    /// the whole frame and `wants_whole`, the whole frame's grid.
    /// `text` reads the screen's text now (a walker's look at the core's memory and frame).
    fn observe(&mut self, f: u64, grid: &Rc<Grid>, whole: Option<&Grid>, text: &mut dyn FnMut() -> String) -> Vec<Press>;

    fn wants_whole(&self) -> bool {
        false
    }

    /// Whether the line may end here: nothing after this sample could add a take.
    fn over(&self) -> bool {
        false
    }
}

/// What the core said to the pickers, by kind and line: what `--timeline` writes.
#[derive(Default)]
pub struct Record {
    pub probes: BTreeMap<u64, Vec<u32>>,
    pub pokes: Map<String, Value>,
    pub effects: Map<String, Value>,
    pub looks: Map<String, Value>,
    /// What the pad does (Session::answer_at), and of each search's line the frame it was found
    /// on, the share that plays, and whether only the furthest screen was asked for.
    pub moved: Map<String, Value>,
    pub found: Map<String, Value>,
}

fn keep(kind: &mut Map<String, Value>, line: &str, frame: u64, value: Value) {
    let m = kind.entry(line.to_string()).or_insert_with(|| Value::Object(Map::new()));
    m.as_object_mut().expect("a line's answers").insert(frame.to_string(), value);
}

/// A take rendered again: its final frame (greys snapped, aspect-scaled when the system asks)
/// and the facts measured on its native pixels before scaling.
pub struct Render {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
    pub repeats: bool,
    pub glyphs: usize,
    pub filled: usize,
    pub text_words: Option<(usize, usize)>,
    pub screen: String,
    pub bars: usize,
    pub words: Vec<String>,
    /// The machine's own screen (the C64's READY, a load's lines), all of it in its colours.
    pub machine: bool,
    pub noise: bool,
    pub utility: bool,
    pub title_prompt: bool,
    pub intro: Option<crate::crack::Intro>,
}

/// The frame as the measures read it (`px`, `size`), and when asked the whole frame.
struct Screen {
    px: Vec<u32>,
    whole: Option<Vec<u32>>,
    width: u32,
    height: u32,
    aspect: f32,
}

/// The pickers' view of one loaded core: lines run, poked, probed and rendered on it.
pub struct Session<M: Machine> {
    pub core: M,
    pairs: Vec<(String, String)>,
    pub fps: u32,
    every: u64,
    pub system: &'static System,
    pub record: Record,
    size: Option<(usize, usize)>,
    palette: Palette,
    pub pixels: HashMap<(String, u64), Render>,
    spill: Spill,
    sampler: Sampler,
    /// Frames emulated so far by what they were for (`phase`): the report's `cpu.frames`.
    pub spent: BTreeMap<&'static str, u64>,
    phase: &'static str,
}

impl<M: Machine> Session<M> {
    /// `pairs` None takes the system's own (System.pokes); `spill` is where big states go.
    pub fn new(core: M, fps: f64, system: &'static System, pairs: Option<Vec<(String, String)>>, spill: Spill) -> Session<M> {
        let every = SAMPLE * ((fps / SAMPLE as f64).round_ties_even() as u64).max(1);
        Session {
            core,
            pairs: pairs.unwrap_or_else(|| pokes(system, false)),
            fps: fps.round_ties_even() as u32,
            every,
            system,
            record: Record::default(),
            size: None,
            palette: Palette::default(),
            pixels: HashMap::new(),
            spill,
            sampler: Sampler::default(),
            spent: BTreeMap::new(),
            phase: "line",
        }
    }

    /// Count the frames from here on under `name`; returns what they were counted under.
    pub fn phase(&mut self, name: &'static str) -> &'static str {
        std::mem::replace(&mut self.phase, name)
    }

    fn count(&mut self, frames: u64) {
        *self.spent.entry(self.phase).or_insert(0) += frames;
    }

    // -- running -------------------------------------------------------------------------

    fn run(&mut self, frames: u64, pressed: &BTreeSet<String>) -> Result<(), Error> {
        self.count(frames);
        Ok(self.core.run(frames as u32, pressed)?)
    }

    /// One frame holding `pressed`, to be read when `read` says so: a patched core doesn't
    /// draw the others (docs/vice-patches.md).
    fn step(&mut self, pressed: &BTreeSet<String>, read: bool) -> Result<(), Error> {
        self.count(1);
        Ok(if read { self.core.run(1, pressed) } else { self.core.pass(1, pressed) }?)
    }

    fn run_at(&mut self, pressed: &BTreeMap<u64, BTreeSet<String>>, f: u64, read: bool) -> Result<(), Error> {
        static NONE: BTreeSet<String> = BTreeSet::new();
        self.step(pressed.get(&f).unwrap_or(&NONE), read)
    }

    pub(super) fn restore(&mut self, state: &[u8]) -> Result<(), Error> {
        let r = self.core.restore(state);
        let n = self.core.take_revived();
        if n > 0 {
            self.count(n);
        }
        Ok(r?)
    }

    fn restore_state(&mut self, state: &State) -> Result<(), Error> {
        let bytes = state.bytes().map_err(|e| Error::Core(CoreError(e.to_string())))?;
        self.restore(&bytes)
    }

    /// Restore the latest state of `line` at or before `before`; returns its frame.
    fn restore_line(&mut self, line: &Line, before: i64) -> Result<u64, Error> {
        let Some((&t, state)) = line.states.range(..=before.max(-1) as u64).next_back().filter(|_| before >= 0) else {
            return Err(Error::Core(CoreError(format!("no state on {} before frame {before}", line.name))));
        };
        self.restore_state(state)?;
        Ok(t)
    }

    /// Save a state and grid at the line's current frame so later branches can fork here.
    pub fn checkpoint(&mut self, line: &mut Line) -> Result<Vec<u8>, Error> {
        let s = self.core.save()?;
        line.states.insert(line.at, self.keep(s.clone())?);
        line.grids.insert(line.at, line.prev.clone());
        Ok(s)
    }

    /// The screen's text now, read by the system's walk reader.
    pub(crate) fn screen_text_now(&self) -> String {
        screen_text(&self.core, crate::walk::walk_of(self.system.id).and_then(|w| w.text))
    }

    /// Put the core on `line` just after running `frame` (from a state before it).
    pub fn goto(&mut self, line: &Line, frame: u64) -> Result<(), Error> {
        let t = self.restore_line(line, frame as i64 - 1)?;
        for f in t + 1..=frame {
            self.run_at(&line.pressed, f, f == frame)?;
        }
        Ok(())
    }

    fn shot(&self) -> Result<Shot, Error> {
        self.core.with_frame(Shot::of).ok_or_else(|| Error::Other("AttributeError: the core has shown no frame".into()))
    }

    /// The frame as pixels: what the measures and signatures read (the screen inside the
    /// border, on a system with `inner`; every second pixel of a frame `halve` wide), and
    /// with `whole` all of it.
    fn screen(&mut self, whole: bool) -> Result<Screen, Error> {
        let (halve, inner) = (self.system.halve, self.system.inner);
        let sampler = &mut self.sampler;
        let got = self.core.with_frame(|fr| -> Result<Screen, String> {
            let view = View::of(fr.width, fr.height, halve, inner);
            sampler.read(fr, view)?;
            let all = if !whole || view.is_whole(fr.width, fr.height) { None } else { Some(pixels::to_rgb(fr, 1)?) };
            Ok(Screen { px: Vec::new(), whole: all, width: fr.width, height: fr.height, aspect: fr.aspect })
        });
        let mut s = got.ok_or_else(|| Error::Other("AttributeError: the core has shown no frame".into()))?.map_err(Error::Other)?;
        self.size = Some((self.sampler.width, self.sampler.height));
        s.px = std::mem::take(&mut self.sampler.px);
        if whole && s.whole.is_none() {
            s.whole = Some(s.px.clone());
        }
        Ok(s)
    }

    fn sig_of(&mut self, px: &[u32]) -> Vec<u32> {
        let (w, h) = self.size.expect("measured");
        pixels::settled_signature(px, w, h, &mut self.palette, self.system.dithered)
    }

    fn sig(&mut self) -> Result<Vec<u32>, Error> {
        let s = self.screen(false)?;
        let sig = self.sig_of(&s.px);
        self.sampler.px = s.px;
        Ok(sig)
    }

    /// The numbers the machine's own colours have in this session's signatures (Walk.machine).
    pub fn machine_numbers(&mut self) -> Vec<u32> {
        let colours = crate::walk::walk_of(self.system.id).map_or(Vec::new(), |w| w.machine);
        colours.into_iter().map(|c| self.palette.number(c)).collect()
    }

    /// Whether crackers' words are listened for in memory (crack.rs): the C64's, whose text
    /// is in memory as letters.
    fn listens(&self) -> bool {
        crate::walk::walk_of(self.system.id).is_some_and(|w| w.text == Some(crate::walk::Reader::C64))
    }

    /// Whether the screen at sample `i` of a line was a program of its own, written over when it
    /// was left (crack::emptied).
    pub fn emptied(&mut self, line: &Line, i: usize) -> Option<crate::crack::Emptied> {
        let machine = self.machine_numbers();
        crate::crack::emptied(&line.samples, &line.heard, i, &machine)
    }

    /// How the crackers' words there at sample `i` of a line came, and what of their text is
    /// on the picture (crack::came, crack::shown).
    fn intro(&mut self, line: &Line, i: usize, ram: &[u8], px: &[u32], w: usize, h: usize) -> Option<crate::crack::Intro> {
        let words = crate::crack::said(ram);
        let offered = crate::crack::offered(px, w, h);
        if words == 0 && offered.is_none() {
            return None;
        }
        let machine = self.machine_numbers();
        let came = crate::crack::came(&line.samples, &line.heard, i, words, &machine);
        let shown = crate::crack::shown(ram, px, w, h);
        // Words there since a search's line left the walk's came before it, not with this screen.
        let old = line.name.starts_with(SEARCHED)
            && shown.is_empty()
            && line.samples[i].frame <= line.samples[0].frame + came.since + 2 * crate::crack::LISTEN;
        if old && offered.is_none() {
            return None;
        }
        Some(crate::crack::Intro { came, shown, offered })
    }

    /// How many cells across a signature is.
    pub fn sig_width(&self) -> Option<usize> {
        self.size.map(|(w, _)| (SIG / 2..w).step_by(SIG).len())
    }

    /// Run `line` on to frame `upto`, sampling every SAMPLE frames and saving a state every
    /// `every` (and one at power-on). `observer` may add presses from the next frame. `watch`
    /// is shown every frame before the line's first press (a tape's loading screen).
    pub fn extend(
        &mut self,
        line: &mut Line,
        upto: u64,
        mut observer: Option<&mut dyn Observer>,
        mut watch: Option<&mut zx::Watch>,
    ) -> Result<(), Error> {
        if line.at == 0 && !line.states.contains_key(&0) && self.system.boot_state {
            if let Ok(s) = self.core.save() {
                line.states.insert(0, self.keep(s)?);
            }
        }
        let cells = self.system.cells;
        let wants_whole = observer.as_ref().is_some_and(|o| o.wants_whole());
        let reader = if observer.is_some() { crate::walk::walk_of(self.system.id).and_then(|w| w.text) } else { None };
        let listens = self.listens();
        for f in line.at + 1..=upto {
            line.at = f;
            let watched = watch.as_ref().is_some_and(|w| !w.done(f)) && line.pressed.keys().next().is_none_or(|&first| f < first);
            // Without a state from power-on (System.boot_state), samples wait for the first
            // state: a frame before it can't be made again.
            let sample = f % SAMPLE == 0 && (!line.states.is_empty() || self.system.boot_state);
            self.run_at(&line.pressed, f, sample || watched)?;
            if let Some(w) = watch.as_deref_mut().filter(|_| watched) {
                if self.core.with_frame(|fr| w.look(fr)).is_some() {
                    w.keep(f, self.core.save().ok());
                }
            }
            if sample {
                let (halve, inner) = (self.system.halve, self.system.inner);
                let sampler = &mut self.sampler;
                let read = self.core.with_frame(|fr| -> Result<Option<Grid>, String> {
                    let view = View::of(fr.width, fr.height, halve, inner);
                    sampler.read(fr, view)?;
                    let whole = (wants_whole && !view.is_whole(fr.width, fr.height))
                        .then(|| pixels::to_rgb(fr, 1).map(|px| pixels::grid(&px, fr.width as usize, fr.height as usize, pixels::GRID)))
                        .transpose()?;
                    Ok(whole)
                });
                if let Some(read) = read {
                    let whole = read.map_err(Error::Other)?;
                    self.size = Some((self.sampler.width, self.sampler.height));
                    let (m, grid, drawn) = self.measure(line.prev.as_deref(), cells);
                    let mut sig = Vec::new();
                    pixels::grid_signature(&grid, &mut self.palette, &mut sig);
                    let grid = Rc::new(grid);
                    line.prev = Some(drawn.map_or_else(|| grid.clone(), Rc::new));
                    let samples = Rc::make_mut(&mut line.samples);
                    line.index.insert(f, samples.len());
                    samples.push(Sample { frame: f, bg: m.bg, detail: m.detail, colours: m.colours, diff: m.diff, sig });
                    if listens && f % crate::crack::LISTEN == 0 {
                        if let Some(ram) = self.core.ram() {
                            line.heard.push(crate::crack::Look::at(f, ram));
                        }
                    }
                    if let Some(o) = observer.as_deref_mut() {
                        let core = &self.core;
                        let mut text = || screen_text(core, reader);
                        for p in o.observe(f, &grid, whole.as_ref(), &mut text) {
                            line.press(p.frame, &p.buttons, p.hold);
                        }
                    }
                }
            }
            if f % self.every == 0 {
                if let Ok(s) = self.core.save() {
                    line.states.insert(f, self.keep(s)?);
                    line.grids.insert(f, line.prev.clone());
                }
            }
            if sample && observer.as_ref().is_some_and(|o| o.over()) {
                break;
            }
        }
        Ok(())
    }

    fn keep(&mut self, state: Vec<u8>) -> Result<State, Error> {
        // A search's lines add up to hundreds.
        let kept = if self.system.explore { self.spill.put(&state) } else { self.spill.keep(state) };
        kept.map_err(|e| Error::Other(format!("OSError: {e}")))
    }

    /// The machine as it was before its first frame, as `boot`, a line from there, saved it.
    pub fn power_on(&mut self, boot: Option<&Line>) -> Result<(), Error> {
        let state = boot.and_then(|l| l.states.get(&0)).ok_or_else(|| missing(0))?;
        self.restore_state(state)
    }

    /// A line that shares `line`'s frames up to `frame` and has one sample, on `frame`, which
    /// need not be a sample frame: the moment a loading screen showed (zx::Watch). `state` is
    /// the core's state the frame before (Fuse's from a tape still loading don't restore, so
    /// the line's own won't do).
    pub fn catch(&mut self, line: &Line, frame: u64, name: &str, state: &[u8]) -> Result<Line, Error> {
        let t = frame - 1;
        let mut new = Line::with_pressed(name, line.pressed.range(..=frame).map(|(&f, b)| (f, b.clone())).collect());
        (new.start, new.at) = (t, frame);
        new.states.insert(t, self.keep(state.to_vec())?);
        self.restore(state)?;
        self.run_at(&new.pressed, frame, true)?;
        let s = self.screen(false)?;
        let sig = self.sig_of(&s.px);
        self.sampler.px = s.px;
        let (m, grid, drawn) = self.measure(None, self.system.cells);
        new.prev = Some(Rc::new(drawn.unwrap_or(grid)));
        new.index.insert(frame, 0);
        new.samples = Rc::new(vec![Sample { frame, bg: m.bg, detail: m.detail, colours: m.colours, diff: m.diff, sig }]);
        Ok(new)
    }

    /// A new line that shares `line`'s first `at` frames (a state frame) and goes on from there.
    pub fn fork(&mut self, line: &Line, at: u64, name: &str) -> Result<Line, Error> {
        let new = Line {
            name: name.into(),
            start: at,
            at,
            pressed: line.pressed.range(..=at).map(|(&f, b)| (f, b.clone())).collect(),
            states: line.states.range(..=at).map(|(&f, s)| (f, s.clone())).collect(),
            grids: line.grids.range(..=at).map(|(&f, g)| (f, g.clone())).collect(),
            prev: line.grids.get(&at).cloned().flatten(),
            samples: Rc::new(Vec::new()),
            index: HashMap::new(),
            heard: Vec::new(),
        };
        let state = line.states.get(&at).ok_or_else(|| missing(at))?;
        self.restore_state(state)?;
        Ok(new)
    }

    // -- the answers the pickers ask for ---------------------------------------------------

    /// The screen PRESS + AFTER frames on from state t with Start held for PRESS.
    pub fn probe(&mut self, boot: &Line, t: u64) -> Result<Vec<u32>, Error> {
        let state = boot.states.get(&t).ok_or_else(|| missing(t))?;
        self.restore_state(state)?;
        self.count(PRESS);
        self.core.pass(PRESS as u32, &keys(self.system.start_button))?;
        self.run(AFTER, &BTreeSet::new())?;
        let sig = self.sig()?;
        self.record.probes.insert(t, sig.clone());
        Ok(sig)
    }

    /// Whether the game answers the pad at sample i: from the state a second or more before it,
    /// hold Right up to its frame, then Left from the same state; the two frames differ, in any
    /// pixel (a crosshair is a few pixels). Titles, story pages, cutscenes and a paused game run
    /// the same either way. A system may name more pairs to try when one doesn't differ
    /// (System.pokes: a snake ignores the way it is going and the way back; a Spectrum game may
    /// read only its cursor or Sinclair joystick), and may keep the line's own presses other
    /// than the directions on the way (System.poke_presses: the key that left a menu a moment
    /// before). A pair of number keys answers only when holding the key goes further than
    /// tapping it, and neither key, held or tapped, takes the screen probe::LEFT or more from
    /// where pressing nothing leaves it: a menu reads number keys as its choices (Snake's skill
    /// levels, One-Way's 1 Start and 2 Continue), and a choice goes the same way tapped or held,
    /// or to another screen, while play goes on for as long as a key is held, on the same
    /// screen. The machine's own screen answering (a DOS question printing the arrow keys,
    /// BASIC's prompt typing P or O) isn't play either (`words`). A number pair is held and
    /// tapped only after the line's own number keys in the poke's second are let go: Snake's
    /// script pressed 1 there, the menu read it with the poke's 2, and tapping 2 and holding it
    /// differed (2026-12-16). Nor does a pair whose two screens are both screens the line shows
    /// by itself a moment before or after, with nothing held (`only_timing`): the keys slowed
    /// the screen's own drawing or animation, they didn't move anything in it. On a system with
    /// System.poke_longer a screen holding still that no pair answered is poked again from the
    /// state a second further back: a game that reads its keys only now and then may not have
    /// read them in the first (3D Dungeon, 2026-12-16).
    ///
    /// On DOS a screen holding still (poked as play may wait for a key: System.waits) doesn't
    /// answer when the pair takes it to two screens (over OTHER_SCREEN of their pixels differ):
    /// ZZT's setup question left for its menu sooner or later by the key held (2026-12-16). A
    /// snake turned back into itself (Zmiy's) changes far less.
    ///
    /// A system with a mouse (System.clicks) then tries the mouse when no pair answered, on a
    /// screen moving by itself (a still dialog's buttons and sliders answer clicks too): a click
    /// at one spot near the pointer, then at another, the pointer brought back each time
    /// (`click`). A screen that does the same whatever the click (a "click to start" page, which
    /// any click leaves) doesn't answer, nor one the mouse leaves as it was (no pointer, no
    /// click read: one run, the line's own sample standing for the screen with nothing done),
    /// nor a click that takes the screen probe::LEFT or more from it (a menu's choice); Block
    /// Drop's stack does (2026-12-16).
    pub fn poke(&mut self, line: &Line, i: usize) -> Result<bool, Error> {
        let s = line.samples[i].frame;
        let t = match self.restore_line(line, s as i64 - self.fps as i64) {
            Ok(t) => t,
            Err(Error::Core(_)) => return Ok(self.keep_poke(line, s, false)),
            Err(e) => return Err(e),
        };
        let moves = probe::moving(&line.samples, i, self.fps);
        let mut answer = self.pairs_answer(line, t, s, moves)?;
        if answer.is_none() && self.system.poke_longer && !moves {
            let longer =
                (t as i64 - self.fps as i64 >= 0).then(|| line.states.range(..=t - self.fps as u64).next_back().map(|(&f, _)| f)).flatten();
            if let Some(longer) = longer {
                self.restore_state(&line.states[&longer])?;
                answer = self.pairs_answer(line, longer, s, moves)?;
            }
        }
        if let Some(a) = answer {
            return Ok(self.keep_poke(line, s, a));
        }
        let own = self.own(line, t, s);
        if !self.system.clicks.is_empty() && moves {
            let nothing = line.samples[i].sig.clone();
            let (first, a) = self.click(line, t, s, &own, self.system.clicks[0])?;
            if differ(&a, &nothing) == 0.0 {
                return Ok(self.keep_poke(line, s, false));
            }
            let (second, b) = self.click(line, t, s, &own, self.system.clicks[1])?;
            if first.data != second.data && [&a, &b].iter().all(|x| differ(x, &nothing) < LEFT) {
                let w = self.words(&first)?;
                return Ok(self.keep_poke(line, s, !w));
            }
        }
        Ok(self.keep_poke(line, s, false))
    }

    fn keep_poke(&mut self, line: &Line, frame: u64, v: bool) -> bool {
        keep(&mut self.record.pokes, &line.name, frame, v.into());
        v
    }

    /// The line's own presses a poke from state t to frame s keeps (System.poke_presses).
    fn own(&self, line: &Line, t: u64, s: u64) -> BTreeMap<u64, BTreeSet<String>> {
        if !self.system.poke_presses {
            return BTreeMap::new();
        }
        line.pressed
            .range(t + 1..=s)
            .map(|(&f, b)| (f, b.iter().filter(|k| !DIRECTIONS.contains(&k.as_str())).cloned().collect()))
            .collect()
    }

    fn held(own: &BTreeMap<u64, BTreeSet<String>>, f: u64, extra: Option<&BTreeSet<String>>) -> BTreeSet<String> {
        let mut out = own.get(&f).cloned().unwrap_or_default();
        if let Some(e) = extra {
            out.extend(e.iter().cloned());
        }
        out
    }

    /// The pairs from state t (restored) to frame s: whether the first pair that answers
    /// found play (not words), or None when none answered.
    fn pairs_answer(&mut self, line: &Line, t: u64, s: u64, moves: bool) -> Result<Option<bool>, Error> {
        let own = self.own(line, t, s);
        let still_dos = self.system.font == "dos" && !moves;
        let zx = self.system.font == "rom";
        let pairs = self.pairs.clone();
        for (k, (one, other)) in pairs.iter().enumerate() {
            let mut screens: Vec<Shot> = Vec::new();
            let mut sigs: Vec<Vec<u32>> = Vec::new();
            let number = numbers(one);
            let lead =
                if number { own.iter().filter(|(_, b)| b.iter().any(|k| numbers(k))).map(|(&f, _)| f).max().unwrap_or(t) } else { t };
            for held in [one, other] {
                if k > 0 || !screens.is_empty() {
                    self.restore_state(&line.states[&t])?;
                }
                let held = keys(held);
                for f in t + 1..=s {
                    let p = Self::held(&own, f, (f > lead).then_some(&held));
                    self.step(&p, f == s)?;
                }
                screens.push(self.shot()?);
                if number || zx {
                    sigs.push(self.sig()?);
                }
            }
            if self.same_shots(&screens[0], &screens[1])? {
                continue;
            }
            if !number && zx {
                if let Some(nothing) = line.index.get(&s).map(|&idx| &line.samples[idx].sig) {
                    if differ(&sigs[0], nothing) >= LEFT && differ(&sigs[1], nothing) >= LEFT && apart(&sigs[0], &sigs[1]) < 0.25 {
                        continue; // both keys dismissed an animated title to the same screen
                    }
                }
            }
            let words = self.words(&screens[0])?;
            if still_dos && shots_apart(&screens[0], &screens[1])? > OTHER_SCREEN {
                continue; // a still screen the two keys took to two screens: a question, not play
            }
            if number {
                let taps = [self.from(line, t, s, &own, one, TAP, Some(lead))?, self.from(line, t, s, &own, other, TAP, Some(lead))?];
                let nothing = self.from(line, t, s, &own, "", 0, None)?;
                if taps.iter().zip(&sigs).any(|(tap, sig)| differ(tap, sig) == 0.0)
                    || sigs.iter().chain(&taps).any(|sig| differ(sig, &nothing) >= LEFT)
                {
                    continue; // a menu's choice: it went the same way tapped or held, or to another screen
                }
            }
            if self.only_timing(line, t, s, &own, &screens)? {
                continue; // the keys put the screen's own animation out of step, nothing more
            }
            let goes_on = self.system.goes_on.iter().any(|(a, b)| a == one && b == other);
            if goes_on && !self.goes_on(line, t, s, &own, (one, other), &screens)? {
                continue; // what the keys changed stayed as they left it: a menu's cursor
            }
            return Ok(Some(!words));
        }
        Ok(None)
    }

    /// Whether what a pair changed goes on changing once the keys are let go. Each key is held
    /// from state t to frame s again, then nothing for a second. The pixels where the two lines
    /// differ then are the pair's doing, less those the line changes by itself with nothing held
    /// from t on (its own animation, which a key held can put out of step). The pair goes on
    /// when MOVED of those are new: the lines didn't differ there at s. A snake turned up and
    /// one turned down go on their ways (NGE Nibbles'); a menu's cursor moved up and one moved
    /// down stay where the keys left them, blinking or cycling its colours there or not (Mirror
    /// Magic's, Mistral Report's, 2026-12-16).
    fn goes_on(
        &mut self,
        line: &Line,
        t: u64,
        s: u64,
        own: &BTreeMap<u64, BTreeSet<String>>,
        pair: (&str, &str),
        screens: &[Shot],
    ) -> Result<bool, Error> {
        let after = s + self.fps as u64;
        let every = pixels::step(screens[0].width, self.system.halve);
        let size = (screens[0].width, screens[0].height);
        let pixels_now = |me: &Self| -> Result<Option<Vec<u32>>, Error> {
            let shot = me.shot()?;
            if (shot.width, shot.height) == size {
                Ok(Some(shot.rgb(every)?))
            } else {
                Ok(None)
            }
        };
        self.restore_state(&line.states[&t])?;
        let mut moving: Vec<bool> = Vec::new();
        let mut prev: Option<Vec<u32>> = None;
        for f in t + 1..=after {
            let p = Self::held(own, f, None);
            let read = (f - t).is_multiple_of(SAMPLE) || f == after;
            self.step(&p, read)?;
            if read {
                let Some(px) = pixels_now(self)? else { return Ok(true) };
                if let Some(prev) = &prev {
                    if moving.len() < px.len() {
                        moving.resize(px.len(), false);
                    }
                    for (i, (x, y)) in prev.iter().zip(&px).enumerate() {
                        moving[i] |= x != y;
                    }
                }
                prev = Some(px);
            }
        }
        let mut later = Vec::new();
        for held in [pair.0, pair.1] {
            self.restore_state(&line.states[&t])?;
            let held = keys(held);
            for f in t + 1..=s {
                let p = Self::held(own, f, Some(&held));
                self.step(&p, false)?;
            }
            self.run(after - s, &BTreeSet::new())?;
            later.push(pixels_now(self)?);
        }
        let (a0, b0) = (screens[0].rgb(every)?, screens[1].rgb(every)?);
        let (Some(a1), Some(b1)) = (&later[0], &later[1]) else { return Ok(true) };
        if a0.len() != b0.len() {
            return Ok(true);
        }
        let (mut gap, mut moved) = (0usize, 0usize);
        for (i, (((x0, y0), x1), y1)) in a0.iter().zip(&b0).zip(a1).zip(b1).enumerate() {
            if x1 != y1 && !moving.get(i).copied().unwrap_or(false) {
                gap += 1;
                moved += (x0 == y0) as usize;
            }
        }
        Ok(gap > 0 && moved as f64 >= MOVED * gap as f64)
    }

    /// Whether a poke's two screens are both screens the line shows by itself, with the keys
    /// held for none of it: each is a frame run from state t with only the line's `own` presses,
    /// from t on to a second after s. The keys then moved the screen's own animation on or back,
    /// not anything in it: a BASIC loop reading the keyboard runs slower while a key is down, so
    /// ParaZXland's "Press any key" bar cycled its colours out of step (2026-12-16), and a menu
    /// drawing itself draws more slowly. Play puts the player where nothing but the key takes
    /// it.
    fn only_timing(&mut self, line: &Line, t: u64, s: u64, own: &BTreeMap<u64, BTreeSet<String>>, screens: &[Shot]) -> Result<bool, Error> {
        let mut wanted: Vec<&[u8]> = vec![&screens[0].data];
        if screens[1].data != screens[0].data {
            wanted.push(&screens[1].data);
        }
        self.restore_state(&line.states[&t])?;
        for f in t + 1..=s + self.fps as u64 {
            let p = Self::held(own, f, None);
            self.run(1, &p)?;
            let now = self.core.with_frame(|fr| wanted.iter().position(|w| *w == fr.data)).flatten();
            if let Some(k) = now {
                wanted.remove(k);
            }
            if wanted.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The frame and signature at frame s from state t with the line's `own` presses, the
    /// mouse moved by `spot` over GLIDE frames, its left button clicked for TAP frames, and
    /// moved back over GLIDE frames.
    fn click(
        &mut self,
        line: &Line,
        t: u64,
        s: u64,
        own: &BTreeMap<u64, BTreeSet<String>>,
        spot: (i32, i32),
    ) -> Result<(Shot, Vec<u32>), Error> {
        self.restore_state(&line.states[&t])?;
        let step = |v: i32| (v as f64 / GLIDE as f64).round_ties_even() as i64;
        let there: BTreeSet<String> =
            [(spot.0, "x"), (spot.1, "y")].iter().filter(|(v, _)| *v != 0).map(|(v, a)| format!("m:{a}{}", step(*v))).collect();
        let back: BTreeSet<String> = there.iter().map(|n| n.replace(":x", ":x-").replace(":y", ":y-").replace("--", "")).collect();
        let mut plan: Vec<BTreeSet<String>> = Vec::new();
        plan.extend(std::iter::repeat_n(there.clone(), GLIDE as usize));
        plan.extend(std::iter::repeat_n(keys("m:click"), TAP as usize));
        plan.extend(std::iter::repeat_n(back, GLIDE as usize));
        for (n, f) in (t + 1..=s).enumerate() {
            let p = Self::held(own, f, plan.get(n));
            self.step(&p, f == s)?;
        }
        Ok((self.shot()?, self.sig()?))
    }

    /// The signature at frame s from state t with the line's `own` presses and `keys` held
    /// for `tap` frames after frame `lead` (t when None; no tap: nothing more held).
    #[allow(clippy::too_many_arguments)]
    fn from(
        &mut self,
        line: &Line,
        t: u64,
        s: u64,
        own: &BTreeMap<u64, BTreeSet<String>>,
        held: &str,
        tap: u64,
        lead: Option<u64>,
    ) -> Result<Vec<u32>, Error> {
        self.restore_state(&line.states[&t])?;
        let extra = if held.is_empty() { BTreeSet::new() } else { keys(held) };
        let lead = lead.unwrap_or(t);
        for f in t + 1..=s {
            let on = lead < f && f <= lead + tap;
            let p = Self::held(own, f, on.then_some(&extra));
            self.step(&p, f == s)?;
        }
        self.sig()
    }

    /// Whether what answered a poke is words in the machine's own font, on a system that reads
    /// one: on the Spectrum BASIC's own screen (zx::basic_screen), whose prompt types the keys a
    /// poke holds (3D Dungeon's listing, 2026-12-16), or the attribute cells that differ between
    /// the poke's two screens showing letters, in the ROM's font or the game's own, on either
    /// more than anything else (zx::changed_words): a menu's choice toggled, a line of words
    /// scrolling out of step (ParaZXland's, 2026-12-16); on DOS the cells that differ between
    /// the poke's two screens (the core's frame and `other`) showing words on either more than
    /// they show anything else (dos::changed_words): a setup question printing the arrow keys, a
    /// menu's bar moving over its words. Neither is play. A player walking a board of words is
    /// (ZZT's, whose whole screen reads as a page of words: a poke on it never answered while
    /// the screen was asked, 2026-12-16).
    fn words(&mut self, other: &Shot) -> Result<bool, Error> {
        match self.system.font {
            "rom" => {
                let now = self.shot()?;
                let (px, w, h) = (now.rgb(1)?, now.width as usize, now.height as usize);
                let text = zx::text(&px, w, h, zx::Font::rom());
                if zx::basic_screen(&px, text.rom, text.filled) {
                    return Ok(true);
                }
                if (other.width, other.height) != (now.width, now.height) {
                    return Ok(false);
                }
                let (words, rest) = zx::changed_words(&other.rgb(1)?, &px, w, h, zx::Font::rom());
                Ok(words > 0 && words >= rest)
            }
            "dos" => {
                let now = self.shot()?;
                if (other.width, other.height) != (now.width, now.height) {
                    return Ok(false);
                }
                let (w, h) = (now.width as usize, now.height as usize);
                let (words, rest) = crate::dos::changed_words(&other.rgb(1)?, &now.rgb(1)?, w, h);
                Ok(words >= rest)
            }
            _ => Ok(false),
        }
    }

    /// How far the screen a little after `press` is from the screen with nothing pressed
    /// from the press on (probe::AFTER frames after letting go, or the system's `settle`,
    /// on a sample).
    pub fn effect(&mut self, line: &Line, press: &Press) -> Result<Option<f64>, Error> {
        let (p, hold) = (press.frame, press.hold);
        let after = if self.system.settle != 0.0 { (self.system.settle * self.fps as f64).round_ties_even() as u64 } else { AFTER };
        let j = (p + hold + after).div_ceil(SAMPLE) * SAMPLE;
        let Some(&k) = line.index.get(&j) else {
            keep(&mut self.record.effects, &line.name, p, Value::Null);
            return Ok(None);
        };
        let t = self.restore_line(line, p as i64 - 1)?;
        for f in t + 1..p {
            self.run_at(&line.pressed, f, false)?;
        }
        self.run(j - p + 1, &BTreeSet::new())?;
        let measure = |a: &[u32], b: &[u32], bg_b: f64| -> f64 {
            let d = differ(a, b);
            if self.system.explore && d < LEFT && bg_b >= 0.85 {
                let ap = apart(a, b);
                if ap >= 0.30 {
                    return ap;
                }
            }
            d
        };
        let sig = self.sig()?;
        let mut value = measure(&sig, &line.samples[k].sig, line.samples[k].bg);
        if self.system.explore && value < LEFT {
            let after2 = (3.6 * self.fps as f64).round_ties_even() as u64;
            let next_p = line.pressed.range(p + hold + 1..).next().map(|(&f, _)| f);
            let max_j = next_p.map_or(u64::MAX, |np| np.saturating_sub(1) / SAMPLE * SAMPLE);
            let j2 = ((p + hold + after2).div_ceil(SAMPLE) * SAMPLE).min(max_j);
            if j2 > j {
                if let Some(&k2) = line.index.get(&j2) {
                    self.run(j2 - j, &BTreeSet::new())?;
                    let sig2 = self.sig()?;
                    value = value.max(measure(&sig2, &line.samples[k2].sig, line.samples[k2].bg));
                }
            }
        }
        let value = round(value, 4);
        keep(&mut self.record.effects, &line.name, p, float(value));
        Ok(Some(value))
    }

    /// The screen Start leads to from the title: a line from state t with Start held for
    /// probe::PRESS frames, then nothing, run probe::AFTER frames and a second more (so a poke
    /// there starts after Start is let go). Thwaite's "Press Start Button" page leads to its
    /// logo menu, the better title.
    pub fn land(&mut self, boot: &Line, t: u64) -> Result<Line, Error> {
        let mut line = self.fork(boot, t, "landing")?;
        line.press(t + 1, self.system.start_button, PRESS);
        self.extend(&mut line, t + PRESS + AFTER + self.fps as u64, None, None)?;
        Ok(line)
    }

    /// The screens behind the first one: Start from state t, then confirm and Start in turn, one
    /// every MENU_SECONDS, so a menu of languages or a publisher's page gives way to the title.
    pub fn menus(&mut self, boot: &Line, t: u64) -> Result<Line, Error> {
        let mut line = self.fork(boot, t, "menus")?;
        let every = probe::MENU_SECONDS * self.fps as u64;
        let second = if self.system.confirm_button != self.system.start_button {
            self.system.confirm_button
        } else {
            self.system.alt_buttons.first().copied().unwrap_or(self.system.confirm_button)
        };
        for k in 0..probe::MENU_PRESSES {
            line.press(t + 1 + k * every, if k % 2 == 0 { self.system.start_button } else { second }, PRESS);
        }
        self.extend(&mut line, t + probe::MENU_PRESSES * every, None, None)?;
        Ok(line)
    }

    /// Render a frame as a take and measure what the pixel rules read: its id, whether it
    /// rendered the same as its sample (`repeats`), its glyph cells, its coarse signature
    /// and the colours striping its border (`bars`, when more than one).
    pub fn look(&mut self, line: &Line, frame: u64) -> Result<Facts, Error> {
        let key = (line.name.clone(), frame);
        if !self.pixels.contains_key(&key) {
            let r = self.render(line, frame)?;
            self.pixels.insert(key.clone(), r);
        }
        let r = &self.pixels[&key];
        let mut facts = Facts::new();
        facts.insert("take".into(), pixels::take_id(r.width, r.height, &r.pixels).into());
        facts.insert("width".into(), r.width.into());
        facts.insert("height".into(), r.height.into());
        facts.insert("repeats".into(), r.repeats.into());
        facts.insert("glyphs".into(), r.glyphs.into());
        facts.insert("filled".into(), r.filled.into());
        if let Some((letters, lines)) = r.text_words {
            facts.insert("letters".into(), letters.into());
            facts.insert("lines".into(), lines.into());
        }
        facts.insert("screen".into(), r.screen.clone().into());
        if r.machine {
            facts.insert("machine".into(), true.into());
        }
        if r.noise {
            facts.insert("noise".into(), true.into());
        }
        if r.utility {
            facts.insert("utility".into(), true.into());
        }
        if r.title_prompt {
            facts.insert("title_prompt".into(), true.into());
        }
        if !r.words.is_empty() {
            facts.insert("words".into(), r.words.iter().map(|w| Value::from(w.as_str())).collect());
        }
        if let Some(i) = &r.intro {
            i.tell(&mut facts);
        }
        if r.bars > 1 {
            facts.insert("bars".into(), r.bars.into());
        }
        keep(&mut self.record.looks, &line.name, frame, Value::Object(facts.clone()));
        Ok(facts)
    }

    /// The frame again, as a take: pixel rules run on the native frame, then systems with
    /// `aspect` scale the output pixels before hashing and PNG encoding.
    pub fn render(&mut self, line: &Line, frame: u64) -> Result<Render, Error> {
        self.goto(line, frame)?;
        let s = self.screen(true)?;
        let (s_w, s_h, aspect) = (s.width, s.height, s.aspect);
        let sig = self.sig_of(&s.px);
        let k = *line.index.get(&frame).ok_or_else(|| missing(frame))?;
        let repeats = sig == line.samples[k].sig || (self.system.font == "rom" && differ(&sig, &line.samples[k].sig) <= 0.04);
        let mut full = s.whole.expect("asked for whole");
        self.sampler.px = s.px;
        if self.system.greys {
            full = pixels::snap_greys(full, 8);
        }
        // The crack intro's words in the text on the screen just rendered, on a system whose
        // walk reads it (the C64's from its memory), and whether the text is the machine's own
        // on a screen in nothing but its colours. Bluemoon's and Streets of London's BASIC
        // screens were their titles once every render repeated: the cursor's blink, out of step
        // in a second run, had turned them down as unstable (2026-12-17).
        let (nw, nh) = (s.width as usize, s.height as usize);
        let (mut words, mut machine, mut txt) = (Vec::new(), false, String::new());
        if let Some((walk, reader)) = crate::walk::walk_of(self.system.id).and_then(|w| w.text.map(|r| (w, r))) {
            txt = crate::walk::read_text(reader, self.core.ram(), self.core.aux(), nw, nh, &full);
            words = takes::intro_words(&txt);
            machine = walk.machine_screen(&txt, nw, &full);
        }
        let ram = if self.listens() { self.core.ram().map(<[u8]>::to_vec) } else { None };
        let intro = ram.and_then(|ram| self.intro(line, k, &ram, &full, nw, nh));
        let (glyphs, filled, text_words) = match self.system.font {
            "rom" => {
                let text = zx::text(&full, nw, nh, zx::Font::rom());
                let read = zx::read(&full, nw, nh);
                machine = zx::is_machine(&full, &read, text.rom, text.filled);
                if txt.is_empty() {
                    txt = read;
                }
                (text.any, text.filled, Some((text.letters, text.lines)))
            }
            "dos" => {
                let (glyphs, filled) = crate::dos::letters(&full, nw, nh);
                (glyphs, filled, None)
            }
            _ => {
                let page = pixels::page(&full, nw, nh, self.sampler.tally());
                (page.glyphs, page.filled, Some((page.letters, page.lines)))
            }
        };
        let screen = pixels::screen(&full, nw, nh);
        let bars = pixels::bars(&full, nw, nh, self.system.border as usize);
        let colours = self.sampler.colours(&full);
        let (letters, lines_n) = text_words.unwrap_or((0, 0));
        let s = &line.samples[k];
        let noise = crate::noise::is_noise(self.system.id, &full, nw, nh, glyphs, letters, colours);
        let utility = line.name != "loading" && crate::noise::is_utility_screen(&txt, s.bg, colours, glyphs, filled, letters, lines_n);
        let title_prompt =
            line.name != "loading" && crate::noise::is_title_prompt(&txt, s.bg, s.detail, colours, glyphs, filled, letters, lines_n);
        let (width, height, pixels) = if self.system.aspect { pixels::scale_aspect(s_w, s_h, full, aspect) } else { (s_w, s_h, full) };
        Ok(Render {
            width,
            height,
            pixels,
            repeats,
            glyphs,
            filled,
            text_words,
            screen,
            bars,
            words,
            machine,
            noise,
            utility,
            title_prompt,
            intro,
        })
    }
}

/// The screen's text now, read by a system's walk reader from the core's frame and memory
/// ("" with no reader or no frame).
pub fn screen_text<M: Machine>(core: &M, reader: Option<crate::walk::Reader>) -> String {
    let Some(reader) = reader else { return String::new() };
    core.with_frame(|fr| match pixels::to_rgb(fr, 1) {
        Ok(rgb) => crate::walk::read_text(reader, core.ram(), core.aux(), fr.width as usize, fr.height as usize, &rgb),
        Err(_) => String::new(),
    })
    .unwrap_or_default()
}

/// The share of pixels that differ between two frames, 1 for two sizes.
fn shots_apart(a: &Shot, b: &Shot) -> Result<f64, Error> {
    if (a.width, a.height) != (b.width, b.height) {
        return Ok(1.0);
    }
    let (pa, pb) = (a.rgb(1)?, b.rgb(1)?);
    Ok(pixels::ne_count(&pa, &pb) as f64 / pa.len().max(1) as f64)
}

// -- deciding (decide.rs) ----------------------------------------------------------------

mod advance;
mod decide;
mod dither;
pub(crate) use decide::sparse;
pub use decide::*;

mod explore;
mod fallback;
pub mod hand;
mod pc;
pub use explore::Quest;
pub(crate) use explore::{at_play, fire_of, flickers};

mod replay;
pub use replay::{fixture, picked, replay, summary};

mod search;
mod spectrum;
pub use advance::{advance, capture as advance_capture, presses, way, Beat, Way, WAYS};
pub(crate) use search::wordy;
pub use search::{played, Answer, Find, Hunt, FINDS, SEARCHED, WATCH};
pub(crate) use spectrum::front as spectrum_front;

// -- running the pickers on a core --------------------------------------------------------

/// The live oracle: a session and the lines it ran.
pub struct Live<'s, M: Machine> {
    pub session: &'s mut Session<M>,
    pub lines: Vec<Line>,
    /// The line effects are measured on (a walk's or a script's).
    pub main: String,
    pub hunt: Option<Hunt>,
    pub quest: Quest,
}

impl<M: Machine> Live<'_, M> {
    fn take_line(&mut self, name: &str) -> Line {
        let k = self.lines.iter().position(|l| l.name == name).expect("a line the pickers made");
        self.lines.remove(k)
    }

    fn with_line<R>(&mut self, name: &str, f: impl FnOnce(&mut Session<M>, &Line) -> R) -> R {
        let line = self.lines.iter().find(|l| l.name == name).expect("a line the pickers made");
        f(self.session, line)
    }
}

impl<M: Machine> Oracle for Live<'_, M> {
    fn probe(&mut self, t: u64) -> Result<Vec<u32>, Error> {
        self.with_line("boot", |s, l| s.probe(l, t))
    }

    fn play_from(&mut self, branch: u64) -> Result<Samples, Error> {
        let boot = self.take_line("boot");
        let fps = self.session.fps;
        let made: Result<Line, Error> = (|| {
            let mut played = self.session.fork(&boot, branch, "played")?;
            let start_button = self.session.system.start_button;
            played.press(branch + 1, start_button, PRESS);
            let mut policy =
                Policy::new(fps, branch + PRESS + 1, SAMPLE, self.session.system.still_buttons(), self.session.system.confirm_button);
            self.session.extend(&mut played, branch + PLAY_SECONDS * fps as u64, Some(&mut policy), None)?;
            Ok(played)
        })();
        self.lines.insert(0, boot);
        let played = made?;
        let samples = played.samples.clone();
        self.lines.push(played);
        Ok(samples)
    }

    fn land(&mut self, t: u64) -> Result<Samples, Error> {
        let line = self.with_line("boot", |s, l| s.land(l, t))?;
        let samples = line.samples.clone();
        self.lines.push(line);
        Ok(samples)
    }

    fn menus(&mut self, t: u64) -> Result<Option<Samples>, Error> {
        if !self.session.system.menus {
            return Ok(None);
        }
        let line = self.with_line("boot", |s, l| s.menus(l, t))?;
        let samples = line.samples.clone();
        self.lines.push(line);
        Ok(Some(samples))
    }

    fn title_first(&self) -> bool {
        self.session.system.title_first
    }

    fn sig_width(&self) -> Option<usize> {
        self.session.sig_width()
    }

    fn answer(&mut self, line: &str, frame: u64) -> Result<Option<Value>, Error> {
        if !self.session.system.search && !self.session.system.explore {
            return Ok(None);
        }
        let moved = self.with_line(line, |s, l| s.answer_at(l, frame))?;
        keep(&mut self.session.record.moved, line, frame, moved.clone());
        Ok(Some(moved))
    }

    fn search(&mut self, t: u64, reach: bool) -> Result<Option<(String, Samples, u64, f64)>, Error> {
        if !self.session.system.search {
            return Ok(None);
        }
        let budget = self.session.system.search_frames;
        let mut hunt = self.hunt.take().unwrap_or_else(|| Hunt::new(t, budget));
        let found = self.with_line("boot", |s, l| s.hunt(l, &mut hunt, reach));
        self.hunt = Some(hunt);
        Ok(found?.map(|Find { line, from, share }| {
            self.session.record.found.insert(line.name.clone(), json!([from, float(share), reach]));
            let out = (line.name.clone(), line.samples.clone(), from, share);
            self.lines.push(line);
            out
        }))
    }

    fn explores(&self) -> bool {
        self.session.system.explore
    }

    fn explore(&mut self, reach: bool, title: u64) -> Result<Option<Searched>, Error> {
        let mut quest = std::mem::take(&mut self.quest);
        quest.past(title);
        let main = self.main.clone();
        let found = self.with_line(&main, |s, l| s.quest(l, &mut quest, reach));
        self.quest = quest;
        Ok(found?.map(|f| {
            let (line, from, share) = (f.find.line, f.find.from, f.find.share);
            self.session.record.found.insert(line.name.clone(), json!([from, float(share), reach, f.typed]));
            let out = (line.name.clone(), line.samples.clone(), from, share, f.typed);
            self.lines.push(line);
            out
        }))
    }

    fn widen(&mut self) {
        let wider = self.session.system.play_pokes.iter().map(|(a, b)| (a.to_string(), b.to_string()));
        self.session.pairs.extend(wider);
    }

    fn poke(&mut self, line: &str, index: usize) -> Result<bool, Error> {
        self.with_line(line, |s, l| s.poke(l, index))
    }

    fn phase(&mut self, name: &'static str) {
        self.session.phase(name);
    }

    fn effect(&mut self, press: &Press) -> Result<Option<f64>, Error> {
        let main = self.main.clone();
        self.with_line(&main, |s, l| {
            let was = s.phase("effect");
            let e = s.effect(l, press);
            s.phase(was);
            e
        })
    }

    fn look(&mut self, line: &str, frame: u64) -> Result<Facts, Error> {
        self.with_line(line, |s, l| {
            let was = s.phase("look");
            let facts = s.look(l, frame);
            s.phase(was);
            facts
        })
    }

    fn intro(&mut self, line: &str, frame: u64) -> Result<bool, Error> {
        Ok(takes::crack_intro(&self.look(line, frame)?))
    }

    fn emptied(&mut self, line: &str, index: usize) -> Option<crate::crack::Emptied> {
        self.with_line(line, |s, l| s.emptied(l, index))
    }
}

/// Probe, play and pick the takes of a pad game booted untouched. Returns what was picked
/// and the lines, in the order they were made.
pub fn pad<M: Machine>(session: &mut Session<M>, boot_frames: u64, screens: &[(String, String)]) -> Result<(Picked, Vec<Line>), Error> {
    let mut boot = Line::new("boot");
    session.extend(&mut boot, boot_frames, None, None)?;
    let (samples, states): (Samples, Vec<u64>) = (boot.samples.clone(), boot.states.keys().copied().collect());
    if states.is_empty() {
        // Nothing can be probed, played or rendered. A system whose samples wait for a state
        // (System.boot_state) has none, and the capture says the game never ran (run.rs).
        if samples.is_empty() {
            return Ok((Picked::default(), vec![boot]));
        }
        return Err(Error::Core(CoreError("core couldn't save a state".into())));
    }
    let fps = session.fps;
    let mut live = Live { session, lines: vec![boot], main: "boot".into(), hunt: None, quest: Quest::default() };
    let result = decide_pad(samples, &states, fps, &mut live, screens)?;
    Ok((result, live.lines))
}

/// Pick the takes of a line with its own presses: a walk (`walker`, whose presses they
/// are once it has run) or a script's (`presses`). `watch` looks for a tape's loading screen
/// before the first press; the frame that showed it becomes the `loading` line, a title.
#[allow(clippy::too_many_arguments)]
pub fn walked<M: Machine>(
    session: &mut Session<M>,
    mut line: Line,
    upto: u64,
    walker: Option<&mut crate::walk::Walker>,
    presses: &[Press],
    first: bool,
    screens: &[(String, String)],
    mut watch: Option<&mut zx::Watch>,
) -> Result<(Picked, Vec<Line>, Option<usize>), Error> {
    let sides = walker.as_ref().map_or(Vec::new(), |w| w.disks.clone());
    let presses = match walker {
        Some(w) => {
            session.extend(&mut line, upto, Some(&mut *w), watch.as_deref_mut())?;
            w.inputs.clone()
        }
        None => {
            session.extend(&mut line, upto, None, watch.as_deref_mut())?;
            presses.to_vec()
        }
    };
    let loading = match watch.as_ref().and_then(|w| Some((w.found?, w.state()?))) {
        Some((frame, state)) => Some(session.catch(&line, frame, "loading", state)?),
        None => None,
    };
    let caught = loading.as_ref().map(|l| l.samples.clone());
    // The signature's width as the line ended: the fixture must replay with this one.
    // The signature's width as the line ended: renders while deciding change it when a game's
    // frames change size (DOS), and the fixture must replay with this one.
    let width = session.sig_width();
    let (name, samples) = (line.name.clone(), line.samples.clone());
    let (fps, system) = (session.fps, session.system);
    let machine = session.machine_numbers();
    let lines = std::iter::once(line).chain(loading).collect();
    let mut live = Live { session, lines, main: name.clone(), hunt: None, quest: Quest::new(&sides) };
    let result = decide_line(
        &name,
        samples,
        &presses,
        fps,
        first,
        &mut live,
        screens,
        caught,
        system.waits,
        width,
        system.titles_left,
        system.font == "dos",
        &machine,
    )?;
    Ok((result, live.lines, width))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Reviving {
        revived: u64,
        fail: bool,
    }

    impl Machine for Reviving {
        fn run(&mut self, _frames: u32, _pressed: &BTreeSet<String>) -> Result<(), CoreError> {
            Ok(())
        }
        fn save(&mut self) -> Result<Vec<u8>, CoreError> {
            Ok(Vec::new())
        }
        fn restore(&mut self, _state: &[u8]) -> Result<(), CoreError> {
            if self.fail {
                Err(CoreError("no restore".into()))
            } else {
                Ok(())
            }
        }
        fn take_revived(&mut self) -> u64 {
            std::mem::take(&mut self.revived)
        }
        fn with_frame<R>(&self, _f: impl FnOnce(&Frame) -> R) -> Option<R> {
            None
        }
        fn ram(&self) -> Option<&[u8]> {
            None
        }
    }

    #[test]
    fn restore_charges_revive_frames_to_active_phase() {
        let system = crate::systems::get("dos").unwrap();
        let mut s = Session::new(Reviving { revived: 210, fail: false }, 60.0, system, None, Spill::new(std::env::temp_dir()));
        s.phase("search");
        s.restore(b"state").unwrap();
        assert_eq!(s.spent.get("search").copied(), Some(210));
        s.core.revived = 90;
        s.core.fail = true;
        assert!(s.restore(b"state").is_err());
        assert_eq!(s.spent.get("search").copied(), Some(300));
    }
}

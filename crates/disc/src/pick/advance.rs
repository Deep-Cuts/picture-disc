//! Getting a pad game past menus, name entry and intros with no eyes on it: a fixed rhythm of
//! presses from power-on, never the pad's directions, B or Select, so an options screen isn't
//! toggled and a name entry isn't typed into. Every few seconds the screen is asked whether it
//! plays (the same question a search asks, Session::answer), and from one that does the pad
//! policy plays on. The takes are judged as a search's are, and what made each is a line of
//! presses from power-on, so a formula replays it with nothing of this.
//!
//! `picture-disc search` tries the ways in turn (search.rs, docs/formulas.md).

use std::path::Path;

use super::decide::Asks;
use super::*;

/// What a beat of a way presses, by what the system calls it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beat {
    Start,
    /// The button that confirms (System.confirm_button).
    Confirm,
    /// Another that accepts, where the pad has one (System.accept_button).
    Accept,
    /// A key by name, for a computer whose menus ask for one.
    Key(&'static str),
}

/// One rhythm of presses.
#[derive(Debug, PartialEq)]
pub struct Way {
    pub name: &'static str,
    /// Pressed at these frames, before anything else: screens a cabinet shows only at power on.
    pub opening: &'static [(u64, Beat)],
    /// Pressed once, before the rhythm,
    pub first: Option<Beat>,
    /// pressed in turn, over and over,
    pub beats: &'static [Beat],
    /// this many frames apart,
    pub apart: u64,
    /// for this long.
    pub seconds: f64,
    /// Held down while play is followed: an accelerator pedal, without which a driving game
    /// sits at its start line.
    pub held: Option<&'static str>,
    /// From this frame the rhythm stops and the pad roams (a direction held each second, the
    /// confirm and accept buttons tapped), and the way's own line is looked through for takes
    /// too: play that no fork answers as play. 0 never.
    pub roam: u64,
}

pub const WAYS: [Way; 17] = [
    // Start jumps to a name entry's END and leaves most pages; the button that confirms does the
    // rest.
    Way {
        name: "mash",
        opening: &[],
        first: None,
        beats: &[Beat::Start, Beat::Confirm, Beat::Confirm],
        apart: 40,
        seconds: 180.0,
        held: None,
        roam: 0,
    },
    // Where the other button accepts and the first one goes back.
    Way {
        name: "accept",
        opening: &[],
        first: None,
        beats: &[Beat::Start, Beat::Accept, Beat::Accept],
        apart: 40,
        seconds: 180.0,
        held: None,
        roam: 0,
    },
    // Where either goes back or changes an option, and Start goes on.
    Way { name: "start", opening: &[], first: None, beats: &[Beat::Start], apart: 90, seconds: 180.0, held: None, roam: 0 },
    // Where Start opens the options, or quits what A began.
    Way { name: "confirm", opening: &[], first: None, beats: &[Beat::Confirm], apart: 30, seconds: 180.0, held: None, roam: 0 },
    // A computer's text menus: a numbered choice, a level, "press space", "instructions (Y/N)?".
    Way { name: "keys", opening: &[], first: None, beats: &KEYS, apart: 60, seconds: 180.0, held: None, roam: 0 },
    // Menus that compare against capitals ("please engage CAPS LOCK"), and ask for other letters.
    Way {
        name: "caps",
        opening: &[],
        first: Some(Beat::Key("k:capslock")),
        beats: &CAPS_KEYS,
        apart: 60,
        seconds: 180.0,
        held: None,
        roam: 0,
    },
    // Questions asked one after another: a number, "keyboard or joystick (K/J, T/J)?", then 0
    // to play.
    Way { name: "answers", opening: &[], first: None, beats: &ANSWERS, apart: 90, seconds: 180.0, held: None, roam: 0 },
    // An arcade driving cabinet: a selection is made with the accelerator, and held it drives.
    Way {
        name: "pedal",
        opening: &[],
        first: None,
        beats: &[Beat::Start, Beat::Key("r2"), Beat::Key("r2")],
        apart: 40,
        seconds: 180.0,
        held: Some("r2"),
        roam: 0,
    },
    // A board that asks for a card, then walks a player through minutes of how to play, before
    // the first round: press on much longer.
    Way {
        name: "long",
        opening: &[],
        first: None,
        beats: &[Beat::Start, Beat::Confirm, Beat::Key("r2"), Beat::Confirm],
        apart: 40,
        seconds: 540.0,
        held: Some("r2"),
        roam: 0,
    },
    // A CD game that loads between every page: presses a quick rhythm makes are eaten by the
    // drive, so wait for each page and go on for longer.
    Way {
        name: "patient",
        opening: &[],
        first: None,
        beats: &[Beat::Start, Beat::Confirm],
        apart: 200,
        seconds: 420.0,
        held: None,
        roam: 0,
    },
    // A menu whose first item is not the game (a demo, a tutorial, a film): go one down, then on.
    Way {
        name: "down",
        opening: &[],
        first: None,
        beats: &[Beat::Start, Beat::Key("down"), Beat::Confirm, Beat::Confirm, Beat::Confirm],
        apart: 120,
        seconds: 420.0,
        held: None,
        roam: 0,
    },
    // A long opening of talk and cutscenes, where Start after the title pauses or skips back:
    // Start once, then only confirm, for nine minutes.
    Way { name: "talk", opening: &[], first: Some(Beat::Start), beats: &[Beat::Confirm], apart: 100, seconds: 540.0, held: None, roam: 0 },
    // A computer's menu drawn in graphics, which no walk reads: "press space to start", then
    // "1 to 5" with the game on the last, or "3 joystick, 4 keyboard", or "P = play".
    Way { name: "numbers", opening: &[], first: None, beats: &NUMBERS, apart: 90, seconds: 180.0, held: None, roam: 0 },
    // A driving cabinet that wants its wheel and pedals turned to their ends before anything
    // ("please carry out adjustment of a handle and a brake"): sweep them, then Start.
    Way {
        name: "calibrate",
        opening: &[],
        first: None,
        beats: &[
            Beat::Key("ls:right"),
            Beat::Key("ls:left"),
            Beat::Key("ls:up"),
            Beat::Key("ls:down"),
            Beat::Key("r2"),
            Beat::Key("l2"),
            Beat::Start,
            Beat::Key("r2"),
        ],
        apart: 90,
        seconds: 360.0,
        held: Some("r2"),
        roam: 0,
    },
    // Mario Kart Arcade GP stops at a camera error with no camera: the test switch once turns the
    // camera off, and the item button goes on.
    Way {
        name: "camera",
        opening: &[(2040, Beat::Key("l")), (2340, Beat::Confirm)],
        first: None,
        beats: &[Beat::Start, Beat::Confirm, Beat::Key("r2")],
        apart: 90,
        seconds: 360.0,
        held: Some("r2"),
        roam: 0,
    },
    // Games no fork takes for play (pitches, reels, boards, rooms to walk): talk on for four
    // minutes, then walk about for seven, taking what the line itself shows.
    Way {
        name: "roam",
        opening: &[],
        first: Some(Beat::Start),
        beats: &[Beat::Confirm],
        apart: 100,
        seconds: 670.0,
        held: None,
        roam: 15000,
    },
    // The same where the first menu item is not the game.
    Way {
        name: "roam-down",
        opening: &[],
        first: None,
        beats: &[Beat::Confirm, Beat::Key("down"), Beat::Confirm, Beat::Start],
        apart: 90,
        seconds: 670.0,
        held: None,
        roam: 15000,
    },
];

const NUMBERS: [Beat; 10] = [
    Beat::Key("k:space"),
    Beat::Key("k:5"),
    Beat::Key("k:return"),
    Beat::Key("k:4"),
    Beat::Key("k:3"),
    Beat::Key("k:n"),
    Beat::Key("k:1"),
    Beat::Key("k:return"),
    Beat::Key("k:y"),
    Beat::Key("k:p"),
];

const CAPS_KEYS: [Beat; 11] = [
    Beat::Key("k:n"),
    Beat::Key("k:1"),
    Beat::Key("k:return"),
    Beat::Key("k:space"),
    Beat::Key("k:k"),
    Beat::Key("k:j"),
    Beat::Key("k:return"),
    Beat::Key("k:0"),
    Beat::Key("k:g"),
    Beat::Key("k:y"),
    Beat::Key("k:space"),
];

const ANSWERS: [Beat; 9] = [
    Beat::Key("k:1"),
    Beat::Key("k:return"),
    Beat::Key("k:k"),
    Beat::Key("k:space"),
    Beat::Key("k:t"),
    Beat::Key("k:return"),
    Beat::Key("k:2"),
    Beat::Key("k:0"),
    Beat::Key("k:space"),
];

const KEYS: [Beat; 7] = [
    Beat::Key("k:1"),
    Beat::Key("k:0"),
    Beat::Key("k:return"),
    Beat::Key("k:space"),
    Beat::Key("k:n"),
    Beat::Key("k:return"),
    Beat::Key("k:space"),
];

/// The frame of the first press: the machine has started.
const FIRST_PRESS: u64 = 120;
/// Frames a button is held.
const HOLD: u64 = 6;
/// A roaming pad's second, in frames.
const ROAM_SECOND: u64 = 60;
/// State intervals (Session.every, a second) between looks at whether the screen plays: not a
/// multiple of any way's round, so a look doesn't always come after the same button.
const CHECK: u64 = 5;
/// Looks start this many checks in.
const EARLY: u64 = 2;
/// Screens of play followed at most.
const FOLLOWS: usize = 4;
/// The share of looks that must play for a follow to count as found play.
const PLAYING: f64 = 0.2;

pub fn way(name: &str) -> Option<&'static Way> {
    WAYS.iter().find(|w| w.name == name)
}

fn button(system: &System, beat: Beat) -> &'static str {
    match beat {
        Beat::Start => system.start_button,
        Beat::Confirm => system.confirm_button,
        Beat::Accept => system.accept_button.unwrap_or(system.confirm_button),
        Beat::Key(key) => key,
    }
}

/// A way's presses on a system, up to `upto`.
pub fn presses(way: &Way, system: &System, upto: u64) -> Vec<Press> {
    let beats = (0..).map(|k: u64| way.beats[(k % way.beats.len() as u64) as usize]);
    let from = way.opening.last().map_or(FIRST_PRESS, |&(frame, _)| frame + way.apart);
    let rhythm = way.first.into_iter().chain(beats).zip(0u64..).map(|(beat, k)| (from + k * way.apart, beat));
    let end = if way.roam == 0 { upto } else { upto.min(way.roam - 1) };
    let mut out: Vec<Press> = way
        .opening
        .iter()
        .copied()
        .chain(rhythm)
        .take_while(|&(frame, _)| frame <= end)
        .map(|(frame, beat)| Press::new(frame, button(system, beat), HOLD))
        .collect();
    if way.roam != 0 {
        roaming(system, way.roam, upto, &mut out);
    }
    out
}

/// The roaming pad's presses: each second one of these is held, while confirm is tapped twice and
/// accept every third second.
fn roaming(system: &System, from: u64, upto: u64, out: &mut Vec<Press>) {
    const ROUND: [&str; 8] = ["right", "up", "right", "left", "up", "right", "down", "left"];
    for (i, at) in (from..=upto).step_by(ROAM_SECOND as usize).enumerate() {
        out.push(Press::new(at, ROUND[i % ROUND.len()], ROAM_SECOND - 2));
        for tap in [8, ROAM_SECOND / 2 + 8] {
            out.push(Press::new(at + tap, system.confirm_button, HOLD));
        }
        if i % 3 == 2 {
            out.push(Press::new(at + 20, button(system, Beat::Accept), HOLD));
        }
    }
}

/// Press through a way for `upto` frames, then play on from the screens that answer the pad.
/// Returns what was picked and the lines: the way's own first, then each played on from it.
pub fn advance<M: Machine>(
    session: &mut Session<M>,
    way: &Way,
    upto: u64,
    screens: &[(String, String)],
) -> Result<(Picked, Vec<Line>), Error> {
    let system = session.system;
    let mut line = Line::new("advance");
    for p in presses(way, system, upto) {
        coined(system, &mut line, p.frame, &p.buttons, p.hold);
    }
    session.extend(&mut line, upto, None, None)?;
    held_on(session, line, upto, EARLY * CHECK * session.every, way.held, way.roam, screens)
}

/// Play on from the screens of a line of presses (already run to `upto`) that answer the pad,
/// looking from frame `from`. Returns what was picked and the lines: that line first, then each
/// played on from it.
pub fn played_on<M: Machine>(
    session: &mut Session<M>,
    line: Line,
    upto: u64,
    from: u64,
    screens: &[(String, String)],
) -> Result<(Picked, Vec<Line>), Error> {
    held_on(session, line, upto, from, None, 0, screens)
}

/// `played_on` with a button held down all through each screen's play (Way.held).
fn held_on<M: Machine>(
    session: &mut Session<M>,
    line: Line,
    upto: u64,
    from: u64,
    held: Option<&str>,
    roam: u64,
    screens: &[(String, String)],
) -> Result<(Picked, Vec<Line>), Error> {
    let main = line.name.clone();
    let fps = session.fps as u64;
    let step = CHECK * session.every;
    let was = session.phase("search");
    let (mut lines, mut after, mut plays) = (Vec::<Line>::new(), BTreeMap::new(), 0);
    let mut shares = BTreeMap::new();
    let mut at = from.div_ceil(step) * step;
    // A way's own line is searched like a search: its lines of play are numbered as one's.
    let prefix = if main == "advance" { SEARCHED.to_string() } else { format!("{main}-on") };
    while at <= upto && lines.len() < FOLLOWS && plays < 2 {
        let Some(state) = line.states.get(&at) else {
            at += step;
            continue;
        };
        let state = state.bytes().map_err(|e| Error::Core(CoreError(e.to_string())))?.to_vec();
        session.watch(&state, "", search::GLANCE)?;
        if session.wordy()? || !session.plays(&state)?.1 {
            at += step;
            continue;
        }
        let mut on = session.fork(&line, at, &format!("{prefix}{}", lines.len() + 1))?;
        if let Some(button) = held {
            on.press(at + 1, button, search::FOLLOW * fps);
        }
        let found = session.follow_on(on, at)?;
        plays += usize::from(found.share >= PLAYING);
        after.insert(found.line.name.clone(), at);
        shares.insert(found.line.name.clone(), found.share);
        lines.push(found.line);
        at += (search::FOLLOW * fps).div_ceil(step).max(1) * step;
    }
    session.phase(was);

    let mut samples: Lines = lines.iter().map(|l| (l.name.clone(), l.samples.clone())).collect();
    if roam != 0 {
        samples.push((main.clone(), line.samples.clone()));
        after.insert(main.clone(), roam);
    }
    let judged = {
        let of: Vec<(&str, &[takes::Sample])> = samples.iter().map(|(n, s)| (n.as_str(), s.as_slice())).collect();
        takes::judged(None, &[], &of, session.fps, &after)
    };
    let mut all = vec![line];
    all.append(&mut lines);
    let (kept, rejects) = {
        let fps = session.fps;
        let mut live = Live { session, lines: all, main, hunt: None, quest: Quest::default() };
        let mut walk = Walk::new(&samples, fps, screens, false);
        // A roaming line's frames need only differ from the ones with nothing pressed.
        walk.asks = if roam != 0 { Asks::Differ } else { Asks::Play };
        // Room for those turned down below.
        walk.most_snaps = 2 * takes::SNAPS;
        live.phase("poke");
        walk.snaps(&mut live, &judged)?;
        // A page of words answering the pad is a menu or a help page, not play.
        let (mut play, words): (Vec<Take>, Vec<Take>) = std::mem::take(&mut walk.snaps).into_iter().partition(|t| !search::wordy(&t.facts));
        play.truncate(takes::SNAPS);
        walk.snaps = play;
        walk.rejects.extend(words.into_iter().map(|t| Take { reasons: vec!["text".into()], ..t }));
        for t in &mut walk.snaps {
            t.facts.insert("plays_on".into(), float(round(shares.get(&t.line).copied().unwrap_or(0.0), 2)));
            if let Some(moved) = live.answer(&t.line, t.frame)? {
                t.facts.insert("moved".into(), moved);
            }
        }
        all = live.lines;
        walk.result()
    };
    Ok((Picked { takes: kept, rejects, ..Picked::default() }, all))
}

impl Picked {
    /// Take in `on`, picked later: its gameplay goes ahead of what is here (which is often an
    /// intro or a menu when the later presses were needed to reach play), up to takes::SNAPS.
    pub fn put_first(&mut self, on: Picked) {
        let new: Vec<String> = on.takes.iter().map(|t| t.id().to_string()).collect();
        if new.is_empty() {
            self.rejects.extend(on.rejects);
            return;
        }
        let (mut snaps, mut others): (Vec<Take>, Vec<Take>) = std::mem::take(&mut self.takes).into_iter().partition(|t| t.kind == "snap");
        snaps.retain(|t| !new.iter().any(|id| id == t.id()));
        snaps.splice(0..0, on.takes);
        for mut t in snaps.split_off(snaps.len().min(takes::SNAPS)) {
            t.reasons = vec!["duplicate".into()];
            self.rejects.push(t);
        }
        for (rank, t) in snaps.iter_mut().enumerate() {
            t.rank = rank + 1;
        }
        others.append(&mut snaps);
        self.takes = others;
        for t in on.rejects {
            if !self.takes.iter().chain(&self.rejects).any(|have| have.id() == t.id()) {
                self.rejects.push(t);
            }
        }
        let kept: Vec<String> = self.takes.iter().map(|t| t.id().to_string()).collect();
        self.rejects.retain(|t| !kept.iter().any(|k| k == t.id()));
    }
}

/// A dump pressed through one way in a child process: its report, as a capture's. A `script` only
/// pins core options (another machine, a key held through boot).
pub fn capture(
    core: &Path,
    rom: &Path,
    out: &Path,
    system: &'static System,
    way: &Way,
    script: Option<crate::run::Script>,
    screens: Option<&Path>,
) -> Value {
    let abs = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()));
    let (cpu_seconds, wall) = crate::run::limits(way.seconds + system.search_seconds);
    let job = crate::run::Job {
        core: abs(core),
        rom: abs(rom),
        out: std::path::absolute(out).unwrap_or_else(|_| out.to_path_buf()),
        system: Some(system.id.into()),
        seconds: way.seconds,
        at: Vec::new(),
        script,
        memory_mb: system.memory_mb,
        cpu_seconds,
        programs: None,
        parent: Some(retro::sys::pid()),
        timeline: None,
        screens: screens.map(abs),
        walk: false,
        purity: None,
        title: None,
        play: None,
        more: None,
        advance: Some(way.name.into()),
    };
    let report = crate::run::twice(crate::run::supervise(&job, wall, None), &job, None);
    // The search takes a failed child for a way that found nothing: say which failed.
    if report["ok"] != true {
        let of = |k: &str| report[k].as_str().unwrap_or("");
        eprintln!("search: {} {}: {} {}", rom.display(), way.name, of("error"), of("detail"));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::systems;

    #[test]
    fn a_way_presses_no_direction_no_b_and_no_select_but_down() {
        for id in ["snes", "gba", "md", "n64", "psx", "gb", "nes"] {
            let system = systems::get(id).unwrap();
            for w in WAYS
                .iter()
                .filter(|w| w.first.is_none() && !["keys", "answers", "down", "numbers", "roam-down"].contains(&w.name) && w.held.is_none())
            {
                for p in presses(w, system, 3600) {
                    let ok = [system.start_button, system.confirm_button, system.accept_button.unwrap_or("start")];
                    assert!(ok.contains(&p.buttons.as_str()), "{id} {} {}", w.name, p.buttons);
                }
            }
        }
    }

    #[test]
    fn beats_take_turns() {
        let snes = systems::get("snes").unwrap();
        let p = presses(way("accept").unwrap(), snes, 250);
        let got: Vec<(u64, &str)> = p.iter().map(|p| (p.frame, p.buttons.as_str())).collect();
        assert_eq!(got, [(120, "start"), (160, "a"), (200, "a"), (240, "start")]);
    }
}

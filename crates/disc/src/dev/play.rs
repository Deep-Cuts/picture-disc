//! `picture-disc dev play`: one game played headless by commands on a socket, to write its script
//! by eye (docs/hand.md). The core stays loaded, so whoever plays looks at a picture, decides, and
//! goes on, or back to an earlier second; the presses made are the script's inputs.
//!
//! A command is steps joined by `;`:
//!
//! - `+300` runs 300 frames and takes a picture, `+300/4` takes four on the way, `shot` one now. A
//!   picture is of a frame a script may name, so the run goes on to the next of those.
//! - `k:return`, `a`, `right*60` (held 60 frames), `k:shift+k:a`: a press. A bare name that is no
//!   pad button is a key (`return`).
//! - `type:HELLO` types. `click`, `rclick`, `dclick` press the mouse where it is, `p:X,Y`, `c:X,Y`,
//!   `r:X,Y` and `d:X,Y` send it to a place first (in a picture 256 wide and 192 high) and then do
//!   nothing, click, click right or click twice; `by:X,Y` moves it.
//! - `g:120,80` shoots the light gun at that pixel of the picture (a script's "plug": "zapper").
//! - `auto:30/6:right,up,left,down:ctrl,space` plays on by itself for 30 seconds with six pictures:
//!   each way held a second in turn, each button tapped twice a second.
//! - `back:FRAME` goes back to the last state at or before that frame.
//!
//! The answer is a line of JSON: the frame, the pictures' files by frame, what the screen says and
//! every press so far.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::pick::{self, Line, Machine, Press, Session};
use crate::pixels;
use crate::run::{self, Job, Script, SAMPLE};
use crate::walk;

struct Play<M: Machine> {
    session: Session<M>,
    line: Line,
    shots: PathBuf,
    taken: Vec<(u64, String)>,
    inputs: Vec<Press>,
    ways: &'static str,
    taps: &'static str,
    fresh: bool,
}

fn number(s: &str) -> Result<u64, String> {
    s.parse().map_err(|_| format!("no number: {s}"))
}

fn pair(s: &str) -> Result<(f64, f64), String> {
    let (x, y) = s.split_once(',').ok_or(format!("two numbers, X,Y: {s}"))?;
    Ok((x.parse().map_err(|_| format!("no number: {x}"))?, y.parse().map_err(|_| format!("no number: {y}"))?))
}

/// The key a character is typed with, and whether with Shift.
fn key_of(c: char) -> (String, bool) {
    let named = match c {
        ' ' => "space",
        '.' => "period",
        '-' => "minus",
        ',' => "comma",
        '\\' => "backslash",
        '/' => "slash",
        '=' => "equals",
        '\'' => "quote",
        ':' => return ("k:semicolon".into(), true),
        '!' => return ("k:1".into(), true),
        '?' => return ("k:slash".into(), true),
        c => return (format!("k:{}", c.to_ascii_lowercase()), c.is_ascii_uppercase()),
    };
    (format!("k:{named}"), false)
}

/// A press's buttons as the core knows them: a bare name that is none is a key's.
fn buttons(names: &str) -> Result<String, String> {
    let whole = |n: &str| if retro::control(n).is_some() { n.to_string() } else { format!("k:{n}") };
    let all: Vec<String> = names.split('+').map(whole).collect();
    match all.iter().find(|n| retro::control(n).is_none()) {
        Some(n) => Err(format!("no such button {n}")),
        None => Ok(all.join("+")),
    }
}

impl<M: Machine> Play<M> {
    fn run(&mut self, frames: u64, shots: u64) -> Result<(), String> {
        let from = self.line.at;
        for k in 1..=shots.max(1) {
            let to = from + frames * k / shots.max(1);
            let to = if shots > 0 { to.next_multiple_of(SAMPLE) } else { to };
            if to > self.line.at {
                self.session.extend(&mut self.line, to, None, None).map_err(|e| e.to_string())?;
                self.fresh = to % SAMPLE == 0;
            }
            if shots > 0 {
                if !self.fresh {
                    let next = (self.line.at + 1).next_multiple_of(SAMPLE);
                    self.session.extend(&mut self.line, next, None, None).map_err(|e| e.to_string())?;
                    self.fresh = true;
                }
                self.shot()?;
            }
        }
        Ok(())
    }

    fn shot(&mut self) -> Result<(), String> {
        let png = self.session.core.with_frame(|f| pixels::to_rgb(f, 1).and_then(|px| pixels::png(f.width, f.height, &px, None)));
        let Some(png) = png else { return Ok(()) };
        let file = self.shots.join(format!("{:06}.png", self.line.at));
        std::fs::write(&file, png?).map_err(|e| e.to_string())?;
        self.taken.push((self.line.at, file.display().to_string()));
        Ok(())
    }

    fn hold(&mut self, at: u64, names: &str, frames: u64) {
        self.line.press(at, names, frames);
        self.inputs.push(Press::new(at, names, frames));
    }

    fn press(&mut self, names: &str, hold: u64, gap: u64) -> Result<(), String> {
        let names = buttons(names)?;
        let (held, pressed): (Vec<&str>, Vec<&str>) = names.split('+').partition(|n| ["k:shift", "k:ctrl", "k:alt"].contains(n));
        let at = self.line.at + 1;
        if held.is_empty() || pressed.is_empty() {
            self.hold(at, &names, hold);
            return self.run(hold + gap, 0);
        }
        // Shift and the like go down first and come up last, as a hand does it.
        self.hold(at, &held.join("+"), hold + 8);
        self.hold(at + 4, &pressed.join("+"), hold);
        self.run(hold + 8 + gap, 0)
    }

    fn mouse(&mut self, dx: f64, dy: f64) -> Result<(), String> {
        let (mut dx, mut dy) = (dx.round() as i64, dy.round() as i64);
        while dx != 0 || dy != 0 {
            let (x, y) = (dx.clamp(-60, 60), dy.clamp(-60, 60));
            (dx, dy) = (dx - x, dy - y);
            let moved = [(x, "x"), (y, "y")].iter().filter(|m| m.0 != 0).map(|(n, way)| format!("m:{way}{n}")).collect::<Vec<_>>();
            self.press(&moved.join("+"), 1, 0)?;
        }
        Ok(())
    }

    /// The pointer to a place in a picture 256 by 192: to the corner, then out from it. A driver
    /// counts 640 across and 400 down on a screen of 320 by 200.
    fn point(&mut self, (x, y): (f64, f64)) -> Result<(), String> {
        let (w, h) = self.session.core.with_frame(|f| (f.width as f64, f.height as f64)).unwrap_or((320.0, 200.0));
        let across = if w < 500.0 { 2.0 } else { 1.0 };
        let down = if h < 300.0 { across } else { 1.0 };
        for _ in 0..14 {
            self.press("m:x-60+m:y-60", 1, 0)?;
        }
        self.run(2, 0)?;
        self.mouse(x / 256.0 * w * across, y / 192.0 * h * down)?;
        self.run(4, 0)
    }

    /// Plays on by itself: each way a second, each tap twice a second, one after another.
    fn auto(&mut self, spec: &str) -> Result<(), String> {
        let mut parts = spec.split(':');
        let (seconds, shots) = parts.next().and_then(|s| s.split_once('/')).ok_or("auto:SECONDS/PICTURES[:WAYS[:TAPS]]")?;
        let frames = number(seconds)? * self.session.fps as u64;
        // `k:` in a name is optional, so a list splits on commas alone.
        let (ways, taps) = (parts.next().unwrap_or(self.ways), parts.next().unwrap_or(self.taps));
        let names = |s: &str| s.split(',').filter(|n| !n.is_empty()).map(buttons).collect::<Result<Vec<_>, _>>();
        let (ways, taps) = (names(ways)?, names(taps)?);
        let (start, fps) = (self.line.at + 1, self.session.fps as u64);
        for (i, at) in (start..start + frames).step_by(fps as usize).enumerate() {
            if !ways.is_empty() {
                self.hold(at, &ways[i % ways.len()], fps - 2);
            }
            for (k, tap) in taps.iter().enumerate() {
                for half in 0..2 {
                    self.hold(at + half * fps / 2 + k as u64 * 8, tap, 5);
                }
            }
        }
        self.run(frames, number(shots)?)
    }

    fn back(&mut self, frame: u64) -> Result<(), String> {
        let at = *self.line.states.range(..=frame).next_back().ok_or("no state that early")?.0;
        let mut line = self.session.fork(&self.line, at, "script").map_err(|e| e.to_string())?;
        line.start = 0;
        let kept: Vec<_> = self.line.samples.iter().filter(|s| s.frame <= at).cloned().collect();
        line.index = kept.iter().enumerate().map(|(i, s)| (s.frame, i)).collect();
        line.samples = kept.into();
        self.line = line;
        self.fresh = false;
        self.inputs.retain(|p| p.frame <= at);
        Ok(())
    }

    fn step(&mut self, step: &str) -> Result<(), String> {
        if let Some(n) = step.strip_prefix('+') {
            let (n, shots) = n.split_once('/').unwrap_or((n, "1"));
            return self.run(number(n)?, number(shots)?);
        }
        if let Some(text) = step.strip_prefix("type:") {
            for c in text.chars() {
                let (key, shift) = key_of(c);
                let shift = if shift { "k:shift+" } else { "" };
                self.press(&format!("{shift}{key}"), 5, 7)?;
            }
            return Ok(());
        }
        if let Some(at) = step.strip_prefix("by:") {
            let (x, y) = pair(at)?;
            self.mouse(x, y)?;
            return self.run(4, 0);
        }
        if let Some(at) = step.strip_prefix("g:").filter(|s| !s.starts_with("fire")) {
            let (x, y) = pair(at)?;
            let aim = format!("g:{},{}", x.max(0.0).round(), y.max(0.0).round());
            // Aimed before the shot and after it: a game looks for its target a few frames on.
            self.hold(self.line.at + 1, &buttons(&aim)?, 24);
            self.hold(self.line.at + 5, "g:fire", 6);
            return self.run(26, 0);
        }
        if let Some(spec) = step.strip_prefix("auto:") {
            return self.auto(spec);
        }
        if let Some(n) = step.strip_prefix("back:") {
            return self.back(number(n)?);
        }
        let (what, place) = match step.split_once(':') {
            Some((w @ ("p" | "c" | "r" | "d"), at)) if at.contains(',') => (w, Some(pair(at)?)),
            _ => (step, None),
        };
        if let Some(place) = place {
            self.point(place)?;
        }
        match what {
            "shot" => self.run(0, 1),
            "p" => Ok(()),
            "c" | "click" => self.press("m:click", 6, 8),
            "r" | "rclick" => self.press("m:rclick", 6, 8),
            "d" | "dclick" => {
                self.press("m:click", 5, 5)?;
                self.press("m:click", 5, 5)
            }
            _ => {
                let (names, hold) = what.split_once('*').unwrap_or((what, "6"));
                self.press(names, number(hold)?.max(1), 8)
            }
        }
    }

    fn answer(&mut self, command: &str) -> Value {
        self.taken.clear();
        let steps = command.split(';').map(str::trim).filter(|s| !s.is_empty());
        let mut error = None;
        for s in steps {
            if let Err(e) = self.step(s) {
                error = Some(format!("{s}: {e}"));
                break;
            }
        }
        let reader = walk::walk_of(self.session.system.id).and_then(|w| w.text);
        let text = if self.fresh { pick::screen_text(&self.session.core, reader) } else { String::new() };
        let mut inputs: Vec<&Press> = self.inputs.iter().collect();
        inputs.sort();
        json!({
            "frame": self.line.at,
            "fps": self.session.fps,
            "error": error,
            "shots": self.taken,
            "text": text,
            "inputs": inputs.iter().map(|p| p.to_value()).collect::<Vec<_>>(),
        })
    }
}

/// Answer commands at DIR/sock until `quit`, with the game loaded and the script's own presses to come.
/// DIR/start says it is ready.
pub fn serve<M: Machine>(session: Session<M>, script: Option<&Script>, dir: &Path) -> Result<(), String> {
    let io = |e: std::io::Error| e.to_string();
    let shots = dir.join("shots");
    std::fs::create_dir_all(&shots).map_err(io)?;
    let told = script.map_or(&[][..], |s| &s.inputs);
    let line = Line::with_pressed("script", run::held(told));
    let inputs = told.iter().map(|(f, b, h)| Press::new(*f, b, *h)).collect();
    let pad = session.system.pokes.iter().all(|(a, _)| !a.starts_with("k:")) && session.system.font != "dos";
    let (ways, taps) = if pad { ("right,right,up,left,down", "a,b") } else { ("up,right,down,left", "k:ctrl,k:space") };
    let mut play = Play { session, line, shots, taken: Vec::new(), inputs, ways, taps, fresh: false };
    let sock = dir.join("sock");
    let _ = std::fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).map_err(io)?;
    std::fs::write(dir.join("start"), "ready\n").map_err(io)?;
    for mut stream in listener.incoming().flatten() {
        let mut command = String::new();
        let read = stream.try_clone().map(|s| BufReader::new(s).read_line(&mut command));
        if !matches!(read, Ok(Ok(_))) {
            continue;
        }
        if command.trim() == "quit" {
            let _ = stream.write_all(b"{}\n");
            break;
        }
        let _ = stream.write_all((play.answer(command.trim()).to_string() + "\n").as_bytes());
    }
    let _ = std::fs::remove_file(&sock);
    Ok(())
}

/// Load a game as a capture would and serve it. It never returns: some cores wait for ever on a
/// thread still in a game when they are dropped.
pub fn main(job: Job, dir: &Path) -> ! {
    let home = dir.join("home");
    let _ = std::fs::remove_dir_all(&home);
    let failed = |why: String| {
        let _ = std::fs::write(dir.join("failed"), &why);
        eprintln!("dev play: {why}");
        retro::sys::exit_now(1)
    };
    if let Err(e) = std::fs::create_dir_all(&home).and_then(|()| std::env::set_current_dir(&home)) {
        failed(e.to_string());
    }
    let done = run::boot(&job);
    let _ = std::fs::remove_dir_all(&home);
    match done {
        Ok(_) => retro::sys::exit_now(0),
        Err(e) => failed(e.report().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_hand_would_use() {
        assert_eq!(buttons("return").unwrap(), "k:return");
        assert_eq!(buttons("start").unwrap(), "start");
        assert_eq!(buttons("shift+k:a").unwrap(), "k:shift+k:a");
        assert!(buttons("nope").is_err());
        assert_eq!(key_of('Q'), ("k:q".into(), true));
        assert_eq!(key_of('?'), ("k:slash".into(), true));
        assert_eq!(pair("3,4.5").unwrap(), (3.0, 4.5));
    }
}

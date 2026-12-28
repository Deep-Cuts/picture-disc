//! Running the pickers on a live core (`Live`, `pad`, `walked`).

use super::*;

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
            crate::pick::coined(self.session.system, &mut played, branch + 1, start_button, PRESS);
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

    fn vector(&self) -> bool {
        self.session.system.vector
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
        // (System.boot_state) has none, and the capture says the game never ran (run.rs). Any
        // other has a core that never saved one.
        if samples.is_empty() && !session.system.boot_state {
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

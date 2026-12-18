//! The games a tuned core is trained on (cores.toml's `train`; docs/core-flags.md).
//!
//! A profile guided build is made twice: once counting what runs, once arranged by the
//! counts. What runs in between is fixed here and in cores.toml, the repository's own games
//! for so many frames under the presses below, and not a capture: a change to a picking rule
//! must not change the cores built from a pin. A change to the presses, the games or the
//! frames does, to the same frames at another speed.
//!
//! The finished core then runs the same games again and must leave the same memory after
//! every frame and the same pictures as the counting build did (purity.rs), so a compiler
//! that reads the core's source another way when it is tuned stops the build.

use std::path::Path;

use crate::dev::{c64prog, FIXTURES};
use crate::purity::{self, Ask};
use crate::run::Script;

/// A game to train on, as cores.toml lists it: a name in dev::FIXTURES, and how many frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub name: String,
    pub frames: u64,
}

/// What is pressed, in turn, for so many frames: on a pad, and on a machine with a keyboard.
const PAD: [(&str, u64); 10] =
    [("start", 6), ("a", 6), ("right", 60), ("b", 6), ("a+right", 40), ("start", 6), ("down", 20), ("a", 12), ("left", 40), ("up", 20)];
const KEYS: [(&str, u64); 10] =
    [("k:space", 6), ("b", 25), ("k:return", 6), ("right", 40), ("k:1", 6), ("a", 25), ("k:y", 6), ("left", 40), ("k:f1", 6), ("k:n", 6)];
const FROM: u64 = 240;

/// The presses for `frames` of a game: one every second on a pad, every 2.5 to 3 s on keys.
pub fn presses(keyboard: bool, frames: u64) -> Script {
    let (turn, every) = if keyboard { (&KEYS, 150) } else { (&PAD, 60) };
    let inputs = (FROM..frames).step_by(every).zip(turn.iter().cycle()).map(|(f, (b, n))| (f, b.to_string(), *n)).collect();
    Script { inputs, note: "training".into(), ..Script::default() }
}

/// Run `games` on `core`, an instrumented build whose counts are written as each run ends
/// when `profile`; what each left, a line a frame (purity::record).
pub fn run(core: &Path, games: &[Game], tests: &Path, profile: bool) -> Result<Vec<String>, String> {
    let tmp = crate::run::temp_dir("picture-disc-train-").map_err(|e| e.to_string())?;
    let each = |g: &Game| {
        let file = FIXTURES.iter().find(|f| f.0 == g.name).map(|f| f.1).ok_or_else(|| format!("no game {}", g.name))?;
        let rom = if g.name.starts_with("c64-") { tmp.join(file) } else { tests.join("roms").join(file) };
        if g.name.starts_with("c64-") {
            std::fs::write(&rom, c64prog::prg(g.name == "c64-hop")).map_err(|e| e.to_string())?;
        }
        let dump = crate::library::read(&rom, None).map_err(|e| format!("{}: {e:?}", rom.display()))?;
        let system = dump.system.ok_or_else(|| format!("{}: no system reads it", rom.display()))?;
        let script = presses(crate::walk::walk_of(system.id).is_some(), g.frames);
        let ask = Ask { frames: g.frames, out: tmp.join(format!("{}.txt", g.name)), every: 0, after: 0, profile };
        purity::one(core, &rom, Some(system.id), Some(&script), ask, &tmp).map(|(list, _)| list)
    };
    let ran = games.iter().map(|g| each(g).map_err(|e| format!("{}: {e}", g.name))).collect();
    let _ = std::fs::remove_dir_all(&tmp);
    ran
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_are_fixed_and_named() {
        let s = presses(false, 400);
        assert_eq!(s.inputs, [(240, "start".to_string(), 6), (300, "a".to_string(), 6), (360, "right".to_string(), 60)]);
        assert_eq!(presses(true, 1741).inputs.len(), 11);
        assert_eq!(presses(true, 1741).inputs[10], (1740, "k:space".to_string(), 6));
        for (names, _) in PAD.iter().chain(&KEYS) {
            assert!(names.split('+').all(|n| retro::control(n).is_some()), "{names}");
        }
    }
}

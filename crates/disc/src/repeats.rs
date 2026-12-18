//! `picture-disc-rs dev repeats`: whether every state a core saves repeats the run it was
//! saved in (docs/vice-patches.md). One child runs a dump from power-on and saves nothing; a
//! second runs it again saving a state every `every` frames, then restores them all out of
//! order and runs each on. Memory after every frame, and the picture on every sample frame,
//! must be the ones the first child had at that frame. A core that passes on a system's proof
//! set needs no second run of its takes (`whole_states` in cores.toml).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::json::{float, round};
use crate::purity::{line, Ask};
use crate::run::{self, Script, SAMPLE};
use retro::{Core, CoreError};

/// Every this many restores one runs LONG times as far.
const FAR: usize = 10;
const LONG: u64 = 10;
/// The step between one restored state and the next, so the next is rarely the one after.
const STRIDE: usize = 37;

/// The order the states are restored in: all of them once, by STRIDE.
fn order(n: usize) -> Vec<usize> {
    let mut left: Vec<usize> = (0..n).collect();
    let mut at = 0;
    let mut out = Vec::with_capacity(n);
    while !left.is_empty() {
        at = (at + STRIDE) % left.len();
        out.push(left.remove(at));
    }
    out
}

/// The child's part. Lines are "frame memory picture"; after a restore the frame reads
/// "at+n".
pub fn record(core: &mut Core, pressed: &BTreeMap<u64, BTreeSet<String>>, ask: &Ask) -> Result<Value, CoreError> {
    let none = BTreeSet::new();
    let mut out = String::new();
    let mut states = Vec::new();
    let (mut emu, mut saving, mut restoring, mut bytes) = (0.0, 0.0, 0.0, 0);
    let cpu = retro::sys::process_cpu;
    for f in 1..=ask.frames {
        let keys = pressed.get(&f).unwrap_or(&none);
        let read = f % SAMPLE == 0;
        let t = cpu();
        let ran = if read { core.run(1, keys) } else { core.pass(1, keys) };
        emu += cpu() - t;
        ran?;
        out += &line(core, &f.to_string(), read);
        if ask.every > 0 && f % ask.every == 0 {
            let t = cpu();
            states.push((f, core.save()?));
            saving += cpu() - t;
            bytes += states.last().map_or(0, |s| s.1.len());
        }
    }
    for (k, s) in order(states.len()).into_iter().enumerate() {
        let (at, state) = &states[s];
        let t = cpu();
        core.restore(state)?;
        restoring += cpu() - t;
        let far = if k % FAR == 0 { ask.after * LONG } else { ask.after };
        for n in 1..=far.min(ask.frames - at) {
            let keys = pressed.get(&(at + n)).unwrap_or(&none);
            let read = (at + n) % SAMPLE == 0;
            let ran = if read { core.run(1, keys) } else { core.pass(1, keys) };
            ran?;
            out += &line(core, &format!("{at}+{n}"), read);
        }
    }
    std::fs::write(&ask.out, out).map_err(|e| CoreError(format!("{}: {e}", ask.out.display())))?;
    let each = |t: f64| float(round(1000.0 * t / states.len().max(1) as f64, 3));
    Ok(json!({"ok": true, "frames": ask.frames, "emulation": float(round(emu, 3)), "states": states.len(),
        "save_ms": each(saving), "restore_ms": each(restoring), "state_kb": bytes / 1024 / states.len().max(1)}))
}

/// What a second child's list has that the first's run from power-on hadn't: the main line's
/// first frame apart (saving changed the run), then each state that didn't repeat, with the
/// frame after it that differed first and whether the memory or only the picture did.
pub fn strays(whole: &str, saved: &str) -> Vec<String> {
    let mut run: BTreeMap<u64, (&str, &str)> = BTreeMap::new();
    let fields = |l: &'_ str| -> Option<(String, String, String)> {
        let mut p = l.split(' ').map(String::from);
        Some((p.next()?, p.next()?, p.next()?))
    };
    for l in whole.lines() {
        let mut p = l.split(' ');
        if let (Some(f), Some(m), Some(s)) = (p.next().and_then(|f| f.parse().ok()), p.next(), p.next()) {
            run.insert(f, (m, s));
        }
    }
    let mut out = Vec::new();
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut main = false;
    for l in saved.lines() {
        let Some((at, memory, picture)) = fields(l) else { continue };
        let (from, n) = match at.split_once('+') {
            Some((a, n)) => (a.parse().ok(), n.parse().unwrap_or(0)),
            None => (None, at.parse().unwrap_or(0)),
        };
        let what = match run.get(&(from.unwrap_or(0) + n)) {
            None => "frame missing",
            Some((m, _)) if *m != memory => "memory",
            Some((_, p)) if *p != picture => "picture",
            Some(_) => continue,
        };
        match from {
            None if !main => {
                main = true;
                out.push(format!("saving changed the run at {n} ({what})"));
            }
            Some(s) if seen.insert(s) => out.push(format!("{s}+{n} ({what})")),
            _ => {}
        }
    }
    out
}

/// One dump: what didn't repeat, and the second child's report.
fn dump(
    core: &Path,
    rom: &Path,
    system: Option<&str>,
    ask: &Ask,
    script: Option<&Script>,
    tmp: &Path,
) -> Result<(Vec<String>, Value), String> {
    let mut lists = Vec::new();
    let mut last = Value::Null;
    for every in [0, ask.every] {
        let out = tmp.join(format!("{every}.txt"));
        let ask = Ask { every, out: out.clone(), ..ask.clone() };
        last = run::supervise(&crate::purity::job(core, rom, system, script, tmp, ask), run::WALL_SECONDS, None);
        if last["ok"] != true {
            return Err(format!("{} ({})", last["error"].as_str().unwrap_or("?"), last["detail"].as_str().unwrap_or("")));
        }
        lists.push(std::fs::read_to_string(&out).map_err(|e| e.to_string())?);
    }
    Ok((strays(&lists[0], &lists[1]), last))
}

/// Each dump, `jobs` at once, with the presses `script` gives it: a line each, then how many
/// repeated. 0 when every state of every dump did, 1 when one didn't, 2 when one couldn't run.
pub fn repeats(
    core: &Path,
    roms: &[PathBuf],
    system: Option<&str>,
    ask: &Ask,
    script: &(dyn Fn(&Path) -> Result<Option<Script>, String> + Sync),
    jobs: usize,
) -> i32 {
    let next = AtomicUsize::new(0);
    let done = Mutex::new((0, 0usize, 0u64));
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| loop {
                let Some(rom) = roms.get(next.fetch_add(1, Ordering::SeqCst)) else { return };
                let name = rom.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let got = script(rom).and_then(|script| {
                    let tmp = run::temp_dir("picture-disc-repeats-").map_err(|e| e.to_string())?;
                    let r = dump(core, rom, system, ask, script.as_ref(), &tmp);
                    let _ = std::fs::remove_dir_all(&tmp);
                    r
                });
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                match got {
                    Err(e) => {
                        d.0 = 2;
                        println!("{name}: {e}");
                    }
                    Ok((strays, r)) => {
                        let n = r["states"].as_u64().unwrap_or(0);
                        let cost =
                            format!("{n} states of {} KB, {} ms to save, {} to restore", r["state_kb"], r["save_ms"], r["restore_ms"]);
                        d.2 += n;
                        if strays.is_empty() {
                            d.1 += 1;
                            println!("{name}: repeats; {cost}");
                        } else {
                            d.0 = d.0.max(1);
                            let more = if strays.len() > 4 { ", ..." } else { "" };
                            println!("{name}: DIFFERS: {} apart, {}{more}; {cost}", strays.len(), strays[..strays.len().min(4)].join(", "));
                        }
                    }
                }
            });
        }
    });
    let (code, same, states) = done.into_inner().unwrap_or_else(|e| e.into_inner());
    println!("repeats: {same} of {} dumps, {states} states", roms.len());
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_restored_once_out_of_order() {
        for n in [0, 1, 2, 36, 37, 38, 120] {
            let o = order(n);
            let mut sorted = o.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, (0..n).collect::<Vec<_>>());
            assert!(o.windows(2).filter(|w| w[1] == w[0] + 1).count() * 4 <= n, "{o:?}");
        }
    }

    #[test]
    fn strays_named_by_state() {
        let whole = "1 aa -\n2 bb -\n3 cc pp\n4 dd -\n";
        assert!(strays(whole, &format!("{whole}2+1 cc pp\n2+2 dd -\n1+1 bb -\n")).is_empty());
        assert_eq!(strays(whole, &format!("{whole}2+1 cc qq\n2+2 xx -\n1+1 yy -\n")), ["2+1 (picture)", "1+1 (memory)"]);
        assert_eq!(strays(whole, "1 aa -\n2 xx -\n3 xx pp\n"), ["saving changed the run at 2 (memory)"]);
        assert_eq!(strays(whole, "4+1 ee -\n"), ["4+1 (frame missing)"]);
    }
}

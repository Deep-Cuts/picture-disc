//! `picture-disc dev purity`: whether two builds of a core give the same frames
//! (docs/vice-patches.md). Each runs the same dump from power-on with the same presses; the
//! machine's memory after every frame and the picture on every sample frame are hashed, then
//! RESTORES states saved on the way are restored in turn and run on a little, the first frame
//! after each drawn, and the two lists compared. The states' own bytes aren't: VICE keeps the
//! last picture it drew in them, an older one when the frames since weren't drawn. A patch
//! may say `changes_frames = false` in cores.toml once this finds nothing on a system's proof
//! set, with and without presses.
//!
//! The frames between samples are run unread (Core::pass) and the sound is never asked for,
//! as a capture runs them, so a build that honours GET_AUDIO_VIDEO_ENABLE skips what it
//! would in a capture. The CPU spent in the core is what the patch saves.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

use crate::json::{float, round};
use crate::pixels::hex;
use crate::run::{self, Failure, Job, Script, SAMPLE};
use retro::{Core, CoreError};

/// States saved on the way, evenly spaced, and restored at the end.
pub const RESTORES: u64 = 6;
/// Frames run from each restored state.
pub const AFTER: u64 = 60;
/// Fire held for TAP frames every EVERY (6 s of a PAL machine) from frame FROM.
const FROM: u64 = 600;
const EVERY: u64 = 300;
const TAP: u64 = 6;

/// What a child is asked for: the frames to run, and where its hashes go.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ask {
    pub frames: u64,
    pub out: PathBuf,
    /// For `dev repeats` (repeats.rs): the frames between two saved states (0 saves none), and
    /// the frames run from each. `after` is 0 for a purity check.
    pub every: u64,
    pub after: u64,
    /// An instrumented build (train.rs): the child ends by exit, not at once, so the core
    /// writes what it counted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub profile: bool,
}

/// The presses of `--fire`.
pub fn fire(frames: u64) -> Script {
    let inputs = (FROM..=frames).step_by(EVERY as usize).map(|f| (f, "b".to_string(), TAP)).collect();
    Script { inputs, note: "fire every 6 s".into(), ..Script::default() }
}

fn digest(parts: &[&[u8]]) -> String {
    let mut h = Sha1::new();
    for p in parts {
        h.update(p);
    }
    hex(&h.finalize())[..16].to_string()
}

/// The last frame run: its number and the hashes of the memory and, when it was read, the
/// picture ("-" where there is none).
pub fn line(core: &Core, frame: &str, read: bool) -> String {
    let ram = core.ram().map_or("-".into(), |r| digest(&[r]));
    let picture = read
        .then(|| core.with_frame(|fr| digest(&[&fr.width.to_le_bytes(), &fr.height.to_le_bytes(), fr.data])))
        .flatten()
        .unwrap_or("-".into());
    format!("{frame} {ram} {picture}\n")
}

/// The child's part: run the loaded core, then from each state kept, and write a line a frame.
pub fn record(core: &mut Core, pressed: &BTreeMap<u64, BTreeSet<String>>, ask: &Ask) -> Result<Value, CoreError> {
    let none = BTreeSet::new();
    let mut out = String::new();
    let mut emu = 0.0;
    let mut states = Vec::new();
    for f in 1..=ask.frames {
        let keys = pressed.get(&f).unwrap_or(&none);
        let read = f % SAMPLE == 0;
        let t = retro::sys::process_cpu();
        let ran = if read { core.run(1, keys) } else { core.pass(1, keys) };
        emu += retro::sys::process_cpu() - t;
        ran?;
        out += &line(core, &f.to_string(), read);
        if f % (ask.frames / RESTORES).max(1) == 0 {
            states.push((f, core.save()?));
        }
    }
    for (at, state) in &states {
        core.restore(state)?;
        for n in 1..=AFTER {
            let keys = pressed.get(&(at + n)).unwrap_or(&none);
            let read = n % SAMPLE == 1;
            let ran = if read { core.run(1, keys) } else { core.pass(1, keys) };
            ran?;
            out += &line(core, &format!("{at}+{n}"), read);
        }
    }
    std::fs::write(&ask.out, out).map_err(|e| CoreError(format!("{}: {e}", ask.out.display())))?;
    Ok(json!({"ok": true, "frames": ask.frames, "emulation": float(round(emu, 3))}))
}

/// The first frame each kind of hash differs at, in two children's lists ("600+3": the third
/// after the state saved at 600 was restored); a list cut short differs where it ends.
pub fn apart(a: &str, b: &str) -> Vec<String> {
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let mut out = Vec::new();
    for (k, what) in [(1, "memory"), (2, "picture")] {
        let field = |l: &str, k: usize| l.split(' ').nth(k).unwrap_or("").to_string();
        let differ: Vec<String> = a.iter().zip(&b).filter(|(x, y)| field(x, k) != field(y, k)).map(|(x, _)| field(x, 0)).collect();
        if let Some(first) = differ.first() {
            out.push(format!("{what} from frame {first} ({} frames)", differ.len()));
        }
    }
    if a.len() != b.len() {
        out.push(format!("{} frames against {}", a.len(), b.len()));
    }
    out
}

/// The job of a child that hashes what it runs.
pub fn job(core: &Path, rom: &Path, system: Option<&str>, script: Option<&Script>, tmp: &Path, ask: Ask) -> Job {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    Job {
        core: abs(core),
        rom: abs(rom),
        out: tmp.to_path_buf(),
        system: system.map(String::from),
        seconds: 1.0,
        at: vec![1],
        script: script.cloned(),
        memory_mb: run::MEMORY_MB,
        cpu_seconds: run::CPU_SECONDS,
        programs: None,
        parent: Some(retro::sys::pid()),
        timeline: None,
        screens: None,
        walk: false,
        purity: Some(ask),
        title: None,
        play: None,
        more: None,
        advance: None,
    }
}

/// One dump on one build, in a child: what `record` wrote, and the CPU spent in the core.
pub fn one(core: &Path, rom: &Path, system: Option<&str>, script: Option<&Script>, ask: Ask, tmp: &Path) -> Result<(String, f64), String> {
    let out = ask.out.clone();
    let r = run::supervise(&job(core, rom, system, script, tmp, ask), run::WALL_SECONDS, None);
    if r["ok"] != true {
        return Err(format!("{}: {} ({})", core.display(), r["error"].as_str().unwrap_or("?"), r["detail"].as_str().unwrap_or("")));
    }
    let list = std::fs::read_to_string(&out).map_err(|e| e.to_string())?;
    Ok((list, r["emulation"].as_f64().unwrap_or(0.0)))
}

/// One dump on both builds: what differs, and the CPU each spent in the core.
fn dump(
    cores: [&Path; 2],
    rom: &Path,
    system: Option<&str>,
    frames: u64,
    script: Option<&Script>,
    tmp: &Path,
) -> Result<(Vec<String>, [f64; 2]), String> {
    let ask = |k: usize| Ask { frames, out: tmp.join(format!("{k}.txt")), every: 0, after: 0, profile: false };
    let ((a, first), (b, second)) = (one(cores[0], rom, system, script, ask(0), tmp)?, one(cores[1], rom, system, script, ask(1), tmp)?);
    Ok((apart(&a, &b), [first, second]))
}

/// Each dump on both builds, `jobs` at once: a line each, then how many were the same and
/// the share of the CPU in the core the second build saved. 0 when all were the same, 1 when
/// any differed, 2 when one couldn't run.
pub fn purity(cores: [&Path; 2], roms: &[PathBuf], system: Option<&str>, frames: u64, script: Option<&Script>, jobs: usize) -> i32 {
    let next = AtomicUsize::new(0);
    let done: Mutex<(i32, usize, Vec<f64>)> = Mutex::new((0, 0, Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::SeqCst);
                let Some(rom) = roms.get(k) else { return };
                let name = rom.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let made = run::temp_dir("picture-disc-purity-").map_err(|e| e.to_string());
                let got = made.and_then(|tmp| {
                    let r = dump(cores, rom, system, frames, script, &tmp);
                    let _ = std::fs::remove_dir_all(&tmp);
                    r
                });
                let mut d = done.lock().unwrap_or_else(|e| e.into_inner());
                match got {
                    Err(e) => {
                        d.0 = 2;
                        println!("{name}: {e}");
                    }
                    Ok((differs, [a, b])) => {
                        let ms = |s: f64| s * 1000.0 / frames as f64;
                        let saved = if a > 0.0 { 100.0 * (1.0 - b / a) } else { 0.0 };
                        let what = if differs.is_empty() { "the same".to_string() } else { format!("DIFFERS: {}", differs.join(", ")) };
                        println!("{name}: {what}; {:.3} ms a frame, {:.3} with, {saved:.1}% saved", ms(a), ms(b));
                        if differs.is_empty() {
                            d.1 += 1;
                        } else {
                            d.0 = d.0.max(1);
                        }
                        d.2.push(saved);
                    }
                }
            });
        }
    });
    let (code, same, mut saved) = done.into_inner().unwrap_or_else(|e| e.into_inner());
    saved.sort_by(f64::total_cmp);
    if let (Some(least), Some(most)) = (saved.first(), saved.last()) {
        println!("saved: median {:.1}%, {least:.1} to {most:.1}%", saved[saved.len() / 2]);
    }
    println!("purity: {same} of {} dumps the same over {frames} frames", roms.len());
    code
}

/// For boot's result: a core that stopped mid-way fails as a capture's does.
pub fn child(core: &mut Core, pressed: &BTreeMap<u64, BTreeSet<String>>, ask: &Ask) -> Result<Value, Failure> {
    let r = if ask.after > 0 { crate::repeats::record(core, pressed, ask) } else { record(core, pressed, ask) };
    let r = r.map_err(Failure::Core)?;
    core.close();
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_compared() {
        let a = "1 aa -\n2 bb -\n3 cc pp\n2+1 dd qq\n";
        assert!(apart(a, a).is_empty());
        assert_eq!(apart(a, &a.replace("bb", "xx").replace("dd", "yy")), ["memory from frame 2 (2 frames)"]);
        assert_eq!(apart(a, &a.replace("qq", "rr")), ["picture from frame 2+1 (1 frames)"]);
        assert_eq!(apart(a, "1 aa -\n"), ["4 frames against 1"]);
    }

    #[test]
    fn fire_every_six_seconds() {
        let s = fire(1300);
        assert_eq!(s.inputs.iter().map(|i| i.0).collect::<Vec<_>>(), [600, 900, 1200]);
        assert!(s.inputs.iter().all(|i| i.1 == "b" && i.2 == 6));
    }
}

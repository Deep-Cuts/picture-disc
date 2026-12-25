//! `picture-disc dev`: hidden commands for working on Picture Disc itself. `dev timeline`
//! picks one dump's takes and writes what the pickers read and were told (a test fixture,
//! pick.rs), `dev record-fixtures` makes tests/fixtures that way; `dev bench` times the pixel
//! pass on fixed frames, Picture Disc's own PNGs, and prints microseconds per call as JSON
//! lines. `dev purity` is purity.rs, `dev play` dev/play.rs.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::json;

pub mod c64prog;
pub mod play;

use crate::pixels::{self, Grid, Palette, Sampler, View};
use crate::run::{self, Job};
use crate::systems::{self, System};
use retro::{Frame, PIXEL_0RGB1555, PIXEL_RGB565, PIXEL_XRGB8888};

/// A capture that picks its takes, its fixture written to `timeline`: the report. A walk (`walk`) or script that picks takes on the C64
/// runs again from power-on, as capture's do (run::twice).
#[allow(clippy::too_many_arguments)]
pub fn timeline(
    core: &Path,
    rom: &Path,
    out: &Path,
    system: Option<&str>,
    seconds: f64,
    script: Option<&Path>,
    walk: bool,
    timeline: &Path,
) -> serde_json::Value {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let script = match script.map(run::read_script_file).transpose() {
        Ok(s) => s,
        Err(e) => return json!({"ok": false, "error": "script", "detail": e}),
    };
    let job = Job {
        core: abs(core),
        rom: abs(rom),
        out: abs(out),
        system: system.map(String::from),
        seconds,
        at: Vec::new(),
        script,
        memory_mb: system.and_then(crate::systems::get).map_or(run::MEMORY_MB, |s| s.memory_mb),
        cpu_seconds: run::limits(seconds).0,
        programs: None,
        parent: Some(retro::sys::pid()),
        timeline: Some(abs(timeline)),
        screens: None,
        walk,
        purity: None,
        title: None,
        play: None,
        more: None,
        advance: None,
    };
    let report = run::supervise(&job, run::limits(seconds).1, None);
    run::twice(report, &job, None)
}

/// Load one game and play it by commands at `dir`'s socket (dev/play.rs).
pub fn play_game(
    dir: &Path,
    rom: &Path,
    system: &System,
    core: &Path,
    script: Option<run::Script>,
    programs: Option<std::path::PathBuf>,
) -> i32 {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let dir = abs(dir);
    let job = Job {
        core: abs(core),
        rom: abs(rom),
        out: dir.clone(),
        system: Some(system.id.into()),
        seconds: system.seconds,
        at: Vec::new(),
        script,
        memory_mb: system.memory_mb,
        cpu_seconds: 0,
        programs: programs.map(|p| abs(&p)),
        parent: None,
        timeline: None,
        screens: None,
        walk: false,
        purity: None,
        title: None,
        play: Some(dir.clone()),
        more: None,
        advance: None,
    };
    play::main(job, &dir)
}

/// The fixtures `dev record-fixtures` makes (tests/fixtures) and what each is recorded on:
/// a game under tests/roms, walked or run by its per-dump script in tests/scripts; one made
/// up here (the C64's, c64prog.rs); or Thwaite run on the pad policy's own presses.
/// ucity.json is from before its menus were pressed through and play searched for: with them it
/// is over the 64 KB a file here may be, and libbet.json has both.
pub const FIXTURES: [(&str, &str); 18] = [
    ("libbet", "libbet/libbet.gb"),
    ("ucity", "ucity/ucity.gbc"),
    ("thwaite", "thwaite/thwaite.nes"),
    ("nova", "nova/nova.nes"),
    ("thwaite-script", "thwaite/thwaite.nes"),
    ("snake", "snake/snake-1.01.tzx"),
    ("oneway", "oneway/Wow.tap"),
    ("666", "666/sixsixsixsix.tap"),
    ("snakez80", "snakez80/snake-1.01.z80"),
    ("zzt", "zzt/RecOfZZT.zip"),
    ("sayswho", "sayswho/sayswho.zip"),
    ("smiley", "smiley/smiley.zip"),
    ("mistral", "mistral/mistral.zip"),
    ("senet", "senet/senet.zip"),
    ("zmiy", "zmiy/zmiy.zip"),
    ("blkdrop", "blkdrop/blkdrop.zip"),
    ("c64-hop", "hop.prg"),
    ("c64-hopcut", "hopcut.prg"),
];

/// Record the pickers' test fixtures from the test ROMs in `tests`: each is one capture's
/// `timeline`, every sample's measures and signature and every answer the core gave the
/// pickers (probes, pokes, effects), with the picks made from them. crates/disc/tests/pick.rs
/// decides the picks again with no core and checks them, so a change to a rule is judged on
/// real runs. Run it after a change that alters what a run samples or asks the core (a new
/// policy, a new signature), with the cores built at their pins, then look at the new picks
/// before updating the test's expectations.
pub fn record_fixtures(tests: &Path, cores: &Path, names: &[String], to: &Path) -> Result<(), String> {
    if let Some(bad) = names.iter().find(|n| !FIXTURES.iter().any(|f| f.0 == *n)) {
        return Err(format!("no fixture {bad}"));
    }
    let tmp = std::env::temp_dir().join(format!("pd-fixtures-{}", std::process::id()));
    let done = (|| {
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
        for (name, file) in FIXTURES.iter().filter(|f| names.is_empty() || names.iter().any(|n| n == f.0)) {
            println!("{}", record(name, file, tests, cores, &tmp, to).map_err(|e| format!("{name}: {e}"))?);
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    done
}

/// Record one fixture: the line that says what it kept and turned down.
fn record(name: &str, file: &str, tests: &Path, cores: &Path, tmp: &Path, to: &Path) -> Result<String, String> {
    let made = name.starts_with("c64-");
    let rom = if made { tmp.join(file) } else { tests.join("roms").join(file) };
    if made {
        std::fs::write(&rom, c64prog::prg(name == "c64-hop")).map_err(|e| e.to_string())?;
    }
    let dump = crate::library::read(&rom, None).map_err(|e| format!("{e:?}"))?;
    let system = dump.system.ok_or("no system reads it")?;
    let core = crate::cli::core_path(cores, system, None);
    let run = |script: Option<&Path>, walk: bool, seconds: f64, out: &Path| {
        let r = timeline(&core, &rom, &tmp.join(name), None, seconds, script, walk, out);
        if r["ok"] == true {
            Ok(r)
        } else {
            Err(format!("{} ({})", r["error"], r["detail"]))
        }
    };
    let out = to.join(format!("{name}.json"));
    let pad = crate::walk::walk_of(system.id).is_none();
    let r = if name == "thwaite-script" {
        // Thwaite's pad-policy presses as a script, so the picking for a walk or a script runs
        // on a pad game's line too.
        let r = run(None, false, run::BOOT_SECONDS, &tmp.join("thwaite.json"))?;
        let script = tmp.join("thwaite-script.json");
        let inputs = json!({"note": "Thwaite's pad-policy presses", "inputs": r["recipe"]["inputs"]});
        std::fs::write(&script, inputs.to_string()).map_err(|e| e.to_string())?;
        let frames = r["recipe"]["frames"].as_f64().ok_or("a recipe with no frames")?;
        run(Some(&script), false, (frames + 30.0) / r["av"]["fps"].as_f64().ok_or("no frame rate")?, &out)?
    } else if pad {
        run(None, false, run::BOOT_SECONDS, &out)?
    } else {
        let script = tests.join("scripts").join(system.id).join(format!("{}.json", dump.sha1));
        let script = script.is_file().then_some(script);
        run(script.as_deref(), script.is_none(), system.seconds, &out)?
    };
    let list = |key: &str, say: &dyn Fn(&serde_json::Value) -> String, none: &str| {
        let said: Vec<String> = r[key].as_array().into_iter().flatten().map(say).collect();
        if said.is_empty() {
            none.to_string()
        } else {
            said.join(", ")
        }
    };
    let text = |v: &serde_json::Value| v.as_str().map_or_else(|| v.to_string(), String::from);
    let kept = list("takes", &|t| ["kind", "rank", "line", "frame", "take"].map(|k| text(&t[k])).join(" "), "no takes");
    let reasons = |t: &serde_json::Value| t["reasons"].as_array().into_iter().flatten().map(&text).collect::<Vec<_>>().join("+");
    let turned = list("rejects", &|t| format!("{} {}", ["kind", "line", "frame"].map(|k| text(&t[k])).join(" "), reasons(t)), "none");
    Ok(format!("{name}: {kept}; turned down: {turned}; {:.2} s CPU", r["cpu"]["total"].as_f64().unwrap_or(0.0)))
}

/// A PNG as Picture Disc writes it (8-bit RGB, or indexed at 1, 2, 4 or 8 bits, every
/// row filtered with None): (width, height, 0xRRGGBB pixels).
pub fn read_png(data: &[u8]) -> Result<(usize, usize, Vec<u32>), String> {
    if data.get(..8) != Some(b"\x89PNG\r\n\x1a\n") {
        return Err("not a PNG".into());
    }
    let (mut header, mut palette, mut idat) = (None, Vec::new(), Vec::new());
    let mut at = 8;
    while at + 8 <= data.len() {
        let n = u32::from_be_bytes(data[at..at + 4].try_into().expect("4")) as usize;
        let kind = &data[at + 4..at + 8];
        let body = data.get(at + 8..at + 8 + n).ok_or("a chunk past the end")?;
        match kind {
            b"IHDR" => header = Some(body.to_vec()),
            b"PLTE" => {
                palette = body.as_chunks::<3>().0.iter().map(|c| ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32).collect()
            }
            b"IDAT" => idat.extend_from_slice(body),
            _ => {}
        }
        at += 12 + n;
    }
    let h = header.ok_or("no IHDR")?;
    let (w, ht) =
        (u32::from_be_bytes(h[0..4].try_into().expect("4")) as usize, u32::from_be_bytes(h[4..8].try_into().expect("4")) as usize);
    let (depth, ctype) = (h[8] as usize, h[9]);
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(&idat[..]).read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let stride = if ctype == 2 { w * 3 } else { (w * depth).div_ceil(8) };
    let mut px = Vec::with_capacity(w * ht);
    for y in 0..ht {
        let line = raw.get(y * (stride + 1)..(y + 1) * (stride + 1)).ok_or("short IDAT")?;
        if line[0] != 0 {
            return Err("a filtered row (only Picture Disc's own PNGs are read)".into());
        }
        let line = &line[1..];
        if ctype == 2 {
            px.extend(line.as_chunks::<3>().0.iter().map(|c| ((c[0] as u32) << 16) | ((c[1] as u32) << 8) | c[2] as u32));
        } else {
            let per = 8 / depth;
            for x in 0..w {
                let v = (line[x / per] >> (8 - depth * (x % per + 1))) & ((1 << depth) - 1) as u8;
                px.push(*palette.get(v as usize).ok_or("an index past the palette")?);
            }
        }
    }
    Ok((w, ht, px))
}

/// 0xRRGGBB pixels as a core would hand them over, in `format`, native-endian, no padding.
pub fn raw_frame(px: &[u32], format: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len() * 4);
    for &p in px {
        let (r, g, b) = (p >> 16, (p >> 8) & 0xFF, p & 0xFF);
        match format {
            PIXEL_XRGB8888 => out.extend_from_slice(&p.to_ne_bytes()),
            PIXEL_RGB565 => out.extend_from_slice(&((((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16).to_ne_bytes()),
            _ => out.extend_from_slice(&((((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3)) as u16).to_ne_bytes()),
        }
    }
    out
}

pub fn format_named(name: &str) -> Option<u32> {
    match name {
        "xrgb8888" => Some(PIXEL_XRGB8888),
        "rgb565" => Some(PIXEL_RGB565),
        "0rgb1555" => Some(PIXEL_0RGB1555),
        _ => None,
    }
}

/// Microseconds a call of `f`, the mean over about `budget` seconds (after a warm-up).
fn time(budget: f64, mut f: impl FnMut()) -> f64 {
    for _ in 0..3 {
        f();
    }
    let start = Instant::now();
    let mut n = 0u64;
    while start.elapsed().as_secs_f64() < budget {
        for _ in 0..10 {
            f();
        }
        n += 10;
    }
    start.elapsed().as_secs_f64() * 1e6 / n as f64
}

/// Time the pixel pass on each PNG, as a frame of `system` in `format`: prints one JSON
/// line a call, {"file", "call", "us"}.
pub fn bench(files: &[PathBuf], system: &System, format: u32, budget: f64) -> Result<(), String> {
    for file in files {
        let data = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let (w, h, px) = read_png(&data).map_err(|e| format!("{}: {e}", file.display()))?;
        let raw = raw_frame(&px, format);
        let size = if format == PIXEL_XRGB8888 { 4 } else { 2 };
        let frame = Frame { width: w as u32, height: h as u32, pitch: w * size, format, aspect: 0.0, data: &raw };
        let view = View::of(frame.width, frame.height, system.halve, system.inner);
        let whole = pixels::to_rgb(&frame, 1)?;
        let mut sampler = Sampler::default();
        let (mut previous, mut grid) = (Grid::default(), Grid::default());
        let mut palette = Palette::default();
        let mut sig = Vec::new();
        sampler.read(&frame, view)?;
        sampler.measure(None, system.cells, &mut previous);
        let border = system.border as usize;
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let say = |call: &str, us: f64| {
            println!("{}", json!({"file": name, "width": w, "height": h, "call": call, "us": (us * 100.0).round() / 100.0}))
        };
        // A sample as the pickers take one: convert what the measures read, measure it
        // against the last sample, read its signature.
        say(
            "sample",
            time(budget, || {
                sampler.read(&frame, view).expect("read");
                std::hint::black_box(sampler.measure(Some(&previous), system.cells, &mut grid));
                pixels::grid_signature(&grid, &mut palette, &mut sig);
                std::hint::black_box(&sig);
            }),
        );
        say("convert", time(budget, || sampler.read(&frame, view).expect("read")));
        say("measures", time(budget, || _ = std::hint::black_box(sampler.measure(Some(&previous), system.cells, &mut grid))));
        let small = sampler.px.clone();
        say("colours", time(budget, || _ = std::hint::black_box(sampler.colours(&small))));
        say("signature", time(budget, || pixels::grid_signature(&grid, &mut palette, &mut sig)));
        say("to_rgb", time(budget, || _ = std::hint::black_box(pixels::to_rgb(&frame, 1).expect("rgb"))));
        let mut tally = pixels::Tally::default();
        say("text_page", time(budget, || _ = std::hint::black_box(pixels::text_page_with(&whole, w, h, &mut tally))));
        say("screen", time(budget, || _ = std::hint::black_box(pixels::screen(&whole, w, h))));
        say("bars", time(budget, || _ = std::hint::black_box(pixels::bars(&whole, w, h, border))));
        say("take_id", time(budget, || _ = std::hint::black_box(pixels::take_id(w as u32, h as u32, &whole))));
        say("png", time(budget, || _ = std::hint::black_box(pixels::png(w as u32, h as u32, &whole, Some("a comment")).expect("png"))));
        let a: Vec<u32> = sig.clone();
        let b: Vec<u32> = sig.iter().map(|&c| if c % 3 == 0 { c + 1 } else { c }).collect();
        say("apart", time(budget, || _ = std::hint::black_box(crate::takes::apart(&a, &b))));
    }
    Ok(())
}

/// The system named, for the bench.
pub fn system(id: &str) -> Result<&'static System, String> {
    systems::get(id).ok_or_else(|| format!("no system {id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_the_pngs_it_writes() {
        for n in [2u32, 4, 16, 256, 300] {
            let px: Vec<u32> = (0..40 * 9).map(|i| ((i as u32 % n) * 0x010305) & 0xFF_FFFF).collect();
            let data = pixels::png(40, 9, &px, Some("a comment")).unwrap();
            assert_eq!(read_png(&data).unwrap(), (40, 9, px), "{n} colours");
        }
    }

    #[test]
    fn raw_frames_convert_back() {
        let px: Vec<u32> = vec![0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x000000, 0x0000FF];
        for format in [PIXEL_XRGB8888, PIXEL_RGB565, PIXEL_0RGB1555] {
            let raw = raw_frame(&px, format);
            let size = raw.len() / px.len();
            let f = Frame { width: 3, height: 2, pitch: 3 * size, format, aspect: 0.0, data: &raw };
            assert_eq!(pixels::to_rgb(&f, 1).unwrap(), px, "format {format}");
        }
    }
}

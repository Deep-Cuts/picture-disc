//! `picture-disc-rs dev`: hidden commands for the port itself (docs/rust.md, "How each
//! phase is measured"). `dev timeline` runs a capture with `--at` that writes what the
//! pixel measures and rules made of it (trace.rs), or without that writes what the
//! pickers read and were told (a test fixture, pick.rs), for scripts/parity to compare
//! with the Python runner's; `dev bench` times the pixel pass on fixed frames, Picture Disc's own
//! PNGs, and prints microseconds per call as JSON lines.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::json;

use crate::pixels::{self, Grid, Palette, Sampler, View};
use crate::run::{self, Job};
use crate::systems::{self, System};
use retro::{Frame, PIXEL_0RGB1555, PIXEL_RGB565, PIXEL_XRGB8888};

/// A capture of frames named, its pixel trace written to `timeline`, or picked, its
/// fixture written there: the report. A walk (`walk`) or script that picks takes on the C64
/// runs again from power-on, as capture's do (run::twice).
#[allow(clippy::too_many_arguments)]
pub fn timeline(
    core: &Path,
    rom: &Path,
    out: &Path,
    system: Option<&str>,
    seconds: f64,
    at: &[i64],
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
        at: at.to_vec(),
        script,
        memory_mb: run::MEMORY_MB,
        cpu_seconds: run::CPU_SECONDS,
        programs: None,
        parent: Some(retro::sys::pid()),
        timeline: Some(abs(timeline)),
        screens: None,
        walk,
        purity: None,
    };
    let report = run::supervise(&job, run::WALL_SECONDS, None);
    run::twice(report, &job, None)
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
        let frame = Frame { width: w as u32, height: h as u32, pitch: w * size, format, data: &raw };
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
            let f = Frame { width: 3, height: 2, pitch: 3 * size, format, data: &raw };
            assert_eq!(pixels::to_rgb(&f, 1).unwrap(), px, "format {format}");
        }
    }
}

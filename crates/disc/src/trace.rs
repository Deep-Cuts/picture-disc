//! What the pixel measures and rules make of a run's frames: `--timeline` with `--at`
//! (run.Trace in picturedisc/run.py), for scripts/parity to hold the Rust build to the
//! Python one value for value. Every sample's measures, its signature's digest, and how
//! far it is from the sample before (`differ`, `apart`); every LOOK-th frame from SAMPLE
//! on and every frame named, the pixel rules (take id, glyph cells, coarse signature,
//! border bars); at the same samples, the title's fixed part were it the title (`logo`).

use std::path::Path;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::json::{dumps, float};
use crate::pixels::{self, Grid, Palette, Tally};
use crate::systems::System;
use crate::takes::{self, Sample};

/// The pixel rules read every LOOK-th frame, from the first sample on.
pub const LOOK: u64 = 120;

pub struct Trace {
    every: u64,
    fps: u32,
    border: usize,
    greys: bool,
    palette: Palette,
    samples: Vec<Sample>,
    widths: Vec<usize>,
    rows: Vec<Value>,
    looks: Vec<Value>,
    tally: Tally,
}

/// The first 16 hex digits of the sha256 of a signature, each cell a big-endian u32.
pub fn digest(sig: &[u32]) -> String {
    let mut h = Sha256::new();
    for c in sig {
        h.update(c.to_be_bytes());
    }
    pixels::hex(&h.finalize())[..16].to_string()
}

impl Trace {
    pub fn new(system: &System, every: u64, fps: f64) -> Trace {
        Trace {
            every,
            fps: fps.round_ties_even() as u32,
            border: system.border as usize,
            greys: system.greys,
            palette: Palette::default(),
            samples: Vec::new(),
            widths: Vec::new(),
            rows: Vec::new(),
            looks: Vec::new(),
            tally: Tally::default(),
        }
    }

    /// Whether the pixel rules read frame `f` (besides the frames named).
    pub fn looks_at(&self, f: u64) -> bool {
        f % LOOK == self.every
    }

    /// A sample: its measures and the grid they were read from (the measured pixels'
    /// `width` across).
    pub fn sample(&mut self, frame: u64, m: &pixels::Measures, grid: &Grid, width: usize) {
        let mut sig = Vec::new();
        pixels::grid_signature(grid, &mut self.palette, &mut sig);
        let last: &[u32] = self.samples.last().map_or(&[], |s| &s.sig);
        self.rows.push(json!([
            frame,
            float(m.bg),
            float(m.detail),
            m.colours,
            float(m.diff),
            digest(&sig),
            float(takes::differ(&sig, last)),
            float(takes::apart(&sig, last))
        ]));
        self.widths.push((pixels::SIG / 2..width).step_by(pixels::SIG).len());
        self.samples.push(Sample { frame, bg: m.bg, detail: m.detail, colours: m.colours, diff: m.diff, sig });
    }

    /// The pixel rules on a whole frame.
    pub fn look(&mut self, frame: u64, px: Vec<u32>, width: usize, height: usize) {
        let px = if self.greys { pixels::snap_greys(px, 8) } else { px };
        let (glyphs, filled) = pixels::text_page_with(&px, width, height, &mut self.tally);
        self.looks.push(json!({
            "frame": frame, "take": pixels::take_id(width as u32, height as u32, &px), "glyphs": glyphs, "filled": filled,
            "screen": pixels::screen(&px, width, height), "bars": pixels::bars(&px, width, height, self.border),
        }));
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let logos: Vec<Value> = (0..self.samples.len())
            .filter(|&i| self.looks_at(self.samples[i].frame))
            .map(|i| json!([self.samples[i].frame, takes::logo(&self.samples, i, self.fps, Some(self.widths[i]), None)]))
            .collect();
        let v = json!({
            "every": self.every, "fps": self.fps,
            "fields": ["frame", "bg", "detail", "colours", "diff", "sig", "differ", "apart"],
            "samples": self.rows, "palette": self.palette.len(), "looks": self.looks, "logos": logos,
        });
        std::fs::write(path, dumps(&v, None) + "\n")
    }
}

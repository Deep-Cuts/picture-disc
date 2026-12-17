//! Gameplay candidates and their scores, by rule (picturedisc/takes.py). So far the reasons
//! a take is turned down (REASONS) and the parts that read signatures: a run's samples,
//! `differ`, `apart`, the title's fixed part (`logo`, `frame_lines`) and how much of it a
//! screen shows. The rules, `judge` and the candidates come with the pad pickers (task
//! 84cf0d80).
//!
//! A signature is the screen's colour at every SIG-th pixel each way, from half a step
//! in, each colour as its number in the order the run first saw it (pixels::Palette).

use std::collections::BTreeSet;

pub use crate::pixels::SIG;

/// The reasons a take is turned down, by a rule or a person's verdict.
pub const REASONS: [&str; 11] = ["blank", "fade", "title", "still", "duplicate", "unstable", "boot", "text", "story", "wrong", "other"];

/// bg at or over this is a blank gameplay sample.
pub const BLANK_SNAP: f64 = 0.95;
/// Seconds: the title's fixed part held one colour this long around the title.
pub const LOGO_HOLD: f64 = 3.0;
/// A fixed part under this share of the screen is too small to judge by.
pub const LOGO_MIN: f64 = 0.02;
/// ... and a screen matches the title's fixed part in this share of it or more.
pub const LOGO: f64 = 0.70;
/// A straight run of fixed cells this share of the screen across or down is a frame, no logo.
pub const FRAME_LINE: f64 = 0.5;
/// A moving sample's diff tops out here; past it is a cut.
pub const MOVE_HIGH: f64 = 0.5;
/// bg at or over this is a blank title.
pub const BLANK_TITLE: f64 = 0.97;
/// ... unless the screen shows this many colours or more (sparse).
pub const SPARSE: usize = 5;

/// One sample of a run: its measures and its signature.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub frame: u64,
    pub bg: f64,
    pub detail: f64,
    pub colours: usize,
    pub diff: f64,
    pub sig: Vec<u32>,
}

impl Sample {
    /// Blank as gameplay is (empty): a sparse screen of many colours isn't.
    pub fn blank(&self) -> bool {
        empty(self.bg, self.colours, BLANK_SNAP)
    }

    /// Blank as a title is: BLANK_TITLE of it one colour, however many others show.
    pub fn blank_title(&self) -> bool {
        self.bg >= BLANK_TITLE
    }
}

/// Whether a screen is blank: `limit` or more of it is its most common colour, and it
/// shows fewer than SPARSE colours.
pub fn empty(bg: f64, colours: usize, limit: f64) -> bool {
    bg >= limit && colours < SPARSE
}

/// Share of signature cells that differ (1.0 when the sizes don't match).
pub fn differ(a: &[u32], b: &[u32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    crate::pixels::ne_count(a, b) as f64 / a.len() as f64
}

/// The value most common across `parts`, a tie going to the one seen first (Python's
/// `max(counts, key=counts.get)` over a dict filled in that order).
fn most_common(parts: &[&[u32]]) -> u32 {
    let top = parts.iter().flat_map(|p| p.iter()).copied().max().unwrap_or(0) as usize;
    let mut counts = vec![0u32; top + 1];
    for p in parts {
        for &c in *p {
            counts[c as usize] += 1;
        }
    }
    let most = counts.iter().copied().max().unwrap_or(0);
    parts.iter().flat_map(|p| p.iter()).copied().find(|&c| counts[c as usize] == most).unwrap_or(0)
}

/// Share of the cells showing something that differ: cells where either signature isn't
/// the colour most common across the two (the sky, a blank page) are counted, the rest
/// not. 1.0 when the sizes don't match; 0.0 for two empty screens.
pub fn apart(a: &[u32], b: &[u32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 1.0;
    }
    let bg = most_common(&[a, b]);
    let (mut shown, mut changed) = (0u32, 0u32);
    for (&x, &y) in a.iter().zip(b) {
        shown += (x != bg || y != bg) as u32;
        changed += (x != y) as u32;
    }
    if shown > 0 {
        changed as f64 / shown as f64
    } else {
        0.0
    }
}

/// The samples within `frames` of sample i, either side, i included.
pub fn near(samples: &[Sample], i: usize, frames: u64) -> &[Sample] {
    let f = samples[i].frame;
    let mut lo = i;
    while lo > 0 && samples[lo - 1].frame + frames >= f {
        lo -= 1;
    }
    let mut hi = i;
    while hi + 1 < samples.len() && samples[hi + 1].frame <= f + frames {
        hi += 1;
    }
    &samples[lo..=hi]
}

/// The title's fixed part: signature cells that keep the title's colour through
/// LOGO_HOLD seconds of its screen (from the title on, then back before it for what a cut
/// or a blank leaves short), less its most common colour. The screen ends at a cut, or at
/// frame `end`. Given the signature's `width`, less the frame lines too (frame_lines).
/// Empty when that leaves under LOGO_MIN of the screen.
pub fn logo(samples: &[Sample], i: usize, fps: u32, width: Option<usize>, end: Option<u64>) -> Vec<usize> {
    let cut = |s: &Sample| s.blank() || s.diff > MOVE_HIGH || end.is_some_and(|e| s.frame >= e);
    let span = (LOGO_HOLD * fps as f64).round_ties_even() as i64;
    let frame = |n: usize| samples[n].frame as i64;
    let mut j = i;
    while j + 1 < samples.len() && frame(j + 1) - frame(i) <= span && !cut(&samples[j + 1]) {
        j += 1;
    }
    let left = span - (frame(j) - frame(i));
    let mut k = i;
    while k > 0 && frame(i) - frame(k - 1) <= left && !cut(&samples[k]) && !samples[k - 1].blank() {
        k -= 1;
    }
    let title = &samples[i].sig;
    let bg = most_common(&[title]);
    let same = &samples[k..=j];
    let mut cells: Vec<usize> =
        (0..title.len()).filter(|&n| title[n] != bg && same.iter().all(|s| s.sig.get(n) == Some(&title[n]))).collect();
    if let Some(w) = width.filter(|&w| w > 0) {
        let lines = frame_lines(&cells, w, title.len() / w);
        cells.retain(|n| !lines.contains(n));
    }
    if (cells.len() as f64) >= LOGO_MIN * title.len() as f64 {
        cells
    } else {
        Vec::new()
    }
}

/// The cells (of a signature `width` across and `height` down) on straight runs across
/// or down FRAME_LINE of the screen or more: a frame drawn round the play area.
pub fn frame_lines(cells: &[usize], width: usize, height: usize) -> BTreeSet<usize> {
    let on: BTreeSet<usize> = cells.iter().copied().collect();
    let mut out = BTreeSet::new();
    for (along, across, step, length) in [(height, width, 1, width), (width, height, width, height)] {
        for a in 0..along {
            let first = a * if step == 1 { width } else { 1 };
            let mut run: Vec<usize> = Vec::new();
            for b in 0..across {
                let n = first + b * step;
                if on.contains(&n) {
                    run.push(n);
                    continue;
                }
                if run.len() as f64 >= FRAME_LINE * length as f64 {
                    out.extend(run.iter().copied());
                }
                run.clear();
            }
            if run.len() as f64 >= FRAME_LINE * length as f64 {
                out.extend(run);
            }
        }
    }
    out
}

/// Whether a screen still shows the title's fixed part (LOGO of its cells or more).
pub fn shows_logo(sig: &[u32], title: &[u32], cells: &[usize]) -> bool {
    if cells.is_empty() || sig.len() != title.len() {
        return false;
    }
    cells.iter().filter(|&&k| sig[k] == title[k]).count() as f64 >= LOGO * cells.len() as f64
}

/// The share of the title's fixed part a screen still shows (None with no fixed part).
pub fn logo_share(sig: &[u32], title: &[u32], cells: &[usize]) -> Option<f64> {
    if cells.is_empty() || sig.len() != title.len() {
        return None;
    }
    Some(cells.iter().filter(|&&k| sig[k] == title[k]).count() as f64 / cells.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FPS: u32 = 60;

    fn sample(frame: u64, sig: Vec<u32>, diff: f64) -> Sample {
        Sample { frame, bg: 0.5, detail: 0.3, colours: 8, diff, sig }
    }

    #[test]
    fn test_counts_only_what_shows() {
        let mut a = vec![0u32; 90];
        a.extend([1; 10]);
        let mut b = vec![0u32; 90];
        b.extend([1; 7]);
        b.extend([2; 3]);
        assert!((differ(&a, &b) - 0.03).abs() < 1e-9);
        assert!((apart(&a, &b) - 0.3).abs() < 1e-9);
        assert_eq!(apart(&[0; 4], &[0; 4]), 0.0);
        assert_eq!(apart(&a, &[1]), 1.0);
    }

    #[test]
    fn apart_ties_to_the_colour_seen_first() {
        // 1 and 2 show as often; 1 first, so it is the sky and only the cells off it count.
        let (a, b) = ([1, 1, 2, 2], [2, 1, 2, 1]);
        assert_eq!(apart(&a, &b), 2.0 / 3.0);
    }

    #[test]
    fn test_logo_is_the_fixed_part_less_the_background() {
        let samples: Vec<Sample> = (6..600)
            .step_by(6)
            .map(|f| {
                let mut sig = vec![3; 10];
                sig.extend([4; 10]);
                sig.extend((0..20).map(|k| (f as u32 / 6 + k) % 5 + 5));
                sig.extend([0; 60]);
                sample(f, sig, 0.05)
            })
            .collect();
        assert_eq!(logo(&samples, 20, FPS, None, None), (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn test_a_frame_round_the_screen_isnt_the_logo() {
        let (w, h) = (16usize, 12usize);
        let frame: BTreeSet<usize> = (0..w * h).filter(|n| [0, h - 1].contains(&(n / w)) || [0, w - 1].contains(&(n % w))).collect();
        let logo_cells: BTreeSet<usize> = [4, 5].iter().flat_map(|r| (5..10).map(move |c| r * w + c)).collect();
        let title = |colour: u32| -> Vec<u32> {
            (0..w * h)
                .map(|n| {
                    if frame.contains(&n) {
                        2
                    } else if logo_cells.contains(&n) {
                        colour
                    } else {
                        0
                    }
                })
                .collect()
        };
        let both: Vec<usize> = frame.union(&logo_cells).copied().collect();
        assert_eq!(frame_lines(&both, w, h), frame);
        let held: Vec<Sample> = (6..600).step_by(6).map(|f| sample(f, title(3), 0.05)).collect();
        assert_eq!(logo(&held, 20, FPS, Some(w), None), logo_cells.iter().copied().collect::<Vec<_>>());
        assert_eq!(logo(&held, 20, FPS, None, None), both);
        let cycling: Vec<Sample> = (6..600).step_by(6).map(|f| sample(f, title(3 + (f as u32 / 6) % 4), 0.05)).collect();
        assert_eq!(logo(&cycling, 20, FPS, Some(w), None), Vec::<usize>::new());
        assert_eq!(logo(&cycling, 20, FPS, None, None), frame.iter().copied().collect::<Vec<_>>());
    }

    #[test]
    fn near_takes_the_samples_either_side() {
        let samples: Vec<Sample> = (6..120).step_by(6).map(|f| sample(f, vec![0], 0.0)).collect();
        let got: Vec<u64> = near(&samples, 5, 12).iter().map(|s| s.frame).collect();
        assert_eq!(got, vec![24, 30, 36, 42, 48]);
        assert_eq!(near(&samples, 0, 12).len(), 3);
    }

    #[test]
    fn logo_shares() {
        let title = [1, 2, 3, 4];
        assert!(shows_logo(&[1, 2, 3, 0], &title, &[0, 1, 2, 3]));
        assert!(!shows_logo(&[1, 2, 0, 0], &title, &[0, 1, 2, 3]));
        assert_eq!(logo_share(&[1, 2, 0, 0], &title, &[0, 1, 2, 3]), Some(0.5));
        assert_eq!(logo_share(&[1], &title, &[0]), None);
    }
}

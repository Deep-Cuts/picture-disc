//! The reactive pad policy: play 45 seconds from the title by what the screen does.
//!
//! For pad games (GB, GBC, NES; design section 6):
//!
//! - When the screen has held still for two seconds (a menu, a dialogue, a "press A" page, a
//!   pause), press A, then A, then Start, one every half second, and look again. Still means the
//!   screen went nowhere over one second and two, and stood frozen in at least half the samples
//!   of those two seconds: Thwaite's night sky changes under 3% a second while missiles creep
//!   down it, and calling that still paused the game every few seconds (2026-12-15). A press the
//!   screen answers ends the round early.
//! - While it moves, play: hold Right (Left one block in four, three seconds a block), tap A
//!   every 24 frames and B every 60.
//!
//! Start is never pressed on a timer during play: that paused Nova and Thwaite in the
//! experiment. The computers' keyboard policies are their own (walk.rs for the C64). Fed every
//! sample's grid in frame order by `observe`, like the walker, which returns the presses to make
//! from the next frame on.

use std::collections::VecDeque;
use std::rc::Rc;

use crate::pick::{Observer, Press};
use crate::pixels::{ne_count, Grid};

pub const PLAY_SECONDS: u64 = 45;
/// A screen changing in no more than this share over one second and two is still.
pub const STILL: f64 = 0.03;
/// Frames a tap is held.
pub const TAP: u64 = 6;
pub const A_EVERY: u64 = 24;
pub const B_EVERY: u64 = 60;
/// Seconds of Right (or Left) at a time.
pub const BLOCK: f64 = 3.0;

/// Share of grid cells that differ between two grids of one size, 1.0 when they don't
/// match (walk::differ).
pub fn differ(a: &Grid, b: &Grid) -> f64 {
    let cells = a.width * a.height;
    if cells == 0 || a.height != b.height {
        return 1.0;
    }
    let n: usize =
        if a.width == b.width { ne_count(&a.cells, &b.cells) } else { (0..a.height).map(|y| ne_count(a.row(y), b.row(y))).sum() };
    n as f64 / cells as f64
}

fn same(a: &Grid, b: &Grid) -> bool {
    a.height == b.height && (a.height == 0 || a == b)
}

pub struct Policy {
    fps: i64,
    /// The first frame it may press on.
    start: i64,
    /// Frames between samples.
    every: i64,
    seen: VecDeque<(i64, Rc<Grid>)>,
    /// (frame, the same as the sample before)
    frozen: VecDeque<(i64, bool)>,
    /// The still round's presses still to come.
    round: VecDeque<&'static str>,
    /// The screen before the round's first press.
    before: Option<Rc<Grid>>,
    /// The frame the round's next press is due.
    next: i64,
    /// No new round before this frame.
    quiet: i64,
    /// Still rounds started.
    pub rounds: u64,
    still_buttons: [&'static str; 3],
    confirm_button: &'static str,
    other_button: &'static str,
}

impl Policy {
    pub fn new(fps: u32, start: u64, every: u64, still_buttons: [&'static str; 3], confirm_button: &'static str) -> Policy {
        let start = start as i64;
        let other_button = if confirm_button == "b" { "a" } else { "b" };
        Policy {
            fps: fps as i64,
            start,
            every: every as i64,
            seen: VecDeque::new(),
            frozen: VecDeque::new(),
            round: VecDeque::new(),
            before: None,
            next: start,
            quiet: start,
            rounds: 0,
            still_buttons,
            confirm_button,
            other_button,
        }
    }

    fn ago(&self, f: i64, seconds: f64) -> Option<Rc<Grid>> {
        let want = f - (seconds * self.fps as f64).round_ties_even() as i64;
        let mut best = None;
        for (frame, g) in &self.seen {
            if *frame > want {
                break;
            }
            best = Some(g.clone());
        }
        best
    }

    fn press(at: i64, buttons: &str, hold: i64) -> Press {
        Press::new(at as u64, buttons, hold as u64)
    }
}

impl Observer for Policy {
    fn observe(&mut self, f: u64, grid: &Rc<Grid>, _whole: Option<&Grid>, _text: &mut dyn FnMut() -> String) -> Vec<Press> {
        let f = f as i64;
        let (one, two) = (self.ago(f, 1.0), self.ago(f, 2.0));
        let frozen = self.seen.back().is_some_and(|(_, g)| same(g, grid));
        self.frozen.push_back((f, frozen));
        self.seen.push_back((f, grid.clone()));
        while self.seen.front().is_some_and(|(frame, _)| *frame < f - 3 * self.fps) {
            self.seen.pop_front();
        }
        while self.frozen.front().is_some_and(|(frame, _)| *frame <= f - 2 * self.fps) {
            self.frozen.pop_front();
        }
        let nxt = f + 1;
        if nxt < self.start {
            return Vec::new();
        }
        if !self.round.is_empty() {
            // In a still round: the next press when it's due, unless the last one took.
            if nxt < self.next {
                return Vec::new();
            }
            if differ(grid, self.before.as_ref().expect("a round has a screen before it")) > STILL {
                self.round.clear();
                self.quiet = nxt + 2 * self.fps;
            } else {
                let buttons = self.round.pop_front().expect("not empty");
                self.next = nxt + self.fps / 2;
                if self.round.is_empty() {
                    self.quiet = self.next + 2 * self.fps;
                }
                return vec![Self::press(nxt, buttons, TAP as i64)];
            }
        }
        let still = match (&one, &two) {
            (Some(one), Some(two)) => {
                differ(grid, one) <= STILL
                    && differ(grid, two) <= STILL
                    && 2 * self.frozen.iter().filter(|(_, s)| *s).count() >= self.frozen.len()
            }
            _ => false,
        };
        if still && nxt >= self.quiet {
            self.rounds += 1;
            self.before = Some(grid.clone());
            let [first, second, third] = self.still_buttons;
            self.round = VecDeque::from([second, third]);
            self.next = nxt + self.fps / 2;
            return vec![Self::press(nxt, first, TAP as i64)];
        }
        if nxt < self.next {
            return Vec::new();
        }
        let block = (nxt - self.start) / (BLOCK * self.fps as f64).round_ties_even() as i64;
        let mut presses = vec![Self::press(nxt, if block % 4 == 3 { "left" } else { "right" }, self.every)];
        for g in nxt..nxt + self.every {
            if (g - self.start) % A_EVERY as i64 == 0 {
                presses.push(Self::press(g, self.confirm_button, TAP as i64));
            }
            if (g - self.start) % B_EVERY as i64 == 0 {
                presses.push(Self::press(g, self.other_button, TAP as i64));
            }
        }
        presses
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FPS: u32 = 60;

    fn grid(rows: usize, cols: usize, fill: impl Fn(usize, usize) -> u32) -> Rc<Grid> {
        let cells = (0..rows).flat_map(|y| (0..cols).map(move |x| (y, x))).map(|(y, x)| fill(y, x)).collect();
        Rc::new(Grid { width: cols, height: rows, cells })
    }

    fn drive(policy: &mut Policy, screen_at: impl Fn(u64, &[Press]) -> Rc<Grid>, frames: u64) -> Vec<Press> {
        let mut presses: Vec<Press> = Vec::new();
        for f in (6..=frames).step_by(6) {
            let g = screen_at(f, &presses);
            presses.extend(policy.observe(f, &g, None, &mut String::new));
        }
        presses
    }

    #[test]
    fn test_a_frozen_page_gets_a_then_start() {
        let page = grid(30, 40, |_, _| 1);
        let presses = drive(&mut Policy::new(FPS, 1, 6, ["a", "a", "start"], "a"), |_, _| page.clone(), 4 * FPS as u64);
        let starts: Vec<&Press> = presses.iter().filter(|p| p.buttons == "start").collect();
        assert!(!starts.is_empty());
        assert!(presses.contains(&Press::new(starts[0].frame - FPS as u64 / 2, "a", TAP)));
    }

    #[test]
    fn test_a_frozen_page_with_b_start_uses_b_then_x() {
        let page = grid(30, 40, |_, _| 1);
        let presses = drive(&mut Policy::new(FPS, 1, 6, ["b", "b", "x"], "b"), |_, _| page.clone(), 4 * FPS as u64);
        let resets: Vec<&Press> = presses.iter().filter(|p| p.buttons == "x").collect();
        assert!(!resets.is_empty());
        assert!(!presses.iter().any(|p| p.buttons == "start"));
        assert!(presses.contains(&Press::new(resets[0].frame - FPS as u64 / 2, "b", TAP)));
        assert!(presses.contains(&Press::new(resets[0].frame - FPS as u64, "b", TAP)));
    }

    #[test]
    fn test_a_frozen_page_with_b_confirm_and_start() {
        let page = grid(30, 40, |_, _| 1);
        let presses = drive(&mut Policy::new(FPS, 1, 6, ["b", "b", "start"], "b"), |_, _| page.clone(), 4 * FPS as u64);
        let starts: Vec<&Press> = presses.iter().filter(|p| p.buttons == "start").collect();
        assert!(!starts.is_empty());
        assert!(presses.contains(&Press::new(starts[0].frame - FPS as u64 / 2, "b", TAP)));
        assert!(presses.contains(&Press::new(starts[0].frame - FPS as u64, "b", TAP)));
    }

    #[test]
    fn test_a_page_that_answers_a_gets_no_start() {
        let at = |_f: u64, presses: &[Press]| {
            let pressed_a = presses.iter().any(|p| p.buttons == "a" && p.frame > 2 * FPS as u64);
            grid(30, 40, move |_, _| if pressed_a { 2 } else { 1 })
        };
        let presses = drive(&mut Policy::new(FPS, 1, 6, ["a", "a", "start"], "a"), at, 4 * FPS as u64);
        assert!(!presses.iter().any(|p| p.buttons == "start"));
    }

    #[test]
    fn test_slow_play_is_not_still() {
        let at = |f: u64, _: &[Press]| {
            let (y0, x0) = ((f / 6) as usize % 30, (f / 60) as usize % 40);
            grid(30, 40, move |y, x| u32::from(y == y0 && x == x0))
        };
        let presses = drive(&mut Policy::new(FPS, 1, 6, ["a", "a", "start"], "a"), at, 10 * FPS as u64);
        assert!(!presses.iter().any(|p| p.buttons == "start"));
        assert!(presses.iter().any(|p| p.buttons == "right"));
        assert!(presses.iter().any(|p| p.buttons == "a" && (p.frame - 1) % A_EVERY == 0));
    }

    #[test]
    fn test_active_play_uses_b_confirm_every_a_interval() {
        let at = |f: u64, _: &[Press]| {
            let (y0, x0) = ((f / 6) as usize % 30, (f / 60) as usize % 40);
            grid(30, 40, move |y, x| u32::from(y == y0 && x == x0))
        };
        let presses = drive(&mut Policy::new(FPS, 1, 6, ["b", "b", "start"], "b"), at, 10 * FPS as u64);
        assert!(!presses.iter().any(|p| p.buttons == "start"));
        let b_count = presses.iter().filter(|p| p.buttons == "b").count();
        let a_count = presses.iter().filter(|p| p.buttons == "a").count();
        assert!(b_count > a_count, "expected confirm button b ({b_count}) more often than a ({a_count})");
        assert!(presses.iter().any(|p| p.buttons == "b" && (p.frame - 1) % A_EVERY == 0));
        assert!(presses.iter().any(|p| p.buttons == "a" && (p.frame - 1) % B_EVERY == 0));
    }

    #[test]
    fn grids_differ_by_share() {
        let a = grid(2, 2, |_, _| 0);
        let b = grid(2, 2, |y, x| u32::from(y == 0 && x == 0));
        assert_eq!(differ(&a, &b), 0.25);
        assert_eq!(differ(&a, &grid(3, 2, |_, _| 0)), 1.0);
    }
}

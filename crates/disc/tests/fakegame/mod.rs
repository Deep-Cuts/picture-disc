//! A made-up game for the pickers' tests, on no core.
//!
//! Three scenes, drawn in XRGB8888 at 96x64:
//!
//! - intro: colour bars rolling down, like a crack intro; Space (k:space, or x as VICE maps
//!   it on the pad) leaves it.
//! - title: a fixed logo and a bouncing ball, or without `logo` a pattern that moves all
//!   over; Fire (b) starts the game when `starts`, else nothing ever leaves it. It ignores
//!   the pad.
//! - play: a player Right and Left move, under clouds that drift by themselves.

#![allow(dead_code)]

use std::collections::BTreeSet;

use disc::pick::Machine;
use retro::{CoreError, Frame};

const W: usize = 96;
const H: usize = 64;
const BARS: [u32; 6] = [0xC03030, 0xE0A020, 0x30A050, 0x2060C0, 0xA040C0, 0xF0F0F0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scene {
    Intro,
    Title,
    Play,
}

pub struct Game {
    pub starts: bool,
    pub logo: bool,
    pub scene: Scene,
    t: i64,
    x: i64,
    data: Option<Vec<u8>>,
}

impl Game {
    pub fn new(starts: bool, logo: bool) -> Game {
        Game { starts, logo, scene: Scene::Intro, t: 0, x: 40, data: None }
    }

    fn draw(&self) -> Vec<u32> {
        let t = self.t;
        let mut px = vec![0x101020; W * H];
        let mut fill = |x: usize, y: usize, w: usize, colour: u32| px[y * W + x..y * W + x + w].fill(colour);
        match self.scene {
            Scene::Intro => {
                for y in 0..H {
                    fill(0, y, W, BARS[(y + t as usize / 6) / 16 % BARS.len()]);
                }
            }
            Scene::Title if self.logo => {
                // big letters: stripes the ball never touches
                for y in 8..28 {
                    for x in (8..88).filter(|x| (x / 4 + y / 4) % 2 == 1) {
                        fill(x, y, 1, 0xF0D040);
                    }
                }
                for y in 40..48 {
                    fill(8 + (t as usize / 2) % 72, y, 8, 0xF04040);
                }
            }
            Scene::Title => {
                // a demo-like swirl that moves all over and answers nothing, two wide: every
                // sample of the grid sees it
                for y in (0..H).step_by(2) {
                    for x in ((y + t as usize) % 8..W - 1).step_by(8) {
                        fill(x, y, 2, 0x40C0F0);
                    }
                }
            }
            Scene::Play => {
                for y in 48..H {
                    fill(0, y, W, 0x30A030);
                }
                for k in 0..3i64 {
                    // clouds drifting left on their own
                    let cx = (k * 37 - t.div_euclid(3)).rem_euclid(W as i64) as usize;
                    for y in 8 + 6 * k as usize..12 + 6 * k as usize {
                        fill(cx, y, 14.min(W - cx), 0xF0F0F0);
                    }
                }
                for y in 40..48 {
                    fill(self.x as usize, y, 8, 0xE04040);
                }
            }
        }
        px
    }
}

impl Machine for Game {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        let down = |b: &str| pressed.contains(b);
        for _ in 0..frames {
            self.t += 1;
            match self.scene {
                Scene::Intro if down("k:space") || down("x") => (self.scene, self.t) = (Scene::Title, 0),
                Scene::Title if self.starts && down("b") => (self.scene, self.t) = (Scene::Play, 0),
                Scene::Play => {
                    if down("right") {
                        self.x = (self.x + 1).min(W as i64 - 8);
                    }
                    if down("left") {
                        self.x = (self.x - 1).max(0);
                    }
                }
                _ => {}
            }
        }
        self.data = Some(self.draw().iter().flat_map(|p| p.to_le_bytes()).collect());
        Ok(())
    }

    fn save(&mut self) -> Result<Vec<u8>, CoreError> {
        Ok([self.scene as i64, self.t, self.x].iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
        let v: Vec<i64> = state.as_chunks::<8>().0.iter().map(|b| i64::from_le_bytes(*b)).collect();
        self.scene = [Scene::Intro, Scene::Title, Scene::Play][v[0] as usize];
        (self.t, self.x) = (v[1], v[2]);
        Ok(())
    }

    fn with_frame<R>(&self, f: impl FnOnce(&Frame) -> R) -> Option<R> {
        let data = self.data.as_ref()?;
        Some(f(&Frame { width: W as u32, height: H as u32, pitch: W * 4, format: retro::PIXEL_XRGB8888, aspect: 0.0, data }))
    }

    fn ram(&self) -> Option<&[u8]> {
        None // no memory to read the screen's text from
    }
}

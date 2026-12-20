//! Looking for play behind a menu (pick/search.rs), on a made-up game: what tells play from a
//! menu and from a page any key turns, and the search that gets past one.

use std::collections::BTreeSet;

use disc::pick::{self, Hunt, Machine};
use retro::{CoreError, Frame};

const W: usize = 80;
const H: usize = 72;

const TITLE: i64 = 0;
const MENU: i64 = 1;
const PLAY: i64 = 2;
const CREDITS: i64 = 3;

/// A title Start leaves, a menu whose cursor only Select moves and whose second line A starts
/// play from, and play: a player the pad moves over a still level. Credits are a page every
/// button scrolls.
struct Quest {
    scene: i64,
    t: i64,
    x: i64,
    y: i64,
    line: i64,
    /// Select or A was down the frame before.
    down: i64,
}

impl Quest {
    fn at(scene: i64) -> Quest {
        Quest { scene, t: 0, x: 30, y: 30, line: 0, down: 0 }
    }

    fn shown(&self) -> Vec<u8> {
        let mut px = vec![0xF0F0F0u32; W * H];
        let mut fill = |x: usize, y: usize, w: usize, h: usize, c: u32| (y..y + h).for_each(|y| px[y * W + x..y * W + x + w].fill(c));
        match self.scene {
            TITLE => (0..12).for_each(|k| fill(4 + 6 * k, 8 + 2 * (k % 4), 5, 30, [0xE04040, 0x40A040, 0x4040E0][k % 3])),
            MENU => {
                fill(0, 0, W, H, 0x202060);
                (0..3).for_each(|k| fill(20, 10 + 20 * k, 40, 8, 0xE0E0A0));
                fill(8, 10 + 20 * self.line as usize, 8, 8, 0xF02020);
            }
            PLAY => {
                fill(0, 0, W, 50, 0x60A0F0);
                fill(0, 50, W, 22, 0x208020);
                (0..5).for_each(|k| fill(5 + 15 * k, 10 + 8 * (k % 3), 10, 4, 0xC08040));
                fill(self.x as usize, self.y as usize, 8, 8, 0xE02020);
            }
            _ => (0..H).filter(|y| (*y as i64 + self.y) % 24 < 12).for_each(|y| fill(10, y, 60, 1, 0x202020)),
        }
        px.iter().flat_map(|p| p.to_le_bytes()).collect()
    }
}

impl Machine for Quest {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        let on = |b: &str| i64::from(pressed.contains(b));
        for _ in 0..frames {
            self.t += 1;
            let press = (on("select") + on("a") > 0) && self.down == 0;
            match self.scene {
                TITLE if on("start") > 0 => (self.scene, self.t) = (MENU, 0),
                MENU if press && on("select") > 0 => self.line = (self.line + 1) % 3,
                MENU if press && self.line == 1 => (self.scene, self.t) = (PLAY, 0),
                PLAY => {
                    self.x = (self.x + on("right") - on("left")).clamp(0, W as i64 - 8);
                    self.y = (self.y + on("down") - on("up")).clamp(0, H as i64 - 8);
                }
                CREDITS if !pressed.is_empty() => self.y += 1,
                _ => {}
            }
            self.down = on("select") + on("a");
        }
        Ok(())
    }

    fn save(&mut self) -> Result<Vec<u8>, CoreError> {
        Ok([self.scene, self.t, self.x, self.y, self.line, self.down].iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
        let v: Vec<i64> = state.as_chunks::<8>().0.iter().map(|b| i64::from_le_bytes(*b)).collect();
        (self.scene, self.t, self.x, self.y, self.line, self.down) = (v[0], v[1], v[2], v[3], v[4], v[5]);
        Ok(())
    }

    fn with_frame<R>(&self, f: impl FnOnce(&Frame) -> R) -> Option<R> {
        Some(f(&Frame { width: W as u32, height: H as u32, pitch: W * 4, format: retro::PIXEL_XRGB8888, aspect: 0.0, data: &self.shown() }))
    }

    fn ram(&self) -> Option<&[u8]> {
        None
    }
}

fn session(system: &str, scene: i64) -> pick::Session<Quest> {
    on(disc::systems::get(system).expect("a system"), scene)
}

fn on(system: &'static disc::systems::System, scene: i64) -> pick::Session<Quest> {
    pick::Session::new(Quest::at(scene), 60.0, system, None, retro::Spill::new(std::env::temp_dir()))
}

#[test]
fn test_play_goes_on_answering_and_a_menu_doesnt() {
    let plays = |scene: i64| {
        let mut s = session("gb", scene);
        let state = s.core.save().expect("a state");
        let answer = s.answer(&state, pick::WATCH).expect("an answer");
        assert_eq!(pick::played(&answer.value()), answer.plays(), "said the same from a report's facts");
        answer.plays()
    };
    assert!(plays(PLAY));
    assert!(!plays(MENU) && !plays(TITLE));
    assert!(!plays(CREDITS), "every direction scrolls it just the same");
}

#[test]
fn test_a_search_gets_past_a_menu_and_its_line_runs_again() {
    let (r, lines) = pick::pad(&mut session("gb", TITLE), 20 * 60, &[]).expect("picked");
    let first = r.takes.iter().find(|t| t.kind == "snap").expect("gameplay");
    assert!(first.line.starts_with(pick::SEARCHED), "{}", first.line);
    assert_eq!(first.rank, 1);
    assert!(pick::played(&first.facts["moved"]) && first.facts["plays_on"].as_f64().expect("a share") > 0.9);
    // Its presses run from power-on come to play too, on the same screen.
    let line = lines.iter().find(|l| l.name == first.line).expect("its line");
    let mut again = Quest::at(TITLE);
    for f in 1..=first.frame {
        let held = line.pressed.get(&f).cloned().unwrap_or_default();
        again.run(1, &held).expect("ran");
    }
    assert_eq!(again.scene, PLAY);
    let mut s = session("gb", TITLE);
    s.goto(line, first.frame).expect("gone to");
    assert!(s.core.shown() == again.shown());
}

#[test]
fn test_only_a_system_that_asks_is_searched() {
    let gb = disc::systems::get("gb").expect("a system");
    let mut s = on(Box::leak(Box::new(disc::systems::System { search: false, ..*gb })), TITLE);
    let (r, lines) = pick::pad(&mut s, 20 * 60, &[]).expect("picked");
    assert!(r.takes.iter().all(|t| t.kind == "title"));
    assert!(lines.iter().all(|l| !l.name.starts_with(pick::SEARCHED)));
}

#[test]
fn test_a_search_stops() {
    // Nothing leaves the credits: the search runs out of frames and finds nothing.
    let mut s = session("gb", CREDITS);
    let mut line = pick::Line::new("boot");
    s.extend(&mut line, 600, None, None).expect("ran");
    let from = *line.states.keys().last().expect("a state");
    let mut hunt = Hunt::new(from);
    hunt.until = 5000;
    assert!(s.hunt(&line, &mut hunt, false).expect("searched").is_none());
}

#[test]
fn test_a_search_is_decided_again_from_its_fixture() {
    let mut s = session("gb", TITLE);
    let (r, lines) = pick::pad(&mut s, 20 * 60, &[]).expect("picked");
    let data = pick::fixture(&mut s, &lines, &r, "play", &[], true, None);
    let again = pick::replay(&data, &[]).expect("the fixture answers everything asked");
    assert!(again.takes.iter().any(|t| t.line.starts_with(pick::SEARCHED)));
    assert_eq!(pick::summary(&again), pick::summary(&r));
}

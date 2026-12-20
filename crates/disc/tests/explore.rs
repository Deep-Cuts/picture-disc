//! Looking past a walk (pick/explore.rs), on a made-up C64 game: play behind a menu the walk
//! can't open, a menu that isn't play, a board, and a search decided again from its fixture.

use std::collections::BTreeSet;

use disc::pick::{self, Machine, Press};
use retro::{CoreError, Frame};

const W: usize = 384;
const H: usize = 272;

const TITLE: i64 = 0;
const MENU: i64 = 1;
const PLAY: i64 = 2;

/// What F3 on the menu opens.
#[derive(Clone, Copy, PartialEq)]
enum Opens {
    /// A player that port 2's joystick moves as long as it is held.
    Play,
    /// A table whose cursor goes one square for each push.
    Board,
    Nothing,
}

/// A title that space leaves, and a menu whose cursor goes up and down before a moving picture.
struct Game {
    opens: Opens,
    scene: i64,
    t: i64,
    x: i64,
    y: i64,
    line: i64,
    /// A direction was held the frame before.
    down: i64,
}

impl Game {
    fn new(opens: Opens) -> Game {
        Game { opens, scene: TITLE, t: 0, x: 100, y: 100, line: 0, down: 0 }
    }

    fn shown(&self) -> Vec<u8> {
        let mut px = vec![0x101010u32; W * H];
        let mut fill = |x: i64, y: i64, w: usize, h: usize, c: u32| {
            let (x, y) = (x as usize, y as usize);
            (y..(y + h).min(H)).for_each(|y| px[y * W + x..y * W + (x + w).min(W)].fill(c));
        };
        match self.scene {
            TITLE => (0..12).for_each(|k| fill(40 + 25 * k, 60 + 12 * (k % 4), 20, 90, [0xE04040, 0x40A040, 0x4040E0][k as usize % 3])),
            MENU => {
                fill(0, 0, W, H, 0x202060);
                (0..3).for_each(|k| fill(120, 60 + 50 * k, 150, 24, 0xE0E0A0));
                fill(70, 60 + 50 * self.line, 24, 24, 0xF02020);
                fill(40 + self.t % 300, 230, 20, 20, 0x30C0C0);
            }
            _ => {
                fill(0, 0, W, 180, 0x60A0F0);
                fill(0, 180, W, 92, 0x208020);
                (0..5).for_each(|k| fill(40 + 60 * k, 40 + 25 * (k % 3), 36, 12, 0xC08040));
                fill(self.x, self.y, 24, 24, 0xE02020);
            }
        }
        px.iter().flat_map(|p| p.to_le_bytes()).collect()
    }
}

impl Machine for Game {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        let on = |b: &str| i64::from(pressed.contains(b));
        let (across, down) = (on("right") - on("left"), on("down") - on("up"));
        for _ in 0..frames {
            self.t += 1;
            let push = (across != 0 || down != 0) && self.down == 0;
            match self.scene {
                TITLE if on("k:space") > 0 => (self.scene, self.t) = (MENU, 0),
                MENU if on("k:f3") > 0 && self.opens != Opens::Nothing => (self.scene, self.t) = (PLAY, 0),
                MENU if push => self.line = (self.line + down).rem_euclid(3),
                PLAY if self.opens == Opens::Play => (self.x, self.y) = (self.x + 2 * across, self.y + down),
                PLAY if push => (self.x, self.y) = (self.x + 24 * across, self.y + 24 * down),
                _ => {}
            }
            (self.x, self.y) = (self.x.clamp(0, W as i64 - 24), self.y.clamp(0, H as i64 - 24));
            self.down = i64::from(across != 0 || down != 0);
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

struct Ran {
    session: pick::Session<Game>,
    result: pick::Picked,
    lines: Vec<pick::Line>,
    width: Option<usize>,
}

/// A walk that pressed space and fire, and so got to the menu and no further.
fn walked(opens: Opens) -> Ran {
    let system = disc::systems::get("c64").expect("a system");
    let mut session = pick::Session::new(Game::new(opens), 50.0, system, None, retro::Spill::new(std::env::temp_dir()));
    let presses = [Press::new(300, "k:space", 6), Press::new(500, "b", 25)];
    let mut line = pick::Line::new("walk");
    presses.iter().for_each(|p| line.press(p.frame, &p.buttons, p.hold));
    let (result, lines, width) = pick::walked(&mut session, line, 800, None, &presses, false, &[], None).expect("walked");
    Ran { session, result, lines, width }
}

fn snaps(r: &pick::Picked) -> Vec<&pick::Take> {
    r.takes.iter().filter(|t| t.kind == "snap").collect()
}

#[test]
fn test_play_behind_a_menu_the_walk_didnt_open_is_found() {
    let ran = walked(Opens::Play);
    let first = *snaps(&ran.result).first().expect("gameplay");
    assert!(first.line.starts_with(pick::SEARCHED), "{}", first.line);
    assert_eq!(first.rank, 1);
    assert!(pick::played(&first.facts["moved"]) && first.facts["plays_on"].as_f64().expect("a share") > 0.5);
    assert!(!first.facts.contains_key("board"));
    // Its presses run from power-on come to play too, on the same screen.
    let line = ran.lines.iter().find(|l| l.name == first.line).expect("its line");
    let mut again = Game::new(Opens::Play);
    for f in 1..=first.frame {
        again.run(1, &line.pressed.get(&f).cloned().unwrap_or_default()).expect("ran");
    }
    assert_eq!(again.scene, PLAY);
    let mut s = ran.session;
    s.goto(line, first.frame).expect("gone to");
    assert!(s.core.shown() == again.shown());
    // The walk's own title stays first, the screen no press left, and the page before it is offered too.
    let titles: Vec<_> = ran.result.takes.iter().filter(|t| t.kind == "title").collect();
    assert!(titles.iter().all(|t| t.line == "walk"));
    assert!(titles[0].frame > 306 && titles.iter().any(|t| t.frame <= 306));
}

#[test]
fn test_a_menu_is_not_play() {
    // The cursor only goes up and down, whatever moves behind it.
    let ran = walked(Opens::Nothing);
    assert!(snaps(&ran.result).iter().all(|t| !t.line.starts_with(pick::SEARCHED)));
}

#[test]
fn test_a_board_is_taken_where_nothing_plays() {
    let ran = walked(Opens::Board);
    let found: Vec<_> = snaps(&ran.result).into_iter().filter(|t| t.line.starts_with(pick::SEARCHED)).collect();
    assert!(!found.is_empty() && found.iter().all(|t| t.facts["board"] == true));
}

#[test]
fn test_a_search_past_a_walk_is_decided_again_from_its_fixture() {
    let Ran { mut session, result, lines, width } = walked(Opens::Play);
    let presses = [Press::new(300, "k:space", 6), Press::new(500, "b", 25)];
    let data = pick::fixture(&mut session, &lines, &result, "walk", &presses, false, width);
    let again = pick::replay(&data, &[]).expect("the fixture answers everything asked");
    assert!(again.takes.iter().any(|t| t.line.starts_with(pick::SEARCHED)));
    assert_eq!(pick::summary(&again), pick::summary(&result));
}

/// A Spectrum game in the manner of BASIC: a title that a key leaves, a question that takes a line,
/// and a player that goes a step every eight frames on one key at a time.
struct Basic {
    plays: bool,
    scene: i64,
    t: i64,
    x: i64,
    y: i64,
    /// Digits typed, and whether a key was down the frame before.
    typed: i64,
    down: i64,
}

const ZW: usize = 320;
const ZH: usize = 240;

impl Basic {
    fn new(plays: bool) -> Basic {
        Basic { plays, scene: TITLE, t: 0, x: 15, y: 10, typed: 0, down: 0 }
    }

    fn shown(&self) -> Vec<u8> {
        let mut px = vec![0xC0C0C0u32; ZW * ZH];
        // A cell of the 32 by 24 inside the border.
        let mut cell = |x: i64, y: i64, c: u32| {
            let (x, y) = (32 + 8 * x as usize, 24 + 8 * y as usize);
            (y..y + 8).for_each(|y| px[y * ZW + x..y * ZW + x + 8].fill(c));
        };
        match self.scene {
            TITLE => (0..96).for_each(|k| cell(4 + k % 24, 4 + k / 24 * 3, [0xC00000, 0x00C000, 0x0000C0][(k / 2) as usize % 3])),
            MENU => {
                (0..40).for_each(|k| cell(6 + k % 20, 8 + k / 20, 0x0000C0));
                // Each digit typed shows beside the one before.
                (0..self.typed.min(20)).for_each(|k| cell(6 + k, 20, 0x000000));
            }
            _ => {
                (0..32).for_each(|k| cell(k, 23, 0x00C000));
                (0..6).for_each(|k| cell(3 + 5 * k, 3 + k % 3, 0xC000C0));
                cell(self.x, self.y, 0xC00000);
            }
        }
        px.iter().flat_map(|p| p.to_le_bytes()).collect()
    }
}

impl Machine for Basic {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        // INKEY$ is empty while two keys are down; the pad holds two of its own (System.wiring).
        let key = if pressed.len() == 1 { pressed.iter().next().and_then(|b| b.strip_prefix("k:")) } else { None };
        for _ in 0..frames {
            self.t += 1;
            let push = key.is_some() && self.down == 0;
            match (self.scene, key) {
                (TITLE, Some("space")) => (self.scene, self.t) = (MENU, 0),
                (MENU, Some("return")) if push && self.typed == 1 && self.plays => (self.scene, self.t) = (PLAY, 0),
                (MENU, Some("return")) if push => self.typed = 0,
                (MENU, Some(k)) if push && k.len() == 1 => self.typed += 1,
                (PLAY, Some(k)) if self.t % 8 == 0 => {
                    let (dx, dy) =
                        [("p", 1, 0), ("o", -1, 0), ("a", 0, 1), ("q", 0, -1)].iter().find(|w| w.0 == k).map_or((0, 0), |w| (w.1, w.2));
                    (self.x, self.y) = ((self.x + dx).clamp(0, 31), (self.y + dy).clamp(0, 22));
                }
                _ => {}
            }
            self.down = i64::from(key.is_some());
        }
        Ok(())
    }

    fn save(&mut self) -> Result<Vec<u8>, CoreError> {
        Ok([self.scene, self.t, self.x, self.y, self.typed, self.down].iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
        let v: Vec<i64> = state.as_chunks::<8>().0.iter().map(|b| i64::from_le_bytes(*b)).collect();
        (self.scene, self.t, self.x, self.y, self.typed, self.down) = (v[0], v[1], v[2], v[3], v[4], v[5]);
        Ok(())
    }

    fn with_frame<R>(&self, f: impl FnOnce(&Frame) -> R) -> Option<R> {
        Some(f(&Frame {
            width: ZW as u32,
            height: ZH as u32,
            pitch: ZW * 4,
            format: retro::PIXEL_XRGB8888,
            aspect: 0.0,
            data: &self.shown(),
        }))
    }

    fn ram(&self) -> Option<&[u8]> {
        None
    }
}

/// The takes of a walk on the Spectrum that typed a question full and got no further.
fn basic(plays: bool) -> pick::Picked {
    let system = disc::systems::get("zx").expect("a system");
    let mut session = pick::Session::new(Basic::new(plays), 50.0, system, None, retro::Spill::new(std::env::temp_dir()));
    let presses = [Press::new(300, "k:space", 6), Press::new(500, "k:1", 6), Press::new(520, "k:0", 6), Press::new(540, "k:n", 6)];
    let mut line = pick::Line::new("walk");
    presses.iter().for_each(|p| line.press(p.frame, &p.buttons, p.hold));
    pick::walked(&mut session, line, 800, None, &presses, false, &[], None).expect("walked").0
}

#[test]
fn test_a_spectrum_question_is_answered_and_play_a_step_at_a_time_found() {
    let picked = basic(true);
    let first = *snaps(&picked).first().expect("gameplay");
    assert!(first.line.starts_with(pick::SEARCHED), "{}", first.line);
    let moved = &first.facts["moved"];
    assert!(pick::played(moved) && moved["slow"] == true, "{moved}");
    // The pad's wiring holds two keys at once, which BASIC reads as none: a hand of single keys plays.
    assert!(moved["hand"].as_u64().is_some_and(|h| h > 0), "{moved}");
    assert!(picked.takes.iter().any(|t| t.kind == "title" && t.line == "walk" && t.frame < 306));
}

#[test]
fn test_typing_at_a_spectrums_question_is_not_play() {
    // Any key at all adds a letter to one row, and that moves like a player does.
    let picked = basic(false);
    assert!(!snaps(&picked).iter().any(|t| t.line.starts_with(pick::SEARCHED) && !t.facts.contains_key("board")));
}

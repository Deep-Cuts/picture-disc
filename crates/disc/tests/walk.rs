//! The walker, fed made-up screens; no core is loaded.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use disc::library::Dump;
use disc::pick::Press;
use disc::pixels::Grid;
use disc::walk::{self, Walk, Walker};
use serde_json::{json, Value};

const FPS: f64 = 50.0;
const W: usize = 40;
const H: usize = 30;
const TITLE: u32 = 2;
const GAME: u32 = 3;

/// A grid all `v`, or with rows band.0..=band.1 set to `w`.
fn screen(v: u32, band: Option<(usize, usize)>, w: u32) -> Grid {
    let mut cells = Vec::with_capacity(W * H);
    for y in 0..H {
        let c = if band.is_some_and(|(a, b)| a <= y && y <= b) { w } else { v };
        cells.extend(std::iter::repeat_n(c, W));
    }
    Grid { width: W, height: H, cells }
}

/// A screen of colour v with a band of something drawn on it (a flat screen is a load).
fn shown(v: u32) -> Grid {
    screen(v, Some((10, 14)), 9)
}

/// The C64's READY screen: blue in a light blue border, a line of text.
fn ready() -> Grid {
    let c64 = walk::walk_of("c64").unwrap();
    let (blue, light) = (c64.machine[0], c64.machine[1]);
    let mut g = screen(light, None, 0);
    for y in 4..H - 4 {
        for x in 4..W - 4 {
            g.cells[y * W + x] = blue;
        }
    }
    for x in 5..15 {
        g.cells[6 * W + x] = light;
    }
    g
}

fn c64() -> Walk {
    walk::walk_of("c64").unwrap()
}

fn walker() -> Walker {
    Walker::new(&c64(), FPS, false, &[], &[])
}

/// A walker that reads the screen's text (what `drive` is told the screen says).
fn reading(disks: &[&str]) -> Walker {
    let disks: Vec<String> = disks.iter().map(|s| s.to_string()).collect();
    Walker::new(&c64(), FPS, true, &[], &disks)
}

/// Feed a sample every 6th frame up to `frames`. `screen_at(f, presses)` gives the screen
/// at frame f, given the presses so far. Returns every press made.
fn drive(w: &mut Walker, frames: u64, screen_at: &mut dyn FnMut(u64, &[Press]) -> Grid, said: Option<&dyn Fn() -> String>) -> Vec<Press> {
    let mut presses = Vec::new();
    for f in (6..=frames).step_by(6) {
        let g = Rc::new(screen_at(f, &presses));
        let mut text = || said.map_or(String::new(), |s| s());
        presses.extend(w.step(f, &g, None, &mut text));
    }
    presses
}

fn secs(s: f64) -> u64 {
    (s * FPS) as u64
}

fn buttons(w: &Walker) -> Vec<String> {
    w.inputs.iter().map(|p| p.buttons.clone()).collect()
}

fn log(w: &Walker, i: usize, key: &str) -> Value {
    w.log[i].get(key).cloned().unwrap_or(Value::Null)
}

#[test]
fn test_no_press_while_the_machine_loads() {
    let mut w = walker();
    assert!(drive(&mut w, secs(walk::LATEST) - 6, &mut |_, _| ready(), None).is_empty());
}

#[test]
fn test_a_cartridge_starts_at_once() {
    let mut w = walker();
    let p = drive(&mut w, secs(6.0), &mut |_, _| shown(TITLE), None);
    assert_eq!(p[0].buttons, "k:space");
    assert!(p[0].frame < secs(6.0));
}

#[test]
fn test_waits_out_the_blank_screen_of_a_reset() {
    let mut w = walker();
    let p = drive(
        &mut w,
        secs(15.0),
        &mut |f, _| {
            if f < secs(2.0) {
                screen(0, None, 0)
            } else if f < secs(8.0) {
                ready()
            } else {
                shown(TITLE)
            }
        },
        None,
    );
    assert!(p[0].frame >= secs(10.0));
    assert!(w.ran);
}

#[test]
fn test_a_menu_in_the_machines_blue_is_the_game() {
    let blue = c64().machine[0];
    let mut w = walker();
    let p = drive(&mut w, secs(10.0), &mut |_, _| screen(blue, Some((10, 12)), 7), None);
    assert!(!p.is_empty());
    assert!(w.ran);
}

#[test]
fn test_presses_anyway_after_latest() {
    let mut w = walker();
    let p = drive(&mut w, secs(walk::LATEST + 3.0), &mut |_, _| ready(), None);
    assert!(!p.is_empty());
    assert!(p[0].frame >= secs(walk::LATEST));
    assert!(!w.ran);
}

fn ready_then(title: u32) -> impl FnMut(u64, &[Press]) -> Grid {
    move |f, _| if f < secs(5.0) { ready() } else { shown(title) }
}

#[test]
fn test_space_first_on_a_still_title() {
    let mut w = walker();
    let p = drive(&mut w, secs(15.0), &mut ready_then(TITLE), None);
    assert_eq!((p[0].buttons.as_str(), p[0].hold), ("k:space", 6));
    assert!(p[0].frame >= secs(7.0));
    assert_eq!(log(&w, 0, "why"), "still");
}

#[test]
fn test_moves_on_when_a_press_does_nothing() {
    let mut w = walker();
    drive(&mut w, secs(30.0), &mut ready_then(TITLE), None);
    assert_eq!(buttons(&w)[..4], ["k:space", "b", "k:return", "k:f1"]);
    assert!(w.log[..w.log.len() - 1].iter().all(|e| e["took"] == false));
}

#[test]
fn test_starts_over_after_a_press_takes() {
    let mut w = walker();
    drive(
        &mut w,
        secs(20.0),
        &mut |f, presses| {
            if f < secs(5.0) {
                return ready();
            }
            match presses.iter().find(|p| p.buttons == "b") {
                Some(fired) if f > fired.frame + 30 => shown(GAME),
                _ => shown(TITLE),
            }
        },
        None,
    );
    assert_eq!(buttons(&w)[..3], ["k:space", "b", "k:space"]);
    assert_eq!(log(&w, 1, "took"), true);
}

#[test]
fn test_patience_on_a_screen_that_never_settles() {
    let mut w = walker();
    drive(&mut w, secs(40.0), &mut |f, _| if f < secs(5.0) { ready() } else { screen(TITLE, Some((25, 28)), f as u32) }, None);
    assert!(w.inputs.len() >= 4);
    assert_eq!(log(&w, 0, "why"), "patience");
}

#[test]
fn test_most_presses() {
    let mut w = walker();
    drive(&mut w, secs(600.0), &mut ready_then(TITLE), None);
    assert_eq!(w.log.len(), walk::MOST);
}

#[test]
fn test_a_typed_answer_is_one_press() {
    let mut w = reading(&[]);
    drive(&mut w, secs(600.0), &mut |_, _| shown(TITLE), Some(&|| "ENTER YOUR NAME".to_string()));
    assert_eq!(w.log.len(), walk::MOST); // Lemonade ran out of keys, not presses (2026-12-15)
    assert!(w.inputs.len() > walk::MOST);
}

#[test]
fn test_presses_read_as_a_script() {
    let mut w = walker();
    drive(&mut w, secs(30.0), &mut ready_then(TITLE), None);
    let inputs: Vec<Value> = w.inputs.iter().map(Press::to_value).collect();
    let script = disc::run::read_script(&json!({"options": {}, "inputs": inputs})).unwrap();
    let back: Vec<Value> = script.inputs.iter().map(|(f, b, h)| json!([f, b, h])).collect();
    assert_eq!(back, inputs);
}

#[test]
fn test_waits_out_a_flat_screen() {
    let flat = |f: u64, _: &[Press]| if f < secs(5.0) { ready() } else { screen(TITLE, None, 0) };
    let mut w = walker();
    assert!(drive(&mut w, secs(40.0), &mut { flat }, None).is_empty()); // a blank screen after the load: more loading
    assert!(w.stuck()); // and a walk that ends on it never got going
    assert!(!drive(&mut walker(), secs(80.0), &mut { flat }, None).is_empty()); // but not for ever
}

#[test]
fn test_a_picture_that_never_changes_is_stuck() {
    let mut w = walker();
    drive(&mut w, secs(70.0), &mut ready_then(TITLE), None);
    assert!(w.frozen);
    assert!(w.stuck());
}

#[test]
fn test_running_out_of_presses_isnt_stuck() {
    let mut w = walker();
    drive(&mut w, secs(600.0), &mut |_, p| shown(2 + (p.len() % 5) as u32), None); // every press takes
    assert_eq!(w.log.len(), walk::MOST);
    assert!(!w.frozen);
}

#[test]
fn test_not_stuck_on_a_drawn_screen() {
    let mut w = walker();
    drive(&mut w, secs(70.0), &mut |f, _| if f < secs(5.0) { ready() } else { screen(TITLE, Some((10, 14)), (f / 50 % 3) as u32) }, None);
    assert!(!w.stuck());
}

#[test]
fn test_what_the_screen_asks_comes_first() {
    let mut w = reading(&[]);
    drive(&mut w, secs(15.0), &mut |_, _| shown(TITLE), Some(&|| "PRESS S TO START".to_string()));
    assert_eq!(w.inputs[0].buttons, "k:s");
    assert_eq!(log(&w, 0, "why"), "prompt");
    assert_eq!(log(&w, 0, "text"), "PRESS S TO START");
    assert_eq!(w.inputs[1].buttons, "k:space"); // S did nothing: on to the list
}

#[test]
fn test_a_typed_answer_is_its_keys_then_return() {
    let mut w = reading(&[]);
    drive(&mut w, secs(10.0), &mut |_, _| shown(TITLE), Some(&|| "SKILL LEVEL (1-5)".to_string()));
    let (a, b) = (&w.inputs[0], &w.inputs[1]);
    assert_eq!((a.buttons.as_str(), b.buttons.as_str()), ("k:1", "k:return"));
    assert_eq!(b.frame, a.frame + a.hold + walk::GAP);
    assert_eq!(log(&w, 0, "buttons"), "k:1,k:return");
}

#[test]
fn test_a_reworded_text_screen_took() {
    let calls = RefCell::new(0);
    let text = || {
        *calls.borrow_mut() += 1;
        if *calls.borrow() == 1 { "DO YOU WANT HINTS (Y/N)" } else { "THE STREETS OF LONDON\nBY ALLEN WEBB AND GRANT PRIVETT" }.to_string()
    };
    let mut w = reading(&[]);
    drive(&mut w, secs(12.0), &mut |_, _| shown(TITLE), Some(&text)); // the picture hardly changes
    assert_eq!(log(&w, 0, "buttons"), "k:n,k:return");
    assert_eq!(log(&w, 0, "took"), true);
    assert_eq!(log(&w, 0, "reworded"), true);
}

#[test]
fn test_the_machines_own_text_is_stuck() {
    let mut w = reading(&[]);
    drive(&mut w, secs(10.0), &mut |_, _| shown(TITLE), Some(&|| "READY.\nLOAD\n?LOAD  ERROR".to_string()));
    assert!(w.stuck());
    assert_eq!(log(&w, 0, "why"), "still"); // no prompt read into BASIC's screen
}

#[test]
fn test_a_disk_asked_for_is_swapped_in_then_the_screen_answered() {
    let said = Rc::new(RefCell::new("PLEASE INSERT SIDE 1".to_string()));
    let mut w = reading(&["3", "1"]);
    let s2 = said.clone();
    let mut at = move |_: u64, presses: &[Press]| {
        if presses.iter().any(|p| p.buttons == "d:2") && presses.iter().any(|p| p.buttons == "k:space") {
            s2.borrow_mut().clear();
            return shown(GAME);
        }
        shown(TITLE)
    };
    let s3 = said.clone();
    drive(&mut w, secs(20.0), &mut at, Some(&move || s3.borrow().clone()));
    let pressed: Vec<&str> = w.log.iter().map(|p| p["buttons"].as_str().unwrap()).collect();
    assert_eq!(pressed[..2], ["d:2", "k:space"]);
    assert_eq!((log(&w, 0, "why"), log(&w, 0, "took")), (json!("prompt"), json!(false)));
    assert_eq!(log(&w, 1, "took"), true);
    assert_eq!(w.inserted, 2);
    assert!(!pressed.contains(&"d:1")); // side 1 stays in
}

#[test]
fn test_one_disk_is_never_swapped() {
    let mut w = reading(&[]);
    drive(&mut w, secs(20.0), &mut |_, _| shown(TITLE), Some(&|| "PLEASE INSERT SIDE 1".to_string()));
    assert!(!w.inputs.iter().any(|p| p.buttons.starts_with("d:")));
}

// -- prompts ----------------------------------------------------------------------------------

#[test]
fn test_a_spectrum_menu_is_read() {
    let menu = "1. KEYBOARD\n2. KEMPSTON JOYSTICK\n3. SINCLAIR\n0. START GAME";
    let keys: Vec<String> = walk::spectrum(menu, Vec::new(), None).into_iter().map(|(k, _)| k).collect();
    assert_eq!(keys, ["k:0", "k:2", "k:1"]);
    assert_eq!(walk::spectrum("PRESS ENTER", Vec::new(), None), [mv("k:return", 6)]);
    assert!(walk::spectrum("SCORE 100 LIVES 3", Vec::new(), None).is_empty());
}

fn prompts(text: &str) -> Vec<(String, u64)> {
    walk::prompts(text, &walk::KEYED, false, false, &[], 1)
}

fn mv(b: &str, h: u64) -> (String, u64) {
    (b.to_string(), h)
}

fn sides(s: &[&str]) -> Vec<String> {
    s.iter().map(|x| x.to_string()).collect()
}

#[test]
fn test_keys_named() {
    assert_eq!(prompts("PRESS S TO START GAME!")[0], mv("k:s", 6));
    assert_eq!(prompts("PRESS F7 TO START")[0], mv("k:f7", 6));
    assert_eq!(prompts("9:START PLAY\n0:ENGLISH")[0], mv("k:9", 6));
    assert!(prompts("PRESS A KEY").is_empty());
}

#[test]
fn test_a_key_isnt_read_across_lines() {
    assert!(!prompts("4......SEMI-DECENT TYPE\n5......RATHER HEROIC").contains(&mv("k:5", 6)));
}

#[test]
fn test_a_question_on_the_first_line() {
    // Python's t[start:end] with the rfinds past the question (Streets of London, 2026-12-17)
    assert_eq!(prompts("DO YOU WANT HINTS (Y/N)\nTHE STREETS OF LONDON")[0], mv("k:n,k:return", 6));
    assert_eq!(prompts("INSERT DISK? (Y/N)\n\nTHE DRIVE")[0], mv("k:n,k:return", 6));
}

#[test]
fn test_options_listed_by_function_key_are_left_alone() {
    assert_eq!(prompts("F1 - UNLIMITED LIVES: N\nPRESS SPACE"), [mv("k:space", 6)]);
}

#[test]
fn test_yes_or_no() {
    assert_eq!(prompts("UNLIMITED LIVES (Y/N)?")[0], mv("k:n,k:return", 6));
    assert_eq!(prompts("LOADING FROM A\nCOMMODORE 1541 DISK DRIVE?\n(PRESS Y OR N)")[0], mv("k:y,k:return", 6));
}

#[test]
fn test_fire_on_the_port_named() {
    assert_eq!(prompts("PRESS FIRE")[..2], [mv("b", 25), mv("2:b", 25)]);
    assert_eq!(prompts("JOYSTICK PORT 1\nPRESS FIRE")[..2], [mv("2:b", 25), mv("b", 25)]);
}

#[test]
fn test_a_menu_key_in_brackets() {
    assert_eq!(prompts("(B)RIEFING,\n(I)NSTRUCTIONS OR\n(G)AME\n(K)EYBOARD OR (J)OYSTICK")[..2], [mv("k:j", 6), mv("k:g", 6)]);
}

#[test]
fn test_trigger_is_fire() {
    assert_eq!(prompts("GPORT 1H\n** PRESS TRIGGER TO BEGIN **")[0], mv("2:b", 25));
}

#[test]
fn test_a_number() {
    assert!(prompts("HOW MANY GLASSES OF LEMONADE DO YOU WISH TO MAKE?").contains(&mv("k:1,k:0,k:return", 6)));
}

#[test]
fn test_a_name() {
    assert!(prompts("ENTER YOUR NAME :").contains(&mv("k:a,k:a,k:a,k:return", 6)));
}

#[test]
fn test_a_menu_down_to_its_start() {
    let moves = prompts("BAD DUDES\n------\nLIVES : OFF\nTIME : OFF\nSTART GAME\n-----\nUSE CRSR UP/DOWN");
    assert_eq!(moves, [mv("k:return", 6), mv("k:down,k:return", 6), mv("k:down,k:return", 6)]);
    assert_eq!(prompts("TITLE\n\nSTART GAME\nSELECT JOYSTICK"), [mv("b", 25)]);
}

#[test]
fn test_a_click() {
    assert!(!prompts("CLICK TO START").contains(&mv("m:click", 6)));
    assert!(walk::prompts("CLICK TO START", &walk::KEYED, false, true, &[], 1).contains(&mv("m:click", 6)));
}

#[test]
fn test_another_disk() {
    let two = sides(&["1", "2"]);
    assert_eq!(walk::prompts("INSERT SIDE 2 AND PRESS FIRE", &walk::KEYED, false, false, &two, 1)[..2], [mv("d:2", 6), mv("b", 25)]);
    assert_eq!(walk::disk_asked("PLEASE INSERT\nDISK B", &two, 1), Some(2));
    assert_eq!(walk::disk_asked("PLEASE TURN THE DISK OVER", &two, 1), Some(2));
    assert_eq!(walk::disk_asked("FLIP DISK", &two, 2), Some(1));
    let street_rod = "[&&&&&&\\\n_ CHANGE DISK SIDE AND %\n_PRESS THE FIRE BUTTON.%\n]++++++^";
    assert_eq!(walk::prompts(street_rod, &walk::KEYED, false, false, &two, 1)[..2], [mv("d:2", 6), mv("b", 25)]);
    assert_eq!(walk::disk_asked("USE SIDE TWO", &two, 1), Some(2));
    // California Games' boot side is side 3, and asks for side 1: the image that says it is
    assert_eq!(walk::disk_asked("PLEASE INSERT SIDE 1", &sides(&["3", "1", "2"]), 1), Some(2));
    assert_eq!(walk::disk_asked("PLEASE INSERT SIDE 2", &sides(&["", ""]), 1), Some(2));
    // by place, when none says
}

#[test]
fn test_no_disk_asked() {
    assert_eq!(prompts("INSERT SIDE 2 AND PRESS FIRE")[0], mv("b", 25)); // one disk only
    let two = sides(&["1", "2"]);
    assert_eq!(walk::disk_asked("INSERT SIDE 2", &two, 2), None); // it is in
    assert_eq!(walk::disk_asked("INSERT SIDE 3", &two, 1), None); // not in the set
    assert_eq!(walk::disk_asked("PLEASE INSERT SIDE 1", &sides(&["3", ""]), 1), None); // nor here
    for text in [
        "F1/NEXT DISK  F7/DISK TURBO ON OFF",
        "INSERT A DISK AND PRESS RETURN",
        "THIS GAME NEEDS A DISK DRIVE",
        "DARKSIDE",
        "INSERT COIN",
        "PRESS FIRE TO PLAY",
    ] {
        assert_eq!(walk::disk_asked(text, &two, 1), None, "{text}");
    }
}

#[test]
fn test_reworded() {
    assert!(!walk::reworded("ENTER YOUR NAME :", "ENTER YOUR NAME :AAA"));
    assert!(walk::reworded("DO YOU WANT HINTS (Y/N)", "THE STREETS OF LONDON BY ALLEN WEBB"));
}

// -- reading the screen -----------------------------------------------------------------------

/// The picture of these cells in VICE's 384x272 frame, moved `right` pixels; with `gaps`,
/// each letter's first and last columns left blank, as the C64's own letters leave them.
fn draw(cells: &[u8], right: usize, gaps: bool) -> Vec<u32> {
    let mut rgb = vec![0u32; 384 * 272];
    for (i, &ch) in cells.iter().enumerate() {
        if matches!(ch & 0x7F, 32 | 96) {
            continue;
        }
        let (r, c) = (i / 40, i % 40);
        for y in 0..8 {
            for x in if gaps { 1..7 } else { 0..8 } {
                if (x * 7 + y * 3 + ch as usize) % 5 < 2 {
                    rgb[(35 + r * 8 + y) * 384 + 32 + right + c * 8 + x] = 1;
                }
            }
        }
    }
    rgb
}

fn codes(text: &str) -> Vec<u8> {
    let mut rows: Vec<String> = text.split('\n').map(|l| format!("{l:<40}").chars().take(40).collect()).collect();
    while rows.len() < 25 {
        rows.push(" ".repeat(40));
    }
    rows.concat().bytes().map(|ch| if ch.is_ascii_uppercase() { ch - 64 } else { ch }).collect()
}

fn text(ram: &[u8], rgb: &[u32]) -> String {
    walk::c64_text(Some(ram), 384, 272, rgb)
}

#[test]
fn test_reads_the_screen_wherever_it_sits() {
    let screen = codes("PRESS S TO START GAME\n\nDEFEND YOUR LUNAR MODULE");
    let mut ram = vec![0u8; 65536];
    ram[0x400..0x400 + 1000].copy_from_slice(&codes("READY.\nLOAD")); // a stale BASIC screen
    ram[0x4400..0x4400 + 1000].copy_from_slice(&screen);
    assert_eq!(text(&ram, &draw(&screen, 0, false)).split('\n').next(), Some("PRESS S TO START GAME"));
}

#[test]
fn test_a_few_words_moved_right() {
    let screen = codes(&format!("{}          PLEASE INSERT SIDE 1", "\n".repeat(10)));
    let mut ram = vec![0u8; 65536];
    ram[0x2000..0x2000 + 1000].copy_from_slice(&screen);
    assert_eq!(text(&ram, &draw(&screen, 7, true)).trim(), "PLEASE INSERT SIDE 1");
    assert_eq!(text(&ram, &draw(&screen, 0, true)).trim(), "PLEASE INSERT SIDE 1");
    assert_eq!(walk::scrolled_right(384, &draw(&screen, 7, true)), 7);
    let few = codes(&format!("{}          PRESS FIRE NOW", "\n".repeat(10))); // 6 repeated cells, drawn alike
    ram[0x2000..0x2000 + 1000].copy_from_slice(&few);
    assert!(text(&ram, &draw(&few, 0, true)).contains("PRESS FIRE NOW"));
    let fewer = codes(&format!("{}          INSERT DISK", "\n".repeat(10))); // 4 repeated cells: too few
    ram[0x2000..0x2000 + 1000].copy_from_slice(&fewer);
    assert_eq!(text(&ram, &draw(&fewer, 0, true)), "");
}

#[test]
fn test_a_scroller_is_left_out() {
    let shown = codes(&format!(
        "THE TESTERS\nPROUDLY PRESENTS\nCRACKED BY NOBODY\nGREETINGS TO ALL TESTERS{}HELLO TO EVERYONE WHO READS SCROLLERS",
        "\n".repeat(19)
    ));
    let mut moved = shown.clone();
    moved[920..959].copy_from_slice(&shown[921..960]);
    let mut ram = vec![0u8; 65536];
    ram[0x400..0x400 + 1000].copy_from_slice(&moved);
    let t = text(&ram, &draw(&shown, 0, false));
    let rows: Vec<&str> = t.split('\n').collect();
    assert_eq!(rows[..4], ["THE TESTERS", "PROUDLY PRESENTS", "CRACKED BY NOBODY", "GREETINGS TO ALL TESTERS"]);
    assert_eq!(rows[23], "");
    // Three rows that don't agree are too many: memory that only lines up, not the screen.
    for row in [1, 2] {
        moved[row * 40..row * 40 + 39].copy_from_slice(&shown[row * 40 + 1..row * 40 + 40]);
    }
    ram[0x400..0x400 + 1000].copy_from_slice(&moved);
    assert_eq!(text(&ram, &draw(&shown, 0, false)), "");
}

#[test]
fn test_memory_that_only_lines_up_is_not_read() {
    // Python's random.Random(1) stands for any made-up screen: a splitmix stream here.
    let mut seed = 1u64;
    let mut next = move || {
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let screen: Vec<u8> = (0..1000).map(|_| b"ABCDEFGHIJ"[(next() % 10) as usize]).collect();
    let mut ram = vec![0u8; 65536];
    for b in &mut ram[0x400..0x400 + 1000] {
        *b = 1 + (next() % 30) as u8; // no spaces, wrong shapes
    }
    assert_eq!(text(&ram, &draw(&screen, 0, false)), "");
}

// -- boots --------------------------------------------------------------------------------------

/// A 35-track .d64 holding programs (name, load address, bytes loaded), in that order in the
/// directory, each on its own run of sectors from track 1.
fn disk(files: &[(&str, usize, usize)]) -> Vec<u8> {
    let mut zones = vec![0usize];
    zones.extend([21; 17]);
    zones.extend([19; 7]);
    zones.extend([18; 6]);
    zones.extend([17; 5]);
    let mut img = vec![0u8; 174848];
    let at = |t: usize, s: usize| (zones[1..t].iter().sum::<usize>() + s) * 256;
    let (mut t, mut s) = (1usize, 0usize);
    let mut entries = Vec::new();
    for &(name, load, size) in files {
        entries.push((name, t, s));
        let mut data = vec![(load & 0xFF) as u8, (load >> 8) as u8];
        data.extend(std::iter::repeat_n(0u8, size));
        if load == 0x0801 && size > 8 {
            data[2..10].copy_from_slice(&[0x0B, 0x08, 10, 0, 0x9E, b'2', b'0', b'6']);
            // 10 SYS206...
        }
        let mut data = &data[..];
        while !data.is_empty() {
            let n = data.len().min(254);
            let (chunk, rest) = data.split_at(n);
            data = rest;
            let (nt, ns) = if s + 1 < zones[t] { (t, s + 1) } else { (t + 1, 0) };
            let a = at(t, s);
            if data.is_empty() {
                img[a] = 0;
                img[a + 1] = (chunk.len() + 1) as u8;
            } else {
                img[a] = nt as u8;
                img[a + 1] = ns as u8;
            }
            img[a + 2..a + 2 + chunk.len()].copy_from_slice(chunk);
            t = nt;
            s = ns;
        }
    }
    let d = at(18, 1);
    for (i, (name, ft, fs)) in entries.iter().enumerate() {
        let e = d + i * 32;
        img[e + 2..e + 5].copy_from_slice(&[0x82, *ft as u8, *fs as u8]);
        let mut n = name.as_bytes().to_vec();
        n.resize(16, 0xA0);
        img[e + 5..e + 21].copy_from_slice(&n);
    }
    img
}

fn keys(inputs: &[Press]) -> String {
    inputs
        .iter()
        .map(|p| match p.buttons.as_str() {
            "k:space" => " ".to_string(),
            "k:comma" => ",".to_string(),
            "k:rightbracket" => "*".to_string(),
            "k:return" => "\n".to_string(),
            "k:escape" => "^".to_string(),
            b if b.len() == 3 => b[2..].to_string(),
            _ => String::new(),
        })
        .collect()
}

fn pins(p: &[(String, String)]) -> Vec<(&str, &str)> {
    p.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect()
}

#[test]
fn test_d64_programs_in_directory_order() {
    let img = disk(&[("-THE FALL GUY", 0xFFA2, 50274), ("THE FALL GUY", 0x0102, 252)]);
    assert_eq!(walk::d64_programs(&img), [("-THE FALL GUY".to_string(), 0xFFA2, 50274), ("THE FALL GUY".to_string(), 0x0102, 252)]);
    assert!(walk::d64_programs(&[0u8; 1000]).is_empty());
}

#[test]
fn test_a_first_program_that_cant_load_is_passed_over() {
    let img = disk(&[("-THE FALL GUY", 0xFFA2, 50274), ("THE FALL GUY", 0x0102, 252)]);
    let (p, inputs) = walk::c64_boot("Fallguy.d64", &img, false).unwrap();
    assert_eq!(pins(&p), [("vice_autostart", "disabled")]);
    assert_eq!((inputs[0].frame, inputs[0].buttons.as_str()), (walk::BOOT, "k:l"));
    assert_eq!(inputs[4..6], [Press::new(inputs[4].frame, "k:shift", 8), Press::new(inputs[4].frame + 1, "k:2", 6)]); // the quote
    assert_eq!(keys(&inputs), "load2the fall guy2,8,1\n");
    assert!(c64().boot.is_some());
}

#[test]
fn test_d64_left_alone() {
    assert!(walk::c64_boot("game.d64", &disk(&[("GAME", 0x0801, 30000), ("DATA", 0xC000, 100)]), false).is_none());
    let wraps = disk(&[("CODE", 0xFFA2, 5000), ("LOADER", 0x0102, 252)]);
    assert!(walk::c64_boot("game.g64", &wraps, false).is_none()); // not a .d64
    assert!(walk::c64_boot("game.d64", &disk(&[("CODE", 0xFFA2, 5000), ("BOOT!", 0x0801, 9)]), false).is_none()); // no key for !
    assert!(walk::c64_boot("game.d64", &disk(&[("CODE", 0xFFA2, 5000)]), false).is_none());
    // Mfla's first file runs past the top too, but from $02BF it takes over on the way
    assert!(walk::c64_boot("game.d64", &disk(&[("M. FORMULA", 0x02BF, 68950), ("X", 0x0801, 9)]), false).is_none());
}

#[test]
fn test_a_first_program_basic_cant_run_is_passed_over() {
    let boot = |files: &[(&str, usize, usize)]| walk::c64_boot("game.d64", &disk(files), true);
    let typed = |files: &[(&str, usize, usize)]| {
        boot(files).map(|(p, i)| (pins(&p) == [("vice_autostart", "disabled"), ("vice_drive_true_emulation", "disabled")], keys(&i)))
    };
    let loads = |name: &str| Some((true, format!("load2{name}2,8,1\nrun\n")));
    // a picture first, then notes and the game
    let picture = [("PIC", 0x6000, 10000), ("GAME NOTES", 0x0801, 60000), ("GAME", 0x0801, 30000), ("LEVEL", 0xC000, 900)];
    assert_eq!(typed(&picture), loads("game"));
    assert!(walk::c64_boot("game.d64", &disk(&picture), false).is_none()); // not on the first walk
                                                                           // a name with a key the runner can't type is cut short, unless another file starts so too
    assert_eq!(typed(&[("DATA", 0x2000, 500), ("4X4/OFF ROAD", 0x0801, 9000)]), loads("4x4*"));
    let q_only = boot(&[("4X4 DATA", 0x2000, 500), ("4X4/OFF ROAD", 0x0801, 9000)]).expect("? wildcard fallback");
    assert!(q_only.1.windows(2).any(|w| w[0].buttons == "k:shift" && w[1].buttons == "k:slash"));
    assert!(boot(&[("4X4-OFF ROAD", 0x2000, 500), ("4X4/OFF ROAD", 0x0801, 9000)]).is_none());
    // one that starts itself as it loads, and a disk with nothing BASIC runs
    assert!(boot(&[("AUTO", 0x02A7, 90), ("GAME", 0x0801, 30000)]).is_none());
    assert!(boot(&[("OVER", 0x0400, 5000), ("GAME", 0x0801, 30000)]).is_none());
    assert!(boot(&[("DATA", 0x2000, 500), ("MORE", 0xC000, 500)]).is_none());
}

#[test]
fn test_no_press_into_what_started_the_dump() {
    let first = walk::typed(walk::BOOT, "LOAD\"X\",8,1\n");
    let mut w = Walker::new(&c64(), FPS, false, &first, &[]);
    let end = first.iter().map(|p| p.frame + p.hold).max().unwrap();
    let p = drive(&mut w, secs(12.0), &mut |_, _| shown(TITLE), None);
    assert!(p[0].frame > end);
    assert_eq!(w.inputs[..first.len()], first[..]);
}

#[test]
fn test_disk_sides() {
    fn d64(name: &str, disk: &[u8], ident: &[u8]) -> Dump {
        let mut img = vec![0u8; walk::D64_SIZES[0]];
        let at = 357 * 256;
        let mut d = disk.to_vec();
        d.resize(16, 0xA0);
        img[at + 0x90..at + 0xA0].copy_from_slice(&d);
        img[at + 0xA2..at + 0xA4].copy_from_slice(ident);
        Dump { name: name.into(), data: img, sha1: String::new(), system: None, files: None, disks: None }
    }
    let disks = [
        d64("California Games, Blankscores.d64", b"C.GAMES SIDE 3", b"S3"),
        d64("Cal. Games.d64", b"CAL. GAMES", b"S1"),
        d64("Cal. Games 2.d64", b"CAL. GAMES", b"XY"),
        d64("Street Rod (Side 2).d64", b"GAME DISK 2", b"SR"),
        d64("Other.d64", b"OTHER", b"AB"),
    ];
    assert_eq!(walk::disk_sides(&disks), ["3", "1", "2", "2", ""]);
    assert_eq!((walk::d64_name(&disks[0].data), walk::d64_id(&disks[0].data)), ("C.GAMES SIDE 3".to_string(), "S3".to_string()));
}

/// A .t64 holding programs (name, load address, bytes loaded), in that order in its
/// directory, with a free slot after them.
fn tape(files: &[(&str, usize, usize)]) -> Vec<u8> {
    let slots = files.len() + 1;
    let mut head = b"C64S tape image file".to_vec();
    head.resize(32, 0);
    head.extend([0, 1, slots as u8, 0, files.len() as u8, 0, 0, 0]);
    head.resize(64, 0);
    let (mut entries, mut body) = (Vec::new(), Vec::new());
    let off = 64 + 32 * slots;
    for &(name, at, size) in files {
        entries.extend([1, 0x82]);
        entries.extend((at as u16).to_le_bytes());
        entries.extend(((at + size) as u16).to_le_bytes());
        entries.extend([0, 0]);
        entries.extend(((off + body.len()) as u32).to_le_bytes());
        entries.extend([0; 4]);
        let mut n = name.as_bytes().to_vec();
        n.resize(16, b' ');
        entries.extend(n);
        body.extend(std::iter::repeat_n(0u8, size));
    }
    [head, entries, vec![0; 32], body].concat()
}

#[test]
fn test_t64_programs_in_directory_order() {
    let img = tape(&[("OFF ROAD P./3532", 0x0801, 6073), ("S. OFF ROAD/3532", 0x0801, 36958)]);
    assert_eq!(walk::t64_programs(&img), [("OFF ROAD P./3532".to_string(), 0x0801, 6073), ("S. OFF ROAD/3532".to_string(), 0x0801, 36958)]);
    assert!(walk::t64_programs(&[0u8; 1000]).is_empty());
}

#[test]
fn test_a_picture_before_the_game_is_stopped() {
    let img = tape(&[("OFF ROAD P./3532", 0x0801, 6073), ("S. OFF ROAD/3532", 0x0801, 36958)]);
    let (p, inputs) = walk::c64_boot("Super Off Road Racer.t64", &img, false).unwrap();
    assert!(p.is_empty()); // autostart stays on: VICE presses play for it only
    assert_eq!(inputs[0], Press::new(walk::STOPPED.0, "k:escape", walk::STOPPED.1 - walk::STOPPED.0));
    assert!(inputs[1].frame > walk::STOPPED.1);
    assert_eq!(keys(&inputs), "^load\n run\n"); // the next program on the tape
    assert!(inputs.windows(2).all(|w| w[0].frame <= w[1].frame));
}

#[test]
fn test_a_game_further_on_is_loaded_by_name() {
    let img = tape(&[("PHANTIS PIC.", 0x0801, 10917), ("NOTE", 0x0801, 900), ("PHANTIS 1", 0x0801, 37999), ("PHANTIS 2", 0x0801, 40061)]);
    assert_eq!(keys(&walk::c64_boot("Phantis 1.t64", &img, false).unwrap().1), "^load2phantis 12\n run\n");
    let clash = tape(&[("INTRO", 0x0801, 5000), ("GAME DOCS", 0x0801, 900), ("GAME", 0x0801, 40000)]);
    assert!(walk::c64_boot("game.t64", &clash, false).is_none()); // LOAD"GAME" would load the docs
    let odd = tape(&[("INTRO", 0x0801, 5000), ("NOTE", 0x0801, 900), ("!GAME", 0x0801, 40000)]);
    assert!(walk::c64_boot("game.t64", &odd, false).is_none()); // no key for !
}

#[test]
fn test_t64_left_alone() {
    assert!(walk::c64_boot("game.t64", &tape(&[("GAME", 0x0801, 30000)]), false).is_none());
    assert!(walk::c64_boot("game.t64", &tape(&[("GAME", 0x0801, 30000), ("INTRO", 0x0801, 9000)]), false).is_none());
    assert!(walk::c64_boot("game.t64", &tape(&[("BATMAN P.1", 0x0801, 41388), ("BATMAN P.2", 0x0801, 45338)]), false).is_none());
    assert!(walk::c64_boot("game.t64", &tape(&[("BATTY", 0x0801, 37061), ("SCORES", 0xBF82, 160)]), false).is_none());
    assert!(walk::c64_boot("game.tap", &tape(&[("PIC", 0x0801, 6000), ("GAME", 0x0801, 36000)]), false).is_none());
    // a tape of pulses
}

// -- walking again ------------------------------------------------------------------------------

fn report(stuck: bool, took: usize) -> Value {
    json!({"ok": true, "system": "c64", "sha1": "0".repeat(40), "recipe": {"options": {}},
           "walk": {"ran": true, "stuck": stuck, "presses": vec![json!({"took": true}); took]}})
}

type Calls = RefCell<Vec<(std::path::PathBuf, f64, Value)>>;

fn again(work: &Path, first: Value, name: &str, second: Value, calls: &Calls) -> Value {
    let out = work.join("frames");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("first.png"), b"").unwrap();
    let capture = |at: &Path, seconds: f64, pin: &Path| {
        let script: Value = serde_json::from_str(&std::fs::read_to_string(pin).unwrap()).unwrap();
        calls.borrow_mut().push((at.to_path_buf(), seconds, script["options"].clone()));
        std::fs::create_dir_all(at).unwrap();
        std::fs::write(at.join("again.png"), b"").unwrap();
        second.clone()
    };
    walk::walk_again(work, first, Path::new(name), &out, 60.0, &capture)
}

fn names(dir: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    n.sort();
    n
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pd-walk-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn test_a_stuck_disk_is_walked_again_on_a_true_drive() {
    let work = scratch("stuck");
    let calls = Calls::default();
    let kept = again(&work, report(true, 2), "game.d64", report(false, 5), &calls);
    assert_eq!(calls.borrow()[0].2, json!({"vice_drive_true_emulation": "enabled"}));
    assert_eq!(calls.borrow()[0].1, 60.0 + walk::RETRY_SECONDS);
    assert_eq!(kept["walk"]["stuck"], false); // the second got further
    assert_eq!(kept["walk"]["other"]["took"], 2);
    assert_eq!(kept["walk"]["other"]["options"], json!({"vice_drive_true_emulation": null}));
    assert_eq!(names(&work.join("frames")), ["again.png"]);
    assert!(!work.join("frames.again").exists());
    let pin = std::fs::read_to_string(work.join("scripts/retry-c64.json")).unwrap();
    assert_eq!(pin, r#"{"options": {"vice_drive_true_emulation": "enabled"}, "note": "a walk again: the first never got going"}"#);
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn test_a_failed_walk_again_keeps_its_error() {
    let work = scratch("failed");
    let calls = Calls::default();
    let failed = json!({"ok": false, "error": "crashed", "detail": "child ended by SIGSEGV"});
    let kept = again(&work, report(true, 2), "game.d64", failed, &calls);
    assert_eq!(kept["walk"]["stuck"], true); // the first is kept
    assert_eq!(kept["walk"]["other"]["ok"], false);
    assert_eq!(kept["walk"]["other"]["error"], "crashed");
    assert_eq!(kept["walk"]["other"]["detail"], "child ended by SIGSEGV");
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn test_a_tie_keeps_the_first_and_its_frames() {
    let work = scratch("tie");
    let calls = Calls::default();
    again(&work, report(true, 2), "game.d64", report(true, 2), &calls);
    assert_eq!(calls.borrow().len(), 1);
    assert_eq!(names(&work.join("frames")), ["first.png"]);
    assert!(!work.join("frames.again").exists());
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn test_not_for_a_cartridge_or_a_walk_that_got_going() {
    for (first, name) in [(report(true, 2), "game.crt"), (report(false, 2), "game.d64")] {
        let work = scratch("not");
        let calls = Calls::default();
        again(&work, first, name, report(false, 5), &calls);
        assert!(calls.borrow().is_empty());
        let _ = std::fs::remove_dir_all(&work);
    }
}

const SAID: &str = "A joystick is required to play DOS Defender!";

#[test]
fn test_the_words() {
    for said in [SAID, "No joystick detected.", "This game requires a joystick", "Joystick not found"] {
        assert!(walk::joystick_said(said), "{said}");
    }
    for said in ["(K)eyboard or (J)oystick?", "Calibrate joystick: move it to the top left", "JOYSTICK PORT 1"] {
        assert!(!walk::joystick_said(said), "{said}");
    }
}

#[test]
fn test_a_game_that_never_ran_is_walked_again() {
    let first = json!({"ok": false, "error": "never ran", "system": "dos", "text": SAID});
    let second = json!({"ok": true, "system": "dos", "recipe": {"joystick": true}, "walk": {"stuck": false, "presses": []}});
    let work = scratch("joystick");
    let out = work.join("frames");
    let calls = RefCell::new(Vec::new());
    let capture = |at: &Path, _: f64, pin: &Path| {
        calls.borrow_mut().push(serde_json::from_str::<Value>(&std::fs::read_to_string(pin).unwrap()).unwrap());
        std::fs::create_dir_all(at).unwrap();
        second.clone()
    };
    let kept = walk::joystick_again(&work, first, &out, 60.0, &capture);
    assert_eq!(calls.borrow()[0]["joystick"], true);
    assert_eq!(kept["walk"]["other"], json!({"ok": false, "joystick": false, "error": "never ran"}));
    assert!(out.is_dir());
    assert!(!walk::wants_joystick(&kept)); // asked once only
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn test_not_for_another_system_or_another_stop() {
    assert!(!walk::wants_joystick(&json!({"ok": false, "error": "never ran", "system": "c64", "text": SAID})));
    assert!(!walk::wants_joystick(&json!({"ok": false, "error": "never ran", "system": "dos", "text": "Out of memory"})));
    let stuck = json!({"ok": true, "system": "dos", "walk": {"stuck": true, "presses": [{"text": SAID}]}});
    assert!(walk::wants_joystick(&stuck));
    let mut going = stuck.clone();
    going["walk"]["stuck"] = false.into();
    assert!(!walk::wants_joystick(&going));
}

#[test]
fn test_the_walk_tries_the_stick_first() {
    let dos = walk::walk_of("dos").unwrap();
    let plugged = dos.plugged();
    assert_eq!(plugged.moves[..dos.joystick.len()], dos.joystick[..]);
    assert_eq!(plugged.moves[dos.joystick.len()..], dos.moves[..]);
}

fn a_gb_rom() -> std::path::PathBuf {
    let roms = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/roms/libbet/libbet.gb");
    assert!(roms.is_file());
    roms
}

#[test]
fn test_no_walk_for_a_system_without_moves() {
    let work = scratch("nowalk");
    let r = disc::cli::capture_one(&a_gb_rom(), &work, &work, None, Some(1.0), &[], None, true, None);
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"], "walk");
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn test_a_walks_script_only_pins_options() {
    let work = scratch("pins");
    let script = work.join("s.json");
    std::fs::write(&script, r#"{"inputs": [[10, "k:s", 6]]}"#).unwrap();
    let r = disc::cli::capture_one(&a_gb_rom(), &work, &work, Some("c64"), Some(1.0), &[], Some(&script), true, None);
    assert_eq!(r["error"], "walk");
    assert!(r["detail"].as_str().unwrap().contains("only pins options"));
    let _ = std::fs::remove_dir_all(&work);
}

// -- ending early (Walk.ends) ----------------------------------------------------------------

/// The frame a walk showing `grid` and saying `said` is over by, within its usual two minutes.
fn over_at(w: &mut Walker, grid: &dyn Fn(u64) -> Grid, said: &dyn Fn(u64) -> String) -> Option<u64> {
    for f in (6..=secs(120.0)).step_by(6) {
        w.step(f, &Rc::new(grid(f)), None, &mut || said(f));
        if w.over {
            return Some(f);
        }
    }
    None
}

const IDLE: &str = "SEARCHING FOR *\n?FILE NOT FOUND  ERROR\nREADY.\nRUN\n\nREADY.\n";

#[test]
fn test_a_walk_left_at_the_prompt_is_over() {
    for slow in [false, true] {
        let mut w = reading(&[]);
        w.slow = slow;
        let at = over_at(&mut w, &|_| ready(), &|_| IDLE.into()).expect("over");
        assert!((secs(walk::READY_SECONDS)..secs(walk::READY_SECONDS + 5.0)).contains(&at), "{at}");
        assert!(!w.ran && w.inputs.is_empty());
    }
}

#[test]
fn test_the_prompt_waits_for_what_the_dump_was_started_with() {
    // Super Off Road Racer's tape is stopped, then loaded by name from frame 900.
    let mut w = Walker::new(&c64(), FPS, true, &[Press::new(900, "k:l", 6)], &[]);
    let at = over_at(&mut w, &|_| ready(), &|_| IDLE.into()).expect("over");
    assert!(at >= 906 + secs(walk::READY_SECONDS), "{at}");
}

#[test]
fn test_a_prompt_with_run_typed_under_it_isnt_over_until_it_hangs() {
    let said = "LOADING\nREADY.\nRUN\n";
    let at = over_at(&mut reading(&[]), &|_| ready(), &|_| said.into()).expect("over");
    assert!(at >= secs(walk::HUNG), "{at}");
    // A true 1541 takes as long as it takes.
    let mut slow = reading(&[]);
    slow.slow = true;
    assert_eq!(over_at(&mut slow, &|_| ready(), &|_| said.into()), None);
}

#[test]
fn test_a_load_still_printing_isnt_over() {
    let said = |f: u64| format!("SEARCHING FOR {}\n", f / secs(20.0));
    assert_eq!(over_at(&mut reading(&[]), &|_| ready(), &said), None);
}

#[test]
fn test_a_program_in_the_machines_colours_is_walked() {
    // Lords of Time prints its story on BASIC's own screen.
    let mut w = reading(&[]);
    let said = |f: u64| if f < secs(8.0) { "LOADING\nREADY.\nRUN\n".to_string() } else { "WHAT NOW?\n".to_string() };
    over_at(&mut w, &|_| ready(), &said);
    assert!(w.ran);
    assert!(w.inputs[0].frame > secs(8.0 + walk::OWN_WORDS) && w.inputs[0].frame < secs(20.0), "{:?}", w.inputs[0]);
}

#[test]
fn test_a_basic_error_isnt_a_program_running() {
    let mut w = reading(&[]);
    over_at(&mut w, &|_| ready(), &|f| "?FORMULA TOO COMPLEX  ERROR IN 0\n".repeat(1 + (f / 50 % 2) as usize));
    assert!(!w.ran);
}

#[test]
fn test_a_frozen_walk_is_over_and_still_stuck() {
    let mut w = reading(&[]);
    let at = over_at(&mut w, &|_| shown(TITLE), &|_| String::new()).expect("over");
    assert!(w.stuck(), "it is walked again");
    assert!((secs(walk::FROZEN + walk::SPENT)..secs(walk::FROZEN + walk::SPENT + 10.0)).contains(&at), "{at}");
    // Not on a true 1541, whose loads can be that still.
    let mut slow = reading(&[]);
    slow.slow = true;
    assert_eq!(over_at(&mut slow, &|_| shown(TITLE), &|_| String::new()), None);
}

#[test]
fn test_only_the_c64_walk_ends_early() {
    for s in ["zx", "dos"] {
        assert!(!walk::walk_of(s).expect("a walk").ends, "measured on the C64's library only");
    }
}

#[test]
fn test_the_machines_own_screen_is_its_words_in_its_colours() {
    let walk = walk::walk_of("c64").unwrap();
    let (blue, light) = (walk.machine[0], walk.machine[1]);
    let basic = [light, light, blue, blue, light, blue];
    // Streets of London's BASIC screen was kept as its title (2026-12-17)
    assert!(walk.machine_screen("SEARCHING\nFOUND STREETS O'LONDON\nLOADING\nREADY.", 4, &basic));
    assert!(!walk.machine_screen("WHAT IS YOUR NAME?", 4, &basic)); // a game played in BASIC's colours
    assert!(!walk.machine_screen("READY.", 4, &[light, blue, 0xFFFFFF])); // a game's own picture
    let dos = walk::walk_of("dos").unwrap(); // no machine colours: never one
    assert!(!dos.machine_screen("C:\\>", 4, &[0, 0xAAAAAA]));
    // But DOSBox's own banner is nobody's title, whatever its colours.
    assert!(dos.machine_screen("Welcome to DOSBox Pure v1.0\nC:\\>SET BLASTER=A220 I7 D1 H5 T6", 4, &[0x5555FF, 0xFFFFFF]));
    assert!(!walk.machine_screen("WELCOME TO DOSBOX", 4, &[0x5555FF, 0xFFFFFF]));
    // A READY is too little to read: next to nothing drawn in those colours is the machine's, and
    // nothing drawn at all in any; a page of words in them, or a word in another, is the game's.
    let screen = |border: u32, back: u32, ink: u32, cells: usize| {
        let mut rgb = vec![border; 384 * 272];
        for y in 35..235 {
            rgb[y * 384 + 32..y * 384 + 352].fill(back);
        }
        for k in 0..cells {
            rgb[(35 + 8 * (2 + k / 30) + 3) * 384 + 32 + 8 * (2 + k % 30) + 3] = ink;
        }
        rgb
    };
    assert!(walk.machine_screen("", 384, &screen(light, blue, light, 6)));
    assert!(walk.machine_screen("", 384, &screen(0xFFFFFF, 0, 0, 0)));
    assert!(!walk.machine_screen("", 384, &screen(light, blue, light, 90)));
    assert!(!walk.machine_screen("", 384, &screen(light, blue, 0xFFFFFF, 6)));
}

#[test]
fn test_pulsing_dark_prompt_does_not_pin_space_forever() {
    let mut w = walker();
    let mut at = |f: u64, _ps: &[Press]| {
        let mut cells = vec![0u32; 16 * 12];
        // Tiny pulsing text band on a 99% dark screen: shown_apart is 1.0 every cycle!
        cells[0] = if (f / 6).is_multiple_of(2) { 1 } else { 2 };
        Grid { width: 16, height: 12, cells }
    };
    drive(&mut w, secs(30.0), &mut at, None);
    let bs = buttons(&w);
    assert!(bs.len() >= 3, "{bs:?}");
    assert_eq!(bs[0], "k:space");
    assert_ne!(bs[1], "k:space", "pulsing dark prompt must not pin k:space: {bs:?}");
}

#[test]
fn test_cycle_guard_skips_move_that_reverts_to_visited_screen() {
    let mut w = walker();
    let s1 = shown(1);
    let s2 = shown(2);
    let s3 = shown(3);
    let mut state = 0u8;
    let mut at = |_f: u64, ps: &[Press]| {
        // First time on s1: k:space -> s2. On s2: k:space -> s1 (reverts!). On s2 second time: b -> s3!
        let last = ps.last().map(|p| (ps.len(), p.buttons.as_str()));
        thread_local! {
            static SEEN_LEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        }
        if let Some((n, b)) = last {
            if n != SEEN_LEN.get() {
                SEEN_LEN.set(n);
                state = match (state, b) {
                    (0, "k:space") => 1,
                    (1, "k:space") => 0,
                    (1, "b") => 2,
                    _ => state,
                };
            }
        }
        match state {
            0 => s1.clone(),
            1 => s2.clone(),
            _ => s3.clone(),
        }
    };
    drive(&mut w, secs(40.0), &mut at, None);
    let bs = buttons(&w);
    // s1 ->(k:space)-> s2 ->(k:space)-> s1 (reverted!) ->(k:space)-> s2 ->(b)-> s3
    assert!(bs.iter().any(|b| b == "b"), "expected cycle guard to skip k:space on s2 and press b: {bs:?}");
}

#[test]
fn test_multi_field_prompt_banner_change_counts_as_took() {
    let mut w = reading(&[]);
    let at = |_f: u64, _ps: &[Press]| shown(TITLE);
    let step = std::cell::Cell::new(0usize);
    let said = || match step.get() {
        0 => "ENTER YOUR NAME :\n** ENTER NAME **".to_string(),
        1 => "ENTER YOUR NAME :AAA\n** ENTER NAME **".to_string(),
        _ => "ENTER YOUR NAME :AAA\n** SELECT SHIRT **".to_string(),
    };
    let mut driven = |f: u64, ps: &[Press]| {
        if ps.len() >= 4 {
            step.set(2);
        }
        at(f, ps)
    };
    drive(&mut w, secs(12.0), &mut driven, Some(&said));
    assert_eq!(log(&w, 0, "why"), "prompt");
    assert_eq!(log(&w, 0, "took"), true);
    assert_eq!(log(&w, 0, "reworded"), true);

    // Typing characters alone ("ENTER YOUR NAME :" -> "... :AAA") does NOT count as prompt_changed.
    let mut w2 = reading(&[]);
    let typed = std::cell::Cell::new(false);
    let said2 = || if typed.get() { "ENTER YOUR NAME :AAA".to_string() } else { "ENTER YOUR NAME :".to_string() };
    let mut driven2 = |f: u64, ps: &[Press]| {
        if !ps.is_empty() {
            typed.set(true);
        }
        at(f, ps)
    };
    drive(&mut w2, secs(12.0), &mut driven2, Some(&said2));
    assert_eq!(log(&w2, 0, "took"), false);
}

#[test]
fn test_walk_again_prefers_report_with_snaps_over_higher_took() {
    let work = scratch("snaps-win");
    let calls = Calls::default();
    let mut first = report(true, 1);
    first["takes"] = json!([{"kind": "snap", "take": "s1"}]);
    let second = report(false, 6);
    let kept = again(&work, first, "game.d64", second, &calls);
    assert_eq!(kept["takes"][0]["take"], "s1");
    assert_eq!(names(&work.join("frames")), ["first.png"]);
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn test_walk_again_retries_m3u_without_snaps_even_when_not_stuck() {
    let work = scratch("m3u-no-snaps");
    let calls = Calls::default();
    let mut first = report(false, 2);
    first["takes"] = json!([]);
    let mut second = report(false, 4);
    second["takes"] = json!([{"kind": "snap", "take": "s1"}]);
    let kept = again(&work, first, "game.m3u", second, &calls);
    assert_eq!(calls.borrow().len(), 1);
    assert_eq!(kept["takes"][0]["take"], "s1");

    let calls2 = Calls::default();
    let mut d64_first = report(false, 2);
    d64_first["takes"] = json!([]);
    again(&work, d64_first, "game.d64", report(false, 4), &calls2);
    assert_eq!(calls2.borrow().len(), 0);
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn test_walk_again_retries_stuck_zx_tape_in_128k_unless_pinned() {
    let work = scratch("zx-128k");
    let calls = Calls::default();
    let mut first = report(true, 1);
    first["system"] = json!("zx");
    let mut second = report(false, 3);
    second["system"] = json!("zx");
    second["recipe"]["options"] = json!({"fuse_machine": "Spectrum 128K"});
    let kept = again(&work, first, "game.tap", second, &calls);
    assert_eq!(calls.borrow().len(), 1);
    assert_eq!(calls.borrow()[0].2, json!({"fuse_machine": "Spectrum 128K"}));
    assert_eq!(kept["walk"]["stuck"], false);

    let calls2 = Calls::default();
    let mut pinned = report(true, 1);
    pinned["system"] = json!("zx");
    pinned["recipe"]["options"] = json!({"fuse_machine": "Spectrum 128K"});
    again(&work, pinned, "game.tzx", report(false, 3), &calls2);
    assert_eq!(calls2.borrow().len(), 0);
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn test_walk_again_retries_when_last_press_ended_at_boot_with_no_snaps() {
    let work = scratch("boot-drop");
    let calls = Calls::default();
    let mut first = report(false, 2);
    first["takes"] = json!([{"kind": "title", "take": "t1"}]);
    first["rejects"] = json!([{"kind": "title", "how": "last press", "reason": "boot"}]);
    let mut second = report(false, 3);
    second["takes"] = json!([{"kind": "snap", "take": "s1"}]);
    let kept = again(&work, first, "game.d64", second, &calls);
    assert_eq!(calls.borrow().len(), 1);
    assert_eq!(kept["takes"][0]["take"], "s1");

    let calls2 = Calls::default();
    let mut with_snap = report(false, 2);
    with_snap["takes"] = json!([{"kind": "snap", "take": "s1"}]);
    with_snap["rejects"] = json!([{"kind": "title", "how": "last press", "reason": "boot"}]);
    again(&work, with_snap, "game.d64", report(false, 4), &calls2);
    assert_eq!(calls2.borrow().len(), 0);
    let _ = std::fs::remove_dir_all(&work);
}

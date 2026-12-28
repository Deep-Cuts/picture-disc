//! The Spectrum: tapes and loading screens, the ROM font check, what a poke changed, the
//! number-key pokes, the walker's keys and its wait for a tape. Tapes, screens and games are made up here; one test loads the pinned Fuse, when
//! it is there.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use disc::pick::{Line, Machine, Press, Session};
use disc::pixels::{self, Grid};
use disc::systems::{self, System};
use disc::walk::{self, Walker};
use disc::zx::{self, Font, Watch};
use disc::{library, pick, run, takes};
use retro::{CoreError, Frame, Spill};

mod zxsnap;

fn spectrum() -> &'static System {
    systems::get("zx").unwrap()
}

/// A 6912-byte screen: `pattern` on the rows named, ink on paper everywhere.
fn screen_bytes(ink: u8, paper: u8, pattern: u8, rows: std::ops::Range<usize>) -> Vec<u8> {
    let mut out = vec![0; 6144];
    for y in rows {
        let at = ((y & 0xC0) << 5) | ((y & 7) << 8) | ((y & 0x38) << 2);
        out[at..at + 32].fill(pattern);
    }
    out.extend([ink | paper << 3; 768]);
    out
}

/// The default screen: white ink on black, every other pixel.
fn a_screen() -> Vec<u8> {
    screen_bytes(7, 0, 0xAA, 0..192)
}

fn tap_block(data: &[u8]) -> Vec<u8> {
    let mut body = vec![0xFF];
    body.extend(data);
    body.push(body.iter().fold(0, |c, b| c ^ b));
    let mut out = (body.len() as u16).to_le_bytes().to_vec();
    out.extend(body);
    out
}

fn tape(blocks: &[&[u8]]) -> Vec<u8> {
    blocks.iter().flat_map(|b| tap_block(b)).collect()
}

/// A TZX with a text block, then each block as a standard speed block, then a pause.
fn tzx(blocks: &[&[u8]]) -> Vec<u8> {
    let mut out = zx::TZX_MAGIC.to_vec();
    out.extend(b"\x01\x14\x30\x05hello");
    for b in blocks {
        out.push(0x10);
        out.extend(1000u16.to_le_bytes());
        out.extend(tap_block(b));
    }
    out.extend(b"\x20\x00\x00");
    out
}

// -- tapes ------------------------------------------------------------------------------

#[test]
fn test_tap_blocks() {
    let data = tape(&[b"abc", b"de"]);
    let want: [&[u8]; 2] = [&[0xFF, 97, 98, 99, 0xFF ^ 97 ^ 98 ^ 99], &[0xFF, 100, 101, 0xFF ^ 100 ^ 101]];
    assert_eq!(zx::tap_blocks(&data).unwrap(), want);
    assert!(zx::tap_blocks(&data[..data.len() - 1]).is_err());
}

#[test]
fn test_tzx_steps_over_other_blocks() {
    let data = tzx(&[b"loader", &a_screen()]);
    assert_eq!(zx::tzx_blocks(&data).unwrap().iter().map(|b| b.len()).collect::<Vec<_>>(), [8, 6914]);
    assert!(zx::tzx_blocks(b"not a tape").is_err());
    let head = [&zx::TZX_MAGIC[..], b"\x01\x14"].concat();
    assert!(zx::tzx_blocks(&[&head[..], b"\x99"].concat()).is_err()); // a block id it doesn't know
                                                                      // Each block this steps over, at the length it names; a pure data block after it is read.
    let others: [&[u8]; 20] = [
        b"\x12\x01\x02\x03\x04",
        b"\x13\x02\x01\x02\x03\x04",
        b"\x15\0\0\0\0\0\x02\0\0\x07\x07",
        b"\x18\x01\0\0\0\x07",
        b"\x19\x02\0\0\0\x07\x07",
        b"\x20\x01\x02",
        b"\x21\x01g",
        b"\x22",
        b"\x23\x01\x02",
        b"\x24\x01\x02",
        b"\x25",
        b"\x26\x01\0\x07\x07",
        b"\x27",
        b"\x28\x01\0\x07",
        b"\x2A\0\0\0\0",
        b"\x2B\x01\0\0\0\x07",
        b"\x31\x05\x02hi",
        b"\x32\x01\0\x07",
        b"\x33\x01\x07\x07\x07",
        b"\x35ten letters and\0\x01\0\0\0\x07",
    ];
    for o in others {
        let t = [&head[..], o, b"\x5AXTape!\x1a\x01\x14", b"\x14\0\0\0\0\0\0\0\x03\0\0abc"].concat();
        assert_eq!(zx::tzx_blocks(&t), Ok(vec![&b"abc"[..]]), "{:#04x}", o[0]);
        assert!(zx::tzx_blocks(&t[..t.len() - 1]).is_err());
    }
}

#[test]
fn test_loading_screens() {
    let scr = a_screen();
    let code = b"code".repeat(100);
    assert_eq!(zx::loading_screens("game.tap", &tape(&[b"basic", &scr, &code])), std::slice::from_ref(&scr));
    assert_eq!(zx::loading_screens("GAME.TZX", &tzx(&[b"basic", &scr])), std::slice::from_ref(&scr));
    // Blank screens, other lengths, snapshots and tapes this can't read have none.
    let none: Vec<Vec<u8>> = Vec::new();
    assert_eq!(zx::loading_screens("game.tap", &tape(&[&[0; 6912], &[b'x'; 6911]])), none);
    assert_eq!(zx::loading_screens("game.z80", &tape(&[&scr])), none);
    assert_eq!(zx::loading_screens("game.tap", b"\xff\xff\x00"), none);
    assert_eq!(zx::loading_screens("game.tzx", &[&tzx(&[b"basic", &scr])[..], b"\x30"].concat()), none);
    // cut off at a text block
}

#[test]
fn test_a_screen_in_colour_with_nothing_drawn_is_a_picture() {
    let mut scr = screen_bytes(7, 0, 0, 0..192);
    assert!(!zx::picture(&scr));
    scr[6144..6244].fill(2 << 3); // red paper on part of it
    assert!(zx::picture(&scr));
}

#[test]
fn test_colour() {
    let mut scr = screen_bytes(2, 5, 0x80, 0..192);
    assert_eq!(zx::colour(&scr, 0, 0, false), 2); // the set bit: ink
    assert_eq!(zx::colour(&scr, 1, 0, false), 5); // the rest: paper
    scr[6144] = 0x40 | 0x80 | 2 | 5 << 3; // bright and flashing
    assert_eq!(zx::colour(&scr, 0, 0, false), 10);
    assert_eq!(zx::colour(&scr, 0, 0, true), 13);
    scr[6144] = 0x40; // bright black is black
    assert_eq!(zx::colour(&scr, 1, 0, false), 0);
}

// -- the watch for a loading screen ---------------------------------------------------------

/// A core's frame: RGB565 words, with a border around 256 by 192, showing a screen or nothing.
struct Shown {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

fn frame(scr: Option<&[u8]>, flashed: bool, border: (usize, usize)) -> Shown {
    let (width, height) = (256 + 2 * border.0, 192 + 2 * border.1);
    let mut words = vec![0x0010u16; width * height]; // a dark blue border
    if let Some(scr) = scr {
        for y in 0..192 {
            for x in 0..256 {
                words[(border.1 + y) * width + border.0 + x] = 0x1000 + zx::colour(scr, x, y, flashed) as u16;
            }
        }
    }
    Shown { width, height, data: words.iter().flat_map(|w| w.to_le_bytes()).collect() }
}

/// Show the watch frame f, as Session::extend does; whether it wanted the core's state.
fn see(w: &mut Watch, f: u64, s: &Shown, state: &[u8]) -> bool {
    if w.done(f) {
        return false;
    }
    w.look(&Frame { width: s.width as u32, height: s.height as u32, pitch: s.width * 2, format: 2, aspect: 0.0, data: &s.data });
    w.keep(f, Some(state.to_vec()));
    true
}

const BORDER: (usize, usize) = (32, 24);

fn watched() -> Vec<u8> {
    screen_bytes(6, 1, 0x3C, 40..150)
}

/// Feed frames 1 to 100, `shows(f)` saying whether frame f shows `on` or the border alone.
fn watch(scr: &[u8], on: &[u8], until: u64, shows: impl Fn(u64) -> bool) -> (Watch, Vec<u64>) {
    let mut w = Watch::new(&[scr.to_vec()], until);
    let (lit, dark) = (frame(Some(on), false, BORDER), frame(None, false, BORDER));
    let saves = (1..=until).filter(|&f| see(&mut w, f, if shows(f) { &lit } else { &dark }, format!("state {f}").as_bytes())).collect();
    (w, saves)
}

#[test]
fn test_two_frames_running_and_the_state_before() {
    let scr = watched();
    let (w, saves) = watch(&scr, &scr, 100, |f| (10..=15).contains(&f));
    assert_eq!((w.found, w.screen, w.state()), (Some(11), Some(0), Some(&b"state 10"[..])));
    assert_eq!(saves, (1..12).collect::<Vec<_>>()); // a state every frame until it is found
}

#[test]
fn test_one_frame_with_the_state_before_it() {
    // 666's loader shows its screen for one frame: the game's code clears it the next.
    let scr = watched();
    let (w, _) = watch(&scr, &scr, 100, |f| f == 10 || f == 12);
    assert_eq!((w.found, w.screen, w.state()), (Some(10), Some(0), Some(&b"state 9"[..])));
    // no state from the frame before: not kept
    let (w, _) = watch(&scr, &scr, 2, |f| f == 1);
    assert_eq!(w.found, None);
}

#[test]
fn test_another_screen_or_a_late_one_is_not_it() {
    let scr = watched();
    let (w, _) = watch(&scr, &screen_bytes(2, 0, 0x0F, 0..192), 100, |_| true);
    assert_eq!(w.found, None);
    let (w, _) = watch(&scr, &scr, 50, |f| f > 80);
    assert_eq!(w.found, None);
}

#[test]
fn test_flashing_cells_are_left_out() {
    let mut scr = watched();
    scr[6144..6144 + 64].fill(0x80 | 6 | 1 << 3);
    let (w, _) = watch(&scr, &scr, 100, |f| f >= 5);
    assert_eq!(w.found, Some(6));
    let mut w = Watch::new(std::slice::from_ref(&scr), 10);
    for f in [1, 2] {
        see(&mut w, f, &frame(Some(&scr), true, BORDER), b"s");
    }
    assert_eq!(w.found, Some(2));
}

#[test]
fn test_any_border() {
    let scr = watched();
    let mut w = Watch::new(std::slice::from_ref(&scr), 10);
    for f in [1, 2] {
        see(&mut w, f, &frame(Some(&scr), false, (48, 48)), b"s");
    }
    assert_eq!(w.found, Some(2));
}

#[test]
fn test_colours_must_map_one_to_one() {
    let pts = [(0, 0, 1), (1, 0, 2), (2, 0, 1), (3, 0, 2)];
    assert!(zx::matches(&pts, |x, _| 10 + x as u32 % 2));
    assert!(!zx::matches(&pts, |_, _| 10)); // two colours shown as one
    assert!(!zx::matches(&pts[..1], |_, _| 10)); // one colour proves nothing
}

#[test]
fn test_bitmap_fallback_catches_overlay_and_prefers_richer_frame() {
    let mut scr = screen_bytes(6, 1, 0x3C, 40..150);
    // Give the upper half distinct ink/paper colours so a fade reduces unique colours.
    scr[6144 + 6 * 32..6144 + 8 * 32].fill(7 | 2 << 3);
    scr[6144 + 8 * 32..6144 + 10 * 32].fill(5);

    // A 1-row colour highlight bar over the screen alters ~2% of pixels but stays caught.
    let mut bar = scr.clone();
    bar[6144 + 10 * 32..6144 + 11 * 32].fill(0x40 | 6);
    bar[6144 + 11 * 32..6144 + 12 * 32].fill(0x40 | 5);
    let mut w = Watch::new(std::slice::from_ref(&scr), 20);
    see(&mut w, 1, &frame(None, false, BORDER), b"s1");
    see(&mut w, 2, &frame(Some(&bar), false, BORDER), b"s2");
    see(&mut w, 3, &frame(Some(&bar), false, BORDER), b"s3");
    assert_eq!((w.found, w.screen, w.state()), (Some(3), Some(0), Some(&b"s2"[..])));

    // A frame that loses colours while fading out selects the richer earlier frame.
    let mut faded = scr.clone();
    faded[6144 + 6 * 32..6144 + 10 * 32].fill(6 | 1 << 3);
    let mut w = Watch::new(std::slice::from_ref(&scr), 20);
    see(&mut w, 7, &frame(None, false, BORDER), b"s7");
    see(&mut w, 8, &frame(Some(&scr), false, BORDER), b"s8");
    see(&mut w, 9, &frame(Some(&faded), false, BORDER), b"s9");
    assert_eq!((w.found, w.screen, w.state()), (Some(8), Some(0), Some(&b"s7"[..])));

    // Blank and unrelated screens remain rejected.
    let mut w = Watch::new(std::slice::from_ref(&scr), 20);
    see(&mut w, 1, &frame(None, false, BORDER), b"s1");
    see(&mut w, 2, &frame(None, false, BORDER), b"s2");
    see(&mut w, 3, &frame(Some(&screen_bytes(2, 0, 0x0F, 0..192)), false, BORDER), b"s3");
    see(&mut w, 4, &frame(Some(&screen_bytes(2, 0, 0x0F, 0..192)), false, BORDER), b"s4");
    assert_eq!(w.found, None);
}

// -- the ROM font -----------------------------------------------------------------------------

/// The ROM font itself isn't here, so a made-up character stands in for it.
const GLYPH: [u8; 8] = [0x00, 0x1E, 0x21, 0x21, 0x3F, 0x21, 0x21, 0x00];
const W: usize = 320;
const H: usize = 240;

/// A 320 by 240 frame, `rows(cx, cy)` giving each cell's ink.
fn cells(border: u32, ink: u32, rows: impl Fn(usize, usize) -> [u8; 8]) -> Vec<u32> {
    let mut px = vec![border; W * H];
    for cy in 0..24 {
        for cx in 0..32 {
            let r = rows(cx, cy);
            for y in 0..8 {
                for x in 0..8 {
                    px[(24 + cy * 8 + y) * W + 32 + cx * 8 + x] = if r[y] & (128 >> x) != 0 { ink } else { 0 };
                }
            }
        }
    }
    px
}

/// `n` cells of the character, then `other` cells of a blob.
fn page(n: usize, other: usize) -> Vec<u32> {
    cells(0xC0, 0xFFFFFF, |cx, cy| match cy * 32 + cx {
        k if k < n => GLYPH,
        k if k < n + other => [0xF0; 8],
        _ => [0; 8],
    })
}

fn made_up_font() -> Font {
    Font::new([zx::glyph(GLYPH)])
}

/// zx::text's two counts.
fn rom_text(px: &[u32], font: &Font) -> (usize, usize) {
    let t = zx::text(px, W, H, font);
    (t.rom, t.filled)
}

fn font_text(px: &[u32]) -> (usize, usize) {
    let t = zx::text(px, W, H, Font::rom());
    (t.any, t.filled)
}

#[test]
fn test_cells_in_the_font() {
    let font = made_up_font();
    assert_eq!(rom_text(&page(30, 0), &font), (30, 30));
    assert_eq!(rom_text(&page(30, 40), &font), (30, 70));
    let inverse: Vec<u32> = page(5, 0)
        .iter()
        .map(|&p| match p {
            0 => 0xFFFFFF,
            0xFFFFFF => 0,
            p => p,
        })
        .collect();
    assert_eq!(rom_text(&inverse, &font).0, 5); // INVERSE or a flash: either colour is ink
    assert_eq!(rom_text(&page(30, 0), Font::rom()), (0, 30)); // not the ROM's font
}

#[test]
fn test_basics_own_screen() {
    // A listing: the ROM's font, black on BASIC's white, border and all. A game's page in the
    // ROM's font but its own colours, or in its own font, isn't the machine's.
    let of = |white: u32| [[white; 100].to_vec(), vec![0; 20]].concat();
    let listing = of(0xC6C3C6); // Fuse Standard's white in the core's 16-bit pixels
    assert!(zx::basic_screen(&listing, 87, 87));
    assert!(zx::basic_screen(&of(0xC6C6C6), 87, 87));
    assert!(!zx::basic_screen(&of(0xFFFFFF), 87, 87)); // bright white
    assert!(!zx::basic_screen(&listing, 80, 87));
    assert!(!zx::basic_screen(&listing, 0, 0));
    assert!(!zx::basic_screen(&of(0x0000C6), 87, 87));
}

#[test]
fn test_basics_own_words_tell_its_screen() {
    assert!(zx::basic_says("0 OK, 0:1"));
    assert!(zx::basic_says("R Tape loading error, 0:1"));
    assert!(zx::basic_says("Program: JETMAN"));
    assert!(zx::basic_says("  10 REM A GAME\n  20 PRINT AT 1,1"));
    assert!(zx::basic_says("\n\n  K"));
    assert!(!zx::basic_says("1 KEYBOARD\n2 KEMPSTON\n0 START GAME"));
    assert!(!zx::basic_says("HOW MANY PLAYERS ?"));
}

#[test]
fn test_the_fingerprints() {
    assert_eq!(Font::rom().len(), 95);
    assert!(!Font::rom().has(0)); // space is no character
    assert_eq!(zx::text(&[0; 100], 10, 10, Font::rom()), zx::Text::default());
}

/// A made-up font: each letter's own two bars, in columns 1 to 6, rows 1 to 6.
fn letter(k: usize) -> [u8; 8] {
    let mut rows = [0; 8];
    for r in &mut rows[1..7] {
        *r = 0x40 >> (k % 6) | 0x02 << (k / 6 % 5);
    }
    rows[1 + k % 5] |= 0x3E;
    rows
}

const WORDS: &str = "the quick brown fox jumps over the lazy dog and runs away from the hen";

fn letters() -> impl Iterator<Item = (usize, [u8; 8])> {
    WORDS.bytes().enumerate().filter(|(_, c)| *c != b' ').map(|(i, c)| (i, letter((c - b'a') as usize)))
}

fn screen(drawn: &BTreeMap<(usize, usize), [u8; 8]>) -> Vec<u32> {
    cells(0xC0, 0xC0C000, |cx, cy| drawn.get(&(cx, cy)).copied().unwrap_or_default())
}

fn is_text(t: (usize, usize)) -> bool {
    let facts = serde_json::json!({"glyphs": t.0, "filled": t.1});
    takes::is_text(facts.as_object().unwrap(), "snap")
}

#[test]
fn test_a_page_of_words_in_its_own_font() {
    let mut drawn = BTreeMap::new();
    for line in 0..4 {
        drawn.extend(letters().map(|(i, l)| ((1 + i % 30, 2 + 2 * line + i / 30 * 8), l)));
    }
    let px = screen(&drawn);
    let (glyphs, filled) = font_text(&px);
    assert_eq!(rom_text(&px, Font::rom()), (0, filled));
    assert!(glyphs as f64 >= 0.9 * filled as f64);
    assert!(is_text((glyphs, filled)));
}

#[test]
fn test_tiles_and_pills_arent() {
    // A maze: walls that run on into the cells beside them, and the same pill over and over.
    let wall = [0xFF, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0xFF];
    let pill = [0, 0, 0, 0x18, 0x18, 0, 0, 0];
    let mut drawn = BTreeMap::new();
    for x in 0..32 {
        drawn.extend([((x, 0), wall), ((x, 23), wall)]);
    }
    for x in 1..31 {
        drawn.extend((2..22).step_by(2).map(|y| ((x, y), pill)));
    }
    let t = font_text(&screen(&drawn));
    assert_eq!(t.0, 0);
    assert!(!is_text(t));
    assert!(!zx::letter(u64::from_be_bytes(wall)));
    assert!(zx::letter(u64::from_be_bytes(letter(3))));
}

#[test]
fn test_a_choice_toggled_in_the_games_own_font() {
    let with = |k| {
        let mut drawn: BTreeMap<_, _> = letters().map(|(i, l)| ((1 + i % 30, 2 + i / 30), l)).collect();
        drawn.insert((5, 20), letter(k));
        screen(&drawn)
    };
    assert_eq!(zx::changed_words(&with(3), &with(4), W, H, Font::rom()), (1, 0));
}

#[test]
fn test_a_sprite_moving_on_a_screen_without_words() {
    let man = [0x18, 0x18, 0x7E, 0x18, 0x18, 0x24, 0x42, 0];
    let at = |x| screen(&BTreeMap::from([((x, 20), man)]));
    assert_eq!(zx::changed_words(&at(5), &at(6), W, H, Font::rom()), (0, 2));
}

#[test]
fn test_a_character_of_the_roms_font() {
    let (a, b) = (page(3, 0), page(4, 0));
    assert_eq!(zx::changed_words(&a, &b, W, H, &made_up_font()), (1, 0));
    assert_eq!(zx::changed_words(&a, &a, W, H, Font::rom()), (0, 0));
}

#[test]
fn test_what_a_key_changed_by_cell() {
    let man = [0x18, 0x18, 0x7E, 0x18, 0x18, 0x24, 0x42, 0];
    let typed = |n: usize| screen(&(0..n).map(|k| ((4 + k, 20), letter(k))).collect());
    let at = |x| screen(&BTreeMap::from([((x, 10), man)]));
    assert_eq!(zx::cells_apart(&at(5), &at(6), W, H), [(10, 5), (10, 6)]);
    assert!(zx::cells_apart(&at(5), &at(5), W, H).is_empty());
    // A word that came up is words; a player is none, and neither is a letter by itself.
    assert_eq!(zx::words_apart(&typed(0), &typed(6), W, H, Font::rom()), (6, 0));
    assert_eq!(zx::words_apart(&at(5), &at(6), W, H, Font::rom()), (0, 2));
    assert_eq!(zx::words_apart(&typed(5), &typed(6), W, H, Font::rom()), (0, 1));
}

#[test]
fn test_a_picture_is_drawn_and_words_arent() {
    let mut page: BTreeMap<_, _> = (0..72).map(|k| ((1 + k % 24, 2 + k / 24), letter(k % 24))).collect();
    assert_eq!(zx::drawn(&screen(&page), W, H, Font::rom()), 0);
    page.extend((0..40).map(|k| ((5 + k % 10, 10 + k / 10), [0xFF, 0x81, 0x81, 0x81, 0x81, 0x81, 0x81, 0xFF])));
    assert_eq!(zx::drawn(&screen(&page), W, H, Font::rom()), 40);
}

#[test]
fn test_a_flashing_picture_is_no_cursor() {
    let man = [0x18, 0x18, 0x7E, 0x18, 0x18, 0x24, 0x42, 0];
    let shown = |m: [u8; 8]| screen(&BTreeMap::from([((5, 20), m)]));
    assert_eq!(zx::cursor(&shown(man), &shown(man.map(|r| !r)), W, H), None);
}

// -- the test snapshot --------------------------------------------------------------------------

#[test]
fn test_szx_to_z80() {
    let mut regs: Vec<u8> = [0x1234u16, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0xFF00, 0x8000].iter().flat_map(|w| w.to_le_bytes()).collect();
    regs.extend([0x3F, 0x85, 1, 1, 1]);
    regs.extend([0; 8]);
    let block = |id: &[u8], body: &[u8]| [id, &(body.len() as u32).to_le_bytes(), body].concat();
    let packed = {
        use std::io::Write;
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(&[5; 16384]).unwrap();
        z.finish().unwrap()
    };
    let mut szx = b"ZXST\x01\x05\x01\x00".to_vec();
    szx.extend(block(b"Z80R", &regs));
    assert!(zxsnap::szx_to_z80(&szx).is_err());
    szx.extend(block(b"SPCR", &[2, 0, 0, 0]));
    szx.extend(block(b"RAMP", &[&[1, 0, 5][..], &packed].concat()));
    for n in [2u8, 0] {
        szx.extend(block(b"RAMP", &[&[0, 0, n][..], &[n; 16384]].concat()));
    }
    szx.extend([0; 16]);
    let z80 = zxsnap::szx_to_z80(&szx).unwrap();
    assert_eq!(z80[..2], [0x12, 0x34]); // A, F
    assert_eq!(z80[6..8], [0, 0]); // PC 0: version 2 or later
    assert_eq!(z80[8..10], [0x00, 0xFF]); // SP
    assert_eq!(z80[11..13], [0x05, 1 | 2 << 1]); // R's low bits; R's bit 7, border 2
    assert_eq!(z80[30..34], [54, 0, 0x00, 0x80]); // version 3, PC
    let at = 32 + 54;
    assert_eq!(z80.len(), at + 3 * (3 + 16384));
    assert_eq!([0, 1, 2].map(|k| z80[at + k * 16387 + 2]), [8, 4, 5]); // 0x4000, 0x8000, 0xC000
    assert_eq!(z80[at + 3..at + 6], [5; 3]); // page 5 (the screen) at 0x4000
}

/// Snake's tape run to its menu under the pinned Fuse, its state rewritten: the snapshot in
/// tests/roms, byte for byte.
#[test]
fn the_test_snapshot_is_made_again_at_the_pin() {
    let cores = std::env::var_os("PICTURE_DISC_CORES").map(PathBuf::from).unwrap_or_else(|| "work/cores".into());
    let so = cores.join("fuse_libretro.so");
    let built = disc::cores::sha256(&so).ok().and_then(|d| disc::cores::commit(&so, &d));
    if built.as_deref() != disc::cores::pins().get("fuse").map(|p| p.commit.as_str()) {
        eprintln!("skipped: no fuse_libretro.so built at its pin in {}", cores.display());
        return;
    }
    let roms = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/roms");
    let here = scratch("snap");
    let system = spectrum();
    let setup = retro::Setup {
        directory: here.clone(),
        options: system.options_map(),
        pads: system.pads.to_vec(),
        wiring: system.wiring_map(),
        clock: None,
        devices: BTreeMap::new(),
        hardware: false,
    };
    let mut core = retro::Core::new(&so, setup).unwrap();
    core.load(std::fs::read(roms.join("snake/snake-1.01.tzx")).unwrap(), "game.tzx", None).unwrap();
    core.run(zxsnap::FRAMES, &BTreeSet::new()).unwrap();
    let state = core.save().unwrap();
    core.close();
    let _ = std::fs::remove_dir_all(&here);
    if !state.starts_with(b"ZXST") {
        eprintln!("skipped: this fuse saves its whole memory; build one without 0002-whole-states.patch to make the snapshot again");
        return;
    }
    let made = zxsnap::szx_to_z80(&state).unwrap();
    assert!(made == std::fs::read(roms.join("snakez80/snake-1.01.z80")).unwrap(), "another snapshot than tests/roms/snakez80's");
}

// -- the system ----------------------------------------------------------------------------------

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pd-zx-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn test_files() {
    for name in ["game.tzx", "game.z80", "game.sna", "game.szx"] {
        assert_eq!(systems::by_extension(name, None).unwrap().id, "zx", "{name}");
    }
    assert_eq!(spectrum().core, "fuse");
    assert_eq!(spectrum().lists, ["Sinclair - ZX Spectrum"]);
}

#[test]
fn test_a_scan_keeps_each_machine_to_its_own_tapes() {
    let dir = scratch("tapes");
    let (spectrum, c64, zip) = (dir.join("snake.tap"), dir.join("zone7.tap"), dir.join("snake.zip"));
    let data = tape(&[b"abc"]);
    std::fs::write(&spectrum, &data).unwrap();
    std::fs::write(&c64, [&b"C64-TAPE-RAW\x01\x00\x00\x00"[..], &[0; 20]].concat()).unwrap();
    let id = |p: &Path, s: Option<&str>| library::read(p, s).map(|d| d.system.unwrap().id).ok();
    assert_eq!(id(&spectrum, None), Some("zx"));
    assert_eq!(id(&c64, None), Some("c64"));
    assert_eq!(id(&spectrum, Some("zx")), Some("zx"));
    assert_eq!(id(&spectrum, Some("c64")), None);
    assert_eq!(id(&c64, Some("zx")), None);
    let entry = disc::zip::Entry { name: "Snake (1.01).tap", size: data.len() as u64, pieces: Box::new(std::iter::once(Ok(data.clone()))) };
    disc::zip::write_stored(vec![entry], &mut std::fs::File::create(&zip).unwrap()).unwrap();
    assert_eq!(id(&zip, None), Some("zx"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_a_script_may_press_keys() {
    let script = |keys: &str| run::read_script(&serde_json::json!({"inputs": [[100, "k:1", 6], [200, keys, 6]]}));
    assert_eq!(script("k:0+a").unwrap().inputs, [(100, "k:1".to_string(), 6), (200, "k:0+a".to_string(), 6)]);
    assert!(script("key_1").is_err());
}

#[test]
fn test_the_recipe_says_how_the_pad_was_wired() {
    assert!(run::wiring(systems::get("nes").unwrap(), "x.nes", None, false, None, None, None).is_empty());
    let w = disc::json::object(run::wiring(spectrum(), "Snake (128K).TZX", None, false, None, None, None));
    assert_eq!(w["pads"], serde_json::json!([1]));
    assert_eq!(w["wiring"]["right"], serde_json::json!(["k:p", "k:d"]));
    assert_eq!(w["content_name"], "game.tzx");
    assert_eq!(run::content_name(systems::get("c64").unwrap(), "Zone7.prg"), "Zone7.prg");
}

#[test]
fn test_the_spectrum_shifts() {
    let key = |id| Some(retro::Control { port: 0, device: 3, id });
    assert_eq!(retro::control("k:shift"), key(304)); // Caps Shift
    assert_eq!(retro::control("k:ctrl"), key(306)); // Symbol Shift
}

// -- pokes, on made-up games ------------------------------------------------------------------------

/// A made-up game, 256 by 192 with no border: its state, a step a frame, and what it draws.
#[derive(Clone)]
struct Game {
    s: [i64; 3],
    step: fn(&mut [i64; 3], &BTreeSet<String>),
    draw: fn(&[i64; 3], &mut Canvas),
    frame: Option<Vec<u8>>,
}

struct Canvas(Vec<u32>);

impl Canvas {
    fn fill(&mut self, x: usize, w: usize, rows: std::ops::Range<usize>, colour: u32) {
        for y in rows {
            self.0[y * 256 + x..y * 256 + x + w].fill(colour);
        }
    }
}

impl Machine for Game {
    fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        for _ in 0..frames {
            (self.step)(&mut self.s, pressed);
        }
        let mut c = Canvas(vec![0; 256 * 192]);
        (self.draw)(&self.s, &mut c);
        self.frame = Some(c.0.iter().flat_map(|p| p.to_le_bytes()).collect());
        Ok(())
    }

    fn save(&mut self) -> Result<Vec<u8>, CoreError> {
        Ok(self.s.iter().flat_map(|v| v.to_le_bytes()).collect())
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
        for (v, b) in self.s.iter_mut().zip(state.as_chunks::<8>().0) {
            *v = i64::from_le_bytes(*b);
        }
        Ok(())
    }

    fn with_frame<R>(&self, f: impl FnOnce(&Frame) -> R) -> Option<R> {
        self.frame.as_ref().map(|data| f(&Frame { width: 256, height: 192, pitch: 1024, format: 1, aspect: 0.0, data }))
    }

    fn ram(&self) -> Option<&[u8]> {
        None
    }
}

/// Whether the game answers a poke at frame `at`, after `presses`.
fn poke(system: &'static System, s: [i64; 3], game: &Game, presses: &[Press], at: u64) -> bool {
    let mut session = Session::new(Game { s, ..game.clone() }, 50.0, system, None, Spill::new(std::env::temp_dir()));
    let mut line = Line::new("script");
    for p in presses {
        line.press(p.frame, &p.buttons, p.hold);
    }
    session.extend(&mut line, at, None, None).unwrap();
    session.poke(&line, line.samples.len() - 1).unwrap()
}

fn down(pressed: &BTreeSet<String>, key: &str) -> i64 {
    pressed.contains(key).into()
}

const MENU: i64 = 0;
const LEVEL: i64 = 1;
const PASSWORD: i64 = 2;
const PLAY: i64 = 3;
const SKILLS: i64 = 4;

/// A game read only from number keys: a menu where holding 1 for 10
/// frames starts it and holding 2 opens another page; play, a ship that 7 moves right and 6
/// left for as long as they are held; or Snake's menu, where a number key picks a skill
/// level, the lowest of those down, and a mark shows it. Its state: scene, x, frames held.
fn keyed() -> Game {
    Game {
        s: [0; 3],
        frame: None,
        step: |s, pressed| match s[0] {
            SKILLS => {
                if let Some(n) = (1..=9).find(|n| pressed.contains(&format!("k:{n}"))) {
                    s[1] = 20 * n;
                }
            }
            PLAY => s[1] += down(pressed, "k:7") - down(pressed, "k:6"),
            MENU => {
                let (one, two) = (down(pressed, "k:1"), down(pressed, "k:2"));
                s[2] = if one + two > 0 { s[2] + 1 } else { 0 };
                if s[2] >= 10 {
                    s[0] = if one == 1 { LEVEL } else { PASSWORD };
                }
            }
            _ => {}
        },
        draw: |s, c| match s[0] {
            LEVEL | PASSWORD => (0..192).step_by(2).for_each(|y| c.fill(0, 256, y..y + 1, if s[0] == LEVEL { 0xC00000 } else { 0xC0 })),
            PLAY => c.fill(s[1] as usize, 8, 90..98, 0xC0C000),
            _ => {
                c.fill(60, 140, 40..60, 0x00C000);
                if s[0] == SKILLS {
                    c.fill(s[1] as usize, 8, 70..76, 0xC0C0C0);
                }
            }
        },
    }
}

#[test]
fn test_a_scripts_own_number_key_isnt_held_with_the_pokes() {
    // Snake's script pressed 1 (its skill level) in the second before the poke: held over it,
    // the poke's 2 lost to the 1 while both were down, so tapping 2 and holding it differed,
    // and the menu answered (2026-12-16). A pair is held after it now.
    assert!(!poke(spectrum(), [SKILLS, 100, 0], &keyed(), &[Press::new(260, "k:1", 6)], 300));
    assert!(!poke(spectrum(), [SKILLS, 100, 0], &keyed(), &[], 300));
}

#[test]
fn test_play_on_sinclair_keys_answers() {
    assert!(poke(spectrum(), [PLAY, 100, 0], &keyed(), &[], 300));
}

#[test]
fn test_a_menus_number_choices_dont() {
    assert!(!poke(spectrum(), [MENU, 100, 0], &keyed(), &[], 300));
}

#[test]
fn test_the_pairs() {
    let pokes = spectrum().pokes;
    assert_eq!(pokes[..2], [("right", "left"), ("up", "down")]);
    assert!(pokes[2..].iter().all(|(a, b)| pick::numbers(a) && pick::numbers(b)));
    assert!(!pick::numbers("right") && !pick::numbers("k:p+k:d"));
}

/// A made-up compiled-BASIC menu: it draws itself a row of 8 a step, a step every 6 frames,
/// and its loop runs slower while a key is down (every 8 frames with Right, 10 with Left),
/// as ParaZXland's did. Its state: rows drawn, ticks.
fn drawing() -> Game {
    Game {
        s: [0; 3],
        frame: None,
        step: |s, pressed| {
            s[1] += 1;
            let every = if pressed.contains("right") {
                8
            } else if pressed.contains("left") {
                10
            } else {
                6
            };
            if s[1] >= every {
                (s[0], s[1]) = ((s[0] + 1).min(24), 0);
            }
        },
        draw: |s, c| (40..216).step_by(3).for_each(|x| c.fill(x, 1, 0..8 * s[0] as usize, 0xC0C0C0)),
    }
}

#[test]
fn test_a_menu_drawing_itself_doesnt_answer() {
    // Held from frame 100 to 150, Right has it 22 rows down and Left 21, where pressing
    // nothing left it full: two screens that differ, both of them screens it drew by itself
    // on the way.
    assert!(!poke(spectrum(), [0; 3], &drawing(), &[], 150));
}

#[test]
fn test_play_still_answers() {
    let ship = Game {
        s: [0; 3],
        frame: None,
        step: |s, pressed| s[0] += down(pressed, "right") - down(pressed, "left"),
        draw: |s, c| c.fill(s[0] as usize, 8, 90..98, 0xC0C000),
    };
    assert!(poke(spectrum(), [100, 0, 0], &ship, &[], 150));
}

#[test]
fn test_a_game_that_reads_its_keys_now_and_then() {
    // It reads its keys only every 1.5 s, holding still in between: a party that Right moves
    // on a step, Left back, as 3D Dungeon's view did. States are 48 frames apart: from the
    // one at 240 to 294 the game never reads its keys (at 225 and 300); from 144 it does, at
    // 150 and 225.
    let rare = Game {
        s: [0; 3],
        frame: None,
        step: |s, pressed| {
            s[0] += 1;
            if s[0] % 75 == 0 {
                s[1] += 8 * (down(pressed, "right") - down(pressed, "left"));
            }
        },
        draw: |s, c| {
            c.fill(40, 176, 40..150, 0xC00000);
            c.fill(s[1] as usize, 8, 90..98, 0xC0C000);
        },
    };
    assert!(spectrum().poke_longer);
    assert!(poke(spectrum(), [0, 100, 0], &rare, &[], 294));
    let once: &'static System = Box::leak(Box::new(System { poke_longer: false, ..spectrum().clone() }));
    assert!(!poke(once, [0, 100, 0], &rare, &[], 294));
}

// -- the walk -------------------------------------------------------------------------------------------

fn blank(width: usize, height: usize) -> Grid {
    Grid { width, height, cells: vec![0; width * height] }
}

fn paint(g: &mut Grid, x: std::ops::Range<usize>, y: std::ops::Range<usize>, colour: u32) {
    for y in y {
        g.cells[y * g.width + x.start..y * g.width + x.end].fill(colour);
    }
}

fn zx_walker() -> Walker {
    Walker::new(&walk::walk_of("zx").unwrap(), 50.0, false, &[], &[])
}

#[test]
fn test_waits_while_the_tape_loads() {
    let mut w = zx_walker();
    let mut presses = Vec::new();
    for f in (6..60 * 50).step_by(6) {
        let mut whole = blank(160, 120);
        if f < 40 * 50 {
            for y in 0..120 {
                paint(&mut whole, 0..160, y..y + 1, [2, 5][y / 3 % 2]);
            }
            paint(&mut whole, 16..144, 12..108, 0);
        } else {
            paint(&mut whole, 40..120, 50..51, 6); // the game's title, not a flat screen
        }
        let mut inner = blank(128, 96);
        for y in 0..96 {
            inner.cells[y * 128..(y + 1) * 128].copy_from_slice(&whole.row(12 + y)[16..144]);
        }
        presses.extend(w.step(f as u64, &Rc::new(inner), Some(&whole), &mut String::new));
    }
    assert!(presses[0].frame >= 40 * 50);
    assert_eq!(presses[0].buttons, "k:space");
    assert!(w.ran);
}

#[test]
fn test_a_press_took_by_what_shows() {
    let (mut title, mut play) = (blank(128, 96), blank(128, 96));
    paint(&mut title, 20..100, 10..20, 6); // a logo
    paint(&mut play, 2..10, 2..3, 7); // a score
    paint(&mut play, 60..64, 90..91, 5); // a ship
    assert!(walk::differ(&title, &play) < walk::TOOK);
    assert!(walk::shown_apart(&title, &play) > walk::TOOK);
    assert_eq!(walk::shown_apart(&title, &title), 0.0);
    assert_eq!(walk::shown_apart(&blank(1, 1), &blank(1, 1)), 0.0);
}

#[test]
fn test_a_menu_cycling_its_colours_takes_no_press() {
    // A few words lit a quarter at a time, the light moving on every second, change half of
    // what shows by themselves: a press there took only when it changes more than that.
    let mut w = zx_walker();
    let mut chose: Option<u64> = None;
    for f in (6..40 * 50).step_by(6) {
        let mut g = blank(128, 96);
        paint(&mut g, 20..100, 10..14, 2);
        let lit = 20 + (f as usize / 50 % 4) * 20;
        paint(&mut g, lit..lit + 20, 10..14, 3);
        if chose.is_some_and(|c| f > c) {
            paint(&mut g, 10..118, 40..90, 4);
        }
        let presses = w.step(f, &Rc::new(g), None, &mut String::new);
        if chose.is_none() && presses.iter().any(|p| p.buttons == "k:return") {
            chose = Some(presses[0].frame);
        }
    }
    let first = |key: &str| w.log[..3].iter().map(|p| p[key].clone()).collect::<Vec<_>>();
    assert_eq!(first("buttons"), ["k:space", "a", "k:return"]);
    assert_eq!(first("took"), [false, false, true]);
    let (change, idle) = (w.log[0]["change"].as_f64().unwrap(), w.log[0]["idle"].as_f64().unwrap());
    assert!(change > walk::TOOK);
    assert!(idle >= change);
}

#[test]
fn test_the_moves_are_keys_and_fire() {
    let moves = walk::walk_of("zx").unwrap().moves;
    assert_eq!(moves[..3].iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["k:space", "a", "k:return"]);
    for b in moves.iter().flat_map(|m| m.0.split([',', '+'])) {
        assert!(retro::control(b).is_some(), "{b}");
    }
}

#[test]
fn test_inner() {
    let px: Vec<u32> = (0..320 * 240).collect();
    let (inner, w, h) = pixels::inner(&px, 320, 240, Some((256, 192)));
    assert_eq!((w, h, inner.len()), (256, 192, 256 * 192));
    assert_eq!(inner[0], 24 * 320 + 32);
    assert_eq!(pixels::inner(&px, 320, 240, None), (px.clone(), 320, 240));
    assert_eq!(pixels::inner(&px, 200, 100, Some((256, 192))), (px.clone(), 200, 100));
}

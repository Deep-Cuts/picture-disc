//! Pure-pixel detectors for broken or noisy computer frames (decrunch snow and
//! C64 BASIC-blue PETSCII garbage screens).

use std::collections::{HashMap, HashSet};

use crate::pixels::Tally;

const C64_CORE_W: usize = 320;
const C64_CORE_H: usize = 200;

const C64_LIGHT_BLUE: [u32; 2] = [0x8274E8, 0x6C5EB5];
const C64_DARK_BLUE: [u32; 2] = [0x4436A9, 0x352879];

/// Hash an 8x8 tile's 64 pixels with 64-bit FNV-1a.
fn hash_tile(tile: &[u32; 64]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for &p in tile {
        for b in p.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01B3);
        }
    }
    h
}

/// Whether a frame shows raw VRAM or colour-RAM decrunch snow: nearly every 8x8
/// tile is unique, with high vertical pixel transitions and either random
/// adjacent tile foreground colours or many tiles holding > 4 colours.
pub fn decrunch_snow(pixels: &[u32], width: usize, height: usize) -> bool {
    if width < 256 || height < 192 || pixels.len() != width * height {
        return false;
    }
    let (cx0, cy0, cw, ch) = if width >= C64_CORE_W && height >= C64_CORE_H {
        ((width - C64_CORE_W) / 2, (height - C64_CORE_H) / 2, C64_CORE_W, C64_CORE_H)
    } else {
        (16, 16, width - 32, height - 32)
    };
    let (tc, tr) = (cw / 8, ch / 8);
    let total = tc * tr;
    if total == 0 {
        return false;
    }
    let mut tally = Tally::default();
    tally.add_all(pixels);
    let bg = tally.most_common().map_or(0, |t| t.0);

    let mut seen: HashSet<u64> = HashSet::with_capacity(total);
    let mut tile_fg: Vec<Option<u32>> = Vec::with_capacity(total);
    let mut v_diff = 0usize;
    let mut gt4 = 0usize;
    let mut tile = [0u32; 64];
    let mut tile_colours = [0u32; 5];
    let mut fg_tally = Tally::default();

    for ty in 0..tr {
        for tx in 0..tc {
            let mut n_col = 0usize;
            let mut overflow = false;
            fg_tally.clear();
            for r in 0..8 {
                let src = (cy0 + ty * 8 + r) * width + cx0 + tx * 8;
                let row = &pixels[src..src + 8];
                tile[r * 8..(r + 1) * 8].copy_from_slice(row);
                for &p in row {
                    if !overflow && !tile_colours[..n_col].contains(&p) {
                        tile_colours[n_col] = p;
                        n_col += 1;
                        if n_col == 5 {
                            overflow = true;
                        }
                    }
                    if p != bg {
                        fg_tally.add(p, 1);
                    }
                }
                if r > 0 {
                    let prev = &tile[(r - 1) * 8..r * 8];
                    let curr = &tile[r * 8..(r + 1) * 8];
                    v_diff += prev.iter().zip(curr).filter(|(a, b)| a != b).count();
                }
            }
            seen.insert(hash_tile(&tile));
            if overflow {
                gt4 += 1;
            }
            tile_fg.push(fg_tally.most_common().map(|t| t.0));
        }
    }

    let uniq_t = seen.len() as f64 / total as f64;
    let v_tr = v_diff as f64 / (total * 56) as f64;
    let t_gt4 = gt4 as f64 / total as f64;
    if uniq_t >= 0.95 && t_gt4 >= 0.11 {
        return true;
    }
    if uniq_t < 0.90 || v_tr < 0.35 {
        return false;
    }

    let (mut h_adj, mut h_diff, mut v_adj, mut v_fdiff) = (0usize, 0usize, 0usize, 0usize);
    for ty in 0..tr {
        for tx in 0..tc {
            let Some(cur) = tile_fg[ty * tc + tx] else { continue };
            if tx + 1 < tc {
                if let Some(right) = tile_fg[ty * tc + tx + 1] {
                    h_adj += 1;
                    h_diff += usize::from(cur != right);
                }
            }
            if ty + 1 < tr {
                if let Some(down) = tile_fg[(ty + 1) * tc + tx] {
                    v_adj += 1;
                    v_fdiff += usize::from(cur != down);
                }
            }
        }
    }
    let fg_hd = h_diff as f64 / h_adj.max(1) as f64;
    let fg_vd = v_fdiff as f64 / v_adj.max(1) as f64;
    fg_hd >= 0.48 && fg_vd >= 0.60
}

/// Whether a C64 frame sits inside the machine's BASIC blues while holding dense
/// PETSCII or crashed-VIC garbage rather than readable BASIC text or clean art.
pub fn c64_petscii_garbage(pixels: &[u32], width: usize, height: usize, glyphs: usize, letters: usize, colours: usize) -> bool {
    if width <= C64_CORE_W || height <= C64_CORE_H || pixels.len() != width * height {
        return false;
    }
    if colours < 3 || glyphs < 220 || letters * 10 > 3 * glyphs {
        return false;
    }
    let (cx0, cy0) = ((width - C64_CORE_W) / 2, (height - C64_CORE_H) / 2);
    let (mut blues, mut b_lb, mut b_total, mut c_db, mut c_total) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for y in 0..height {
        let in_y = (cy0..cy0 + C64_CORE_H).contains(&y);
        let row = &pixels[y * width..(y + 1) * width];
        for (x, &p) in row.iter().enumerate() {
            let lb = C64_LIGHT_BLUE.contains(&p);
            let db = C64_DARK_BLUE.contains(&p);
            if lb || db {
                blues += 1;
            }
            if in_y && (cx0..cx0 + C64_CORE_W).contains(&x) {
                c_total += 1;
                c_db += usize::from(db);
            } else {
                b_total += 1;
                b_lb += usize::from(lb);
            }
        }
    }
    let total = (width * height) as f64;
    blues as f64 >= 0.70 * total && b_lb as f64 >= 0.60 * b_total.max(1) as f64 && c_db as f64 >= 0.45 * c_total.max(1) as f64
}

/// Whether a C64 core area is filled almost entirely by one repeated non-flat 8x8 tile
/// (for example a uniform repeated-glyph decrunch fill screen).
pub fn uniform_tile_fill(pixels: &[u32], width: usize, height: usize) -> bool {
    if width < C64_CORE_W || height < C64_CORE_H || pixels.len() != width * height {
        return false;
    }
    let (cx0, cy0) = ((width - C64_CORE_W) / 2, (height - C64_CORE_H) / 2);
    let (tc, tr) = (C64_CORE_W / 8, C64_CORE_H / 8);
    let mut counts: HashMap<u64, (usize, bool)> = HashMap::new();
    let mut tile = [0u32; 64];
    for ty in 0..tr {
        for tx in 0..tc {
            let mut non_flat = false;
            let mut first = 0u32;
            for r in 0..8 {
                let src = (cy0 + ty * 8 + r) * width + cx0 + tx * 8;
                let row = &pixels[src..src + 8];
                tile[r * 8..(r + 1) * 8].copy_from_slice(row);
                if r == 0 {
                    first = row[0];
                }
                if !non_flat && row.iter().any(|&p| p != first) {
                    non_flat = true;
                }
            }
            let e = counts.entry(hash_tile(&tile)).or_insert((0, non_flat));
            e.0 += 1;
            e.1 |= non_flat;
        }
    }
    counts.len() <= 2 && counts.values().max_by_key(|(n, _)| *n).is_some_and(|&(n, non_flat)| non_flat && n >= (tc * tr * 9) / 10)
}

/// Whether a rendered native frame is noise or crashed machine garbage for `system`.
pub fn is_noise(system: &str, pixels: &[u32], width: usize, height: usize, glyphs: usize, letters: usize, colours: usize) -> bool {
    system == "c64"
        && (decrunch_snow(pixels, width, height)
            || uniform_tile_fill(pixels, width, height)
            || c64_petscii_garbage(pixels, width, height, glyphs, letters, colours))
}

/// Uppercase text and collapse runs of 3+ space-separated single ASCII alphanumeric chars per segment.
pub fn normalize_text(text: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let upper = line.to_uppercase();
        let mut seg_out: Vec<String> = Vec::new();
        let mut seg = upper.as_str();
        while !seg.is_empty() {
            let trimmed = seg.trim_start_matches(' ');
            if trimmed.is_empty() {
                break;
            }
            let (part, rest) = match trimmed.find("  ") {
                Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
                None => (trimmed, ""),
            };
            seg = rest;
            let tokens: Vec<&str> = part.split_whitespace().collect();
            let mut merged: Vec<String> = Vec::with_capacity(tokens.len());
            let mut i = 0;
            while i < tokens.len() {
                let is_single = |tok: &str| tok.len() == 1 && tok.as_bytes()[0].is_ascii_alphanumeric();
                if is_single(tokens[i]) {
                    let mut j = i + 1;
                    while j < tokens.len() && is_single(tokens[j]) {
                        j += 1;
                    }
                    if j - i >= 3 {
                        merged.push(tokens[i..j].concat());
                    } else {
                        for tok in &tokens[i..j] {
                            merged.push((*tok).to_string());
                        }
                    }
                    i = j;
                } else {
                    merged.push(tokens[i].to_string());
                    i += 1;
                }
            }
            if !merged.is_empty() {
                seg_out.push(merged.join(" "));
            }
        }
        if !seg_out.is_empty() {
            out_lines.push(seg_out.join(" "));
        }
    }
    out_lines.join(" ")
}

fn walk_input_garbage(t: &str) -> bool {
    if t.contains("10NYA") || t.contains("10?NYA") || t.contains("10NL") {
        return true;
    }
    let mut run = 0usize;
    for b in t.bytes() {
        if matches!(b, b'Q' | b'A' | b'O' | b'P') {
            run += 1;
            if run >= 12 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

/// Whether a frame is a sparse wait/stop-tape or play-again utility prompt screen.
pub fn is_utility_screen(text: &str, bg: f64, colours: usize, glyphs: usize, filled: usize, letters: usize, lines: usize) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let t = normalize_text(text);
    if colours <= 4 && bg >= 0.75 && walk_input_garbage(&t) {
        return true;
    }
    let wait_msg = [
        "PLEASE WAIT",
        "STOP YOUR CASSETTE",
        "STOP THE TAPE",
        "STOP TAPE",
        "STOP CASSETTE",
        "PARA LA CINTA",
        "PARE LA CINTA",
        "PARAR LA CINTA",
        "DETENGA LA CINTA",
        "PARA EL CASETTE",
        "PARE EL CASETTE",
        "PARA EL CASSETTE",
        "PARE EL CASSETTE",
        "TURN TAPE TO SIDE",
        "TURN THE TAPE",
        "TURN CASSETTE",
        "FLIP THE TAPE",
        "ARRETEZ LA CASSETTE",
        "FERMA IL NASTRO",
        "DECRUNCHING",
    ];
    if colours <= 4 && letters <= 160 && wait_msg.iter().any(|m| t.contains(m)) {
        return true;
    }
    if colours <= 6 && letters <= 160 && t.contains("CRUNCH") && (t.contains("WAIT") || t.contains("WAS HERE") || t.contains("BY")) {
        return true;
    }
    let again_msg = ["OTRA PARTIDA", "ALTRA PARTITA", "PLAY AGAIN", "ANOTHER GAME", "NOCH EINMAL", "UNE AUTRE PARTIE"];
    let short_try_again = t.contains("TRY AGAIN") && !t.contains("COMMAND") && !t.contains("UNDERSTAND") && lines <= 4;
    let text_dominated =
        (colours <= 4 && bg >= 0.85 && filled > 0 && glyphs * 2 >= filled) || (colours <= 3 && lines <= 7 && letters <= 140);
    text_dominated && (again_msg.iter().any(|m| t.contains(m)) || short_try_again)
}

/// Whether a frame is a boilerplate prompt/splash that should not be picked as a title.
#[allow(clippy::too_many_arguments)]
pub fn is_title_prompt(
    text: &str,
    bg: f64,
    detail: f64,
    colours: usize,
    glyphs: usize,
    filled: usize,
    letters: usize,
    lines: usize,
) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let t = normalize_text(text);
    let instr_yn = bg >= 0.85
        && colours <= 4
        && lines <= 4
        && filled > 0
        && glyphs * 10 >= filled * 7
        && ((t.contains("INSTRUCT") && (t.contains("Y/N") || t.contains("J/N") || t.contains("S/N") || t.contains("YES OR NO")))
            || t.contains("DO YOU WANT INSTRUCTIONS")
            || t.contains("DO YOU REQUIRE INSTRUCTIONS")
            || t.contains("WOULD YOU LIKE INSTRUCTIONS")
            || t.contains("NEED INSTRUCTIONS"));
    if instr_yn {
        return true;
    }
    let joy_kbd = bg >= 0.85
        && colours <= 4
        && detail < 0.05
        && lines <= 6
        && filled > 0
        && glyphs * 10 >= filled * 5
        && t.contains("JOYSTICK")
        && t.contains("KEYBOARD")
        && (t.contains("OPTIONS") || t.contains("SELECT") || t.contains("DEFINE KEYS") || t.contains("J/K") || t.contains("?"));
    if joy_kbd {
        return true;
    }
    let drive_choice = lines <= 4 && t.contains("1 DRIVE") && t.contains("2 DRIVE");
    if drive_choice {
        return true;
    }
    let legal_warning =
        bg >= 0.70 && colours <= 4 && t.contains("COPYRIGHT WARNING") && (t.contains("COPYING") || t.contains("PROHIBITED"));
    if legal_warning {
        return true;
    }
    let object_page = bg >= 0.85
        && colours <= 3
        && filled > 0
        && filled <= 120
        && glyphs * 10 >= filled * 8
        && (t.contains("OBJECT OF THE GAME") || (colours <= 2 && t.contains("PRESS ") && t.contains("TO CONTINUE")));
    if object_page {
        return true;
    }
    let controls_menu = filled > 0
        && filled <= 120
        && lines <= 8
        && glyphs * 20 >= filled * 17
        && (t.contains("CONTROLS") || t.contains("CONTROL ?"))
        && (t.contains("KEMPSTON") || t.contains("SINCLAIR") || t.contains("CURSOR") || t.contains("INTERFACE"))
        && (t.contains("CHOICE") || t.contains("SELECT") || t.contains("ENTER"));
    if controls_menu {
        return true;
    }
    let bare_presents = bg >= 0.97 && detail < 0.02 && lines <= 3 && filled <= 80 && (t.contains("PRESENTS") || t.contains("PRESENT"));
    if bare_presents {
        return true;
    }
    let freezer =
        bg >= 0.80 && colours <= 4 && lines <= 4 && (t.contains("ISEPIC") || t.contains("ACTION REPLAY") || t.contains("FINAL CARTRIDGE"));
    if freezer {
        return true;
    }
    let copy_chain = colours <= 6 && lines <= 10 && (t.contains("COPY CHAIN") || t.contains("COPYCHAIN"));
    if copy_chain {
        return true;
    }
    bg >= 0.95
        && detail < 0.025
        && lines <= 3
        && letters <= 40
        && (t.contains("PLAYER 1") || t.contains("PLAYER ONE"))
        && (t.contains("ROUND") || t.contains("STAGE") || t.contains("LEVEL") || t.contains("WAVE") || t.contains("READY"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const C64_WIDTH: usize = 384;
    const C64_HEIGHT: usize = 272;
    const C64_CORE_X0: usize = 32;
    const C64_CORE_Y0: usize = 36;

    fn c64_basic_frame(extra: impl Fn(usize, usize) -> Option<u32>) -> Vec<u32> {
        let mut px = vec![C64_LIGHT_BLUE[0]; C64_WIDTH * C64_HEIGHT];
        for y in C64_CORE_Y0..C64_CORE_Y0 + C64_CORE_H {
            for x in C64_CORE_X0..C64_CORE_X0 + C64_CORE_W {
                px[y * C64_WIDTH + x] = extra(x, y).unwrap_or(C64_DARK_BLUE[0]);
            }
        }
        px
    }

    #[test]
    fn decrunch_snow_detects_random_tiles_and_spares_clean_art() {
        let (w, h) = (C64_WIDTH, C64_HEIGHT);
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        let palette = [
            0x000000u32,
            0xFFFFFF,
            0x68372B,
            0x70A4B2,
            0x6F3D86,
            0x588D43,
            0x352879,
            0xB8C76F,
            0x6F4F25,
            0x433900,
            0x9A6759,
            0x444444,
            0x6C6C6C,
            0x9AD284,
            0x6C5EB5,
            0x959595,
        ];
        let snow: Vec<u32> = (0..w * h)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                palette[(seed as usize) % palette.len()]
            })
            .collect();
        assert!(decrunch_snow(&snow, w, h));
        assert!(is_noise("c64", &snow, w, h, 0, 0, 16));
        assert!(!is_noise("zx", &snow, w, h, 0, 0, 16));

        let art: Vec<u32> = (0..h).flat_map(|y| (0..w).map(move |x| palette[((x / 32) + (y / 32)) % palette.len()])).collect();
        assert!(!decrunch_snow(&art, w, h));
    }

    #[test]
    fn c64_petscii_garbage_catches_dense_non_text_and_spares_basic_text_and_art() {
        let px = c64_basic_frame(|x, y| ((x + y) % 13 == 0 && y < 140).then_some(0x575757));
        assert!(c64_petscii_garbage(&px, C64_WIDTH, C64_HEIGHT, 350, 90, 3));
        assert!(!c64_petscii_garbage(&px, C64_WIDTH, C64_HEIGHT, 300, 220, 2));
        assert!(!c64_petscii_garbage(&px, C64_WIDTH, C64_HEIGHT, 150, 40, 5));
    }

    #[test]
    fn normalize_text_collapses_spaced_single_chars_per_segment() {
        assert_eq!(normalize_text("  p r e s e n t s  "), "PRESENTS");
        assert_eq!(normalize_text("P L A Y E R   1\nR O U N D   0 1"), "PLAYER 1 ROUND 0 1");
        assert_eq!(normalize_text("A B  C D E"), "A B CDE");
        assert_eq!(normalize_text("PRESS  S  TO START"), "PRESS S TO START");
    }

    #[test]
    fn utility_screen_catches_wait_tape_and_play_again_and_spares_games() {
        assert!(is_utility_screen("PLEASE WAIT...", 0.90, 2, 12, 12, 10, 1));
        assert!(is_utility_screen("Stop Your Cassette\nThen ENTER", 0.92, 2, 65, 65, 57, 4));
        assert!(is_utility_screen("PARA LA CINTA\nPULSA UNA TECLA", 0.90, 3, 20, 35, 32, 2));
        assert!(is_utility_screen("QUIERES OTRA PARTIDA S/N", 0.92, 2, 24, 24, 20, 1));
        assert!(is_utility_screen("UN'ALTRA PARTITA? (s/n)", 0.75, 3, 71, 71, 66, 7));
        assert!(is_utility_screen("TRY AGAIN?", 0.90, 4, 10, 10, 8, 1));
        assert!(!is_utility_screen("PLEASE WAIT", 0.50, 8, 10, 100, 10, 1));
        assert!(!is_utility_screen("PRESS FIRE TO START", 0.90, 2, 20, 20, 16, 1));
        assert!(!is_utility_screen("   ", 0.99, 2, 0, 0, 0, 0));
        // Spanish cassette and flip-tape prompts.
        assert!(is_utility_screen("PARA EL CASETTE", 0.92, 2, 15, 15, 13, 1));
        assert!(is_utility_screen("PARA EL CASSETTE", 0.92, 2, 16, 16, 14, 1));
        assert!(is_utility_screen("TURN TAPE TO SIDE B", 0.92, 2, 19, 19, 16, 1));
        assert!(is_utility_screen("FLIP THE TAPE", 0.92, 2, 13, 13, 11, 1));
        // Adventure parser responses mentioning TRY AGAIN are spared.
        assert!(!is_utility_screen("I DON'T UNDERSTAND THAT COMMAND\nTRY AGAIN", 0.90, 2, 40, 40, 34, 2));
        assert!(!is_utility_screen("TRY AGAIN\nLINE 2\nLINE 3\nLINE 4\nLINE 5", 0.90, 2, 40, 40, 30, 5));
        // Walk-typed garbage echoed into BASIC INPUT or name fields.
        assert!(is_utility_screen("10nya2", 0.90, 2, 6, 6, 3, 1));
        assert!(is_utility_screen("10nL", 0.90, 2, 4, 4, 2, 1));
        assert!(is_utility_screen("ENTER NAME: PPQQPPPAAOOOPPQQ", 0.90, 2, 28, 28, 25, 1));
        assert!(!is_utility_screen("ENTER NAME: AAQQOOBB", 0.90, 2, 20, 20, 18, 1));
        // Colourful custom-charset screens whose RAM bytes look like Q/A/O/P are spared.
        assert!(!is_utility_screen("QQQQAAAAOOOOPPPP", 0.57, 11, 354, 1025, 7, 1));
    }

    #[test]
    fn title_prompt_catches_boilerplate_and_spares_rich_titles() {
        assert!(is_title_prompt("Instructionen (j/n)", 0.91, 0.01, 3, 19, 19, 18, 1));
        assert!(is_title_prompt("Instructions (Y/N)?", 0.90, 0.01, 2, 18, 18, 15, 1));
        assert!(is_title_prompt("DO YOU WANT INSTRUCTIONS", 0.90, 0.02, 2, 24, 24, 21, 1));
        assert!(is_title_prompt("DO YOU REQUIRE INSTRUCTIONS", 0.90, 0.02, 2, 27, 27, 24, 1));
        assert!(is_title_prompt("WOULD YOU LIKE INSTRUCTIONS", 0.90, 0.02, 2, 27, 27, 24, 1));
        assert!(is_title_prompt("NEED INSTRUCTIONS", 0.90, 0.02, 2, 17, 17, 16, 1));
        assert!(is_title_prompt("1. JOYSTICK\n2. KEYBOARD\nSELECT OPTION", 0.90, 0.02, 3, 30, 40, 25, 3));
        assert!(!is_title_prompt("BIG GAME\nJOYSTICK OR KEYBOARD\nSELECT", 0.60, 0.12, 12, 30, 120, 25, 3));
        assert!(is_title_prompt("SELECT:\n1 DRIVE\n2 DRIVE", 0.90, 0.02, 2, 20, 20, 16, 3));
        assert!(is_title_prompt("COPYRIGHT WARNING\nUNAUTHORISED COPYING PROHIBITED", 0.85, 0.04, 2, 40, 40, 35, 2));
        assert!(!is_title_prompt("BIG GAME\nCOPYRIGHT 1986", 0.85, 0.04, 2, 20, 20, 16, 2));
        assert!(is_title_prompt("The object of the game\nis to win", 0.92, 0.02, 2, 67, 67, 58, 4));
        assert!(is_title_prompt("Press C to continue", 0.92, 0.02, 2, 19, 19, 16, 1));
        assert!(!is_title_prompt("Press C to continue", 0.92, 0.02, 3, 19, 19, 16, 1));
        assert!(is_title_prompt("Controls ?\n1 Cursor\n2 Sinclair\n3 Kempston\nEnter choice", 0.88, 0.04, 4, 87, 87, 80, 5));
        assert!(is_title_prompt("STUDIO\nP R E S E N T S", 0.98, 0.01, 4, 20, 30, 14, 2));
        assert!(is_title_prompt("P L A Y E R   1\nR O U N D   0 1", 0.98, 0.01, 8, 55, 71, 21, 2));
        // Rich colourful title art that mentions PRESENTS is spared.
        assert!(!is_title_prompt("SYSTEMS PRESENTS...\nBIG GAME\nBY AUTHOR\nCOPYRIGHT 1991", 0.95, 0.038, 16, 94, 192, 55, 4));
        assert!(!is_title_prompt("HERO\nP R E S E N T S", 0.85, 0.08, 12, 30, 200, 12, 2));
        // Cartridge freezer splash screens.
        assert!(is_title_prompt("ISEPIC V1.0", 0.90, 0.02, 2, 11, 11, 7, 1));
        assert!(is_title_prompt("ACTION REPLAY V6", 0.88, 0.02, 3, 16, 16, 12, 1));
        assert!(!is_title_prompt("BIG GAME\nISEPIC EDITION", 0.60, 0.12, 12, 30, 120, 20, 2));
    }

    #[test]
    fn uniform_tile_fill_and_cruncher_wait_filters() {
        let mut fill = vec![0x6F4F25u32; C64_WIDTH * C64_HEIGHT];
        for ty in 0..C64_CORE_H / 8 {
            for tx in 0..C64_CORE_W / 8 {
                for r in 2..6 {
                    let y = C64_CORE_Y0 + ty * 8 + r;
                    let x = C64_CORE_X0 + tx * 8 + 2;
                    fill[y * C64_WIDTH + x] = 0xFFFFFF;
                }
            }
        }
        assert!(uniform_tile_fill(&fill, C64_WIDTH, C64_HEIGHT));
        assert!(is_noise("c64", &fill, C64_WIDTH, C64_HEIGHT, 0, 0, 2));

        let flat = vec![0x6F4F25u32; C64_WIDTH * C64_HEIGHT];
        assert!(!uniform_tile_fill(&flat, C64_WIDTH, C64_HEIGHT));

        assert!(is_utility_screen("SOME CRUNCHER WAS HERE TO CRUNCH THIS!\nPLEASE WAIT", 0.80, 5, 45, 45, 36, 2));
        assert!(is_utility_screen("DECRUNCHING...", 0.90, 2, 14, 14, 11, 1));
        assert!(is_utility_screen("CRUNCHED BY TEAM\nWAIT", 0.85, 6, 20, 20, 17, 2));
        assert!(is_utility_screen("PARE LA CINTA", 0.90, 2, 13, 13, 11, 1));
        assert!(is_title_prompt("COPY CHAIN BY CREW", 0.80, 0.04, 4, 18, 20, 15, 2));
    }
}

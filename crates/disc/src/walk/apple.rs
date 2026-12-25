//! The Apple II's walk (walk.rs): its screen's text, and what that asks for.
//!
//! The text is read from the machine's memory and checked against the picture, as the C64's is:
//! text page 1 or 2 of main RAM ($400 and $800), or 80 columns with the even ones in auxiliary
//! RAM. The soft switches that say which is shown, or whether text is shown at all, aren't in
//! RAM, so each row of each layout is held against the frame: its spaces must be bare cells, its
//! other characters not, and each character must draw the same way wherever it stands. A row that
//! doesn't is left empty, so the four lines of words under a graphics screen are read and the
//! picture above them is not. Text a game draws in its own graphics isn't read.

use std::collections::HashMap;
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::*;

/// The core's frame: 40 by 24 cells of 7 by 8 dots, each dot two pixels each way.
const WIDTH: usize = 560;
const HEIGHT: usize = 384;
const ROWS: usize = 24;
/// Characters a screen needs before it is read as text.
const FEWEST: usize = 3;

/// A screen's cells: each cell's lit dots, 7 by 8.
struct Ink {
    cols: usize,
    cells: Vec<u64>,
}

fn lit(rgb: u32) -> bool {
    ((rgb >> 16) & 0xFF) + ((rgb >> 8) & 0xFF) + (rgb & 0xFF) > 96
}

/// The frame cut into `cols` columns: 40 (two pixels a dot) or 80 (one).
fn ink(rgb: &[u32], cols: usize) -> Ink {
    let wide = WIDTH / cols / 7;
    let mut cells = Vec::with_capacity(cols * ROWS);
    for r in 0..ROWS {
        for c in 0..cols {
            let mut m = 0u64;
            for y in 0..8 {
                let at = (r * 16 + 2 * y) * WIDTH + c * 7 * wide;
                for x in 0..7 {
                    let dot = &rgb[at + x * wide..at + (x + 1) * wide];
                    m = m << 1 | u64::from(dot.iter().any(|&p| lit(p)));
                }
            }
            cells.push(m);
        }
    }
    Ink { cols, cells }
}

const FULL: u64 = (1 << 56) - 1;

/// Where row `r` of a text page begins: the eight rows of each third are 128 bytes apart.
fn row_at(base: usize, r: usize) -> usize {
    base + 128 * (r % 8) + 40 * (r / 8)
}

/// The screen codes a layout holds, row by row: 40 columns of main RAM from `base`, or 80 with
/// each column's even half in auxiliary RAM.
fn codes(main: &[u8], aux: Option<&[u8]>, base: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for r in 0..ROWS {
        let at = row_at(base, r);
        let row = main.get(at..at + 40)?;
        match aux {
            None => out.extend_from_slice(row),
            Some(aux) => out.extend(aux.get(at..at + 40)?.iter().zip(row).flat_map(|(&a, &m)| [a, m])),
        }
    }
    Some(out)
}

/// What a screen code must look like.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    /// A space: nothing lit.
    Bare,
    /// A space in inverse: all lit.
    Solid,
    /// A character.
    Some,
    /// Anything: a flashing character, which shows one way and then the other.
    Any,
}

fn shows(code: u8) -> Shows {
    match code {
        0xA0 => Shows::Bare,
        0x20 => Shows::Solid,
        0x40..=0x7F => Shows::Any,
        _ => Shows::Some,
    }
}

/// The character a screen code stands for.
fn character(code: u8, eighty: bool) -> char {
    let c = match code {
        // Normal: capitals twice over, punctuation, then lower case.
        0x80..=0xFF => match code & 0x7F {
            v @ 0..0x20 => v + 0x40,
            v => v,
        },
        // Inverse.
        0x00..0x20 => code + 0x40,
        0x20..0x40 => code,
        // Flashing capitals (mousetext with 80 columns), and flashing punctuation (inverse
        // lower case with 80).
        0x40..0x60 => code,
        0x60..0x80 if eighty => code,
        0x60..0x80 => code - 0x40,
    };
    if (0x20..0x7F).contains(&c) {
        c as char
    } else {
        ' '
    }
}

/// The rows of a layout that the picture shows, and how many of their characters are drawn.
fn rows(codes: &[u8], ink: &Ink) -> (usize, Vec<Option<String>>) {
    let cols = ink.cols;
    let off = |k: usize| match shows(codes[k]) {
        Shows::Bare => ink.cells[k] != 0,
        Shows::Solid => ink.cells[k] != FULL,
        Shows::Some => ink.cells[k] == 0,
        Shows::Any => false,
    };
    // Rows whose bare and drawn cells stand where the page's do, one a row of 40 aside.
    let close: Vec<bool> = (0..ROWS).map(|r| (r * cols..(r + 1) * cols).filter(|&k| off(k)).count() <= cols / 40).collect();
    // Each character's commonest shape on those rows.
    let mut seen: HashMap<u8, HashMap<u64, usize>> = HashMap::new();
    for k in (0..codes.len()).filter(|&k| close[k / cols] && shows(codes[k]) == Shows::Some) {
        *seen.entry(codes[k]).or_default().entry(ink.cells[k]).or_insert(0) += 1;
    }
    let usual: HashMap<u8, u64> =
        seen.into_iter().filter_map(|(c, d)| d.into_iter().max_by_key(|&(m, n)| (n, m)).map(|(m, _)| (c, m))).collect();
    let mut drawn = 0;
    let mut kinds: Vec<u64> = Vec::new();
    let mut codes_drawn: Vec<u8> = Vec::new();
    let read = (0..ROWS)
        .map(|r| {
            let at = r * cols..(r + 1) * cols;
            let chars: Vec<usize> = at.clone().filter(|&k| shows(codes[k]) == Shows::Some).collect();
            let alike = chars.iter().filter(|&&k| usual.get(&codes[k]) == Some(&ink.cells[k])).count();
            if !close[r] || 10 * alike < 9 * chars.len() {
                return None;
            }
            drawn += chars.len();
            for &k in &chars {
                if !codes_drawn.contains(&codes[k]) {
                    codes_drawn.push(codes[k]);
                    if !kinds.contains(&ink.cells[k]) {
                        kinds.push(ink.cells[k]);
                    }
                }
            }
            let line: String = at.map(|k| character(codes[k], cols == 80)).collect();
            Some(line.trim_end().to_string())
        })
        .collect();
    // Different characters that all draw alike are a pattern, not words.
    if codes_drawn.len() >= 4 && 2 * kinds.len() < codes_drawn.len() {
        return (0, Vec::new());
    }
    (drawn, read)
}

/// The text on an Apple II's screen, its 24 rows ending in newlines ("" when no layout of its
/// memory is what the picture shows, or the frame isn't the core's 560 by 384).
pub fn apple_text(main: Option<&[u8]>, aux: Option<&[u8]>, width: usize, height: usize, rgb: &[u32]) -> String {
    let Some(main) = main else { return String::new() };
    if width != WIDTH || height != HEIGHT || rgb.len() != width * height {
        return String::new();
    }
    let (narrow, wide) = (ink(rgb, 40), ink(rgb, 80));
    let mut best: (usize, Vec<Option<String>>) = (FEWEST - 1, Vec::new());
    for (base, eighty) in [(0x400, false), (0x800, false), (0x400, true)] {
        if eighty && aux.is_none() {
            continue;
        }
        let Some(codes) = codes(main, aux.filter(|_| eighty), base) else { continue };
        let got = rows(&codes, if eighty { &wide } else { &narrow });
        if got.0 > best.0 {
            best = got;
        }
    }
    best.1.into_iter().map(Option::unwrap_or_default).collect::<Vec<_>>().join("\n")
}

/// What the Apple II itself writes: BASIC's and the monitor's prompts (a line of their own), DOS
/// and ProDOS errors, and a disk that won't start.
pub const APPLE_SAID: &str =
    r"^[\]*]\s*$|^APPLE \]\[\s*$|UNABLE TO LOAD PRODOS|I/O ERROR|FILE NOT FOUND|\?SYNTAX ERROR|BOOT OTHER DISK|UNBOOTABLE";

/// The last line that says something.
fn last(text: &str) -> &str {
    py_splitlines(text).into_iter().map(py_strip).rfind(|l| !l.is_empty()).unwrap_or("")
}

/// Whether a screen waits at BASIC's prompt, the cursor after it or not: nothing runs.
pub fn at_basic(text: &str) -> bool {
    last(text) == "]"
}

/// Whether a screen is the machine's own with no game on it: BASIC's or the monitor's prompt
/// with next to nothing else, or a disk that won't start. A catalog above the prompt is DOS's too.
pub fn machines(text: &str) -> bool {
    let t = text.to_uppercase();
    let prompt = matches!(last(&t), "]" | "*");
    prompt || found(&BROKEN, &t)
}

static BROKEN: LazyLock<Regex> = LazyLock::new(|| re(r"UNABLE TO LOAD PRODOS|BOOT OTHER DISK|UNBOOTABLE"));

/// A line of DOS 3.3's catalog (" A 006 HELLO", "*B 034 GAME"), with a menu program's letter for
/// it before the line ("A *B 137 SPY HUNTER", "[A] B 137 ...") or before the name ("*B 032 A
/// POOL 1.5").
static DOS_FILE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^\s*(?:[\[(<]?([A-Z])[\])>.]?\s+)?[*# ]?([ABIT]) ?(\d{3}) +(?:([A-Z]) {1,2}(?=\S))?(\S.*?)\s*$"));
/// The same from a menu program that shows no sizes: "*B [C] MYSTERY FUN HOUSE".
static LETTERED_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*[*# ]?[ABIT] +[\[(<]([A-Z])[\])>] +(\S.*?)\s*$"));
/// A line of ProDOS's CATALOG: a name, its type and its blocks.
static PRODOS_FILE: LazyLock<Regex> = LazyLock::new(|| re(r"^[* ]?([A-Z][A-Z0-9.]{0,14}) +(BAS|BIN|SYS) +(\d+)\b"));
/// Programs on a disk that aren't its game: the greeting already run, and DOS's own tools.
static NOT_A_GAME: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"^(?:HELLO|FID|MUFFIN|COPY|BOOT ?13|FPBASIC|INTBASIC|RENUMBER|MASTER|CHAIN|MAKE TEXT|RETRIEVE TEXT|START ?13|DOS|PRODOS|BASIC\.SYSTEM|STARTUP|APPLEVISION|COLOR DEMOSOFT|ANIMALS)\b|\.OBJ0?$|\.SYSTEM$|INSTRUCT|^DOCS?\b|\.DOC\b",
    )
});
/// Programs tried at most from a catalog.
const TRIED: usize = 3;

/// The keys that type `line` and Return, or None when it has a character with no key.
fn keyed_line(line: &str) -> Option<String> {
    let mut keys = Vec::new();
    for c in line.chars() {
        keys.push(match c {
            'A'..='Z' | '0'..='9' => format!("k:{}", c.to_ascii_lowercase()),
            ' ' => "k:space".into(),
            '.' => "k:period".into(),
            ',' => "k:comma".into(),
            '-' => "k:minus".into(),
            '/' => "k:slash".into(),
            ';' => "k:semicolon".into(),
            '\'' => "k:quote".into(),
            '=' => "k:equals".into(),
            _ => return None,
        });
    }
    keys.push("k:return".into());
    Some(keys.join(","))
}

/// What a catalog on the screen offers: a menu program's letters, pressed alone, or else, at
/// BASIC's prompt, the commands that run the programs listed.
fn catalog(t: &str) -> Vec<Move> {
    let mut letters: Vec<Move> = Vec::new();
    // (rank, command): Applesoft programs before binaries.
    let mut commands: Vec<(u8, String)> = Vec::new();
    for line in py_splitlines(t) {
        if let Some(c) = DOS_FILE.captures(line).ok().flatten() {
            let (kind, sectors, name) = (&c[2], c[3].parse::<u32>().unwrap_or(0), py_strip(&c[5]));
            if found(&NOT_A_GAME, name) || kind == "T" || sectors < 3 {
                continue;
            }
            if let Some(letter) = c.get(1).or_else(|| c.get(4)) {
                letters.push((format!("k:{}", letter.as_str().to_lowercase()), 6));
            } else if kind == "B" {
                commands.push((1, format!("BRUN {name}")));
            } else {
                commands.push((0, format!("RUN {name}")));
            }
        } else if let Some(c) = LETTERED_FILE.captures(line).ok().flatten() {
            if !found(&NOT_A_GAME, py_strip(&c[2])) {
                letters.push((format!("k:{}", c[1].to_lowercase()), 6));
            }
        } else if let Some(c) = PRODOS_FILE.captures(line).ok().flatten() {
            let (name, kind) = (&c[1], &c[2]);
            if !found(&NOT_A_GAME, name) && kind != "SYS" {
                commands.push((u8::from(kind == "BIN"), format!("-{name}")));
            }
        }
    }
    if !letters.is_empty() {
        letters.truncate(TRIED);
        // A menu that asks what to do with the file first: R(UN, then its letter.
        if t.contains("R(UN") {
            for (key, _) in &mut letters {
                *key = format!("k:r,{key}");
            }
        }
        return letters;
    }
    if !at_basic(t) {
        return Vec::new();
    }
    commands.sort_by_key(|c| c.0);
    commands.iter().filter_map(|(_, c)| keyed_line(c)).take(TRIED).map(|k| (k, 6)).collect()
}

/// A menu's range of letters or numbers: (A-E)?, A THROUGH D.
static RANGE: LazyLock<Regex> = LazyLock::new(|| re(r"(?:\(|\bKEYS? )A ?(?:-|THROUGH|THRU|TO) ?[B-Z]\b|\bA (?:THROUGH|THRU) [B-Z]\b"));
static ONE_OR_TWO: LazyLock<Regex> = LazyLock::new(|| re(r"\b1 (?:OR|/) ?2\b|\(1[-/,]2\)"));
static ONE_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*(?:[\[(<]1[\])>]|1\s*[-.:=)])\s*\S"));
/// A word with its first letter set apart as the key for it: <N>EW, (P)LAY.
static SET_APART: LazyLock<Regex> = LazyLock::new(|| re(r"[\[(<]([NPSB])[\])>](?:EW|LAY|TART|EGIN)\b"));
/// The command a disk says to type: "TO RUN TYPE: ]BRUN OBJ.FORTH".
static TOLD: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:TYPE|ENTER)\b[^\n]{0,12}(?:\n\s*)*\]?((?:BRUN|RUN|EXEC) [A-Z0-9.]+)"));
static ANY_KEY: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:ANY|A) KEY\b|\bKEY TO (?:CONTINUE|BEGIN|START|PLAY)\b|<SPC>|\bSPC BAR\b|\bSPACEBAR\b|\bHIT RETURN OR\b"));
static ESCAPE: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:PRESS|HIT) (?:THE )?[<\[]?ESC[>\]]? (?:KEY )?TO (?:CONTINUE|START|BEGIN|SKIP|PLAY)\b"));
/// A question whose yes reads from a disk that isn't there to be read.
static FROM_DISK: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:LOAD|RESTORE|RESUME|SAVED)\b[^\n]*(?:Y/N|\?|\(Y)"));
/// A prompt an adventure waits at.
static ADVENTURE: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?:^>|\bWHAT (?:NOW|NEXT)\b|\bWHAT (?:DO|SHALL|SHOULD|WILL) (?:I|YOU|WE)\b|COMMAND\s*[?:>]|\?$)"));

/// What an Apple II screen asks for: the letters or commands its catalog offers, then what
/// `prompts` read, then the ways its games put their own questions.
pub fn apple(text: &str, asked: Vec<Move>) -> Vec<Move> {
    let t = text.to_uppercase();
    // What the screen says to type goes before what its catalog lists.
    let told = TOLD.captures(&t).ok().flatten().and_then(|c| keyed_line(&c[1]));
    let mut out: Vec<Move> = told.map(|k| (k, 6)).into_iter().collect();
    out.extend(catalog(&t));
    // A BASIC prompt with no catalog yet: ask for one.
    if out.is_empty() && at_basic(&t) {
        return vec![(keyed_line("CATALOG").expect("letters"), 6)];
    }
    if found(&FROM_DISK, &t) {
        out.push(("k:n".into(), 6));
    }
    if let Some(c) = SET_APART.captures(&t).ok().flatten() {
        out.push((format!("k:{}", c[1].to_ascii_lowercase()), 6));
    }
    out.extend(asked);
    let add = |out: &mut Vec<Move>, keys: &[&str]| out.extend(keys.iter().map(|k| (k.to_string(), 6)));
    if found(&ANY_KEY, &t) {
        add(&mut out, &["k:space"]);
    }
    if found(&ESCAPE, &t) {
        add(&mut out, &["k:escape"]);
    }
    if found(&RANGE, &t) {
        add(&mut out, &["k:a", "k:b"]);
    }
    if found(&ONE_OR_TWO, &t) {
        add(&mut out, &["k:1", "k:2"]);
    }
    if out.is_empty() && found(&ONE_LINE, &t) {
        add(&mut out, &["k:1", "k:1,k:return"]);
    }
    if out.is_empty() && found(&ADVENTURE, last(&t)) {
        add(&mut out, &["k:l,k:o,k:o,k:k,k:return", "k:n,k:return", "k:i,k:return"]);
    }
    let mut seen: Vec<Move> = Vec::new();
    out.retain(|m| {
        !seen.contains(m) && {
            seen.push(m.clone());
            true
        }
    });
    out
}

/// Whether a move runs a program or asks for the catalog: typed once a walk, whatever the screen
/// says after (a program that fails leaves the same catalog and prompt).
pub fn typed_once(buttons: &str) -> bool {
    let keys: Vec<&str> = buttons.split(',').collect();
    keys.len() > 4 && keys.last() == Some(&"k:return")
}

/// The Apple II (docs/apple2.md): A first, then Space and Return (a title's "press any
/// key"), the joystick's button, 1, N, Y, a number entered, letters a menu takes (S, P,
/// B), J and K (the joystick or the keyboard), 2, the right arrow, and Escape last: it
/// quits some games. A goes before Space for the cracked disks' menus drawn in graphics
/// ("Use keys A through D"), which Space turns to asking for a drive.
/// A prompt the text names goes first (apple). Keys are typed once a press, held or not.
pub(super) fn walk() -> Walk {
    Walk {
        text: Some(Reader::Apple2),
        said: APPLE_SAID,
        keyed: vec!["JOYSTICK", "NEW", "START", "PLAY", "BEGIN", "GAME"],
        keyboard: true,
        ..Walk::new(&[
            ("k:a", 6),
            ("k:space", 6),
            ("k:return", 6),
            ("a", 25),
            ("k:1", 6),
            ("k:n", 6),
            ("k:y", 6),
            ("k:1,k:return", 6),
            ("k:s", 6),
            ("k:p", 6),
            ("k:j", 6),
            ("k:k", 6),
            ("k:2", 6),
            ("k:b", 6),
            ("k:right", 6),
            ("k:escape", 6),
        ])
    }
}

/// What a walk answers on an Apple II: BASIC's prompt is asked of too (there the catalog is read
/// and run), and a command already typed isn't typed again.
pub(super) fn asks(text: &str, asked: Vec<Move>, commands: &[String]) -> Vec<Move> {
    let mut asked = apple(text, asked);
    asked.retain(|(b, _)| !(typed_once(b) && commands.contains(b)));
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up font: a different pattern of dots for each character, inside the 7 by 8 cell.
    fn glyph(c: char) -> u64 {
        if c == ' ' {
            return 0;
        }
        let n = c as u64;
        // A spread of bits that differs for every code, never all or nothing.
        (n.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 9) & FULL & !(1 << 55) | 1 << (n % 50)
    }

    fn code(c: char, inverse: bool) -> u8 {
        let v = c as u8;
        match (inverse, v) {
            (false, _) => v | 0x80,
            (true, 0x40..0x60) => v - 0x40,
            (true, _) => v,
        }
    }

    /// Main and auxiliary RAM and the frame for a screen of these lines, 40 or 80 columns.
    fn screen(lines: &[(usize, &str, bool)], cols: usize) -> (Vec<u8>, Vec<u8>, Vec<u32>) {
        let (mut main, mut aux) = (vec![0u8; 0x1_0000], vec![0u8; 0x1_0000]);
        for r in 0..ROWS {
            let at = row_at(0x400, r);
            main[at..at + 40].fill(0xA0);
            aux[at..at + 40].fill(0xA0);
        }
        let mut rgb = vec![0u32; WIDTH * HEIGHT];
        let wide = WIDTH / cols / 7;
        for &(r, line, inverse) in lines {
            for (i, c) in line.chars().enumerate() {
                let at = row_at(0x400, r);
                let code = code(c, inverse);
                match cols {
                    40 => main[at + i] = code,
                    _ if i % 2 == 0 => aux[at + i / 2] = code,
                    _ => main[at + i / 2] = code,
                }
                let shape = if inverse { FULL ^ glyph(c) } else { glyph(c) };
                for y in 0..8 {
                    for x in 0..7 {
                        if shape >> (55 - (y * 7 + x)) & 1 == 1 {
                            for p in 0..wide {
                                rgb[(r * 16 + 2 * y) * WIDTH + (i * 7 + x) * wide + p] = 0xFF_FFFF;
                            }
                        }
                    }
                }
            }
        }
        (main, aux, rgb)
    }

    fn read(main: &[u8], aux: &[u8], rgb: &[u32]) -> Vec<String> {
        apple_text(Some(main), Some(aux), WIDTH, HEIGHT, rgb).split('\n').map(String::from).collect()
    }

    #[test]
    fn reads_40_and_80_columns_and_inverse() {
        let (main, aux, rgb) = screen(&[(0, "PRESS ANY KEY TO START", false), (9, "MENU", true)], 40);
        let got = read(&main, &aux, &rgb);
        assert_eq!((got[0].as_str(), got[9].as_str()), ("PRESS ANY KEY TO START", "MENU"));
        let (main, aux, rgb) = screen(&[(2, "West of House, there is a mailbox here.", false), (3, ">", false)], 80);
        let got = read(&main, &aux, &rgb);
        assert_eq!((got[2].as_str(), got[3].as_str()), ("West of House, there is a mailbox here.", ">"));
    }

    #[test]
    fn reads_the_words_under_a_picture_and_nothing_of_a_picture_alone() {
        let (main, aux, mut rgb) = screen(&[(21, "YOU ARE IN A FOREST.", false), (22, "WHAT NOW?", false)], 40);
        // A picture over the top 20 rows, which the text page knows nothing of.
        for y in 0..320 {
            for x in 0..WIDTH {
                rgb[y * WIDTH + x] = if (x / 3 + y / 5) % 3 == 0 { 0x07_A8E0 } else { 0 };
            }
        }
        let got = read(&main, &aux, &rgb);
        assert_eq!((got[0].as_str(), got[21].as_str(), got[22].as_str()), ("", "YOU ARE IN A FOREST.", "WHAT NOW?"));
        // All picture: the text page's words aren't shown.
        let picture: Vec<u32> =
            (0..WIDTH * HEIGHT).map(|k| if (k % WIDTH / 3 + k / WIDTH / 5).is_multiple_of(3) { 0xFF_FFFF } else { 0 }).collect();
        assert_eq!(apple_text(Some(&main), Some(&aux), WIDTH, HEIGHT, &picture), "");
        assert_eq!(apple_text(Some(&main), Some(&aux), 384, 272, &picture), "");
    }

    fn asked(text: &str) -> Vec<String> {
        let keyed = ["JOYSTICK", "NEW", "START", "PLAY", "BEGIN", "GAME"];
        apple(text, prompts(text, &keyed, true, false, &[], 1)).into_iter().map(|(b, _)| b).collect()
    }

    #[test]
    fn answers_what_apple_games_ask() {
        assert_eq!(asked("Use keys A through D to select your ware")[0], "k:a");
        assert_eq!(asked("WHICH PROGRAM (A-E)? HIT <ESC> TO EXIT")[0], "k:a");
        assert_eq!(asked("LOAD HIGH SCORES FROM DISK? (Y/N)")[0], "k:n");
        assert_eq!(asked("PRESS <RETURN> TO CONTINUE")[0], "k:return");
        assert_eq!(asked("PRESS ANY KEY TO CONTINUE"), ["k:space"]);
        assert_eq!(asked("THE <SPC> BAR TO BEGIN")[0], "k:space");
        assert_eq!(asked("(N)EW OR (S)AVED GAME?")[0], "k:n");
        assert_eq!(asked("PRESS 'P' IF YOU WISH TO ENTER THE UNIVERSE")[0], "k:p");
        assert_eq!(asked("WHAT IS YOUR NAME?")[0], "k:a,k:a,k:a,k:return");
        assert_eq!(asked("CHOOSE A GAME BY TYPING 1 OR 2")[0], "k:1");
        assert_eq!(asked("1 - RUN SCOTT ADAMS ADVENTURE\n2 - RUN DEMO\n\nSELECTION NUMBER?")[0], "k:1");
        assert_eq!(asked("YOU ARE IN A FOREST.\n>")[0], "k:l,k:o,k:o,k:k,k:return");
        assert_eq!(asked("IS THIS A <N>EW OR AN <O>LD GAME")[0], "k:n");
        assert_eq!(asked("<1> ALIEN\n<2> THE BILESTOAD\n\nWHICH-->")[0], "k:1");
    }

    #[test]
    fn runs_what_a_catalog_lists() {
        // At BASIC's prompt with nothing listed: ask for the catalog.
        assert_eq!(asked("SUPERDOS 3.3\n]"), ["k:c,k:a,k:t,k:a,k:l,k:o,k:g,k:return"]);
        let listed = "DISK VOLUME 254\n\n A 002 HELLO\n*B 034 SPY HUNTER\n T 012 SCORES\n A 008 STARTREK\n]";
        assert_eq!(
            asked(listed),
            [
                "k:r,k:u,k:n,k:space,k:s,k:t,k:a,k:r,k:t,k:r,k:e,k:k,k:return",
                "k:b,k:r,k:u,k:n,k:space,k:s,k:p,k:y,k:space,k:h,k:u,k:n,k:t,k:e,k:r,k:return",
            ]
        );
        // A menu program's letters, before the line or before the name; the greeting passed over.
        assert_eq!(asked("A *A 009 HELLO\nB *B 137 SPY HUNTER\nC *B 130 MARIO BROS\nPRESS KEY FOR FILE")[..2], ["k:b", "k:c"]);
        assert_eq!(asked("*B 032 A POOL 1.5\n*B 037 B TRICKSHOT")[..2], ["k:a", "k:b"]);
        assert_eq!(
            asked(" HELLO           BAS       2\n GAME.ONE        BIN      12\n]"),
            ["k:minus,k:g,k:a,k:m,k:e,k:period,k:o,k:n,k:e,k:return"]
        );
        assert_eq!(asked(" A [A] HELLO\n*B [B] PIRATE ADVENTURE\n*B [C] MYSTERY FUN HOUSE")[..2], ["k:b", "k:c"]);
        // A menu that runs a file only after R, and a disk that says what to type.
        assert_eq!(asked("L(OAD  R(UN  C(ATLG\n*A 003 A CHINESE DRAGON\n*B 122 B MAHJONG")[..2], ["k:r,k:a", "k:r,k:b"]);
        assert_eq!(
            asked("TO RUN TYPE:\n\n]BRUN OBJ.FORTH\n\n]")[0],
            "k:b,k:r,k:u,k:n,k:space,k:o,k:b,k:j,k:period,k:f,k:o,k:r,k:t,k:h,k:return"
        );
        assert!(typed_once("k:c,k:a,k:t,k:a,k:l,k:o,k:g,k:return"));
        assert!(!typed_once("k:a,k:a,k:a,k:return"));
    }

    #[test]
    fn knows_the_machine_s_own_screens() {
        assert!(machines("]"));
        assert!(machines("1100- FF FF 00 00\n*"));
        assert!(machines("### UNABLE TO LOAD PRODOS ###"));
        assert!(machines("THIS IS AN UNBOOTABLE DISKETTE"));
        assert!(!machines("PRESS ANY KEY"));
        assert!(at_basic("]\n]") && !at_basic("] PRINT"));
    }
}

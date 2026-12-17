//! A made-up C64 game behind a made-up crack intro, built for the tests as a .prg
//! (tests/c64prog.py, byte for byte).
//!
//! Real cracked games can't be shared, and no freely licensed C64 game opens on a crack
//! intro, so the tests build one of their own: the intro ("THE TESTERS PROUDLY PRESENTS",
//! a scroller, raster bars; Space leaves it), the title (left out with `title` false, as
//! crackers sometimes cut a game's own title; fire on port 2 leaves it) and play (a ball the
//! joystick moves under falling blocks, a score counting up). `prg` gives the file's bytes:
//! a BASIC line, 10 SYS2061, then the program, put together by a small two-pass 6502
//! assembler (`assemble`).

#![allow(dead_code)]

use std::collections::HashMap;

pub const LOAD: u16 = 0x0801;
pub const CODE: u16 = 0x080D; // 2061, after the BASIC line

/// (mnemonic, mode) -> opcode, for the modes the program uses.
const OPCODES: &[(&str, &str, u8)] = &[
    ("ADC", "imm", 0x69),
    ("ADC", "abs", 0x6D),
    ("AND", "imm", 0x29),
    ("ASL", "acc", 0x0A),
    ("BCC", "rel", 0x90),
    ("BCS", "rel", 0xB0),
    ("BEQ", "rel", 0xF0),
    ("BMI", "rel", 0x30),
    ("BNE", "rel", 0xD0),
    ("BPL", "rel", 0x10),
    ("CLC", "imp", 0x18),
    ("CMP", "imm", 0xC9),
    ("CMP", "abs", 0xCD),
    ("CPX", "imm", 0xE0),
    ("CPY", "imm", 0xC0),
    ("DEC", "abs", 0xCE),
    ("DEC", "absx", 0xDE),
    ("DEX", "imp", 0xCA),
    ("DEY", "imp", 0x88),
    ("INC", "abs", 0xEE),
    ("INC", "absx", 0xFE),
    ("INX", "imp", 0xE8),
    ("INY", "imp", 0xC8),
    ("JMP", "abs", 0x4C),
    ("JSR", "abs", 0x20),
    ("LDA", "imm", 0xA9),
    ("LDA", "abs", 0xAD),
    ("LDA", "absx", 0xBD),
    ("LDA", "absy", 0xB9),
    ("LDA", "indy", 0xB1),
    ("LDX", "imm", 0xA2),
    ("LDX", "abs", 0xAE),
    ("LDY", "imm", 0xA0),
    ("LDY", "abs", 0xAC),
    ("LDY", "absx", 0xBC),
    ("LSR", "acc", 0x4A),
    ("ORA", "imm", 0x09),
    ("PLA", "imp", 0x68),
    ("RTS", "imp", 0x60),
    ("SEC", "imp", 0x38),
    ("SEI", "imp", 0x78),
    ("STA", "zp", 0x85),
    ("STA", "abs", 0x8D),
    ("STA", "absx", 0x9D),
    ("STA", "absy", 0x99),
    ("STA", "indy", 0x91),
    ("STX", "abs", 0x8E),
    ("STY", "abs", 0x8C),
    ("TAX", "imp", 0xAA),
    ("TAY", "imp", 0xA8),
    ("TXA", "imp", 0x8A),
    ("TXS", "imp", 0x9A),
    ("TYA", "imp", 0x98),
];

fn opcode(op: &str, mode: &str) -> Option<u8> {
    OPCODES.iter().find(|(o, m, _)| *o == op && *m == mode).map(|(_, _, c)| *c)
}

fn size(mode: &str) -> u16 {
    match mode {
        "imp" | "acc" => 1,
        "imm" | "zp" | "indy" | "rel" => 2,
        _ => 3,
    }
}

enum Line {
    Label(String),
    Op(String, &'static str, String),
}

/// A value: $hex, a number, a label, label+n, or <label and >label for its low and high byte.
fn value(arg: &str, labels: &HashMap<String, u16>) -> u16 {
    let part = arg.strip_prefix(['<', '>']).unwrap_or(arg);
    let (base, plus) = part.split_once('+').unwrap_or((part, ""));
    let mut n: u32 = if let Some(hex) = base.strip_prefix('$') {
        u32::from_str_radix(hex, 16).expect("hex")
    } else if !base.is_empty() && base.bytes().all(|b| b.is_ascii_digit()) {
        base.parse().expect("number")
    } else {
        u32::from(*labels.get(base).unwrap_or_else(|| panic!("no label {base}")))
    };
    if !plus.is_empty() {
        n += plus.parse::<u32>().expect("an offset");
    }
    (match arg.as_bytes().first() {
        Some(b'<') => n & 0xFF,
        Some(b'>') => n >> 8,
        _ => n,
    }) as u16
}

/// The program's bytes at `origin`, `data` (label, bytes) placed after the code. One
/// instruction or `label:` a line; `;` starts a comment.
pub fn assemble(source: &str, origin: u16, data: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut lines = Vec::new();
    for raw in source.lines() {
        let line = raw.split(';').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(label) = line.strip_suffix(':').filter(|l| l.chars().all(|c| c.is_alphanumeric() || c == '_')) {
            lines.push(Line::Label(label.to_string()));
            continue;
        }
        let (op, arg) = line.split_once(' ').unwrap_or((line, ""));
        let (op, mut arg) = (op.to_uppercase(), arg.replace(' ', ""));
        let mode: &'static str = if arg.is_empty() {
            if opcode(&op, "imp").is_some() {
                "imp"
            } else {
                "acc"
            }
        } else if let Some(rest) = arg.strip_prefix('#') {
            arg = rest.to_string();
            "imm"
        } else if opcode(&op, "rel").is_some() {
            "rel"
        } else if arg.starts_with('(') && arg.to_uppercase().ends_with("),Y") {
            arg = arg[1..arg.len() - 3].to_string();
            "indy"
        } else if arg.to_uppercase().ends_with(",X") {
            arg.truncate(arg.len() - 2);
            "absx"
        } else if arg.to_uppercase().ends_with(",Y") {
            arg.truncate(arg.len() - 2);
            "absy"
        } else if arg.len() == 3 && arg.starts_with('$') && arg[1..].bytes().all(|b| b.is_ascii_hexdigit()) && opcode(&op, "zp").is_some() {
            "zp"
        } else {
            "abs"
        };
        assert!(opcode(&op, mode).is_some(), "no {op} {mode}: {raw:?}");
        lines.push(Line::Op(op, mode, arg));
    }
    let mut labels = HashMap::new();
    let mut at = origin;
    for line in &lines {
        match line {
            Line::Label(l) => {
                labels.insert(l.clone(), at);
            }
            Line::Op(_, mode, _) => at += size(mode),
        }
    }
    for (name, blob) in data {
        labels.insert(name.to_string(), at);
        at += blob.len() as u16;
    }
    let mut out = Vec::new();
    for line in &lines {
        let Line::Op(op, mode, arg) = line else { continue };
        out.push(opcode(op, mode).expect("an opcode"));
        if matches!(*mode, "imp" | "acc") {
            continue;
        }
        let n = value(arg, &labels);
        if *mode == "rel" {
            let off = i32::from(n) - (i32::from(origin) + out.len() as i32 + 1);
            assert!((-128..=127).contains(&off), "branch too far: {op} {arg}");
            out.push((off & 0xFF) as u8);
        } else if size(mode) == 2 {
            out.push((n & 0xFF) as u8);
        } else {
            out.extend([(n & 0xFF) as u8, (n >> 8) as u8]);
        }
    }
    for (_, blob) in data {
        out.extend(blob);
    }
    out
}

/// Text as the C64's screen codes (upper case set): A-Z are 1-26, the rest as ASCII.
pub fn codes(text: &str) -> Vec<u8> {
    text.to_uppercase().bytes().map(|c| if c.is_ascii_uppercase() { c - 64 } else { c }).collect()
}

pub const BLOCK: u8 = 160; // a reversed space: a solid 8 by 8 cell in its colour
pub const BLACK: u8 = 0;
pub const WHITE: u8 = 1;
pub const RED: u8 = 2;
pub const CYAN: u8 = 3;
pub const GREEN: u8 = 5;
pub const BLUE: u8 = 6;
pub const YELLOW: u8 = 7;
pub const ORANGE: u8 = 8;
pub const BROWN: u8 = 9;
pub const DGREY: u8 = 11;
pub const LGREEN: u8 = 13;
pub const LBLUE: u8 = 14;
pub const LGREY: u8 = 15;

/// A screen and its colours, 1024 bytes each (the copy runs whole pages): lines of text
/// centred on their rows (row, text, colour) and solid blocks (row, col, colour).
pub fn screen(rows: &[(usize, &str, u8)], blocks: &[(usize, usize, u8)]) -> (Vec<u8>, Vec<u8>) {
    let (mut chars, mut colours) = (vec![b' '; 1024], vec![WHITE; 1024]);
    for &(row, text, colour) in rows {
        let at = row * 40 + (40 - text.len()) / 2;
        chars[at..at + text.len()].copy_from_slice(&codes(text));
        colours[at..at + text.len()].fill(colour);
    }
    for &(row, col, colour) in blocks {
        chars[row * 40 + col] = BLOCK;
        colours[row * 40 + col] = colour;
    }
    (chars, colours)
}

/// HOP in 5 by 5 blocks, a letter's columns from the left.
const LETTERS: [[&str; 5]; 3] = [
    ["X...X", "X...X", "XXXXX", "X...X", "X...X"],
    [".XXX.", "X...X", "X...X", "X...X", ".XXX."],
    ["XXXX.", "X...X", "XXXX.", "X....", "X...."],
];
const SCROLL: &str = "    HELLO TO EVERYONE WHO STILL READS SCROLLERS... THIS INTRO IS MADE UP FOR \
                      PICTURE DISC'S TESTS... PRESS SPACE FOR THE GAME...    ";
const BARS: [u8; 16] = [BLUE, LBLUE, CYAN, WHITE, CYAN, LBLUE, BLUE, BLACK, RED, ORANGE, YELLOW, WHITE, YELLOW, ORANGE, RED, BLACK];
const FALLING: [(u8, u8); 6] = [(3, 2), (9, 7), (15, 12), (24, 4), (30, 9), (36, 14)]; // (column, first row)

/// Code that copies screen `name` and its colours onto the C64's screen.
fn copier(name: &str) -> String {
    let pages: Vec<String> = (0..4)
        .map(|p| {
            format!(
                "LDA {name}_chars+{}\nSTA ${:02X}00,X\nLDA {name}_colours+{},X\nSTA ${:02X}00,X",
                format_args!("{},X", p * 256),
                0x04 + p,
                p * 256,
                0xD8 + p
            )
        })
        .collect();
    format!("LDX #0\n{name}_copy:\n{}\nINX\nBNE {name}_copy", pages.join("\n"))
}

/// Replace `word` where it stands alone (Python's \bword\b).
fn replace_word(source: &str, word: &str, with: &str) -> String {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(i) = rest.find(word) {
        let before = rest[..i].chars().next_back().or_else(|| out.chars().next_back());
        let after = rest[i + word.len()..].chars().next();
        out.push_str(&rest[..i]);
        if before.is_some_and(is_word) || after.is_some_and(is_word) {
            out.push_str(word);
        } else {
            out.push_str(with);
        }
        rest = &rest[i + word.len()..];
    }
    out.push_str(rest);
    out
}

/// The game as a .prg: the crack intro, its title (unless `title` is false), its play.
pub fn prg(title: bool) -> Vec<u8> {
    let intro = screen(
        &[
            (2, "THE TESTERS", CYAN),
            (4, "PROUDLY PRESENTS", WHITE),
            (7, "BLOCK HOP", YELLOW),
            (10, "CRACKED BY NOBODY IN 2026", LGREEN),
            (13, "GREETINGS TO ALL TESTERS", LBLUE),
            (17, "PRESS SPACE", WHITE),
        ],
        &[],
    );
    let mut logo = Vec::new();
    for (n, letter) in LETTERS.iter().enumerate() {
        for (r, line) in letter.iter().enumerate() {
            for (c, x) in line.chars().enumerate() {
                if x == 'X' {
                    logo.push((8 + r, 11 + n * 6 + c, [RED, YELLOW, GREEN][n]));
                }
            }
        }
    }
    let titled = screen(&[(4, "BLOCK", WHITE), (17, "PRESS FIRE TO PLAY", LGREY), (21, "(C) 2026 NOBODY", DGREY)], &logo);
    let ground: Vec<_> = (0..40).map(|c| (21, c, BROWN)).collect();
    let play = screen(&[(0, "SCORE 0000", WHITE)], &ground);
    let rows: Vec<u16> = (0..25).map(|r| 0x0400 + 40 * r).collect();
    let mut scroll = codes(SCROLL);
    scroll.push(0xFF);
    let data = [
        ("intro_chars", intro.0),
        ("intro_colours", intro.1),
        ("title_chars", titled.0),
        ("title_colours", titled.1),
        ("play_chars", play.0),
        ("play_colours", play.1),
        ("scroll", scroll),
        ("bars", BARS.to_vec()),
        ("row_lo", rows.iter().map(|a| (a & 0xFF) as u8).collect()),
        ("row_hi", rows.iter().map(|a| (a >> 8) as u8).collect()),
        ("fall_col", FALLING.iter().map(|f| f.0).collect()),
        ("fall_row", FALLING.iter().map(|f| f.1).collect()),
    ];
    let mut source = SOURCE
        .replace("{copier_intro}", &copier("intro"))
        .replace("{copier_title}", &copier("title"))
        .replace("{copier_play}", &copier("play"))
        .replace("{after_intro}", if title { "JMP title" } else { "JMP play" })
        .replace("{WHITE}", &WHITE.to_string())
        .replace("{BLUE}", &BLUE.to_string())
        .replace("{LBLUE}", &LBLUE.to_string())
        .replace("{YELLOW}", &YELLOW.to_string())
        .replace("{BLOCK}", &BLOCK.to_string());
    for (name, addr) in [("phase", 0xC000), ("tick", 0xC001), ("spos", 0xC002), ("px", 0xC003), ("fy", 0xC010)] {
        source = replace_word(&source, name, &format!("${addr:04X}"));
    }
    let score_col = 0x0400 + (40 - "SCORE 0000".len()) / 2 + 6;
    source = source.replace("$0406", &format!("${score_col:04X}"));
    let code = assemble(&source, CODE, &data.iter().map(|(n, b)| (*n, b.clone())).collect::<Vec<_>>());
    let mut out = LOAD.to_le_bytes().to_vec();
    out.extend([0x0B, 0x08, 0x0A, 0x00, 0x9E]);
    out.extend(b"2061");
    out.extend([0, 0, 0]);
    out.extend(code);
    out
}

const SOURCE: &str = "
        SEI
        LDA #0
        STA $D020
        STA $D021
        STA phase
        STA tick
        STA spos
        {copier_intro}
    intro_loop:                ; raster bars in the border, a line of colour every 8 lines
        LDA $D012
        CMP #$FB
        BEQ intro_frame
        LSR
        LSR
        LSR
        CLC
        ADC phase
        AND #$0F
        TAX
        LDA bars,X
        STA $D020
        JMP intro_loop
    intro_frame:               ; once a frame, at line 251: roll the bars, scroll, look at Space
        LDA #0
        STA $D020
        INC phase
        INC tick
        LDA tick
        AND #1
        BNE intro_key
        LDX #0
    scroll_row:
        LDA $0799,X            ; row 23, one column on
        STA $0798,X
        INX
        CPX #39
        BNE scroll_row
        LDY spos
        LDA scroll,Y
        CMP #$FF
        BNE scroll_put
        LDY #0
        STY spos
        LDA scroll
    scroll_put:
        STA $07BF
        LDA #{WHITE}
        STA $DBBF
        INC spos
    intro_key:
        LDA #$7F               ; the keyboard's row with Space
        STA $DC00
        LDA $DC01
        AND #$10
        BEQ intro_done
    intro_wait:
        LDA $D012
        CMP #$FB
        BEQ intro_wait
        JMP intro_loop
    intro_done:
        LDA #$FF
        STA $DC00
        LDX #$FF
        TXS
        {after_intro}
    title:
        LDA #{BLUE}
        STA $D020
        LDA #0
        STA $D021
        {copier_title}
    title_loop:                ; fire on port 2 starts the game
        LDA $DC00
        AND #$10
        BNE title_loop
    play:
        LDA #{LBLUE}
        STA $D020
        LDA #0
        STA $D021
        {copier_play}
        LDA #20
        STA px
        LDX #5
    fall_init:
        LDA fall_row,X
        STA fy,X
        DEX
        BPL fall_init
    play_loop:
        LDA $D012
        CMP #$FB
        BNE play_loop
        INC tick
        LDA tick
        AND #1
        BNE falls
        LDA #32                ; the ball: off its old place, moved by the joystick, drawn again
        LDY px
        STA $0720,Y            ; row 20
        LDA $DC00
        AND #$04
        BNE not_left
        LDA px
        BEQ not_left
        DEC px
    not_left:
        LDA $DC00
        AND #$08
        BNE not_right
        LDA px
        CMP #39
        BEQ not_right
        INC px
    not_right:
        LDY px
        LDA #81
        STA $0720,Y
        LDA #{YELLOW}
        STA $DB20,Y
    falls:                     ; a block falls a row every 4 frames, each on its own frame
        LDA tick
        AND #3
        CMP #3
        BNE score
        LDX #5
    fall_each:
        LDY fy,X
        LDA row_lo,Y
        STA $FB
        LDA row_hi,Y
        STA $FC
        LDY fall_col,X
        LDA #32
        STA ($FB),Y
        INC fy,X
        LDY fy,X
        CPY #20
        BNE fall_draw
        LDY #2
        TYA
        STA fy,X
    fall_draw:
        LDA row_lo,Y
        STA $FB
        LDA row_hi,Y
        STA $FC
        CLC
        LDY fall_col,X
        LDA #{BLOCK}
        STA ($FB),Y
        LDA $FC                ; its colour, at the same place in colour RAM
        CLC
        ADC #$D4
        STA $FC
        TXA
        ORA #2
        STA ($FB),Y
        DEX
        BPL fall_each
    score:                     ; the score counts up by itself, a point every 8 frames
        LDA tick
        AND #7
        BNE play_wait
        LDX #3
    score_digit:
        INC $0406,X            ; SCORE's digits, in row 0
        LDA $0406,X
        CMP #58
        BNE play_wait
        LDA #48
        STA $0406,X
        DEX
        BPL score_digit
    play_wait:
        LDA $D012
        CMP #$FB
        BEQ play_wait
        JMP play_loop
";

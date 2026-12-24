//! What a screen's text asks for, and the presses that answer it (walk.rs).

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::*;

/// A screen asking for another disk or side: INSERT SIDE 2, PLEASE INSERT DISK B, USE SIDE ONE;
/// and one asking for the other side of the one in: TURN THE DISK OVER, FLIP DISK, CHANGE DISK
/// SIDE (Street Rod).
const DISK_ASKED: &str = r"\b(?:INSERT|PUT IN|PLACE|USE|(?:TURN|FLIP)(?:\s+(?:THE\s+)?(?:DISK|DISC|DISKETTE))?\s+(?:TO|ON)|GIRA|NEEDS?)\b.{0,40}?\b(?:SIDE|DISK|DISC|LATO)\s*(?:NO\.?|NUMBER|#)?\s*([1-9]|[A-D]|ONE|TWO|THREE|FOUR|III|II|IV|I)(?![A-Z0-9])";
const DISK_TURNED: &str = r"\b(?:TURN|FLIP|REVERSE)\b.{0,16}?\b(?:DISK|DISC|DISKETTE)\b.{0,12}?\bOVER\b|\b(?:TURN|FLIP)\s+OVER\b.{0,16}?\b(?:DISK|DISC|DISKETTE)\b|\bFLIP\s+(?:THE\s+)?(?:DISK|DISC|DISKETTE|SIDES?)\b|\bOTHER\s+SIDE\b|\bCHANGE\s+(?:THE\s+)?(?:DISK|DISC|DISKETTE)\s+SIDE\b|\bCHANGE\s+SIDES?\b|\bSWAP\s+(?:YOUR\s+|THE\s+)?(?:DISK|DISC|DISKETTE)\b|\bDISKETTE\s+WENDEN\b";
static DISK_ASKED_RE: LazyLock<Regex> = LazyLock::new(|| re(&format!("(?s){DISK_ASKED}")));
static DISK_TURNED_RE: LazyLock<Regex> = LazyLock::new(|| re(&format!("(?s){DISK_TURNED}")));

/// A side's or disk's name as a number: 2, B, TWO and II are 2. None for anything else.
pub fn side_number(word: &str) -> Option<usize> {
    let w = upper(py_strip(word));
    if !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()) {
        return w.parse::<usize>().ok().filter(|&n| n != 0);
    }
    side_word(&w.to_lowercase())
}

/// Which of a game's disk images (from 1) a screen's text asks to have put in, when it asks
/// for one that isn't: the image whose side is the one named, else the one in that place
/// when none of them says; for TURN THE DISK OVER, the next one. None when it asks for none,
/// for the one in, or for one the game hasn't got.
pub fn disk_asked(text: &str, disks: &[String], inserted: usize) -> Option<usize> {
    if disks.len() < 2 {
        return None;
    }
    let t = spaced(&upper(text));
    let want = if let Some(w) = group1(&DISK_ASKED_RE, &t) {
        side_number(&w).and_then(|n| {
            let named: Vec<usize> = disks.iter().enumerate().filter(|(_, s)| **s == n.to_string()).map(|(i, _)| i + 1).collect();
            if let Some(&first) = named.first() {
                Some(first)
            } else if n <= disks.len() && disks[n - 1].is_empty() {
                Some(n)
            } else {
                None
            }
        })
    } else if found(&DISK_TURNED_RE, &t) {
        Some(inserted % disks.len() + 1)
    } else {
        None
    };
    want.filter(|&w| w != inserted)
}

static YN: LazyLock<Regex> = LazyLock::new(|| re(r"Y/N|\bY OR N\b|\(Y\)|\bYES OR NO\b|\(Y,N\)|(?<![A-Z])[ASJO]/N(?![A-Z])|\([ASJO],N\)"));
static ABOUT_DRIVE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"DISK|DRIVE|1541|SOUND|MUSIC|OK\s*\?|CORRECT|CONFIRM|READY|PROCEED|\bNEW GAME\b|\bNEW ADVENTURE\b|\bSTART (?:A )?GAME\b|\bPLAY AGAIN\b|\bPLAY A NEW GAME\b|\bNOCHMAL\b|\bAUTO ?SELECT\b",
    )
});
static RUN_STOP: LazyLock<Regex> =
    LazyLock::new(|| re(r"\[?RUN/STOP\]?[\s.:=\-]*(?:(?:TO\s+)?(?:START|PLAY|BEGIN|CONTINUE|EXIT|SKIP|LEAVE)|KEY)|\[RUN/STOP\]"));
static PRESS_KEY: LazyLock<Regex> = LazyLock::new(|| {
    re(r#"\b(?:PRESS(?:ING)?|HIT|TYPE|PUSH) +(?:THE +)?(?:KEY +)?(["'<(\[]?)(F[1-8]|[A-Z0-9])["'>)\]]?(?=[ .,!:;)\-]|\n?\z)( *\w*)"#)
});
static PRESS_PLUS: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:PRESS|HIT|PUSH)\s+\+(?=[ .,!:;)\-]|\n?\z)"));
static PAREN_START: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?:^|[\s(])(?:\(([A-Z0-9])\)|\[([A-Z0-9])\]|([A-Z])=)\s*(?:TO\s+)?(?:START|BEGIN|PLAY\b|COMMENCE|JOUER|SPIELEN|JUGAR|GIOCA)")
});
static LETTER_MENU_A: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*A(?:[).]| +-)\s+\S"));
static LETTER_MENU_B: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*B(?:[).]| +-)\s+\S"));
static BRACKETED: LazyLock<Regex> = LazyLock::new(|| re(r"(?:\(([A-Z0-9])\)|\[([A-Z0-9])\]|\b([A-Z0-9])\))([A-Z]*)"));
static KEY_LINE: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^[ \t]*([A-Z0-9])[ \t]{2,}([A-Z]+)\b"));
static CARDS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    ["VGA", "SOUND ?BLASTER", "AD ?LIB"].iter().map(|card| re(&format!(r"(?m)^\s*\(?([1-9A-Z])\s*[).:=-]+\s*.*\b{card}\b"))).collect()
});
static TO_START: LazyLock<Regex> = LazyLock::new(|| {
    re(r"\b(F[1-8]|\d)\s*(?:(?:TO|FOR|[-=:.)])?\s*(?:START|BEGIN|PLAY\b|COMMENCE)|(?:TO|FOR|[-=:.)])\s*(?:GAME\b|SPIEL\b))")
});
static FIRE: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:FIRE|TRIGGER)\b"));
static PORT_ONE: LazyLock<Regex> = LazyLock::new(|| re(r"PORT\s*(?:1(?!\d)|ONE\b)"));
static SPACE: LazyLock<Regex> = LazyLock::new(|| re(r"\bSPACE"));
static RETURN: LazyLock<Regex> = LazyLock::new(|| re(r"\bRETURN\b"));
static CLICK: LazyLock<Regex> = LazyLock::new(|| re(r"\bCLICK"));
static NAME: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:NAME|INITIALS|NOMBRE)\b"));
static ENTER: LazyLock<Regex> = LazyLock::new(|| re(r"ENTER|TYPE|YOUR|INPUT|TECLEE|ESCRIBA|INTRODUCE|DIME"));
static HOW_MANY: LazyLock<Regex> = LazyLock::new(|| re(r"\bHOW (?:MANY|MUCH|WIDE|DEEP|TALL|LONG)\b|\bCUANT[OA]S\b"));
static RANGE_NUM: LazyLock<Regex> = LazyLock::new(|| re(r"[\(\[]\s*(\d{1,3})\s*(?:-|TO)\s*(\d{1,3})\s*[\)\]]"));
static LETTER_LIST: LazyLock<Regex> = LazyLock::new(|| re(r"\(([A-Z])(?:,\s*[A-Z]){1,},\s*([A-Z])\)"));
static OR_CHOICE: LazyLock<Regex> = LazyLock::new(|| re(r"\b([A-Z])\s+OR\s+([B-M]|[O-Z])\s*\?"));
static TRAINER_Q: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:UNLIMITED|INFINITE|ENDLESS|INVINCIB\w*|IMMORTAL|TRAINER|LEVEL ?SKIP|CHEAT|SEE THE END)\b[^\n]*\?|\bRESTORE\b[^\n]*\bSAVED\b[^\n]*\?|\bINSTRUCTIONS\s*\?",
    )
});
static CASH_BET: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:STARTING CASH|CASH|BET|STAKE|WAGER)\b[^\n]*[?:]"));
static CHOICE_ONE: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b(?:UNO O DOS|JUGADORES|YOUR CHOICE|WHICH LEVEL|NIVEL|NUMBER OF PLAYERS)\b[^\n]*[?:]"));
static ZX_INPUT_CURSOR: LazyLock<Regex> = LazyLock::new(|| re(r#"(?:^|\s|")[LC]"?\z"#));
static LOAD_ERR: LazyLock<Regex> = LazyLock::new(|| re(r"\?LOAD +ERROR|FILE NOT FOUND|\bDOS +ERROR\b"));
static ONE_PAREN: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^\s*\(?1\)"));
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)\(1\s*-\s*\d\)|\b1\s*-\s*\d\b|^\s*\(?1\s*[.)]"));
static GO: LazyLock<Regex> = LazyLock::new(|| re(r"\A(?:(?:START|BEGIN|PLAY|COMMENCE)\b.*(?:GAME|PLAY)|START(?=\n?\z))"));
static ALNUM: LazyLock<Regex> = LazyLock::new(|| re(r"[A-Z0-9]"));
static CURSOR: LazyLock<Regex> = LazyLock::new(|| re(r"CRSR|CURSOR|RETURN"));

fn digits_return(n: u32) -> String {
    let mut seq: Vec<String> = n.to_string().chars().map(|c| format!("k:{c}")).collect();
    seq.push("k:return".into());
    seq.join(",")
}

/// Python's str.rfind("\n", 0, end), with its reading of a negative end.
fn rfind_newline(t: &[u8], end: i64) -> i64 {
    let len = t.len() as i64;
    let end = if end < 0 { (end + len).max(0) } else { end.min(len) };
    t[..end as usize].iter().rposition(|&c| c == b'\n').map_or(-1, |i| i as i64)
}

/// The presses a screen's text asks for, in order, each (buttons, hold) as in Walk.moves, where
/// buttons may be a sequence ("k:1,k:return", pressed one after the other): a typed answer is
/// its key then Return, since a BASIC program's INPUT waits for Return and a GET takes the key
/// and ignores it. In order:
///
/// - for a game on several disks (`disks`, their sides; `inserted`, the one in), a screen asking
///   for another (disk_asked): that disk swapped in ("d:2"), then what else the screen asks for
///   (PRESS FIRE, RETURN), which the next presses give;
/// - a Y/N question: N, then Y; Y first for a question about the drive or the sound (a trainer's
///   "unlimited lives?" or a skill code is better left at N);
/// - a key it names: PRESS S TO START, HIT 'P', (J)OYSTICK then (G)AME (`keyed_words`, best
///   first; also K)EYBOARD, and a line "P PLAY"), F7 TO PLAY, 9: START PLAY;
/// - the choice that names VGA in a menu of graphics cards (DOS): the best picture; the Sound
///   Blaster's, then the AdLib's, in a menu of sound cards (the core has both);
/// - fire (or trigger), on either joystick port (port 1 first when the text names it); space;
///   Return; a click, on a machine with a `mouse`, for CLICK;
/// - a name to enter: AAA and Return;
/// - a number asked for (HOW MANY, HOW MUCH): 10 and Return;
/// - a numbered menu: 1 and Return; for a menu of "1)" lines (DOS), 1 alone first;
/// - a menu to move through to its START GAME (or COMMENCE PLAY) line: Return (cursor keys, or
///   any menu on a `keyboard` machine) or fire (joystick) where the cursor is, then down and the
///   same, as many times as there are lines above it, a toggle answering with too small a change
///   to count.
///
/// A move is listed more than once when it is to be tried more than once.
pub fn prompts(text: &str, keyed_words: &[&str], keyboard: bool, mouse: bool, disks: &[String], inserted: usize) -> Vec<Move> {
    let t = spaced(&upper(text));
    let mut out: Vec<Move> = Vec::new();
    fn add(out: &mut Vec<Move>, moves: &[(&str, u64)]) {
        for (b, h) in moves {
            let m = (b.to_string(), *h);
            if !out.contains(&m) {
                out.push(m);
            }
        }
    }
    if let Some(swap) = disk_asked(text, disks, inserted) {
        add(&mut out, &[(&format!("d:{swap}"), 6)]);
    }
    for m in YN.find_iter(&t).filter_map(Result::ok) {
        let b = t.as_bytes();
        let start = (rfind_newline(b, rfind_newline(b, rfind_newline(b, m.start() as i64))) + 1) as usize;
        // The question's line and the two above it; "" when the rfinds overshoot, as Python's
        // slice gives (a question on the first line: rfind's end of -1 reads to the last char).
        let line = t.get(start..m.end()).unwrap_or("");
        let yes_key = match m.as_str().bytes().find(|c| matches!(c, b'A' | b'S' | b'J' | b'O' | b'Y')) {
            Some(b'A') => "k:a,k:return",
            Some(b'S') => "k:s,k:return",
            Some(b'J') => "k:j,k:return",
            Some(b'O') => "k:o,k:return",
            _ => "k:y,k:return",
        };
        let (no, yes) = (("k:n,k:return", 6), (yes_key, 6));
        if found(&ABOUT_DRIVE, line) {
            add(&mut out, &[yes, no]);
        } else {
            add(&mut out, &[no, yes]);
        }
    }
    if found(&TRAINER_Q, &t) {
        add(&mut out, &[("k:n,k:return", 6), ("k:y,k:return", 6)]);
    }
    if found(&RUN_STOP, &t) {
        add(&mut out, &[("k:escape", 6)]);
    }
    for c in PRESS_KEY.captures_iter(&t).filter_map(Result::ok) {
        let quoted = c.get(1).map_or("", |g| g.as_str());
        let key = c.get(2).map_or("", |g| g.as_str());
        let after = py_strip(c.get(3).map_or("", |g| g.as_str()));
        if key == "A" && quoted.is_empty() && after != "TO" && after != "FOR" {
            continue; // "press a key"
        }
        add(&mut out, &[(&format!("k:{}", key.to_lowercase()), 6)]);
    }
    if !keyboard && found(&PRESS_PLUS, &t) {
        add(&mut out, &[("k:minus", 6)]);
    }
    // (J)OYSTICK, or as DOS games often wrote it, K)EYBOARD
    let mut keyed: HashMap<String, String> = HashMap::new();
    let mut bracket_choices: Vec<(String, String)> = Vec::new();
    for c in BRACKETED.captures_iter(&t).filter_map(Result::ok) {
        let k = c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3)).map_or("", |g| g.as_str()).to_string();
        let rest = c.get(4).map_or("", |g| g.as_str());
        let word = format!("{k}{rest}");
        keyed.insert(word.clone(), k.clone());
        if (rest.len() >= 2 || word == "GO") && rest.bytes().all(|b| b.is_ascii_uppercase()) {
            bracket_choices.push((word, k));
        }
    }
    // or as a line of its own, the key set apart before the word (ZZT's "P  Play")
    for c in KEY_LINE.captures_iter(&upper(text)).filter_map(Result::ok) {
        keyed.entry(c[2].to_string()).or_insert_with(|| c[1].to_string());
    }
    for word in keyed_words {
        if let Some(k) = keyed.get(*word) {
            add(&mut out, &[(&format!("k:{}", k.to_lowercase()), 6)]);
        }
    }
    for card in CARDS.iter() {
        for c in card.captures_iter(&t).filter_map(Result::ok) {
            add(&mut out, &[(&format!("k:{}", c[1].to_lowercase()), 6)]);
        }
    }
    for c in TO_START.captures_iter(&t).filter_map(Result::ok) {
        add(&mut out, &[(&format!("k:{}", c[1].to_lowercase()), 6)]);
    }
    for c in PAREN_START.captures_iter(&t).filter_map(Result::ok) {
        if let Some(k) = c.get(1).or_else(|| c.get(2)).or_else(|| c.get(3)).map(|g| g.as_str()) {
            add(&mut out, &[(&format!("k:{}", k.to_lowercase()), 6)]);
        }
    }
    if found(&FIRE, &t) {
        // the C64's port 1 is pad 2
        if found(&PORT_ONE, &t) {
            add(&mut out, &[("2:b", 25), ("b", 25)]);
        } else {
            add(&mut out, &[("b", 25), ("2:b", 25)]);
        }
    }
    if found(&SPACE, &t) {
        add(&mut out, &[("k:space", 6)]);
    }
    if found(&RETURN, &t) {
        add(&mut out, &[("k:return", 6)]);
    }
    if mouse && found(&CLICK, &t) {
        add(&mut out, &[("m:click", 6)]);
    }
    if found(&NAME, &t) && found(&ENTER, &t) {
        add(&mut out, &[("k:a,k:a,k:a,k:return", 6)]);
    }
    if found(&HOW_MANY, &t) {
        if let Some(c) = RANGE_NUM.captures(&t).ok().flatten() {
            if let (Ok(lo), Ok(hi)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) {
                if hi > lo {
                    let dr = digits_return(lo.max(1));
                    add(&mut out, &[(&dr, 6)]);
                }
            }
        }
        add(&mut out, &[("k:1,k:0,k:return", 6), ("k:1,k:return", 6)]);
    }
    if found(&CASH_BET, &t) {
        add(&mut out, &[("k:1,k:0,k:0,k:return", 6), ("k:1,k:0,k:return", 6)]);
    }
    if found(&CHOICE_ONE, &t) {
        add(&mut out, &[("k:1,k:return", 6)]);
    }
    if let Some(c) = RANGE_NUM.captures(&t).ok().flatten() {
        if let (Ok(lo), Ok(hi)) = (c[1].parse::<u32>(), c[2].parse::<u32>()) {
            if hi > lo {
                let dr = digits_return(lo.max(1));
                add(&mut out, &[(&dr, 6)]);
                if lo == 0 && hi >= 5 {
                    let hr = digits_return(hi);
                    add(&mut out, &[(&hr, 6)]);
                }
            }
        }
    }
    if let Some(c) = LETTER_LIST.captures(&t).ok().flatten() {
        let a = format!("k:{},k:return", c[1].to_lowercase());
        let b = format!("k:{},k:return", c[2].to_lowercase());
        add(&mut out, &[(&a, 6), (&b, 6)]);
    }
    if let Some(c) = OR_CHOICE.captures(&t).ok().flatten() {
        let a = format!("k:{},k:return", c[1].to_lowercase());
        let b = format!("k:{},k:return", c[2].to_lowercase());
        add(&mut out, &[(&a, 6), (&b, 6)]);
    }
    if found(&ONE_PAREN, &t) {
        add(&mut out, &[("k:1", 6)]);
    }
    if found(&NUMBERED, &t) {
        add(&mut out, &[("k:1,k:return", 6)]);
    }
    let rows: Vec<&str> = t.split('\n').map(py_strip).collect();
    if let Some(go) = rows.iter().position(|r| found(&GO, r)) {
        // the menu's lines are the ones right above it, up to a gap or a rule
        let mut above = 0;
        if go > 0 && found(&ALNUM, rows[go - 1]) {
            while go > above && found(&ALNUM, rows[go - above - 1]) {
                above += 1;
            }
        } else {
            // Double-spaced menu (at least 2 items separated by single blank rows).
            let (mut items, mut r) = (0usize, go);
            while r >= 2 && rows[r - 1].is_empty() && found(&ALNUM, rows[r - 2]) {
                items += 1;
                r -= 2;
            }
            if items >= 2 {
                above = items;
            }
        }
        let keys = keyboard || found(&CURSOR, &t);
        add(&mut out, &[if keys { ("k:return", 6) } else { ("b", 25) }]); // the cursor may be on it already
        let next: Move = if keys { ("k:down,k:return".into(), 6) } else { ("down,b".into(), 6) };
        out.extend(std::iter::repeat_n(next, above.min(8)));
    }
    if out.is_empty() {
        const SKIP: [&str; 9] = ["QUIT", "EXIT", "END", "NO", "HELP", "INSTRUCTIONS", "INFO", "CREDITS", "COPYRIGHT"];
        for (word, k) in bracket_choices {
            if out.len() >= 3 {
                break;
            }
            if !SKIP.contains(&word.as_str()) {
                add(&mut out, &[(&format!("k:{}", k.to_lowercase()), 6)]);
            }
        }
        if out.is_empty() && found(&LETTER_MENU_A, &t) && found(&LETTER_MENU_B, &t) {
            add(&mut out, &[("k:a", 6), ("k:b", 6)]);
        }
    }
    out
}

static ZX_START: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?m)(?:^|\s)\W?([A-Z0-9])\W?(?:\s*[-=.:)>]+\s*|\s+)(?:TO\s+|PARA\s+)?(?:START|PLAY|BEGIN|COMMENCE|FINISH|JUGAR|COMENZAR|EMPEZAR|INICIAR|GIOCA)\b",
    )
});
static ZX_STICK: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)(?:^|\s)\W?([A-Z0-9])\W?(?:\s*[-=.:)>]+\s*|\s+)(?:FOR\s+)?KEMPSTON\b"));
static ZX_KEYS: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?m)(?:^|\s)\W?([A-Z0-9])\W?(?:\s*[-=.:)>]+\s*|\s+)(?:FOR\s+)?(?:KEYBOARD|TECLADO|KEYS)\b"));
static ZX_SINCLAIR: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?m)(?:^|\s)\W?([A-Z0-9])\W?(?:\s*[-=.:)>]+\s*|\s+)(?:FOR\s+)?(?:SINCLAIR|INTERFACE\s*(?:2|II|TWO))\b"));
static ZX_CURSOR: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?m)(?:^|\s)\W?([A-Z0-9])\W?(?:\s*[-=.:)>]+\s*|\s+)(?:FOR\s+)?(?:CURSOR|PROTEK|AGF)\b"));
static ZX_ENTER: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:PRESS|HIT|PULSA|PULSE|PREMI|THEN)\b.{0,12}\bENTER\b"));

/// What a Spectrum screen asks for: the key of its START line, then its Kempston's (the pad is
/// one) or its keyboard's, then what `prompts` read, fire being the pad's A here, and ENTER.
pub fn spectrum(text: &str, asked: Vec<Move>, prefer: Option<&str>) -> Vec<Move> {
    let t = spaced(&upper(text));
    let mut out: Vec<Move> = Vec::new();
    // A control scheme asked for goes before START, and the others' lines are left alone.
    let lines: Vec<&LazyLock<Regex>> = match prefer {
        Some("cursor") => vec![&ZX_CURSOR, &ZX_START],
        Some("sinclair") => vec![&ZX_SINCLAIR, &ZX_START],
        Some("keys") => vec![&ZX_KEYS, &ZX_START],
        _ => vec![&ZX_START, &ZX_STICK, &ZX_KEYS],
    };
    for r in lines {
        for c in r.captures_iter(&t).filter_map(Result::ok).take(1) {
            out.push((format!("k:{}", c[1].to_lowercase()), 6));
        }
    }
    out.extend(asked.into_iter().filter(|(b, _)| b != "2:b").map(|(b, h)| (if b == "b" { "a".into() } else { b }, h)));
    if found(&ZX_ENTER, &t) {
        out.push(("k:return".into(), 6));
    }
    if out.is_empty() {
        let lines: Vec<&str> = py_splitlines(&t).into_iter().map(py_strip).filter(|l| !l.is_empty()).collect();
        if let Some(&last) = lines.last() {
            if found(&ZX_INPUT_CURSOR, last) && lines.iter().any(|l| l.contains('?') || l.contains(':')) {
                out.push(("k:1,k:return".into(), 6));
                out.push(("k:n,k:return".into(), 6));
            }
        }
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

/// Whether a prompt press moved a multi-field setup screen to a new prompt or banner line,
/// ignoring appended typed text and 1-character toggles.
pub fn prompt_changed(before: &str, after: &str, before_asked: &[Move], after_asked: &[Move]) -> bool {
    if before == after {
        return false;
    }
    if after_asked != before_asked {
        return true;
    }
    let a_lines: Vec<&str> = py_splitlines(before).into_iter().map(py_strip).filter(|l| !l.is_empty()).collect();
    let b_lines: Vec<&str> = py_splitlines(after).into_iter().map(py_strip).filter(|l| !l.is_empty()).collect();
    if b_lines.len() > a_lines.len()
        && b_lines[a_lines.len()..].iter().any(|l| {
            let n = l.chars().filter(|c| !py_space(*c)).count();
            n >= 8 || l.contains('?') || found(&YN, &upper(l))
        })
    {
        return true;
    }
    py_splitlines(before).into_iter().zip(py_splitlines(after)).any(|(a, b)| {
        let (a, b) = (py_strip(a), py_strip(b));
        if a == b || a.is_empty() || b.is_empty() || b.starts_with(a) || a.starts_with(b) || b.ends_with(a) || a.ends_with(b) {
            return false;
        }
        let ca: Vec<char> = a.chars().filter(|c| !py_space(*c)).collect();
        let cb: Vec<char> = b.chars().filter(|c| !py_space(*c)).collect();
        ca.iter().zip(&cb).filter(|(x, y)| x != y).count() + ca.len().abs_diff(cb.len()) >= 4
    })
}

/// Whether a screen's text reports a C64 load error or missing file.
pub fn is_load_error(text: &str) -> bool {
    found(&LOAD_ERR, &upper(text))
}

/// Whether a screen is a short non-interactive loading/wait banner worth waiting out.
pub fn loading_wait(text: &str) -> bool {
    let lines: Vec<&str> = py_splitlines(text).into_iter().map(py_strip).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() || lines.len() > 6 {
        return false;
    }
    let letters = text.chars().filter(|c| c.is_ascii_alphabetic()).count();
    if letters > 180 {
        return false;
    }
    let t = spaced(&upper(text));
    const INTERACTIVE: [&str; 11] = ["PRESS", "HIT", "KEY", "FIRE", "SPACE", "RETURN", "ENTER", "?", "Y/N", "CLICK", "START"];
    if INTERACTIVE.iter().any(|w| t.contains(w)) {
        return false;
    }
    const WAIT: [&str; 10] = [
        "PLEASE WAIT",
        "NOW LOADING",
        "LOADING GAME",
        "GAME LOADER",
        "CREATING GAME",
        "SORTING DATA",
        "DECRUNCHING",
        "UNPACKING",
        "LOADING...",
        "LOADING .",
    ];
    WAIT.iter().any(|w| t.contains(w)) || (lines.len() <= 4 && letters <= 60 && t.trim() == "LOADING")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_prompts_try_y_first_and_zx_finish_maps_key() {
        let yn = prompts("Selection Ok ? (Y/N)", &KEYED, false, false, &[], 1);
        assert_eq!(yn[0].0, "k:y,k:return");
        let trainer = prompts("Unlimited lives (Y/N)?", &KEYED, false, false, &[], 1);
        assert_eq!(trainer[0].0, "k:n,k:return");
        let zx = spectrum("E Edit\nF Finish", prompts("E Edit\nF Finish", &KEYED, false, false, &[], 1), None);
        assert_eq!(zx[0].0, "k:f");
    }

    #[test]
    fn double_spaced_go_menu_and_bracket_fallback() {
        let menu = "TRAINER\n\n\nOPT A N\n\nOPT B N\n\nOPT C N\n\nOPT D N\n\nSTART GAME\nUSE CURSOR";
        let got = prompts(menu, &KEYED, false, false, &[], 1);
        assert_eq!(got.len(), 5);
        assert_eq!(got[0].0, "k:return");
        assert!(got[1..].iter().all(|m| m.0 == "k:down,k:return"));

        let single_gap = prompts("TITLE\n\nSTART GAME\nSELECT JOYSTICK", &KEYED, false, false, &[], 1);
        assert_eq!(single_gap, vec![("b".into(), 25)]);

        let adv = prompts("BY AUTHOR (C) 1988\nYOU MAY:\n(C)ONTINUE ONWARDS\n(Q)UIT", &KEYED, false, false, &[], 1);
        assert_eq!(adv, vec![("k:c".into(), 6)]);
    }

    #[test]
    fn trainer_spanish_cash_and_input_cursor_prompts() {
        let tr = prompts("UNLIMITED LIVES ??", &KEYED, false, false, &[], 1);
        assert_eq!(tr, vec![("k:n,k:return".into(), 6), ("k:y,k:return".into(), 6)]);
        assert!(prompt_changed("UNLIMITED LIVES ?", "UNLIMITED TIME ?", &tr, &tr));
        assert!(prompt_changed("UNLIMITED LIVES ??", "UNLIMITED TIME ?", &tr, &tr));
        assert!(!prompt_changed("SOUND ON", "SOUND OFF", &[], &[]));

        assert_eq!(prompts("TECLEE SU NOMBRE:", &KEYED, false, false, &[], 1), vec![("k:a,k:a,k:a,k:return".into(), 6)]);
        assert_eq!(
            prompts("CUANTOS JUGADORES?", &KEYED, false, false, &[], 1),
            vec![("k:1,k:0,k:return".into(), 6), ("k:1,k:return".into(), 6)]
        );
        assert_eq!(prompts("UNO O DOS?", &KEYED, false, false, &[], 1), vec![("k:1,k:return".into(), 6)]);
        assert_eq!(
            prompts("STARTING CASH:", &KEYED, false, false, &[], 1),
            vec![("k:1,k:0,k:0,k:return".into(), 6), ("k:1,k:0,k:return".into(), 6)]
        );

        let zx_in = spectrum("LEVEL?\nL", prompts("LEVEL?\nL", &KEYED, false, false, &[], 1), None);
        assert_eq!(zx_in, vec![("k:1,k:return".into(), 6), ("k:n,k:return".into(), 6)]);
        let zx_quote = spectrum("GUESS:\n\"C\"", prompts("GUESS:\n\"C\"", &KEYED, false, false, &[], 1), None);
        assert_eq!(zx_quote, vec![("k:1,k:return".into(), 6), ("k:n,k:return".into(), 6)]);

        assert!(is_load_error("?LOAD  ERROR IN 0\nREADY."));
        assert!(is_load_error("FILE NOT FOUND"));
        assert!(!is_load_error("READY."));

        assert!(loading_wait("LOADING PLEASE WAIT"));
        assert!(loading_wait("NOW LOADING"));
        assert!(loading_wait("DECRUNCHING"));
        assert!(loading_wait("LOADING"));
        assert!(!loading_wait("LOADING PLEASE WAIT\nPRESS SPACE"));
        assert!(!loading_wait("LOADING?"));
        assert!(!loading_wait("LINE1\nLINE2\nLINE3\nLINE4\nLOADING"));
    }

    #[test]
    fn round7_yn_languages_new_game_trainer_and_appended_prompts() {
        let sn = prompts("DESEA INTRODUCCION ? (S/N)", &KEYED, false, false, &[], 1);
        assert_eq!(sn, vec![("k:n,k:return".into(), 6), ("k:s,k:return".into(), 6)]);

        let new_game = prompts("DO YOU WISH TO PLAY A NEW GAME? Y/N", &KEYED, false, false, &[], 1);
        assert_eq!(new_game, vec![("k:y,k:return".into(), 6), ("k:n,k:return".into(), 6)]);

        let trainer_play = prompts("PLAY WITHOUT ENEMY-COLLISION [Y/N]", &KEYED, false, false, &[], 1);
        assert_eq!(trainer_play, vec![("k:n,k:return".into(), 6), ("k:y,k:return".into(), 6)]);

        let invinc = prompts("INVINCIBILITY FOR PLAYER 1 ?", &KEYED, false, false, &[], 1);
        assert_eq!(invinc, vec![("k:n,k:return".into(), 6), ("k:y,k:return".into(), 6)]);

        let end_now = prompts("WANNA SEE THE END NOW [Y/N]", &KEYED, false, false, &[], 1);
        assert_eq!(end_now, vec![("k:n,k:return".into(), 6), ("k:y,k:return".into(), 6)]);

        assert!(prompt_changed("LINE1 [Y/N]", "LINE1 [Y/N]\nLINE2 [Y/N]", &trainer_play, &trainer_play));
        assert!(!prompt_changed("ENTER NAME:", "ENTER NAME:\nAAA", &[], &[]));
    }

    #[test]
    fn round8_disk_turn_run_stop_plus_paren_german_and_waits() {
        let two = vec![String::new(), String::new()];
        assert_eq!(disk_asked("TURN DISK TO SIDE 2 THEN HIT RETURN.", &two, 1), Some(2));
        assert_eq!(prompts("TURN DISK TO SIDE 2 THEN HIT RETURN.", &KEYED, false, false, &two, 1)[0].0, "d:2");

        let rs = prompts("[SPACE] TO READ OR [RUN/STOP] TO START\nPRESS [O] TO TOGGLE", &KEYED, false, false, &[], 1);
        assert_eq!(rs[0].0, "k:escape");

        assert_eq!(prompts("PRESS +", &KEYED, false, false, &[], 1), vec![("k:minus".into(), 6)]);
        assert!(prompts("PRESS +", &KEYED, true, false, &[], 1).is_empty());

        let pe = prompts("PRESSING 'E'\n(E) START THE GAME", &KEYED, false, false, &[], 1);
        assert_eq!(pe[0].0, "k:e");

        assert_eq!(prompts("S=START", &KEYED, false, false, &[], 1), vec![("k:s".into(), 6)]);

        let de = prompts("NOCHMAL (J/N)", &KEYED, false, false, &[], 1);
        assert_eq!(de, vec![("k:j,k:return".into(), 6), ("k:n,k:return".into(), 6)]);

        let go = prompts("G)O ADVENTURING", &KEYED, false, false, &[], 1);
        assert_eq!(go, vec![("k:g".into(), 6)]);

        let ab = prompts("A) FIRST\nB) SECOND", &KEYED, false, false, &[], 1);
        assert_eq!(ab, vec![("k:a".into(), 6), ("k:b".into(), 6)]);

        assert!(loading_wait("GAME LOADER\nMAKE SURE ONLY ONE DISK DRIVE"));
        assert!(loading_wait("NOW CREATING GAME\n12%"));
        assert!(loading_wait("SORTING DATA - PLEASE WAIT 1-250"));
        assert!(loading_wait("VERSION 1.1\nLOADING ."));
        assert!(!loading_wait("LINE1\nLINE2\nLINE3\nLINE4\nLOADING"));
    }

    #[test]
    fn round9_prompts() {
        let two = vec![String::new(), String::new()];
        assert_eq!(disk_asked("TURN THE DISK ON SIDE 2", &two, 1), Some(2));
        assert_eq!(disk_asked("GIRA IL DISCO SUL LATO 2", &two, 1), Some(2));

        let na = prompts("NEW ADVENTURE ? Y OR N", &KEYED, false, false, &[], 1);
        assert_eq!(na, vec![("k:y,k:return".into(), 6), ("k:n,k:return".into(), 6)]);

        let rs = prompts("WANT TO RESTORE PREVIOUSLY SAVED GAME?", &KEYED, false, false, &[], 1);
        assert_eq!(rs, vec![("k:n,k:return".into(), 6), ("k:y,k:return".into(), 6)]);

        let inst = prompts("INSTRUCTIONS ?", &KEYED, false, false, &[], 1);
        assert_eq!(inst, vec![("k:n,k:return".into(), 6), ("k:y,k:return".into(), 6)]);

        assert_eq!(prompts("NUMBER OF PLAYERS (MAX 4)?", &KEYED, false, false, &[], 1), vec![("k:1,k:return".into(), 6)]);

        let br = prompts("[H]IGHSCORESAVER OR [U]NLIMITED HEALTH", &KEYED, false, false, &[], 1);
        assert_eq!(br, vec![("k:h".into(), 6), ("k:u".into(), 6)]);

        let an = prompts("JOYSTICK? (A/N)", &KEYED, false, false, &[], 1);
        assert_eq!(an, vec![("k:n,k:return".into(), 6), ("k:a,k:return".into(), 6)]);
    }

    #[test]
    fn round10_prompts() {
        let two = vec![String::new(), String::new()];
        assert_eq!(disk_asked("PLEASE SWAP YOUR DISK", &two, 1), Some(2));
        assert_eq!(disk_asked("BITTE DISKETTE WENDEN", &two, 1), Some(2));

        assert!(is_load_error("DOS ERROR :@."));

        let rs1 = prompts("[SPACE] .... PAGE FORWARD\n[RUN/STOP] .... START GAME", &KEYED, false, false, &[], 1);
        assert_eq!(rs1[0].0, "k:escape");
        let rs2 = prompts("ENGAGED / READY\nTERMINAL ON/OFF - [RUN/STOP]", &KEYED, false, false, &[], 1);
        assert_eq!(rs2[0].0, "k:escape");

        let auto_sel = prompts("AUTO SELECT FORCES Y/N", &KEYED, false, false, &[], 1);
        assert_eq!(auto_sel, vec![("k:y,k:return".into(), 6), ("k:n,k:return".into(), 6)]);

        assert_eq!(prompts("HOW WIDE?", &KEYED, false, false, &[], 1)[0].0, "k:1,k:0,k:return");
        assert_eq!(prompts("HOW MANY ITEMS [20-300]?", &KEYED, false, false, &[], 1)[0].0, "k:2,k:0,k:return");
        assert_eq!(prompts("HOW MANY PLAYERS? (1 TO 4)?", &KEYED, false, false, &[], 1)[0].0, "k:1,k:return");
        assert_eq!(prompts("SPEED(0-10)", &KEYED, false, false, &[], 1), vec![("k:1,k:return".into(), 6), ("k:1,k:0,k:return".into(), 6)]);

        let ll = prompts("SKILL LEVEL (H,M,E)", &KEYED, false, false, &[], 1);
        assert_eq!(ll, vec![("k:h,k:return".into(), 6), ("k:e,k:return".into(), 6)]);

        let oc = prompts("A OR B?", &KEYED, false, false, &[], 1);
        assert_eq!(oc, vec![("k:a,k:return".into(), 6), ("k:b,k:return".into(), 6)]);

        let de = prompts("1 - ANLEITUNG\n2 - GAME + PICTURE", &KEYED, false, false, &[], 1);
        assert_eq!(de[0].0, "k:2");

        let ab_dot = prompts("CHOOSE GAME\nA. ADDITION\nB. SUBTRACTION", &KEYED, false, false, &[], 1);
        assert_eq!(ab_dot, vec![("k:a".into(), 6), ("k:b".into(), 6)]);
    }
}

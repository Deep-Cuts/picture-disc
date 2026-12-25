//! Starting a dump the core's own autostart would start wrong (walk.rs, Walk.boot).

use super::*;

/// A 1541 disk image's sizes: 35 tracks (40 on some), with an error byte a sector on some.
pub const D64_SIZES: [usize; 4] = [174848, 175531, 196608, 197376];

type D64File = ((String, u32, u32), Vec<u8>, usize);

/// The programs in a .d64's directory, in its order: (name, the address it loads at, how
/// many bytes it loads), followed along each file's chain of sectors. Empty for an image of
/// another size.
pub fn d64_programs(data: &[u8]) -> Vec<(String, u32, u32)> {
    d64_files(data).0.into_iter().map(|f| f.0).collect()
}

/// The readable PRGs of `d64_programs`, each with the first bytes it loads and its starting
/// track, plus whether an unreadable closed PRG appeared before the first readable one.
fn d64_files(data: &[u8]) -> (Vec<D64File>, bool) {
    if !D64_SIZES.contains(&data.len()) {
        return (Vec::new(), false);
    }
    let mut zones = vec![0usize];
    zones.extend([21; 17]);
    zones.extend([19; 7]);
    zones.extend([18; 6]);
    zones.extend([17; 10]);
    let sector = |t: usize, s: usize| -> Option<&[u8]> {
        if !(1 <= t && t < zones.len()) || s >= zones[t] {
            return None;
        }
        let at = (zones[1..t].iter().sum::<usize>() + s) * 256;
        (at + 256 <= data.len()).then(|| &data[at..at + 256])
    };
    let mut out = Vec::new();
    let mut first_unreadable = false;
    let mut seen = std::collections::HashSet::new();
    let (mut t, mut s) = (18usize, 1usize);
    while t != 0 && !seen.contains(&(t, s)) {
        let Some(d) = sector(t, s) else { break };
        seen.insert((t, s));
        for e in (0..256).step_by(32) {
            let entry = &d[e..e + 32];
            if entry[2] & 0x87 != 0x82 {
                continue; // not a closed PRG
            }
            let name = latin1(rstrip_a0(&entry[5..21]));
            let (mut size, start_track, mut ft, mut fs) = (0usize, entry[3] as usize, entry[3] as usize, entry[4] as usize);
            let mut chain = std::collections::HashSet::new();
            let first = sector(ft, fs);
            while ft != 0 && !chain.contains(&(ft, fs)) {
                let Some(b) = sector(ft, fs) else { break };
                chain.insert((ft, fs));
                size += if b[0] != 0 { 254 } else { (b[1] as usize).saturating_sub(1) };
                ft = b[0] as usize;
                fs = b[1] as usize;
            }
            if let Some(first) = first.filter(|_| size >= 2) {
                let at = u32::from(first[2]) | u32::from(first[3]) << 8;
                out.push(((name, at, (size - 2) as u32), first[4..].to_vec(), start_track));
            } else if out.is_empty() {
                first_unreadable = true;
            }
        }
        t = d[0] as usize;
        s = d[1] as usize;
    }
    (out, first_unreadable)
}

/// A .d64's own name, from its header: "GAME DISK 2". Empty for an image of another size.
pub fn d64_name(data: &[u8]) -> String {
    if !D64_SIZES.contains(&data.len()) {
        return String::new();
    }
    let at = 357 * 256;
    py_strip(&latin1(rstrip_a0(&data[at + 0x90..at + 0xA0]))).to_string()
}

/// A .d64's id, the two characters after its name in the header ("S2").
pub fn d64_id(data: &[u8]) -> String {
    if !D64_SIZES.contains(&data.len()) {
        return String::new();
    }
    let at = 357 * 256;
    py_strip(&latin1(&data[at + 0xA2..at + 0xA4])).to_string()
}

/// The programs on a .t64 tape image, in its directory's order: (name, the address it loads
/// at, how many bytes it loads). Empty for bytes that aren't one.
pub fn t64_programs(data: &[u8]) -> Vec<(String, u32, u32)> {
    if !data.starts_with(b"C64") || data.len() < 64 {
        return Vec::new();
    }
    let count = u16::from_le_bytes([data[34], data[35]]) as usize;
    let mut out = Vec::new();
    for i in 0..count {
        let (a, b) = (64 + 32 * i, 96 + 32 * i);
        if b > data.len() || data[a] == 0 {
            continue; // past the end, or a free slot
        }
        let entry = &data[a..b];
        let at = u32::from(u16::from_le_bytes([entry[2], entry[3]]));
        let end = u32::from(u16::from_le_bytes([entry[4], entry[5]]));
        let name = latin1(&entry[16..32]);
        out.push((name.trim_end_matches([' ', '\u{a0}']).to_string(), at, end.wrapping_sub(at) & 0xFFFF));
    }
    out
}

fn typeable(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == ' ')
}

/// How to start a disk whose first program can't be loaded, which VICE's autostart (LOAD"*",8,1)
/// takes and crashes on: one that loads above the BASIC vectors and the stack ($0400 on) and
/// runs past the top of memory, so the load wraps round into the processor port at $0000 before
/// anything in it could take over. The Fall Guy's first file is the game's code, which a
/// one-block loader after it reads byte by byte; loaded, it runs from $FFA2 into page zero
/// (2026-12-15). One that loads lower may take over on the way (Mfla's first file, 68950 bytes
/// from $02BF, does). Autostart off, and LOAD"<the first program that can be loaded>",8,1 typed
/// at READY. None for any other dump, or when that program's name has a key the runner can't
/// type. A tape image whose game isn't its first program is started by t64_boot, and a disk whose
/// first program BASIC can't run by `runs`, once a walk has shown that nothing came of it (`again`).
pub fn c64_boot(name: &str, data: &[u8], again: bool) -> Option<Booted> {
    let lower = name.to_lowercase();
    if lower.ends_with(".t64") {
        return t64_boot(data).filter(|i| !i.is_empty()).map(|i| (Vec::new(), i));
    }
    if !lower.ends_with(".d64") {
        return None;
    }
    let programs = d64_programs(data);
    let first = programs.first()?;
    let is_iffl = lower.contains("iffl") || programs.iter().any(|(n, _, _)| upper(n).contains("IFFL"));
    if first.1 < 0x0400 || first.1 + first.2 <= 0x10000 {
        return match runs(data, again) {
            Some((mut pins, inputs)) => {
                if is_iffl && !pins.iter().any(|(k, _)| k == "vice_drive_true_emulation") {
                    pins.push(("vice_drive_true_emulation".into(), "enabled".into()));
                }
                Some((pins, inputs))
            }
            None if is_iffl => Some((vec![("vice_drive_true_emulation".into(), "enabled".into())], Vec::new())),
            None => None,
        };
    }
    let loads = programs[1..].iter().find(|(_, at, size)| at + size <= 0x10000).map(|p| p.0.clone())?;
    if !typeable(&loads) {
        return None;
    }
    Some((vec![("vice_autostart".into(), "disabled".into())], typed(BOOT, &format!("LOAD\"{loads}\",8,1\n"))))
}

/// Whether what loads at BASIC's start is a program: a line's link, its number and a first word.
fn basic(at: u32, head: &[u8]) -> bool {
    at == 0x0801 && head.len() > 4 && head[1] >= 0x08 && head[4] >= 0x20
}

/// Names of programs on a game's disk that aren't the game.
static BESIDE: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"\b(?:DOCS?|DOX|NOTES?|INFO|READ|PICS?|PICTURE|INSTR\w*|INTRO|TITLE|HI|SCORES?|COPY|COPIER|ANLEITUNG)\b|(?: |\.)P\.(?:/|\z)| [%\x23](?:\s|/|\z)",
    )
});
/// Names of a first program that is documentation rather than the game itself.
static DOC_FIRST: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:INFO|DOCS?|DOX|NOTES?|READ(?:ME)?|INSTR\w*|MANUAL|ANLEITUNG)\b"));
/// Names of a first BASIC-runnable program that is a standalone picture viewer, intro, or title before the game.
static PIC_FIRST: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:PICS?|PICTURE|INTRO|TITLE)\b|(?: |\.)P\.(?:/|\z)| [%\x23](?:\s|/|\z)"));
static INTRO_WORD: LazyLock<Regex> = LazyLock::new(|| re(r"\bINTRO\b"));

/// Whether a 1541 `?`-wildcard pattern of the same length matches `candidate`.
fn matches_1541(pattern: &str, candidate: &str) -> bool {
    pattern.chars().count() == candidate.chars().count() && pattern.chars().zip(candidate.chars()).all(|(p, c)| p == '?' || p == c)
}

/// A typeable name or unambiguous 1541 wildcard for `files[game]`, or None if earlier entries
/// collide or the name has no ASCII letters or digits.
fn typed_d64_name(files: &[D64File], game: usize) -> Option<String> {
    let name = &files[game].0 .0;
    if typeable(name) && name.len() < 16 {
        return Some(name.clone());
    }
    let prefix: String = name.chars().take_while(|c| typeable(&c.to_string())).collect();
    if !prefix.trim().is_empty() && !files[..game].iter().any(|f| f.0 .0.starts_with(&prefix)) {
        return Some(format!("{prefix}*"));
    }
    let pat: String = name.chars().map(|c| if typeable(&c.to_string()) { c } else { '?' }).collect();
    if !pat.chars().any(|c| c.is_ascii_alphanumeric()) || files[..game].iter().any(|f| matches_1541(&pat, &f.0 .0)) {
        return None;
    }
    Some(pat)
}

/// How to start a disk whose first program isn't one BASIC can run, or is clearly a doc/info
/// or standalone picture viewer sitting in front of a larger game PRG.
fn runs(data: &[u8], again: bool) -> Option<Booted> {
    let (files, first_unreadable) = d64_files(data);
    let ((first_name, at, size), head, first_track) = files.first()?;
    let skip_first =
        !first_unreadable && (found(&DOC_FIRST, &upper(first_name)) || (basic(*at, head) && found(&PIC_FIRST, &upper(first_name))));
    // Below $0400 it may take over as it loads, and one that loads over BASIC's start is run,
    // except track-18 BAM/directory-art separators whose load address is bogus bytes.
    let over = *at < 0x0801 && at + size > 0x0801;
    if !first_unreadable && *first_track != 18 && (*at < 0x0400 && *size > 0 || over) {
        return None;
    }
    let basic_loader = basic(*at, head) && (*size > 254 || head.iter().any(|&b| matches!(b, 0x93 | 0x97 | 0x9E)));
    if first_unreadable {
        if !again {
            return None;
        }
    } else if !skip_first && (!again || basic_loader) {
        return None;
    }
    let start = if first_unreadable { 0 } else { 1 };
    let games: Vec<usize> =
        (start..files.len()).filter(|&i| basic(files[i].0 .1, &files[i].1) && typed_d64_name(&files, i).is_some()).collect();
    let beside = |i: &&usize| !found(&BESIDE, &upper(&files[**i].0 .0));
    let first_up = upper(first_name);
    let doc_or_intro = found(&DOC_FIRST, &first_up) || found(&INTRO_WORD, &first_up);
    let game = if skip_first {
        *games.iter().filter(beside).filter(|&&i| files[i].0 .2 > *size).max_by_key(|&&i| (files[i].0 .2, std::cmp::Reverse(i))).or_else(
            || {
                doc_or_intro
                    .then(|| {
                        games
                            .iter()
                            .filter(beside)
                            .filter(|&&i| files[i].0 .2 >= 4096)
                            .max_by_key(|&&i| (files[i].0 .2, std::cmp::Reverse(i)))
                    })
                    .flatten()
            },
        )?
    } else {
        *games.iter().filter(beside).max_by_key(|&&i| (files[i].0 .2, std::cmp::Reverse(i))).or(games.first())?
    };
    let typed_name = typed_d64_name(&files, game)?;
    let load = typed(BOOT, &format!("LOAD\"{typed_name}\",8,1\n"));
    let done = load.last()?.frame;
    // Typed while a slow drive loads, RUN waits in the keyboard's buffer.
    let run = typed(done + 60, "RUN\n");
    let pins: Vec<(String, String)> = if skip_first {
        vec![("vice_autostart".into(), "disabled".into())]
    } else {
        vec![("vice_autostart".into(), "disabled".into()), ("vice_drive_true_emulation".into(), "disabled".into())]
    };
    Some((pins, load.into_iter().chain(run).collect()))
}

/// How to start a tape image whose first program isn't the game: one of several programs that
/// each start themselves (from $0801, BASIC's start), put on one tape by a cracker, where the
/// first program that is half the size of the biggest or more (the game, or its first part)
/// isn't the first on the tape. The one before it is a picture, docs or an intro; Super Off
/// Road's picture shows for ever, its processor spinning with interrupts off (2026-12-15), and a
/// tape's owner reset the machine and loaded on. With the tape image VICE presses play only for
/// its autostart, so that stays on: RUN/STOP held over STOPPED stops the RUN it types, then
/// LOAD, the next program on the tape (or LOAD"<its name>" when it is further on), Space to end
/// the wait on FOUND and RUN. None for any other tape, or when the game's name can't be typed or
/// names an earlier program too.
pub fn t64_boot(data: &[u8]) -> Option<Vec<Press>> {
    let programs = t64_programs(data);
    let starts: Vec<(usize, u32)> = programs.iter().enumerate().filter(|(_, p)| p.1 == 0x0801).map(|(i, p)| (i, p.2)).collect();
    if starts.len() < 2 {
        return None;
    }
    let biggest = starts.iter().map(|s| s.1).max()?;
    let game = starts
        .iter()
        .find(|s| 2 * s.1 >= biggest && !found(&DOC_FIRST, &upper(&programs[s.0].0)) && !found(&PIC_FIRST, &upper(&programs[s.0].0)))?
        .0;
    if game == 0 {
        return None;
    }
    let mut name = String::new();
    if game > 1 {
        let prefix: String = programs[game].0.chars().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == ' ').collect();
        name = py_rstrip(&prefix).to_string();
        if name.is_empty() || programs[1..game].iter().any(|p| p.0.starts_with(&name)) {
            return None; // the KERNAL loads the first program whose name starts so
        }
    }
    let load = typed(STOPPED.1 + 50, &if name.is_empty() { "LOAD\n".to_string() } else { format!("LOAD\"{name}\"\n") });
    let done = load.last()?.frame;
    let mut out = vec![Press::new(STOPPED.0, "k:escape", STOPPED.1 - STOPPED.0)];
    out.extend(load);
    out.push(Press::new(done + 60, "k:space", 6));
    out.extend(typed(done + 120, "RUN\n"));
    Some(out)
}

/// Pin 128K hardware for Spectrum tapes tagged `(128k)` in their filename.
pub fn zx_boot(name: &str, _data: &[u8], _again: bool) -> Option<Booted> {
    let lower = name.to_lowercase();
    if (lower.ends_with(".tap") || lower.ends_with(".tzx")) && lower.contains("(128k)") {
        return Some((vec![("fuse_machine".into(), "Spectrum 128K".into())], Vec::new()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zx_boot_pins_128k_for_tagged_tapes() {
        let got = zx_boot("Adventure (1991)(Author)(128k)(Part 1 of 3).tzx", &[], false).unwrap();
        assert_eq!(got.0, vec![("fuse_machine".to_string(), "Spectrum 128K".to_string())]);
        assert!(zx_boot("Adventure (1991)(Author).tap", &[], false).is_none());
        assert!(zx_boot("Snapshot (128k).sna", &[], false).is_none());
    }

    fn make_d64(files: &[(&str, usize, usize)]) -> Vec<u8> {
        let mut zones = vec![0usize];
        zones.extend([21; 17]);
        zones.extend([19; 7]);
        zones.extend([18; 6]);
        zones.extend([17; 10]);
        let off = |t: usize, s: usize| (zones[1..t].iter().sum::<usize>() + s) * 256;
        let mut img = vec![0u8; D64_SIZES[0]];
        let (mut nt, mut ns) = (1usize, 0usize);
        for (i, (name, at, size)) in files.iter().enumerate() {
            let entry = off(18, 1) + i * 32;
            img[entry + 2] = 0x82;
            img[entry + 3] = nt as u8;
            img[entry + 4] = ns as u8;
            let bytes = name.as_bytes();
            img[entry + 5..entry + 21].fill(0xA0);
            img[entry + 5..entry + 5 + bytes.len().min(16)].copy_from_slice(&bytes[..bytes.len().min(16)]);
            let mut left = size + 2;
            let mut first = true;
            while left > 0 {
                let pos = off(nt, ns);
                let chunk = left.min(254);
                let mut payload = vec![0u8; chunk];
                if first {
                    payload[0] = (at & 0xFF) as u8;
                    payload[1] = (at >> 8) as u8;
                    if chunk > 4 {
                        payload[2] = 0x10;
                        payload[3] = 0x08;
                        payload[4] = 0x00;
                        payload[5] = 0x00;
                        if chunk > 6 {
                            payload[6] = 0x9E;
                        }
                    }
                    first = false;
                }
                left -= chunk;
                if left > 0 {
                    let (mut tt, mut ts) = (nt, ns + 1);
                    if ts >= zones[tt] {
                        tt += 1;
                        ts = 0;
                    }
                    img[pos] = tt as u8;
                    img[pos + 1] = ts as u8;
                    img[pos + 2..pos + 2 + chunk].copy_from_slice(&payload);
                    nt = tt;
                    ns = ts;
                } else {
                    img[pos] = 0;
                    img[pos + 1] = (chunk + 1) as u8;
                    img[pos + 2..pos + 2 + chunk].copy_from_slice(&payload);
                    ns += 1;
                    if ns >= zones[nt] {
                        nt += 1;
                        ns = 0;
                    }
                }
            }
        }
        img
    }

    #[test]
    fn c64_boot_skips_doc_first_disk_on_first_walk() {
        let doc_disk = make_d64(&[("(INFO)GAME", 0x0801, 512), ("GAME", 0x0801, 2048)]);
        let (pins, inputs) = c64_boot("game.d64", &doc_disk, false).expect("skip doc first");
        assert!(pins.contains(&("vice_autostart".to_string(), "disabled".to_string())));
        let typed_keys: String = inputs.iter().map(|p| p.buttons.as_str()).collect::<Vec<_>>().join(",");
        assert!(typed_keys.contains("k:g,k:a,k:m,k:e"), "got {typed_keys}");
        assert!(typed_keys.ends_with("k:r,k:u,k:n,k:return"), "got {typed_keys}");

        let normal_disk = make_d64(&[("GAME", 0x0801, 2048), ("DATA", 0x0801, 4096)]);
        assert!(c64_boot("game.d64", &normal_disk, false).is_none());
    }

    #[test]
    fn c64_boot_skips_pic_first_and_uses_question_wildcards() {
        let render = |inputs: &[Press]| -> String {
            let mut out = String::new();
            let mut i = 0;
            while i < inputs.len() {
                if inputs[i].buttons == "k:shift" && i + 1 < inputs.len() {
                    out.push(match inputs[i + 1].buttons.as_str() {
                        "k:2" => '"',
                        "k:slash" => '?',
                        _ => '#',
                    });
                    i += 2;
                    continue;
                }
                let b = &inputs[i].buttons;
                out.push(match b.as_str() {
                    "k:space" => ' ',
                    "k:comma" => ',',
                    "k:return" => '\n',
                    "k:rightbracket" => '*',
                    _ => b.strip_prefix("k:").and_then(|s| s.chars().next()).unwrap_or('#'),
                });
                i += 1;
            }
            out
        };

        let plus_disk = make_d64(&[("HERO PIC./3532", 0x0801, 4000), ("HERO+6   /3532", 0x0801, 20000)]);
        let (pins, inputs) = c64_boot("hero.d64", &plus_disk, false).expect("skip pic first");
        assert_eq!(pins, vec![("vice_autostart".to_string(), "disabled".to_string())]);
        assert_eq!(render(&inputs), "load\"hero?6   ?3532\",8,1\nrun\n");

        let quote_disk = make_d64(&[("SKATE' PIC/3532", 0x0801, 3000), ("SKATE' ++ /3532", 0x0801, 20000)]);
        let (pins, inputs) = c64_boot("skate.d64", &quote_disk, false).expect("skip pic with quotes");
        assert_eq!(pins, vec![("vice_autostart".to_string(), "disabled".to_string())]);
        assert_eq!(render(&inputs), "load\"skate? ?? ?3532\",8,1\nrun\n");

        let dot_p = make_d64(&[("GAME P.", 0x0801, 3000), ("GAME", 0x0801, 15000)]);
        let (_, inputs) = c64_boot("game.d64", &dot_p, false).expect("skip trailing P.");
        assert_eq!(render(&inputs), "load\"game\",8,1\nrun\n");

        let star_disk = make_d64(&[("HERO P./3532", 0x0801, 4000), ("HERO2 +4/3532", 0x0801, 15000)]);
        let (_, inputs) = c64_boot("hero2.d64", &star_disk, false).expect("prefix wildcard");
        assert_eq!(render(&inputs), "load\"hero2 *\",8,1\nrun\n");

        let non_basic_pic = make_d64(&[("PIC", 0x6000, 10000), ("GAME", 0x0801, 30000)]);
        assert!(c64_boot("game.d64", &non_basic_pic, false).is_none());

        let intro_disk = make_d64(&[("GAME INTRO /CTX", 0x0801, 8000), ("GAME ++ /CONTEX", 0x0801, 32000)]);
        let (pins, inputs) = c64_boot("game.d64", &intro_disk, false).expect("skip intro first");
        assert_eq!(pins, vec![("vice_autostart".to_string(), "disabled".to_string())]);
        assert_eq!(render(&inputs), "load\"game ?? ?contex\",8,1\nrun\n");

        let pct_disk = make_d64(&[("HERO.2 % [GRP]", 0x0801, 6000), ("HERO.2+M [GRP]", 0x0801, 36000)]);
        let (pins, inputs) = c64_boot("hero.d64", &pct_disk, false).expect("skip percent intro");
        assert_eq!(pins, vec![("vice_autostart".to_string(), "disabled".to_string())]);
        assert_eq!(render(&inputs), "load\"hero?2?m ?grp?\",8,1\nrun\n");

        let iffl_disk = make_d64(&[("HERO+4FX /GRP", 0x0801, 19500), ("---HERO IFFL---", 0x601F, 60000)]);
        let (pins, inputs) = c64_boot("hero.d64", &iffl_disk, false).expect("iffl enables tde");
        assert_eq!(pins, vec![("vice_drive_true_emulation".to_string(), "enabled".to_string())]);
        assert!(inputs.is_empty());

        let iffl_name = make_d64(&[("GAME", 0x0801, 20000)]);
        let (pins, inputs) = c64_boot("game_iffl.d64", &iffl_name, false).expect("iffl filename enables tde");
        assert_eq!(pins, vec![("vice_drive_true_emulation".to_string(), "enabled".to_string())]);
        assert!(inputs.is_empty());

        let dot_p_mid = make_d64(&[("HERO D.P.", 0x0801, 14000), ("HERO D.", 0x0801, 40000)]);
        let (pins, inputs) = c64_boot("hero.d64", &dot_p_mid, false).expect("skip .P.");
        assert_eq!(pins, vec![("vice_autostart".to_string(), "disabled".to_string())]);
        assert_eq!(render(&inputs), "load\"hero d?\",8,1\nrun\n");

        let title_disk = make_d64(&[("HERO TITLE[GRP]", 0x0801, 26000), ("HERO GAME [GRP]", 0x0801, 33000)]);
        let (pins, inputs) = c64_boot("hero.d64", &title_disk, false).expect("skip TITLE first");
        assert_eq!(pins, vec![("vice_autostart".to_string(), "disabled".to_string())]);
        assert_eq!(render(&inputs), "load\"hero game *\",8,1\nrun\n");

        let hash_iffl = make_d64(&[("HERO #/GRP", 0x0801, 7000), ("HERO+2FIX /GRP", 0x0801, 24000), ("--HERO IFFL--", 0x4327, 22000)]);
        let (pins, inputs) = c64_boot("hero.d64", &hash_iffl, false).expect("skip hash intro + iffl tde");
        assert_eq!(
            pins,
            vec![("vice_autostart".to_string(), "disabled".to_string()), ("vice_drive_true_emulation".to_string(), "enabled".to_string())]
        );
        assert_eq!(render(&inputs), "load\"hero?2fix ?grp\",8,1\nrun\n");

        let big_intro = make_d64(&[("(INTRO)HERO", 0x0801, 20000), ("HERO+TR", 0x0801, 8000)]);
        let (pins, inputs) = c64_boot("hero.d64", &big_intro, false).expect("skip big intro to smaller loader");
        assert_eq!(pins, vec![("vice_autostart".to_string(), "disabled".to_string())]);
        assert_eq!(render(&inputs), "load\"hero*\",8,1\nrun\n");

        let copy_only = make_d64(&[("HERO P.", 0x0801, 1000), ("TITLE", 0x0801, 4000), ("FAST COPY", 0x0801, 8000)]);
        assert!(c64_boot("hero.d64", &copy_only, false).is_none());

        let mut tiny_loader = make_d64(&[("GAME LOADER", 0x0801, 203), ("G2", 0x0801, 19000)]);
        let first_sec = 256; // track 1 sector 0
        tiny_loader[first_sec + 4 + 4] = 0x97; // POKE token
        assert!(c64_boot("game.d64", &tiny_loader, true).is_none());

        let mut t64 = b"C64S tape image file".to_vec();
        t64.resize(32, 0);
        t64.extend([0, 1, 2, 0, 2, 0, 0, 0]);
        t64.resize(64, 0);
        let mut off = 64 + 64;
        for (nm, sz) in [("HERO PIC. /GRP", 8000u16), ("HERO /GRP", 15000u16)] {
            t64.extend([1, 0x82]);
            t64.extend(0x0801u16.to_le_bytes());
            t64.extend((0x0801u16 + sz).to_le_bytes());
            t64.extend([0, 0]);
            t64.extend((off as u32).to_le_bytes());
            t64.extend([0; 4]);
            let mut nb = nm.as_bytes().to_vec();
            nb.resize(16, b' ');
            t64.extend(nb);
            off += sz as usize;
        }
        assert!(t64_boot(&t64).is_some());
    }

    #[test]
    fn c64_boot_skips_bad_chain_track18_art_and_untypeable_biggest() {
        let render = |inputs: &[Press]| -> String {
            let mut out = String::new();
            let mut i = 0;
            while i < inputs.len() {
                if inputs[i].buttons == "k:shift" && i + 1 < inputs.len() {
                    out.push(match inputs[i + 1].buttons.as_str() {
                        "k:2" => '"',
                        "k:slash" => '?',
                        _ => '#',
                    });
                    i += 2;
                    continue;
                }
                let b = &inputs[i].buttons;
                out.push(match b.as_str() {
                    "k:space" => ' ',
                    "k:comma" => ',',
                    "k:return" => '\n',
                    "k:rightbracket" => '*',
                    _ => b.strip_prefix("k:").and_then(|s| s.chars().next()).unwrap_or('#'),
                });
                i += 1;
            }
            out
        };
        let bam_off = 357 * 256;
        let dir_off = 358 * 256;

        // Unreadable first PRG at track/sector (0, 0) before a valid BASIC PRG.
        let mut bad_chain = make_d64(&[("BAD", 0x0801, 200), ("KNIGHTLOAD", 0x0801, 2000)]);
        bad_chain[dir_off + 3] = 0;
        bad_chain[dir_off + 4] = 0;
        assert!(c64_boot("knight.d64", &bad_chain, false).is_none());
        let (pins, inputs) = c64_boot("knight.d64", &bad_chain, true).expect("skip unreadable first prg");
        assert!(pins.contains(&("vice_autostart".to_string(), "disabled".to_string())));
        assert_eq!(render(&inputs), "load\"knightload\",8,1\nrun\n");

        // Track-18 BAM/directory-art separator PRG with bogus load address < $0400.
        let mut art = make_d64(&[("ART", 0x0042, 760), ("GAME", 0x0801, 2000)]);
        art[dir_off + 3] = 18;
        art[dir_off + 4] = 0;
        art[bam_off] = 0;
        art[bam_off + 1] = 200;
        art[bam_off + 2] = 0x42;
        art[bam_off + 3] = 0x00;
        let (_, inputs) = c64_boot("gh.d64", &art, true).expect("skip track-18 art");
        assert_eq!(render(&inputs), "load\"game\",8,1\nrun\n");

        // Largest BASIC PRG is untypeable; fall back to next typeable BASIC PRG.
        let untypeable = make_d64(&[("ART", 0x12C2, 760), ("LOGAN PART1/F4CG", 0x0801, 7932), ("```byteriders```", 0x0801, 26917)]);
        let (_, inputs) = c64_boot("logan.d64", &untypeable, true).expect("fallback to typeable prg");
        assert_eq!(render(&inputs), "load\"logan part1*\",8,1\nrun\n");
    }
}

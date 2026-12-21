//! Starting a dump the core's own autostart would start wrong (walk.rs, Walk.boot).

use super::*;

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
    if first.1 < 0x0400 || first.1 + first.2 <= 0x10000 {
        return runs(data).filter(|_| again);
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
static BESIDE: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:DOCS?|DOX|NOTES?|INFO|READ|PICS?|PICTURE|INSTR\w*|INTRO|HI|SCORES?)\b"));

/// How to start a disk whose first program isn't one BASIC can run, where another is: the first
/// is data or a line of a decorated directory, and LOAD"*" then RUN leaves READY. None when every
/// program is like the first. By the directory alone a loader of one block looks the same (Gato's),
/// so this is for a disk that LOAD"*" got nowhere with, and not on the true 1541 it is otherwise
/// walked again with: what ails it isn't the drive.
fn runs(data: &[u8]) -> Option<Booted> {
    let files = d64_files(data);
    let ((_, at, size), head) = files.first()?;
    // Below $0400 it may take over as it loads, and one that loads over BASIC's start is run.
    let over = *at < 0x0801 && at + size > 0x0801;
    if *at < 0x0400 && *size > 0 || over || basic(*at, head) && *size > 254 {
        return None;
    }
    let games: Vec<usize> = (1..files.len()).filter(|&i| basic(files[i].0 .1, &files[i].1)).collect();
    let beside = |i: &&usize| !found(&BESIDE, &upper(&files[**i].0 .0));
    let game = *games.iter().filter(beside).max_by_key(|&&i| (files[i].0 .2, std::cmp::Reverse(i))).or(games.first())?;
    let name = &files[game].0 .0;
    let typed_name = if typeable(name) && name.len() < 16 {
        name.clone()
    } else {
        let prefix: String = name.chars().take_while(|c| typeable(&c.to_string())).collect();
        if prefix.trim().is_empty() || files[..game].iter().any(|f| f.0 .0.starts_with(&prefix)) {
            return None;
        }
        format!("{prefix}*")
    };
    let load = typed(BOOT, &format!("LOAD\"{typed_name}\",8,1\n"));
    let done = load.last()?.frame;
    // Typed while a slow drive loads, RUN waits in the keyboard's buffer.
    let run = typed(done + 60, "RUN\n");
    let pins = [("vice_autostart", "disabled"), ("vice_drive_true_emulation", "disabled")];
    Some((pins.map(|(k, v)| (k.into(), v.into())).to_vec(), load.into_iter().chain(run).collect()))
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
    let game = starts.iter().find(|s| 2 * s.1 >= biggest)?.0;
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
}

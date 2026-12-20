//! Telling a dump's game from what else is kept beside it, by the programs' names.

use super::stem;

/// Programs that are never the game while anything else is there: what its makers packed it with
/// (an unpacker, a copier, a sound driver or a tool to set one, a test), and what others left in it
/// (a trainer, a crack, a group's own intro).
const TOOLS: &str = "MPSCOPY PKUNZJR LOADPATS SETMAIN SETMUSE SOUNDRV MIDPAK DIGPAK COPYR GETKEY DEARJ FIX KEYMAKER THG
DTEST TESTVGA VGATEST SPEEDTST DETECT HMIDET JOYTEST SNDTEST MEMTEST DRIVERS NETSETUP SERSETUP IPXSETUP DM SETUPMSC CHEAT TRAINER
CRACK UNPACK UNCHUNK TRAIN KEYGEN FATE DISKCOPY MAKEDISK BOOTDISK WHAT";
const TOOL_ENDS: [&str; 10] = ["TRN", "TRAIN", "TRAINER", "CRK", "CRACK", "CHT", "CHEAT", "KEYGEN", "UNP", "TOOL"];
/// Folders of sound drivers, of a boot disk's files and of a later version's.
const TOOL_FOLDERS: [&str; 5] = ["SOUND", "MIDI", "UPGRADE", "MAKEBOOT", "UNIVBE"];
const TOOL_STARTS: [&str; 7] = ["CRACK", "DRV_", "UNPACK", "UNCHUNK", "SNDSET", "MAKEBOOT", "D-"];

/// Sierra's interpreters, by the name its games start: the batch files beside them run a game from
/// its floppies, or ask for it to be installed.
const SIERRA: [&str; 5] = ["SIERRA", "SCIV", "SCIDHUV", "SCIDUV", "SIERRAW"];

pub fn tool(path: &str) -> bool {
    let s = stem(path);
    if path.split('/').rev().skip(1).any(|f| TOOL_FOLDERS.contains(&f)) {
        return true;
    }
    let ends = |e: &&str| s.len() > e.len() && s.ends_with(*e);
    TOOLS.split_whitespace().any(|t| t == s) || TOOL_ENDS.iter().any(ends) || TOOL_STARTS.iter().any(|p| s.starts_with(p))
}

pub fn sierra<'a>(among: &[&'a String]) -> Option<&'a String> {
    SIERRA.iter().find_map(|w| among.iter().find(|p| p.ends_with(".EXE") && stem(p) == *w).copied())
}

/// The first of a game's numbered parts (KEEN1 to KEEN3), when those are all there is.
pub fn first_part<'a>(among: &[&'a String]) -> Option<&'a String> {
    let split = |p: &str| {
        let s = stem(p).to_string();
        let name = s.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
        let n: u32 = s[name.len()..].parse().ok()?;
        Some((name, n))
    };
    let mut parts: Vec<(String, u32, &String)> = Vec::new();
    for p in among {
        let (name, n) = split(p)?;
        parts.push((name, n, p));
    }
    let same = parts.len() > 1 && parts.iter().all(|(name, _, _)| name.len() >= 2 && *name == parts[0].0);
    parts.into_iter().filter(|_| same).min_by_key(|(_, n, _)| *n).map(|(_, _, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_what_is_kept_beside_a_game() {
        for t in ["SFTRN.COM", "GAME/MM5CRACK.COM", "DRV_SB.EXE", "CRACK.EXE", "D-SFMTRN.EXE", "TD3TOOL.EXE", "SOUND/MIDI/HOSPMIDI.BAT"] {
            assert!(tool(t), "{t}");
        }
        for g in ["TRAIN2.EXE", "TRN.EXE", "ROBOCOP3.EXE", "CHEETAH.EXE"] {
            assert!(!tool(g), "{g}");
        }
    }

    #[test]
    fn test_sierra_and_parts() {
        let names: Vec<String> = ["INSTALLA.BAT", "SCIV.EXE", "SQ5.BAT"].map(String::from).to_vec();
        assert_eq!(sierra(&names.iter().collect::<Vec<_>>()), Some(&names[1]));
        let keen: Vec<String> = ["KEEN3.EXE", "KEEN1.EXE", "KEEN2.EXE"].map(String::from).to_vec();
        assert_eq!(first_part(&keen.iter().collect::<Vec<_>>()), Some(&keen[1]));
        assert_eq!(first_part(&names.iter().collect::<Vec<_>>()), None);
        assert_eq!(first_part(&keen[..1].iter().collect::<Vec<_>>()), None);
    }
}

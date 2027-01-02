//! What systems are called elsewhere, and the ones left out.

use super::get;

/// Never captured (design, recorded decisions 4 and 9): systems whose games are encrypted
/// with the console's keys, and every current-generation machine. The ids are only labels for
/// this list and the test that keeps them out of the systems.
pub const EXCLUDED: [(&str, &str); 12] = [
    ("3ds", "encrypted with console keys"),
    ("wiiu", "encrypted with console keys"),
    ("wii", "encrypted; its emulator carries the console's common key"),
    ("ps3", "encrypted with console keys"),
    ("ps4", "encrypted with console keys"),
    ("vita", "encrypted with console keys"),
    ("x360", "encrypted with console keys"),
    ("xone", "encrypted with console keys"),
    ("switch", "encrypted with console keys"),
    ("switch2", "current generation"),
    ("ps5", "current generation"),
    ("xseries", "current generation"),
];

/// Liner Notes names one system otherwise: Picture Disc's id -> Liner Notes'. Masters (its
/// frames, verdicts and takedown log, publish.rs) and the folders publish writes use Liner
/// Notes' ids; the work folder, reports, recipes and each PNG's credit line keep Picture Disc's.
pub const LINER_NOTES: [(&str, &str); 23] = [
    ("zx", "zxspectrum"),
    ("a5200", "atari5200"),
    ("a7800", "atari7800"),
    ("gg", "gamegear"),
    ("ws", "wonderswan"),
    ("wsc", "wonderswancolor"),
    ("coleco", "colecovision"),
    ("sms", "mastersystem"),
    ("a2600", "atari2600"),
    ("md", "megadrive"),
    ("32x", "sega32x"),
    ("pcecd", "pcenginecd"),
    ("sgx", "supergrafx"),
    ("vb", "virtualboy"),
    ("videopac", "odyssey2"),
    ("intv", "intellivision"),
    ("msx2p", "msx2+"),
    ("msxtr", "msxturbor"),
    ("sv", "supervision"),
    ("bsx", "satellaview"),
    ("cdtv", "amigacdtv"),
    ("dc", "dreamcast"),
    ("gc", "gamecube"),
];

/// The id Liner Notes and masters give one of these systems.
pub fn liner_notes_id(system: &str) -> &str {
    LINER_NOTES.iter().find(|(ours, _)| *ours == system).map_or(system, |(_, theirs)| theirs)
}

/// Machines Picture Disc captures by themselves that Liner Notes keeps under another (their
/// library folders join it there): Picture Disc's id -> the system's.
pub const FOLDED: [(&str, &str); 17] = [
    ("msx2", "msx"),
    ("msx2p", "msx"),
    ("msxtr", "msx"),
    ("aleck64", "arcade"),
    ("atomiswave", "arcade"),
    ("model2", "arcade"),
    ("model3", "arcade"),
    ("naomi", "arcade"),
    ("naomi2", "arcade"),
    ("systemsp", "arcade"),
    ("triforce", "arcade"),
    ("n64dd", "n64"),
    ("bsx", "snes"),
    ("sufami", "snes"),
    ("sgx", "pcengine"),
    ("pcecd", "pcengine"),
    ("cdtv", "amiga"),
];

/// Systems Liner Notes doesn't take for a game system, so nothing of theirs goes into masters.
pub const UNPRESSED: [&str; 1] = ["scummvm"];

/// The system masters files this one's frames, verdicts and takedowns under.
pub fn masters_id(system: &str) -> &str {
    FOLDED.iter().find(|(ours, _)| *ours == system).map_or_else(|| liner_notes_id(system), |(_, theirs)| theirs)
}

/// The system Picture Disc captures that Liner Notes' id names, or None.
pub fn from_liner_notes(system: &str) -> Option<&'static str> {
    if let Some((ours, _)) = LINER_NOTES.iter().find(|(_, theirs)| *theirs == system) {
        return get(ours).map(|s| s.id);
    }
    if LINER_NOTES.iter().any(|(ours, _)| *ours == system) {
        return None;
    }
    get(system).map(|s| s.id)
}

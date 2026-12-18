//! The systems Picture Disc captures, the core each one runs, and the ones it never will.
//!
//! As picturedisc/systems.py: a system id is short and neutral, each system names its
//! libretro core by its file stem, the extensions its dumps use and the core options
//! pinned so the frames match libretro-thumbnails' (docs/design.md section 4). The notes
//! on why each setting is what it is live there.

use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct System {
    pub id: &'static str,
    pub name: &'static str,
    pub core: &'static str,
    pub extensions: &'static [&'static str],
    pub options: &'static [(&'static str, &'static str)],
    pub greys: bool,
    pub lists: &'static [&'static str],
    pub seconds: f64,
    pub pads: &'static [u32],
    pub wiring: &'static [(&'static str, &'static [&'static str])],
    pub plain_name: bool,
    pub font: &'static str,
    pub tapes: bool,
    pub inner: Option<(usize, usize)>,
    pub cells: usize,
    pub waits: bool,
    pub boot_state: bool,
    pub content: Option<&'static str>,
    pub halve: u32,
    pub titles_left: bool,
    pub revive: f64,
    pub reload: bool,
    pub settle: f64,
    pub pokes: &'static [(&'static str, &'static str)],
    pub goes_on: &'static [(&'static str, &'static str)],
    pub poke_presses: bool,
    pub poke_longer: bool,
    pub clock: &'static str,
    pub programs_dat: &'static str,
    pub joystick: u32,
    pub clicks: &'static [(i32, i32)],
    pub files: &'static [(&'static str, &'static str)],
    pub border: u32,
    pub twice: bool,
    pub alternates: &'static [&'static str],
}

const BASE: System = System {
    id: "",
    name: "",
    core: "",
    extensions: &[],
    options: &[],
    greys: false,
    lists: &[],
    seconds: 40.0,
    pads: &[0],
    wiring: &[],
    plain_name: false,
    font: "glyphs",
    tapes: false,
    inner: None,
    cells: 0,
    waits: false,
    boot_state: true,
    content: None,
    halve: 0,
    titles_left: false,
    revive: 0.0,
    reload: false,
    settle: 0.0,
    pokes: &[("right", "left")],
    goes_on: &[],
    poke_presses: false,
    poke_longer: false,
    clock: "",
    programs_dat: "",
    joystick: 0,
    clicks: &[],
    files: &[],
    border: 0,
    twice: false,
    alternates: &[],
};

const GAMBATTE: &[(&str, &str)] =
    &[("gambatte_gb_colorization", "disabled"), ("gambatte_gb_hwmode", "Auto"), ("gambatte_gb_bootloader", "disabled")];

/// VICE leaves some things to chance on every boot; a vicerc in the core's folder turns
/// them off (systems.py's VICE_RANDOM). x64sc reads its section, x64 the other.
pub const VICERC: &str = "[C64SC]\nRAMInitRandomChance=0\nRAMInitStartRandom=0\nRAMInitRepeatRandom=0\nAutostartDelayRandom=0\nDrive8WobbleFrequency=0\nDrive8WobbleAmplitude=0\n\n[C64]\nRAMInitRandomChance=0\nRAMInitStartRandom=0\nRAMInitRepeatRandom=0\nAutostartDelayRandom=0\nDrive8WobbleFrequency=0\nDrive8WobbleAmplitude=0\n";

const ALL: [System; 6] = [
    System {
        id: "gb",
        name: "Game Boy",
        core: "gambatte",
        extensions: &[".gb"],
        options: GAMBATTE,
        greys: true,
        seconds: 75.0,
        lists: &["Nintendo - Game Boy", "Nintendo - Game Boy Color"],
        ..BASE
    },
    System {
        id: "gbc",
        name: "Game Boy Color",
        core: "gambatte",
        extensions: &[".gbc"],
        options: GAMBATTE,
        seconds: 75.0,
        lists: &["Nintendo - Game Boy Color", "Nintendo - Game Boy"],
        ..BASE
    },
    System {
        id: "nes",
        name: "NES",
        core: "fceumm",
        extensions: &[".nes"],
        options: &[("fceumm_overscan_v_top", "0"), ("fceumm_overscan_v_bottom", "0"), ("fceumm_palette", "default")],
        lists: &["Nintendo - Nintendo Entertainment System"],
        ..BASE
    },
    System {
        id: "c64",
        name: "Commodore 64",
        core: "vice_x64sc",
        extensions: &[".prg", ".p00", ".t64", ".tap", ".d64", ".crt"],
        options: &[
            ("vice_c64_model", "C64 PAL auto"),
            ("vice_autostart", "enabled"),
            ("vice_drive_true_emulation", "disabled"),
            ("vice_crop", "disabled"),
            ("vice_read_vicerc", "enabled"),
            ("vice_gfx_colors", "24bit"),
        ],
        lists: &["Commodore - 64"],
        alternates: &["vice_x64"],
        border: 32,
        clock: "1990-01-01",
        twice: true,
        seconds: 120.0,
        files: &[("vicerc", VICERC)],
        ..BASE
    },
    System {
        id: "zx",
        name: "ZX Spectrum",
        core: "fuse",
        extensions: &[".tap", ".tzx", ".z80", ".sna", ".szx"],
        options: &[
            ("fuse_machine", "Spectrum 48K"),
            ("fuse_auto_machine", "enabled"),
            ("fuse_auto_load", "enabled"),
            ("fuse_fast_load", "enabled"),
            ("fuse_size_border", "full"),
            ("fuse_palette", "Fuse Standard"),
        ],
        lists: &["Sinclair - ZX Spectrum"],
        seconds: 120.0,
        pads: &[1],
        wiring: &[("right", &["k:p", "k:d"]), ("left", &["k:o", "k:a"]), ("up", &["k:q", "k:w"]), ("down", &["k:a", "k:s"])],
        pokes: &[("right", "left"), ("up", "down"), ("k:8", "k:5"), ("k:7", "k:6"), ("k:2", "k:1")],
        poke_presses: true,
        poke_longer: true,
        plain_name: true,
        font: "rom",
        tapes: true,
        inner: Some((256, 192)),
        waits: true,
        cells: 8,
        boot_state: false,
        ..BASE
    },
    System {
        id: "dos",
        name: "DOS",
        core: "dosbox_pure",
        extensions: &[".dosz"],
        options: &[
            ("dosbox_pure_cycles", "26800"),
            ("dosbox_pure_cpu_core", "normal"),
            ("dosbox_pure_cpu_type", "auto"),
            ("dosbox_pure_machine", "svga"),
            ("dosbox_pure_memory_size", "16"),
            ("dosbox_pure_auto_mapping", "false"),
            ("dosbox_pure_on_screen_keyboard", "false"),
            ("dosbox_pure_menu_time", "99"),
            ("dosbox_pure_conf", "false"),
            ("dosbox_pure_savestate", "on"),
            ("dosbox_pure_force60fps", "false"),
            ("dosbox_pure_perfstats", "none"),
        ],
        seconds: 90.0,
        plain_name: true,
        content: Some("game.dosz"),
        font: "dos",
        waits: true,
        halve: 640,
        pokes: &[("right", "left"), ("up", "down")],
        goes_on: &[("up", "down")],
        poke_presses: true,
        titles_left: true,
        boot_state: false,
        revive: 30.0,
        reload: true,
        settle: 2.5,
        clock: "1990-01-01",
        programs_dat: "DOS",
        joystick: (4 + 1) << 8 | 1,
        clicks: &[(-48, 64), (48, 64)],
        ..BASE
    },
];

/// Every system, by id, in systems.py's order.
pub fn systems() -> &'static [System] {
    &ALL
}

/// The system with this id.
pub fn get(id: &str) -> Option<&'static System> {
    ALL.iter().find(|s| s.id == id)
}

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

/// The ids Liner Notes and masters give the systems whose id differs from Picture Disc's.
pub const LINER_NOTES: [(&str, &str); 1] = [("zx", "zxspectrum")];

/// The id Liner Notes and masters give one of these systems.
pub fn liner_notes_id(system: &str) -> &str {
    LINER_NOTES.iter().find(|(ours, _)| *ours == system).map_or(system, |(_, theirs)| theirs)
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

impl System {
    /// Its pinned options as a map.
    pub fn options_map(&self) -> BTreeMap<String, String> {
        self.options.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// Its wiring as a map.
    pub fn wiring_map(&self) -> BTreeMap<String, Vec<String>> {
        self.wiring.iter().map(|(b, keys)| (b.to_string(), keys.iter().map(|k| k.to_string()).collect())).collect()
    }
}

/// The core a dump of this system runs: `core` when the system runs it as an alternate,
/// else its own.
pub fn core_for(system: &System, core: Option<&str>) -> &'static str {
    match core {
        Some(c) => system.alternates.iter().find(|a| **a == c).copied().unwrap_or(system.core),
        None => system.core,
    }
}

/// Two machines call their tapes .tap: the C64's hold pulses under this header.
const C64_TAPE: [&[u8]; 2] = [b"C64-TAPE-RAW", b"C16-TAPE-RAW"];

/// The system a file name's extension belongs to, or None. A .tap is the C64's when its
/// bytes (`data`) start with a C64 tape's header, else the Spectrum's; without the
/// bytes, the C64's.
pub fn by_extension(name: &str, data: Option<&[u8]>) -> Option<&'static System> {
    let ext = name.rfind('.').map(|dot| name[dot..].to_lowercase())?;
    if ext == ".tap" {
        if let Some(d) = data {
            if !C64_TAPE.iter().any(|h| d.starts_with(h)) {
                return get("zx");
            }
        }
    }
    ALL.iter().find(|s| s.extensions.contains(&ext.as_str()))
}

/// Every extension a system captures.
pub fn extensions() -> Vec<&'static str> {
    let mut out: Vec<&str> = ALL.iter().flat_map(|s| s.extensions.iter().copied()).collect();
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookups() {
        assert_eq!(by_extension("x.GB", None).unwrap().id, "gb");
        assert_eq!(by_extension("x.tap", None).unwrap().id, "c64");
        assert_eq!(by_extension("x.tap", Some(b"\x13\x00")).unwrap().id, "zx");
        assert_eq!(by_extension("x.tap", Some(b"C64-TAPE-RAW\x01")).unwrap().id, "c64");
        assert!(by_extension("x", None).is_none());
        assert_eq!(core_for(get("c64").unwrap(), Some("vice_x64")), "vice_x64");
        assert_eq!(core_for(get("nes").unwrap(), Some("vice_x64")), "fceumm");
        assert_eq!(systems().iter().map(|s| s.id).collect::<Vec<_>>(), ["gb", "gbc", "nes", "c64", "zx", "dos"]);
    }
}

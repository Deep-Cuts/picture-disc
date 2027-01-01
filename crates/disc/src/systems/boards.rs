//! The arcade boards beside MAME's 2D sets: Sega's and Sammy's Dreamcast boards, the 3D
//! boards MAME draws, and the Triforce (docs/boards.md).

use super::system::{System, BASE};
use super::ARCADE;

/// The 3D boards MAME draws itself, one thread and no GPU: a shorter search than a 2D board's.
const MAME_3D: System = System { search_frames: 12_000, search_seconds: 3000.0, ..ARCADE };

/// Sega's and Sammy's Dreamcast boards, on flycast: a MAME set in a zip, loaded by its name,
/// its GD-ROM's CHD in a folder of that name beside it.
const FLYCAST_BOARD: System = System {
    core: "flycast",
    whole_zip: true,
    options: &[
        ("flycast_threaded_rendering", "disabled"),
        ("flycast_internal_resolution", "640x480"),
        ("flycast_auto_skip_frame", "disabled"),
    ],
    seconds: 90.0,
    menus: true,
    search: true,
    fullpath: true,
    hardware: true,
    start_button: "start",
    confirm_button: "a",
    alt_buttons: &["b"],
    coin: "select",
    no_select: true,
    aspect: true,
    // Only the CPU limit: 18 Wheeler and Virtua Striker 3 passed 3,090 s (2026-12-31).
    search_seconds: 6000.0,
    search_frames: 12_000,
    memory_mb: 6144,
    ..BASE
};

pub(super) const NAOMI: System = System {
    id: "naomi",
    name: "NAOMI",
    bios: &[("dc/naomi.zip", &["naomi.zip"])],
    optional_bios: &[
        ("dc/naomigd.zip", &["naomigd.zip"]),
        ("dc/f355bios.zip", &["f355bios.zip"]),
        ("dc/f355dlx.zip", &["f355dlx.zip"]),
        ("dc/hod2bios.zip", &["hod2bios.zip"]),
        ("dc/airlbios.zip", &["airlbios.zip"]),
    ],
    ..FLYCAST_BOARD
};

pub(super) const NAOMI2: System = System {
    id: "naomi2",
    name: "NAOMI 2",
    bios: &[("dc/naomi2.zip", &["naomi2.zip"])],
    optional_bios: &[("dc/naomi.zip", &["naomi.zip"]), ("dc/naomigd.zip", &["naomigd.zip"])],
    ..FLYCAST_BOARD
};

pub(super) const ATOMISWAVE: System =
    System { id: "atomiswave", name: "Atomiswave", bios: &[("dc/awbios.zip", &["awbios.zip"])], ..FLYCAST_BOARD };

pub(super) const SYSTEMSP: System =
    System { id: "systemsp", name: "System SP", bios: &[("dc/segasp.zip", &["segasp.zip"])], ..FLYCAST_BOARD };

pub(super) const MODEL2: System = System { id: "model2", name: "Model 2", ..MAME_3D };

pub(super) const MODEL3: System = System { id: "model3", name: "Model 3", core: "mame_boards", ..MAME_3D };

pub(super) const ALECK64: System = System { id: "aleck64", name: "Aleck 64", core: "mame_boards", ..MAME_3D };

pub(super) const TRIFORCE: System = System {
    id: "triforce",
    name: "Triforce",
    core: "dolphin",
    extensions: &[".rvz"],
    options: &[
        ("dolphin_renderer", "Hardware"),
        ("dolphin_osd_enabled", "disabled"),
        ("dolphin_main_cpu_thread", "disabled"),
        ("dolphin_dsp_hle", "enabled"),
    ],
    seconds: 90.0,
    menus: true,
    search: true,
    disc: true,
    fullpath: true,
    hardware: true,
    confirm_button: "a",
    alt_buttons: &["b"],
    coin: "select",
    no_select: true,
    aspect: true,
    // A cabinet checks itself and its link for minutes before the demo: Mario Kart's starts
    // near frame 6,600, F-Zero's after its calibration screen.
    search_seconds: 9000.0,
    search_frames: 14_000,
    memory_mb: 12_288,
    // SegaBoot by its path: rime also holds web pages saved under its name.
    bios: &[("User/Triforce/segaboot.gcm", &["Sega/Triforce/segaboot.gcm"])],
    bios_dirs: &["dolphin-emu/Sys"],
    clock: "2001-11-18",
    ..BASE
};

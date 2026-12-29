//! The systems Picture Disc captures, the core each one runs, and the ones it never will.
//!
//! A system id is short and neutral (`gb`, `nes`), never a trademark. Each system names its
//! libretro core by the core's file stem, the extensions its dumps use, and the core options
//! pinned so the frames match libretro-thumbnails' own pictures (docs/design.md section 4). The
//! first value a core lists for an option is its default; a pinned value overrides it, and both
//! end up in the recipe.

mod boards;
mod names;
mod system;

use std::collections::BTreeMap;

pub use names::*;
pub use system::*;
use system::{AMIGA_MASH, BASE, FDS_MASH, INTV_MASH};

const GAMBATTE: &[(&str, &str)] =
    &[("gambatte_gb_colorization", "disabled"), ("gambatte_gb_hwmode", "Auto"), ("gambatte_gb_bootloader", "disabled")];

/// VICE leaves some things to chance on every boot: random bits in the RAM it powers on with, a
/// random delay before it autostarts, and the 1541's speed wobbling at random. The same dump
/// then ran differently from run to run, and on a true 1541 HesGames' loads hung in 2 captures
/// of 4 (2026-12-15), so these are turned off. A vicerc in the core's folder sets them; there
/// are no core options for them. x64sc reads its section, x64 (the fast C64, an alternate core)
/// the other.
pub const VICERC: &str = "[C64SC]\nRAMInitRandomChance=0\nRAMInitStartRandom=0\nRAMInitRepeatRandom=0\nAutostartDelayRandom=0\nDrive8WobbleFrequency=0\nDrive8WobbleAmplitude=0\n\n[C64]\nRAMInitRandomChance=0\nRAMInitStartRandom=0\nRAMInitRepeatRandom=0\nAutostartDelayRandom=0\nDrive8WobbleFrequency=0\nDrive8WobbleAmplitude=0\n";

/// MSX games read either Joystick 1 or the keyboard (cursor keys + Space/Return/F1/1/GRAPH),
/// while blueMSX's RetroPad Start is unused on MSX and Select toggles its on-screen keyboard.
const MSX_WIRING: &[(&str, &[&str])] = &[
    ("right", &["k:right"]),
    ("left", &["k:left"]),
    ("up", &["k:up"]),
    ("down", &["k:down"]),
    ("start", &["k:space", "k:return"]),
    ("a", &["k:space"]),
    ("b", &["k:alt"]),
    ("x", &["k:return"]),
    ("y", &["k:f1"]),
    ("l", &["k:1"]),
    ("r", &["k:0"]),
];

const ARCADE: System = System {
    id: "arcade",
    name: "Arcade",
    core: "mame",
    // Sets rebuilt for the pinned MAME by `picture-disc arcade sets` (docs/arcade.md). No
    // extension of its own: a .zip is a set only when the system is named.
    whole_zip: true,
    options: &[
        ("mame_thread_mode", "disabled"),
        ("mame_buttons_profiles", "disabled"),
        ("mame_rotation_mode", "none"),
        ("mame_boot_to_osd", "disabled"),
        ("mame_boot_to_bios", "disabled"),
        ("mame_read_config", "disabled"),
        ("mame_write_config", "disabled"),
        ("mame_mame_paths_enable", "disabled"),
        ("mame_auto_save", "disabled"),
        ("mame_softlists_enable", "disabled"),
        ("mame_alternate_renderer", "disabled"),
        ("mame_cheats_enable", "disabled"),
    ],
    lists: &[],
    // A board tests its RAM and ROMs before the attract loop shows the title.
    seconds: 90.0,
    menus: true,
    search: true,
    // MAME maps RetroPad Select to the coin, B to button 1 and A to button 2.
    start_button: "start",
    confirm_button: "b",
    alt_buttons: &["a"],
    coin: "select",
    no_select: true,
    aspect: true,
    fullpath: true,
    // retro_serialize refuses until the machine has started.
    boot_state: false,
    // Only the CPU limit: a late 2D or early 3D board takes over 600 s of it on the desktop.
    replayed: true,
    search_seconds: 1800.0,
    // A coin and Start reach play without much searching; a board that needs more is a hand's.
    search_frames: 60_000,
    // docs/arcade.md: some boards pass 8 GB.
    memory_mb: 32768,
    ..BASE
};

static ALL: [System; 69] = [
    System {
        // Each Game Boy looks in the other's list too: a cart made for both is listed once, and
        // a library may file it under either (rime's gbc folder holds Pokemon Yellow, a Game Boy
        // cart with colours that No-Intro lists under Game Boy, as a .gbc, 2026-12-17). 75 s,
        // not 40: an intro Start skips may run past 40 s before the title shows by itself
        // (Pokemon Crystal's at 55 s, Link's Awakening's at 55), and the probe takes the title
        // the boot reaches, not the intro screen Start was held on (docs/gb.md, 2026-12-17).
        id: "gb",
        name: "Game Boy",
        core: "gambatte",
        extensions: &[".gb"],
        options: GAMBATTE,
        alternates: &["mgba", "sameboy"],
        greys: true,
        seconds: 75.0,
        lists: &["Nintendo - Game Boy", "Nintendo - Game Boy Color"],
        menus: true,
        title_first: true,
        search: true,
        ..BASE
    },
    System {
        id: "gbc",
        name: "Game Boy Color",
        core: "gambatte",
        extensions: &[".gbc"],
        options: GAMBATTE,
        alternates: &["mgba", "sameboy"],
        seconds: 75.0,
        lists: &["Nintendo - Game Boy Color", "Nintendo - Game Boy"],
        menus: true,
        search: true,
        ..BASE
    },
    System {
        id: "nes",
        name: "NES",
        core: "fceumm",
        extensions: &[".nes"],
        options: &[("fceumm_overscan_v_top", "0"), ("fceumm_overscan_v_bottom", "0"), ("fceumm_palette", "default")],
        lists: &["Nintendo - Nintendo Entertainment System"],
        // FCEUmm's Zapper and Power Pad, sides A and B. The mat's twelve buttons are the keys
        // qwer, asdf and zxcv, a row each.
        plugs: &[("zapper", (1 << 8) | 2), ("mat-a", (1 << 8) | 3), ("mat-b", (2 << 8) | 3)],
        menus: true,
        title_first: true,
        search: true,
        ..BASE
    },
    System {
        id: "c64",
        name: "Commodore 64",
        core: "vice_x64sc",
        extensions: &[".prg", ".p00", ".t64", ".tap", ".d64", ".crt"],
        options: &[
            // Not pinned: ReSID's sampling. x64sc resamples the sound nobody hears, near a third
            // of its emulation's CPU, but "fast" changed three games' frames (Jetpac, Mr. Cool;
            // docs/c64.md, "Speed"). x64 samples fast by default.
            ("vice_c64_model", "C64 PAL auto"),
            ("vice_autostart", "enabled"),
            ("vice_drive_true_emulation", "disabled"),
            ("vice_crop", "disabled"),
            ("vice_read_vicerc", "enabled"),
            ("vice_gfx_colors", "24bit"),
        ],
        lists: &["Commodore - 64"],
        // vice_x64, VICE's fast C64, runs a dump only when named (--core vice_x64): it isn't
        // cycle exact, so some loads and screens time otherwise (docs/c64.md, "Speed").
        alternates: &["vice_x64"],
        // VICE's 384 by 272 picture has 32 pixels of border left and right of the screen.
        border: 32,
        // VICE seeds its random numbers from the host's clock as it starts, and delays every key
        // pressed by up to a frame drawn from them, which no vicerc setting turns off. Pinned, a
        // run after a key press repeats in another process (docs/c64.md).
        clock: "1990-01-01",
        // Its states don't hold those random numbers, so a take rendered from one may not be the
        // frame a run from power-on gives: each walk or script is run again to see, on a build
        // whose patches don't make its states whole (cores.toml's whole_states).
        twice: true,
        sides: true,
        // Port 1 and up and down reach play that port 2's right and left don't, and menus and
        // intros as well, so they wait until the title is settled.
        play_pokes: &[("up", "down"), ("2:right", "2:left"), ("2:up", "2:down")],
        explore: true,
        hands: &[["right", "left", "down", "up"], ["2:right", "2:left", "2:down", "2:up"]],
        // Two minutes: a walk waits out the load, then presses through intros and menus (the
        // hand-run walks of 59 games ran this long, 2026-12-15).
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
            // A 48K, as most of the tapes were made for; a TZX whose hardware block names a
            // 128K, and a 128K snapshot, get a 128K. Tapes load through the ROM's traps, in a
            // few frames; a turbo loader runs in time. The full border, as the machine showed
            // it.
            ("fuse_machine", "Spectrum 48K"),
            ("fuse_auto_machine", "enabled"),
            ("fuse_auto_load", "enabled"),
            ("fuse_fast_load", "enabled"),
            ("fuse_size_border", "full"),
            ("fuse_palette", "Fuse Standard"),
        ],
        lists: &["Sinclair - ZX Spectrum"],
        seconds: 120.0,
        // The pad is a Kempston joystick (Fuse's port 1), and its directions also hold the keys
        // keyboard games use for them (QAOP and WASD), so a poke reaches a game whatever it
        // reads. Not the cursor (port 0) or Sinclair joysticks: they are number keys, and a
        // menu's "skill level 1 to 9" answered a poke as play (Snake, 2026-12-15). Fuse picks a
        // 128K for a tape whose name says "(128K)": the name stays out of it.
        pads: &[1],
        wiring: &[("right", &["k:p", "k:d"]), ("left", &["k:o", "k:a"]), ("up", &["k:q", "k:w"]), ("down", &["k:a", "k:s"])],
        // A snake ignores Right and Left while it heads right: then Up and Down. Then the
        // number-key joysticks, each on its own, right then left: the cursor keys (8 and 5) and
        // the two Sinclair ports (7 and 6, 2 and 1). 666 reads only those (2026-12-16); a poke
        // on them counts only when holding differs from tapping (Session::poke).
        pokes: &[("right", "left"), ("up", "down"), ("k:8", "k:5"), ("k:7", "k:6"), ("k:2", "k:1")],
        // A poke a second back from a frame just after a walk's Enter keeps the Enter, or it
        // compares the menu with itself, or BASIC's prompt typing P with it typing O.
        poke_presses: true,
        // 3D Dungeon reads its keys only now and then: two of its views answered no pair held
        // for a second, so a still screen is poked again for two (2026-12-16).
        poke_longer: true,
        plain_name: true,
        font: "rom",
        tapes: true,
        // The measures and signatures read the screen inside the border: a third of the frame is
        // border, one colour, and moved a snake's few cells under the motion rule.
        inner: Some((256, 192)),
        waits: true,
        // Blank by the 8 by 8 attribute cells holding nothing: a menu of a few words on black is
        // 2% ink and was blank by pixels (A World of One-Way's, 2026-12-16).
        cells: 8,
        // Fuse's state before its first frame lacks the tape it is about to load, and one saved
        // while the traps load it lacks the rest: restored, they run another way.
        boot_state: false,
        explore: true,
        // The Kempston's with Q, A, O and P, the cursor keys, both Sinclair ports, then keys
        // one at a time, as BASIC reads them: a walk that finds no play is searched by each.
        hands: &[
            ["right", "left", "down", "up"],
            ["k:8", "k:5", "k:6", "k:7"],
            ["k:7", "k:6", "k:8", "k:9"],
            ["k:2", "k:1", "k:3", "k:4"],
            ["k:p", "k:o", "k:a", "k:q"],
            ["k:x", "k:z", "k:m", "k:k"],
            ["k:m", "k:n", "k:z", "k:a"],
            ["k:0", "k:1", "k:z", "k:m"],
            ["k:0", "k:9", "k:z", "k:a"],
            ["k:p", "k:q", "k:l", "k:a"],
            ["k:d", "k:s", "k:x", "k:e"],
            ["k:s", "k:a", "k:z", "k:w"],
            ["k:l", "k:k", "k:d", "k:e"],
        ],
        // Fuse carries the Sinclair and Timex ROMs inside the core but not the Pentagon's,
        // which it reads from fuse/ in the system dir. A Pentagon snapshot without them
        // draws its loading screen, then ignores keys or resets (about 45 of the library's
        // gaps, 2026-12-24). Optional: other machines don't need them.
        optional_bios: &[
            ("fuse/128p-0.rom", &["128p-0.rom"]),
            ("fuse/128p-1.rom", &["128p-1.rom"]),
            ("fuse/trdos.rom", &["trdos.rom"]),
            ("fuse/gluck.rom", &["gluck.rom"]),
        ],
        ..BASE
    },
    System {
        id: "dos",
        name: "DOS",
        core: "dosbox_pure",
        extensions: &[".dosz"],
        options: &[
            // A fixed speed, so the frames don't hang on how fast the machine running them is
            // (the core's "auto" measures it): a 486 at 66 MHz, quick enough for the 1990s'
            // games and slow enough for most of the 1980s'. A script pins another for a game
            // that wants it. The normal CPU core, not the recompiler, for the same reason.
            ("dosbox_pure_cycles", "26800"),
            ("dosbox_pure_cpu_core", "normal"),
            ("dosbox_pure_cpu_type", "auto"),
            ("dosbox_pure_machine", "svga"),
            ("dosbox_pure_memory_size", "16"),
            // The pad is the core's generic keyboard (arrows, Enter, Space), never a mapping the
            // core picks per game; no on-screen keyboard, no start menu once a game is started.
            ("dosbox_pure_auto_mapping", "false"),
            ("dosbox_pure_on_screen_keyboard", "false"),
            ("dosbox_pure_menu_time", "99"),
            ("dosbox_pure_conf", "false"),
            ("dosbox_pure_savestate", "on"),
            ("dosbox_pure_force60fps", "false"),
            ("dosbox_pure_perfstats", "none"),
            ("dosbox_pure_aspect_correction", "true"),
        ],
        seconds: 90.0,
        plain_name: true,
        // The game's files go in as one zip (dos.rs), and its hash is its files'
        // (dos::manifest).
        content: Some("game.dosz"),
        font: "dos",
        waits: true,
        // 640 by 400 text mode is 80 by 25 cells: read at half size, as 320 by 200 graphics are,
        // so the measures cost what they do elsewhere and the two compare.
        halve: 640,
        pokes: &[("right", "left"), ("up", "down")],
        // Up and down too, for a game played only on them (NGE Nibbles' snake), but they move a
        // menu's cursor as well (Mirror Magic's animated menu): they answer only when what they
        // changed goes on changing by itself (goes_on, 2026-12-16).
        goes_on: &[("up", "down")],
        poke_presses: true,
        // A DOS game's title follows setup questions and logos and comes before menus: every
        // screen a press left is looked at as a title, the pages of words turned down.
        titles_left: true,
        // The core saves and restores a state only while a program runs: none from power on, and
        // after a game quits to the prompt, a reset and the game started again.
        boot_state: false,
        revive: 30.0,
        reload: true,
        // A DOS game reads its next screen from disk and draws it slowly: Mistral Report's menu
        // showed its next page 1.5 s after Return, past probe::AFTER.
        settle: 2.5,
        // The machine's real-time clock reads the host's: pinned to the day PDCLOCK.COM sets
        // DOS's date to (dos::CLOCK), at midnight, as its tick count is.
        clock: "1990-01-01",
        // No dump list names a DOS game's files; DOS.dat names its main program (lists.rs).
        programs_dat: "DOS",
        // A game that needs a joystick gets DOSBox Pure's "Basic joystick 1" on port 1 (its
        // preset 4: the second pad's directions are the stick, b and y its buttons 1 and 2),
        // plugged in before DOS starts, as games look for one only once. Never otherwise: a game
        // that finds a joystick may take it over the keyboard (docs/dos.md).
        joystick: (4 + 1) << 8 | 1,
        // A game played by the mouse answers a click: below the pointer and to its left, then to
        // its right (it starts mid-screen; about a pixel a unit at 320 by 200). Block Drop's
        // falling blocks land there, and its panel is to the right (2026-12-16).
        clicks: &[(-48, 64), (48, 64)],
        // A walk that found no play is searched past (pick/pc.rs).
        explore: true,
        aspect: true,
        search_seconds: crate::run::DOS_SEARCH_SECONDS,
        ..BASE
    },
    System {
        id: "a7800",
        name: "Atari 7800",
        core: "prosystem",
        extensions: &[".a78"],
        options: &[],
        lists: &["Atari - 7800"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "b",
        confirm_button: "b",
        ..BASE
    },
    System {
        id: "ngpc",
        name: "Neo Geo Pocket Color",
        core: "mednafen_ngp",
        extensions: &[".ngc"],
        options: &[("ngp_language", "english")],
        lists: &["SNK - Neo Geo Pocket Color", "SNK - Neo Geo Pocket"],
        menus: true,
        title_first: true,
        search: true,
        // mednafen_ngp maps RetroPad B to NGPC A (confirm/start), A to NGPC B (cancel), and
        // Start to Option.
        start_button: "b",
        confirm_button: "b",
        alt_buttons: &["start"],
        no_select: true,
        search_seconds: 300.0,
        ..BASE
    },
    System {
        id: "ngp",
        name: "Neo Geo Pocket",
        core: "mednafen_ngp",
        extensions: &[".ngp"],
        options: &[("ngp_language", "english")],
        lists: &["SNK - Neo Geo Pocket", "SNK - Neo Geo Pocket Color"],
        menus: true,
        title_first: true,
        search: true,
        // mednafen_ngp maps RetroPad B to NGP A (confirm/start), A to NGP B (cancel), and
        // Start to Option.
        start_button: "b",
        confirm_button: "b",
        alt_buttons: &["start"],
        no_select: true,
        search_seconds: 300.0,
        ..BASE
    },
    System {
        id: "pcengine",
        name: "PC Engine",
        core: "mednafen_pce_fast",
        extensions: &[".pce"],
        options: &[("pce_fast_palette", "RGB"), ("pce_fast_frameskip", "disabled")],
        lists: &["NEC - PC Engine - TurboGrafx 16", "NEC - PC Engine SuperGrafx"],
        menus: true,
        title_first: true,
        search: true,
        ..BASE
    },
    System {
        id: "ws",
        name: "WonderSwan",
        core: "mednafen_wswan",
        extensions: &[".ws"],
        options: &[
            ("wswan_language", "english"),
            ("wswan_rotate_display", "landscape"),
            ("wswan_mono_palette", "default"),
            ("wswan_gfx_colors", "16bit"),
            ("wswan_frameskip", "disabled"),
        ],
        lists: &["Bandai - WonderSwan", "Bandai - WonderSwan Color"],
        menus: true,
        title_first: true,
        search: true,
        // mednafen_wswan binds Select to screen rotation and D-pad remapping; portrait games
        // frequently navigate menus with the Y-pad buttons mapped to L/R.
        alt_buttons: &["l", "r"],
        no_select: true,
        ..BASE
    },
    System {
        id: "wsc",
        name: "WonderSwan Color",
        core: "mednafen_wswan",
        extensions: &[".wsc"],
        options: &[
            ("wswan_language", "english"),
            ("wswan_rotate_display", "landscape"),
            ("wswan_gfx_colors", "16bit"),
            ("wswan_frameskip", "disabled"),
        ],
        lists: &["Bandai - WonderSwan Color", "Bandai - WonderSwan"],
        menus: true,
        title_first: true,
        search: true,
        alt_buttons: &["l", "r"],
        no_select: true,
        ..BASE
    },
    System {
        id: "lynx",
        name: "Atari Lynx",
        core: "handy",
        extensions: &[".lnx", ".lyx", ".o"],
        options: &[("handy_rot", "None")],
        lists: &["Atari - Lynx"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "a",
        // Option 1 and Option 2 are mapped to L and R in handy; many games require Option 1 to
        // skip intros, leave setup grids, or start play.
        alt_buttons: &["l", "r"],
        fullpath: true,
        no_select: true,
        ..BASE
    },
    System {
        id: "a5200",
        name: "Atari 5200",
        core: "a5200",
        extensions: &[".a52"],
        options: &[("a5200_bios", "internal")],
        lists: &["Atari - 5200"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        // Select pauses; R2 is NumPad 1, R is NumPad 0, X is '#', and Y is '*'.
        alt_buttons: &["r2", "r", "x", "y"],
        no_select: true,
        memory_mb: 1536,
        ..BASE
    },
    System {
        id: "jaguar",
        name: "Atari Jaguar",
        core: "virtualjaguar",
        extensions: &[".j64", ".jag", ".abs", ".cof", ".rom"],
        options: &[("virtualjaguar_bios", "disabled")],
        lists: &["Atari - Jaguar"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "b",
        confirm_button: "b",
        // Select pauses; A is btn_a, Y is btn_c, and Start is Option.
        alt_buttons: &["a", "y", "start"],
        no_select: true,
        search_seconds: 1800.0,
        memory_mb: 2048,
        ..BASE
    },
    System {
        id: "gg",
        name: "Game Gear",
        core: "gearsystem",
        extensions: &[".gg"],
        options: &[],
        lists: &["Sega - Game Gear"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        // gearsystem maps RetroPad B to Button 1 (confirm), A to Button 2 (cancel), and Select to
        // a hard reset.
        confirm_button: "b",
        no_select: true,
        ..BASE
    },
    System {
        id: "psx",
        name: "PlayStation",
        core: "pcsx_rearmed",
        extensions: &[".cue", ".chd"],
        options: &[],
        lists: &["Sony - PlayStation"],
        seconds: 75.0,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        disc: true,
        fullpath: true,
        // pcsx_rearmed maps RetroPad B to Cross (confirm) and A to Circle.
        confirm_button: "b",
        accept_button: Some("a"),
        alt_buttons: &["a"],
        aspect: true,
        search_seconds: 1200.0,
        // NBA Basketball 2000 aborted on a failed allocation with 3 GB; it peaks at 3.2 GB.
        memory_mb: 4096,
        bios: &[("scph1001.bin", &["scph1001.bin", "SCPH1001.BIN", "scph5501.bin", "SCPH5501.BIN"])],
        ..BASE
    },
    System {
        id: "coleco",
        name: "ColecoVision",
        core: "gearcoleco",
        extensions: &[".col"],
        options: &[],
        lists: &["Coleco - ColecoVision"],
        menus: true,
        title_first: true,
        search: true,
        // gearcoleco maps Y to Keypad 1 (most games start on Keypad 1), B to Yellow/Left Fire,
        // A to Red/Right Fire, and Start/Select to Keypad */#.
        start_button: "y",
        confirm_button: "b",
        alt_buttons: &["a", "x", "start"],
        no_select: true,
        bios: &[("colecovision.rom", &["colecovision.rom", "coleco.rom"])],
        ..BASE
    },
    System {
        id: "sms",
        name: "Master System",
        core: "gearsystem",
        extensions: &[".sms"],
        options: &[],
        lists: &["Sega - Master System - Mark III"],
        menus: true,
        title_first: true,
        search: true,
        // Master System has no Start button on the controller; Button 1 (RetroPad B) starts play.
        start_button: "b",
        confirm_button: "b",
        no_select: true,
        ..BASE
    },
    System {
        id: "a2600",
        name: "Atari 2600",
        core: "stella2014",
        extensions: &[".a26", ".bin"],
        options: &[],
        lists: &["Atari - 2600"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        confirm_button: "b",
        alt_buttons: &["select"],
        ..BASE
    },
    System {
        id: "md",
        name: "Mega Drive",
        core: "blastem",
        extensions: &[".md", ".gen", ".smd"],
        options: &[],
        lists: &["Sega - Mega Drive - Genesis"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        confirm_button: "b",
        accept_button: Some("a"),
        alt_buttons: &["a", "y"],
        no_select: true,
        search_seconds: 1800.0,
        ..BASE
    },
    System {
        id: "32x",
        name: "32X",
        core: "jgenesis",
        extensions: &[".32x"],
        options: &[],
        lists: &["Sega - 32X"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        confirm_button: "b",
        accept_button: Some("a"),
        alt_buttons: &["a", "y"],
        no_select: true,
        // Two SH-2s beside the 68000: each frame costs several Mega Drive frames.
        search_seconds: 900.0,
        ..BASE
    },
    System {
        id: "snes",
        name: "Super Nintendo",
        core: "mednafen_supafaust",
        extensions: &[".sfc", ".smc"],
        // Disable CPU affinity pinning so parallel batch workers do not contend on cores 0 and 1.
        options: &[("supafaust_thread_affinity_emu", "0x0"), ("supafaust_thread_affinity_ppu", "0x0")],
        lists: &["Nintendo - Super Nintendo Entertainment System"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        confirm_button: "b",
        accept_button: Some("a"),
        alt_buttons: &["a"],
        search_seconds: 420.0,
        ..BASE
    },
    System {
        id: "gba",
        name: "Game Boy Advance",
        core: "mgba",
        extensions: &[".gba"],
        options: &[],
        lists: &["Nintendo - Game Boy Advance"],
        seconds: 60.0,
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        confirm_button: "a",
        alt_buttons: &["b"],
        search_seconds: 360.0,
        ..BASE
    },
    System {
        id: "n64",
        name: "Nintendo 64",
        core: "parallel_n64",
        extensions: &[".z64", ".n64", ".v64"],
        options: &[
            // Angrylion, the software RDP: no GL or Vulkan context, the same pixels on every
            // machine, drawn on the emulator thread (no workers to fall out of step).
            ("parallel-n64-gfxplugin", "angrylion"),
            ("parallel-n64-rspplugin", "auto"),
            ("parallel-n64-angrylion-multithread", "off"),
            ("parallel-n64-angrylion-overscan", "disabled"),
            ("parallel-n64-angrylion-vioverlay", "Filtered"),
            ("parallel-n64-cpucore", "dynamic_recompiler"),
            ("parallel-n64-pak1", "memory"),
        ],
        lists: &["Nintendo - Nintendo 64"],
        seconds: 60.0,
        menus: true,
        title_first: true,
        search: true,
        // parallel-n64 maps RetroPad B to the N64's A and Y to its B.
        start_button: "start",
        confirm_button: "b",
        alt_buttons: &["y"],
        aspect: true,
        // Only the CPU limit: a game takes about 620 s on the desktop, 2 to 3 times that on a place.
        search_seconds: 5400.0,
        // retro_serialize refuses while the core is still initializing, before its first frame:
        // samples before the first state can't be made again (Banjo-Kazooie, 2026-12-23).
        boot_state: false,
        // Angrylion's dither and gamma dither change from one frame to the next (docs/n64.md).
        dithered: true,
        // A state is 16.8 MB (the 8 MB of RDRAM and more), one a second of each line: 4 GB ran
        // out in a long search.
        memory_mb: 8192,
        ..BASE
    },
    System {
        id: "neogeo",
        name: "Neo Geo",
        core: "geolith",
        // Geolith reads TerraOnion's .neo, which lithogen makes from a MAME set (docs/neogeo.md).
        extensions: &[".neo"],
        options: &[("geolith_system_type", "aes"), ("geolith_region", "us"), ("geolith_settingmode", "off"), ("geolith_freeplay", "off")],
        lists: &[],
        seconds: 60.0,
        menus: true,
        title_first: true,
        search: true,
        // Geolith maps RetroPad B to the Neo Geo's A and A to its B.
        start_button: "start",
        confirm_button: "b",
        alt_buttons: &["a"],
        no_select: true,
        aspect: true,
        fullpath: true,
        search_seconds: 420.0,
        memory_mb: 1536,
        bios: &[("aes.zip", &["aes.zip"])],
        ..BASE
    },
    System {
        id: "amiga",
        name: "Amiga",
        core: "puae",
        extensions: &[".adf", ".adz"],
        options: &[
            ("puae_model", "auto"),
            ("puae_video_standard", "PAL auto"),
            ("puae_floppy_multidrive", "enabled"),
            ("puae_floppy_sound", "100"),
            ("puae_statusbar", "bottom_minimal"),
            ("puae_statusbar_startup", "disabled"),
            ("puae_statusbar_messages", "disabled"),
            ("puae_crop", "disabled"),
            ("puae_vkbd_mode", "disabled"),
            // The pad's other buttons, for what a game waits on before its joystick: A the
            // left mouse button (a virus checker's bootblock: "left mouse to boot"), Start
            // Return, X Space (PUAE's own) and Y F1, many a game's one player start. Select
            // brings up PUAE's keyboard by default: nothing here.
            ("puae_mapper_a", "MOUSE_LEFT_BUTTON"),
            ("puae_mapper_start", "RETROK_RETURN"),
            ("puae_mapper_x", "RETROK_SPACE"),
            ("puae_mapper_y", "RETROK_F1"),
            ("puae_mapper_select", "---"),
        ],
        lists: &["Commodore - Amiga"],
        seconds: 120.0,
        menus: true,
        search: true,
        sides: true,
        // PUAE's RetroPad B is the joystick's fire button; most games start on fire.
        start_button: "b",
        confirm_button: "b",
        alt_buttons: &["a", "start", "x", "y"],
        no_select: true,
        aspect: true,
        fullpath: true,
        // Only the CPU limit: the search runs its frames either way. A game takes 300 to 500 s on
        // the desktop and 1.6 to 3 times that on a place; 360 killed most of hoarfrost's first 54.
        search_seconds: 1200.0,
        // The search was 91% of a capture's frames. 60,000 of them kept the gameplay of 26 of 30
        // games whose picture came from it, for about half the CPU of 150,000 (docs/amiga.md).
        search_frames: 60_000,
        // A crack intro waits on a mouse button, a trainer's menu on the other one or on N, and
        // neither is the joystick's fire, which the rules press (docs/amiga.md).
        mash: Some(AMIGA_MASH),
        // A state is about 1.2 MB and the search keeps many: 1536 ran out of room for one more
        // after some 900 restores of Accordion (2026-12-23).
        memory_mb: 3072,
        bios: &[
            (
                "kick34005.A500",
                &[
                    "kick34005.A500",
                    "amiga-os-130.rom",
                    "Kickstart v1.3 rev 34.5 (1987)(Commodore)(A500-A1000-A2000-CDTV).rom",
                    "Kickstart-v1.3-rev34.5-1987-Commodore-A500-A1000-A2000-CDTV.rom",
                ],
            ),
            ("kick40068.A1200", &["kick40068.A1200", "amiga-os-310-a1200.rom", "Kickstart v3.1 rev 40.68 (1993)(Commodore)(A1200).rom"]),
        ],
        ..BASE
    },
    System {
        id: "apple2",
        name: "Apple II",
        core: "applewin",
        extensions: &[".dsk", ".do", ".po", ".nib", ".woz"],
        options: &[
            ("applewin_machine", "Apple //e (enhanced)"),
            ("applewin_floppy_multidrive", "enabled"),
            // The keys an Apple II game waits on, on the pad: Return, Space, Y and N.
            ("applewin_joypad_start", "Enter"),
            ("applewin_joypad_select", "Space"),
            ("applewin_joypad_x", "Y"),
            ("applewin_joypad_y", "N"),
        ],
        lists: &["Apple - II"],
        // Two minutes: the walk waits out DOS's loads and answers one prompt after another.
        seconds: 120.0,
        menus: true,
        search: true,
        // Most games wait on the keyboard: a walk answers them (walk.rs), and screens it
        // leaves without play are searched (pick/explore.rs).
        explore: true,
        // Text adventures and turn games hold still until a key.
        waits: true,
        memory_maps: true,
        // The joystick, then the keys games move by: the arrows, J and K, A and Z, I and M.
        pokes: &[("right", "left"), ("up", "down"), ("k:right", "k:left"), ("k:j", "k:k"), ("k:a", "k:z"), ("k:i", "k:m")],
        // A key is pressed once and the game keeps moving on it, so a change counts only when
        // it goes on after the key is up.
        goes_on: &[("k:right", "k:left"), ("k:j", "k:k"), ("k:a", "k:z"), ("k:i", "k:m")],
        hands: &[
            ["right", "left", "down", "up"],
            ["k:right", "k:left", "k:down", "k:up"],
            ["k:k", "k:j", "k:m", "k:i"],
            ["k:right", "k:left", "k:z", "k:a"],
        ],
        sides: true,
        start_button: "start",
        confirm_button: "a",
        alt_buttons: &["select", "b"],
        aspect: true,
        fullpath: true,
        search_seconds: 420.0,
        memory_mb: 1536,
        ..BASE
    },
    ARCADE,
    System {
        id: "sg1000",
        name: "SG-1000",
        core: "gearsystem",
        extensions: &[".sg"],
        options: &[],
        lists: &["Sega - SG-1000"],
        menus: true,
        title_first: true,
        search: true,
        // SG-1000 has no Start button on the controller; Button 1 (RetroPad B) starts play,
        // Button 2 is RetroPad A, and Select triggers a hard reset in gearsystem.
        start_button: "b",
        confirm_button: "b",
        alt_buttons: &["a"],
        no_select: true,
        ..BASE
    },
    System {
        id: "fds",
        name: "Famicom Disk System",
        core: "fceumm",
        extensions: &[".fds"],
        options: &[("fceumm_overscan_v_top", "0"), ("fceumm_overscan_v_bottom", "0"), ("fceumm_palette", "default")],
        lists: &["Nintendo - Family Computer Disk System"],
        seconds: 60.0,
        menus: true,
        title_first: true,
        search: true,
        bios: &[("disksys.rom", &["disksys.rom", "FDS_disksys-twinfc.rom"])],
        mash: Some(FDS_MASH),
        ..BASE
    },
    System {
        id: "pcecd",
        name: "PC Engine CD",
        core: "mednafen_pce_fast",
        extensions: &[".cue", ".chd"],
        options: &[("pce_fast_palette", "RGB"), ("pce_fast_frameskip", "disabled"), ("pce_fast_cdbios", "System Card 3")],
        lists: &["NEC - PC Engine CD - TurboGrafx-CD"],
        seconds: 75.0,
        menus: true,
        search: true,
        sides: true,
        disc: true,
        fullpath: true,
        search_seconds: 420.0,
        memory_mb: 1536,
        bios: &[("syscard3.pce", &["syscard3.pce"])],
        ..BASE
    },
    System {
        id: "sgx",
        name: "SuperGrafx",
        core: "mednafen_supergrafx",
        extensions: &[".sgx", ".pce"],
        options: &[("sgx_palette", "RGB"), ("sgx_forcesgx", "enabled"), ("sgx_disable_softreset", "enabled")],
        lists: &["NEC - PC Engine SuperGrafx"],
        menus: true,
        title_first: true,
        search: true,
        fullpath: true,
        ..BASE
    },
    System {
        id: "pokemini",
        name: "Pokemon Mini",
        core: "pokemini",
        extensions: &[".min"],
        options: &[
            ("pokemini_video_scale", "1x"),
            ("pokemini_lcdfilter", "none"),
            ("pokemini_lcdmode", "analog"),
            ("pokemini_palette", "Default"),
            ("pokemini_screen_shake_lv", "0"),
        ],
        lists: &["Nintendo - Pokemon Mini"],
        menus: true,
        title_first: true,
        search: true,
        // PokeMini has no Start button; A starts/confirms, B cancels, R is C, and Select is Power.
        start_button: "a",
        confirm_button: "a",
        alt_buttons: &["b", "r"],
        no_select: true,
        // PokeMini reads time(NULL) and localtime() for its RTC.
        clock: "2001-11-16",
        optional_bios: &[("bios.min", &["bios.min"])],
        ..BASE
    },
    System {
        id: "megaduck",
        name: "Mega Duck",
        core: "sameduck",
        extensions: &[".bin"],
        options: &[("sameduck_color_correction_mode", "off")],
        lists: &[],
        menus: true,
        title_first: true,
        search: true,
        fullpath: true,
        search_seconds: 900.0,
        ..BASE
    },
    System {
        id: "vb",
        name: "Virtual Boy",
        core: "mednafen_vb",
        extensions: &[".vb"],
        options: &[
            ("vb_3dmode", "anaglyph"),
            ("vb_anaglyph_preset", "disabled"),
            ("vb_color_mode", "black & red"),
            ("vb_cpu_emulation", "accurate"),
        ],
        lists: &["Nintendo - Virtual Boy"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        confirm_button: "a",
        alt_buttons: &["b"],
        search_seconds: 900.0,
        memory_mb: 2048,
        ..BASE
    },
    System {
        id: "channelf",
        name: "Channel F",
        core: "freechaf",
        extensions: &[".bin", ".chf"],
        options: &[("freechaf_fast_scrclr", "disabled")],
        lists: &["Fairchild - Channel F"],
        menus: true,
        title_first: true,
        search: true,
        // FreeChaF maps B to Push, X to Pull, A/Y to Rotate, Select to controller swap, and Start
        // to the console-button OSD toggle.
        start_button: "b",
        confirm_button: "b",
        alt_buttons: &["a", "x", "y", "start"],
        no_select: true,
        bios: &[("sl31253.bin", &["sl31253.bin"]), ("sl31254.bin", &["sl31254.bin"])],
        ..BASE
    },
    System {
        id: "vectrex",
        name: "Vectrex",
        core: "vecx",
        extensions: &[".vec"],
        options: &[("vecx_renderer", "software"), ("vecx_res_multi", "1"), ("vecx_line_color", "White"), ("vecx_bloom_brightness", "0")],
        lists: &["GCE - Vectrex"],
        menus: true,
        title_first: true,
        search: true,
        // Vectrex has four buttons (1..4 mapped to A, B, X, Y) and no Start/Select.
        start_button: "a",
        confirm_button: "a",
        alt_buttons: &["y", "b", "x"],
        no_select: true,
        vector: true,
        // vecx's save states omit fcycles, vectors_set/vector_hash, alg_dx/alg_dy, via_t2lh and
        // its software framebuffer, so restored frames shift phase; replay takes from power-on.
        replayed: true,
        ..BASE
    },
    System {
        id: "videopac",
        name: "Videopac",
        core: "o2em",
        extensions: &[".bin"],
        options: &[
            ("o2em_bios", "o2rom.bin"),
            ("o2em_region", "auto"),
            ("o2em_crop_overscan", "disabled"),
            ("o2em_mix_frames", "disabled"),
        ],
        lists: &["Magnavox - Odyssey2", "Philips - Videopac+"],
        menus: true,
        title_first: true,
        search: true,
        // Most Odyssey2/Videopac games start on Numeric Key 1 (L); B is Action, R is Key 2, X is 0,
        // L2 is Key 3, and Select toggles the virtual keyboard.
        start_button: "l",
        confirm_button: "b",
        alt_buttons: &["r", "x", "l2"],
        no_select: true,
        bios: &[("o2rom.bin", &["o2rom.bin"])],
        ..BASE
    },
    System {
        id: "intv",
        name: "Intellivision",
        core: "freeintv",
        extensions: &[".int", ".bin"],
        options: &[],
        lists: &["Mattel - Intellivision"],
        menus: true,
        title_first: true,
        search: true,
        // FreeIntv maps Start to Console Pause and Select to Swap Controllers; action buttons are
        // A/B/Y and Keypad Enter is R2.
        start_button: "b",
        confirm_button: "b",
        alt_buttons: &["a", "r2", "y", "x", "l"],
        wiring: &[("l", &["k:1"])],
        mash: Some(INTV_MASH),
        no_select: true,
        fullpath: true,
        bios: &[("exec.bin", &["exec.bin", "INTV_EROM.bin"]), ("grom.bin", &["grom.bin", "INTV_GROM.bin"])],
        ..BASE
    },
    System {
        id: "segacd",
        name: "Sega CD",
        core: "jgenesis",
        extensions: &[".cue", ".chd"],
        options: &[],
        lists: &["Sega - Mega-CD - Sega CD"],
        seconds: 75.0,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        disc: true,
        fullpath: true,
        start_button: "start",
        confirm_button: "b",
        accept_button: Some("a"),
        alt_buttons: &["a", "y"],
        no_select: true,
        search_seconds: 3000.0,
        memory_mb: 2048,
        bios: &[("bios_CD_U.bin", &["bios_CD_U.bin", "us_scd2_9306.bin", "us_scd1_9210.bin"])],
        optional_bios: &[
            ("bios_CD_E.bin", &["bios_CD_E.bin", "eu_mcd2_9306.bin", "eu_mcd1_9210.bin", "eu_mcd2_9303.bin"]),
            ("bios_CD_J.bin", &["bios_CD_J.bin", "jp_mcd2_921222.bin", "jp_mcd1_9112.bin", "jp_mcd1_9111.bin"]),
        ],
        ..BASE
    },
    System {
        id: "msx",
        name: "MSX",
        core: "bluemsx",
        // .cas tapes (433 files under BLOAD/, CLOAD/, RUN/) require typing BASIC load commands
        // (blueMSX passes forceAutostart = 0) and are deferred until an MSX walker exists.
        extensions: &[".rom", ".dsk", ".mx1"],
        options: &[
            ("bluemsx_msxtype", "MSX"),
            ("bluemsx_rtc_source", "fixed epoch"),
            ("bluemsx_overscan", "disabled"),
            ("bluemsx_vdp_synctype", "Auto"),
            ("bluemsx_nospritelimits", "OFF"),
            ("bluemsx_ym2413_enable", "enabled"),
            ("bluemsx_sound_io_enable", "disabled"),
            ("bluemsx_sunriseide_enable", "disabled"),
        ],
        lists: &["Microsoft - MSX"],
        seconds: 75.0,
        wiring: MSX_WIRING,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        fullpath: true,
        start_button: "start",
        confirm_button: "a",
        alt_buttons: &["x", "y", "b", "l", "r"],
        no_select: true,
        search_seconds: 360.0,
        memory_mb: 1536,
        bios_dirs: &["Machines", "Databases"],
        ..BASE
    },
    System {
        id: "msx2",
        name: "MSX2",
        core: "bluemsx",
        extensions: &[".rom", ".dsk", ".mx2"],
        options: &[
            ("bluemsx_msxtype", "MSX2"),
            ("bluemsx_rtc_source", "fixed epoch"),
            ("bluemsx_overscan", "disabled"),
            ("bluemsx_vdp_synctype", "Auto"),
            ("bluemsx_nospritelimits", "OFF"),
            ("bluemsx_ym2413_enable", "enabled"),
            ("bluemsx_sound_io_enable", "disabled"),
            ("bluemsx_sunriseide_enable", "disabled"),
        ],
        lists: &["Microsoft - MSX2", "Microsoft - MSX"],
        seconds: 90.0,
        wiring: MSX_WIRING,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        fullpath: true,
        start_button: "start",
        confirm_button: "a",
        alt_buttons: &["x", "y", "b", "l", "r"],
        no_select: true,
        search_seconds: 420.0,
        memory_mb: 1536,
        bios_dirs: &["Machines", "Databases"],
        ..BASE
    },
    System {
        id: "msx2p",
        name: "MSX2+",
        core: "bluemsx",
        extensions: &[".dsk", ".rom"],
        options: &[
            ("bluemsx_msxtype", "MSX2+"),
            ("bluemsx_rtc_source", "fixed epoch"),
            ("bluemsx_overscan", "disabled"),
            ("bluemsx_vdp_synctype", "Auto"),
            ("bluemsx_nospritelimits", "OFF"),
            ("bluemsx_ym2413_enable", "enabled"),
            ("bluemsx_sound_io_enable", "disabled"),
            ("bluemsx_sunriseide_enable", "disabled"),
        ],
        lists: &["Microsoft - MSX2", "Microsoft - MSX"],
        seconds: 90.0,
        wiring: MSX_WIRING,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        fullpath: true,
        start_button: "start",
        confirm_button: "a",
        alt_buttons: &["x", "y", "b", "l", "r"],
        no_select: true,
        search_seconds: 420.0,
        memory_mb: 1536,
        bios_dirs: &["Machines", "Databases"],
        ..BASE
    },
    System {
        id: "msxtr",
        name: "MSX turbo R",
        core: "bluemsx",
        extensions: &[".dsk", ".rom"],
        options: &[
            ("bluemsx_msxtype", "MSXturboR"),
            ("bluemsx_rtc_source", "fixed epoch"),
            ("bluemsx_overscan", "disabled"),
            ("bluemsx_vdp_synctype", "Auto"),
            ("bluemsx_nospritelimits", "OFF"),
            ("bluemsx_ym2413_enable", "enabled"),
            ("bluemsx_sound_io_enable", "disabled"),
            ("bluemsx_sunriseide_enable", "disabled"),
        ],
        lists: &["Microsoft - MSX2", "Microsoft - MSX"],
        seconds: 90.0,
        wiring: MSX_WIRING,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        fullpath: true,
        start_button: "start",
        confirm_button: "a",
        alt_buttons: &["x", "y", "b", "l", "r"],
        no_select: true,
        search_seconds: 420.0,
        memory_mb: 1536,
        bios_dirs: &["Machines", "Databases"],
        ..BASE
    },
    System {
        id: "neogeocd",
        name: "Neo Geo CD",
        core: "neocd",
        extensions: &[".cue", ".chd"],
        // The CDZ BIOS; loading screens are run through without being shown, so a capture's
        // seconds go to the game.
        options: &[("neocd_region", "USA"), ("neocd_loadskip", "On"), ("neocd_aspect_ratio", "4:3 DAR")],
        lists: &["SNK - Neo Geo CD"],
        seconds: 90.0,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        disc: true,
        fullpath: true,
        // NeoCD maps RetroPad B to the Neo Geo's A and A to its B.
        confirm_button: "b",
        alt_buttons: &["a"],
        no_select: true,
        aspect: true,
        search_seconds: 900.0,
        memory_mb: 3072,
        bios: &[("neocd/neocd.bin", &["neocd.bin"])],
        ..BASE
    },
    System {
        id: "gx4000",
        name: "GX4000",
        core: "cap32",
        extensions: &[".cpr"],
        options: &[("cap32_model", "6128+"), ("cap32_statusbar", "disabled")],
        // The Trojan light gun (cap32's Amstrad Lightgun): a script also sets
        // cap32_lightgun_input to trojan_phazer (docs/gx4000.md).
        plugs: &[("zapper", (1 << 8) | 4)],
        lists: &["Amstrad - GX4000"],
        seconds: 60.0,
        menus: true,
        title_first: true,
        search: true,
        // Fire 1 is RetroPad A, and most games start on it.
        start_button: "a",
        confirm_button: "a",
        alt_buttons: &["b", "start"],
        no_select: true,
        aspect: true,
        search_seconds: 420.0,
        // A state holds the whole machine and the cartridge: the search's kept states ran past
        // BASE's limit on 3 of 6 games.
        memory_mb: 4096,
        search_frames: 60_000,
        ..BASE
    },
    System {
        id: "sv",
        name: "Supervision",
        core: "potator",
        extensions: &[".sv"],
        options: &[("potator_palette", "default"), ("potator_lcd_ghosting", "0")],
        lists: &["Watara - Supervision"],
        menus: true,
        title_first: true,
        search: true,
        ..BASE
    },
    System {
        id: "pico",
        name: "Pico",
        core: "picodrive",
        // The Mega Drive's .md too, listed after it: a Pico dump is captured with --system pico.
        extensions: &[".md"],
        options: &[("picodrive_drc", "disabled")],
        lists: &["Sega - PICO"],
        seconds: 60.0,
        menus: true,
        title_first: true,
        search: true,
        // The red button is RetroPad B and the pen's is A; Start lifts and lowers the pen, so it
        // starts nothing. R turns the storybook's page, which is how many games are entered.
        start_button: "b",
        confirm_button: "b",
        accept_button: Some("a"),
        alt_buttons: &["a", "r"],
        no_select: true,
        aspect: true,
        mash: Some(Mash {
            from: 12.0,
            every: 3.0,
            hold: 8,
            until: 150.0,
            shot: 8.0,
            cycle: &["b", "a", "b", "right", "a", "r", "b", "down", "a"],
        }),
        ..BASE
    },
    System {
        id: "bsx",
        name: "Satellaview",
        core: "snes9x",
        // A broadcast's memory pack; the translated releases ship as .sfc, shared with the SNES,
        // which is listed first: those are captured with --system bsx.
        extensions: &[".bs", ".sfc"],
        // With no BS-X.bin beside it Snes9x starts a memory pack's program itself, past the
        // town's name entry that fresh save RAM stops on (docs/satellaview.md).
        options: &[],
        lists: &["Nintendo - Satellaview"],
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        confirm_button: "a",
        accept_button: Some("b"),
        alt_buttons: &["b"],
        search_seconds: 420.0,
        ..BASE
    },
    System {
        id: "cdtv",
        name: "CDTV",
        core: "puae",
        // The machine has a battery clock, and games seed their random numbers from it: read from
        // the host's, no two runs drew the same board (docs/cdtv.md).
        clock: "1991-01-01",
        extensions: &[".cue", ".chd", ".iso"],
        options: &[
            ("puae_model", "CDTV"),
            ("puae_video_standard", "PAL auto"),
            // The machine boots to its own logo before it looks for a disc; a disc already in
            // then is not always noticed (docs/cdtv.md).
            ("puae_cd_startup_delayed_insert", "enabled"),
            ("puae_statusbar", "bottom_minimal"),
            ("puae_statusbar_startup", "disabled"),
            ("puae_statusbar_messages", "disabled"),
            ("puae_crop", "disabled"),
            ("puae_vkbd_mode", "disabled"),
            ("puae_mapper_a", "MOUSE_LEFT_BUTTON"),
            ("puae_mapper_start", "RETROK_RETURN"),
            ("puae_mapper_x", "RETROK_SPACE"),
            ("puae_mapper_y", "RETROK_F1"),
            ("puae_mapper_select", "---"),
        ],
        lists: &["Commodore - CDTV"],
        seconds: 150.0,
        menus: true,
        search: true,
        sides: true,
        disc: true,
        fullpath: true,
        start_button: "b",
        confirm_button: "b",
        alt_buttons: &["a", "start", "x", "y"],
        no_select: true,
        aspect: true,
        search_seconds: 1200.0,
        search_frames: 60_000,
        // Most discs are menus worked by the mouse: move, click, fire and Return in turn.
        mash: Some(Mash {
            from: 30.0,
            every: 4.0,
            hold: 8,
            until: 210.0,
            shot: 9.0,
            cycle: &["m:click", "b", "k:return", "down", "m:click", "right", "b", "k:space"],
        }),
        // A state holds the machine's memory: 3 GB ran out in the search.
        memory_mb: 6144,
        bios: &[
            (
                "kick34005.A500",
                &[
                    "kick34005.A500",
                    "amiga-os-130.rom",
                    "Kickstart v1.3 rev 34.5 (1987)(Commodore)(A500-A1000-A2000-CDTV).rom",
                    "Kickstart-v1.3-rev34.5-1987-Commodore-A500-A1000-A2000-CDTV.rom",
                ],
            ),
            ("kick34005.CDTV", &["kick34005.CDTV", "amiga-os-130-cdtv-ext.rom", "amiga-ext-130-cdtv.rom"]),
        ],
        ..BASE
    },
    System {
        id: "saturn",
        name: "Saturn",
        core: "mednafen_saturn",
        extensions: &[".cue", ".chd"],
        // Auto-RTC sets the console's clock from the host's, pinned below: without it the BIOS
        // stops on its Set Language and Set Clock screens. Mid-frame input polling does not
        // replay (the core's own option text).
        options: &[("beetle_saturn_autortc", "enabled"), ("beetle_saturn_autortc_lang", "english"), ("beetle_saturn_midsync", "disabled")],
        lists: &["Sega - Saturn"],
        seconds: 90.0,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        disc: true,
        fullpath: true,
        // beetle-saturn maps RetroPad B to the pad's A (confirm) and A to its B.
        confirm_button: "b",
        accept_button: Some("a"),
        alt_buttons: &["a"],
        aspect: true,
        search_seconds: 2700.0,
        // A state holds the machine's memory: 3 GB ran out in the search.
        memory_mb: 6144,
        clock: "1996-01-01",
        bios: &[("sega_101.bin", &["sega_101.bin", "saturn_bios_J.bin"]), ("mpr-17933.bin", &["mpr-17933.bin", "saturn_bios_U.bin"])],
        ..BASE
    },
    System {
        id: "pcfx",
        name: "PC-FX",
        core: "mednafen_pcfx",
        extensions: &[".cue", ".chd"],
        options: &[],
        lists: &["NEC - PC-FX"],
        seconds: 75.0,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        disc: true,
        fullpath: true,
        // beetle-pcfx maps RetroPad A to I (confirm), B to II and Start to Run.
        confirm_button: "a",
        alt_buttons: &["b"],
        aspect: true,
        search_seconds: 600.0,
        memory_mb: 1536,
        bios: &[("pcfx.rom", &["pcfx.rom", "PCFX_bios.bin"])],
        ..BASE
    },
    System {
        id: "sufami",
        name: "Sufami Turbo",
        core: "snes9x",
        extensions: &[".smc", ".sfc", ".st"],
        options: &[],
        lists: &["Nintendo - Sufami Turbo"],
        seconds: 60.0,
        menus: true,
        title_first: true,
        search: true,
        start_button: "start",
        confirm_button: "a",
        accept_button: Some("b"),
        alt_buttons: &["b"],
        // Snes9x sees a Sufami Turbo cart by its header and loads the base unit's ROM first.
        bios: &[("STBIOS.bin", &["STBIOS.bin"])],
        ..BASE
    },
    System {
        id: "n64dd",
        name: "Nintendo 64DD",
        core: "parallel_n64",
        extensions: &[".ndd"],
        options: &[
            ("parallel-n64-gfxplugin", "angrylion"),
            ("parallel-n64-rspplugin", "auto"),
            ("parallel-n64-angrylion-multithread", "off"),
            ("parallel-n64-angrylion-overscan", "disabled"),
            ("parallel-n64-angrylion-vioverlay", "Filtered"),
            ("parallel-n64-cpucore", "dynamic_recompiler"),
            ("parallel-n64-pak1", "memory"),
        ],
        lists: &["Nintendo - Nintendo 64DD"],
        seconds: 75.0,
        menus: true,
        title_first: true,
        search: true,
        fullpath: true,
        start_button: "start",
        confirm_button: "b",
        alt_buttons: &["y"],
        aspect: true,
        search_seconds: 1800.0,
        boot_state: false,
        dithered: true,
        memory_mb: 8192,
        bios: &[("64DD_IPL.bin", &["64DD_IPL.bin"])],
        carts: &[
            // F-Zero X Expansion Kit (a translation marked for the US drive) needs F-Zero X (USA) and
            // the US boot ROM, Dezaemon DD needs Dezaemon 3D (Japan).
            (
                "fc709237acf73562631dc3e9823551af3f11445b",
                "5f658e88ffa9de23cba6986a8fd3d3a90d7b4340",
                "n64/F-Zero X (USA).z64",
                "64DD_IPL_US.n64",
            ),
            ("f0b3e6c0a944118e4a8ee8ea54da1b103b754241", "1c10a85a2b6a782e6302b19c2387e2d58983a8d4", "n64/Dezaemon 3D (Japan).z64", ""),
        ],
        ..BASE
    },
    System {
        id: "scummvm",
        name: "ScummVM",
        core: "scummvm",
        options: &[],
        lists: &[],
        seconds: 120.0,
        folders: true,
        fullpath: true,
        // No save states: a game's pictures come from its script (docs/scummvm.md).
        boot_state: false,
        stateless: true,
        // With music, King's Quest V and VI wait for ever on their title's song.
        files: &[("scummvm.ini", "[scummvm]\nmusic_driver=null\n")],
        start_button: "start",
        confirm_button: "a",
        memory_mb: 2048,
        optional_bios: &[("scummvm/extra/kyra.dat", &["kyra.dat"]), ("scummvm/extra/queen.tbl", &["queen.tbl"])],
        ..BASE
    },
    System {
        id: "samcoupe",
        name: "SAM Coupe",
        core: "mame_samcoupe",
        extensions: &[".dsk", ".mgt", ".sad"],
        options: &[
            ("mame_thread_mode", "disabled"),
            ("mame_buttons_profiles", "disabled"),
            ("mame_boot_to_osd", "disabled"),
            ("mame_boot_to_bios", "disabled"),
            ("mame_read_config", "disabled"),
            ("mame_write_config", "disabled"),
            ("mame_mame_paths_enable", "disabled"),
            ("mame_auto_save", "disabled"),
            ("mame_softlists_enable", "disabled"),
            ("mame_alternate_renderer", "disabled"),
            ("mame_cheats_enable", "disabled"),
        ],
        lists: &["MGT - SAM Coupe"],
        seconds: 90.0,
        menus: true,
        title_first: true,
        search: true,
        fullpath: true,
        boot_state: false,
        replayed: true,
        search_seconds: 900.0,
        memory_mb: 2048,
        // A disk in the drive starts nothing: the first key clears the start screen, BOOT runs it.
        command: "samcoupe -mouseport mouse -flop1 \"{disk}\" -autoboot_delay 3 -autoboot_command \"\\nboot\\n\"",
        // The SAM's one joystick port reads as the number keys 6 to 0. Games also read the
        // cursor keys or QAOP, and a compilation's menu waits for a number, S or F1.
        wiring: &[
            ("left", &["k:6", "k:left", "k:o"]),
            ("right", &["k:7", "k:right", "k:p"]),
            ("down", &["k:8", "k:down", "k:a"]),
            ("up", &["k:9", "k:up", "k:q"]),
            ("a", &["k:0", "k:space"]),
            ("b", &["k:s"]),
            ("start", &["k:1", "k:return", "k:f1"]),
        ],
        alt_buttons: &["b"],
        bios: &[("mame/bios/samcoupe.zip", &["samcoupe.zip"])],
        ..BASE
    },
    System {
        id: "dc",
        name: "Dreamcast",
        core: "flycast",
        extensions: &[".gdi", ".cdi", ".chd", ".cue"],
        options: &[
            ("flycast_threaded_rendering", "disabled"),
            ("flycast_internal_resolution", "640x480"),
            ("flycast_hle_bios", "disabled"),
            ("flycast_auto_skip_frame", "disabled"),
        ],
        lists: &["Sega - Dreamcast"],
        seconds: 90.0,
        menus: true,
        title_first: true,
        search: true,
        sides: true,
        disc: true,
        fullpath: true,
        hardware: true,
        confirm_button: "a",
        alt_buttons: &["b"],
        no_select: true,
        aspect: true,
        // llvmpipe draws every frame on the CPU: a short search, and hours of allowance.
        search_seconds: 3000.0,
        search_frames: 12_000,
        memory_mb: 6144,
        bios: &[("dc/dc_boot.bin", &["dc_boot.bin"]), ("dc/dc_flash.bin", &["dc_flash.bin"])],
        ..BASE
    },
    System {
        id: "psp",
        name: "PSP",
        core: "ppsspp",
        extensions: &[".iso", ".cso", ".chd", ".pbp"],
        // PPSSPP's own software renderer and no context: nothing to stand in for a GPU.
        options: &[
            ("ppsspp_backend", "none"),
            ("ppsspp_software_rendering", "enabled"),
            ("ppsspp_internal_resolution", "480x272"),
            ("ppsspp_frameskip", "disabled"),
        ],
        lists: &["Sony - PlayStation Portable"],
        seconds: 90.0,
        menus: true,
        title_first: true,
        search: true,
        // PPSSPP has no GPU to save until it has run a frame.
        boot_state: false,
        disc: true,
        fullpath: true,
        // The machine's cross is RetroPad B and its circle A.
        confirm_button: "b",
        accept_button: Some("a"),
        alt_buttons: &["a"],
        no_select: true,
        search_seconds: 3000.0,
        search_frames: 12_000,
        memory_mb: 6144,
        // PPSSPP's own assets (fonts, compat.ini), read only.
        bios_dirs: &["PPSSPP"],
        ..BASE
    },
    System {
        id: "gc",
        name: "GameCube",
        core: "dolphin",
        extensions: &[".iso", ".gcm", ".rvz"],
        // One thread and no real time: a frame depends on the disc and the buttons alone.
        options: &[
            ("dolphin_renderer", "Hardware"),
            ("dolphin_osd_enabled", "disabled"),
            ("dolphin_main_cpu_thread", "disabled"),
            ("dolphin_dsp_hle", "enabled"),
        ],
        lists: &["Nintendo - GameCube"],
        seconds: 90.0,
        menus: true,
        title_first: true,
        search: true,
        disc: true,
        fullpath: true,
        hardware: true,
        confirm_button: "a",
        alt_buttons: &["b"],
        no_select: true,
        aspect: true,
        search_seconds: 3000.0,
        search_frames: 8_000,
        // Address space, not memory: a walk ran out of 8 GB (Melee, Mario Kart), and from 16
        // Dolphin's fastmem arena fits and takes nearly all of it.
        memory_mb: 12_288,
        bios_dirs: &["dolphin-emu/Sys"],
        // Dolphin seeds its clock, and so games their dice, from the host's (Soul Calibur II
        // fought another fight on every replay).
        clock: "2001-11-18",
        ..BASE
    },
    System {
        id: "ps2",
        name: "PlayStation 2",
        core: "pcsx2",
        extensions: &[".iso", ".chd", ".cue"],
        options: &[("pcsx2_renderer", "Software (SW)"), ("pcsx2_upscale_multiplier", "1x (Native)")],
        lists: &["Sony - PlayStation 2"],
        seconds: 90.0,
        menus: true,
        title_first: true,
        search: true,
        disc: true,
        fullpath: true,
        hardware: true,
        // The pad's cross is RetroPad B and its circle A.
        confirm_button: "b",
        accept_button: Some("a"),
        alt_buttons: &["a"],
        no_select: true,
        aspect: true,
        search_seconds: 3000.0,
        search_frames: 8_000,
        memory_mb: 8192,
        bios: &[("pcsx2/bios/ps2.bin", &["ps2-0200a-20040614.bin"])],
        clock: "2000-10-26",
        ..BASE
    },
    boards::NAOMI,
    boards::NAOMI2,
    boards::ATOMISWAVE,
    boards::SYSTEMSP,
    boards::MODEL2,
    boards::MODEL3,
    boards::ALECK64,
    boards::TRIFORCE,
];

/// Every system, by id, in their order here.
pub fn systems() -> &'static [System] {
    &ALL
}

/// The system with this id.
pub fn get(id: &str) -> Option<&'static System> {
    ALL.iter().find(|s| s.id == id)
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

    /// The three button taps a still round tries in `play::Policy`.
    pub fn still_buttons(&self) -> [&'static str; 3] {
        match (self.confirm_button, self.start_button) {
            ("b", "b") => ["b", "b", self.alt_buttons.first().copied().unwrap_or("x")],
            ("a", "a") => ["a", self.alt_buttons.first().copied().unwrap_or("b"), "a"],
            (c, s) => [c, c, s],
        }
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
    // A bare .iso is any machine's CD: it needs --system.
    if ext == ".iso" {
        return None;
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
mod tests;

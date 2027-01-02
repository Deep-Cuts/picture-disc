//! A retry, with no agent, of games short of pictures: the ways of running one that a walk
//! doesn't try by itself, in a fixed order (controls, then machines, then how it loads), each a
//! walk from power-on judged by the same rules as any capture, until they have given enough.
//!
//! A picture counts when it is as far from every picture the game already has as two picks must
//! be (takes::VARIETY). It is staged with its own recipe, never written over what is there:
//! `apply` adds the staged takes to the work folder's reports, unmarked, for someone to pick
//! from, and writes each dump's formula (formula.rs).

use std::collections::{BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::pick;
use crate::pixels::{self, Palette};
use crate::sheet::SlimReport;
use crate::systems::{self, System};
use crate::verdicts::Verdict;
use crate::{batch, complete, exclude, formula, gallery, games, library, more, run, takes, walk};

/// A walk by a tape that isn't loaded fast takes about this long.
const SLOW_TAPE: f64 = 420.0;
/// Gameplay pictures a game is aimed at.
const WANT: usize = 4;
/// This many new ones are enough to stop at, whatever it had.
const PLENTY: usize = 3;

/// One way of running a game that a walk doesn't try.
#[derive(Debug, PartialEq)]
pub struct Variant {
    pub name: &'static str,
    /// A control scheme (systems::CONTROLS).
    pub controls: Option<&'static str>,
    pub options: &'static [(&'static str, &'static str)],
    /// The file extensions it is for; none for all.
    pub only: &'static [&'static str],
    /// Run with the game's other disks or tape sides in.
    pub sides: bool,
    /// A script (JSON) run in place of the rules: its presses and the frames to take.
    pub script: &'static str,
}

const fn way(name: &'static str) -> Variant {
    Variant { name, controls: None, options: &[], only: &[], sides: false, script: "" }
}

const fn controls(name: &'static str) -> Variant {
    Variant { controls: Some(name), ..way(name) }
}

const fn set(name: &'static str, options: &'static [(&'static str, &'static str)]) -> Variant {
    Variant { options, ..way(name) }
}

macro_rules! c64_mouse {
    ($port:literal) => {
        concat!(
            r#"{"options": {"vice_joyport_type": "3", "vice_joyport": ""#,
            $port,
            r#""}, "seconds": 150, "inputs": [
    [3000, "k:space", 8], [3200, "m:click", 8], [3600, "k:return", 8], [3900, "m:click", 8],
    [4200, "m:x-4", 16], [4240, "m:click", 8], [4500, "m:y4", 16], [4540, "m:click", 8],
    [4800, "m:x8", 16], [4840, "m:click", 8], [5100, "m:y-8", 16], [5140, "m:click", 8],
    [5400, "m:x-4", 16], [5440, "m:click", 8], [5700, "m:y4", 16], [5740, "m:click", 8],
    [6000, "m:x-12", 16], [6040, "m:click", 8], [6300, "m:y8", 16], [6340, "m:click", 8]
], "snaps": [4002, 4602, 5202, 5802, 6402, 7002]}"#
        )
    };
}

const DISK: &[&str] = &["d64", "g64", "d71", "d81"];
const TAPE: &[&str] = &["tap", "tzx"];

const C64: &[Variant] = &[
    way("type"),
    controls("joystick1"),
    controls("keys"),
    way("numbers"),
    way("way-keys"),
    way("way-answers"),
    set("ntsc", &[("vice_c64_model", "C64 NTSC auto")]),
    set("c64c", &[("vice_c64_model", "C64C PAL auto")]),
    Variant { only: DISK, ..set("true-drive", &[("vice_drive_true_emulation", "enabled")]) },
    Variant { sides: true, ..way("sides") },
    Variant { script: C64_MOUSE1, ..way("mouse1") },
    Variant { script: C64_MOUSE2, ..way("mouse2") },
    Variant { script: C64_TOUR, ..way("tour") },
];

/// A game whose pointer is a 1351 mouse, in port 1 or 2: fire and Space past the title once it
/// has loaded, then clicks about the screen as ZX_MOUSE's.
const C64_MOUSE1: &str = c64_mouse!("1");
const C64_MOUSE2: &str = c64_mouse!("2");

/// The presses menus and prompts answer, in turn, a picture between: what a game's one way
/// in often is ("1 keyboard", "0 start", "S to play", fire held on a team, a second load).
const ZX_TOUR: &str = r#"{"seconds":98,"inputs":[[500,"k:space",8],[700,"k:1",8],[800,"k:return",8],[1000,"k:0",8],[1100,"k:s",8],[1300,"b",8],
[1500,"k:2",8],[1600,"k:0",8],[1700,"b",8],[1900,"k:y",8],[2000,"k:n",8],[2100,"k:return",8],[2300,"k:3",8],
[2400,"k:4",8],[2500,"k:5",8],[2600,"k:p",8],[2800,"down",8],[2900,"b",40],[3100,"right",60],[3200,"b",40],
[3400,"k:m",8],[3500,"k:z",8],[3600,"k:space",8],[3900,"k:s",8],
[4000,"b",8]],"snaps":[396,600,900,1200,1398,1800,2196,2700,3000,3300,3696,3798,4098,4200]}"#;

/// ZX_TOUR for the C64, once it has loaded: fire in either port, the function keys, numbers.
const C64_TOUR: &str = r#"{"seconds":168,"inputs":[[2550,"k:space",8],[2850,"b",20],[3150,"2:b",20],[3450,"k:f1",8],[3750,"k:f3",8],
[3900,"k:return",8],[4200,"k:1",8],[4350,"k:return",8],[4650,"k:n",8],[4800,"k:y",8],[5100,"k:f7",8],[5250,"k:space",8],
[5550,"down",8],[5700,"b",20],[6000,"right",60],[6150,"b",40],[6450,"2:down",8],[6600,"2:b",20],[7050,"b",20],
[7350,"2:b",20]],"snaps":[2400,2700,3000,3300,3600,4050,4500,4950,5400,5850,6300,6750,6900,7200,7500,7650]}"#;

const ZX: &[Variant] = &[
    way("type"),
    controls("cursor"),
    controls("sinclair1"),
    controls("keys"),
    way("numbers"),
    way("way-keys"),
    way("way-answers"),
    set("128k", &[("fuse_machine", "Spectrum 128K"), ("fuse_auto_machine", "disabled")]),
    Variant { only: TAPE, ..set("plus2a", &[("fuse_machine", "Spectrum +2A"), ("fuse_auto_machine", "disabled")]) },
    Variant { only: &["dsk"], ..set("plus3", &[("fuse_machine", "Spectrum +3"), ("fuse_auto_machine", "disabled")]) },
    Variant { only: &["trd", "scl"], ..set("pentagon", &[("fuse_machine", "Pentagon 128K"), ("fuse_auto_machine", "disabled")]) },
    Variant { only: TAPE, ..set("slow-tape", &[("fuse_fast_load", "disabled")]) },
    Variant { sides: true, ..way("sides") },
    Variant { script: ZX_MOUSE, ..way("mouse") },
    Variant { script: ZX_TOUR, ..way("tour") },
];

/// A game played with a Kempston mouse (Minesweeper, Hexagonia, Supaplex): fire past the title,
/// then click about the screen from the pointer's start in the middle, a picture after each.
const ZX_MOUSE: &str = r#"{"plug": "mouse", "seconds": 100, "inputs": [
    [1500, "k:space", 8], [1700, "m:click", 8], [1900, "k:return", 8], [2100, "m:click", 8],
    [2300, "m:x-4", 16], [2340, "m:click", 8], [2600, "m:y4", 16], [2640, "m:click", 8],
    [2900, "m:x8", 16], [2940, "m:click", 8], [3200, "m:y-8", 16], [3240, "m:click", 8],
    [3500, "m:x-4", 16], [3540, "m:click", 8], [3800, "m:y4", 16], [3840, "m:click", 8],
    [4100, "k:1", 8], [4200, "m:click", 8], [4400, "m:x-12", 16], [4440, "m:click", 8]
], "snaps": [2202, 2502, 3102, 3702, 4302, 4902]}"#;

/// MSX: the pad's ways and the keys its text menus ask for; then CTRL down through boot, for a
/// disk that only loads with the second drive off (most say so in their name, run.rs's
/// boot_hold, not all), by the rules and by the keys.
const MSX: &[Variant] =
    &[way("mash"), way("keys"), way("caps"), way("answers"), way("numbers"), way("start"), way("confirm"), CTRL_BOOT, CTRL_KEYS];
const HOLD_CTRL: &[(&str, &str)] = &[(retro::BOOT_HOLD, "k:ctrl")];
const CTRL_BOOT: Variant = Variant { only: &["dsk"], ..set("ctrl-boot", HOLD_CTRL) };
const CTRL_KEYS: Variant = Variant { only: &["dsk"], ..set("ctrl-keys", HOLD_CTRL) };

/// An MSX1 disk has more: many stop at "Disk BASIC" on that machine and start on an MSX2, some
/// only there with CTRL down too.
const MSX2_CTRL: &[(&str, &str)] = &[("bluemsx_msxtype", "MSX2"), (retro::BOOT_HOLD, "k:ctrl")];
const MSX1: &[Variant] = &[
    way("mash"),
    way("keys"),
    way("caps"),
    way("answers"),
    way("numbers"),
    way("start"),
    way("confirm"),
    CTRL_BOOT,
    CTRL_KEYS,
    Variant { only: &["dsk"], ..set("msx2-machine", &[("bluemsx_msxtype", "MSX2")]) },
    Variant { only: &["dsk"], ..set("msx2-ctrl", MSX2_CTRL) },
    Variant { only: &["dsk"], ..set("msx2-keys", MSX2_CTRL) },
    Variant { only: &["dsk"], ..set("msx2-answers", MSX2_CTRL) },
    Variant { only: &["dsk"], ..set("msx2-numbers", MSX2_CTRL) },
];

/// Apple II: most wait on the keyboard, older ones run wrong on the enhanced //e (lower case,
/// its ROM), and many keep the game itself on another side.
const APPLE2: &[Variant] = &[
    way("type"),
    way("mash"),
    way("keys"),
    way("caps"),
    way("answers"),
    way("numbers"),
    way("start"),
    way("confirm"),
    set("plus", &[("applewin_machine", "Apple II Plus")]),
    set("plus-keys", &[("applewin_machine", "Apple II Plus")]),
    Variant { sides: true, ..way("sides") },
];

/// The way of pressing through a variant runs, by its name's last word ("ctrl-keys"); none for
/// one the rules play.
fn way_of(name: &str) -> Option<&'static pick::Way> {
    pick::way(name.rsplit('-').next().unwrap_or(name))
}

/// A pad game's ways of pressing through (pick/advance.rs), by name.
const PAD: &[Variant] =
    &[way("mash"), way("start"), way("confirm"), way("patient"), way("down"), way("talk"), way("roam"), way("roam-down")];
const PAD_ACCEPT: &[Variant] =
    &[way("mash"), way("accept"), way("start"), way("confirm"), way("patient"), way("down"), way("talk"), way("roam"), way("roam-down")];
/// A SNES or Mega Drive cartridge the system's core doesn't run (DSP-4, an unlicensed mapper, a
/// hung state) often runs in its other core: the last two ways play it there.
const SNES: &[Variant] = &[
    way("mash"),
    way("accept"),
    way("start"),
    way("confirm"),
    way("patient"),
    way("down"),
    Variant { script: SNES9X, ..way("snes9x-mash") },
    Variant { script: SNES9X, ..way("snes9x-start") },
];
const MEGA_DRIVE: &[Variant] = &[
    way("mash"),
    way("accept"),
    way("start"),
    way("confirm"),
    way("patient"),
    way("down"),
    Variant { script: PICODRIVE, ..way("picodrive-mash") },
    Variant { script: PICODRIVE, ..way("picodrive-start") },
];
const SNES9X: &str = r#"{"core":"snes9x"}"#;
const PICODRIVE: &str = r#"{"core":"picodrive"}"#;
/// The Dreamcast and 3D arcade boards, some of them driving cabinets (docs/boards.md).
const BOARD: &[Variant] = &[way("mash"), way("start"), way("confirm"), way("pedal"), way("long")];
const TRIFORCE: &[Variant] = &[way("calibrate"), way("camera"), way("mash"), way("start"), way("confirm"), way("pedal")];

/// A CDTV disc may answer only a mouse in the port, not the joystick's: its menu draws no
/// pointer or takes no click until then (Strip Poker Live, docs/cdtv.md).
const CDTV: &[Variant] = &[way("mash"), way("start"), way("confirm"), set("mouse", &[("puae_joyport", "mouse")]), way("roam")];

/// A Famicom Disk System game waits at "set side B" until the disk is taken out, turned and put
/// back (R, L, R, each held 20 frames), and turns it back if done again: one turn, at three
/// moments, as loading takes most of a minute. Start past the title before, then play.
const FDS: &[Variant] = &[
    way("mash"),
    way("start"),
    way("confirm"),
    way("patient"),
    way("down"),
    Variant { script: FDS_FLIP40, ..way("flip40") },
    Variant { script: FDS_FLIP70, ..way("flip70") },
    Variant { script: FDS_FLIP100, ..way("flip100") },
    Variant { script: FDS_CHOOSE, ..way("choose") },
    Variant { script: FDS_REGISTER, ..way("register") },
    Variant { script: FDS_WAIT, ..way("wait") },
];
const FDS_FLIP40: &str = r#"{"seconds":140,"inputs":[[720,"start",8],[1320,"start",8],[1920,"start",8],[2400,"r",20],[2520,"l",20],[2640,"r",20],[4200,"a",8],[4440,"start",8],[4680,"a",8],[4920,"right",8],[5160,"a",8],[5400,"down",8],[5640,"a",8],[5880,"a",8],[6120,"a",8],[6360,"start",8],[6600,"a",8],[6840,"right",8],[7080,"a",8],[7320,"down",8],[7560,"a",8],[7800,"a",8],[8040,"a",8]],"snaps":[4680,5400,6120,6840,7560,8280]}"#;
const FDS_FLIP70: &str = r#"{"seconds":170,"inputs":[[720,"start",8],[1320,"start",8],[1920,"start",8],[2520,"start",8],[3120,"start",8],[3720,"start",8],[4200,"r",20],[4320,"l",20],[4440,"r",20],[6000,"a",8],[6240,"start",8],[6480,"a",8],[6720,"right",8],[6960,"a",8],[7200,"down",8],[7440,"a",8],[7680,"a",8],[7920,"a",8],[8160,"start",8],[8400,"a",8],[8640,"right",8],[8880,"a",8],[9120,"down",8],[9360,"a",8],[9600,"a",8],[9840,"a",8]],"snaps":[6480,7200,7920,8640,9360,10080]}"#;
const FDS_FLIP100: &str = r#"{"seconds":200,"inputs":[[720,"start",8],[1320,"start",8],[1920,"start",8],[2520,"start",8],[3120,"start",8],[3720,"start",8],[4320,"start",8],[4920,"start",8],[5520,"start",8],[6000,"r",20],[6120,"l",20],[6240,"r",20],[7800,"a",8],[8040,"start",8],[8280,"a",8],[8520,"right",8],[8760,"a",8],[9000,"down",8],[9240,"a",8],[9480,"a",8],[9720,"a",8],[9960,"start",8],[10200,"a",8],[10440,"right",8],[10680,"a",8],[10920,"down",8],[11160,"a",8],[11400,"a",8],[11640,"a",8]],"snaps":[8280,9000,9720,10440,11160,11880]}"#;

/// A puzzle that asks for side B behind its title, then takes A, not Start (a pause), to choose
/// its picture (Kineko).
const FDS_CHOOSE: &str = r#"{"seconds":172,"inputs":[[1501,"start",6],[1819,"start",6],[2137,"a",6],[2455,"a",6],[3073,"right",6],[3087,"down",6],[3101,"a",6],[3415,"r",20],[3535,"l",20],[3655,"r",20],[5485,"a",6],[7303,"a",6],[7921,"start",6],[8539,"right",30],[8577,"a",6],[8892,"right",8],[9042,"a",8],[9192,"down",8],[9342,"a",8],[9492,"right",8],[9642,"a",8],[9792,"down",8],[9942,"a",8]],"snaps":[8592,9042,9342,9642,9942]}"#;

/// A game that registers a name (Select moves its menu and fields, A takes) and saves it before
/// it asks for side B (Topple Zip).
const FDS_REGISTER: &str = r#"{"seconds":182,"inputs":[[1603,"start",6],[2521,"select",6],[2599,"a",6],[3013,"a",6],[3229,"a",6],[3283,"select",6],[3331,"right",6],[3367,"right",6],[3403,"right",6],[3439,"right",6],[3475,"a",6],[3511,"a",6],[3565,"down",6],[3601,"down",6],[3637,"down",6],[3673,"down",6],[3709,"down",6],[3745,"down",6],[3781,"down",6],[3817,"down",6],[3853,"right",6],[3889,"right",6],[3925,"right",6],[3961,"a",6],[4879,"a",6],[6997,"a",6],[7615,"start",6],[8533,"a",6],[9451,"r",20],[9571,"l",20],[9691,"r",20],[9771,"right",30],[9891,"a",30],[10011,"left",30],[10131,"a",30],[10251,"up",30],[10371,"a",30]],"snaps":[11496,11700,11898,12120,12396,12696]}"#;

/// A title that asks for side B only once it is up, undone by presses before it: wait, turn,
/// then start (Doremikko).
const FDS_WAIT: &str = r#"{"seconds":118,"inputs":[[2400,"r",20],[2520,"l",20],[2640,"r",20],[5070,"start",8],[5694,"a",8],[6400,"a",8],[6460,"right",8],[6520,"a",8],[6580,"right",8],[6640,"a",8],[6700,"left",8],[6760,"a",8]],"snaps":[6204,6306,6420,6540,6660,6780]}"#;

/// Many Intellivision games wait for both controllers to answer on their keypads (a player and
/// a budget each, then Enter) before the match: Select swaps which one the pad and keys are.
/// "sides" answers for one then the other (Slam Dunk), "swap" starts on the other one, "demo" takes the
/// last choice of a players menu (a computer demo) and "match" goes through a team game's setup.
const INTV: &[Variant] = &[
    way("mash"),
    way("start"),
    way("confirm"),
    way("patient"),
    Variant { script: INTV_SIDES, ..way("sides") },
    Variant { script: INTV_SWAP, ..way("swap") },
    Variant { script: INTV_DEMO, ..way("demo") },
    Variant { script: INTV_MATCH, ..way("match") },
];
const INTV_DEMO: &str = r#"{"seconds":118,"inputs":[[600,"k:5",20],[720,"r2",10],[840,"k:1",20],[960,"r2",10],[1080,"select",10],[1200,"k:5",20],[1320,"r2",10],[1440,"k:1",20],[1560,"r2",10],[2100,"right",60],[2220,"a",10],[2340,"down",60],[2460,"b",10],[2580,"left",60],[2700,"y",10],[2820,"up",60],[2940,"a",10],[3060,"right",60],[3180,"a",10],[3300,"down",60],[3420,"b",10],[3540,"left",60],[3660,"y",10],[3780,"up",60],[3900,"a",10],[4020,"right",60],[4140,"a",10],[4260,"down",60],[4380,"b",10],[4500,"left",60],[4620,"y",10],[4740,"up",60],[4860,"a",10],[4980,"right",60],[5100,"a",10],[5220,"down",60],[5340,"b",10],[5460,"left",60],[5580,"y",10],[5700,"up",60],[5820,"a",10],[5940,"right",60],[6060,"a",10],[6180,"down",60],[6300,"b",10],[6420,"left",60],[6540,"y",10],[6660,"up",60],[6780,"a",10]],"snaps":[2100,2700,3300,3900,4500,5100,5700,6300,6900]}"#;
const INTV_MATCH: &str = r#"{"seconds":170,"inputs":[[600,"k:1",20],[800,"k:2",20],[1000,"select",10],[1200,"k:2",20],[1400,"r2",10],[1600,"k:1",20],[1800,"r2",10],[2000,"select",10],[2200,"k:1",20],[2400,"r2",10],[2600,"k:2",20],[2800,"r2",10],[3000,"r2",10],[3200,"r2",10],[3400,"select",10],[3600,"k:2",20],[3800,"r2",10],[4000,"select",10],[4200,"k:2",20],[4400,"r2",10],[4600,"r2",10],[5220,"right",60],[5340,"a",10],[5460,"down",60],[5580,"b",10],[5700,"left",60],[5820,"y",10],[5940,"up",60],[6060,"a",10],[6180,"right",60],[6300,"a",10],[6420,"down",60],[6540,"b",10],[6660,"left",60],[6780,"y",10],[6900,"up",60],[7020,"a",10],[7140,"right",60],[7260,"a",10],[7380,"down",60],[7500,"b",10],[7620,"left",60],[7740,"y",10],[7860,"up",60],[7980,"a",10],[8100,"right",60],[8220,"a",10],[8340,"down",60],[8460,"b",10],[8580,"left",60],[8700,"y",10],[8820,"up",60],[8940,"a",10],[9060,"right",60],[9180,"a",10],[9300,"down",60],[9420,"b",10],[9540,"left",60],[9660,"y",10],[9780,"up",60],[9900,"a",10]],"snaps":[5220,5820,6420,7020,7620,8220,8820,9420,10020]}"#;
const INTV_SIDES: &str = r#"{"seconds":122,"inputs":[[600,"k:1",20],[690,"k:1",20],[780,"r2",10],[870,"select",10],[960,"k:1",20],[1050,"k:1",20],[1140,"r2",10],[1230,"select",10],[1320,"k:2",20],[1410,"r2",10],[1500,"r2",10],[1590,"select",10],[1680,"r2",10],[1770,"select",10],[1860,"k:1",20],[1950,"r2",10],[2340,"right",60],[2460,"a",10],[2580,"down",60],[2700,"b",10],[2820,"left",60],[2940,"y",10],[3060,"up",60],[3180,"a",10],[3300,"right",60],[3420,"a",10],[3540,"down",60],[3660,"b",10],[3780,"left",60],[3900,"y",10],[4020,"up",60],[4140,"a",10],[4260,"right",60],[4380,"a",10],[4500,"down",60],[4620,"b",10],[4740,"left",60],[4860,"y",10],[4980,"up",60],[5100,"a",10],[5220,"right",60],[5340,"a",10],[5460,"down",60],[5580,"b",10],[5700,"left",60],[5820,"y",10],[5940,"up",60],[6060,"a",10],[6180,"right",60],[6300,"a",10],[6420,"down",60],[6540,"b",10],[6660,"left",60],[6780,"y",10],[6900,"up",60],[7020,"a",10]],"snaps":[2940,3540,4140,4740,5340,5940,6540,7140]}"#;
const INTV_SWAP: &str = r#"{"seconds":123,"inputs":[[600,"select",10],[690,"k:1",20],[780,"k:1",20],[870,"r2",10],[960,"select",10],[1050,"k:1",20],[1140,"k:1",20],[1230,"r2",10],[1320,"select",10],[1410,"k:2",20],[1500,"r2",10],[1590,"r2",10],[1680,"select",10],[1770,"r2",10],[1860,"select",10],[1950,"k:1",20],[2040,"r2",10],[2430,"right",60],[2550,"a",10],[2670,"down",60],[2790,"b",10],[2910,"left",60],[3030,"y",10],[3150,"up",60],[3270,"a",10],[3390,"right",60],[3510,"a",10],[3630,"down",60],[3750,"b",10],[3870,"left",60],[3990,"y",10],[4110,"up",60],[4230,"a",10],[4350,"right",60],[4470,"a",10],[4590,"down",60],[4710,"b",10],[4830,"left",60],[4950,"y",10],[5070,"up",60],[5190,"a",10],[5310,"right",60],[5430,"a",10],[5550,"down",60],[5670,"b",10],[5790,"left",60],[5910,"y",10],[6030,"up",60],[6150,"a",10],[6270,"right",60],[6390,"a",10],[6510,"down",60],[6630,"b",10],[6750,"left",60],[6870,"y",10],[6990,"up",60],[7110,"a",10]],"snaps":[3030,3630,4230,4830,5430,6030,6630,7230]}"#;

/// An Atari 2600 cart for the keypad (Alpha Beam, Cookie Monster Munch) starts only on the
/// console's Reset, which is on L3 while a keypad is in the port (cores/patches/stella2014), and
/// then moves by its keys. On a joystick cart L3 is the colour switch, already on colour.
const A2600: &[Variant] =
    &[way("mash"), way("start"), way("confirm"), way("patient"), way("down"), Variant { script: A2600_KEYPAD, ..way("keypad") }];
const A2600_KEYPAD: &str = r#"{"seconds":75,"inputs":[[240,"l3",10],[420,"x",30],[570,"r",30],[720,"down",30],[870,"up",30],[1020,"y",30],[1170,"right",30],[1320,"l",30],[1470,"left",30],[1620,"b",30],[1770,"x",30],[1920,"r",30],[2070,"down",30],[2220,"up",30],[2370,"y",30],[2520,"right",30],[2670,"l",30],[2820,"left",30],[2970,"b",30],[3120,"x",30],[3270,"r",30],[3420,"down",30],[3570,"up",30],[3720,"y",30],[3870,"right",30],[4020,"l",30],[4170,"left",30],[4320,"b",30]],"snaps":[600,1200,1800,2400,3000,3600,4200]}"#;

/// Some Videopac+ cartridges first ask for the language and a game number on the keyboard
/// ("M/J ?", then "0-4/9 ?"), then move on the joystick (Verkehrsspiele).
const VIDEOPAC: &[Variant] =
    &[way("mash"), way("start"), way("confirm"), way("patient"), way("down"), Variant { script: VIDEOPAC_ASKS, ..way("asks") }];
const VIDEOPAC_ASKS: &str = r#"{"seconds":63,"inputs":[[420,"k:j",20],[640,"k:1",20],[900,"up",40],[990,"right",40],[1080,"a",10],[1170,"up",40],[1260,"left",40],[1350,"a",10],[1440,"up",40],[1530,"right",40],[1620,"a",10],[1710,"up",40],[1800,"left",40],[1890,"a",10],[1980,"up",40],[2070,"right",40],[2160,"a",10],[2250,"up",40],[2340,"left",40],[2430,"a",10],[2520,"up",40],[2610,"right",40],[2700,"a",10],[2790,"up",40],[2880,"left",40],[2970,"a",10],[3060,"up",40],[3150,"right",40],[3240,"a",10],[3330,"up",40],[3420,"left",40],[3510,"a",10]],"snaps":[1350,1800,2250,2700,3150,3600]}"#;

/// An arcade mahjong board takes no joystick: its panel is keys A to N, one a tile in the hand,
/// which also pick the opponent. Coin, Start, then each key in turn.
const ARCADE: &[Variant] = &[
    way("mash"),
    way("start"),
    way("confirm"),
    way("patient"),
    way("down"),
    way("talk"),
    Variant { script: ARCADE_MAHJONG, ..way("mahjong") },
];
const ARCADE_MAHJONG: &str = r#"{"seconds":128,"inputs":[[300,"select",6],[360,"select",6],[460,"start",6],[600,"k:a",6],[650,"k:b",6],[700,"k:c",6],[750,"k:d",6],[800,"k:e",6],[850,"k:f",6],[900,"k:g",6],[950,"k:h",6],[1000,"k:i",6],[1050,"k:j",6],[1100,"k:k",6],[1150,"k:l",6],[1200,"k:m",6],[1250,"k:n",6],[1300,"select",6],[1320,"start",6],[1360,"k:a",6],[1410,"k:b",6],[1460,"k:c",6],[1510,"k:d",6],[1560,"k:e",6],[1610,"k:f",6],[1660,"k:g",6],[1710,"k:h",6],[1760,"k:i",6],[1810,"k:j",6],[1860,"k:k",6],[1910,"k:l",6],[1960,"k:m",6],[2010,"k:n",6],[2060,"select",6],[2080,"start",6],[2120,"k:a",6],[2170,"k:b",6],[2220,"k:c",6],[2270,"k:d",6],[2320,"k:e",6],[2370,"k:f",6],[2420,"k:g",6],[2470,"k:h",6],[2520,"k:i",6],[2570,"k:j",6],[2620,"k:k",6],[2670,"k:l",6],[2720,"k:m",6],[2770,"k:n",6],[2820,"select",6],[2840,"start",6],[2880,"k:a",6],[2930,"k:b",6],[2980,"k:c",6],[3030,"k:d",6],[3080,"k:e",6],[3130,"k:f",6],[3180,"k:g",6],[3230,"k:h",6],[3280,"k:i",6],[3330,"k:j",6],[3380,"k:k",6],[3430,"k:l",6],[3480,"k:m",6],[3530,"k:n",6],[3580,"select",6],[3600,"start",6],[3640,"k:a",6],[3690,"k:b",6],[3740,"k:c",6],[3790,"k:d",6],[3840,"k:e",6],[3890,"k:f",6],[3940,"k:g",6],[3990,"k:h",6],[4040,"k:i",6],[4090,"k:j",6],[4140,"k:k",6],[4190,"k:l",6],[4240,"k:m",6],[4290,"k:n",6],[4340,"select",6],[4360,"start",6],[4400,"k:a",6],[4450,"k:b",6],[4500,"k:c",6],[4550,"k:d",6],[4600,"k:e",6],[4650,"k:f",6],[4700,"k:g",6],[4750,"k:h",6],[4800,"k:i",6],[4850,"k:j",6],[4900,"k:k",6],[4950,"k:l",6],[5000,"k:m",6],[5050,"k:n",6],[5100,"select",6],[5120,"start",6],[5160,"k:a",6],[5210,"k:b",6],[5260,"k:c",6],[5310,"k:d",6],[5360,"k:e",6],[5410,"k:f",6],[5460,"k:g",6],[5510,"k:h",6],[5560,"k:i",6],[5610,"k:j",6],[5660,"k:k",6],[5710,"k:l",6],[5760,"k:m",6],[5810,"k:n",6],[5860,"select",6],[5880,"start",6],[5920,"k:a",6],[5970,"k:b",6],[6020,"k:c",6],[6070,"k:d",6],[6120,"k:e",6],[6170,"k:f",6],[6220,"k:g",6],[6270,"k:h",6],[6320,"k:i",6],[6370,"k:j",6],[6420,"k:k",6],[6470,"k:l",6],[6520,"k:m",6],[6570,"k:n",6],[6620,"select",6],[6640,"start",6],[6680,"k:a",6],[6730,"k:b",6],[6780,"k:c",6],[6830,"k:d",6],[6880,"k:e",6],[6930,"k:f",6],[6980,"k:g",6],[7030,"k:h",6],[7080,"k:i",6],[7130,"k:j",6],[7180,"k:k",6],[7230,"k:l",6],[7280,"k:m",6],[7330,"k:n",6],[7380,"select",6],[7400,"start",6]],"snaps":[1800,2700,3600,4500,5400,6300,7200]}"#;

/// An Amiga game is captured on an A500 with 512 KB of chip RAM. Many later ones want 1 MB or
/// more and stop at their crack intro or say so (Rise of the Robots): the rules and the presses
/// again with 2 MB.
const AMIGA: &[Variant] = &[set("chip", &[("puae_chipmem_size", "4")])];

/// The ways tried for a system, in order; none for a system without any.
pub fn variants(system: &str) -> &'static [Variant] {
    match system {
        "a2600" => A2600,
        "amiga" => AMIGA,
        "apple2" => APPLE2,
        "arcade" => ARCADE,
        "c64" => C64,
        "cdtv" => CDTV,
        "fds" => FDS,
        "intv" => INTV,
        "videopac" => VIDEOPAC,
        "zx" => ZX,
        "msx" => MSX1,
        "msx2" | "msx2p" | "msxtr" => MSX,
        "snes" => SNES,
        "md" => MEGA_DRIVE,
        "naomi" | "naomi2" | "atomiswave" | "systemsp" | "model2" | "model3" | "aleck64" => BOARD,
        "triforce" => TRIFORCE,
        _ => match systems::get(system) {
            Some(s) if s.search && s.accept_button.is_some() => PAD_ACCEPT,
            Some(s) if s.search => PAD,
            _ => &[],
        },
    }
}

pub struct Options {
    pub work: PathBuf,
    /// Where the new takes, their frames and formulas are staged.
    pub out: PathBuf,
    pub system: String,
    pub cores: PathBuf,
    /// Only these dumps; all with a report when empty.
    pub only: BTreeSet<String>,
    pub skip: BTreeSet<String>,
    /// Only these variants; all the system's when empty.
    pub variants: BTreeSet<String>,
    /// hashes.jsonl files saying where each dump is.
    pub hashes: Vec<PathBuf>,
    /// Paths below the first are below the second here.
    pub under: Option<(String, String)>,
    pub jobs: usize,
    pub day: String,
}

/// What a run did: dumps tried, dumps that gained pictures, new pictures.
#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub tried: usize,
    pub rescued: usize,
    pub added: usize,
}

/// The search's list of dumps done, one a line, so a stopped run goes on where it was.
pub fn list_path(out: &Path, system: &str) -> PathBuf {
    out.join(format!("search-{system}.tsv"))
}

const HEADER: &str = "# sha1\tvariants\tnew title\tnew gameplay\ttried\tday";

struct Library {
    paths: HashMap<String, String>,
    /// A dump's disks or tape sides in order, itself first, when it has more than one.
    sides: HashMap<String, Vec<String>>,
}

/// Where each dump is, by sha1, from hashes.jsonl files; paths below `under`'s first are below
/// its second here. A dump listed at several paths (a library scanned from two mounts) is at
/// the first that is there.
pub fn files(lists: &[PathBuf], under: Option<&(String, String)>) -> Result<HashMap<String, String>, String> {
    let mut paths = HashMap::new();
    for list in lists {
        let text = std::fs::read_to_string(list).map_err(|e| format!("{}: {e}", list.display()))?;
        for l in text.lines() {
            let Ok(h) = serde_json::from_str::<Value>(l) else { continue };
            if let (Some(sha1), Some(path)) = (h["sha1"].as_str(), h["path"].as_str()) {
                let path = match under {
                    Some((from, to)) if path.starts_with(from.as_str()) => format!("{to}{}", &path[from.len()..]),
                    _ => path.to_string(),
                };
                let at = paths.entry(sha1.to_string()).or_insert_with(|| path.clone());
                if !Path::new(at).exists() && Path::new(&path).exists() {
                    *at = path;
                }
            }
        }
    }
    Ok(paths)
}

fn library_of(o: &Options) -> Result<Library, String> {
    let lists = if o.hashes.is_empty() { vec![o.work.join("hashes.jsonl")] } else { o.hashes.clone() };
    let paths = files(&lists, o.under.as_ref())?;
    let mut sides = HashMap::new();
    let at: HashMap<&str, &String> = paths.iter().map(|(s, p)| (p.as_str(), s)).collect();
    let mut all: Vec<String> = paths.values().cloned().collect();
    all.sort();
    let numbered = if o.system == "c64" { library::numbered_sets(&all) } else { Vec::new() };
    for set in numbered.into_iter().chain(library::sets(&all)) {
        let disks: Vec<String> = set.iter().filter_map(|p| at.get(p.to_str()?).map(|s| (*s).clone())).collect();
        if disks.len() == set.len() && disks.len() > 1 {
            sides.insert(disks[0].clone(), disks);
        }
    }
    for play in games::read_file(&o.work, &o.system)?.unwrap_or_default() {
        if play.sha1s.len() > 1 {
            sides.insert(play.sha1s[0].clone(), play.sha1s);
        }
    }
    Ok(Library { paths, sides })
}

/// Every dump of a system with a report in the work folder.
fn captured(work: &Path, system: &str) -> Vec<String> {
    let mut out = Vec::new();
    for folder in std::fs::read_dir(work.join("takes").join(system)).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(folder.path()).into_iter().flatten().flatten() {
            if let Some(sha1) = f.file_name().to_str().and_then(|n| n.strip_suffix(".json")) {
                out.push(sha1.to_string());
            }
        }
    }
    out.sort();
    out
}

/// What a game has: its picks, as the gallery shows them.
fn has(report: Option<&Value>, marks: &[Verdict]) -> gallery::Picks {
    let slim = report.filter(|r| r["ok"] == true).and_then(|r| serde_json::from_value::<SlimReport>(r.clone()).ok());
    match slim {
        Some(r) => gallery::picks(&r, marks),
        None => gallery::Picks { need_title: true, need_play: true, ..gallery::Picks::default() },
    }
}

/// The C64's screen inside its border, which a PAL and an NTSC machine both show.
const C64_SCREEN: (usize, usize) = (320, 200);
/// Rows it is tried up and down by: their frames don't centre it alike.
const SHIFTS: std::ops::RangeInclusive<isize> = -3..=3;

/// A picture as the search compares it: its signature, and for a C64 its screen's, also a few
/// rows up and down. The first is the unshifted one.
struct Look(Vec<Vec<u32>>);

fn look(path: &Path, system: &System, palette: &mut Palette) -> Option<Look> {
    if system.id != "c64" {
        return more::png_signature(path, system, palette).map(|s| Look(vec![s]));
    }
    let (w, h, px) = crate::dev::read_png(&std::fs::read(path).ok()?).ok()?;
    let (cw, ch) = (C64_SCREEN.0.min(w), C64_SCREEN.1.min(h));
    let mid = ((h - ch) / 2) as isize;
    let shifts = std::iter::once(0).chain(SHIFTS.filter(|&d| d != 0));
    let sig = |dy: isize| {
        let y0 = (mid + dy).clamp(0, (h - ch) as isize) as usize;
        let sub: Vec<u32> = (y0..y0 + ch).flat_map(|y| px[y * w + (w - cw) / 2..][..cw].iter().copied()).collect();
        pixels::signature(&sub, cw, ch, palette, pixels::SIG)
    };
    Some(Look(shifts.map(sig).collect()))
}

/// The signatures of the pictures in a folder.
fn pictures(folder: &Path, system: &System, palette: &mut Palette) -> Vec<Look> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "png"))
        .filter_map(|f| look(&f.path(), system, palette))
        .collect()
}

/// Whether a picture is as far from each of `refs` as two picks must be, and on a C64 not only
/// for its colours or where its border starts.
fn new_to(new: &Look, refs: &[Look], recolour: bool) -> bool {
    refs.iter().filter_map(|r| r.0.first()).all(|old| {
        new.0.iter().all(|sig| {
            takes::apart(sig, old) >= takes::VARIETY && (!recolour || takes::apart(&takes::recoloured(sig, old), old) >= takes::VARIETY)
        })
    })
}

/// Add takes and their frame rows to a report, each ranked after those of its kind. Takes it
/// already has are left out; returns how many were added.
pub fn add(report: &mut Value, new_takes: &[Value], new_frames: &[Value]) -> usize {
    let mut all = report["takes"].as_array().cloned().unwrap_or_default();
    let mut frames = report["frames"].as_array().cloned().unwrap_or_default();
    let mut added = 0;
    for t in new_takes {
        if all.iter().any(|x| x["kind"] == t["kind"] && x["take"] == t["take"]) {
            continue;
        }
        let rank = all.iter().filter(|x| x["kind"] == t["kind"]).count() + 1;
        let mut t = t.clone();
        t["rank"] = rank.into();
        if let Some(f) = new_frames.iter().find(|f| f["take"] == t["take"] && !frames.iter().any(|x| x["take"] == f["take"])) {
            let mut f = f.clone();
            f["kind"] = t["kind"].clone();
            f["rank"] = rank.into();
            frames.push(f);
        }
        all.push(t);
        added += 1;
    }
    report["takes"] = all.into();
    report["frames"] = frames.into();
    added
}

struct Found {
    variants: Vec<&'static str>,
    tried: Vec<&'static str>,
    takes: Vec<Value>,
    frames: Vec<Value>,
    /// The first walk that gave something, for a dump with no good report of its own.
    base: Option<Value>,
}

impl Found {
    fn count(&self, kind: &str) -> usize {
        self.takes.iter().filter(|t| t["kind"] == kind).count()
    }

    /// With `titled` a game without a title isn't done until a way gives one.
    fn enough(&self, has: &gallery::Picks, titled: bool) -> bool {
        let title = !titled || !has.need_title || self.count("title") > 0;
        let new = self.count("snap");
        title && (new >= PLENTY || (new > 0 && has.play.len() + new >= WANT))
    }
}

/// Whether a report holds a page of an adventure's (pick/explore.rs, `typed`).
fn typed(report: &Value) -> bool {
    ["takes", "rejects"].iter().flat_map(|k| report[*k].as_array().into_iter().flatten()).any(|t| t["facts"]["typed"] == true)
}

struct Search<'a> {
    o: &'a Options,
    system: &'static System,
    core: PathBuf,
    lib: Library,
    screens: Option<PathBuf>,
    tmp: PathBuf,
}

impl Search<'_> {
    /// Try one dump every way there is until it has enough.
    fn dump(&self, sha1: &str, live: Option<&Value>, have: &gallery::Picks) -> Result<Found, String> {
        let path = self.lib.paths.get(sha1).ok_or("no file in hashes.jsonl")?;
        let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let sides = self.lib.sides.get(sha1);
        let mut palette = Palette::default();
        let mut refs = pictures(&self.o.work.join("frames").join(&self.o.system).join(sha1), self.system, &mut palette);
        let stage = self.o.out.join("frames").join(&self.o.system).join(sha1);
        let mut found = Found { variants: Vec::new(), tried: Vec::new(), takes: Vec::new(), frames: Vec::new(), base: None };
        // A game's own script (docs/hand.md) goes first, and adds its pictures to what the
        // game has where a capture of it would take their place.
        let own = self.o.work.join("scripts").join(&self.o.system).join(format!("{sha1}.json"));
        let own = std::fs::read_to_string(own).ok();
        let hand = own.as_ref().map(|_| way("hand"));
        for v in hand.iter().chain(variants(&self.o.system)) {
            let text = own.as_deref().filter(|_| v.name == "hand");
            if !self.o.variants.is_empty() && !self.o.variants.contains(v.name) {
                continue;
            }
            if !v.only.is_empty() && !v.only.contains(&ext.as_str()) {
                continue;
            }
            // Only an adventure the capture typed at before has more pages to type for.
            if v.name == "type" && !live.is_some_and(typed) {
                continue;
            }
            // Its sides are in already when its report's recipe names them.
            if v.sides && (sides.is_none() || live.is_some_and(|r| r["recipe"]["disks"].is_array())) {
                continue;
            }
            found.tried.push(v.name);
            // A script that swaps disks ("d:2") has them all in.
            let swaps = text.is_some_and(|t| t.contains("\"d:"));
            // An Amiga game's other disks are in on every way, as in its capture.
            let rom = match sides.filter(|_| v.sides || swaps || self.system.id == "amiga") {
                Some(disks) => self.playlist(sha1, disks)?,
                None => PathBuf::from(path),
            };
            let out = self.tmp.join(format!("{sha1}-{}", v.name));
            let got = self.walk(v, text.unwrap_or(v.script), &rom, &out)?;
            // A file that isn't there is no search of the game, and a hand script that failed
            // is something to mend: say so, not "none".
            if got["ok"] != true && (v.name == "hand" || got["error"] == "unreadable") {
                let why = |k: &str| got[k].as_str().unwrap_or("").to_string();
                return Err(format!("{}: {} {}", rom.display(), why("error"), why("detail")));
            }
            if got["ok"] == true {
                self.keep(v, &got, &out, &stage, have, &mut refs, &mut palette, &mut found)?;
            }
            let _ = std::fs::remove_dir_all(&out);
            // A way of pressing through looks only for play, and a menu over a moving background
            // passes for it: one way's pictures aren't enough, a second is asked for too.
            let pad = v.controls.is_none() && way_of(v.name).is_some();
            if found.enough(have, !pad) && (!pad || found.variants.len() > 1) {
                break;
            }
        }
        Ok(found)
    }

    fn walk(&self, v: &Variant, text: &str, rom: &Path, out: &Path) -> Result<Value, String> {
        let options: serde_json::Map<String, Value> = v.options.iter().map(|&(k, x)| (k.to_string(), x.into())).collect();
        let mut script = match text {
            "" => json!({"options": options}),
            text => serde_json::from_str(text).map_err(|e| e.to_string())?,
        };
        if let Some(c) = v.controls {
            script["controls"] = c.into();
        }
        let script = run::read_script(&script)?;
        let core = match script.core.as_deref() {
            Some(named) if self.system.alternates.contains(&named) => self.o.cores.join(format!("{named}_libretro.so")),
            Some(named) => return Err(format!("no {} runs {named}", self.system.name)),
            None => self.core.clone(),
        };
        // A variant with controls is a script's run, whatever its name ("keys" is both).
        if let Some(way) = way_of(v.name).filter(|_| v.controls.is_none()) {
            let pins = (!v.options.is_empty() || !v.script.is_empty()).then_some(script);
            return Ok(pick::advance_capture(&core, rom, out, self.system, way, pins, self.screens.as_deref()));
        }
        // A script says how long it runs: a hand script's pictures may be far past the system's.
        let seconds = if v.name == "slow-tape" { SLOW_TAPE } else { script.seconds.unwrap_or(self.system.seconds) };
        Ok(run::capture(
            &core,
            rom,
            out,
            Some(self.system.id),
            seconds,
            &[],
            Some(&script),
            text.is_empty() && walk::walk_of(self.system.id).is_some(),
            None,
            self.screens.as_deref(),
            None,
        ))
    }

    /// A game's disks or tape sides as a playlist.
    fn playlist(&self, sha1: &str, disks: &[String]) -> Result<PathBuf, String> {
        let mut lines = Vec::new();
        for d in disks {
            let p = self.lib.paths.get(d).ok_or_else(|| format!("no file for disk {d}"))?;
            lines.push(std::fs::canonicalize(p).map_or_else(|_| p.clone(), |p| p.display().to_string()));
        }
        let list = self.tmp.join(format!("{sha1}.m3u"));
        std::fs::write(&list, lines.join("\n") + "\n").map_err(|e| e.to_string())?;
        Ok(list)
    }

    /// The takes of a walk that are new to the game, each with its recipe.
    #[allow(clippy::too_many_arguments)]
    fn keep(
        &self,
        v: &Variant,
        got: &Value,
        out: &Path,
        stage: &Path,
        have: &gallery::Picks,
        refs: &mut Vec<Look>,
        palette: &mut Palette,
        found: &mut Found,
    ) -> Result<(), String> {
        for t in got["takes"].as_array().into_iter().flatten() {
            let (Some(kind), Some(take)) = (t["kind"].as_str(), t["take"].as_str()) else { continue };
            // One title is wanted, and only by a game without.
            if kind == "title" && (!have.need_title || found.count("title") > 0) {
                continue;
            }
            let png = format!("{take}.png");
            let Some(sig) = look(&out.join(&png), self.system, palette) else { continue };
            // A hand script's frames were chosen by eye: two boards or two maps that look alike
            // are still two pictures. The same picture twice is the same take, added once.
            if v.name != "hand" && !new_to(&sig, refs, self.system.id == "c64") {
                continue;
            }
            let Some(recipe) = run::take_recipe(got, t) else { continue };
            std::fs::create_dir_all(stage).map_err(|e| e.to_string())?;
            std::fs::copy(out.join(&png), stage.join(&png)).map_err(|e| e.to_string())?;
            refs.push(sig);
            let mut t = t.clone();
            t["line"] = format!("search-{}", v.name).into();
            t["how"] = "search".into();
            t["recipe"] = recipe;
            found.frames.extend(got["frames"].as_array().into_iter().flatten().find(|f| f["take"] == take).cloned());
            found.takes.push(t);
            if !found.variants.contains(&v.name) {
                found.variants.push(v.name);
            }
            found.base.get_or_insert_with(|| got.clone());
        }
        Ok(())
    }

    /// Stage what was found: the report with the new takes, and the dump's formula.
    fn stage(&self, sha1: &str, live: Option<&Value>, have: &gallery::Picks, found: &Found) -> Result<(), String> {
        let mut report = match live.filter(|r| r["ok"] == true) {
            Some(r) => r.clone(),
            None => {
                let mut r = found.base.clone().ok_or("nothing found")?;
                r["takes"] = json!([]);
                r["rejects"] = json!([]);
                r["frames"] = json!([]);
                r
            }
        };
        add(&mut report, &found.takes, &found.frames);
        let mut picks: Vec<(String, String)> = have.title.iter().map(|t| ("title".into(), t.clone())).collect();
        picks.extend(have.play.iter().map(|t| ("snap".into(), t.clone())));
        let word = |t: &Value, k: &str| t[k].as_str().unwrap_or("").to_string();
        picks.extend(found.takes.iter().map(|t| (word(t, "kind"), word(t, "take"))));
        let (formula, _) = formula::export(self.system, sha1, std::slice::from_ref(&report), &picks, &self.o.day);
        if let Some(f) = formula {
            formula::write(&self.o.out, &f).map_err(|e| e.to_string())?;
        }
        batch::save_report(&self.o.out, &report).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Search for more pictures of a system's games, staging them under `o.out`.
pub fn run(o: &Options, out: &mut (dyn Write + Send)) -> Result<Summary, String> {
    let system = systems::get(&o.system).ok_or_else(|| format!("unknown system {}", o.system))?;
    if variants(&o.system).is_empty() {
        return Err(format!("no ways to try for {}", o.system));
    }
    let abs = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    std::fs::create_dir_all(&o.out).map_err(|e| format!("{}: {e}", o.out.display()))?;
    if abs(&o.out) == abs(&o.work) {
        return Err("--out must be a staging folder, not the work folder".into());
    }
    let core = o.cores.join(format!("{}_libretro.so", system.core));
    if !core.is_file() {
        return Err(format!("missing core {}", core.display()));
    }
    let list = list_path(&o.out, &o.system);
    let done: BTreeSet<String> = std::fs::read_to_string(&list)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split('\t').next().map(String::from))
        .collect();
    let excluded = exclude::set(&o.work);
    let complete = complete::set(&o.work);
    let marks = formula::marked(&o.work, Some(&o.system))?;
    let only = if o.only.is_empty() {
        let later = games::later_reports(&o.work, &o.system);
        captured(&o.work, &o.system).into_iter().filter(|s| !later.contains(s)).collect::<Vec<String>>()
    } else {
        o.only.iter().cloned().collect()
    };
    let todo: Vec<String> = only
        .into_iter()
        .filter(|s| !done.contains(s) && !o.skip.contains(s) && !excluded.contains(s))
        .filter(|s| !complete.contains(&(o.system.clone(), s.clone())))
        .collect();
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&list).map_err(|e| e.to_string())?;
    if done.is_empty() {
        writeln!(file, "{HEADER}").map_err(|e| e.to_string())?;
    }
    let tmp = run::temp_dir("picture-disc-search-").map_err(|e| e.to_string())?;
    let search = Search {
        o,
        system,
        core: abs(&core),
        lib: library_of(o)?,
        screens: Some(o.work.join("screens").join(format!("{}.tsv", o.system))).filter(|p| p.is_file()),
        tmp: tmp.clone(),
    };
    let next = AtomicUsize::new(0);
    let state = Mutex::new((Summary::default(), file, out));
    std::thread::scope(|s| {
        for _ in 0..o.jobs.max(1) {
            s.spawn(|| {
                while let Some(sha1) = todo.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let live = batch::read_report(&o.work, &o.system, sha1);
                    let mine = marks.get(&(o.system.clone(), sha1.clone())).map_or(&[][..], Vec::as_slice);
                    let have = has(live.as_ref(), mine);
                    if !have.need_title && !have.need_play && have.play.len() >= WANT {
                        continue;
                    }
                    let result = search.dump(sha1, live.as_ref(), &have).and_then(|found| {
                        if !found.takes.is_empty() {
                            search.stage(sha1, live.as_ref(), &have, &found)?;
                        }
                        Ok(found)
                    });
                    let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                    st.0.tried += 1;
                    let line = match result {
                        Ok(f) => {
                            st.0.rescued += usize::from(!f.takes.is_empty());
                            st.0.added += f.takes.len();
                            let none = if f.variants.is_empty() { "none".into() } else { f.variants.join(",") };
                            format!("{sha1}\t{none}\t{}\t{}\t{}\t{}", f.count("title"), f.count("snap"), f.tried.join(","), o.day)
                        }
                        Err(e) => format!("{sha1}\terror: {}\t0\t0\t\t{}", e.replace(['\t', '\n'], " "), o.day),
                    };
                    let _ = writeln!(st.1, "{line}");
                    let (tried, rescued) = (st.0.tried, st.0.rescued);
                    let _ = writeln!(st.2, "{tried}/{}\t{rescued} rescued\t{line}", todo.len());
                    let _ = st.2.flush();
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(state.into_inner().unwrap_or_else(|e| e.into_inner()).0)
}

/// Add a staged search's takes to the work folder: each report's earlier form is kept under the
/// stage's `before`, the frames are copied, and the formula written before the report, so a batch
/// reads it as captured. Returns the dumps and takes added.
pub fn apply(stage: &Path, work: &Path, system: &str) -> Result<(usize, usize), String> {
    let list = list_path(stage, system);
    let text = std::fs::read_to_string(&list).map_err(|e| format!("{}: {e}", list.display()))?;
    let excluded = exclude::set(work);
    let (mut dumps, mut added) = (0, 0);
    let mut seen = BTreeSet::new();
    for l in text.lines().filter(|l| !l.starts_with('#')) {
        let cells: Vec<&str> = l.split('\t').collect();
        let [sha1, _, title, snaps, ..] = cells[..] else { continue };
        if (title != "0" || snaps != "0") && !excluded.contains(sha1) {
            seen.insert(sha1.to_string());
        }
    }
    for sha1 in &seen {
        let Some(staged) = batch::read_report(stage, system, sha1) else { continue };
        let new: Vec<Value> = staged["takes"].as_array().into_iter().flatten().filter(|t| t["how"] == "search").cloned().collect();
        let rows = staged["frames"].as_array().cloned().unwrap_or_default();
        let live = batch::read_report(work, system, sha1);
        let before = batch::report_path(&stage.join("before"), system, sha1);
        if let Some(live) = live.as_ref().filter(|_| !before.is_file()) {
            batch::save_report(&stage.join("before"), live).map_err(|e| e.to_string())?;
        }
        let folder = work.join("frames").join(system).join(sha1);
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        for t in &new {
            let png = format!("{}.png", t["take"].as_str().unwrap_or(""));
            let from = stage.join("frames").join(system).join(sha1).join(&png);
            // The report may carry an earlier search's takes, whose frames are already there.
            if !from.is_file() && folder.join(&png).is_file() {
                continue;
            }
            std::fs::copy(from, folder.join(&png)).map_err(|e| format!("{sha1} {png}: {e}"))?;
        }
        // A dump with no good report of its own takes the staged one whole.
        let (report, n) = match live.filter(|r| r["ok"] == true) {
            Some(mut report) => {
                let n = add(&mut report, &new, &rows);
                (report, n)
            }
            None => (staged, new.len()),
        };
        let formula_file = formula::path(stage, system, sha1);
        if formula_file.is_file() {
            formula::write(work, &formula::read(&formula_file)?).map_err(|e| e.to_string())?;
        }
        batch::save_report(work, &report).map_err(|e| e.to_string())?;
        dumps += 1;
        added += n;
    }
    Ok((dumps, added))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dump_listed_twice_is_at_the_path_that_is_there() {
        let tmp = run::temp_dir("picture-disc-test-").unwrap();
        let (there, gone) = (tmp.join("disk.adf"), tmp.join("gone/disk.adf"));
        std::fs::write(&there, "").unwrap();
        let line = |p: &Path| json!({"sha1": "ab", "path": p}).to_string();
        std::fs::write(tmp.join("hashes.jsonl"), format!("{}\n{}\n", line(&gone), line(&there))).unwrap();
        let paths = files(&[tmp.join("hashes.jsonl")], None).unwrap();
        assert_eq!(paths["ab"], there.display().to_string());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_report_an_earlier_search_added_to_applies_again() {
        let tmp = run::temp_dir("picture-disc-test-").unwrap();
        let (stage, work) = (tmp.join("stage"), tmp.join("work"));
        let take = |t: &str| json!({"kind": "snap", "take": t, "how": "search"});
        let report = json!({"ok": true, "system": "msx", "sha1": "ab", "takes": [take("old"), take("new")], "frames": []});
        batch::save_report(&stage, &report).unwrap();
        for (root, name) in [(&work, "old"), (&stage, "new")] {
            let folder = root.join("frames/msx/ab");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(format!("{name}.png")), name).unwrap();
        }
        std::fs::write(list_path(&stage, "msx"), "ab\tkeys\t0\t1\tkeys\tday\n").unwrap();
        assert_eq!(apply(&stage, &work, "msx").unwrap(), (1, 2));
        assert!(work.join("frames/msx/ab/new.png").is_file());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn every_way_names_a_scheme_that_is_there() {
        for system in ["c64", "zx"] {
            for v in variants(system) {
                assert!(v.controls.is_none_or(|c| systems::controls(system, c).is_some()), "{system} {}", v.name);
            }
        }
        assert!(variants("dos").is_empty());
    }

    // MSX games stop at menus that only take keys: each variant named for them must press them.
    #[test]
    fn a_variant_named_for_keys_presses_them() {
        for system in ["msx", "msx2"] {
            let keyed: Vec<&str> =
                variants(system).iter().filter(|v| way_of(v.name).is_some_and(|w| w.name == "keys")).map(|v| v.name).collect();
            assert!(keyed.contains(&"keys") && keyed.contains(&"ctrl-keys"), "{system} {keyed:?}");
        }
        let presses = pick::presses(way_of("ctrl-keys").expect("way"), systems::get("msx").expect("system"), 600);
        assert_eq!(presses[0].buttons, "k:1");
    }

    #[test]
    fn the_same_screen_in_other_shades_is_not_new() {
        let old = vec![0, 0, 0, 0, 1, 1, 2, 2];
        let shades = vec![5, 5, 5, 5, 6, 6, 7, 7];
        let other = vec![5, 6, 7, 5, 5, 7, 5, 6];
        assert!(!new_to(&Look(vec![shades]), &[Look(vec![old.clone()])], true));
        assert!(new_to(&Look(vec![other]), &[Look(vec![old])], true));
    }

    #[test]
    fn takes_are_added_after_those_of_their_kind() {
        let mut report = json!({"takes": [{"kind": "snap", "take": "a", "rank": 1}], "frames": [{"take": "a"}]});
        let new = [json!({"kind": "snap", "take": "b", "rank": 1}), json!({"kind": "snap", "take": "a"})];
        assert_eq!(add(&mut report, &new, &[json!({"take": "b", "frame": 9})]), 1);
        assert_eq!(report["takes"][1]["rank"], 2);
        assert_eq!(report["frames"][1], json!({"take": "b", "frame": 9, "kind": "snap", "rank": 2}));
    }

    #[test]
    fn enough_is_a_title_and_new_gameplay() {
        let have = gallery::Picks { need_title: true, play: vec!["a".into(), "b".into()], ..gallery::Picks::default() };
        let mut f = Found { variants: Vec::new(), tried: Vec::new(), takes: Vec::new(), frames: Vec::new(), base: None };
        f.takes.extend([json!({"kind": "snap"}), json!({"kind": "snap"})]);
        assert!(!f.enough(&have, true));
        f.takes.push(json!({"kind": "title"}));
        assert!(f.enough(&have, true));
    }
}

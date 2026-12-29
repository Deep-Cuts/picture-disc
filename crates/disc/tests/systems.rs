//! The systems and their pinned options.

use std::collections::{BTreeMap, BTreeSet};

use disc::systems::{self, System};

fn system(id: &str) -> &'static System {
    systems::get(id).unwrap()
}

fn option(id: &str, key: &str) -> Option<&'static str> {
    system(id).options.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn of(name: &str) -> Option<&'static str> {
    systems::by_extension(name, None).map(|s| s.id)
}

#[test]
fn test_excluded_systems_have_no_core() {
    for (id, why) in systems::EXCLUDED {
        assert!(systems::get(id).is_none(), "{id}");
        assert!(!why.is_empty(), "{id}");
    }
}

#[test]
fn test_ids_are_short_and_plain() {
    for id in systems::systems().iter().map(|s| s.id).chain(systems::EXCLUDED.iter().map(|(id, _)| *id)) {
        assert!((2..=10).contains(&id.len()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{id}");
    }
}

#[test]
fn test_each_extension_names_one_system() {
    // .tap is the C64's and the Spectrum's (by_extension tells them apart by the bytes);
    // disc systems share .cue and .chd, several cartridge systems share .bin, and PC Engine
    // and SuperGrafx share .pce; all shared extensions require --system.
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for s in systems::systems() {
        for e in s.extensions {
            assert!(e.starts_with('.') && *e == e.to_lowercase(), "{e}");
            let before = seen.insert(e, s.id);
            let shared_disc = s.disc && matches!(*e, ".cue" | ".chd" | ".iso");
            let shared_bin = *e == ".bin" && matches!(s.id, "megaduck" | "channelf" | "videopac" | "intv");
            let shared_pce = *e == ".pce" && s.id == "sgx";
            let shared_msx = matches!(s.id, "msx" | "msx2" | "msx2p" | "msxtr") && matches!(*e, ".rom" | ".dsk");
            let shared_md = (*e == ".md" && s.id == "pico") || (*e == ".sfc" && s.id == "bsx");
            // The Sufami Turbo's carts are named as the SNES's, the SAM's disks as others' and the
            // Triforce's discs as the GameCube's.
            let shared_named = matches!((s.id, *e), ("sufami", ".smc" | ".sfc") | ("samcoupe", ".dsk") | ("triforce", ".rvz"));
            assert!(
                before.is_none() || *e == ".tap" || shared_disc || shared_bin || shared_pce || shared_msx || shared_md || shared_named,
                "{e} in {before:?} and {}",
                s.id
            );
        }
    }
}

#[test]
fn test_two_kinds_of_tape() {
    let of = |name, data: &[u8]| systems::by_extension(name, Some(data)).unwrap().id;
    assert_eq!(of("Zone7.tap", b"C64-TAPE-RAW\x01\x00\x00\x00"), "c64");
    assert_eq!(of("snake.TAP", b"\x13\x00\x00\x00GAME"), "zx");
    assert_eq!(systems::by_extension("x.tap", None).unwrap().id, "c64"); // no bytes: as it was
}

#[test]
fn test_pinned_options() {
    assert_eq!(system("nes").core, "fceumm");
    assert_eq!((option("nes", "fceumm_overscan_v_top"), option("nes", "fceumm_overscan_v_bottom")), (Some("0"), Some("0")));
    for id in ["gb", "gbc"] {
        assert_eq!(system(id).core, "gambatte");
        assert_eq!(option(id, "gambatte_gb_colorization"), Some("disabled"));
        assert_eq!(option(id, "gambatte_gb_hwmode"), Some("Auto"));
        assert_eq!(option(id, "gambatte_gb_bootloader"), Some("disabled"));
    }
    assert!(system("gb").greys);
    assert!(!system("gbc").greys);
}

#[test]
fn test_by_extension() {
    assert_eq!(of("Thwaite.NES"), Some("nes"));
    assert_eq!(of("x.gbc"), Some("gbc"));
    assert_eq!(of("readme.txt"), None);
    assert_eq!(of("noext"), None);
}

// -- the C64 through VICE ------------------------------------------------------------------------

#[test]
fn test_c64_files() {
    for name in ["Zone7.prg", "game.t64", "disk.d64", "cart.crt", "tape.tap", "file.p00"] {
        assert_eq!(of(name), Some("c64"), "{name}");
    }
    assert_eq!(system("c64").core, "vice_x64sc");
}

#[test]
fn test_vice_leaves_nothing_to_chance() {
    // Random RAM bits, a random autostart delay and a wobbling drive made one dump run
    // differently each time (HesGames' loads hung in 2 captures of 4): VICE reads its vicerc
    // from the core's folder, which the capture writes.
    assert_eq!(option("c64", "vice_read_vicerc"), Some("enabled"));
    let rc = system("c64").files.iter().find(|(n, _)| *n == "vicerc").unwrap().1;
    assert!(rc.starts_with("[C64SC]\n"));
    // x64, the alternate, reads the [C64] section: the same lines there.
    let mut sections: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut at = "";
    for line in rc.lines().filter(|l| !l.is_empty()) {
        if line.starts_with('[') {
            at = line;
        } else {
            sections.entry(at).or_default().push(line);
        }
    }
    assert_eq!(sections.keys().copied().collect::<BTreeSet<_>>(), ["[C64SC]", "[C64]"].into());
    assert_eq!(sections["[C64SC]"], sections["[C64]"]);
    for line in ["RAMInitRandomChance=0", "AutostartDelayRandom=0", "Drive8WobbleFrequency=0", "Drive8WobbleAmplitude=0"] {
        assert!(sections["[C64]"].contains(&line), "{line}");
    }
}

#[test]
fn test_x64_is_an_alternate_with_x64scs_pictures() {
    // x64, VICE's fast C64, runs a dump only when named. Its default draws 16-bit colour:
    // pinned, both cores draw 24-bit. ReSID's sampling isn't pinned: x64sc's resampling is its
    // default, and the fast way changed some games' frames (docs/c64.md, "Speed").
    let c64 = system("c64");
    assert_eq!(c64.alternates, ["vice_x64"]);
    assert_eq!(systems::core_for(c64, None), "vice_x64sc");
    assert_eq!(systems::core_for(c64, Some("vice_x64")), "vice_x64");
    assert_eq!(systems::core_for(system("nes"), Some("vice_x64")), "fceumm");
    assert_eq!(option("c64", "vice_gfx_colors"), Some("24bit"));
    assert_eq!(option("c64", "vice_resid_sampling"), None);
}

#[test]
fn test_runs_repeat() {
    // VICE seeds its random numbers (autostart's delay, every key's) from time(): pinned. Its
    // own states don't hold them, so a walk or script is run twice (run::again) on a build
    // whose patches don't make them whole (cores::whole_states).
    assert!(!system("c64").clock.is_empty());
    assert!(system("c64").twice);
}

#[test]
fn test_its_border_is_read_for_raster_bars() {
    assert_eq!(system("c64").border, 32); // VICE's, left and right of the screen
}

#[test]
fn test_added_consoles_and_handhelds() {
    assert_eq!(of("game.a78"), Some("a7800"));
    assert_eq!(of("game.ngc"), Some("ngpc"));
    assert_eq!(of("game.ngp"), Some("ngp"));
    assert_eq!(of("game.pce"), Some("pcengine"));
    assert_eq!(of("game.ws"), Some("ws"));
    assert_eq!(of("game.wsc"), Some("wsc"));
    assert_eq!(system("a7800").start_button, "b");
    assert_eq!(system("a7800").confirm_button, "b");
    assert_eq!(system("a7800").still_buttons(), ["b", "b", "x"]);
    assert_eq!(system("ngpc").start_button, "b");
    assert_eq!(system("ngpc").confirm_button, "b");
    assert_eq!(system("ngpc").alt_buttons, ["start"]);
    assert!(system("ngpc").no_select);
    assert_eq!(system("ngpc").search_seconds, 300.0);
    assert_eq!(system("ngpc").still_buttons(), ["b", "b", "start"]);
    assert_eq!(system("ws").alt_buttons, ["l", "r"]);
    assert!(system("ws").no_select);
    assert_eq!(system("wsc").alt_buttons, ["l", "r"]);
    assert!(system("wsc").no_select);
    assert_eq!(systems::liner_notes_id("a7800"), "atari7800");
    assert_eq!(systems::liner_notes_id("ws"), "wonderswan");
    assert_eq!(systems::liner_notes_id("wsc"), "wonderswancolor");
    assert_eq!(systems::from_liner_notes("atari7800"), Some("a7800"));
    assert_eq!(systems::from_liner_notes("wonderswan"), Some("ws"));
    assert_eq!(systems::from_liner_notes("wonderswancolor"), Some("wsc"));
    assert_eq!(systems::from_liner_notes("a7800"), None);
    assert_eq!(of("game.lnx"), Some("lynx"));
    assert_eq!(of("game.lyx"), Some("lynx"));
    assert_eq!(of("game.o"), Some("lynx"));
    assert_eq!(of("game.a52"), Some("a5200"));
    assert_eq!(of("game.j64"), Some("jaguar"));
    assert_eq!(of("game.jag"), Some("jaguar"));
    assert_eq!(of("game.abs"), Some("jaguar"));
    assert_eq!(of("game.cof"), Some("jaguar"));
    assert_eq!(of("game.rom"), Some("jaguar"));
    assert_eq!(of("game.gg"), Some("gg"));
    assert_eq!(system("lynx").start_button, "a");
    assert_eq!(system("lynx").alt_buttons, ["l", "r"]);
    assert!(system("lynx").fullpath);
    assert!(system("lynx").no_select);
    assert_eq!(option("lynx", "handy_rot"), Some("None"));
    assert_eq!(system("a5200").memory_mb, 1536);
    assert!(system("a5200").no_select);
    assert_eq!(system("a5200").alt_buttons, ["r2", "r", "x", "y"]);
    assert_eq!(system("jaguar").start_button, "b");
    assert_eq!(system("jaguar").confirm_button, "b");
    assert_eq!(system("jaguar").alt_buttons, ["a", "y", "start"]);
    assert!(system("jaguar").no_select);
    assert_eq!(system("jaguar").search_seconds, 1800.0);
    assert_eq!(system("jaguar").memory_mb, 2048);
    assert_eq!(system("gg").start_button, "start");
    assert_eq!(system("gg").confirm_button, "b");
    assert!(system("gg").no_select);
    assert_eq!(system("gg").still_buttons(), ["b", "b", "start"]);
    assert_eq!(system("dos").search_seconds, disc::run::DOS_SEARCH_SECONDS);
    assert_eq!(systems::liner_notes_id("a5200"), "atari5200");
    assert_eq!(systems::liner_notes_id("gg"), "gamegear");
    assert_eq!(systems::from_liner_notes("atari5200"), Some("a5200"));
    assert_eq!(systems::from_liner_notes("gamegear"), Some("gg"));
    assert_eq!(systems::from_liner_notes("a5200"), None);
    assert_eq!(systems::from_liner_notes("gg"), None);
    assert_eq!(of("game.cue"), Some("psx"));
    assert_eq!(of("game.chd"), Some("psx"));
    assert_eq!(of("game.col"), Some("coleco"));
    assert_eq!(of("game.sms"), Some("sms"));
    assert_eq!(of("game.a26"), Some("a2600"));
    assert_eq!(of("game.bin"), Some("a2600"));
    assert_eq!(of("game.md"), Some("md"));
    assert_eq!(of("game.gen"), Some("md"));
    assert_eq!(of("game.smd"), Some("md"));
    assert_eq!(of("game.sfc"), Some("snes"));
    assert_eq!(of("game.smc"), Some("snes"));
    assert_eq!(of("game.gba"), Some("gba"));
    assert!(system("psx").disc);
    assert!(system("psx").fullpath);
    assert!(system("psx").sides);
    assert_eq!(system("psx").memory_mb, 4096);
    assert_eq!(system("sms").start_button, "b");
    assert_eq!(system("coleco").start_button, "y");
    assert_eq!(systems::liner_notes_id("coleco"), "colecovision");
    assert_eq!(systems::liner_notes_id("sms"), "mastersystem");
    assert_eq!(systems::liner_notes_id("a2600"), "atari2600");
    assert_eq!(systems::liner_notes_id("md"), "megadrive");
    assert_eq!(systems::from_liner_notes("colecovision"), Some("coleco"));
    assert_eq!(systems::from_liner_notes("mastersystem"), Some("sms"));
    assert_eq!(systems::from_liner_notes("atari2600"), Some("a2600"));
    assert_eq!(systems::from_liner_notes("megadrive"), Some("md"));
    assert_eq!(systems::from_liner_notes("sms"), None);
    assert_eq!(of("game.z64"), Some("n64"));
    assert_eq!(of("game.n64"), Some("n64"));
    assert_eq!(of("game.v64"), Some("n64"));
    assert_eq!(of("game.neo"), Some("neogeo"));
    assert_eq!(of("game.adf"), Some("amiga"));
    assert_eq!(of("game.adz"), Some("amiga"));
    assert_eq!(of("game.dsk"), Some("apple2"));
    assert_eq!(of("game.do"), Some("apple2"));
    assert_eq!(of("game.po"), Some("apple2"));
    assert_eq!(of("game.nib"), Some("apple2"));
    assert_eq!(of("game.woz"), Some("apple2"));
    assert!(system("amiga").sides);
    assert!(system("apple2").sides);
    assert_eq!(system("amiga").start_button, "b");
    assert_eq!(system("neogeo").bios[0].0, "aes.zip");
    assert_eq!(system("amiga").bios.iter().map(|b| b.0).collect::<Vec<_>>(), ["kick34005.A500", "kick40068.A1200"]);
    assert!(system("apple2").bios.is_empty());
    for id in ["n64", "neogeo", "amiga", "apple2", "ngp", "sg1000", "fds"] {
        assert_eq!(systems::liner_notes_id(id), id);
        assert_eq!(systems::from_liner_notes(id), Some(id));
    }
    assert_eq!(of("game.sg"), Some("sg1000"));
    assert_eq!(of("game.fds"), Some("fds"));
    assert_eq!(system("sg1000").core, "gearsystem");
    assert_eq!(system("sg1000").start_button, "b");
    assert_eq!(system("sg1000").confirm_button, "b");
    assert_eq!(system("sg1000").alt_buttons, ["a"]);
    assert!(system("sg1000").no_select);
    assert_eq!(system("fds").core, "fceumm");
    assert_eq!(system("fds").bios[0].0, "disksys.rom");
    assert_eq!(system("pcecd").core, "mednafen_pce_fast");
    assert!(system("pcecd").disc && system("pcecd").fullpath && system("pcecd").sides);
    assert_eq!(system("pcecd").bios[0].0, "syscard3.pce");
    assert_eq!(systems::liner_notes_id("pcecd"), "pcenginecd");
    assert_eq!(systems::from_liner_notes("pcenginecd"), Some("pcecd"));
    assert_eq!(systems::from_liner_notes("pcecd"), None);
    for id in ["pokemini", "megaduck", "channelf", "vectrex", "segacd"] {
        assert_eq!(systems::liner_notes_id(id), id);
        assert_eq!(systems::from_liner_notes(id), Some(id));
    }
    assert_eq!(of("game.sgx"), Some("sgx"));
    assert_eq!(of("game.min"), Some("pokemini"));
    assert_eq!(of("game.vb"), Some("vb"));
    assert_eq!(of("game.chf"), Some("channelf"));
    assert_eq!(of("game.vec"), Some("vectrex"));
    assert_eq!(of("game.int"), Some("intv"));
    assert_eq!(system("sgx").core, "mednafen_supergrafx");
    assert_eq!(system("pokemini").core, "pokemini");
    assert_eq!(system("megaduck").core, "sameduck");
    assert_eq!(system("vb").core, "mednafen_vb");
    assert_eq!(system("channelf").core, "freechaf");
    assert_eq!(system("vectrex").core, "vecx");
    assert_eq!(system("videopac").core, "o2em");
    assert_eq!(system("intv").core, "freeintv");
    assert_eq!(system("segacd").core, "jgenesis");
    assert!(system("segacd").disc && system("segacd").fullpath && system("segacd").sides);
    assert_eq!(systems::liner_notes_id("sgx"), "supergrafx");
    assert_eq!(systems::liner_notes_id("vb"), "virtualboy");
    assert_eq!(systems::liner_notes_id("videopac"), "odyssey2");
    assert_eq!(systems::liner_notes_id("intv"), "intellivision");
    assert_eq!(systems::from_liner_notes("supergrafx"), Some("sgx"));
    assert_eq!(systems::from_liner_notes("virtualboy"), Some("vb"));
    assert_eq!(systems::from_liner_notes("odyssey2"), Some("videopac"));
    assert_eq!(systems::from_liner_notes("intellivision"), Some("intv"));
    for id in ["msx", "msx2"] {
        assert_eq!(systems::liner_notes_id(id), id);
        assert_eq!(systems::from_liner_notes(id), Some(id));
    }
    assert_eq!(of("game.mx1"), Some("msx"));
    assert_eq!(of("game.mx2"), Some("msx2"));
    for id in ["msx", "msx2", "msx2p", "msxtr"] {
        assert_eq!(system(id).core, "bluemsx");
        assert_eq!(system(id).bios_dirs, ["Machines", "Databases"]);
        assert!(system(id).no_select && system(id).sides && system(id).fullpath);
    }
    assert_eq!(systems::liner_notes_id("msx2p"), "msx2+");
    assert_eq!(systems::liner_notes_id("msxtr"), "msxturbor");
    assert_eq!(systems::from_liner_notes("msx2+"), Some("msx2p"));
    assert_eq!(systems::from_liner_notes("msxturbor"), Some("msxtr"));
    assert_eq!(systems::from_liner_notes("msx2p"), None);
    assert_eq!(systems::from_liner_notes("msxtr"), None);
    assert_eq!(systems::liner_notes_id("gc"), "gamecube");
    assert_eq!(systems::from_liner_notes("gamecube"), Some("gc"));
    assert_eq!(systems::from_liner_notes("gc"), None);
}

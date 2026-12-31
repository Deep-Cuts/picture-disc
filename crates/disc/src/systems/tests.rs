use super::*;

#[test]
fn only_the_heavy_systems_search_for_less() {
    let short: Vec<(&str, u64)> =
        systems().iter().filter(|s| s.search_frames != BASE.search_frames).map(|s| (s.id, s.search_frames)).collect();
    assert_eq!(
        short,
        [
            ("amiga", 60_000),
            ("arcade", 60_000),
            ("gx4000", 60_000),
            ("cdtv", 60_000),
            ("dc", 12_000),
            ("psp", 12_000),
            ("gc", 8_000),
            ("ps2", 8_000),
            ("naomi", 12_000),
            ("naomi2", 12_000),
            ("atomiswave", 12_000),
            ("systemsp", 12_000),
            ("model2", 12_000),
            ("model3", 12_000),
            ("aleck64", 12_000),
            ("triforce", 8_000)
        ]
    );
}

#[test]
fn a_mash_presses_its_buttons_in_turn() {
    let mash = get("amiga").unwrap().mash.unwrap();
    let (inputs, end) = mash.presses(50.0, None::<&[()]>);
    assert_eq!(end, 12_000);
    assert_eq!(inputs[..3], [(900, "m:click".into(), 8), (1000, "b".into(), 8), (1100, "k:space".into(), 8)]);
    assert_eq!(inputs[mash.cycle.len()].1, "m:click");
    assert!(inputs.iter().all(|(f, b, h)| f + h <= end && retro::control(b).is_some()));
    // What starts a game past a trainer's menu without its cheats, pressed at least twice.
    for skip in ["b", "m:click", "m:rclick", "k:n", "k:f10", "k:return", "k:space"] {
        assert!(inputs.iter().filter(|(_, b, _)| b == skip).count() >= 2, "{skip}");
    }
}

#[test]
fn a_mash_on_several_disks_swaps_them() {
    let mash = get("amiga").unwrap().mash.unwrap();
    let swaps = |disks| {
        let (inputs, _) = mash.presses(50.0, Some(&vec![(); disks][..]));
        inputs.into_iter().filter(|(_, b, _)| b.starts_with("d:")).map(|(_, b, _)| b).collect::<Vec<_>>()
    };
    assert!(swaps(1).is_empty());
    assert_eq!(swaps(2)[..2], ["d:2", "d:1"]);
    assert_eq!(swaps(3)[..3], ["d:2", "d:3", "d:1"]);
}

#[test]
fn lookups() {
    assert_eq!(by_extension("x.GB", None).unwrap().id, "gb");
    assert_eq!(by_extension("x.tap", None).unwrap().id, "c64");
    assert_eq!(by_extension("x.tap", Some(b"\x13\x00")).unwrap().id, "zx");
    assert_eq!(by_extension("x.tap", Some(b"C64-TAPE-RAW\x01")).unwrap().id, "c64");
    assert!(by_extension("x", None).is_none());
    assert_eq!(core_for(get("c64").unwrap(), Some("vice_x64")), "vice_x64");
    assert_eq!(core_for(get("nes").unwrap(), Some("vice_x64")), "fceumm");
    assert_eq!(
        systems().iter().map(|s| s.id).collect::<Vec<_>>(),
        [
            "gb",
            "gbc",
            "nes",
            "c64",
            "zx",
            "dos",
            "a7800",
            "ngpc",
            "ngp",
            "pcengine",
            "ws",
            "wsc",
            "lynx",
            "a5200",
            "jaguar",
            "gg",
            "psx",
            "coleco",
            "sms",
            "a2600",
            "md",
            "32x",
            "snes",
            "gba",
            "n64",
            "neogeo",
            "amiga",
            "apple2",
            "arcade",
            "sg1000",
            "fds",
            "pcecd",
            "sgx",
            "pokemini",
            "megaduck",
            "vb",
            "channelf",
            "vectrex",
            "videopac",
            "intv",
            "segacd",
            "msx",
            "msx2",
            "msx2p",
            "msxtr",
            "neogeocd",
            "gx4000",
            "sv",
            "pico",
            "bsx",
            "cdtv",
            "saturn",
            "pcfx",
            "sufami",
            "n64dd",
            "scummvm",
            "samcoupe",
            "dc",
            "psp",
            "gc",
            "ps2",
            "naomi",
            "naomi2",
            "atomiswave",
            "systemsp",
            "model2",
            "model3",
            "aleck64",
            "triforce"
        ]
    );
}

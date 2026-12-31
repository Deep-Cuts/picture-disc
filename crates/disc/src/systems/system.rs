//! What a system is: its fields, its pad schemes and the defaults one starts from.

/// Buttons pressed in turn (System.mash): from `from` seconds, one every `every` seconds, each
/// held `hold` frames, until the line ends at `until` seconds; a picture is offered every `shot`
/// seconds (pick::hand::offer).
#[derive(Clone, Copy, Debug)]
pub struct Mash {
    pub from: f64,
    pub every: f64,
    pub hold: u64,
    pub until: f64,
    pub shot: f64,
    pub cycle: &'static [&'static str],
    /// On a game on several disks, the seconds a screen stands still under the presses before
    /// the next disk goes in the first drive (0 for never).
    pub swap_still: f64,
}

impl Mash {
    /// The presses (frame, buttons, frames held) on a core of `fps`, and the line's last frame.
    pub fn presses(&self, fps: f64) -> (Vec<(u64, String, u64)>, u64) {
        let frames = |seconds: f64| (seconds * fps).round_ties_even() as u64;
        let (end, step) = (frames(self.until), frames(self.every).max(1));
        let inputs = (frames(self.from).max(1)..end)
            .step_by(step as usize)
            .zip(self.cycle.iter().cycle())
            .map(|(frame, button)| (frame, button.to_string(), self.hold))
            .collect();
        (inputs, end)
    }
}

/// MSX games read either Joystick 1 or the keyboard (cursor keys + Space/Return/F1/1/GRAPH),
/// while blueMSX's RetroPad Start is unused on MSX and Select toggles its on-screen keyboard.
pub(super) const MSX_WIRING: &[(&str, &[&str])] = &[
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

/// The Famicom Disk System's presses past "SET SIDE B": fceumm ejects and inserts on R and
/// changes the side on L, between presses of what starts and plays a game.
pub(super) const FDS_MASH: Mash = Mash {
    from: 20.0,
    every: 2.0,
    hold: 8,
    until: 150.0,
    shot: 7.0,
    cycle: &["r", "l", "r", "start", "a", "start", "a", "right", "a", "a", "start", "a"],
    swap_still: 0.0,
};

/// The Intellivision's presses past a title: many wait for the keypad (1 player, then ENTER
/// on R2) before play. L is wired to the keypad's 1.
pub(super) const INTV_MASH: Mash = Mash {
    from: 5.0,
    every: 1.5,
    hold: 10,
    until: 90.0,
    shot: 6.0,
    cycle: &["r2", "l", "r2", "b", "right", "l", "r2", "a"],
    swap_still: 0.0,
};

/// The Pico's presses past a title.
pub(super) const PICO_MASH: Mash = Mash {
    from: 12.0,
    every: 3.0,
    hold: 8,
    until: 150.0,
    shot: 8.0,
    cycle: &["b", "a", "b", "right", "a", "r", "b", "down", "a"],
    swap_still: 0.0,
};

/// The CDTV's: most discs are menus worked by the mouse, so move, click, fire and Return in turn.
pub(super) const CDTV_MASH: Mash = Mash {
    from: 30.0,
    every: 4.0,
    hold: 8,
    until: 210.0,
    shot: 9.0,
    cycle: &["m:click", "b", "k:return", "down", "m:click", "right", "b", "k:space"],
    swap_still: 0.0,
};

/// The Amiga's presses past crack intros, trainer menus and prompts (docs/amiga.md).
pub(super) const AMIGA_MASH: Mash = Mash {
    from: 18.0,
    every: 2.0,
    hold: 8,
    until: 240.0,
    shot: 9.0,
    // An "insert disk 2" prompt stands still whatever is pressed, when ever the game asks.
    swap_still: 12.0,
    // The mouse, fire and Space for an intro. A trainer's menu starts without cheats on F10,
    // Return or the right button, and answers "unlimited lives?" with N. A joystick's menu
    // has "start game" on its last line: up wraps to it, else six downs reach it. A mouse's
    // has it at the bottom: the pointer is taken there and clicked on the way up, so start
    // comes before the lines above it are toggled. F1 and 1 pick a menu of players, and some
    // trainers start on Escape alone, tried last since in a game it quits.
    cycle: &[
        "m:click", "b", "k:space", "b", "k:f10", "b", "k:return", "b", "k:n", "k:n", "k:n", "b", "m:rclick", "b", "up", "b", "down",
        "down", "down", "down", "down", "down", "b", "m:y40", "m:click", "m:y-6", "m:click", "m:y-6", "m:click", "b", "k:f1", "b", "k:1",
        "b", "k:escape", "b",
    ],
};

/// The Amiga's mouse menus (start buttons, language flags, "new game"): the pointer to the top
/// left, then row by row across the screen with a click at each stop, and Return after a row for
/// a name asked for. A held move of one frame counts, so 8 frames of 10 are 40 pixels of a low
/// resolution screen down, and of 20 are 80 across.
pub(super) const AMIGA_CLICKS: Mash = Mash {
    from: 40.0,
    every: 1.2,
    hold: 8,
    until: 240.0,
    shot: 9.0,
    swap_still: 0.0,
    cycle: &[
        "m:x-60+m:y-60",
        "m:x-60+m:y-60",
        "m:y10",
        "m:x10",
        "m:click",
        "m:x20",
        "m:click",
        "m:x20",
        "m:click",
        "m:x20",
        "m:click",
        "k:return",
        "m:y10",
        "m:click",
        "m:x-20",
        "m:click",
        "m:x-20",
        "m:click",
        "m:x-20",
        "m:click",
        "k:return",
        "m:y10",
        "m:click",
        "m:x20",
        "m:click",
        "m:x20",
        "m:click",
        "m:x20",
        "m:click",
        "k:return",
        "m:y10",
        "m:click",
        "m:x-20",
        "m:click",
        "m:x-20",
        "m:click",
        "m:x-20",
        "m:click",
        "k:return",
        "m:y10",
        "m:click",
        "m:x20",
        "m:click",
        "m:x20",
        "m:click",
        "m:x20",
        "m:click",
        "k:return",
    ],
};

#[derive(Clone, Debug)]
pub struct System {
    pub id: &'static str,
    pub name: &'static str,
    /// File stem: <core>_libretro.so.
    pub core: &'static str,
    /// Lower case, with the dot.
    pub extensions: &'static [&'static str],
    pub options: &'static [(&'static str, &'static str)],
    /// Original Game Boy: snap the core's greys to libretro's.
    pub greys: bool,
    /// Its DATs in libretro-database's metadat/<list>/ (lists.rs).
    pub lists: &'static [&'static str],
    /// How long a capture runs when not told (run::BOOT_SECONDS).
    pub seconds: f64,
    /// The ports the pad answers on (retro::Core).
    pub pads: &'static [u32],
    /// Keys held with a pad button.
    pub wiring: &'static [(&'static str, &'static [&'static str])],
    /// The core sees the dump as game.<ext>, so a file name can't change frames.
    pub plain_name: bool,
    /// The text check: any font's glyphs (pixels::text_page), "rom" (zx::text) or "dos"
    /// (dos::letters).
    pub font: &'static str,
    /// A tape's loading screen is a title (zx::Watch).
    pub tapes: bool,
    /// The measures read this much of the frame's middle, not its border.
    pub inner: Option<(usize, usize)>,
    /// Blank is read by these square cells, not pixels (pixels::empty_cells).
    pub cells: usize,
    /// Play may hold still waiting for a key (probe::first_play's still).
    pub waits: bool,
    /// Its picture is dithered afresh every frame, so samples are compared past the noise
    /// (pixels::DITHER, pixels::undither).
    pub dithered: bool,
    /// A state saved before the first frame restores; else samples wait for one.
    pub boot_state: bool,
    /// The name the core is told the dump has, when it is always one (dos.rs's zip).
    pub content: Option<&'static str>,
    /// Frames this wide or wider are measured at half size (pixels::step).
    pub halve: u32,
    /// Every screen a press left before play is a title to look at (probe::screens_left).
    pub titles_left: bool,
    /// A pad game's menus are pressed through on a line of their own, and every screen it or the
    /// boot held is a title to look at (probe::shown).
    pub menus: bool,
    /// ... and the Start probe's pick stays the first title, whatever the others score.
    pub title_first: bool,
    /// A pad game whose takes show no play is searched for it (pick/search.rs).
    pub search: bool,
    /// A walk whose takes show no play, or that has no title, is searched for them (pick/explore.rs).
    pub explore: bool,
    /// The right, left, down and up of each thing the game may be played with (Session::answer).
    pub hands: &'static [[&'static str; 4]],
    /// Seconds a reset may run before a state restores again (Core::restore).
    pub revive: f64,
    /// Restore each state as soon as it is saved (Core.reload).
    pub reload: bool,
    /// Seconds after a press its effect is measured, when longer than probe::AFTER
    /// (Session::effect).
    pub settle: f64,
    /// The pairs a poke holds, each buttons joined by + (Session::poke).
    pub pokes: &'static [(&'static str, &'static str)],
    /// Pairs held as well once the title is settled, when only gameplay is still looked for.
    pub play_pokes: &'static [(&'static str, &'static str)],
    /// Pairs of those that answer only when what they changed goes on changing
    /// (Session::goes_on).
    pub goes_on: &'static [(&'static str, &'static str)],
    /// A poke keeps the line's own presses other than the directions.
    pub poke_presses: bool,
    /// A still screen no pair answered is poked again, held a second longer (Session::poke).
    pub poke_longer: bool,
    /// The day the core's host clock starts at, midnight UTC (Core.clock).
    pub clock: &'static str,
    /// Libretro-database's dat/<it>.dat names its programs by CRC32 and size (lists::programs).
    pub programs_dat: &'static str,
    /// The device plugged into port 1 for a game that needs a joystick (a script's "joystick").
    pub joystick: u32,
    /// What a script may plug into port 1 in place of a pad (its "plug"): a name and the device.
    pub plugs: &'static [(&'static str, u32)],
    /// Two spots near the mouse pointer a poke clicks, when no pair answered (Session::poke).
    pub clicks: &'static [(i32, i32)],
    /// Written into the core's folder before it loads.
    pub files: &'static [(&'static str, &'static str)],
    /// Pixels of border each side of the frame, where a crack intro's raster bars show
    /// (pixels::bars).
    pub border: u32,
    /// A walk or script is run again from power-on in a fresh process, to check its takes
    /// (run::again), on a core whose patches don't make its states whole (cores::whole_states).
    pub twice: bool,
    /// Takes are made again from power-on, as their formulas run, and those pictures kept
    /// (formula::rebase): a core whose states don't come back as they were.
    pub replayed: bool,
    /// Saving or restoring a state changes what the core draws afterwards, so a take is the
    /// frame of a run from power-on that does neither, judged again there (straight.rs).
    /// Set with `replayed`.
    pub straight: bool,
    /// A game on several disks is captured as one, its sides swapped in as it asks
    /// (batch::plan). Elsewhere each side is a dump of its own: Fuse loads one tape.
    pub sides: bool,
    /// Other cores it runs only when named (capture and batch --core).
    pub alternates: &'static [&'static str],
    /// Scale rendered takes to the core's reported display aspect ratio before hashing and PNG
    /// encoding, while leaving native pixels untouched for sampling and pixel rules.
    pub aspect: bool,
    /// The button that starts play from the title (Start on most pads, B/1 on Atari 7800).
    pub start_button: &'static str,
    /// Primary menu-confirm and action button (A on most pads, B on cores that map it there).
    pub confirm_button: &'static str,
    /// Extra start or confirm buttons tried early in search, and the third tap of a still round
    /// when `start_button == confirm_button`.
    pub alt_buttons: &'static [&'static str],
    /// A second button that accepts in menus where the pad has one, for a way that presses it
    /// (pick/advance.rs): the SNES's A, the PlayStation's Circle, the Mega Drive's C.
    pub accept_button: Option<&'static str>,
    /// Write the dump to disk and pass its path even when the core sets need_fullpath = false.
    pub fullpath: bool,
    /// The line of a MAME `.cmd` file that starts the dump, `{disk}` its path, for a driver that
    /// takes a disk only with its machine named and keys typed. Loaded in the dump's place.
    pub command: &'static str,
    /// Extra seconds of machine time added to child CPU/wall limits for search or explore.
    pub search_seconds: f64,
    /// Frames the search for play runs at most, over all its finds (pick/search.rs).
    pub search_frames: u64,
    /// What is pressed on one more line of its own after the rules' own (run.rs), whose frames are
    /// offered to whoever judges: for what waits on a button the pad rules never press.
    pub mash: Option<Mash>,
    /// The mouse taken over the screen, clicking as it goes, on a further line: for menus worked
    /// by the mouse whose buttons the presses above never reach.
    pub sweep: Option<Mash>,
    /// Child RLIMIT_AS in MB.
    pub memory_mb: u64,
    /// Skip select rounds during search (for cores where Select is a non-state hotkey).
    pub no_select: bool,
    /// Required BIOS files: (destination filename in system dir, case-insensitive candidates).
    pub bios: &'static [(&'static str, &'static [&'static str])],
    /// BIOS files copied when found and skipped when not, for machines a core offers beside
    /// its own (destination path in the system dir, which may name a folder; candidates).
    pub optional_bios: &'static [(&'static str, &'static [&'static str])],
    /// Required BIOS/support directories symlinked read-only into the core's system dir
    /// (e.g. blueMSX's "Machines" and "Databases").
    pub bios_dirs: &'static [&'static str],
    /// A game is a folder of files, run where it lies (library::read).
    pub folders: bool,
    /// The core has no save states: a game's pictures are the frames its script names, kept
    /// from one straight run from power-on and checked by a second (run::boot, parent::again).
    pub stateless: bool,
    /// Disks that extend a cartridge game, loaded with it: the disk's sha1, the cartridge's
    /// sha1, its path from the library root, and the drive's boot ROM where the disk is for
    /// another region than `bios` names (else "").
    pub carts: &'static [(&'static str, &'static str, &'static str, &'static str)],
    /// Disc-based system: pass .cue/.m3u/.chd path directly without copying huge tracks.
    pub disc: bool,
    /// The zip is the dump: the core reads the set itself and tells the game by its file name
    /// (arcade sets, docs/arcade.md). It is keyed by the zip's sha1.
    pub whole_zip: bool,
    /// The button that inserts a coin, pressed a moment before each Start the rules press.
    /// Empty for a machine that takes none.
    pub coin: &'static str,
    /// Vector CRT display (lines drawn on black): a frame is blank only when it draws nothing,
    /// monochrome 1px strokes aren't font glyphs, and screen comparisons look at drawn cells.
    pub vector: bool,
    /// The walk reads memory the core only shares through its memory maps (Core::keep_maps):
    /// an Apple IIe's auxiliary RAM, half of its 80-column screen.
    pub memory_maps: bool,
    /// The core draws with OpenGL, on llvmpipe with no window (retro::Setup::hardware).
    pub hardware: bool,
}

/// A named way of playing a game, which a formula or a search variant picks in place of the
/// system's own: the core options it pins, the keys it holds with the pad's buttons, and which
/// line of a menu that asks for a control method the walk takes (walk::spectrum).
pub struct Controls {
    pub system: &'static str,
    pub name: &'static str,
    pub options: &'static [(&'static str, &'static str)],
    /// Replaces System.wiring when not empty.
    pub wiring: &'static [(&'static str, &'static [&'static str])],
    pub menu: Option<&'static str>,
}

/// Every control scheme a script may name (`"controls": "cursor"`); the system's own is named by
/// none. The C64's second joystick port is the core's own RetroPad port option, so the walk's
/// fire and directions reach port 1 first; its `keys` press Z, X, :, / and space instead. The Spectrum's other joysticks are the number keys
/// held with the pad's directions, and 0 or 5 with its fire.
pub const CONTROLS: &[Controls] = &[
    Controls { system: "c64", name: "joystick1", options: &[("vice_joyport", "1")], wiring: &[], menu: None },
    // Games that move on keys, not a joystick: Zalaga and Zalagan steer with Z and X. Up and down
    // are the keys right of L and of the full stop (: and / on a C64).
    Controls {
        system: "c64",
        name: "keys",
        options: &[],
        wiring: &[
            ("right", &["k:x"]),
            ("left", &["k:z"]),
            ("up", &["k:semicolon"]),
            ("down", &["k:slash"]),
            ("a", &["k:space", "k:return"]),
        ],
        menu: None,
    },
    Controls {
        system: "zx",
        name: "cursor",
        options: &[],
        wiring: &[("right", &["k:8"]), ("left", &["k:5"]), ("up", &["k:7"]), ("down", &["k:6"]), ("a", &["k:0"])],
        menu: Some("cursor"),
    },
    Controls {
        system: "zx",
        name: "sinclair1",
        options: &[],
        wiring: &[("right", &["k:7"]), ("left", &["k:6"]), ("up", &["k:9"]), ("down", &["k:8"]), ("a", &["k:0"])],
        menu: Some("sinclair"),
    },
    Controls {
        system: "zx",
        name: "keys",
        options: &[],
        wiring: &[("right", &["k:p"]), ("left", &["k:o"]), ("up", &["k:q"]), ("down", &["k:a"]), ("a", &["k:space", "k:m"])],
        menu: Some("keys"),
    },
];

/// The control scheme a system has by this name.
pub fn controls(system: &str, name: &str) -> Option<&'static Controls> {
    CONTROLS.iter().find(|c| c.system == system && c.name == name)
}

pub(super) const BASE: System = System {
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
    dithered: false,
    boot_state: true,
    content: None,
    halve: 0,
    titles_left: false,
    menus: false,
    title_first: false,
    search: false,
    explore: false,
    hands: &[["right", "left", "down", "up"]],
    revive: 0.0,
    reload: false,
    settle: 0.0,
    pokes: &[("right", "left")],
    play_pokes: &[],
    goes_on: &[],
    poke_presses: false,
    poke_longer: false,
    clock: "",
    programs_dat: "",
    joystick: 0,
    plugs: &[],
    clicks: &[],
    files: &[],
    border: 0,
    twice: false,
    replayed: false,
    straight: false,
    sides: false,
    alternates: &[],
    aspect: false,
    start_button: "start",
    confirm_button: "a",
    alt_buttons: &[],
    accept_button: None,
    fullpath: false,
    command: "",
    search_seconds: crate::run::SEARCH_SECONDS,
    search_frames: 150_000,
    mash: None,
    sweep: None,
    memory_mb: crate::run::MEMORY_MB,
    no_select: false,
    bios: &[],
    optional_bios: &[],
    bios_dirs: &[],
    disc: false,
    folders: false,
    stateless: false,
    carts: &[],
    whole_zip: false,
    coin: "",
    vector: false,
    memory_maps: false,
    hardware: false,
};

impl System {
    /// The alternate a dump is run again with when `core` refuses to load it: SameBoy
    /// runs cartridges Gambatte won't.
    pub fn fallback(&self) -> Option<&'static str> {
        (self.core == "gambatte").then_some("sameboy")
    }
}

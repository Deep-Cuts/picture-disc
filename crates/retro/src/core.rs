//! One libretro core with one game loaded.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_void, CStr, CString};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::clock;
use crate::controls::{
    aim, control, moves, Control, DEVICE_ANALOG, DEVICE_DISK, DEVICE_JOYPAD, DEVICE_KEYBOARD, DEVICE_LIGHTGUN, DEVICE_MODIFIER,
    DEVICE_MOUSE, GUN_TRIGGER,
};
use crate::ffi::*;
use crate::host::{self, host, NOW, PORTS};

pub const PIXEL_0RGB1555: u32 = 0;
pub const PIXEL_XRGB8888: u32 = 1;
pub const PIXEL_RGB565: u32 = 2;

/// Frames between tries at a state after a reset (Core::restore).
const REVIVE_EVERY: u32 = 10;
/// How long a core's own threads must be asleep to say its frame is done (Core::quiet).
const QUIET: Duration = Duration::from_micros(2000);
/// The longest Core::quiet waits.
const QUIET_MOST: Duration = Duration::from_secs(1);

/// The core could not be loaded, or refused the game or a state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoreError(pub String);

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CoreError {}

fn err<T>(s: impl Into<String>) -> Result<T, CoreError> {
    Err(CoreError(s.into()))
}

/// One video frame as the core handed it over: raw bytes in its pixel format.
pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    pub pitch: usize,
    pub format: u32,
    pub aspect: f32,
    pub data: &'a [u8],
}

/// The game's geometry and timing, as a report's `av` gives them.
#[derive(Clone, Debug, PartialEq)]
pub struct AvInfo {
    pub width: u32,
    pub height: u32,
    pub max_width: u32,
    pub max_height: u32,
    /// Rounded to 4 places as Python's round() does.
    pub aspect: f64,
    pub fps: f64,
}

/// How a core is set up before it loads.
#[derive(Clone, Debug, Default)]
pub struct Setup {
    /// The core's system and save folder: give it an empty one, the run's own.
    pub directory: PathBuf,
    /// Core options pinned by key; anything not pinned gets the core's default.
    pub options: BTreeMap<String, String>,
    /// The ports pad 1's buttons answer on (Fuse reads a Kempston on port 1).
    pub pads: Vec<u32>,
    /// What is held whenever a pad button is (keys a Spectrum game may read for Right).
    pub wiring: BTreeMap<String, Vec<String>>,
    /// Seconds since 1970 the core's clock is pinned to at power on (crate::clock).
    pub clock: Option<i64>,
    /// Ports plugged in as another kind of controller when the game is loaded.
    pub devices: BTreeMap<u32, u32>,
    /// Let the core draw with OpenGL, on llvmpipe with no window (crate::gl).
    pub hardware: bool,
}

/// A pinned option of ours, not a core's: keys held from power-on, for an MSX disk that only
/// boots with CTRL down. Cores pass over options they don't list.
pub const BOOT_HOLD: &str = "picturedisc_boot_hold";
/// How long they stay down: past the BIOS's boot, where the disk ROM reads them.
const BOOT_HOLD_FRAMES: u64 = 600;

static LOADED: AtomicBool = AtomicBool::new(false);

/// One libretro core with one game loaded.
///
/// `options` pins core options by key; anything not pinned gets the core's default (the first
/// value it lists). `directory` is the core's system and save directory: give it an empty
/// temporary folder.
///
/// `pads` are the ports pad 1's buttons answer on (Fuse reads a cursor joystick on port 0 and a
/// Kempston on port 1), and `wiring` names what is held whenever a pad button is (keys a
/// Spectrum game may read for Right, such as k:p and k:d). `devices` plugs a port in as another
/// kind of controller when the game is loaded (port -> libretro device id: DOSBox Pure's DOS
/// joystick on port 1, for a game that needs one).
pub struct Core {
    path: PathBuf,
    handle: *mut c_void,
    api: Api,
    pub name: String,
    pub version: String,
    pub need_fullpath: bool,
    pub valid_extensions: String,
    pads: Vec<u32>,
    wiring: BTreeMap<String, Vec<String>>,
    devices: BTreeMap<u32, u32>,
    second: bool,
    /// Whether the last frame run held anything.
    held: bool,
    boot_hold: Option<String>,
    down: BTreeSet<u32>,
    last_buttons: BTreeSet<Control>,
    moved: (i16, i16),
    line: u64,
    /// The pinned clock's moment at power on, once pinned.
    clock: Option<i64>,
    /// Frames to a second of the pinned clock: the core's own rate, once loaded.
    pub clock_rate: f64,
    /// Frames to run after a reset when a state won't restore (Core::restore).
    pub revive: u32,
    /// Frames run inside Core::restore while reviving since the last `take_revived`.
    revived: u64,
    /// Restore each state as soon as it is saved, and save, restore or send a key only
    /// once the core's own thread has finished its frame (DOSBox Pure).
    pub reload: bool,
    /// Its states are whole (the patched VICE's): one takes pad 2 back to unplugged as well, so
    /// each says whether it was plugged in. Other cores leave the port as it last was.
    pub whole: bool,
    game: Option<(CString, Vec<u8>, GameInfo)>,
    /// The paths, bytes and infos of a game of several parts (load_special).
    parts: Vec<(CString, Vec<u8>)>,
}

unsafe fn symbol<T: Copy>(handle: *mut c_void, name: &str) -> Result<T, CoreError> {
    let c = CString::new(name).expect("no NUL in a symbol's name");
    let p = libc::dlsym(handle, c.as_ptr());
    if p.is_null() {
        return err(format!("not a libretro core: no {name}"));
    }
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&p))
}

/// Python's round(x, n) for a report's float: correctly rounded, half to even on the
/// exact binary value.
fn round(x: f64, places: usize) -> f64 {
    format!("{x:.places$}").parse().unwrap_or(x)
}

impl Core {
    /// Load the core at `path`: dlopen, the pinned clock, the callbacks, retro_init.
    pub fn new(path: &Path, setup: Setup) -> Result<Core, CoreError> {
        if LOADED.swap(true, Ordering::SeqCst) {
            return err("one core a process");
        }
        {
            let mut h = host();
            h.directory =
                CString::new(setup.directory.as_os_str().as_encoded_bytes()).map_err(|_| CoreError("a folder with a NUL".into()))?;
            h.pinned = setup.options.clone().into_iter().collect();
            h.format = PIXEL_0RGB1555;
            h.hardware = setup.hardware;
        }
        let cpath = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|_| CoreError("a path with a NUL".into()))?;
        // SAFETY: loading a libretro core is what this crate is for; it runs the core's
        // constructors, which is why a core gets a process of its own.
        let handle = unsafe { libc::dlopen(cpath.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            // SAFETY: dlerror returns a string or NULL.
            let why = unsafe { libc::dlerror() };
            let why = if why.is_null() { "unknown".into() } else { unsafe { CStr::from_ptr(why) }.to_string_lossy().into_owned() };
            return err(format!("can't load core: {why}"));
        }
        let mut clock_at = None;
        if let Some(moment) = setup.clock {
            clock_at = pin(path, handle, moment)?;
        }
        // SAFETY: each symbol is a libretro entry point of the signature libretro.h gives.
        let api = unsafe {
            Api {
                api_version: symbol(handle, "retro_api_version")?,
                set_environment: symbol(handle, "retro_set_environment")?,
                set_video_refresh: symbol(handle, "retro_set_video_refresh")?,
                set_audio_sample: symbol(handle, "retro_set_audio_sample")?,
                set_audio_sample_batch: symbol(handle, "retro_set_audio_sample_batch")?,
                set_input_poll: symbol(handle, "retro_set_input_poll")?,
                set_input_state: symbol(handle, "retro_set_input_state")?,
                init: symbol(handle, "retro_init")?,
                deinit: symbol(handle, "retro_deinit")?,
                get_system_info: symbol(handle, "retro_get_system_info")?,
                get_system_av_info: symbol(handle, "retro_get_system_av_info")?,
                set_controller_port_device: symbol(handle, "retro_set_controller_port_device")?,
                load_game: symbol(handle, "retro_load_game")?,
                unload_game: symbol(handle, "retro_unload_game")?,
                load_game_special: symbol(handle, "retro_load_game_special").ok(),
                run: symbol(handle, "retro_run")?,
                reset: symbol(handle, "retro_reset")?,
                serialize_size: symbol(handle, "retro_serialize_size")?,
                serialize: symbol(handle, "retro_serialize")?,
                unserialize: symbol(handle, "retro_unserialize")?,
                get_memory_data: symbol(handle, "retro_get_memory_data")?,
                get_memory_size: symbol(handle, "retro_get_memory_size")?,
            }
        };
        // SAFETY: libretro calls on the loaded core, in libretro's order.
        let info = unsafe {
            let v = (api.api_version)();
            if v != API_VERSION {
                return err(format!("core speaks libretro API {v}"));
            }
            (api.set_environment)(host::environment);
            (api.set_video_refresh)(host::video);
            (api.set_audio_sample)(host::audio_sample);
            (api.set_audio_sample_batch)(host::audio_sample_batch);
            (api.set_input_poll)(host::input_poll);
            (api.set_input_state)(host::input_state);
            (api.init)();
            let mut info = SystemInfo {
                library_name: std::ptr::null(),
                library_version: std::ptr::null(),
                valid_extensions: std::ptr::null(),
                need_fullpath: false,
                block_extract: false,
            };
            (api.get_system_info)(&mut info);
            info
        };
        let text = |p: *const std::ffi::c_char| {
            if p.is_null() {
                String::new()
            } else {
                // SAFETY: the core's own static strings.
                unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
            }
        };
        Ok(Core {
            path: path.to_path_buf(),
            handle,
            name: text(info.library_name),
            version: text(info.library_version),
            need_fullpath: info.need_fullpath,
            valid_extensions: text(info.valid_extensions),
            api,
            boot_hold: setup.options.get(BOOT_HOLD).cloned(),
            pads: if setup.pads.is_empty() { vec![0] } else { setup.pads },
            wiring: setup.wiring,
            devices: setup.devices,
            second: false,
            held: false,
            down: BTreeSet::new(),
            last_buttons: BTreeSet::new(),
            moved: (0, 0),
            line: 0,
            clock: clock_at,
            clock_rate: 60.0,
            revive: 0,
            revived: 0,
            reload: false,
            whole: false,
            game: None,
            parts: Vec::new(),
        })
    }

    /// The core's file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The pinned clock's moment at power on, when the core took the pin.
    pub fn clock(&self) -> Option<i64> {
        self.clock
    }

    /// The controller plugged into a port in place of its own (Setup::devices).
    pub fn plugged(&self, port: u32) -> Option<u32> {
        self.devices.get(&port).copied()
    }

    /// The pixel format the core chose.
    pub fn format(&self) -> u32 {
        host().format
    }

    /// Environment calls the core made that the host refused, in order.
    pub fn refused(&self) -> Vec<u32> {
        host().refused.iter().copied().collect()
    }

    /// Frames the core has handed over (or said repeat).
    pub fn frames(&self) -> u64 {
        host().frames
    }

    /// The value of a core option in effect: pinned, else the core's default, else None.
    pub fn option(&self, key: &str) -> Option<String> {
        host().option(key)
    }

    /// Every option the core declared, with the value in effect, by key.
    pub fn options(&self) -> BTreeMap<String, Option<String>> {
        let h = host();
        h.variables.keys().map(|k| (k.clone(), h.option(k))).collect()
    }

    /// The last frame the core handed over, if any, to look at: `f` must not call into
    /// the core (the host is locked while it runs). Panics on a frame the core didn't draw
    /// because it was run unread (`pass`): reading the one before it would be a wrong picture.
    pub fn with_frame<R>(&self, f: impl FnOnce(&Frame) -> R) -> Option<R> {
        let h = host();
        if !h.has_frame {
            return None;
        }
        assert!(!h.stale, "a frame run unread was read");
        Some(f(&Frame { width: h.width, height: h.height, pitch: h.pitch, format: h.frame_format, aspect: h.frame_aspect, data: &h.frame }))
    }

    /// Load a game: from memory, or for a core that needs a path, `fullpath`, which the
    /// caller has written it to (inside the run's folder, never the library).
    pub fn load(&mut self, rom: Vec<u8>, name: &str, fullpath: Option<&Path>) -> Result<(), CoreError> {
        if self.need_fullpath && fullpath.is_none() {
            return err("core needs the game as a file");
        }
        let shown = match fullpath {
            Some(p) => p.as_os_str().as_encoded_bytes().to_vec(),
            None => name.as_bytes().to_vec(),
        };
        let path = CString::new(shown).map_err(|_| CoreError("a name with a NUL".into()))?;
        let rom = if self.need_fullpath { Vec::new() } else { rom };
        let info = GameInfo {
            path: path.as_ptr(),
            data: if self.need_fullpath { std::ptr::null() } else { rom.as_ptr() as *const c_void },
            size: if self.need_fullpath { 0 } else { rom.len() },
            meta: std::ptr::null(),
        };
        self.game = Some((path, rom, info));
        let info = &self.game.as_ref().expect("set above").2;
        // SAFETY: the game's info and bytes live in self.game as long as the core runs.
        unsafe {
            if !(self.api.load_game)(info) {
                return err("core refused the game");
            }
        }
        self.loaded()
    }

    /// Load a game of several parts by the core's subsystem `kind` (libretro's
    /// retro_load_game_special), each part's bytes and the path it was written to: a 64DD
    /// disk beside its cartridge.
    pub fn load_special(&mut self, kind: u32, parts: Vec<(Vec<u8>, &Path)>) -> Result<(), CoreError> {
        let Some(load) = self.api.load_game_special else { return err("core has no subsystem load") };
        for (rom, at) in parts {
            let path = CString::new(at.as_os_str().as_encoded_bytes()).map_err(|_| CoreError("a name with a NUL".into()))?;
            self.parts.push((path, rom));
        }
        let infos: Vec<GameInfo> = self
            .parts
            .iter()
            .map(|(path, rom)| GameInfo {
                path: path.as_ptr(),
                data: rom.as_ptr() as *const c_void,
                size: rom.len(),
                meta: std::ptr::null(),
            })
            .collect();
        // SAFETY: the infos point into self.parts, which lives as long as the core runs.
        if !unsafe { load(kind, infos.as_ptr(), infos.len()) } {
            return err("core refused the game");
        }
        let Some(first) = infos.into_iter().next() else { return err("a game of no parts") };
        self.game = Some((CString::default(), Vec::new(), first));
        self.loaded()
    }

    /// What follows a load: the screen's shape and the devices plugged in.
    fn loaded(&mut self) -> Result<(), CoreError> {
        // SAFETY: libretro calls on the loaded core.
        unsafe {
            let mut av = SystemAvInfo::default();
            (self.api.get_system_av_info)(&mut av);
            let ar = av.geometry.aspect_ratio;
            host().aspect = if ar.is_finite() && ar > 0.0 { ar } else { 0.0 };
            let asked = host().asked;
            if let Some(asked) = asked {
                let g = &av.geometry;
                crate::gl::start(&asked, g.max_width.max(g.base_width), g.max_height.max(g.base_height)).map_err(CoreError)?;
                if let Some(reset) = asked.context_reset {
                    reset();
                }
            }
            (self.api.set_controller_port_device)(0, DEVICE_JOYPAD);
            for (&port, &device) in &self.devices {
                (self.api.set_controller_port_device)(port, device);
                self.second = self.second || port == 1;
            }
        }
        Ok(())
    }

    pub fn av_info(&self) -> AvInfo {
        let mut av = SystemAvInfo::default();
        // SAFETY: fills one struct.
        unsafe { (self.api.get_system_av_info)(&mut av) };
        let g = &av.geometry;
        AvInfo {
            width: g.base_width,
            height: g.base_height,
            max_width: g.max_width,
            max_height: g.max_height,
            aspect: round(g.aspect_ratio as f64, 4),
            fps: av.timing.fps,
        }
    }

    /// Run `frames` frames holding `pressed` (names `control` knows), and what the wiring
    /// holds with them. Pad 1's buttons answer on the ports in `pads`; a mouse move name
    /// moves the mouse that far on each of the frames; a disk swap ("d:2") holds the
    /// disk out (swap). The last of the frames can be read after (with_frame).
    pub fn run(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        self.advance(frames, pressed, true)
    }

    /// Run `frames` frames as `run` does, none of which anyone reads: a core that asks
    /// (GET_AUDIO_VIDEO_ENABLE) needn't draw them.
    pub fn pass(&mut self, frames: u32, pressed: &BTreeSet<String>) -> Result<(), CoreError> {
        self.advance(frames, pressed, false)
    }

    fn advance(&mut self, frames: u32, pressed: &BTreeSet<String>, read: bool) -> Result<(), CoreError> {
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for b in pressed {
            names.insert(b);
            if let Some(w) = self.wiring.get(b) {
                names.extend(w.iter().map(String::as_str));
            }
        }
        if host().frames < BOOT_HOLD_FRAMES {
            names.extend(self.boot_hold.as_deref());
        }
        let mut held = BTreeSet::new();
        for n in &names {
            held.insert(control(n).ok_or_else(|| CoreError(format!("KeyError: '{n}'")))?);
        }
        self.swap(&mut held);
        // The bits a key event carries with it, never asked for as a button.
        let modifiers = held.iter().filter(|c| c.device == DEVICE_MODIFIER).fold(0, |m, c| m | c.id as u16);
        held.retain(|c| c.device != DEVICE_MODIFIER);
        let (mut dx, mut dy) = (0i64, 0i64);
        for n in &names {
            if n.starts_with("m:x") || n.starts_with("m:y") {
                let (x, y) = moves(n).ok_or_else(|| CoreError(format!("KeyError: '{n}'")))?;
                dx += x as i64;
                dy += y as i64;
            }
        }
        let moved = (dx.clamp(-32768, 32767) as i16, dy.clamp(-32768, 32767) as i16);
        if !self.second && held.iter().any(|c| c.port == 1) {
            // Pad 2 is plugged in the first time it's used, so a run that never uses it
            // goes as it always did.
            // SAFETY: a libretro call on the loaded core.
            unsafe { (self.api.set_controller_port_device)(1, DEVICE_JOYPAD) };
            self.second = true;
        }
        if self.pads != [0] {
            held = held
                .into_iter()
                .flat_map(|c| {
                    let ports = if (c.port, c.device) == (0, DEVICE_JOYPAD) { self.pads.clone() } else { vec![c.port] };
                    ports.into_iter().map(move |port| Control { port, ..c })
                })
                .collect();
        }
        self.held = frames > 0 && !held.is_empty();
        publish(&held);
        let buttons: BTreeSet<Control> = held.iter().filter(|c| c.device != DEVICE_KEYBOARD).copied().collect();
        if self.reload && (moved != self.moved || buttons != self.last_buttons) {
            // The core reads the pad and the mouse at the frame's start, and its thread
            // may still be running the last frame: let it finish first.
            self.quiet();
        }
        self.moved = moved;
        host().input.moved = moved;
        host().input.aim = names.iter().find_map(|n| aim(n));
        self.last_buttons = buttons;
        let keyboard = host().keyboard;
        if let Some(kb) = keyboard {
            let keys: BTreeSet<u32> = held.iter().filter(|c| c.device == DEVICE_KEYBOARD).map(|c| c.id).collect();
            if self.reload && keys != self.down {
                // DOSBox Pure's thread takes key events as it runs: let it finish its
                // frame first, so they land at the next frame's start.
                self.quiet();
            }
            // SAFETY: the core's own key event callback.
            unsafe {
                for &k in self.down.difference(&keys) {
                    kb(false, k, 0, modifiers);
                }
                for &k in keys.difference(&self.down) {
                    kb(true, k, if k < 128 { k } else { 0 }, modifiers);
                }
            }
            self.down = keys;
        }
        for left in (0..frames).rev() {
            if self.clock.is_some() {
                self.tick(self.line + 1);
            }
            host().unread = !(read && left == 0);
            // SAFETY: a libretro call on the loaded core.
            unsafe { (self.api.run)() };
        }
        publish(&BTreeSet::new());
        host().input.moved = (0, 0);
        host().input.aim = None;
        self.moved = (0, 0);
        Ok(())
    }

    /// A disk swap held ("d:2"): the disk is out, the image named picked, for as long as
    /// it is held, and goes in on the first frame it isn't. A name past the images there
    /// are, or a core with no disk control, swaps nothing. Taken out of `held`, since the
    /// core is never asked for it.
    fn swap(&self, held: &mut BTreeSet<Control>) {
        let want: Vec<u32> = held.iter().filter(|c| c.device == DEVICE_DISK).map(|c| c.id).collect();
        held.retain(|c| c.device != DEVICE_DISK);
        let (table, out) = {
            let h = host();
            (h.disks, h.disks_out)
        };
        let Some(t) = table else { return };
        // SAFETY: the core's own disk control functions, called as libretro.h says.
        unsafe {
            if let Some(&w) = want.first() {
                let index = w - 1;
                if out && t.get_image_index.map_or(0, |f| f()) == index {
                    return;
                }
                let count = t.get_num_images.map_or(0, |f| f());
                if index >= count {
                    return;
                }
                if !out {
                    if !t.set_eject_state.is_some_and(|f| f(true)) {
                        return;
                    }
                    host().disks_out = true;
                }
                if let Some(f) = t.set_image_index {
                    f(index);
                }
            } else if out {
                host().disks_out = false;
                if let Some(f) = t.set_eject_state {
                    f(false);
                }
            }
        }
    }

    /// How many disk images the core has, which is in (from 0), and the core's name for
    /// an image (the extended table's label, else its path's file name).
    pub fn disks(&self) -> Option<(u32, u32)> {
        let t = host().disks?;
        // SAFETY: the core's own disk control functions.
        unsafe { Some((t.get_num_images.map_or(0, |f| f()), t.get_image_index.map_or(0, |f| f()))) }
    }

    pub fn disk_label(&self, index: u32) -> String {
        let Some(t) = host().disks else { return String::new() };
        let mut buf = [0 as std::ffi::c_char; 512];
        for f in [t.get_image_label, t.get_image_path].into_iter().flatten() {
            // SAFETY: the core writes at most len bytes, NUL-terminated.
            let ok = unsafe { f(index, buf.as_mut_ptr(), buf.len()) };
            buf[511] = 0;
            // SAFETY: NUL-terminated above.
            let s = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
            if ok && !s.is_empty() {
                return Path::new(&s).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            }
        }
        String::new()
    }

    /// The pinned clock before frame `line` of the line runs: whole seconds of frames at
    /// `clock_rate`. It moves only between frames, and only once the core's own thread
    /// has finished the last one, so every run reads the same time on the same frame.
    fn tick(&mut self, line: u64) {
        self.line = line;
        let Some(clock) = self.clock else { return };
        let now = clock + ((line - 1) as f64 / self.clock_rate) as i64;
        if now != NOW.load(Ordering::SeqCst) {
            if self.reload {
                self.quiet();
            }
            NOW.store(now, Ordering::SeqCst);
        }
    }

    /// The machine's main memory (libretro's SYSTEM_RAM), in place, or None when the core
    /// doesn't share it.
    pub fn ram(&self) -> Option<&[u8]> {
        // SAFETY: the core's own buffer, valid while the game is loaded; `run` takes
        // `&mut self`, so it can't change while this borrow lives.
        unsafe {
            let size = (self.api.get_memory_size)(MEMORY_SYSTEM_RAM);
            let data = (self.api.get_memory_data)(MEMORY_SYSTEM_RAM);
            if size == 0 || data.is_null() {
                None
            } else {
                Some(std::slice::from_raw_parts(data as *const u8, size))
            }
        }
    }

    /// Take the core's memory map when it offers one, for its auxiliary RAM (aux_ram). Call
    /// before `load`; without it the call is refused, as before.
    pub fn keep_maps(&mut self) {
        host().keep_maps = true;
    }

    /// The auxiliary RAM the core's memory map named (an Apple IIe's, where an 80 column
    /// screen's even columns are), or None.
    pub fn aux_ram(&self) -> Option<&[u8]> {
        let (data, len) = (*host::AUX.lock().unwrap_or_else(|e| e.into_inner()))?;
        // SAFETY: the core's own buffer from its memory map, valid while the game is loaded;
        // `run` takes `&mut self`, so it can't change while this borrow lives.
        Some(unsafe { std::slice::from_raw_parts(data as *const u8, len) })
    }

    /// Press the machine's reset button.
    pub fn reset(&mut self) {
        // SAFETY: libretro calls on a loaded game.
        unsafe { (self.api.reset)() };
    }

    /// Save a state. With the clock pinned, the line's frame count goes after the core's
    /// state, so the clock goes back with it (restore).
    pub fn save(&mut self) -> Result<Vec<u8>, CoreError> {
        if self.reload {
            self.quiet();
        }
        // SAFETY: libretro calls with a buffer of the size the core asked for.
        unsafe {
            let size = (self.api.serialize_size)();
            if size == 0 {
                return err("core has no save states");
            }
            let mut buf = vec![0u8; size];
            if !(self.api.serialize)(buf.as_mut_ptr() as *mut c_void, size) {
                return err("core couldn't save a state");
            }
            // Restore each state as soon as it is saved: DOSBox Pure runs on from a restored
            // state differently than from where it saved one (SaysWho's logo, 36 frames on), the
            // same every time, so the line runs on as every later restore of it will. And save,
            // restore or send a key only once its thread has finished its frame (quiet).
            if self.reload && !(self.api.unserialize)(buf.as_ptr() as *const c_void, size) {
                return err("core couldn't restore the state it saved");
            }
            if self.whole {
                buf.push(self.second.into());
            }
            if self.clock.is_some() {
                buf.extend_from_slice(&self.line.to_le_bytes());
            }
            Ok(buf)
        }
    }

    /// Wait until the core's own threads are asleep (at most QUIET_MOST): DOSBox Pure
    /// emulates a frame on its own thread after retro_run returns, and a state saved
    /// while it runs is saved wherever the thread was, which changes with the host's
    /// load. Read from /proc: a thread runnable, though not running, is still mid-frame.
    fn quiet(&self) {
        let end = Instant::now() + QUIET_MOST;
        let threads = crate::sys::other_threads();
        while Instant::now() < end {
            if !threads.iter().any(|&t| crate::sys::runnable(t)) {
                return;
            }
            std::thread::sleep(QUIET / 4);
        }
    }

    /// Go back to a saved state (its bytes, or a Spill's stand-in for them). When the last frame
    /// run held anything, one frame with nothing held is run first: a core may keep what is held
    /// outside its state (Fuse's keyboard matrix and joystick, which it changes only when the
    /// frontend's answer does), so a key down then would stay down after the restore, and the
    /// frames run from the state would not be the ones run from it before (GLAZX, 2026-12-15).
    ///
    /// With `revive`, a state that won't restore is tried again after a reset, every
    /// REVIVE_EVERY frames of the `revive` run from it: DOSBox Pure restores only while a
    /// program runs, so once a game quits to the DOS prompt nothing restores until the machine
    /// is started again and the game with it. The state restored is the whole machine, so where
    /// the reset got to doesn't matter.
    pub fn restore(&mut self, state: &[u8]) -> Result<(), CoreError> {
        if self.held {
            self.pass(1, &BTreeSet::new())?;
        }
        let (state, line) = if self.clock.is_some() && state.len() >= 8 {
            let (s, l) = state.split_at(state.len() - 8);
            (s, Some(u64::from_le_bytes(l.try_into().expect("8 bytes"))))
        } else {
            (state, None)
        };
        let (state, second) = match state.split_last() {
            Some((&second, s)) if self.whole => (s, second != 0),
            _ => (state, self.second),
        };
        if self.reload {
            self.quiet();
        }
        // SAFETY: libretro calls with the state's own bytes.
        let mut restored = unsafe { (self.api.unserialize)(state.as_ptr() as *const c_void, state.len()) };
        if !restored && self.revive > 0 {
            // SAFETY: as above.
            unsafe { (self.api.reset)() };
            for f in 1..=self.revive {
                self.pass(1, &BTreeSet::new())?;
                self.revived += 1;
                // SAFETY: as above.
                if f % REVIVE_EVERY == 0 && unsafe { (self.api.unserialize)(state.as_ptr() as *const c_void, state.len()) } {
                    restored = true;
                    break;
                }
            }
        }
        if !restored {
            return err("core couldn't restore a state");
        }
        self.second = second;
        if let (Some(line), Some(clock)) = (line, self.clock) {
            self.line = line;
            NOW.store(clock + (line.saturating_sub(1) as f64 / self.clock_rate) as i64, Ordering::SeqCst);
        }
        Ok(())
    }

    /// Take the number of frames run inside `restore` while reviving since the last call.
    pub fn take_revived(&mut self) -> u64 {
        std::mem::take(&mut self.revived)
    }

    /// Unload the game and deinit the core. The library stays loaded: the process ends
    /// soon after.
    pub fn close(&mut self) {
        // SAFETY: libretro calls on the loaded core.
        unsafe {
            if self.game.take().is_some() {
                (self.api.unload_game)();
            }
            (self.api.deinit)();
        }
        let _ = self.handle;
    }
}

/// Put what is held where the input callback reads it.
fn publish(held: &BTreeSet<Control>) {
    let mut h = host();
    let i = &mut h.input;
    i.pads = [0; PORTS];
    i.mouse = [0; PORTS];
    i.trigger = false;
    i.sticks = 0;
    i.keys.clear();
    for c in held {
        let port = c.port as usize;
        match c.device {
            DEVICE_KEYBOARD => {
                if c.port == 0 {
                    i.keys.insert(c.id);
                }
            }
            DEVICE_JOYPAD if port < PORTS && c.id < 16 => i.pads[port] |= 1 << c.id,
            DEVICE_MOUSE if port < PORTS && c.id < 8 => i.mouse[port] |= 1 << c.id,
            DEVICE_LIGHTGUN => i.trigger |= c.id == GUN_TRIGGER,
            DEVICE_ANALOG if c.id < 8 => i.sticks |= 1 << c.id,
            _ => {}
        }
    }
}

/// Point the core's time() at the pinned clock and its localtime() at gmtime(). Nothing
/// changes when the core imports no time() or its GOT can't be found.
fn pin(path: &Path, handle: *mut c_void, moment: i64) -> Result<Option<i64>, CoreError> {
    let slots = clock::got_slots(path, &["time", "localtime"]);
    let (Some(&time), Some(base)) = (slots.get("time"), clock::load_address(handle)) else { return Ok(None) };
    // SAFETY: GOT slots of the library just loaded, pointed at functions of the same
    // signatures as the ones they import.
    unsafe {
        clock::point(base + time as usize, host::pinned_time as *const () as usize).map_err(CoreError)?;
        if let Some(&local) = slots.get("localtime") {
            let gmtime = libc::dlsym(libc::RTLD_DEFAULT, c"gmtime".as_ptr());
            if !gmtime.is_null() {
                clock::point(base + local as usize, gmtime as usize).map_err(CoreError)?;
            }
        }
    }
    NOW.store(moment, Ordering::SeqCst);
    Ok(Some(moment))
}

#[cfg(test)]
pub(crate) mod tests {
    //! What saving, restoring and the pinned clock do with the core's calls, on a made-up core: no library is loaded.

    use super::*;
    use std::cell::RefCell;
    use std::ffi::c_uint;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Calls {
        ran: u32,
        resets: u32,
        /// The sizes retro_unserialize was given.
        restores: Vec<usize>,
        /// How many of them fail first.
        fails: usize,
        /// What each frame's run read of nine controls (run).
        seen: Vec<[i16; 9]>,
        /// Runs, restores and ports plugged in, in order.
        order: Vec<&'static str>,
    }

    thread_local!(static CALLS: RefCell<Calls> = RefCell::default());

    /// The clock and the host are the process's own.
    pub(crate) static ONE: Mutex<()> = Mutex::new(());

    unsafe extern "C" fn zero() -> c_uint {
        0
    }
    unsafe extern "C" fn nothing() {}
    unsafe extern "C" fn run() {
        // What a core reads of Right on ports 1 and 0, of the keys P, D and Return, and of the
        // mouse: X and Y on port 0, X on port 1, and the left button.
        let held = [
            (1, DEVICE_JOYPAD, 7),
            (0, DEVICE_JOYPAD, 7),
            (2, DEVICE_KEYBOARD, 112),
            (2, DEVICE_KEYBOARD, 100),
            (2, DEVICE_KEYBOARD, 13),
            (0, DEVICE_MOUSE, 0),
            (0, DEVICE_MOUSE, 1),
            (1, DEVICE_MOUSE, 0),
            (0, DEVICE_MOUSE, 2),
        ]
        .map(|(port, device, id)| host::input_state(port, device, 0, id));
        CALLS.with_borrow_mut(|c| {
            c.ran += 1;
            c.seen.push(held);
            c.order.push("run");
        });
    }
    unsafe extern "C" fn reset() {
        CALLS.with_borrow_mut(|c| c.resets += 1);
    }
    unsafe extern "C" fn size() -> usize {
        4
    }
    unsafe extern "C" fn serialize(_: *mut c_void, _: usize) -> bool {
        true
    }
    unsafe extern "C" fn unserialize(_: *const c_void, n: usize) -> bool {
        CALLS.with_borrow_mut(|c| {
            c.restores.push(n);
            c.order.push("restore");
            c.restores.len() > c.fails
        })
    }
    unsafe extern "C" fn environment(_: crate::ffi::EnvironmentFn) {}
    unsafe extern "C" fn video(_: crate::ffi::VideoRefreshFn) {}
    unsafe extern "C" fn sample(_: crate::ffi::AudioSampleFn) {}
    unsafe extern "C" fn batch(_: crate::ffi::AudioSampleBatchFn) {}
    unsafe extern "C" fn poll(_: crate::ffi::InputPollFn) {}
    unsafe extern "C" fn state(_: crate::ffi::InputStateFn) {}
    unsafe extern "C" fn info(_: *mut SystemInfo) {}
    unsafe extern "C" fn av(_: *mut crate::ffi::SystemAvInfo) {}
    unsafe extern "C" fn port(_: c_uint, _: c_uint) {
        CALLS.with_borrow_mut(|c| c.order.push("plug"));
    }
    unsafe extern "C" fn load(_: *const GameInfo) -> bool {
        true
    }
    unsafe extern "C" fn data(_: c_uint) -> *mut c_void {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn none(_: c_uint) -> usize {
        0
    }

    fn core(fails: usize) -> Core {
        CALLS.set(Calls { fails, ..Calls::default() });
        Core {
            path: PathBuf::new(),
            handle: std::ptr::null_mut(),
            api: Api {
                api_version: zero,
                set_environment: environment,
                set_video_refresh: video,
                set_audio_sample: sample,
                set_audio_sample_batch: batch,
                set_input_poll: poll,
                set_input_state: state,
                init: nothing,
                deinit: nothing,
                get_system_info: info,
                get_system_av_info: av,
                set_controller_port_device: port,
                load_game: load,
                load_game_special: None,
                unload_game: nothing,
                run,
                reset,
                serialize_size: size,
                serialize,
                unserialize,
                get_memory_data: data,
                get_memory_size: none,
            },
            name: String::new(),
            version: String::new(),
            need_fullpath: false,
            valid_extensions: String::new(),
            pads: vec![0],
            wiring: BTreeMap::new(),
            devices: BTreeMap::new(),
            boot_hold: None,
            second: false,
            held: false,
            down: BTreeSet::new(),
            last_buttons: BTreeSet::new(),
            moved: (0, 0),
            line: 0,
            clock: None,
            clock_rate: 60.0,
            revive: 0,
            revived: 0,
            reload: false,
            whole: false,
            game: None,
            parts: Vec::new(),
        }
    }

    #[test]
    fn with_reload_a_state_is_restored_as_soon_as_it_is_saved() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut c = core(0);
        assert_eq!(c.save().unwrap().len(), 4);
        CALLS.with_borrow(|x| assert!(x.restores.is_empty()));
        c.reload = true;
        assert_eq!(c.save().unwrap().len(), 4);
        CALLS.with_borrow(|x| assert_eq!(x.restores, [4]));
        let mut c = core(1);
        c.reload = true;
        assert!(c.save().is_err(), "a state that won't restore isn't kept");
    }

    #[test]
    fn a_whole_state_knows_whether_pad_2_was_plugged_in() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        for (whole, plugs) in [(true, 2), (false, 1)] {
            let mut c = core(0);
            c.whole = whole;
            let before = c.save().unwrap();
            c.run(1, &pressed(&["2:b"])).unwrap();
            let after = c.save().unwrap();
            c.run(1, &pressed(&[])).unwrap();
            c.restore(&after).unwrap();
            c.run(1, &pressed(&["2:b"])).unwrap();
            c.run(1, &pressed(&[])).unwrap();
            c.restore(&before).unwrap();
            c.run(1, &pressed(&["2:b"])).unwrap();
            CALLS.with_borrow(|x| {
                assert_eq!(x.order.iter().filter(|o| **o == "plug").count(), plugs);
                assert_eq!(x.restores, [4, 4], "the core gets its own bytes alone");
            });
            publish(&BTreeSet::new());
        }
    }

    #[test]
    fn the_pinned_clock_runs_with_the_frames() {
        // The pinned time() moves a second every clock_rate frames, between frames, and a
        // state takes its frame count with it.
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut c = core(0);
        const THEN: i64 = 631_152_000;
        c.clock = Some(THEN);
        c.clock_rate = 70.0;
        c.reload = true;
        NOW.store(THEN, Ordering::SeqCst);
        let seen: Vec<i64> = (1..142)
            .map(|line| {
                c.tick(line);
                // SAFETY: no out pointer.
                unsafe { host::pinned_time(std::ptr::null_mut()) }
            })
            .collect();
        assert_eq!((seen[0], seen[69], seen[70], seen[140]), (THEN, THEN, THEN + 1, THEN + 2));
        let mut out = 0;
        // SAFETY: out is an i64 of our own.
        assert_eq!(unsafe { host::pinned_time(&mut out) }, THEN + 2);
        assert_eq!(out, THEN + 2);
        let state = c.save().unwrap();
        assert_eq!(state.len(), 4 + 8);
        c.tick(1000);
        c.restore(&state).unwrap();
        assert_eq!((c.line, NOW.load(Ordering::SeqCst)), (141, THEN + 2));
        CALLS.with_borrow(|x| assert_eq!(x.restores, [4, 4], "the core gets its own bytes alone"));
    }

    #[test]
    fn a_state_that_wont_restore_is_tried_again_after_a_reset() {
        // At the DOS prompt a state won't restore; it does once the game runs.
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut c = core(2);
        c.revive = 50;
        c.restore(b"four").unwrap();
        CALLS.with_borrow(|x| assert_eq!((x.resets, x.ran, x.restores.len()), (1, 2 * REVIVE_EVERY, 3)));
        assert_eq!(c.take_revived(), 2 * u64::from(REVIVE_EVERY));
        assert_eq!(c.take_revived(), 0);
        let mut c = core(99);
        c.revive = 50;
        assert!(c.restore(b"four").is_err());
        CALLS.with_borrow(|x| assert_eq!((x.resets, x.ran), (1, 50)));
        assert_eq!(c.take_revived(), 50);
        let mut c = core(99);
        assert!(c.restore(b"four").is_err());
        CALLS.with_borrow(|x| assert_eq!((x.resets, x.ran), (0, 0)));
        assert_eq!(c.take_revived(), 0);
    }
    fn pressed(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn test_keys_and_ports() {
        // The Spectrum's wiring: pad 1 answers on port 1, where Fuse reads a
        // Kempston, and holds the keys a game may read for the same way.
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut c = core(0);
        c.pads = vec![1];
        c.wiring = [("right".to_string(), vec!["k:p".to_string(), "k:d".to_string()])].into();
        c.run(1, &pressed(&["right"])).unwrap();
        c.run(1, &pressed(&["k:return"])).unwrap();
        c.run(1, &pressed(&[])).unwrap();
        CALLS.with_borrow(|x| {
            assert_eq!(x.seen, [[1, 0, 1, 1, 0, 0, 0, 0, 0], [0, 0, 0, 0, 1, 0, 0, 0, 0], [0; 9]]);
            assert!(!x.order.contains(&"plug"), "Fuse's port 1 stays a Kempston");
        });
    }

    #[test]
    fn test_the_mouse_moves_only_while_held() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut c = core(0);
        c.run(1, &pressed(&["m:x5", "m:y-3", "m:click"])).unwrap();
        c.run(1, &pressed(&[])).unwrap();
        CALLS.with_borrow(|x| assert_eq!(x.seen, [[0, 0, 0, 0, 0, 5, -3, 0, 1], [0; 9]]));
    }

    #[test]
    fn test_a_restore_lets_go_first() {
        // Fuse keeps a key held before a restore down after it: GLAZX's hidden key 1 took
        // Right's place in the poke (2026-12-15). One frame holding nothing is run first, only
        // when the last frame held something.
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut c = core(0);
        c.run(3, &pressed(&["k:1"])).unwrap();
        c.restore(b"four").unwrap();
        c.restore(b"four").unwrap();
        CALLS.with_borrow(|x| assert_eq!(x.order, ["run", "run", "run", "run", "restore", "restore"]));
    }

    /// The made-up drive's: whether the disk is out, the image in it, and the calls made.
    static DRIVE: Mutex<(bool, u32, Vec<String>)> = Mutex::new((false, 0, Vec::new()));

    unsafe extern "C" fn eject(out: bool) -> bool {
        let mut d = DRIVE.lock().unwrap();
        d.0 = out;
        d.2.push(if out { "out" } else { "in" }.into());
        true
    }
    unsafe extern "C" fn index() -> c_uint {
        DRIVE.lock().unwrap().1
    }
    unsafe extern "C" fn pick(i: c_uint) -> bool {
        let mut d = DRIVE.lock().unwrap();
        d.1 = i;
        d.2.push(format!("pick {i}"));
        true
    }
    unsafe extern "C" fn two() -> c_uint {
        2
    }
    unsafe extern "C" fn path_of(i: c_uint, buf: *mut std::ffi::c_char, size: usize) -> bool {
        let path = CString::new(format!("/tmp/side{}.d64", i + 1)).unwrap();
        assert!(path.as_bytes_with_nul().len() <= size);
        buf.copy_from(path.as_ptr(), path.as_bytes_with_nul().len());
        true
    }

    #[test]
    fn test_a_swap_holds_the_disk_out_then_puts_it_in() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut table = DiskControl {
            set_eject_state: Some(eject),
            get_image_index: Some(index),
            set_image_index: Some(pick),
            get_num_images: Some(two),
            get_image_path: Some(path_of),
            ..DiskControl::default()
        };
        let mut c = core(0);
        let mut version: c_uint = 0;
        // SAFETY: what a core hands over: its table, and an int to fill in.
        unsafe {
            assert!(host::environment(ENV_SET_DISK_CONTROL_EXT_INTERFACE, &mut table as *mut DiskControl as *mut c_void));
            assert!(host::environment(ENV_GET_DISK_CONTROL_INTERFACE_VERSION, &mut version as *mut c_uint as *mut c_void));
        }
        assert_eq!((version, c.disks(), c.disk_label(1).as_str()), (1, Some((2, 0)), "side2.d64"));
        let drive = || DRIVE.lock().unwrap().clone();
        c.run(3, &pressed(&["d:2"])).unwrap();
        assert_eq!((drive().0, drive().1), (true, 1));
        c.run(1, &pressed(&["d:2"])).unwrap(); // still held: nothing more
        c.run(1, &pressed(&[])).unwrap();
        assert_eq!(drive().2, ["out", "pick 1", "in"]);
        c.run(1, &pressed(&["d:3"])).unwrap(); // no third image: the disk stays in
        assert_eq!(drive().2, ["out", "pick 1", "in"]);
        assert!(!drive().0);
        CALLS.with_borrow(|x| assert!(x.seen.iter().all(|s| *s == [0; 9]), "the core is never asked for it"));
        host().disks = None;
    }
}

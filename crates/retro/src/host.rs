//! The one host a process: what the core's callbacks read and write.
//!
//! libretro's callbacks carry no context pointer, so they reach the host through a
//! process-wide cell. DOSBox Pure calls the video and input callbacks from its own
//! thread, so the host is not thread-local: each callback takes a short lock and never
//! calls back into the core while holding it, and `Core` never holds it while it calls
//! into the core.

use std::collections::{BTreeSet, HashMap};
use std::ffi::{c_char, c_uint, c_void, CStr, CString};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::controls::{
    DEVICE_ANALOG, DEVICE_JOYPAD, DEVICE_KEYBOARD, DEVICE_LIGHTGUN, DEVICE_MOUSE, GUN_AWAY, GUN_TRIGGER, GUN_X, GUN_Y, JOYPAD_MASK,
    MOUSE_X, MOUSE_Y,
};
use crate::ffi::*;
use crate::gl::{self, HwRenderCallback};

pub const PORTS: usize = 8;

/// What is held for the frames being run, as the input callback reads it.
#[derive(Default)]
pub struct Input {
    pub pads: [u16; PORTS],
    pub mouse: [u8; PORTS],
    /// Pad 1's stick directions held, a bit each (controls::STICKS).
    pub sticks: u8,
    pub keys: BTreeSet<u32>,
    pub moved: (i16, i16),
    /// The pixel the light gun in port 1 points at, or none of the picture.
    pub aim: Option<(u32, u32)>,
    pub trigger: bool,
}

#[derive(Default)]
pub struct Host {
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: usize,
    pub frame_format: u32,
    pub aspect: f32,
    pub frame_aspect: f32,
    pub frame: Vec<u8>,
    pub has_frame: bool,
    /// Nobody reads the frame being run, so a core that asks needn't draw it (Core::pass).
    pub unread: bool,
    /// The core was told so for the last frame it asked about.
    pub told_unread: bool,
    /// The frame kept is from before one the core didn't draw: not the one to read.
    pub stale: bool,
    pub frames: u64,
    pub input: Input,
    pub directory: CString,
    pub pinned: HashMap<String, String>,
    pub variables: HashMap<String, Vec<String>>,
    pub values: HashMap<String, CString>,
    pub refused: BTreeSet<u32>,
    pub quirks: u64,
    pub keyboard: Option<KeyboardEventFn>,
    pub disks: Option<DiskControl>,
    /// Whether the host has the disk out (Core::run's swap).
    pub disks_out: bool,
    /// Whether to take the core's memory map (Core::keep_maps).
    pub keep_maps: bool,
    /// Whether the core may draw with OpenGL (Setup::hardware).
    pub hardware: bool,
    /// The context it asked for, made once the game is loaded (Core::load).
    pub asked: Option<HwRenderCallback>,
}

/// The auxiliary RAM the core's memory map named: its address and length. Apart from the host's
/// state, whose lock is held while a frame is read (Core::with_frame).
pub static AUX: Mutex<Option<(usize, usize)>> = Mutex::new(None);

static HOST: OnceLock<Mutex<Host>> = OnceLock::new();

/// The pinned clock's answer to the core's time() (crate::clock).
pub static NOW: AtomicI64 = AtomicI64::new(0);

pub fn host() -> MutexGuard<'static, Host> {
    let m = HOST.get_or_init(|| Mutex::new(Host::default()));
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Host {
    /// The value in effect: pinned, else the core's default (the first it lists), else None.
    pub fn option(&self, key: &str) -> Option<String> {
        let values = self.variables.get(key);
        if let Some(p) = self.pinned.get(key) {
            if values.is_none_or(|v| v.contains(p)) {
                return Some(p.clone());
            }
        }
        values.and_then(|v| v.first().cloned())
    }
}

/// 'Description; first|second|third' -> the values; the first is the default.
pub fn parse_variable(value: &str) -> Vec<String> {
    match value.split_once("; ") {
        Some((_, v)) if !v.is_empty() => v.split('|').map(String::from).collect(),
        _ => Vec::new(),
    }
}

fn text(p: *const c_char) -> Option<String> {
    if p.is_null() {
        None
    } else {
        // SAFETY: the core hands over a NUL-terminated string that lives through the call.
        Some(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
    }
}

pub unsafe extern "C" fn environment(cmd: c_uint, data: *mut c_void) -> bool {
    match answer(cmd, data) {
        Some(answered) => answered,
        None => {
            host().refused.insert(cmd);
            false
        }
    }
}

/// The calls answered are the ones the first host, in Python, answered, and one it refused,
/// GET_AUDIO_VIDEO_ENABLE, which only a core patched to keep its frames asks (docs/rust.md,
/// "VICE patches"): answering a call that was refused can change what a core does. None refuses the call (recorded in
/// `refused`); false declines it without recording it.
unsafe fn answer(cmd: c_uint, data: *mut c_void) -> Option<bool> {
    let needs_data = !matches!(
        cmd,
        ENV_SET_PERFORMANCE_LEVEL
            | ENV_SET_INPUT_DESCRIPTORS
            | ENV_SET_SUPPORT_NO_GAME
            | ENV_SET_CONTROLLER_INFO
            | ENV_SET_GEOMETRY
            | ENV_SET_SYSTEM_AV_INFO
            | ENV_SET_DISK_CONTROL_INTERFACE
            | ENV_SET_DISK_CONTROL_EXT_INTERFACE
    );
    if needs_data && data.is_null() {
        return None;
    }
    match cmd {
        ENV_GET_CAN_DUPE => *(data as *mut bool) = true,
        ENV_GET_SYSTEM_DIRECTORY | ENV_GET_SAVE_DIRECTORY | ENV_GET_CORE_ASSETS_DIRECTORY => {
            *(data as *mut *const c_char) = host().directory.as_ptr();
        }
        ENV_GET_LOG_INTERFACE => (*(data as *mut LogCallback)).log = log,
        ENV_GET_PERF_INTERFACE => {
            *(data as *mut PerfCallback) = PerfCallback {
                get_time_usec: perf_time,
                get_cpu_features: perf_count,
                get_perf_counter: perf_count,
                perf_register: perf_counter,
                perf_start: perf_counter,
                perf_stop: perf_counter,
                perf_log,
            };
        }
        ENV_SET_PIXEL_FORMAT => {
            let fmt = *(data as *const i32);
            if !(0..=2).contains(&fmt) {
                return Some(false);
            }
            host().format = fmt as u32;
        }
        ENV_GET_CORE_OPTIONS_VERSION => *(data as *mut c_uint) = 0, // version 0: cores fall back to SET_VARIABLES
        ENV_SET_VARIABLES => {
            let mut v = data as *const Variable;
            let mut h = host();
            while !(*v).key.is_null() {
                let key = text((*v).key).unwrap_or_default();
                let values = parse_variable(&text((*v).value).unwrap_or_default());
                h.variables.insert(key, values);
                v = v.add(1);
            }
        }
        ENV_GET_VARIABLE => {
            let v = data as *mut Variable;
            let key = text((*v).key)?;
            let mut h = host();
            let Some(value) = h.option(&key) else { return Some(false) };
            let keep = h.values.get(&key).is_some_and(|b| b.as_bytes() == value.as_bytes());
            if !keep {
                let c = CString::new(value).ok()?;
                h.values.insert(key.clone(), c);
            }
            (*v).value = h.values[&key].as_ptr();
        }
        ENV_GET_AUDIO_VIDEO_ENABLE => {
            let mut h = host();
            h.told_unread = h.unread;
            // The sound never, in no frame to come: the hard disable bit, without the audio bit.
            *(data as *mut i32) = i32::from(!h.unread) | AV_HARD_DISABLE_AUDIO;
        }
        ENV_GET_VARIABLE_UPDATE => *(data as *mut bool) = false,
        ENV_GET_INPUT_DEVICE_CAPABILITIES => *(data as *mut u64) = 1 << DEVICE_JOYPAD | 1 << DEVICE_MOUSE,
        ENV_SET_KEYBOARD_CALLBACK => {
            // A computer's core takes typed keys as events (VICE polls only its hotkeys).
            host().keyboard = *(data as *const Option<KeyboardEventFn>);
        }
        ENV_GET_DISK_CONTROL_INTERFACE_VERSION => *(data as *mut c_uint) = 1, // the extended table, with labels
        ENV_SET_DISK_CONTROL_INTERFACE | ENV_SET_DISK_CONTROL_EXT_INTERFACE => {
            // A copy of the table: the core may hand over one on its stack.
            let table = if data.is_null() {
                None
            } else if cmd == ENV_SET_DISK_CONTROL_EXT_INTERFACE {
                Some(*(data as *const DiskControl))
            } else {
                let plain = std::slice::from_raw_parts(data as *const Option<unsafe extern "C" fn()>, 7);
                let mut t = DiskControl::default();
                let all = std::slice::from_raw_parts_mut(&mut t as *mut DiskControl as *mut Option<unsafe extern "C" fn()>, 10);
                all[..7].copy_from_slice(plain);
                Some(t)
            };
            let mut h = host();
            h.disks = table;
            h.disks_out = false;
        }
        // Only a system that draws with OpenGL is answered: every other core is refused, as before.
        ENV_GET_PREFERRED_HW_RENDER if host().hardware => *(data as *mut c_uint) = 3, // OpenGL core
        ENV_SET_HW_RENDER if host().hardware => {
            let asked = &mut *(data as *mut HwRenderCallback);
            if !gl::offers(asked.context_type) {
                return Some(false);
            }
            asked.get_current_framebuffer = Some(gl::current_framebuffer);
            asked.get_proc_address = Some(gl::proc_address);
            host().asked = Some(*asked);
        }
        ENV_SET_SERIALIZATION_QUIRKS => host().quirks = *(data as *const u64),
        ENV_SET_MEMORY_MAPS => {
            if !host().keep_maps {
                return None;
            }
            let map = &*(data as *const MemoryMap);
            if !map.descriptors.is_null() {
                let all = std::slice::from_raw_parts(map.descriptors, map.num_descriptors as usize);
                *AUX.lock().unwrap_or_else(|e| e.into_inner()) = all
                    .iter()
                    .find(|d| !d.ptr.is_null() && text(d.addrspace).as_deref() == Some("AuxRAM"))
                    .map(|d| (d.ptr as usize + d.offset, d.len));
            }
        }
        ENV_SET_GEOMETRY | ENV_SET_SYSTEM_AV_INFO => {
            if !data.is_null() {
                // GameGeometry is the first field of SystemAvInfo (#[repr(C)]).
                let g = &*(data as *const GameGeometry);
                host().aspect = if g.aspect_ratio.is_finite() && g.aspect_ratio > 0.0 { g.aspect_ratio } else { 0.0 };
            }
        }
        ENV_SET_PERFORMANCE_LEVEL | ENV_SET_INPUT_DESCRIPTORS | ENV_SET_SUPPORT_NO_GAME | ENV_SET_CONTROLLER_INFO => {
            // noted and ignored: the frame callback says the real size
        }
        _ => return None,
    }
    Some(true)
}

pub unsafe extern "C" fn video(data: *const c_void, width: c_uint, height: c_uint, pitch: usize) {
    let mut h = host();
    h.frames += 1;
    if data.is_null() {
        // The core repeats the last frame (GET_CAN_DUPE), or was told not to draw this one.
        h.stale |= h.told_unread;
        return;
    }
    // RETRO_HW_FRAME_BUFFER_VALID: the frame is in the framebuffer, not at `data`.
    let drawn = data as isize == -1;
    if drawn {
        if !gl::read(width, height, &mut h.frame) {
            return;
        }
        h.pitch = width as usize * 4;
        h.frame_format = crate::core::PIXEL_XRGB8888;
    } else {
        let size = pitch * height as usize;
        let src = std::slice::from_raw_parts(data as *const u8, size);
        h.frame.clear();
        h.frame.extend_from_slice(src);
        h.pitch = pitch;
        h.frame_format = h.format;
    }
    h.width = width;
    h.height = height;
    h.frame_aspect = h.aspect;
    h.has_frame = true;
    h.stale = false;
}

pub extern "C" fn input_state(port: c_uint, device: c_uint, index: c_uint, id: c_uint) -> i16 {
    let h = host();
    let i = &h.input;
    let device = device & 0xFF;
    let port = port as usize;
    match device {
        DEVICE_KEYBOARD => i.keys.contains(&id) as i16, // Fuse reads its keyboard on port 2
        DEVICE_JOYPAD if port < PORTS => {
            if id == JOYPAD_MASK {
                i.pads[port] as i16
            } else if id < 16 {
                (i.pads[port] >> id & 1) as i16
            } else {
                0
            }
        }
        // index is the stick, id its axis; index 2 asks for analog buttons, never held here.
        DEVICE_ANALOG if port == 0 && index < 2 && id < 2 => {
            let held = i.sticks >> (index * 4);
            // Up and left are the negative ends.
            let (less, more) = if id == 0 { (held >> 2 & 1, held >> 3 & 1) } else { (held & 1, held >> 1 & 1) };
            (i16::from(more) - i16::from(less)) * i16::MAX
        }
        DEVICE_MOUSE if id == MOUSE_X || id == MOUSE_Y => match (port, id) {
            (0, MOUSE_X) => i.moved.0,
            (0, _) => i.moved.1,
            _ => 0,
        },
        // Either port: FCEUmm reads its Zapper on port 2, cap32 its Trojan gun on port 1.
        DEVICE_LIGHTGUN if port < 2 => match (id, i.aim) {
            (GUN_TRIGGER, _) => i.trigger as i16,
            (GUN_AWAY, at) => at.is_none() as i16,
            (GUN_X, Some((x, _))) => across(x, h.width),
            (GUN_Y, Some((_, y))) => across(y, h.height),
            _ => 0,
        },
        DEVICE_MOUSE if port < PORTS && id < 8 => (i.mouse[port] >> id & 1) as i16,
        _ => 0,
    }
}

/// The middle of pixel `at` of `size`, where a light gun's axis runs from -0x7fff to 0x7fff.
fn across(at: u32, size: u32) -> i16 {
    let size = size.max(1) as i64;
    let at = (at as i64).min(size - 1);
    ((2 * at + 1) * 0x7fff / size - 0x7fff) as i16
}

pub extern "C" fn audio_sample(_l: i16, _r: i16) {}

pub extern "C" fn audio_sample_batch(_data: *const i16, frames: usize) -> usize {
    frames
}

pub extern "C" fn input_poll() {}

extern "C" fn log(_level: c_uint, _fmt: *const c_char) {}

extern "C" fn perf_time() -> i64 {
    0
}

extern "C" fn perf_count() -> u64 {
    0
}

extern "C" fn perf_counter(_counter: *mut c_void) {}

extern "C" fn perf_log() {}

/// The core's time(), pointed at by its GOT once the clock is pinned (crate::clock).
pub unsafe extern "C" fn pinned_time(out: *mut i64) -> i64 {
    let now = NOW.load(Ordering::SeqCst);
    if !out.is_null() {
        *out = now;
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::tests::ONE; // the tests of core.rs set the same host

    #[test]
    fn a_frame_not_drawn_is_not_read() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut asked = -1i32;
        let px = [0u8; 8];
        let mut frame = |unread: bool, ask: bool, draws: bool| {
            host().unread = unread;
            // SAFETY: what a core hands over: an int to fill in, and a 2 by 1 frame of 4 bytes a pixel or NULL.
            unsafe {
                if ask {
                    assert!(environment(ENV_GET_AUDIO_VIDEO_ENABLE, &mut asked as *mut i32 as *mut c_void));
                }
                video(if draws { px.as_ptr() as *const c_void } else { std::ptr::null() }, 2, 1, 8);
            }
            (asked, host().stale)
        };
        // A core that never asks repeats a frame with NULL: the one kept is still its frame.
        assert_eq!(frame(false, false, true), (-1, false));
        assert_eq!(frame(true, false, false), (-1, false));
        // One that asks is told (never its sound), and what it didn't draw can't be read.
        assert_eq!(frame(false, true, true), (9, false));
        assert_eq!(frame(true, true, false), (8, true));
        assert_eq!(frame(false, true, true), (9, false));
        // NULL on a frame it was to draw, after one it drew, repeats that one.
        assert_eq!(frame(false, true, false), (9, false));
        assert!(!host().refused.contains(&ENV_GET_AUDIO_VIDEO_ENABLE));
        host().unread = false;
    }

    /// A struct a core asks for, filled in by the answer to `cmd`.
    fn asked<T: Copy>(cmd: c_uint, mut out: T) -> T {
        // SAFETY: an out pointer of the type libretro.h gives the call, our own.
        assert!(unsafe { environment(cmd, &mut out as *mut T as *mut c_void) }, "{cmd} refused");
        out
    }

    // VICE asks for a log, perf counters and an assets folder during retro_init and crashed
    // when refused (2026-12-15; test_c64.py).

    #[test]
    fn test_assets_directory_is_the_system_directory() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        host().directory = CString::new("/tmp/somewhere").unwrap();
        for cmd in [ENV_GET_CORE_ASSETS_DIRECTORY, ENV_GET_SYSTEM_DIRECTORY] {
            assert_eq!(text(asked(cmd, std::ptr::null::<c_char>())).as_deref(), Some("/tmp/somewhere"));
        }
    }

    #[test]
    fn test_log_interface() {
        extern "C" fn other(_: c_uint, _: *const c_char) {
            panic!("not the host's log");
        }
        // callable, and says nothing
        (asked(ENV_GET_LOG_INTERFACE, LogCallback { log: other }).log)(1, c"hello %s".as_ptr());
    }

    #[test]
    fn test_perf_interface_measures_nothing() {
        extern "C" fn time() -> i64 {
            7
        }
        extern "C" fn count() -> u64 {
            7
        }
        extern "C" fn counter(_: *mut c_void) {
            panic!("not the host's counter");
        }
        extern "C" fn done() {
            panic!("not the host's log");
        }
        let perf = PerfCallback {
            get_time_usec: time,
            get_cpu_features: count,
            get_perf_counter: count,
            perf_register: counter,
            perf_start: counter,
            perf_stop: counter,
            perf_log: done,
        };
        let perf = asked(ENV_GET_PERF_INTERFACE, perf);
        assert_eq!(((perf.get_time_usec)(), (perf.get_perf_counter)(), (perf.get_cpu_features)()), (0, 0, 0));
        (perf.perf_register)(std::ptr::null_mut());
        (perf.perf_log)();
    }

    #[test]
    fn variables() {
        assert_eq!(parse_variable("Colours; a|b|c"), vec!["a", "b", "c"]);
        assert_eq!(parse_variable("Nothing"), Vec::<String>::new());
        let mut h = Host::default();
        h.pinned.insert("k".into(), "b".into());
        h.pinned.insert("q".into(), "z".into());
        assert_eq!(h.option("k"), Some("b".into()));
        h.variables.insert("k".into(), vec!["a".into(), "b".into()]);
        h.variables.insert("q".into(), vec!["x".into(), "y".into()]);
        assert_eq!(h.option("k"), Some("b".into()));
        assert_eq!(h.option("q"), Some("x".into()));
        assert_eq!(h.option("none"), None);
    }

    #[test]
    fn test_aspect_updates_from_geometry_and_snapshots_per_frame() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let px = [0u8; 8];
        host().aspect = 0.0;
        host().frame_aspect = 0.0;
        host().unread = false;
        let mut geom = GameGeometry { base_width: 320, base_height: 200, max_width: 640, max_height: 480, aspect_ratio: 4.0 / 3.0 };
        // SAFETY: local structs matching libretro.h layout.
        unsafe {
            assert!(environment(ENV_SET_GEOMETRY, &mut geom as *mut GameGeometry as *mut c_void));
            assert!((host().aspect - 4.0 / 3.0).abs() < 1e-6);
            assert_eq!(host().frame_aspect, 0.0);
            video(px.as_ptr() as *const c_void, 2, 1, 8);
            assert!((host().frame_aspect - 4.0 / 3.0).abs() < 1e-6);
            let mut av = SystemAvInfo {
                geometry: GameGeometry { base_width: 336, base_height: 350, max_width: 640, max_height: 480, aspect_ratio: 1.4 },
                timing: SystemTiming { fps: 70.0, sample_rate: 48000.0 },
            };
            assert!(environment(ENV_SET_SYSTEM_AV_INFO, &mut av as *mut SystemAvInfo as *mut c_void));
            assert!((host().aspect - 1.4).abs() < 1e-6);
            // A NULL (dupe) frame keeps the prior frame's aspect snapshot.
            video(std::ptr::null(), 2, 1, 8);
            assert!((host().frame_aspect - 4.0 / 3.0).abs() < 1e-6);
            video(px.as_ptr() as *const c_void, 2, 1, 8);
            assert!((host().frame_aspect - 1.4).abs() < 1e-6);
            for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
                geom.aspect_ratio = bad;
                assert!(environment(ENV_SET_GEOMETRY, &mut geom as *mut GameGeometry as *mut c_void));
                assert_eq!(host().aspect, 0.0);
            }
        }
        host().aspect = 0.0;
        host().frame_aspect = 0.0;
    }

    #[test]
    fn test_the_gun_points_at_a_pixel() {
        // FCEUmm's own sum, back to the pixel (get_mouse_input).
        let back = |v: i16, most: i32| (v as i32 + 0x7FFF - 1) * most / ((0x7FFF - 1) * 2);
        for x in [0, 1, 127, 128, 254] {
            assert_eq!(back(across(x, 256), 256), x as i32);
        }
        for y in [0, 119, 238] {
            assert_eq!(back(across(y, 240), 240), y as i32);
        }
    }
}

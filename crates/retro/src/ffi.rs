//! The parts of libretro.h (MIT) the host uses, redeclared.

use std::ffi::{c_char, c_uint, c_void};

pub const API_VERSION: c_uint = 1;

pub const ENV_SET_PERFORMANCE_LEVEL: c_uint = 8;
pub const ENV_GET_CAN_DUPE: c_uint = 3;
pub const ENV_GET_SYSTEM_DIRECTORY: c_uint = 9;
pub const ENV_SET_PIXEL_FORMAT: c_uint = 10;
pub const ENV_SET_INPUT_DESCRIPTORS: c_uint = 11;
pub const ENV_SET_KEYBOARD_CALLBACK: c_uint = 12;
pub const ENV_SET_DISK_CONTROL_INTERFACE: c_uint = 13;
pub const ENV_GET_VARIABLE: c_uint = 15;
pub const ENV_SET_VARIABLES: c_uint = 16;
pub const ENV_GET_VARIABLE_UPDATE: c_uint = 17;
pub const ENV_SET_SUPPORT_NO_GAME: c_uint = 18;
pub const ENV_SET_HW_RENDER: c_uint = 14;
pub const ENV_GET_PREFERRED_HW_RENDER: c_uint = 56;
pub const ENV_GET_INPUT_DEVICE_CAPABILITIES: c_uint = 24;
pub const ENV_GET_LOG_INTERFACE: c_uint = 27;
pub const ENV_GET_PERF_INTERFACE: c_uint = 28;
pub const ENV_GET_CORE_ASSETS_DIRECTORY: c_uint = 30;
pub const ENV_GET_SAVE_DIRECTORY: c_uint = 31;
pub const ENV_SET_SYSTEM_AV_INFO: c_uint = 32;
pub const ENV_SET_CONTROLLER_INFO: c_uint = 35;
pub const ENV_SET_GEOMETRY: c_uint = 37;
pub const ENV_SET_SERIALIZATION_QUIRKS: c_uint = 44;
/// Experimental (0x10000): whether the frontend wants the next frame's picture (bit 0) and sound (bit 1).
pub const ENV_GET_AUDIO_VIDEO_ENABLE: c_uint = 47 | 0x10000;
/// RETRO_AV_ENABLE_HARD_DISABLE_AUDIO: the frontend never uses this instance's sound.
pub const AV_HARD_DISABLE_AUDIO: i32 = 1 << 3;
pub const ENV_GET_CORE_OPTIONS_VERSION: c_uint = 52;
pub const ENV_GET_DISK_CONTROL_INTERFACE_VERSION: c_uint = 57;
pub const ENV_SET_DISK_CONTROL_EXT_INTERFACE: c_uint = 58;

pub const MEMORY_SYSTEM_RAM: c_uint = 2;
/// SET_MEMORY_MAPS, answered only when the caller asked to keep them (Core::keep_maps).
pub const ENV_SET_MEMORY_MAPS: c_uint = 36 | 0x10000;

#[repr(C)]
pub struct MemoryDescriptor {
    pub flags: u64,
    pub ptr: *mut c_void,
    pub offset: usize,
    pub start: usize,
    pub select: usize,
    pub disconnect: usize,
    pub len: usize,
    pub addrspace: *const c_char,
}

#[repr(C)]
pub struct MemoryMap {
    pub descriptors: *const MemoryDescriptor,
    pub num_descriptors: c_uint,
}

#[repr(C)]
pub struct SystemInfo {
    pub library_name: *const c_char,
    pub library_version: *const c_char,
    pub valid_extensions: *const c_char,
    pub need_fullpath: bool,
    pub block_extract: bool,
}

#[repr(C)]
#[derive(Default)]
pub struct GameGeometry {
    pub base_width: c_uint,
    pub base_height: c_uint,
    pub max_width: c_uint,
    pub max_height: c_uint,
    pub aspect_ratio: f32,
}

#[repr(C)]
#[derive(Default)]
pub struct SystemTiming {
    pub fps: f64,
    pub sample_rate: f64,
}

#[repr(C)]
#[derive(Default)]
pub struct SystemAvInfo {
    pub geometry: GameGeometry,
    pub timing: SystemTiming,
}

#[repr(C)]
pub struct GameInfo {
    pub path: *const c_char,
    pub data: *const c_void,
    pub size: usize,
    pub meta: *const c_char,
}

#[repr(C)]
pub struct Variable {
    pub key: *const c_char,
    pub value: *const c_char,
}

pub type EnvironmentFn = unsafe extern "C" fn(c_uint, *mut c_void) -> bool;
pub type VideoRefreshFn = unsafe extern "C" fn(*const c_void, c_uint, c_uint, usize);
pub type AudioSampleFn = extern "C" fn(i16, i16);
pub type AudioSampleBatchFn = extern "C" fn(*const i16, usize) -> usize;
pub type InputPollFn = extern "C" fn();
pub type InputStateFn = extern "C" fn(c_uint, c_uint, c_uint, c_uint) -> i16;
pub type KeyboardEventFn = unsafe extern "C" fn(bool, c_uint, u32, u16);
/// printf-like in C; reading only its first two arguments is sound on x86-64 and arm64,
/// and the host keeps no core logs anyway.
pub type LogFn = extern "C" fn(c_uint, *const c_char);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct LogCallback {
    pub log: LogFn,
}

/// retro_perf_callback. VICE calls it without checking that it was given one, so the
/// host hands over a set that measures nothing (frames must not depend on time).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct PerfCallback {
    pub get_time_usec: extern "C" fn() -> i64,
    pub get_cpu_features: extern "C" fn() -> u64,
    pub get_perf_counter: extern "C" fn() -> u64,
    pub perf_register: extern "C" fn(*mut c_void),
    pub perf_start: extern "C" fn(*mut c_void),
    pub perf_stop: extern "C" fn(*mut c_void),
    pub perf_log: extern "C" fn(),
}

/// retro_disk_control_ext_callback; the plain table is its first seven entries.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct DiskControl {
    pub set_eject_state: Option<unsafe extern "C" fn(bool) -> bool>,
    pub get_eject_state: Option<unsafe extern "C" fn() -> bool>,
    pub get_image_index: Option<unsafe extern "C" fn() -> c_uint>,
    pub set_image_index: Option<unsafe extern "C" fn(c_uint) -> bool>,
    pub get_num_images: Option<unsafe extern "C" fn() -> c_uint>,
    pub replace_image_index: Option<unsafe extern "C" fn(c_uint, *const c_void) -> bool>,
    pub add_image_index: Option<unsafe extern "C" fn() -> bool>,
    pub set_initial_image: Option<unsafe extern "C" fn(c_uint, *const c_char) -> bool>,
    pub get_image_path: Option<unsafe extern "C" fn(c_uint, *mut c_char, usize) -> bool>,
    pub get_image_label: Option<unsafe extern "C" fn(c_uint, *mut c_char, usize) -> bool>,
}

/// The core's own functions, looked up once.
pub struct Api {
    pub api_version: unsafe extern "C" fn() -> c_uint,
    pub set_environment: unsafe extern "C" fn(EnvironmentFn),
    pub set_video_refresh: unsafe extern "C" fn(VideoRefreshFn),
    pub set_audio_sample: unsafe extern "C" fn(AudioSampleFn),
    pub set_audio_sample_batch: unsafe extern "C" fn(AudioSampleBatchFn),
    pub set_input_poll: unsafe extern "C" fn(InputPollFn),
    pub set_input_state: unsafe extern "C" fn(InputStateFn),
    pub init: unsafe extern "C" fn(),
    pub deinit: unsafe extern "C" fn(),
    pub get_system_info: unsafe extern "C" fn(*mut SystemInfo),
    pub get_system_av_info: unsafe extern "C" fn(*mut SystemAvInfo),
    pub set_controller_port_device: unsafe extern "C" fn(c_uint, c_uint),
    pub load_game: unsafe extern "C" fn(*const GameInfo) -> bool,
    pub unload_game: unsafe extern "C" fn(),
    pub load_game_special: Option<unsafe extern "C" fn(c_uint, *const GameInfo, usize) -> bool>,
    pub run: unsafe extern "C" fn(),
    pub reset: unsafe extern "C" fn(),
    pub serialize_size: unsafe extern "C" fn() -> usize,
    pub serialize: unsafe extern "C" fn(*mut c_void, usize) -> bool,
    pub unserialize: unsafe extern "C" fn(*const c_void, usize) -> bool,
    pub get_memory_data: unsafe extern "C" fn(c_uint) -> *mut c_void,
    pub get_memory_size: unsafe extern "C" fn(c_uint) -> usize,
}

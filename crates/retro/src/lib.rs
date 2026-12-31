//! Picture Disc's libretro host: a core driven with no window, no audio and one pad.
//!
//! A libretro core is a shared library with a fixed C API (libretro.h, MIT): the
//! frontend sets callbacks, loads the game and calls `retro_run()` once a frame, and
//! the core hands each frame to the video callback in the pixel format it chose. This
//! crate redeclares the few structures it needs (`ffi`) and is the only one in the
//! workspace with `unsafe` code (docs/rust.md, "The libretro host").
//!
//! Load a core only in a child process made for it: a core keeps global state, may
//! crash, and can't be unloaded cleanly. One `Core` a process; a second is refused.

mod clock;
mod controls;
mod core;
mod ffi;
mod gl;
mod host;
pub mod spill;
pub mod sys;

pub use crate::clock::got_slots;
pub use crate::controls::{
    aim, control, moves, Control, BUTTONS, DEVICE_ANALOG, DEVICE_DISK, DEVICE_JOYPAD, DEVICE_KEYBOARD, DEVICE_LIGHTGUN, DEVICE_MOUSE, KEYS,
};
pub use crate::core::{AvInfo, Core, CoreError, Frame, Setup, BOOT_HOLD, PIXEL_0RGB1555, PIXEL_RGB565, PIXEL_XRGB8888};
pub use crate::spill::{Spill, State};

/// libretro's name for a pixel format, as reports give it.
pub fn pixel_format_name(format: u32) -> String {
    match format {
        PIXEL_0RGB1555 => "0RGB1555".into(),
        PIXEL_XRGB8888 => "XRGB8888".into(),
        PIXEL_RGB565 => "RGB565".into(),
        other => other.to_string(),
    }
}

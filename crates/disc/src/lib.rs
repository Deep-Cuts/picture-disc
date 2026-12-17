//! Picture Disc in Rust (docs/rust.md): everything but the libretro host, which is the
//! `retro` crate. Modules follow the Python package's names; each says which part of it
//! it ports so far.

pub mod batch;
pub mod cli;
pub mod cores;
pub mod dat;
pub mod dev;
pub mod dos;
pub mod images;
pub mod json;
pub mod library;
pub mod lists;
pub mod pick;
pub mod pixels;
pub mod play;
pub mod probe;
pub mod publish;
pub mod purity;
pub mod roundtrip;
pub mod run;
pub mod sheet;
pub mod systems;
pub mod takedowns;
pub mod takes;
pub mod trace;
pub mod verdicts;
pub mod verify;
pub mod walk;
pub mod zip;
pub mod zx;

//! Sound of BISHOP's BSXX engine, without a sound device.
//!
//! - [`decode`]: streaming Ogg Vorbis decoding and the length of a file.
//! - [`volume`]: the linear-to-decibel mapping the engine uses.
//! - [`mixer`]: a software mixer with loops and 100 ms fade steps.
//! - [`files`]: sound files by class and name, from a game or from memory.
//! - [`sound`]: what the script's sound opcodes do, on top of the rest.
//!
//! Everything is headless and deterministic: no clocks, no threads, no
//! randomness. Time moves only when frames are rendered, so two runs with
//! the same calls give the same samples.

pub mod decode;
pub mod files;
pub mod mixer;
pub mod sound;
pub mod volume;

pub use decode::{Error, Result};
pub use files::{Class, GameSounds, MemoryFiles, SoundFiles};
pub use mixer::{Group, Mixer, TrackInfo};
pub use sound::{Sound, SoundState};
pub use volume::Volumes;

#[cfg(test)]
mod tests;

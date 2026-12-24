//! Headless runtime of the BSXX engine.
//!
//! The VM ([`bsxx_vm`]) hands the engine one opcode at a time; this crate is
//! the engine side for what can be done without a window: the layer list,
//! timed layer actions, commits and transitions, waits, choices, and the
//! picture of the screen as an RGBA canvas.
//!
//! Time is virtual. The [`session::Session`] owns a millisecond clock that
//! only moves when a frame is run, so a run is the same every time. Things
//! the runtime does not do yet are reported once as
//! [`session::Event::Unsupported`] and otherwise ignored; see
//! `docs/runtime.md`.

pub mod actions;
pub mod bustup;
pub mod chart;
pub mod clock;
pub mod compose;
pub mod dress;
pub mod effects;
pub mod expr;
pub mod kernels;
pub mod keyframes;
pub mod layers;
pub mod lua;
pub mod movie;
pub mod names;
pub mod notice;
pub mod picture;
mod regex;
pub mod saves;
pub mod screens;
pub mod session;
pub mod tint;
pub mod trace;
pub mod transition;
pub mod variants;
pub mod windows;

#[cfg(test)]
mod tests;

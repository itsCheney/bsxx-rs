//! The BSXX player: the desktop window, and the same player for Android and
//! iOS, where a game is picked from a folder on the device first.

#[cfg(target_os = "android")]
pub mod android;
pub mod app;
pub mod audio;
pub mod font;
mod gpu;
mod keys;
pub mod load;
pub mod mobile;
mod pace;
mod picker;
pub mod saves;
mod touch;
mod view;

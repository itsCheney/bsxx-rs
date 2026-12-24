//! File formats of BISHOP's BSXX engine.
//!
//! - [`bsa`]: `BSAr` resource archives, a tree of folders and files.
//! - [`bsg`]: `BSS-Graphics` images and `BSS-Composition` containers.
//! - [`budata`]: `buex_ds%02d.dat`, a stored arrangement of the museum's bu mode.
//! - [`cgdat`]: `cg.dat`, the CG list of the gallery.
//! - [`chart`]: `chart.db`, the scene chart of 館.
//! - [`mapdat`]: `map.dat`, the places and characters of the plain map phase.
//! - [`scenedat`]: `scene.dat`, the scene list of the museum.
//! - [`script`]: compiled `BSXScript` 2.0 and 3.x scripts.
//! - [`ini`]: `bsxx.ini`, the game id, title and the hero's names.
//! - [`iso`]: ISO 9660 disc images, read in place.
//! - [`cfg`], [`layout`], [`anime`], [`link`]: the text files (`bsxx.cfg`,
//!   brace layouts and lists, keyframe animations, `.link`).
//! - [`game`]: a game folder or disc image behind one interface.
//! - [`save`]: save files (`common.dat`, slots) and the script hash they carry.
//!
//! Nothing here touches a window, sound device or the engine program.

pub mod anime;
pub mod bsa;
pub mod bsg;
pub mod budata;
mod bytes;
pub mod cfg;
pub mod cgdat;
pub mod chart;
pub mod datadb;
mod expr;
pub mod game;
pub mod ini;
pub mod iso;
pub mod layout;
pub mod link;
pub mod mapdat;
pub mod save;
pub mod scenedat;
pub mod script;
mod udf;

pub use bytes::Error;

/// Result with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
